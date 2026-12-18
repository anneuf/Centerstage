//! Unit tests that need the persistence-failure hook.

use cs_fixture_gen::{Spec, generate, write_db};
use cs_live::Action;

use crate::{Config, ServerError, StageServer};

#[test]
fn persistence_failure_does_not_advance() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fixture = generate(&Spec::default()).expect("fixture");
    let lib = &fixture.bands[0].data.library;
    let config = Config {
        data_dir: dir.path().to_owned(),
        band_id: lib.band.id,
        display_name: "Test".into(),
        foot_switch: crate::config::FootSwitchConfig::default(),
        http: crate::config::HttpConfig::default(),
    };
    write_db(&config.db_path(), &fixture).expect("db");
    let mut server = StageServer::open(config).expect("open");
    server.load_show(lib.shows[0].id).expect("load");
    let start = server.local_command(Action::NextPage);
    server.apply(&start).expect("start");
    let before = server.state().clone();

    server.fail_persist = true;
    let cmd = server.local_command(Action::NextPage);
    let err = server.apply(&cmd).expect_err("persist fails");
    assert!(matches!(err, ServerError::Persist(_)), "{err}");
    assert_eq!(server.state(), &before, "in-memory state must not advance");

    // The same command (same ID) is executed normally once persistence works again.
    server.fail_persist = false;
    let applied = server.apply(&cmd).expect("retry");
    assert!(!applied.duplicate);
    assert_eq!(server.state().revision, before.revision + 1);
}
