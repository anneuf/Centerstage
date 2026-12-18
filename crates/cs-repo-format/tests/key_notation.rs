//! Band setting `settings.key_notation` (ADR-0018) in `band.json`: written only when it is not
//! `english`, read as `english` when missing; no format version change.

mod common;

use std::collections::BTreeMap;

use common::{asset_bytes, band_a};
use cs_domain::key::KeyNotation;
use cs_repo_format::{
    BandData, ImportError, ImportOutcome, IssueKind, MIN_READER_VERSION, export, import_files,
};
use serde_json::{Value, json};

type Files = BTreeMap<String, Vec<u8>>;

const BAND_FILE: &str = "band.json";

fn files_of(data: &BandData) -> Files {
    export(data)
        .expect("export")
        .to_file_map(&asset_bytes())
        .expect("file map")
}

fn band_json(files: &Files) -> Value {
    serde_json::from_slice(&files[BAND_FILE]).expect("json")
}

fn with_band_json(mut files: Files, v: &Value) -> Files {
    files.insert(
        BAND_FILE.to_owned(),
        serde_json::to_vec_pretty(v).expect("json"),
    );
    files
}

fn import(files: &Files) -> ImportOutcome {
    import_files(files, None).expect("import")
}

fn german() -> BandData {
    let mut data = band_a();
    data.library.band.settings.key_notation = KeyNotation::German;
    data
}

#[test]
fn english_is_omitted_and_read_back_as_english() {
    let data = band_a();
    assert_eq!(
        data.library.band.settings.key_notation,
        KeyNotation::English
    );
    let files = files_of(&data);
    let v = band_json(&files);
    assert!(v["settings"].get("key_notation").is_none(), "{v}");
    let outcome = import(&files);
    assert!(outcome.issues.is_empty(), "{:?}", outcome.issues);
    assert_eq!(
        outcome.data.library.band.settings.key_notation,
        KeyNotation::English
    );
}

#[test]
fn german_round_trips_byte_identically_without_a_version_change() {
    let files = files_of(&german());
    let v = band_json(&files);
    assert_eq!(v["settings"]["key_notation"], json!("german"));
    let manifest: Value = serde_json::from_slice(&files["manifest.json"]).expect("manifest");
    assert_eq!(manifest["format_version"], json!(1));
    assert_eq!(manifest["min_reader_version"], json!(MIN_READER_VERSION));
    assert_eq!(MIN_READER_VERSION, 1);

    let outcome = import(&files);
    assert!(outcome.issues.is_empty(), "{:?}", outcome.issues);
    assert!(outcome.is_writable());
    assert_eq!(
        outcome.data.library.band.settings.key_notation,
        KeyNotation::German
    );
    assert_eq!(files_of(&outcome.data), files, "rewrite is byte-identical");
}

#[test]
fn explicit_english_is_not_data_loss() {
    let files = files_of(&band_a());
    let mut v = band_json(&files);
    v["settings"]["key_notation"] = json!("english");
    let outcome = import(&with_band_json(files, &v));
    assert!(outcome.issues.is_empty(), "{:?}", outcome.issues);
    assert!(outcome.is_writable());
    assert_eq!(
        outcome.data.library.band.settings.key_notation,
        KeyNotation::English
    );
}

#[test]
fn unknown_notation_makes_band_json_invalid() {
    let files = files_of(&band_a());
    let mut v = band_json(&files);
    v["settings"]["key_notation"] = json!("solfege");
    let err = import_files(&with_band_json(files, &v), None).expect_err("invalid band.json");
    assert!(
        matches!(err, ImportError::BandRecord(IssueKind::InvalidRecord(_))),
        "{err}"
    );
}

/// What a reader built before ADR-0018 does with a German band: the field is an unknown nested
/// field for it, so the band record is lossy and the repository is opened read-only (nothing
/// is lost). Simulated here with another unknown settings field.
#[test]
fn unknown_settings_field_blocks_writing() {
    let files = files_of(&band_a());
    let mut v = band_json(&files);
    v["settings"]["future_setting"] = json!("x");
    let outcome = import(&with_band_json(files, &v));
    let kinds: Vec<_> = outcome
        .issues
        .iter()
        .filter(|i| i.path == BAND_FILE)
        .map(|i| i.kind.clone())
        .collect();
    assert_eq!(kinds, vec![IssueKind::WouldLoseData]);
    assert!(!outcome.is_writable());
}
