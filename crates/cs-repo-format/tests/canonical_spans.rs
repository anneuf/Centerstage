//! Canonical span form (ADR-0013 amendment "M3.3b spike", `cs_domain::document`): the writer
//! stores documents canonically; the reader accepts non-canonical files without reporting them
//! as lossy, so older repositories stay readable and writable.

mod common;

use std::collections::BTreeMap;

use common::{asset_bytes, band_a, band_a_normalized, read_tree, temp_dir};
use cs_domain::document::{Block, Line, Span};
use cs_domain::personal::PersonalBody;
use cs_repo_format::canonical::to_canonical_bytes;
use cs_repo_format::{BandData, export, import_dir, import_files, write_to_dir};
use serde_json::{Value, json};

fn file_map(data: &BandData) -> BTreeMap<String, Vec<u8>> {
    export(data)
        .expect("export")
        .to_file_map(&asset_bytes())
        .expect("file map")
}

/// Splits every span of every line into one span per character and adds an empty span in
/// front of each line: the most fragmented form of the same content.
fn fragment(line: &mut Line) {
    let mut spans = Vec::new();
    for s in &line.spans {
        spans.push(Span {
            text: String::new(),
            voice: s.voice.clone(),
            bold: !s.bold,
        });
        for ch in s.text.chars() {
            spans.push(Span {
                text: ch.to_string(),
                voice: s.voice.clone(),
                bold: s.bold,
            });
        }
    }
    line.spans = spans;
}

fn fragmented_band_a() -> BandData {
    let mut data = band_a();
    let fragment_doc = |doc: &mut cs_domain::document::PageDocument| {
        for block in &mut doc.blocks {
            match block {
                Block::Lyrics { lines } => lines.iter_mut().for_each(fragment),
                Block::Canvas { elements } => {
                    for el in elements {
                        if let cs_domain::document::ElementKind::TextBox { lines } = &mut el.kind {
                            lines.iter_mut().for_each(fragment);
                        }
                    }
                }
            }
        }
    };
    for p in &mut data.library.pages {
        fragment_doc(&mut p.document);
    }
    for c in &mut data.library.personal_contents {
        if let PersonalBody::RichText(doc) | PersonalBody::Canvas(doc) = &mut c.body {
            fragment_doc(doc);
        }
    }
    data
}

#[test]
fn export_writes_the_canonical_form() {
    let fragmented = fragmented_band_a();
    assert!(
        fragmented
            .library
            .pages
            .iter()
            .any(|p| !p.document.is_canonical())
    );
    // Same content, different span split: byte-identical files.
    assert_eq!(file_map(&fragmented), file_map(&band_a()));
    // Every written page and personal content is canonical.
    let outcome = import_files(&file_map(&fragmented), None).expect("import");
    assert_eq!(outcome.issues, vec![]);
    assert!(
        outcome
            .data
            .library
            .pages
            .iter()
            .all(|p| p.document.is_canonical())
    );
    assert!(
        outcome
            .data
            .library
            .personal_contents
            .iter()
            .all(cs_domain::personal::PersonalContent::is_canonical)
    );
    assert_eq!(outcome.data, band_a_normalized());
}

#[test]
fn export_does_not_change_the_data_set() {
    let fragmented = fragmented_band_a();
    let before = fragmented.clone();
    let _ = file_map(&fragmented);
    assert_eq!(fragmented, before);
}

/// Rewrites the first lyrics line of every page file with a lyrics block into a
/// non-canonical but equivalent span list (an empty span and a split).
fn hand_edited_files() -> (BTreeMap<String, Vec<u8>>, usize) {
    let mut files = file_map(&band_a());
    let mut edited = 0;
    for (path, bytes) in &mut files {
        if !path.starts_with("pages/") {
            continue;
        }
        let mut v: Value = serde_json::from_slice(bytes).expect("json");
        let Some(spans) = v
            .pointer_mut("/document/blocks/0/lines/0/spans")
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        let first = spans[0].clone();
        let text = first["text"].as_str().expect("text").to_owned();
        let (a, b) = text.split_at(1);
        let mut split = vec![json!({"text": "", "voice": null, "bold": true})];
        for part in [a, b] {
            let mut s = first.clone();
            s["text"] = json!(part);
            split.push(s);
        }
        spans.splice(0..1, split);
        *bytes = to_canonical_bytes(&v);
        edited += 1;
    }
    (files, edited)
}

#[test]
fn non_canonical_files_are_read_without_issues_and_rewritten_canonically() {
    let (files, edited) = hand_edited_files();
    assert!(edited > 0, "the golden band has a lyrics page");
    let outcome = import_files(&files, None).expect("import");
    // Accepted on read: no WouldLoseData (the repository stays writable), content as in the
    // file.
    assert_eq!(outcome.issues, vec![]);
    assert!(outcome.is_writable());
    assert!(
        outcome
            .data
            .library
            .pages
            .iter()
            .any(|p| !p.document.is_canonical())
    );
    // Normalized on write: the canonical files again.
    assert_eq!(file_map(&outcome.data), file_map(&band_a()));

    // Through a directory: the hand-edited files are rewritten once, then nothing changes.
    let dir = temp_dir();
    common::write_tree(dir.path(), &files);
    let imported = import_dir(dir.path(), None).expect("import");
    assert!(imported.is_writable());
    let report = write_to_dir(
        dir.path(),
        &export(&imported.data).expect("export"),
        &BTreeMap::new(),
    )
    .expect("write");
    assert!(!report.is_noop(), "the page files are rewritten");
    assert_eq!(read_tree(dir.path()), file_map(&band_a()));
    let again = import_dir(dir.path(), None).expect("import");
    let report = write_to_dir(
        dir.path(),
        &export(&again.data).expect("export"),
        &BTreeMap::new(),
    )
    .expect("write");
    assert!(report.is_noop(), "{report:?}");
}
