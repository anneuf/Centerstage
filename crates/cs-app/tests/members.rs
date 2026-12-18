//! Member views (M3.9a, ADR-0007): members through the journal, personal content per page and
//! per song (create, "make my own version", drafts and the fit gate, retarget, delete to the
//! trash), the member's resolved view of an arrangement, unreferenced content, PDF pages
//! assigned to a range of stage pages, undo rules and band isolation – synthetic data only.

use std::path::PathBuf;

use cs_app::bands::NewBand;
use cs_app::edit::{EditAction, SongInput};
use cs_app::library::{LIBRARY_FILE, Library, LibraryError};
use cs_app::members::MemberInput;
use cs_app::personal::{AssignMode, PdfAssignment, PersonalTarget, personal_page};
use cs_domain::asset::AssetHash;
use cs_domain::band::Rgb;
use cs_domain::band::{Locale, MemberRole};
use cs_domain::document::{Block, Chord, Line, PageDocument, Span};
use cs_domain::id::{ArrangementId, BandId, MemberId, PageId, PersonalContentId, SongId};
use cs_domain::key::KeyNotation;
use cs_domain::page::{CanvasSize, Layout};
use cs_domain::personal::{PdfFit, PdfView, PersonalBody, PersonalScope, Rotation};
use cs_fixture_gen::pdf::synthetic_pdf;
use cs_store::Store;

// =============================================================================================
// Setup
// =============================================================================================

struct Env {
    tmp: tempfile::TempDir,
    lib: Option<Library>,
    band: BandId,
    song: SongId,
    arr: ArrangementId,
    /// Three lyrics pages; page 1 has two lines.
    pages: Vec<PageId>,
    /// A 3-page PDF.
    pdf: AssetHash,
}

fn line(text: &str) -> Line {
    Line {
        spans: vec![Span {
            text: text.into(),
            voice: None,
            bold: false,
        }],
        chords: vec![],
    }
}

fn lyrics(lines: &[&str]) -> PageDocument {
    PageDocument::new(vec![Block::Lyrics {
        lines: lines.iter().map(|t| line(t)).collect(),
    }])
}

fn rich(lines: &[&str]) -> PersonalBody {
    PersonalBody::RichText(lyrics(lines))
}

fn view(asset: &AssetHash, pages: &[u32]) -> PdfView {
    PdfView {
        asset: asset.clone(),
        pdf_pages: pages.iter().map(|&p| p.try_into().expect("page")).collect(),
        rotation: Rotation::R0,
        fit: PdfFit::Page,
        zoom_percent: 100,
    }
}

fn new_band(lib: &Library, name: &str) -> BandId {
    lib.create_band(&NewBand {
        name: name.into(),
        locale: Locale::En,
        key_notation: KeyNotation::English,
    })
    .expect("band")
    .value
    .band_id
    .parse()
    .expect("band id")
}

fn env() -> Env {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    let band = new_band(&lib, "Synthetic band");
    let song = lib
        .create_song(
            band,
            &SongInput {
                title: "Synthetic song".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    let song_id: SongId = song.value.id.parse().expect("song id");
    let arr: ArrangementId = song.value.arrangements[0].id.parse().expect("arr");
    let mut pages = Vec::new();
    for _ in 0..3 {
        let created = lib.create_page(band, arr, None).expect("page");
        pages.push(created.value.page_id.parse().expect("page id"));
    }
    let detail = lib.page_detail(band, pages[0]).expect("detail");
    lib.save_draft(
        band,
        pages[0],
        detail.revision.as_deref(),
        &lyrics(&["Shared line one", "Shared line two"]),
    )
    .expect("draft");
    lib.finish_page(band, pages[0], detail.revision.as_deref())
        .expect("finish");
    let pdf = lib
        .add_pdf_bytes(band, &synthetic_pdf("Sheet", 3), "Sheet.pdf")
        .expect("pdf")
        .value
        .asset
        .hash
        .parse()
        .expect("hash");
    Env {
        tmp,
        lib: Some(lib),
        band,
        song: song_id,
        arr,
        pages,
        pdf,
    }
}

impl Env {
    fn lib(&self) -> &Library {
        self.lib.as_ref().expect("open")
    }

    fn data(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    fn member(&self, name: &str) -> MemberId {
        self.lib()
            .create_member(
                self.band,
                &MemberInput {
                    display_name: name.into(),
                    instruments: vec!["Bass".into()],
                    role: MemberRole::Member,
                    active: true,
                },
            )
            .expect("member")
            .value
            .id
            .parse()
            .expect("member id")
    }

    fn create(
        &self,
        member: MemberId,
        target: PersonalTarget,
        body: &PersonalBody,
    ) -> PersonalContentId {
        self.lib()
            .create_personal(self.band, member, self.arr, target, body)
            .expect("create")
            .value
            .item
            .id
            .parse()
            .expect("id")
    }

    fn page(&self, i: usize) -> PersonalTarget {
        PersonalTarget::Page {
            page_id: self.pages[i],
        }
    }

    fn revision(&self, id: PersonalContentId) -> String {
        self.lib()
            .personal_detail(self.band, id)
            .expect("detail")
            .item
            .revision
            .expect("in library")
    }

    fn pending(&self) -> Vec<(String, String, String)> {
        self.lib()
            .pending_changes(self.band)
            .expect("pending")
            .into_iter()
            .map(|p| (p.record_type.to_owned(), p.record_id, p.change.to_owned()))
            .collect()
    }

    /// Runs `f` on the closed library DB through the store ("another app"), then reopens.
    fn with_store(&mut self, f: impl FnOnce(&Store)) {
        self.lib.take().expect("open").close().expect("close");
        let store = Store::open(self.data().join(LIBRARY_FILE)).expect("store");
        f(&store);
        store.close().expect("close store");
        self.lib = Some(Library::open(&self.data()).expect("reopen"));
    }
}

fn code(e: &LibraryError) -> &'static str {
    e.code()
}

fn field_codes(e: &LibraryError) -> Vec<(String, &'static str)> {
    match e {
        LibraryError::Invalid(fields) => fields.iter().map(|f| (f.field.clone(), f.code)).collect(),
        other => panic!("expected invalid_input, got {other:?}"),
    }
}

// =============================================================================================
// Members
// =============================================================================================

#[test]
fn members_are_created_changed_and_undone_through_the_journal() {
    let e = env();
    let lib = e.lib();
    let input = |name: &str| MemberInput {
        display_name: name.into(),
        instruments: vec![" Keys ".into()],
        role: MemberRole::Editor,
        active: true,
    };
    let zed = lib.create_member(e.band, &input("  Zed ")).expect("create");
    assert_eq!(zed.value.display_name, "Zed");
    assert_eq!(zed.value.instruments, vec!["Keys".to_owned()]);
    assert_eq!(zed.value.role, MemberRole::Editor);
    assert_eq!(
        zed.undo.as_ref().expect("undo").action,
        EditAction::CreateMember
    );
    assert_eq!(
        zed.undo.as_ref().expect("undo").member_name.as_deref(),
        Some("Zed")
    );
    let anna = lib.create_member(e.band, &input("anna")).expect("create");
    let names: Vec<String> = lib
        .member_list(e.band)
        .expect("list")
        .into_iter()
        .map(|m| m.display_name)
        .collect();
    assert_eq!(names, ["anna", "Zed"]);
    assert!(
        e.pending()
            .contains(&("member".into(), zed.value.id.clone(), "upsert".into()))
    );

    // Validation, field by field; nothing written.
    let bad = lib
        .create_member(
            e.band,
            &MemberInput {
                display_name: "  ".into(),
                instruments: vec!["".into()],
                role: MemberRole::Member,
                active: true,
            },
        )
        .expect_err("invalid");
    assert_eq!(
        field_codes(&bad),
        [
            ("instruments[0]".to_owned(), "empty"),
            ("displayName".to_owned(), "empty")
        ]
    );
    assert_eq!(lib.member_list(e.band).expect("list").len(), 2);

    // Update with the revision; stale revision refused; no change → no undo.
    let id: MemberId = zed.value.id.parse().expect("id");
    let renamed = lib
        .update_member(
            e.band,
            id,
            &zed.value.revision,
            &MemberInput {
                active: false,
                ..input("Zed Two")
            },
        )
        .expect("update");
    assert_eq!(renamed.value.display_name, "Zed Two");
    assert!(!renamed.value.active);
    let stale = lib
        .update_member(e.band, id, &zed.value.revision, &input("Again"))
        .expect_err("stale");
    assert_eq!(code(&stale), "stale_record");
    let same = lib
        .update_member(
            e.band,
            id,
            &renamed.value.revision,
            &MemberInput {
                active: false,
                ..input("Zed Two")
            },
        )
        .expect("same");
    assert!(same.undo.is_none());

    // Undo the rename, then the creation of "anna".
    lib.undo(e.band, renamed.undo.expect("undo").id)
        .expect("undo rename");
    let list = lib.member_list(e.band).expect("list");
    assert!(list.iter().any(|m| m.display_name == "Zed" && m.active));
    lib.undo(e.band, anna.undo.expect("undo").id)
        .expect("undo create");
    assert_eq!(lib.member_list(e.band).expect("list").len(), 1);

    // Unknown fields in the JSON input are refused.
    assert!(serde_json::from_str::<MemberInput>(r#"{"displayName":"X","colour":"red"}"#).is_err());
    let parsed: MemberInput = serde_json::from_str(r#"{"displayName":"X"}"#).expect("json");
    assert_eq!(parsed.role, MemberRole::Member);
    assert!(parsed.active);
}

#[test]
fn deleting_a_member_takes_their_content_to_the_trash_and_restores_it() {
    let e = env();
    let lib = e.lib();
    let a = e.member("A");
    let b = e.member("B");
    let a1 = e.create(a, e.page(0), &rich(&["Mine"]));
    let a2 = e.create(
        a,
        PersonalTarget::Song,
        &PersonalBody::ChordPro("[Am]Song wide".into()),
    );
    let b1 = e.create(b, e.page(0), &rich(&["Theirs"]));

    let usage = lib.member_usage(e.band, a).expect("usage");
    assert_eq!(usage.personal_contents, 2);
    assert!(!usage.blocks_delete());
    let summary = lib.member_list(e.band).expect("list");
    assert_eq!(
        summary
            .iter()
            .find(|m| m.display_name == "A")
            .expect("A")
            .personal_contents,
        2
    );

    // A draft blocks the delete (never lose edits).
    lib.save_personal_draft(e.band, a1, Some(&e.revision(a1)), &rich(&["Mine, edited"]))
        .expect("draft");
    let rev = summary
        .iter()
        .find(|m| m.display_name == "A")
        .expect("A")
        .revision
        .clone();
    let refused = lib.delete_member(e.band, a, &rev).expect_err("draft");
    assert_eq!(code(&refused), "in_use");
    let LibraryError::InUse { usage, .. } = &refused else {
        unreachable!()
    };
    assert_eq!(usage.personal_drafts, 1);
    assert!(lib.discard_personal_draft(e.band, a1).expect("discard"));

    let entry = lib.delete_member(e.band, a, &rev).expect("delete");
    assert_eq!(entry.action, EditAction::DeleteMember);
    assert!(
        lib.deleted_items(e.band)
            .expect("trash")
            .iter()
            .any(|t| t.id == entry.id)
    );
    assert_eq!(
        code(&lib.personal_detail(e.band, a1).expect_err("gone")),
        "not_found"
    );
    assert_eq!(
        code(&lib.personal_detail(e.band, a2).expect_err("gone")),
        "not_found"
    );
    lib.personal_detail(e.band, b1).expect("B's content stays");
    let pending = e.pending();
    assert!(pending.contains(&("member".into(), a.to_string(), "delete".into())));
    assert!(pending.contains(&("personal_content".into(), a1.to_string(), "delete".into())));

    // Restore: member and both items come back with the same IDs.
    lib.undo(e.band, entry.id).expect("restore");
    assert_eq!(lib.personal_items(e.band, a).expect("items").len(), 2);
    assert!(lib.deleted_items(e.band).expect("trash").is_empty());

    // Delete again and purge: gone for good.
    let rev = lib
        .member_list(e.band)
        .expect("list")
        .into_iter()
        .find(|m| m.display_name == "A")
        .expect("A")
        .revision;
    let entry = lib.delete_member(e.band, a, &rev).expect("delete");
    lib.purge_deleted(e.band, entry.id).expect("purge");
    assert_eq!(
        code(&lib.undo(e.band, entry.id).expect_err("purged")),
        "not_found"
    );
}

// =============================================================================================
// Personal content and resolution
// =============================================================================================

#[test]
fn the_member_view_resolves_page_then_song_then_shared() {
    let e = env();
    let lib = e.lib();
    let a = e.member("A");
    let b = e.member("B");

    // Nothing personal: every page shared, no flags.
    let v = lib.member_view(e.band, a, e.arr).expect("view");
    assert!(
        v.pages
            .iter()
            .all(|p| p.source == "shared" && !p.new_without_personal)
    );
    assert_eq!(
        v.pages[0].shown,
        lib.page_detail(e.band, e.pages[0])
            .expect("p")
            .library
            .expect("lib")
    );

    let own = e.create(a, e.page(0), &rich(&["My first page"]));
    let v = lib.member_view(e.band, a, e.arr).expect("view");
    assert_eq!(v.pages[0].source, "own_page");
    assert_eq!(
        v.pages[0].personal_content_id.as_deref(),
        Some(own.to_string().as_str())
    );
    assert_eq!(v.pages[0].shown.document, lyrics(&["My first page"]));
    assert_eq!(v.pages[0].shown.id, e.pages[0]);
    // Pages 2 and 3 have no page item while page 1 has one: "new page without personal content".
    assert!(!v.pages[0].new_without_personal);
    assert!(v.pages[1].new_without_personal && v.pages[2].new_without_personal);
    assert_eq!(v.pages_without_personal, 2);
    assert_eq!(v.pages[1].source, "shared");

    let song = e.create(
        a,
        PersonalTarget::Song,
        &PersonalBody::ChordPro("[G]Everywhere".into()),
    );
    let v = lib.member_view(e.band, a, e.arr).expect("view");
    assert_eq!(v.pages[0].source, "own_page");
    assert_eq!(v.pages[1].source, "own_song");
    assert_eq!(
        v.pages[2].personal_content_id.as_deref(),
        Some(song.to_string().as_str())
    );
    // ChordPro is shown as the lines the ChordPro import reads (chord on "E").
    let Block::Lyrics { lines } = &v.pages[1].shown.document.blocks[0] else {
        panic!("lyrics")
    };
    assert_eq!(lines[0].text(), "Everywhere");
    assert_eq!(
        lines[0].chords,
        vec![Chord {
            at: 0,
            symbol: "G".into()
        }]
    );
    assert_eq!(v.song_item.as_ref().expect("song item").kind, "chordpro");
    assert_eq!(v.items.len(), 2);
    assert_eq!(v.items[0].scope, "song");

    // Another member sees the shared pages.
    let vb = lib.member_view(e.band, b, e.arr).expect("view");
    assert!(vb.pages.iter().all(|p| p.source == "shared"));

    // One item per target.
    let dup = lib
        .create_personal(e.band, a, e.arr, e.page(0), &rich(&["Again"]))
        .expect_err("duplicate");
    assert_eq!(field_codes(&dup), [("target".to_owned(), "duplicate")]);
    let other_song = lib
        .create_song(
            e.band,
            &SongInput {
                title: "Other".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    let other_arr: ArrangementId = other_song.value.arrangements[0].id.parse().expect("arr");
    let wrong = lib
        .create_personal(e.band, a, other_arr, e.page(0), &rich(&["Wrong page"]))
        .expect_err("not a page of it");
    assert_eq!(field_codes(&wrong), [("target".to_owned(), "invalid")]);
    // Invalid bodies are refused by the domain rules.
    let blank = lib
        .create_personal(
            e.band,
            a,
            e.arr,
            e.page(1),
            &PersonalBody::ChordPro("  ".into()),
        )
        .expect_err("blank");
    assert_eq!(code(&blank), "invalid_input");
    assert_eq!(
        code(
            &lib.member_view(e.band, MemberId::new_v7(), e.arr)
                .expect_err("member")
        ),
        "not_found"
    );
}

#[test]
fn the_fit_gate_applies_like_on_stage_pages() {
    let e = env();
    let lib = e.lib();
    let a = e.member("A");
    let tall: Vec<String> = (0..40).map(|i| format!("Line {i}")).collect();
    let tall: Vec<&str> = tall.iter().map(String::as_str).collect();
    let err = lib
        .create_personal(e.band, a, e.arr, e.page(0), &rich(&tall))
        .expect_err("too tall");
    let LibraryError::DoesNotFit { report, .. } = &err else {
        panic!("{err:?}")
    };
    assert!(report.problems.iter().any(|p| p.code == "too_tall"));

    // ChordPro measured as its lines.
    let text: String = (0..40).map(|i| format!("[C]Line {i}\n")).collect();
    let err = lib
        .create_personal(e.band, a, e.arr, e.page(0), &PersonalBody::ChordPro(text))
        .expect_err("too tall");
    assert_eq!(code(&err), "does_not_fit");

    // PDF views against the band's assets.
    let err = lib
        .create_personal(
            e.band,
            a,
            e.arr,
            e.page(0),
            &PersonalBody::PdfView(view(&e.pdf, &[4])),
        )
        .expect_err("page 4");
    let LibraryError::DoesNotFit { report, .. } = &err else {
        panic!("{err:?}")
    };
    assert_eq!(report.problems[0].code, "pdf_page_out_of_range");
    let unknown: AssetHash = "a".repeat(64).parse().expect("hash");
    let err = lib
        .create_personal(
            e.band,
            a,
            e.arr,
            e.page(0),
            &PersonalBody::PdfView(view(&unknown, &[1])),
        )
        .expect_err("unknown");
    let LibraryError::DoesNotFit { report, .. } = &err else {
        panic!("{err:?}")
    };
    assert_eq!(report.problems[0].code, "unknown_asset");
    let ok = lib
        .create_personal(
            e.band,
            a,
            e.arr,
            e.page(0),
            &PersonalBody::PdfView(view(&e.pdf, &[1, 2])),
        )
        .expect("fits");
    assert!(ok.value.item.fits);
    assert_eq!(ok.value.library_page.expect("page").layout, Layout::Canvas);
    assert!(lib.personal_items(e.band, a).expect("items").len() == 1);
}

#[test]
fn own_versions_are_edited_through_drafts_and_the_gate() {
    let e = env();
    let lib = e.lib();
    let a = e.member("A");
    let own = lib.make_own_version(e.band, a, e.pages[0]).expect("own");
    let id: PersonalContentId = own.value.item.id.parse().expect("id");
    assert!(own.value.item.in_library);
    assert_eq!(
        own.undo.as_ref().expect("undo").action,
        EditAction::CreatePersonalContent
    );
    assert_eq!(own.undo.as_ref().expect("undo").page_number, Some(1));
    assert_eq!(
        own.value.library.as_ref().expect("lib").body,
        PersonalBody::RichText(lyrics(&["Shared line one", "Shared line two"]))
    );
    // A second own version of the same page is refused.
    let dup = lib
        .make_own_version(e.band, a, e.pages[0])
        .expect_err("dup");
    assert_eq!(field_codes(&dup), [("target".to_owned(), "duplicate")]);

    // Autosave never refuses work in progress; the gate does.
    let rev = own.value.item.revision.clone().expect("rev");
    let tall: Vec<String> = (0..40).map(|i| format!("Line {i}")).collect();
    let tall: Vec<&str> = tall.iter().map(String::as_str).collect();
    let saved = lib
        .save_personal_draft(e.band, id, Some(&rev), &rich(&tall))
        .expect("draft");
    assert!(!saved.fit.fits && saved.saved_at_ms.is_some() && !saved.stale);
    let pending_before = e.pending();
    let refused = lib
        .finish_personal(e.band, id, Some(&rev))
        .expect_err("gate");
    assert_eq!(code(&refused), "does_not_fit");
    assert_eq!(e.pending(), pending_before, "nothing written");
    assert!(
        lib.personal_detail(e.band, id)
            .expect("detail")
            .draft
            .is_some()
    );
    assert_eq!(lib.personal_drafts(e.band).expect("drafts").len(), 1);

    // A draft blocks deleting the item, its song and an undo that would change it.
    let del = lib.delete_personal(e.band, id, &rev).expect_err("draft");
    assert_eq!(code(&del), "in_use");
    let song_rev = lib.song_detail(e.band, e.song).expect("song").revision;
    let LibraryError::InUse { usage, .. } = lib
        .delete_song(e.band, e.song, &song_rev)
        .expect_err("song")
    else {
        panic!("in_use")
    };
    assert_eq!(usage.personal_drafts, 1);
    let undo = lib
        .undo(e.band, own.undo.as_ref().expect("undo").id)
        .expect_err("draft");
    assert_eq!(code(&undo), "undo_not_possible");

    // Fix it and finish: one undoable step, draft gone, outbox row.
    lib.save_personal_draft(e.band, id, Some(&rev), &rich(&["My version"]))
        .expect("draft");
    let done = lib.finish_personal(e.band, id, Some(&rev)).expect("finish");
    assert_eq!(
        done.undo.as_ref().expect("undo").action,
        EditAction::UpdatePersonalContent
    );
    assert!(done.value.draft.is_none());
    assert_eq!(
        done.value.library.as_ref().expect("lib").body,
        rich(&["My version"])
    );
    assert!(
        e.pending()
            .contains(&("personal_content".into(), id.to_string(), "upsert".into()))
    );
    // The shared page is unchanged.
    assert_eq!(
        lib.page_detail(e.band, e.pages[0])
            .expect("p")
            .library
            .expect("lib")
            .document,
        lyrics(&["Shared line one", "Shared line two"])
    );

    // Stale: the library version changed after the draft started.
    let rev2 = done.value.item.revision.clone().expect("rev");
    lib.save_personal_draft(e.band, id, Some(&rev2), &rich(&["Draft"]))
        .expect("draft");
    let moved = lib
        .retarget_personal(e.band, id, &rev2, PersonalTarget::Song)
        .expect("retarget");
    let rev3 = moved.value.item.revision.clone().expect("rev");
    assert!(moved.value.draft.as_ref().expect("draft").stale);
    assert_eq!(
        code(
            &lib.finish_personal(e.band, id, Some(&rev2))
                .expect_err("stale")
        ),
        "stale_record"
    );
    let finished = lib
        .finish_personal(e.band, id, Some(&rev3))
        .expect("finish");
    // Identity and target stay with the library version.
    assert_eq!(
        finished.value.library.as_ref().expect("lib").scope,
        PersonalScope::Song
    );
    // Saving the library content again removes the draft.
    let rev4 = finished.value.item.revision.clone().expect("rev");
    lib.save_personal_draft(e.band, id, Some(&rev4), &rich(&["Other"]))
        .expect("draft");
    let back = lib
        .save_personal_draft(e.band, id, Some(&rev4), &rich(&["Draft"]))
        .expect("same");
    assert!(back.saved_at_ms.is_none());
    assert!(lib.personal_drafts(e.band).expect("drafts").is_empty());
    // Without a draft, finishing is a no-op.
    assert!(
        lib.finish_personal(e.band, id, Some(&rev4))
            .expect("noop")
            .undo
            .is_none()
    );
}

/// "Another app" stores page `page` with `font_size_px`, the background and the design size,
/// and `lines` lines of text.
fn restyle(e: &mut Env, page: PageId, font_size_px: u32, design: CanvasSize, lines: usize) {
    let band = e.band;
    e.with_store(|s| {
        s.write(move |w| {
            let mut p = w.get_page(band, page)?.expect("page");
            p.style.font_size_px = font_size_px;
            p.style.background = Rgb::new(0x10, 0x20, 0x30);
            p.style.line_height_px = Some(font_size_px + 4);
            p.design = design;
            let texts: Vec<String> = (0..lines).map(|i| format!("Small line {i}")).collect();
            p.document = lyrics(&texts.iter().map(String::as_str).collect::<Vec<_>>());
            w.upsert_page(band, &p)
        })
        .expect("write");
    });
}

const WIDE: CanvasSize = CanvasSize {
    width: 1920,
    height: 1080,
};

#[test]
fn personal_versions_take_the_frame_of_their_band_page() {
    let mut e = env();
    // Page 2: small font, another background and design size; 30 lines fit only there.
    let (band, page2) = (e.band, e.pages[1]);
    restyle(&mut e, page2, 20, WIDE, 30);
    let lib = e.lib();
    let shared = lib
        .page_detail(band, page2)
        .expect("p")
        .library
        .expect("lib");
    assert!(lib.page_list(band, e.arr).expect("list").pages[1].fits);
    let a = e.member("A");

    // "Make my own version" of a non-default page enters the library at once (M3.9a-2).
    let own = lib.make_own_version(band, a, page2).expect("own");
    assert!(own.value.item.in_library && own.value.item.fits);
    assert_eq!(
        own.undo.as_ref().expect("undo").action,
        EditAction::CreatePersonalContent
    );
    let shown = own.value.library_page.as_ref().expect("page");
    assert_eq!(
        (shown.style.clone(), shown.design, shown.layout),
        (shared.style.clone(), WIDE, Layout::Flow)
    );
    assert!(own.value.library_fit.as_ref().expect("fit").fits);
    let id: PersonalContentId = own.value.item.id.parse().expect("id");

    // The member view shows it in the band page's frame; other pages keep theirs.
    let v = lib.member_view(band, a, e.arr).expect("view");
    assert_eq!(v.pages[1].source, "own_page");
    assert!(v.pages[1].fits);
    assert_eq!(v.pages[1].shown.style, shared.style);
    assert_eq!(v.pages[1].shown.design, WIDE);
    assert_eq!(v.pages[1].shown.id, page2);

    // Drafts and the gate measure in the same frame: 30 lines fit, 60 do not.
    let rev = own.value.item.revision.clone().expect("rev");
    let texts: Vec<String> = (0..60).map(|i| format!("Mine {i}")).collect();
    let saved = lib
        .save_personal_draft(
            band,
            id,
            Some(&rev),
            &rich(&texts.iter().map(String::as_str).collect::<Vec<_>>()),
        )
        .expect("draft");
    assert!(!saved.fit.fits);
    let detail = lib.personal_detail(band, id).expect("detail");
    assert_eq!(
        detail.draft.as_ref().expect("draft").page.style,
        shared.style
    );
    assert_eq!(
        code(&lib.finish_personal(band, id, Some(&rev)).expect_err("gate")),
        "does_not_fit"
    );
    lib.discard_personal_draft(band, id).expect("discard");

    // Retargeting onto a default page re-checks the fit there: 30 lines at 42 px do not fit.
    let refused = lib
        .retarget_personal(band, id, &rev, e.page(2))
        .expect_err("retarget");
    let LibraryError::DoesNotFit { report, .. } = &refused else {
        panic!("{refused:?}")
    };
    assert!(report.problems.iter().any(|p| p.code == "too_tall"));
    assert_eq!(
        lib.personal_detail(band, id)
            .expect("d")
            .library
            .expect("lib")
            .scope,
        PersonalScope::Page { page_id: page2 },
        "nothing changed"
    );

    // A PDF view fills the band page's design size.
    let b = e.member("B");
    let pdf = lib
        .create_personal(
            band,
            b,
            e.arr,
            e.page(1),
            &PersonalBody::PdfView(view(&e.pdf, &[1])),
        )
        .expect("pdf");
    let page = pdf.value.library_page.expect("page");
    let Block::Canvas { elements } = &page.document.blocks[0] else {
        panic!("canvas")
    };
    assert_eq!((elements[0].w, elements[0].h), (1920, 1080));
    assert_eq!(page.style, shared.style);
}

#[test]
fn song_wide_versions_take_the_frame_of_each_page_they_are_shown_on() {
    let mut e = env();
    let (band, page2) = (e.band, e.pages[1]);
    restyle(&mut e, page2, 20, WIDE, 5);
    let lib = e.lib();
    let shared2 = lib
        .page_detail(band, page2)
        .expect("p")
        .library
        .expect("lib");
    let shared1 = lib
        .page_detail(band, e.pages[0])
        .expect("p")
        .library
        .expect("lib");
    let a = e.member("A");

    // 30 lines fit the small page but not the default ones: refused for the whole song, the
    // report names the failing frame.
    let texts: Vec<String> = (0..30).map(|i| format!("Mine {i}")).collect();
    let tall = rich(&texts.iter().map(String::as_str).collect::<Vec<_>>());
    let err = lib
        .create_personal(band, a, e.arr, PersonalTarget::Song, &tall)
        .expect_err("default pages");
    let LibraryError::DoesNotFit { report, .. } = &err else {
        panic!("{err:?}")
    };
    assert!(report.problems.iter().any(|p| p.code == "too_tall"));
    // As a page item of the small page it fits.
    e.create(a, e.page(1), &tall);

    // A short song-wide item fits everywhere and is shown in each page's frame.
    let b = e.member("B");
    let song = lib
        .create_personal(band, b, e.arr, PersonalTarget::Song, &rich(&["Everywhere"]))
        .expect("song");
    // The editor shows it in the frame of the arrangement's first page.
    assert_eq!(song.value.library_page.expect("page").style, shared1.style);
    let v = lib.member_view(band, b, e.arr).expect("view");
    assert!(v.pages.iter().all(|p| p.source == "own_song" && p.fits));
    assert_eq!(v.pages[0].shown.style, shared1.style);
    assert_eq!(v.pages[1].shown.style, shared2.style);
    assert_eq!(v.pages[1].shown.design, WIDE);
    assert_eq!(v.pages[2].shown.design, CanvasSize::default());
    for (shown, id) in v.pages.iter().zip(&e.pages) {
        assert_eq!(shown.shown.id, *id);
    }
}

#[test]
fn an_own_version_of_a_page_that_does_not_fit_is_kept_as_a_draft_only_item() {
    let mut e = env();
    // "Another app" stored page 2 with too many lines for its own frame (an unfit import).
    let (band, page) = (e.band, e.pages[1]);
    restyle(&mut e, page, 42, CanvasSize::default(), 40);
    let lib = e.lib();
    assert!(!lib.page_list(band, e.arr).expect("list").pages[1].fits);
    let a = e.member("A");
    let own = lib.make_own_version(band, a, page).expect("own");
    assert!(own.undo.is_none());
    assert!(!own.value.item.in_library && own.value.library.is_none());
    let draft = own.value.draft.as_ref().expect("draft");
    assert!(!draft.fit.fits && draft.base_revision.is_none());
    let id: PersonalContentId = own.value.item.id.parse().expect("id");
    // Listed as unsaved work and in the member's items; the view still shows the shared page.
    assert_eq!(
        lib.personal_drafts(band).expect("drafts")[0].id,
        id.to_string()
    );
    let v = lib.member_view(band, a, e.arr).expect("view");
    assert_eq!(v.pages[1].source, "shared");
    assert!(
        v.items
            .iter()
            .any(|i| i.id == id.to_string() && !i.in_library)
    );
    // A second attempt is refused while the draft exists.
    assert_eq!(
        code(&lib.make_own_version(band, a, page).expect_err("dup")),
        "invalid_input"
    );

    // Shorten it, finish without a library revision: it enters the library.
    let shorter: Vec<String> = (0..10).map(|i| format!("Small line {i}")).collect();
    lib.save_personal_draft(
        band,
        id,
        None,
        &rich(&shorter.iter().map(String::as_str).collect::<Vec<_>>()),
    )
    .expect("draft");
    let done = lib.finish_personal(band, id, None).expect("finish");
    assert_eq!(
        done.undo.expect("undo").action,
        EditAction::CreatePersonalContent
    );
    assert!(done.value.item.in_library);
    assert_eq!(
        lib.member_view(band, a, e.arr).expect("view").pages[1].source,
        "own_page"
    );

    // Discarding a draft-only item removes it.
    let page3 = e.pages[2];
    restyle(&mut e, page3, 42, CanvasSize::default(), 40);
    let lib = e.lib();
    let own = lib.make_own_version(band, a, page3).expect("own");
    let id: PersonalContentId = own.value.item.id.parse().expect("id");
    assert!(!own.value.item.in_library);
    assert!(lib.discard_personal_draft(band, id).expect("discard"));
    assert_eq!(
        code(&lib.personal_detail(band, id).expect_err("gone")),
        "not_found"
    );
}

// =============================================================================================
// Unreferenced content
// =============================================================================================

#[test]
fn unreferenced_content_is_kept_listed_reassigned_and_removed_only_explicitly() {
    let e = env();
    let lib = e.lib();
    let a = e.member("A");
    let on2 = e.create(a, e.page(1), &rich(&["On page two"]));
    let on3 = e.create(a, e.page(2), &rich(&["On page three"]));
    let rev = lib.page_list(e.band, e.arr).expect("list").pages[1]
        .revision
        .clone();
    lib.delete_page(e.band, e.pages[1], &rev)
        .expect("delete page");

    let list = lib.unreferenced_personal(e.band, None).expect("list");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, on2.to_string());
    assert!(list[0].unreferenced && list[0].page_number.is_none());
    assert_eq!(
        lib.unreferenced_personal(e.band, Some(e.member("B")))
            .expect("B")
            .len(),
        0
    );
    let v = lib.member_view(e.band, a, e.arr).expect("view");
    assert_eq!(v.pages.len(), 2);
    assert!(v.items.last().expect("last").unreferenced);
    assert_eq!(lib.member_list(e.band).expect("members")[0].unreferenced, 1);

    // Reassign: not onto page 3 (taken), onto page 1.
    let r = e.revision(on2);
    let dup = lib
        .retarget_personal(e.band, on2, &r, e.page(2))
        .expect_err("taken");
    assert_eq!(field_codes(&dup), [("target".to_owned(), "duplicate")]);
    // The same (deleted) page is no change; any page not in the arrangement is refused.
    assert!(
        lib.retarget_personal(e.band, on2, &r, e.page(1))
            .expect("same")
            .undo
            .is_none()
    );
    let gone = lib
        .retarget_personal(
            e.band,
            on2,
            &r,
            PersonalTarget::Page {
                page_id: PageId::new_v7(),
            },
        )
        .expect_err("not a page");
    assert_eq!(field_codes(&gone), [("target".to_owned(), "invalid")]);
    let moved = lib
        .retarget_personal(e.band, on2, &r, e.page(0))
        .expect("move");
    assert_eq!(
        moved.undo.as_ref().expect("undo").action,
        EditAction::RetargetPersonalContent
    );
    assert!(
        lib.unreferenced_personal(e.band, None)
            .expect("list")
            .is_empty()
    );
    assert_eq!(
        lib.member_view(e.band, a, e.arr).expect("view").pages[0].source,
        "own_page"
    );
    lib.undo(e.band, moved.undo.expect("undo").id)
        .expect("undo");
    assert_eq!(
        lib.unreferenced_personal(e.band, None).expect("list").len(),
        1
    );

    // Remove for good: only explicitly, via the trash (undoable).
    let entry = lib
        .delete_personal(e.band, on2, &e.revision(on2))
        .expect("delete");
    assert_eq!(entry.action, EditAction::DeletePersonalContent);
    assert!(
        lib.unreferenced_personal(e.band, None)
            .expect("list")
            .is_empty()
    );
    lib.undo(e.band, entry.id).expect("restore");
    assert_eq!(
        lib.unreferenced_personal(e.band, None).expect("list").len(),
        1
    );
    let _ = on3;
}

#[test]
fn restores_need_the_member_and_the_arrangement_back_first() {
    let e = env();
    let lib = e.lib();
    let a = e.member("A");
    let item = e.create(a, e.page(0), &rich(&["Mine"]));
    let deleted_item = lib
        .delete_personal(e.band, item, &e.revision(item))
        .expect("delete");
    let rev = lib.member_list(e.band).expect("list")[0].revision.clone();
    let deleted_member = lib.delete_member(e.band, a, &rev).expect("delete member");
    let refused = lib.undo(e.band, deleted_item.id).expect_err("member gone");
    assert_eq!(code(&refused), "undo_not_possible");
    assert!(refused.to_string().contains("member"));
    lib.undo(e.band, deleted_member.id).expect("member back");
    lib.undo(e.band, deleted_item.id).expect("item back");
    assert_eq!(
        lib.member_view(e.band, a, e.arr).expect("view").pages[0].source,
        "own_page"
    );
}

// =============================================================================================
// PDF assignment
// =============================================================================================

#[test]
fn pdf_pages_are_assigned_to_a_page_range_in_one_undoable_step() {
    let e = env();
    let lib = e.lib();
    let a = e.member("A");
    let existing = e.create(a, e.page(0), &rich(&["Notes on page one"]));
    let request = PdfAssignment {
        member_id: a.to_string(),
        arrangement_id: e.arr.to_string(),
        asset: e.pdf.to_string(),
        pdf_pages: vec![1],
        first_page: 1,
        last_page: 3,
        mode: AssignMode::All,
        fit: None,
        zoom_percent: None,
        rotation: None,
    };
    let preview = lib
        .preview_pdf_assignment(e.band, &request)
        .expect("preview");
    let changes: Vec<&str> = preview.rows.iter().map(|r| r.change).collect();
    assert_eq!(changes, ["replace", "create", "create"]);
    assert_eq!(preview.rows[0].before_kind, Some("richtext"));
    assert_eq!((preview.creates, preview.replaces), (2, 1));
    assert!(preview.rows.iter().all(|r| r.pdf_pages == [1]));
    assert_eq!(
        e.pending()
            .iter()
            .filter(|p| p.0 == "personal_content")
            .count(),
        1
    );

    // Anything changing in between makes the preview stale.
    let other = lib
        .save_personal_draft(e.band, existing, Some(&e.revision(existing)), &rich(&["x"]))
        .expect("draft");
    assert!(other.saved_at_ms.is_some());
    let with_draft = lib
        .preview_pdf_assignment(e.band, &request)
        .expect("preview");
    assert_eq!(with_draft.blocking_drafts, [existing.to_string()]);
    assert_eq!(
        code(
            &lib.assign_pdf(e.band, &request, &with_draft.revision)
                .expect_err("draft")
        ),
        "in_use"
    );
    lib.discard_personal_draft(e.band, existing)
        .expect("discard");
    let preview = lib
        .preview_pdf_assignment(e.band, &request)
        .expect("preview");
    let stale_rev = preview.revision.clone();
    lib.retarget_personal(
        e.band,
        existing,
        &e.revision(existing),
        PersonalTarget::Song,
    )
    .expect("retarget");
    assert_eq!(
        code(
            &lib.assign_pdf(e.band, &request, &stale_rev)
                .expect_err("stale")
        ),
        "stale_record"
    );
    let undo_retarget = lib.undo_history(e.band, 1).expect("history")[0].id;
    lib.undo(e.band, undo_retarget).expect("undo retarget");

    let preview = lib
        .preview_pdf_assignment(e.band, &request)
        .expect("preview");
    let done = lib
        .assign_pdf(e.band, &request, &preview.revision)
        .expect("assign");
    let undo = done.undo.expect("undo");
    assert_eq!(undo.action, EditAction::AssignPdf);
    assert_eq!(undo.asset_name.as_deref(), Some("Sheet.pdf"));
    assert_eq!(undo.member_name.as_deref(), Some("A"));
    let v = lib.member_view(e.band, a, e.arr).expect("view");
    assert!(v.pages.iter().all(|p| p.source == "own_page"));
    let detail = lib.personal_detail(e.band, existing).expect("detail");
    assert_eq!(
        detail.library.expect("lib").body,
        PersonalBody::PdfView(view(&e.pdf, &[1]))
    );
    // Doing it again changes nothing.
    let again = lib.preview_pdf_assignment(e.band, &request).expect("again");
    assert!(again.rows.iter().all(|r| r.change == "unchanged"));
    assert!(
        lib.assign_pdf(e.band, &request, &again.revision)
            .expect("noop")
            .undo
            .is_none()
    );

    // One undo removes the new items and restores the replaced one.
    lib.undo(e.band, undo.id).expect("undo");
    let v = lib.member_view(e.band, a, e.arr).expect("view");
    let sources: Vec<&str> = v.pages.iter().map(|p| p.source).collect();
    assert_eq!(sources, ["own_page", "shared", "shared"]);
    assert_eq!(
        lib.personal_detail(e.band, existing)
            .expect("d")
            .library
            .expect("lib")
            .body,
        rich(&["Notes on page one"])
    );

    // One PDF page per stage page.
    let each = PdfAssignment {
        pdf_pages: vec![2, 3],
        first_page: 2,
        last_page: 3,
        mode: AssignMode::OneEach,
        ..request.clone()
    };
    let p = lib.preview_pdf_assignment(e.band, &each).expect("preview");
    assert_eq!(p.rows[0].pdf_pages, [2]);
    assert_eq!(p.rows[1].pdf_pages, [3]);
    lib.assign_pdf(e.band, &each, &p.revision).expect("assign");

    // Validation.
    let bad = PdfAssignment {
        pdf_pages: vec![0, 4],
        first_page: 3,
        last_page: 2,
        zoom_percent: Some(10),
        rotation: Some(45),
        ..request.clone()
    };
    let fields: Vec<String> =
        field_codes(&lib.preview_pdf_assignment(e.band, &bad).expect_err("bad"))
            .into_iter()
            .map(|(f, _)| f)
            .collect();
    assert_eq!(
        fields,
        [
            "pdfPages[0]",
            "pdfPages[1]",
            "lastPage",
            "zoomPercent",
            "rotation"
        ]
    );
    let mismatch = PdfAssignment {
        mode: AssignMode::OneEach,
        ..request.clone()
    };
    assert_eq!(
        field_codes(
            &lib.preview_pdf_assignment(e.band, &mismatch)
                .expect_err("count")
        ),
        [("pdfPages".to_owned(), "invalid")]
    );
    let json = serde_json::to_value(&request).expect("json");
    assert_eq!(json["memberId"], a.to_string());
    assert_eq!(json["mode"], "all");
    assert!(
        serde_json::from_str::<PdfAssignment>(
            r#"{"memberId":"x","arrangementId":"y","asset":"z","pdfPages":[1],"firstPage":1,"lastPage":1,"extra":1}"#
        )
        .is_err()
    );
}

// =============================================================================================
// Isolation and JSON
// =============================================================================================

#[test]
fn bands_are_isolated_and_targets_parse_from_json() {
    let e = env();
    let lib = e.lib();
    let a = e.member("A");
    let item = e.create(a, e.page(0), &rich(&["Mine"]));
    let other = new_band(lib, "Other band");
    assert_eq!(
        code(&lib.personal_detail(other, item).expect_err("other band")),
        "not_found"
    );
    assert_eq!(
        code(&lib.member_view(other, a, e.arr).expect_err("other band")),
        "not_found"
    );
    assert_eq!(
        code(&lib.member_usage(other, a).expect_err("other band")),
        "not_found"
    );
    assert!(lib.member_list(other).expect("list").is_empty());
    assert_eq!(
        code(
            &lib.create_personal(other, a, e.arr, PersonalTarget::Song, &rich(&["x"]))
                .expect_err("x")
        ),
        "not_found"
    );
    assert_eq!(
        code(&lib.member_list(BandId::new_v7()).expect_err("unknown")),
        "unknown_band"
    );

    let page: PersonalTarget =
        serde_json::from_str(&format!(r#"{{"scope":"page","pageId":"{}"}}"#, e.pages[0]))
            .expect("page");
    assert_eq!(page, e.page(0));
    let song: PersonalTarget = serde_json::from_str(r#"{"scope":"song"}"#).expect("song");
    assert_eq!(song, PersonalTarget::Song);
    assert!(serde_json::from_str::<PersonalTarget>(r#"{"scope":"chapter"}"#).is_err());

    // The detail JSON carries the item row and the record in band-repository form.
    let json =
        serde_json::to_value(lib.personal_detail(e.band, item).expect("detail")).expect("json");
    assert_eq!(json["item"]["kind"], "richtext");
    assert_eq!(json["item"]["pageNumber"], 1);
    assert_eq!(json["library"]["scope"]["type"], "page");
    assert_eq!(json["libraryPage"]["layout"], "flow");

    // `personal_page` alone (pure) for a song-wide PDF view.
    let detail = lib.personal_detail(e.band, item).expect("detail");
    let mut record = detail.library.expect("lib");
    record.body = PersonalBody::PdfView(view(&e.pdf, &[1]));
    let page = personal_page(&record, e.pages[2]);
    assert_eq!(page.id, e.pages[2]);
    assert_eq!(page.layout, Layout::Canvas);
}

#[test]
fn kept_conflicts_resolve_to_the_lowest_id_and_the_device_account_is_not_deletable() {
    let mut e = env();
    let a = e.member("A");
    let first = e.create(a, e.page(0), &rich(&["Mine"]));
    let rev = e.lib().member_list(e.band).expect("list")[0]
        .revision
        .clone();

    // "Another app" (a sync keeping both versions) adds a second item for the same page and
    // stores this device's band account as member A.
    let band = e.band;
    e.with_store(|store| {
        let mut copy = store
            .read(|r| r.get_personal_content(band, first))
            .expect("read")
            .expect("item");
        // Both IDs are v7; the one created later sorts higher, the lower one wins.
        copy.id = PersonalContentId::new_v7();
        copy.body = rich(&["Conflict copy"]);
        let account = cs_store::BandAccount {
            band_id: band,
            member_id: a,
            display_name: "A".into(),
            data_source: cs_store::DataSource::GitRemote,
            credential_ref: None,
            last_opened_ms: None,
        };
        store
            .write(move |w| {
                w.upsert_personal_content(band, &copy)?;
                w.upsert_band_account(&account)
            })
            .expect("write");
    });
    let lib = e.lib();
    let v = lib.member_view(e.band, a, e.arr).expect("view");
    assert_eq!(v.pages[0].source, "own_page");
    assert_eq!(
        v.pages[0].personal_content_id.as_deref(),
        Some(first.to_string().as_str())
    );
    assert_eq!(v.pages[0].shown.document, lyrics(&["Mine"]));
    assert_eq!(v.items.len(), 2);

    let summary = &lib.member_list(e.band).expect("list")[0];
    assert!(summary.device_account);
    assert_eq!(summary.personal_contents, 2);
    let usage = lib.member_usage(e.band, a).expect("usage");
    assert!(usage.device_account);
    let refused = lib
        .delete_member(e.band, a, &rev)
        .expect_err("device account");
    assert_eq!(code(&refused), "in_use");
    assert!(
        e.pending()
            .iter()
            .all(|(t, _, c)| t != "member" || c != "delete")
    );
}
