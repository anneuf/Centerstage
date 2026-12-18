//! Process model (M2.7): the real binary runs until a signal, not until the end of stdin; the
//! stdin harness only exists behind `--control-stdin` and reports the bound HTTP port; the
//! `import` subcommand (band repository → stage DB) with its exit codes.

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command as Process, Output, Stdio};
use std::time::{Duration, Instant};

use common::client::get;
use cs_fixture_gen::{Profile, Spec, generate};
use cs_live::{Action, Phase};
use cs_stage_server::StageServer;
use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_cs-stage-server");

/// Reads stderr lines until `listening on 127.0.0.1:<port>`; returns the port. The rest of
/// stderr is drained by a thread (returned) so the child never blocks on a full pipe.
fn wait_listening(child: &mut Child) -> (u16, std::thread::JoinHandle<String>) {
    let stderr = child.stderr.take().expect("stderr");
    let (tx, rx) = std::sync::mpsc::channel();
    let drain = std::thread::spawn(move || {
        let mut all = String::new();
        let mut reader = BufReader::new(stderr);
        let mut line = String::new();
        let mut sent = false;
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            if !sent && let Some(rest) = line.trim().split("listening on 127.0.0.1:").nth(1) {
                let _ = tx.send(rest.parse::<u16>().ok());
                sent = true;
            }
            all.push_str(&line);
            line.clear();
        }
        all
    });
    let port = rx
        .recv_timeout(Duration::from_secs(20))
        .expect("listening line")
        .expect("port number");
    (port, drain)
}

fn wait_exit(child: &mut Child, limit: Duration) -> Option<std::process::ExitStatus> {
    let start = Instant::now();
    while start.elapsed() < limit {
        if let Some(status) = child.try_wait().expect("try_wait") {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

#[test]
fn server_keeps_running_without_stdin_and_serves_http() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup(tmp.path());
    let mut child = Process::new(BIN)
        .arg(&s.config_file)
        .stdin(Stdio::null()) // immediate end of stdin
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    let (port, drain) = wait_listening(&mut child);
    assert_ne!(port, 0);
    let r = get(port, "/api/v1/status");
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["phase"], "idle");
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        child.try_wait().expect("try_wait").is_none(),
        "the server must not exit at the end of stdin"
    );
    stop(&mut child);
    let stderr = drain.join().expect("stderr");
    assert!(!stderr.contains("ERROR"), "{stderr}");
    let mut out = String::new();
    child
        .stdout
        .take()
        .expect("stdout")
        .read_to_string(&mut out)
        .expect("stdout");
    assert!(out.is_empty(), "no stdout without --control-stdin: {out}");
}

/// Unix: SIGTERM → clean stop (exit 0, store closed). Windows: no console signal can be sent
/// to a child from here; the process is killed (Ctrl-C handling is checked manually).
fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        let ok = Process::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .expect("kill -TERM")
            .success();
        assert!(ok);
        let status = wait_exit(child, Duration::from_secs(10)).expect("stops after SIGTERM");
        assert!(status.success(), "{status:?}");
    }
    #[cfg(not(unix))]
    {
        child.kill().expect("kill");
        let _ = child.wait();
    }
}

#[test]
fn control_stdin_reports_the_http_port_and_ends_with_stdin() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup(tmp.path());
    let mut child = Process::new(BIN)
        .arg("--control-stdin")
        .arg(&s.config_file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    let (port, drain) = wait_listening(&mut child);
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));
    let mut line = String::new();
    stdout.read_line(&mut line).expect("ready line");
    let ready: Value = serde_json::from_str(&line).expect("ready json");
    assert_eq!(ready["event"], "ready");
    assert_eq!(ready["http_port"], port);
    // A stdin command is visible over HTTP (same writer).
    let mut stdin = child.stdin.take().expect("stdin");
    writeln!(stdin, r#"{{"op":"load_show","show_id":"{}"}}"#, s.show).expect("write");
    line.clear();
    stdout.read_line(&mut line).expect("response");
    let resp: Value = serde_json::from_str(&line).expect("response json");
    assert_eq!(resp["ok"], true, "{resp}");
    assert_eq!(get(port, "/api/v1/status").json()["phase"], "prepared");
    drop(stdin);
    let status = wait_exit(&mut child, Duration::from_secs(10)).expect("exits at end of stdin");
    assert!(status.success(), "{status:?}");
    let stderr = drain.join().expect("stderr");
    assert!(stderr.contains("stage DB closed"), "{stderr}");
    assert!(!stderr.contains("ERROR"), "{stderr}");
}

fn import(config: &Path, repo: &Path) -> Output {
    Process::new(BIN)
        .arg("import")
        .arg(config)
        .arg(repo)
        .output()
        .expect("run import")
}

fn show_count(s: &common::Setup) -> usize {
    let server = StageServer::open(s.config.clone()).expect("open");
    let n = server.list_shows().expect("shows").len();
    server.close().expect("close");
    n
}

#[test]
fn import_writes_the_band_repository_into_the_stage_db() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup_without_db(tmp.path());
    let fixture = generate(&Spec::default()).expect("fixture");
    let band = &fixture.bands[0];
    let repo = tmp.path().join("repo");
    band.write_repo(&repo).expect("repo");

    let out = import(&s.config_file, &repo);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("imported"), "{stdout}");
    assert!(
        stdout.contains(&format!("asset files: {} copied", band.assets.len())),
        "{stdout}"
    );
    assert_eq!(
        std::fs::read_dir(s.config.asset_dir())
            .expect("asset dir")
            .count(),
        band.assets.len()
    );
    assert_eq!(show_count(&s), band.data.library.shows.len());
    // The imported show can be loaded.
    let mut server = StageServer::open(s.config.clone()).expect("open");
    server.load_show(s.show).expect("load imported show");
    server.close().expect("close");
    // With the show now prepared, another import is refused.
    let again = import(&s.config_file, &repo);
    assert_eq!(again.status.code(), Some(3));
}

#[test]
fn import_refuses_another_band_and_damaged_repositories() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup_without_db(tmp.path());
    let two = generate(&Spec {
        seed: 1,
        profile: Profile::TwoBands,
    })
    .expect("fixture");
    let other = two
        .bands
        .iter()
        .find(|b| b.data.library.band.id != s.config.band_id)
        .expect("another band");
    let repo = tmp.path().join("other");
    other.write_repo(&repo).expect("repo");
    let out = import(&s.config_file, &repo);
    assert_eq!(out.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("belongs to band"), "{stderr}");
    assert!(!s.config.db_path().exists(), "nothing written");

    // A damaged record blocks the import.
    let fixture = generate(&Spec::default()).expect("fixture");
    let repo = tmp.path().join("damaged");
    fixture.bands[0].write_repo(&repo).expect("repo");
    let songs = repo.join("songs");
    let song = std::fs::read_dir(&songs)
        .expect("songs dir")
        .flatten()
        .next()
        .expect("a song file")
        .path();
    std::fs::write(&song, b"{ not json").expect("damage");
    let out = import(&s.config_file, &repo);
    assert_eq!(out.status.code(), Some(3));
    assert!(!s.config.db_path().exists(), "nothing written");

    // Not a repository / usage.
    assert_eq!(import(&s.config_file, tmp.path()).status.code(), Some(3));
    let usage = Process::new(BIN).arg("import").output().expect("run");
    assert_eq!(usage.status.code(), Some(2));
}

#[test]
fn import_is_refused_while_a_show_is_live() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup(tmp.path());
    let fixture = generate(&Spec::default()).expect("fixture");
    let repo = tmp.path().join("repo");
    fixture.bands[0].write_repo(&repo).expect("repo");
    {
        let mut server = StageServer::open(s.config.clone()).expect("open");
        server.load_show(s.show).expect("load");
        let start = server.local_command(Action::NextPage);
        server.apply(&start).expect("start");
        assert_eq!(server.state().phase, Phase::Live);
        server.close().expect("close");
    }
    let out = import(&s.config_file, &repo);
    assert_eq!(out.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("show is loaded"), "{stderr}");
    // The live session is untouched.
    let server = StageServer::open(s.config.clone()).expect("reopen");
    assert_eq!(server.state().phase, Phase::Live);
    server.close().expect("close");
}

/// ADR-0013 defence in depth (M3.3e): a page that does not fit is imported (band data is never
/// discarded) and reported (one `WARN` line, a count in the summary, exit 0); loading a show
/// that uses it is refused with the song and page named.
#[test]
fn import_reports_unfit_pages_and_load_show_refuses_them() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup_without_db(tmp.path());
    let mut band = generate(&Spec::default()).expect("fixture").bands.remove(0);
    let target = common::first_lyrics_page(&band.data.library, s.show);
    let page = band
        .data
        .library
        .pages
        .iter_mut()
        .find(|p| p.id == target.id)
        .expect("page");
    common::overflow(page);
    let repo = tmp.path().join("repo");
    band.write_repo(&repo).expect("repo");

    let out = import(&s.config_file, &repo);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}{stderr}");
    assert!(
        stdout.contains("; 1 page(s) do not fit the stage"),
        "{stdout}"
    );
    let warns: Vec<&str> = stderr
        .lines()
        .filter(|l| l.contains("page does not fit the stage"))
        .collect();
    assert_eq!(warns.len(), 1, "{stderr}");
    for part in [
        format!("song \"{}\"", target.song_title),
        format!("page {}: line_too_wide", target.number),
    ] {
        assert!(warns[0].contains(&part), "{part:?} missing in {stderr}");
    }
    assert_eq!(show_count(&s), band.data.library.shows.len());

    let mut server = StageServer::open(s.config.clone()).expect("open");
    let err = server.load_show(s.show).expect_err("refused");
    assert!(
        err.to_string().starts_with("the show cannot be loaded: "),
        "{err}"
    );
    assert_eq!(server.state().phase, Phase::Idle);
    assert!(server.snapshot().is_none());
    server.close().expect("close");
}
