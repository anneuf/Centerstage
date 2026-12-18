//! The shared import against temp dirs with synthetic fixtures (`cs-fixture-gen`). No real data.

use std::path::{Path, PathBuf};

use cs_app::assets;
use cs_app::import::{
    ImportFailure, MAX_REPORTED_ISSUES, PreparedImport, prepare, prepare_with_budget,
};
use cs_fixture_gen::{GeneratedBand, Spec, generate};
use cs_store::Store;

fn small_band() -> GeneratedBand {
    generate(&Spec::default())
        .expect("fixture")
        .bands
        .into_iter()
        .next()
        .expect("a band")
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    files.sort();
    files
}

fn commit(prepared: PreparedImport, data: &Path) -> cs_app::import::ImportReport {
    std::fs::create_dir_all(data).expect("data dir");
    let store = Store::open(data.join("db.sqlite3")).expect("store");
    let dir = assets::band_dir(data, prepared.band().id);
    let report = prepared.commit(&store, &dir, "test DB").expect("commit");
    store.close().expect("close");
    report
}

#[test]
fn prepare_then_commit_imports_records_and_assets() {
    let tmp = tempfile::tempdir().expect("tmp");
    let band = small_band();
    let repo = tmp.path().join("repo");
    band.write_repo(&repo).expect("repo");
    let data = tmp.path().join("data");
    let lib = &band.data.library;

    let prepared = prepare(&repo, Some(lib.band.id)).expect("prepare");
    assert_eq!(prepared.band().id, lib.band.id);
    assert!(!data.exists(), "prepare writes nothing");
    let report = commit(prepared, &data);
    assert_eq!(report.counts.songs, lib.songs.len());
    assert_eq!(report.counts.assets, lib.assets.len());
    assert_eq!(report.asset_files_copied, band.assets.len());
    assert_eq!(
        files_in(&assets::band_dir(&data, lib.band.id)).len(),
        band.assets.len()
    );

    // Again: everything present.
    let again = commit(prepare(&repo, None).expect("prepare"), &data);
    assert_eq!(again.asset_files_copied, 0);
    assert_eq!(again.asset_files_present, band.assets.len());
}

#[test]
fn record_budget_and_wrong_band_refuse() {
    let tmp = tempfile::tempdir().expect("tmp");
    let band = small_band();
    let repo = tmp.path().join("repo");
    band.write_repo(&repo).expect("repo");
    let err = prepare_with_budget(&repo, None, 100).expect_err("too large");
    assert!(
        matches!(&err, ImportFailure::Refused(why) if why.contains("larger than 100 bytes")),
        "{err}"
    );
    let other_id: cs_domain::id::BandId =
        "0190a000-0000-7000-8000-00000000beef".parse().expect("id");
    assert_ne!(band.data.library.band.id, other_id);
    assert!(matches!(
        prepare(&repo, Some(other_id)),
        Err(ImportFailure::Refused(_))
    ));
}

#[test]
fn many_blockers_are_capped_in_the_message() {
    let tmp = tempfile::tempdir().expect("tmp");
    let band = small_band();
    let repo = tmp.path().join("repo");
    band.write_repo(&repo).expect("repo");
    let damaged = MAX_REPORTED_ISSUES + 5;
    let songs = repo.join("songs");
    for i in 0..damaged {
        let id = format!("0190a000-0000-7000-8000-{i:012x}");
        std::fs::write(songs.join(format!("{id}.json")), b"{ not json").expect("damage");
    }
    let err = prepare(&repo, None).expect_err("refused");
    let ImportFailure::Refused(why) = err else {
        panic!("{err:?}");
    };
    assert!(why.contains("more"), "{why}");
    assert!(
        why.matches("; ").count() <= MAX_REPORTED_ISSUES + 1,
        "{why}"
    );
}
