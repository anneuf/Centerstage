//! Byte-for-byte comparison with the committed golden file set `tests/golden/band-a/`.
//!
//! This is the cross-platform determinism proof: the gate runs it on Windows, Linux and
//! macOS against the same committed bytes. To regenerate after a deliberate format change,
//! run
//! `CS_REPO_FORMAT_BLESS=1 cargo test -p cs-repo-format --test golden -- --test-threads=1` and
//! review the diff.

mod common;

use std::fs;

use common::{asset_bytes, band_a, band_a_normalized, golden_dir, read_tree, temp_dir};
use cs_repo_format::{export, import_dir, write_to_dir};

fn bless_requested() -> bool {
    std::env::var_os("CS_REPO_FORMAT_BLESS").is_some()
}

fn expected_tree() -> std::collections::BTreeMap<String, Vec<u8>> {
    let files = export(&band_a()).expect("export");
    files.to_file_map(&asset_bytes()).expect("file map")
}

fn assert_same_tree(
    actual: &std::collections::BTreeMap<String, Vec<u8>>,
    golden: &std::collections::BTreeMap<String, Vec<u8>>,
) {
    let a: Vec<&String> = actual.keys().collect();
    let g: Vec<&String> = golden.keys().collect();
    assert_eq!(a, g, "file list differs from the golden set");
    for (path, bytes) in actual {
        assert!(
            golden[path] == *bytes,
            "{path} differs from the golden file:\n--- actual\n{}\n--- golden\n{}",
            String::from_utf8_lossy(bytes),
            String::from_utf8_lossy(&golden[path])
        );
    }
}

#[test]
fn export_matches_the_golden_files_byte_for_byte() {
    let actual = expected_tree();
    if bless_requested() {
        let dir = golden_dir();
        if dir.exists() {
            fs::remove_dir_all(&dir).expect("remove old golden set");
        }
        fs::create_dir_all(&dir).expect("create golden dir");
        common::write_tree(&dir, &actual);
    }
    let golden = read_tree(&golden_dir());
    assert_same_tree(&actual, &golden);
}

#[test]
fn golden_files_are_canonical_text() {
    for (path, bytes) in read_tree(&golden_dir()) {
        if path.starts_with("assets/") {
            continue;
        }
        assert!(
            !bytes.contains(&b'\r'),
            "{path} contains CR (line endings rewritten?)"
        );
        assert!(!bytes.starts_with(&[0xef, 0xbb, 0xbf]), "{path} has a BOM");
        assert!(
            bytes.ends_with(b"\n") && !bytes.ends_with(b"\n\n"),
            "{path} must end with exactly one newline"
        );
        assert!(std::str::from_utf8(&bytes).is_ok(), "{path} is not UTF-8");
    }
}

#[test]
fn writing_into_an_empty_directory_produces_the_golden_tree() {
    let dir = temp_dir();
    let files = export(&band_a()).expect("export");
    let report = write_to_dir(dir.path(), &files, &asset_bytes()).expect("write");
    assert!(report.unchanged.is_empty() && report.removed.is_empty());
    assert_same_tree(&read_tree(dir.path()), &read_tree(&golden_dir()));
}

#[test]
fn importing_the_golden_files_gives_the_fixture() {
    let outcome = import_dir(&golden_dir(), Some(common::band_id())).expect("import");
    assert_eq!(outcome.issues, vec![], "golden set imports without issues");
    assert!(outcome.is_writable());
    assert_eq!(outcome.data, band_a_normalized());
    assert_eq!(outcome.assets.len(), 1);
    assert_eq!(outcome.assets[0].hash, common::pdf_hash());
}

#[test]
fn golden_set_contains_every_record_type() {
    let tree = read_tree(&golden_dir());
    for prefix in [
        "manifest.json",
        "band.json",
        ".gitignore",
        ".gitattributes",
        "members/",
        "songs/",
        "arrangements/",
        "pages/",
        "sets/",
        "shows/",
        "personal-content/",
        "asset-meta/",
        "assets/",
    ] {
        assert!(
            tree.keys().any(|k| k.starts_with(prefix)),
            "golden set has no {prefix}"
        );
    }
    let conflicts = tree
        .iter()
        .filter(|(k, v)| {
            k.starts_with("songs/") && String::from_utf8_lossy(v).contains("\"_conflicts\"")
        })
        .count();
    assert_eq!(conflicts, 1, "one song carries _conflicts");
}
