//! Desktop teleprompter "as member" (M3.9a): the member's personal layer is built with the
//! snapshot, stored with the session in one transaction, restored and verified after a
//! restart, checked and reloaded on request, and its assets are served – synthetic data only.

use std::path::PathBuf;

use cs_app::bands::NewBand;
use cs_app::edit::SongInput;
use cs_app::library::{LIBRARY_FILE, Library};
use cs_app::members::MemberInput;
use cs_app::personal::PersonalTarget;
use cs_app::sets::{SetEntryInput, ShowInput};
use cs_app::teleprompter::Action;
use cs_domain::asset::AssetHash;
use cs_domain::band::{Locale, MemberRole};
use cs_domain::document::{Block, Line, PageDocument, Span};
use cs_domain::id::{ArrangementId, BandId, MemberId, PageId, PersonalContentId, ShowId, SongId};
use cs_domain::key::KeyNotation;
use cs_domain::personal::{PdfFit, PdfView, PersonalBody, Rotation};
use cs_fixture_gen::pdf::synthetic_pdf;
use cs_snapshot::{PersonalLayer, PersonalResolved, Snapshot};

struct Env {
    tmp: tempfile::TempDir,
    lib: Option<Library>,
    band: BandId,
    arr: ArrangementId,
    pages: Vec<PageId>,
    show: ShowId,
    member: MemberId,
    pdf: AssetHash,
    /// Member's page-scoped item on page 1.
    item: PersonalContentId,
}

fn rich(text: &str) -> PersonalBody {
    PersonalBody::RichText(PageDocument::new(vec![Block::Lyrics {
        lines: vec![Line {
            spans: vec![Span {
                text: text.into(),
                voice: None,
                bold: false,
            }],
            chords: vec![],
        }],
    }]))
}

fn env() -> Env {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    let band: BandId = lib
        .create_band(&NewBand {
            name: "Synthetic band".into(),
            locale: Locale::En,
            key_notation: KeyNotation::English,
        })
        .expect("band")
        .value
        .band_id
        .parse()
        .expect("band");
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
    let song_id: SongId = song.value.id.parse().expect("song");
    let arr: ArrangementId = song.value.arrangements[0].id.parse().expect("arr");
    let pages: Vec<PageId> = (0..2)
        .map(|_| {
            lib.create_page(band, arr, None)
                .expect("page")
                .value
                .page_id
                .parse()
                .expect("page")
        })
        .collect();
    let set = lib.create_set(band, "Set").expect("set").value;
    let set_id = set.id.parse().expect("set id");
    lib.add_set_entry(
        band,
        set_id,
        &set.revision,
        song_id,
        &SetEntryInput::default(),
        None,
    )
    .expect("entry");
    let show = lib
        .create_show(
            band,
            &ShowInput {
                name: "Show".into(),
                date: None,
                venue: None,
                notes: None,
            },
        )
        .expect("show")
        .value;
    let show_id: ShowId = show.id.parse().expect("show id");
    lib.add_show_set(band, show_id, &show.revision, set_id, None, None)
        .expect("slot");
    let member: MemberId = lib
        .create_member(
            band,
            &MemberInput {
                display_name: "Bass player".into(),
                instruments: vec![],
                role: MemberRole::Member,
                active: true,
            },
        )
        .expect("member")
        .value
        .id
        .parse()
        .expect("member");
    let pdf: AssetHash = lib
        .add_pdf_bytes(band, &synthetic_pdf("Own sheet", 2), "Own sheet.pdf")
        .expect("pdf")
        .value
        .asset
        .hash
        .parse()
        .expect("hash");
    let item = lib
        .create_personal(
            band,
            member,
            arr,
            PersonalTarget::Page { page_id: pages[0] },
            &rich("My notes"),
        )
        .expect("item")
        .value
        .item
        .id
        .parse()
        .expect("item");
    lib.create_personal(
        band,
        member,
        arr,
        PersonalTarget::Song,
        &PersonalBody::PdfView(PdfView {
            asset: pdf.clone(),
            pdf_pages: vec![2.try_into().expect("page")],
            rotation: Rotation::R0,
            fit: PdfFit::Page,
            zoom_percent: 100,
        }),
    )
    .expect("song item");
    Env {
        tmp,
        lib: Some(lib),
        band,
        arr,
        pages,
        show: show_id,
        member,
        pdf,
        item,
    }
}

impl Env {
    fn lib(&self) -> &Library {
        self.lib.as_ref().expect("open")
    }

    fn data(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    fn restart(&mut self) {
        self.lib.take().expect("open").close().expect("close");
        self.lib = Some(Library::open(&self.data()).expect("reopen"));
    }

    fn with_closed_db(&mut self, sql: &str) {
        self.lib.take().expect("open").close().expect("close");
        let c = rusqlite::Connection::open(self.data().join(LIBRARY_FILE)).expect("raw");
        c.execute_batch(sql).expect("sql");
        drop(c);
        self.lib = Some(Library::open(&self.data()).expect("reopen"));
    }

    fn layer_rows(&self) -> i64 {
        let c = rusqlite::Connection::open(self.data().join(LIBRARY_FILE)).expect("raw");
        c.query_row("SELECT count(*) FROM local_personal_layers", [], |r| {
            r.get(0)
        })
        .expect("count")
    }

    /// The open snapshot and layer, verified like the window would.
    fn opened(&self) -> (Snapshot, PersonalLayer) {
        let state = self.lib().teleprompter_state(self.band).expect("state");
        let snap = Snapshot::from_bytes(
            &self
                .lib()
                .teleprompter_snapshot(self.band, state.snapshot_id.as_deref().expect("open"))
                .expect("snapshot"),
        )
        .expect("verified");
        let member = state.member.expect("member");
        let layer = PersonalLayer::from_bytes(
            &self
                .lib()
                .teleprompter_personal_layer(self.band, &member.layer_id)
                .expect("layer"),
            &snap,
        )
        .expect("verified layer");
        (snap, layer)
    }
}

#[test]
fn a_show_opened_as_member_carries_their_layer_and_survives_a_restart() {
    let mut e = env();
    let shared = e.lib().teleprompter_open(e.band, e.show).expect("open");
    assert!(shared.state.member.is_none());
    assert_eq!(e.layer_rows(), 0);

    let opened = e
        .lib()
        .teleprompter_open_as(e.band, e.show, Some(e.member))
        .expect("open as");
    let member = opened.state.member.clone().expect("member");
    assert_eq!(member.name, "Bass player");
    assert_eq!(member.id, e.member.to_string());
    assert!(opened.asset_problems.is_empty());
    // Same shared snapshot for everyone (the layer is separate).
    assert_eq!(opened.state.snapshot_id, shared.state.snapshot_id);
    assert_eq!(e.layer_rows(), 1);

    let (snap, layer) = e.opened();
    assert_eq!(layer.snapshot_id(), snap.id());
    assert!(
        matches!(layer.resolve(e.arr, e.pages[0]), PersonalResolved::Page(c) if c.id == e.item)
    );
    assert!(matches!(
        layer.resolve(e.arr, e.pages[1]),
        PersonalResolved::Song(_)
    ));
    // The PDF only the member's content uses is served, verified.
    let bytes = e
        .lib()
        .teleprompter_asset_bytes(e.band, &e.pdf)
        .expect("asset of the layer");
    assert_eq!(bytes, synthetic_pdf("Own sheet", 2));
    assert_eq!(
        e.lib()
            .teleprompter_personal_layer(e.band, &"0".repeat(64))
            .expect_err("stale")
            .code(),
        "stale_record"
    );

    // Navigate, restart: position, snapshot and layer come back unchanged.
    e.lib()
        .teleprompter_apply(e.band, Action::NextPage, None)
        .expect("next");
    e.lib()
        .teleprompter_apply(e.band, Action::NextPage, None)
        .expect("next");
    let before = e.lib().teleprompter_state(e.band).expect("state");
    e.restart();
    let after = e.lib().teleprompter_state(e.band).expect("state");
    assert_eq!(after, before);
    assert!(after.member_recovery.is_none());
    assert_eq!(e.opened().1.id(), layer.id());

    // Opening without a member removes the layer in the same step.
    e.lib().teleprompter_open(e.band, e.show).expect("shared");
    assert_eq!(e.layer_rows(), 0);
    assert_eq!(
        e.lib()
            .teleprompter_personal_layer(e.band, layer.id())
            .expect_err("none")
            .code(),
        "not_found"
    );
    e.lib()
        .teleprompter_open_as(e.band, e.show, Some(e.member))
        .expect("again");
    e.lib().teleprompter_close(e.band).expect("close");
    assert_eq!(e.layer_rows(), 0);
}

#[test]
fn edits_are_offered_as_a_reload_and_a_removed_member_falls_back_to_shared() {
    let e = env();
    let lib = e.lib();
    let opened = lib
        .teleprompter_open_as(e.band, e.show, Some(e.member))
        .expect("open as");
    let first_layer = opened.state.member.clone().expect("member").layer_id;
    let check = lib.teleprompter_check(e.band).expect("check");
    assert_eq!((check.library, check.personal), ("current", "current"));

    // A personal edit changes the layer, not the shared snapshot.
    let rev = lib
        .personal_detail(e.band, e.item)
        .expect("detail")
        .item
        .revision
        .expect("rev");
    lib.save_personal_draft(e.band, e.item, Some(&rev), &rich("Edited notes"))
        .expect("draft");
    // Drafts are not stage content.
    assert_eq!(
        lib.teleprompter_check(e.band).expect("check").personal,
        "current"
    );
    lib.finish_personal(e.band, e.item, Some(&rev))
        .expect("finish");
    let check = lib.teleprompter_check(e.band).expect("check");
    assert_eq!((check.library, check.personal), ("current", "changed"));
    // Trusted until reloaded.
    assert_eq!(
        lib.teleprompter_state(e.band)
            .expect("state")
            .member
            .expect("m")
            .layer_id,
        first_layer
    );
    lib.teleprompter_apply(e.band, Action::NextPage, None)
        .expect("next");
    let position = lib.teleprompter_state(e.band).expect("state").position;
    let snapshot_id = opened.state.snapshot_id.clone().expect("id");
    let reloaded = lib
        .teleprompter_reload(e.band, &snapshot_id)
        .expect("reload");
    assert!(reloaded.changed);
    assert!(!reloaded.position_moved);
    assert_eq!(reloaded.state.position, position);
    assert_ne!(
        reloaded.state.member.as_ref().expect("m").layer_id,
        first_layer
    );
    assert_eq!(
        reloaded.state.snapshot_id.as_deref(),
        Some(snapshot_id.as_str())
    );
    let (_, layer) = e.opened();
    let PersonalResolved::Page(c) = layer.resolve(e.arr, e.pages[0]) else {
        panic!("page item")
    };
    assert_eq!(c.body, rich("Edited notes"));
    let unchanged = lib
        .teleprompter_reload(e.band, &snapshot_id)
        .expect("reload");
    assert!(!unchanged.changed);

    // The member leaves the library: check says so, reload continues with shared content.
    let rev = lib.member_list(e.band).expect("members")[0]
        .revision
        .clone();
    lib.delete_member(e.band, e.member, &rev).expect("delete");
    assert_eq!(
        lib.teleprompter_check(e.band).expect("check").personal,
        "member_deleted"
    );
    let reloaded = lib
        .teleprompter_reload(e.band, &snapshot_id)
        .expect("reload");
    assert!(reloaded.state.member.is_none());
    assert_eq!(
        reloaded
            .state
            .member_recovery
            .as_ref()
            .expect("recovery")
            .code,
        "member_deleted"
    );
    assert_eq!(reloaded.state.position, position);
    assert_eq!(
        lib.teleprompter_open_as(e.band, e.show, Some(e.member))
            .expect_err("gone")
            .code(),
        "not_found"
    );
}

#[test]
fn a_damaged_layer_keeps_the_show_with_shared_content() {
    let mut e = env();
    e.lib()
        .teleprompter_open_as(e.band, e.show, Some(e.member))
        .expect("open as");
    e.lib()
        .teleprompter_apply(e.band, Action::NextPage, None)
        .expect("next");
    let before = e.lib().teleprompter_state(e.band).expect("state");
    e.with_closed_db("UPDATE local_personal_layers SET bytes = X'7B7D'");
    let after = e.lib().teleprompter_state(e.band).expect("state");
    assert!(after.recovery.is_none());
    assert_eq!(after.position, before.position);
    assert_eq!(after.snapshot_id, before.snapshot_id);
    assert!(after.member.is_none());
    assert_eq!(
        after.member_recovery.expect("member recovery").code,
        "personal_layer_invalid"
    );
    // Opening again as the member repairs it.
    let reopened = e
        .lib()
        .teleprompter_open_as(e.band, e.show, Some(e.member))
        .expect("open as");
    assert!(reopened.state.member.is_some() && reopened.state.member_recovery.is_none());
}

#[test]
fn content_the_stage_would_refuse_is_refused_and_changes_nothing() {
    let mut e = env();
    e.lib().teleprompter_open(e.band, e.show).expect("open");
    let before = e.lib().teleprompter_state(e.band).expect("state");
    // "Another app" points the member's item at a PDF the band does not have.
    let missing = "b".repeat(64);
    let (band, item) = (e.band, e.item);
    e.with_closed_db(&format!(
        "UPDATE personal_contents SET body = json_object('type', 'pdf_view', 'content',
           json_object('asset', '{missing}', 'pdf_pages', json_array(1), 'rotation', 0,
                       'fit', 'page', 'zoom_percent', 100))
         WHERE band_id = '{band}' AND id = '{item}'"
    ));
    let err = e
        .lib()
        .teleprompter_open_as(e.band, e.show, Some(e.member))
        .expect_err("refused");
    assert_eq!(err.code(), "personal_not_loadable");
    assert!(err.to_string().contains("Bass player"));
    assert_eq!(e.lib().teleprompter_state(e.band).expect("state"), before);
    assert_eq!(e.layer_rows(), 0);
}
