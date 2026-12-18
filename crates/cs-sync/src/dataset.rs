//! Merging whole band libraries (three record file sets) and the staging validation before
//! anything is published (ADR-0011, ADR-0019 §5 "staging validation before publish").
//!
//! 1. [`merge_files`]: every record file is merged with [`crate::merge::merge_record`]
//!    (base / local / remote by path). Asset files are never merged: they are immutable and
//!    the commit keeps every asset of both parents.
//! 2. [`stage`]: the merged files go through `cs_repo_format::import_files` – the same reader
//!    as a fetch or a folder import (layout, record and domain validation, integrity). Two
//!    kinds of problems a field merge can create are repaired, never by dropping data:
//!    - a reference to a record one side deleted (a song deleted remotely that a local set
//!      entry still uses): the deleted record is restored with a `delete-edit` conflict;
//!    - a page that no arrangement lists any more (deleted remotely, edited locally): it is
//!      listed again where the other side had it, with an `order` conflict;
//!    - a record whose field-merged form is invalid: the local version (else the remote one)
//!      stays as a whole, with a `value` conflict holding all three versions.
//!
//!    Anything else stops the sync with [`SyncError::MergeInvalid`]; nothing is published or
//!    committed.

use std::collections::{BTreeMap, BTreeSet};

use cs_domain::asset::AssetHash;
use cs_domain::id::BandId;
use cs_domain::library::{IntegrityErrorKind, RecordKind};
use cs_repo_format::canonical::to_canonical_bytes;
use cs_repo_format::layout::{BAND_FILE, MANIFEST_FILE};
use cs_repo_format::{BandData, ExportFiles, ImportIssue, IssueKind, export, import_files};
use serde_json::Value;

use crate::SyncError;
use crate::merge::{
    KIND_DELETE_EDIT, KIND_ORDER, KIND_VALUE, Sides, append_conflicts, conflict, merge_record,
};

/// Text files of a band library by path (the `files()` of an [`ExportFiles`]).
pub type FileMap = BTreeMap<String, Vec<u8>>;

/// One conflict created by a merge: the record file and the conflict entry.
#[derive(Debug, Clone, PartialEq)]
pub struct NewConflict {
    /// Record file path (`songs/<id>.json`).
    pub file: String,
    /// The `_conflicts` entry (`path`, `kind`, `base`, `local`, `remote`, commit IDs).
    pub entry: Value,
}

/// Options of a file set merge.
#[derive(Debug, Clone, Copy)]
pub struct MergeOptions {
    /// `false`: records deleted remotely but unchanged locally are kept ("keep ours" after a
    /// deletion review, ADR-0019 §4.2).
    pub apply_remote_deletions: bool,
}

impl Default for MergeOptions {
    fn default() -> Self {
        Self {
            apply_remote_deletions: true,
        }
    }
}

/// A merged file set before validation.
#[derive(Debug, Clone)]
pub struct MergedFiles {
    pub files: FileMap,
    pub conflicts: Vec<NewConflict>,
}

fn parse(bytes: Option<&Vec<u8>>) -> Result<Option<Value>, ()> {
    match bytes {
        None => Ok(None),
        Some(b) => serde_json::from_slice(b).map(Some).map_err(|_| ()),
    }
}

fn is_record_file(path: &str) -> bool {
    path.ends_with(".json") && path != MANIFEST_FILE
}

/// Three-way merge of three text file sets (see the module documentation).
#[must_use]
pub fn merge_files(
    base: &FileMap,
    local: &FileMap,
    remote: &FileMap,
    sides: Sides<'_>,
    opts: MergeOptions,
) -> MergedFiles {
    let paths: BTreeSet<&String> = base
        .keys()
        .chain(local.keys())
        .chain(remote.keys())
        .collect();
    let mut files = FileMap::new();
    let mut conflicts = Vec::new();
    for path in paths {
        let (b, l, r) = (base.get(path), local.get(path), remote.get(path));
        let pick = if l == r || r == b {
            l.cloned()
        } else if l == b {
            if r.is_none() && !opts.apply_remote_deletions && is_record_file(path) {
                l.cloned()
            } else {
                r.cloned()
            }
        } else {
            match (parse(b), parse(l), parse(r)) {
                (Ok(bv), Ok(lv), Ok(rv)) => {
                    let m = merge_record(bv.as_ref(), lv.as_ref(), rv.as_ref(), sides);
                    conflicts.extend(m.new_conflicts.into_iter().map(|entry| NewConflict {
                        file: path.clone(),
                        entry,
                    }));
                    m.result.map(|v| to_canonical_bytes(&v))
                }
                // Not JSON (generated Git files): the local bytes stay.
                _ => l.or(r).cloned(),
            }
        };
        if let Some(bytes) = pick {
            files.insert(path.clone(), bytes);
        }
    }
    MergedFiles { files, conflicts }
}

/// A validated merge result, ready to commit and publish.
#[derive(Debug, Clone)]
pub struct Staged {
    /// The merged data set (domain records + preserved fields incl. `_conflicts`).
    pub data: BandData,
    /// Its canonical file set.
    pub files: ExportFiles,
    /// Conflicts created by this merge (including the repairs).
    pub conflicts: Vec<NewConflict>,
}

/// Largest number of repair rounds (each round restores at least one record).
const MAX_REPAIR_ROUNDS: usize = 64;

fn folder_of(kind: RecordKind) -> Option<&'static str> {
    Some(match kind {
        RecordKind::Member => "members",
        RecordKind::Song => "songs",
        RecordKind::Arrangement => "arrangements",
        RecordKind::Page => "pages",
        RecordKind::Set => "sets",
        RecordKind::Show => "shows",
        RecordKind::PersonalContent => "personal-content",
        RecordKind::Asset => "asset-meta",
        RecordKind::Band => return None,
    })
}

/// The path of record `id` of `kind` in `files`, if there is one.
pub(crate) fn find_record<'a>(
    files: &'a FileMap,
    kind: RecordKind,
    id: &str,
) -> Option<&'a String> {
    let folder = folder_of(kind)?;
    let name = format!("{id}.json");
    files.keys().find(|p| {
        p.split('/').next() == Some(folder) && p.rsplit('/').next() == Some(name.as_str())
    })
}

/// `pages[<id>]...` → `<id>`.
fn bracket_id(path: &str) -> Option<&str> {
    let start = path.find('[')? + 1;
    let end = start + path[start..].find(']')?;
    Some(&path[start..end])
}

/// Validates a merged file set and repairs what a field merge can break (module docs).
/// `available_assets`: asset hashes whose bytes exist in one of the merged commits.
pub fn stage(
    merged: MergedFiles,
    local: &FileMap,
    remote: &FileMap,
    base: &FileMap,
    band: BandId,
    available_assets: &BTreeSet<AssetHash>,
    sides: Sides<'_>,
) -> Result<Staged, SyncError> {
    let MergedFiles {
        mut files,
        mut conflicts,
    } = merged;
    for _ in 0..MAX_REPAIR_ROUNDS {
        let outcome = import_files(&files, Some(band)).map_err(|e| SyncError::MergeInvalid {
            issues: vec![e.to_string()],
        })?;
        let blockers: Vec<&ImportIssue> = outcome
            .issues
            .iter()
            .filter(|i| i.kind.blocks_writing())
            .filter(|i| {
                !(i.kind == IssueKind::MissingAssetFile && asset_available(i, available_assets))
            })
            .collect();
        if blockers.is_empty() && outcome.manifest.is_writable() {
            let mut data = outcome.data;
            data.normalize();
            let files = export(&data).map_err(|e| SyncError::MergeInvalid {
                issues: vec![e.to_string()],
            })?;
            return Ok(Staged {
                data,
                files,
                conflicts,
            });
        }
        let mut repaired = false;
        for issue in &blockers {
            if repair(
                &mut files,
                &mut conflicts,
                issue,
                local,
                remote,
                base,
                sides,
            ) {
                repaired = true;
                break; // re-validate after every repair (one fix may solve several issues)
            }
        }
        if !repaired {
            return Err(SyncError::MergeInvalid {
                issues: blockers.iter().map(ToString::to_string).collect(),
            });
        }
    }
    Err(SyncError::MergeInvalid {
        issues: vec!["too many repairs".into()],
    })
}

fn asset_available(issue: &ImportIssue, available: &BTreeSet<AssetHash>) -> bool {
    issue
        .path
        .rsplit('/')
        .next()
        .and_then(|n| n.strip_suffix(".json"))
        .and_then(|h| h.parse::<AssetHash>().ok())
        .is_some_and(|h| available.contains(&h))
}

fn value_of(files: &FileMap, path: &str) -> Option<Value> {
    files.get(path).and_then(|b| serde_json::from_slice(b).ok())
}

fn put(files: &mut FileMap, conflicts: &mut Vec<NewConflict>, path: &str, v: Value, c: Value) {
    let v = append_conflicts(v, std::slice::from_ref(&c));
    files.insert(path.to_owned(), to_canonical_bytes(&v));
    conflicts.push(NewConflict {
        file: path.to_owned(),
        entry: c,
    });
}

/// One repair for `issue`; `false` if there is none.
fn repair(
    files: &mut FileMap,
    conflicts: &mut Vec<NewConflict>,
    issue: &ImportIssue,
    local: &FileMap,
    remote: &FileMap,
    base: &FileMap,
    sides: Sides<'_>,
) -> bool {
    match &issue.kind {
        IssueKind::Integrity(e) => match &e.kind {
            IntegrityErrorKind::UnresolvedReference { kind, id } => {
                // Restore the record one side deleted (local version first).
                for side in [local, remote] {
                    if let Some(path) = find_record(side, *kind, id)
                        && !files.contains_key(path)
                        && let Some(v) = value_of(side, path)
                    {
                        let path = path.clone();
                        let (l, r) = (value_of(local, &path), value_of(remote, &path));
                        let b = value_of(base, &path);
                        let c = conflict(
                            "",
                            KIND_DELETE_EDIT,
                            b.as_ref(),
                            l.as_ref(),
                            r.as_ref(),
                            sides,
                        );
                        put(files, conflicts, &path, v, c);
                        return true;
                    }
                }
                false
            }
            IntegrityErrorKind::PageNotListed => bracket_id(&e.path)
                .is_some_and(|page| relist_page(files, conflicts, page, local, remote, sides)),
            _ => false,
        },
        IssueKind::InvalidRecord(_)
        | IssueKind::Validation(_)
        | IssueKind::WouldLoseData
        | IssueKind::InvalidJson(_) => {
            let path = &issue.path;
            if path == BAND_FILE && !files.contains_key(path) {
                return false;
            }
            let (l, r, b) = (
                value_of(local, path),
                value_of(remote, path),
                value_of(base, path),
            );
            let Some(keep) = l.clone().or_else(|| r.clone()) else {
                return false;
            };
            let current = value_of(files, path);
            let keep_bytes = to_canonical_bytes(&keep);
            if current.as_ref() == Some(&keep) || files.get(path) == Some(&keep_bytes) {
                return false; // the side's own version is invalid: nothing to fall back to
            }
            let c = conflict("", KIND_VALUE, b.as_ref(), l.as_ref(), r.as_ref(), sides);
            put(files, conflicts, path, keep, c);
            true
        }
        _ => false,
    }
}

/// Lists `page` again in its arrangement, after the page the other side had before it.
fn relist_page(
    files: &mut FileMap,
    conflicts: &mut Vec<NewConflict>,
    page: &str,
    local: &FileMap,
    remote: &FileMap,
    sides: Sides<'_>,
) -> bool {
    let Some(page_path) = find_record(files, RecordKind::Page, page).cloned() else {
        return false;
    };
    let Some(arr) = page_path.split('/').nth(1).map(str::to_owned) else {
        return false;
    };
    let arr_path = format!("arrangements/{arr}.json");
    let Some(mut current) = value_of(files, &arr_path) else {
        return false;
    };
    let Some(list) = current.get("page_ids").and_then(Value::as_array).cloned() else {
        return false;
    };
    // Position: after the predecessor in a side's version that still lists the page.
    let mut after: Option<String> = None;
    for side in [local, remote] {
        if let Some(ids) = value_of(side, &arr_path)
            .and_then(|v| v.get("page_ids").and_then(Value::as_array).cloned())
            && let Some(at) = ids.iter().position(|v| v.as_str() == Some(page))
        {
            after = ids[..at]
                .iter()
                .rev()
                .filter_map(Value::as_str)
                .find(|p| list.iter().any(|x| x.as_str() == Some(p)))
                .map(str::to_owned);
            break;
        }
    }
    let at = after
        .and_then(|p| list.iter().position(|x| x.as_str() == Some(p.as_str())))
        .map_or(0, |i| i + 1);
    let mut new_list = list.clone();
    new_list.insert(at, Value::String(page.to_owned()));
    let c = conflict(
        "page_ids",
        KIND_ORDER,
        None,
        value_of(local, &arr_path)
            .and_then(|v| v.get("page_ids").cloned())
            .as_ref(),
        value_of(remote, &arr_path)
            .and_then(|v| v.get("page_ids").cloned())
            .as_ref(),
        sides,
    );
    if let Value::Object(m) = &mut current {
        m.insert("page_ids".into(), Value::Array(new_list));
    }
    put(files, conflicts, &arr_path, current, c);
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    const S: Sides<'static> = Sides {
        local_commit: "L",
        remote_commit: "R",
    };

    fn fm(entries: &[(&str, &str)]) -> FileMap {
        entries
            .iter()
            .map(|(p, v)| ((*p).to_owned(), v.as_bytes().to_vec()))
            .collect()
    }

    #[test]
    fn remote_deletions_are_kept_on_request() {
        let base = fm(&[("songs/a.json", "{\"id\":\"a\"}")]);
        let local = base.clone();
        let remote = FileMap::new();
        let m = merge_files(&base, &local, &remote, S, MergeOptions::default());
        assert!(m.files.is_empty());
        let m = merge_files(
            &base,
            &local,
            &remote,
            S,
            MergeOptions {
                apply_remote_deletions: false,
            },
        );
        assert_eq!(m.files.len(), 1);
    }

    #[test]
    fn bracket_ids() {
        assert_eq!(bracket_id("pages[abc]"), Some("abc"));
        assert_eq!(bracket_id("pages[abc].x"), Some("abc"));
        assert_eq!(bracket_id("pages"), None);
    }
}
