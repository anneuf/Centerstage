//! Foot-switch input (M2.6, ADR-0006, ADR-0008).
//!
//! Sources (the Linux evdev reader in [`linux`], or a fake in tests) send [`SourceEvent`]s into
//! a channel; [`pump`] feeds them to a [`cs_input::GestureRecognizer`] using monotonic
//! milliseconds since a shared `epoch` and ticks it at its deadlines; every gesture goes to the
//! caller, which turns it into a local command ([`apply_gesture`]: fresh command ID, current
//! revision, persisted before it returns).

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};

use cs_input::{Edge, Gesture, GestureRecognizer, Pedal, Timing};
use cs_live::{Action, Applied};

use crate::server::{ServerError, StageServer};

pub mod evdev;
#[cfg(target_os = "linux")]
pub mod linux;

/// An input from a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceEvent {
    Key {
        pedal: Pedal,
        edge: Edge,
        /// Monotonic receive time: milliseconds since the pump's `epoch`.
        t_ms: u64,
        /// Device timestamp of the edge (evdev: `CLOCK_REALTIME`), for latency measurement.
        stamp: Option<SystemTime>,
    },
    /// Key state unknown (device unplugged, events dropped): forget it without firing.
    Reset { reason: String },
}

/// A recognized gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GestureEvent {
    pub gesture: Gesture,
    /// Device timestamp of the edge that fired it (short press: the release); `None` when it
    /// fired on a deadline (long press, end of a debounce window).
    pub stamp: Option<SystemTime>,
}

/// The `cs-live` action of a gesture (ADR-0006 foot-switch table).
#[must_use]
pub const fn action_for(g: Gesture) -> Action {
    match g {
        Gesture::NextPage => Action::NextPage,
        Gesture::PrevPage => Action::PrevPage,
        Gesture::NextSong => Action::NextSong,
        Gesture::PrevSong => Action::PrevSong,
    }
}

/// Applies a gesture as a local command (fresh command ID; persisted before it returns).
pub fn apply_gesture(server: &mut StageServer, g: Gesture) -> Result<Applied, ServerError> {
    let cmd = server.local_command(action_for(g));
    server.apply(&cmd)
}

/// Milliseconds since `epoch` (monotonic).
#[must_use]
pub fn ms_since(epoch: Instant) -> u64 {
    u64::try_from(epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Runs the recognizer until the channel is disconnected or `out` returns `false`.
pub fn pump(
    rx: &Receiver<SourceEvent>,
    epoch: Instant,
    timing: Timing,
    mut out: impl FnMut(GestureEvent) -> bool,
) {
    let mut rec = GestureRecognizer::new(timing);
    loop {
        let event = match rec.next_deadline() {
            None => match rx.recv() {
                Ok(e) => Some(e),
                Err(_) => return,
            },
            Some(d) => {
                let at = epoch + Duration::from_millis(d);
                match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Ok(e) => Some(e),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        };
        let (fired, stamp_of) = match event {
            None => (rec.tick(ms_since(epoch)), None),
            Some(SourceEvent::Key {
                pedal,
                edge,
                t_ms,
                stamp,
            }) => (rec.event(pedal, edge, t_ms), Some((t_ms, stamp))),
            Some(SourceEvent::Reset { .. }) => {
                rec.reset();
                (Vec::new(), None)
            }
        };
        for f in fired {
            let stamp = stamp_of.and_then(|(t, s)| if f.at_ms == t { s } else { None });
            if !out(GestureEvent {
                gesture: f.gesture,
                stamp,
            }) {
                return;
            }
        }
    }
}
