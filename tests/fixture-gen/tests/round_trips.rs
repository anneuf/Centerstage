//! cs-repo-format export → write → import, and cs-store save → load, for every profile;
//! two-bands isolation in one database.

use std::collections::BTreeSet;

use cs_fixture_gen::{Fixture, GeneratedBand, Profile, Spec, generate, write_db};
use cs_repo_format::{export, import_dir, import_files};
use cs_store::Store;

fn make(profile: Profile) -> Fixture {
    generate(&Spec { seed: 1, profile }).expect("generate")
}

fn assert_repo_round_trip_on_disk(band: &GeneratedBand) {
    let dir = tempfile::tempdir().expect("temp dir");
    let report = band.write_repo(dir.path()).expect("write");
    assert!(report.removed.is_empty() && report.unchanged.is_empty());
    let outcome = import_dir(dir.path(), Some(band.data.library.band.id)).expect("import");
    assert_eq!(outcome.issues, vec![], "{}: import issues", band.dir_name);
    assert!(outcome.is_writable());
    assert_eq!(outcome.data, band.data, "{}: data changed", band.dir_name);
    assert_eq!(outcome.assets.len(), band.assets.len());
    // Writing the same data again changes nothing.
    let again = band.write_repo(dir.path()).expect("rewrite");
    assert!(
        again.is_noop(),
        "{}: second write not a no-op",
        band.dir_name
    );
}

#[test]
fn repository_round_trip_on_disk() {
    for profile in [Profile::Small, Profile::Medium, Profile::TwoBands] {
        for band in &make(profile).bands {
            assert_repo_round_trip_on_disk(band);
        }
    }
}

#[test]
fn repository_round_trip_in_memory_for_stress() {
    let f = make(Profile::Stress);
    let band = &f.bands[0];
    let files = band.file_map().expect("file map");
    let outcome = import_files(&files, Some(band.data.library.band.id)).expect("import");
    assert_eq!(outcome.issues, vec![]);
    assert_eq!(outcome.data, band.data);
}

#[test]
fn unreferenced_content_survives_the_repository() {
    let f = make(Profile::Small);
    let band = &f.bands[0];
    let files = band.file_map().expect("file map");
    let outcome = import_files(&files, None).expect("import");
    let unref: BTreeSet<_> = outcome
        .data
        .library
        .unreferenced_personal_content()
        .iter()
        .map(|c| c.id)
        .collect();
    let expected: BTreeSet<_> = band
        .landmarks
        .unreferenced_contents
        .iter()
        .copied()
        .collect();
    assert_eq!(unref, expected);
    assert_eq!(unref.len(), 2);
}

fn store_round_trip(fixture: &Fixture) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("fixture.sqlite3");
    write_db(&path, fixture).expect("write db");
    let store = Store::open(&path).expect("reopen");
    for band in &fixture.bands {
        let id = band.data.library.band.id;
        let loaded = store.read(|r| r.load_library(id)).expect("load");
        assert_eq!(
            loaded, band.data.library,
            "{}: store round trip",
            band.dir_name
        );
        // The loaded library exports to the same files.
        let a = export(&cs_repo_format::BandData {
            library: loaded,
            ..band.data.clone()
        })
        .expect("export loaded");
        let b = export(&band.data).expect("export generated");
        assert_eq!(a, b);
    }
    store.close().expect("close");
}

#[test]
fn store_round_trip_every_committed_profile() {
    for profile in [Profile::Small, Profile::Medium, Profile::TwoBands] {
        store_round_trip(&make(profile));
    }
}

#[test]
fn write_db_refuses_an_existing_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("exists.sqlite3");
    std::fs::write(&path, b"keep me").expect("write");
    let err = write_db(&path, &make(Profile::Small)).expect_err("must refuse");
    assert!(err.to_string().contains("already exists"), "{err}");
    assert_eq!(std::fs::read(&path).expect("read"), b"keep me");
}

#[test]
fn two_bands_collide_in_confusing_ways() {
    let f = make(Profile::TwoBands);
    let (a, b) = (&f.bands[0].data.library, &f.bands[1].data.library);
    assert_ne!(a.band.id, b.band.id);
    assert_eq!(a.band.name.to_lowercase(), b.band.name.to_lowercase());
    assert_ne!(a.band.name, b.band.name);
    let ids = |l: &cs_domain::library::BandLibrary| -> BTreeSet<String> {
        l.songs
            .iter()
            .map(|s| s.id.to_string())
            .chain(l.members.iter().map(|m| m.id.to_string()))
            .chain(l.sets.iter().map(|s| s.id.to_string()))
            .chain(l.shows.iter().map(|s| s.id.to_string()))
            .chain(l.arrangements.iter().map(|x| x.id.to_string()))
            .collect()
    };
    let shared = ids(a).intersection(&ids(b)).count();
    assert!(shared >= 6 + 3 + 2 + 1 + 6, "only {shared} shared IDs");
    // Same song IDs, but (except for one) different titles; same title set overall.
    let titles = |l: &cs_domain::library::BandLibrary| -> BTreeSet<String> {
        l.songs.iter().map(|s| s.title.clone()).collect()
    };
    assert_eq!(titles(a), titles(b));
    let same_id_other_title = a
        .songs
        .iter()
        .filter(|s| b.songs.iter().any(|t| t.id == s.id && t.title != s.title))
        .count();
    assert!(same_id_other_title >= 4, "{same_id_other_title}");
    // Same PDF bytes (same hash) in both bands.
    assert_eq!(a.assets[0].hash, b.assets[0].hash);
    assert_ne!(a.assets[0].band_id, b.assets[0].band_id);
}

#[test]
fn two_bands_are_isolated_in_one_database() {
    let f = make(Profile::TwoBands);
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("both.sqlite3");
    write_db(&path, &f).expect("write db");
    let store = Store::open(&path).expect("open");
    let bands = store.read(|r| r.list_bands()).expect("bands");
    assert_eq!(bands.len(), 2);
    for (i, band) in f.bands.iter().enumerate() {
        let other = &f.bands[1 - i];
        let id = band.data.library.band.id;
        let other_id = other.data.library.band.id;
        let loaded = store.read(|r| r.load_library(id)).expect("load");
        // Exactly this band's data: nothing from the other band leaks in, even though
        // record IDs collide.
        assert_eq!(loaded, band.data.library);
        assert!(loaded.members.iter().all(|r| r.band_id == id));
        assert!(loaded.songs.iter().all(|r| r.band_id == id));
        assert!(loaded.arrangements.iter().all(|r| r.band_id == id));
        assert!(loaded.pages.iter().all(|r| r.band_id == id));
        assert!(loaded.sets.iter().all(|r| r.band_id == id));
        assert!(loaded.shows.iter().all(|r| r.band_id == id));
        assert!(loaded.personal_contents.iter().all(|r| r.band_id == id));
        assert!(loaded.assets.iter().all(|r| r.band_id == id));
        assert_ne!(loaded, other.data.library);
        // Single-record reads with a colliding ID return this band's version.
        let song = &band.data.library.songs[1];
        let got = store
            .read(|r| r.get_song(id, song.id))
            .expect("get")
            .expect("present");
        assert_eq!(&got, song);
        let theirs = store
            .read(|r| r.get_song(other_id, song.id))
            .expect("get")
            .expect("present");
        assert_ne!(got.title, theirs.title);
    }
    store.close().expect("close");
}
