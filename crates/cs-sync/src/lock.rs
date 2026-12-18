//! The per-band sync lock (ADR-0011 "sync lock", ADR-0019 §4.1 "per band, serialized").
//!
//! An OS file lock (`File::try_lock`: `LockFileEx` on Windows, `flock` on Unix) on
//! `.git/centerstage-sync.lock`. It serializes syncs of one band library across threads and
//! processes and is released by the OS when the holder exits or is killed, so a crashed sync
//! never leaves a stale lock behind. The file's content is irrelevant and never read.
//!
//! # Stale libgit2 lock files
//!
//! libgit2 updates a ref by creating `<ref>.lock` exclusively, writing it and renaming it over
//! the ref; `FETCH_HEAD`, `packed-refs` and reflog rewrites work the same way. A sync killed
//! inside that window leaves the `.lock` file behind, and every later update of that ref fails
//! ("failed to lock file … for writing"): the band could never sync again. Only cs-sync writes
//! to a library clone, and it writes only while holding this lock, so once the lock is taken
//! such files belong to a dead writer and are removed ([`remove_stale_git_locks`]).

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use crate::SyncError;
use crate::error::io_err;

/// Lock file name inside the clone's `.git/` directory.
pub const LOCK_FILE: &str = "centerstage-sync.lock";

/// Held while a sync of one band library runs; released on drop.
#[derive(Debug)]
pub struct SyncLock {
    file: File,
}

impl SyncLock {
    /// Takes the lock of the library whose `.git` directory is `git_dir`, or returns
    /// [`SyncError::Busy`] at once if another sync holds it. Removes libgit2 lock files left
    /// by a killed sync (module docs).
    pub fn try_acquire(git_dir: &Path) -> Result<Self, SyncError> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(git_dir.join(LOCK_FILE))
            .map_err(io_err("open the sync lock"))?;
        match file.try_lock() {
            Ok(()) => {
                let lock = Self { file };
                remove_stale_git_locks(git_dir);
                Ok(lock)
            }
            Err(TryLockError::WouldBlock) => Err(SyncError::Busy),
            Err(TryLockError::Error(e)) => Err(io_err("take the sync lock")(e)),
        }
    }
}

/// Removes libgit2 lock files (`*.lock`: regular files only, symlinks are not followed) in
/// `git_dir` itself (except [`LOCK_FILE`]) and below `refs/` and `logs/`. Call only while
/// holding the [`SyncLock`]. Returns the removed paths. A file that cannot be removed is left;
/// the libgit2 operation that needs it then reports the error.
pub(crate) fn remove_stale_git_locks(git_dir: &Path) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    remove_locks_in(git_dir, false, &mut removed);
    for sub in ["refs", "logs"] {
        let dir = git_dir.join(sub);
        if fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            remove_locks_in(&dir, true, &mut removed);
        }
    }
    removed
}

fn remove_locks_in(dir: &Path, recurse: bool, removed: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            if recurse {
                remove_locks_in(&path, true, removed);
            }
        } else if kind.is_file()
            && entry.file_name() != LOCK_FILE
            && path.extension().is_some_and(|e| e == "lock")
            && fs::remove_file(&path).is_ok()
        {
            removed.push(path);
        }
    }
}

impl Drop for SyncLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn second_holder_is_refused_until_the_first_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let first = SyncLock::try_acquire(dir.path()).unwrap();
        assert!(matches!(
            SyncLock::try_acquire(dir.path()),
            Err(SyncError::Busy)
        ));
        drop(first);
        let _again = SyncLock::try_acquire(dir.path()).unwrap();
    }

    #[test]
    fn stale_git_lock_files_are_removed_only_when_the_lock_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let git = dir.path();
        let stale = [
            "refs/heads/main.lock",
            "refs/cs-sync/fetched/main.lock",
            "logs/refs/heads/main.lock",
            "packed-refs.lock",
            "FETCH_HEAD.lock",
        ];
        let keep = ["refs/heads/main", "objects/pack/x.lock", "lockfile", "HEAD"];
        for p in stale.iter().chain(&keep) {
            let p = git.join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "").unwrap();
        }
        fs::create_dir_all(git.join("refs/dir.lock")).unwrap();
        let held = SyncLock::try_acquire(git).unwrap();
        for p in stale {
            assert!(!git.join(p).exists(), "{p} removed");
        }
        for p in keep {
            assert!(git.join(p).exists(), "{p} kept");
        }
        assert!(git.join("refs/dir.lock").is_dir(), "directories are kept");
        assert!(git.join(LOCK_FILE).exists(), "own lock kept");
        // A sync that is refused (Busy) must not touch the running sync's files.
        fs::write(git.join("refs/heads/main.lock"), "in use").unwrap();
        assert!(matches!(SyncLock::try_acquire(git), Err(SyncError::Busy)));
        assert!(git.join("refs/heads/main.lock").exists());
        drop(held);
    }
}
