//! PDFs in the library (M3.5a): adding a PDF (checks, dedupe, file + record, journal), pages
//! showing PDF pages (compliant with the stage check), replacing a PDF with a preview, the
//! asset overview, undo and band isolation – against temp dirs with **synthetic** PDFs
//! (`cs-fixture-gen`'s generator and hand-made variants). No real sheets.

use std::path::PathBuf;

use cs_app::assets;
use cs_app::edit::{EditAction, SongInput};
use cs_app::library::{Library, LibraryError};
use cs_app::pages::fit_report;
use cs_app::pdfs::{PdfFit, PdfPageMap, PdfPagesInput, PdfReplacement, ReplacementPreview};
use cs_app::sets::ShowInput;
use cs_domain::asset::AssetHash;
use cs_domain::document::{Block, ElementKind};
use cs_domain::id::{ArrangementId, BandId, PageId, SongId};
use cs_domain::page::{Layout, Page};
use cs_domain::personal::Rotation;
use cs_fixture_gen::pdf::synthetic_pdf;
use cs_fixture_gen::{Profile, Spec, generate};

struct Env {
    tmp: tempfile::TempDir,
    lib: Library,
    band: BandId,
    song: SongId,
    arr: ArrangementId,
}

fn env_with(profile: Profile) -> Env {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec { seed: 7, profile }).expect("fixture");
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    for (i, b) in fixture.bands.iter().enumerate() {
        let repo = tmp.path().join(format!("repo{i}"));
        b.write_repo(&repo).expect("repo");
        lib.import_repository(&repo).expect("import");
        clear_outbox(&lib, b.data.library.band.id);
    }
    let band = fixture.bands[0].data.library.band.id;
    let created = lib
        .create_song(
            band,
            &SongInput {
                title: "Synthetic PDF song".into(),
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
    }
}

fn env() -> Env {
    env_with(Profile::Small)
}

impl Env {
    fn asset_dir(&self) -> PathBuf {
        assets::band_dir(&self.tmp.path().join("data"), self.band)
    }

    fn add(&self, title: &str, pages: u32) -> AssetHash {
        let added = self
            .lib
            .add_pdf_bytes(
                self.band,
                &synthetic_pdf(title, pages),
                &format!("{title}.pdf"),
            )
            .expect("add pdf");
        added.value.asset.hash.parse().expect("hash")
    }

    fn arr_revision(&self) -> String {
        self.lib
            .page_list(self.band, self.arr)
            .expect("list")
            .arrangement_revision
    }

    fn add_pages(&self, asset: &AssetHash, first: Option<u32>, last: Option<u32>) -> Vec<PageId> {
        self.lib
            .add_pdf_pages(
                self.band,
                self.arr,
                &self.arr_revision(),
                &PdfPagesInput {
                    asset: asset.to_string(),
                    first_page: first,
                    last_page: last,
                    fit: None,
                },
                None,
            )
            .expect("add pages")
            .value
            .page_ids
            .iter()
            .map(|p| p.parse().expect("page id"))
            .collect()
    }

    fn page(&self, id: PageId) -> Page {
        self.lib
            .page_detail(self.band, id)
            .expect("detail")
            .library
            .expect("library page")
    }

    fn asset_count(&self) -> usize {
        self.lib.summary(self.band).expect("summary").assets
    }

    fn pending_assets(&self) -> Vec<(String, &'static str)> {
        self.lib
            .pending_changes(self.band)
            .expect("pending")
            .into_iter()
            .filter(|p| p.record_type == "asset")
            .map(|p| (p.record_id, p.change))
            .collect()
    }

    fn undo_of(&self, action: EditAction) -> i64 {
        self.lib
            .undo_history(self.band, usize::MAX)
            .expect("history")
            .into_iter()
            .find(|u| u.action == action)
            .expect("undo entry")
            .id
    }

    fn replace(&self, req: &PdfReplacement) -> ReplacementPreview {
        self.lib
            .preview_pdf_replacement(self.band, req)
            .expect("preview")
    }
}

/// The single PDF view of a page: (asset, pages, fit).
fn view(page: &Page) -> (AssetHash, Vec<u32>, PdfFit) {
    let [Block::Canvas { elements }] = page.document.blocks.as_slice() else {
        panic!("not a canvas page");
    };
    let [el] = elements.as_slice() else {
        panic!("not one element");
    };
    let ElementKind::PdfView(v) = &el.kind else {
        panic!("not a PDF view");
    };
    (
        v.asset.clone(),
        v.pdf_pages.iter().map(|p| p.get()).collect(),
        v.fit,
    )
}

fn code<T: std::fmt::Debug>(r: Result<T, LibraryError>) -> &'static str {
    r.expect_err("refused").code()
}

// ---------------------------------------------------------------------------------------------
// Adding a PDF
// ---------------------------------------------------------------------------------------------

#[test]
fn adding_a_pdf_stores_file_and_record_with_journal() {
    let e = env();
    let before = e.asset_count();
    let bytes = synthetic_pdf("Synthetic chart", 3);
    let added = e
        .lib
        .add_pdf_bytes(e.band, &bytes, "C:\\sheets\\Synthetic chart.pdf")
        .expect("add");
    let a = &added.value.asset;
    assert_eq!(a.pdf_page_count, Some(3));
    assert_eq!(a.size_bytes, bytes.len() as u64);
    assert_eq!(
        a.original_name, "Synthetic chart.pdf",
        "path cut to its name"
    );
    assert_eq!(a.hash, cs_repo_format::sha256_hex(&bytes));
    assert!(!added.value.already_present && !added.value.file_repaired);
    let undo = added.undo.expect("undo entry");
    assert_eq!(undo.action, EditAction::AddPdf);
    assert_eq!(undo.asset_name.as_deref(), Some("Synthetic chart.pdf"));
    assert_eq!(undo.asset_hash.as_deref(), Some(a.hash.as_str()));
    assert_eq!(e.asset_count(), before + 1);
    assert_eq!(e.pending_assets(), [(a.hash.clone(), "upsert")]);
    let hash: AssetHash = a.hash.parse().expect("hash");
    assert!(assets::is_intact(&e.asset_dir(), &hash, bytes.len() as u64).expect("check"));
    let json = serde_json::to_value(&added.value).expect("json");
    assert_eq!(json["asset"]["mime"], "application/pdf");
    assert_eq!(json["asset"]["pdfPageCount"], 3);
    assert_eq!(json["alreadyPresent"], false);

    // The same bytes again (another name): deduplicated, nothing written.
    let again = e
        .lib
        .add_pdf_bytes(e.band, &bytes, "copy.pdf")
        .expect("again");
    assert!(again.value.already_present);
    assert!(again.undo.is_none());
    assert_eq!(again.value.asset.original_name, "Synthetic chart.pdf");
    assert_eq!(e.asset_count(), before + 1);
}

#[test]
fn adding_from_a_path_uses_the_file_name() {
    let e = env();
    let path = e.tmp.path().join("Synthetic Sheet v2.pdf");
    std::fs::write(&path, synthetic_pdf("v2", 2)).expect("write");
    let added = e.lib.add_pdf_file(e.band, &path).expect("add");
    assert_eq!(added.value.asset.original_name, "Synthetic Sheet v2.pdf");
    assert_eq!(added.value.asset.pdf_page_count, Some(2));
    assert_eq!(
        code(
            e.lib
                .add_pdf_file(e.band, &e.tmp.path().join("missing.pdf"))
        ),
        "not_found"
    );
}

#[test]
fn refused_files_leave_nothing_behind() {
    let e = env();
    let before = e.asset_count();
    let pending = e.lib.pending_changes(e.band).expect("pending").len();
    let files = |e: &Env| {
        std::fs::read_dir(e.asset_dir())
            .map(|d| d.count())
            .unwrap_or(0)
    };
    let files_before = files(&e);
    let mut encrypted = synthetic_pdf("enc", 1);
    let at = encrypted
        .windows(5)
        .rposition(|w| w == b"/Root")
        .expect("trailer");
    encrypted.splice(at..at, b"/Encrypt 99 0 R ".iter().copied());
    let full = synthetic_pdf("cut", 4);
    let cases: [(&[u8], &str); 5] = [
        (&[], "pdf_empty"),
        (b"\x89PNG\r\n\x1a\n synthetic", "not_a_pdf"),
        (b"Just some text, not a PDF\n", "not_a_pdf"),
        (&encrypted, "pdf_encrypted"),
        (&full[..full.len() - 40], "pdf_malformed"),
    ];
    for (bytes, expected) in cases {
        let err = e
            .lib
            .add_pdf_bytes(e.band, bytes, "x.pdf")
            .expect_err("refused");
        assert_eq!(err.code(), expected, "{err}");
        assert!(matches!(err, LibraryError::PdfRejected(_)));
    }
    assert_eq!(
        code(e.lib.add_pdf_bytes(e.band, &synthetic_pdf("n", 1), " / ")),
        "invalid_argument"
    );
    // Larger than 50 MiB: refused from the file size, before reading (sparse file).
    let big = e.tmp.path().join("big.pdf");
    let f = std::fs::File::create(&big).expect("create");
    f.set_len(cs_app::pdf::MAX_PDF_BYTES + 1).expect("len");
    drop(f);
    assert_eq!(code(e.lib.add_pdf_file(e.band, &big)), "pdf_too_large");

    assert_eq!(e.asset_count(), before);
    assert_eq!(
        e.lib.pending_changes(e.band).expect("pending").len(),
        pending
    );
    assert_eq!(files(&e), files_before);
}

#[test]
fn unknown_band_writes_no_file() {
    let e = env();
    let other = BandId::new_v7();
    assert_eq!(
        code(e.lib.add_pdf_bytes(other, &synthetic_pdf("x", 1), "x.pdf")),
        "unknown_band"
    );
    assert!(!assets::band_dir(&e.tmp.path().join("data"), other).exists());
}

#[test]
fn a_damaged_file_is_repaired_by_adding_again() {
    let e = env();
    let bytes = synthetic_pdf("repair", 2);
    let hash = e.add("repair", 2);
    let path = assets::path_for(&e.asset_dir(), &hash);
    std::fs::write(&path, b"damaged").expect("damage");
    let row = |e: &Env| {
        e.lib
            .asset_list(e.band)
            .expect("list")
            .into_iter()
            .find(|u| u.asset.hash == hash.as_str())
            .expect("row")
    };
    assert_eq!(row(&e).file, "wrong_size");
    std::fs::remove_file(&path).expect("remove");
    assert_eq!(row(&e).file, "missing");
    let again = e
        .lib
        .add_pdf_bytes(e.band, &bytes, "repair.pdf")
        .expect("again");
    assert!(again.value.already_present);
    assert!(
        !again.value.file_repaired,
        "the file was missing, not damaged"
    );
    assert_eq!(row(&e).file, "present");
    std::fs::write(&path, vec![0_u8; bytes.len()]).expect("same size, wrong bytes");
    let again = e
        .lib
        .add_pdf_bytes(e.band, &bytes, "repair.pdf")
        .expect("again");
    assert!(again.value.file_repaired);
    assert!(assets::is_intact(&e.asset_dir(), &hash, bytes.len() as u64).expect("check"));
}

// ---------------------------------------------------------------------------------------------
// PDF pages
// ---------------------------------------------------------------------------------------------

#[test]
fn pdf_pages_are_canvas_pages_that_pass_the_stage_check() {
    let e = env();
    let hash = e.add("Sheet", 3);
    let existing = e
        .lib
        .create_page(e.band, e.arr, None)
        .expect("page")
        .value
        .page_id;
    let added = e
        .lib
        .add_pdf_pages(
            e.band,
            e.arr,
            &e.arr_revision(),
            &PdfPagesInput {
                asset: hash.to_string(),
                ..PdfPagesInput::default()
            },
            Some(0),
        )
        .expect("add pages");
    let ids: Vec<PageId> = added
        .value
        .page_ids
        .iter()
        .map(|p| p.parse().expect("id"))
        .collect();
    assert_eq!(ids.len(), 3);
    let list: Vec<String> = added
        .value
        .list
        .pages
        .iter()
        .map(|p| p.id.clone())
        .collect();
    assert_eq!(
        list[..3],
        added.value.page_ids[..],
        "inserted at position 0"
    );
    assert_eq!(list[3], existing);
    assert!(added.value.list.pages.iter().all(|p| p.fits));
    let undo = added.undo.expect("undo");
    assert_eq!(undo.action, EditAction::AddPdfPages);
    assert_eq!(undo.page_number, Some(1));
    assert_eq!(undo.asset_name.as_deref(), Some("Sheet.pdf"));
    for (k, id) in ids.iter().enumerate() {
        let page = e.page(*id);
        assert_eq!(page.layout, Layout::Canvas);
        assert_eq!((page.design.width, page.design.height), (1500, 1080));
        let [Block::Canvas { elements }] = page.document.blocks.as_slice() else {
            panic!("canvas");
        };
        let el = &elements[0];
        assert_eq!((el.x, el.y, el.w, el.h), (0, 0, 1500, 1080));
        let ElementKind::PdfView(v) = &el.kind else {
            panic!("pdf view");
        };
        assert_eq!(v.rotation, Rotation::R0);
        assert_eq!(v.zoom_percent, 100);
        assert_eq!(
            view(&page),
            (hash.clone(), vec![k as u32 + 1], PdfFit::Page)
        );
        assert!(fit_report(&page).fits);
        assert!(cs_snapshot::page_problems(&page).is_empty());
    }
    // Outbox: arrangement + the three pages.
    let pending = e.lib.pending_changes(e.band).expect("pending");
    for id in &ids {
        assert!(
            pending
                .iter()
                .any(|p| p.record_type == "page" && p.record_id == id.to_string())
        );
    }

    // A show with the song loads on the stage (snapshot build incl. PDF page range check).
    let set = e
        .lib
        .create_set(e.band, "Synthetic set")
        .expect("set")
        .value;
    let set = e
        .lib
        .add_set_entry(
            e.band,
            set.id.parse().expect("set"),
            &set.revision,
            e.song,
            &serde_json::from_str("{}").expect("input"),
            None,
        )
        .expect("entry")
        .value;
    let show = e
        .lib
        .create_show(
            e.band,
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
    e.lib
        .add_show_set(
            e.band,
            show_id,
            &show.revision,
            set.id.parse().expect("set"),
            None,
            None,
        )
        .expect("slot");
    let check = e.lib.check_show(e.band, show_id).expect("check");
    assert!(check.loadable, "{check:?}");
    assert!(check.unfit_pages.is_empty());

    // Undo removes the pages again.
    e.lib.undo(e.band, undo.id).expect("undo");
    let after: Vec<String> = e
        .lib
        .page_list(e.band, e.arr)
        .expect("list")
        .pages
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(after, [existing]);
}

#[test]
fn page_ranges_fit_and_validation() {
    let e = env();
    let hash = e.add("Range", 5);
    let ids = e.add_pages(&hash, Some(2), Some(4));
    let pages: Vec<Vec<u32>> = ids.iter().map(|id| view(&e.page(*id)).1).collect();
    assert_eq!(pages, [[2], [3], [4]]);

    let width = e
        .lib
        .add_pdf_pages(
            e.band,
            e.arr,
            &e.arr_revision(),
            &serde_json::from_str(&format!(
                r#"{{"asset":"{hash}","firstPage":5,"fit":"width"}}"#
            ))
            .expect("json input"),
            None,
        )
        .expect("width");
    let id: PageId = width.value.page_ids[0].parse().expect("id");
    assert_eq!(view(&e.page(id)), (hash.clone(), vec![5], PdfFit::Width));
    assert!(
        serde_json::from_str::<PdfPagesInput>(r#"{"asset":"x","rotation":90}"#).is_err(),
        "unknown fields are refused"
    );

    let rev = e.arr_revision();
    let input = |first, last| PdfPagesInput {
        asset: hash.to_string(),
        first_page: first,
        last_page: last,
        fit: None,
    };
    for (first, last, fields) in [
        (Some(0), None, vec!["firstPage"]),
        (None, Some(6), vec!["lastPage"]),
        (Some(4), Some(2), vec!["lastPage"]),
        (Some(6), Some(9), vec!["firstPage", "lastPage"]),
    ] {
        let err = e
            .lib
            .add_pdf_pages(e.band, e.arr, &rev, &input(first, last), None)
            .expect_err("invalid");
        let LibraryError::Invalid(errs) = err else {
            panic!("{err}");
        };
        let got: Vec<&str> = errs.iter().map(|f| f.field.as_str()).collect();
        assert_eq!(got, fields);
        assert!(errs.iter().all(|f| f.code == "out_of_range"));
    }
    assert_eq!(
        code(
            e.lib
                .add_pdf_pages(e.band, e.arr, "stale", &input(None, None), None)
        ),
        "stale_record"
    );
    assert_eq!(
        code(
            e.lib
                .add_pdf_pages(e.band, e.arr, &rev, &input(None, None), Some(99))
        ),
        "invalid_argument"
    );
    let unknown = PdfPagesInput {
        asset: "f".repeat(64),
        ..PdfPagesInput::default()
    };
    assert_eq!(
        code(e.lib.add_pdf_pages(e.band, e.arr, &rev, &unknown, None)),
        "not_found"
    );
    let bad = PdfPagesInput {
        asset: "nope".into(),
        ..PdfPagesInput::default()
    };
    assert_eq!(
        code(e.lib.add_pdf_pages(e.band, e.arr, &rev, &bad, None)),
        "invalid_argument"
    );
}

// ---------------------------------------------------------------------------------------------
// Undo of adding a PDF, unreferenced assets
// ---------------------------------------------------------------------------------------------

#[test]
fn undoing_an_add_keeps_the_file_and_is_refused_while_used() {
    let e = env();
    let hash = e.add("Undo", 2);
    let add_entry = e.undo_of(EditAction::AddPdf);
    e.add_pages(&hash, None, None);
    let pages_entry = e.undo_of(EditAction::AddPdfPages);
    assert_eq!(code(e.lib.undo(e.band, add_entry)), "undo_not_possible");

    let row = |e: &Env| {
        e.lib
            .asset_list(e.band)
            .expect("list")
            .into_iter()
            .find(|u| u.asset.hash == hash.as_str())
    };
    let used = row(&e).expect("row");
    assert_eq!(
        (used.pages, used.referenced, used.file),
        (2, true, "present")
    );
    assert_eq!(used.history_entries, 2, "add_pdf and add_pdf_pages name it");
    assert!(
        !e.lib
            .unreferenced_assets(e.band)
            .expect("unreferenced")
            .assets
            .iter()
            .any(|u| u.asset.hash == hash.as_str())
    );

    e.lib.undo(e.band, pages_entry).expect("undo pages");
    let unused = e.lib.unreferenced_assets(e.band).expect("unreferenced");
    let listed = unused
        .assets
        .iter()
        .find(|u| u.asset.hash == hash.as_str())
        .expect("listed as unreferenced");
    assert_eq!(listed.history_entries, 1);

    e.lib.undo(e.band, add_entry).expect("undo add");
    assert!(row(&e).is_none(), "record removed");
    assert!(
        e.pending_assets().contains(&(hash.to_string(), "delete")),
        "outbox: asset delete"
    );
    let unused = e.lib.unreferenced_assets(e.band).expect("unreferenced");
    assert_eq!(
        unused.orphan_files,
        [hash.to_string()],
        "file kept, reported"
    );
    assert!(assets::path_for(&e.asset_dir(), &hash).exists());

    // Adding the PDF again reuses the file.
    let again = e.add("Undo", 2);
    assert_eq!(again, hash);
    assert!(
        e.lib
            .unreferenced_assets(e.band)
            .expect("u")
            .orphan_files
            .is_empty()
    );
}

#[test]
fn trash_entries_keep_an_asset_needed() {
    let e = env();
    let hash = e.add("Trash", 1);
    let add_entry = e.undo_of(EditAction::AddPdf);
    let id = e.add_pages(&hash, None, None)[0];
    let rev = e
        .lib
        .page_detail(e.band, id)
        .expect("detail")
        .revision
        .expect("rev");
    e.lib.delete_page(e.band, id, &rev).expect("delete");
    // The page is in the trash: undoing the add would break its restore.
    let err = e.lib.undo(e.band, add_entry).expect_err("refused");
    assert_eq!(err.code(), "undo_not_possible");
    assert!(err.to_string().contains("undo or trash"), "{err}");
}

// ---------------------------------------------------------------------------------------------
// Replacing a PDF
// ---------------------------------------------------------------------------------------------

/// Four pages on PDF `old` (3 pages): [1], [2], [3], and one changed to [2, 3].
fn replacement_setup(e: &Env) -> (AssetHash, AssetHash, Vec<PageId>) {
    let old = e.add("Sheet v1", 3);
    let new = e.add("Sheet v2", 2);
    let mut ids = e.add_pages(&old, None, None);
    let extra = e.add_pages(&old, Some(2), Some(2))[0];
    let detail = e.lib.page_detail(e.band, extra).expect("detail");
    let rev = detail.revision.expect("rev");
    let mut doc = detail.library.expect("page").document;
    if let Block::Canvas { elements } = &mut doc.blocks[0]
        && let ElementKind::PdfView(v) = &mut elements[0].kind
    {
        v.pdf_pages = vec![2.try_into().expect("2"), 3.try_into().expect("3")];
    }
    e.lib
        .save_draft(e.band, extra, Some(&rev), &doc)
        .expect("draft");
    e.lib
        .finish_page(e.band, extra, Some(&rev))
        .expect("finish");
    ids.push(extra);
    (old, new, ids)
}

/// Page ID, page number, PDF pages before and after of a preview row.
type Row = (String, u32, Vec<u32>, Option<Vec<u32>>);

fn request(old: &AssetHash, new: &AssetHash, mapping: Vec<PdfPageMap>) -> PdfReplacement {
    PdfReplacement {
        old_asset: old.to_string(),
        new_asset: new.to_string(),
        arrangement_id: None,
        mapping,
    }
}

#[test]
fn replacement_with_default_mapping_keeps_pages_without_counterpart() {
    let e = env();
    let (old, new, ids) = replacement_setup(&e);
    let req = request(&old, &new, Vec::new());
    let preview = e.replace(&req);
    assert_eq!(preview.old_asset.pdf_page_count, Some(3));
    assert_eq!(preview.new_asset.pdf_page_count, Some(2));
    let rows: Vec<Row> = preview
        .pages
        .iter()
        .map(|p| {
            (
                p.page_id.clone(),
                p.page_number,
                p.views[0].before.clone(),
                p.views[0].after.clone(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (ids[0].to_string(), 1, vec![1], Some(vec![1])),
            (ids[1].to_string(), 2, vec![2], Some(vec![2])),
            (ids[2].to_string(), 3, vec![3], None),
            (ids[3].to_string(), 4, vec![2, 3], None),
        ]
    );
    assert_eq!((preview.changed_pages, preview.kept_views), (2, 2));
    assert!(preview.blocking_drafts.is_empty());
    // A preview writes nothing and is stable.
    assert_eq!(e.replace(&req), preview);

    let page_before = e.page(ids[2]);
    let done = e
        .lib
        .replace_pdf(e.band, &req, &preview.revision)
        .expect("replace");
    assert_eq!(done.value, preview);
    let undo = done.undo.expect("undo");
    assert_eq!(undo.action, EditAction::ReplacePdf);
    assert_eq!(undo.asset_name.as_deref(), Some("Sheet v1.pdf"));
    assert_eq!(view(&e.page(ids[0])).0, new);
    assert_eq!(view(&e.page(ids[1])), (new.clone(), vec![2], PdfFit::Page));
    assert_eq!(e.page(ids[2]), page_before, "no counterpart: unchanged");
    assert_eq!(
        view(&e.page(ids[3])),
        (old.clone(), vec![2, 3], PdfFit::Page)
    );
    assert!(ids.iter().all(|id| fit_report(&e.page(*id)).fits));
    assert!(
        ids.iter()
            .all(|id| cs_snapshot::page_problems(&e.page(*id)).is_empty())
    );
    // Both PDFs are still in use; nothing is unreferenced.
    let unused = e.lib.unreferenced_assets(e.band).expect("u");
    assert!(
        !unused
            .assets
            .iter()
            .any(|u| u.asset.hash == old.as_str() || u.asset.hash == new.as_str())
    );

    // Undo restores the old mapping.
    e.lib.undo(e.band, undo.id).expect("undo");
    assert_eq!(view(&e.page(ids[0])), (old.clone(), vec![1], PdfFit::Page));
    assert_eq!(view(&e.page(ids[1])), (old, vec![2], PdfFit::Page));
}

#[test]
fn explicit_mapping_switches_every_view() {
    let e = env();
    let (old, new, ids) = replacement_setup(&e);
    let req = request(
        &old,
        &new,
        vec![PdfPageMap {
            old_page: 3,
            new_page: Some(2),
        }],
    );
    let preview = e.replace(&req);
    assert_eq!((preview.changed_pages, preview.kept_views), (4, 0));
    // A different mapping is a different preview.
    assert_ne!(
        preview.revision,
        e.replace(&request(&old, &new, vec![])).revision
    );
    assert_eq!(
        code(e.lib.replace_pdf(
            e.band,
            &req,
            &e.replace(&request(&old, &new, vec![])).revision
        )),
        "stale_record"
    );
    e.lib
        .replace_pdf(e.band, &req, &preview.revision)
        .expect("replace");
    assert_eq!(view(&e.page(ids[2])).1, [2]);
    assert_eq!(
        view(&e.page(ids[3])),
        (new.clone(), vec![2, 2], PdfFit::Page)
    );
    // `null` = no counterpart: page 1 stays on the old PDF.
    let back = request(
        &new,
        &old,
        vec![PdfPageMap {
            old_page: 1,
            new_page: None,
        }],
    );
    let p = e.replace(&back);
    assert_eq!((p.changed_pages, p.kept_views), (3, 1));
    let json = serde_json::to_value(&p).expect("json");
    assert!(json["pages"][0]["views"][0]["after"].is_null());
    assert_eq!(
        json["pages"][1]["views"][0]["after"],
        serde_json::json!([2])
    );
    assert!(json["revision"].is_string());
}

#[test]
fn replacement_validation_staleness_and_drafts() {
    let e = env();
    let (old, new, ids) = replacement_setup(&e);
    let invalid = |mapping: Vec<PdfPageMap>| -> Vec<(String, &'static str)> {
        match e
            .lib
            .preview_pdf_replacement(e.band, &request(&old, &new, mapping))
        {
            Err(LibraryError::Invalid(errs)) => {
                errs.into_iter().map(|f| (f.field, f.code)).collect()
            }
            other => panic!("{other:?}"),
        }
    };
    let m = |old_page, new_page| PdfPageMap { old_page, new_page };
    assert_eq!(
        invalid(vec![m(0, Some(1))]),
        [("mapping[0].oldPage".into(), "out_of_range")]
    );
    assert_eq!(
        invalid(vec![m(4, Some(1))]),
        [("mapping[0].oldPage".into(), "out_of_range")]
    );
    assert_eq!(
        invalid(vec![m(1, Some(3))]),
        [("mapping[0].newPage".into(), "out_of_range")]
    );
    assert_eq!(
        invalid(vec![m(1, Some(1)), m(1, None)]),
        [("mapping[1].oldPage".into(), "duplicate")]
    );
    assert_eq!(
        code(
            e.lib
                .preview_pdf_replacement(e.band, &request(&old, &old, vec![]))
        ),
        "invalid_argument"
    );
    let unknown: AssetHash = "e".repeat(64).parse().expect("hash");
    assert_eq!(
        code(
            e.lib
                .preview_pdf_replacement(e.band, &request(&old, &unknown, vec![]))
        ),
        "not_found"
    );
    assert!(
        serde_json::from_str::<PdfReplacement>(r#"{"oldAsset":"a","newAsset":"b","x":1}"#).is_err()
    );

    // A page edit after the preview makes it stale.
    let req = request(&old, &new, vec![]);
    let preview = e.replace(&req);
    let rev = e
        .lib
        .page_detail(e.band, ids[3])
        .expect("d")
        .revision
        .expect("r");
    e.lib.delete_page(e.band, ids[3], &rev).expect("delete");
    assert_eq!(
        code(e.lib.replace_pdf(e.band, &req, &preview.revision)),
        "stale_record"
    );

    // A draft on a page that would change blocks; nothing is written.
    let detail = e.lib.page_detail(e.band, ids[0]).expect("detail");
    let rev = detail.revision.expect("rev");
    let mut doc = detail.library.expect("page").document;
    if let Block::Canvas { elements } = &mut doc.blocks[0] {
        elements[0].x = 10;
        elements[0].w = 1490;
    }
    e.lib
        .save_draft(e.band, ids[0], Some(&rev), &doc)
        .expect("draft");
    let preview = e.replace(&req);
    assert_eq!(preview.blocking_drafts.len(), 1);
    assert_eq!(preview.blocking_drafts[0].page_id, ids[0].to_string());
    assert!(preview.pages[0].has_draft);
    let err = e
        .lib
        .replace_pdf(e.band, &req, &preview.revision)
        .expect_err("blocked");
    let LibraryError::InUse { usage, .. } = &err else {
        panic!("{err}");
    };
    assert_eq!(usage.page_drafts, 1);
    assert_eq!(view(&e.page(ids[0])).0, old, "unchanged");
}

#[test]
fn replacement_scoped_to_an_arrangement_and_personal_content_listed() {
    let e = env();
    let lib_records = e.lib.asset_list(e.band).expect("assets");
    // A fixture PDF used by shared pages and by members' personal content.
    let fixture_pdf = lib_records
        .iter()
        .filter(|u| u.asset.pdf_page_count.is_some())
        .max_by_key(|u| (u.personal_contents, u.pages))
        .expect("fixture pdf");
    assert!(fixture_pdf.personal_contents > 0 && fixture_pdf.pages > 0);
    let old: AssetHash = fixture_pdf.asset.hash.parse().expect("hash");
    let new = e.add("Replacement", 40);

    // Also a page of the test arrangement on that PDF.
    let mine = e.add_pages(&old, Some(1), Some(1))[0];
    let all = e.replace(&request(&old, &new, vec![]));
    assert!(all.pages.len() > 1);
    assert!(!all.personal_contents.is_empty());
    assert!(all.personal_contents.iter().all(|c| !c.views.is_empty()));

    let scoped_req = PdfReplacement {
        arrangement_id: Some(e.arr.to_string()),
        ..request(&old, &new, vec![])
    };
    let scoped = e.replace(&scoped_req);
    assert_eq!(scoped.pages.len(), 1);
    assert_eq!(scoped.pages[0].page_id, mine.to_string());
    assert!(scoped.personal_contents.is_empty());
    e.lib
        .replace_pdf(e.band, &scoped_req, &scoped.revision)
        .expect("replace");
    assert_eq!(view(&e.page(mine)).0, new);

    // Band-wide: the shared pages switch; personal content stays as it is (M3.5b).
    let all = e.replace(&request(&old, &new, vec![]));
    let personal = all.personal_contents.clone();
    e.lib
        .replace_pdf(e.band, &request(&old, &new, vec![]), &all.revision)
        .expect("replace all");
    let after = e.replace(&request(&old, &new, vec![]));
    assert_eq!(after.changed_pages, 0);
    assert_eq!(
        after.personal_contents, personal,
        "personal content unchanged"
    );
    // The old PDF is still used by personal content: not unreferenced.
    let unused = e.lib.unreferenced_assets(e.band).expect("u");
    assert!(!unused.assets.iter().any(|u| u.asset.hash == old.as_str()));
}

// ---------------------------------------------------------------------------------------------
// Band isolation
// ---------------------------------------------------------------------------------------------

#[test]
fn bands_are_isolated() {
    let e = env_with(Profile::TwoBands);
    let fixture = generate(&Spec {
        seed: 7,
        profile: Profile::TwoBands,
    })
    .expect("fixture");
    let twin = fixture.bands[1].data.library.band.id;
    assert_ne!(twin, e.band);
    let hash = e.add("Only band one", 2);
    assert!(
        !e.lib
            .asset_list(twin)
            .expect("list")
            .iter()
            .any(|u| u.asset.hash == hash.as_str())
    );
    // The twin band cannot use band one's PDF, nor replace with it.
    let twin_song = e
        .lib
        .create_song(
            twin,
            &SongInput {
                title: "Twin".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    let twin_arr: ArrangementId = twin_song.value.arrangements[0].id.parse().expect("arr");
    let rev = e
        .lib
        .page_list(twin, twin_arr)
        .expect("list")
        .arrangement_revision;
    let input = PdfPagesInput {
        asset: hash.to_string(),
        ..PdfPagesInput::default()
    };
    assert_eq!(
        code(e.lib.add_pdf_pages(twin, twin_arr, &rev, &input, None)),
        "not_found"
    );
    // Band one's arrangement through the twin band: not found.
    assert_eq!(
        code(
            e.lib
                .add_pdf_pages(twin, e.arr, &e.arr_revision(), &input, None)
        ),
        "not_found"
    );
    // The same bytes in the twin band are a separate asset with its own file.
    let added = e
        .lib
        .add_pdf_bytes(twin, &synthetic_pdf("Only band one", 2), "twin.pdf")
        .expect("twin add");
    assert!(!added.value.already_present);
    assert!(assets::path_for(&assets::band_dir(&e.tmp.path().join("data"), twin), &hash).exists());
}

#[test]
fn temp_files_of_an_interrupted_add_are_removed_and_orphans_reported() {
    let e = env();
    let bytes = synthetic_pdf("Interrupted", 2);
    let hash: AssetHash = cs_repo_format::sha256_hex(&bytes).parse().expect("hash");
    let dir = e.asset_dir();
    std::fs::create_dir_all(&dir).expect("dir");
    // As left by a crash: a temp file (during the write) and a complete file without a record
    // (after the rename, before the database commit).
    let temp = dir.join(format!(".{hash}.4242-0.cs-tmp"));
    std::fs::write(&temp, &bytes[..10]).expect("temp");
    std::fs::write(assets::path_for(&dir, &hash), &bytes).expect("orphan");
    let unused = e.lib.unreferenced_assets(e.band).expect("unreferenced");
    assert_eq!(unused.orphan_files, [hash.to_string()]);
    let added = e
        .lib
        .add_pdf_bytes(e.band, &bytes, "Interrupted.pdf")
        .expect("add");
    assert!(!added.value.already_present && !added.value.file_repaired);
    assert!(!temp.exists(), "stale temp removed");
    assert!(
        e.lib
            .unreferenced_assets(e.band)
            .expect("unreferenced")
            .orphan_files
            .is_empty()
    );
}

/// Imports write the outbox (ADR-0019 §4.2); these tests start from an exported library.
fn clear_outbox(lib: &Library, band: cs_domain::id::BandId) {
    use cs_sync::LocalLibrary;
    lib.sync_target(band)
        .clear_outbox(i64::MAX)
        .expect("clear outbox");
}
