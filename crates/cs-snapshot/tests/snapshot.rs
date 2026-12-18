//! `cs-snapshot v1`: determinism, golden bytes, immutability, verification, resolution rules,
//! personal layer and navigation plan equivalence. Synthetic data only (`cs-fixture-gen`).
//!
//! Golden file: `tests/golden/small-show-1.json` (first show of the `small` fixture). It is
//! the cross-platform proof of identical IDs; regenerate after a deliberate format change with
//! `CS_SNAPSHOT_BLESS=1 cargo test -p cs-snapshot --test snapshot golden` and review the diff.

use std::path::PathBuf;

use cs_domain::document::{Block, Chord, Line, Span};
use cs_domain::id::{PageId, PersonalContentId, ShowSetEntryId};
use cs_domain::key::{KeyNotation, MusicalKey};
use cs_domain::library::BandLibrary;
use cs_domain::page::Page;
use cs_domain::personal::{PersonalBody, PersonalContent, PersonalScope};
use cs_domain::show::ShowSetEntry;
use cs_fixture_gen::{GeneratedBand, Profile, Spec, generate};
use cs_live::NavigationPlan;
use cs_repo_format::canonical::to_canonical_bytes;
use cs_repo_format::sha256_hex;
use cs_snapshot::compliance::MAX_LISTED_PAGES;
use cs_snapshot::{
    BuildOptions, PersonalLayer, PersonalResolved, Snapshot, SnapshotError, build_personal_layer,
    build_snapshot,
};
use uuid::Uuid;

fn band(profile: Profile) -> GeneratedBand {
    generate(&Spec { seed: 1, profile })
        .expect("generate")
        .bands
        .remove(0)
}

fn small() -> GeneratedBand {
    band(Profile::Small)
}

fn build(lib: &BandLibrary, show: usize) -> Snapshot {
    build_snapshot(lib, lib.shows[show].id, &BuildOptions::default()).expect("build")
}

fn from_show_digest(lib: &BandLibrary, show: usize) -> u64 {
    NavigationPlan::from_show(&lib.shows[show], &lib.sets, &lib.songs, &lib.arrangements)
        .expect("plan")
        .digest()
}

/// Re-seals edited snapshot JSON with a correct `snapshot_id` (to reach structure checks).
fn reseal(mut v: serde_json::Value) -> Vec<u8> {
    let map = v.as_object_mut().expect("object");
    map.remove("snapshot_id");
    let id = sha256_hex(&to_canonical_bytes(&v));
    v.as_object_mut()
        .expect("object")
        .insert("snapshot_id".into(), id.into());
    to_canonical_bytes(&v)
}

fn json(s: &Snapshot) -> serde_json::Value {
    serde_json::from_slice(&s.to_bytes()).expect("json")
}

#[test]
fn golden_small_first_show() {
    let snap = build(&small().data.library, 0);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/small-show-1.json");
    if std::env::var_os("CS_SNAPSHOT_BLESS").is_some() {
        std::fs::write(&path, snap.to_bytes()).expect("bless");
    }
    let golden = std::fs::read(&path).expect("golden file (bless it first)");
    assert!(
        golden == snap.to_bytes(),
        "snapshot bytes differ from {}",
        path.display()
    );
    // The stored ID is the hash of the body without the ID.
    let loaded = Snapshot::from_bytes(&golden).expect("load golden");
    assert_eq!(loaded.id(), snap.id());
    assert_eq!(snap.id().len(), 64);
}

#[test]
fn deterministic_and_show_specific() {
    for profile in [Profile::Small, Profile::Medium] {
        let lib = band(profile).data.library;
        let mut ids = std::collections::BTreeSet::new();
        for i in 0..lib.shows.len() {
            let a = build(&lib, i);
            let b = build(&lib, i);
            assert_eq!(a.to_bytes(), b.to_bytes());
            assert_eq!(a.id(), b.id());
            assert!(
                ids.insert(a.id().to_owned()),
                "{profile}: two shows, one id"
            );
            // The library order of records does not matter.
            let mut shuffled = lib.clone();
            shuffled.pages.reverse();
            shuffled.songs.reverse();
            shuffled.assets.reverse();
            assert_eq!(build(&shuffled, i).id(), a.id());
        }
    }
}

#[test]
fn navigation_plan_matches_from_show() {
    for profile in [Profile::Small, Profile::Medium] {
        let lib = band(profile).data.library;
        for i in 0..lib.shows.len() {
            let snap = build(&lib, i);
            assert_eq!(snap.navigation_plan().digest(), from_show_digest(&lib, i));
            let loaded = Snapshot::from_bytes(&snap.to_bytes()).expect("load");
            assert_eq!(loaded.navigation_plan().digest(), from_show_digest(&lib, i));
        }
    }
}

#[test]
fn round_trip() {
    let snap = build(&small().data.library, 0);
    let loaded = Snapshot::from_bytes(&snap.to_bytes()).expect("load");
    assert_eq!(loaded, snap);
    assert_eq!(loaded.to_bytes(), snap.to_bytes());
    // Every entry's pages and every page's assets are inside the snapshot.
    for e in loaded.body().sets.iter().flat_map(|s| &s.entries) {
        for p in &e.page_ids {
            let page = loaded.page(*p).expect("page");
            for h in page.document.asset_refs() {
                assert!(loaded.asset(h).is_some());
            }
        }
    }
}

#[test]
fn immutable_after_library_edit() {
    let mut lib = small().data.library;
    let snap = build(&lib, 0);
    let before = snap.to_bytes();
    let entry = snap.body().sets[0].entries[0].clone();
    let song = lib
        .songs
        .iter_mut()
        .find(|s| s.id == entry.song_id)
        .expect("song");
    song.title = "Edited title".into();
    let page_id = entry.page_ids[0];
    lib.pages
        .iter_mut()
        .find(|p| p.id == page_id)
        .expect("page")
        .document
        .blocks
        .clear();
    assert_eq!(snap.to_bytes(), before);
    assert_eq!(snap.body().sets[0].entries[0].title, entry.title);
    assert!(!snap.page(page_id).expect("page").document.blocks.is_empty());
    assert_ne!(build(&lib, 0).id(), snap.id());
}

#[test]
fn tampered_bytes_are_rejected() {
    let snap = build(&small().data.library, 0);
    let bytes = snap.to_bytes();
    let title = &snap.body().sets[0].entries[0].title;
    let text = String::from_utf8(bytes.clone()).expect("utf-8");
    let tampered = text.replacen(&format!("\"{title}\""), "\"Tampered\"", 1);
    assert_ne!(tampered, text);
    assert!(matches!(
        Snapshot::from_bytes(tampered.as_bytes()),
        Err(SnapshotError::IdMismatch { .. })
    ));
    let wrong_id = text.replacen(snap.id(), &"0".repeat(64), 1);
    assert!(matches!(
        Snapshot::from_bytes(wrong_id.as_bytes()),
        Err(SnapshotError::IdMismatch { .. })
    ));

    let mut v = json(&snap);
    v["format_version"] = 2.into();
    assert_eq!(
        Snapshot::from_bytes(&reseal(v)),
        Err(SnapshotError::UnsupportedVersion(2))
    );
    let mut v = json(&snap);
    v["format"] = "cs-other".into();
    assert!(matches!(
        Snapshot::from_bytes(&reseal(v)),
        Err(SnapshotError::UnknownFormat(_))
    ));
    let mut v = json(&snap);
    v["extra"] = 1.into();
    assert!(matches!(
        Snapshot::from_bytes(&reseal(v)),
        Err(SnapshotError::Malformed(_))
    ));
    assert!(matches!(
        Snapshot::from_bytes(b"not json"),
        Err(SnapshotError::Malformed(_))
    ));
}

#[test]
fn structure_is_validated_on_load() {
    let snap = build(&small().data.library, 0);
    // A page removed (correct hash): an entry references a missing page.
    let mut v = json(&snap);
    v["pages"].as_array_mut().expect("pages").pop();
    assert!(Snapshot::from_bytes(&reseal(v)).is_err());
    // Pages out of order.
    let mut v = json(&snap);
    v["pages"].as_array_mut().expect("pages").reverse();
    assert!(matches!(
        Snapshot::from_bytes(&reseal(v)),
        Err(SnapshotError::Structure(_))
    ));
    // An entry without its pages leaves pages unused.
    let mut v = json(&snap);
    let entries = v["sets"][0]["entries"].as_array_mut().expect("entries");
    entries.retain(|e| e["page_ids"].as_array().is_some_and(Vec::is_empty));
    assert_ne!(json(&snap)["sets"][0]["entries"], v["sets"][0]["entries"]);
    assert!(matches!(
        Snapshot::from_bytes(&reseal(v)),
        Err(SnapshotError::Structure(_))
    ));
}

#[test]
fn repeated_set_and_overrides() {
    let mut lib = small().data.library;
    let first = lib.shows[0].sets[0].clone();
    lib.shows[0].sets.push(ShowSetEntry {
        id: ShowSetEntryId::from_uuid(Uuid::from_u128(0xabc)),
        set_id: first.set_id,
        label: Some("Encore".into()),
    });
    let key = MusicalKey::parse_auto("F#m").expect("key");
    let bpm = "133.5".parse().expect("bpm");
    let arr_key = MusicalKey::parse_auto("Bb").expect("key");
    let set = lib
        .sets
        .iter_mut()
        .find(|s| s.id == first.set_id)
        .expect("set");
    assert!(set.entries.len() >= 2);
    set.entries[0].key_override = Some(key);
    set.entries[0].bpm_override = Some(bpm);
    set.entries[0].note = Some("Capo 2".into());
    set.entries[1].key_override = None;
    let second = set.entries[1].clone();
    let arr_id = second.arrangement_id.unwrap_or_else(|| {
        lib.songs
            .iter()
            .find(|s| s.id == second.song_id)
            .expect("song")
            .default_arrangement_id
    });
    lib.arrangements
        .iter_mut()
        .find(|a| a.id == arr_id)
        .expect("arrangement")
        .key_override = Some(arr_key);

    let snap = build(&lib, 0);
    let sets = &snap.body().sets;
    let (a, b) = (&sets[0], sets.last().expect("last"));
    assert_eq!(a.entries, b.entries);
    assert_eq!(b.label, "Encore");
    assert_eq!(b.slot_id, ShowSetEntryId::from_uuid(Uuid::from_u128(0xabc)));
    assert_eq!(a.entries[0].key, Some(key));
    assert_eq!(a.entries[0].bpm, Some(bpm));
    assert_eq!(a.entries[0].note.as_deref(), Some("Capo 2"));
    assert_eq!(a.entries[1].key, Some(arr_key));
    // Pages of the repeated set are stored once.
    let mut ids: Vec<_> = sets
        .iter()
        .flat_map(|s| &s.entries)
        .flat_map(|e| &e.page_ids)
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), snap.body().pages.len());
    assert_eq!(snap.navigation_plan().digest(), from_show_digest(&lib, 0));
    assert_eq!(Snapshot::from_bytes(&snap.to_bytes()).expect("load"), snap);
}

#[test]
fn empty_arrangement_has_zero_pages() {
    let g = small();
    let mut lib = g.data.library;
    let empty = *g.landmarks.empty_arrangements.first().expect("landmark");
    let song = lib
        .arrangements
        .iter()
        .find(|a| a.id == empty)
        .expect("arr")
        .song_id;
    let set_id = lib.shows[0].sets[0].set_id;
    let set = lib.sets.iter_mut().find(|s| s.id == set_id).expect("set");
    set.entries[0].song_id = song;
    set.entries[0].arrangement_id = Some(empty);
    let snap = build(&lib, 0);
    assert!(snap.body().sets[0].entries[0].page_ids.is_empty());
    let plan = snap.navigation_plan();
    let entry = plan.sets()[0].entry(0).expect("entry");
    assert_eq!((entry.page_count, entry.pages()), (0, 1));
    assert_eq!(plan.digest(), from_show_digest(&lib, 0));
    assert_eq!(Snapshot::from_bytes(&snap.to_bytes()).expect("load"), snap);
}

#[test]
fn build_errors_are_typed() {
    let lib = small().data.library;
    let missing = cs_domain::id::ShowId::from_uuid(Uuid::from_u128(0xdead));
    assert_eq!(
        build_snapshot(&lib, missing, &BuildOptions::default()),
        Err(SnapshotError::UnknownShow(missing))
    );
    let mut bad = lib.clone();
    let set_id = bad.shows[0].sets[0].set_id;
    let song_id = cs_domain::id::SongId::from_uuid(Uuid::from_u128(0xbeef));
    let set = bad.sets.iter_mut().find(|s| s.id == set_id).expect("set");
    set.entries[0].song_id = song_id;
    set.entries[0].arrangement_id = None;
    assert_eq!(
        build_snapshot(&bad, bad.shows[0].id, &BuildOptions::default()),
        Err(SnapshotError::UnknownSong(song_id))
    );
    let mut bad = lib.clone();
    bad.shows[0].band_id = cs_domain::id::BandId::from_uuid(Uuid::from_u128(0xf00));
    assert!(matches!(
        build_snapshot(&bad, bad.shows[0].id, &BuildOptions::default()),
        Err(SnapshotError::ForeignBand { .. })
    ));
    let mut bad = lib;
    bad.shows[0].name = " ".into();
    assert!(matches!(
        build_snapshot(&bad, bad.shows[0].id, &BuildOptions::default()),
        Err(SnapshotError::Invalid { .. })
    ));
}

fn content(
    n: u128,
    lib: &BandLibrary,
    member: usize,
    arr: cs_domain::id::ArrangementId,
    scope: PersonalScope,
) -> PersonalContent {
    PersonalContent {
        id: PersonalContentId::from_uuid(Uuid::from_u128(0x7000_0000 + n)),
        band_id: lib.band.id,
        member_id: lib.members[member].id,
        arrangement_id: arr,
        scope,
        body: PersonalBody::ChordPro(format!("[C]note {n}")),
    }
}

#[test]
fn personal_layer_contains_only_the_members_referenced_content() {
    let mut lib = small().data.library;
    assert!(lib.members.len() >= 2);
    // Start from a known state: synthetic contents only.
    lib.personal_contents.clear();
    let snap = build(&lib, 0);
    let entry = snap.body().sets[0].entries[0].clone();
    let in_show = entry.arrangement_id;
    let page = entry.page_ids[0];
    let used: std::collections::BTreeSet<_> = snap
        .body()
        .sets
        .iter()
        .flat_map(|s| &s.entries)
        .map(|e| e.arrangement_id)
        .collect();
    let other_arr = lib
        .arrangements
        .iter()
        .find(|a| !used.contains(&a.id))
        .expect("arrangement outside the show")
        .id;
    let gone = cs_domain::id::PageId::from_uuid(Uuid::from_u128(0x9999));
    lib.personal_contents = vec![
        content(1, &lib, 0, in_show, PersonalScope::Page { page_id: page }),
        content(2, &lib, 0, in_show, PersonalScope::Song),
        content(3, &lib, 0, in_show, PersonalScope::Page { page_id: gone }), // unreferenced
        content(4, &lib, 0, other_arr, PersonalScope::Song),                 // not in this show
        content(5, &lib, 1, in_show, PersonalScope::Page { page_id: page }), // other member
    ];
    // Personal content does not change the shared snapshot.
    assert_eq!(build(&lib, 0).id(), snap.id());

    let m0 = lib.members[0].id;
    let layer = build_personal_layer(&lib, &snap, m0).expect("layer");
    let ids: Vec<u128> = layer
        .body()
        .items
        .iter()
        .map(|c| c.id.as_uuid().as_u128() - 0x7000_0000)
        .collect();
    assert_eq!(ids, [1, 2]);
    assert_eq!(layer.snapshot_id(), snap.id());
    assert_eq!(layer.member_id(), m0);
    assert!(
        matches!(layer.resolve(in_show, page), PersonalResolved::Page(c) if c.id == lib.personal_contents[0].id)
    );
    if let Some(p2) = entry.page_ids.get(1) {
        assert!(matches!(
            layer.resolve(in_show, *p2),
            PersonalResolved::Song(_)
        ));
    }
    assert_eq!(layer.resolve(other_arr, page), PersonalResolved::Shared);

    let m1 = build_personal_layer(&lib, &snap, lib.members[1].id).expect("layer");
    assert_eq!(m1.body().items.len(), 1);
    assert_ne!(m1.id(), layer.id());

    // Round trip, tamper, wrong snapshot.
    let bytes = layer.to_bytes();
    assert_eq!(
        PersonalLayer::from_bytes(&bytes, &snap).expect("load"),
        layer
    );
    let tampered = String::from_utf8(bytes.clone())
        .expect("utf-8")
        .replacen("note 1", "note X", 1);
    assert!(matches!(
        PersonalLayer::from_bytes(tampered.as_bytes(), &snap),
        Err(SnapshotError::IdMismatch { .. })
    ));
    let other_snap = build(&lib, 1);
    assert!(matches!(
        PersonalLayer::from_bytes(&bytes, &other_snap),
        Err(SnapshotError::SnapshotMismatch { .. })
    ));
    assert!(matches!(
        build_personal_layer(
            &lib,
            &snap,
            cs_domain::id::MemberId::from_uuid(Uuid::from_u128(0x1))
        ),
        Err(SnapshotError::UnknownMember(_))
    ));
}

#[test]
fn fixture_personal_content_builds_for_every_member() {
    for profile in [Profile::Small, Profile::Medium] {
        let g = band(profile);
        let lib = &g.data.library;
        let mut total = 0;
        for i in 0..lib.shows.len() {
            let snap = build(lib, i);
            for m in &lib.members {
                let layer = build_personal_layer(lib, &snap, m.id).expect("layer");
                total += layer.body().items.len();
                for c in &layer.body().items {
                    assert_eq!(c.member_id, m.id);
                    assert!(!g.landmarks.unreferenced_contents.contains(&c.id));
                }
                PersonalLayer::from_bytes(&layer.to_bytes(), &snap).expect("load");
            }
        }
        assert!(
            total > 0,
            "{profile}: fixture personal content not exercised"
        );
    }
}

/// ADR-0018: the band's key notation travels in `band.key_notation`; `english` is omitted, so
/// snapshots of English bands keep the bytes and IDs of `cs-snapshot v1` before the field (the
/// golden file above is unchanged).
#[test]
fn key_notation_is_carried_and_omitted_when_english() {
    let lib = small().data.library;
    let english = build(&lib, 0);
    assert_eq!(english.body().band.key_notation, KeyNotation::English);
    assert!(json(&english)["band"].get("key_notation").is_none());

    let mut german_lib = lib.clone();
    german_lib.band.settings.key_notation = KeyNotation::German;
    let german = build(&german_lib, 0);
    assert_eq!(json(&german)["band"]["key_notation"], "german");
    assert_eq!(json(&german)["format_version"], 1);
    assert_ne!(
        german.id(),
        english.id(),
        "the notation is part of the show version"
    );
    let loaded = Snapshot::from_bytes(&german.to_bytes()).expect("load");
    assert_eq!(loaded, german);
    assert_eq!(loaded.body().band.key_notation, KeyNotation::German);

    // An explicit "english" is not the canonical form: the ID recomputed from the typed
    // content (field omitted) differs, so the snapshot is rejected like any altered one.
    let mut v = json(&english);
    v["band"]["key_notation"] = "english".into();
    assert!(matches!(
        Snapshot::from_bytes(&reseal(v)),
        Err(SnapshotError::IdMismatch { .. })
    ));
    // Unknown values are malformed.
    let mut v = json(&english);
    v["band"]["key_notation"] = "solfege".into();
    assert!(matches!(
        Snapshot::from_bytes(&reseal(v)),
        Err(SnapshotError::Malformed(_))
    ));
}

// ---------------------------------------------------------------------------------------------
// Stage compliance (ADR-0013 defence in depth, M3.3e)

/// Lyrics pages of show `show` in show order (first occurrence): (song title, arrangement
/// name, 1-based page number, page ID).
fn lyrics_pages(lib: &BandLibrary, show: usize) -> Vec<(String, String, u32, PageId)> {
    let snap = build(lib, show);
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for e in snap.body().sets.iter().flat_map(|s| &s.entries) {
        for (i, pid) in e.page_ids.iter().enumerate() {
            let page = snap.page(*pid).expect("page");
            let lyrics = page
                .document
                .blocks
                .iter()
                .any(|b| matches!(b, Block::Lyrics { lines } if !lines.is_empty()));
            if seen.insert(*pid) && lyrics {
                out.push((
                    e.title.clone(),
                    e.arrangement_name.clone(),
                    u32::try_from(i + 1).expect("number"),
                    *pid,
                ));
            }
        }
    }
    out
}

fn first_lines(page: &mut Page) -> &mut Vec<Line> {
    page.document
        .blocks
        .iter_mut()
        .find_map(|b| match b {
            Block::Lyrics { lines } if !lines.is_empty() => Some(lines),
            _ => None,
        })
        .expect("lyrics block")
}

fn page_mut(lib: &mut BandLibrary, id: PageId) -> &mut Page {
    lib.pages.iter_mut().find(|p| p.id == id).expect("page")
}

fn text_line(text: &str, chords: Vec<Chord>) -> Line {
    Line {
        spans: vec![Span {
            text: text.into(),
            voice: None,
            bold: false,
        }],
        chords,
    }
}

fn chord(at: u32, symbol: &str) -> Chord {
    Chord {
        at,
        symbol: symbol.into(),
    }
}

/// Makes the page overflow: one line far wider than the stage.
fn overflow(page: &mut Page) {
    first_lines(page).push(text_line(&"W".repeat(300), vec![]));
}

#[test]
fn every_fixture_show_passes_the_stage_check() {
    for profile in [Profile::Small, Profile::Medium] {
        let lib = band(profile).data.library;
        for i in 0..lib.shows.len() {
            assert!(
                build(&lib, i).non_compliant_pages().is_empty(),
                "{profile} show {i}"
            );
        }
    }
}

#[test]
fn a_page_that_does_not_fit_refuses_the_build() {
    let lib = small().data.library;
    let (title, arrangement, number, pid) = lyrics_pages(&lib, 0).remove(1);
    let mut bad = lib.clone();
    overflow(page_mut(&mut bad, pid));
    let err = build_snapshot(&bad, bad.shows[0].id, &BuildOptions::default()).expect_err("refused");
    let SnapshotError::PagesNotCompliant(pages) = &err else {
        panic!("unexpected {err:?}");
    };
    assert_eq!(pages.len(), 1, "{pages:?}");
    let p = &pages[0];
    assert_eq!(
        (&p.song_title, &p.arrangement_name, p.page_number, p.page_id),
        (&title, &arrangement, number, pid)
    );
    assert!(
        p.problems.iter().any(|x| x.code == "line_too_wide"),
        "{:?}",
        p.problems
    );
    let text = err.to_string();
    for part in [
        format!("song \"{title}\""),
        format!("arrangement \"{arrangement}\""),
        format!("page {number}:"),
        "1 page of the show cannot be shown on stage".to_owned(),
        "a line is too wide".to_owned(),
    ] {
        assert!(text.contains(&part), "{part:?} missing in {text:?}");
    }
    // The same library without the edit builds.
    assert!(build_snapshot(&lib, lib.shows[0].id, &BuildOptions::default()).is_ok());
}

#[test]
fn overlapping_chords_and_invalid_structure_are_listed_in_show_order() {
    let lib = small().data.library;
    let pages = lyrics_pages(&lib, 0);
    assert!(pages.len() >= 3, "fixture has too few lyrics pages");
    let mut bad = lib.clone();
    // Page A: two chord labels on neighbouring characters overlap.
    first_lines(page_mut(&mut bad, pages[2].3)).push(text_line(
        "overlap",
        vec![chord(0, "Amaj7"), chord(1, "Dm")],
    ));
    // Page B (earlier in the show): a chord anchored past the line end (structure).
    first_lines(page_mut(&mut bad, pages[0].3)).push(text_line("ab", vec![chord(9, "C")]));
    let err = build_snapshot(&bad, bad.shows[0].id, &BuildOptions::default()).expect_err("refused");
    let SnapshotError::PagesNotCompliant(listed) = &err else {
        panic!("unexpected {err:?}");
    };
    let ids: Vec<PageId> = listed.iter().map(|p| p.page_id).collect();
    assert_eq!(ids, vec![pages[0].3, pages[2].3], "show order");
    assert!(listed[0].problems.iter().any(|p| p.code == "invalid"));
    assert!(
        listed[1]
            .problems
            .iter()
            .any(|p| p.code == "chords_overlap")
    );
    assert!(err.to_string().starts_with("2 pages of the show"), "{err}");
}

#[test]
fn stored_snapshots_are_trusted_on_load_and_can_be_rechecked() {
    let lib = small().data.library;
    let snap = build(&lib, 0);
    assert!(snap.non_compliant_pages().is_empty());
    let (title, _, number, pid) = lyrics_pages(&lib, 0).remove(0);
    // A snapshot built elsewhere (older version, other metrics) with an overflowing page.
    let mut v = json(&snap);
    let pages = v["pages"].as_array_mut().expect("pages");
    let slot = pages
        .iter_mut()
        .find(|p| p["id"] == pid.to_string())
        .expect("page in snapshot");
    let mut page: Page = serde_json::from_value(slot.clone()).expect("page");
    overflow(&mut page);
    *slot = serde_json::to_value(&page).expect("json");
    let loaded = Snapshot::from_bytes(&reseal(v)).expect("trusted on load");
    let found = loaded.non_compliant_pages();
    assert_eq!(found.len(), 1);
    assert_eq!(
        (&found[0].song_title, found[0].page_number, found[0].page_id),
        (&title, number, pid)
    );
}

#[test]
fn the_error_text_lists_at_most_five_pages() {
    let lib = small().data.library;
    let pages = lyrics_pages(&lib, 0);
    assert!(
        pages.len() > MAX_LISTED_PAGES,
        "fixture has too few lyrics pages"
    );
    let mut bad = lib.clone();
    for p in &pages {
        overflow(page_mut(&mut bad, p.3));
    }
    let err = build_snapshot(&bad, bad.shows[0].id, &BuildOptions::default()).expect_err("refused");
    let SnapshotError::PagesNotCompliant(listed) = &err else {
        panic!("unexpected {err:?}");
    };
    assert_eq!(listed.len(), pages.len(), "the value lists all of them");
    let text = err.to_string();
    assert_eq!(text.matches("song \"").count(), MAX_LISTED_PAGES, "{text}");
    assert!(
        text.ends_with(&format!(
            "; and {} more pages",
            pages.len() - MAX_LISTED_PAGES
        )),
        "{text}"
    );
}

// ---- canonical span form (ADR-0013 amendment "M3.3b spike") -------------------------------

/// Splits every non-empty span in two and puts an empty span in front of each line: the same
/// content in a non-canonical span form.
fn fragment_doc(doc: &mut cs_domain::document::PageDocument) {
    for block in &mut doc.blocks {
        let lines: Vec<&mut Line> = match block {
            Block::Lyrics { lines } => lines.iter_mut().collect(),
            Block::Canvas { elements } => elements
                .iter_mut()
                .filter_map(|el| match &mut el.kind {
                    cs_domain::document::ElementKind::TextBox { lines } => Some(lines),
                    _ => None,
                })
                .flat_map(|l| l.iter_mut())
                .collect(),
        };
        for l in lines {
            let mut spans = vec![Span {
                text: String::new(),
                voice: None,
                bold: false,
            }];
            for s in &l.spans {
                let cut = s.text.chars().next().map_or(0, char::len_utf8);
                let (a, b) = s.text.split_at(cut);
                for part in [a, b] {
                    spans.push(Span {
                        text: part.into(),
                        ..s.clone()
                    });
                }
            }
            l.spans = spans;
        }
    }
}

fn fragmented(lib: &BandLibrary) -> BandLibrary {
    let mut lib = lib.clone();
    for p in &mut lib.pages {
        fragment_doc(&mut p.document);
    }
    for c in &mut lib.personal_contents {
        if let PersonalBody::RichText(d) | PersonalBody::Canvas(d) = &mut c.body {
            fragment_doc(d);
        }
    }
    lib
}

#[test]
fn snapshot_id_does_not_depend_on_the_span_split() {
    let b = small();
    let lib = &b.data.library;
    let split = fragmented(lib);
    assert!(split.pages.iter().any(|p| !p.document.is_canonical()));
    for show in 0..lib.shows.len() {
        let a = build(lib, show);
        let c = build(&split, show);
        assert_eq!(a.id(), c.id(), "show {show}");
        assert_eq!(a.to_bytes(), c.to_bytes());
        assert!(c.body().pages.iter().all(|p| p.document.is_canonical()));
        for m in &lib.members {
            let la = build_personal_layer(lib, &a, m.id).expect("layer");
            let lc = build_personal_layer(&split, &c, m.id).expect("layer");
            assert_eq!(la.to_bytes(), lc.to_bytes(), "member {}", m.id);
        }
    }
}

/// A snapshot stored before the canonical form (pages with split or empty spans) keeps
/// verifying against its own bytes: loading never canonicalizes.
#[test]
fn stored_non_canonical_snapshots_still_verify() {
    let b = small();
    let snap = build(&b.data.library, 0);
    let mut v = json(&snap);
    let pages = v["pages"].as_array_mut().expect("pages");
    let mut edited = 0;
    for p in pages.iter_mut() {
        let mut page: Page = serde_json::from_value(p.clone()).expect("page");
        let before = page.clone();
        fragment_doc(&mut page.document);
        if page != before {
            *p = serde_json::to_value(&page).expect("page json");
            edited += 1;
        }
    }
    assert!(edited > 0);
    let bytes = reseal(v);
    let stored_id = json_id(&bytes);
    let loaded = Snapshot::from_bytes(&bytes).expect("old snapshot loads");
    assert_eq!(loaded.id(), stored_id);
    assert_ne!(loaded.id(), snap.id(), "different bytes, different ID");
    assert!(
        loaded
            .body()
            .pages
            .iter()
            .any(|p| !p.document.is_canonical())
    );
    assert_eq!(loaded.to_bytes(), bytes, "kept byte for byte");
}

fn json_id(bytes: &[u8]) -> String {
    let v: serde_json::Value = serde_json::from_slice(bytes).expect("json");
    v["snapshot_id"].as_str().expect("id").to_owned()
}
