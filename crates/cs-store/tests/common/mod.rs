//! Synthetic fixtures shared by the integration tests (no real song data).

#![allow(dead_code)] // not every test file uses every helper

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::str::FromStr;

use cs_domain::arrangement::Arrangement;
use cs_domain::asset::{Asset, AssetHash, AssetMime};
use cs_domain::band::{Band, BandMember, BandSettings, Locale, MemberRole};
use cs_domain::document::{Block, CanvasElement, Chord, ElementKind, Line, PageDocument, Span};
use cs_domain::key::{KeyNotation, MusicalKey};
use cs_domain::library::BandLibrary;
use cs_domain::page::{CanvasSize, Layout, Page, PageStyle};
use cs_domain::personal::{
    PdfFit, PdfView, PersonalBody, PersonalContent, PersonalScope, Rotation,
};
use cs_domain::set::{Set, SetEntry};
use cs_domain::show::{Show, ShowDate, ShowSetEntry};
use cs_domain::song::{Bpm, Song};
use cs_store::Store;

/// A typed ID `0193c3f0-0000-7000-8000-<n as 12 hex digits>`.
pub fn id<T: FromStr>(n: u64) -> T
where
    T::Err: std::fmt::Debug,
{
    format!("0193c3f0-0000-7000-8000-{n:012x}")
        .parse()
        .expect("valid id")
}

/// A synthetic asset hash made of one repeated hex digit.
pub fn hash(c: char) -> AssetHash {
    c.to_string().repeat(64).parse().expect("hash")
}

pub fn key(s: &str) -> MusicalKey {
    MusicalKey::parse(s, KeyNotation::English).expect("key")
}

pub fn temp_store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = Store::open(dir.path().join("store.sqlite3")).expect("open store");
    (dir, store)
}

fn line(text: &str, chords: &[(u32, &str)], voice: Option<&str>) -> Line {
    Line {
        spans: vec![Span {
            text: text.into(),
            voice: voice.map(|v| v.parse().expect("voice")),
            bold: false,
        }],
        chords: chords
            .iter()
            .map(|&(at, symbol)| Chord {
                at,
                symbol: symbol.into(),
            })
            .collect(),
    }
}

fn pdf_view(asset: AssetHash, pages: &[u32]) -> PdfView {
    PdfView {
        asset,
        pdf_pages: pages
            .iter()
            .map(|&p| NonZeroU32::new(p).expect("non-zero"))
            .collect(),
        rotation: Rotation::R90,
        fit: PdfFit::Width,
        zoom_percent: 120,
    }
}

/// IDs of the fixture library for one band; `base` offsets every record ID so two bands can
/// use disjoint IDs (or the same IDs, with the same `base`).
pub struct Ids {
    pub band: cs_domain::id::BandId,
    pub base: u64,
}

impl Ids {
    pub fn new(band: u64, base: u64) -> Self {
        Self {
            band: id(band),
            base,
        }
    }
    pub fn n<T: FromStr>(&self, n: u64) -> T
    where
        T::Err: std::fmt::Debug,
    {
        id(self.base + n)
    }
}

/// A complete, valid library exercising every record type and ordering:
///
/// - member 5, member 6
/// - song 30 (key, BPM, time signature, tags, extra; default arrangement 20) with
///   arrangements 20 (pages 12, 10, 11 in that order) and 21 (page 13)
/// - song 31 with arrangement 22 (no pages, minimal metadata)
/// - set 40: entries 41 (song 30), 42 (song 31, arrangement 22), 43 (song 30 again,
///   arrangement 21, overrides); set 45 (empty)
/// - show 50: slots 51 (set 40, "Set 1"), 52 (set 45), 53 (set 40 again, "Encore")
/// - personal content 100 (member 5, page 10), 101 (member 6, song-wide ChordPro), 102
///   (member 5, PDF view)
/// - assets: PDF 'a' (3 pages), PNG 'b'
pub fn library(ids: &Ids) -> BandLibrary {
    let band = ids.band;
    let n = |k: u64| ids.base + k;
    let page = |pid: u64, arr: u64, layout: Layout, document: PageDocument| Page {
        id: id(n(pid)),
        band_id: band,
        arrangement_id: id(n(arr)),
        layout,
        design: CanvasSize::default(),
        style: PageStyle::default(),
        document,
    };
    let flow = |text: &str| {
        PageDocument::new(vec![Block::Lyrics {
            lines: vec![
                line(text, &[(0, "Am"), (5, "G/B")], Some("voice-2")),
                line("Second line", &[], None),
            ],
        }])
    };
    let canvas = PageDocument::new(vec![Block::Canvas {
        elements: vec![
            CanvasElement {
                x: 0,
                y: 0,
                w: 300,
                h: 200,
                z: 1,
                kind: ElementKind::Image { asset: hash('b') },
            },
            CanvasElement {
                x: 400,
                y: 0,
                w: 600,
                h: 800,
                z: 0,
                kind: ElementKind::PdfView(pdf_view(hash('a'), &[1, 3])),
            },
        ],
    }]);
    let mut song30 = Song::new(id(n(30)), band, "Synthetic Song One", id(n(20)));
    song30.artist = Some("Test Artist".into());
    song30.duration_s = Some(245);
    song30.key = Some(key("F#m"));
    song30.bpm = Some(Bpm::from_hundredths(9250).expect("bpm"));
    song30.time_signature = Some("6/8".parse().expect("time signature"));
    song30.tags = vec!["Rock".into(), "opener".into()];
    song30.notes = Some("capo 2".into());
    song30.extra = BTreeMap::from([
        ("legacy_number".to_owned(), "17".to_owned()),
        ("mood".to_owned(), String::new()),
    ]);
    let arrangement = |aid: u64, song: u64, name: &str, pages: &[u64]| Arrangement {
        id: id(n(aid)),
        band_id: band,
        song_id: id(n(song)),
        name: name.into(),
        page_ids: pages.iter().map(|&p| id(n(p))).collect(),
        key_override: None,
        bpm_override: None,
        notes: None,
    };
    let mut arr21 = arrangement(21, 30, "Acoustic", &[13]);
    arr21.key_override = Some(key("Bb"));
    arr21.bpm_override = Some("80".parse().expect("bpm"));
    arr21.notes = Some(String::new());
    let entry = |eid: u64, song: u64, arr: Option<u64>| SetEntry {
        id: id(n(eid)),
        song_id: id(n(song)),
        arrangement_id: arr.map(|a| id(n(a))),
        key_override: None,
        bpm_override: None,
        note: None,
    };
    let mut e43 = entry(43, 30, Some(21));
    e43.key_override = Some(key("C"));
    e43.bpm_override = Some("120.25".parse().expect("bpm"));
    e43.note = Some("slower ending".into());
    let slot = |sid: u64, set: u64, label: Option<&str>| ShowSetEntry {
        id: id(n(sid)),
        set_id: id(n(set)),
        label: label.map(Into::into),
    };
    let personal =
        |pid: u64, member: u64, scope: PersonalScope, body: PersonalBody| PersonalContent {
            id: id(n(pid)),
            band_id: band,
            member_id: id(n(member)),
            arrangement_id: id(n(20)),
            scope,
            body,
        };
    let member = |mid: u64, name: &str, role: MemberRole, active: bool| BandMember {
        id: id(n(mid)),
        band_id: band,
        display_name: name.into(),
        instruments: vec!["guitar".into(), "vocals".into()],
        role,
        active,
        host_accounts: Vec::new(),
    };
    BandLibrary {
        band: Band {
            id: band,
            name: format!("Test Band {}", ids.base),
            settings: BandSettings {
                locale: Locale::De,
                ..BandSettings::default()
            },
        },
        members: vec![
            member(5, "Member Five", MemberRole::Admin, true),
            member(6, "Member Six", MemberRole::Member, false),
        ],
        songs: vec![
            song30,
            Song::new(id(n(31)), band, "Synthetic Song Two", id(n(22))),
        ],
        arrangements: vec![
            arrangement(20, 30, "Standard", &[12, 10, 11]),
            arr21,
            arrangement(22, 31, "Standard", &[]),
        ],
        pages: vec![
            page(10, 20, Layout::Flow, flow("Verse text here")),
            page(11, 20, Layout::Canvas, canvas),
            page(12, 20, Layout::Flow, flow("Intro text")),
            page(13, 21, Layout::Flow, flow("Acoustic verse")),
        ],
        sets: vec![
            Set {
                id: id(n(40)),
                band_id: band,
                name: "Main Set".into(),
                entries: vec![entry(41, 30, None), entry(42, 31, Some(22)), e43],
            },
            Set {
                id: id(n(45)),
                band_id: band,
                name: "Empty Set".into(),
                entries: vec![],
            },
        ],
        shows: vec![Show {
            id: id(n(50)),
            band_id: band,
            name: "Test Show".into(),
            date: Some(ShowDate::new(2026, 12, 31).expect("date")),
            venue: Some("Test Venue".into()),
            notes: None,
            sets: vec![
                slot(51, 40, Some("Set 1")),
                slot(52, 45, None),
                slot(53, 40, Some("Encore")),
            ],
        }],
        personal_contents: vec![
            personal(
                100,
                5,
                PersonalScope::Page { page_id: id(n(10)) },
                PersonalBody::RichText(flow("My own notes")),
            ),
            personal(
                101,
                6,
                PersonalScope::Song,
                PersonalBody::ChordPro("{title: Synthetic}\n[Am]La la".into()),
            ),
            personal(
                102,
                5,
                PersonalScope::Song,
                PersonalBody::PdfView(pdf_view(hash('a'), &[2])),
            ),
        ],
        assets: vec![
            Asset {
                hash: hash('a'),
                band_id: band,
                mime: AssetMime::Pdf,
                size_bytes: 12_345,
                original_name: "chart.pdf".into(),
                pdf_page_count: Some(3),
            },
            Asset {
                hash: hash('b'),
                band_id: band,
                mime: AssetMime::Png,
                size_bytes: 678,
                original_name: "logo.png".into(),
                pdf_page_count: None,
            },
        ],
    }
}

/// The order `load_library` returns: every collection sorted by ID (assets by hash).
pub fn normalized(mut lib: BandLibrary) -> BandLibrary {
    lib.members.sort_by_key(|r| r.id);
    lib.songs.sort_by_key(|r| r.id);
    lib.arrangements.sort_by_key(|r| r.id);
    lib.pages.sort_by_key(|r| r.id);
    lib.sets.sort_by_key(|r| r.id);
    lib.shows.sort_by_key(|r| r.id);
    lib.personal_contents.sort_by_key(|r| r.id);
    lib.assets.sort_by(|a, b| a.hash.cmp(&b.hash));
    lib
}

/// Saves `lib` in one write.
pub fn save(store: &Store, lib: &BandLibrary) {
    let lib = lib.clone();
    store
        .write(move |w| w.save_library(&lib))
        .expect("save library");
}
