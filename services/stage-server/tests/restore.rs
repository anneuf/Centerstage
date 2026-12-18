//! Restore on start (ADR-0006: never advances; ADR-0010/0012: persisted before ack).

mod common;

use cs_live::{Action, Phase};
use cs_stage_server::{StageServer, snapshots};
use cs_store::Store;

fn step(server: &mut StageServer, action: Action) {
    let cmd = server.local_command(action);
    server.apply(&cmd).expect("apply");
}

/// Opens, loads the show, moves a few pages; returns the closed server's last state.
fn prepared(root: &std::path::Path) -> (common::Setup, cs_live::LiveState, String) {
    let s = common::setup(root);
    let mut server = StageServer::open(s.config.clone()).expect("open");
    assert!(server.recovery().is_none());
    assert_eq!(server.state().phase, Phase::Idle);
    server.load_show(s.show).expect("load show");
    for a in [
        Action::NextPage,
        Action::NextPage,
        Action::NextSong,
        Action::NextPage,
    ] {
        step(&mut server, a);
    }
    assert_eq!(server.state().phase, Phase::Live);
    let state = server.state().clone();
    let id = server.snapshot().expect("snapshot").id().to_owned();
    server.close().expect("close");
    (s, state, id)
}

#[test]
fn clean_restart_restores_exactly() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (s, state, id) = prepared(tmp.path());
    let server = StageServer::open(s.config.clone()).expect("reopen");
    assert!(server.recovery().is_none());
    assert_eq!(
        server.state(),
        &state,
        "restored state (incl. revision, dedup)"
    );
    assert_eq!(server.snapshot().map(|s| s.id()), Some(id.as_str()));
    let report = server.restore_report().expect("report");
    assert!(!report.plan_changed && report.adjusted.is_none());
    let view = server.view().expect("view");
    assert_eq!(view.position, state.position.expect("position"));
}

#[test]
fn first_start_persists_the_session_id() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup(tmp.path());
    let first = StageServer::open(s.config.clone()).expect("open");
    let session = first.state().session_id;
    first.close().expect("close");
    let again = StageServer::open(s.config.clone()).expect("reopen");
    assert_eq!(again.state().session_id, session);
    assert_eq!(again.state().revision, 0);
}

fn assert_safe_recovery(s: &common::Setup, state: &cs_live::LiveState, id: &str) {
    let mut server = StageServer::open(s.config.clone()).expect("open without crash");
    let rec = server.recovery().expect("recovery recorded").clone();
    assert_eq!(rec.snapshot_id.as_deref(), Some(id));
    assert_eq!(server.state().phase, Phase::Idle, "no invented position");
    assert_eq!(server.state().position, None);
    assert!(server.view().is_none());
    assert_eq!(server.state().session_id, state.session_id);
    assert!(
        server.state().revision > state.revision,
        "clients must resync"
    );
    // Navigation is rejected and nothing is persisted: the stored session stays as it was.
    step(&mut server, Action::NextPage);
    server.close().expect("close");
    let store = Store::open(s.config.db_path()).expect("store");
    let stored = store
        .read(|r| r.load_live_state(s.config.band_id))
        .expect("load")
        .expect("present");
    assert_eq!(&stored.state, state, "persisted session untouched");
    store.close().expect("close store");
    // A restart keeps reporting the problem (no crash loop).
    let mut server = StageServer::open(s.config.clone()).expect("open again");
    assert!(server.recovery().is_some());
    // The operator reloads the show: first page, recovery cleared, persisted.
    server.load_show(s.show).expect("reload show");
    assert!(server.recovery().is_none());
    assert_eq!(server.state().phase, Phase::Prepared);
    assert_eq!(server.view().expect("view").position.page, 1);
    let revision = server.state().revision;
    server.close().expect("close");
    let server = StageServer::open(s.config.clone()).expect("open after reload");
    assert!(server.recovery().is_none());
    assert_eq!(server.state().revision, revision);
}

#[test]
fn missing_snapshot_file_starts_safe_without_show() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (s, state, id) = prepared(tmp.path());
    let path = snapshots::path_for(&s.config.snapshot_dir(), &id).expect("path");
    std::fs::remove_file(&path).expect("remove snapshot");
    assert_safe_recovery(&s, &state, &id);
}

#[test]
fn corrupted_snapshot_file_starts_safe_without_show() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (s, state, id) = prepared(tmp.path());
    let path = snapshots::path_for(&s.config.snapshot_dir(), &id).expect("path");
    let mut bytes = std::fs::read(&path).expect("read");
    let mid = bytes.len() / 2;
    bytes[mid] = if bytes[mid] == b'a' { b'b' } else { b'a' };
    std::fs::write(&path, &bytes).expect("corrupt");
    assert_safe_recovery(&s, &state, &id);
}

#[test]
fn truncated_snapshot_file_starts_safe_without_show() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (s, state, id) = prepared(tmp.path());
    let path = snapshots::path_for(&s.config.snapshot_dir(), &id).expect("path");
    std::fs::write(&path, b"").expect("truncate");
    assert_safe_recovery(&s, &state, &id);
}

#[test]
fn stale_snapshot_temp_files_are_removed_on_start() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (s, _, id) = prepared(tmp.path());
    let dir = s.config.snapshot_dir();
    let stale = dir.join(format!(".{id}.123-4.cs-tmp"));
    let foreign = dir.join("notes.txt");
    std::fs::write(&stale, b"partial").expect("stale");
    std::fs::write(&foreign, b"keep").expect("foreign");
    StageServer::open(s.config.clone())
        .expect("open")
        .close()
        .expect("close");
    assert!(!stale.exists());
    assert!(foreign.exists());
}

#[test]
fn load_show_is_refused_while_live() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (s, state, _) = prepared(tmp.path());
    let mut server = StageServer::open(s.config.clone()).expect("open");
    assert!(server.load_show(s.show).is_err());
    assert_eq!(server.state(), &state);
}

/// Decision M3.3e (contract `show-snapshot.md`): a stored snapshot is trusted on restart, even
/// if a page fails the stage check now (built before the check or with other metrics) – a
/// power cut in the middle of a show must not blank the stage. The server restores it and
/// logs a warning; the check applies again at the next `load_show`.
#[test]
fn a_stored_snapshot_with_an_unfit_page_is_restored() {
    use cs_repo_format::canonical::to_canonical_bytes;
    use cs_repo_format::sha256_hex;

    let tmp = tempfile::tempdir().expect("temp dir");
    let (s, state, id) = prepared(tmp.path());
    let dir = s.config.snapshot_dir();
    let snap = snapshots::read(&dir, &id).expect("stored snapshot");
    let target = {
        let store = Store::open(s.config.db_path()).expect("open");
        let lib = store
            .read(|r| r.load_library(s.config.band_id))
            .expect("library");
        store.close().expect("close");
        common::first_lyrics_page(&lib, s.show)
    };
    // The same show with that page overflowing, sealed like a snapshot of an older version.
    let mut v: serde_json::Value = serde_json::from_slice(&snap.to_bytes()).expect("json");
    let map = v.as_object_mut().expect("object");
    map.remove("snapshot_id");
    let slot = map["pages"]
        .as_array_mut()
        .expect("pages")
        .iter_mut()
        .find(|p| p["id"] == target.id.to_string())
        .expect("page");
    let mut page: cs_domain::page::Page = serde_json::from_value(slot.clone()).expect("page");
    common::overflow(&mut page);
    *slot = serde_json::to_value(&page).expect("page json");
    let new_id = sha256_hex(&to_canonical_bytes(&v));
    v.as_object_mut()
        .expect("object")
        .insert("snapshot_id".into(), new_id.clone().into());
    std::fs::write(dir.join(format!("{new_id}.json")), to_canonical_bytes(&v)).expect("write");
    let store = Store::open(s.config.db_path()).expect("open");
    let session = cs_store::LiveSession {
        snapshot_id: Some(new_id.clone()),
        state: state.clone(),
    };
    store
        .write(move |w| w.save_live_state(s.config.band_id, &session))
        .expect("session");
    store.close().expect("close");

    let server = StageServer::open(s.config.clone()).expect("reopen");
    assert!(server.recovery().is_none(), "{:?}", server.recovery());
    assert_eq!(server.state(), &state, "exact position restored");
    let restored = server.snapshot().expect("snapshot");
    assert_eq!(restored.id(), new_id);
    let unfit = restored.non_compliant_pages();
    assert_eq!(unfit.len(), 1);
    assert_eq!(unfit[0].page_id, target.id);
    server.close().expect("close");
}
