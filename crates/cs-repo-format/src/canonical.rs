//! Canonical JSON (contract `cs-repo v1`, "Record files").
//!
//! UTF-8, LF, no BOM, 2-space indentation, object keys sorted by their UTF-8 bytes (= Unicode
//! code point order) at every level, `"key": value` with one space after the colon, empty
//! arrays/objects as `[]`/`{}`, exactly one trailing newline.
//!
//! The writer sorts keys itself, so the output never depends on the map type behind
//! [`serde_json::Map`] (BTreeMap by default, insertion order with serde_json's
//! `preserve_order` feature, which another crate in the build could switch on through feature
//! unification) or on `HashMap` iteration order. Strings are escaped by this module, numbers are
//! printed by `serde_json::Number`'s `Display` (integers as digits, floats via `ryu`'s shortest
//! round-trip form – platform independent).

use serde_json::{Number, Value};

/// Serializes `value` canonically, including the trailing newline.
#[must_use]
pub fn to_canonical_bytes(value: &Value) -> Vec<u8> {
    let mut out = String::new();
    write_value(&mut out, value, 0);
    out.push('\n');
    out.into_bytes()
}

fn newline(out: &mut String, indent: usize) {
    out.push('\n');
    for _ in 0..indent {
        out.push_str("  ");
    }
}

fn write_value(out: &mut String, value: &Value, indent: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => write_string(out, s),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, indent + 1);
                write_value(out, item, indent + 1);
            }
            newline(out, indent);
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
            out.push('{');
            for (i, (key, item)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, indent + 1);
                write_string(out, key);
                out.push_str(": ");
                write_value(out, item, indent + 1);
            }
            newline(out, indent);
            out.push('}');
        }
    }
}

/// JSON string escaping: `"` and `\` escaped, control characters as `\b \t \n \f \r` or
/// `\u00xx` (lowercase hex); everything else (including non-ASCII) verbatim.
fn write_string(out: &mut String, s: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{0c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if u32::from(c) < 0x20 => {
                let b = u32::from(c);
                out.push_str("\\u00");
                out.push(char::from(HEX[((b >> 4) & 0xf) as usize]));
                out.push(char::from(HEX[(b & 0xf) as usize]));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Semantic equality used by the importer's "would rewriting lose data" check: objects compare
/// by key (an absent key equals `null`, because optional domain fields are written as `null`),
/// numbers compare by value when one of them is a float (`128.0` = `128`), everything else
/// structurally.
#[must_use]
pub(crate) fn equivalent(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => numbers_equivalent(x, y),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| equivalent(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            let null = Value::Null;
            x.iter()
                .all(|(k, v)| equivalent(v, y.get(k).unwrap_or(&null)))
                && y.iter()
                    .all(|(k, v)| x.contains_key(k) || equivalent(v, &null))
        }
        _ => a == b,
    }
}

fn numbers_equivalent(x: &Number, y: &Number) -> bool {
    if x == y {
        return true;
    }
    if x.is_f64() || y.is_f64() {
        return matches!((x.as_f64(), y.as_f64()), (Some(p), Some(q)) if p == q);
    }
    false
}

/// Deserializes any JSON value and fails on an object with a repeated key. `serde_json`
/// silently keeps the last of duplicate keys, so a file with duplicates would lose data on
/// rewrite; the importer rejects such files instead.
struct NoDuplicateKeys;

impl<'de> serde::Deserialize<'de> for NoDuplicateKeys {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(NoDuplicateKeysVisitor)
    }
}

struct NoDuplicateKeysVisitor;

impl<'de> serde::de::Visitor<'de> for NoDuplicateKeysVisitor {
    type Value = NoDuplicateKeys;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("any JSON value")
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok(NoDuplicateKeys)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok(NoDuplicateKeys)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok(NoDuplicateKeys)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok(NoDuplicateKeys)
    }
    fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
        Ok(NoDuplicateKeys)
    }
    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(NoDuplicateKeys)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<NoDuplicateKeys>()?.is_some() {}
        Ok(NoDuplicateKeys)
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut seen = std::collections::BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !seen.insert(key.clone()) {
                return Err(serde::de::Error::custom(format!("duplicate key {key:?}")));
            }
            map.next_value::<NoDuplicateKeys>()?;
        }
        Ok(NoDuplicateKeys)
    }
}

/// Fails if `bytes` (valid JSON) contains an object with a repeated key.
pub(crate) fn check_no_duplicate_keys(bytes: &[u8]) -> Result<(), String> {
    serde_json::from_slice::<NoDuplicateKeys>(bytes)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, json};

    fn canon(v: &Value) -> String {
        String::from_utf8(to_canonical_bytes(v)).expect("utf-8")
    }

    #[test]
    fn formats_nested_values_with_sorted_keys() {
        let v = json!({
            "b": [1, 2.5, {"z": null, "a": true}],
            "a": {},
            "c": [],
            "d": "x"
        });
        assert_eq!(
            canon(&v),
            "{\n  \"a\": {},\n  \"b\": [\n    1,\n    2.5,\n    {\n      \"a\": true,\n      \"z\": null\n    }\n  ],\n  \"c\": [],\n  \"d\": \"x\"\n}\n"
        );
    }

    /// Would fail if the output followed the map's iteration order: with serde_json's
    /// `preserve_order` feature the map below iterates in insertion order (z, b, a, ...); with
    /// the default BTreeMap it is sorted anyway. Either way the bytes must be identical.
    #[test]
    fn key_order_does_not_depend_on_insertion_order() {
        let keys = ["z", "b", "a", "B", "_conflicts", "ä", "aa", "a_b", "a-b"];
        let mut forward = Map::new();
        for k in keys {
            forward.insert(k.to_owned(), json!(k));
        }
        let mut backward = Map::new();
        for k in keys.iter().rev() {
            backward.insert((*k).to_owned(), json!(k));
        }
        let a = canon(&Value::Object(forward));
        let b = canon(&Value::Object(backward));
        assert_eq!(a, b);
        // Byte order: uppercase < '-' ... '_' < lowercase < non-ASCII.
        let order: Vec<&str> = a
            .lines()
            .filter_map(|l| l.trim().strip_prefix('"'))
            .filter_map(|l| l.split('"').next())
            .collect();
        assert_eq!(
            order,
            ["B", "_conflicts", "a", "a-b", "a_b", "aa", "b", "z", "ä"]
        );
    }

    #[test]
    fn escapes_strings_deterministically() {
        let v = json!("quote\" backslash\\ nl\n cr\r tab\t bell\u{07} del\u{7f} ü 😀 /");
        assert_eq!(
            canon(&v),
            "\"quote\\\" backslash\\\\ nl\\n cr\\r tab\\t bell\\u0007 del\u{7f} ü 😀 /\"\n"
        );
        // The escaped form parses back to the same string.
        let back: Value = serde_json::from_slice(&to_canonical_bytes(&v)).expect("parse");
        assert_eq!(back, v);
    }

    #[test]
    fn output_is_lf_only_without_bom_and_one_trailing_newline() {
        let bytes = to_canonical_bytes(&json!({"a": [1], "notes": "x\r\ny"}));
        assert!(!bytes.contains(&b'\r'));
        assert!(!bytes.starts_with(&[0xef, 0xbb, 0xbf]));
        assert!(bytes.ends_with(b"}\n") && !bytes.ends_with(b"\n\n"));
    }

    #[test]
    fn numbers() {
        assert_eq!(
            canon(&json!([128, 92.5, 92.25, 0, -3])),
            "[\n  128,\n  92.5,\n  92.25,\n  0,\n  -3\n]\n"
        );
    }

    #[test]
    fn duplicate_keys_are_detected_at_every_level() {
        assert!(check_no_duplicate_keys(br#"{"a": 1, "b": [{"c": 1, "d": null}]}"#).is_ok());
        assert!(check_no_duplicate_keys(br#"{"a": 1, "a": 2}"#).is_err());
        assert!(check_no_duplicate_keys(br#"{"x": [{"c": 1, "c": 1}]}"#).is_err());
        assert!(check_no_duplicate_keys(br#"[1, "s", true, null, 2.5, -3]"#).is_ok());
    }

    #[test]
    fn equivalence() {
        assert!(equivalent(&json!({"a": 128.0}), &json!({"a": 128})));
        assert!(equivalent(&json!({"a": null}), &json!({})));
        assert!(equivalent(&json!({}), &json!({"a": null})));
        assert!(!equivalent(&json!({"a": 1}), &json!({})));
        assert!(!equivalent(&json!({"a": {"x": 1}}), &json!({"a": {}})));
        assert!(!equivalent(&json!([1, 2]), &json!([2, 1])));
        assert!(!equivalent(
            &json!(9_007_199_254_740_993_u64),
            &json!(9_007_199_254_740_992_u64)
        ));
    }
}
