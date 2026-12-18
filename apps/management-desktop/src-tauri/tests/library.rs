//! Application layer against a temp data dir with the synthetic fixtures (`tests/fixtures`,
//! `cs-fixture-generated`). No real data.

use std::path::{Path, PathBuf};

use cs_desktop::AppState;
use cs_desktop::assets::band_dir;
use cs_desktop::library::{Library, LibraryError, MAX_QUERY_CHARS, parse_band_id};
use cs_fixture_gen::{GeneratedBand, Profile, Spec, generate};

fn fixture_repo(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fixtures/repos")
        .join(name)
}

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

#[test]
fn a_new_library_is_empty() {
    let tmp = tempfile::tempdir().expect("tmp");
    let data = tmp.path().join("data");
    let lib = Library::open(&data).expect("open");
    assert!(data.join("library.sqlite3").is_file());
    assert_eq!(lib.list_bands().expect("bands"), vec![]);
    let band = small_band().data.library.band.id;
    assert_eq!(lib.summary(band), Err(LibraryError::UnknownBand(band)));
    assert_eq!(
        lib.list_songs(band, None),
        Err(LibraryError::UnknownBand(band))
    );
    assert!(matches!(
        parse_band_id("../etc"),
        Err(LibraryError::InvalidArgument(_))
    ));
    lib.close().expect("close");
}

#[test]
fn importing_the_small_fixture_reports_counts_and_copies_assets() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = Library::open(tmp.path()).expect("open");
    let expected = small_band();
    let el = &expected.data.library;

    let report = lib
        .import_repository(&fixture_repo("small"))
        .expect("import");
    assert_eq!(report.band.id, el.band.id.to_string());
    assert_eq!(report.band.name, el.band.name);
    assert_eq!(report.counts.songs, el.songs.len());
    assert_eq!(report.counts.arrangements, el.arrangements.len());
    assert_eq!(report.counts.pages, el.pages.len());
    assert_eq!(report.counts.sets, el.sets.len());
    assert_eq!(report.counts.shows, el.shows.len());
    assert_eq!(report.counts.assets, el.assets.len());
    assert!(!el.assets.is_empty(), "the fixture has PDFs and an image");
    assert_eq!(report.asset_files_copied, expected.assets.len());
    assert_eq!(report.asset_files_present, 0);

    // Asset bytes are stored per band, named by hash, byte-identical.
    let dir = band_dir(tmp.path(), el.band.id);
    let stored = files_in(&dir);
    assert_eq!(stored.len(), expected.assets.len());
    for (hash, bytes) in &expected.assets {
        assert_eq!(
            &std::fs::read(dir.join(hash.as_str())).expect("asset"),
            bytes
        );
    }

    // Queries see the imported band.
    let bands = lib.list_bands().expect("bands");
    assert_eq!(bands.len(), 1);
    assert_eq!(bands[0].id, el.band.id.to_string());
    assert_eq!(lib.summary(el.band.id).expect("summary"), report.counts);

    let rows = lib.list_songs(el.band.id, None).expect("songs");
    assert_eq!(rows.len(), el.songs.len());
    let titles: Vec<String> = rows.iter().map(|r| r.title.to_lowercase()).collect();
    let mut sorted = titles.clone();
    sorted.sort();
    assert_eq!(titles, sorted, "ordered by title");
    assert_eq!(
        rows.iter().map(|r| r.arrangements).sum::<usize>(),
        el.arrangements.len()
    );
    for song in &el.songs {
        let row = rows
            .iter()
            .find(|r| r.id == song.id.to_string())
            .expect("row");
        assert_eq!(row.title, song.title);
        assert_eq!(row.artist, song.artist);
        assert_eq!(row.key, song.key.map(|k| k.to_string()));
        assert_eq!(row.bpm, song.bpm.map(|b| b.to_string()));
    }

    // A second import changes nothing and finds the files intact.
    let again = lib
        .import_repository(&fixture_repo("small"))
        .expect("re-import");
    assert_eq!(again.counts, report.counts);
    assert_eq!(again.asset_files_copied, 0);
    assert_eq!(again.asset_files_present, expected.assets.len());
    assert_eq!(files_in(&dir), stored, "no temp files left");
    lib.close().expect("close");
}

#[test]
fn song_search_matches_title_or_artist_terms_case_insensitively() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = Library::open(tmp.path()).expect("open");
    let expected = small_band();
    let band = expected.data.library.band.id;
    lib.import_repository(&fixture_repo("small"))
        .expect("import");
    let all = lib.list_songs(band, None).expect("all");

    let song = &expected.data.library.songs[0];
    let word = song
        .title
        .split_whitespace()
        .next()
        .expect("a word")
        .to_uppercase();
    let hits = lib.list_songs(band, Some(&word)).expect("search");
    assert!(hits.iter().any(|r| r.id == song.id.to_string()));
    assert!(hits.iter().all(|r| {
        r.title.to_lowercase().contains(&word.to_lowercase())
            || r.artist
                .as_deref()
                .is_some_and(|a| a.to_lowercase().contains(&word.to_lowercase()))
    }));

    assert_eq!(lib.list_songs(band, Some("   ")).expect("blank"), all);
    assert_eq!(
        lib.list_songs(band, Some("zzz-no-such-song-qqq"))
            .expect("none"),
        vec![]
    );
    let too_long = "x".repeat(MAX_QUERY_CHARS + 1);
    assert!(matches!(
        lib.list_songs(band, Some(&too_long)),
        Err(LibraryError::InvalidArgument(_))
    ));
}

#[test]
fn refused_imports_write_nothing() {
    let tmp = tempfile::tempdir().expect("tmp");
    let data = tmp.path().join("data");
    let lib = Library::open(&data).expect("open");

    // Not a band repository.
    let empty = tmp.path().join("empty");
    std::fs::create_dir_all(&empty).expect("dir");
    assert!(matches!(
        lib.import_repository(&empty),
        Err(LibraryError::Refused(_))
    ));
    assert!(matches!(
        lib.import_repository(&tmp.path().join("missing")),
        Err(LibraryError::Refused(_))
    ));

    // A damaged record is a write blocker.
    let band = small_band();
    let repo = tmp.path().join("repo");
    band.write_repo(&repo).expect("repo");
    let song = files_in(&repo.join("songs"))
        .into_iter()
        .next()
        .expect("song");
    std::fs::write(&song, b"{ not json").expect("damage");
    let err = lib.import_repository(&repo).expect_err("refused");
    assert!(matches!(err, LibraryError::Refused(_)), "{err:?}");

    assert_eq!(lib.list_bands().expect("bands"), vec![]);
    assert_eq!(
        files_in(&band_dir(&data, band.data.library.band.id)),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn a_damaged_stored_asset_is_repaired_on_import() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = Library::open(tmp.path()).expect("open");
    let band = small_band();
    lib.import_repository(&fixture_repo("small"))
        .expect("import");
    let (hash, bytes) = band.assets.iter().next().expect("asset");
    let stored = band_dir(tmp.path(), band.data.library.band.id).join(hash.as_str());
    std::fs::write(&stored, b"damaged").expect("damage");
    let report = lib
        .import_repository(&fixture_repo("small"))
        .expect("re-import");
    assert_eq!(report.asset_files_repaired, 1);
    assert_eq!(&std::fs::read(&stored).expect("read"), bytes);
}

#[test]
fn two_bands_stay_isolated() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = Library::open(tmp.path()).expect("open");
    let fixture = generate(&Spec {
        seed: 1,
        profile: Profile::TwoBands,
    })
    .expect("fixture");
    let a = lib
        .import_repository(&fixture_repo("two-bands").join("band-a"))
        .expect("band a");
    let b = lib
        .import_repository(&fixture_repo("two-bands").join("band-b"))
        .expect("band b");
    assert_ne!(a.band.id, b.band.id);
    assert_eq!(lib.list_bands().expect("bands").len(), 2);
    for (report, generated) in [(&a, &fixture.bands[0]), (&b, &fixture.bands[1])] {
        let id = parse_band_id(&report.band.id).expect("id");
        assert_eq!(id, generated.data.library.band.id);
        assert_eq!(lib.summary(id).expect("summary"), report.counts);
        let songs = lib.list_songs(id, None).expect("songs");
        assert_eq!(songs.len(), generated.data.library.songs.len());
        assert!(songs.iter().all(|r| {
            generated
                .data
                .library
                .songs
                .iter()
                .any(|s| s.id.to_string() == r.id)
        }));
        assert_eq!(
            files_in(&band_dir(tmp.path(), id)).len(),
            generated.assets.len()
        );
    }
}

#[test]
fn a_zero_length_library_is_reported_not_replaced() {
    let tmp = tempfile::tempdir().expect("tmp");
    let db = tmp.path().join("library.sqlite3");
    std::fs::write(&db, b"").expect("empty file");
    let state = AppState::open(tmp.path().to_path_buf()).expect("first instance");
    assert!(state.library().is_none());
    assert!(state.open_error().is_some());
    assert_eq!(std::fs::metadata(&db).expect("db").len(), 0, "untouched");
}

#[test]
fn a_second_app_state_on_the_same_data_dir_is_refused() {
    let tmp = tempfile::tempdir().expect("tmp");
    let first = AppState::open(tmp.path().to_path_buf()).expect("first instance");
    assert!(first.library().is_some());
    assert!(matches!(
        AppState::open(tmp.path().to_path_buf()),
        Err(cs_desktop::instance::AlreadyRunning)
    ));
    first.close();
    drop(first);
    let again = AppState::open(tmp.path().to_path_buf()).expect("lock released");
    assert!(again.library().is_some());
    again.close();
}

#[test]
fn a_data_dir_that_cannot_be_locked_keeps_the_library_closed() {
    let tmp = tempfile::tempdir().expect("tmp");
    let file = tmp.path().join("not-a-dir");
    std::fs::write(&file, b"x").expect("file");
    let state = AppState::open(file.join("data")).expect("reported, not refused");
    assert!(state.library().is_none());
    assert!(
        state
            .open_error()
            .is_some_and(|e| e.contains("cannot lock")),
        "{:?}",
        state.open_error()
    );
}
