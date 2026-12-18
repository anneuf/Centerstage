//! "Review changes" (M4.6, ADR-0011, ADR-0019 §4.2–4.3): the open "different versions" of a
//! band library and applying a musician's choice to the local library.
//!
//! - [`open_conflicts`]: every `_conflicts` entry of the local branch head, with a stable
//!   [`conflict_id`], the record it belongs to, the field path and both versions with their
//!   authors (display name, member address, time of the change).
//! - [`with_other_version`]: the library with the *other* version of one entry applied (the
//!   merge keeps the local side active, so "keep the active version" changes nothing). Goes
//!   through the same export → import round trip as a merge, so the result is valid band data
//!   or an error; nothing is changed in place.
//! - A resolved entry leaves the band library with the next local commit: the app lists the
//!   IDs it resolved in [`crate::LocalSnapshot::resolved_conflicts`], and the export leaves
//!   those entries out (`_conflicts` merges as a set, so a removed entry stays removed on every
//!   device).
//!
//! Texts here are diagnostics; musicians never see Git terms (the app builds its own texts).

use std::collections::{BTreeMap, BTreeSet};

use cs_domain::library::{BandLibrary, RecordKind};
use cs_repo_format::canonical::to_canonical_bytes;
use cs_repo_format::layout::BAND_FILE;
use cs_repo_format::{
    BandData, CONFLICTS_FIELD, Fields, IssueKind, RecordKey, export, import_files, sha256_hex,
};
use serde_json::{Map, Value};

use crate::dataset::find_record;
use crate::merge::{KIND_DELETE_EDIT, KIND_ORDER, KIND_VALUE};
use crate::{CommitId, LibraryRepo, SyncError};

/// What kind of difference an entry records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConflictKind {
    /// Both sides changed the same value differently.
    Value,
    /// One side removed what the other side changed.
    DeleteEdit,
    /// Both sides moved the same list element to different places.
    Order,
}

impl ConflictKind {
    fn parse(s: &str) -> Option<Self> {
        match s {
            KIND_VALUE => Some(Self::Value),
            KIND_DELETE_EDIT => Some(Self::DeleteEdit),
            KIND_ORDER => Some(Self::Order),
            _ => None,
        }
    }
}

/// Who made one version and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionAuthor {
    /// Display name of the member.
    pub name: String,
    /// Member address of the change (`<member-id>@members.centerstage.invalid`).
    pub email: String,
    /// Time of the change (Unix seconds).
    pub at_unix_s: i64,
}

/// One open "different versions" entry of the band library.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenConflict {
    /// [`conflict_id`] of the entry.
    pub id: String,
    /// The record the entry belongs to.
    pub record: RecordKey,
    /// Field path in the record (`bpm`, `key/tonic`, `entries/<id>/note`; empty = the whole
    /// record).
    pub path: String,
    pub kind: ConflictKind,
    pub base: Option<Value>,
    /// The version that stayed active (the merging device's side).
    pub local: Option<Value>,
    /// The other version.
    pub remote: Option<Value>,
    pub local_by: Option<VersionAuthor>,
    pub remote_by: Option<VersionAuthor>,
    /// The entry as stored.
    pub entry: Value,
}

/// Stable ID of a conflict entry of `record` (64 lowercase hex characters): the same on every
/// device, changes when the entry changes.
#[must_use]
pub fn conflict_id(record: &RecordKey, entry: &Value) -> String {
    let mut bytes = format!("{record}\n").into_bytes();
    bytes.extend(to_canonical_bytes(entry));
    sha256_hex(&bytes)
}

/// Removes the entries named in `resolved` from the `_conflicts` lists of `preserved` (an
/// emptied list is removed).
pub(crate) fn drop_resolved(
    preserved: &mut BTreeMap<RecordKey, Fields>,
    resolved: &BTreeSet<String>,
) {
    if resolved.is_empty() {
        return;
    }
    for (key, fields) in preserved.iter_mut() {
        let Some(Value::Array(list)) = fields.get_mut(CONFLICTS_FIELD) else {
            continue;
        };
        list.retain(|e| !resolved.contains(&conflict_id(key, e)));
        if list.is_empty() {
            fields.remove(CONFLICTS_FIELD);
        }
    }
}

fn author(repo: &LibraryRepo, commit: Option<&str>) -> Option<VersionAuthor> {
    let id: CommitId = commit?.parse().ok()?;
    let (name, email, at_unix_s) = repo.commit_signature(&id).ok()?;
    Some(VersionAuthor {
        name,
        email,
        at_unix_s,
    })
}

/// The open entries of `data` (authors looked up in `repo`, unknown commits → `None`).
/// Entries that do not have the contract shape are skipped.
#[must_use]
pub fn conflicts_of(repo: &LibraryRepo, data: &BandData) -> Vec<OpenConflict> {
    let mut out = Vec::new();
    for key in data.preserved.keys() {
        let Some(list) = data.conflicts(key) else {
            continue;
        };
        for entry in list {
            let Some(obj) = entry.as_object() else {
                continue;
            };
            let (Some(path), Some(kind)) = (
                obj.get("path").and_then(Value::as_str),
                obj.get("kind")
                    .and_then(Value::as_str)
                    .and_then(ConflictKind::parse),
            ) else {
                continue;
            };
            let commit = |k: &str| obj.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
            out.push(OpenConflict {
                id: conflict_id(key, entry),
                record: key.clone(),
                path: path.to_owned(),
                kind,
                base: obj.get("base").cloned(),
                local: obj.get("local").cloned(),
                remote: obj.get("remote").cloned(),
                local_by: author(repo, commit("local_commit")),
                remote_by: author(repo, commit("remote_commit")),
                entry: entry.clone(),
            });
        }
    }
    out
}

/// The open entries of the local branch head (empty before the first commit).
pub fn open_conflicts(repo: &LibraryRepo) -> Result<Vec<OpenConflict>, SyncError> {
    let Some(head) = repo.local_head()? else {
        return Ok(Vec::new());
    };
    let insp = repo.inspect(&head)?;
    Ok(conflicts_of(repo, &insp.outcome.data))
}

/// Why a version cannot be applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewError {
    /// The record is not in the library any more.
    RecordMissing,
    /// The result is not valid band data (diagnostics).
    Invalid(Vec<String>),
}

impl std::fmt::Display for ReviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RecordMissing => f.write_str("the item is no longer in the library"),
            Self::Invalid(issues) => write!(f, "the other version is not valid: {issues:?}"),
        }
    }
}

impl std::error::Error for ReviewError {}

fn key_parts(key: &RecordKey) -> Option<(RecordKind, String)> {
    Some(match key {
        RecordKey::Band => return None,
        RecordKey::Member(id) => (RecordKind::Member, id.to_string()),
        RecordKey::Song(id) => (RecordKind::Song, id.to_string()),
        RecordKey::Arrangement(id) => (RecordKind::Arrangement, id.to_string()),
        RecordKey::Page(id) => (RecordKind::Page, id.to_string()),
        RecordKey::Set(id) => (RecordKind::Set, id.to_string()),
        RecordKey::Show(id) => (RecordKind::Show, id.to_string()),
        RecordKey::PersonalContent(id) => (RecordKind::PersonalContent, id.to_string()),
        RecordKey::Asset(h) => (RecordKind::Asset, h.to_string()),
    })
}

/// `library` with the other (`remote`) version of `conflict` applied to its record. A
/// whole-record entry whose other version is "removed" gives the library without the record
/// (the caller decides how to remove its dependents; an invalid result is an error).
pub fn with_other_version(
    library: &BandLibrary,
    conflict: &OpenConflict,
) -> Result<BandLibrary, ReviewError> {
    let invalid = |e: &dyn std::fmt::Display| ReviewError::Invalid(vec![e.to_string()]);
    let band = library.band.id;
    let files = export(&BandData::new(library.clone())).map_err(|e| invalid(&e))?;
    let mut files = files.files().clone();
    let path = match key_parts(&conflict.record) {
        None => BAND_FILE.to_owned(),
        Some((kind, id)) => find_record(&files, kind, &id)
            .cloned()
            .ok_or(ReviewError::RecordMissing)?,
    };
    let current: Value = files
        .get(&path)
        .and_then(|b| serde_json::from_slice(b).ok())
        .ok_or(ReviewError::RecordMissing)?;
    match apply_remote(current, conflict) {
        Some(v) => {
            files.insert(path, to_canonical_bytes(&v));
        }
        None => {
            files.remove(&path);
        }
    }
    let outcome = import_files(&files, Some(band)).map_err(|e| invalid(&e))?;
    let blockers: Vec<String> = outcome
        .issues
        .iter()
        .filter(|i| i.kind.blocks_writing() && i.kind != IssueKind::MissingAssetFile)
        .map(ToString::to_string)
        .collect();
    if !blockers.is_empty() {
        return Err(ReviewError::Invalid(blockers));
    }
    let mut data = outcome.data;
    data.normalize();
    Ok(data.library)
}

/// The record JSON with the entry's other version applied at its path (`None`: the record is
/// removed).
fn apply_remote(mut record: Value, c: &OpenConflict) -> Option<Value> {
    if c.path.is_empty() {
        return c.remote.clone().map(|mut v| {
            if let (Value::Object(m), Some(keep)) = (&mut v, record.get(CONFLICTS_FIELD)) {
                m.insert(CONFLICTS_FIELD.into(), keep.clone());
            }
            v
        });
    }
    let segments: Vec<&str> = c.path.split('/').collect();
    if c.kind == ConflictKind::Order {
        if let Some(target) = get_mut(&mut record, &segments)
            && let (Value::Array(current), Some(Value::Array(remote))) = (target, &c.remote)
        {
            reorder(current, remote);
        }
        return Some(record);
    }
    set_at(&mut record, &segments, c.remote.clone());
    Some(record)
}

/// ID of a list element: the string itself, or an object's string `id` (as in the merge).
fn element_id(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) => Some(s),
        Value::Object(m) => m.get("id").and_then(Value::as_str),
        _ => None,
    }
}

fn child_mut<'a>(v: &'a mut Value, seg: &str) -> Option<&'a mut Value> {
    match v {
        Value::Object(m) => m.get_mut(seg),
        Value::Array(a) => a.iter_mut().find(|e| element_id(e) == Some(seg)),
        _ => None,
    }
}

fn get_mut<'a>(v: &'a mut Value, segments: &[&str]) -> Option<&'a mut Value> {
    segments.iter().try_fold(v, |cur, seg| child_mut(cur, seg))
}

/// Sets (`Some`) or removes (`None`) the value at `segments`; missing objects on the way are
/// created, a missing list element is appended.
fn set_at(root: &mut Value, segments: &[&str], value: Option<Value>) {
    let Some((last, parents)) = segments.split_last() else {
        return;
    };
    let mut cur = root;
    for seg in parents {
        let exists = child_mut(cur, seg).is_some();
        if !exists {
            match (&mut *cur, &value) {
                (Value::Object(m), Some(_)) => {
                    m.insert((*seg).to_owned(), Value::Object(Map::new()));
                }
                _ => return, // nothing to remove / no place for it
            }
        }
        let Some(next) = child_mut(cur, seg) else {
            return;
        };
        cur = next;
    }
    match cur {
        Value::Object(m) => match value {
            Some(v) => {
                m.insert((*last).to_owned(), v);
            }
            None => {
                m.remove(*last);
            }
        },
        Value::Array(a) => {
            let at = a.iter().position(|e| element_id(e) == Some(last));
            match (at, value) {
                (Some(i), Some(v)) => a[i] = v,
                (Some(i), None) => {
                    a.remove(i);
                }
                (None, Some(v)) => a.push(v),
                (None, None) => {}
            }
        }
        _ => {}
    }
}

/// Puts the elements of `current` in the order of `remote`; elements `remote` does not have
/// keep their place after their predecessor.
fn reorder(current: &mut Vec<Value>, remote: &[Value]) {
    let rank: BTreeMap<&str, usize> = remote
        .iter()
        .enumerate()
        .filter_map(|(i, v)| element_id(v).map(|id| (id, i)))
        .collect();
    let mut ordered: Vec<Value> = current
        .iter()
        .filter(|v| element_id(v).is_some_and(|id| rank.contains_key(id)))
        .cloned()
        .collect();
    ordered.sort_by_key(|v| element_id(v).and_then(|id| rank.get(id).copied()));
    let mut result = ordered;
    for (i, v) in current.iter().enumerate() {
        if element_id(v).is_some_and(|id| rank.contains_key(id)) {
            continue;
        }
        let before = current[..i]
            .iter()
            .rev()
            .find_map(|p| result.iter().position(|r| r == p));
        result.insert(before.map_or(0, |p| p + 1), v.clone());
    }
    *current = result;
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use serde_json::json;

    fn c(path: &str, kind: ConflictKind, remote: Option<Value>) -> OpenConflict {
        OpenConflict {
            id: String::new(),
            record: RecordKey::Band,
            path: path.into(),
            kind,
            base: None,
            local: None,
            remote,
            local_by: None,
            remote_by: None,
            entry: Value::Null,
        }
    }

    #[test]
    fn values_are_set_and_removed_by_path() {
        let r = json!({"id": "s", "bpm": 120, "key": {"tonic": "C"},
                        "entries": [{"id": "e1", "note": "a"}, {"id": "e2"}]});
        let v = apply_remote(r.clone(), &c("bpm", ConflictKind::Value, Some(json!(90)))).unwrap();
        assert_eq!(v["bpm"], 90);
        let v = apply_remote(
            r.clone(),
            &c("key/tonic", ConflictKind::Value, Some(json!("D"))),
        )
        .unwrap();
        assert_eq!(v["key"]["tonic"], "D");
        let v = apply_remote(r.clone(), &c("entries/e1/note", ConflictKind::Value, None)).unwrap();
        assert!(v["entries"][0].get("note").is_none());
        let v = apply_remote(r.clone(), &c("entries/e2", ConflictKind::DeleteEdit, None)).unwrap();
        assert_eq!(v["entries"].as_array().unwrap().len(), 1);
        assert!(apply_remote(r, &c("", ConflictKind::DeleteEdit, None)).is_none());
    }

    #[test]
    fn order_follows_the_other_version() {
        let r = json!({"page_ids": ["a", "x", "b", "c"]});
        let v = apply_remote(
            r,
            &c(
                "page_ids",
                ConflictKind::Order,
                Some(json!(["c", "b", "a"])),
            ),
        )
        .unwrap();
        assert_eq!(v["page_ids"], json!(["c", "b", "a", "x"]));
    }

    #[test]
    fn ids_are_stable_and_resolved_entries_are_dropped() {
        let e = json!({"path": "bpm", "kind": "value"});
        let a = conflict_id(&RecordKey::Band, &e);
        assert_eq!(a, conflict_id(&RecordKey::Band, &e.clone()));
        assert_eq!(a.len(), 64);
        let mut preserved = BTreeMap::new();
        let mut f = Fields::new();
        f.insert(
            CONFLICTS_FIELD.into(),
            json!([e, {"path": "x", "kind": "value"}]),
        );
        preserved.insert(RecordKey::Band, f);
        drop_resolved(&mut preserved, &BTreeSet::from([a.clone()]));
        assert_eq!(
            preserved[&RecordKey::Band][CONFLICTS_FIELD]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let other = conflict_id(&RecordKey::Band, &json!({"path": "x", "kind": "value"}));
        drop_resolved(&mut preserved, &BTreeSet::from([other]));
        assert!(!preserved[&RecordKey::Band].contains_key(CONFLICTS_FIELD));
    }
}
