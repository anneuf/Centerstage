//! Asset hash cache: Git blob ID → SHA-256 of the blob's bytes (ADR-0019 §2.2, M4.2c).
//!
//! Every inspection verifies each asset file against the SHA-256 in its name, and a sync
//! inspects several commits (materialized, head, merge base, remote). Hashing a 230 MB library
//! several times per sync is wasted work: a blob ID is the SHA-1 of the blob's content
//! (libgit2 uses collision-detecting SHA-1), so the SHA-256 of a blob never changes and can be
//! remembered by its ID.
//!
//! The cache lives in `.git/centerstage-asset-hashes` (device-local, never part of the band
//! repository): one `<blob id> <sha256>` line per asset blob, sorted, LF. It is only a cache:
//! an unreadable or damaged file (or line) is ignored and the hashes are computed again;
//! failing to write it never fails an operation. Written atomically like the state file.
//! Anyone able to change this file can change the object store as well, so trusting it adds
//! no new attack surface.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use cs_repo_format::sha256_hex;
use git2::Oid;

use crate::SyncError;
use crate::error::from_git;

/// File name inside the clone's `.git/` directory.
pub const CACHE_FILE: &str = "centerstage-asset-hashes";
/// Largest cache file read (≈ 106 bytes per asset: about 300 000 assets).
const MAX_CACHE_BYTES: u64 = 32 * 1024 * 1024;

/// The cache of one working copy (loaded at open, saved after operations that added entries).
#[derive(Debug)]
pub(crate) struct AssetHashCache {
    git_dir: PathBuf,
    map: RefCell<BTreeMap<Oid, String>>,
    dirty: Cell<bool>,
    /// SHA-256 computations done by this instance (diagnostics and tests).
    computed: Cell<u64>,
}

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl AssetHashCache {
    /// Loads the cache of `git_dir`; a missing, oversized or unreadable file gives an empty
    /// cache, damaged lines are skipped.
    pub(crate) fn load(git_dir: &Path) -> Self {
        let mut map = BTreeMap::new();
        let path = git_dir.join(CACHE_FILE);
        let text = fs::symlink_metadata(&path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_CACHE_BYTES)
            .and_then(|_| fs::read_to_string(&path).ok())
            .unwrap_or_default();
        for line in text.lines() {
            let Some((oid, sha)) = line.split_once(' ') else {
                continue;
            };
            if !is_lower_hex(oid, 40) || !is_lower_hex(sha, 64) {
                continue;
            }
            if let Ok(oid) = Oid::from_str(oid) {
                map.insert(oid, sha.to_owned());
            }
        }
        Self {
            git_dir: git_dir.to_path_buf(),
            map: RefCell::new(map),
            dirty: Cell::new(false),
            computed: Cell::new(0),
        }
    }

    /// The cached SHA-256 of blob `oid`.
    pub(crate) fn get(&self, oid: Oid) -> Option<String> {
        self.map.borrow().get(&oid).cloned()
    }

    /// Records the SHA-256 of blob `oid` (computed by the caller from the blob's bytes).
    pub(crate) fn insert(&self, oid: Oid, sha256: &str) {
        let mut map = self.map.borrow_mut();
        if map.get(&oid).map(String::as_str) != Some(sha256) {
            map.insert(oid, sha256.to_owned());
            self.dirty.set(true);
        }
    }

    /// The SHA-256 of blob `oid`: from the cache, or computed from the object store (one blob
    /// in memory at a time) and cached.
    pub(crate) fn sha256_of(&self, repo: &git2::Repository, oid: Oid) -> Result<String, SyncError> {
        if let Some(sha) = self.get(oid) {
            return Ok(sha);
        }
        let blob = repo.find_blob(oid).map_err(|e| from_git(&e))?;
        let sha = sha256_hex(blob.content());
        drop(blob);
        self.computed.set(self.computed.get() + 1);
        self.insert(oid, &sha);
        Ok(sha)
    }

    /// Number of SHA-256 computations of blobs from the object store by this instance.
    pub(crate) fn computed(&self) -> u64 {
        self.computed.get()
    }

    /// Writes the cache if entries were added. Best effort: a failure leaves the old file
    /// (the hashes are computed again next time).
    pub(crate) fn save(&self) {
        if !self.dirty.get() {
            return;
        }
        let mut text = String::new();
        for (oid, sha) in self.map.borrow().iter() {
            text.push_str(&oid.to_string());
            text.push(' ');
            text.push_str(sha);
            text.push('\n');
        }
        if crate::state::atomic_write(&self.git_dir, CACHE_FILE, text.as_bytes()).is_ok() {
            self.dirty.set(false);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn round_trip_tolerates_damage_and_skips_known_blobs() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init_bare(dir.path().join("r.git")).unwrap();
        let git_dir = repo.path().to_path_buf();
        let oid = repo.blob(b"synthetic asset bytes").unwrap();
        let sha = sha256_hex(b"synthetic asset bytes");

        let c = AssetHashCache::load(&git_dir);
        assert_eq!(c.sha256_of(&repo, oid).unwrap(), sha);
        assert_eq!(c.sha256_of(&repo, oid).unwrap(), sha);
        assert_eq!(c.computed(), 1, "second lookup comes from the cache");
        c.save();
        let text = fs::read_to_string(git_dir.join(CACHE_FILE)).unwrap();
        assert_eq!(text, format!("{oid} {sha}\n"));

        let reloaded = AssetHashCache::load(&git_dir);
        assert_eq!(reloaded.sha256_of(&repo, oid).unwrap(), sha);
        assert_eq!(reloaded.computed(), 0, "persisted across instances");

        // Damaged lines are skipped, good ones kept.
        fs::write(
            git_dir.join(CACHE_FILE),
            format!("garbage\n{oid} {sha}\nABC {sha}\n{oid} xyz\n"),
        )
        .unwrap();
        let c = AssetHashCache::load(&git_dir);
        assert_eq!(c.get(oid), Some(sha.clone()));
        assert_eq!(c.map.borrow().len(), 1);
        // Not a file → empty cache.
        fs::remove_file(git_dir.join(CACHE_FILE)).unwrap();
        fs::create_dir(git_dir.join(CACHE_FILE)).unwrap();
        let c = AssetHashCache::load(&git_dir);
        assert!(c.get(oid).is_none());
        c.insert(oid, &sha);
        c.save(); // cannot write over a directory: ignored
        assert!(c.dirty.get());
    }
}
