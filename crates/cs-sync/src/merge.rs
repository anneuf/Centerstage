//! Three-way merge of one record file by JSON field (ADR-0011 "App-level record merge"; first
//! built in the M0 prototype P3, extended with the ID-keyed list merge).
//!
//! Rules:
//! - Independent field edits merge; nested objects merge key by key.
//! - Ordered ID lists (`set.entries`, `show.sets`, `arrangement.page_ids`) merge by ID:
//!   insertions and removals of both sides merge, an element moved by one side moves, the
//!   elements' own fields merge like a record. Competing moves of the same element keep the
//!   local order and add an `order` conflict. An element removed on one side and changed on the
//!   other stays (with a `delete-edit` conflict).
//! - Other arrays and scalars are single values: competing edits are a `value` conflict.
//! - A conflict never discards data: the local value stays active and an entry with `base`,
//!   `local`, `remote` (missing sides omitted) and both commit IDs is appended to the record's
//!   `_conflicts` list (contract `band-repository-format.md`).
//! - Delete vs edit of a whole record keeps the edited record plus a `delete-edit` conflict.
//! - `_conflicts` itself merges as a set: an entry resolved (removed) on one side stays
//!   resolved, new entries of both sides are kept.
//!
//! Conflict `path`s are field names joined by `/` (`bpm`, `key/tonic`, `entries/<id>/note`);
//! the whole record is the empty path.

use std::collections::{BTreeMap, BTreeSet};

use cs_repo_format::CONFLICTS_FIELD;
use serde_json::{Map, Value, json};

/// Conflict kind: both sides changed the same value differently.
pub const KIND_VALUE: &str = "value";
/// Conflict kind: one side deleted what the other side changed.
pub const KIND_DELETE_EDIT: &str = "delete-edit";
/// Conflict kind: both sides moved the same list element to different places.
pub const KIND_ORDER: &str = "order";

/// Commit IDs of the two sides, stored in conflict entries for attribution.
#[derive(Debug, Clone, Copy)]
pub struct Sides<'a> {
    pub local_commit: &'a str,
    pub remote_commit: &'a str,
}

/// Result of [`merge_record`].
#[derive(Debug, Clone, PartialEq)]
pub struct RecordMerge {
    /// `None`: the record is deleted in the result.
    pub result: Option<Value>,
    /// Conflicts created by this merge (also stored in `result`'s `_conflicts`).
    pub new_conflicts: Vec<Value>,
}

/// Whether `field` of a record with `schema` is an ordered ID list.
fn is_id_list(schema: Option<&str>, field: &str) -> bool {
    let family = schema.and_then(|s| s.split('/').next()).unwrap_or("");
    matches!(
        (family, field),
        ("set", "entries") | ("show", "sets") | ("arrangement", "page_ids")
    )
}

/// Merges one record (`None` = the file does not exist on that side).
#[must_use]
pub fn merge_record(
    base: Option<&Value>,
    local: Option<&Value>,
    remote: Option<&Value>,
    sides: Sides<'_>,
) -> RecordMerge {
    if local == remote || remote == base {
        return clean(local);
    }
    if local == base {
        return clean(remote);
    }
    let mut conflicts = Vec::new();
    let result = match (local, remote) {
        (Some(l), None) => {
            conflicts.push(conflict("", KIND_DELETE_EDIT, base, Some(l), None, sides));
            l.clone()
        }
        (None, Some(r)) => {
            conflicts.push(conflict("", KIND_DELETE_EDIT, base, None, Some(r), sides));
            r.clone()
        }
        (Some(Value::Object(lo)), Some(Value::Object(ro))) => {
            let empty = Map::new();
            let bo = match base {
                Some(Value::Object(b)) => b,
                _ => &empty,
            };
            let schema = lo
                .get("schema")
                .or_else(|| ro.get("schema"))
                .and_then(Value::as_str);
            let mut merged = Map::new();
            for key in union_keys(bo, lo, ro) {
                if key == CONFLICTS_FIELD {
                    continue;
                }
                let (b, l, r) = (bo.get(&key), lo.get(&key), ro.get(&key));
                let v = if is_id_list(schema, &key) {
                    merge_id_list(&key, b, l, r, sides, &mut conflicts)
                } else {
                    merge_value(&key, b, l, r, sides, &mut conflicts)
                };
                if let Some(v) = v {
                    merged.insert(key, v);
                }
            }
            let set = merge_conflict_sets(
                bo.get(CONFLICTS_FIELD),
                lo.get(CONFLICTS_FIELD),
                ro.get(CONFLICTS_FIELD),
            );
            if !set.is_empty() {
                merged.insert(CONFLICTS_FIELD.into(), Value::Array(set));
            }
            Value::Object(merged)
        }
        (Some(l), Some(r)) => {
            conflicts.push(conflict("", KIND_VALUE, base, Some(l), Some(r), sides));
            l.clone()
        }
        (None, None) => return clean(None), // unreachable: local == remote
    };
    RecordMerge {
        result: Some(append_conflicts(result, &conflicts)),
        new_conflicts: conflicts,
    }
}

fn clean(v: Option<&Value>) -> RecordMerge {
    RecordMerge {
        result: v.cloned(),
        new_conflicts: Vec::new(),
    }
}

fn merge_value(
    path: &str,
    b: Option<&Value>,
    l: Option<&Value>,
    r: Option<&Value>,
    sides: Sides<'_>,
    out: &mut Vec<Value>,
) -> Option<Value> {
    if l == r || r == b {
        return l.cloned();
    }
    if l == b {
        return r.cloned();
    }
    if let (Some(Value::Object(lo)), Some(Value::Object(ro))) = (l, r) {
        let empty = Map::new();
        let bo = match b {
            Some(Value::Object(bo)) => bo,
            _ => &empty,
        };
        let mut merged = Map::new();
        for key in union_keys(bo, lo, ro) {
            let v = merge_value(
                &join(path, &key),
                bo.get(&key),
                lo.get(&key),
                ro.get(&key),
                sides,
                out,
            );
            if let Some(v) = v {
                merged.insert(key, v);
            }
        }
        return Some(Value::Object(merged));
    }
    let kind = if l.is_none() || r.is_none() {
        KIND_DELETE_EDIT
    } else {
        KIND_VALUE
    };
    out.push(conflict(path, kind, b, l, r, sides));
    // The local value stays active; a value deleted locally but changed remotely is kept.
    l.or(r).cloned()
}

/// ID of a list element: the string itself, or an object's string `id`.
fn element_id(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) => Some(s),
        Value::Object(m) => m.get("id").and_then(Value::as_str),
        _ => None,
    }
}

/// The elements of an ID list in order, `None` if it is not one (not an array, an element
/// without ID, duplicate IDs).
fn id_list(v: Option<&Value>) -> Option<Vec<(String, Value)>> {
    let items = match v {
        None => return Some(Vec::new()),
        Some(Value::Array(a)) => a,
        Some(_) => return None,
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let id = element_id(item)?;
        if !seen.insert(id.to_owned()) {
            return None;
        }
        out.push((id.to_owned(), item.clone()));
    }
    Some(out)
}

/// IDs of `side` (restricted to IDs also in `base`) whose relative order changed: those not on
/// a longest common subsequence of both orders.
fn moved(base: &[String], side: &[String]) -> BTreeSet<String> {
    let in_side: BTreeSet<&String> = side.iter().collect();
    let in_base: BTreeSet<&String> = base.iter().collect();
    let b: Vec<&String> = base.iter().filter(|id| in_side.contains(id)).collect();
    let s: Vec<&String> = side.iter().filter(|id| in_base.contains(id)).collect();
    let (n, m) = (b.len(), s.len());
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if b[i] == s[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut stable = BTreeSet::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if b[i] == s[j] {
            stable.insert(b[i].clone());
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    s.into_iter()
        .filter(|id| !stable.contains(*id))
        .cloned()
        .collect()
}

/// The element before `id` in `order` that is also in `present` (`None`: first).
fn predecessor<'a>(order: &'a [String], id: &str, present: &[String]) -> Option<&'a String> {
    let at = order.iter().position(|x| x == id)?;
    order[..at].iter().rev().find(|x| present.contains(x))
}

fn place_after(result: &mut Vec<String>, id: &str, after: Option<&String>) {
    result.retain(|x| x != id);
    let at = after
        .and_then(|p| result.iter().position(|x| x == p))
        .map_or(0, |i| i + 1);
    result.insert(at, id.to_owned());
}

/// ID-keyed three-way list merge (see the module documentation).
fn merge_id_list(
    path: &str,
    b: Option<&Value>,
    l: Option<&Value>,
    r: Option<&Value>,
    sides: Sides<'_>,
    out: &mut Vec<Value>,
) -> Option<Value> {
    if l == r || r == b {
        return l.cloned();
    }
    if l == b {
        return r.cloned();
    }
    let (Some(bl), Some(ll), Some(rl)) = (id_list(b), id_list(l), id_list(r)) else {
        return merge_value(path, b, l, r, sides, out);
    };
    if l.is_none() || r.is_none() {
        return merge_value(path, b, l, r, sides, out);
    }
    let order = |list: &[(String, Value)]| list.iter().map(|(id, _)| id.clone()).collect();
    let (bo, lo, ro): (Vec<String>, Vec<String>, Vec<String>) =
        (order(&bl), order(&ll), order(&rl));
    let bm: BTreeMap<&str, &Value> = bl.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let lm: BTreeMap<&str, &Value> = ll.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let rm: BTreeMap<&str, &Value> = rl.iter().map(|(k, v)| (k.as_str(), v)).collect();

    // Membership and element contents.
    let mut values: BTreeMap<String, Value> = BTreeMap::new();
    let all: BTreeSet<&str> = bm
        .keys()
        .chain(lm.keys())
        .chain(rm.keys())
        .copied()
        .collect();
    for id in all {
        let (eb, el, er) = (
            bm.get(id).copied(),
            lm.get(id).copied(),
            rm.get(id).copied(),
        );
        let epath = join(path, id);
        let v = match (el, er) {
            (Some(_), Some(_)) => merge_value(&epath, eb, el, er, sides, out),
            (Some(lv), None) => match eb {
                None => Some(lv.clone()),                                 // added locally
                Some(bv) if bv == lv => None,                             // removed remotely
                Some(_) => merge_value(&epath, eb, el, None, sides, out), // delete vs edit
            },
            (None, Some(rv)) => match eb {
                None => Some(rv.clone()),
                Some(bv) if bv == rv => None,
                Some(_) => merge_value(&epath, eb, None, er, sides, out),
            },
            (None, None) => None,
        };
        if let Some(v) = v {
            values.insert(id.to_owned(), v);
        }
    }

    // Order: the local order, then the remote side's insertions and moves.
    let moved_l = moved(&bo, &lo);
    let moved_r = moved(&bo, &ro);
    let mut result: Vec<String> = lo
        .iter()
        .filter(|id| values.contains_key(*id))
        .cloned()
        .collect();
    let mut order_conflict = false;
    for id in &ro {
        if !values.contains_key(id) {
            continue;
        }
        let present = result.contains(id);
        let r_moved = moved_r.contains(id);
        if r_moved && moved_l.contains(id) {
            let want = predecessor(&ro, id, &result).cloned();
            let have = predecessor(&result, id, &result).cloned();
            if want != have {
                order_conflict = true;
            }
            continue;
        }
        if !present || r_moved {
            let after = predecessor(&ro, id, &result).cloned();
            place_after(&mut result, id, after.as_ref());
        }
    }
    // Elements kept only by a delete-edit decision on the local side's removal (not in either
    // order processed above) are appended.
    for id in values.keys() {
        if !result.contains(id) {
            result.push(id.clone());
        }
    }
    if order_conflict {
        out.push(conflict(path, KIND_ORDER, b, l, r, sides));
    }
    Some(Value::Array(
        result
            .into_iter()
            .filter_map(|id| values.remove(&id))
            .collect(),
    ))
}

fn union_keys(
    b: &Map<String, Value>,
    l: &Map<String, Value>,
    r: &Map<String, Value>,
) -> Vec<String> {
    let mut keys: Vec<String> = b.keys().chain(l.keys()).chain(r.keys()).cloned().collect();
    keys.sort();
    keys.dedup();
    keys
}

fn join(base: &str, key: &str) -> String {
    if base.is_empty() {
        key.to_owned()
    } else {
        format!("{base}/{key}")
    }
}

/// A conflict entry (contract: `path`, `kind`, `base`/`local`/`remote` when present, commit
/// IDs).
#[must_use]
pub fn conflict(
    path: &str,
    kind: &str,
    b: Option<&Value>,
    l: Option<&Value>,
    r: Option<&Value>,
    sides: Sides<'_>,
) -> Value {
    let mut m = Map::new();
    m.insert("path".into(), json!(path));
    m.insert("kind".into(), json!(kind));
    m.insert("local_commit".into(), json!(sides.local_commit));
    m.insert("remote_commit".into(), json!(sides.remote_commit));
    for (k, v) in [("base", b), ("local", l), ("remote", r)] {
        if let Some(v) = v {
            m.insert(k.into(), strip_conflicts(v));
        }
    }
    Value::Object(m)
}

/// Whole-record values stored in a conflict entry never nest older conflict lists.
fn strip_conflicts(v: &Value) -> Value {
    let mut v = v.clone();
    if let Value::Object(m) = &mut v {
        m.remove(CONFLICTS_FIELD);
    }
    v
}

fn as_list(v: Option<&Value>) -> Vec<Value> {
    match v {
        Some(Value::Array(a)) => a.clone(),
        _ => Vec::new(),
    }
}

/// Three-way set merge: entries on both sides, or new on either side.
fn merge_conflict_sets(b: Option<&Value>, l: Option<&Value>, r: Option<&Value>) -> Vec<Value> {
    let (b, l, r) = (as_list(b), as_list(l), as_list(r));
    let mut out: Vec<Value> = Vec::new();
    for e in l.iter().chain(r.iter()) {
        let keep = (l.contains(e) && r.contains(e)) || !b.contains(e);
        if keep && !out.contains(e) {
            out.push(e.clone());
        }
    }
    out
}

/// Appends `new` conflict entries to a record's `_conflicts` (no duplicates).
#[must_use]
pub fn append_conflicts(mut v: Value, new: &[Value]) -> Value {
    if new.is_empty() {
        return v;
    }
    if let Value::Object(m) = &mut v {
        let list = m
            .entry(CONFLICTS_FIELD)
            .or_insert_with(|| Value::Array(Vec::new()));
        if !list.is_array() {
            *list = Value::Array(Vec::new());
        }
        if let Value::Array(a) = list {
            for c in new {
                if !a.contains(c) {
                    a.push(c.clone());
                }
            }
        }
    }
    v
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    const S: Sides<'static> = Sides {
        local_commit: "L",
        remote_commit: "R",
    };

    fn merged(b: &Value, l: &Value, r: &Value) -> Value {
        merge_record(Some(b), Some(l), Some(r), S).result.unwrap()
    }

    #[test]
    fn independent_fields_merge() {
        let b = json!({"id": "s", "title": "T", "key": "C", "meta": {"bpm": 100, "tag": "x"}});
        let l = json!({"id": "s", "title": "T2", "key": "C", "meta": {"bpm": 120, "tag": "x"}});
        let r = json!({"id": "s", "title": "T", "key": "D", "meta": {"bpm": 100, "tag": "y"}});
        let m = merge_record(Some(&b), Some(&l), Some(&r), S);
        assert!(m.new_conflicts.is_empty());
        assert_eq!(
            m.result.unwrap(),
            json!({"id": "s", "title": "T2", "key": "D", "meta": {"bpm": 120, "tag": "y"}})
        );
    }

    #[test]
    fn same_field_conflict_keeps_local_and_records_all_values() {
        let b = json!({"id": "s", "title": "T"});
        let l = json!({"id": "s", "title": "Local"});
        let r = json!({"id": "s", "title": "Remote"});
        let res = merged(&b, &l, &r);
        assert_eq!(res["title"], "Local");
        let c = &res[CONFLICTS_FIELD][0];
        assert_eq!(c["path"], "title");
        assert_eq!(c["kind"], KIND_VALUE);
        assert_eq!(c["base"], "T");
        assert_eq!(c["local"], "Local");
        assert_eq!(c["remote"], "Remote");
        assert_eq!(c["local_commit"], "L");
        assert_eq!(c["remote_commit"], "R");
    }

    #[test]
    fn record_delete_vs_edit_keeps_the_edit() {
        let b = json!({"id": "s", "title": "T"});
        let r = json!({"id": "s", "title": "T2"});
        let res = merge_record(Some(&b), None, Some(&r), S).result.unwrap();
        assert_eq!(res["title"], "T2");
        assert_eq!(res[CONFLICTS_FIELD][0]["kind"], KIND_DELETE_EDIT);
        assert!(res[CONFLICTS_FIELD][0].get("local").is_none());
        let res = merge_record(Some(&b), Some(&r), None, S).result.unwrap();
        assert_eq!(res["title"], "T2");
        assert_eq!(res[CONFLICTS_FIELD][0]["kind"], KIND_DELETE_EDIT);
        // Deleted on one side, unchanged on the other: deleted.
        assert_eq!(merge_record(Some(&b), Some(&b), None, S).result, None);
        assert_eq!(merge_record(Some(&b), None, Some(&b), S).result, None);
    }

    #[test]
    fn resolved_conflict_stays_resolved() {
        let c = json!({"path": "title"});
        let b = json!({"id": "s", "title": "x", "_conflicts": [c]});
        let l = json!({"id": "s", "title": "x"});
        let r = json!({"id": "s", "title": "x", "_conflicts": [c], "key": "E"});
        let res = merged(&b, &l, &r);
        assert!(res.get(CONFLICTS_FIELD).is_none());
        assert_eq!(res["key"], "E");
    }

    fn set(entries: &[(&str, &str)]) -> Value {
        let e: Vec<Value> = entries
            .iter()
            .map(|(id, note)| json!({"id": id, "note": note}))
            .collect();
        json!({"schema": "set/1", "id": "x", "entries": e})
    }

    fn ids(v: &Value) -> Vec<String> {
        v["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn list_insertions_and_removals_of_both_sides_merge() {
        let b = set(&[("a", ""), ("b", ""), ("c", "")]);
        let l = set(&[("a", ""), ("x", ""), ("b", ""), ("c", "")]); // insert x after a
        let r = set(&[("a", ""), ("b", ""), ("y", "")]); // remove c, append y
        let res = merged(&b, &l, &r);
        assert_eq!(ids(&res), ["a", "x", "b", "y"]);
        assert!(res.get(CONFLICTS_FIELD).is_none());
    }

    #[test]
    fn list_move_on_one_side_and_element_edits_merge() {
        let b = set(&[("a", ""), ("b", ""), ("c", "")]);
        let l = set(&[("a", "loud"), ("b", ""), ("c", "")]); // edit a's note
        let r = set(&[("c", ""), ("a", ""), ("b", "")]); // move c to the front
        let res = merged(&b, &l, &r);
        assert_eq!(ids(&res), ["c", "a", "b"]);
        assert_eq!(res["entries"][1]["note"], "loud");
        assert!(res.get(CONFLICTS_FIELD).is_none());
    }

    #[test]
    fn competing_moves_conflict_and_keep_local_order() {
        let b = set(&[("a", ""), ("b", ""), ("c", "")]);
        let l = set(&[("b", ""), ("c", ""), ("a", "")]); // a to the end
        let r = set(&[("b", ""), ("a", ""), ("c", "")]); // a to the middle
        let res = merged(&b, &l, &r);
        assert_eq!(ids(&res), ["b", "c", "a"]);
        assert_eq!(res[CONFLICTS_FIELD][0]["kind"], KIND_ORDER);
        assert_eq!(res[CONFLICTS_FIELD][0]["path"], "entries");
    }

    #[test]
    fn removed_element_edited_on_the_other_side_stays() {
        let b = set(&[("a", ""), ("b", "")]);
        let l = set(&[("a", "")]); // remove b
        let r = set(&[("a", ""), ("b", "quiet")]); // edit b
        let res = merged(&b, &l, &r);
        assert_eq!(ids(&res), ["a", "b"]);
        assert_eq!(res["entries"][1]["note"], "quiet");
        assert_eq!(res[CONFLICTS_FIELD][0]["kind"], KIND_DELETE_EDIT);
        assert_eq!(res[CONFLICTS_FIELD][0]["path"], "entries/b");
    }

    #[test]
    fn page_id_lists_merge_by_id() {
        let a = |p: &[&str]| json!({"schema": "arrangement/1", "id": "x", "page_ids": p});
        let res = merged(
            &a(&["p1", "p2"]),
            &a(&["p1", "p2", "p3"]),
            &a(&["p0", "p1", "p2"]),
        );
        assert_eq!(res["page_ids"], json!(["p0", "p1", "p2", "p3"]));
        // Not an ID list: arrays are single values.
        let t = |v: &[&str]| json!({"schema": "song/1", "id": "s", "tags": v});
        let res = merged(&t(&["a"]), &t(&["a", "b"]), &t(&["a", "c"]));
        assert_eq!(res["tags"], json!(["a", "b"]));
        assert_eq!(res[CONFLICTS_FIELD][0]["kind"], KIND_VALUE);
    }

    #[test]
    fn show_slots_merge_by_id() {
        let s = |v: &[&str]| {
            let slots: Vec<Value> = v
                .iter()
                .map(|id| json!({"id": id, "set_id": "z"}))
                .collect();
            json!({"schema": "show/1", "id": "x", "sets": slots})
        };
        let res = merged(&s(&["a"]), &s(&["a", "b"]), &s(&["c", "a"]));
        let got: Vec<&str> = res["sets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["id"].as_str().unwrap())
            .collect();
        assert_eq!(got, ["c", "a", "b"]);
    }
}
