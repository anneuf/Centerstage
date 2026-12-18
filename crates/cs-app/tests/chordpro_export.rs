//! ChordPro export (M3.7a) through the library: an arrangement's library pages as `.cho`,
//! read back by the text import into another arrangement with the same lines, chords and
//! page boundaries; warnings for local drafts; the atomic file write. Synthetic data only.

use cs_app::chordpro_export::{ChordProExport, write_file_atomically};
use cs_app::edit::{ArrangementInput, SongInput};
use cs_app::library::{Library, LibraryError};
use cs_app::text_import::{TextFormat, TextImportPages, propose};
use cs_domain::document::{Block, Chord, Line, PageDocument, Span};
use cs_domain::id::{ArrangementId, BandId, PageId, SongId};
use cs_fixture_gen::{Spec, generate};

struct Env {
    tmp: tempfile::TempDir,
    lib: Library,
    band: BandId,
    song: SongId,
    arr: ArrangementId,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec::default()).expect("fixture");
    let gen_band = &fixture.bands[0];
    let repo = tmp.path().join("repo");
    gen_band.write_repo(&repo).expect("repo");
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    lib.import_repository(&repo).expect("import");
    let band = gen_band.data.library.band.id;
    let created = lib
        .create_song(
            band,
            &SongInput {
                title: "Export: test/song".into(),
                artist: Some("Synthetic Band".into()),
                key: Some("Bb".into()),
                bpm: Some("92.5".into()),
                time_signature: Some("6/8".into()),
                duration_s: Some(200),
                ..SongInput::default()
            },
            "Live",
        )
        .expect("song");
    Env {
        tmp,
        lib,
        band,
        song: created.value.id.parse().expect("song id"),
        arr: created.value.arrangements[0].id.parse().expect("arr id"),
    }
}

fn line(text: &str, chords: &[(u32, &str)]) -> Line {
    Line {
        spans: if text.is_empty() {
            vec![]
        } else {
            vec![Span {
                text: text.into(),
                voice: None,
                bold: false,
            }]
        },
        chords: chords
            .iter()
            .map(|&(at, s)| Chord {
                at,
                symbol: s.into(),
            })
            .collect(),
    }
}

fn doc(lines: Vec<Line>) -> PageDocument {
    PageDocument::new(vec![Block::Lyrics { lines }])
}

impl Env {
    fn revision(&self, page: PageId) -> String {
        self.lib
            .page_detail(self.band, page)
            .expect("detail")
            .revision
            .expect("in library")
    }

    /// A new library page at the end of `arr` with `lines`.
    fn add_page(&self, arr: ArrangementId, lines: Vec<Line>) -> PageId {
        let page: PageId = self
            .lib
            .create_page(self.band, arr, None)
            .expect("create")
            .value
            .page_id
            .parse()
            .expect("id");
        let rev = self.revision(page);
        self.lib
            .save_draft(self.band, page, Some(&rev), &doc(lines))
            .expect("save");
        self.lib
            .finish_page(self.band, page, Some(&rev))
            .expect("finish");
        page
    }

    fn page_lines(&self, page: PageId) -> Vec<Line> {
        let p = self
            .lib
            .page_detail(self.band, page)
            .expect("detail")
            .library
            .expect("library");
        match &p.document.blocks[0] {
            Block::Lyrics { lines } => lines.clone(),
            Block::Canvas { .. } => panic!("lyrics page expected"),
        }
    }

    fn arrangement_lines(&self, arr: ArrangementId) -> Vec<Vec<Line>> {
        self.lib
            .page_list(self.band, arr)
            .expect("list")
            .pages
            .iter()
            .map(|p| self.page_lines(p.id.parse().expect("id")))
            .collect()
    }

    fn export(&self) -> ChordProExport {
        self.lib
            .export_chordpro(self.band, self.arr)
            .expect("export")
    }
}

fn sample_pages() -> Vec<Vec<Line>> {
    vec![
        vec![
            line("Sunny day in the town", &[(0, "Am"), (6, "G/B")]),
            line("", &[]),
            line("Cafe\u{301} 😀 [not a chord]", &[(0, "H7"), (9, "Bb")]),
            line("end", &[(3, "C")]),
        ],
        vec![
            line("{c: literal braces}", &[]),
            line("# not a comment \\", &[(0, "Dm")]),
        ],
    ]
}

#[test]
fn export_and_import_round_trip_through_the_library() {
    let e = env();
    for lines in sample_pages() {
        e.add_page(e.arr, lines);
    }
    let original = e.arrangement_lines(e.arr);
    let export = e.export();
    assert!(export.warnings.is_empty(), "{:?}", export.warnings);
    assert_eq!(export.file_name_suggestion, "Export_ test_song - Live.cho");
    assert!(export.text.starts_with(
        "{title: Export: test/song}\n{subtitle: Live}\n{artist: Synthetic Band}\n{key: Bb}\n{tempo: 92.5}\n\
         {time: 6/8}\n{duration: 3:20}\n"
    ));

    // Import the file into a second arrangement of the same song.
    let target: ArrangementId = e
        .lib
        .create_arrangement(
            e.band,
            e.song,
            &ArrangementInput {
                name: "Imported".into(),
                ..ArrangementInput::default()
            },
        )
        .expect("arrangement")
        .value
        .id
        .parse()
        .expect("id");
    let proposal = propose(
        export.text.as_bytes(),
        Some(&export.file_name_suggestion),
        TextFormat::Auto,
    )
    .expect("proposal");
    assert_eq!(proposal.requested_breaks, proposal.breaks);
    let rev = e
        .lib
        .page_list(e.band, target)
        .expect("list")
        .arrangement_revision;
    let imported = e
        .lib
        .import_text_pages(
            e.band,
            target,
            &rev,
            &TextImportPages {
                lines: proposal.lines,
                breaks: proposal.breaks,
            },
            None,
        )
        .expect("import");
    assert!(imported.value.pages.iter().all(|p| p.in_library));
    assert_eq!(e.arrangement_lines(target), original);
}

#[test]
fn drafts_are_reported_not_exported() {
    let e = env();
    let first = e.add_page(e.arr, vec![line("library text", &[])]);
    e.add_page(e.arr, vec![line("second", &[])]);
    let rev = e.revision(first);
    e.lib
        .save_draft(
            e.band,
            first,
            Some(&rev),
            &doc(vec![line("draft text", &[])]),
        )
        .expect("draft");
    // A draft-only page (an import page that does not fit) belongs to the arrangement but is
    // not in the library yet.
    let rev = e
        .lib
        .page_list(e.band, e.arr)
        .expect("list")
        .arrangement_revision;
    e.lib
        .import_text_pages(
            e.band,
            e.arr,
            &rev,
            &TextImportPages {
                lines: vec![line(&"W".repeat(200), &[])],
                breaks: vec![],
            },
            None,
        )
        .expect("import");
    let export = e.export();
    assert!(export.text.contains("\nlibrary text\n"));
    assert!(!export.text.contains("draft text") && !export.text.contains("WWW"));
    let warnings: Vec<_> = export
        .warnings
        .iter()
        .map(|w| (w.code, w.page, w.count))
        .collect();
    assert_eq!(
        warnings,
        [
            ("draft_not_exported", Some(1), None),
            ("unlisted_drafts_not_exported", None, Some(1)),
        ]
    );
}

#[test]
fn unknown_arrangement_or_band() {
    let e = env();
    assert!(matches!(
        e.lib.export_chordpro(e.band, ArrangementId::new_v7()),
        Err(LibraryError::NotFound(_))
    ));
    assert!(matches!(
        e.lib.export_chordpro(BandId::new_v7(), e.arr),
        Err(LibraryError::UnknownBand(_))
    ));
}

fn dir_names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .expect("dir")
        .map(|d| d.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn export_to_file_is_atomic() {
    let e = env();
    e.add_page(e.arr, vec![line("one", &[(0, "C")])]);
    let out = e.tmp.path().join("out");
    std::fs::create_dir(&out).expect("dir");
    let path = out.join("Song - Live.cho");

    // New file.
    let export = e
        .lib
        .export_chordpro_to_file(e.band, e.arr, &path)
        .expect("write");
    assert_eq!(std::fs::read(&path).expect("read"), export.text.as_bytes());
    assert_eq!(dir_names(&out), ["Song - Live.cho"]);

    // Replaces an existing file.
    std::fs::write(&path, "old content that is longer than the new one").expect("old");
    e.lib
        .export_chordpro_to_file(e.band, e.arr, &path)
        .expect("overwrite");
    assert_eq!(std::fs::read(&path).expect("read"), export.text.as_bytes());
    assert_eq!(dir_names(&out), ["Song - Live.cho"]);

    // A failing rename (the target is a directory) leaves the target and no temp file.
    let blocked = out.join("blocked.cho");
    std::fs::create_dir(&blocked).expect("dir");
    let err = e
        .lib
        .export_chordpro_to_file(e.band, e.arr, &blocked)
        .expect_err("cannot replace a directory");
    assert_eq!(err.code(), "failed");
    assert!(blocked.is_dir());
    assert_eq!(dir_names(&out), ["Song - Live.cho", "blocked.cho"]);

    // A missing folder: nothing is created.
    let missing = out.join("missing").join("x.cho");
    assert!(
        e.lib
            .export_chordpro_to_file(e.band, e.arr, &missing)
            .is_err()
    );
    assert_eq!(dir_names(&out), ["Song - Live.cho", "blocked.cho"]);

    // The helper on its own: no file name.
    assert!(write_file_atomically(&out.join(".."), b"x").is_err());
}
