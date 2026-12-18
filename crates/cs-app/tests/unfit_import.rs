//! ADR-0013 defence in depth (M3.3e): band repository pages that fail the fit gate are imported
//! (never discarded) but flagged in the preview and the report, and listed with `fits: false`.
//! Synthetic fixtures only.

use std::path::{Path, PathBuf};

use cs_app::import::{ImportSelection, Resolution, SelectedItem};
use cs_app::library::Library;
use cs_domain::document::{Block, Line, Span};
use cs_domain::id::{ArrangementId, PageId, SongId};
use cs_domain::library::BandLibrary;
use cs_fixture_gen::{GeneratedBand, Spec, generate};

fn small_band() -> GeneratedBand {
    generate(&Spec::default()).expect("fixture").bands.remove(0)
}

/// Songs whose first arrangement with pages starts with a lyrics page: (song, arrangement,
/// first page).
fn lyrics_songs(lib: &BandLibrary) -> Vec<(SongId, ArrangementId, PageId)> {
    let mut out = Vec::new();
    for s in &lib.songs {
        let Some(a) = lib
            .arrangements
            .iter()
            .find(|a| a.song_id == s.id && !a.page_ids.is_empty())
        else {
            continue;
        };
        let page = lib
            .pages
            .iter()
            .find(|p| p.id == a.page_ids[0])
            .expect("page");
        if page
            .document
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Lyrics { lines } if !lines.is_empty()))
        {
            out.push((s.id, a.id, page.id));
        }
    }
    out
}

/// Appends a line far wider than the stage to page `id` (structurally valid).
fn overflow(lib: &mut BandLibrary, id: PageId) {
    let page = lib.pages.iter_mut().find(|p| p.id == id).expect("page");
    for b in &mut page.document.blocks {
        if let Block::Lyrics { lines } = b {
            lines.push(Line {
                spans: vec![Span {
                    text: "W".repeat(300),
                    voice: None,
                    bold: false,
                }],
                chords: vec![],
            });
            return;
        }
    }
    panic!("no lyrics block");
}

fn repo(root: &Path, name: &str, band: &GeneratedBand) -> PathBuf {
    let dir = root.join(name);
    band.write_repo(&dir).expect("repo");
    dir
}

#[test]
fn an_unfit_page_is_imported_flagged_and_listed_with_fits_false() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut band = small_band();
    let (song, arrangement, page) = lyrics_songs(&band.data.library)[0];
    overflow(&mut band.data.library, page);
    let folder = repo(tmp.path(), "repo", &band);
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    let band_id = band.data.library.band.id;

    let preview = lib.preview_import(&folder).expect("preview");
    assert_eq!(preview.unfit_pages.len(), 1, "{:?}", preview.unfit_pages);
    let u = &preview.unfit_pages[0];
    let title = &band
        .data
        .library
        .songs
        .iter()
        .find(|s| s.id == song)
        .expect("song")
        .title;
    assert_eq!(
        (
            u.item_id.as_str(),
            u.song_title.as_str(),
            u.page_id.as_str(),
            u.page_number
        ),
        (
            format!("song:{song}").as_str(),
            title.as_str(),
            page.to_string().as_str(),
            1
        )
    );
    assert!(!u.fit.fits);
    assert!(u.fit.problems.iter().any(|p| p.code == "line_too_wide"));
    assert!(
        u.to_string().contains(": line_too_wide at page.document."),
        "{u}"
    );

    let report = lib.import_repository(&folder).expect("import");
    assert_eq!(report.unfit_pages, preview.unfit_pages);
    // Imported as it is (never discarded), listed as not fitting.
    let list = lib.page_list(band_id, arrangement).expect("page list");
    assert!(!list.pages[0].fits);
    assert!(list.pages[1..].iter().all(|p| p.fits));
    assert_eq!(list.pages[0].id, page.to_string());

    // A second import writes nothing new, so it reports nothing; the preview still flags it.
    let again = lib.import_repository(&folder).expect("import again");
    assert!(again.unfit_pages.is_empty(), "{:?}", again.unfit_pages);
    assert_eq!(
        lib.preview_import(&folder)
            .expect("preview")
            .unfit_pages
            .len(),
        1
    );
}

#[test]
fn a_selective_import_reports_the_unfit_pages_it_wrote() {
    let tmp = tempfile::tempdir().expect("tmp");
    let band = small_band();
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    lib.import_repository(&repo(tmp.path(), "clean", &band))
        .expect("first import");

    let songs = lyrics_songs(&band.data.library);
    let (taken, kept, copied) = (songs[0], songs[1], songs[2]);
    let mut changed = band.clone();
    for s in [taken, kept, copied] {
        overflow(&mut changed.data.library, s.2);
    }
    let folder = repo(tmp.path(), "changed", &changed);
    let preview = lib.preview_import(&folder).expect("preview");
    assert_eq!(preview.unfit_pages.len(), 3, "the folder's view");

    let report = lib
        .import_selected(
            &folder,
            &ImportSelection {
                revision: preview.revision,
                items: vec![
                    SelectedItem {
                        id: format!("song:{}", taken.0),
                        resolution: Some(Resolution::TakeIncoming),
                    },
                    SelectedItem {
                        id: format!("song:{}", kept.0),
                        resolution: Some(Resolution::KeepLocal),
                    },
                    SelectedItem {
                        id: format!("song:{}", copied.0),
                        resolution: Some(Resolution::KeepBoth),
                    },
                ],
                copy_title_suffix: Some(" (imported)".into()),
            },
        )
        .expect("import");
    let pages: Vec<&str> = report
        .unfit_pages
        .iter()
        .map(|u| u.page_id.as_str())
        .collect();
    assert_eq!(report.unfit_pages.len(), 2, "{:?}", report.unfit_pages);
    assert!(pages.contains(&taken.2.to_string().as_str()), "taken page");
    assert!(
        !pages.contains(&kept.2.to_string().as_str()),
        "kept local: not written"
    );
    let copy = report
        .unfit_pages
        .iter()
        .find(|u| u.page_id != taken.2.to_string())
        .expect("the copy's page");
    assert!(copy.song_title.ends_with(" (imported)"), "{copy:?}");
    assert_ne!(
        copy.item_id,
        format!("song:{}", copied.0),
        "the copy's new ID"
    );
}
