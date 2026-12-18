//! M2.3 acceptance: kill the `cs-stage-server` process while it navigates, restart it on the
//! same data dir and check that the position is restored exactly and never advanced.
//!
//! The parent drives the child over the stdin/stdout control channel (`--control-stdin`) with
//! complete commands and mirrors every command on its own `cs-live` engine, so it knows the
//! exact state after each acknowledged command and the state the in-flight command would produce. After each
//! kill (TerminateProcess / SIGKILL) the persisted state must equal the last acknowledged one
//! or the in-flight one (committed, killed before the ack: ADR-0010), nothing else. The
//! restarted server must report that state, unchanged phase, and accept the next command
//! with the next revision.
//!
//! Iterations: 12 for the gate; `CS_STAGE_KILL_ITERATIONS=<n>` for long runs.

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command as Process, Stdio};
use std::time::Duration;

use cs_live::{Action, Command, CommandId, LiveEngine, Outcome, Phase};
use cs_snapshot::Snapshot;
use cs_stage_server::StageServer;
use cs_store::Store;
use serde_json::Value;
use uuid::Uuid;

const BIN: &str = env!("CARGO_BIN_EXE_cs-stage-server");

fn iterations() -> usize {
    std::env::var("CS_STAGE_KILL_ITERATIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or(12)
}

/// Kill delay of iteration `i`, spread over `0..max_ms` (37 is coprime to typical maxima).
fn delay(i: usize, max_ms: u64) -> Duration {
    Duration::from_millis(1 + (i as u64 * 37) % max_ms)
}

/// The persisted state as an engine (what a restarted server must report).
fn persisted(s: &common::Setup) -> LiveEngine {
    let store = Store::open(s.config.db_path()).expect("open store after kill");
    store.quick_check().expect("quick_check");
    let session = store
        .read(|r| r.load_live_state(s.config.band_id))
        .expect("load state")
        .expect("state present");
    store.close().expect("close store");
    let id = session.snapshot_id.expect("show loaded");
    let path = s.config.snapshot_dir().join(format!("{id}.json"));
    let snap = Snapshot::from_bytes(&std::fs::read(path).expect("snapshot file")).expect("verify");
    let (engine, report) =
        LiveEngine::restore(session.state, Some(snap.navigation_plan().clone())).expect("restore");
    assert!(!report.plan_changed && report.adjusted.is_none());
    engine
}

/// Next command for the mirror: a page/song step in the current direction that the engine
/// accepts with a change; every 7th command is stale (rejected, still persisted: dedup), every
/// 11th repeats the previous command (duplicate, nothing persisted).
fn next_command(mirror: &LiveEngine, forward: &mut bool, n: u64, last: Option<Command>) -> Command {
    let id = CommandId(Uuid::now_v7());
    if n % 11 == 10
        && let Some(last) = last
    {
        return last;
    }
    if n % 7 == 6 && mirror.revision() > 0 {
        let mut c = mirror.local_command(id, Action::NextPage);
        c.expected_revision -= 1;
        return c;
    }
    for _ in 0..2 {
        let actions = if *forward {
            [Action::NextPage, Action::NextSong]
        } else {
            [Action::PrevPage, Action::PrevSong]
        };
        let order = if n % 5 == 4 {
            [actions[1], actions[0]]
        } else {
            actions
        };
        for a in order {
            let c = mirror.local_command(id, a);
            if let Outcome::Accepted { changed: true, .. } = mirror.clone().apply(&c).outcome {
                return c;
            }
        }
        *forward = !*forward;
    }
    panic!("no navigable command from {:?}", mirror.position());
}

struct Run {
    acks: usize,
    ready: bool,
    inflight: Option<LiveEngine>,
    mirror: LiveEngine,
}

/// One child run, killed after `kill_after`.
fn run(
    s: &common::Setup,
    mut mirror: LiveEngine,
    forward: &mut bool,
    counter: &mut u64,
    kill_after: Duration,
) -> Run {
    let mut child = Process::new(BIN)
        .arg("--control-stdin")
        .arg(&s.config_file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn server");
    let mut stdin = child.stdin.take().expect("stdin");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));
    let mut stderr = child.stderr.take().expect("stderr");
    let err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let killer = std::thread::spawn(move || {
        std::thread::sleep(kill_after);
        child.kill().expect("kill server");
        child.wait().expect("wait");
    });

    let mut line = String::new();
    let mut out = Run {
        acks: 0,
        ready: false,
        inflight: None,
        mirror: mirror.clone(),
    };
    if stdout.read_line(&mut line).unwrap_or(0) > 0 {
        let ready: Value = serde_json::from_str(&line).expect("ready json");
        assert_eq!(ready["event"], "ready");
        assert!(ready["recovery"].is_null(), "unexpected recovery: {ready}");
        let st = &ready["state"];
        assert_eq!(st["revision"], mirror.revision(), "restored revision");
        assert_eq!(
            st["position"],
            serde_json::to_value(mirror.position()).expect("pos"),
            "restored position"
        );
        assert_eq!(
            st["phase"],
            serde_json::to_value(mirror.phase()).expect("phase")
        );
        out.ready = true;
        let mut last = None;
        loop {
            *counter += 1;
            let cmd = next_command(&mirror, forward, *counter, last);
            last = Some(cmd);
            let mut next = mirror.clone();
            let expected = next.apply(&cmd);
            let req = serde_json::json!({"op": "command", "command": cmd});
            if writeln!(stdin, "{req}")
                .and_then(|()| stdin.flush())
                .is_err()
            {
                out.inflight = Some(next);
                break;
            }
            line.clear();
            if stdout.read_line(&mut line).unwrap_or(0) == 0 {
                out.inflight = Some(next);
                break;
            }
            let resp: Value = serde_json::from_str(&line).expect("response json");
            assert_eq!(resp["ok"], true, "{resp}");
            assert_eq!(
                resp["outcome"],
                serde_json::to_value(expected.outcome).expect("outcome"),
                "server and mirror disagree: {resp}"
            );
            assert_eq!(resp["duplicate"], expected.duplicate);
            assert_eq!(resp["state"]["revision"], next.revision());
            mirror = next;
            out.acks += 1;
        }
    }
    out.mirror = mirror;
    killer.join().expect("killer");
    let stderr = err.join().expect("stderr");
    assert!(!stderr.contains("ERROR"), "server error: {stderr}");
    out
}

#[test]
fn killed_server_restores_last_acknowledged_position_and_never_advances() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup(tmp.path());
    {
        let mut server = StageServer::open(s.config.clone()).expect("open");
        server.load_show(s.show).expect("load show");
        server.close().expect("close");
    }
    let mut mirror = persisted(&s);
    assert_eq!(mirror.phase(), Phase::Prepared);

    let n = iterations();
    let (mut forward, mut counter) = (true, 0u64);
    let (mut acks, mut unacked_commits, mut before_ready, mut min_acks) = (0, 0, 0, usize::MAX);
    for i in 0..n {
        let r = run(&s, mirror, &mut forward, &mut counter, delay(i, 600));
        let restored = persisted(&s);
        let acked = r.mirror;
        if restored.state() == acked.state() {
            // The last acknowledged state (or nothing new) is persisted.
        } else if r.inflight.as_ref().map(LiveEngine::state) == Some(restored.state()) {
            unacked_commits += 1; // committed, killed before the ack (ADR-0010)
        } else {
            panic!(
                "iteration {i}: restored {:?} rev {} is neither the acknowledged {:?} rev {} \
                 nor the in-flight state",
                restored.position(),
                restored.revision(),
                acked.position(),
                acked.revision()
            );
        }
        if acked.phase() != Phase::Prepared {
            assert_eq!(restored.phase(), Phase::Live, "phase unchanged");
        }
        assert!(!restored.state().blackout);
        if !r.ready {
            before_ready += 1;
        }
        acks += r.acks;
        if r.ready {
            min_acks = min_acks.min(r.acks);
        }
        mirror = restored;
    }

    // Final clean restart: same state, and the next command gets the next revision.
    let mut server = StageServer::open(s.config.clone()).expect("final open");
    assert!(server.recovery().is_none());
    assert_eq!(server.state(), mirror.state());
    let cmd = next_command(&mirror, &mut forward, 0, None);
    let applied = server.apply(&cmd).expect("next command");
    assert_eq!(
        applied.outcome,
        Outcome::Accepted {
            revision: mirror.revision() + 1,
            changed: true
        }
    );
    server.close().expect("close");
    eprintln!(
        "stage kill: {n} iterations, {acks} acknowledged commands, 0 lost, 0 advanced; \
         {unacked_commits} kills after COMMIT before ack; {before_ready} kills before ready; \
         fewest acks in a run after ready: {min_acks}"
    );
}
