//! Library editing (M3.2c): songs and arrangements, revisions, delete/trash, undo, outbox and
//! band isolation – against temp dirs with synthetic fixtures (`cs-fixture-gen`). No real data.

use std::collections::BTreeSet;
use std::path::PathBuf;

use cs_app::edit::{
    ArrangementInput, EditAction, KeyInputNotation, MAX_UNDO_STEPS, PendingRecord, SongDetail,
    SongInput,
};
use cs_app::library::{LIBRARY_FILE, Library, LibraryError, import_repository, parse_voice_id};
use cs_domain::id::{ArrangementId, BandId, SongId};
use cs_domain::key::KeyNotation;
use cs_fixture_gen::{GeneratedBand, Profile, Spec, generate};
use cs_store::Store;

fn small_band() -> GeneratedBand {
    generate(&Spec::default())
        .expect("fixture")
        .bands
        .into_iter()
        .next()
        .expect("a band")
}

struct Env {
    _tmp: tempfile::TempDir,
    repo: PathBuf,
    lib: Library,
    band: BandId,
    /// A song with pages and personal content that no set uses (removed from the sets before
    /// the library is opened), with extra metadata.
    free: SongId,
}

/// Imports the small fixture, frees one song from every set and opens the library.
fn env() -> Env {
    let tmp = tempfile::tempdir().expect("tmp");
    let gen_band = small_band();
    let repo = tmp.path().join("repo");
    gen_band.write_repo(&repo).expect("repo");
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).expect("data");
    let lib_data = &gen_band.data.library;
    let band = lib_data.band.id;
    // The song of the first personal content: it has pages and personal content.
    let content = lib_data
        .personal_contents
        .first()
        .expect("personal content");
    let free = lib_data
        .arrangements
        .iter()
        .find(|a| a.id == content.arrangement_id)
        .expect("arrangement")
        .song_id;
    {
        let store = Store::open(data.join(LIBRARY_FILE)).expect("store");
        import_repository(&store, &data, &repo).expect("import");
        store
            .write(move |w| w.clear_pending_changes(band, i64::MAX))
            .expect("exported");
        store
            .write(move |w| {
                for mut set in w.list_sets(band)? {
                    let before = set.entries.len();
                    set.entries.retain(|e| e.song_id != free);
                    if set.entries.len() != before {
                        w.upsert_set(band, &set)?;
                    }
                }
                let mut song = w.get_song(band, free)?.expect("song");
                song.extra.insert("capo".into(), "2".into());
                w.upsert_song(band, &song)
            })
            .expect("prepare");
        store.close().expect("close");
    }
    let lib = Library::open(&data).expect("library");
    Env {
        _tmp: tmp,
        repo,
        lib,
        band,
        free,
    }
}

fn input(title: &str) -> SongInput {
    SongInput {
        title: title.into(),
        ..SongInput::default()
    }
}

fn input_of(d: &SongDetail) -> SongInput {
    SongInput {
        title: d.title.clone(),
        artist: d.artist.clone(),
        duration_s: d.duration_s,
        key: d.key.clone(),
        key_notation: KeyInputNotation::English,
        bpm: d.bpm.clone(),
        time_signature: d.time_signature.clone(),
        tags: d.tags.clone(),
        notes: d.notes.clone(),
        default_arrangement_id: None,
    }
}

fn arrangement(name: &str) -> ArrangementInput {
    ArrangementInput {
        name: name.into(),
        ..ArrangementInput::default()
    }
}

fn pending(lib: &Library, band: BandId) -> Vec<(String, String, String)> {
    let mut rows: Vec<_> = lib
        .pending_changes(band)
        .expect("pending")
        .into_iter()
        .map(|p: PendingRecord| (p.record_type.to_owned(), p.record_id, p.change.to_owned()))
        .collect();
    rows.sort();
    rows
}

fn sid(s: &str) -> SongId {
    s.parse().expect("song id")
}

fn aid(s: &str) -> ArrangementId {
    s.parse().expect("arrangement id")
}

#[test]
fn create_song_records_outbox_and_undo_and_can_be_undone() {
    let e = env();
    let before = e.lib.summary(e.band).expect("summary");
    let created = e
        .lib
        .create_song(
            e.band,
            &SongInput {
                artist: Some("Synthetic Artist".into()),
                key: Some("F#m".into()),
                bpm: Some("92.5".into()),
                time_signature: Some("6/8".into()),
                duration_s: Some(215),
                tags: vec!["Rock".into()],
                ..input("Brand New Song")
            },
            "Standard",
        )
        .expect("create");
    let song = &created.value;
    assert_eq!(song.title, "Brand New Song");
    assert_eq!(song.key.as_deref(), Some("F#m"));
    assert_eq!(song.bpm.as_deref(), Some("92.5"));
    assert_eq!(song.arrangements.len(), 1);
    let arr = &song.arrangements[0];
    assert!(arr.is_default);
    assert_eq!(arr.name, "Standard");
    assert_eq!(arr.page_count, 0);
    assert_eq!(
        e.lib.song_detail(e.band, sid(&song.id)).expect("detail"),
        *song
    );
    let after = e.lib.summary(e.band).expect("summary");
    assert_eq!(after.songs, before.songs + 1);
    assert_eq!(after.arrangements, before.arrangements + 1);

    let undo = created.undo.expect("undo entry");
    assert_eq!(undo.action, EditAction::CreateSong);
    assert_eq!(undo.song_title.as_deref(), Some("Brand New Song"));
    assert_eq!(e.lib.undo_history(e.band, 10).expect("history")[0], undo);
    assert_eq!(
        pending(&e.lib, e.band),
        vec![
            ("arrangement".into(), arr.id.clone(), "upsert".into()),
            ("song".into(), song.id.clone(), "upsert".into()),
        ]
    );

    let undone = e.lib.undo(e.band, undo.id).expect("undo");
    assert_eq!(undone, undo);
    assert!(matches!(
        e.lib.song_detail(e.band, sid(&song.id)),
        Err(LibraryError::NotFound(_))
    ));
    assert_eq!(e.lib.summary(e.band).expect("summary"), before);
    assert!(e.lib.undo_history(e.band, 10).expect("history").is_empty());
    // The outbox now says "delete" (the records may have been exported meanwhile).
    assert_eq!(
        pending(&e.lib, e.band),
        vec![
            ("arrangement".into(), arr.id.clone(), "delete".into()),
            ("song".into(), song.id.clone(), "delete".into()),
        ]
    );
    // An undone entry is gone.
    assert!(matches!(
        e.lib.undo(e.band, undo.id),
        Err(LibraryError::NotFound(_))
    ));
}

#[test]
fn invalid_input_is_reported_per_field_and_writes_nothing() {
    let e = env();
    let before = e.lib.summary(e.band).expect("summary");
    let err = e
        .lib
        .create_song(
            e.band,
            &SongInput {
                title: "  ".into(),
                duration_s: Some(0),
                key: Some("X".into()),
                bpm: Some("500".into()),
                time_signature: Some("4/5".into()),
                tags: vec!["Rock".into(), "rock".into()],
                default_arrangement_id: Some("whatever".into()),
                ..SongInput::default()
            },
            "",
        )
        .expect_err("invalid");
    let LibraryError::Invalid(fields) = &err else {
        panic!("{err:?}");
    };
    assert_eq!(err.code(), "invalid_input");
    let found: BTreeSet<(&str, &str)> = fields.iter().map(|f| (f.field.as_str(), f.code)).collect();
    for expected in [
        ("title", "empty"),
        ("durationS", "out_of_range"),
        ("key", "unparsable"),
        ("bpm", "unparsable"),
        ("timeSignature", "unparsable"),
        ("tags[1]", "duplicate"),
        ("defaultArrangementId", "not_allowed"),
        ("arrangementName", "empty"),
    ] {
        assert!(
            found.contains(&expected),
            "{expected:?} missing in {found:?}"
        );
    }
    assert_eq!(e.lib.summary(e.band).expect("summary"), before);
    assert!(e.lib.undo_history(e.band, 10).expect("history").is_empty());
    assert!(e.lib.pending_changes(e.band).expect("pending").is_empty());

    // Blank optional texts count as unknown; German notation reads H as B natural.
    let created = e
        .lib
        .create_song(
            e.band,
            &SongInput {
                key: Some("Hm".into()),
                key_notation: KeyInputNotation::German,
                bpm: Some("  ".into()),
                ..input("German key")
            },
            "Standard",
        )
        .expect("create");
    assert_eq!(created.value.key.as_deref(), Some("Bm"));
    assert_eq!(created.value.bpm, None);
}

#[test]
fn update_needs_the_current_revision_and_keeps_extra_metadata() {
    let e = env();
    let loaded = e.lib.song_detail(e.band, e.free).expect("detail");
    assert_eq!(loaded.extra.get("capo").map(String::as_str), Some("2"));

    // Saving unchanged input changes nothing and creates no undo entry.
    let same = e
        .lib
        .update_song(e.band, e.free, &loaded.revision, &input_of(&loaded))
        .expect("no-op");
    assert!(same.undo.is_none());
    assert_eq!(same.value, loaded);
    assert!(e.lib.pending_changes(e.band).expect("pending").is_empty());

    let edited = e
        .lib
        .update_song(
            e.band,
            e.free,
            &loaded.revision,
            &SongInput {
                notes: Some("Edited notes".into()),
                bpm: Some("128".into()),
                ..input_of(&loaded)
            },
        )
        .expect("update");
    assert_eq!(edited.value.notes.as_deref(), Some("Edited notes"));
    assert_eq!(edited.value.bpm.as_deref(), Some("128"));
    assert_eq!(edited.value.extra, loaded.extra, "extra metadata kept");
    assert_ne!(edited.value.revision, loaded.revision);
    assert_eq!(
        edited.undo.as_ref().map(|u| u.action),
        Some(EditAction::UpdateSong)
    );
    assert_eq!(
        pending(&e.lib, e.band),
        vec![("song".into(), e.free.to_string(), "upsert".into())]
    );

    // A second form still holding the old revision cannot overwrite the edit.
    let err = e
        .lib
        .update_song(e.band, e.free, &loaded.revision, &input("Overwrite"))
        .expect_err("stale");
    assert!(matches!(err, LibraryError::StaleRecord(_)), "{err:?}");
    assert_eq!(err.code(), "stale_record");
    let err = e
        .lib
        .delete_song(e.band, e.free, &loaded.revision)
        .expect_err("stale delete");
    assert!(matches!(err, LibraryError::StaleRecord(_)), "{err:?}");
    assert_eq!(
        e.lib.song_detail(e.band, e.free).expect("detail"),
        edited.value
    );

    // The default arrangement can only be one of the song's own.
    let other_song = e
        .lib
        .list_songs(e.band, None)
        .expect("songs")
        .into_iter()
        .find(|s| s.id != e.free.to_string())
        .expect("another song");
    let foreign = e
        .lib
        .song_detail(e.band, sid(&other_song.id))
        .expect("other")
        .default_arrangement_id;
    let err = e
        .lib
        .update_song(
            e.band,
            e.free,
            &edited.value.revision,
            &SongInput {
                default_arrangement_id: Some(foreign),
                ..input_of(&edited.value)
            },
        )
        .expect_err("foreign arrangement");
    let LibraryError::Invalid(fields) = err else {
        panic!("{err:?}");
    };
    assert_eq!(fields[0].field, "defaultArrangementId");
}

#[test]
fn undo_applies_only_while_the_records_are_unchanged() {
    let e = env();
    let original = e.lib.song_detail(e.band, e.free).expect("detail");
    let first = e
        .lib
        .update_song(e.band, e.free, &original.revision, &input("First title"))
        .expect("first");
    let second = e
        .lib
        .update_song(
            e.band,
            e.free,
            &first.value.revision,
            &input("Second title"),
        )
        .expect("second");
    let (u1, u2) = (first.undo.expect("u1"), second.undo.expect("u2"));
    assert_eq!(
        e.lib
            .undo_history(e.band, 10)
            .expect("history")
            .iter()
            .map(|u| u.id)
            .collect::<Vec<_>>(),
        vec![u2.id, u1.id]
    );

    // The older step cannot be undone over the newer one.
    let err = e.lib.undo(e.band, u1.id).expect_err("newer change");
    assert!(matches!(err, LibraryError::UndoNotPossible(_)), "{err:?}");
    assert_eq!(err.code(), "undo_not_possible");
    assert_eq!(
        e.lib.song_detail(e.band, e.free).expect("detail").title,
        "Second title"
    );

    e.lib.undo(e.band, u2.id).expect("undo second");
    assert_eq!(
        e.lib.song_detail(e.band, e.free).expect("detail").title,
        "First title"
    );
    e.lib.undo(e.band, u1.id).expect("undo first");
    let restored = e.lib.song_detail(e.band, e.free).expect("detail");
    assert_eq!(restored, original, "same content, same revision");
}

/// Entries of `song` per set, in set order: `(set ID, entry IDs)`.
fn entries_of(lib: &Library, band: BandId, song: SongId) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    for row in lib.set_list(band).expect("sets") {
        let set = lib
            .set_detail(band, row.id.parse().expect("set id"))
            .expect("set");
        let ids: Vec<String> = set
            .entries
            .iter()
            .filter(|x| x.song_id == song.to_string())
            .map(|x| x.id.clone())
            .collect();
        if !ids.is_empty() {
            out.push((set.id, ids));
        }
    }
    out.sort();
    out
}

/// Every set with its full entry order.
fn all_entries(lib: &Library, band: BandId) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<_> = lib
        .set_list(band)
        .expect("sets")
        .into_iter()
        .map(|row| {
            let set = lib
                .set_detail(band, row.id.parse().expect("set id"))
                .expect("set");
            (set.id, set.entries.into_iter().map(|x| x.id).collect())
        })
        .collect();
    out.sort();
    out
}

#[test]
fn deleting_a_song_used_in_sets_removes_its_entries_and_undo_puts_them_back() {
    // Owner decision (ADR-0017, from M3.4a): no refusal; the usage names the sets and shows
    // for the confirmation, one undo step restores the song and its entries.
    let e = env();
    let band_data = small_band();
    let used = band_data.landmarks.repeated_song.expect("repeated song");
    let usage = e.lib.song_usage(e.band, used).expect("usage");
    assert!(!usage.blocks_delete(), "{usage:?}");
    assert!(usage.sets.len() >= 2, "{usage:?}");
    let expected_sets: BTreeSet<String> = band_data
        .data
        .library
        .sets
        .iter()
        .filter(|s| s.entries.iter().any(|x| x.song_id == used))
        .map(|s| s.id.to_string())
        .collect();
    assert_eq!(
        usage
            .sets
            .iter()
            .map(|s| s.id.clone())
            .collect::<BTreeSet<_>>(),
        expected_sets
    );
    let expected_entries: usize = band_data
        .data
        .library
        .sets
        .iter()
        .flat_map(|s| &s.entries)
        .filter(|x| x.song_id == used)
        .count();
    assert_eq!(usage.set_entries, expected_entries);
    assert!(!usage.shows.is_empty());

    let sets_before = all_entries(&e.lib, e.band);
    let detail_before = e.lib.song_detail(e.band, used).expect("detail");
    let entry = e
        .lib
        .delete_song(e.band, used, &detail_before.revision)
        .expect("delete");
    assert_eq!(entry.action, EditAction::DeleteSong);
    assert!(entries_of(&e.lib, e.band, used).is_empty());
    assert!(matches!(
        e.lib.song_detail(e.band, used),
        Err(LibraryError::NotFound(_))
    ));
    // The changed sets are in the outbox with the deleted records.
    let rows = pending(&e.lib, e.band);
    for set in &expected_sets {
        assert!(
            rows.contains(&("set".into(), set.clone(), "upsert".into())),
            "{rows:?}"
        );
    }
    assert!(rows.contains(&("song".into(), used.to_string(), "delete".into())));
    assert_eq!(e.lib.deleted_items(e.band).expect("trash")[0], entry);

    e.lib.undo(e.band, entry.id).expect("restore");
    assert_eq!(
        all_entries(&e.lib, e.band),
        sets_before,
        "entries at their positions"
    );
    assert_eq!(
        e.lib.song_detail(e.band, used).expect("detail"),
        detail_before
    );
    assert!(e.lib.deleted_items(e.band).expect("trash").is_empty());
}

#[test]
fn restoring_a_song_keeps_later_set_edits() {
    let e = env();
    let used = small_band().landmarks.repeated_song.expect("repeated song");
    let (set_id, _) = entries_of(&e.lib, e.band, used)
        .into_iter()
        .next()
        .expect("a set");
    let set_id = set_id.parse().expect("set id");
    let before = e.lib.set_detail(e.band, set_id).expect("set");
    let revision = e.lib.song_detail(e.band, used).expect("detail").revision;
    let entry = e.lib.delete_song(e.band, used, &revision).expect("delete");

    // Meanwhile the set is edited: the free song is added at the front.
    let after_delete = e.lib.set_detail(e.band, set_id).expect("set");
    let added = e
        .lib
        .add_set_entry(
            e.band,
            set_id,
            &after_delete.revision,
            e.free,
            &cs_app::sets::SetEntryInput::default(),
            Some(0),
        )
        .expect("add");
    let new_entry = added.value.entries[0].id.clone();

    e.lib.undo(e.band, entry.id).expect("restore");
    let restored = e.lib.set_detail(e.band, set_id).expect("set");
    let mut expected: Vec<String> = before.entries.iter().map(|x| x.id.clone()).collect();
    // The new entry stays; it preceded nothing that was removed, so the old order follows it,
    // unless the old first entry was a removed one (then it goes back to the very front).
    let first_removed = before.entries[0].song_id == used.to_string();
    if first_removed {
        let n = before
            .entries
            .iter()
            .take_while(|x| x.song_id == used.to_string())
            .count();
        expected.insert(n, new_entry);
    } else {
        expected.insert(0, new_entry);
    }
    assert_eq!(
        restored
            .entries
            .iter()
            .map(|x| x.id.clone())
            .collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn deleting_a_song_moves_everything_to_the_trash_and_undo_restores_it() {
    let e = env();
    let before_summary = e.lib.summary(e.band).expect("summary");
    let before = e.lib.song_detail(e.band, e.free).expect("detail");
    let usage = e.lib.song_usage(e.band, e.free).expect("usage");
    assert!(!usage.blocks_delete(), "{usage:?}");
    assert!(usage.pages > 0 && usage.personal_contents > 0, "{usage:?}");

    let entry = e
        .lib
        .delete_song(e.band, e.free, &before.revision)
        .expect("delete");
    assert_eq!(entry.action, EditAction::DeleteSong);
    assert_eq!(entry.song_title.as_deref(), Some(before.title.as_str()));
    assert!(matches!(
        e.lib.song_detail(e.band, e.free),
        Err(LibraryError::NotFound(_))
    ));
    let after = e.lib.summary(e.band).expect("summary");
    assert_eq!(after.songs, before_summary.songs - 1);
    assert_eq!(
        after.arrangements,
        before_summary.arrangements - usage.arrangements
    );
    assert_eq!(after.pages, before_summary.pages - usage.pages);
    assert_eq!(
        e.lib.deleted_items(e.band).expect("trash"),
        vec![entry.clone()]
    );

    // Outbox: one delete per record of the song.
    let rows = pending(&e.lib, e.band);
    assert!(rows.iter().all(|(_, _, c)| c == "delete"), "{rows:?}");
    let count = |t: &str| rows.iter().filter(|(k, _, _)| k == t).count();
    assert_eq!(count("song"), 1);
    assert_eq!(count("arrangement"), usage.arrangements);
    assert_eq!(count("page"), usage.pages);
    assert_eq!(count("personal_content"), usage.personal_contents);

    // Restore (undo) brings back the same records with the same IDs.
    e.lib.undo(e.band, entry.id).expect("restore");
    assert_eq!(e.lib.song_detail(e.band, e.free).expect("detail"), before);
    assert_eq!(e.lib.summary(e.band).expect("summary"), before_summary);
    assert!(e.lib.deleted_items(e.band).expect("trash").is_empty());
    assert!(
        pending(&e.lib, e.band)
            .iter()
            .all(|(_, _, c)| c == "upsert")
    );
}

#[test]
fn a_trash_item_whose_ids_came_back_is_not_restored_and_can_be_purged() {
    let e = env();
    let rev = e.lib.song_detail(e.band, e.free).expect("detail").revision;
    let entry = e.lib.delete_song(e.band, e.free, &rev).expect("delete");
    // Importing the band folder again brings the song back (new for the library).
    e.lib.import_repository(&e.repo).expect("re-import");
    let back = e
        .lib
        .song_detail(e.band, e.free)
        .expect("back from the folder");

    let err = e.lib.undo(e.band, entry.id).expect_err("ids taken");
    assert!(matches!(err, LibraryError::UndoNotPossible(_)), "{err:?}");
    assert_eq!(e.lib.song_detail(e.band, e.free).expect("detail"), back);
    assert_eq!(
        e.lib.deleted_items(e.band).expect("trash"),
        vec![entry.clone()]
    );

    // Only trash items can be purged.
    let update = e
        .lib
        .update_song(e.band, e.free, &back.revision, &input("Renamed"))
        .expect("update")
        .undo
        .expect("undo");
    assert!(matches!(
        e.lib.purge_deleted(e.band, update.id),
        Err(LibraryError::InvalidArgument(_))
    ));
    e.lib.purge_deleted(e.band, entry.id).expect("purge");
    assert!(e.lib.deleted_items(e.band).expect("trash").is_empty());
    assert!(matches!(
        e.lib.undo(e.band, entry.id),
        Err(LibraryError::NotFound(_))
    ));
}

#[test]
fn arrangements_can_be_created_renamed_duplicated_and_deleted() {
    let e = env();
    let song = e.lib.song_detail(e.band, e.free).expect("detail");
    let default = song.arrangements[0].clone();
    assert!(default.is_default);

    // Create.
    let acoustic = e
        .lib
        .create_arrangement(e.band, e.free, &arrangement("Acoustic"))
        .expect("create");
    assert_eq!(acoustic.value.page_count, 0);
    assert!(!acoustic.value.is_default);
    assert_eq!(
        acoustic
            .undo
            .as_ref()
            .map(|u| (u.action, u.arrangement_name.clone())),
        Some((EditAction::CreateArrangement, Some("Acoustic".into())))
    );

    // Rename with overrides; the old revision is refused afterwards.
    let renamed = e
        .lib
        .update_arrangement(
            e.band,
            aid(&acoustic.value.id),
            &acoustic.value.revision,
            &ArrangementInput {
                key_override: Some("Bb".into()),
                bpm_override: Some("100".into()),
                notes: Some("Unplugged".into()),
                ..arrangement("Acoustic (short)")
            },
        )
        .expect("rename");
    assert_eq!(renamed.value.name, "Acoustic (short)");
    assert_eq!(renamed.value.key_override.as_deref(), Some("Bb"));
    assert!(matches!(
        e.lib.update_arrangement(
            e.band,
            aid(&acoustic.value.id),
            &acoustic.value.revision,
            &arrangement("Again")
        ),
        Err(LibraryError::StaleRecord(_))
    ));
    let err = e
        .lib
        .update_arrangement(
            e.band,
            aid(&acoustic.value.id),
            &renamed.value.revision,
            &arrangement(""),
        )
        .expect_err("empty name");
    assert!(
        matches!(err, LibraryError::Invalid(ref f) if f[0].field == "name"),
        "{err:?}"
    );

    // Duplicate the default arrangement: pages are copied with new IDs.
    let summary = e.lib.summary(e.band).expect("summary");
    let copy = e
        .lib
        .duplicate_arrangement(e.band, aid(&default.id), "Live")
        .expect("duplicate");
    assert_eq!(copy.value.page_count, default.page_count);
    assert_ne!(copy.value.id, default.id);
    let after_copy = e.lib.summary(e.band).expect("summary");
    assert_eq!(after_copy.pages, summary.pages + default.page_count);
    assert_eq!(after_copy.arrangements, summary.arrangements + 1);
    let unchanged = e.lib.song_detail(e.band, e.free).expect("detail");
    assert_eq!(
        unchanged
            .arrangements
            .iter()
            .find(|a| a.id == default.id)
            .expect("default"),
        &default,
        "the source is unchanged"
    );

    // The default arrangement cannot be deleted; choosing another default allows it.
    let err = e
        .lib
        .delete_arrangement(e.band, aid(&default.id), &default.revision)
        .expect_err("default");
    assert!(
        matches!(&err, LibraryError::InUse { usage, .. } if usage.is_default_arrangement),
        "{err:?}"
    );
    let switched = e
        .lib
        .update_song(
            e.band,
            e.free,
            &unchanged.revision,
            &SongInput {
                default_arrangement_id: Some(copy.value.id.clone()),
                ..input_of(&unchanged)
            },
        )
        .expect("switch default");
    assert_eq!(switched.value.arrangements[0].id, copy.value.id);
    let usage = e
        .lib
        .arrangement_usage(e.band, aid(&default.id))
        .expect("usage");
    assert!(!usage.blocks_delete(), "{usage:?}");
    let deleted = e
        .lib
        .delete_arrangement(e.band, aid(&default.id), &default.revision)
        .expect("delete");
    assert_eq!(deleted.action, EditAction::DeleteArrangement);
    assert_eq!(
        e.lib.deleted_items(e.band).expect("trash"),
        vec![deleted.clone()]
    );
    assert_eq!(
        e.lib.summary(e.band).expect("summary").pages,
        after_copy.pages - default.page_count
    );

    // Restore it.
    e.lib.undo(e.band, deleted.id).expect("restore");
    let restored = e.lib.song_detail(e.band, e.free).expect("detail");
    let back = restored
        .arrangements
        .iter()
        .find(|a| a.id == default.id)
        .expect("restored");
    assert_eq!(back.page_count, default.page_count);
    assert!(!back.is_default);
}

#[test]
fn deleting_an_arrangement_chosen_by_set_entries_removes_them_and_undo_restores_them() {
    let e = env();
    let band_data = small_band();
    let lib = &band_data.data.library;
    let (song, chosen) = lib
        .sets
        .iter()
        .flat_map(|s| &s.entries)
        .find_map(|x| {
            let a = x.arrangement_id?;
            let song = lib.songs.iter().find(|s| s.id == x.song_id)?;
            (song.default_arrangement_id != a).then_some((song.id, a))
        })
        .expect("a set entry choosing a non-default arrangement");
    let revision = e
        .lib
        .song_detail(e.band, song)
        .expect("detail")
        .arrangements
        .into_iter()
        .find(|a| a.id == chosen.to_string())
        .expect("arrangement")
        .revision;
    let usage = e.lib.arrangement_usage(e.band, chosen).expect("usage");
    assert!(!usage.sets.is_empty());
    assert!(usage.set_entries > 0);
    assert!(!usage.blocks_delete(), "{usage:?}");
    let sets_before = all_entries(&e.lib, e.band);
    let choosing = |lib: &Library| -> usize {
        lib.set_list(e.band)
            .expect("sets")
            .iter()
            .map(|row| {
                lib.set_detail(e.band, row.id.parse().expect("id"))
                    .expect("set")
                    .entries
                    .iter()
                    .filter(|x| x.arrangement_id == chosen.to_string() && !x.follows_default)
                    .count()
            })
            .sum()
    };
    assert_eq!(choosing(&e.lib), usage.set_entries);

    let entry = e
        .lib
        .delete_arrangement(e.band, chosen, &revision)
        .expect("delete");
    assert_eq!(entry.action, EditAction::DeleteArrangement);
    assert_eq!(choosing(&e.lib), 0);
    // Entries of the song following its default arrangement stay.
    assert!(
        all_entries(&e.lib, e.band)
            .iter()
            .map(|(_, ids)| ids.len())
            .sum::<usize>()
            == sets_before.iter().map(|(_, ids)| ids.len()).sum::<usize>() - usage.set_entries
    );

    e.lib.undo(e.band, entry.id).expect("restore");
    assert_eq!(all_entries(&e.lib, e.band), sets_before);
    assert_eq!(choosing(&e.lib), usage.set_entries);
}

#[test]
fn a_failed_undo_rolls_back_everything_it_wrote() {
    let e = env();
    let song = e.lib.song_detail(e.band, e.free).expect("detail");
    let old_default = song.arrangements[0].clone();
    // New default B, then delete the old default A.
    let b = e
        .lib
        .duplicate_arrangement(e.band, aid(&old_default.id), "B")
        .expect("b")
        .value;
    let switched = e
        .lib
        .update_song(
            e.band,
            e.free,
            &song.revision,
            &SongInput {
                default_arrangement_id: Some(b.id.clone()),
                ..input_of(&song)
            },
        )
        .expect("switch");
    let switch_entry = switched.undo.expect("undo");
    e.lib
        .delete_arrangement(e.band, aid(&old_default.id), &old_default.revision)
        .expect("delete a");
    let detail_before = e.lib.song_detail(e.band, e.free).expect("detail");
    let pending_before = e.lib.pending_changes(e.band).expect("pending");
    let history_before = e.lib.undo_history(e.band, 10).expect("history");

    // Undoing the switch would make the deleted A the default again: the song row is
    // written, then the commit fails on the dangling reference and everything rolls back.
    let err = e.lib.undo(e.band, switch_entry.id).expect_err("dangling");
    assert!(matches!(err, LibraryError::UndoNotPossible(_)), "{err:?}");
    assert_eq!(
        e.lib.song_detail(e.band, e.free).expect("detail"),
        detail_before
    );
    assert_eq!(
        e.lib.pending_changes(e.band).expect("pending"),
        pending_before
    );
    assert_eq!(
        e.lib.undo_history(e.band, 10).expect("history"),
        history_before
    );
}

#[test]
fn undoing_a_song_creation_never_drops_arrangements_added_later() {
    let e = env();
    let created = e
        .lib
        .create_song(e.band, &input("Grows"), "Standard")
        .expect("create");
    let song = sid(&created.value.id);
    e.lib
        .create_arrangement(e.band, song, &arrangement("Extra"))
        .expect("extra");
    let err = e
        .lib
        .undo(e.band, created.undo.expect("undo").id)
        .expect_err("extra arrangement");
    assert!(matches!(err, LibraryError::UndoNotPossible(_)), "{err:?}");
    assert_eq!(
        e.lib
            .song_detail(e.band, song)
            .expect("kept")
            .arrangements
            .len(),
        2
    );
}

#[test]
fn old_undo_steps_are_pruned_but_the_trash_is_kept() {
    let e = env();
    let created = e
        .lib
        .create_song(e.band, &input("Disposable"), "Standard")
        .expect("create");
    let entry = e
        .lib
        .delete_song(e.band, sid(&created.value.id), &created.value.revision)
        .expect("delete");
    let mut detail = e.lib.song_detail(e.band, e.free).expect("detail");
    for i in 0..=MAX_UNDO_STEPS {
        detail = e
            .lib
            .update_song(
                e.band,
                e.free,
                &detail.revision,
                &input(&format!("Title {i}")),
            )
            .expect("update")
            .value;
    }
    let history = e.lib.undo_history(e.band, usize::MAX).expect("history");
    assert_eq!(
        history.len(),
        MAX_UNDO_STEPS + 1,
        "100 steps + the trash item"
    );
    assert_eq!(history.last(), Some(&entry));
    assert_eq!(e.lib.deleted_items(e.band).expect("trash"), vec![entry]);
}

#[test]
fn edits_are_scoped_to_their_band() {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec {
        seed: 1,
        profile: Profile::TwoBands,
    })
    .expect("fixture");
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    let mut bands = Vec::new();
    for (i, b) in fixture.bands.iter().enumerate() {
        let repo = tmp.path().join(format!("repo-{i}"));
        b.write_repo(&repo).expect("repo");
        lib.import_repository(&repo).expect("import");
        clear_outbox(&lib, b.data.library.band.id);
        bands.push(b.data.library.band.id);
    }
    let (a, b) = (bands[0], bands[1]);
    let summary_b = lib.summary(b).expect("summary b");
    let created = lib
        .create_song(a, &input("Band A only"), "Standard")
        .expect("create");
    let song = sid(&created.value.id);
    let arr = aid(&created.value.arrangements[0].id);
    let rev = created.value.revision.clone();
    let undo = created.undo.expect("undo").id;

    let not_found = |r: Result<(), LibraryError>| {
        assert!(matches!(r, Err(LibraryError::NotFound(_))), "{r:?}");
    };
    not_found(lib.song_detail(b, song).map(drop));
    not_found(lib.song_usage(b, song).map(drop));
    not_found(lib.update_song(b, song, &rev, &input("Hijack")).map(drop));
    not_found(lib.delete_song(b, song, &rev).map(drop));
    not_found(lib.create_arrangement(b, song, &arrangement("X")).map(drop));
    not_found(lib.duplicate_arrangement(b, arr, "X").map(drop));
    not_found(lib.arrangement_usage(b, arr).map(drop));
    not_found(lib.undo(b, undo).map(drop));
    not_found(lib.purge_deleted(b, undo));
    assert!(lib.undo_history(b, 10).expect("history b").is_empty());
    assert!(lib.pending_changes(b).expect("pending b").is_empty());
    assert_eq!(lib.undo_history(a, 10).expect("history a").len(), 1);

    let unknown: BandId = "0193c3f0-0000-7000-8000-0000000000ff".parse().expect("id");
    assert!(matches!(
        lib.create_song(unknown, &input("Nowhere"), "Standard"),
        Err(LibraryError::UnknownBand(_))
    ));
    assert!(matches!(
        lib.pending_changes(unknown),
        Err(LibraryError::UnknownBand(_))
    ));
    // Band B's data is untouched.
    assert_eq!(lib.summary(b).expect("summary b"), summary_b);
}

#[test]
fn band_key_notation_is_a_band_edit_with_revision_outbox_and_undo() {
    let e = env();
    let original = e.lib.band_settings(e.band).expect("settings");
    assert_eq!(original.key_notation, KeyNotation::English);
    assert_eq!(original.band_id, e.band.to_string());
    let entry = |lib: &Library| {
        lib.list_bands()
            .expect("bands")
            .into_iter()
            .find(|b| b.id == e.band.to_string())
            .expect("band entry")
    };
    assert_eq!(entry(&e.lib).key_notation, KeyNotation::English);

    // Same value: nothing written, no undo entry.
    let same = e
        .lib
        .set_band_key_notation(e.band, &original.revision, KeyNotation::English)
        .expect("same");
    assert!(same.undo.is_none());
    assert_eq!(same.value, original);
    assert!(pending(&e.lib, e.band).is_empty());

    let changed = e
        .lib
        .set_band_key_notation(e.band, &original.revision, KeyNotation::German)
        .expect("german");
    assert_eq!(changed.value.key_notation, KeyNotation::German);
    assert_ne!(changed.value.revision, original.revision);
    let undo = changed.undo.expect("undo entry");
    assert_eq!(undo.action, EditAction::UpdateBandSettings);
    assert_eq!(undo.band_name.as_deref(), Some(original.name.as_str()));
    assert_eq!(undo.song_id, None);
    assert_eq!(undo.song_title, None);
    assert_eq!(
        e.lib.band_settings(e.band).expect("settings"),
        changed.value
    );
    assert_eq!(entry(&e.lib).key_notation, KeyNotation::German);
    assert_eq!(
        pending(&e.lib, e.band),
        vec![("band".into(), e.band.to_string(), "upsert".into())]
    );
    let json = serde_json::to_value(&undo).expect("json");
    assert_eq!(json["action"], "update_band_settings");
    assert_eq!(json["bandName"], original.name.as_str());
    assert!(json["songId"].is_null());

    // The old revision is stale now; nothing is overwritten.
    let err = e
        .lib
        .set_band_key_notation(e.band, &original.revision, KeyNotation::English)
        .expect_err("stale");
    assert!(matches!(err, LibraryError::StaleRecord(_)), "{err:?}");
    assert_eq!(
        e.lib.band_settings(e.band).expect("settings").key_notation,
        KeyNotation::German
    );

    // A later change blocks undoing the earlier one; undo newest first restores the original.
    let back = e
        .lib
        .set_band_key_notation(e.band, &changed.value.revision, KeyNotation::English)
        .expect("back");
    let err = e.lib.undo(e.band, undo.id).expect_err("newer change");
    assert!(matches!(err, LibraryError::UndoNotPossible(_)), "{err:?}");
    e.lib
        .undo(e.band, back.undo.expect("undo back").id)
        .expect("undo back");
    let restored = e.lib.undo(e.band, undo.id).expect("undo german");
    assert_eq!(restored.action, EditAction::UpdateBandSettings);
    assert_eq!(e.lib.band_settings(e.band).expect("settings"), original);
    assert!(e.lib.undo_history(e.band, 10).expect("history").is_empty());
    assert_eq!(
        pending(&e.lib, e.band),
        vec![("band".into(), e.band.to_string(), "upsert".into())]
    );

    // Unknown band.
    let unknown: BandId = "0193c3f0-0000-7000-8000-0000000000ff".parse().expect("id");
    assert!(matches!(
        e.lib.band_settings(unknown),
        Err(LibraryError::UnknownBand(_))
    ));
    assert!(matches!(
        e.lib
            .set_band_key_notation(unknown, &original.revision, KeyNotation::German),
        Err(LibraryError::UnknownBand(_))
    ));
}

#[test]
fn band_settings_edits_survive_reopening_and_keep_the_other_settings() {
    let e = env();
    let before = e.lib.band_settings(e.band).expect("settings");
    e.lib
        .set_band_key_notation(e.band, &before.revision, KeyNotation::German)
        .expect("german");
    let Env {
        _tmp, lib, band, ..
    } = e;
    let data = lib.data_dir().to_path_buf();
    lib.close().expect("close");
    let lib = Library::open(&data).expect("reopen");
    let after = lib.band_settings(band).expect("settings");
    assert_eq!(after.key_notation, KeyNotation::German);
    assert_eq!((after.name, after.locale), (before.name, before.locale));
    assert_eq!(lib.undo_history(band, 10).expect("history").len(), 1);
}

#[test]
fn band_settings_carry_the_band_voice_palette_in_the_contract_shape() {
    let e = env();
    // The generator is deterministic: the same fixture band as the one `env` imported.
    let expected = small_band().data.library.band.settings.voice_palette;
    assert!(!expected.is_empty());
    let settings = e.lib.band_settings(e.band).expect("settings");
    assert_eq!(settings.voice_palette, expected);

    let json = serde_json::to_value(&settings).expect("json");
    let palette = json["voicePalette"].as_array().expect("voicePalette array");
    assert_eq!(palette.len(), expected.len());
    for (v, want) in palette.iter().zip(&expected) {
        let keys: BTreeSet<&str> = v
            .as_object()
            .expect("voice")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, BTreeSet::from(["id", "name", "color"]));
        assert_eq!(v["id"], want.id.to_string());
        assert_eq!(v["name"], want.name);
        assert_eq!(v["color"], want.color.to_string());
    }
    // Legacy default palette first entry: white, `#RRGGBB` upper-case hex.
    assert_eq!(palette[0]["color"], "#FFFFFF");

    // A key notation change keeps the palette.
    let changed = e
        .lib
        .set_band_key_notation(e.band, &settings.revision, KeyNotation::German)
        .expect("german");
    assert_eq!(changed.value.voice_palette, expected);
}

#[test]
fn page_ids_from_the_ui_are_parsed_or_refused() {
    let id = "0193c3f0-0000-7000-8000-0000000000aa";
    let parsed = cs_app::library::parse_page_id(id).expect("page id");
    let typed: cs_app::pages::PageId = parsed;
    assert_eq!(typed.to_string(), id);
    for bad in ["", "x", "../x", "0193C3F0-0000-7000-8000-0000000000AA "] {
        let err = cs_app::library::parse_page_id(bad).expect_err(bad);
        assert!(
            matches!(err, LibraryError::InvalidArgument(_)),
            "{bad}: {err:?}"
        );
        assert_eq!(err.code(), "invalid_argument");
    }
}

#[test]
fn a_voice_is_renamed_as_a_band_edit_with_revision_outbox_and_undo() {
    let e = env();
    let original = e.lib.band_settings(e.band).expect("settings");
    let voice = parse_voice_id("voice-2").expect("voice id");
    let index = original
        .voice_palette
        .iter()
        .position(|v| v.id == voice)
        .expect("voice-2 in the fixture palette");

    // Same name (after trimming): nothing written, no undo entry.
    let same_name = format!("  {}  ", original.voice_palette[index].name);
    let same = e
        .lib
        .rename_voice(e.band, &original.revision, &voice, &same_name)
        .expect("same");
    assert!(same.undo.is_none());
    assert_eq!(same.value, original);
    assert!(pending(&e.lib, e.band).is_empty());

    let renamed = e
        .lib
        .rename_voice(e.band, &original.revision, &voice, "  Lead vocals ")
        .expect("rename");
    // Only that voice's name changed; IDs, colours, order and the other settings stay.
    let mut want = original.voice_palette.clone();
    want[index].name = "Lead vocals".into();
    assert_eq!(renamed.value.voice_palette, want);
    assert_eq!(
        (
            &renamed.value.name,
            renamed.value.locale,
            renamed.value.key_notation
        ),
        (&original.name, original.locale, original.key_notation)
    );
    assert_ne!(renamed.value.revision, original.revision);
    assert_eq!(
        e.lib.band_settings(e.band).expect("settings"),
        renamed.value
    );
    let undo = renamed.undo.expect("undo entry");
    assert_eq!(undo.action, EditAction::UpdateBandSettings);
    assert_eq!(
        pending(&e.lib, e.band),
        vec![("band".into(), e.band.to_string(), "upsert".into())]
    );
    let json = serde_json::to_value(&renamed.value).expect("json");
    assert_eq!(json["voicePalette"][index]["name"], "Lead vocals");
    assert_eq!(json["voicePalette"][index]["id"], "voice-2");

    // The old revision is stale; nothing is overwritten.
    let err = e
        .lib
        .rename_voice(e.band, &original.revision, &voice, "Other")
        .expect_err("stale");
    assert!(matches!(err, LibraryError::StaleRecord(_)), "{err:?}");
    assert_eq!(
        e.lib.band_settings(e.band).expect("settings"),
        renamed.value
    );

    // Undo restores the original palette.
    e.lib.undo(e.band, undo.id).expect("undo");
    assert_eq!(e.lib.band_settings(e.band).expect("settings"), original);
}

#[test]
fn voice_renames_are_validated_and_scoped_to_known_voices() {
    let e = env();
    let s = e.lib.band_settings(e.band).expect("settings");
    let voice = parse_voice_id("voice-1").expect("voice id");

    for blank in ["", "   ", "\t\n"] {
        let err = e
            .lib
            .rename_voice(e.band, &s.revision, &voice, blank)
            .expect_err("blank");
        let LibraryError::Invalid(fields) = &err else {
            panic!("{err:?}");
        };
        assert_eq!(fields.len(), 1, "{fields:?}");
        assert_eq!(
            (fields[0].field.as_str(), fields[0].code),
            ("name", "empty")
        );
        assert_eq!(err.code(), "invalid_input");
    }

    let missing = parse_voice_id("no-such-voice").expect("voice id");
    let err = e
        .lib
        .rename_voice(e.band, &s.revision, &missing, "Name")
        .expect_err("unknown voice");
    assert!(matches!(err, LibraryError::NotFound(_)), "{err:?}");
    for bad in ["", "Voice 1", "UPPER", &"a".repeat(33)] {
        let err = parse_voice_id(bad).expect_err(bad);
        assert_eq!(err.code(), "invalid_argument", "{bad}");
    }

    let unknown: BandId = "0193c3f0-0000-7000-8000-0000000000ff".parse().expect("id");
    assert!(matches!(
        e.lib.rename_voice(unknown, &s.revision, &voice, "Name"),
        Err(LibraryError::UnknownBand(_))
    ));

    // Nothing was written by any refusal.
    assert_eq!(e.lib.band_settings(e.band).expect("settings"), s);
    assert!(pending(&e.lib, e.band).is_empty());
    assert!(e.lib.undo_history(e.band, 10).expect("history").is_empty());
}

#[test]
fn voice_renames_stay_in_their_band() {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec {
        seed: 1,
        profile: Profile::TwoBands,
    })
    .expect("fixture");
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    let mut bands = Vec::new();
    for (i, b) in fixture.bands.iter().enumerate() {
        let repo = tmp.path().join(format!("repo-{i}"));
        b.write_repo(&repo).expect("repo");
        lib.import_repository(&repo).expect("import");
        clear_outbox(&lib, b.data.library.band.id);
        bands.push(b.data.library.band.id);
    }
    let (a, b) = (bands[0], bands[1]);
    let voice = parse_voice_id("voice-1").expect("voice id");
    let in_a = lib.band_settings(a).expect("a");
    let in_b = lib.band_settings(b).expect("b");

    // Band A's revision does not authorize an edit of band B.
    let err = lib
        .rename_voice(b, &in_a.revision, &voice, "Hijack")
        .expect_err("other band's revision");
    assert!(matches!(err, LibraryError::StaleRecord(_)), "{err:?}");

    let renamed = lib
        .rename_voice(a, &in_a.revision, &voice, "Band A voice")
        .expect("rename in a");
    assert_eq!(renamed.value.voice_palette[0].name, "Band A voice");
    assert_eq!(lib.band_settings(b).expect("b"), in_b);
    assert!(lib.pending_changes(b).expect("pending b").is_empty());
    assert!(lib.undo_history(b, 10).expect("history b").is_empty());
    let undo = renamed.undo.expect("undo").id;
    assert!(matches!(lib.undo(b, undo), Err(LibraryError::NotFound(_))));
}

/// Imports write the outbox (ADR-0019 §4.2); these tests start from an exported library.
fn clear_outbox(lib: &Library, band: cs_domain::id::BandId) {
    use cs_sync::LocalLibrary;
    lib.sync_target(band)
        .clear_outbox(i64::MAX)
        .expect("clear outbox");
}
