//! Pure evdev helpers (compiled on every platform so they are tested everywhere): the
//! `struct input_event` byte layout and capability detection from `/proc/bus/input/devices`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cs_input::{Edge, Pedal};

pub const EV_SYN: u16 = 0x00;
pub const EV_KEY: u16 = 0x01;
pub const SYN_REPORT: u16 = 0;
pub const SYN_DROPPED: u16 = 3;
pub const KEY_PAGEUP: u16 = 104;
pub const KEY_PAGEDOWN: u16 = 109;

/// Size of the kernel's C `long` in bytes (`timeval` fields, capability bitmap words).
const LONG: usize = std::mem::size_of::<usize>();
/// `sizeof(struct input_event)`: `timeval` (2 longs) + type u16 + code u16 + value i32 – 24 bytes
/// on 64-bit hosts, 16 on 32-bit.
pub const EVENT_SIZE: usize = 2 * LONG + 8;
/// Bits per word of the capability bitmaps in `/proc/bus/input/devices` (a C `long`).
pub const BITMAP_WORD_BITS: u32 = usize::BITS;

/// One `struct input_event` (native byte order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawEvent {
    pub sec: i64,
    pub usec: i64,
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

fn long_at(b: &[u8], at: usize) -> i64 {
    let mut w = [0u8; 8];
    if LONG == 8 {
        w.copy_from_slice(&b[at..at + 8]);
        i64::from_ne_bytes(w)
    } else {
        let mut v = [0u8; 4];
        v.copy_from_slice(&b[at..at + 4]);
        i64::from(i32::from_ne_bytes(v))
    }
}

/// Parses one event; `None` unless `b` is exactly [`EVENT_SIZE`] bytes.
#[must_use]
pub fn parse_event(b: &[u8]) -> Option<RawEvent> {
    if b.len() != EVENT_SIZE {
        return None;
    }
    let o = 2 * LONG;
    Some(RawEvent {
        sec: long_at(b, 0),
        usec: long_at(b, LONG),
        kind: u16::from_ne_bytes([b[o], b[o + 1]]),
        code: u16::from_ne_bytes([b[o + 2], b[o + 3]]),
        value: i32::from_ne_bytes([b[o + 4], b[o + 5], b[o + 6], b[o + 7]]),
    })
}

/// What an event means for the foot switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoded {
    Key(Pedal, Edge),
    /// `SYN_DROPPED`: the kernel buffer overflowed, key state is unknown → reset.
    Dropped,
    Other,
}

#[must_use]
pub fn decode(e: &RawEvent) -> Decoded {
    match (e.kind, e.code) {
        (EV_SYN, SYN_DROPPED) => Decoded::Dropped,
        (EV_KEY, KEY_PAGEDOWN | KEY_PAGEUP) => {
            let pedal = if e.code == KEY_PAGEDOWN {
                Pedal::Next
            } else {
                Pedal::Prev
            };
            match e.value {
                0 => Decoded::Key(pedal, Edge::Up),
                1 => Decoded::Key(pedal, Edge::Down),
                2 => Decoded::Key(pedal, Edge::Repeat),
                _ => Decoded::Other,
            }
        }
        _ => Decoded::Other,
    }
}

/// Output of [`PacketFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packet {
    Key {
        pedal: Pedal,
        edge: Edge,
        stamp: Option<SystemTime>,
    },
    /// Key state unknown: the kernel released the keys itself, or dropped events.
    Reset(&'static str),
}

/// Groups events into packets (up to `SYN_REPORT`) and forwards pedal edges only for real
/// packets. evdev hands out complete packets only, so this adds no latency.
///
/// - `SYN_REPORT` value **1** marks a packet synthesized by the kernel when a device goes away
///   (`input_disconnect_device`: "simulate keyup events for all pressed keys") or is reset. Its
///   key releases are not presses by the musician: dropped, [`Packet::Reset`] instead
///   (otherwise unplugging a held pedal would fire a short press). Observed on Debian 13
///   (kernel 6.12): that release arrives 15–31 ms before the read fails with `ENODEV`.
/// - `SYN_DROPPED`: pending events are discarded, everything up to the next `SYN_REPORT` is
///   ignored, [`Packet::Reset`].
#[derive(Debug, Default)]
pub struct PacketFilter {
    pending: Vec<(Pedal, Edge, Option<SystemTime>)>,
    dropping: bool,
}

impl PacketFilter {
    pub fn push(&mut self, e: &RawEvent, out: &mut Vec<Packet>) {
        match (e.kind, e.code) {
            (EV_SYN, SYN_DROPPED) => {
                self.pending.clear();
                self.dropping = true;
                out.push(Packet::Reset("events dropped (SYN_DROPPED)"));
            }
            (EV_SYN, SYN_REPORT) => {
                if self.dropping {
                    self.dropping = false;
                    self.pending.clear();
                } else if e.value == 1 {
                    if !self.pending.is_empty() {
                        self.pending.clear();
                        out.push(Packet::Reset("keys released by the kernel"));
                    }
                } else {
                    out.extend(
                        self.pending
                            .drain(..)
                            .map(|(pedal, edge, stamp)| Packet::Key { pedal, edge, stamp }),
                    );
                }
            }
            _ => {
                if let (Decoded::Key(pedal, edge), false) = (decode(e), self.dropping) {
                    self.pending.push((pedal, edge, stamp(e)));
                }
            }
        }
    }
}

/// The event timestamp (kernel default clock: `CLOCK_REALTIME`).
#[must_use]
pub fn stamp(e: &RawEvent) -> Option<SystemTime> {
    let sec = u64::try_from(e.sec).ok()?;
    let usec = u64::try_from(e.usec).ok()?;
    UNIX_EPOCH.checked_add(Duration::from_secs(sec) + Duration::from_micros(usec))
}

/// One block of `/proc/bus/input/devices`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputDevice {
    pub name: String,
    pub handlers: Vec<String>,
    /// `B: KEY=` words as printed (most significant word first).
    pub key_words: Vec<u64>,
}

impl InputDevice {
    /// Whether the KEY capability bitmap has `code` set (`word_bits`: [`BITMAP_WORD_BITS`]).
    #[must_use]
    pub fn has_key(&self, code: u16, word_bits: u32) -> bool {
        let word = usize::from(code) / word_bits as usize;
        let bit = u32::from(code) % word_bits;
        self.key_words
            .len()
            .checked_sub(word + 1)
            .and_then(|i| self.key_words.get(i))
            .is_some_and(|w| w >> bit & 1 == 1)
    }

    /// Reports both `KEY_PAGEUP` and `KEY_PAGEDOWN`.
    #[must_use]
    pub fn supports_pedals(&self, word_bits: u32) -> bool {
        self.has_key(KEY_PAGEUP, word_bits) && self.has_key(KEY_PAGEDOWN, word_bits)
    }

    /// The `eventN` handler (device node `/dev/input/eventN`).
    #[must_use]
    pub fn event_handler(&self) -> Option<&str> {
        self.handlers.iter().map(String::as_str).find(|h| {
            h.strip_prefix("event")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        })
    }
}

/// Parses `/proc/bus/input/devices`. Malformed lines are skipped.
#[must_use]
pub fn parse_proc_devices(text: &str) -> Vec<InputDevice> {
    let mut out = Vec::new();
    let mut cur: Option<InputDevice> = None;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            out.extend(cur.take());
            continue;
        }
        let dev = cur.get_or_insert_with(InputDevice::default);
        if let Some(n) = line.strip_prefix("N: Name=") {
            dev.name = n.trim_matches('"').to_owned();
        } else if let Some(h) = line.strip_prefix("H: Handlers=") {
            dev.handlers = h.split_whitespace().map(str::to_owned).collect();
        } else if let Some(k) = line.strip_prefix("B: KEY=") {
            dev.key_words = k
                .split_whitespace()
                .map(|w| u64::from_str_radix(w, 16))
                .collect::<Result<_, _>>()
                .unwrap_or_default();
        }
    }
    out.extend(cur);
    out
}

/// `(event handler, name)` of every device that supports both pedal keys.
#[must_use]
pub fn pedal_devices(text: &str, word_bits: u32) -> Vec<(String, String)> {
    parse_proc_devices(text)
        .into_iter()
        .filter(|d| d.supports_pedals(word_bits))
        .filter_map(|d| d.event_handler().map(|h| (h.to_owned(), d.name.clone())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(sec: i64, usec: i64, kind: u16, code: u16, value: i32) -> Vec<u8> {
        let mut b = Vec::new();
        if LONG == 8 {
            b.extend(sec.to_ne_bytes());
            b.extend(usec.to_ne_bytes());
        } else {
            b.extend(i32::try_from(sec).expect("sec").to_ne_bytes());
            b.extend(i32::try_from(usec).expect("usec").to_ne_bytes());
        }
        b.extend(kind.to_ne_bytes());
        b.extend(code.to_ne_bytes());
        b.extend(value.to_ne_bytes());
        b
    }

    #[test]
    fn input_event_layout() {
        assert_eq!(EVENT_SIZE, if LONG == 8 { 24 } else { 16 });
        let b = bytes(1_764_500_000, 123_456, EV_KEY, KEY_PAGEDOWN, 1);
        assert_eq!(b.len(), EVENT_SIZE);
        let e = parse_event(&b).expect("event");
        assert_eq!(
            e,
            RawEvent {
                sec: 1_764_500_000,
                usec: 123_456,
                kind: EV_KEY,
                code: KEY_PAGEDOWN,
                value: 1
            }
        );
        assert_eq!(decode(&e), Decoded::Key(Pedal::Next, Edge::Down));
        assert_eq!(
            stamp(&e),
            Some(UNIX_EPOCH + Duration::from_secs(1_764_500_000) + Duration::from_micros(123_456))
        );
        assert!(parse_event(&b[1..]).is_none());
        assert!(parse_event(&[b.clone(), vec![0]].concat()).is_none());
    }

    #[test]
    fn decoding() {
        let d = |kind, code, value| {
            decode(&RawEvent {
                sec: 0,
                usec: 0,
                kind,
                code,
                value,
            })
        };
        assert_eq!(
            d(EV_KEY, KEY_PAGEUP, 0),
            Decoded::Key(Pedal::Prev, Edge::Up)
        );
        assert_eq!(
            d(EV_KEY, KEY_PAGEUP, 1),
            Decoded::Key(Pedal::Prev, Edge::Down)
        );
        assert_eq!(
            d(EV_KEY, KEY_PAGEDOWN, 2),
            Decoded::Key(Pedal::Next, Edge::Repeat)
        );
        assert_eq!(d(EV_KEY, KEY_PAGEDOWN, 7), Decoded::Other);
        assert_eq!(d(EV_KEY, 30, 1), Decoded::Other, "KEY_A");
        assert_eq!(d(EV_SYN, SYN_DROPPED, 0), Decoded::Dropped);
        assert_eq!(d(EV_SYN, 0, 0), Decoded::Other, "SYN_REPORT");
        assert_eq!(d(4, 4, 458_830), Decoded::Other, "EV_MSC scan code");
    }

    #[test]
    fn packets() {
        let ev = |kind, code, value| RawEvent {
            sec: 1,
            usec: 0,
            kind,
            code,
            value,
        };
        let run = |events: &[RawEvent]| {
            let mut f = PacketFilter::default();
            let mut out = Vec::new();
            for e in events {
                f.push(e, &mut out);
            }
            out
        };
        let key = |pedal, edge| Packet::Key {
            pedal,
            edge,
            stamp: Some(UNIX_EPOCH + Duration::from_secs(1)),
        };
        // A HID keyboard packet: MSC_SCAN + KEY + SYN_REPORT 0.
        assert_eq!(
            run(&[
                ev(4, 4, 0x7004e),
                ev(EV_KEY, KEY_PAGEDOWN, 1),
                ev(EV_SYN, SYN_REPORT, 0),
                ev(EV_KEY, KEY_PAGEDOWN, 2),
                ev(EV_SYN, SYN_REPORT, 0),
            ]),
            vec![key(Pedal::Next, Edge::Down), key(Pedal::Next, Edge::Repeat)]
        );
        // No SYN yet: nothing forwarded.
        assert!(run(&[ev(EV_KEY, KEY_PAGEUP, 1)]).is_empty());
        // Unplug while held (observed on Debian 13): kernel release + SYN_REPORT 1 → reset.
        assert_eq!(
            run(&[
                ev(EV_KEY, KEY_PAGEUP, 1),
                ev(EV_SYN, SYN_REPORT, 0),
                ev(EV_KEY, KEY_PAGEUP, 0),
                ev(EV_SYN, SYN_REPORT, 1),
            ]),
            vec![
                key(Pedal::Prev, Edge::Down),
                Packet::Reset("keys released by the kernel")
            ]
        );
        // SYN_DROPPED: pending and following events up to the next SYN_REPORT are discarded.
        assert_eq!(
            run(&[
                ev(EV_KEY, KEY_PAGEUP, 1),
                ev(EV_SYN, SYN_DROPPED, 0),
                ev(EV_KEY, KEY_PAGEUP, 0),
                ev(EV_SYN, SYN_REPORT, 0),
                ev(EV_KEY, KEY_PAGEDOWN, 1),
                ev(EV_SYN, SYN_REPORT, 0),
            ]),
            vec![
                Packet::Reset("events dropped (SYN_DROPPED)"),
                key(Pedal::Next, Edge::Down)
            ]
        );
    }

    /// Synthetic sample in the format of `/proc/bus/input/devices` (64-bit host).
    const SAMPLE: &str = r#"I: Bus=0011 Vendor=0001 Product=0001 Version=ab41
N: Name="AT Translated Set 2 keyboard"
P: Phys=isa0060/serio0/input0
S: Sysfs=/devices/platform/i8042/serio0/input/input0
U: Uniq=
H: Handlers=sysrq kbd leds event0
B: PROP=0
B: EV=120013
B: KEY=402000002 3803078f800d001 feffffdfffefffff fffffffffffffffe
B: MSC=10
B: LED=7

I: Bus=0011 Vendor=0002 Product=0013 Version=0006
N: Name="VirtualPS/2 VMware VMMouse"
H: Handlers=mouse0 event1
B: PROP=0
B: EV=b
B: KEY=70000 0 0 0 0
B: ABS=3

I: Bus=0003 Vendor=1a86 Product=e026 Version=0110
N: Name="Example USB Foot Switch"
H: Handlers=sysrq kbd event5 leds
B: EV=120013
B: KEY=210000000000 0

I: Bus=0003 Vendor=1a86 Product=e026 Version=0110
N: Name="Only PageDown"
H: Handlers=kbd event6
B: KEY=200000000000 0

I: Bus=0019 Vendor=0000 Product=0001 Version=0000
N: Name="Power Button"
H: Handlers=kbd event4
B: KEY=10000000000000 0
"#;

    #[test]
    fn capability_detection() {
        let devs = parse_proc_devices(SAMPLE);
        assert_eq!(devs.len(), 5);
        assert_eq!(devs[2].name, "Example USB Foot Switch");
        assert_eq!(devs[2].event_handler(), Some("event5"));
        assert!(devs[2].has_key(KEY_PAGEUP, 64));
        assert!(devs[2].has_key(KEY_PAGEDOWN, 64));
        assert!(!devs[3].has_key(KEY_PAGEUP, 64));
        assert!(!devs[4].has_key(KEY_PAGEUP, 64));
        assert!(!devs[1].has_key(KEY_PAGEUP, 64));
        assert_eq!(
            pedal_devices(SAMPLE, 64),
            vec![
                (
                    "event0".to_owned(),
                    "AT Translated Set 2 keyboard".to_owned()
                ),
                ("event5".to_owned(), "Example USB Foot Switch".to_owned()),
            ]
        );
        // 32-bit words: bits 104/109 are in word 3.
        let d32 = parse_proc_devices("N: Name=\"x\"\nH: Handlers=event9\nB: KEY=2100 0 0 0\n");
        assert!(d32[0].supports_pedals(32));
        assert!(!d32[0].supports_pedals(64));
        assert!(parse_proc_devices("").is_empty());
        assert!(pedal_devices("N: Name=\"bad\"\nH: Handlers=event1\nB: KEY=zz 0\n", 64).is_empty());
    }
}
