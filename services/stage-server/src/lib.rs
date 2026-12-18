//! Stage server (`cs-stage-server`, M2.3/M2.6/M2.7): configuration, the stage DB (sole owner and writer,
//! ADR-0005/ADR-0010), live state persistence and restore on start (ADR-0006, ADR-0012,
//! ADR-0015).
//!
//! - [`Config`]: JSON config file (`config.example.json`).
//! - Data directory: `stage.sqlite3` (`cs-store`, schema v2 `live_session`; the v3 edit
//!   journal tables exist but stay empty – the stage server does not edit) and
//!   `snapshots/<snapshot_id>.json` (atomic writes, verified on read).
//! - [`StageServer`]: `open` restores the last live session and never advances;
//!   `load_show` builds and stores a show snapshot; `apply` persists every state change
//!   before it returns (acknowledge after COMMIT).
//! - [`loopback`]: the loopback HTTP/WebSocket API on `127.0.0.1` (M2.7, contract
//!   `loopback-api.md`); one writer thread owns the `StageServer`.
//! - [`control`]: line-delimited JSON on stdin/stdout – dev/test harness behind
//!   `--control-stdin`.
//! - [`input`]: foot-switch input (M2.6): gesture pump, evdev parsing, Linux evdev reader.
//! - [`import`]: `cs-stage-server import` (band repository → stage DB, interim until M4);
//!   the import itself is shared with the desktop (`cs-app`, M3.2a).
//! - [`assets`]: the content-addressed asset byte store (`<data_dir>/assets/<sha256>`, M2.9),
//!   re-exported from `cs-app` (M3.2a).

pub use cs_app::assets;
pub mod config;
pub mod control;
pub mod import;
pub mod input;
pub mod log;
pub mod loopback;
mod server;
pub mod snapshots;

pub use config::{Config, ConfigError, FootSwitchConfig, HttpConfig};
pub use server::{Recovery, ServerError, StageServer};

#[cfg(test)]
mod tests;
