//! Desktop teleprompter (M3.7c): snapshot build (same as the stage, refusals), navigation with
//! the stage rules, persistence and restore, stale snapshots, recovery, failed saves, assets,
//! band isolation – against temp dirs with synthetic fixture data only.

use std::path::{Path, PathBuf};

use cs_app::assets;
use cs_app::library::{LIBRARY_FILE, Library, LibraryError};
use cs_app::pdfs::PdfPagesInput;
use cs_app::sets::ShowInput;
use cs_app::teleprompter::{Action, TeleprompterState};
use cs_domain::asset::AssetHash;
use cs_domain::document::{Block, Line, PageDocument, Span};
use cs_domain::id::{BandId, ShowId};
use cs_fixture_gen::pdf::synthetic_pdf;
use cs_fixture_gen::{Profile, Spec, generate};
use cs_live::{CommandId, LiveEngine, Outcome, Phase, Reason, SessionId};
use cs_snapshot::{BuildOptions, Snapshot, build_snapshot};
use cs_store::Store;
use uuid::Uuid;

// =============================================================================================
// Setup
// =============================================================================================

struct Env {
    tmp: tempfile::TempDir,
    lib: Option<Library>,
    bands: Vec<BandId>,
}

fn env_with(profile: Profile) -> Env {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec { seed: 7, profile }).expect("fixture");
    let lib = Library::open(&tmp.path().join("data")).expect("library");
    let mut bands = Vec::new();
    for (i, b) in fixture.bands.iter().enumerate() {
        let repo = tmp.path().join(format!("repo{i}"));
        b.write_repo(&repo).expect("repo");
        lib.import_repository(&repo).expect("import");
        clear_outbox(&lib, b.data.library.band.id);
        bands.push(b.data.library.band.id);
    }
    Env {
        tmp,
        lib: Some(lib),
        bands,
    }
}

fn env() -> Env {
    env_with(Profile::Small)
}

impl Env {
    fn lib(&self) -> &Library {
        self.lib.as_ref().expect("open")
    }

    fn band(&self) -> BandId {
        self.bands[0]
    }

    fn data(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    /// Closes and reopens the library (an app restart).
    fn restart(&mut self) {
        self.lib.take().expect("open").close().expect("close");
        self.lib = Some(Library::open(&self.data()).expect("reopen"));
    }

    /// Runs raw SQL on the closed library DB (damage / "another app"), then reopens.
    fn with_closed_db(&mut self, sql: &str) {
        self.lib.take().expect("open").close().expect("close");
        let c = rusqlite::Connection::open(self.data().join(LIBRARY_FILE)).expect("raw");
        c.execute_batch(sql).expect("sql");
        drop(c);
        self.lib = Some(Library::open(&self.data()).expect("reopen"));
    }

    /// Shows of `band` (by the library's order).
    fn shows(&self, band: BandId) -> Vec<ShowId> {
        self.lib()
            .show_list(band)
            .expect("shows")
            .into_iter()
            .map(|s| s.id.parse().expect("show id"))
            .collect()
    }

    /// The first show with at least two songs.
    fn show(&self, band: BandId) -> ShowId {
        self.shows(band)
            .into_iter()
            .find(|s| {
                self.lib()
                    .build_show_snapshot(band, *s)
                    .expect("loadable")
                    .navigation_plan()
                    .sets()
                    .iter()
                    .map(|x| x.entries.len())
                    .sum::<usize>()
                    >= 2
            })
            .expect("a show with two songs")
    }

    /// What the stage server would build: `build_snapshot` on the band's library records.
    fn stage_snapshot(&self, band: BandId, show: ShowId) -> Snapshot {
        let store_path = self.data().join(LIBRARY_FILE);
        // Read through a second store handle (read-only use; the library keeps the writer).
        let lib = {
            let store = Store::open(&store_path).expect("store");
            let lib = store.read(|r| r.load_library(band)).expect("library");
            drop(store);
            lib
        };
        build_snapshot(&lib, show, &BuildOptions::default()).expect("stage build")
    }

    fn step(&self, band: BandId, action: Action) -> (Outcome, TeleprompterState) {
        let s = self
            .lib()
            .teleprompter_apply(band, action, None)
            .expect("apply");
        (s.outcome, s.state)
    }

    /// Outbox + undo history of `band` as JSON (to prove the teleprompter writes neither).
    fn journal(&self, band: BandId) -> String {
        let pending = self.lib().pending_changes(band).expect("pending");
        let undo = self.lib().undo_history(band, usize::MAX).expect("undo");
        format!(
            "{}{}",
            serde_json::to_string(&pending).expect("json"),
            serde_json::to_string(&undo).expect("json")
        )
    }
}

fn accepted(o: &Outcome) -> bool {
    matches!(o, Outcome::Accepted { changed: true, .. })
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

// =============================================================================================
// Snapshot build and navigation
// =============================================================================================

#[test]
fn open_builds_the_stage_snapshot_and_navigates_by_the_stage_rules() {
    let e = env();
    let band = e.band();
    let show = e.show(band);
    let journal = e.journal(band);
    let counts = e.lib().summary(band).expect("summary");

    let idle = e.lib().teleprompter_state(band).expect("state");
    assert_eq!(idle.phase, Phase::Idle);
    assert!(idle.snapshot_id.is_none() && idle.view.is_none() && idle.recovery.is_none());

    let opened = e.lib().teleprompter_open(band, show).expect("open");
    assert!(
        opened.asset_problems.is_empty(),
        "{:?}",
        opened.asset_problems
    );
    let state = opened.state;
    assert_eq!(state.phase, Phase::Prepared);
    // Same format, same bytes, same ID as the stage server's build.
    let stage = e.stage_snapshot(band, show);
    assert_eq!(state.snapshot_id.as_deref(), Some(stage.id()));
    let bytes = e
        .lib()
        .teleprompter_snapshot(band, stage.id())
        .expect("bytes");
    assert_eq!(bytes, stage.to_bytes());
    assert_eq!(
        Snapshot::from_bytes(&bytes).expect("verifies").id(),
        stage.id()
    );
    let shown = state.show.as_ref().expect("show");
    assert_eq!(shown.id, show.to_string());
    assert_eq!(shown.name, stage.body().show.name);

    // A reference engine on the same plan: every action gives the same outcome and position.
    let mut reference = LiveEngine::new(SessionId(Uuid::from_u128(1)));
    reference
        .load(stage.navigation_plan().clone())
        .expect("load");
    let pos = |s: &TeleprompterState| s.position.expect("position");
    assert_eq!(pos(&state), reference.position().expect("pos"));
    let mut n = 0_u128;
    let mut drive = |a: Action| {
        n += 1;
        let cmd = reference.local_command(CommandId(Uuid::from_u128(1000 + n)), a);
        let want = reference.apply(&cmd).outcome;
        let (got, state) = e.step(band, a);
        let same = match (got, want) {
            (Outcome::Accepted { changed: a, .. }, Outcome::Accepted { changed: b, .. }) => a == b,
            (Outcome::Rejected { reason: a, .. }, Outcome::Rejected { reason: b, .. }) => a == b,
            _ => false,
        };
        assert!(same, "{a:?}: teleprompter {got:?}, stage rules {want:?}");
        assert_eq!(state.position, reference.position(), "{a:?}");
        assert_eq!(state.phase, reference.phase(), "{a:?}");
        (got, state)
    };
    // The first NEXT only starts the show (stays on page 1), PREV on the first page is a
    // boundary (no wrap).
    let (_, s) = drive(Action::NextPage);
    assert_eq!(s.phase, Phase::Live);
    let (o, _) = drive(Action::PrevPage);
    assert!(matches!(
        o,
        Outcome::Rejected {
            reason: Reason::Boundary,
            ..
        }
    ));
    // Long-press equivalents and pages to the end of the show; then the end is a boundary.
    loop {
        let (o, _) = drive(Action::NextPage);
        if !accepted(&o) {
            assert!(matches!(
                o,
                Outcome::Rejected {
                    reason: Reason::Boundary,
                    ..
                }
            ));
            break;
        }
    }
    let (o, _) = drive(Action::NextSong);
    assert!(!accepted(&o));
    drive(Action::PrevSong);
    drive(Action::PrevSong);
    drive(Action::PrevPage);
    drive(Action::Blackout { on: true });
    let (o, s) = drive(Action::NextPage);
    assert!(
        accepted(&o) && !s.blackout,
        "a pedal step only ends the blackout"
    );
    drive(Action::Pause);
    drive(Action::NextPage);
    drive(Action::Resume);
    drive(Action::StartSet { set_index: 0 });

    // A stale click is refused and changes nothing.
    let before = e.lib().teleprompter_state(band).expect("state");
    let stale = e
        .lib()
        .teleprompter_apply(band, Action::NextPage, Some(before.revision - 1))
        .expect("apply");
    assert!(matches!(
        stale.outcome,
        Outcome::Rejected {
            reason: Reason::Stale,
            ..
        }
    ));
    assert_eq!(stale.state, before);
    let ok = e
        .lib()
        .teleprompter_apply(band, Action::NextPage, Some(before.revision))
        .expect("apply");
    assert!(accepted(&ok.outcome));

    // Nothing reached the band data, the outbox or the undo journal.
    assert_eq!(e.journal(band), journal);
    assert_eq!(e.lib().summary(band).expect("summary"), counts);

    // JSON shape for the window.
    let json = serde_json::to_value(&ok).expect("json");
    assert_eq!(json["outcome"]["status"], "accepted");
    assert!(json["state"]["view"]["position"]["page"].is_number());
    assert!(json["state"]["snapshotId"].is_string());
    assert_eq!(json["state"]["phase"], "live");
}

#[test]
fn refused_shows_change_nothing() {
    let mut e = env();
    let band = e.band();
    let show = e.show(band);
    let opened = e.lib().teleprompter_open(band, show).expect("open");
    e.step(band, Action::NextPage);
    e.step(band, Action::NextPage);
    let before = e.lib().teleprompter_state(band).expect("state");

    let unknown_show = ShowId::from_uuid(Uuid::from_u128(77));
    let err = e
        .lib()
        .teleprompter_open(band, unknown_show)
        .expect_err("refused");
    assert_eq!(err.code(), "not_found");
    let unknown_band = BandId::from_uuid(Uuid::from_u128(78));
    assert_eq!(
        e.lib()
            .teleprompter_open(unknown_band, show)
            .expect_err("refused")
            .code(),
        "unknown_band"
    );
    assert_eq!(
        e.lib()
            .teleprompter_state(unknown_band)
            .expect_err("refused")
            .code(),
        "unknown_band"
    );

    // An unfit page (written past the fit gate, as an older import could) blocks the show
    // with the same check as the show builder.
    let page = e.stage_snapshot(band, show).body().sets[0].entries[0].page_ids[0];
    e.lib.take().expect("open").close().expect("close");
    {
        let store = Store::open(e.data().join(LIBRARY_FILE)).expect("store");
        store
            .write(move |w| {
                let mut p = w.get_page(band, page)?.expect("page");
                p.document = PageDocument::new(vec![Block::Lyrics {
                    lines: vec![line(&"W".repeat(300))],
                }]);
                w.upsert_page(band, &p)
            })
            .expect("write");
        store.close().expect("close store");
    }
    e.lib = Some(Library::open(&e.data()).expect("reopen"));
    let err = e.lib().teleprompter_open(band, show).expect_err("refused");
    assert_eq!(err.code(), "show_not_loadable");
    let LibraryError::NotLoadable(check) = &err else {
        panic!("{err}");
    };
    assert!(!check.loadable);
    assert_eq!(check.unfit_pages[0].page_id, page.to_string());
    assert_eq!(**check, e.lib().check_show(band, show).expect("check"));

    // The open snapshot and position are untouched (restored after the restart).
    let after = e.lib().teleprompter_state(band).expect("state");
    assert_eq!(after.snapshot_id, opened.state.snapshot_id);
    assert_eq!(after.position, before.position);
    assert_eq!(after.revision, before.revision);
    // ... and the library now reports the open version as not loadable.
    let check = e.lib().teleprompter_check(band).expect("check");
    assert_eq!(check.library, "not_loadable");
    assert!(check.check.is_some());
    assert_eq!(
        e.lib()
            .teleprompter_reload(band, after.snapshot_id.as_deref().expect("id"))
            .expect_err("refused")
            .code(),
        "show_not_loadable"
    );
    assert_eq!(e.lib().teleprompter_state(band).expect("state"), after);
}

// =============================================================================================
// Persistence and restore
// =============================================================================================

#[test]
fn the_position_survives_a_restart_and_restore_never_advances() {
    let mut e = env();
    let band = e.band();
    let show = e.show(band);
    e.lib().teleprompter_open(band, show).expect("open");
    for _ in 0..4 {
        e.step(band, Action::NextPage);
    }
    e.step(band, Action::Blackout { on: true });
    let before = e.lib().teleprompter_state(band).expect("state");
    assert_eq!(before.phase, Phase::Live);

    e.restart();
    let after = e.lib().teleprompter_state(band).expect("state");
    assert_eq!(
        after, before,
        "same session, phase, blackout, revision and position"
    );
    assert!(!after.position_adjusted && after.recovery.is_none());
    // Only the open snapshot is stored.
    assert_eq!(
        stored_snapshot_ids(&e.data(), band),
        vec![after.snapshot_id.clone().expect("id")]
    );

    // Closing keeps the session (ID, revision) and drops the snapshot in the same step.
    let closed = e.lib().teleprompter_close(band).expect("close");
    assert_eq!(closed.phase, Phase::Idle);
    assert_eq!(closed.session_id, before.session_id);
    assert!(closed.revision > before.revision);
    e.restart();
    assert_eq!(e.lib().teleprompter_state(band).expect("state"), closed);
    assert!(stored_snapshot_ids(&e.data(), band).is_empty());
    assert_eq!(
        e.lib()
            .teleprompter_snapshot(band, "0".repeat(64).as_str())
            .expect_err("refused")
            .code(),
        "not_found"
    );
}

#[test]
fn opening_another_show_replaces_the_snapshot_in_one_step() {
    let mut e = env_with(Profile::Medium);
    let band = e.band();
    let shows = e.shows(band);
    assert!(shows.len() >= 2, "medium has two shows");
    let first = e.lib().teleprompter_open(band, shows[0]).expect("open");
    e.step(band, Action::NextPage);
    e.step(band, Action::NextPage);
    let second = e.lib().teleprompter_open(band, shows[1]).expect("open");
    assert_ne!(first.state.snapshot_id, second.state.snapshot_id);
    assert_eq!(second.state.phase, Phase::Prepared);
    assert_eq!(second.state.session_id, first.state.session_id);
    assert!(second.state.revision > first.state.revision);
    assert_eq!(
        e.lib()
            .teleprompter_snapshot(band, first.state.snapshot_id.as_deref().expect("id"))
            .expect_err("refused")
            .code(),
        "stale_record"
    );
    e.restart();
    assert_eq!(
        stored_snapshot_ids(&e.data(), band),
        vec![second.state.snapshot_id.clone().expect("id")]
    );
    assert_eq!(
        e.lib().teleprompter_state(band).expect("state"),
        second.state
    );
}

fn stored_snapshot_ids(data: &Path, band: BandId) -> Vec<String> {
    let c = rusqlite::Connection::open(data.join(LIBRARY_FILE)).expect("raw");
    let mut stmt = c
        .prepare("SELECT snapshot_id FROM local_snapshots WHERE band_id = ?1 ORDER BY 1")
        .expect("prepare");
    stmt.query_map([band.to_string()], |r| r.get(0))
        .expect("query")
        .collect::<Result<Vec<String>, _>>()
        .expect("rows")
}

#[test]
fn a_changed_show_keeps_the_old_snapshot_until_the_user_reloads() {
    let mut e = env();
    let band = e.band();
    let show = e.show(band);
    let opened = e.lib().teleprompter_open(band, show).expect("open");
    let old_id = opened.state.snapshot_id.clone().expect("id");
    assert_eq!(
        e.lib().teleprompter_check(band).expect("check").library,
        "current"
    );
    // Go to the second song.
    e.step(band, Action::NextPage);
    let (_, at) = e.step(band, Action::NextSong);
    let entry = at.position.expect("pos").entry_id.expect("entry");

    // Edit the show in the library and restart (power cut, next day...).
    let detail = e.lib().show_detail(band, show).expect("detail");
    e.lib()
        .update_show(
            band,
            show,
            &detail.revision,
            &ShowInput {
                name: format!("{} (late)", detail.name),
                date: detail.date.clone(),
                venue: detail.venue.clone(),
                notes: detail.notes.clone(),
            },
        )
        .expect("rename");
    e.restart();

    // Trust on restore: the old snapshot and position, nothing jumps.
    let restored = e.lib().teleprompter_state(band).expect("state");
    assert_eq!(restored.snapshot_id.as_deref(), Some(old_id.as_str()));
    assert_eq!(restored.position, at.position);
    assert_eq!(restored.show.as_ref().expect("show").name, detail.name);
    let check = e.lib().teleprompter_check(band).expect("check");
    assert_eq!(check.library, "changed");
    assert_eq!(check.snapshot_id.as_deref(), Some(old_id.as_str()));
    // Still the old one after the check.
    assert_eq!(e.lib().teleprompter_state(band).expect("state"), restored);

    // Reload needs the version the window showed.
    assert_eq!(
        e.lib()
            .teleprompter_reload(band, &"0".repeat(64))
            .expect_err("refused")
            .code(),
        "stale_record"
    );
    let reloaded = e.lib().teleprompter_reload(band, &old_id).expect("reload");
    assert!(reloaded.changed && !reloaded.position_moved);
    assert_ne!(reloaded.state.snapshot_id.as_deref(), Some(old_id.as_str()));
    assert_eq!(reloaded.state.position, at.position, "same song and page");
    assert_eq!(reloaded.state.phase, Phase::Live);
    assert!(reloaded.state.revision > restored.revision);
    assert!(
        reloaded
            .state
            .show
            .as_ref()
            .expect("show")
            .name
            .ends_with("(late)")
    );
    let new_id = reloaded.state.snapshot_id.clone().expect("id");
    assert_eq!(stored_snapshot_ids(&e.data(), band), vec![new_id.clone()]);
    // Reloading an unchanged show is a no-op.
    let again = e.lib().teleprompter_reload(band, &new_id).expect("reload");
    assert!(!again.changed && again.state == reloaded.state);

    // The current song leaves its set: the reload moves to the nearest valid slot.
    let set_index = at.position.expect("pos").set_index as usize;
    let snap = Snapshot::from_bytes(&e.lib().teleprompter_snapshot(band, &new_id).expect("bytes"))
        .expect("snapshot");
    let set = snap.body().sets[set_index].set_id;
    let set_detail = e.lib().set_detail(band, set).expect("set");
    e.lib()
        .remove_set_entry(band, set, &set_detail.revision, entry)
        .expect("remove");
    assert_eq!(
        e.lib().teleprompter_check(band).expect("check").library,
        "changed"
    );
    let moved = e.lib().teleprompter_reload(band, &new_id).expect("reload");
    assert!(moved.changed && moved.position_moved);
    let p = moved.state.position.expect("pos");
    assert_eq!(p.set_index as usize, set_index);
    assert_ne!(p.entry_id, Some(entry));
    assert!(moved.state.view.is_some());

    // The show is deleted: reported, the open version stays usable, reload refused.
    let detail = e.lib().show_detail(band, show).expect("detail");
    e.lib()
        .delete_show(band, show, &detail.revision)
        .expect("delete");
    let current = e.lib().teleprompter_state(band).expect("state");
    assert_eq!(
        e.lib().teleprompter_check(band).expect("check").library,
        "show_deleted"
    );
    assert_eq!(
        e.lib()
            .teleprompter_reload(band, current.snapshot_id.as_deref().expect("id"))
            .expect_err("refused")
            .code(),
        "not_found"
    );
    let (o, _) = e.step(band, Action::NextPage);
    assert!(matches!(
        o,
        Outcome::Accepted { .. } | Outcome::Rejected { .. }
    ));
    e.restart();
    assert_eq!(
        e.lib().teleprompter_state(band).expect("state").snapshot_id,
        current.snapshot_id
    );
}

// =============================================================================================
// Recovery and failed saves
// =============================================================================================

#[test]
fn a_damaged_session_starts_idle_with_a_code_and_keeps_the_stored_row() {
    for (sql, code) in [
        ("DELETE FROM local_snapshots;", "snapshot_missing"),
        (
            "UPDATE local_snapshots SET bytes = CAST('{\"format\":\"x\"}' AS BLOB);",
            "snapshot_invalid",
        ),
        (
            "UPDATE live_session SET state = '{\"phase\":\"live\"}';",
            "state_invalid",
        ),
    ] {
        let mut e = env();
        let band = e.band();
        let show = e.show(band);
        e.lib().teleprompter_open(band, show).expect("open");
        e.step(band, Action::NextPage);
        let (_, before) = e.step(band, Action::NextPage);
        e.with_closed_db(sql);
        let row = raw_session(&e.data(), band);

        let s = e.lib().teleprompter_state(band).expect("state");
        let rec = s.recovery.as_ref().expect("recovery");
        assert_eq!(rec.code, code, "{sql}");
        assert_eq!(s.phase, Phase::Idle);
        assert!(s.view.is_none() && s.snapshot_id.is_none());
        if code != "state_invalid" {
            assert_eq!(rec.snapshot_id, before.snapshot_id);
            assert_eq!(s.session_id, before.session_id);
            assert!(s.revision > before.revision);
        }
        // Navigation does nothing and nothing is written while in recovery.
        let (o, _) = e.step(band, Action::NextPage);
        assert!(matches!(
            o,
            Outcome::Rejected {
                reason: Reason::Invalid,
                ..
            }
        ));
        assert_eq!(
            raw_session(&e.data(), band),
            row,
            "stored session untouched"
        );
        // Restarting again gives the same recovery.
        e.restart();
        assert_eq!(
            e.lib()
                .teleprompter_state(band)
                .expect("state")
                .recovery
                .expect("still")
                .code,
            code
        );
        // Opening the show again is the way out.
        let reopened = e.lib().teleprompter_open(band, show).expect("open");
        assert!(reopened.state.recovery.is_none());
        assert_eq!(reopened.state.phase, Phase::Prepared);
        e.restart();
        assert!(
            e.lib()
                .teleprompter_state(band)
                .expect("state")
                .recovery
                .is_none()
        );
    }
}

/// `(snapshot_id, revision, state)` of the stored session row.
fn raw_session(data: &Path, band: BandId) -> (Option<String>, i64, String) {
    let c = rusqlite::Connection::open(data.join(LIBRARY_FILE)).expect("raw");
    c.query_row(
        "SELECT snapshot_id, revision, state FROM live_session WHERE band_id = ?1",
        [band.to_string()],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .expect("row")
}

#[test]
fn a_failed_save_is_not_acknowledged_and_changes_nothing() {
    let e = env();
    let band = e.band();
    let show = e.show(band);
    e.lib().teleprompter_open(band, show).expect("open");
    let (_, before) = e.step(band, Action::NextPage);
    // Another connection makes every save of the session fail (the library stays open).
    let raw = rusqlite::Connection::open(e.data().join(LIBRARY_FILE)).expect("raw");
    raw.execute_batch(
        "CREATE TRIGGER fail_save BEFORE UPDATE ON live_session
         BEGIN SELECT RAISE(ABORT, 'synthetic disk failure'); END;",
    )
    .expect("trigger");
    let err = e
        .lib()
        .teleprompter_apply(band, Action::NextPage, None)
        .expect_err("refused");
    assert_eq!(err.code(), "failed");
    assert_eq!(e.lib().teleprompter_state(band).expect("state"), before);
    assert_eq!(
        e.lib()
            .teleprompter_open(band, show)
            .expect_err("refused")
            .code(),
        "failed"
    );
    assert_eq!(e.lib().teleprompter_state(band).expect("state"), before);
    raw.execute_batch("DROP TRIGGER fail_save;").expect("drop");
    let (o, after) = e.step(band, Action::NextPage);
    assert!(accepted(&o));
    assert_eq!(after.revision, before.revision + 1);
}

// =============================================================================================
// Assets
// =============================================================================================

/// A show of `band` whose snapshot uses at least one asset.
fn show_with_assets(e: &Env, band: BandId) -> Option<(ShowId, Snapshot)> {
    e.shows(band).into_iter().find_map(|s| {
        let snap = e.lib().build_show_snapshot(band, s).ok()?;
        (!snap.body().assets.is_empty()).then_some((s, snap))
    })
}

#[test]
fn asset_bytes_come_only_from_the_open_snapshot_and_are_verified() {
    let e = env_with(Profile::Medium);
    let band = e.band();
    let (show, snap) = show_with_assets(&e, band).expect("a show with a PDF or image");
    let hash: AssetHash = snap.body().assets[0].hash.clone();
    assert_eq!(
        e.lib()
            .teleprompter_asset_bytes(band, &hash)
            .expect_err("refused")
            .code(),
        "not_found",
        "no show open"
    );
    e.lib().teleprompter_open(band, show).expect("open");
    let bytes = e
        .lib()
        .teleprompter_asset_bytes(band, &hash)
        .expect("bytes");
    assert_eq!(bytes.len() as u64, snap.body().assets[0].size_bytes);

    // An asset of the band that the snapshot does not use is not served.
    let other = e
        .lib()
        .asset_list(band)
        .expect("assets")
        .into_iter()
        .map(|a| a.asset.hash)
        .find(|h| snap.asset(&h.parse().expect("hash")).is_none());
    let other = other.expect("an asset the show does not use");
    assert_eq!(
        e.lib()
            .teleprompter_asset_bytes(band, &other.parse().expect("hash"))
            .expect_err("refused")
            .code(),
        "not_found"
    );

    // A damaged file is refused (no path in the message) and listed by the check.
    let path = assets::path_for(&assets::band_dir(&e.data(), band), &hash);
    let mut damaged = std::fs::read(&path).expect("read");
    let last = damaged.len() - 1;
    damaged[last] ^= 0xff;
    std::fs::write(&path, &damaged).expect("damage");
    let err = e
        .lib()
        .teleprompter_asset_bytes(band, &hash)
        .expect_err("refused");
    assert_eq!(err.code(), "failed");
    assert!(!err.to_string().contains(&*e.data().to_string_lossy()));
    let check = e.lib().teleprompter_check(band).expect("check");
    assert!(
        check
            .asset_problems
            .iter()
            .any(|p| p.hash == hash.as_str() && p.code == "damaged")
    );
    std::fs::remove_file(&path).expect("remove");
    let check = e.lib().teleprompter_check(band).expect("check");
    assert!(
        check
            .asset_problems
            .iter()
            .any(|p| p.hash == hash.as_str() && p.code == "missing")
    );
}

// =============================================================================================
// Band isolation
// =============================================================================================

#[test]
fn bands_are_isolated() {
    let mut e = env_with(Profile::TwoBands);
    let (a, b) = (e.bands[0], e.bands[1]);
    assert_ne!(a, b);
    // The twin bands share record IDs: the same show ID exists in both.
    let show = e.show(a);
    assert!(e.shows(b).contains(&show));

    let opened_a = e.lib().teleprompter_open(a, show).expect("open a");
    for _ in 0..3 {
        e.step(a, Action::NextPage);
    }
    // Band b has no show open and its own session.
    let idle_b = e.lib().teleprompter_state(b).expect("b");
    assert_eq!(idle_b.phase, Phase::Idle);
    assert_ne!(idle_b.session_id, opened_a.state.session_id);
    assert_eq!(
        e.lib()
            .teleprompter_snapshot(b, opened_a.state.snapshot_id.as_deref().expect("id"))
            .expect_err("refused")
            .code(),
        "not_found"
    );

    let opened_b = e.lib().teleprompter_open(b, show).expect("open b");
    assert_ne!(
        opened_b.state.snapshot_id, opened_a.state.snapshot_id,
        "a snapshot names its band"
    );
    let a_now = e.lib().teleprompter_state(a).expect("a");
    e.step(b, Action::NextPage);
    e.step(b, Action::NextSong);
    assert_eq!(e.lib().teleprompter_state(a).expect("a"), a_now);

    // Closing band b leaves band a's session and snapshot alone (also after a restart).
    let closed_b = e.lib().teleprompter_close(b).expect("close b");
    e.restart();
    assert_eq!(e.lib().teleprompter_state(a).expect("a"), a_now);
    assert_eq!(e.lib().teleprompter_state(b).expect("b"), closed_b);
    assert_eq!(
        stored_snapshot_ids(&e.data(), a),
        vec![a_now.snapshot_id.clone().expect("id")]
    );
    assert!(stored_snapshot_ids(&e.data(), b).is_empty());

    // Asset reads are per band folder: removing band b's copy never affects band a.
    // Both twins get the same PDF page in the same show (same hash, one copy in each band's
    // folder).
    let pdf = synthetic_pdf("Twin sheet", 1);
    let mut hash = None;
    for band in [a, b] {
        let arr = e.stage_snapshot(band, show).body().sets[0].entries[0].arrangement_id;
        let added = e
            .lib()
            .add_pdf_bytes(band, &pdf, "twin.pdf")
            .expect("add pdf");
        let revision = e
            .lib()
            .page_list(band, arr)
            .expect("pages")
            .arrangement_revision;
        e.lib()
            .add_pdf_pages(
                band,
                arr,
                &revision,
                &PdfPagesInput {
                    asset: added.value.asset.hash.clone(),
                    ..PdfPagesInput::default()
                },
                None,
            )
            .expect("pdf page");
        hash = Some(added.value.asset.hash.parse::<AssetHash>().expect("hash"));
    }
    let hash = hash.expect("hash");
    assert_eq!(
        e.journal(b).matches("\"seq\"").count(),
        3,
        "only the setup's rows"
    );
    let journal_b = e.journal(b);
    e.lib().teleprompter_open(a, show).expect("open a");
    e.lib().teleprompter_open(b, show).expect("open b");
    assert!(e.lib().teleprompter_asset_bytes(b, &hash).is_ok());
    let b_file = assets::path_for(&assets::band_dir(&e.data(), b), &hash);
    std::fs::remove_file(&b_file).expect("remove band b's copy");
    assert_eq!(
        e.lib()
            .teleprompter_asset_bytes(b, &hash)
            .expect_err("refused")
            .code(),
        "failed",
        "band b never reads band a's folder"
    );
    assert!(e.lib().teleprompter_asset_bytes(a, &hash).is_ok());
    assert_eq!(e.journal(b), journal_b, "nothing in band b's journal");
}

/// Imports write the outbox (ADR-0019 §4.2); these tests start from an exported library.
fn clear_outbox(lib: &Library, band: cs_domain::id::BandId) {
    use cs_sync::LocalLibrary;
    lib.sync_target(band)
        .clear_outbox(i64::MAX)
        .expect("clear outbox");
}
