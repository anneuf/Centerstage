//! Line-delimited JSON control channel on stdin/stdout.
//!
//! **Development/test harness only** (M2.3), enabled with `--control-stdin`; the product
//! interface is the loopback API ([`crate::loopback`], M2.7). One request per line on stdin,
//! one response line per request on stdout, written and flushed only after the result is
//! persisted. State changes made here are broadcast to WebSocket clients like any other.
//!
//! Requests (`op`):
//!
//! ```json
//! {"op":"status"}
//! {"op":"load_show","show_id":"<uuid>"}
//! {"op":"local","action":"next_page"}
//! {"op":"local","action":"goto","args":{"set_index":0,"entry_id":"<uuid>","page":2}}
//! {"op":"command","command":{"command_id":"<uuid>","session_id":"<uuid>","expected_revision":3,"action":"next_page"}}
//! ```
//!
//! `local` builds a command from the current revision with a fresh command ID (like a foot
//! switch); `command` passes a complete `cs-live` command (session, revision, dedup checks).
//! Responses: `{"ok":true,"op":...,"state":{...},...}` or `{"ok":false,"op":...,"error":"..."}`.
//! On start the server writes one `{"event":"ready","http_port":<port>,...}` line; the end of
//! stdin stops the server.

use cs_domain::id::ShowId;
use cs_live::{Action, Command, Outcome, Phase, Position, SessionId, View};
use serde::{Deserialize, Serialize};

use crate::server::{Recovery, StageServer};

/// One request line.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status,
    LoadShow { show_id: ShowId },
    Local(LocalAction),
    Command { command: Command },
}

/// `{"op":"local", "action": ..., "args": ...}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LocalAction {
    #[serde(flatten)]
    pub action: Action,
}

/// The state part of every response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateLine {
    pub session_id: SessionId,
    pub phase: Phase,
    pub blackout: bool,
    pub revision: u64,
    pub position: Option<Position>,
    pub snapshot_id: Option<String>,
}

impl StateLine {
    #[must_use]
    pub fn of(server: &StageServer) -> Self {
        let s = server.state();
        StateLine {
            session_id: s.session_id,
            phase: s.phase,
            blackout: s.blackout,
            revision: s.revision,
            position: s.position,
            snapshot_id: server.snapshot().map(|s| s.id().to_owned()),
        }
    }
}

/// One response line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Response {
    Ok {
        ok: bool,
        op: &'static str,
        state: StateLine,
        #[serde(skip_serializing_if = "Option::is_none")]
        outcome: Option<Outcome>,
        #[serde(skip_serializing_if = "Option::is_none")]
        duplicate: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        view: Option<Box<View>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        recovery: Option<Recovery>,
    },
    Err {
        ok: bool,
        op: &'static str,
        error: String,
    },
}

/// The `ready` line written once after start/restore (after the HTTP port is bound).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ready {
    pub event: &'static str,
    pub display_name: String,
    /// The bound loopback HTTP/WebSocket port on `127.0.0.1`.
    pub http_port: u16,
    pub state: StateLine,
    pub recovery: Option<Recovery>,
}

impl Ready {
    #[must_use]
    pub fn of(server: &StageServer, http_port: u16) -> Self {
        Ready {
            event: "ready",
            display_name: server.config().display_name.clone(),
            http_port,
            state: StateLine::of(server),
            recovery: server.recovery().cloned(),
        }
    }
}

fn ok(server: &StageServer, op: &'static str) -> Response {
    Response::Ok {
        ok: true,
        op,
        state: StateLine::of(server),
        outcome: None,
        duplicate: None,
        view: None,
        recovery: None,
    }
}

fn err(op: &'static str, error: impl ToString) -> Response {
    Response::Err {
        ok: false,
        op,
        error: error.to_string(),
    }
}

/// Handles one request line. Returns after anything it changed is persisted.
pub fn handle_line(server: &mut StageServer, line: &str) -> Response {
    let req: Request = match serde_json::from_str(line) {
        Ok(r) => r,
        Err(e) => return err("invalid", format!("invalid request: {e}")),
    };
    match req {
        Request::Status => {
            let mut r = ok(server, "status");
            if let Response::Ok { view, recovery, .. } = &mut r {
                *view = server.view().map(Box::new);
                *recovery = server.recovery().cloned();
            }
            r
        }
        Request::LoadShow { show_id } => match server.load_show(show_id) {
            Ok(_) => ok(server, "load_show"),
            Err(e) => err("load_show", e),
        },
        Request::Local(LocalAction { action }) => {
            let cmd = server.local_command(action);
            command(server, "local", &cmd)
        }
        Request::Command { command: cmd } => command(server, "command", &cmd),
    }
}

fn command(server: &mut StageServer, op: &'static str, cmd: &Command) -> Response {
    match server.apply(cmd) {
        Ok(applied) => {
            let mut r = ok(server, op);
            if let Response::Ok {
                outcome, duplicate, ..
            } = &mut r
            {
                *outcome = Some(applied.outcome);
                *duplicate = Some(applied.duplicate);
            }
            r
        }
        Err(e) => err(op, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_parse() {
        assert_eq!(
            serde_json::from_str::<Request>(r#"{"op":"status"}"#).expect("status"),
            Request::Status
        );
        assert_eq!(
            serde_json::from_str::<Request>(r#"{"op":"local","action":"next_page"}"#)
                .expect("local"),
            Request::Local(LocalAction {
                action: Action::NextPage
            })
        );
        assert_eq!(
            serde_json::from_str::<Request>(
                r#"{"op":"local","action":"blackout","args":{"on":true}}"#
            )
            .expect("local args"),
            Request::Local(LocalAction {
                action: Action::Blackout { on: true }
            })
        );
        let cmd = r#"{"op":"command","command":{"command_id":"01890a5d-ac96-774b-bcce-b302099a8057",
            "session_id":"01890a5d-ac96-774b-bcce-b302099a8058","expected_revision":3,
            "action":"prev_song"}}"#;
        let Request::Command { command } = serde_json::from_str(cmd).expect("command") else {
            panic!("not a command");
        };
        assert_eq!(command.expected_revision, 3);
        assert_eq!(command.action, Action::PrevSong);
        assert!(serde_json::from_str::<Request>(r#"{"op":"next"}"#).is_err());
    }
}
