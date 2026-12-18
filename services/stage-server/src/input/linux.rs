//! Linux evdev reader for the USB foot switch (ADR-0008): reads `/dev/input/event*` with std
//! only (no ioctl, no extra crate).
//!
//! - **Discovery:** every second, `/proc/bus/input/devices` is scanned for devices reporting
//!   both `KEY_PAGEUP` and `KEY_PAGEDOWN` (a normal keyboard matches too – its PageUp/PageDown
//!   then act as pedals); or only the configured `foot_switch.device` path is used.
//! - **Hot-plug:** each open device has a reader thread. A read error (`ENODEV` on unplug) or
//!   EOF closes it, logs the detach and sends [`SourceEvent::Reset`] (a press in progress is
//!   dropped, never fired); the next scan reopens the device when it is back. The key release
//!   the kernel synthesizes on unplug (`SYN_REPORT` value 1) is dropped as well
//!   ([`PacketFilter`]), so unplugging a held pedal fires nothing.
//! - **No `EVIOCGRAB`:** the kiosk browser still receives the keys. The number of open devices
//!   is reported through the `on_count` callback; the loopback API publishes
//!   `foot_switch.attached`, and while it is `true` the kiosk ignores the pedal keys it sees
//!   (ADR-0008), so a press never counts twice.
//! - **Permissions:** the service account needs read access (group `input`, ADR-0008). Open
//!   failures are logged once per device and error kind.
//! - Timing uses the monotonic receive time ([`Instant`]), not the device timestamp
//!   (`CLOCK_REALTIME` may jump); the device timestamp is only kept for latency measurement.

use std::collections::HashSet;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::evdev::{self, BITMAP_WORD_BITS, EVENT_SIZE, Packet, PacketFilter};
use super::{SourceEvent, ms_since};
use crate::config::FootSwitchConfig;

const PROC_DEVICES: &str = "/proc/bus/input/devices";
/// Rescan interval for new or re-plugged devices.
pub const RESCAN: Duration = Duration::from_secs(1);

/// Log callback: `(level, message)`.
pub type Log = fn(&str, &str);

/// Called with the number of open foot-switch devices after every attach and detach (the
/// loopback API reports `foot_switch.attached` = count > 0).
pub type AttachFn = Arc<dyn Fn(usize) + Send + Sync>;

/// Starts the discovery thread (runs for the process lifetime). Events go to `tx`; reader
/// threads end when `tx`'s receiver is gone.
pub fn spawn(
    cfg: &FootSwitchConfig,
    epoch: Instant,
    tx: Sender<SourceEvent>,
    log: Log,
    on_count: AttachFn,
) -> std::io::Result<()> {
    let device = cfg.device.clone();
    std::thread::Builder::new()
        .name("foot-switch-scan".into())
        .spawn(move || scan_loop(device.as_deref(), epoch, &tx, log, &on_count))
        .map(|_| ())
}

fn candidates(device: Option<&Path>) -> Vec<(PathBuf, String)> {
    if let Some(p) = device {
        return vec![(p.to_owned(), p.display().to_string())];
    }
    let text = std::fs::read_to_string(PROC_DEVICES).unwrap_or_default();
    evdev::pedal_devices(&text, BITMAP_WORD_BITS)
        .into_iter()
        .map(|(handler, name)| (Path::new("/dev/input").join(handler), name))
        .collect()
}

fn scan_loop(
    device: Option<&Path>,
    epoch: Instant,
    tx: &Sender<SourceEvent>,
    log: Log,
    on_count: &AttachFn,
) {
    let open: Arc<Mutex<HashSet<PathBuf>>> = Arc::default();
    let mut reported: HashSet<(PathBuf, ErrorKind)> = HashSet::new();
    let mut warned_none = false;
    loop {
        let found = candidates(device);
        if found.is_empty() && !warned_none {
            log(
                "WARN",
                "foot switch: no input device with PageUp/PageDown found (rescanning)",
            );
            warned_none = true;
        }
        for (path, name) in found {
            if open
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains(&path)
            {
                continue;
            }
            match File::open(&path) {
                Ok(file) => {
                    warned_none = false;
                    reported.retain(|(p, _)| p != &path);
                    let count = {
                        let mut set = open.lock().unwrap_or_else(PoisonError::into_inner);
                        set.insert(path.clone());
                        set.len()
                    };
                    log(
                        "INFO",
                        &format!("foot switch attached: {} ({name})", path.display()),
                    );
                    on_count(count);
                    let (tx, open, on_count) =
                        (tx.clone(), Arc::clone(&open), Arc::clone(on_count));
                    let spawned = std::thread::Builder::new()
                        .name("foot-switch-read".into())
                        .spawn(move || {
                            let reason = read_device(file, epoch, &tx);
                            log(
                                "WARN",
                                &format!("foot switch detached: {} ({reason})", path.display()),
                            );
                            let _ = tx.send(SourceEvent::Reset { reason });
                            let count = {
                                let mut set = open.lock().unwrap_or_else(PoisonError::into_inner);
                                set.remove(&path);
                                set.len()
                            };
                            on_count(count);
                        });
                    if let Err(e) = spawned {
                        log("WARN", &format!("foot switch: cannot start reader: {e}"));
                    }
                }
                Err(e) => {
                    if reported.insert((path.clone(), e.kind())) {
                        log(
                            "WARN",
                            &format!("foot switch: cannot open {} ({name}): {e}", path.display()),
                        );
                    }
                }
            }
        }
        std::thread::sleep(RESCAN);
    }
}

/// Reads events until the device fails; returns the reason.
fn read_device(mut file: File, epoch: Instant, tx: &Sender<SourceEvent>) -> String {
    let mut buf = [0u8; EVENT_SIZE * 64];
    let mut filter = PacketFilter::default();
    let mut packets = Vec::new();
    loop {
        let n = match file.read(&mut buf) {
            Ok(0) => return "end of file".into(),
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return e.to_string(),
        };
        let t_ms = ms_since(epoch);
        for chunk in buf[..n].as_chunks::<EVENT_SIZE>().0 {
            if let Some(raw) = evdev::parse_event(chunk) {
                filter.push(&raw, &mut packets);
            }
        }
        for p in packets.drain(..) {
            let event = match p {
                Packet::Key { pedal, edge, stamp } => SourceEvent::Key {
                    pedal,
                    edge,
                    t_ms,
                    stamp,
                },
                Packet::Reset(reason) => SourceEvent::Reset {
                    reason: reason.into(),
                },
            };
            if tx.send(event).is_err() {
                return "input pump stopped".into();
            }
        }
    }
}
