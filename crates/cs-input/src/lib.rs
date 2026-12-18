//! Foot-switch gesture recognizer (ADR-0006, M2.6): pure, deterministic, no I/O and no clock
//! reads. The caller passes monotonic milliseconds; builds for native and `wasm32`.
//!
//! Feed key edges with [`GestureRecognizer::event`] and call [`GestureRecognizer::tick`] at (or
//! after) [`GestureRecognizer::next_deadline`]. Each call returns the gestures that fired, with
//! the logical time they fired at.
//!
//! # Rules
//!
//! - **Short press** (held < `long_press_ms`) fires on key **release**: NEXT/PREV PAGE.
//! - **Long press** (held ≥ `long_press_ms`, default 600 ms) fires **once** when the threshold is
//!   reached while the key is held: NEXT/PREV SONG. The release afterwards does nothing.
//! - **Auto-repeat** edges ([`Edge::Repeat`]: evdev value 2, browser `KeyboardEvent.repeat`) are
//!   ignored; the hold time is measured from the accepted key-down.
//! - **Debounce** (`bounce_ms`, default 50 ms per ADR-0006): after an accepted edge of a key, a
//!   change of that key within `bounce_ms` is not accepted at once. If the key is still in the
//!   new state when the window ends, the change is accepted then (so a real tap shorter than
//!   the window still counts, fired at window end); if it returned (contact bounce), nothing
//!   happens. A key-down within `bounce_ms` after a release is therefore ignored unless the key
//!   stays down past the window.
//! - **Two keys:** the first key down owns the gesture. A second key pressed while the first is
//!   held is ignored until it is released (it never fires, even if held after the first key is
//!   released); the first key's gesture is unaffected.
//! - **Duplicate edges** (down while down, up while up) are ignored; an up without a down never
//!   fires.
//! - [`GestureRecognizer::reset`] (device unplugged, events dropped, window lost focus) forgets
//!   all key state without firing; a pending short press is dropped. Edges of a press that began
//!   before the reset (late up, repeats) never fire.
//! - Each physical press yields at most one gesture. Command IDs (dedup in `cs-live`) are the
//!   caller's job.
//! - Time going backwards is clamped to the latest time seen.
//!
//! Shared test vectors: `tests/vectors.json` (also run by the TypeScript port in
//! `apps/stage-view/src/input/`).

/// A foot-switch key. The USB foot switch sends `PageDown` (next) and `PageUp` (previous).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pedal {
    /// `PageDown` (evdev `KEY_PAGEDOWN`, 109).
    Next,
    /// `PageUp` (evdev `KEY_PAGEUP`, 104).
    Prev,
}

impl Pedal {
    const fn index(self) -> usize {
        match self {
            Pedal::Next => 0,
            Pedal::Prev => 1,
        }
    }
}

/// A key edge as reported by the input source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edge {
    Down,
    Up,
    /// Auto-repeat while held (ignored).
    Repeat,
}

/// A recognized gesture (mapped to a `cs-live` action by the caller).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gesture {
    NextPage,
    PrevPage,
    NextSong,
    PrevSong,
}

impl Gesture {
    #[must_use]
    pub const fn of(pedal: Pedal, long: bool) -> Gesture {
        match (pedal, long) {
            (Pedal::Next, false) => Gesture::NextPage,
            (Pedal::Prev, false) => Gesture::PrevPage,
            (Pedal::Next, true) => Gesture::NextSong,
            (Pedal::Prev, true) => Gesture::PrevSong,
        }
    }

    /// `snake_case` name (`next_page`, ...), as in the test vectors and `cs-live` actions.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Gesture::NextPage => "next_page",
            Gesture::PrevPage => "prev_page",
            Gesture::NextSong => "next_song",
            Gesture::PrevSong => "prev_song",
        }
    }
}

/// A gesture and the logical time (ms) it fired at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fired {
    pub gesture: Gesture,
    pub at_ms: u64,
}

/// Timing parameters (validated by [`Timing::new`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    long_press_ms: u64,
    bounce_ms: u64,
}

/// Default long-press threshold (ADR-0006).
pub const DEFAULT_LONG_PRESS_MS: u64 = 600;
/// Default debounce window (ADR-0006).
pub const DEFAULT_BOUNCE_MS: u64 = 50;
/// Accepted long-press range.
pub const LONG_PRESS_RANGE_MS: std::ops::RangeInclusive<u64> = 200..=5000;
/// Largest accepted debounce window.
pub const MAX_BOUNCE_MS: u64 = 150;

/// Invalid timing parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimingError {
    LongPressOutOfRange(u64),
    BounceOutOfRange(u64),
}

impl std::fmt::Display for TimingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LongPressOutOfRange(v) => write!(
                f,
                "long press {v} ms outside {}..={} ms",
                LONG_PRESS_RANGE_MS.start(),
                LONG_PRESS_RANGE_MS.end()
            ),
            Self::BounceOutOfRange(v) => write!(f, "bounce {v} ms above {MAX_BOUNCE_MS} ms"),
        }
    }
}

impl std::error::Error for TimingError {}

impl Timing {
    /// `long_press_ms` in [`LONG_PRESS_RANGE_MS`], `bounce_ms` ≤ [`MAX_BOUNCE_MS`] (so the
    /// window always ends before the long-press threshold).
    pub fn new(long_press_ms: u64, bounce_ms: u64) -> Result<Timing, TimingError> {
        if !LONG_PRESS_RANGE_MS.contains(&long_press_ms) {
            return Err(TimingError::LongPressOutOfRange(long_press_ms));
        }
        if bounce_ms > MAX_BOUNCE_MS {
            return Err(TimingError::BounceOutOfRange(bounce_ms));
        }
        Ok(Timing {
            long_press_ms,
            bounce_ms,
        })
    }

    #[must_use]
    pub const fn long_press_ms(&self) -> u64 {
        self.long_press_ms
    }

    #[must_use]
    pub const fn bounce_ms(&self) -> u64 {
        self.bounce_ms
    }
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            long_press_ms: DEFAULT_LONG_PRESS_MS,
            bounce_ms: DEFAULT_BOUNCE_MS,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Key {
    /// Last reported physical state.
    raw_down: bool,
    /// Debounced (accepted) state.
    down: bool,
    /// Time of the last accepted edge.
    last_accept: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Active {
    pedal: Pedal,
    down_ms: u64,
    long_fired: bool,
}

const PEDALS: [Pedal; 2] = [Pedal::Next, Pedal::Prev];

/// The gesture recognizer (see the crate docs for the rules).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GestureRecognizer {
    timing: Timing,
    keys: [Key; 2],
    active: Option<Active>,
    now: u64,
}

impl GestureRecognizer {
    #[must_use]
    pub fn new(timing: Timing) -> Self {
        GestureRecognizer {
            timing,
            keys: [Key::default(); 2],
            active: None,
            now: 0,
        }
    }

    #[must_use]
    pub fn timing(&self) -> Timing {
        self.timing
    }

    /// One key edge at `t_ms`. Deadlines up to `t_ms` are processed first.
    pub fn event(&mut self, pedal: Pedal, edge: Edge, t_ms: u64) -> Vec<Fired> {
        let t = t_ms.max(self.now);
        let mut out = self.advance(t);
        let down = match edge {
            Edge::Down => true,
            Edge::Up => false,
            Edge::Repeat => return out,
        };
        let i = pedal.index();
        self.keys[i].raw_down = down;
        let key = self.keys[i];
        if key.raw_down != key.down
            && key
                .last_accept
                .is_none_or(|la| t >= la.saturating_add(self.timing.bounce_ms))
        {
            self.accept(pedal, t, &mut out);
        }
        out
    }

    /// Processes deadlines up to `t_ms` (long press, end of a debounce window).
    pub fn tick(&mut self, t_ms: u64) -> Vec<Fired> {
        let t = t_ms.max(self.now);
        self.advance(t)
    }

    /// The earliest time at which [`GestureRecognizer::tick`] may fire or settle something.
    #[must_use]
    pub fn next_deadline(&self) -> Option<u64> {
        let settle = PEDALS.iter().filter_map(|&p| self.settle_deadline(p)).min();
        let long = self
            .active
            .filter(|a| !a.long_fired)
            .map(|a| a.down_ms.saturating_add(self.timing.long_press_ms));
        match (settle, long) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Forgets all key state without firing (device unplugged, events dropped, focus lost).
    pub fn reset(&mut self) {
        self.keys = [Key::default(); 2];
        self.active = None;
    }

    /// `true` when no key is held (debounced) and nothing is pending.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.next_deadline().is_none() && self.keys.iter().all(|k| !k.down)
    }

    fn settle_deadline(&self, pedal: Pedal) -> Option<u64> {
        let k = self.keys[pedal.index()];
        if k.raw_down == k.down {
            return None;
        }
        // A pending change exists only while a window is open (otherwise it was accepted).
        k.last_accept
            .map(|la| la.saturating_add(self.timing.bounce_ms))
    }

    fn advance(&mut self, t: u64) -> Vec<Fired> {
        let mut out = Vec::new();
        loop {
            // Settles before a long press at the same instant (unreachable with valid timing).
            let settle = PEDALS
                .iter()
                .filter_map(|&p| self.settle_deadline(p).map(|d| (d, p)))
                .min_by_key(|&(d, _)| d);
            let long = self
                .active
                .filter(|a| !a.long_fired)
                .map(|a| a.down_ms.saturating_add(self.timing.long_press_ms));
            match (settle, long) {
                (Some((d, p)), l) if d <= t && l.is_none_or(|l| d <= l) => {
                    self.now = self.now.max(d);
                    self.accept(p, d, &mut out);
                }
                (_, Some(l)) if l <= t => {
                    self.now = self.now.max(l);
                    if let Some(a) = &mut self.active {
                        a.long_fired = true;
                        out.push(Fired {
                            gesture: Gesture::of(a.pedal, true),
                            at_ms: l,
                        });
                    }
                }
                _ => break,
            }
        }
        self.now = t;
        out
    }

    /// Accepts the key's physical state at `t`.
    fn accept(&mut self, pedal: Pedal, t: u64, out: &mut Vec<Fired>) {
        let key = &mut self.keys[pedal.index()];
        key.down = key.raw_down;
        key.last_accept = Some(t);
        if key.down {
            if self.active.is_none() {
                self.active = Some(Active {
                    pedal,
                    down_ms: t,
                    long_fired: false,
                });
            }
            // else: a second key while one is held is ignored until released.
        } else if let Some(a) = self.active.filter(|a| a.pedal == pedal) {
            if !a.long_fired {
                out.push(Fired {
                    gesture: Gesture::of(pedal, false),
                    at_ms: t,
                });
            }
            self.active = None;
        }
    }
}

impl Default for GestureRecognizer {
    fn default() -> Self {
        Self::new(Timing::default())
    }
}
