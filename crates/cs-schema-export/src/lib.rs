//! JSON Schema export of the `cs-domain` record types (M1.3, ADR-0004).
//!
//! Rust is the source of truth for the contracts. This crate turns the `JsonSchema` impls of
//! `cs-domain` (feature `json-schema`) into one schema file per root record type in
//! `packages/contracts/schema/`; `scripts/gen-contracts.mjs` generates the TypeScript types from
//! those files. The local gate (`scripts/check.mjs`) runs `cs-schema-export --check`, so a
//! changed Rust type without regenerated schemas fails the check.
//!
//! Output is deterministic and byte-identical on every OS: object keys sorted recursively,
//! 2-space indentation, LF line endings, trailing newline.
//!
//! The schemas use the serde **deserialize** contract (schemars default): they describe what the
//! Rust side accepts, e.g. `Option` fields may be omitted. Everything the Rust side writes is
//! valid against them (checked by the schema-vs-serde tests).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cs_domain::arrangement::Arrangement;
use cs_domain::asset::Asset;
use cs_domain::band::{Band, BandMember};
use cs_domain::page::Page;
use cs_domain::personal::PersonalContent;
use cs_domain::set::Set;
use cs_domain::show::Show;
use cs_domain::song::Song;
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value};

/// File name suffix of every exported schema.
pub const SCHEMA_SUFFIX: &str = ".schema.json";

/// Base of the `$id` of every schema. An identifier only; nothing is served there.
pub const SCHEMA_ID_BASE: &str = "https://centerstage.local/schema/";

/// One exported root record type.
#[derive(Debug, Clone, Copy)]
pub struct RootType {
    /// File stem, e.g. `personal-content` → `personal-content.schema.json`.
    pub name: &'static str,
    generate: fn() -> Value,
}

impl RootType {
    /// `<name>.schema.json`.
    #[must_use]
    pub fn file_name(&self) -> String {
        format!("{}{SCHEMA_SUFFIX}", self.name)
    }

    /// The schema as a JSON value (with `$id`).
    #[must_use]
    pub fn schema(&self) -> Value {
        let mut schema = (self.generate)();
        if let Value::Object(map) = &mut schema {
            map.insert(
                "$id".to_owned(),
                Value::String(format!("{SCHEMA_ID_BASE}{}", self.file_name())),
            );
        }
        schema
    }

    /// The schema file contents (deterministic, see [`render`]).
    #[must_use]
    pub fn render(&self) -> String {
        render(&self.schema())
    }
}

fn generate<T: JsonSchema>() -> Value {
    let schema = SchemaSettings::draft2020_12()
        .into_generator()
        .into_root_schema_for::<T>();
    schema.to_value()
}

/// Every root record type of the band repository, in a fixed order.
pub const ROOT_TYPES: [RootType; 9] = [
    RootType {
        name: "band",
        generate: generate::<Band>,
    },
    RootType {
        name: "member",
        generate: generate::<BandMember>,
    },
    RootType {
        name: "song",
        generate: generate::<Song>,
    },
    RootType {
        name: "arrangement",
        generate: generate::<Arrangement>,
    },
    RootType {
        name: "page",
        generate: generate::<Page>,
    },
    RootType {
        name: "set",
        generate: generate::<Set>,
    },
    RootType {
        name: "show",
        generate: generate::<Show>,
    },
    RootType {
        name: "personal-content",
        generate: generate::<PersonalContent>,
    },
    RootType {
        name: "asset",
        generate: generate::<Asset>,
    },
];

/// The root type with file stem `name`.
#[must_use]
pub fn root_type(name: &str) -> Option<RootType> {
    ROOT_TYPES.iter().copied().find(|t| t.name == name)
}

/// Returns `value` with all object keys sorted (recursively), independent of the `serde_json`
/// map implementation (`preserve_order` may be enabled by another crate).
#[must_use]
pub fn sort_keys(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let mut out = Map::new();
            for (k, v) in entries {
                out.insert(k.clone(), sort_keys(v));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(sort_keys).collect()),
        other => other.clone(),
    }
}

/// Deterministic text form: sorted keys, 2-space indentation, LF, trailing newline.
#[must_use]
pub fn render(value: &Value) -> String {
    // Serializing a `Value` cannot fail (all keys are strings).
    let mut text = serde_json::to_string_pretty(&sort_keys(value))
        .unwrap_or_else(|e| unreachable!("serializing a JSON value failed: {e}"));
    text.push('\n');
    text
}

/// `packages/contracts/schema` in the workspace (resolved from this crate's manifest dir).
#[must_use]
pub fn default_out_dir() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    // crates/cs-schema-export -> workspace root.
    let root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .unwrap_or(manifest_dir);
    root.join("packages").join("contracts").join("schema")
}

/// One difference between the expected and the existing schema files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drift {
    /// Expected file does not exist.
    Missing(String),
    /// File exists with different contents.
    Differs(String),
    /// A `*.schema.json` file that no root type produces.
    Extra(String),
}

impl std::fmt::Display for Drift {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Drift::Missing(n) => write!(f, "missing:  {n}"),
            Drift::Differs(n) => write!(f, "differs:  {n}"),
            Drift::Extra(n) => write!(f, "extra:    {n}"),
        }
    }
}

/// Schema files in `dir` (names ending in [`SCHEMA_SUFFIX`]), sorted. A missing dir is empty.
fn existing_schema_files(dir: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        if let Some(name) = entry.file_name().to_str()
            && name.ends_with(SCHEMA_SUFFIX)
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// Compares the generated schemas with the files in `dir`; writes nothing.
pub fn check(dir: &Path) -> io::Result<Vec<Drift>> {
    let mut drift = Vec::new();
    for t in ROOT_TYPES {
        let name = t.file_name();
        match fs::read(dir.join(&name)) {
            Ok(bytes) if bytes == t.render().as_bytes() => {}
            Ok(_) => drift.push(Drift::Differs(name)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => drift.push(Drift::Missing(name)),
            Err(e) => return Err(e),
        }
    }
    let expected: Vec<String> = ROOT_TYPES.iter().map(RootType::file_name).collect();
    for name in existing_schema_files(dir)? {
        if !expected.contains(&name) {
            drift.push(Drift::Extra(name));
        }
    }
    Ok(drift)
}

/// What [`write`] did to one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteAction {
    /// Created or replaced (contents changed).
    Written(String),
    /// Already up to date; not touched.
    Unchanged(String),
    /// Stale generated `*.schema.json` file removed.
    Removed(String),
}

/// Writes all schema files into `dir` (created if needed). Each changed file is written to a
/// temporary file and renamed over the old one, so a crash leaves either the old or the new
/// version. Stale `*.schema.json` files (no longer produced) are removed: they are generated
/// artefacts, tracked in Git.
pub fn write(dir: &Path) -> io::Result<Vec<WriteAction>> {
    fs::create_dir_all(dir)?;
    let mut actions = Vec::new();
    for t in ROOT_TYPES {
        let name = t.file_name();
        let path = dir.join(&name);
        let contents = t.render();
        if fs::read(&path).is_ok_and(|old| old == contents.as_bytes()) {
            actions.push(WriteAction::Unchanged(name));
            continue;
        }
        let tmp = dir.join(format!(".{name}.tmp"));
        fs::write(&tmp, contents.as_bytes())?;
        fs::rename(&tmp, &path)?;
        actions.push(WriteAction::Written(name));
    }
    let expected: Vec<String> = ROOT_TYPES.iter().map(RootType::file_name).collect();
    for name in existing_schema_files(dir)? {
        if !expected.contains(&name) {
            fs::remove_file(dir.join(&name))?;
            actions.push(WriteAction::Removed(name));
        }
    }
    Ok(actions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_sorts_keys_recursively_and_ends_with_lf() {
        let v = serde_json::json!({"b": {"z": 1, "a": [{"y": 2, "x": 3}]}, "a": "\u{266F}"});
        assert_eq!(
            render(&v),
            "{\n  \"a\": \"\u{266F}\",\n  \"b\": {\n    \"a\": [\n      {\n        \"x\": 3,\n        \"y\": 2\n      }\n    ],\n    \"z\": 1\n  }\n}\n"
        );
    }

    #[test]
    fn every_root_schema_has_id_title_and_dialect() {
        for t in ROOT_TYPES {
            let s = t.schema();
            assert_eq!(
                s["$id"],
                format!("https://centerstage.local/schema/{}.schema.json", t.name)
            );
            assert!(s["title"].is_string(), "{} has a title", t.name);
            assert_eq!(s["$schema"], "https://json-schema.org/draft/2020-12/schema");
        }
    }

    #[test]
    fn rendering_is_stable() {
        for t in ROOT_TYPES {
            assert_eq!(t.render(), t.render());
            assert!(!t.render().contains('\r'));
        }
    }

    #[test]
    fn check_reports_missing_differing_and_extra_files() {
        let dir =
            std::env::temp_dir().join(format!("cs-schema-export-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let missing = check(&dir).expect("check");
        assert_eq!(missing.len(), ROOT_TYPES.len());
        assert!(missing.iter().all(|d| matches!(d, Drift::Missing(_))));

        write(&dir).expect("write");
        assert_eq!(check(&dir).expect("check"), Vec::new());

        fs::write(dir.join("song.schema.json"), "{}\n").expect("tamper");
        fs::write(dir.join("old.schema.json"), "{}\n").expect("extra");
        let drift = check(&dir).expect("check");
        assert_eq!(
            drift,
            vec![
                Drift::Differs("song.schema.json".to_owned()),
                Drift::Extra("old.schema.json".to_owned())
            ]
        );

        let actions = write(&dir).expect("rewrite");
        assert!(actions.contains(&WriteAction::Written("song.schema.json".to_owned())));
        assert!(actions.contains(&WriteAction::Removed("old.schema.json".to_owned())));
        assert!(actions.contains(&WriteAction::Unchanged("band.schema.json".to_owned())));
        assert_eq!(check(&dir).expect("check"), Vec::new());
        fs::remove_dir_all(&dir).expect("cleanup");
    }
}
