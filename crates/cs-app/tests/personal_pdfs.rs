//! Moving personal content to a new PDF (M3.5b, ADR-0007 amendment 2026-12-09): one item per
//! call, same mapping rules as the band replacement, journal (outbox, undo, stale refusal),
//! another member's content untouched, the "still on a replaced PDF" list, the single asset
//! lookup and band isolation – synthetic PDFs (`cs-fixture-gen`) only.

use std::path::{Path, PathBuf};

use cs_app::edit::{EditAction, SongInput};
use cs_app::library::{LIBRARY_FILE, Library, LibraryError};
use cs_app::pdfs::{PdfPageMap, PdfPagesInput, PdfReplacement};
use cs_app::personal_pdfs::PersonalPdfMove;
use cs_domain::asset::AssetHash;
use cs_domain::document::{Block, CanvasElement, ElementKind, PageDocument};
use cs_domain::id::{ArrangementId, BandId, PageId, PersonalContentId};
use cs_domain::personal::{
    PdfFit, PdfView, PersonalBody, PersonalContent, PersonalScope, Rotation,
};
use cs_fixture_gen::pdf::synthetic_pdf;
use cs_fixture_gen::{Profile, Spec, generate};
use cs_store::Store;

struct Env {
    _tmp: tempfile::TempDir,
    data: PathBuf,
    lib: Library,
    band: BandId,
    twin: Option<BandId>,
    arr: ArrangementId,
    old: AssetHash,
    new: AssetHash,
    pages: Vec<PageId>,
    /// Member A: page-scoped `pdf_view` [1] on page 1.
    a1: PersonalContentId,
    /// Member A: song-wide canvas with a view [2, 3] and a text box.
    a2: PersonalContentId,
    /// Member B: song-wide `pdf_view` [3].
    b: PersonalContentId,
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

fn canvas(asset: &AssetHash, pages: &[u32]) -> PageDocument {
    PageDocument::new(vec![Block::Canvas {
        elements: vec![
            CanvasElement {
                x: 0,
                y: 0,
                w: 100,
                h: 100,
                z: 1,
                kind: ElementKind::TextBox { lines: Vec::new() },
            },
            CanvasElement {
                x: 100,
                y: 0,
                w: 1400,
                h: 1080,
                z: 0,
                kind: ElementKind::PdfView(view(asset, pages)),
            },
        ],
    }])
}

/// Old PDF (3 pages) on three band pages, new PDF (2 pages), and personal content of two
/// members written straight into the DB (the app has no personal content editor yet).
fn env_with(profile: Profile) -> Env {
    let tmp = tempfile::tempdir().expect("tmp");
    let data = tmp.path().join("data");
    let fixture = generate(&Spec { seed: 3, profile }).expect("fixture");
    let lib = Library::open(&data).expect("library");
    for (i, b) in fixture.bands.iter().enumerate() {
        let repo = tmp.path().join(format!("repo{i}"));
        b.write_repo(&repo).expect("repo");
        lib.import_repository(&repo).expect("import");
    }
    let gen_band = &fixture.bands[0].data.library;
    let band = gen_band.band.id;
    let twin = fixture.bands.get(1).map(|b| b.data.library.band.id);
    let song = lib
        .create_song(
            band,
            &SongInput {
                title: "Personal PDF song".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    let arr: ArrangementId = song.value.arrangements[0].id.parse().expect("arr");
    let add = |title: &str, pages| -> AssetHash {
        lib.add_pdf_bytes(band, &synthetic_pdf(title, pages), &format!("{title}.pdf"))
            .expect("add")
            .value
            .asset
            .hash
            .parse()
            .expect("hash")
    };
    let old = add("Sheet v1", 3);
    let new = add("Sheet v2", 2);
    let rev = lib.page_list(band, arr).expect("list").arrangement_revision;
    let pages: Vec<PageId> = lib
        .add_pdf_pages(
            band,
            arr,
            &rev,
            &PdfPagesInput {
                asset: old.to_string(),
                ..PdfPagesInput::default()
            },
            None,
        )
        .expect("pages")
        .value
        .page_ids
        .iter()
        .map(|p| p.parse().expect("page"))
        .collect();
    lib.close().expect("close");

    let (member_a, member_b) = (gen_band.members[0].id, gen_band.members[1].id);
    let item = |member, scope, body| PersonalContent {
        id: PersonalContentId::new_v7(),
        band_id: band,
        member_id: member,
        arrangement_id: arr,
        scope,
        body,
    };
    let a1 = item(
        member_a,
        PersonalScope::Page { page_id: pages[0] },
        PersonalBody::PdfView(view(&old, &[1])),
    );
    let a2 = item(
        member_a,
        PersonalScope::Song,
        PersonalBody::Canvas(canvas(&old, &[2, 3])),
    );
    let b = item(
        member_b,
        PersonalScope::Song,
        PersonalBody::PdfView(view(&old, &[3])),
    );
    let ids = (a1.id, a2.id, b.id);
    let store = Store::open(data.join(LIBRARY_FILE)).expect("store");
    store
        .write(move |w| {
            for c in [a1, a2, b] {
                w.upsert_personal_content(band, &c)?;
            }
            Ok(())
        })
        .expect("personal content");
    store.close().expect("close store");
    Env {
        lib: Library::open(&data).expect("reopen"),
        _tmp: tmp,
        data,
        band,
        twin,
        arr,
        old,
        new,
        pages,
        a1: ids.0,
        a2: ids.1,
        b: ids.2,
    }
}

fn env() -> Env {
    env_with(Profile::Small)
}

fn m(old_page: u32, new_page: Option<u32>) -> PdfPageMap {
    PdfPageMap { old_page, new_page }
}

impl Env {
    fn req(&self, item: PersonalContentId, mapping: Vec<PdfPageMap>) -> PersonalPdfMove {
        PersonalPdfMove {
            personal_content_id: item.to_string(),
            old_asset: self.old.to_string(),
            new_asset: self.new.to_string(),
            mapping,
        }
    }

    /// Reads a personal content record (library closed and reopened around it).
    fn body(&mut self, id: PersonalContentId) -> PersonalBody {
        let lib = std::mem::replace(
            &mut self.lib,
            Library::open(&scratch(&self.data)).expect("x"),
        );
        lib.close().expect("close");
        let store = Store::open(self.data.join(LIBRARY_FILE)).expect("store");
        let band = self.band;
        let body = store
            .read(|r| r.get_personal_content(band, id))
            .expect("read")
            .expect("present")
            .body;
        store.close().expect("close");
        let tmp = std::mem::replace(&mut self.lib, Library::open(&self.data).expect("reopen"));
        tmp.close().expect("close scratch");
        body
    }
}

/// A throw-away library folder next to `data` (to hold `Env::lib` while the real one is
/// closed).
fn scratch(data: &Path) -> PathBuf {
    data.with_file_name("scratch")
}

fn views(body: &PersonalBody) -> Vec<(AssetHash, Vec<u32>)> {
    let one = |v: &PdfView| {
        (
            v.asset.clone(),
            v.pdf_pages.iter().map(|p| p.get()).collect(),
        )
    };
    match body {
        PersonalBody::PdfView(v) => vec![one(v)],
        PersonalBody::Canvas(d) | PersonalBody::RichText(d) => d
            .blocks
            .iter()
            .flat_map(|b| match b {
                Block::Canvas { elements } => elements.iter().collect::<Vec<_>>(),
                Block::Lyrics { .. } => Vec::new(),
            })
            .filter_map(|el| match &el.kind {
                ElementKind::PdfView(v) => Some(one(v)),
                _ => None,
            })
            .collect(),
        PersonalBody::ChordPro(_) => Vec::new(),
    }
}

fn code<T: std::fmt::Debug>(r: Result<T, LibraryError>) -> &'static str {
    r.expect_err("refused").code()
}

#[test]
fn moving_one_item_changes_only_that_item() {
    let mut e = env();
    let preview = e
        .lib
        .preview_personal_pdf_move(e.band, &e.req(e.a1, vec![]))
        .expect("preview");
    assert!(preview.changes);
    assert_eq!(preview.kept_views, 0);
    let row = &preview.personal_content;
    assert_eq!(row.id, e.a1.to_string());
    assert_eq!((row.scope, row.page_number), ("page", Some(1)));
    assert!(row.member_name.is_some());
    assert_eq!(row.views[0].before, [1]);
    assert_eq!(row.views[0].after, Some(vec![1]));
    let json = serde_json::to_value(&preview).expect("json");
    assert_eq!(
        json["personalContent"]["views"][0]["after"],
        serde_json::json!([1])
    );
    assert_eq!(json["newAsset"]["pdfPageCount"], 2);

    let pending_before = e.lib.pending_changes(e.band).expect("pending").len();
    let done = e
        .lib
        .move_personal_pdf(e.band, &e.req(e.a1, vec![]), &preview.revision)
        .expect("move");
    assert_eq!(done.value, preview);
    let undo = done.undo.expect("undo");
    assert_eq!(undo.action, EditAction::MovePersonalPdf);
    assert_eq!(undo.asset_name.as_deref(), Some("Sheet v1.pdf"));
    assert_eq!(undo.arrangement_id, Some(e.arr.to_string()));
    let pending = e.lib.pending_changes(e.band).expect("pending");
    assert_eq!(pending.len(), pending_before + 1);
    let last = pending.last().expect("row");
    assert_eq!(
        (last.record_type, last.record_id.as_str(), last.change),
        ("personal_content", e.a1.to_string().as_str(), "upsert")
    );
    // Only this item moved: the member's other item, the other member and the band pages stay.
    assert_eq!(views(&e.body(e.a1)), [(e.new.clone(), vec![1])]);
    assert_eq!(views(&e.body(e.a2)), [(e.old.clone(), vec![2, 3])]);
    assert_eq!(views(&e.body(e.b)), [(e.old.clone(), vec![3])]);
    for p in e.pages.clone() {
        let page = e
            .lib
            .page_detail(e.band, p)
            .expect("detail")
            .library
            .expect("page");
        assert_eq!(page.document.asset_refs(), [&e.old]);
    }

    e.lib.undo(e.band, undo.id).expect("undo");
    assert_eq!(views(&e.body(e.a1)), [(e.old.clone(), vec![1])]);
}

#[test]
fn mapping_rules_and_kept_views() {
    let mut e = env();
    // Default mapping: [2, 3] has no counterpart for 3 → stays; nothing to do.
    let p = e
        .lib
        .preview_personal_pdf_move(e.band, &e.req(e.a2, vec![]))
        .expect("preview");
    assert!(!p.changes);
    assert_eq!(p.kept_views, 1);
    assert_eq!(p.personal_content.views[0].after, None);
    assert_eq!(
        (
            p.personal_content.views[0].block,
            p.personal_content.views[0].element
        ),
        (Some(0), Some(1))
    );
    let done = e
        .lib
        .move_personal_pdf(e.band, &e.req(e.a2, vec![]), &p.revision)
        .expect("no-op move");
    assert!(done.undo.is_none());
    assert_eq!(views(&e.body(e.a2)), [(e.old.clone(), vec![2, 3])]);

    // Explicit 3 → 2: the view switches, the text box stays.
    let req = e.req(e.a2, vec![m(3, Some(2))]);
    let p2 = e
        .lib
        .preview_personal_pdf_move(e.band, &req)
        .expect("preview");
    assert!(p2.changes);
    assert_ne!(
        p2.revision, p.revision,
        "the mapping is part of the revision"
    );
    // A revision of another mapping is stale.
    assert_eq!(
        code(e.lib.move_personal_pdf(e.band, &req, &p.revision)),
        "stale_record"
    );
    e.lib
        .move_personal_pdf(e.band, &req, &p2.revision)
        .expect("move");
    let body = e.body(e.a2);
    assert_eq!(views(&body), [(e.new.clone(), vec![2, 2])]);
    let PersonalBody::Canvas(doc) = body else {
        panic!("canvas");
    };
    let [Block::Canvas { elements }] = doc.blocks.as_slice() else {
        panic!("block");
    };
    assert!(matches!(elements[0].kind, ElementKind::TextBox { .. }));
    // The item no longer shows the old PDF: the old preview cannot be applied.
    assert_eq!(
        code(e.lib.move_personal_pdf(e.band, &req, &p2.revision)),
        "invalid_argument"
    );
    // `null`: no counterpart → stays.
    let p3 = e
        .lib
        .preview_personal_pdf_move(e.band, &e.req(e.b, vec![m(3, None)]))
        .expect("preview");
    assert!(!p3.changes);
}

#[test]
fn validation() {
    let e = env();
    let fields = |mapping| match e
        .lib
        .preview_personal_pdf_move(e.band, &e.req(e.a1, mapping))
    {
        Err(LibraryError::Invalid(errs)) => errs
            .into_iter()
            .map(|f| (f.field, f.code))
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        fields(vec![m(0, Some(1))]),
        [("mapping[0].oldPage".into(), "out_of_range")]
    );
    assert_eq!(
        fields(vec![m(1, Some(3))]),
        [("mapping[0].newPage".into(), "out_of_range")]
    );
    assert_eq!(
        fields(vec![m(2, None), m(2, Some(1))]),
        [("mapping[1].oldPage".into(), "duplicate")]
    );
    let same = PersonalPdfMove {
        new_asset: e.old.to_string(),
        ..e.req(e.a1, vec![])
    };
    assert_eq!(
        code(e.lib.preview_personal_pdf_move(e.band, &same)),
        "invalid_argument"
    );
    let unknown = e.req(PersonalContentId::new_v7(), vec![]);
    assert_eq!(
        code(e.lib.preview_personal_pdf_move(e.band, &unknown)),
        "not_found"
    );
    let bad = PersonalPdfMove {
        personal_content_id: "x".into(),
        ..e.req(e.a1, vec![])
    };
    assert_eq!(
        code(e.lib.preview_personal_pdf_move(e.band, &bad)),
        "invalid_argument"
    );
    // The item does not show that PDF (moving from the new PDF).
    let wrong = PersonalPdfMove {
        old_asset: e.new.to_string(),
        new_asset: e.old.to_string(),
        ..e.req(e.a1, vec![])
    };
    assert_eq!(
        code(e.lib.preview_personal_pdf_move(e.band, &wrong)),
        "invalid_argument"
    );
    assert!(
        serde_json::from_str::<PersonalPdfMove>(
            r#"{"personalContentId":"a","oldAsset":"b","newAsset":"c","member":"x"}"#
        )
        .is_err()
    );
}

#[test]
fn items_left_on_a_replaced_pdf_are_listed() {
    let e = env();
    // Band pages still show the old PDF: nothing is "left behind".
    assert!(
        e.lib
            .personal_on_replaced_pdfs(e.band)
            .expect("list")
            .iter()
            .all(|r| r.personal_content.arrangement_id != e.arr.to_string())
    );
    let req = PdfReplacement {
        old_asset: e.old.to_string(),
        new_asset: e.new.to_string(),
        arrangement_id: Some(e.arr.to_string()),
        mapping: vec![m(3, Some(2))],
    };
    let preview = e
        .lib
        .preview_pdf_replacement(e.band, &req)
        .expect("preview");
    assert_eq!(preview.personal_contents.len(), 3);
    e.lib
        .replace_pdf(e.band, &req, &preview.revision)
        .expect("replace");

    let mine = |e: &Env| -> Vec<String> {
        e.lib
            .personal_on_replaced_pdfs(e.band)
            .expect("list")
            .into_iter()
            .filter(|r| r.personal_content.arrangement_id == e.arr.to_string())
            .map(|r| {
                assert_eq!(r.old_asset.hash, e.old.as_str());
                assert_eq!(r.suggested_assets.len(), 1);
                assert_eq!(r.suggested_assets[0].hash, e.new.as_str());
                assert!(r.personal_content.views.iter().all(|v| v.after.is_none()));
                r.personal_content.id
            })
            .collect()
    };
    let mut listed = mine(&e);
    listed.sort();
    let mut expected = vec![e.a1.to_string(), e.a2.to_string(), e.b.to_string()];
    expected.sort();
    assert_eq!(listed, expected);

    // Member A moves one item; the others stay listed.
    let p = e
        .lib
        .preview_personal_pdf_move(e.band, &e.req(e.a1, vec![]))
        .expect("preview");
    e.lib
        .move_personal_pdf(e.band, &e.req(e.a1, vec![]), &p.revision)
        .expect("move");
    let listed = mine(&e);
    assert!(!listed.contains(&e.a1.to_string()));
    assert!(listed.contains(&e.b.to_string()) && listed.contains(&e.a2.to_string()));
}

#[test]
fn asset_lookup_and_band_isolation() {
    let e = env_with(Profile::TwoBands);
    let twin = e.twin.expect("twin band");
    let own = e
        .lib
        .asset(e.band, &e.old)
        .expect("lookup")
        .expect("present");
    assert_eq!(own.pdf_page_count, Some(3));
    assert_eq!(own.original_name, "Sheet v1.pdf");
    let unknown: AssetHash = "d".repeat(64).parse().expect("hash");
    assert_eq!(e.lib.asset(e.band, &unknown).expect("lookup"), None);
    assert_eq!(
        e.lib.asset(twin, &e.old).expect("lookup"),
        None,
        "other band"
    );
    assert_eq!(code(e.lib.asset(BandId::new_v7(), &e.old)), "unknown_band");
    // Band one's item through the twin band: not found; nothing changes.
    assert_eq!(
        code(e.lib.preview_personal_pdf_move(twin, &e.req(e.a1, vec![]))),
        "not_found"
    );
    assert!(
        e.lib
            .personal_on_replaced_pdfs(twin)
            .expect("list")
            .iter()
            .all(|r| {
                ![e.a1, e.a2, e.b]
                    .iter()
                    .any(|id| r.personal_content.id == id.to_string())
            })
    );
}

/// The arrangement shows an unrelated `chart-vemo-2.pdf` (one page) and the old sheet, which
/// is then replaced by the newer `synthetic-chart-v2.pdf`; a member's item stays on the old
/// sheet. Returns the env pieces and the three PDFs (old, vemo, new).
fn suggestion_env() -> (
    tempfile::TempDir,
    PathBuf,
    BandId,
    ArrangementId,
    [AssetHash; 3],
) {
    let tmp = tempfile::tempdir().expect("tmp");
    let data = tmp.path().join("data");
    let fixture = generate(&Spec {
        seed: 5,
        profile: Profile::Small,
    })
    .expect("fixture");
    let lib = Library::open(&data).expect("library");
    let repo = tmp.path().join("repo");
    fixture.bands[0].write_repo(&repo).expect("repo");
    lib.import_repository(&repo).expect("import");
    let gen_band = &fixture.bands[0].data.library;
    let band = gen_band.band.id;
    let song = lib
        .create_song(
            band,
            &SongInput {
                title: "Suggestion song".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    let arr: ArrangementId = song.value.arrangements[0].id.parse().expect("arr");
    let add = |title: &str, pages, file: &str| -> AssetHash {
        lib.add_pdf_bytes(band, &synthetic_pdf(title, pages), file)
            .expect("add")
            .value
            .asset
            .hash
            .parse()
            .expect("hash")
    };
    let old = add("Chart v1", 2, "synthetic-chart-v1.pdf");
    let vemo = add("Vemo", 1, "chart-vemo-2.pdf");
    for asset in [&old, &vemo] {
        let rev = lib.page_list(band, arr).expect("list").arrangement_revision;
        lib.add_pdf_pages(
            band,
            arr,
            &rev,
            &PdfPagesInput {
                asset: asset.to_string(),
                ..PdfPagesInput::default()
            },
            None,
        )
        .expect("pages");
    }
    let new = add("Chart v2", 2, "synthetic-chart-v2.pdf");
    let req = PdfReplacement {
        old_asset: old.to_string(),
        new_asset: new.to_string(),
        arrangement_id: Some(arr.to_string()),
        mapping: vec![],
    };
    let preview = lib.preview_pdf_replacement(band, &req).expect("preview");
    lib.replace_pdf(band, &req, &preview.revision)
        .expect("replace");
    lib.close().expect("close");
    let item = PersonalContent {
        id: PersonalContentId::new_v7(),
        band_id: band,
        member_id: gen_band.members[0].id,
        arrangement_id: arr,
        scope: PersonalScope::Song,
        body: PersonalBody::PdfView(view(&old, &[1])),
    };
    let store = Store::open(data.join(LIBRARY_FILE)).expect("store");
    store
        .write(move |w| w.upsert_personal_content(band, &item))
        .expect("item");
    store.close().expect("close store");
    (tmp, data, band, arr, [old, vemo, new])
}

fn suggested(lib: &Library, band: BandId, arr: ArrangementId, old: &AssetHash) -> Vec<String> {
    let rows: Vec<_> = lib
        .personal_on_replaced_pdfs(band)
        .expect("list")
        .into_iter()
        .filter(|r| r.personal_content.arrangement_id == arr.to_string())
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].old_asset.hash, old.as_str());
    rows[0]
        .suggested_assets
        .iter()
        .map(|a| a.original_name.clone())
        .collect()
}

#[test]
fn the_replacing_pdf_is_suggested_first() {
    let (_tmp, data, band, arr, [old, _vemo, _new]) = suggestion_env();
    let lib = Library::open(&data).expect("open");
    // By file name "chart-vemo-2.pdf" would come first; the replacement wins.
    assert_eq!(
        suggested(&lib, band, arr, &old),
        ["synthetic-chart-v2.pdf", "chart-vemo-2.pdf"]
    );

    // A PDF added after the replacement comes after the replacing PDF, before older adds.
    let latest: AssetHash = lib
        .add_pdf_bytes(band, &synthetic_pdf("Latest", 1), "aaa-latest.pdf")
        .expect("add")
        .value
        .asset
        .hash
        .parse()
        .expect("hash");
    let rev = lib.page_list(band, arr).expect("list").arrangement_revision;
    lib.add_pdf_pages(
        band,
        arr,
        &rev,
        &PdfPagesInput {
            asset: latest.to_string(),
            ..PdfPagesInput::default()
        },
        None,
    )
    .expect("pages");
    assert_eq!(
        suggested(&lib, band, arr, &old),
        [
            "synthetic-chart-v2.pdf",
            "aaa-latest.pdf",
            "chart-vemo-2.pdf"
        ]
    );
    lib.close().expect("close");
}

#[test]
fn suggestions_fall_back_to_add_order_then_file_name() {
    let (_tmp, data, band, arr, [old, _vemo, _new]) = suggestion_env();
    let without = |actions: &'static [&'static str]| {
        let store = Store::open(data.join(LIBRARY_FILE)).expect("store");
        store
            .write(move |w| {
                for entry in w.list_undo(band, false, usize::MAX)? {
                    if actions.contains(&entry.record.action.as_str()) {
                        w.remove_undo(band, entry.seq)?;
                    }
                }
                Ok(())
            })
            .expect("remove entries");
        store.close().expect("close store");
    };
    // No replacement history (e.g. pruned): the most recently added PDF first.
    without(&["replace_pdf"]);
    let lib = Library::open(&data).expect("open");
    assert_eq!(
        suggested(&lib, band, arr, &old),
        ["synthetic-chart-v2.pdf", "chart-vemo-2.pdf"]
    );
    lib.close().expect("close");
    // No history at all (imported or synced PDFs): by file name.
    without(&["add_pdf"]);
    let lib = Library::open(&data).expect("open");
    assert_eq!(
        suggested(&lib, band, arr, &old),
        ["chart-vemo-2.pdf", "synthetic-chart-v2.pdf"]
    );
    lib.close().expect("close");
}
