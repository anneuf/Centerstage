//! Creating and renaming a band in the app (M3.3h): validation, defaults, outbox, undo of a
//! creation (only while the band is empty), isolation from an imported band with the same
//! name, reopening, and export of a created band. Temp dirs and synthetic fixtures only.

use std::path::Path;

use cs_app::bands::NewBand;
use cs_app::edit::{EditAction, PendingRecord, SongInput};
use cs_app::library::{Library, LibraryError, parse_band_id};
use cs_domain::band::{Locale, default_voice_palette};
use cs_domain::id::BandId;
use cs_domain::key::KeyNotation;
use cs_fixture_gen::{Spec, generate};
use cs_store::Store;

fn new_band(name: &str) -> NewBand {
    NewBand {
        name: name.into(),
        locale: Locale::De,
        key_notation: KeyNotation::English,
    }
}

fn pending(lib: &Library, band: BandId) -> Vec<(String, String, String)> {
    lib.pending_changes(band)
        .expect("pending")
        .into_iter()
        .map(|p: PendingRecord| (p.record_type.to_owned(), p.record_id, p.change.to_owned()))
        .collect()
}

fn open(dir: &Path) -> Library {
    Library::open(&dir.join("data")).expect("library")
}

#[test]
fn a_band_is_created_with_defaults_outbox_and_undo_entry() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = open(tmp.path());
    assert!(lib.list_bands().expect("bands").is_empty());

    let created = lib
        .create_band(&NewBand {
            name: "  The Synthetics \t".into(),
            locale: Locale::Fr,
            key_notation: KeyNotation::German,
        })
        .expect("create");
    let s = &created.value;
    let band = parse_band_id(&s.band_id).expect("band id");
    assert_eq!(s.name, "The Synthetics", "name is trimmed");
    assert_eq!(s.locale, Locale::Fr);
    assert_eq!(s.key_notation, KeyNotation::German);
    assert_eq!(s.voice_palette, default_voice_palette());
    assert_eq!(lib.band_settings(band).expect("settings"), *s);

    let bands = lib.list_bands().expect("bands");
    assert_eq!(bands.len(), 1);
    assert_eq!(bands[0].id, s.band_id);
    assert_eq!(bands[0].name, "The Synthetics");
    assert_eq!(bands[0].key_notation, KeyNotation::German);
    let summary = lib.summary(band).expect("summary");
    assert_eq!(
        (
            summary.songs,
            summary.sets,
            summary.shows,
            summary.assets,
            summary.pages
        ),
        (0, 0, 0, 0, 0)
    );
    assert!(lib.list_songs(band, None).expect("songs").is_empty());

    // Outbox: the band record, so the M4 export writes it.
    assert_eq!(
        pending(&lib, band),
        vec![("band".into(), s.band_id.clone(), "upsert".into())]
    );
    let undo = created.undo.clone().expect("undo entry");
    assert_eq!(undo.action, EditAction::CreateBand);
    assert_eq!(undo.band_name.as_deref(), Some("The Synthetics"));
    assert_eq!(
        lib.undo_history(band, 10).expect("history"),
        vec![undo.clone()]
    );
    assert!(lib.deleted_items(band).expect("trash").is_empty());

    // JSON shape for the UI.
    let json = serde_json::to_value(&created).expect("json");
    assert_eq!(json["value"]["bandId"], s.band_id.as_str());
    assert_eq!(json["value"]["locale"], "fr");
    assert_eq!(json["value"]["keyNotation"], "german");
    assert_eq!(json["value"]["voicePalette"][0]["color"], "#FFFFFF");
    assert_eq!(json["undo"]["action"], "create_band");
    assert_eq!(json["undo"]["bandName"], "The Synthetics");

    // The new band is an ordinary band: songs can be created in it.
    let song = lib
        .create_song(
            band,
            &SongInput {
                title: "First Song".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    assert_eq!(lib.list_songs(band, None).expect("songs").len(), 1);
    let _ = song;
}

#[test]
fn new_band_input_is_read_from_json() {
    let full: NewBand =
        serde_json::from_str(r#"{"name":"A","locale":"it","keyNotation":"german"}"#).expect("full");
    assert_eq!(full.locale, Locale::It);
    assert_eq!(full.key_notation, KeyNotation::German);
    let short: NewBand = serde_json::from_str(r#"{"name":"A","locale":"es"}"#).expect("short");
    assert_eq!(short.key_notation, KeyNotation::English, "default english");
    for bad in [
        r#"{"name":"A"}"#,
        r#"{"name":"A","locale":"pt"}"#,
        r#"{"name":"A","locale":"en","memberName":"x"}"#,
        r#"{"name":"A","locale":"en","keyNotation":"solfege"}"#,
    ] {
        assert!(serde_json::from_str::<NewBand>(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_blank_name_is_refused_per_field_and_nothing_is_written() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = open(tmp.path());
    for name in ["", "   ", "\t\n"] {
        let err = lib.create_band(&new_band(name)).expect_err("blank");
        assert_eq!(err.code(), "invalid_input");
        let LibraryError::Invalid(fields) = err else {
            panic!("{err:?}")
        };
        assert_eq!(fields.len(), 1);
        assert_eq!(
            (fields[0].field.as_str(), fields[0].code),
            ("name", "empty")
        );
    }
    assert!(lib.list_bands().expect("bands").is_empty());
}

#[test]
fn undoing_a_creation_removes_the_empty_band_and_its_journal() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = open(tmp.path());
    let keep = lib.create_band(&new_band("Keep")).expect("keep");
    let keep_id = parse_band_id(&keep.value.band_id).expect("id");
    let created = lib.create_band(&new_band("Oops")).expect("create");
    let band = parse_band_id(&created.value.band_id).expect("id");
    let undo = created.undo.expect("undo");

    // A song created and undone leaves the band empty again (outbox has "delete" rows).
    let song = lib
        .create_song(
            band,
            &SongInput {
                title: "Gone".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    lib.undo(band, song.undo.expect("song undo").id)
        .expect("undo song");
    assert_eq!(pending(&lib, band).len(), 3);

    let undone = lib.undo(band, undo.id).expect("undo create");
    assert_eq!(undone, undo);
    assert!(matches!(
        lib.band_settings(band),
        Err(LibraryError::UnknownBand(_))
    ));
    assert!(matches!(
        lib.pending_changes(band),
        Err(LibraryError::UnknownBand(_))
    ));
    let bands = lib.list_bands().expect("bands");
    assert_eq!(bands.len(), 1);
    assert_eq!(bands[0].id, keep.value.band_id);
    // The other band is untouched.
    assert_eq!(lib.band_settings(keep_id).expect("keep"), keep.value);
    assert_eq!(lib.undo_history(keep_id, 10).expect("history").len(), 1);
    assert_eq!(pending(&lib, keep_id).len(), 1);

    // No journal rows of the removed band are left in the DB.
    let data = lib.data_dir().to_path_buf();
    lib.close().expect("close");
    let store = Store::open(data.join(cs_app::library::LIBRARY_FILE)).expect("store");
    store
        .read(|r| {
            assert!(r.get_band(band)?.is_none());
            assert!(r.list_pending_changes(band)?.is_empty());
            assert!(r.list_undo(band, false, 10)?.is_empty());
            Ok(())
        })
        .expect("read");
}

#[test]
fn undoing_a_creation_is_refused_once_the_band_has_data_or_later_steps() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = open(tmp.path());
    let created = lib.create_band(&new_band("Busy")).expect("create");
    let band = parse_band_id(&created.value.band_id).expect("id");
    let undo = created.undo.expect("undo");

    // A song in the band (with its own undo entry).
    let song = lib
        .create_song(
            band,
            &SongInput {
                title: "Kept".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    let err = lib.undo(band, undo.id).expect_err("later step");
    assert_eq!(err.code(), "undo_not_possible");

    // Song deleted → it is in the trash: still refused (the trash would be lost).
    let detail = lib
        .song_detail(band, song.value.id.parse().expect("song id"))
        .expect("detail");
    let trash = lib
        .delete_song(band, detail.id.parse().expect("id"), &detail.revision)
        .expect("delete");
    let err = lib.undo(band, undo.id).expect_err("trash");
    assert_eq!(err.code(), "undo_not_possible");

    // Song restored, its creation entry is still there: refused (data and a later step).
    lib.undo(band, trash.id).expect("restore");
    let err = lib.undo(band, undo.id).expect_err("data");
    assert_eq!(err.code(), "undo_not_possible");
    assert!(lib.band_settings(band).is_ok());

    // Rename: band record changed → refused until the rename is undone.
    let tmp2 = tempfile::tempdir().expect("tmp");
    let lib2 = open(tmp2.path());
    let c = lib2.create_band(&new_band("Name")).expect("create");
    let b = parse_band_id(&c.value.band_id).expect("id");
    let renamed = lib2
        .rename_band(b, &c.value.revision, "Better Name")
        .expect("rename");
    let err = lib2
        .undo(b, c.undo.clone().expect("undo").id)
        .expect_err("renamed");
    assert_eq!(err.code(), "undo_not_possible");
    lib2.undo(b, renamed.undo.expect("rename undo").id)
        .expect("undo rename");
    lib2.undo(b, c.undo.expect("undo").id)
        .expect("undo create after the rename was undone");
    assert!(lib2.list_bands().expect("bands").is_empty());
}

#[test]
fn undoing_a_creation_is_refused_while_a_page_draft_exists() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = open(tmp.path());
    let created = lib.create_band(&new_band("Drafty")).expect("create");
    let band = parse_band_id(&created.value.band_id).expect("id");
    let undo = created.undo.expect("undo");
    // A device-local draft written directly (no library record): the band is not empty.
    let data = lib.data_dir().to_path_buf();
    lib.close().expect("close");
    {
        let store = Store::open(data.join(cs_app::library::LIBRARY_FILE)).expect("store");
        let lib_data = generate(&Spec::default()).expect("fixture").bands[0]
            .data
            .library
            .clone();
        let mut page = lib_data.pages[0].clone();
        page.id = cs_domain::id::PageId::new_v7();
        page.band_id = band;
        let draft = cs_store::PageDraft {
            page,
            base_revision: None,
            fit_status: cs_store::FitStatus::Fits,
        };
        store
            .write(move |w| w.save_page_draft(band, &draft).map(|_| ()))
            .expect("draft");
        store.close().expect("close");
    }
    let lib = Library::open(&data).expect("reopen");
    let err = lib.undo(band, undo.id).expect_err("draft");
    assert_eq!(err.code(), "undo_not_possible");
    assert!(lib.band_settings(band).is_ok());
}

#[test]
fn a_band_is_renamed_as_a_band_edit_with_revision_and_validation() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = open(tmp.path());
    let created = lib.create_band(&new_band("Old")).expect("create");
    let band = parse_band_id(&created.value.band_id).expect("id");
    let rev = created.value.revision.clone();

    let same = lib.rename_band(band, &rev, " Old ").expect("same");
    assert!(same.undo.is_none());

    let err = lib.rename_band(band, &rev, "  ").expect_err("blank");
    let LibraryError::Invalid(fields) = err else {
        panic!("{err:?}")
    };
    assert_eq!(
        (fields[0].field.as_str(), fields[0].code),
        ("name", "empty")
    );

    let renamed = lib.rename_band(band, &rev, " New ").expect("rename");
    assert_eq!(renamed.value.name, "New");
    let undo = renamed.undo.clone().expect("undo");
    assert_eq!(undo.action, EditAction::UpdateBandSettings);
    assert_eq!(undo.band_name.as_deref(), Some("New"));
    assert_eq!(lib.list_bands().expect("bands")[0].name, "New");
    // Locale, notation, palette unchanged.
    assert_eq!(renamed.value.locale, created.value.locale);
    assert_eq!(renamed.value.voice_palette, created.value.voice_palette);

    let err = lib.rename_band(band, &rev, "Stale").expect_err("stale");
    assert_eq!(err.code(), "stale_record");
    let unknown: BandId = "0193c3f0-0000-7000-8000-0000000000ff".parse().expect("id");
    assert_eq!(
        lib.rename_band(unknown, &rev, "X")
            .expect_err("unknown")
            .code(),
        "unknown_band"
    );

    lib.undo(band, undo.id).expect("undo rename");
    assert_eq!(lib.band_settings(band).expect("settings").name, "Old");
}

#[test]
fn a_created_band_is_isolated_from_an_imported_band_with_the_same_name() {
    let tmp = tempfile::tempdir().expect("tmp");
    let gen_band = generate(&Spec::default())
        .expect("fixture")
        .bands
        .into_iter()
        .next()
        .expect("band");
    let imported = gen_band.data.library.band.id;
    let name = gen_band.data.library.band.name.clone();
    let repo = tmp.path().join("repo");
    gen_band.write_repo(&repo).expect("repo");
    let lib = open(tmp.path());

    // Created first, then the band with the same name is imported: two bands.
    let created = lib.create_band(&new_band(&name)).expect("create");
    let band = parse_band_id(&created.value.band_id).expect("id");
    assert_ne!(band, imported);
    lib.import_repository(&repo).expect("import");
    let imported_summary = lib.summary(imported).expect("summary");
    assert!(imported_summary.songs > 0);

    let bands = lib.list_bands().expect("bands");
    assert_eq!(bands.len(), 2);
    assert!(bands.iter().all(|b| b.name == name));
    assert!(lib.list_songs(band, None).expect("songs").is_empty());
    assert_eq!(lib.summary(band).expect("summary").songs, 0);
    // ADR-0017 open point 1 (ADR-0019 §4.2): imports write the outbox.
    assert!(
        !pending(&lib, imported).is_empty(),
        "imports write the outbox"
    );

    // Another band with the same name can be created, too.
    let twin = lib.create_band(&new_band(&name)).expect("twin");
    let twin_id = parse_band_id(&twin.value.band_id).expect("id");

    // Undo of the first creation removes only that band.
    lib.undo(band, created.undo.expect("undo").id)
        .expect("undo create");
    let ids: Vec<String> = lib
        .list_bands()
        .expect("bands")
        .into_iter()
        .map(|b| b.id)
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&imported.to_string()));
    assert!(ids.contains(&twin_id.to_string()));
    assert_eq!(lib.summary(imported).expect("summary"), imported_summary);
    // An undo entry of another band is not found in this one.
    assert_eq!(
        lib.undo(imported, twin.undo.expect("twin undo").id)
            .expect_err("other band")
            .code(),
        "not_found"
    );
}

#[test]
fn a_created_band_survives_reopening_and_exports_as_a_valid_band_repository() {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = open(tmp.path());
    let created = lib.create_band(&new_band("Reopened")).expect("create");
    let band = parse_band_id(&created.value.band_id).expect("id");
    let data = lib.data_dir().to_path_buf();
    lib.close().expect("close");

    let lib = Library::open(&data).expect("reopen");
    assert_eq!(lib.band_settings(band).expect("settings"), created.value);
    assert_eq!(
        lib.undo_history(band, 10).expect("history"),
        vec![created.undo.clone().expect("undo")]
    );
    assert_eq!(pending(&lib, band).len(), 1);
    lib.close().expect("close");

    // Export (what M4 does with the outbox) and import into another library.
    let store = Store::open(data.join(cs_app::library::LIBRARY_FILE)).expect("store");
    let band_lib = store.read(|r| r.load_library(band)).expect("load");
    store.close().expect("close");
    assert!(band_lib.members.is_empty(), "no member is created");
    let files = cs_repo_format::export(&cs_repo_format::BandData::new(band_lib)).expect("export");
    let repo = tmp.path().join("exported");
    for (path, bytes) in files.files() {
        let target = repo.join(path);
        std::fs::create_dir_all(target.parent().expect("parent")).expect("dir");
        std::fs::write(target, bytes).expect("write");
    }
    let other = Library::open(&tmp.path().join("other")).expect("other");
    other.import_repository(&repo).expect("import");
    let s = other.band_settings(band).expect("imported settings");
    assert_eq!(
        (s.name.as_str(), s.locale, s.key_notation, &s.voice_palette),
        (
            "Reopened",
            Locale::De,
            KeyNotation::English,
            &default_voice_palette()
        )
    );
}
