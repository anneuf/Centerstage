//! Loopback API (M2.7, contract `loopback-api.md`): WebSocket protocol, HTTP endpoints, Host
//! and Origin checks, static files, restart. In-process service on an ephemeral port
//! (`http.port` 0); synthetic fixture data only.

mod common;

use std::path::Path;

use common::client::{Ws, command, connect, connect_with, get, http, refused_status};
use cs_input::Gesture;
use cs_live::{Action, Phase, Reason};
use cs_protocol::{
    ClientMessage, ClientView, ErrorCode, LoopbackState, ResultStatus, ServerMessage,
};
use cs_snapshot::Snapshot;
use cs_stage_server::StageServer;
use cs_stage_server::input::GestureEvent;
use cs_stage_server::loopback::{Service, ServiceOptions};

struct Rig {
    _tmp: tempfile::TempDir,
    setup: common::Setup,
    service: Option<Service>,
    rt: tokio::runtime::Runtime,
}

impl Rig {
    fn new() -> Rig {
        let tmp = tempfile::tempdir().expect("temp dir");
        let setup = common::setup(tmp.path());
        let mut rig = Rig {
            _tmp: tmp,
            setup,
            service: None,
            rt: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime"),
        };
        rig.start();
        rig
    }

    fn start(&mut self) {
        let server = StageServer::open(self.setup.config.clone()).expect("open");
        let service =
            Service::start(server, ServiceOptions::from_config(&self.setup.config)).expect("start");
        self.service = Some(service);
    }

    fn stop(&mut self) {
        self.service
            .take()
            .expect("running")
            .shutdown()
            .expect("clean shutdown");
    }

    fn port(&self) -> u16 {
        self.service.as_ref().expect("running").port()
    }

    fn web_root(&self) -> &Path {
        self.setup
            .config
            .http
            .web_root
            .as_deref()
            .expect("web root")
    }

    fn status(&self) -> LoopbackState {
        let r = get(self.port(), "/api/v1/status");
        assert_eq!(r.status, 200, "{}", r.text());
        serde_json::from_slice(&r.body).expect("LoopbackState")
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(s) = self.service.take() {
            let _ = s.shutdown();
        }
    }
}

/// Two welcomed clients (A: admin, B: stage); returns them with the initial state.
async fn two_clients(port: u16) -> (Ws, Ws, LoopbackState) {
    let mut a = connect(port).await;
    let (_, sa) = a.hello(ClientView::Admin).await;
    let mut b = connect(port).await;
    let (_, sb) = b.hello(ClientView::Stage).await;
    assert_eq!(sa.revision, sb.revision);
    (a, b, sb)
}

/// A loads the show and starts it (first NEXT); both clients follow. Returns the live state.
async fn live(a: &mut Ws, b: &mut Ws, show: cs_domain::id::ShowId) -> LoopbackState {
    let r = a.load_show(show).await;
    assert!(r.ok, "{r:?}");
    let prepared = a.state().await;
    assert_eq!(prepared.phase, Phase::Prepared);
    assert!(same_except_clock(&prepared, &b.state().await));
    a.send(&ClientMessage::Command(command(
        &prepared,
        Action::NextPage,
    )))
    .await;
    let res = a.result().await;
    assert_eq!(res.status, ResultStatus::Accepted);
    let started = a.state().await;
    assert_eq!(started.phase, Phase::Live);
    let sb = b.state().await;
    assert_eq!(sb.revision, started.revision);
    started
}

fn same_except_clock(x: &LoopbackState, y: &LoopbackState) -> bool {
    let mut y = y.clone();
    y.server_time_ms = x.server_time_ms;
    *x == y
}

#[test]
fn hello_gets_welcome_and_state() {
    let rig = Rig::new();
    let port = rig.port();
    rig.rt.block_on(async {
        let mut c = connect(port).await;
        let (welcome, state) = c.hello(ClientView::Stage).await;
        assert_eq!(welcome.protocol, 1);
        assert_eq!(welcome.band_id, rig.setup.config.band_id);
        assert_eq!(welcome.display_name, "Test stage");
        assert_eq!(state.phase, Phase::Idle);
        assert!(state.view.is_none() && state.position.is_none() && state.snapshot_id.is_none());
        assert!(state.recovery.is_none());
        assert!(!state.foot_switch.attached);
        assert!(state.server_time_ms > 1_700_000_000_000);
        // ping → pong with the same t; resync → state.
        c.send(&ClientMessage::Ping {
            t: serde_json::json!(41.5),
        })
        .await;
        match c.recv().await {
            ServerMessage::Pong(p) => assert_eq!(p.t, serde_json::json!(41.5)),
            other => panic!("expected pong, got {other:?}"),
        }
        c.send(&ClientMessage::Resync).await;
        assert!(same_except_clock(&state, &c.state().await));
        c.close().await;
    });
}

#[test]
fn nothing_but_hello_before_welcome_and_invalid_messages_keep_the_connection() {
    let rig = Rig::new();
    let port = rig.port();
    let status = rig.status();
    rig.rt.block_on(async {
        let mut c = connect(port).await;
        for msg in [
            ClientMessage::Resync,
            ClientMessage::Ping {
                t: serde_json::Value::Null,
            },
            ClientMessage::Command(command(&status, Action::NextPage)),
        ] {
            c.send(&msg).await;
            assert_eq!(c.error().await.code, ErrorCode::NotReady, "{msg:?}");
        }
        for (raw, code) in [
            ("{not json", ErrorCode::BadMessage),
            (r#"{"v":2,"type":"hello"}"#, ErrorCode::UnsupportedVersion),
            (r#"{"v":1,"type":"teleport"}"#, ErrorCode::BadMessage),
            (
                r#"{"v":1,"type":"hello","client_id":"01890a5d-ac96-774b-bcce-b302099a8057","protocol_versions":[2],"view":"stage"}"#,
                ErrorCode::UnsupportedVersion,
            ),
        ] {
            c.send_raw(raw).await;
            assert_eq!(c.error().await.code, code, "{raw}");
        }
        // Still open: hello works now, a second hello is refused.
        let (_, state) = c.hello(ClientView::Admin).await;
        assert_eq!(state.revision, status.revision);
        c.send(&ClientMessage::Hello(cs_protocol::Hello {
            client_id: uuid::Uuid::now_v7(),
            protocol_versions: vec![1],
            view: ClientView::Admin,
        }))
        .await;
        assert_eq!(c.error().await.code, ErrorCode::BadMessage);
        c.send_raw(r#"{"v":1,"type":"command","command_id":"x"}"#)
            .await;
        assert_eq!(c.error().await.code, ErrorCode::BadMessage);
        c.expect_silence(100).await;
    });
}

#[test]
fn accepted_command_answers_the_requester_and_broadcasts_state() {
    let rig = Rig::new();
    let port = rig.port();
    let show = rig.setup.show;
    rig.rt.block_on(async {
        let (mut a, mut b, _) = two_clients(port).await;
        let start = live(&mut a, &mut b, show).await;
        let cmd = command(&start, Action::NextPage);
        a.send(&ClientMessage::Command(cmd)).await;
        let res = a.result().await;
        assert_eq!(res.command_id, cmd.command_id);
        assert_eq!(res.status, ResultStatus::Accepted);
        assert_eq!(res.revision, start.revision + 1);
        assert!(res.reason.is_none());
        let sa = a.state().await;
        let sb = b.state().await;
        assert!(same_except_clock(&sa, &sb));
        assert_eq!(sb.revision, start.revision + 1);
        assert_ne!(sb.position, start.position);
        let view = sb.view.expect("view while a show is loaded");
        assert_eq!(view.revision, sb.revision);
        assert_eq!(Some(view.position), sb.position);
        // B gets no result for A's command.
        b.expect_silence(150).await;
    });
}

#[test]
fn duplicate_stale_and_boundary_never_broadcast() {
    let rig = Rig::new();
    let port = rig.port();
    let show = rig.setup.show;
    rig.rt.block_on(async {
        let (mut a, mut b, _) = two_clients(port).await;
        let start = live(&mut a, &mut b, show).await;

        // Boundary: PREV on the first page of the show.
        let prev = command(&start, Action::PrevPage);
        a.send(&ClientMessage::Command(prev)).await;
        let r = a.result().await;
        assert_eq!(
            (r.status, r.reason, r.revision),
            (
                ResultStatus::Rejected,
                Some(Reason::Boundary),
                start.revision
            )
        );

        // Accepted, then the same command again → duplicate with the original result.
        let next = command(&start, Action::NextPage);
        a.send(&ClientMessage::Command(next)).await;
        let first = a.result().await;
        assert_eq!(first.status, ResultStatus::Accepted);
        let after = a.state().await;
        assert_eq!(b.state().await.revision, after.revision);
        a.send(&ClientMessage::Command(next)).await;
        let dup = a.result().await;
        assert_eq!(dup.status, ResultStatus::Duplicate);
        assert_eq!(dup.revision, first.revision);

        // Stale: a new command with the old revision.
        let stale = command(&start, Action::NextPage);
        a.send(&ClientMessage::Command(stale)).await;
        let r = a.result().await;
        assert_eq!(
            (r.status, r.reason, r.revision),
            (ResultStatus::Rejected, Some(Reason::Stale), after.revision)
        );

        // Session mismatch.
        let mut wrong = command(&after, Action::NextPage);
        wrong.session_id = cs_live::SessionId(uuid::Uuid::now_v7());
        a.send(&ClientMessage::Command(wrong)).await;
        assert_eq!(a.result().await.reason, Some(Reason::SessionMismatch));

        // None of these broadcast anything.
        a.expect_silence(150).await;
        b.expect_silence(50).await;
        let now = a_status(port);
        assert_eq!(now.revision, after.revision);
        assert_eq!(now.position, after.position);
    });
}

fn a_status(port: u16) -> LoopbackState {
    serde_json::from_slice(&get(port, "/api/v1/status").body).expect("status")
}

#[test]
fn load_show_rules_and_one_request_in_flight() {
    let rig = Rig::new();
    let port = rig.port();
    let show = rig.setup.show;
    rig.rt.block_on(async {
        let (mut a, mut b, idle) = two_clients(port).await;
        // Unknown show → load_result not ok, nothing broadcast.
        let r = a.load_show(cs_domain::id::ShowId::new_v7()).await;
        assert!(!r.ok);
        assert!(r.error.is_some());
        b.expect_silence(100).await;

        // A burst: load_show followed at once by commands. Every message is answered; while
        // the load is unanswered the commands are refused with `busy` (not queued).
        a.send(&ClientMessage::LoadShow(cs_protocol::LoadShow {
            request_id: uuid::Uuid::now_v7(),
            show_id: show,
        }))
        .await;
        let burst = 20;
        for _ in 0..burst {
            a.send(&ClientMessage::Command(command(&idle, Action::NextPage)))
                .await;
        }
        let (mut busy, mut results, mut loaded, mut states) = (0, 0, 0, 0);
        while busy + results < burst || loaded == 0 || states == 0 {
            match a.recv().await {
                ServerMessage::Error(e) => {
                    assert_eq!(e.code, ErrorCode::Busy);
                    busy += 1;
                }
                ServerMessage::Result(_) => results += 1,
                ServerMessage::LoadResult(r) => {
                    assert!(r.ok, "{r:?}");
                    loaded += 1;
                }
                ServerMessage::State(_) => states += 1,
                other => panic!("unexpected {other:?}"),
            }
        }
        assert!(busy > 0, "no command was refused as busy");
        a.expect_silence(100).await;
        assert_eq!(
            states, 1,
            "one state for the load (the stale commands change nothing)"
        );
        let prepared = b.state().await;
        assert_eq!(prepared.phase, Phase::Prepared);

        // load_show while live is refused.
        a.send(&ClientMessage::Command(command(
            &prepared,
            Action::NextPage,
        )))
        .await;
        // Drain: the stale burst results (if any were accepted) do not matter here.
        let started = loop {
            match a.recv().await {
                ServerMessage::State(s) if s.phase == Phase::Live => break s,
                _ => {}
            }
        };
        let _ = b.state().await;
        let r = a.load_show(show).await;
        assert!(!r.ok);
        assert!(r.error.expect("error").contains("Live"));
        b.expect_silence(100).await;
        assert_eq!(a_status(port).revision, started.revision);
    });
}

/// ADR-0013 defence in depth (M3.3e): a show with a page that fails the stage check is not
/// loaded; the requester gets a readable reason naming the song and page; the loaded show,
/// its state and the snapshot files stay as they are.
#[test]
fn load_show_with_an_unfit_page_is_refused_and_the_current_show_stays() {
    let rig = Rig::new();
    let port = rig.port();
    let show = rig.setup.show;
    let snapshot_dir = rig.setup.config.snapshot_dir();
    let files = || {
        std::fs::read_dir(&snapshot_dir)
            .expect("snapshot dir")
            .count()
    };
    rig.rt.block_on(async {
        let (mut a, mut b, _) = two_clients(port).await;
        let started = live(&mut a, &mut b, show).await;
        a.send(&ClientMessage::Command(command(&started, Action::EndShow)))
            .await;
        assert_eq!(a.result().await.status, ResultStatus::Accepted);
        let ended = a.state().await;
        assert_eq!(ended.phase, Phase::Ended);
        let _ = b.state().await;
        let before = files();

        // The page is changed in the stage DB (e.g. an import of an older band folder).
        let page = common::make_unfit_in_db(&rig.setup.config, show);
        let r = a.load_show(show).await;
        assert!(!r.ok);
        let error = r.error.expect("error");
        for part in [
            "the show cannot be loaded".to_owned(),
            format!("song \"{}\"", page.song_title),
            format!("arrangement \"{}\"", page.arrangement_name),
            format!("page {}:", page.number),
            "a line is too wide".to_owned(),
        ] {
            assert!(error.contains(&part), "{part:?} missing in {error:?}");
        }
        a.expect_silence(100).await;
        b.expect_silence(100).await;
        let now = a_status(port);
        assert!(same_except_clock(&now, &ended), "{now:?}");
        assert_eq!(files(), before, "no snapshot file written");
    });
}

#[test]
fn foot_switch_status_and_gestures_reach_every_client() {
    let rig = Rig::new();
    let port = rig.port();
    let show = rig.setup.show;
    let handle = rig.service.as_ref().expect("running").handle();
    rig.rt.block_on(async {
        let (mut a, mut b, _) = two_clients(port).await;
        assert!(handle.foot_switch_attached(true));
        assert!(a.state().await.foot_switch.attached);
        assert!(b.state().await.foot_switch.attached);
        assert!(a_status(port).foot_switch.attached);
        // Same value again: no broadcast.
        assert!(handle.foot_switch_attached(true));
        a.expect_silence(100).await;

        let start = live(&mut a, &mut b, show).await;
        assert!(handle.gesture(GestureEvent {
            gesture: Gesture::NextPage,
            stamp: None,
        }));
        let sa = a.state().await;
        assert_eq!(sa.revision, start.revision + 1);
        assert_eq!(b.state().await.revision, sa.revision);

        assert!(handle.foot_switch_attached(false));
        assert!(!a.state().await.foot_switch.attached);
        assert!(!b.state().await.foot_switch.attached);
    });
}

#[test]
fn oversized_message_closes_the_connection() {
    let rig = Rig::new();
    let port = rig.port();
    rig.rt.block_on(async {
        let mut c = connect(port).await;
        let _ = c.hello(ClientView::Stage).await;
        let big = format!(
            r#"{{"v":1,"type":"ping","t":"{}"}}"#,
            "x".repeat(cs_protocol::MAX_MESSAGE_BYTES)
        );
        c.send_raw(&big).await;
        assert!(c.closed_by_server().await);
        // Others are unaffected.
        let mut d = connect(port).await;
        let _ = d.hello(ClientView::Stage).await;
    });
}

#[test]
fn host_and_origin_checks() {
    let rig = Rig::new();
    let port = rig.port();
    for host in [
        "evil.example".to_owned(),
        format!("evil.example:{port}"),
        format!("127.0.0.1:{}", port.wrapping_add(1)),
        "127.0.0.1".to_owned(),
        format!("192.168.1.10:{port}"),
    ] {
        for path in ["/api/v1/status", "/", "/ws", "/api/v1/shows"] {
            let r = http(port, "GET", path, &host);
            assert_eq!(r.status, 403, "{host} {path}");
        }
    }
    assert_eq!(
        http(port, "GET", "/api/v1/status", &format!("localhost:{port}")).status,
        200
    );
    // HTTP is read-only.
    let r = http(port, "POST", "/api/v1/status", &format!("127.0.0.1:{port}"));
    assert_eq!(r.status, 405);
    let r = http(port, "PUT", "/index.html", &format!("127.0.0.1:{port}"));
    assert_eq!(r.status, 405);

    rig.rt.block_on(async {
        let host = format!("evil.example:{port}");
        let e = connect_with(port, &[("host", &host)])
            .await
            .err()
            .expect("bad Host refused");
        assert_eq!(refused_status(&e), Some(403), "{e}");
        for origin in [
            "http://evil.example".to_owned(),
            format!("http://127.0.0.1:{}", port.wrapping_add(1)),
            format!("https://127.0.0.1:{port}"),
            "null".to_owned(),
        ] {
            let e = connect_with(port, &[("origin", &origin)])
                .await
                .err()
                .expect("bad Origin refused");
            assert_eq!(refused_status(&e), Some(403), "{origin}: {e}");
        }
        for origin in [
            format!("http://127.0.0.1:{port}"),
            format!("http://localhost:{port}"),
        ] {
            let mut c = connect_with(port, &[("origin", &origin)])
                .await
                .expect("same origin");
            let _ = c.hello(ClientView::Stage).await;
        }
        // No Origin (non-browser tool) is fine.
        let mut c = connect(port).await;
        let _ = c.hello(ClientView::Admin).await;
    });
}

#[test]
fn snapshot_endpoint_serves_the_verified_file() {
    let rig = Rig::new();
    let port = rig.port();
    let show = rig.setup.show;
    let id = rig.rt.block_on(async {
        let mut a = connect(port).await;
        let _ = a.hello(ClientView::Admin).await;
        assert!(a.load_show(show).await.ok);
        a.state().await.snapshot_id.expect("snapshot id")
    });
    let r = get(port, &format!("/api/v1/snapshots/{id}"));
    assert_eq!(r.status, 200);
    assert_eq!(
        r.headers.get("cache-control").map(String::as_str),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(
        r.headers.get("content-type").map(String::as_str),
        Some("application/json")
    );
    let snap = Snapshot::from_bytes(&r.body).expect("verifies (hash of the body = id)");
    assert_eq!(snap.id(), id);
    let file =
        std::fs::read(rig.setup.config.snapshot_dir().join(format!("{id}.json"))).expect("file");
    assert_eq!(r.body, file, "served byte for byte");

    assert_eq!(
        get(port, &format!("/api/v1/snapshots/{}", "0".repeat(64))).status,
        404
    );
    for bad in [
        "abc".to_owned(),
        id.to_uppercase(),
        format!("{id}0"),
        "..%2F..%2Fconfig.json".to_owned(),
        format!("{id}.json"),
    ] {
        assert_eq!(
            get(port, &format!("/api/v1/snapshots/{bad}")).status,
            400,
            "{bad}"
        );
    }
}

#[test]
fn shows_are_listed_sorted_by_name() {
    let rig = Rig::new();
    let r = get(rig.port(), "/api/v1/shows");
    assert_eq!(r.status, 200);
    let shows: Vec<cs_protocol::ShowSummary> = serde_json::from_slice(&r.body).expect("shows");
    let fixture = cs_fixture_gen::generate(&cs_fixture_gen::Spec::default()).expect("fixture");
    let mut expected: Vec<cs_protocol::ShowSummary> = fixture.bands[0]
        .data
        .library
        .shows
        .iter()
        .map(|s| cs_protocol::ShowSummary {
            id: s.id,
            name: s.name.clone(),
            set_count: u32::try_from(s.sets.len()).expect("count"),
        })
        .collect();
    expected.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    assert!(!expected.is_empty());
    assert_eq!(shows, expected);
    assert!(shows.iter().any(|s| s.id == rig.setup.show));
    // Unknown API paths are not served from the web root.
    assert_eq!(get(rig.port(), "/api/v1/nothing").status, 404);
}

#[test]
fn static_files_from_the_web_root_without_traversal() {
    let rig = Rig::new();
    let port = rig.port();
    // Nothing there yet.
    let r = get(port, "/");
    assert_eq!(r.status, 404);

    let root = rig.web_root().to_owned();
    std::fs::create_dir_all(root.join("assets")).expect("web root");
    std::fs::write(root.join("index.html"), "<!doctype html>stage").expect("index");
    std::fs::write(root.join("assets").join("app.js"), "console.log(1)").expect("js");
    let secret = root.parent().expect("parent").join("secret.txt");
    std::fs::write(&secret, "top secret").expect("secret");

    let r = get(port, "/");
    assert_eq!((r.status, r.text().as_str()), (200, "<!doctype html>stage"));
    assert_eq!(
        r.headers.get("content-type").map(String::as_str),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(get(port, "/admin").text(), "<!doctype html>stage");
    let r = get(port, "/assets/app.js");
    assert_eq!(r.status, 200);
    assert!(r.headers["content-type"].starts_with("text/javascript"));
    std::fs::write(root.join("admin.html"), "admin page").expect("admin");
    assert_eq!(get(port, "/admin").text(), "admin page");

    for attack in [
        "/../secret.txt",
        "/assets/../../secret.txt",
        "/%2e%2e/secret.txt",
        "/%2E%2E/secret.txt",
        "/assets/..%2f..%2fsecret.txt",
        "/..%5csecret.txt",
        "/..\\secret.txt",
        "/./index.html",
        "//secret.txt",
        "/assets/",
        "/missing.html",
    ] {
        let r = get(port, attack);
        assert!(
            r.status == 404 || r.status == 400,
            "{attack}: {} {}",
            r.status,
            r.text()
        );
        assert!(!r.text().contains("top secret"), "{attack}");
    }
}

#[test]
fn restart_restores_the_state_over_http() {
    let mut rig = Rig::new();
    let port = rig.port();
    let show = rig.setup.show;
    let before = rig.rt.block_on(async {
        let (mut a, mut b, _) = two_clients(port).await;
        let mut s = live(&mut a, &mut b, show).await;
        for action in [
            Action::NextPage,
            Action::NextSong,
            Action::Blackout { on: true },
        ] {
            a.send(&ClientMessage::Command(command(&s, action))).await;
            assert_eq!(a.result().await.status, ResultStatus::Accepted);
            s = a.state().await;
        }
        s
    });
    rig.stop();
    rig.start();
    let port2 = rig.port();
    let after = rig.status();
    assert_eq!(after.session_id, before.session_id);
    assert_eq!(after.phase, Phase::Live);
    assert!(after.blackout);
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.position, before.position);
    assert_eq!(after.snapshot_id, before.snapshot_id);
    assert_eq!(after.view, before.view);
    assert!(after.recovery.is_none());
    // And a client connecting now gets the same state.
    rig.rt.block_on(async {
        let mut c = connect(port2).await;
        let (_, s) = c.hello(ClientView::Stage).await;
        assert!(same_except_clock(&after, &s));
    });
}
