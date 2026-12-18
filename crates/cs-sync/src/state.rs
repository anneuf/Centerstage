//! The sync state file `.git/centerstage-sync.json` (ADR-0011 "crash recovery").
//!
//! M4.2a records the band and the **last seen remote head** (the remote commit that was last
//! accepted by a fetch or produced by a successful push); remote-rewrite detection compares the
//! remote against it. M4.2b adds the **materialized commit** (the commit whose content the
//! local database holds, apart from edits made since) and the **export point** (the commit
//! holding the local edits up to an outbox `seq`; the outbox is cleared up to it once a pushed
//! commit contains it). Both are optional, so files written by M4.2a read the same. Unknown
//! fields are preserved, so an app that does not know a field never drops it.
//!
//! Written atomically: temp file in `.git/` → fsync → rename → directory fsync (Unix). A power
//! cut leaves either the old or the new file. Device-local: never part of the band repository.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use cs_domain::id::BandId;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CommitId, SyncError};

/// File name inside the clone's `.git/` directory.
pub const STATE_FILE: &str = "centerstage-sync.json";
const FORMAT: &str = "cs-sync-state";
const VERSION: u32 = 1;
/// Largest state file read (it is a few hundred bytes).
const MAX_STATE_BYTES: u64 = 64 * 1024;

/// Contents of the sync state file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncState {
    format: String,
    version: u32,
    band_id: BandId,
    /// Branch of the band library (always `main`).
    branch: String,
    last_seen_remote: Option<String>,
    /// The commit whose content was published to the local database (M4.2b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    materialized: Option<String>,
    /// The commit holding the local edits up to outbox `seq` (M4.2b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    export: Option<ExportPoint>,
    /// Fields written by a newer version of this crate (kept verbatim).
    #[serde(flatten)]
    other: BTreeMap<String, Value>,
}

impl SyncState {
    pub(crate) fn new(band_id: BandId) -> Self {
        Self {
            format: FORMAT.to_owned(),
            version: VERSION,
            band_id,
            branch: crate::BRANCH.to_owned(),
            last_seen_remote: None,
            materialized: None,
            export: None,
            other: BTreeMap::new(),
        }
    }

    /// The band this library belongs to.
    #[must_use]
    pub fn band_id(&self) -> BandId {
        self.band_id
    }

    /// The last remote head accepted by a fetch or produced by a push.
    #[must_use]
    pub fn last_seen_remote(&self) -> Option<CommitId> {
        self.last_seen_remote
            .as_deref()
            .and_then(|s| s.parse().ok())
    }

    pub(crate) fn set_last_seen_remote(&mut self, commit: Option<&CommitId>) {
        self.last_seen_remote = commit.map(ToString::to_string);
    }

    /// The commit whose content the local database holds (apart from later local edits).
    #[must_use]
    pub fn materialized(&self) -> Option<CommitId> {
        self.materialized.as_deref().and_then(|s| s.parse().ok())
    }

    pub(crate) fn set_materialized(&mut self, commit: Option<&CommitId>) {
        self.materialized = commit.map(ToString::to_string);
    }

    /// The last export point: `(commit, outbox seq)`.
    #[must_use]
    pub fn export_point(&self) -> Option<(CommitId, i64)> {
        let e = self.export.as_ref()?;
        Some((e.commit.parse().ok()?, e.seq))
    }

    pub(crate) fn set_export_point(&mut self, point: Option<(&CommitId, i64)>) {
        self.export = point.map(|(c, seq)| ExportPoint {
            commit: c.to_string(),
            seq,
        });
    }
}

/// Local edits up to outbox `seq` are contained in `commit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ExportPoint {
    commit: String,
    seq: i64,
}

fn state_err(path: &Path, reason: impl Into<String>) -> SyncError {
    SyncError::StateFile {
        path: path.to_path_buf(),
        reason: reason.into(),
    }
}

/// Reads the state file; `Ok(None)` if it does not exist.
pub(crate) fn read(git_dir: &Path) -> Result<Option<SyncState>, SyncError> {
    let path = git_dir.join(STATE_FILE);
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(state_err(&path, e.to_string())),
    };
    if !meta.is_file() {
        return Err(state_err(&path, "not a regular file"));
    }
    if meta.len() > MAX_STATE_BYTES {
        return Err(state_err(&path, "file too large"));
    }
    let bytes = fs::read(&path).map_err(|e| state_err(&path, e.to_string()))?;
    let state: SyncState =
        serde_json::from_slice(&bytes).map_err(|e| state_err(&path, e.to_string()))?;
    if state.format != FORMAT {
        return Err(state_err(
            &path,
            format!("unknown format {:?}", state.format),
        ));
    }
    if state.version > VERSION {
        return Err(state_err(
            &path,
            format!(
                "written by a newer app (version {}, this app reads {VERSION})",
                state.version
            ),
        ));
    }
    if state.branch != crate::BRANCH {
        return Err(state_err(
            &path,
            format!("unexpected branch {:?}", state.branch),
        ));
    }
    for (name, value) in [
        ("last_seen_remote", state.last_seen_remote.as_ref()),
        ("materialized", state.materialized.as_ref()),
        ("export", state.export.as_ref().map(|e| &e.commit)),
    ] {
        if let Some(s) = value {
            s.parse::<CommitId>()
                .map_err(|_| state_err(&path, format!("invalid {name}")))?;
        }
    }
    Ok(Some(state))
}

/// Writes the state file atomically.
pub(crate) fn write(git_dir: &Path, state: &SyncState) -> Result<(), SyncError> {
    let path = git_dir.join(STATE_FILE);
    let mut bytes =
        serde_json::to_vec_pretty(state).map_err(|e| state_err(&path, e.to_string()))?;
    bytes.push(b'\n');
    atomic_write(git_dir, STATE_FILE, &bytes).map_err(|e| state_err(&path, e.to_string()))
}

/// Writes `git_dir/file_name` atomically: temp file in `git_dir` → fsync → rename → directory
/// fsync (Unix). Stale temp files of the same name left by a killed writer are removed first.
pub(crate) fn atomic_write(git_dir: &Path, file_name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let path = git_dir.join(file_name);
    remove_stale_temps(git_dir, file_name);
    let tmp = temp_path(git_dir, file_name);
    let result = (|| -> std::io::Result<()> {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &path)?;
        sync_dir(git_dir)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn temp_path(git_dir: &Path, file_name: &str) -> PathBuf {
    git_dir.join(format!(".{file_name}.{}.tmp", std::process::id()))
}

/// Removes temp files left by a writer that was killed between create and rename. Callers
/// hold the library's sync lock (one sync per band at a time, ADR-0019 §4.1).
fn remove_stale_temps(git_dir: &Path, file_name: &str) {
    let prefix = format!(".{file_name}.");
    let Ok(entries) = fs::read_dir(git_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let is_temp = name
            .strip_prefix(&prefix)
            .and_then(|r| r.strip_suffix(".tmp"))
            .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()));
        if is_temp && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn sync_dir(_dir: &Path) -> std::io::Result<()> {
    // Windows has no directory fsync (ADR-0010: rename durability on power loss unproven).
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn band() -> BandId {
        "0193c3f0-0000-7000-8000-000000000001".parse().unwrap()
    }

    #[test]
    fn round_trip_and_missing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()).unwrap(), None);
        let mut s = SyncState::new(band());
        write(dir.path(), &s).unwrap();
        assert_eq!(read(dir.path()).unwrap(), Some(s.clone()));
        let c: CommitId = "0123456789abcdef0123456789abcdef01234567".parse().unwrap();
        s.set_last_seen_remote(Some(&c));
        write(dir.path(), &s).unwrap();
        let back = read(dir.path()).unwrap().unwrap();
        assert_eq!(back.last_seen_remote(), Some(c.clone()));
        assert_eq!(back.band_id(), band());
        assert_eq!(back.materialized(), None);
        s.set_materialized(Some(&c));
        s.set_export_point(Some((&c, 7)));
        write(dir.path(), &s).unwrap();
        let back = read(dir.path()).unwrap().unwrap();
        assert_eq!(back.materialized(), Some(c.clone()));
        assert_eq!(back.export_point(), Some((c, 7)));
    }

    #[test]
    fn preserves_unknown_fields_and_cleans_temps() {
        let dir = tempfile::tempdir().unwrap();
        let json = format!(
            "{{\"format\":\"cs-sync-state\",\"version\":1,\"band_id\":\"{}\",\"branch\":\"main\",\"last_seen_remote\":null,\"future\":\"x\"}}",
            band()
        );
        fs::write(dir.path().join(STATE_FILE), json).unwrap();
        let stale = dir.path().join(format!(".{STATE_FILE}.12345.tmp"));
        let lookalike = dir.path().join(format!(".{STATE_FILE}.abc.tmp"));
        fs::write(&stale, "partial").unwrap();
        fs::write(&lookalike, "keep").unwrap();
        let s = read(dir.path()).unwrap().unwrap();
        write(dir.path(), &s).unwrap();
        let text = fs::read_to_string(dir.path().join(STATE_FILE)).unwrap();
        assert!(text.contains("\"future\": \"x\""));
        assert!(!stale.exists());
        assert!(lookalike.exists());
    }

    #[test]
    fn refuses_foreign_or_newer_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join(STATE_FILE);
        for bad in [
            "not json".to_owned(),
            "{\"format\":\"other\",\"version\":1}".to_owned(),
            format!(
                "{{\"format\":\"cs-sync-state\",\"version\":2,\"band_id\":\"{}\",\"branch\":\"main\",\"last_seen_remote\":null}}",
                band()
            ),
            format!(
                "{{\"format\":\"cs-sync-state\",\"version\":1,\"band_id\":\"{}\",\"branch\":\"main\",\"last_seen_remote\":\"xyz\"}}",
                band()
            ),
        ] {
            fs::write(&p, bad).unwrap();
            assert!(matches!(read(dir.path()), Err(SyncError::StateFile { .. })));
        }
    }
}
