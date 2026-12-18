//! cs-store database → export → import → second database: equal data. Device-local data
//! (band accounts, page drafts) never reaches the files.

mod common;

use common::{asset_bytes, band_a, id, read_tree, temp_dir};
use cs_domain::id::PageId;
use cs_repo_format::{BandData, export, import_dir, write_to_dir};
use cs_store::{BandAccount, DataSource, FitStatus, PageDraft, Store};

fn open(dir: &tempfile::TempDir, name: &str) -> Store {
    Store::open(dir.path().join(name)).expect("open store")
}

#[test]
fn database_to_repository_to_database() {
    let dbs = temp_dir();
    let repo = temp_dir();
    let band = common::band_id();

    // DB 1 with the fixture library plus device-local data.
    let db1 = open(&dbs, "one.sqlite3");
    // Canonical documents: the writer would drop `band_a`'s empty span (canonical_spans.rs).
    let mut lib = band_a().library;
    lib.canonicalize_documents();
    let mut draft_page = lib.pages[0].clone();
    draft_page.id = id::<PageId>(0xd0);
    draft_page.style.font_family = "DRAFT-ONLY-MARKER".into();
    let draft = PageDraft {
        page: draft_page,
        base_revision: None,
        fit_status: FitStatus::DoesntFit,
    };
    let account = BandAccount {
        band_id: band,
        member_id: id(5),
        display_name: "ACCOUNT-ONLY-MARKER".into(),
        data_source: DataSource::GitRemote,
        credential_ref: Some("KEYSTORE-REF-MARKER".into()),
        last_opened_ms: Some(1),
    };
    let lib1 = lib.clone();
    db1.write(move |w| {
        w.save_library(&lib1)?;
        w.save_page_draft(band, &draft)?;
        w.upsert_band_account(&account)
    })
    .expect("save");
    let loaded1 = db1.read(|r| r.load_library(band)).expect("load");

    // Export → write → import.
    let files = export(&BandData::new(loaded1.clone())).expect("export");
    write_to_dir(repo.path(), &files, &asset_bytes()).expect("write");
    let tree = read_tree(repo.path());
    for (path, bytes) in &tree {
        if path == ".gitignore" {
            continue; // lists `credentials*` as a never-tracked pattern
        }
        let text = String::from_utf8_lossy(bytes);
        for marker in [
            "DRAFT-ONLY-MARKER",
            "ACCOUNT-ONLY-MARKER",
            "KEYSTORE-REF-MARKER",
            "credential",
            "base_revision",
            "fit_status",
        ] {
            assert!(
                !text.contains(marker),
                "{path} contains device-local {marker}"
            );
        }
    }
    assert!(
        !tree
            .keys()
            .any(|p| p.contains(&id::<PageId>(0xd0).to_string())),
        "draft page exported"
    );

    let outcome = import_dir(repo.path(), Some(band)).expect("import");
    assert_eq!(outcome.issues, vec![]);

    // DB 2 from the imported data: equal to DB 1's library.
    let db2 = open(&dbs, "two.sqlite3");
    let imported = outcome.data.library.clone();
    db2.write(move |w| w.save_library(&imported))
        .expect("save 2");
    let loaded2 = db2.read(|r| r.load_library(band)).expect("load 2");
    assert_eq!(loaded2, loaded1);
    assert_eq!(
        outcome.data.library, loaded1,
        "import order = load_library order"
    );
    assert!(
        db2.read(|r| r.list_band_accounts())
            .expect("accounts")
            .is_empty()
    );
    assert!(
        db2.read(|r| r.list_page_drafts(band))
            .expect("drafts")
            .is_empty()
    );
}
