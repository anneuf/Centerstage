//! Fetch barriers (ADR-0011 "Safety barriers", threat T5): reading a commit's tree as untrusted
//! input.
//!
//! libgit2 does no fsck on fetch, so this is the barrier. Nothing here writes a file or runs
//! anything; the tree is only read from the object store:
//!
//! 1. **Tree walk** (here): only regular blobs (`100644`; `100755` is read like a regular
//!    file, the app always writes `100644`) and trees are looked at. Symlinks (`120000`) and
//!    submodules (`160000`) are reported and never read. Entry names that are unsafe on any
//!    platform (`..`, `.git` and its NTFS/8.3 aliases, Windows device names such as `CON` or
//!    `com1.json`, reserved characters, trailing dots/spaces) are reported and never read.
//!    Folders outside the layout are not descended. Sizes are checked from the object header
//!    before a blob is loaded; the number of entries and the total record bytes are bounded.
//! 2. **Layout, ID/file-name rules, record validation, integrity** – delegated to
//!    `cs_repo_format::import_files` (the same reader as a folder import), so the rules exist
//!    once.
//! 3. **Asset files** are verified here one at a time (size from the header, SHA-256 of the
//!    bytes against the name) instead of handing every asset to `import_files` at once, so
//!    memory stays bounded by one asset (50 MiB) instead of the whole library. The results
//!    use `cs_repo_format`'s issue kinds and rules (missing, size/hash mismatch, too large,
//!    orphan). A blob hashed once is not hashed again: the SHA-256 is remembered by blob ID
//!    in the asset hash cache (`crate::asset_cache`).

use std::collections::BTreeMap;
use std::str::FromStr;

use cs_domain::asset::{AssetHash, AssetMime};
use cs_domain::id::BandId;
use cs_repo_format::layout::{
    ASSETS_FOLDER, BAND_FILE, GITATTRIBUTES_FILE, GITIGNORE_FILE, MANIFEST_FILE, mime_for_extension,
};
use cs_repo_format::limits::{MAX_ASSET_BYTES, MAX_ENTRIES, MAX_RECORD_BYTES};
use cs_repo_format::{ImportIssue, ImportOutcome, ImportedAsset, IssueKind, import_files};

use crate::asset_cache::AssetHashCache;
use crate::error::from_git;
use crate::{CommitId, SyncError};

/// Largest total size of the record files of one commit that is loaded for validation
/// (256 MiB; a large band library has a few MiB of records). Bounds memory for a hostile tree.
pub const MAX_TOTAL_RECORD_BYTES: u64 = 256 * 1024 * 1024;

/// Top-level record folders (pre-filter only; `cs_repo_format` classifies every path).
const RECORD_FOLDERS: [&str; 8] = [
    "members",
    "songs",
    "arrangements",
    "sets",
    "shows",
    "asset-meta",
    "pages",
    "personal-content",
];
/// Record folders with a parent-ID level.
const NESTED_FOLDERS: [&str; 2] = ["pages", "personal-content"];

const MODE_TREE: i32 = 0o040_000;
const MODE_BLOB: i32 = 0o100_644;
const MODE_BLOB_EXEC: i32 = 0o100_755;
const MODE_LINK: i32 = 0o120_000;

/// A commit's content after the fetch barriers.
#[derive(Debug, Clone)]
pub struct Inspection {
    /// The inspected commit.
    pub commit: CommitId,
    /// What `cs_repo_format` read from the tree, with the tree-level and asset issues merged
    /// into `outcome.issues` (sorted by path) and the verified assets in `outcome.assets`.
    pub outcome: ImportOutcome,
}

impl Inspection {
    /// Whether the content may be merged and written back (no blocking issue, readable
    /// format version). Otherwise the band library is read-only for this app (ADR-0011).
    #[must_use]
    pub fn is_writable(&self) -> bool {
        self.outcome.is_writable()
    }
}

/// Why an entry name is unsafe on some platform, if it is.
pub(crate) fn unsafe_name(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("empty name");
    }
    if name == "." || name == ".." {
        return Some("'.' or '..'");
    }
    if name
        .chars()
        .any(|c| c.is_control() || "/\\:<>\"|?*".contains(c))
    {
        return Some("reserved character in name");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Some("trailing dot or space (Windows)");
    }
    let lower = name.to_ascii_lowercase();
    if lower == ".git" || lower == "git~1" {
        return Some("Git directory name");
    }
    let stem = lower.split('.').next().unwrap_or("").trim_end();
    let device = matches!(stem, "con" | "prn" | "aux" | "nul" | "conin$" | "conout$")
        || ((stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit())
        || ((stem.starts_with("com") || stem.starts_with("lpt"))
            && matches!(&stem[3..], "¹" | "²" | "³"));
    if device {
        return Some("Windows device name");
    }
    None
}

struct AssetCandidate {
    path: String,
    hash: AssetHash,
    mime: AssetMime,
    oid: git2::Oid,
    size: u64,
}

#[derive(Default)]
struct Walk {
    files: BTreeMap<String, Vec<u8>>,
    /// Real sizes of record blobs over the limit (loaded as placeholders).
    oversized: BTreeMap<String, u64>,
    assets: Vec<AssetCandidate>,
    issues: Vec<ImportIssue>,
    entries: usize,
    record_bytes: u64,
}

impl Walk {
    fn issue(&mut self, path: String, kind: IssueKind) {
        self.issues.push(ImportIssue { path, kind });
    }
}

fn too_large(commit: &CommitId, reason: String) -> SyncError {
    SyncError::RemoteTooLarge {
        commit: commit.clone(),
        reason,
    }
}

/// Reads `commit` through the barriers. Fatal problems (unreadable manifest/band record, other
/// band, too many entries, too much record data) are errors; everything else is an issue.
pub(crate) fn inspect_commit(
    repo: &git2::Repository,
    commit: &CommitId,
    expected_band: BandId,
    cache: &AssetHashCache,
) -> Result<Inspection, SyncError> {
    let c = repo
        .find_commit(commit.oid())
        .map_err(|_| SyncError::UnknownCommit(commit.clone()))?;
    let tree = c.tree().map_err(|e| from_git(&e))?;
    let odb = repo.odb().map_err(|e| from_git(&e))?;
    let mut walk = Walk::default();
    walk_tree(repo, &odb, &tree, "", 0, commit, &mut walk)?;

    let Walk {
        files,
        oversized,
        assets,
        issues: tree_issues,
        ..
    } = walk;
    let mut outcome = import_files(&files, Some(expected_band)).map_err(|reason| {
        SyncError::RemoteContentRejected {
            commit: commit.clone(),
            reason,
        }
    })?;
    for issue in &mut outcome.issues {
        if let (IssueKind::TooLarge { actual, .. }, Some(real)) =
            (&mut issue.kind, oversized.get(&issue.path))
        {
            *actual = *real;
        }
    }
    outcome.issues.extend(tree_issues);
    verify_assets(repo, cache, &mut outcome, assets)?;
    outcome.issues.sort_by(|a, b| a.path.cmp(&b.path));
    outcome.assets.sort_by(|a, b| a.hash.cmp(&b.hash));
    Ok(Inspection {
        commit: commit.clone(),
        outcome,
    })
}

fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    }
}

#[allow(clippy::too_many_lines)]
fn walk_tree(
    repo: &git2::Repository,
    odb: &git2::Odb<'_>,
    tree: &git2::Tree<'_>,
    prefix: &str,
    depth: usize,
    commit: &CommitId,
    w: &mut Walk,
) -> Result<(), SyncError> {
    let top = prefix.split('/').next().unwrap_or("");
    for entry in tree {
        w.entries += 1;
        if w.entries > MAX_ENTRIES {
            return Err(too_large(
                commit,
                format!("more than {MAX_ENTRIES} tree entries"),
            ));
        }
        let Ok(name) = entry.name() else {
            let lossy = String::from_utf8_lossy(entry.name_bytes()).into_owned();
            w.issue(join(prefix, &lossy), IssueKind::InvalidName);
            continue;
        };
        let path = join(prefix, name);
        if let Some(why) = unsafe_name(name) {
            w.issue(path, IssueKind::UnsafePath(why));
            continue;
        }
        let mode = entry.filemode();
        match mode {
            MODE_TREE => {
                let descend = match depth {
                    0 => RECORD_FOLDERS.contains(&name) || name == ASSETS_FOLDER,
                    1 => NESTED_FOLDERS.contains(&top),
                    _ => false,
                };
                if !descend {
                    w.issue(path, IssueKind::OutsideLayout);
                    continue;
                }
                let sub = repo.find_tree(entry.id()).map_err(|e| from_git(&e))?;
                walk_tree(repo, odb, &sub, &path, depth + 1, commit, w)?;
            }
            MODE_BLOB | MODE_BLOB_EXEC => {
                let (size, _) = odb.read_header(entry.id()).map_err(|e| from_git(&e))?;
                let size = size as u64;
                if depth == 0 {
                    if ![MANIFEST_FILE, BAND_FILE, GITIGNORE_FILE, GITATTRIBUTES_FILE]
                        .contains(&name)
                    {
                        w.issue(path, IssueKind::OutsideLayout);
                        continue;
                    }
                } else if top == ASSETS_FOLDER {
                    let parsed = name.split_once('.').and_then(|(stem, ext)| {
                        Some((AssetHash::from_str(stem).ok()?, mime_for_extension(ext)?))
                    });
                    match parsed {
                        Some((hash, mime)) => w.assets.push(AssetCandidate {
                            path,
                            hash,
                            mime,
                            oid: entry.id(),
                            size,
                        }),
                        None => w.issue(path, IssueKind::InvalidName),
                    }
                    continue;
                }
                let bytes = if size > MAX_RECORD_BYTES {
                    // Never loaded: a placeholder one byte over the limit lets the reader
                    // classify the path and report it as too large (real size patched in).
                    w.oversized.insert(path.clone(), size);
                    vec![0; usize::try_from(MAX_RECORD_BYTES + 1).unwrap_or(usize::MAX)]
                } else {
                    repo.find_blob(entry.id())
                        .map_err(|e| from_git(&e))?
                        .content()
                        .to_vec()
                };
                w.record_bytes += bytes.len() as u64;
                if w.record_bytes > MAX_TOTAL_RECORD_BYTES {
                    return Err(too_large(
                        commit,
                        format!("more than {MAX_TOTAL_RECORD_BYTES} bytes of record files"),
                    ));
                }
                w.files.insert(path, bytes);
            }
            MODE_LINK => w.issue(path, IssueKind::Symlink),
            _ => w.issue(path, IssueKind::SpecialFile),
        }
    }
    Ok(())
}

/// Matches asset records with asset files like `cs_repo_format`'s reader, verifying one file
/// at a time.
fn verify_assets(
    repo: &git2::Repository,
    cache: &AssetHashCache,
    outcome: &mut ImportOutcome,
    candidates: Vec<AssetCandidate>,
) -> Result<(), SyncError> {
    let mut used = vec![false; candidates.len()];
    let records: Vec<_> = outcome
        .data
        .library
        .assets
        .iter()
        .map(|a| (a.hash.clone(), a.mime, a.size_bytes, a.file_name()))
        .collect();
    for (hash, mime, expected_size, file_name) in records {
        let Some(i) = candidates
            .iter()
            .position(|c| c.hash == hash && c.mime == mime)
        else {
            // `import_files` saw no asset files and already reported this record as
            // `MissingAssetFile`: correct, the file is not in the tree.
            continue;
        };
        used[i] = true;
        let c = &candidates[i];
        // The file exists: drop the reader's "missing" report for this record.
        let meta_path = format!("asset-meta/{hash}.json");
        outcome
            .issues
            .retain(|is| !(is.path == meta_path && is.kind == IssueKind::MissingAssetFile));
        debug_assert_eq!(c.path, format!("{ASSETS_FOLDER}/{file_name}"));
        let mut issue = |kind| {
            outcome.issues.push(ImportIssue {
                path: c.path.clone(),
                kind,
            });
        };
        if c.size > MAX_ASSET_BYTES {
            issue(IssueKind::TooLarge {
                limit: MAX_ASSET_BYTES,
                actual: c.size,
            });
            continue;
        }
        if c.size != expected_size {
            issue(IssueKind::AssetSizeMismatch {
                expected: expected_size,
                actual: c.size,
            });
            continue;
        }
        let actual = cache.sha256_of(repo, c.oid)?;
        if actual == hash.as_str() {
            outcome.assets.push(ImportedAsset {
                hash: hash.clone(),
                path: c.path.clone(),
                size_bytes: c.size,
            });
        } else {
            issue(IssueKind::AssetHashMismatch { actual });
        }
    }
    for (c, used) in candidates.iter().zip(used) {
        if !used {
            outcome.issues.push(ImportIssue {
                path: c.path.clone(),
                kind: IssueKind::OrphanAssetFile,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::unsafe_name;

    #[test]
    fn unsafe_names() {
        for bad in [
            "",
            ".",
            "..",
            ".git",
            ".GIT",
            "GIT~1",
            "con",
            "CON.json",
            "nul.txt",
            "Aux",
            "com1.json",
            "LPT9",
            "com¹",
            "conin$",
            "a:b",
            "a\\b",
            "a*b",
            "a?b",
            "a\"b",
            "a|b",
            "a<b",
            "x.",
            "x ",
            ".git.",
            "a\u{1}b",
        ] {
            assert!(unsafe_name(bad).is_some(), "{bad:?}");
        }
        for ok in [
            ".gitignore",
            ".gitattributes",
            "songs",
            "0193c3f0-0000-7000-8000-000000000001.json",
            "console.json",
            "com10",
            "lpt",
            "manifest.json",
        ] {
            assert!(unsafe_name(ok).is_none(), "{ok:?}");
        }
    }
}
