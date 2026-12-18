//! Repository behaviour: round trip, ack after commit, foreign keys, band isolation, deletes.

mod common;

use common::{Ids, id, library, normalized, save, temp_store};
use cs_domain::id::{ArrangementId, BandId, MemberId, PageId, SetId, ShowId, SongId};
use cs_domain::library::IntegrityErrorKind;
use cs_domain::page::Page;
use cs_domain::song::Song;
use cs_store::{RecordType, StoreError};
use rusqlite::Connection;

#[test]
fn save_then_load_returns_the_same_library() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    lib.validate_integrity().expect("fixture is valid");
    save(&store, &lib);
    let loaded = store
        .read(|r| r.load_library(ids.band))
        .expect("load library");
    assert_eq!(loaded, normalized(lib.clone()));
    loaded
        .validate_integrity()
        .expect("loaded library is valid");
    // Ordered children keep their order (not sorted by ID).
    let a20 = loaded
        .arrangements
        .iter()
        .find(|a| a.id == ids.n::<ArrangementId>(20))
        .expect("arrangement 20");
    assert_eq!(
        a20.page_ids,
        [12, 10, 11].map(|p| ids.n::<PageId>(p)).to_vec()
    );
    // Saving the same library again is an idempotent update.
    save(&store, &lib);
    assert_eq!(
        store.read(|r| r.load_library(ids.band)).expect("reload"),
        normalized(lib)
    );
}

#[test]
fn write_returns_only_after_commit() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("store.sqlite3");
    let store = cs_store::Store::open(&path).expect("open");
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    let band = lib.band.clone();
    store
        .write(move |w| w.upsert_band(&band))
        .expect("write band");
    // An independent connection (not from the store) sees the row as soon as write returned.
    let other = Connection::open(&path).expect("independent connection");
    let name: String = other
        .query_row(
            "SELECT name FROM bands WHERE id = ?1",
            [ids.band.to_string()],
            |r| r.get(0),
        )
        .expect("committed row visible");
    assert_eq!(name, lib.band.name);
    // And so does the store's read path.
    assert!(
        store
            .read(|r| r.get_band(ids.band))
            .expect("read")
            .is_some()
    );
}

#[test]
fn failed_or_panicking_write_is_rolled_back_and_the_writer_survives() {
    let (_dir, store) = temp_store();
    let lib = library(&Ids::new(1, 0x1000));
    let band = lib.band.clone();
    let err = store
        .write(move |w| {
            w.upsert_band(&band)?;
            Err::<(), _>(StoreError::WriterGone) // any error from the closure
        })
        .expect_err("closure error");
    assert!(matches!(err, StoreError::WriterGone));
    assert!(store.read(|r| r.list_bands()).expect("read").is_empty());

    let band = lib.band.clone();
    let err = store
        .write(move |w| -> cs_store::Result<()> {
            w.upsert_band(&band)?;
            panic!("synthetic panic inside a write");
        })
        .expect_err("panic is reported");
    assert!(matches!(err, StoreError::WriterPanicked));
    assert!(store.read(|r| r.list_bands()).expect("read").is_empty());

    // The writer thread is still alive.
    save(&store, &lib);
    assert_eq!(store.read(|r| r.list_bands()).expect("read").len(), 1);
}

#[test]
fn invalid_records_are_rejected_with_validation_errors() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let mut lib = library(&ids);
    save(&store, &lib);
    let mut song = lib.songs[0].clone();
    song.title = "  ".into();
    song.duration_s = Some(0);
    let band = ids.band;
    let err = store
        .write(move |w| w.upsert_song(band, &song))
        .expect_err("invalid");
    match err {
        StoreError::Validation(errs) => {
            let paths: Vec<_> = errs.iter().map(|e| e.path.as_str()).collect();
            assert_eq!(paths, ["song.title", "song.duration_s"]);
        }
        other => panic!("unexpected {other}"),
    }
    // save_library validates every record and prefixes the path.
    lib.sets[0].name = String::new();
    let l = lib.clone();
    match store.write(move |w| w.save_library(&l)) {
        Err(StoreError::Validation(errs)) => {
            assert_eq!(errs.len(), 1);
            assert_eq!(errs[0].path, format!("sets[{}].set.name", lib.sets[0].id));
        }
        other => panic!("unexpected {other:?}"),
    }
    // Integrity problems are rejected before anything is written.
    let mut broken = library(&Ids::new(2, 0x2000));
    broken.pages.pop();
    let b = broken.band.id;
    assert!(matches!(
        store.write(move |w| w.save_library(&broken)),
        Err(StoreError::Integrity(_))
    ));
    assert!(store.read(|r| r.get_band(b)).expect("read").is_none());
}

#[test]
fn foreign_keys_are_enforced_at_commit() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    save(&store, &lib);
    // A page (listed by nothing) for an arrangement that does not exist.
    let mut page = lib.pages[0].clone();
    page.id = id(0xdead);
    page.arrangement_id = id(0xbeef);
    let band = ids.band;
    let err = store
        .write(move |w| w.upsert_page(band, &page))
        .expect_err("dangling page");
    match err {
        StoreError::ForeignKeyViolation(v) => {
            assert!(
                v.iter().any(|f| f.table == "pages"
                    && f.parent == "arrangements"
                    && f.row.as_deref() == Some(&*id::<PageId>(0xdead).to_string())),
                "{v:?}"
            );
        }
        other => panic!("unexpected {other}"),
    }
    assert!(
        store
            .read(|r| r.get_page(band, id(0xdead)))
            .expect("read")
            .is_none(),
        "rolled back"
    );
    // A song whose default arrangement belongs to a different song.
    let mut song = lib.songs[1].clone();
    song.default_arrangement_id = ids.n(20);
    assert!(matches!(
        store.write(move |w| w.upsert_song(band, &song)),
        Err(StoreError::ForeignKeyViolation(_))
    ));
    // A set entry whose arrangement belongs to another song.
    let mut set = lib.sets[0].clone();
    set.entries[0].arrangement_id = Some(ids.n(22));
    assert!(matches!(
        store.write(move |w| w.upsert_set(band, &set)),
        Err(StoreError::ForeignKeyViolation(_))
    ));
}

#[test]
fn records_cannot_reference_another_bands_records() {
    let (_dir, store) = temp_store();
    let a = Ids::new(1, 0x1000);
    let b = Ids::new(2, 0x2000);
    save(&store, &library(&a));
    save(&store, &library(&b));
    let band_b = b.band;
    // Band B song pointing at band A's arrangement 20.
    let song = Song::new(id(0x2999), band_b, "Cross band", a.n(20));
    assert!(matches!(
        store.write(move |w| w.upsert_song(band_b, &song)),
        Err(StoreError::ForeignKeyViolation(_))
    ));
    // Band B set entry using band A's song.
    let mut set = library(&b).sets[0].clone();
    set.entries[0].song_id = a.n(30);
    assert!(matches!(
        store.write(move |w| w.upsert_set(band_b, &set)),
        Err(StoreError::ForeignKeyViolation(_))
    ));
    // Band B show using band A's set.
    let mut show = library(&b).shows[0].clone();
    show.sets[0].set_id = a.n(40);
    assert!(matches!(
        store.write(move |w| w.upsert_show(band_b, &show)),
        Err(StoreError::ForeignKeyViolation(_))
    ));
    // Band B personal content for band A's member.
    let mut pc = library(&b).personal_contents[0].clone();
    pc.member_id = a.n(5);
    assert!(matches!(
        store.write(move |w| w.upsert_personal_content(band_b, &pc)),
        Err(StoreError::ForeignKeyViolation(_))
    ));
    // Band B arrangement listing band A's page.
    let mut arr = library(&b).arrangements[2].clone();
    arr.page_ids.push(a.n(10));
    assert!(
        store
            .write(move |w| w.upsert_arrangement(band_b, &arr))
            .is_err()
    );
    // Writing a record of band A through a call scoped to band B is refused outright.
    let song_a = library(&a).songs[0].clone();
    assert!(matches!(
        store.write(move |w| w.upsert_song(band_b, &song_a)),
        Err(StoreError::BandMismatch { .. })
    ));
    // Nothing of the above changed band B.
    assert_eq!(
        store.read(|r| r.load_library(band_b)).expect("load B"),
        normalized(library(&b))
    );
}

/// Every repository function scoped to band A ignores band B, also when both bands use the
/// very same record IDs.
#[test]
fn band_isolation_with_identical_record_ids() {
    let (_dir, store) = temp_store();
    let a = Ids::new(1, 0x1000);
    let b = Ids::new(2, 0x1000); // same record IDs, other band
    let lib_a = library(&a);
    let lib_b = library(&b);
    save(&store, &lib_a);
    save(&store, &lib_b);

    let (ba, bb) = (a.band, b.band);
    store
        .read(|r| {
            let la = r.load_library(ba)?;
            assert_eq!(la, normalized(lib_a.clone()));
            assert_eq!(r.load_library(bb)?, normalized(lib_b.clone()));
            assert!(la.songs.iter().all(|s| s.band_id == ba));
            // Point reads return the record of the requested band only.
            let song: SongId = a.n(30);
            assert_eq!(r.get_song(ba, song)?.map(|s| s.band_id), Some(ba));
            assert_eq!(r.get_song(bb, song)?.map(|s| s.band_id), Some(bb));
            let unknown: BandId = id(0x7777);
            assert!(r.get_song(unknown, song)?.is_none());
            assert!(r.list_songs(unknown)?.is_empty());
            assert!(r.list_pages(unknown)?.is_empty());
            assert!(r.list_assets(unknown)?.is_empty());
            Ok(())
        })
        .expect("reads");

    // Modify and delete in band A only.
    let mut song = lib_a.songs[0].clone();
    song.title = "Changed in A".into();
    let pc: cs_domain::id::PersonalContentId = a.n(100);
    let page: PageId = a.n(12);
    let show: ShowId = a.n(50);
    let hash = common::hash('b');
    store
        .write(move |w| {
            w.upsert_song(ba, &song)?;
            w.delete_personal_content(ba, pc)?;
            w.delete_show(ba, show)?;
            w.delete_page(ba, page)?;
            // remove the image (asset 'b') from page 11 so the asset can go
            let mut p11 = w.get_page(ba, a.n(11))?.expect("page 11");
            if let cs_domain::document::Block::Canvas { elements } = &mut p11.document.blocks[0] {
                elements
                    .retain(|e| !matches!(e.kind, cs_domain::document::ElementKind::Image { .. }));
            }
            w.upsert_page(ba, &p11)?;
            w.delete_asset(ba, &hash)?;
            Ok(())
        })
        .expect("changes in A");

    // Band B is byte-for-byte what was saved.
    assert_eq!(
        store.read(|r| r.load_library(bb)).expect("load B"),
        normalized(lib_b)
    );
    let la = store.read(|r| r.load_library(ba)).expect("load A");
    assert_eq!(la.songs[0].title, "Changed in A");
    assert!(la.shows.is_empty());
    assert_eq!(la.pages.len(), 3);
    assert_eq!(la.assets.len(), 1);
    la.validate_integrity().expect("A still consistent");

    // Deleting band B's record through band A's scope: not found, B untouched.
    let only_b: SetId = id(0x9_0000);
    let mut set_b = library(&b).sets[1].clone();
    set_b.id = only_b;
    store
        .write(move |w| w.upsert_set(bb, &set_b))
        .expect("set only in B");
    assert!(matches!(
        store.write(move |w| w.delete_set(ba, only_b)),
        Err(StoreError::NotFound(_))
    ));
    assert!(
        store
            .read(|r| r.get_set(bb, only_b))
            .expect("read")
            .is_some()
    );
}

#[test]
fn deleting_referenced_records_is_refused_and_names_dependents() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    save(&store, &library(&ids));
    let band = ids.band;
    let expect_refused = |res: cs_store::Result<()>, kinds: &[(RecordType, u64)]| match res {
        Err(StoreError::StillReferenced { dependents, .. }) => {
            let got: Vec<(RecordType, String)> =
                dependents.into_iter().map(|d| (d.kind, d.id)).collect();
            let want: Vec<(RecordType, String)> = kinds
                .iter()
                .map(|&(k, n)| (k, id::<SongId>(ids.base + n).to_string()))
                .collect();
            assert_eq!(got, want);
        }
        other => panic!("expected StillReferenced, got {other:?}"),
    };
    let song: SongId = ids.n(31);
    expect_refused(
        store.write(move |w| w.delete_song(band, song)),
        &[(RecordType::Set, 40)],
    );
    let song: SongId = ids.n(30);
    expect_refused(
        store.write(move |w| w.delete_song(band, song)),
        &[
            (RecordType::Set, 40),
            (RecordType::Page, 10),
            (RecordType::Page, 11),
            (RecordType::Page, 12),
            (RecordType::Page, 13),
            (RecordType::PersonalContent, 100),
            (RecordType::PersonalContent, 101),
            (RecordType::PersonalContent, 102),
        ],
    );
    let set: SetId = ids.n(40);
    expect_refused(
        store.write(move |w| w.delete_set(band, set)),
        &[(RecordType::Show, 50)],
    );
    let member: MemberId = ids.n(5);
    expect_refused(
        store.write(move |w| w.delete_member(band, member)),
        &[
            (RecordType::PersonalContent, 100),
            (RecordType::PersonalContent, 102),
        ],
    );
    let arr: ArrangementId = ids.n(20);
    expect_refused(
        store.write(move |w| w.delete_arrangement(band, arr)),
        &[
            (RecordType::Song, 30),
            (RecordType::Page, 10),
            (RecordType::Page, 11),
            (RecordType::Page, 12),
            (RecordType::PersonalContent, 100),
            (RecordType::PersonalContent, 101),
            (RecordType::PersonalContent, 102),
        ],
    );
    let arr: ArrangementId = ids.n(21);
    expect_refused(
        store.write(move |w| w.delete_arrangement(band, arr)),
        &[(RecordType::Page, 13), (RecordType::Set, 40)],
    );
    match store.write(move |w| w.delete_asset(band, &common::hash('a'))) {
        Err(StoreError::StillReferenced { dependents, .. }) => {
            let kinds: Vec<_> = dependents.iter().map(|d| d.kind).collect();
            assert_eq!(kinds, [RecordType::Page, RecordType::PersonalContent]);
        }
        other => panic!("unexpected {other:?}"),
    }
    match store.write(move |w| w.delete_band(band)) {
        Err(StoreError::StillReferenced { dependents, .. }) => assert!(dependents.len() > 5),
        other => panic!("unexpected {other:?}"),
    }
    // The message names the dependents.
    let set: SetId = ids.n(40);
    let msg = store
        .write(move |w| w.delete_set(band, set))
        .expect_err("refused")
        .to_string();
    assert!(
        msg.contains(&format!("show {}", ids.n::<ShowId>(50))),
        "{msg}"
    );
    // Nothing was deleted.
    assert_eq!(
        store.read(|r| r.load_library(band)).expect("load"),
        normalized(library(&ids))
    );
}

#[test]
fn explicit_deletes_in_dependency_order_empty_the_band() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    save(&store, &lib);
    let band = ids.band;
    let l = lib.clone();
    store
        .write(move |w| {
            for s in &l.shows {
                w.delete_show(band, s.id)?;
            }
            for s in &l.sets {
                w.delete_set(band, s.id)?;
            }
            for c in &l.personal_contents {
                w.delete_personal_content(band, c.id)?;
            }
            for p in &l.pages {
                w.delete_page(band, p.id)?;
            }
            for s in &l.songs {
                w.delete_song(band, s.id)?; // removes its (now empty) arrangements
            }
            for a in &l.assets {
                w.delete_asset(band, &a.hash)?;
            }
            for m in &l.members {
                w.delete_member(band, m.id)?;
            }
            w.delete_band(band)
        })
        .expect("delete everything");
    assert!(store.read(|r| r.list_bands()).expect("read").is_empty());
    let missing: SongId = ids.n(30);
    assert!(matches!(
        store.write(move |w| w.delete_song(band, missing)),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn deleting_a_page_keeps_its_personal_content_unreferenced() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    save(&store, &library(&ids));
    let band = ids.band;
    let page: PageId = ids.n(10);
    store
        .write(move |w| w.delete_page(band, page))
        .expect("delete page");
    let lib = store.read(|r| r.load_library(band)).expect("load");
    lib.validate_integrity().expect("still consistent");
    assert!(lib.pages.iter().all(|p| p.id != page));
    let a20 = lib
        .arrangements
        .iter()
        .find(|a| a.id == ids.n::<ArrangementId>(20))
        .expect("arrangement");
    assert_eq!(a20.page_ids, [12, 11].map(|p| ids.n::<PageId>(p)).to_vec());
    assert_eq!(lib.personal_contents.len(), 3, "nothing deleted");
    let unreferenced: Vec<_> = lib
        .unreferenced_personal_content()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(unreferenced, [ids.n(100)]);
}

#[test]
fn page_order_changes_and_moves_between_arrangements() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let mut lib = library(&ids);
    save(&store, &lib);
    // Move page 12 from arrangement 20 to the end of 21 and reverse the rest of 20.
    let p12: PageId = ids.n(12);
    lib.arrangements[0].page_ids = vec![ids.n(11), ids.n(10)];
    lib.arrangements[1].page_ids.push(p12);
    let page = lib.pages.iter_mut().find(|p| p.id == p12).expect("page 12");
    page.arrangement_id = ids.n(21);
    save(&store, &lib);
    assert_eq!(
        store.read(|r| r.load_library(ids.band)).expect("load"),
        normalized(lib.clone())
    );
    // Listing a page that another arrangement already lists is refused.
    let mut a22 = lib.arrangements[2].clone();
    a22.page_ids = vec![p12];
    let band = ids.band;
    match store.write(move |w| w.upsert_arrangement(band, &a22)) {
        Err(StoreError::Integrity(errs)) => assert!(matches!(
            errs[0].kind,
            IntegrityErrorKind::PageListedInOtherArrangement { listed_in } if listed_in == ids.n(21)
        )),
        other => panic!("unexpected {other:?}"),
    }
    // Dropping an existing page from its arrangement's list fails at commit.
    let mut a21 = lib.arrangements[1].clone();
    a21.page_ids.pop();
    assert!(matches!(
        store.write(move |w| w.upsert_arrangement(band, &a21)),
        Err(StoreError::ForeignKeyViolation(_))
    ));
}

#[test]
fn a_new_song_with_pages_is_saved_in_one_write() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    save(&store, &lib);
    let band = ids.band;
    let song = Song::new(id(0x1900), band, "New song", id(0x1901));
    let arrangement = cs_domain::arrangement::Arrangement {
        id: id(0x1901),
        band_id: band,
        song_id: song.id,
        name: "Standard".into(),
        page_ids: vec![id(0x1902)],
        key_override: None,
        bpm_override: None,
        notes: None,
    };
    let page = Page {
        id: id(0x1902),
        arrangement_id: arrangement.id,
        ..lib.pages[0].clone()
    };
    // Order inside the write does not matter (foreign keys are checked at commit).
    store
        .write(move |w| {
            w.upsert_page(band, &page)?;
            w.upsert_arrangement(band, &arrangement)?;
            w.upsert_song(band, &song)
        })
        .expect("new song");
    store
        .read(|r| r.load_library(band))
        .expect("load")
        .validate_integrity()
        .expect("consistent");
}

#[test]
fn record_counts_match_the_loaded_library() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    save(&store, &lib);
    let (counts, per_song, loaded) = store
        .read(|r| {
            Ok((
                r.count_records(ids.band)?,
                r.arrangement_counts(ids.band)?,
                r.load_library(ids.band)?,
            ))
        })
        .expect("read");
    let counts = counts.expect("band exists");
    assert_eq!(counts.songs, loaded.songs.len());
    assert_eq!(counts.arrangements, loaded.arrangements.len());
    assert_eq!(counts.pages, loaded.pages.len());
    assert_eq!(counts.sets, loaded.sets.len());
    assert_eq!(counts.shows, loaded.shows.len());
    assert_eq!(counts.assets, loaded.assets.len());
    for song in &loaded.songs {
        let expected = loaded
            .arrangements
            .iter()
            .filter(|a| a.song_id == song.id)
            .count();
        let found = per_song
            .iter()
            .find(|(id, _)| *id == song.id)
            .map_or(0, |(_, n)| *n);
        assert_eq!(found, expected, "song {}", song.id);
    }
    let unknown: BandId = id(0xdead);
    assert_eq!(
        store.read(|r| r.count_records(unknown)).expect("read"),
        None
    );
    assert!(
        store
            .read(|r| r.arrangement_counts(unknown))
            .expect("read")
            .is_empty()
    );
}
