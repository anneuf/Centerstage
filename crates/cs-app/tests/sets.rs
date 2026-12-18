//! Sets and shows (M3.4a): set entries and show slots through the edit journal (revisions,
//! outbox, undo, trash with references), duration totals, fit flags, the show readiness check
//! and band isolation – against temp dirs with synthetic data only.

use std::path::PathBuf;

use cs_app::bands::NewBand;
use cs_app::edit::{ArrangementInput, EditAction, KeyInputNotation, SongInput};
use cs_app::library::{LIBRARY_FILE, Library, LibraryError};
use cs_app::sets::{DurationTotal, SetDetail, SetEntryInput, ShowDetail, ShowInput};
use cs_domain::band::Locale;
use cs_domain::document::{Block, Line, PageDocument, Span};
use cs_domain::id::{ArrangementId, BandId, PageId, SetEntryId, SetId, ShowId, SongId};
use cs_fixture_gen::{Profile, Spec, generate};
use cs_store::Store;

// =============================================================================================
// Setup
// =============================================================================================

struct Env {
    tmp: tempfile::TempDir,
    lib: Option<Library>,
    band: BandId,
    /// 200 s, key Am, default arrangement "Standard" with two fitting pages and an empty
    /// arrangement "Acoustic".
    a: SongId,
    a_default: ArrangementId,
    a_alt: ArrangementId,
    a_pages: Vec<PageId>,
    /// No duration, empty default arrangement.
    b: SongId,
    /// 100 s, empty default arrangement.
    c: SongId,
}

fn line(text: &str) -> Line {
    Line {
        spans: vec![Span {
            text: text.into(),
            voice: None,
            bold: false,
        }],
        chords: vec![],
    }
}

fn text_doc(lines: &[&str]) -> PageDocument {
    PageDocument::new(vec![Block::Lyrics {
        lines: lines.iter().map(|t| line(t)).collect(),
    }])
}

fn song(
    lib: &Library,
    band: BandId,
    title: &str,
    duration_s: Option<u32>,
) -> (SongId, ArrangementId) {
    let created = lib
        .create_song(
            band,
            &SongInput {
                title: title.into(),
                duration_s,
                key: Some("Am".into()),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song");
    (
        created.value.id.parse().expect("song id"),
        created.value.arrangements[0].id.parse().expect("arr id"),
    )
}

/// A new local band with three songs (no fixture: every record is made through the API).
fn env() -> Env {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    let band: BandId = lib
        .create_band(&NewBand {
            name: "Synthetic Set Band".into(),
            locale: Locale::En,
            key_notation: cs_domain::key::KeyNotation::English,
        })
        .expect("band")
        .value
        .band_id
        .parse()
        .expect("band id");
    let (a, a_default) = song(&lib, band, "Synthetic Alpha", Some(200));
    let (b, _) = song(&lib, band, "Synthetic Beta", None);
    let (c, _) = song(&lib, band, "Synthetic Gamma", Some(100));
    let a_alt = lib
        .create_arrangement(
            band,
            a,
            &ArrangementInput {
                name: "Acoustic".into(),
                ..ArrangementInput::default()
            },
        )
        .expect("alt")
        .value
        .id
        .parse()
        .expect("alt id");
    let mut a_pages = Vec::new();
    for text in ["First verse", "Second verse"] {
        let page: PageId = lib
            .create_page(band, a_default, None)
            .expect("page")
            .value
            .page_id
            .parse()
            .expect("page id");
        let rev = lib
            .page_detail(band, page)
            .expect("detail")
            .revision
            .expect("rev");
        lib.save_draft(band, page, Some(&rev), &text_doc(&[text]))
            .expect("draft");
        lib.finish_page(band, page, Some(&rev)).expect("finish");
        a_pages.push(page);
    }
    Env {
        tmp,
        lib: Some(lib),
        band,
        a,
        a_default,
        a_alt,
        a_pages,
        b,
        c,
    }
}

impl Env {
    fn lib(&self) -> &Library {
        self.lib.as_ref().expect("library open")
    }

    fn data(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    fn new_set(&self, name: &str) -> SetDetail {
        self.lib().create_set(self.band, name).expect("set").value
    }

    fn add(&self, set: &SetDetail, song: SongId, position: Option<usize>) -> SetDetail {
        self.lib()
            .add_set_entry(
                self.band,
                setid(&set.id),
                &set.revision,
                song,
                &SetEntryInput::default(),
                position,
            )
            .expect("add")
            .value
    }

    fn set(&self, id: &str) -> SetDetail {
        self.lib().set_detail(self.band, setid(id)).expect("set")
    }

    fn new_show(&self, name: &str) -> ShowDetail {
        self.lib()
            .create_show(
                self.band,
                &ShowInput {
                    name: name.into(),
                    ..ShowInput::default()
                },
            )
            .expect("show")
            .value
    }

    fn add_slot(&self, show: &ShowDetail, set: &SetDetail, label: Option<&str>) -> ShowDetail {
        self.lib()
            .add_show_set(
                self.band,
                showid(&show.id),
                &show.revision,
                setid(&set.id),
                label,
                None,
            )
            .expect("add slot")
            .value
    }

    fn show(&self, id: &str) -> ShowDetail {
        self.lib().show_detail(self.band, showid(id)).expect("show")
    }

    fn pending(&self) -> Vec<(String, String, String)> {
        let mut rows: Vec<_> = self
            .lib()
            .pending_changes(self.band)
            .expect("pending")
            .into_iter()
            .map(|p| (p.record_type.to_owned(), p.record_id, p.change.to_owned()))
            .collect();
        rows.sort();
        rows
    }

    /// Replaces the library version of `page` with an overflowing document, bypassing the fit
    /// gate (as an older import could have stored it): closes and reopens the library.
    fn make_unfit(&mut self, page: PageId) {
        self.lib.take().expect("open").close().expect("close");
        let store = Store::open(self.data().join(LIBRARY_FILE)).expect("store");
        let band = self.band;
        store
            .write(move |w| {
                let mut p = w.get_page(band, page)?.expect("page");
                p.document = text_doc(&[&"W".repeat(300)]);
                w.upsert_page(band, &p)
            })
            .expect("write");
        store.close().expect("close store");
        self.lib = Some(Library::open(&self.data()).expect("reopen"));
    }
}

fn setid(s: &str) -> SetId {
    s.parse().expect("set id")
}

fn showid(s: &str) -> ShowId {
    s.parse().expect("show id")
}

fn entry_id(s: &str) -> SetEntryId {
    s.parse().expect("entry id")
}

fn entry_songs(set: &SetDetail) -> Vec<String> {
    set.entries.iter().map(|e| e.song_title.clone()).collect()
}

fn slot_sets(show: &ShowDetail) -> Vec<(String, Option<String>)> {
    show.sets
        .iter()
        .map(|s| (s.set_name.clone(), s.label.clone()))
        .collect()
}

fn field_codes(err: &LibraryError) -> Vec<(String, &'static str)> {
    let LibraryError::Invalid(fields) = err else {
        panic!("not invalid_input: {err:?}");
    };
    fields.iter().map(|f| (f.field.clone(), f.code)).collect()
}

// =============================================================================================
// Sets
// =============================================================================================

#[test]
fn sets_are_created_renamed_and_undone_with_outbox_and_revisions() {
    let e = env();
    let lib = e.lib();
    let created = lib.create_set(e.band, "  Main set  ").expect("create");
    let set = created.value.clone();
    assert_eq!(set.name, "Main set");
    assert!(set.entries.is_empty() && set.fits && set.shows.is_empty());
    assert_eq!(set.duration, DurationTotal::default());
    let undo = created.undo.expect("undo");
    assert_eq!(undo.action, EditAction::CreateSet);
    assert_eq!(undo.set_id.as_deref(), Some(set.id.as_str()));
    assert_eq!(undo.set_name.as_deref(), Some("Main set"));
    assert!(
        e.pending()
            .contains(&("set".into(), set.id.clone(), "upsert".into()))
    );
    assert_eq!(lib.set_detail(e.band, setid(&set.id)).expect("detail"), set);

    // Validation and revisions.
    let err = lib.create_set(e.band, "   ").expect_err("blank");
    assert_eq!(field_codes(&err), vec![("name".to_owned(), "empty")]);
    let renamed = lib
        .rename_set(e.band, setid(&set.id), &set.revision, "Second set")
        .expect("rename");
    assert_eq!(renamed.value.name, "Second set");
    assert_ne!(renamed.value.revision, set.revision);
    assert_eq!(renamed.undo.expect("undo").action, EditAction::UpdateSet);
    assert!(matches!(
        lib.rename_set(e.band, setid(&set.id), &set.revision, "Stale"),
        Err(LibraryError::StaleRecord(_))
    ));
    let same = lib
        .rename_set(
            e.band,
            setid(&set.id),
            &renamed.value.revision,
            "Second set ",
        )
        .expect("same");
    assert!(same.undo.is_none(), "no change, no undo entry");
    let err = lib
        .rename_set(e.band, setid(&set.id), &renamed.value.revision, "")
        .expect_err("blank");
    assert_eq!(field_codes(&err), vec![("name".to_owned(), "empty")]);

    // Undo newest first.
    let history = lib.undo_history(e.band, 2).expect("history");
    lib.undo(e.band, history[0].id).expect("undo rename");
    assert_eq!(e.set(&set.id), set);
    lib.undo(e.band, history[1].id).expect("undo create");
    assert!(matches!(
        lib.set_detail(e.band, setid(&set.id)),
        Err(LibraryError::NotFound(_))
    ));
    assert!(lib.set_list(e.band).expect("list").is_empty());
}

#[test]
fn entries_are_added_changed_reordered_and_removed_and_each_step_undoes() {
    let e = env();
    let lib = e.lib();
    let empty = e.new_set("Set");
    let mut states = vec![empty.clone()];
    // The same song twice; c inserted in the middle.
    let s = e.add(&empty, e.a, None);
    states.push(s.clone());
    let s = e.add(&s, e.b, None);
    states.push(s.clone());
    let s = e.add(&s, e.a, None);
    states.push(s.clone());
    let s = e.add(&s, e.c, Some(1));
    states.push(s.clone());
    assert_eq!(
        entry_songs(&s),
        vec![
            "Synthetic Alpha",
            "Synthetic Gamma",
            "Synthetic Beta",
            "Synthetic Alpha"
        ]
    );
    assert_ne!(s.entries[0].id, s.entries[3].id, "own entry IDs");
    let first = &s.entries[0];
    assert!(first.follows_default);
    assert_eq!(first.arrangement_id, e.a_default.to_string());
    assert_eq!(first.arrangement_name, "Standard");
    assert_eq!(first.page_count, 2);
    assert_eq!(first.key.as_deref(), Some("Am"));
    assert!(first.fits && first.unfit_pages.is_empty());
    assert_eq!(first.duration_s, Some(200));

    // Position past the end, unknown song.
    assert!(matches!(
        lib.add_set_entry(
            e.band,
            setid(&s.id),
            &s.revision,
            e.a,
            &SetEntryInput::default(),
            Some(5)
        ),
        Err(LibraryError::InvalidArgument(_))
    ));
    assert!(matches!(
        lib.add_set_entry(
            e.band,
            setid(&s.id),
            &s.revision,
            SongId::new_v7(),
            &SetEntryInput::default(),
            None
        ),
        Err(LibraryError::NotFound(_))
    ));

    // Change arrangement, key (German notation), tempo and note of the last entry.
    let last = entry_id(&s.entries[3].id);
    let changed = lib
        .update_set_entry(
            e.band,
            setid(&s.id),
            &s.revision,
            last,
            &SetEntryInput {
                arrangement_id: Some(e.a_alt.to_string()),
                key_override: Some("H".into()),
                key_notation: KeyInputNotation::German,
                bpm_override: Some("92.5".into()),
                note: Some("Segue from the previous song".into()),
            },
        )
        .expect("update");
    let undo = changed.undo.clone().expect("undo");
    assert_eq!(undo.action, EditAction::UpdateSetEntry);
    assert_eq!(undo.song_title.as_deref(), Some("Synthetic Alpha"));
    let s = changed.value;
    states.push(s.clone());
    let x = &s.entries[3];
    assert!(!x.follows_default);
    assert_eq!(x.arrangement_name, "Acoustic");
    assert_eq!(x.page_count, 0);
    assert_eq!(x.key.as_deref(), Some("B"));
    assert_eq!(x.key_override.as_deref(), Some("B"));
    assert_eq!(x.bpm.as_deref(), Some("92.5"));
    assert_eq!(x.note.as_deref(), Some("Segue from the previous song"));

    // Invalid input: an arrangement of another song, an unreadable key.
    let err = lib
        .update_set_entry(
            e.band,
            setid(&s.id),
            &s.revision,
            entry_id(&s.entries[1].id),
            &SetEntryInput {
                arrangement_id: Some(e.a_alt.to_string()),
                key_override: Some("X#".into()),
                ..SetEntryInput::default()
            },
        )
        .expect_err("invalid");
    assert_eq!(
        field_codes(&err),
        vec![
            ("arrangementId".to_owned(), "invalid"),
            ("keyOverride".to_owned(), "unparsable")
        ]
    );
    assert!(matches!(
        lib.update_set_entry(
            e.band,
            setid(&s.id),
            &s.revision,
            SetEntryId::new_v7(),
            &SetEntryInput::default()
        ),
        Err(LibraryError::NotFound(_))
    ));

    // Reorder: every entry exactly once.
    let ids: Vec<SetEntryId> = s.entries.iter().map(|x| entry_id(&x.id)).collect();
    assert!(matches!(
        lib.reorder_set_entries(e.band, setid(&s.id), &s.revision, &ids[..3]),
        Err(LibraryError::InvalidArgument(_))
    ));
    assert!(matches!(
        lib.reorder_set_entries(
            e.band,
            setid(&s.id),
            &s.revision,
            &[ids[0], ids[0], ids[1], ids[2]]
        ),
        Err(LibraryError::InvalidArgument(_))
    ));
    let same = lib
        .reorder_set_entries(e.band, setid(&s.id), &s.revision, &ids)
        .expect("same order");
    assert!(same.undo.is_none());
    let reversed: Vec<SetEntryId> = ids.iter().rev().copied().collect();
    let r = lib
        .reorder_set_entries(e.band, setid(&s.id), &s.revision, &reversed)
        .expect("reorder");
    assert_eq!(r.undo.expect("undo").action, EditAction::ReorderSetEntries);
    let s = r.value;
    states.push(s.clone());
    assert_eq!(
        s.entries
            .iter()
            .map(|x| entry_id(&x.id))
            .collect::<Vec<_>>(),
        reversed
    );

    // Remove.
    let removed = lib
        .remove_set_entry(e.band, setid(&s.id), &s.revision, reversed[1])
        .expect("remove");
    assert_eq!(
        removed.undo.expect("undo").action,
        EditAction::RemoveSetEntry
    );
    assert_eq!(removed.value.entries.len(), 3);
    assert!(matches!(
        lib.remove_set_entry(e.band, setid(&s.id), &removed.value.revision, reversed[1]),
        Err(LibraryError::NotFound(_))
    ));
    states.push(removed.value);

    // Every step undoes back to the state before it (newest first).
    let history = lib.undo_history(e.band, states.len() - 1).expect("history");
    for (i, entry) in history.iter().enumerate() {
        lib.undo(e.band, entry.id).expect("undo");
        let expected = &states[states.len() - 2 - i];
        assert_eq!(
            &e.set(&empty.id),
            expected,
            "after undoing {:?}",
            entry.action
        );
    }
}

#[test]
fn duplicating_a_set_copies_its_entries_with_new_ids() {
    let e = env();
    let s = e.add(&e.add(&e.new_set("Original"), e.a, None), e.b, None);
    let copy = e
        .lib()
        .duplicate_set(e.band, setid(&s.id), " Copy ")
        .expect("duplicate");
    assert_eq!(
        copy.undo.clone().expect("undo").action,
        EditAction::DuplicateSet
    );
    let c = copy.value;
    assert_eq!(c.name, "Copy");
    assert_ne!(c.id, s.id);
    assert_eq!(entry_songs(&c), entry_songs(&s));
    for (x, y) in c.entries.iter().zip(&s.entries) {
        assert_ne!(x.id, y.id);
    }
    assert_eq!(e.set(&s.id), s, "the original is unchanged");
    e.lib()
        .undo(e.band, copy.undo.expect("undo").id)
        .expect("undo duplicate");
    assert_eq!(e.lib().set_list(e.band).expect("list").len(), 1);
}

#[test]
fn durations_add_known_song_durations_and_count_unknown_ones() {
    let e = env();
    let mut s = e.new_set("Set");
    for song in [e.a, e.b, e.c, e.a] {
        s = e.add(&s, song, None);
    }
    let total = DurationTotal {
        known_s: 500,
        unknown_count: 1,
    };
    assert_eq!(s.duration, total);
    let empty = e.new_set("Empty");
    let mut show = e.new_show("Gig");
    for set in [&s, &empty, &s] {
        show = e.add_slot(&show, set, None);
    }
    assert_eq!(
        show.duration,
        DurationTotal {
            known_s: 1000,
            unknown_count: 2
        },
        "a repeated set counts twice"
    );
    assert_eq!(show.sets[0].duration, total);
    assert_eq!(show.sets[1].duration, DurationTotal::default());
    assert_eq!(show.sets[1].entry_count, 0);

    let rows = e.lib().set_list(e.band).expect("sets");
    let row = rows.iter().find(|r| r.id == s.id).expect("row");
    assert_eq!(
        (row.entry_count, row.duration, row.show_count),
        (4, total, 1)
    );
    let shows = e.lib().show_list(e.band).expect("shows");
    assert_eq!(shows.len(), 1);
    assert_eq!(shows[0].duration, show.duration);
    assert_eq!(shows[0].set_count, 3);
}

// =============================================================================================
// Shows
// =============================================================================================

#[test]
fn shows_are_created_changed_duplicated_and_their_slots_edited() {
    let e = env();
    let lib = e.lib();
    let s1 = e.new_set("Set one");
    let s2 = e.new_set("Set two");
    let err = lib
        .create_show(
            e.band,
            &ShowInput {
                name: " ".into(),
                date: Some("2026-02-30".into()),
                ..ShowInput::default()
            },
        )
        .expect_err("invalid");
    assert_eq!(
        field_codes(&err),
        vec![
            ("date".to_owned(), "unparsable"),
            ("name".to_owned(), "empty")
        ]
    );
    let created = lib
        .create_show(
            e.band,
            &ShowInput {
                name: "Town Hall".into(),
                date: Some("2026-12-31".into()),
                venue: Some("Synthetic Venue".into()),
                notes: None,
            },
        )
        .expect("create");
    assert_eq!(created.undo.expect("undo").action, EditAction::CreateShow);
    let show = created.value;
    assert_eq!(show.date.as_deref(), Some("2026-12-31"));

    let show = e.add_slot(&show, &s1, Some("  "));
    let show = e.add_slot(&show, &s2, Some(" Encore "));
    let show = e.add_slot(&show, &s1, None);
    assert_eq!(
        slot_sets(&show),
        vec![
            ("Set one".to_owned(), None),
            ("Set two".to_owned(), Some("Encore".to_owned())),
            ("Set one".to_owned(), None)
        ]
    );
    assert_eq!(e.set(&s1.id).shows.len(), 1, "the show once");

    let updated = lib
        .update_show(
            e.band,
            showid(&show.id),
            &show.revision,
            &ShowInput {
                name: "Town Hall (late)".into(),
                date: None,
                venue: Some("Synthetic Venue".into()),
                notes: Some("Load-in 17:00".into()),
            },
        )
        .expect("update");
    assert_eq!(updated.undo.expect("undo").action, EditAction::UpdateShow);
    let show = updated.value;
    assert_eq!(show.date, None);
    assert_eq!(show.sets.len(), 3, "sets unchanged");

    let labelled = lib
        .update_show_set(
            e.band,
            showid(&show.id),
            &show.revision,
            show.sets[0].slot_id.parse().expect("slot"),
            Some("Opening"),
        )
        .expect("label");
    let undo = labelled.undo.expect("undo");
    assert_eq!(undo.action, EditAction::UpdateShowSet);
    assert_eq!(undo.set_name.as_deref(), Some("Set one"));
    assert_eq!(undo.show_name.as_deref(), Some("Town Hall (late)"));
    let show = labelled.value;
    let order: Vec<_> = show
        .sets
        .iter()
        .rev()
        .map(|s| s.slot_id.parse().expect("slot"))
        .collect();
    let show = lib
        .reorder_show_sets(e.band, showid(&show.id), &show.revision, &order)
        .expect("reorder")
        .value;
    assert_eq!(
        slot_sets(&show),
        vec![
            ("Set one".to_owned(), None),
            ("Set two".to_owned(), Some("Encore".to_owned())),
            ("Set one".to_owned(), Some("Opening".to_owned()))
        ]
    );
    let removed = lib
        .remove_show_set(
            e.band,
            showid(&show.id),
            &show.revision,
            show.sets[0].slot_id.parse().expect("slot"),
        )
        .expect("remove");
    assert_eq!(
        removed.undo.expect("undo").action,
        EditAction::RemoveShowSet
    );
    let show = removed.value;
    assert_eq!(show.sets.len(), 2);

    let copy = lib
        .duplicate_show(e.band, showid(&show.id), "Town Hall again")
        .expect("duplicate")
        .value;
    assert_eq!(slot_sets(&copy), slot_sets(&show), "same sets, shared");
    assert_ne!(copy.sets[0].slot_id, show.sets[0].slot_id);
    assert_eq!(copy.notes.as_deref(), Some("Load-in 17:00"));
    assert_eq!(e.set(&s1.id).shows.len(), 2);

    // Undo the duplicate, the removal and the reorder.
    for _ in 0..3 {
        let newest = lib.undo_history(e.band, 1).expect("history")[0].id;
        lib.undo(e.band, newest).expect("undo");
    }
    assert_eq!(lib.show_list(e.band).expect("shows").len(), 1);
    assert_eq!(e.show(&show.id).sets.len(), 3);
}

#[test]
fn shows_are_listed_by_date_then_undated() {
    let e = env();
    for (name, date) in [
        ("Undated", None),
        ("Later", Some("2027-01-02")),
        ("Earlier", Some("2026-12-31")),
    ] {
        e.lib()
            .create_show(
                e.band,
                &ShowInput {
                    name: name.into(),
                    date: date.map(Into::into),
                    ..ShowInput::default()
                },
            )
            .expect("show");
    }
    let names: Vec<String> = e
        .lib()
        .show_list(e.band)
        .expect("list")
        .into_iter()
        .map(|r| r.name)
        .collect();
    assert_eq!(names, vec!["Earlier", "Later", "Undated"]);
}

#[test]
fn deleting_a_set_removes_its_slots_and_restoring_puts_them_back_into_the_show_as_it_is_now() {
    let e = env();
    let lib = e.lib();
    let s1 = e.add(&e.new_set("Set one"), e.a, None);
    let s2 = e.new_set("Set two");
    let s3 = e.new_set("Set three");
    let mut show = e.new_show("Gig");
    for (set, label) in [(&s1, None), (&s2, None), (&s1, Some("Encore"))] {
        show = e.add_slot(&show, set, label);
    }
    let usage = lib.set_usage(e.band, setid(&s1.id)).expect("usage");
    assert_eq!(usage.slots, 2);
    assert_eq!(usage.shows.len(), 1);
    assert_eq!(usage.shows[0].name, "Gig");

    let entry = lib
        .delete_set(e.band, setid(&s1.id), &e.set(&s1.id).revision)
        .expect("delete");
    assert_eq!(entry.action, EditAction::DeleteSet);
    assert_eq!(lib.deleted_items(e.band).expect("trash")[0], entry);
    assert_eq!(
        slot_sets(&e.show(&show.id)),
        vec![("Set two".to_owned(), None)]
    );
    let rows = e.pending();
    assert!(rows.contains(&("set".into(), s1.id.clone(), "delete".into())));
    assert!(rows.contains(&("show".into(), show.id.clone(), "upsert".into())));

    // The show changes meanwhile: set three goes first.
    let now = e.show(&show.id);
    lib.add_show_set(
        e.band,
        showid(&show.id),
        &now.revision,
        setid(&s3.id),
        None,
        Some(0),
    )
    .expect("add");

    lib.undo(e.band, entry.id).expect("restore");
    assert_eq!(e.set(&s1.id).entries.len(), 1);
    assert_eq!(
        slot_sets(&e.show(&show.id)),
        vec![
            ("Set one".to_owned(), None),
            ("Set three".to_owned(), None),
            ("Set two".to_owned(), None),
            ("Set one".to_owned(), Some("Encore".to_owned()))
        ],
        "the first slot had no predecessor (goes first), the encore follows set two"
    );
    assert!(lib.deleted_items(e.band).expect("trash").is_empty());
}

#[test]
fn trash_restores_are_refused_until_what_they_use_is_back() {
    let e = env();
    let lib = e.lib();
    let set = e.add(&e.new_set("Set"), e.c, None);
    let show = e.add_slot(&e.new_show("Gig"), &set, None);

    // Show first, then the set (no show uses it then), then the song (no set uses it then).
    let show_entry = lib
        .delete_show(e.band, showid(&show.id), &show.revision)
        .expect("delete show");
    assert_eq!(show_entry.action, EditAction::DeleteShow);
    let set_entry = lib
        .delete_set(e.band, setid(&set.id), &e.set(&set.id).revision)
        .expect("delete set");
    let c_rev = lib.song_detail(e.band, e.c).expect("song").revision;
    let song_entry = lib.delete_song(e.band, e.c, &c_rev).expect("delete song");
    assert_eq!(lib.deleted_items(e.band).expect("trash").len(), 3);

    let refused = |entry: i64| {
        let r = lib.undo(e.band, entry);
        assert!(matches!(r, Err(LibraryError::UndoNotPossible(_))), "{r:?}");
    };
    refused(show_entry.id); // its set is in the trash
    refused(set_entry.id); // its song is in the trash
    lib.undo(e.band, song_entry.id).expect("song back");
    refused(show_entry.id);
    lib.undo(e.band, set_entry.id).expect("set back");
    lib.undo(e.band, show_entry.id).expect("show back");
    assert_eq!(e.show(&show.id), show);
    assert_eq!(entry_songs(&e.set(&set.id)), vec!["Synthetic Gamma"]);
}

#[test]
fn a_song_restored_after_its_set_was_deleted_skips_that_set() {
    let e = env();
    let lib = e.lib();
    let set = e.add(&e.add(&e.new_set("Set"), e.c, None), e.a, None);
    let c_rev = lib.song_detail(e.band, e.c).expect("song").revision;
    let song_entry = lib.delete_song(e.band, e.c, &c_rev).expect("delete song");
    assert_eq!(entry_songs(&e.set(&set.id)), vec!["Synthetic Alpha"]);
    let set_entry = lib
        .delete_set(e.band, setid(&set.id), &e.set(&set.id).revision)
        .expect("delete set");
    lib.undo(e.band, song_entry.id).expect("song back");
    lib.undo(e.band, set_entry.id).expect("set back");
    assert_eq!(
        entry_songs(&e.set(&set.id)),
        vec!["Synthetic Alpha"],
        "the set comes back as it was deleted"
    );
}

#[test]
fn undoing_a_set_creation_is_refused_while_a_show_uses_it() {
    let e = env();
    let created = e.lib().create_set(e.band, "Set").expect("set");
    e.add_slot(&e.new_show("Gig"), &created.value, None);
    let r = e.lib().undo(e.band, created.undo.expect("undo").id);
    assert!(matches!(r, Err(LibraryError::UndoNotPossible(_))), "{r:?}");
    assert_eq!(e.lib().set_list(e.band).expect("sets").len(), 1);
}

#[test]
fn deleting_a_song_twice_in_a_set_restores_both_entries_in_order() {
    let e = env();
    let mut s = e.new_set("Set");
    for song in [e.a, e.c, e.b, e.c] {
        s = e.add(&s, song, None);
    }
    let ids: Vec<String> = s.entries.iter().map(|x| x.id.clone()).collect();
    let usage = e.lib().song_usage(e.band, e.c).expect("usage");
    assert_eq!(usage.set_entries, 2);
    assert_eq!(usage.sets.len(), 1);
    let rev = e.lib().song_detail(e.band, e.c).expect("song").revision;
    let entry = e.lib().delete_song(e.band, e.c, &rev).expect("delete");
    assert_eq!(
        entry_songs(&e.set(&s.id)),
        vec!["Synthetic Alpha", "Synthetic Beta"]
    );
    e.lib().undo(e.band, entry.id).expect("restore");
    assert_eq!(
        e.set(&s.id)
            .entries
            .iter()
            .map(|x| x.id.clone())
            .collect::<Vec<_>>(),
        ids
    );
}

// =============================================================================================
// Fit and show readiness
// =============================================================================================

#[test]
fn check_show_accepts_empty_content_and_warns() {
    let e = env();
    let lib = e.lib();
    let empty_show = e.new_show("Nothing yet");
    let check = lib
        .check_show(e.band, showid(&empty_show.id))
        .expect("check");
    assert!(check.loadable, "{check:?}");
    assert_eq!(
        check.warnings.iter().map(|w| w.code).collect::<Vec<_>>(),
        vec!["no_sets"]
    );

    let full = e.add(&e.add(&e.new_set("Songs"), e.a, None), e.b, None);
    let empty = e.new_set("Empty");
    let mut show = e.new_show("Gig");
    for set in [&full, &empty] {
        show = e.add_slot(&show, set, None);
    }
    // A draft on page 2 of the played arrangement.
    let page = e.a_pages[1];
    let rev = lib
        .page_detail(e.band, page)
        .expect("page")
        .revision
        .expect("rev");
    lib.save_draft(e.band, page, Some(&rev), &text_doc(&["Unsaved"]))
        .expect("draft");

    let check = lib.check_show(e.band, showid(&show.id)).expect("check");
    assert!(check.loadable, "{check:?}");
    assert!(check.unfit_pages.is_empty() && check.error.is_none());
    let codes: Vec<_> = check.warnings.iter().map(|w| w.code).collect();
    assert_eq!(codes, vec!["page_draft", "empty_arrangement", "empty_set"]);
    let draft = &check.warnings[0];
    assert_eq!(draft.page_number, Some(2));
    assert_eq!(draft.song_title.as_deref(), Some("Synthetic Alpha"));
    assert_eq!(draft.set_name.as_deref(), Some("Songs"));
    assert_eq!(
        check.warnings[1].song_title.as_deref(),
        Some("Synthetic Beta")
    );
    assert_eq!(e.set(&full.id).entries[0].draft_pages, 1);
}

#[test]
fn an_unfit_page_marks_the_entry_and_blocks_the_show() {
    let mut e = env();
    let set = e.add(&e.add(&e.new_set("Songs"), e.a, None), e.a, None);
    let show = e.add_slot(&e.new_show("Gig"), &set, None);
    assert!(e.show(&show.id).fits);
    let page = e.a_pages[1];
    e.make_unfit(page);

    let s = e.set(&set.id);
    assert!(!s.fits);
    for x in &s.entries {
        assert!(!x.fits);
        assert_eq!(x.unfit_pages, vec![2]);
    }
    assert!(!e.show(&show.id).fits);
    let check = e.lib().check_show(e.band, showid(&show.id)).expect("check");
    assert!(!check.loadable);
    assert!(check.error.is_none(), "{check:?}");
    assert_eq!(check.unfit_pages.len(), 1, "each page once");
    let p = &check.unfit_pages[0];
    assert_eq!(p.page_id, page.to_string());
    assert_eq!(p.page_number, 2);
    assert_eq!(p.song_title, "Synthetic Alpha");
    assert_eq!(p.arrangement_name, "Standard");
    assert!(!p.has_draft);
    assert!(
        p.problems.iter().any(|x| x.code == "line_too_wide"),
        "{p:?}"
    );

    // Choosing the other (empty) arrangement for both entries makes the show loadable.
    let mut s = s;
    for i in 0..2 {
        s = e
            .lib()
            .update_set_entry(
                e.band,
                setid(&s.id),
                &s.revision,
                entry_id(&s.entries[i].id),
                &SetEntryInput {
                    arrangement_id: Some(e.a_alt.to_string()),
                    ..SetEntryInput::default()
                },
            )
            .expect("choose")
            .value;
    }
    assert!(s.fits);
    assert!(
        e.lib()
            .check_show(e.band, showid(&show.id))
            .expect("check")
            .loadable
    );
}

// =============================================================================================
// Band isolation
// =============================================================================================

#[test]
fn sets_and_shows_are_scoped_to_their_band() {
    // The twin fixture uses the same record IDs in both bands (different records).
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
        bands.push(b.data.library.band.id);
    }
    let (a, b) = (bands[0], bands[1]);
    let shared_set = fixture.bands[0].data.library.sets[0].id;
    let shared_show = fixture.bands[0]
        .data
        .library
        .shows
        .iter()
        .find(|s| s.sets.iter().any(|x| x.set_id == shared_set))
        .map(|s| s.id);
    let snapshot_b = |lib: &Library| {
        let sets: Vec<SetDetail> = lib
            .set_list(b)
            .expect("sets b")
            .iter()
            .map(|r| lib.set_detail(b, setid(&r.id)).expect("set b"))
            .collect();
        let shows: Vec<ShowDetail> = lib
            .show_list(b)
            .expect("shows b")
            .iter()
            .map(|r| lib.show_detail(b, showid(&r.id)).expect("show b"))
            .collect();
        (sets, shows, lib.pending_changes(b).expect("pending b"))
    };
    let before_b = snapshot_b(&lib);

    // Edits in band A with IDs that also exist in band B.
    let set_a = lib.set_detail(a, shared_set).expect("set a");
    let renamed = lib
        .rename_set(a, shared_set, &set_a.revision, "Only in A")
        .expect("rename")
        .value;
    let first = entry_id(&renamed.entries[0].id);
    lib.remove_set_entry(a, shared_set, &renamed.revision, first)
        .expect("remove");
    let created = lib.create_set(a, "New in A").expect("create").value;
    let song_a = lib
        .create_song(
            a,
            &SongInput {
                title: "A only".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .expect("song")
        .value;
    let entry = lib
        .delete_set(
            a,
            shared_set,
            &lib.set_detail(a, shared_set).expect("set").revision,
        )
        .expect("delete");
    if let Some(show) = shared_show {
        assert!(lib.check_show(a, show).is_ok());
    }
    assert_eq!(snapshot_b(&lib), before_b, "band B unchanged");

    // Records of band A are not found through band B.
    let not_found = |r: Result<(), LibraryError>| {
        assert!(matches!(r, Err(LibraryError::NotFound(_))), "{r:?}");
    };
    not_found(lib.set_detail(b, setid(&created.id)).map(drop));
    let set_b = lib.set_detail(b, shared_set).expect("set b");
    not_found(
        lib.add_set_entry(
            b,
            shared_set,
            &set_b.revision,
            song_a.id.parse().expect("song"),
            &SetEntryInput::default(),
            None,
        )
        .map(drop),
    );
    not_found(lib.undo(b, entry.id).map(drop));
    // A revision of band A's set does not fit band B's set with the same ID.
    assert!(matches!(
        lib.rename_set(b, setid(&created.id), &created.revision, "x"),
        Err(LibraryError::NotFound(_))
    ));
    assert_eq!(snapshot_b(&lib), before_b, "band B still unchanged");
    lib.undo(a, entry.id).expect("restore in A");
}
