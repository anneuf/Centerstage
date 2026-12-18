use cs_live::{Action, Command, CommandId, Outcome, Phase, Position, Reason, SessionId};
use serde_json::json;
use uuid::Uuid;

use super::*;

const A: &str = "01890a5d-ac96-774b-bcce-b302099a8057";
const B: &str = "01890a5d-ac96-774b-bcce-b302099a8058";

fn uuid(s: &str) -> Uuid {
    s.parse().expect("uuid")
}

#[test]
fn hello_parses_and_ignores_unknown_fields() {
    let m = parse_client(&format!(
        r#"{{"v":1,"type":"hello","client_id":"{A}","protocol_versions":[1,2],"view":"admin","extra":true}}"#
    ))
    .expect("hello");
    let ClientMessage::Hello(h) = m else {
        panic!("not hello: {m:?}")
    };
    assert_eq!(h.client_id, uuid(A));
    assert_eq!(h.view, ClientView::Admin);
    assert!(h.supports_current());
    let h = Hello {
        protocol_versions: vec![2],
        ..h
    };
    assert!(!h.supports_current());
}

#[test]
fn command_is_the_unchanged_cs_live_command_json() {
    let cmd = Command {
        command_id: CommandId(uuid(A)),
        session_id: SessionId(uuid(B)),
        expected_revision: 7,
        action: Action::Goto {
            set_index: 1,
            entry_id: None,
            page: 2,
        },
    };
    let wire = ClientMessage::Command(cmd).to_json();
    let mut expected = serde_json::to_value(cmd).expect("cmd");
    let obj = expected.as_object_mut().expect("object");
    obj.insert("v".into(), json!(1));
    obj.insert("type".into(), json!("command"));
    assert_eq!(
        serde_json::from_str::<Value>(&wire).expect("json"),
        expected
    );
    assert_eq!(
        parse_client(&wire).expect("parse"),
        ClientMessage::Command(cmd)
    );

    // Without args, with unknown fields.
    let m = parse_client(&format!(
        r#"{{"v":1,"type":"command","command_id":"{A}","session_id":"{B}","expected_revision":3,"action":"next_page","x":1}}"#
    ))
    .expect("command");
    let ClientMessage::Command(c) = m else {
        panic!("not a command")
    };
    assert_eq!(c.action, Action::NextPage);
    assert_eq!(c.expected_revision, 3);
}

#[test]
fn other_client_messages_parse() {
    assert_eq!(
        parse_client(r#"{"v":1,"type":"resync"}"#).expect("resync"),
        ClientMessage::Resync
    );
    assert_eq!(
        parse_client(r#"{"v":1,"type":"ping","t":{"a":[1.5]}}"#).expect("ping"),
        ClientMessage::Ping {
            t: json!({"a":[1.5]})
        }
    );
    let m = parse_client(&format!(
        r#"{{"v":1,"type":"load_show","request_id":"{A}","show_id":"{B}"}}"#
    ))
    .expect("load_show");
    assert_eq!(
        m,
        ClientMessage::LoadShow(LoadShow {
            request_id: uuid(A),
            show_id: B.parse().expect("show id"),
        })
    );
    // Round trip of every variant through to_json.
    for m in [
        m,
        ClientMessage::Resync,
        ClientMessage::Ping { t: json!(12) },
        ClientMessage::Hello(Hello {
            client_id: uuid(A),
            protocol_versions: vec![1],
            view: ClientView::Stage,
        }),
    ] {
        assert_eq!(parse_client(&m.to_json()).expect("round trip"), m);
    }
}

#[test]
fn invalid_client_messages_map_to_error_codes() {
    let cases = [
        ("not json", ErrorCode::BadMessage),
        ("[1]", ErrorCode::BadMessage),
        (r#"{"type":"resync"}"#, ErrorCode::BadMessage),
        (r#"{"v":2,"type":"resync"}"#, ErrorCode::UnsupportedVersion),
        (
            r#"{"v":"1","type":"resync"}"#,
            ErrorCode::UnsupportedVersion,
        ),
        (r#"{"v":1}"#, ErrorCode::BadMessage),
        (r#"{"v":1,"type":"jump"}"#, ErrorCode::BadMessage),
        (r#"{"v":1,"type":"state"}"#, ErrorCode::BadMessage),
        (
            r#"{"v":1,"type":"hello","client_id":"x","protocol_versions":[1],"view":"stage"}"#,
            ErrorCode::BadMessage,
        ),
        (
            r#"{"v":1,"type":"command","command_id":"01890a5d-ac96-774b-bcce-b302099a8057"}"#,
            ErrorCode::BadMessage,
        ),
        (
            r#"{"v":1,"type":"hello","client_id":"01890a5d-ac96-774b-bcce-b302099a8057","protocol_versions":[1],"view":"musician"}"#,
            ErrorCode::BadMessage,
        ),
    ];
    for (text, code) in cases {
        let e = parse_client(text).expect_err(text);
        assert_eq!(e.code, code, "{text}: {e}");
        let msg = e.to_message().to_json();
        let back = parse_server(&msg).expect("error message parses");
        assert!(matches!(back, ServerMessage::Error(ErrorMessage { code: c, .. }) if c == code));
    }
}

fn state() -> LoopbackState {
    LoopbackState {
        session_id: SessionId(uuid(A)),
        phase: Phase::Live,
        blackout: false,
        revision: 42,
        position: Some(Position {
            set_index: 1,
            entry_index: 3,
            entry_id: None,
            page: 2,
        }),
        snapshot_id: Some("a".repeat(64)),
        view: None,
        recovery: None,
        foot_switch: FootSwitchStatus { attached: true },
        server_time_ms: 1_764_500_000_000,
    }
}

#[test]
fn state_message_matches_the_contract_shape() {
    let v: Value =
        serde_json::from_str(&ServerMessage::State(Box::new(state())).to_json()).expect("json");
    assert_eq!(v["v"], 1);
    assert_eq!(v["type"], "state");
    assert_eq!(v["phase"], "live");
    assert_eq!(v["revision"], 42);
    assert_eq!(
        v["position"],
        json!({"set_index":1,"entry_index":3,"entry_id":null,"page":2})
    );
    assert_eq!(v["foot_switch"], json!({"attached": true}));
    // Optional values are present as null, not omitted.
    assert!(v.get("view").is_some_and(Value::is_null));
    assert!(v.get("recovery").is_some_and(Value::is_null));
    assert_eq!(
        parse_server(&ServerMessage::State(Box::new(state())).to_json()).expect("parse"),
        ServerMessage::State(Box::new(state()))
    );
}

#[test]
fn results_follow_the_engine_outcome() {
    let id = CommandId(uuid(A));
    let accepted = Applied {
        outcome: Outcome::Accepted {
            revision: 5,
            changed: true,
        },
        duplicate: false,
    };
    let r = CommandResult::from_applied(id, &accepted);
    assert_eq!(
        (r.status, r.reason, r.revision),
        (ResultStatus::Accepted, None, 5)
    );
    let v: Value = serde_json::from_str(&ServerMessage::Result(r).to_json()).expect("json");
    assert_eq!(
        v,
        json!({"v":1,"type":"result","command_id":A,"status":"accepted","revision":5})
    );

    let dup = Applied {
        duplicate: true,
        ..accepted
    };
    assert_eq!(
        CommandResult::from_applied(id, &dup).status,
        ResultStatus::Duplicate
    );
    let rejected = Applied {
        outcome: Outcome::Rejected {
            reason: Reason::Stale,
            revision: 9,
        },
        duplicate: false,
    };
    let r = CommandResult::from_applied(id, &rejected);
    assert_eq!(
        (r.status, r.reason, r.revision),
        (ResultStatus::Rejected, Some(Reason::Stale), 9)
    );
    let v: Value = serde_json::from_str(&ServerMessage::Result(r).to_json()).expect("json");
    assert_eq!(v["reason"], "stale");
}

#[test]
fn every_server_message_round_trips() {
    let msgs = [
        ServerMessage::Welcome(Welcome {
            server_version: "0.0.0".into(),
            protocol: 1,
            band_id: A.parse().expect("band"),
            display_name: "Stage".into(),
        }),
        ServerMessage::State(Box::new(state())),
        ServerMessage::LoadResult(LoadResult {
            request_id: uuid(B),
            ok: false,
            error: Some("not allowed in phase Live".into()),
        }),
        ServerMessage::LoadResult(LoadResult {
            request_id: uuid(B),
            ok: true,
            error: None,
        }),
        ServerMessage::Pong(Pong {
            t: json!(3),
            server_time_ms: 1,
        }),
        ServerMessage::error(ErrorCode::Busy, "one command at a time"),
    ];
    for m in msgs {
        let text = m.to_json();
        assert!(text.starts_with(r#"{"v":1,"type":""#), "{text}");
        assert_eq!(parse_server(&text).expect(&text), m);
    }
    let v: Value = serde_json::from_str(
        &ServerMessage::LoadResult(LoadResult {
            request_id: uuid(B),
            ok: true,
            error: None,
        })
        .to_json(),
    )
    .expect("json");
    assert!(v.get("error").is_none(), "error omitted when ok");
}
