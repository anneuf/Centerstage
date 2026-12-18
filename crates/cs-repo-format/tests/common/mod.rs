//! Synthetic fixtures shared by the integration tests (no real song data).

#![allow(dead_code)] // not every test file uses every helper

use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use cs_domain::arrangement::Arrangement;
use cs_domain::asset::{Asset, AssetHash, AssetMime};
use cs_domain::band::{Band, BandMember, BandSettings, MemberRole};
use cs_domain::document::{Block, CanvasElement, Chord, ElementKind, Line, PageDocument, Span};
use cs_domain::id::BandId;
use cs_domain::key::{KeyNotation, MusicalKey};
use cs_domain::library::BandLibrary;
use cs_domain::page::{CanvasSize, Layout, Page, PageStyle};
use cs_domain::personal::{
    PdfFit, PdfView, PersonalBody, PersonalContent, PersonalScope, Rotation,
};
use cs_domain::set::{Set, SetEntry};
use cs_domain::show::{Show, ShowDate, ShowSetEntry};
use cs_domain::song::{Bpm, Song};
use cs_repo_format::{BandData, RecordKey, sha256_hex};
use serde_json::json;

/// A typed ID `0193c3f0-0000-7000-8000-<n as 12 hex digits>`.
pub fn id<T: FromStr>(n: u64) -> T
where
    T::Err: std::fmt::Debug,
{
    format!("0193c3f0-0000-7000-8000-{n:012x}")
        .parse()
        .expect("valid id")
}

pub fn band_id() -> BandId {
    id(1)
}

pub fn key(s: &str) -> MusicalKey {
    MusicalKey::parse(s, KeyNotation::English).expect("key")
}

/// Bytes of the synthetic PDF asset (not a real PDF; the format never parses assets).
pub const PDF_BYTES: &[u8] =
    b"%PDF-1.4\n% Synthetic test asset for cs-repo-format (not a real PDF)\n%%EOF\n";

pub fn pdf_hash() -> AssetHash {
    sha256_hex(PDF_BYTES).parse().expect("hash")
}

pub fn asset_bytes() -> BTreeMap<AssetHash, Vec<u8>> {
    BTreeMap::from([(pdf_hash(), PDF_BYTES.to_vec())])
}

fn line(spans: &[(&str, Option<&str>, bool)], chords: &[(u32, &str)]) -> Line {
    Line {
        spans: spans
            .iter()
            .map(|&(text, voice, bold)| Span {
                text: text.into(),
                voice: voice.map(|v| v.parse().expect("voice")),
                bold,
            })
            .collect(),
        chords: chords
            .iter()
            .map(|&(at, symbol)| Chord {
                at,
                symbol: symbol.into(),
            })
            .collect(),
    }
}

/// The golden band "band-a": every record type, a chord-anchored page, a canvas page with a
/// PDF view, personal content (page-scoped rich text, song-wide ChordPro), one PDF asset and
/// a song with `_conflicts`.
///
/// - band 1, members 5 (admin) and 6 (inactive editor)
/// - song 30 (all metadata; default arrangement 20; `_conflicts` on `bpm`), song 31
///   (minimal, BPM 92.5; default arrangement 22)
/// - arrangement 20: pages 11, 10 (order differs from ID order on purpose); arrangement 22:
///   page 12
/// - page 10 flow (two voices, chords), page 11 canvas (text box + PDF view), page 12 flow
/// - set 40 (song 30, song 31 with overrides), show 50 (set 40 twice, labelled)
/// - personal content 100 (member 5, page 10, rich text), 101 (member 6, song, ChordPro)
pub fn band_a() -> BandData {
    let band = band_id();
    let flow_doc = PageDocument::new(vec![Block::Lyrics {
        lines: vec![
            line(
                &[
                    ("Synthetic ", Some("voice-1"), false),
                    ("words", Some("voice-2"), true),
                ],
                &[(0, "Em"), (10, "G/B")],
            ),
            line(&[("", None, false)], &[]),
            line(&[("Ünïcode line – ok", None, false)], &[(2, "C#m7")]),
        ],
    }]);
    let canvas_doc = PageDocument::new(vec![Block::Canvas {
        elements: vec![
            CanvasElement {
                x: 0,
                y: 0,
                w: 700,
                h: 100,
                z: 1,
                kind: ElementKind::TextBox {
                    lines: vec![line(&[("Canvas text", None, false)], &[])],
                },
            },
            CanvasElement {
                x: 750,
                y: 0,
                w: 700,
                h: 1000,
                z: 0,
                kind: ElementKind::PdfView(PdfView {
                    asset: pdf_hash(),
                    pdf_pages: vec![NonZeroU32::new(1).expect("non-zero")],
                    rotation: Rotation::R0,
                    fit: PdfFit::Width,
                    zoom_percent: 100,
                }),
            },
        ],
    }]);
    let page = |pid: u64, arr: u64, layout: Layout, document: PageDocument| Page {
        id: id(pid),
        band_id: band,
        arrangement_id: id(arr),
        layout,
        design: CanvasSize::default(),
        style: PageStyle::default(),
        document,
    };
    let mut song30 = Song::new(id(30), band, "Synthetic Song", id(20));
    song30.artist = Some("Synthetic Artist".into());
    song30.duration_s = Some(225);
    song30.key = Some(key("Em"));
    song30.bpm = Some(Bpm::from_hundredths(12_800).expect("bpm"));
    song30.time_signature = Some("4/4".parse().expect("time signature"));
    song30.tags = vec!["rock".into(), "opener".into()];
    song30.notes = Some("Line one\nLine two \"quoted\"".into());
    song30.extra = BTreeMap::from([
        ("zeta".to_owned(), "last".to_owned()),
        ("alpha".to_owned(), "first".to_owned()),
    ]);
    let mut song31 = Song::new(id(31), band, "Second Synthetic Song", id(22));
    song31.bpm = Some(Bpm::from_hundredths(9_250).expect("bpm"));

    let library = BandLibrary {
        band: Band {
            id: band,
            name: "Synthetic Band".into(),
            settings: BandSettings::default(),
        },
        members: vec![
            BandMember {
                id: id(6),
                band_id: band,
                display_name: "Member B".into(),
                instruments: vec!["bass".into()],
                role: MemberRole::Editor,
                active: false,
                host_accounts: Vec::new(),
            },
            BandMember {
                id: id(5),
                band_id: band,
                display_name: "Member A".into(),
                instruments: vec!["vocals".into(), "guitar".into()],
                role: MemberRole::Admin,
                active: true,
                host_accounts: Vec::new(),
            },
        ],
        songs: vec![song30, song31],
        arrangements: vec![
            Arrangement {
                id: id(20),
                band_id: band,
                song_id: id(30),
                name: "Standard".into(),
                page_ids: vec![id(11), id(10)],
                key_override: None,
                bpm_override: None,
                notes: None,
            },
            Arrangement {
                id: id(22),
                band_id: band,
                song_id: id(31),
                name: "Acoustic".into(),
                page_ids: vec![id(12)],
                key_override: Some(key("Bb")),
                bpm_override: Some("80.5".parse().expect("bpm")),
                notes: Some(String::new()),
            },
        ],
        pages: vec![
            page(10, 20, Layout::Flow, flow_doc.clone()),
            page(11, 20, Layout::Canvas, canvas_doc),
            page(12, 22, Layout::Flow, flow_doc.clone()),
        ],
        sets: vec![Set {
            id: id(40),
            band_id: band,
            name: "Main Set".into(),
            entries: vec![
                SetEntry {
                    id: id(41),
                    song_id: id(30),
                    arrangement_id: None,
                    key_override: None,
                    bpm_override: None,
                    note: None,
                },
                SetEntry {
                    id: id(42),
                    song_id: id(31),
                    arrangement_id: Some(id(22)),
                    key_override: Some(key("C")),
                    bpm_override: Some("120.25".parse().expect("bpm")),
                    note: Some("slower ending".into()),
                },
            ],
        }],
        shows: vec![Show {
            id: id(50),
            band_id: band,
            name: "Synthetic Show".into(),
            date: Some(ShowDate::new(2026, 12, 31).expect("date")),
            venue: Some("Synthetic Hall".into()),
            notes: None,
            sets: vec![
                ShowSetEntry {
                    id: id(51),
                    set_id: id(40),
                    label: Some("Set 1".into()),
                },
                ShowSetEntry {
                    id: id(52),
                    set_id: id(40),
                    label: Some("Encore".into()),
                },
            ],
        }],
        personal_contents: vec![
            PersonalContent {
                id: id(100),
                band_id: band,
                member_id: id(5),
                arrangement_id: id(20),
                scope: PersonalScope::Page { page_id: id(10) },
                body: PersonalBody::RichText(flow_doc),
            },
            PersonalContent {
                id: id(101),
                band_id: band,
                member_id: id(6),
                arrangement_id: id(20),
                scope: PersonalScope::Song,
                body: PersonalBody::ChordPro("{title: Synthetic}\n[Em]La la [G]la".into()),
            },
        ],
        assets: vec![Asset {
            hash: pdf_hash(),
            band_id: band,
            mime: AssetMime::Pdf,
            size_bytes: PDF_BYTES.len() as u64,
            original_name: "synthetic chart.pdf".into(),
            pdf_page_count: Some(1),
        }],
    };
    let mut data = BandData::new(library);
    data.repo.created_by = "centerstage-mk4/test".into();
    let conflicts = json!([{
        "base": 120,
        "kind": "value",
        "local": 128,
        "local_commit": "1111111111111111111111111111111111111111",
        "path": "bpm",
        "remote": 132,
        "remote_commit": "2222222222222222222222222222222222222222"
    }]);
    data.preserved.insert(
        RecordKey::Song(id(30)),
        BTreeMap::from([("_conflicts".to_owned(), conflicts)]),
    );
    data
}

/// `band_a()` as returned by importing its export: canonical (normalized) order, documents in
/// the canonical span form (`band_a` has an empty span, which the writer drops).
pub fn band_a_normalized() -> BandData {
    let mut d = band_a();
    d.normalize();
    d.library.canonicalize_documents();
    d
}

/// Path of the committed golden file set.
pub fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/band-a")
}

/// All files below `root` (relative `/` paths → bytes), skipping `.git`.
pub fn read_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, rel: &str, out: &mut BTreeMap<String, Vec<u8>>) {
        let dir = if rel.is_empty() {
            root.to_path_buf()
        } else {
            root.join(rel)
        };
        for entry in fs::read_dir(dir).expect("read dir") {
            let entry = entry.expect("entry");
            let name = entry.file_name().into_string().expect("utf-8 name");
            if rel.is_empty() && name == ".git" {
                continue;
            }
            let child = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            let ft = entry.file_type().expect("file type");
            if ft.is_dir() {
                walk(root, &child, out);
            } else {
                out.insert(child.clone(), fs::read(root.join(&child)).expect("read"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, "", &mut out);
    out
}

/// Writes a file set below `root` (creating folders).
pub fn write_tree(root: &Path, files: &BTreeMap<String, Vec<u8>>) {
    for (rel, bytes) in files {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create dir");
        }
        fs::write(path, bytes).expect("write");
    }
}

pub fn temp_dir() -> tempfile::TempDir {
    tempfile::tempdir().expect("temp dir")
}
