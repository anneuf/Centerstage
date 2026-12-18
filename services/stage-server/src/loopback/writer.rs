//! The single writer: one OS thread owns the [`StageServer`] and handles [`Work`] items one at a
//! time (WebSocket messages, HTTP reads, stdin control lines, foot-switch gestures and
//! attach/detach). Everything it changes is persisted by `StageServer` before a reply or a
//! `state` broadcast leaves this thread.
//!
//! Broadcast rule: after each work item the writer compares the broadcast-relevant part of the
//! state (revision, phase, blackout, position, snapshot, recovery, foot switch); if it changed,
//! one `state` goes to every welcomed connection. A rejected or duplicate command changes at
//! most the dedup memory, so it never broadcasts. Replies (`result`, `load_result`) are queued
//! to the requester **before** the broadcast, so a requester always sees its `result` first.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use cs_domain::asset::{Asset, AssetHash};
use cs_live::{Command, Phase, Position};
use cs_protocol::{
    CommandResult, FootSwitchStatus, Hello, LoadResult, LoadShow, LoopbackState, Recovery,
    ServerMessage, ShowSummary, Welcome,
};
use tokio::sync::{mpsc, oneshot};

use crate::control::{Ready, handle_line};
use crate::input::{self, GestureEvent};
use crate::log::log;
use crate::server::{ServerError, StageServer};

/// Connection identifier (process-unique).
pub(crate) type ConnId = u64;

/// Outbound queue length per connection. A connection whose queue is full is dropped (it
/// reconnects and receives a fresh `state`); the writer never waits for a slow client.
pub(crate) const OUTBOUND_CAPACITY: usize = 64;

/// One text message for a connection.
#[derive(Debug)]
pub(crate) struct Outbound {
    pub text: Arc<str>,
    /// This message answers the connection's request in flight (`result`, `load_result`, or
    /// an `error` instead of them).
    pub completes: bool,
}

/// Work for the writer thread.
pub(crate) enum Work {
    /// A valid `hello`: register the connection, send `welcome` + `state`.
    Hello {
        conn: ConnId,
        hello: Hello,
        tx: mpsc::Sender<Outbound>,
    },
    Command {
        conn: ConnId,
        cmd: Command,
    },
    LoadShow {
        conn: ConnId,
        req: LoadShow,
    },
    Resync {
        conn: ConnId,
    },
    Disconnect {
        conn: ConnId,
    },
    Status {
        reply: oneshot::Sender<LoopbackState>,
    },
    Shows {
        reply: oneshot::Sender<Result<Vec<ShowSummary>, String>>,
    },
    /// Asset metadata by hash (`GET /api/v1/assets/{hash}`).
    Asset {
        hash: AssetHash,
        reply: oneshot::Sender<Result<Option<Asset>, String>>,
    },
    /// A stdin control line (`--control-stdin` harness).
    ControlLine(String),
    Gesture(GestureEvent),
    FootSwitch {
        attached: bool,
    },
    Shutdown,
}

/// Wall clock in Unix milliseconds.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// What a `state` broadcast depends on (everything but the clock).
#[derive(Debug, Clone, PartialEq, Eq)]
struct BroadcastKey {
    revision: u64,
    phase: Phase,
    blackout: bool,
    position: Option<Position>,
    snapshot_id: Option<String>,
    recovery: Option<String>,
    attached: bool,
}

struct Writer {
    server: StageServer,
    conns: HashMap<ConnId, mpsc::Sender<Outbound>>,
    attached: bool,
    /// Write the stdin harness lines (`ready`, responses) to stdout.
    control_stdout: bool,
}

/// Runs the writer until [`Work::Shutdown`] (or stdout loss in control mode), then closes the
/// stage DB. `done` is signalled after the store is closed.
pub(crate) fn run(
    server: StageServer,
    mut rx: mpsc::UnboundedReceiver<Work>,
    done: oneshot::Sender<()>,
    port: u16,
    control_stdout: bool,
) -> Result<(), ServerError> {
    let mut w = Writer {
        server,
        conns: HashMap::new(),
        attached: false,
        control_stdout,
    };
    let mut running = !control_stdout || emit(&Ready::of(&w.server, port));
    let mut key = w.key();
    while running {
        let Some(work) = rx.blocking_recv() else {
            break;
        };
        running = w.handle(work);
        let now = w.key();
        if now != key {
            w.broadcast_state();
            key = now;
        }
    }
    drop(rx); // later senders get an error at once
    let Writer { server, conns, .. } = w;
    drop(conns); // connection tasks see their queue closed and end
    let result = server.close();
    let _ = done.send(());
    result
}

impl Writer {
    fn key(&self) -> BroadcastKey {
        let s = self.server.state();
        BroadcastKey {
            revision: s.revision,
            phase: s.phase,
            blackout: s.blackout,
            position: s.position,
            snapshot_id: self.server.snapshot().map(|s| s.id().to_owned()),
            recovery: self.server.recovery().map(|r| r.reason.clone()),
            attached: self.attached,
        }
    }

    fn loopback_state(&self) -> LoopbackState {
        let s = self.server.state();
        LoopbackState {
            session_id: s.session_id,
            phase: s.phase,
            blackout: s.blackout,
            revision: s.revision,
            position: s.position,
            snapshot_id: self.server.snapshot().map(|s| s.id().to_owned()),
            view: self.server.view(),
            recovery: self.server.recovery().map(|r| Recovery {
                snapshot_id: r.snapshot_id.clone(),
                reason: r.reason.clone(),
            }),
            foot_switch: FootSwitchStatus {
                attached: self.attached,
            },
            server_time_ms: now_ms(),
        }
    }

    fn state_text(&self) -> Arc<str> {
        Arc::from(ServerMessage::State(Box::new(self.loopback_state())).to_json())
    }

    /// Queues `text` for `conn`; drops the connection if its queue is full or gone.
    fn send(&mut self, conn: ConnId, text: Arc<str>, completes: bool) {
        let Some(tx) = self.conns.get(&conn) else {
            return;
        };
        if let Err(e) = tx.try_send(Outbound { text, completes }) {
            if matches!(e, mpsc::error::TrySendError::Full(_)) {
                log(
                    "WARN",
                    &format!("client {conn} does not keep up: connection dropped"),
                );
            }
            self.conns.remove(&conn);
        }
    }

    fn reply(&mut self, conn: ConnId, msg: &ServerMessage) {
        self.send(conn, Arc::from(msg.to_json()), true);
    }

    fn broadcast_state(&mut self) {
        if self.conns.is_empty() {
            return;
        }
        let text = self.state_text();
        let ids: Vec<ConnId> = self.conns.keys().copied().collect();
        for id in ids {
            self.send(id, Arc::clone(&text), false);
        }
    }

    /// Handles one work item; `false` stops the writer.
    fn handle(&mut self, work: Work) -> bool {
        match work {
            Work::Shutdown => return false,
            Work::Hello { conn, hello, tx } => {
                log(
                    "INFO",
                    &format!(
                        "client {conn} connected: {} ({:?})",
                        hello.client_id, hello.view
                    ),
                );
                self.conns.insert(conn, tx);
                let cfg = self.server.config();
                let welcome = ServerMessage::Welcome(Welcome {
                    server_version: env!("CARGO_PKG_VERSION").to_owned(),
                    protocol: cs_protocol::PROTOCOL_VERSION,
                    band_id: cfg.band_id,
                    display_name: cfg.display_name.clone(),
                });
                self.send(conn, Arc::from(welcome.to_json()), false);
                let state = self.state_text();
                self.send(conn, state, false);
            }
            Work::Command { conn, cmd } => {
                let msg = match self.server.apply(&cmd) {
                    Ok(applied) => {
                        ServerMessage::Result(CommandResult::from_applied(cmd.command_id, &applied))
                    }
                    Err(e) => {
                        log("WARN", &format!("command from client {conn}: {e}"));
                        ServerMessage::error(cs_protocol::ErrorCode::Internal, e.to_string())
                    }
                };
                self.reply(conn, &msg);
            }
            Work::LoadShow { conn, req } => {
                let result = self.server.load_show(req.show_id);
                if let Err(e) = &result {
                    log(
                        "WARN",
                        &format!("load show {} (client {conn}): {e}", req.show_id),
                    );
                } else {
                    log(
                        "INFO",
                        &format!("show {} loaded (client {conn})", req.show_id),
                    );
                }
                let msg = ServerMessage::LoadResult(LoadResult {
                    request_id: req.request_id,
                    ok: result.is_ok(),
                    error: result.err().map(|e| e.to_string()),
                });
                self.reply(conn, &msg);
            }
            Work::Resync { conn } => {
                let state = self.state_text();
                self.send(conn, state, false);
            }
            Work::Disconnect { conn } => {
                if self.conns.remove(&conn).is_some() {
                    log("INFO", &format!("client {conn} disconnected"));
                }
            }
            Work::Status { reply } => {
                let _ = reply.send(self.loopback_state());
            }
            Work::Shows { reply } => {
                let shows = self
                    .server
                    .list_shows()
                    .map(|shows| {
                        shows
                            .into_iter()
                            .map(|s| ShowSummary {
                                id: s.id,
                                name: s.name,
                                set_count: u32::try_from(s.sets.len()).unwrap_or(u32::MAX),
                            })
                            .collect()
                    })
                    .map_err(|e| e.to_string());
                let _ = reply.send(shows);
            }
            Work::Asset { hash, reply } => {
                let _ = reply.send(self.server.asset(&hash).map_err(|e| e.to_string()));
            }
            Work::ControlLine(line) => {
                if line.trim().is_empty() {
                    return true;
                }
                let response = handle_line(&mut self.server, &line);
                if self.control_stdout && !emit(&response) {
                    log("WARN", "stdout closed: stopping");
                    return false; // the controlling process is gone
                }
            }
            Work::Gesture(g) => self.gesture(g),
            Work::FootSwitch { attached } => {
                if attached != self.attached {
                    log(
                        "INFO",
                        if attached {
                            "foot switch status: attached"
                        } else {
                            "foot switch status: no device attached"
                        },
                    );
                }
                self.attached = attached;
            }
        }
        true
    }

    /// Applies a gesture as a local command (persisted before this returns) and logs the
    /// result with the input-to-acknowledge time (from the device timestamp of the release).
    fn gesture(&mut self, g: GestureEvent) {
        let name = g.gesture.name();
        match input::apply_gesture(&mut self.server, g.gesture) {
            Ok(applied) => {
                let latency = g
                    .stamp
                    .and_then(|s| SystemTime::now().duration_since(s).ok())
                    .map(|d| format!(", input-to-ack {:.3} ms", d.as_secs_f64() * 1000.0))
                    .unwrap_or_default();
                log(
                    "INFO",
                    &format!(
                        "foot switch {name}: {:?}, revision {}{latency}",
                        applied.outcome,
                        self.server.state().revision
                    ),
                );
            }
            Err(e) => log("WARN", &format!("foot switch {name}: not applied: {e}")),
        }
    }
}

/// Writes one JSON line to stdout and flushes it; `false` if stdout is gone.
fn emit(value: &impl serde::Serialize) -> bool {
    use std::io::Write;
    let json = serde_json::to_string(value)
        .unwrap_or_else(|e| format!(r#"{{"ok":false,"error":"serialize: {e}"}}"#));
    let mut out = std::io::stdout().lock();
    writeln!(out, "{json}").and_then(|()| out.flush()).is_ok()
}
