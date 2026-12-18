//! Text and ChordPro import (M3.3d): proposal from synthetic files, creating the pages in an
//! arrangement (library pages + draft-only pages, one journal step, undo, stale revision),
//! and the "never discard text" property on random synthetic inputs. No real songs.

use std::collections::BTreeMap;

use cs_app::edit::{ArrangementInput, EditAction, SongInput};
use cs_app::library::{Library, LibraryError};
use cs_app::text_import::{
    Encoding, ImportProposal, TextFormat, TextImportError, TextImportPages, propose, repaginate,
};
use cs_domain::document::{Block, Line};
use cs_domain::id::{ArrangementId, BandId, PageId, SongId};
use cs_fixture_gen::{Spec, generate};

const SAMPLE: &[u8] = include_bytes!("samples/synthetic-song.cho");

struct Env {
    _tmp: tempfile::TempDir,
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
                title: "Text import test".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    Env {
        _tmp: tmp,
        lib,
        band,
        song: created.value.id.parse().expect("song id"),
        arr: created.value.arrangements[0].id.parse().expect("arr id"),
    }
}

impl Env {
    fn arr_revision(&self, arr: ArrangementId) -> String {
        self.lib
            .page_list(self.band, arr)
            .expect("list")
            .arrangement_revision
    }

    fn new_arrangement(&self, name: &str) -> ArrangementId {
        self.lib
            .create_arrangement(
                self.band,
                self.song,
                &ArrangementInput {
                    name: name.into(),
                    ..ArrangementInput::default()
                },
            )
            .expect("arrangement")
            .value
            .id
            .parse()
            .expect("id")
    }

    /// The lines of a page: library version if it has one, else its draft.
    fn page_lines(&self, page: PageId) -> Vec<Line> {
        let d = self.lib.page_detail(self.band, page).expect("detail");
        let p = d
            .library
            .or(d.draft.map(|d| d.page))
            .expect("library or draft");
        match &p.document.blocks[0] {
            Block::Lyrics { lines } => lines.clone(),
            Block::Canvas { .. } => panic!("flow page expected"),
        }
    }
}

fn pid(s: &str) -> PageId {
    s.parse().expect("page id")
}

fn texts(lines: &[Line]) -> Vec<String> {
    lines.iter().map(Line::text).collect()
}

fn input(p: &ImportProposal) -> TextImportPages {
    TextImportPages {
        lines: p.lines.clone(),
        breaks: p.breaks.clone(),
    }
}

// ---- proposal --------------------------------------------------------------------------------

#[test]
fn synthetic_chordpro_sample() {
    let p = propose(SAMPLE, Some("synthetic-song.cho"), TextFormat::Auto).expect("proposal");
    assert_eq!(p.format, TextFormat::ChordPro);
    assert_eq!(p.encoding, Encoding::Utf8);
    let meta: Vec<(&str, &str)> = p
        .metadata_suggestions
        .iter()
        .map(|m| (m.field, m.value.as_str()))
        .collect();
    assert_eq!(
        meta,
        [
            ("title", "Synthetic Song Alpha"),
            ("subtitle", "Test fixture"),
            ("artist", "The Placeholder Band"),
            ("key", "Am"),
            ("tempo", "96"),
            ("time", "4/4"),
        ]
    );
    let notes: Vec<&str> = p.notes.iter().map(|n| n.code).collect();
    assert_eq!(
        notes,
        [
            "file_comment",
            "directive_not_imported", // capo
            "bracket_kept_as_text",   // [*annotation]
            "chorus_reference",
            "directive_not_imported", // x_custom_setting
            "unknown_directive",
        ]
    );
    // Every note names its source line and text.
    assert!(p.notes.iter().all(|n| n.line.is_some() && n.text.is_some()));
    // The requested break before the bridge is a break; all pages fit.
    assert!(!p.requested_breaks.is_empty());
    assert!(p.requested_breaks.iter().all(|b| p.breaks.contains(b)));
    assert!(p.pages.iter().all(|pg| pg.fits), "{:#?}", p.pages);
    let last = p.pages.last().expect("pages");
    assert_eq!(
        texts(&last.lines),
        ["Bridge", "Bridge line one", "Bridge line two"]
    );
    // Chords anchored at the following character, as typed.
    let first = &p.pages[0].lines[1];
    assert_eq!(first.text(), "Line one of the first verse");
    let chords: Vec<(u32, &str)> = first
        .chords
        .iter()
        .map(|c| (c.at, c.symbol.as_str()))
        .collect();
    assert_eq!(chords, [(0, "Am"), (16, "G")]);
    // Comment and tab line kept as text; the tab line without chords.
    let all: Vec<String> = p.pages.iter().flat_map(|pg| texts(&pg.lines)).collect();
    assert!(all.contains(&"Solo 2x".to_owned()));
    assert!(all.contains(&"e|--0--3--|[not a chord]".to_owned()));
    // JSON shape for the UI.
    let json = serde_json::to_value(&p).expect("json");
    for key in [
        "format",
        "encoding",
        "lines",
        "sourceLines",
        "breaks",
        "blockStarts",
        "requestedBreaks",
        "pages",
        "notes",
        "metadataSuggestions",
    ] {
        assert!(json.get(key).is_some(), "{key}");
    }
    assert_eq!(json["format"], "chordpro");
    assert_eq!(json["encoding"], "utf8");
    assert_eq!(json["pages"][0]["fits"], true);
    assert!(json["pages"][0]["firstLine"].is_u64());
}

#[test]
fn windows_1252_text_is_reported() {
    // "Strophe über Grüße" with CRLF, Windows-1252.
    let p = propose(
        b"Strophe \xFCber\r\nGr\xFC\xDFe\r\n",
        Some("x.txt"),
        TextFormat::Auto,
    )
    .expect("proposal");
    assert_eq!(p.encoding, Encoding::Windows1252);
    assert_eq!(texts(&p.pages[0].lines), ["Strophe über", "Grüße"]);
    assert_eq!(
        serde_json::to_value(p.encoding).expect("json"),
        "windows1252"
    );
}

#[test]
fn binaries_and_oversized_files_are_refused_clearly() {
    let e = propose(
        b"\x89PNG\r\n\x1a\n\x00\x00",
        Some("x.png"),
        TextFormat::Auto,
    )
    .expect_err("binary");
    assert_eq!(e, TextImportError::Binary);
    assert_eq!(e.code(), "binary");
    let e = propose(&vec![b'a'; (1 << 20) + 1], None, TextFormat::Auto).expect_err("size");
    assert_eq!(e.code(), "too_large");
}

// ---- creating the pages ----------------------------------------------------------------------

#[test]
fn fitting_pages_go_to_the_library_at_the_position_with_undo() {
    let env = env();
    // Two existing pages; import between them.
    for _ in 0..2 {
        env.lib.create_page(env.band, env.arr, None).expect("page");
    }
    let before: Vec<String> = env
        .lib
        .page_list(env.band, env.arr)
        .expect("list")
        .pages
        .iter()
        .map(|p| p.id.clone())
        .collect();
    let p = propose(SAMPLE, Some("s.cho"), TextFormat::Auto).expect("proposal");
    let rev = env.arr_revision(env.arr);
    let done = env
        .lib
        .import_text_pages(env.band, env.arr, &rev, &input(&p), Some(1))
        .expect("import");
    let n = p.pages.len();
    assert!(n >= 2);
    assert!(done.value.pages.iter().all(|pg| pg.in_library));
    let ids: Vec<String> = done.value.list.pages.iter().map(|p| p.id.clone()).collect();
    assert_eq!(ids.len(), 2 + n);
    assert_eq!(ids[0], before[0]);
    assert_eq!(ids[n + 1], before[1]);
    for (k, imported) in done.value.pages.iter().enumerate() {
        assert_eq!(imported.page_id, ids[1 + k]);
        assert_eq!(imported.number, Some(u32::try_from(k + 2).expect("small")));
        assert_eq!(
            texts(&env.page_lines(pid(&imported.page_id))),
            texts(&p.pages[k].lines)
        );
    }
    assert!(done.value.list.unlisted_drafts.is_empty());
    // One undo step; outbox has the arrangement and every page.
    let undo = done.undo.expect("undo entry");
    assert_eq!(undo.action, EditAction::ImportText);
    assert_eq!(undo.page_id.as_deref(), Some(ids[1].as_str()));
    assert_eq!(undo.page_number, Some(2));
    let pending = env.lib.pending_changes(env.band).expect("pending");
    for imported in &done.value.pages {
        assert!(
            pending
                .iter()
                .any(|r| r.record_type == "page" && r.record_id == imported.page_id)
        );
    }
    assert_eq!(
        serde_json::to_value(&undo).expect("json")["action"],
        "import_text"
    );
    // Undo removes the imported pages again.
    env.lib.undo(env.band, undo.id).expect("undo");
    let after: Vec<String> = env
        .lib
        .page_list(env.band, env.arr)
        .expect("list")
        .pages
        .iter()
        .map(|p| p.id.clone())
        .collect();
    assert_eq!(after, before);
}

#[test]
fn unfit_pages_become_draft_only_pages() {
    let env = env();
    let long = "W".repeat(150);
    let text = format!("Verse one\nshort\n\n{long}\n\nVerse three\n");
    let p = propose(text.as_bytes(), None, TextFormat::Text).expect("proposal");
    // One page: the over-long line is in the same page (blocks fit by height).
    assert_eq!(p.pages.len(), 1);
    assert!(!p.pages[0].fits);
    // The user splits it into three pages.
    let breaks = vec![3, 5];
    let pages = repaginate(&p.lines, &breaks).expect("repaginate");
    assert_eq!(
        pages.iter().map(|pg| pg.fits).collect::<Vec<_>>(),
        [true, false, true]
    );
    let rev = env.arr_revision(env.arr);
    let done = env
        .lib
        .import_text_pages(
            env.band,
            env.arr,
            &rev,
            &TextImportPages {
                lines: p.lines.clone(),
                breaks,
            },
            None,
        )
        .expect("import");
    let created = &done.value.pages;
    assert_eq!(
        created.iter().map(|c| c.in_library).collect::<Vec<_>>(),
        [true, false, true]
    );
    assert_eq!(created[1].number, None);
    let draft_id = pid(&created[1].page_id);
    assert_eq!(done.value.list.pages.len(), 2);
    assert_eq!(
        done.value.list.unlisted_drafts,
        [created[1].page_id.clone()]
    );
    // The draft-only page holds the text and reports why it does not fit.
    let detail = env.lib.page_detail(env.band, draft_id).expect("detail");
    assert!(detail.library.is_none());
    let draft = detail.draft.expect("draft");
    assert_eq!(draft.base_revision, None);
    assert!(!draft.fit.fits);
    assert_eq!(draft.fit.problems[0].code, "line_too_wide");
    assert_eq!(texts(&env.page_lines(draft_id)), [long]);
    let summaries = env.lib.page_drafts(env.band).expect("drafts");
    assert!(
        summaries
            .iter()
            .any(|d| d.page_id == created[1].page_id && !d.in_library)
    );
    // Undo removes the library pages; the draft-only page stays (device-local, may hold edits).
    env.lib
        .undo(env.band, done.undo.expect("undo").id)
        .expect("undo");
    let list = env.lib.page_list(env.band, env.arr).expect("list");
    assert!(list.pages.is_empty());
    assert_eq!(list.unlisted_drafts, [created[1].page_id.clone()]);
    // Fixed in the editor, it enters the library at the end.
    let mut doc = draft.page.document.clone();
    if let Block::Lyrics { lines } = &mut doc.blocks[0] {
        lines[0].spans[0].text = "W".repeat(20);
    }
    env.lib
        .save_draft(env.band, draft_id, None, &doc)
        .expect("save");
    env.lib
        .finish_page(env.band, draft_id, None)
        .expect("finish");
    let list = env.lib.page_list(env.band, env.arr).expect("list");
    assert_eq!(list.pages.len(), 1);
    assert!(list.unlisted_drafts.is_empty());
}

#[test]
fn nothing_fits_gives_drafts_and_no_undo_entry() {
    let env = env();
    let wide = "W".repeat(200);
    let text = format!("line 1\n{wide}\nline 3\n");
    let p = propose(text.as_bytes(), None, TextFormat::Text).expect("proposal");
    assert_eq!(p.pages.len(), 1);
    assert!(!p.pages[0].fits);
    let undo_before = env.lib.undo_history(env.band, 1000).expect("history").len();
    let rev = env.arr_revision(env.arr);
    let done = env
        .lib
        .import_text_pages(env.band, env.arr, &rev, &input(&p), None)
        .expect("import");
    assert!(done.undo.is_none());
    assert_eq!(done.value.list.unlisted_drafts.len(), 1);
    assert_eq!(
        env.lib.undo_history(env.band, 1000).expect("history").len(),
        undo_before
    );
    // The arrangement is unchanged.
    assert_eq!(env.arr_revision(env.arr), rev);
}

#[test]
fn stale_revision_and_bad_input_write_nothing() {
    let env = env();
    let p = propose(b"a\n\nb", None, TextFormat::Text).expect("proposal");
    let stale = env.arr_revision(env.arr);
    env.lib.create_page(env.band, env.arr, None).expect("page");
    let drafts_before = env.lib.page_drafts(env.band).expect("drafts").len();
    let err = env
        .lib
        .import_text_pages(env.band, env.arr, &stale, &input(&p), None)
        .expect_err("stale");
    assert!(matches!(err, LibraryError::StaleRecord(_)), "{err}");
    let rev = env.arr_revision(env.arr);
    for (bad, position) in [
        (
            TextImportPages {
                lines: p.lines.clone(),
                breaks: vec![0],
            },
            None,
        ),
        (
            TextImportPages {
                lines: p.lines.clone(),
                breaks: vec![1], // valid breaks, but the position is past the end
            },
            Some(5),
        ),
        (
            TextImportPages {
                lines: Vec::new(),
                breaks: Vec::new(),
            },
            None,
        ),
    ] {
        let err = env
            .lib
            .import_text_pages(env.band, env.arr, &rev, &bad, position)
            .expect_err("refused");
        assert_eq!(err.code(), "invalid_argument", "{err}");
    }
    assert_eq!(env.arr_revision(env.arr), rev);
    assert_eq!(
        env.lib.page_drafts(env.band).expect("drafts").len(),
        drafts_before
    );
}

// ---- never discard text (property, random synthetic inputs) -----------------------------------

/// Small deterministic xorshift generator.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(n).expect("n")).expect("small")
    }
}

const WORDS: [&str; 10] = [
    "la", "Wort", "über", "ça", "señor", "x", "WWWWWW", "line", "😀", "e\u{301}",
];
const CHORDS: [&str; 6] = ["Am", "G/B", "C", "F#m7", "H7", "Bbmaj7"];
const ENDINGS: [&str; 4] = ["\n", "\r\n", "\r", "\u{2028}"];

/// A random source line: (text with optional `[chords]`, expected page text, chord count).
fn random_line(rng: &mut Rng, chordpro: bool) -> (String, String, usize) {
    match rng.below(8) {
        0 => return (String::new(), String::new(), 0),
        1 => return ("   ".into(), "   ".into(), 0),
        _ => {}
    }
    let max_words = if rng.below(10) == 0 { 60 } else { 8 };
    let words = 1 + rng.below(max_words);
    let mut source = String::new();
    let mut text = String::new();
    let mut chords = 0;
    for k in 0..words {
        if k > 0 {
            source.push(' ');
            text.push(' ');
        }
        if chordpro && rng.below(3) == 0 {
            source.push_str(&format!("[{}]", CHORDS[rng.below(CHORDS.len())]));
            chords += 1;
        }
        let w = WORDS[rng.below(WORDS.len())];
        source.push_str(w);
        text.push_str(w);
    }
    (source, text, chords)
}

fn is_blank(text: &str, chords: usize) -> bool {
    chords == 0 && text.trim().is_empty()
}

#[test]
fn every_text_line_is_on_exactly_one_page_in_order() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for case in 0..400 {
        let chordpro = case % 2 == 1;
        let n = 1 + rng.below(if case % 7 == 0 { 150 } else { 40 });
        let generated: Vec<(String, String, usize)> =
            (0..n).map(|_| random_line(&mut rng, chordpro)).collect();
        let mut file = String::new();
        for (i, (source, _, _)) in generated.iter().enumerate() {
            if i > 0 {
                // CR + empty line + LF would be one CRLF ending: ambiguous input.
                let ending = ENDINGS[rng.below(ENDINGS.len())];
                file.push_str(if ending == "\r" && source.is_empty() {
                    "\n"
                } else {
                    ending
                });
            }
            file.push_str(source);
        }
        let format = if chordpro {
            TextFormat::ChordPro
        } else {
            TextFormat::Text
        };
        let expected: Vec<(&str, usize)> =
            generated.iter().map(|(_, t, c)| (t.as_str(), *c)).collect();
        let p = match propose(file.as_bytes(), None, format) {
            Ok(p) => p,
            Err(TextImportError::Empty) => {
                assert!(expected.iter().all(|(t, c)| is_blank(t, *c)), "case {case}");
                continue;
            }
            Err(e) => panic!("case {case}: {e}"),
        };
        // Every source line is a proposal line (nothing dropped by parsing).
        let lines: Vec<(String, usize)> =
            p.lines.iter().map(|l| (l.text(), l.chords.len())).collect();
        assert_eq!(
            lines,
            expected
                .iter()
                .map(|(t, c)| ((*t).to_owned(), *c))
                .collect::<Vec<_>>(),
            "case {case}"
        );
        check_pages(&p.lines, &p.pages, case);
        // Random user breaks: every valid choice keeps the property too.
        for _ in 0..5 {
            let mut breaks: Vec<usize> = (1..p.lines.len()).filter(|_| rng.below(6) == 0).collect();
            breaks.dedup();
            match repaginate(&p.lines, &breaks) {
                Ok(pages) => check_pages(&p.lines, &pages, case),
                Err(TextImportError::InvalidInput(_)) => {
                    // Only a page without text is refused.
                    assert!(has_textless_segment(&p.lines, &breaks), "case {case}");
                }
                Err(e) => panic!("case {case}: {e}"),
            }
        }
    }
}

/// Pages are disjoint, ordered ranges; every non-blank line is inside one; only blank lines
/// lie outside (at page edges); page lines equal the ranges.
fn check_pages(lines: &[Line], pages: &[cs_app::text_import::ProposedPage], case: usize) {
    let mut owner = vec![None; lines.len()];
    let mut prev_end = 0;
    for (k, pg) in pages.iter().enumerate() {
        assert!(
            pg.first_line >= prev_end && pg.first_line < pg.end_line,
            "case {case}"
        );
        assert_eq!(pg.lines, lines[pg.first_line..pg.end_line], "case {case}");
        for o in &mut owner[pg.first_line..pg.end_line] {
            *o = Some(k);
        }
        prev_end = pg.end_line;
    }
    for (i, l) in lines.iter().enumerate() {
        if owner[i].is_none() {
            assert!(
                is_blank(&l.text(), l.chords.len()),
                "case {case}: line {i} {:?} is on no page",
                l.text()
            );
        }
    }
}

fn has_textless_segment(lines: &[Line], breaks: &[usize]) -> bool {
    let mut bounds = vec![0];
    bounds.extend_from_slice(breaks);
    bounds.push(lines.len());
    bounds.windows(2).any(|w| {
        lines[w[0]..w[1]]
            .iter()
            .all(|l| is_blank(&l.text(), l.chords.len()))
    })
}

#[test]
fn imported_pages_hold_every_text_line_exactly_once() {
    let env = env();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut cases = 0;
    while cases < 25 {
        let chordpro = cases % 2 == 0;
        let n = 1 + rng.below(60);
        let file: Vec<String> = (0..n).map(|_| random_line(&mut rng, chordpro).0).collect();
        let format = if chordpro {
            TextFormat::ChordPro
        } else {
            TextFormat::Text
        };
        let Ok(p) = propose(file.join("\n").as_bytes(), None, format) else {
            continue;
        };
        cases += 1;
        let arr = env.new_arrangement(&format!("Random {cases}"));
        let rev = env.arr_revision(arr);
        let done = env
            .lib
            .import_text_pages(env.band, arr, &rev, &input(&p), None)
            .expect("import");
        // Pages in text order (library and draft-only) hold exactly the proposal's pages.
        let stored: Vec<Vec<Line>> = done
            .value
            .pages
            .iter()
            .map(|c| env.page_lines(pid(&c.page_id)))
            .collect();
        let proposed: Vec<Vec<Line>> = p.pages.iter().map(|pg| pg.lines.clone()).collect();
        assert_eq!(stored, proposed, "case {cases}");
        // Library pages in the arrangement order, drafts listed.
        let list = env.lib.page_list(env.band, arr).expect("list");
        let lib_ids: Vec<&String> = done
            .value
            .pages
            .iter()
            .filter(|c| c.in_library)
            .map(|c| &c.page_id)
            .collect();
        assert_eq!(
            list.pages.iter().map(|p| &p.id).collect::<Vec<_>>(),
            lib_ids
        );
        let mut drafts: Vec<String> = done
            .value
            .pages
            .iter()
            .filter(|c| !c.in_library)
            .map(|c| c.page_id.clone())
            .collect();
        drafts.sort();
        let mut listed = list.unlisted_drafts.clone();
        listed.sort();
        assert_eq!(listed, drafts);
        // Every non-blank line exactly once overall.
        let mut seen: BTreeMap<usize, usize> = BTreeMap::new();
        for pg in &p.pages {
            for i in pg.first_line..pg.end_line {
                *seen.entry(i).or_default() += 1;
            }
        }
        for (i, l) in p.lines.iter().enumerate() {
            let count = seen.get(&i).copied().unwrap_or(0);
            if is_blank(&l.text(), l.chords.len()) {
                assert!(count <= 1);
            } else {
                assert_eq!(count, 1, "case {cases}: line {i}");
            }
        }
    }
}

// ---- intended position of draft-only pages (M3.3d, cs-store v4) -------------------------------

/// Imports "fit / does not fit / fit" (a break before every block) at `position`.
fn import_three(env: &Env, position: Option<usize>) -> Vec<PageId> {
    let wide = "W".repeat(200);
    let text = format!("one\n\ntwo\n{wide}\n\nthree\n");
    let p = propose(text.as_bytes(), None, TextFormat::Text).expect("proposal");
    let rev = env.arr_revision(env.arr);
    let done = env
        .lib
        .import_text_pages(
            env.band,
            env.arr,
            &rev,
            &TextImportPages {
                lines: p.lines.clone(),
                breaks: p.block_starts[1..].to_vec(),
            },
            position,
        )
        .expect("import");
    assert_eq!(
        done.value
            .pages
            .iter()
            .map(|c| c.in_library)
            .collect::<Vec<_>>(),
        [true, false, true]
    );
    done.value.pages.iter().map(|c| pid(&c.page_id)).collect()
}

/// Shortens the over-long line of the draft and finishes it.
fn fix_and_finish(env: &Env, page: PageId) {
    let detail = env.lib.page_detail(env.band, page).expect("detail");
    let mut doc = detail.draft.expect("draft").page.document;
    if let Block::Lyrics { lines } = &mut doc.blocks[0] {
        for l in lines {
            for span in &mut l.spans {
                span.text = span.text.replace(&"W".repeat(200), "W");
            }
        }
    }
    env.lib
        .save_draft(env.band, page, None, &doc)
        .expect("save");
    env.lib.finish_page(env.band, page, None).expect("finish");
}

fn order(env: &Env) -> Vec<PageId> {
    env.lib
        .page_list(env.band, env.arr)
        .expect("list")
        .pages
        .iter()
        .map(|p| pid(&p.id))
        .collect()
}

#[test]
fn a_finished_draft_only_page_goes_to_its_place_in_the_text() {
    let env = env();
    let existing: Vec<PageId> = (0..2)
        .map(|_| {
            pid(&env
                .lib
                .create_page(env.band, env.arr, None)
                .expect("page")
                .value
                .page_id)
        })
        .collect();
    let [a, b, c] = import_three(&env, Some(1))[..] else {
        panic!("three pages")
    };
    assert_eq!(order(&env), [existing[0], a, c, existing[1]]);
    // Other edits meanwhile do not matter: it goes right after the page before it.
    env.lib
        .create_page(env.band, env.arr, Some(0))
        .expect("page");
    fix_and_finish(&env, b);
    let now = order(&env);
    let i = now.iter().position(|p| *p == a).expect("a");
    assert_eq!(now[i + 1], b);
    assert_eq!(now[i + 2], c);
}

#[test]
fn without_the_page_before_it_goes_before_the_page_after_it() {
    let env = env();
    let [a, b, c] = import_three(&env, None)[..] else {
        panic!("three pages")
    };
    let rev = env.lib.page_list(env.band, env.arr).expect("list").pages[0]
        .revision
        .clone();
    env.lib.delete_page(env.band, a, &rev).expect("delete");
    env.lib
        .create_page(env.band, env.arr, None)
        .expect("page at the end");
    fix_and_finish(&env, b);
    let now = order(&env);
    assert_eq!(now[0], b);
    assert_eq!(now[1], c);
}

#[test]
fn a_draft_meant_to_be_first_goes_first_and_one_without_neighbours_last() {
    let env = env();
    // Only one page, and it does not fit: meant to be the first (and only) page.
    let wide = "W".repeat(200);
    let p = propose(wide.as_bytes(), None, TextFormat::Text).expect("proposal");
    let rev = env.arr_revision(env.arr);
    let done = env
        .lib
        .import_text_pages(env.band, env.arr, &rev, &input(&p), None)
        .expect("import");
    let lone = pid(&done.value.pages[0].page_id);
    let other = pid(&env
        .lib
        .create_page(env.band, env.arr, None)
        .expect("page")
        .value
        .page_id);
    fix_and_finish(&env, lone);
    assert_eq!(order(&env), [lone, other]);

    // Imported after `other`, whose page is then deleted: both neighbours gone → the end.
    let mut pages = order(&env);
    let [x, y, z] = import_three(&env, Some(2))[..] else {
        panic!("three pages")
    };
    let list = env.lib.page_list(env.band, env.arr).expect("list");
    for id in [x, z] {
        let rev = list
            .pages
            .iter()
            .find(|p| pid(&p.id) == id)
            .expect("page")
            .revision
            .clone();
        env.lib.delete_page(env.band, id, &rev).expect("delete");
    }
    fix_and_finish(&env, y);
    pages.push(y);
    assert_eq!(order(&env), pages);
}

// ---- chord sheets (plain text, auto) -----------------------------------------------------------

/// A random chord line: chords at random columns.
fn random_chord_line(rng: &mut Rng) -> (String, Vec<String>) {
    let mut line = " ".repeat(rng.below(4));
    let mut chords = Vec::new();
    for k in 0..=rng.below(5) {
        if k > 0 {
            line.push_str(&" ".repeat(1 + rng.below(8)));
        }
        let c = if rng.below(12) == 0 {
            "N.C."
        } else {
            CHORDS[rng.below(CHORDS.len())]
        };
        line.push_str(c);
        chords.push(c.to_owned());
    }
    (line, chords)
}

#[test]
fn chord_sheets_keep_every_chord_and_every_lyric() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let mut converted_total = 0;
    for case in 0..300 {
        let n = 1 + rng.below(40);
        let mut source: Vec<String> = Vec::new();
        while source.len() < n {
            if rng.below(3) == 0 {
                source.push(random_chord_line(&mut rng).0);
            } else {
                source.push(random_line(&mut rng, false).0);
            }
        }
        let p = match propose(
            source.join("\n").as_bytes(),
            Some("x.txt"),
            TextFormat::Auto,
        ) {
            Ok(p) => p,
            Err(TextImportError::Empty) => continue,
            Err(e) => panic!("case {case}: {e}"),
        };
        assert_eq!(p.format, TextFormat::Text, "case {case}");
        // Map every output line back to its source lines.
        let mut used = vec![0usize; source.len()];
        let mut converted = 0;
        for (j, line) in p.lines.iter().enumerate() {
            let src = usize::try_from(p.source_lines[j]).expect("n") - 1;
            used[src] += 1;
            if line.chords.is_empty() {
                assert_eq!(line.text(), source[src], "case {case}: line {j}");
                continue;
            }
            // Converted: the chord line above, all its chords, the lyric text (plus padding).
            converted += 1;
            let chord_src = src.checked_sub(1).expect("chord line above");
            used[chord_src] += 1;
            let symbols: Vec<&str> = line.chords.iter().map(|c| c.symbol.as_str()).collect();
            assert_eq!(
                symbols,
                source[chord_src].split_whitespace().collect::<Vec<_>>(),
                "case {case}: chords of line {j}"
            );
            let text = line.text();
            let rest = text.strip_prefix(source[src].as_str()).expect("lyric kept");
            assert!(rest.chars().all(|c| c == ' '), "case {case}: padding only");
            let len = u32::try_from(text.encode_utf16().count()).expect("len");
            assert!(line.chords.iter().all(|c| c.at <= len));
        }
        assert_eq!(
            used,
            vec![1; source.len()],
            "case {case}: every source line once"
        );
        assert_eq!(
            p.notes
                .iter()
                .filter(|n| n.code == "chord_line_converted")
                .count(),
            converted,
            "case {case}"
        );
        converted_total += converted;
        check_pages(&p.lines, &p.pages, case);
    }
    assert!(
        converted_total > 50,
        "the generator should produce chord sheets"
    );
}
