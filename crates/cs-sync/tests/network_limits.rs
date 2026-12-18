//! Network timeouts, cancel of a stalled transfer and the download cap (M4.8 H1, M2).
//!
//! The "server" is a local TCP listener that accepts connections and never answers (a stage
//! Wi-Fi that drops silently, a hung proxy). The timeouts are process-wide and set short here
//! (this test binary only).

mod common;

use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cs_sync::{
    Git2Transport, LibraryRepo, RemotePolicy, RemoteUrl, SyncError, Transport, fetch,
    fetch_limited, push, set_network_timeouts,
};

use common::{bare, device, fixture_data, transport};

const CONNECT: Duration = Duration::from_millis(500);
const SERVER: Duration = Duration::from_millis(1500);

/// A server that accepts and never answers; the accepted sockets stay open.
fn silent_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for s in listener.incoming().flatten() {
            held.push(s);
        }
    });
    format!("http://127.0.0.1:{port}/band/library.git")
}

fn stalled_library(dir: &std::path::Path) -> LibraryRepo {
    set_network_timeouts(CONNECT, SERVER);
    let policy = RemotePolicy {
        allow_local: false,
        allow_plain_http: true,
    };
    let url = RemoteUrl::parse(&silent_server(), policy).expect("http remote (debug build)");
    LibraryRepo::init(dir, &url, fixture_data().library.band.id).expect("init")
}

#[test]
fn a_silent_server_fails_within_the_timeout() {
    let tmp = tempfile::tempdir().expect("tmp");
    let repo = stalled_library(&tmp.path().join("lib"));
    let started = Instant::now();
    let err = fetch(&Git2Transport::new(), &repo).expect_err("no answer");
    let took = started.elapsed();
    assert!(matches!(err, SyncError::Network(_)), "{err:?}");
    assert!(took < CONNECT + SERVER + Duration::from_secs(3), "{took:?}");
    assert_eq!(repo.tracking_head().expect("tracking"), None);

    let started = Instant::now();
    let err = Git2Transport::new()
        .remote_head(&repo)
        .expect_err("no answer");
    assert!(matches!(err, SyncError::Network(_)), "{err:?}");
    assert!(started.elapsed() < CONNECT + SERVER + Duration::from_secs(3));
}

#[test]
fn cancel_stops_a_stalled_transfer_promptly() {
    let tmp = tempfile::tempdir().expect("tmp");
    let repo = stalled_library(&tmp.path().join("lib"));
    let flag = Arc::new(AtomicBool::new(false));
    let t = Git2Transport::new().with_cancel_flag(Arc::clone(&flag));
    let f2 = Arc::clone(&flag);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        f2.store(true, Ordering::SeqCst);
    });
    let started = Instant::now();
    let err = fetch(&t, &repo).expect_err("cancelled");
    let took = started.elapsed();
    assert!(matches!(err, SyncError::Cancelled), "{err:?}");
    assert!(took < Duration::from_millis(1200), "cancel took {took:?}");
    assert_eq!(repo.tracking_head().expect("tracking"), None);
}

#[test]
fn a_fetch_stops_above_the_download_limit() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (_bare, url) = bare(&tmp.path().join("remote.git"));
    let mut a = device(&tmp.path().join("a"), &url);
    a.commit("Band library created").expect("commit");
    push(&transport(), &a.repo).expect("push");

    let b = device(&tmp.path().join("b"), &url);
    let err = fetch_limited(&transport(), &b.repo, Some(64)).expect_err("too large");
    assert!(
        matches!(err, SyncError::DownloadTooLarge { limit_bytes: 64 }),
        "{err:?}"
    );
    assert_eq!(b.repo.tracking_head().expect("tracking"), None);
    let err = fetch(&transport().with_max_fetch_bytes(64), &b.repo).expect_err("too large");
    assert!(matches!(err, SyncError::DownloadTooLarge { .. }), "{err:?}");
    // Within the limit.
    let f = fetch_limited(&transport(), &b.repo, Some(64 * 1024 * 1024)).expect("fetch");
    assert!(f.remote_head.is_some());
}
