//! Canvas pages (M3.6a, backlog 3.4): creating an empty canvas page, editing it through the
//! existing draft / fit gate / journal, the canvas fit rules (frame, minimum element size,
//! text boxes measured with the production Arimo metrics), asset references checked against
//! the band's assets, consistency with the stage compliance check, and adding PNG/JPEG images
//! – synthetic images (`cs_app::image::synthetic`) and PDFs (`cs-fixture-gen`) only.

use std::fs;
use std::path::PathBuf;

use cs_app::assets;
use cs_app::edit::{EditAction, SongInput};
use cs_app::image::MAX_IMAGE_BYTES;
use cs_app::image::synthetic::{jpeg, png};
use cs_app::library::{FitReport, LIBRARY_FILE, Library, LibraryError};
use cs_app::pages::{Layout, fit_report};
use cs_app::sets::ShowInput;
use cs_domain::asset::{AssetHash, AssetMime};
use cs_domain::document::{Block, CanvasElement, ElementKind, Line, PageDocument, Span};
use cs_domain::fit::{MIN_ELEMENT_SIZE_PX, TextMetrics};
use cs_domain::id::{ArrangementId, BandId, PageId, SongId};
use cs_domain::metrics::ArimoMetrics;
use cs_domain::page::Page;
use cs_domain::personal::{PdfFit, PdfView, Rotation};
use cs_fixture_gen::pdf::synthetic_pdf;
use cs_fixture_gen::{Profile, Spec, generate};
use cs_store::Store;

struct Env {
    tmp: tempfile::TempDir,
    lib: Library,
    band: BandId,
    twin: Option<BandId>,
    song: SongId,
    arr: ArrangementId,
}

fn env_with(profile: Profile) -> Env {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec { seed: 11, profile }).expect("fixture");
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    for (i, b) in fixture.bands.iter().enumerate() {
        let repo = tmp.path().join(format!("repo{i}"));
        b.write_repo(&repo).expect("repo");
        lib.import_repository(&repo).expect("import");
    }
    let band = fixture.bands[0].data.library.band.id;
    let twin = fixture.bands.get(1).map(|b| b.data.library.band.id);
    let created = lib
        .create_song(
            band,
            &SongInput {
                title: "Synthetic canvas song".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    Env {
        song: created.value.id.parse().expect("song id"),
        arr: created.value.arrangements[0].id.parse().expect("arr id"),
        tmp,
        lib,
        band,
        twin,
    }
}

fn env() -> Env {
    env_with(Profile::Small)
}

fn data(e: &Env) -> PathBuf {
    e.tmp.path().join("data")
}

fn el(x: u32, y: u32, w: u32, h: u32, kind: ElementKind) -> CanvasElement {
    CanvasElement {
        x,
        y,
        w,
        h,
        z: 0,
        kind,
    }
}

fn text_line(text: &str) -> Line {
    Line {
        spans: if text.is_empty() {
            Vec::new()
        } else {
            vec![Span {
                text: text.into(),
                voice: None,
                bold: false,
            }]
        },
        chords: Vec::new(),
    }
}

fn text_box(lines: &[&str]) -> ElementKind {
    ElementKind::TextBox {
        lines: lines.iter().map(|t| text_line(t)).collect(),
    }
}

fn image(asset: &AssetHash) -> ElementKind {
    ElementKind::Image {
        asset: asset.clone(),
    }
}

fn pdf_view(asset: &AssetHash, pages: &[u32]) -> ElementKind {
    ElementKind::PdfView(PdfView {
        asset: asset.clone(),
        pdf_pages: pages.iter().map(|&p| p.try_into().expect("page")).collect(),
        rotation: Rotation::R0,
        fit: PdfFit::Page,
        zoom_percent: 100,
    })
}

fn canvas(elements: Vec<CanvasElement>) -> PageDocument {
    PageDocument::new(vec![Block::Canvas { elements }])
}

/// `(code, path, element, line, excess_px)` of one problem.
type Problem = (
    &'static str,
    String,
    Option<usize>,
    Option<usize>,
    Option<u32>,
);

/// Every problem of `r` as a [`Problem`].
fn problems(r: &FitReport) -> Vec<Problem> {
    r.problems
        .iter()
        .map(|p| (p.code, p.path.clone(), p.element, p.line, p.excess_px))
        .collect()
}

impl Env {
    fn add_image(&self, bytes: &[u8], name: &str) -> AssetHash {
        self.lib
            .add_image_bytes(self.band, bytes, name)
            .expect("add image")
            .value
            .asset
            .hash
            .parse()
            .expect("hash")
    }

    fn add_pdf(&self, title: &str, pages: u32) -> AssetHash {
        self.lib
            .add_pdf_bytes(
                self.band,
                &synthetic_pdf(title, pages),
                &format!("{title}.pdf"),
            )
            .expect("add pdf")
            .value
            .asset
            .hash
            .parse()
            .expect("hash")
    }

    /// A new canvas page at the end; its ID and library revision.
    fn canvas_page(&self) -> (PageId, String) {
        let created = self
            .lib
            .create_page_with_layout(self.band, self.arr, None, Layout::Canvas)
            .expect("create");
        let id: PageId = created.value.page_id.parse().expect("page id");
        let rev = created
            .value
            .list
            .pages
            .iter()
            .find(|p| p.id == id.to_string())
            .expect("listed")
            .revision
            .clone();
        (id, rev)
    }

    fn library(&self, page: PageId) -> Page {
        self.lib
            .page_detail(self.band, page)
            .expect("detail")
            .library
            .expect("library page")
    }

    /// Saves `doc` as the draft and tries to finish it; the refusal's report.
    fn refused(&self, page: PageId, rev: &str, doc: &PageDocument) -> FitReport {
        let saved = self
            .lib
            .save_draft(self.band, page, Some(rev), doc)
            .expect("save");
        assert!(saved.saved_at_ms.is_some(), "a draft is always kept");
        assert!(!saved.fit.fits);
        match self.lib.finish_page(self.band, page, Some(rev)) {
            Err(LibraryError::DoesNotFit { report, .. }) => {
                assert_eq!(*report, saved.fit, "autosave and gate agree");
                *report
            }
            other => panic!("expected does_not_fit, got {other:?}"),
        }
    }

    fn show_with_song(&self) -> cs_app::sets::ShowCheck {
        let set = self
            .lib
            .create_set(self.band, "Synthetic set")
            .expect("set")
            .value;
        let set = self
            .lib
            .add_set_entry(
                self.band,
                set.id.parse().expect("set"),
                &set.revision,
                self.song,
                &serde_json::from_str("{}").expect("input"),
                None,
            )
            .expect("entry")
            .value;
        let show = self
            .lib
            .create_show(
                self.band,
                &ShowInput {
                    name: "Synthetic show".into(),
                    date: None,
                    venue: None,
                    notes: None,
                },
            )
            .expect("show")
            .value;
        let show_id = show.id.parse().expect("show");
        self.lib
            .add_show_set(
                self.band,
                show_id,
                &show.revision,
                set.id.parse().expect("set"),
                None,
                None,
            )
            .expect("slot");
        self.lib.check_show(self.band, show_id).expect("check")
    }
}

#[test]
fn an_empty_canvas_page_enters_the_library_at_a_position() {
    let e = env();
    let lyrics = e.lib.create_page(e.band, e.arr, None).expect("lyrics page");
    let created = e
        .lib
        .create_page_with_layout(e.band, e.arr, Some(0), Layout::Canvas)
        .expect("canvas page");
    let undo = created.undo.expect("undo entry");
    assert_eq!(undo.action, EditAction::CreatePage);
    assert_eq!(undo.page_number, Some(1));
    let list = &created.value.list;
    assert_eq!(list.pages.len(), 2);
    assert_eq!(list.pages[0].id, created.value.page_id);
    assert_eq!(list.pages[0].layout, Layout::Canvas);
    assert!(list.pages[0].fits);
    assert_eq!(list.pages[0].preview, None);
    assert_eq!(list.pages[1].id, lyrics.value.page_id);
    assert_eq!(list.pages[1].layout, Layout::Flow);

    let id: PageId = created.value.page_id.parse().expect("id");
    let page = e.library(id);
    assert_eq!(page.layout, Layout::Canvas);
    assert_eq!((page.design.width, page.design.height), (1500, 1080));
    assert_eq!(page.document, canvas(Vec::new()));
    assert!(fit_report(&page).fits);
    assert!(cs_snapshot::page_problems(&page).is_empty());
    assert!(
        e.lib
            .pending_changes(e.band)
            .expect("pending")
            .iter()
            .any(|p| p.record_type == "page" && p.record_id == id.to_string())
    );
    // Past the end → invalid_argument; nothing written.
    assert_eq!(
        e.lib
            .create_page_with_layout(e.band, e.arr, Some(3), Layout::Canvas)
            .expect_err("refused")
            .code(),
        "invalid_argument"
    );
    // Undo removes it again.
    e.lib.undo(e.band, undo.id).expect("undo");
    let list = e.lib.page_list(e.band, e.arr).expect("list");
    assert_eq!(list.pages.len(), 1);
    assert_eq!(list.pages[0].layout, Layout::Flow);
}

#[test]
fn canvas_content_goes_through_draft_gate_journal_and_stage_check() {
    let e = env();
    let img = e.add_image(&png(640, 480, "photo"), "synthetic-photo.png");
    let pdf = e.add_pdf("Canvas sheet", 2);
    let (id, rev) = e.canvas_page();
    let mut doc = canvas(vec![
        el(0, 0, 900, 200, text_box(&["Intro: count in 4", ""])),
        el(900, 0, 600, 450, image(&img)),
        CanvasElement {
            z: -1,
            ..el(0, 200, 900, 880, pdf_view(&pdf, &[2]))
        },
    ]);
    // Non-canonical span split in the text box: stored canonical.
    if let Block::Canvas { elements } = &mut doc.blocks[0]
        && let ElementKind::TextBox { lines } = &mut elements[0].kind
    {
        lines[0].spans = vec![
            Span {
                text: "Intro: ".into(),
                voice: None,
                bold: false,
            },
            Span {
                text: String::new(),
                voice: None,
                bold: true,
            },
            Span {
                text: "count in 4".into(),
                voice: None,
                bold: false,
            },
        ];
    }
    let saved = e
        .lib
        .save_draft(e.band, id, Some(&rev), &doc)
        .expect("save");
    assert!(saved.fit.fits, "{:?}", saved.fit);
    assert!(!saved.stale);
    let detail = e.lib.page_detail(e.band, id).expect("detail");
    let draft = detail.draft.expect("draft");
    assert!(draft.page.document.is_canonical());
    assert_eq!(draft.page.document, doc.canonical());
    assert_eq!(draft.page.layout, Layout::Canvas);
    assert_eq!(
        e.lib.page_list(e.band, e.arr).expect("list").pages[0].draft_fits,
        Some(true)
    );

    let finished = e.lib.finish_page(e.band, id, Some(&rev)).expect("finish");
    let undo = finished.undo.expect("undo");
    assert_eq!(undo.action, EditAction::UpdatePage);
    assert!(finished.value.draft.is_none());
    assert_eq!(e.library(id).document, doc.canonical());
    assert_eq!(
        e.lib.page_list(e.band, e.arr).expect("list").pages[0]
            .preview
            .as_deref(),
        Some("Intro: count in 4")
    );

    // The stage accepts a show with it (snapshot build incl. asset references).
    let check = e.show_with_song();
    assert!(check.loadable, "{check:?}");
    assert!(check.unfit_pages.is_empty());

    // Duplicate keeps the layout; undo of the edit restores the empty canvas.
    let copy = e.lib.duplicate_page(e.band, id).expect("duplicate");
    let copy_id: PageId = copy.value.page_id.parse().expect("id");
    assert_eq!(e.library(copy_id).document, doc.canonical());
    assert_eq!(e.library(copy_id).layout, Layout::Canvas);
    e.lib.undo(e.band, undo.id).expect("undo edit");
    assert_eq!(e.library(id).document, canvas(Vec::new()));
}

#[test]
fn canvas_fit_problems_with_amounts() {
    let e = env();
    let (id, rev) = e.canvas_page();
    let m = MIN_ELEMENT_SIZE_PX;
    let wide = "Synthetic text that is far too wide for this box";
    let width = ArimoMetrics.text_width(wide, false, 42.0);
    let line_h = ArimoMetrics.line_height(42.0);
    assert!((line_h - 48.0).abs() < 0.001, "Arimo 42 px line height");
    let doc = canvas(vec![
        // 20 px past the right edge.
        el(1100, 0, 420, 100, text_box(&[])),
        // Narrower than the minimum (by 3 px) and lower (by 1 px).
        el(0, 300, m - 3, m - 1, text_box(&[])),
        // Text wider than its box.
        el(0, 400, 300, 60, text_box(&[wide])),
        // Two lines (96 px) in a 95 px box: 1 px too tall.
        el(0, 600, 600, 95, text_box(&["one", "two"])),
        // Fits exactly: two lines in 96 px.
        el(700, 600, 600, 96, text_box(&["one", "two"])),
        // Touching the bottom-right corner fits.
        el(1400, 980, 100, 100, text_box(&[])),
    ]);
    let report = e.refused(id, &rev, &doc);
    let p = problems(&report);
    assert_eq!(p.len(), 4, "{p:?}");
    assert_eq!(
        p[0],
        (
            "outside_frame",
            "page.document.blocks[0].elements[0]".into(),
            Some(0),
            None,
            Some(20)
        )
    );
    assert_eq!(
        p[1],
        (
            "element_too_small",
            "page.document.blocks[0].elements[1]".into(),
            Some(1),
            None,
            Some(3)
        )
    );
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let over = (width - 300.0).ceil() as u32;
    assert_eq!(
        p[2],
        (
            "line_too_wide",
            "page.document.blocks[0].elements[2].kind.lines[0]".into(),
            Some(2),
            Some(0),
            Some(over)
        )
    );
    assert_eq!(
        p[3],
        (
            "too_tall",
            "page.document.blocks[0].elements[3]".into(),
            Some(3),
            None,
            Some(1)
        )
    );
    // The library version is unchanged; the draft stays, marked as not fitting.
    assert_eq!(e.library(id).document, canvas(Vec::new()));
    let list = e.lib.page_list(e.band, e.arr).expect("list");
    assert!(list.pages[0].fits);
    assert_eq!(list.pages[0].draft_fits, Some(false));
    // The stage check reports the same problems for the same page.
    let draft = e
        .lib
        .page_detail(e.band, id)
        .expect("detail")
        .draft
        .expect("draft")
        .page;
    let stage: Vec<(&str, String)> = cs_snapshot::page_problems(&draft)
        .into_iter()
        .map(|p| (p.code, p.path))
        .collect();
    let gate: Vec<(&str, String)> = p.iter().map(|x| (x.0, x.1.clone())).collect();
    assert_eq!(stage, gate);
}

#[test]
fn asset_references_are_checked_against_the_band() {
    let e = env_with(Profile::TwoBands);
    let twin = e.twin.expect("twin band");
    let img = e.add_image(&png(10, 10, "own"), "own.png");
    let pdf = e.add_pdf("Two pages", 2);
    let foreign: AssetHash = e
        .lib
        .add_image_bytes(twin, &png(10, 10, "foreign"), "foreign.png")
        .expect("twin image")
        .value
        .asset
        .hash
        .parse()
        .expect("hash");
    let missing: AssetHash = "e".repeat(64).parse().expect("hash");
    let (id, rev) = e.canvas_page();
    let doc = canvas(vec![
        el(0, 0, 100, 100, image(&missing)),
        el(100, 0, 100, 100, image(&pdf)),
        el(200, 0, 100, 100, pdf_view(&img, &[1])),
        el(300, 0, 100, 100, pdf_view(&pdf, &[1, 3])),
        el(400, 0, 100, 100, image(&foreign)),
        el(500, 0, 100, 100, image(&img)),
        el(600, 0, 100, 100, pdf_view(&pdf, &[2])),
    ]);
    let report = e.refused(id, &rev, &doc);
    let p: Vec<(&str, String, Option<usize>)> = report
        .problems
        .iter()
        .map(|p| (p.code, p.path.clone(), p.element))
        .collect();
    let at = |k: usize, rest: &str| format!("page.document.blocks[0].elements[{k}].kind.{rest}");
    assert_eq!(
        p,
        [
            ("unknown_asset", at(0, "asset"), Some(0)),
            ("wrong_asset_type", at(1, "asset"), Some(1)),
            ("wrong_asset_type", at(2, "asset"), Some(2)),
            ("pdf_page_out_of_range", at(3, "pdf_pages[1]"), Some(3)),
            ("unknown_asset", at(4, "asset"), Some(4)),
        ]
    );
    assert!(report.problems.iter().all(|p| p.excess_px.is_none()));
    // page_detail reports the same for the draft.
    let detail = e.lib.page_detail(e.band, id).expect("detail");
    assert_eq!(detail.draft.expect("draft").fit, report);
    assert!(detail.library_fit.expect("library fit").fits);
    // Fixed: only the valid elements stay → finishes.
    let fixed = canvas(vec![
        el(500, 0, 100, 100, image(&img)),
        el(600, 0, 100, 100, pdf_view(&pdf, &[2])),
    ]);
    let saved = e
        .lib
        .save_draft(e.band, id, Some(&rev), &fixed)
        .expect("save");
    assert!(saved.fit.fits, "{:?}", saved.fit);
    e.lib.finish_page(e.band, id, Some(&rev)).expect("finish");
    assert_eq!(e.library(id).document, fixed);
}

#[test]
fn no_conversion_between_lyrics_and_canvas() {
    let e = env();
    let (canvas_id, canvas_rev) = e.canvas_page();
    let lyrics_doc = PageDocument::new(vec![Block::Lyrics {
        lines: vec![text_line("A lyrics line")],
    }]);
    let report = e.refused(canvas_id, &canvas_rev, &lyrics_doc);
    assert_eq!(report.problems[0].code, "invalid");
    assert_eq!(report.problems[0].path, "page.document.blocks[0]");
    assert_eq!(e.library(canvas_id).layout, Layout::Canvas);

    let lyrics = e.lib.create_page(e.band, e.arr, None).expect("lyrics");
    let lyrics_id: PageId = lyrics.value.page_id.parse().expect("id");
    let lyrics_rev = lyrics
        .value
        .list
        .pages
        .iter()
        .find(|p| p.id == lyrics.value.page_id)
        .expect("listed")
        .revision
        .clone();
    let report = e.refused(
        lyrics_id,
        &lyrics_rev,
        &canvas(vec![el(0, 0, 100, 100, text_box(&["box"]))]),
    );
    assert_eq!(report.problems[0].code, "invalid");
    assert_eq!(e.library(lyrics_id).layout, Layout::Flow);
}

#[test]
fn an_unfit_canvas_page_from_elsewhere_blocks_the_show_like_the_gate() {
    let e = env();
    let (id, _) = e.canvas_page();
    // An older app version or another device wrote a tiny element (a fit rule, so the record
    // is structurally valid and the store accepts it).
    let mut page = e.library(id);
    page.document = canvas(vec![el(10, 10, 5, 5, text_box(&[]))]);
    let Env {
        tmp,
        lib,
        band,
        song,
        arr,
        twin,
    } = e;
    lib.close().expect("close");
    let data = tmp.path().join("data");
    let store = Store::open(data.join(LIBRARY_FILE)).expect("store");
    let written = page.clone();
    store
        .write(move |w| w.upsert_page(band, &written))
        .expect("write page");
    store.close().expect("close store");
    let e = Env {
        lib: Library::open(&data).expect("reopen"),
        tmp,
        band,
        song,
        arr,
        twin,
    };
    let list = e.lib.page_list(e.band, e.arr).expect("list");
    assert!(!list.pages[0].fits);
    let detail = e.lib.page_detail(e.band, id).expect("detail");
    let gate = detail.library_fit.expect("fit");
    assert_eq!(gate.problems.len(), 1);
    assert_eq!(gate.problems[0].code, "element_too_small");
    assert_eq!(gate.problems[0].excess_px, Some(3));
    let check = e.show_with_song();
    assert!(!check.loadable);
    assert_eq!(check.unfit_pages.len(), 1);
    assert_eq!(check.unfit_pages[0].page_id, id.to_string());
    assert_eq!(check.unfit_pages[0].problems[0].code, "element_too_small");
}

#[test]
fn adding_images() {
    let e = env();
    let dir = assets::band_dir(&data(&e), e.band);
    let added = e
        .lib
        .add_image_bytes(e.band, &png(640, 480, "a"), "C:\\pics\\synthetic-photo.png")
        .expect("add png");
    let a = &added.value.asset;
    assert_eq!(a.mime, AssetMime::Png);
    assert_eq!(a.original_name, "synthetic-photo.png");
    assert_eq!((a.pixel_width, a.pixel_height), (Some(640), Some(480)));
    assert_eq!(a.pdf_page_count, None);
    assert!(!added.value.already_present && !added.value.file_repaired);
    let undo = added.undo.expect("undo");
    assert_eq!(undo.action, EditAction::AddImage);
    assert_eq!(undo.asset_name.as_deref(), Some("synthetic-photo.png"));
    let hash: AssetHash = a.hash.parse().expect("hash");
    assert!(assets::path_for(&dir, &hash).is_file());
    assert!(
        e.lib
            .pending_changes(e.band)
            .expect("pending")
            .iter()
            .any(|p| p.record_type == "asset" && p.record_id == a.hash && p.change == "upsert")
    );
    // JSON shape for the UI.
    let json = serde_json::to_value(&added.value).expect("json");
    assert_eq!(json["asset"]["mime"], "image/png");
    assert_eq!(json["asset"]["pixelWidth"], 640);
    assert_eq!(json["asset"]["pixelHeight"], 480);
    assert_eq!(json["alreadyPresent"], false);

    // Same bytes again: nothing added.
    let again = e
        .lib
        .add_image_bytes(e.band, &png(640, 480, "a"), "other.png")
        .expect("again");
    assert!(again.value.already_present);
    assert!(again.undo.is_none());
    assert_eq!(again.value.asset.original_name, "synthetic-photo.png");

    // A JPEG whose frame header lies behind 200 KB of metadata, added from a file.
    let path = e.tmp.path().join("synthetic-poster.jpg");
    fs::write(&path, jpeg(800, 600, 200_000)).expect("write jpeg");
    let jpg = e
        .lib
        .add_image_file(e.band, &path)
        .expect("add jpeg")
        .value
        .asset;
    assert_eq!(jpg.mime, AssetMime::Jpeg);
    assert_eq!(jpg.original_name, "synthetic-poster.jpg");
    assert_eq!((jpg.pixel_width, jpg.pixel_height), (Some(800), Some(600)));
    let jpg_hash: AssetHash = jpg.hash.parse().expect("hash");
    // The size is read from the stored files for the asset list and the lookup.
    let listed = e.lib.asset_list(e.band).expect("list");
    let row = listed
        .iter()
        .find(|u| u.asset.hash == jpg.hash)
        .expect("listed");
    assert_eq!(
        (row.asset.pixel_width, row.asset.pixel_height),
        (Some(800), Some(600))
    );
    let row = listed
        .iter()
        .find(|u| u.asset.hash == a.hash)
        .expect("listed");
    assert_eq!(
        (row.asset.pixel_width, row.asset.pixel_height),
        (Some(640), Some(480))
    );
    let one = e
        .lib
        .asset(e.band, &jpg_hash)
        .expect("lookup")
        .expect("present");
    assert_eq!((one.pixel_width, one.pixel_height), (Some(800), Some(600)));
    // PDFs have no pixel size.
    let pdf = e.add_pdf("No pixels", 1);
    let pdf_row = e.lib.asset(e.band, &pdf).expect("lookup").expect("present");
    assert_eq!((pdf_row.pixel_width, pdf_row.pixel_height), (None, None));
    // A missing file: no size, listed as missing.
    fs::remove_file(assets::path_for(&dir, &jpg_hash)).expect("remove");
    let one = e
        .lib
        .asset(e.band, &jpg_hash)
        .expect("lookup")
        .expect("present");
    assert_eq!((one.pixel_width, one.pixel_height), (None, None));
    // Adding it again writes the file again (the record stays).
    let again = e.lib.add_image_file(e.band, &path).expect("again").value;
    assert!(again.already_present);
    assert!(assets::path_for(&dir, &jpg_hash).is_file());
    let one = e
        .lib
        .asset(e.band, &jpg_hash)
        .expect("lookup")
        .expect("present");
    assert_eq!((one.pixel_width, one.pixel_height), (Some(800), Some(600)));
}

#[test]
fn refused_images_leave_nothing_behind() {
    let e = env();
    let dir = assets::band_dir(&data(&e), e.band);
    let before = e.lib.asset_list(e.band).expect("list").len();
    let files = |d: &PathBuf| fs::read_dir(d).map(|r| r.count()).unwrap_or(0);
    let files_before = files(&dir);
    let code = |bytes: &[u8], name: &str| {
        e.lib
            .add_image_bytes(e.band, bytes, name)
            .expect_err("refused")
            .code()
    };
    assert_eq!(
        code(&synthetic_pdf("Not an image", 1), "x.png"),
        "not_an_image"
    );
    assert_eq!(
        code(b"GIF89a\x01\x00\x01\x00\x00", "x.gif"),
        "image_unsupported"
    );
    assert_eq!(code(b"", "x.png"), "image_empty");
    let png_bytes = png(10, 10, "cut");
    assert_eq!(
        code(&png_bytes[..png_bytes.len() - 4], "x.png"),
        "image_malformed"
    );
    assert_eq!(
        code(&png(20_000, 10, "huge"), "x.png"),
        "image_dimensions_too_large"
    );
    assert_eq!(code(&png(10, 10, "ok"), " / "), "invalid_argument");
    assert_eq!(
        e.lib
            .add_image_bytes(BandId::new_v7(), &png(10, 10, "ok"), "x.png")
            .expect_err("unknown band")
            .code(),
        "unknown_band"
    );
    // Larger than 20 MiB: refused from the file size.
    let big = e.tmp.path().join("big.png");
    let f = fs::File::create(&big).expect("create");
    f.set_len(MAX_IMAGE_BYTES + 1).expect("size");
    drop(f);
    assert_eq!(
        e.lib
            .add_image_file(e.band, &big)
            .expect_err("too large")
            .code(),
        "image_too_large"
    );
    assert_eq!(
        e.lib
            .add_image_file(e.band, &e.tmp.path().join("missing.png"))
            .expect_err("missing")
            .code(),
        "not_found"
    );
    assert_eq!(e.lib.asset_list(e.band).expect("list").len(), before);
    assert_eq!(files(&dir), files_before);
}

#[test]
fn undo_of_an_added_image_waits_until_nothing_uses_it() {
    let e = env();
    let added = e
        .lib
        .add_image_bytes(e.band, &png(32, 32, "logo"), "synthetic-logo.png")
        .expect("add");
    let undo = added.undo.expect("undo");
    let hash: AssetHash = added.value.asset.hash.parse().expect("hash");
    let (id, rev) = e.canvas_page();
    e.lib
        .save_draft(
            e.band,
            id,
            Some(&rev),
            &canvas(vec![el(0, 0, 64, 64, image(&hash))]),
        )
        .expect("save");
    // A draft uses it.
    let err = e.lib.undo(e.band, undo.id).expect_err("refused");
    assert_eq!(err.code(), "undo_not_possible");
    assert!(err.to_string().contains("image"), "{err}");
    e.lib.discard_draft(e.band, id).expect("discard");
    e.lib.undo(e.band, undo.id).expect("undo");
    assert!(e.lib.asset(e.band, &hash).expect("lookup").is_none());
    // The file stays (asset files are never deleted).
    assert!(assets::path_for(&assets::band_dir(&data(&e), e.band), &hash).is_file());
}
