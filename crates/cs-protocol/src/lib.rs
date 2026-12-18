//! Live protocol message types: `cs-live-proto v1`, **loopback profile** (M2.7).
//!
//! Contract: `docs/architecture/contracts/loopback-api.md` (a profile of `live-protocol.md`,
//! ADR-0012 amended by ADR-0015). Pure serde types, no I/O; builds for native and `wasm32`.
//!
//! - Envelope `{ "v": 1, "type": "...", ... }`; unknown fields are ignored.
//! - [`parse_client`] checks the envelope and maps every problem to an [`ErrorCode`]
//!   (`unsupported_version` for another `v`, `bad_message` otherwise), so the server can answer
//!   with an `error` message and keep the connection open.
//! - `command` is exactly the `cs-live` [`Command`] JSON (ADR-0006 actions).
//! - [`LoopbackState`] is the full state sent as `state` and by `GET /api/v1/status`; `view` is
//!   the server-computed `cs-live` [`View`] (interim, loopback only: the LAN profile drops it).

use cs_domain::id::{BandId, ShowId};
use cs_live::{Applied, Command, CommandId, Outcome, Phase, Position, Reason, SessionId, View};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// The protocol version (`v` of every message).
pub const PROTOCOL_VERSION: u32 = 1;
/// Largest accepted WebSocket message (bytes).
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024;
/// The server sends a WebSocket ping this often (milliseconds).
pub const SERVER_PING_INTERVAL_MS: u64 = 5_000;
/// The server closes a connection after this long without any frame from the client.
pub const SERVER_IDLE_TIMEOUT_MS: u64 = 15_000;

/// The kind of client (`hello.view`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientView {
    Stage,
    Admin,
}

/// `hello`: the first message of a connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub client_id: Uuid,
    pub protocol_versions: Vec<u32>,
    pub view: ClientView,
}

impl Hello {
    /// Whether the client speaks [`PROTOCOL_VERSION`].
    #[must_use]
    pub fn supports_current(&self) -> bool {
        self.protocol_versions.contains(&PROTOCOL_VERSION)
    }
}

/// `load_show`: operator action, allowed in phase `idle`/`ended` only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadShow {
    pub request_id: Uuid,
    pub show_id: ShowId,
}

/// Client → server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Hello(Hello),
    /// The unchanged `cs-live` command (`command_id`, `session_id`, `expected_revision`,
    /// `action`, `args?`).
    Command(Command),
    LoadShow(LoadShow),
    /// App-level heartbeat; `t` is echoed unchanged in `pong`.
    Ping {
        #[serde(default)]
        t: Value,
    },
    /// Asks for a fresh `state`.
    Resync,
}

impl ClientMessage {
    /// The message as one JSON text with the envelope (`v`).
    #[must_use]
    pub fn to_json(&self) -> String {
        envelope(self)
    }
}

/// `welcome`: answer to `hello`, followed by one `state`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub server_version: String,
    pub protocol: u32,
    pub band_id: BandId,
    pub display_name: String,
}

/// Why the server runs without the show the stage DB names (operator must reload).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recovery {
    pub snapshot_id: Option<String>,
    pub reason: String,
}

/// Foot-switch status (ADR-0008): `attached` while at least one evdev foot switch is open;
/// always `false` where the evdev reader is compiled out. While `true` the kiosk ignores pedal
/// keys from the browser, so a press never counts twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FootSwitchStatus {
    pub attached: bool,
}

/// The full live state (`state` message and `GET /api/v1/status`). Optional values are sent as
/// `null`, never omitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopbackState {
    pub session_id: SessionId,
    pub phase: Phase,
    pub blackout: bool,
    pub revision: u64,
    /// `null` only in `idle`.
    pub position: Option<Position>,
    /// The loaded show snapshot (`cs-snapshot v1` content hash).
    pub snapshot_id: Option<String>,
    /// Interim (loopback only): server-computed renderer data; `null` without a show.
    pub view: Option<View>,
    /// `null` unless the server started without its show.
    pub recovery: Option<Recovery>,
    pub foot_switch: FootSwitchStatus,
    /// Server wall clock (Unix milliseconds) when the message was built.
    pub server_time_ms: u64,
}

/// `result.status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultStatus {
    Accepted,
    /// A repeated `command_id`: the original result, never executed again.
    Duplicate,
    Rejected,
}

/// `result`: the outcome of one `command` (only to the requesting connection).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandResult {
    pub command_id: CommandId,
    pub status: ResultStatus,
    /// Set for a rejection (also for a duplicate of a rejected command).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    /// Accepted: the new revision; rejected: the current revision; duplicate: the revision of
    /// the original result.
    pub revision: u64,
}

impl CommandResult {
    /// The wire result of an engine outcome.
    #[must_use]
    pub fn from_applied(command_id: CommandId, applied: &Applied) -> Self {
        let (status, reason, revision) = match applied.outcome {
            Outcome::Accepted { revision, .. } => (ResultStatus::Accepted, None, revision),
            Outcome::Rejected { reason, revision } => {
                (ResultStatus::Rejected, Some(reason), revision)
            }
        };
        CommandResult {
            command_id,
            status: if applied.duplicate {
                ResultStatus::Duplicate
            } else {
                status
            },
            reason,
            revision,
        }
    }
}

/// `load_result`: the outcome of one `load_show` (only to the requesting connection).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadResult {
    pub request_id: Uuid,
    pub ok: bool,
    /// Human-readable cause when `ok` is false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `pong`: answer to `ping`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pong {
    pub t: Value,
    pub server_time_ms: u64,
}

/// `error.code`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Not JSON, not an object, missing/unknown `type`, invalid fields.
    BadMessage,
    /// `v` is not [`PROTOCOL_VERSION`], or `hello` does not offer it.
    UnsupportedVersion,
    /// Anything but `hello` before `welcome`.
    NotReady,
    /// A `command`/`load_show` while the previous one of this connection is unanswered.
    Busy,
    /// Server-side failure (e.g. the state could not be persisted; the command was not
    /// applied).
    Internal,
}

/// `error`: the connection stays open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorMessage {
    pub code: ErrorCode,
    pub message: String,
}

/// Server → client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Welcome(Welcome),
    State(Box<LoopbackState>),
    Result(CommandResult),
    LoadResult(LoadResult),
    Pong(Pong),
    Error(ErrorMessage),
}

impl ServerMessage {
    /// The message as one JSON text with the envelope (`v`).
    #[must_use]
    pub fn to_json(&self) -> String {
        envelope(self)
    }

    /// An `error` message.
    #[must_use]
    pub fn error(code: ErrorCode, message: impl Into<String>) -> Self {
        ServerMessage::Error(ErrorMessage {
            code,
            message: message.into(),
        })
    }
}

/// `GET /api/v1/shows` element.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShowSummary {
    pub id: ShowId,
    pub name: String,
    pub set_count: u32,
}

/// Why a message was not accepted (sent back as `error`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtocolError {
    pub code: ErrorCode,
    pub message: String,
}

impl ProtocolError {
    fn bad(message: impl Into<String>) -> Self {
        ProtocolError {
            code: ErrorCode::BadMessage,
            message: message.into(),
        }
    }

    /// The `error` message for this problem.
    #[must_use]
    pub fn to_message(&self) -> ServerMessage {
        ServerMessage::error(self.code, self.message.clone())
    }
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for ProtocolError {}

const CLIENT_TYPES: [&str; 5] = ["hello", "command", "load_show", "ping", "resync"];
const SERVER_TYPES: [&str; 6] = ["welcome", "state", "result", "load_result", "pong", "error"];

/// Parses one client text message: JSON object, `v` = [`PROTOCOL_VERSION`], known `type`,
/// valid fields (unknown fields ignored).
pub fn parse_client(text: &str) -> Result<ClientMessage, ProtocolError> {
    let value = checked_envelope(text, &CLIENT_TYPES)?;
    serde_json::from_value(value).map_err(|e| ProtocolError::bad(format!("invalid message: {e}")))
}

/// Parses one server text message (for Rust clients and tests).
pub fn parse_server(text: &str) -> Result<ServerMessage, ProtocolError> {
    let value = checked_envelope(text, &SERVER_TYPES)?;
    serde_json::from_value(value).map_err(|e| ProtocolError::bad(format!("invalid message: {e}")))
}

fn checked_envelope(text: &str, types: &[&str]) -> Result<Value, ProtocolError> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| ProtocolError::bad(format!("not JSON: {e}")))?;
    let Some(obj) = value.as_object() else {
        return Err(ProtocolError::bad("not a JSON object"));
    };
    match obj.get("v") {
        None => return Err(ProtocolError::bad("missing \"v\"")),
        Some(v) if v.as_u64() == Some(u64::from(PROTOCOL_VERSION)) => {}
        Some(v) => {
            return Err(ProtocolError {
                code: ErrorCode::UnsupportedVersion,
                message: format!("unsupported protocol version {v} (supported: 1)"),
            });
        }
    }
    match obj.get("type").and_then(Value::as_str) {
        None => return Err(ProtocolError::bad("missing \"type\"")),
        Some(t) if !types.contains(&t) => {
            return Err(ProtocolError::bad(format!("unknown type {t:?}")));
        }
        Some(_) => {}
    }
    Ok(value)
}

#[derive(Serialize)]
struct Envelope<'a, T: Serialize> {
    v: u32,
    #[serde(flatten)]
    msg: &'a T,
}

fn envelope<T: Serialize>(msg: &T) -> String {
    serde_json::to_string(&Envelope {
        v: PROTOCOL_VERSION,
        msg,
    })
    // Plain data types (no maps with non-string keys): serialization cannot fail.
    .unwrap_or_else(|e| {
        format!(r#"{{"v":1,"type":"error","code":"internal","message":"serialize: {e}"}}"#)
    })
}

#[cfg(test)]
mod tests;
