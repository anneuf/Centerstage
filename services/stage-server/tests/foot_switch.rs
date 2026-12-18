//! Foot-switch wiring (M2.6): fake event source → `input::pump` → local commands on a real
//! `StageServer` (persisted before the result). Cross-platform; the Linux evdev reader itself
//! is exercised on the Debian VM (see services/stage-server/NOTES.md).

mod common;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use cs_input::{Edge, Gesture, Pedal, Timing};
use cs_live::{Action, Outcome, Phase};
use cs_stage_server::StageServer;
use cs_stage_server::input::{self, GestureEvent, SourceEvent};

struct Rig {
    epoch: Instant,
    src: Sender<SourceEvent>,
    gestures: Receiver<GestureEvent>,
    pump: JoinHandle<()>,
}

impl Rig {
    fn new(timing: Timing) -> Rig {
        let epoch = Instant::now();
        let (src, src_rx) = mpsc::channel();
        let (g_tx, gestures) = mpsc::channel();
        let pump = std::thread::spawn(move || {
            input::pump(&src_rx, epoch, timing, |g| g_tx.send(g).is_ok());
        });
        Rig {
            epoch,
            src,
            gestures,
            pump,
        }
    }

    /// Sends an edge stamped `offset_ms` after now (monotonic receive time).
    fn key(&self, pedal: Pedal, edge: Edge, offset_ms: u64) {
        let t_ms = input::ms_since(self.epoch) + offset_ms;
        self.src
            .send(SourceEvent::Key {
                pedal,
                edge,
                t_ms,
                stamp: Some(SystemTime::now()),
            })
            .expect("pump alive");
    }

    fn press(&self, pedal: Pedal, hold_ms: u64) {
        self.key(pedal, Edge::Down, 0);
        self.key(pedal, Edge::Up, hold_ms);
    }

    fn next(&self) -> GestureEvent {
        self.gestures
            .recv_timeout(Duration::from_secs(5))
            .expect("a gesture")
    }

    fn none_within(&self, ms: u64) {
        match self.gestures.recv_timeout(Duration::from_millis(ms)) {
            Err(RecvTimeoutError::Timeout) => {}
            other => panic!("unexpected gesture: {other:?}"),
        }
    }

    fn stop(self) {
        drop(self.src);
        self.pump.join().expect("pump thread");
    }
}

fn live_server(root: &std::path::Path) -> StageServer {
    let s = common::setup(root);
    let mut server = StageServer::open(s.config).expect("open");
    server.load_show(s.show).expect("load");
    let start = server.local_command(Action::NextPage);
    server.apply(&start).expect("start");
    assert_eq!(server.state().phase, Phase::Live);
    server
}

/// Applies a gesture; asserts it was accepted and moved the revision by exactly one.
fn apply(server: &mut StageServer, g: Gesture) {
    let before = server.state().revision;
    let applied = input::apply_gesture(server, g).expect("persisted");
    assert!(!applied.duplicate);
    assert_eq!(
        applied.outcome,
        Outcome::Accepted {
            revision: before + 1,
            changed: true
        },
        "{g:?}"
    );
    assert_eq!(server.state().revision, before + 1);
}

#[test]
fn short_presses_page_both_directions() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let mut server = live_server(tmp.path());
    let start = server.state().position;
    let rig = Rig::new(Timing::default());

    rig.press(Pedal::Next, 100);
    let g = rig.next();
    assert_eq!(g.gesture, Gesture::NextPage);
    assert!(
        g.stamp.is_some(),
        "short press carries the release timestamp"
    );
    apply(&mut server, g.gesture);
    assert_ne!(server.state().position, start);

    rig.press(Pedal::Prev, 120);
    let g = rig.next();
    assert_eq!(g.gesture, Gesture::PrevPage);
    apply(&mut server, g.gesture);
    assert_eq!(server.state().position, start, "back where it started");
    rig.none_within(100);
    rig.stop();
}

#[test]
fn bounce_repeat_and_duplicate_edges_advance_once() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let mut server = live_server(tmp.path());
    let rev = server.state().revision;
    let rig = Rig::new(Timing::default());
    // One physical press: press bounce, auto-repeat, duplicate down, release bounce.
    for (edge, at) in [
        (Edge::Down, 0),
        (Edge::Up, 3),
        (Edge::Down, 6),
        (Edge::Down, 8),
        (Edge::Repeat, 250),
        (Edge::Up, 300),
        (Edge::Down, 305),
        (Edge::Up, 310),
        (Edge::Up, 311),
    ] {
        rig.key(Pedal::Next, edge, at);
    }
    let g = rig.next();
    assert_eq!(g.gesture, Gesture::NextPage);
    apply(&mut server, g.gesture);
    rig.none_within(300);
    assert_eq!(server.state().revision, rev + 1, "exactly one advance");
    rig.stop();
}

#[test]
fn long_press_fires_while_held_and_release_does_nothing() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let mut server = live_server(tmp.path());
    let rig = Rig::new(Timing::new(200, 50).expect("timing"));
    let down = Instant::now();
    rig.key(Pedal::Next, Edge::Down, 0);
    let g = rig.next();
    let held = down.elapsed();
    assert_eq!(g.gesture, Gesture::NextSong);
    assert!(g.stamp.is_none(), "fired on the deadline, not on an edge");
    assert!(held >= Duration::from_millis(190), "fired after {held:?}");
    apply(&mut server, g.gesture);
    assert_eq!(server.state().position.expect("position").page, 1);
    rig.key(Pedal::Next, Edge::Repeat, 0);
    rig.key(Pedal::Next, Edge::Up, 0);
    rig.none_within(400);
    rig.stop();
}

#[test]
fn unplug_mid_hold_fires_nothing_and_replug_works() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let mut server = live_server(tmp.path());
    let rev = server.state().revision;
    let rig = Rig::new(Timing::new(200, 50).expect("timing"));
    rig.key(Pedal::Prev, Edge::Down, 0);
    rig.src
        .send(SourceEvent::Reset {
            reason: "No such device".into(),
        })
        .expect("pump alive");
    rig.none_within(400); // past the long-press threshold
    rig.key(Pedal::Prev, Edge::Up, 0); // late release from the re-plugged device
    rig.none_within(100);
    assert_eq!(server.state().revision, rev);

    rig.press(Pedal::Next, 60);
    let g = rig.next();
    assert_eq!(g.gesture, Gesture::NextPage);
    apply(&mut server, g.gesture);
    rig.stop();
}

#[test]
fn every_gesture_gets_a_fresh_command_and_a_replayed_command_is_deduplicated() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let mut server = live_server(tmp.path());
    let rig = Rig::new(Timing::default());
    for _ in 0..2 {
        rig.press(Pedal::Next, 80);
        apply(&mut server, rig.next().gesture); // each advances: new command ID each time
        // The release was stamped 80 ms ahead; start the next press after its bounce window.
        std::thread::sleep(Duration::from_millis(200));
    }
    rig.stop();
    // The same command delivered twice (e.g. a retried request) executes once.
    let cmd = server.local_command(input::action_for(Gesture::NextPage));
    let first = server.apply(&cmd).expect("apply");
    let again = server.apply(&cmd).expect("apply again");
    assert!(!first.duplicate);
    assert!(again.duplicate);
    assert_eq!(again.outcome, first.outcome);
}
