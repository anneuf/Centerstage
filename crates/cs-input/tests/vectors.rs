//! Shared vectors (`tests/vectors.json`) plus rule tests that are clearer in code.

use cs_input::{Edge, Fired, Gesture, GestureRecognizer, Pedal, Timing, TimingError};
use serde_json::Value;

fn pedal(v: &Value) -> Pedal {
    match v.as_str() {
        Some("next") => Pedal::Next,
        Some("prev") => Pedal::Prev,
        other => panic!("bad pedal {other:?}"),
    }
}

fn ms(v: &Value) -> u64 {
    v.as_u64().expect("time in ms")
}

fn gesture(name: &str) -> Gesture {
    [
        Gesture::NextPage,
        Gesture::PrevPage,
        Gesture::NextSong,
        Gesture::PrevSong,
    ]
    .into_iter()
    .find(|g| g.name() == name)
    .unwrap_or_else(|| panic!("bad gesture {name}"))
}

/// Runs one vector; returns every gesture fired.
fn run(vector: &Value) -> Vec<Fired> {
    let timing = match vector.get("timing") {
        None => Timing::default(),
        Some(t) => Timing::new(ms(&t["long_press_ms"]), ms(&t["bounce_ms"])).expect("timing"),
    };
    let mut r = GestureRecognizer::new(timing);
    let mut fired = Vec::new();
    for step in vector["steps"].as_array().expect("steps") {
        let s = step.as_array().expect("step array");
        let kind = s[0].as_str().expect("step kind");
        match kind {
            "tick" => fired.extend(r.tick(ms(&s[1]))),
            "reset" => r.reset(),
            "down" | "up" | "repeat" => {
                let edge = match kind {
                    "down" => Edge::Down,
                    "up" => Edge::Up,
                    _ => Edge::Repeat,
                };
                fired.extend(r.event(pedal(&s[1]), edge, ms(&s[2])));
            }
            other => panic!("bad step {other}"),
        }
    }
    fired
}

#[test]
fn shared_vectors() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors.json"))
        .expect("vectors.json");
    let doc: Value = serde_json::from_str(&text).expect("json");
    assert_eq!(doc["format"], "cs-input-vectors/1");
    let vectors = doc["vectors"].as_array().expect("vectors");
    assert!(vectors.len() >= 25, "vector file truncated?");
    for v in vectors {
        let name = v["name"].as_str().expect("name");
        let expected: Vec<Fired> = v["expect"]
            .as_array()
            .expect("expect")
            .iter()
            .map(|e| Fired {
                gesture: gesture(e[0].as_str().expect("gesture")),
                at_ms: ms(&e[1]),
            })
            .collect();
        assert_eq!(run(v), expected, "vector: {name}");
    }
}

#[test]
fn deadlines_drive_ticks() {
    let mut r = GestureRecognizer::default();
    assert_eq!(r.next_deadline(), None);
    assert!(r.is_idle());
    assert!(r.event(Pedal::Next, Edge::Down, 1000).is_empty());
    assert_eq!(r.next_deadline(), Some(1600));
    assert!(!r.is_idle());
    // Press bounce opens a window that ends before the long press.
    assert!(r.event(Pedal::Next, Edge::Up, 1010).is_empty());
    assert_eq!(r.next_deadline(), Some(1050));
    assert!(r.event(Pedal::Next, Edge::Down, 1012).is_empty());
    assert_eq!(r.next_deadline(), Some(1600));
    assert_eq!(
        r.tick(1600),
        vec![Fired {
            gesture: Gesture::NextSong,
            at_ms: 1600
        }]
    );
    assert_eq!(r.next_deadline(), None);
    assert!(r.tick(5000).is_empty(), "a long press fires once");
    assert!(r.event(Pedal::Next, Edge::Up, 5001).is_empty());
    assert!(r.is_idle());
}

#[test]
fn reset_drops_a_pending_short_press_and_deadlines() {
    let mut r = GestureRecognizer::default();
    assert!(r.event(Pedal::Prev, Edge::Down, 0).is_empty());
    assert!(
        r.event(Pedal::Prev, Edge::Up, 10).is_empty(),
        "inside window"
    );
    r.reset();
    assert_eq!(r.next_deadline(), None);
    assert!(r.tick(10_000).is_empty());
    assert!(r.is_idle());
}

#[test]
fn every_press_yields_at_most_one_gesture() {
    // Exhaustive over short random-ish sequences of one key: count accepted presses.
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    for _ in 0..2000 {
        let mut r = GestureRecognizer::default();
        let mut t = 0u64;
        let mut fired = 0usize;
        let mut downs = 0usize;
        for _ in 0..40 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            t += seed % 400;
            let edge = match seed % 5 {
                0 | 1 => Edge::Down,
                2 | 3 => Edge::Up,
                _ => Edge::Repeat,
            };
            if edge == Edge::Down {
                downs += 1;
            }
            fired += r.event(Pedal::Next, edge, t).len();
        }
        fired += r.event(Pedal::Next, Edge::Up, t + 1000).len();
        fired += r.tick(t + 10_000).len();
        assert!(fired <= downs, "{fired} gestures from {downs} downs");
    }
}

#[test]
fn timing_is_validated() {
    assert_eq!(Timing::default().long_press_ms(), 600);
    assert_eq!(Timing::default().bounce_ms(), 50);
    assert_eq!(
        Timing::new(100, 10),
        Err(TimingError::LongPressOutOfRange(100))
    );
    assert_eq!(
        Timing::new(600, 151),
        Err(TimingError::BounceOutOfRange(151))
    );
    assert!(Timing::new(200, 150).is_ok());
}
