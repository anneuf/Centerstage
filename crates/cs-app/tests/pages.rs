//! Pages (M3.3a): page list edits through the journal, device-local drafts, the fit gate
//! (ADR-0013) and how drafts interact with deletes and undo – against temp dirs with synthetic
//! fixtures (`cs-fixture-gen`). No real data.

use std::path::PathBuf;

use cs_app::edit::{EditAction, SongInput};
use cs_app::library::{LIBRARY_FILE, Library, LibraryError};
use cs_app::pages::{FitReport, PageList, fit_report};
use cs_domain::document::{Block, Chord, Line, PageDocument, Span};
use cs_domain::id::{ArrangementId, BandId, PageId, SongId};
use cs_domain::page::Page;
use cs_fixture_gen::{Profile, Spec, generate};
use cs_store::Store;

struct Env {
    tmp: tempfile::TempDir,
    lib: Library,
    band: BandId,
    song: SongId,
    arr: ArrangementId,
}

/// Imports the small fixture and creates a song with an empty default arrangement.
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
                title: "Pages test".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    let song = created.value.id.parse().expect("song id");
    let arr = created.value.arrangements[0].id.parse().expect("arr id");
    Env {
        tmp,
        lib,
        band,
        song,
        arr,
    }
}

impl Env {
    fn data(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    fn new_page(&self) -> PageId {
        pid(&self
            .lib
            .create_page(self.band, self.arr, None)
            .expect("create page")
            .value
            .page_id)
    }

    fn list(&self) -> PageList {
        self.lib.page_list(self.band, self.arr).expect("list")
    }

    fn ids(&self) -> Vec<PageId> {
        self.list().pages.iter().map(|p| pid(&p.id)).collect()
    }

    fn revision(&self, page: PageId) -> String {
        self.lib
            .page_detail(self.band, page)
            .expect("detail")
            .revision
            .expect("in library")
    }

    fn library_page(&self, page: PageId) -> Page {
        self.lib
            .page_detail(self.band, page)
            .expect("detail")
            .library
            .expect("in library")
    }

    /// Saves `doc` as the draft (base = current library revision) and finishes it.
    fn set_content(&self, page: PageId, doc: &PageDocument) {
        let rev = self.revision(page);
        self.lib
            .save_draft(self.band, page, Some(&rev), doc)
            .expect("save");
        self.lib
            .finish_page(self.band, page, Some(&rev))
            .expect("finish");
    }

    fn pending(&self) -> Vec<(String, String, String)> {
        self.lib
            .pending_changes(self.band)
            .expect("pending")
            .into_iter()
            .map(|p| (p.record_type.to_owned(), p.record_id, p.change.to_owned()))
            .collect()
    }

    fn undo_count(&self) -> usize {
        self.lib
            .undo_history(self.band, usize::MAX)
            .expect("history")
            .len()
    }
}

fn pid(s: &str) -> PageId {
    s.parse().expect("page id")
}

fn line(text: &str, chords: &[(u32, &str)]) -> Line {
    Line {
        spans: vec![Span {
            text: text.into(),
            voice: None,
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

fn doc(lines: Vec<Line>) -> PageDocument {
    PageDocument::new(vec![Block::Lyrics { lines }])
}

fn text_doc(texts: &[&str]) -> PageDocument {
    doc(texts.iter().map(|t| line(t, &[])).collect())
}

/// Three problems: a line far too wide, overlapping chord labels, and too many lines.
fn overflowing_doc() -> PageDocument {
    let mut lines = vec![
        line(&"W".repeat(100), &[]),
        line("abc", &[(0, "Cmaj7sus4"), (1, "Dm7b5")]),
    ];
    lines.extend((0..30).map(|i| line(&format!("line {i}"), &[])));
    doc(lines)
}

fn codes(report: &FitReport) -> Vec<&'static str> {
    report.problems.iter().map(|p| p.code).collect()
}

// =============================================================================================
// Page list
// =============================================================================================

#[test]
fn a_new_page_is_an_empty_fitting_library_page_with_outbox_and_undo() {
    let e = env();
    let pending_before = e.pending().len();
    let created = e.lib.create_page(e.band, e.arr, None).expect("create");
    let page = pid(&created.value.page_id);
    let undo = created.undo.expect("undo entry");
    assert_eq!(undo.action, EditAction::CreatePage);
    assert_eq!(
        undo.page_id.as_deref(),
        Some(created.value.page_id.as_str())
    );
    assert_eq!(undo.page_number, Some(1));
    assert_eq!(created.value.list.pages.len(), 1);
    let summary = &created.value.list.pages[0];
    assert!(summary.fits && !summary.has_draft && summary.preview.is_none());

    let detail = e.lib.page_detail(e.band, page).expect("detail");
    assert_eq!(detail.number, Some(1));
    assert!(detail.library_fit.expect("fit").fits);
    assert!(detail.draft.is_none());
    let pending = e.pending();
    // The arrangement was already pending (created with the song): its row is replaced.
    assert_eq!(pending.len(), pending_before + 1);
    assert!(pending.contains(&("page".into(), page.to_string(), "upsert".into())));
    assert!(pending.contains(&("arrangement".into(), e.arr.to_string(), "upsert".into())));

    // Undo removes it again (outbox: delete).
    e.lib.undo(e.band, undo.id).expect("undo");
    assert!(e.list().pages.is_empty());
    assert!(
        e.pending()
            .contains(&("page".into(), page.to_string(), "delete".into()))
    );
}

#[test]
fn pages_are_created_at_a_position_and_duplicated_after_their_source() {
    let e = env();
    let p1 = e.new_page();
    let p3 = e.new_page();
    let p2 = pid(&e
        .lib
        .create_page(e.band, e.arr, Some(1))
        .expect("insert")
        .value
        .page_id);
    assert_eq!(e.ids(), vec![p1, p2, p3]);
    assert!(matches!(
        e.lib.create_page(e.band, e.arr, Some(4)),
        Err(LibraryError::InvalidArgument(_))
    ));

    // The duplicate copies the library version, not the local draft.
    e.set_content(p1, &text_doc(&["Library text"]));
    let rev = e.revision(p1);
    e.lib
        .save_draft(e.band, p1, Some(&rev), &text_doc(&["Draft text"]))
        .expect("draft");
    let dup = e.lib.duplicate_page(e.band, p1).expect("duplicate");
    assert_eq!(dup.undo.expect("undo").action, EditAction::DuplicatePage);
    let copy = pid(&dup.value.page_id);
    assert_eq!(e.ids(), vec![p1, copy, p2, p3]);
    assert_eq!(
        e.library_page(copy).document,
        text_doc(&["Library text"]),
        "the duplicate is the library version"
    );
    assert_eq!(
        dup.value.list.pages[1].preview.as_deref(),
        Some("Library text")
    );
    assert!(dup.value.list.pages[0].has_draft);
    assert!(!dup.value.list.pages[1].has_draft);
}

#[test]
fn reorder_needs_the_current_revision_and_every_page_once_and_can_be_undone() {
    let e = env();
    let pages: Vec<_> = (0..3).map(|_| e.new_page()).collect();
    let list = e.list();
    let rev = list.arrangement_revision.clone();
    let reversed: Vec<_> = pages.iter().rev().copied().collect();

    for bad in [
        vec![pages[0], pages[1]],
        vec![pages[0], pages[0], pages[1]],
        vec![pages[0], pages[1], PageId::new_v7()],
    ] {
        assert!(matches!(
            e.lib.reorder_pages(e.band, e.arr, &rev, &bad),
            Err(LibraryError::InvalidArgument(_))
        ));
    }
    let same = e
        .lib
        .reorder_pages(e.band, e.arr, &rev, &pages)
        .expect("same");
    assert!(same.undo.is_none(), "unchanged order → no undo entry");

    let done = e
        .lib
        .reorder_pages(e.band, e.arr, &rev, &reversed)
        .expect("reorder");
    assert_eq!(e.ids(), reversed);
    let undo = done.undo.expect("undo");
    assert_eq!(undo.action, EditAction::ReorderPages);
    assert_eq!(undo.page_id, None);
    // The old revision is stale now.
    assert!(matches!(
        e.lib.reorder_pages(e.band, e.arr, &rev, &pages),
        Err(LibraryError::StaleRecord(_))
    ));
    e.lib.undo(e.band, undo.id).expect("undo");
    assert_eq!(e.ids(), pages);
}

#[test]
fn deleted_pages_go_to_the_trash_and_come_back_in_any_order() {
    let e = env();
    let pages: Vec<_> = (0..4).map(|_| e.new_page()).collect();
    e.set_content(pages[1], &text_doc(&["Second page"]));
    let stale = e.revision(pages[1]);
    e.set_content(pages[1], &text_doc(&["Second page, edited"]));
    assert!(matches!(
        e.lib.delete_page(e.band, pages[1], &stale),
        Err(LibraryError::StaleRecord(_))
    ));

    let first = e
        .lib
        .delete_page(e.band, pages[1], &e.revision(pages[1]))
        .expect("delete 2");
    assert_eq!(first.action, EditAction::DeletePage);
    assert_eq!(first.page_number, Some(2));
    assert!(
        e.pending()
            .contains(&("page".into(), pages[1].to_string(), "delete".into()))
    );
    let second = e
        .lib
        .delete_page(e.band, pages[2], &e.revision(pages[2]))
        .expect("delete 3");
    assert_eq!(e.ids(), vec![pages[0], pages[3]]);
    let trash = e.lib.deleted_items(e.band).expect("trash");
    assert_eq!(trash[..2], [second.clone(), first.clone()]);

    // Restore the older one first: it goes back to its position in the current list, and the
    // later delete stays.
    e.lib.undo(e.band, first.id).expect("restore 2");
    assert_eq!(e.ids(), vec![pages[0], pages[1], pages[3]]);
    assert_eq!(
        e.library_page(pages[1]).document,
        text_doc(&["Second page, edited"])
    );
    // A page from the trash restored at the end when the list got shorter.
    for p in [pages[0], pages[1], pages[3]] {
        e.lib
            .delete_page(e.band, p, &e.revision(p))
            .expect("delete");
    }
    e.lib.undo(e.band, second.id).expect("restore 3");
    assert_eq!(e.ids(), vec![pages[2]]);
    assert!(
        e.pending()
            .contains(&("page".into(), pages[2].to_string(), "upsert".into()))
    );

    // Purge removes a page for good.
    let trash = e.lib.deleted_items(e.band).expect("trash");
    let entry = trash
        .iter()
        .find(|t| t.page_id == Some(pages[3].to_string()))
        .expect("page 4 in the trash");
    e.lib.purge_deleted(e.band, entry.id).expect("purge");
    assert!(matches!(
        e.lib.undo(e.band, entry.id),
        Err(LibraryError::NotFound(_))
    ));
}

#[test]
fn a_trashed_page_whose_arrangement_is_gone_waits_for_the_arrangement() {
    let e = env();
    let other = e
        .lib
        .create_arrangement(
            e.band,
            e.song,
            &cs_app::edit::ArrangementInput {
                name: "Acoustic".into(),
                ..Default::default()
            },
        )
        .expect("arrangement");
    let arr: ArrangementId = other.value.id.parse().expect("id");
    let page = pid(&e
        .lib
        .create_page(e.band, arr, None)
        .expect("page")
        .value
        .page_id);
    let page_entry = e
        .lib
        .delete_page(e.band, page, &e.revision(page))
        .expect("delete page");
    let arr_rev = e
        .lib
        .song_detail(e.band, e.song)
        .expect("song")
        .arrangements
        .into_iter()
        .find(|a| a.id == other.value.id)
        .expect("arr")
        .revision;
    let arr_entry = e
        .lib
        .delete_arrangement(e.band, arr, &arr_rev)
        .expect("delete arrangement");
    assert!(matches!(
        e.lib.undo(e.band, page_entry.id),
        Err(LibraryError::UndoNotPossible(_))
    ));
    e.lib
        .undo(e.band, arr_entry.id)
        .expect("restore arrangement");
    e.lib.undo(e.band, page_entry.id).expect("restore page");
    assert_eq!(
        e.lib.page_list(e.band, arr).expect("list").pages[0].id,
        page.to_string()
    );
}

// =============================================================================================
// Drafts and the fit gate
// =============================================================================================

#[test]
fn drafts_are_local_never_journaled_and_returned_with_the_library_version() {
    let e = env();
    let page = e.new_page();
    let rev = e.revision(page);
    let (pending, undo) = (e.pending(), e.undo_count());

    let saved = e
        .lib
        .save_draft(e.band, page, Some(&rev), &text_doc(&["First words"]))
        .expect("save");
    assert!(saved.saved_at_ms.is_some() && !saved.stale && saved.fit.fits);
    assert_eq!(saved.base_revision.as_deref(), Some(rev.as_str()));
    for i in 0..20 {
        e.lib
            .save_draft(
                e.band,
                page,
                Some(&rev),
                &text_doc(&[&format!("Typing {i}")]),
            )
            .expect("autosave");
    }
    assert_eq!(e.pending(), pending, "drafts never reach the outbox");
    assert_eq!(e.undo_count(), undo, "drafts never reach the undo log");

    let detail = e.lib.page_detail(e.band, page).expect("detail");
    assert_eq!(detail.revision.as_deref(), Some(rev.as_str()));
    assert_eq!(
        detail.library.expect("library").document,
        doc(Vec::new()),
        "library version unchanged"
    );
    let draft = detail.draft.expect("draft");
    assert_eq!(draft.page.document, text_doc(&["Typing 19"]));
    assert!(!draft.stale && draft.fit.fits);
    let list = e.list();
    assert!(list.pages[0].has_draft);
    assert_eq!(list.pages[0].draft_fits, Some(true));

    // Never in the band data (load_library feeds the export and the show snapshot).
    let data = e.data();
    let Env { lib, band, .. } = e;
    lib.close().expect("close");
    let store = Store::open(data.join(LIBRARY_FILE)).expect("store");
    let library = store.read(|r| r.load_library(band)).expect("load");
    let stored = library
        .pages
        .iter()
        .find(|p| p.id == page)
        .expect("page in the band data");
    assert_eq!(stored.document, doc(Vec::new()));
    assert_eq!(
        store
            .read(|r| r.get_page_draft(band, page))
            .expect("draft")
            .expect("draft survives reopening")
            .draft
            .page
            .document,
        text_doc(&["Typing 19"])
    );
}

#[test]
fn a_draft_equal_to_the_library_version_is_not_kept() {
    let e = env();
    let page = e.new_page();
    let rev = e.revision(page);
    let unchanged = e
        .lib
        .save_draft(e.band, page, Some(&rev), &doc(Vec::new()))
        .expect("save");
    assert_eq!(unchanged.saved_at_ms, None);
    assert!(e.lib.page_drafts(e.band).expect("drafts").is_empty());
    e.lib
        .save_draft(e.band, page, Some(&rev), &text_doc(&["x"]))
        .expect("save");
    assert_eq!(e.lib.page_drafts(e.band).expect("drafts").len(), 1);
    // Typing it back removes the draft again.
    e.lib
        .save_draft(e.band, page, Some(&rev), &doc(Vec::new()))
        .expect("save");
    assert!(e.lib.page_drafts(e.band).expect("drafts").is_empty());
}

#[test]
fn a_fitting_draft_becomes_the_library_version_in_one_step_and_can_be_undone() {
    let e = env();
    let page = e.new_page();
    let rev = e.revision(page);
    let content = doc(vec![
        line("Ab cd ef", &[(0, "Am"), (3, "G")]),
        line("second line", &[]),
    ]);
    e.lib
        .save_draft(e.band, page, Some(&rev), &content)
        .expect("save");
    let finished = e.lib.finish_page(e.band, page, Some(&rev)).expect("finish");
    let undo = finished.undo.expect("undo");
    assert_eq!(undo.action, EditAction::UpdatePage);
    assert_eq!(undo.page_number, Some(1));
    let detail = finished.value;
    assert!(detail.draft.is_none(), "draft removed");
    assert_eq!(detail.library.expect("library").document, content);
    assert_ne!(detail.revision.as_deref(), Some(rev.as_str()));
    assert!(e.lib.page_drafts(e.band).expect("drafts").is_empty());
    assert_eq!(
        e.pending()
            .iter()
            .filter(|p| p.1 == page.to_string())
            .count(),
        1
    );

    // Finishing without a draft changes nothing.
    let again = e
        .lib
        .finish_page(e.band, page, detail.revision.as_deref())
        .expect("nothing to finish");
    assert!(again.undo.is_none());

    e.lib.undo(e.band, undo.id).expect("undo");
    assert_eq!(e.library_page(page).document, doc(Vec::new()));
}

#[test]
fn a_draft_that_does_not_fit_is_refused_with_a_report_and_kept() {
    let e = env();
    let page = e.new_page();
    let rev = e.revision(page);
    let (pending, undo) = (e.pending(), e.undo_count());
    let saved = e
        .lib
        .save_draft(e.band, page, Some(&rev), &overflowing_doc())
        .expect("work in progress is always saved");
    assert!(!saved.fit.fits);

    let err = e
        .lib
        .finish_page(e.band, page, Some(&rev))
        .expect_err("refused");
    assert_eq!(err.code(), "does_not_fit");
    let LibraryError::DoesNotFit { report, .. } = err else {
        unreachable!()
    };
    assert_eq!(
        codes(&report),
        ["line_too_wide", "chords_overlap", "too_tall"]
    );
    let wide = &report.problems[0];
    assert_eq!(
        (wide.block, wide.line, wide.chord),
        (Some(0), Some(0), None)
    );
    assert!(wide.excess_px.expect("excess") > 2000);
    let overlap = &report.problems[1];
    assert_eq!(
        (overlap.line, overlap.chord, overlap.other_chord),
        (Some(1), Some(1), Some(0))
    );
    assert_eq!(report.problems[2].line, None);
    assert!(report.problems[2].excess_px.expect("excess") > 0);

    // Keep as draft: nothing changed, the draft is still there and flagged.
    assert_eq!(e.pending(), pending);
    assert_eq!(e.undo_count(), undo);
    assert_eq!(e.library_page(page).document, doc(Vec::new()));
    let list = e.list();
    assert_eq!(list.pages[0].draft_fits, Some(false));
    assert!(
        list.pages[0].fits,
        "the library version is still the active one"
    );
    assert!(!e.lib.page_drafts(e.band).expect("drafts")[0].fits);

    // Discard: back to the library version.
    assert!(e.lib.discard_draft(e.band, page).expect("discard"));
    assert!(!e.lib.discard_draft(e.band, page).expect("nothing left"));
    assert!(
        e.lib
            .page_detail(e.band, page)
            .expect("detail")
            .draft
            .is_none()
    );
}

#[test]
fn structure_problems_block_and_missing_glyphs_only_warn() {
    let e = env();
    let page = e.new_page();
    let rev = e.revision(page);
    // Chord anchor past the line end: saved anyway (never lose edits), but it cannot leave.
    let broken = doc(vec![line("ab", &[(5, "C")])]);
    let saved = e
        .lib
        .save_draft(e.band, page, Some(&rev), &broken)
        .expect("saved");
    assert_eq!(codes(&saved.fit), ["invalid"]);
    assert_eq!(saved.fit.problems[0].chord, Some(0));
    assert!(matches!(
        e.lib.finish_page(e.band, page, Some(&rev)),
        Err(LibraryError::DoesNotFit { .. })
    ));

    let emoji = text_doc(&["Guitar \u{1F3B8} solo"]);
    let saved = e
        .lib
        .save_draft(e.band, page, Some(&rev), &emoji)
        .expect("saved");
    assert!(saved.fit.fits);
    assert_eq!(saved.fit.missing_glyphs, ["\u{1F3B8}"]);
    e.lib
        .finish_page(e.band, page, Some(&rev))
        .expect("fits with a warning");
}

#[test]
fn a_draft_on_a_changed_library_version_is_stale_and_needs_an_explicit_choice() {
    let e = env();
    let page = e.new_page();
    let rev = e.revision(page);
    e.lib
        .save_draft(e.band, page, Some(&rev), &text_doc(&["Mine"]))
        .expect("draft");
    // Another source (an import) changes the library version while the app is closed.
    let data = e.data();
    let Env {
        tmp,
        lib,
        band,
        arr,
        song,
    } = e;
    lib.close().expect("close");
    {
        let store = Store::open(data.join(LIBRARY_FILE)).expect("store");
        store
            .write(move |w| {
                let mut p = w.get_page(band, page)?.expect("page");
                p.document = text_doc(&["Theirs"]);
                w.upsert_page(band, &p)
            })
            .expect("change");
        store.close().expect("close");
    }
    let e = Env {
        tmp,
        lib: Library::open(&data).expect("reopen"),
        band,
        arr,
        song,
    };
    let detail = e.lib.page_detail(e.band, page).expect("detail");
    let draft = detail.draft.expect("draft kept");
    assert!(draft.stale);
    assert_eq!(draft.base_revision.as_deref(), Some(rev.as_str()));
    let current = detail.revision.expect("revision");
    assert!(e.lib.page_drafts(e.band).expect("drafts")[0].stale);
    // Autosave keeps the base revision it started from.
    let saved = e
        .lib
        .save_draft(e.band, page, Some(&current), &text_doc(&["Mine, more"]))
        .expect("save");
    assert!(saved.stale);

    assert!(matches!(
        e.lib.finish_page(e.band, page, Some(&rev)),
        Err(LibraryError::StaleRecord(_))
    ));
    assert!(e.lib.page_detail(e.band, page).expect("d").draft.is_some());
    // After the UI showed both versions, the musician keeps theirs explicitly.
    e.lib
        .finish_page(e.band, page, Some(&current))
        .expect("finish over the shown version");
    assert_eq!(e.library_page(page).document, text_doc(&["Mine, more"]));
}

#[test]
fn a_draft_whose_page_left_the_library_is_kept_and_can_be_added_again() {
    let e = env();
    let keep = e.new_page();
    let page = e.new_page();
    let rev = e.revision(page);
    e.lib
        .save_draft(e.band, page, Some(&rev), &text_doc(&["Orphan"]))
        .expect("draft");
    let data = e.data();
    let Env {
        tmp,
        lib,
        band,
        arr,
        song,
    } = e;
    lib.close().expect("close");
    {
        // An import removed the page (cs-store keeps the draft).
        let store = Store::open(data.join(LIBRARY_FILE)).expect("store");
        store
            .write(move |w| w.delete_page(band, page))
            .expect("delete");
        store.close().expect("close");
    }
    let e = Env {
        tmp,
        lib: Library::open(&data).expect("reopen"),
        band,
        arr,
        song,
    };
    let list = e.list();
    assert_eq!(e.ids(), vec![keep]);
    assert_eq!(list.unlisted_drafts, vec![page.to_string()]);
    let detail = e.lib.page_detail(e.band, page).expect("draft-only detail");
    assert!(detail.library.is_none() && detail.revision.is_none() && detail.number.is_none());
    assert!(detail.draft.expect("draft").stale);
    let summary = &e.lib.page_drafts(e.band).expect("drafts")[0];
    assert!(!summary.in_library && summary.page_number.is_none());

    assert!(matches!(
        e.lib.finish_page(e.band, page, Some(&rev)),
        Err(LibraryError::StaleRecord(_))
    ));
    let finished = e.lib.finish_page(e.band, page, None).expect("added again");
    assert_eq!(finished.undo.expect("undo").action, EditAction::CreatePage);
    assert_eq!(e.ids(), vec![keep, page]);
    assert_eq!(e.library_page(page).document, text_doc(&["Orphan"]));
}

#[test]
fn drafts_block_deletes_and_undo_steps_that_would_change_their_page() {
    let e = env();
    let page = e.new_page();
    let create_entry = e.lib.undo_history(e.band, 1).expect("history")[0].id;
    let rev = e.revision(page);
    e.lib
        .save_draft(e.band, page, Some(&rev), &text_doc(&["Unsaved"]))
        .expect("draft");

    let err = e.lib.delete_page(e.band, page, &rev).expect_err("in use");
    let LibraryError::InUse { usage, .. } = err else {
        panic!("{err:?}")
    };
    assert_eq!(usage.page_drafts, 1);
    assert_eq!(usage.drafts[0].page_id, page.to_string());
    assert_eq!(usage.drafts[0].page_number, Some(1));

    let usage = e.lib.arrangement_usage(e.band, e.arr).expect("usage");
    assert_eq!(usage.drafts.len(), 1);
    assert_eq!(
        usage.drafts[0].arrangement_name.as_deref(),
        Some("Standard")
    );
    let song_usage = e.lib.song_usage(e.band, e.song).expect("usage");
    assert!(song_usage.blocks_delete());
    assert_eq!(song_usage.drafts, usage.drafts);

    // Undoing the page creation would drop the draft's page.
    assert!(matches!(
        e.lib.undo(e.band, create_entry),
        Err(LibraryError::UndoNotPossible(_))
    ));
    e.lib.discard_draft(e.band, page).expect("discard");
    e.lib.undo(e.band, create_entry).expect("undo now");
    assert!(e.ids().is_empty());
}

#[test]
fn page_calls_are_scoped_to_their_band() {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec {
        seed: 1,
        profile: Profile::TwoBands,
    })
    .expect("fixture");
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    let mut bands = Vec::new();
    for (i, b) in fixture.bands.iter().enumerate() {
        let repo = tmp.path().join(format!("repo-{i}"));
        b.write_repo(&repo).expect("repo");
        lib.import_repository(&repo).expect("import");
        bands.push(b.data.library.band.id);
    }
    let (a, b) = (bands[0], bands[1]);
    let song = lib
        .create_song(
            a,
            &SongInput {
                title: "Band A only".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    let arr: ArrangementId = song.value.arrangements[0].id.parse().expect("id");
    let page = pid(&lib.create_page(a, arr, None).expect("page").value.page_id);
    let rev = lib.page_detail(a, page).expect("d").revision.expect("rev");
    lib.save_draft(a, page, Some(&rev), &text_doc(&["A"]))
        .expect("draft");

    let not_found = |r: Result<(), LibraryError>| {
        assert!(matches!(r, Err(LibraryError::NotFound(_))), "{r:?}");
    };
    not_found(lib.page_list(b, arr).map(drop));
    not_found(lib.create_page(b, arr, None).map(drop));
    not_found(lib.duplicate_page(b, page).map(drop));
    not_found(lib.delete_page(b, page, &rev).map(drop));
    not_found(lib.reorder_pages(b, arr, &rev, &[page]).map(drop));
    not_found(lib.page_detail(b, page).map(drop));
    not_found(
        lib.save_draft(b, page, Some(&rev), &text_doc(&["Hijack"]))
            .map(drop),
    );
    not_found(lib.finish_page(b, page, Some(&rev)).map(drop));
    assert!(!lib.discard_draft(b, page).expect("no draft in band b"));
    assert!(lib.page_drafts(b).expect("b").is_empty());
    assert_eq!(lib.page_drafts(a).expect("a").len(), 1);

    let unknown: BandId = "0193c3f0-0000-7000-8000-0000000000ff".parse().expect("id");
    assert!(matches!(
        lib.save_draft(unknown, page, Some(&rev), &text_doc(&["x"])),
        Err(LibraryError::UnknownBand(_))
    ));
    assert!(matches!(
        lib.page_drafts(unknown),
        Err(LibraryError::UnknownBand(_))
    ));
}

#[test]
fn the_fit_report_locates_problems_in_text_boxes_and_canvas_elements() {
    use cs_domain::document::{CanvasElement, ElementKind};
    use cs_domain::page::{CanvasSize, Layout, PageStyle};
    let page = Page {
        id: PageId::new_v7(),
        band_id: BandId::new_v7(),
        arrangement_id: ArrangementId::new_v7(),
        layout: Layout::Canvas,
        design: CanvasSize::default(),
        style: PageStyle::default(),
        document: PageDocument::new(vec![Block::Canvas {
            elements: vec![
                CanvasElement {
                    x: 1400,
                    y: 0,
                    w: 200,
                    h: 100,
                    z: 0,
                    kind: ElementKind::TextBox {
                        lines: vec![line("ok", &[])],
                    },
                },
                CanvasElement {
                    x: 0,
                    y: 0,
                    w: 100,
                    h: 100,
                    z: 1,
                    kind: ElementKind::TextBox {
                        lines: vec![line(&"W".repeat(10), &[])],
                    },
                },
            ],
        }]),
    };
    let report = fit_report(&page);
    assert!(!report.fits);
    assert_eq!(codes(&report), ["outside_frame", "line_too_wide"]);
    let outside = &report.problems[0];
    assert_eq!((outside.element, outside.excess_px), (Some(0), Some(100)));
    let wide = &report.problems[1];
    assert_eq!(
        (wide.block, wide.element, wide.line),
        (Some(0), Some(1), Some(0))
    );
}

// ---- canonical span form (ADR-0013 amendment "M3.3b spike") -------------------------------

/// `doc` with every span split in two and an empty span in front of each line.
fn fragmented(doc: &PageDocument) -> PageDocument {
    let mut out = doc.clone();
    for block in &mut out.blocks {
        if let Block::Lyrics { lines } = block {
            for l in lines {
                let mut spans = vec![Span {
                    text: String::new(),
                    voice: None,
                    bold: true,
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
    out
}

#[test]
fn drafts_and_finished_pages_are_stored_in_canonical_span_form() {
    let e = env();
    let page = e.new_page();
    let rev = e.revision(page);
    let content = doc(vec![
        line("Ab cd ef", &[(0, "Am"), (3, "G")]),
        line("", &[]),
        line("second line", &[]),
    ]);
    let split = fragmented(&content);
    assert!(!split.is_canonical());
    assert_eq!(split.canonical(), content.canonical());

    e.lib
        .save_draft(e.band, page, Some(&rev), &split)
        .expect("save");
    let draft = e
        .lib
        .page_detail(e.band, page)
        .expect("detail")
        .draft
        .expect("draft");
    assert_eq!(draft.page.document, content.canonical());

    e.lib.finish_page(e.band, page, Some(&rev)).expect("finish");
    let stored = e.library_page(page).document;
    assert!(stored.is_canonical());
    assert_eq!(stored, content.canonical());

    // Opening and saving the unchanged page (in any span split) keeps no draft.
    let rev = e.revision(page);
    for d in [&stored, &split] {
        let saved = e.lib.save_draft(e.band, page, Some(&rev), d).expect("save");
        assert_eq!(saved.saved_at_ms, None);
    }
    assert!(e.lib.page_drafts(e.band).expect("drafts").is_empty());
}

#[test]
fn non_canonical_imported_pages_are_accepted_and_canonicalized_on_write() {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec::default()).expect("fixture");
    let gen_band = &fixture.bands[0];
    let band = gen_band.data.library.band.id;
    let repo = tmp.path().join("repo");
    gen_band.write_repo(&repo).expect("repo");

    // Hand-edit one lyrics page file: same content, non-canonical spans.
    let source = gen_band
        .data
        .library
        .pages
        .iter()
        .find(|p| {
            p.document
                .lines()
                .next()
                .is_some_and(|l| l.text().chars().count() > 1)
                && matches!(p.document.blocks.first(), Some(Block::Lyrics { .. }))
        })
        .expect("a lyrics page");
    let path = repo
        .join("pages")
        .join(source.arrangement_id.to_string())
        .join(format!("{}.json", source.id));
    let mut file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("json");
    let mut doc = source.document.clone();
    doc.blocks.truncate(1);
    let edited = fragmented(&doc);
    let mut blocks = vec![serde_json::to_value(&edited.blocks[0]).expect("block")];
    blocks.extend(
        file["document"]["blocks"]
            .as_array()
            .expect("blocks")
            .iter()
            .skip(1)
            .cloned(),
    );
    file["document"]["blocks"] = serde_json::Value::Array(blocks);
    std::fs::write(&path, serde_json::to_vec_pretty(&file).expect("ser")).expect("write");

    let lib = Library::open(&tmp.path().join("data")).expect("library");
    lib.import_repository(&repo).expect("import");
    let detail = lib.page_detail(band, source.id).expect("detail");
    let stored = detail.library.expect("in library");
    // Accepted as it was read.
    assert!(!stored.document.is_canonical());
    assert_eq!(stored.document.canonical(), source.document.canonical());

    // Saving the same content (canonical, as the editor sends it) keeps no draft.
    let rev = detail.revision.expect("revision");
    let saved = lib
        .save_draft(band, source.id, Some(&rev), &stored.document.canonical())
        .expect("save");
    assert_eq!(saved.saved_at_ms, None);

    // A duplicate is a new record: written canonically.
    let copy = lib.duplicate_page(band, source.id).expect("duplicate");
    let copy = lib
        .page_detail(band, pid(&copy.value.page_id))
        .expect("detail")
        .library
        .expect("in library");
    assert!(copy.document.is_canonical());
    assert_eq!(copy.document, source.document.canonical());
}
