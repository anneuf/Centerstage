//! PDF structure, the "no real content" guard, the explicit edge-case inventory of the small
//! (and medium) profile, and the committed fixtures.

use std::collections::BTreeSet;

use cs_domain::document::{Block, ElementKind, Line};
use cs_domain::fit::{FitViolationKind, check_fit};
use cs_domain::key::{Accidental, Letter, Mode};
use cs_domain::library::BandLibrary;
use cs_domain::page::Page;
use cs_domain::personal::{PersonalBody, PersonalScope};
use cs_fixture_gen::metrics::{FixtureMetrics, Units};
use cs_fixture_gen::words::{CHORDS, SHORT_CHORDS, is_known_token, tokens};
use cs_fixture_gen::{Fixture, GeneratedBand, Profile, Spec, committed, generate, pdf};
use serde_json::Value;

fn make(profile: Profile) -> Fixture {
    generate(&Spec { seed: 1, profile }).expect("generate")
}

fn small() -> GeneratedBand {
    make(Profile::Small).bands.remove(0)
}

// ----- PDFs -----

#[test]
fn every_pdf_asset_is_structurally_valid() {
    for profile in Profile::ALL {
        for band in &make(profile).bands {
            for asset in &band.data.library.assets {
                let bytes = &band.assets[&asset.hash];
                assert_eq!(cs_repo_format::sha256_hex(bytes), asset.hash.as_str());
                if asset.mime == cs_domain::asset::AssetMime::Pdf {
                    let info = pdf::inspect(bytes)
                        .unwrap_or_else(|e| panic!("{profile}: PDF {}: {e}", asset.hash));
                    assert_eq!(Some(info.page_count), asset.pdf_page_count);
                } else {
                    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
                }
            }
        }
    }
}

// ----- "no real content" guard -----

/// Keys whose string values are IDs, hashes or fixed vocabulary of the format.
const NON_TEXT_KEYS: &[&str] = &[
    "id",
    "band_id",
    "song_id",
    "arrangement_id",
    "page_id",
    "member_id",
    "set_id",
    "default_arrangement_id",
    "page_ids",
    "hash",
    "asset",
    "schema",
    "layout",
    "mime",
    "type",
    "fit",
    "role",
    "locale",
    "mode",
    "tonic",
    "color",
    "background",
    "voice",
    "font_family",
    "time_signature",
    "date",
    "format",
    "created_by",
];

fn is_chord(s: &str) -> bool {
    CHORDS.contains(&s) || SHORT_CHORDS.contains(&s)
}

/// A whitespace-separated word is allowed if it is a chord symbol, or (after removing
/// `[chord]` groups) all its alphabetic runs are vocabulary words.
fn word_ok(word: &str) -> bool {
    if is_chord(word) {
        return true;
    }
    let mut rest = String::new();
    let mut chars = word.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '[' {
            let inner: String = chars.by_ref().take_while(|&c| c != ']').collect();
            if !is_chord(&inner) {
                return false;
            }
            rest.push(' ');
        } else {
            rest.push(c);
        }
    }
    tokens(&rest).all(is_known_token)
}

fn text_ok(text: &str) -> Result<(), String> {
    match text.split_whitespace().find(|w| !word_ok(w)) {
        Some(w) => Err(format!("unknown word {w:?} in {text:?}")),
        None => Ok(()),
    }
}

fn walk(value: &Value, key: &str, path: &str, errors: &mut Vec<String>) {
    match value {
        Value::String(s) => {
            if key == "symbol" {
                if !is_chord(s) {
                    errors.push(format!("{path}: chord {s:?} not in the chord list"));
                }
            } else if !NON_TEXT_KEYS.contains(&key)
                && let Err(e) = text_ok(s)
            {
                errors.push(format!("{path}: {e}"));
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                walk(v, key, &format!("{path}[{i}]"), errors);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                if key == "extra" && !tokens(k).all(is_known_token) {
                    errors.push(format!("{path}: extra key {k:?}"));
                }
                walk(v, k, &format!("{path}.{k}"), errors);
            }
        }
        _ => {}
    }
}

#[test]
fn all_text_comes_from_the_synthetic_vocabulary() {
    for profile in Profile::ALL {
        for band in &make(profile).bands {
            let mut errors = Vec::new();
            for (path, bytes) in band.file_map().expect("file map") {
                if !path.ends_with(".json") {
                    continue; // assets, and the fixed .gitignore / .gitattributes texts
                }
                let value: Value = serde_json::from_slice(&bytes).expect("json");
                walk(&value, "", &path, &mut errors);
            }
            assert!(
                errors.is_empty(),
                "{profile}: {} non-vocabulary text(s):\n{}",
                errors.len(),
                errors.join("\n")
            );
        }
    }
    for &(path, seed, stanzas) in committed::TEXT_IMPORT_FILES {
        let text = cs_fixture_gen::text_import::overlong_text(seed, stanzas);
        for line in text.lines() {
            text_ok(line).unwrap_or_else(|e| panic!("{path}: {e}"));
        }
    }
}

#[test]
fn guard_rejects_real_words() {
    assert!(text_ok("lorav mintu [Am]velosa").is_ok());
    assert!(text_ok("love me tender").is_err());
    assert!(text_ok("[Xyz]lorav").is_err());
}

// ----- edge cases (small profile) -----

fn all_lines(page: &Page) -> Vec<&Line> {
    page.document.lines().collect()
}

fn text_of(lib: &BandLibrary) -> String {
    let mut s = String::new();
    for song in &lib.songs {
        s.push_str(&song.title);
        s.push_str(song.notes.as_deref().unwrap_or(""));
    }
    for page in &lib.pages {
        for l in all_lines(page) {
            s.push_str(&l.text());
        }
    }
    s
}

fn has_rtl(s: &str) -> bool {
    s.chars()
        .any(|c| ('\u{0590}'..='\u{05FF}').contains(&c) || ('\u{0600}'..='\u{06FF}').contains(&c))
}

#[test]
fn small_contains_every_record_type() {
    let band = small();
    let lib = &band.data.library;
    assert!(!lib.members.is_empty());
    assert!(!lib.songs.is_empty());
    assert!(!lib.arrangements.is_empty());
    assert!(
        lib.pages
            .iter()
            .any(|p| p.layout == cs_domain::page::Layout::Flow)
    );
    assert!(
        lib.pages
            .iter()
            .any(|p| p.layout == cs_domain::page::Layout::Canvas)
    );
    assert!(!lib.sets.is_empty() && !lib.shows.is_empty());
    let kinds: BTreeSet<&str> = lib
        .personal_contents
        .iter()
        .map(|c| match c.body {
            PersonalBody::RichText(_) => "richtext",
            PersonalBody::ChordPro(_) => "chordpro",
            PersonalBody::Canvas(_) => "canvas",
            PersonalBody::PdfView(_) => "pdf_view",
        })
        .collect();
    assert_eq!(kinds.len(), 4);
    let mimes: BTreeSet<&str> = lib.assets.iter().map(|a| a.mime.mime_type()).collect();
    assert!(mimes.contains("application/pdf") && mimes.contains("image/png"));
    let files = band.file_map().expect("files");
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
        assert!(files.keys().any(|k| k.starts_with(prefix)), "no {prefix}");
    }
}

#[test]
fn small_covers_keys_bpm_tags_and_texts() {
    let band = small();
    let lib = &band.data.library;
    let keys: Vec<_> = lib.songs.iter().filter_map(|s| s.key).collect();
    let has = |l: Letter, a: Accidental, m: Mode| {
        keys.iter()
            .any(|k| k.tonic.letter == l && k.tonic.accidental == a && k.mode == m)
    };
    // German H = B natural, German B = B flat (both modes), parsed with KeyNotation::German.
    assert!(has(Letter::B, Accidental::Natural, Mode::Major));
    assert!(has(Letter::B, Accidental::Natural, Mode::Minor));
    assert!(has(Letter::B, Accidental::Flat, Mode::Major));
    assert!(has(Letter::B, Accidental::Flat, Mode::Minor));
    assert!(keys.iter().any(|k| k.tonic.accidental == Accidental::Sharp));
    // Decimal BPM on a song and on a set entry.
    assert!(
        lib.songs
            .iter()
            .any(|s| s.bpm.is_some_and(|b| b.hundredths() % 100 != 0))
    );
    let entries: Vec<_> = lib.sets.iter().flat_map(|s| &s.entries).collect();
    assert!(
        entries
            .iter()
            .any(|e| e.bpm_override.is_some_and(|b| b.hundredths() % 100 != 0))
    );
    assert!(entries.iter().any(|e| e.key_override.is_some()));
    assert!(entries.iter().any(|e| e.note.is_some()));
    assert!(
        lib.arrangements
            .iter()
            .any(|a| a.key_override.is_some() && a.bpm_override.is_some())
    );
    // Tag case variants across songs (never within one song: validation forbids it).
    let tags: Vec<&String> = lib.songs.iter().flat_map(|s| &s.tags).collect();
    assert!(tags.iter().any(|t| *t == "Rock") && tags.iter().any(|t| *t == "rock"));
    // Title lengths 1 and 200; present-but-empty artist; multi-line notes.
    assert!(lib.songs.iter().any(|s| s.title.chars().count() == 1));
    assert!(lib.songs.iter().any(|s| s.title.chars().count() == 200));
    assert!(lib.songs.iter().any(|s| s.artist.as_deref() == Some("")));
    assert!(
        lib.songs
            .iter()
            .any(|s| s.notes.as_deref().is_some_and(|n| n.contains('\n')))
    );
    // Umlauts, ß, emoji (non-BMP), RTL in titles, notes and page lines.
    let unicode = band.landmarks.unicode_song.expect("unicode song");
    let song = lib.songs.iter().find(|s| s.id == unicode).expect("song");
    for s in [&song.title, song.notes.as_ref().expect("notes")] {
        assert!(s.chars().any(|c| "äöüÄÖÜ".contains(c)), "{s}");
        assert!(has_rtl(s), "{s}");
        assert!(s.chars().any(|c| c.len_utf16() == 2), "{s}");
    }
    assert!(song.title.contains('ß') && song.title.contains('"') && song.title.contains('\\'));
    let all = text_of(lib);
    assert!(all.contains('ß') && has_rtl(&all) && all.chars().any(|c| c.len_utf16() == 2));
}

#[test]
fn small_covers_chord_placement_edge_cases() {
    let band = small();
    let lib = &band.data.library;
    let lines: Vec<&Line> = lib.pages.iter().flat_map(all_lines).collect();
    assert!(
        lines
            .iter()
            .any(|l| l.chords.first().is_some_and(|c| c.at == 0))
    );
    assert!(lines.iter().any(|l| {
        l.chords
            .last()
            .is_some_and(|c| c.at as usize == l.utf16_len() && l.utf16_len() > 0)
    }));
    // Dense: many chords on one line.
    assert!(lines.iter().any(|l| l.chords.len() >= 10));
    // German chord symbols.
    assert!(
        lines
            .iter()
            .any(|l| l.chords.iter().any(|c| c.symbol.starts_with('H')))
    );
    // Chord anchored directly after a surrogate pair.
    assert!(lines.iter().any(|l| {
        let text = l.text();
        l.chords.iter().any(|c| {
            let at = c.at as usize;
            let mut units = 0;
            for ch in text.chars() {
                units += ch.len_utf16();
                if units == at {
                    return ch.len_utf16() == 2;
                }
            }
            false
        })
    }));
}

/// Height of a flow page under the fixture metrics, in hundredths of a pixel.
fn flow_height(p: &Page) -> u64 {
    let u = Units::new(p.style.font_size_px, p.style.line_height_px);
    all_lines(p)
        .iter()
        .map(|l| {
            if l.chords.is_empty() {
                u.plain_line()
            } else {
                u.chord_line()
            }
        })
        .sum()
}

#[test]
fn small_has_pages_exactly_at_the_fit_limit() {
    let band = small();
    let lib = &band.data.library;
    let pages: Vec<&Page> = band
        .landmarks
        .fit_limit_pages
        .iter()
        .map(|id| lib.pages.iter().find(|p| p.id == *id).expect("page"))
        .collect();
    assert_eq!(pages.len(), 4);
    // 1 and 2: exactly 1080 px tall (plain lines / lines with chord rows).
    assert_eq!(flow_height(pages[0]), 108_000);
    assert_eq!(flow_height(pages[1]), 108_000);
    assert!(all_lines(pages[1]).iter().all(|l| !l.chords.is_empty()));
    // 3: a line exactly 1497 px wide (usable flow width: canvas 1500 px − 3 px inset) and a
    // chord label ending exactly at 1497 px.
    assert!((cs_domain::fit::FLOW_INSET_X_PX - 3.0).abs() < f32::EPSILON);
    let u = Units::new(30, None);
    let ls = all_lines(pages[2]);
    let w0: u64 = ls[0].spans.iter().map(|s| u.text(&s.text, s.bold)).sum();
    assert_eq!(w0, 149_700);
    let l = ls[1];
    let width: u64 = l.spans.iter().map(|s| u.text(&s.text, s.bold)).sum();
    let last = l.chords.last().expect("chord");
    assert_eq!(width + u.chord(&last.symbol), 149_700);
    // 4: 21 lines at natural line height (the maximum at 42 px).
    assert_eq!(all_lines(pages[3]).len(), 21);
    for p in &pages {
        assert!(check_fit(p, &FixtureMetrics).is_empty());
    }
    // On the height-limit pages, one more line no longer fits.
    for p in [pages[0], pages[1], pages[3]] {
        let mut q = (*p).clone();
        if let Some(Block::Lyrics { lines }) = q.document.blocks.last_mut() {
            let extra = lines.first().cloned().unwrap_or_default();
            lines.push(extra);
        }
        let v = check_fit(&q, &FixtureMetrics);
        assert!(
            v.iter()
                .any(|x| matches!(x.kind, FitViolationKind::TooTall { .. })),
            "page {} should overflow with one more line",
            p.id
        );
    }
    // One more character on the exact-width line overflows.
    let mut q = pages[2].clone();
    if let Some(Block::Lyrics { lines }) = q.document.blocks.first_mut() {
        lines[0].spans[0].text.push('o');
    }
    assert!(
        check_fit(&q, &FixtureMetrics)
            .iter()
            .any(|x| matches!(x.kind, FitViolationKind::LineTooWide { .. }))
    );
}

#[test]
fn small_covers_page_count_and_sparse_edge_cases() {
    let band = small();
    let lib = &band.data.library;
    let lm = &band.landmarks;
    let pages_of = |song| {
        let s = lib.songs.iter().find(|s| s.id == song).expect("song");
        lib.arrangements
            .iter()
            .find(|a| a.id == s.default_arrangement_id)
            .expect("arrangement")
            .page_ids
            .len()
    };
    assert_eq!(pages_of(lm.one_page_song.expect("one page")), 1);
    assert!(pages_of(lm.many_pages_song.expect("many pages")) >= 12);
    let sparse: Vec<&Page> = lm
        .sparse_pages
        .iter()
        .map(|id| lib.pages.iter().find(|p| p.id == *id).expect("page"))
        .collect();
    assert!(sparse[0].document.blocks.is_empty());
    assert!(all_lines(sparse[1]).iter().all(|l| l.text().is_empty()));
    assert!(all_lines(sparse[1]).iter().any(|l| l.spans.is_empty()));
    assert_eq!(all_lines(sparse[2]).len(), 1);
    for id in &lm.empty_arrangements {
        let a = lib.arrangements.iter().find(|a| a.id == *id).expect("arr");
        assert!(a.page_ids.is_empty());
        let song = lib.songs.iter().find(|s| s.id == a.song_id).expect("song");
        assert_ne!(song.default_arrangement_id, a.id);
    }
    assert!(!lm.empty_arrangements.is_empty());
    // Songs with several arrangements.
    assert!(lib.songs.iter().any(|s| {
        lib.arrangements
            .iter()
            .filter(|a| a.song_id == s.id)
            .count()
            >= 3
    }));
}

#[test]
fn small_covers_set_and_show_boundaries() {
    let band = small();
    let lib = &band.data.library;
    let lm = &band.landmarks;
    let set_by_id = |id| lib.sets.iter().find(|s| s.id == id).expect("set");
    let show = lib
        .shows
        .iter()
        .find(|s| s.date.is_some())
        .expect("show with date");
    let s1 = set_by_id(show.sets[0].set_id);
    let s2 = set_by_id(show.sets[1].set_id);
    // ADR-0006: the last song of set 1 is the first song of set 2.
    let boundary = lm.boundary_song.expect("boundary");
    assert_eq!(s1.entries.last().expect("last").song_id, boundary);
    assert_eq!(s2.entries.first().expect("first").song_id, boundary);
    // The same song in several sets, and twice in one set.
    let repeated = lm.repeated_song.expect("repeated");
    assert!(s1.entries.iter().filter(|e| e.song_id == repeated).count() >= 2);
    assert!(s2.entries.iter().any(|e| e.song_id == repeated));
    // A set entry with a non-default arrangement.
    assert!(lib.sets.iter().flat_map(|s| &s.entries).any(|e| {
        let song = lib.songs.iter().find(|s| s.id == e.song_id).expect("song");
        e.arrangement_id
            .is_some_and(|a| a != song.default_arrangement_id)
    }));
    // The same set twice in one show; labels: text, empty, none; a show without date.
    let ids: Vec<_> = show.sets.iter().map(|s| s.set_id).collect();
    assert!(
        ids.iter()
            .any(|id| ids.iter().filter(|x| *x == id).count() > 1)
    );
    let labels: Vec<Option<&str>> = lib
        .shows
        .iter()
        .flat_map(|s| s.sets.iter().map(|x| x.label.as_deref()))
        .collect();
    assert!(labels.contains(&None) && labels.contains(&Some("")));
    assert!(
        lib.shows
            .iter()
            .any(|s| s.date.is_none() && s.venue.is_none())
    );
    // An empty set that no show uses.
    let empty = lm.empty_set.expect("empty set");
    assert!(set_by_id(empty).entries.is_empty());
    assert!(
        lib.shows
            .iter()
            .all(|s| s.sets.iter().all(|x| x.set_id != empty))
    );
}

#[test]
fn small_covers_pdf_and_personal_content_edge_cases() {
    let band = small();
    let lib = &band.data.library;
    let lm = &band.landmarks;
    // Multi-page PDF; a view with several PDF pages (local sub-navigation); rotation; an image.
    assert!(
        lib.assets
            .iter()
            .any(|a| a.pdf_page_count.is_some_and(|n| n >= 4))
    );
    let views: Vec<_> = lib
        .pages
        .iter()
        .flat_map(|p| &p.document.blocks)
        .filter_map(|b| match b {
            Block::Canvas { elements } => Some(elements),
            Block::Lyrics { .. } => None,
        })
        .flatten()
        .filter_map(|e| match &e.kind {
            ElementKind::PdfView(v) => Some(v),
            _ => None,
        })
        .collect();
    assert!(views.iter().any(|v| v.pdf_pages.len() >= 2));
    assert!(views.iter().any(|v| v.rotation.degrees() != 0));
    assert!(lm.pdf_pages.len() >= 5 && !lm.image_pages.is_empty());
    // Every personal content kind for several members.
    let members_with = |kind: fn(&PersonalBody) -> bool| {
        lib.personal_contents
            .iter()
            .filter(|c| kind(&c.body))
            .map(|c| c.member_id)
            .collect::<BTreeSet<_>>()
            .len()
    };
    assert!(members_with(|b| matches!(b, PersonalBody::RichText(_))) >= 3);
    assert!(members_with(|b| matches!(b, PersonalBody::ChordPro(_))) >= 3);
    assert!(members_with(|b| matches!(b, PersonalBody::Canvas(_))) >= 3);
    assert!(members_with(|b| matches!(b, PersonalBody::PdfView(_))) >= 3);
    assert!(
        lib.personal_contents
            .iter()
            .any(|c| c.scope == PersonalScope::Song)
    );
    // ADR-0007 mapping: one member, pages 1–3 → PDF page 1, page 4 → PDF page 2.
    let many = lm.many_pages_song.expect("many");
    let song = lib.songs.iter().find(|s| s.id == many).expect("song");
    let arr = lib
        .arrangements
        .iter()
        .find(|a| a.id == song.default_arrangement_id)
        .expect("arr");
    let mapped: Vec<u32> = arr.page_ids[..4]
        .iter()
        .map(|p| {
            lib.personal_contents
                .iter()
                .find_map(|c| match (&c.scope, &c.body) {
                    (PersonalScope::Page { page_id }, PersonalBody::PdfView(v)) if page_id == p => {
                        Some(v.pdf_pages[0].get())
                    }
                    _ => None,
                })
                .expect("mapping")
        })
        .collect();
    assert_eq!(mapped, [1, 1, 1, 2]);
    // Unreferenced content: its page no longer exists; reported, not an integrity error.
    assert_eq!(lib.validate_integrity(), Ok(()));
    let unref: BTreeSet<_> = lib
        .unreferenced_personal_content()
        .iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(unref, lm.unreferenced_contents.iter().copied().collect());
    for p in &lm.removed_pages {
        assert!(lib.pages.iter().all(|x| x.id != *p));
    }
    // The inactive member keeps content.
    let inactive = lib
        .members
        .iter()
        .find(|m| !m.active)
        .expect("inactive member");
    assert!(
        lib.personal_contents
            .iter()
            .any(|c| c.member_id == inactive.id)
    );
    let roles: BTreeSet<_> = lib.members.iter().map(|m| m.role).collect();
    assert_eq!(roles.len(), 3);
}

#[test]
fn medium_is_a_realistic_band_with_the_edge_cases() {
    let f = make(Profile::Medium);
    let band = &f.bands[0];
    let lib = &band.data.library;
    assert_eq!(lib.songs.len(), 40);
    assert_eq!(lib.members.len(), 5);
    assert_eq!(lib.shows.len(), 2);
    assert!(lib.arrangements.len() > lib.songs.len());
    assert!(lib.sets.iter().all(|s| s.entries.len() >= 7));
    let lm = &band.landmarks;
    assert!(lm.many_pages_song.is_some() && lm.boundary_song.is_some());
    assert_eq!(lm.fit_limit_pages.len(), 4);
    assert_eq!(lm.unreferenced_contents.len(), 2);
}

// ----- committed fixtures -----
//
// The byte-for-byte comparison with tests/fixtures is the gate step "fixtures drift"
// (`cs-fixture-gen check`), deliberately not repeated here, so a hand-edited fixture fails
// exactly there. These tests cover the drift logic and the text properties.

#[test]
fn drift_detection_reports_missing_unexpected_and_changed_files() {
    use std::collections::BTreeMap;
    let expected = committed::expected_files().expect("expected");
    let mut actual: BTreeMap<String, Vec<u8>> = expected.clone();
    assert!(committed::diff(&expected, &actual).is_empty());
    let first = expected.keys().next().expect("a file").clone();
    let last = expected.keys().last().expect("a file").clone();
    actual.remove(&first);
    if let Some(b) = actual.get_mut(&last) {
        b[0] ^= 1;
    }
    actual.insert("repos/small/stray.json".into(), b"{}\n".to_vec());
    let d = committed::diff(&expected, &actual);
    assert_eq!(d.len(), 3, "{d:?}");
    assert!(d.contains(&committed::Drift::Missing(first)));
    assert!(d.contains(&committed::Drift::Differs(last)));
    assert!(d.contains(&committed::Drift::Unexpected(
        "repos/small/stray.json".into()
    )));
}

#[test]
fn bless_then_check_in_a_temp_dir() {
    let dir = tempfile::tempdir().expect("temp");
    let n = committed::bless(dir.path()).expect("bless");
    assert_eq!(n, committed::expected_files().expect("expected").len());
    assert_eq!(committed::check(dir.path()).expect("check"), vec![]);
    // Hand-edit one byte → reported.
    let path = dir.path().join("repos/small/manifest.json");
    let mut bytes = std::fs::read(&path).expect("read");
    bytes[5] ^= 0x20;
    std::fs::write(&path, bytes).expect("write");
    assert_eq!(
        committed::check(dir.path()).expect("check"),
        vec![committed::Drift::Differs(
            "repos/small/manifest.json".into()
        )]
    );
}

#[test]
fn committed_text_files_are_canonical() {
    let files = committed::read_managed(&committed::default_fixtures_dir()).expect("read");
    assert!(!files.is_empty());
    let mut total = 0usize;
    for (path, bytes) in &files {
        total += bytes.len();
        if path.contains("/assets/") {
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
    }
    assert!(
        total < 2 * 1024 * 1024,
        "committed fixtures are {total} bytes"
    );
}

#[test]
fn writer_output_equals_the_blessed_tree() {
    // `bless` writes the export file map as plain bytes; cs-repo-format's writer produces
    // the same tree.
    let f = make(Profile::Small);
    let dir = tempfile::tempdir().expect("temp");
    f.bands[0].write_repo(dir.path()).expect("write");
    let mut written = std::collections::BTreeMap::new();
    for (path, bytes) in committed::expected_files().expect("expected") {
        if let Some(rest) = path.strip_prefix("repos/small/") {
            written.insert(rest.to_owned(), bytes);
        }
    }
    let mut on_disk = std::collections::BTreeMap::new();
    collect(dir.path(), "", &mut on_disk);
    assert_eq!(on_disk, written);
}

fn collect(
    root: &std::path::Path,
    rel: &str,
    out: &mut std::collections::BTreeMap<String, Vec<u8>>,
) {
    let dir = root.join(rel);
    for e in std::fs::read_dir(&dir).expect("read dir") {
        let e = e.expect("entry");
        let name = e.file_name().to_string_lossy().into_owned();
        let child = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        if e.file_type().expect("type").is_dir() {
            collect(root, &child, out);
        } else {
            out.insert(child, std::fs::read(e.path()).expect("read"));
        }
    }
}
