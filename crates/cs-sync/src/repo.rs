//! The band library working copy: a non-bare Git repository used as an object store.
//!
//! Git never writes the working files (no checkout, no index, no merge, no reset): the app
//! writes them with `cs_repo_format::write_to_dir`, and commits are built from the same file
//! set ([`ExportFiles`]) as in-memory trees. Refs:
//!
//! | Ref | Meaning |
//! | --- | --- |
//! | `refs/heads/main` | local band library history (local commits, merges) |
//! | `refs/remotes/origin/main` | the last accepted remote head (fetch or push) |
//! | `refs/cs-sync/fetched/main` | quarantine: raw result of the last fetch, not yet checked |
//! | `refs/cs-sync/upload/main` | the asset batch commit being pushed ([`crate::push_batched`]) |
//!
//! Every ref update is a compare-and-swap. The clone's configuration is written once at
//! [`LibraryRepo::init`] (`core.autocrlf=false`, no templates, so no hooks; libgit2 never runs
//! hooks anyway) and holds the remote address without credentials.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use cs_domain::asset::AssetHash;
use cs_domain::id::BandId;
use cs_repo_format::layout::{
    ASSETS_FOLDER, BAND_FILE, GITATTRIBUTES_FILE, GITIGNORE_FILE, MANIFEST_FILE, mime_for_extension,
};
use cs_repo_format::limits::MAX_ASSET_BYTES;
use cs_repo_format::{AssetFile, AssetSource, ExportFiles, sha256_hex};
use git2::{ConfigLevel, ObjectType, Oid, Repository, RepositoryInitOptions};

use crate::asset_cache::AssetHashCache;
use crate::error::{from_git, io_err};
use crate::inspect::{Inspection, inspect_commit};
use crate::state::{self, SyncState};
use crate::{CommitId, CommitMeta, RemotePolicy, RemoteUrl, SyncError};

/// The only branch of a band library.
pub const BRANCH: &str = "main";
pub(crate) const LOCAL_REF: &str = "refs/heads/main";
pub(crate) const TRACKING_REF: &str = "refs/remotes/origin/main";
pub(crate) const FETCHED_REF: &str = "refs/cs-sync/fetched/main";
pub(crate) const UPLOAD_REF: &str = "refs/cs-sync/upload/main";
/// Longest chain of asset-only commits [`LibraryRepo::absorb_asset_commits`] walks.
const MAX_ASSET_ONLY_WALK: usize = 10_000;
const REMOTE_NAME: &str = "origin";
const MODE_BLOB: i32 = 0o100_644;
const MODE_TREE: i32 = 0o040_000;

/// Result of a local commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitOutcome {
    /// A new commit; the local branch points to it.
    Created(CommitId),
    /// The tree equals the local head's and no merge parent was given: no commit.
    Unchanged(CommitId),
}

impl CommitOutcome {
    /// The local head after the call.
    #[must_use]
    pub fn head(&self) -> &CommitId {
        match self {
            CommitOutcome::Created(c) | CommitOutcome::Unchanged(c) => c,
        }
    }
}

/// A band library working copy (one per band, in the app data directory, never shown to the
/// user). Not `Sync`: one sync per band at a time (ADR-0019 §4.1); the caller serializes.
pub struct LibraryRepo {
    repo: Repository,
    workdir: PathBuf,
    git_dir: PathBuf,
    remote: RemoteUrl,
    band_id: BandId,
    /// SHA-256 of asset blobs by blob ID (persisted, `crate::asset_cache`).
    hashes: AssetHashCache,
}

impl std::fmt::Debug for LibraryRepo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibraryRepo")
            .field("workdir", &self.workdir)
            .field("remote", &self.remote)
            .field("band_id", &self.band_id)
            .finish_non_exhaustive()
    }
}

fn not_library(path: &Path, reason: impl Into<String>) -> SyncError {
    SyncError::NotALibrary {
        path: path.to_path_buf(),
        reason: reason.into(),
    }
}

impl LibraryRepo {
    /// Creates an empty working copy for `band_id` in `dir` (missing or an empty directory).
    /// The sync state file is written last: a directory without it is an interrupted init that
    /// [`LibraryRepo::open`] refuses; the caller may delete it and init again (it holds no
    /// data).
    ///
    /// Windows: libgit2 refuses a repository whose `.git` path plus 92 characters exceeds
    /// MAX_PATH (260) – on init and on open, regardless of `core.longpaths` – so `dir` may have
    /// at most about 162 characters (error [`SyncError::Git`] "path too long" otherwise).
    pub fn init(dir: &Path, remote: &RemoteUrl, band_id: BandId) -> Result<Self, SyncError> {
        match fs::symlink_metadata(dir) {
            Ok(m) if m.is_dir() => {
                let mut entries = fs::read_dir(dir).map_err(io_err("list the target"))?;
                if entries.next().is_some() {
                    return Err(SyncError::DirectoryNotEmpty(dir.to_path_buf()));
                }
            }
            Ok(_) => return Err(SyncError::DirectoryNotEmpty(dir.to_path_buf())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir_all(dir).map_err(io_err("create the library directory"))?;
            }
            Err(e) => return Err(io_err("inspect the target")(e)),
        }
        let mut opts = RepositoryInitOptions::new();
        opts.bare(false)
            .no_reinit(true)
            .mkdir(true)
            .mkpath(true)
            // No template directory: nothing (no hooks, no info/exclude from the system
            // Git) is copied into the clone.
            .external_template(false)
            .initial_head(BRANCH);
        let repo = Repository::init_opts(dir, &opts).map_err(|e| from_git(&e))?;
        {
            let mut cfg = repo
                .config()
                .and_then(|c| c.open_level(ConfigLevel::Local))
                .map_err(|e| from_git(&e))?;
            let set = |cfg: &mut git2::Config, k: &str, v: &str| {
                cfg.set_str(k, v).map_err(|e| from_git(&e))
            };
            // Blobs are always written from the app's bytes, but keep any tool that looks at
            // this clone from converting line endings.
            set(&mut cfg, "core.autocrlf", "false")?;
            set(&mut cfg, "core.safecrlf", "false")?;
            set(&mut cfg, "core.symlinks", "false")?;
            // Paths > 260 characters on Windows (libgit2 and the git CLI honour it).
            set(&mut cfg, "core.longpaths", "true")?;
            set(&mut cfg, "gc.auto", "0")?;
            // For the git CLI used as test oracle / fallback (ADR-0011).
            set(&mut cfg, "transfer.fsckObjects", "true")?;
        }
        repo.remote_with_fetch(
            REMOTE_NAME,
            remote.as_str(),
            "+refs/heads/main:refs/remotes/origin/main",
        )
        .map_err(|e| from_git(&e))?;
        let git_dir = repo.path().to_path_buf();
        state::write(&git_dir, &SyncState::new(band_id))?;
        let workdir = dir.to_path_buf();
        let hashes = AssetHashCache::load(&git_dir);
        Ok(Self {
            repo,
            workdir,
            git_dir,
            remote: remote.clone(),
            band_id,
            hashes,
        })
    }

    /// Opens a working copy created by [`LibraryRepo::init`]. The stored remote address is
    /// validated again under `policy`.
    pub fn open(dir: &Path, policy: RemotePolicy) -> Result<Self, SyncError> {
        let repo = Repository::open(dir)
            .map_err(|e| not_library(dir, crate::error::redact(e.message())))?;
        if repo.is_bare() || repo.workdir().is_none() {
            return Err(not_library(dir, "bare repository"));
        }
        let git_dir = repo.path().to_path_buf();
        let st = state::read(&git_dir)?.ok_or_else(|| not_library(dir, "no sync state file"))?;
        // Only the clone's own configuration: never a URL from the user's global config.
        let url = repo
            .config()
            .and_then(|c| c.open_level(ConfigLevel::Local))
            .and_then(|c| c.get_string("remote.origin.url"))
            .map_err(|_| not_library(dir, "no remote address"))?;
        let remote = RemoteUrl::parse(&url, policy)?;
        let hashes = AssetHashCache::load(&git_dir);
        Ok(Self {
            repo,
            workdir: dir.to_path_buf(),
            git_dir,
            remote,
            band_id: st.band_id(),
            hashes,
        })
    }

    /// The working directory (where `cs_repo_format::write_to_dir` writes the files).
    #[must_use]
    pub fn workdir(&self) -> &Path {
        &self.workdir
    }

    /// The `.git` directory (holds the sync state file).
    #[must_use]
    pub fn git_dir(&self) -> &Path {
        &self.git_dir
    }

    #[must_use]
    pub fn remote(&self) -> &RemoteUrl {
        &self.remote
    }

    #[must_use]
    pub fn band_id(&self) -> BandId {
        self.band_id
    }

    pub(crate) fn git(&self) -> &Repository {
        &self.repo
    }

    /// The sync state file's content.
    pub fn state(&self) -> Result<SyncState, SyncError> {
        state::read(&self.git_dir)?.ok_or_else(|| not_library(&self.workdir, "no sync state file"))
    }

    /// Head of the local branch (`None` before the first commit).
    pub fn local_head(&self) -> Result<Option<CommitId>, SyncError> {
        self.read_ref(LOCAL_REF)
    }

    /// The last accepted remote head (tracking ref).
    pub fn tracking_head(&self) -> Result<Option<CommitId>, SyncError> {
        self.read_ref(TRACKING_REF)
    }

    /// The remote head the next fetch/push must descend from: the state file's value, or the
    /// tracking ref if the state has none (stricter, never weaker).
    pub fn last_seen_remote(&self) -> Result<Option<CommitId>, SyncError> {
        match self.state()?.last_seen_remote() {
            Some(c) => Ok(Some(c)),
            None => self.tracking_head(),
        }
    }

    pub(crate) fn read_ref(&self, name: &str) -> Result<Option<CommitId>, SyncError> {
        match self.repo.refname_to_id(name) {
            Ok(oid) => Ok(Some(CommitId::from_oid(oid))),
            Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
            Err(e) => Err(from_git(&e)),
        }
    }

    pub(crate) fn delete_ref(&self, name: &str) -> Result<(), SyncError> {
        match self.repo.find_reference(name) {
            Ok(mut r) => r.delete().map_err(|e| from_git(&e)),
            Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(()),
            Err(e) => Err(from_git(&e)),
        }
    }

    fn require_commit(&self, c: &CommitId) -> Result<git2::Commit<'_>, SyncError> {
        self.repo
            .find_commit(c.oid())
            .map_err(|_| SyncError::UnknownCommit(c.clone()))
    }

    /// Whether `ancestor` is `descendant` or one of its ancestors.
    pub fn is_ancestor(
        &self,
        ancestor: &CommitId,
        descendant: &CommitId,
    ) -> Result<bool, SyncError> {
        self.require_commit(ancestor)?;
        self.require_commit(descendant)?;
        if ancestor == descendant {
            return Ok(true);
        }
        self.repo
            .graph_descendant_of(descendant.oid(), ancestor.oid())
            .map_err(|e| from_git(&e))
    }

    /// The merge base of two commits (base of the three-way record merge, M4.2b).
    pub fn merge_base(&self, a: &CommitId, b: &CommitId) -> Result<Option<CommitId>, SyncError> {
        self.require_commit(a)?;
        self.require_commit(b)?;
        match self.repo.merge_base(a.oid(), b.oid()) {
            Ok(oid) => Ok(Some(CommitId::from_oid(oid))),
            Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
            Err(e) => Err(from_git(&e)),
        }
    }

    /// Reads a commit through the fetch barriers ([`crate::inspect`]). Asset blobs already
    /// hashed (by any earlier operation on this working copy) are not hashed again.
    pub fn inspect(&self, commit: &CommitId) -> Result<Inspection, SyncError> {
        let inspection = inspect_commit(&self.repo, commit, self.band_id, &self.hashes);
        self.hashes.save();
        inspection
    }

    /// How many asset blobs this handle hashed (SHA-256) from the object store; blobs found
    /// in the asset hash cache are not counted (diagnostics).
    #[must_use]
    pub fn asset_hashes_computed(&self) -> u64 {
        self.hashes.computed()
    }

    /// Moves the local branch from `expected` to `new` (compare-and-swap; fast-forward
    /// adoption of a remote head, M4.2b). `new` must exist locally.
    pub fn set_local_head(
        &self,
        expected: Option<&CommitId>,
        new: &CommitId,
    ) -> Result<(), SyncError> {
        self.require_commit(new)?;
        self.cas_ref(LOCAL_REF, expected, new, "cs-sync: set local head")
    }

    fn cas_ref(
        &self,
        name: &str,
        expected: Option<&CommitId>,
        new: &CommitId,
        log: &str,
    ) -> Result<(), SyncError> {
        let result = match expected {
            None => self.repo.reference(name, new.oid(), false, log).map(|_| ()),
            Some(e) => self
                .repo
                .reference_matching(name, new.oid(), true, e.oid(), log)
                .map(|_| ()),
        };
        result.map_err(|e| match e.code() {
            git2::ErrorCode::Exists | git2::ErrorCode::Modified | git2::ErrorCode::NotFound => {
                SyncError::LocalHeadMoved {
                    expected: expected.cloned(),
                    found: self.read_ref(name).ok().flatten(),
                }
            }
            _ => from_git(&e),
        })
    }

    /// Takes the per-band sync lock ([`crate::SyncLock`]); [`SyncError::Busy`] if another
    /// sync of this library runs.
    pub fn try_lock(&self) -> Result<crate::SyncLock, SyncError> {
        crate::SyncLock::try_acquire(&self.git_dir)
    }

    /// Changes the state file (read, change, atomic write).
    pub(crate) fn update_state(&self, f: impl FnOnce(&mut SyncState)) -> Result<(), SyncError> {
        let mut st = self.state()?;
        let before = st.clone();
        f(&mut st);
        if st != before {
            state::write(&self.git_dir, &st)?;
        }
        Ok(())
    }

    /// The bytes of `asset` in `commit`'s tree, checked against hash and size.
    pub fn asset_bytes(&self, commit: &CommitId, asset: &AssetFile) -> Result<Vec<u8>, SyncError> {
        let tree = self
            .require_commit(commit)?
            .tree()
            .map_err(|e| from_git(&e))?;
        let entry = tree.get_path(Path::new(&asset.path)).map_err(|_| {
            SyncError::InvalidCommit(format!("asset {} is not in {commit}", asset.path))
        })?;
        let blob = self.repo.find_blob(entry.id()).map_err(|e| from_git(&e))?;
        let bytes = blob.content();
        let size_ok =
            bytes.len() as u64 == asset.size_bytes && bytes.len() as u64 <= MAX_ASSET_BYTES;
        let hash_ok = size_ok
            && match self.hashes.get(entry.id()) {
                Some(sha) => sha == asset.hash.as_str(),
                None => {
                    let sha = sha256_hex(bytes);
                    self.hashes.insert(entry.id(), &sha);
                    sha == asset.hash.as_str()
                }
            };
        if !hash_ok {
            return Err(SyncError::InvalidCommit(format!(
                "asset bytes do not match {} (hash or size)",
                asset.path
            )));
        }
        Ok(bytes.to_vec())
    }

    /// Author name and time (Unix seconds) of a commit, for "removed by <member>".
    pub fn commit_author(&self, commit: &CommitId) -> Result<(String, i64), SyncError> {
        let c = self.require_commit(commit)?;
        let a = c.author();
        Ok((
            String::from_utf8_lossy(a.name_bytes()).into_owned(),
            a.when().seconds(),
        ))
    }

    /// Author name, author address and time (Unix seconds) of a commit ("Review changes":
    /// who made a version, and whether it was this member).
    pub fn commit_signature(&self, commit: &CommitId) -> Result<(String, String, i64), SyncError> {
        let c = self.require_commit(commit)?;
        let a = c.author();
        Ok((
            String::from_utf8_lossy(a.name_bytes()).into_owned(),
            String::from_utf8_lossy(a.email_bytes()).into_owned(),
            a.when().seconds(),
        ))
    }

    /// Records `head` as the accepted remote head: tracking ref first, then the state file
    /// (a crash in between leaves the state at an ancestor – still consistent).
    pub(crate) fn accept_remote(&self, head: Option<&CommitId>) -> Result<(), SyncError> {
        match head {
            Some(h) => {
                self.repo
                    .reference(TRACKING_REF, h.oid(), true, "cs-sync: accept remote head")
                    .map_err(|e| from_git(&e))?;
            }
            None => self.delete_ref(TRACKING_REF)?,
        }
        let mut st = self.state()?;
        if st.last_seen_remote().as_ref() != head {
            st.set_last_seen_remote(head);
            state::write(&self.git_dir, &st)?;
        }
        Ok(())
    }

    /// The remote for one network operation. Refuses if the Git configuration (any level,
    /// `url.*.insteadOf` / `pushInsteadOf`) would rewrite the address.
    pub(crate) fn network_remote(&self) -> Result<git2::Remote<'_>, SyncError> {
        let r = self
            .repo
            .remote_anonymous(self.remote.as_str())
            .map_err(|e| from_git(&e))?;
        if r.url().ok() != Some(self.remote.as_str()) || !matches!(r.pushurl(), Ok(None)) {
            return Err(SyncError::RemoteUrlRewritten);
        }
        Ok(r)
    }

    /// Commits the complete file set of an export (ADR-0011: the app writes the files; Git
    /// only records them). The tree is exactly `files`' text files plus its assets, plus every
    /// asset file of the local head that the export does not list (asset files are never
    /// deleted). Asset bytes come from `assets` (e.g. a `DirAssetSource` on the working copy's
    /// `assets/` folder) and are checked against their hash and size; an asset already in the
    /// local head is reused.
    ///
    /// No commit when the tree equals the local head's (and no merge parent is given).
    pub fn commit_export(
        &self,
        files: &ExportFiles,
        assets: &dyn AssetSource,
        meta: &CommitMeta,
    ) -> Result<CommitOutcome, SyncError> {
        meta.validate()?;
        if files.band_id() != self.band_id {
            return Err(SyncError::InvalidCommit(format!(
                "the export belongs to band {}, this library to {}",
                files.band_id(),
                self.band_id
            )));
        }
        let parent = self.local_head()?;
        let parent_tree = match &parent {
            Some(p) => Some(self.require_commit(p)?.tree().map_err(|e| from_git(&e))?),
            None => None,
        };
        // A merge commit keeps the assets of both parents and reuses the merged-in side's
        // asset blobs (M4.2b).
        let merge_tree = match &meta.merge_parent {
            Some(m) => Some(self.require_commit(m)?.tree().map_err(|e| from_git(&e))?),
            None => None,
        };
        let mut entries: BTreeMap<String, Oid> = BTreeMap::new();
        for (path, bytes) in files.files() {
            let oid = self.repo.blob(bytes).map_err(|e| from_git(&e))?;
            entries.insert(path.clone(), oid);
        }
        for asset in files.assets() {
            let oid = match self.asset_blob(parent_tree.as_ref(), asset, assets) {
                Ok(oid) => oid,
                Err(e) => match merge_tree.as_ref() {
                    Some(mt) => self.asset_blob(Some(mt), asset, &NoAssets).map_err(|_| e)?,
                    None => return Err(e),
                },
            };
            entries.insert(asset.path.clone(), oid);
        }
        for tree in parent_tree.iter().chain(merge_tree.iter()) {
            for (path, oid) in existing_assets(&self.repo, tree)? {
                entries.entry(path).or_insert(oid);
            }
        }
        let tree = build_tree(&self.repo, &entries)?;
        self.hashes.save();
        self.finish_commit(parent.as_ref(), tree, meta)
    }

    /// Commits the local head's tree plus `assets` (batched asset upload, ADR-0019 §2.2:
    /// assets first, records later). Existing asset files are kept as they are.
    pub fn commit_assets(
        &self,
        assets: &[AssetFile],
        source: &dyn AssetSource,
        meta: &CommitMeta,
    ) -> Result<CommitOutcome, SyncError> {
        meta.validate()?;
        let parent = self.local_head()?;
        let parent_tree = match &parent {
            Some(p) => Some(self.require_commit(p)?.tree().map_err(|e| from_git(&e))?),
            None => None,
        };
        let assets_tree = match parent_tree.as_ref().and_then(|t| t.get_name(ASSETS_FOLDER)) {
            Some(e) if e.filemode() == MODE_TREE => {
                Some(self.repo.find_tree(e.id()).map_err(|e| from_git(&e))?)
            }
            _ => None,
        };
        let mut tb = self
            .repo
            .treebuilder(assets_tree.as_ref())
            .map_err(|e| from_git(&e))?;
        for asset in assets {
            if self.band_asset_path_ok(asset).is_err() {
                return Err(SyncError::InvalidCommit(format!(
                    "not an asset path: {}",
                    asset.path
                )));
            }
            if tb
                .get(&asset.file_name)
                .map_err(|e| from_git(&e))?
                .is_some()
            {
                continue;
            }
            let oid = self.asset_blob(parent_tree.as_ref(), asset, source)?;
            tb.insert(&asset.file_name, oid, MODE_BLOB)
                .map_err(|e| from_git(&e))?;
        }
        let assets_oid = tb.write().map_err(|e| from_git(&e))?;
        let mut root = self
            .repo
            .treebuilder(parent_tree.as_ref())
            .map_err(|e| from_git(&e))?;
        root.insert(ASSETS_FOLDER, assets_oid, MODE_TREE)
            .map_err(|e| from_git(&e))?;
        let tree = root.write().map_err(|e| from_git(&e))?;
        self.hashes.save();
        self.finish_commit(parent.as_ref(), tree, meta)
    }

    /// Asset files of `commit` whose blob `remote` (`None`: an empty remote) does not have
    /// under the same name, in name order (batched upload, ADR-0019 §2.2).
    pub(crate) fn pending_assets(
        &self,
        commit: &CommitId,
        remote: Option<&CommitId>,
    ) -> Result<Vec<PendingAsset>, SyncError> {
        let tree = self.tree_of(commit)?;
        let have: BTreeMap<String, Oid> = match remote {
            Some(r) => existing_assets(&self.repo, &self.tree_of(r)?)?
                .into_iter()
                .collect(),
            None => BTreeMap::new(),
        };
        let odb = self.repo.odb().map_err(|e| from_git(&e))?;
        let mut out = Vec::new();
        for (path, oid) in existing_assets(&self.repo, &tree)? {
            if have.get(&path) == Some(&oid) {
                continue;
            }
            let (size, _) = odb.read_header(oid).map_err(|e| from_git(&e))?;
            out.push(PendingAsset {
                path,
                oid,
                size: size as u64,
            });
        }
        Ok(out)
    }

    fn tree_of(&self, commit: &CommitId) -> Result<git2::Tree<'_>, SyncError> {
        self.require_commit(commit)?
            .tree()
            .map_err(|e| from_git(&e))
    }

    /// Writes an asset batch commit and points `refs/cs-sync/upload/main` at it (the local
    /// branch does not move). With a `parent` (the remote head) the tree is the parent's tree
    /// plus `batch`: other members see the library unchanged plus asset files without records
    /// (harmless, ADR-0019 §2.2). Without a parent (first upload to an empty remote) it is a
    /// root commit holding the manifest, the band record and the Git files of `records_from`
    /// plus `batch`: a valid band library without songs, so a fetch never fails on it.
    pub(crate) fn batch_commit(
        &self,
        parent: Option<&CommitId>,
        records_from: &CommitId,
        batch: &[PendingAsset],
        meta: &CommitMeta,
    ) -> Result<CommitId, SyncError> {
        meta.validate()?;
        let base_tree = match parent {
            Some(p) => self.tree_of(p)?,
            None => {
                let src = self.tree_of(records_from)?;
                let mut tb = self.repo.treebuilder(None).map_err(|e| from_git(&e))?;
                for name in [MANIFEST_FILE, BAND_FILE, GITIGNORE_FILE, GITATTRIBUTES_FILE] {
                    if let Some(e) = src.get_name(name)
                        && e.filemode() == MODE_BLOB
                    {
                        tb.insert(name, e.id(), MODE_BLOB)
                            .map_err(|e| from_git(&e))?;
                    }
                }
                let oid = tb.write().map_err(|e| from_git(&e))?;
                self.repo.find_tree(oid).map_err(|e| from_git(&e))?
            }
        };
        let tree =
            self.tree_with_assets(&base_tree, batch.iter().map(|a| (a.path.as_str(), a.oid)))?;
        let tree = self.repo.find_tree(tree).map_err(|e| from_git(&e))?;
        let sig = meta.signature()?;
        let parent_commit = parent.map(|p| self.require_commit(p)).transpose()?;
        let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();
        let oid = self
            .repo
            .commit(None, &sig, &sig, &meta.stored_message(), &tree, &parents)
            .map_err(|e| from_git(&e))?;
        self.repo
            .reference(UPLOAD_REF, oid, true, "cs-sync: asset batch")
            .map_err(|e| from_git(&e))?;
        Ok(CommitId::from_oid(oid))
    }

    /// `tree` with `assets` (`assets/<name>` paths) added to its asset folder; existing asset
    /// files stay as they are.
    fn tree_with_assets<'p>(
        &self,
        tree: &git2::Tree<'_>,
        assets: impl Iterator<Item = (&'p str, Oid)>,
    ) -> Result<Oid, SyncError> {
        let assets_tree = match tree.get_name(ASSETS_FOLDER) {
            Some(e) if e.filemode() == MODE_TREE => {
                Some(self.repo.find_tree(e.id()).map_err(|e| from_git(&e))?)
            }
            _ => None,
        };
        let mut tb = self
            .repo
            .treebuilder(assets_tree.as_ref())
            .map_err(|e| from_git(&e))?;
        for (path, oid) in assets {
            let name = path
                .strip_prefix(ASSETS_FOLDER)
                .and_then(|r| r.strip_prefix('/'))
                .ok_or_else(|| SyncError::InvalidCommit(format!("not an asset path: {path}")))?;
            if tb.get(name).map_err(|e| from_git(&e))?.is_none() {
                tb.insert(name, oid, MODE_BLOB).map_err(|e| from_git(&e))?;
            }
        }
        let assets_oid = tb.write().map_err(|e| from_git(&e))?;
        let mut root = self
            .repo
            .treebuilder(Some(tree))
            .map_err(|e| from_git(&e))?;
        root.insert(ASSETS_FOLDER, assets_oid, MODE_TREE)
            .map_err(|e| from_git(&e))?;
        root.write().map_err(|e| from_git(&e))
    }

    /// If everything `remote` has that `head` does not contain is **asset files only** (a
    /// chain of single-parent commits that change nothing but the asset folder, possibly
    /// starting with a root commit holding only the manifest, band record and Git files: the
    /// asset batches of [`crate::push_batched`], also after an interruption), joins it without
    /// a record merge: a merge commit (parents `head`, `remote`) whose tree is `head`'s plus
    /// `remote`'s asset files. The local branch moves to it, and so does the materialized
    /// commit if it was `head` (same records). `None` if `remote` changes anything else (the
    /// caller merges records) or is already contained.
    pub(crate) fn absorb_asset_commits(
        &self,
        head: &CommitId,
        remote: &CommitId,
        meta: &CommitMeta,
    ) -> Result<Option<CommitId>, SyncError> {
        if self.is_ancestor(remote, head)? || !self.asset_only_since(head, remote)? {
            return Ok(None);
        }
        let remote_assets = existing_assets(&self.repo, &self.tree_of(remote)?)?;
        let tree = self.tree_with_assets(
            &self.tree_of(head)?,
            remote_assets.iter().map(|(p, o)| (p.as_str(), *o)),
        )?;
        let mut meta = meta.clone();
        meta.merge_parent = Some(remote.clone());
        let new = self.finish_commit(Some(head), tree, &meta)?.head().clone();
        self.update_state(|st| {
            if st.materialized().as_ref() == Some(head) {
                st.set_materialized(Some(&new));
            }
        })?;
        Ok(Some(new))
    }

    /// Whether every commit of `remote` that `head` does not contain only adds asset files
    /// (see [`LibraryRepo::absorb_asset_commits`]).
    fn asset_only_since(&self, head: &CommitId, remote: &CommitId) -> Result<bool, SyncError> {
        let mut c = self.require_commit(remote)?;
        for _ in 0..MAX_ASSET_ONLY_WALK {
            if self.is_ancestor(&CommitId::from_oid(c.id()), head)? {
                return Ok(true);
            }
            let tree = c.tree().map_err(|e| from_git(&e))?;
            match c.parent_count() {
                0 => return Ok(root_files_only(&tree)),
                1 => {
                    let p = c.parent(0).map_err(|e| from_git(&e))?;
                    let ptree = p.tree().map_err(|e| from_git(&e))?;
                    if non_asset_entries(&tree) != non_asset_entries(&ptree) {
                        return Ok(false);
                    }
                    c = p;
                }
                _ => return Ok(false),
            }
        }
        Ok(false)
    }

    fn band_asset_path_ok(&self, asset: &AssetFile) -> Result<(), ()> {
        let expected = format!("{ASSETS_FOLDER}/{}", asset.file_name);
        let (stem, ext) = asset.file_name.split_once('.').ok_or(())?;
        if asset.path != expected
            || stem != asset.hash.as_str()
            || mime_for_extension(ext).is_none()
        {
            return Err(());
        }
        Ok(())
    }

    /// The blob of an asset: reused from the parent tree (verified once per session), or
    /// written from `source` after checking hash and size.
    fn asset_blob(
        &self,
        parent_tree: Option<&git2::Tree<'_>>,
        asset: &AssetFile,
        source: &dyn AssetSource,
    ) -> Result<Oid, SyncError> {
        if self.band_asset_path_ok(asset).is_err() {
            return Err(SyncError::InvalidCommit(format!(
                "not an asset path: {}",
                asset.path
            )));
        }
        if let Some(entry) = parent_tree.and_then(|t| t.get_path(Path::new(&asset.path)).ok())
            && entry.kind() == Some(ObjectType::Blob)
            && entry.filemode() == MODE_BLOB
        {
            let oid = entry.id();
            let odb = self.repo.odb().map_err(|e| from_git(&e))?;
            let (size, _) = odb.read_header(oid).map_err(|e| from_git(&e))?;
            if size as u64 == asset.size_bytes
                && self.hashes.sha256_of(&self.repo, oid)? == asset.hash.as_str()
            {
                return Ok(oid);
            }
            // A damaged asset in the parent: replaced by the verified bytes below.
        }
        let bytes = source
            .read_asset(asset)
            .map_err(io_err(format!("read asset {}", asset.path)))?;
        if bytes.len() as u64 != asset.size_bytes
            || bytes.len() as u64 > MAX_ASSET_BYTES
            || sha256_hex(&bytes) != asset.hash.as_str()
        {
            return Err(SyncError::InvalidCommit(format!(
                "asset bytes do not match {} (hash or size)",
                asset.path
            )));
        }
        let oid = self.repo.blob(&bytes).map_err(|e| from_git(&e))?;
        self.hashes.insert(oid, asset.hash.as_str());
        Ok(oid)
    }

    fn finish_commit(
        &self,
        parent: Option<&CommitId>,
        tree: Oid,
        meta: &CommitMeta,
    ) -> Result<CommitOutcome, SyncError> {
        let parent_commit = match parent {
            Some(p) => Some(self.require_commit(p)?),
            None => None,
        };
        let merge_parent = match (&meta.merge_parent, parent) {
            (None, _) => None,
            (Some(_), None) => {
                return Err(SyncError::InvalidCommit(
                    "a merge commit needs a local head".into(),
                ));
            }
            (Some(m), Some(p)) => {
                let mc = self.require_commit(m)?;
                if self.is_ancestor(m, p)? {
                    None
                } else {
                    Some(mc)
                }
            }
        };
        if let Some(pc) = &parent_commit
            && merge_parent.is_none()
            && pc.tree_id() == tree
        {
            return Ok(CommitOutcome::Unchanged(CommitId::from_oid(pc.id())));
        }
        let tree = self.repo.find_tree(tree).map_err(|e| from_git(&e))?;
        let sig = meta.signature()?;
        let parents: Vec<&git2::Commit<'_>> =
            parent_commit.iter().chain(merge_parent.iter()).collect();
        let oid = self
            .repo
            .commit(None, &sig, &sig, &meta.stored_message(), &tree, &parents)
            .map_err(|e| from_git(&e))?;
        let new = CommitId::from_oid(oid);
        self.cas_ref(LOCAL_REF, parent, &new, "cs-sync: commit")?;
        Ok(CommitOutcome::Created(new))
    }
}

/// An asset file to upload: `assets/<name>` path, blob, size in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingAsset {
    pub path: String,
    pub oid: Oid,
    pub size: u64,
}

/// The root entries of a tree other than the asset folder: (name, blob/tree ID, mode).
fn non_asset_entries(tree: &git2::Tree<'_>) -> Vec<(Vec<u8>, Oid, i32)> {
    tree.iter()
        .filter(|e| e.name_bytes() != ASSETS_FOLDER.as_bytes())
        .map(|e| (e.name_bytes().to_vec(), e.id(), e.filemode()))
        .collect()
}

/// Whether a root commit's tree holds nothing but the manifest, the band record, the Git
/// files and the asset folder (the first asset batch of an upload).
fn root_files_only(tree: &git2::Tree<'_>) -> bool {
    tree.iter().all(|e| match e.name() {
        Ok(ASSETS_FOLDER) => e.filemode() == MODE_TREE,
        Ok(n) => {
            [MANIFEST_FILE, BAND_FILE, GITIGNORE_FILE, GITATTRIBUTES_FILE].contains(&n)
                && e.filemode() == MODE_BLOB
        }
        Err(_) => false,
    })
}

/// An asset source without assets (the bytes must come from a tree).
struct NoAssets;

impl AssetSource for NoAssets {
    fn read_asset(&self, asset: &AssetFile) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("no bytes for asset {}", asset.hash),
        ))
    }
}

/// Asset files (`assets/<hash>.<ext>`, regular blobs) of a tree.
fn existing_assets(
    repo: &Repository,
    tree: &git2::Tree<'_>,
) -> Result<Vec<(String, Oid)>, SyncError> {
    let Some(entry) = tree.get_name(ASSETS_FOLDER) else {
        return Ok(Vec::new());
    };
    if entry.filemode() != MODE_TREE {
        return Ok(Vec::new());
    }
    let sub = repo.find_tree(entry.id()).map_err(|e| from_git(&e))?;
    let mut out = Vec::new();
    for e in &sub {
        let Ok(name) = e.name() else { continue };
        let valid = name.split_once('.').is_some_and(|(stem, ext)| {
            AssetHash::from_str(stem).is_ok() && mime_for_extension(ext).is_some()
        });
        if valid && e.filemode() == MODE_BLOB {
            out.push((format!("{ASSETS_FOLDER}/{name}"), e.id()));
        }
    }
    Ok(out)
}

enum Node {
    Blob(Oid),
    Dir(BTreeMap<String, Node>),
}

/// Writes a tree from `/`-separated paths (all regular files, mode 100644).
fn build_tree(repo: &Repository, entries: &BTreeMap<String, Oid>) -> Result<Oid, SyncError> {
    let mut root: BTreeMap<String, Node> = BTreeMap::new();
    for (path, oid) in entries {
        let parts: Vec<&str> = path.split('/').collect();
        let (file, dirs) = parts
            .split_last()
            .ok_or_else(|| SyncError::InvalidCommit("empty path".into()))?;
        let mut level = &mut root;
        for d in dirs {
            let node = level
                .entry((*d).to_owned())
                .or_insert_with(|| Node::Dir(BTreeMap::new()));
            level = match node {
                Node::Dir(m) => m,
                Node::Blob(_) => {
                    return Err(SyncError::InvalidCommit(format!(
                        "{path}: a parent is a file"
                    )));
                }
            };
        }
        if level.insert((*file).to_owned(), Node::Blob(*oid)).is_some() {
            return Err(SyncError::InvalidCommit(format!("{path}: duplicate path")));
        }
    }
    write_dir(repo, &root)
}

fn write_dir(repo: &Repository, dir: &BTreeMap<String, Node>) -> Result<Oid, SyncError> {
    let mut tb = repo.treebuilder(None).map_err(|e| from_git(&e))?;
    for (name, node) in dir {
        let (oid, mode) = match node {
            Node::Blob(oid) => (*oid, MODE_BLOB),
            Node::Dir(sub) => (write_dir(repo, sub)?, MODE_TREE),
        };
        tb.insert(name, oid, mode).map_err(|e| from_git(&e))?;
    }
    tb.write().map_err(|e| from_git(&e))
}
