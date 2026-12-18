//! Loopback latency (M2.7, measurement – not part of the gate):
//!
//! ```sh
//! cargo test --release -p cs-stage-server --test loopback_latency -- --ignored --nocapture
//! ```
//!
//! Client A sends `CS_LATENCY_COMMANDS` (default 1000) commands one at a time (alternating
//! NEXT/PREV PAGE, always accepted); client B only follows. Reported: command → `result` on A,
//! and command → `state` on B (p50/p95/max). Includes the SQLite commit (WAL, `synchronous =
//! FULL`) the server does before answering.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::client::{command, connect};
use cs_live::{Action, Phase};
use cs_protocol::{ClientMessage, ClientView, ResultStatus, ServerMessage};
use cs_stage_server::StageServer;
use cs_stage_server::loopback::{Service, ServiceOptions};
use tokio::sync::Mutex;

fn percentile(sorted: &[Duration], p: f64) -> Duration {
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx]
}

fn report(name: &str, mut v: Vec<Duration>) {
    v.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    eprintln!(
        "{name}: n={} p50={:.3} ms p95={:.3} ms max={:.3} ms",
        v.len(),
        ms(percentile(&v, 0.50)),
        ms(percentile(&v, 0.95)),
        ms(*v.last().expect("samples"))
    );
}

#[test]
#[ignore = "measurement; run explicitly in release"]
fn loopback_latency() {
    let n: usize = std::env::var("CS_LATENCY_COMMANDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1000);
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup(tmp.path());
    let server = StageServer::open(s.config.clone()).expect("open");
    let service = Service::start(server, ServiceOptions::from_config(&s.config)).expect("start");
    let port = service.port();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let (to_result, to_state) = rt.block_on(async move {
        let mut a = connect(port).await;
        let (_, _) = a.hello(ClientView::Admin).await;
        let mut b = connect(port).await;
        let (_, _) = b.hello(ClientView::Stage).await;
        assert!(a.load_show(s.show).await.ok);
        let mut st = a.state().await;
        let _ = b.state().await;
        a.send(&ClientMessage::Command(command(&st, Action::NextPage)))
            .await;
        let _ = a.result().await;
        st = a.state().await;
        let _ = b.state().await;
        assert_eq!(st.phase, Phase::Live);
        // Move one page in so PREV is always valid.
        a.send(&ClientMessage::Command(command(&st, Action::NextPage)))
            .await;
        let _ = a.result().await;
        st = a.state().await;
        let _ = b.state().await;

        // B records the arrival time of every revision.
        let arrivals: Arc<Mutex<Vec<(u64, Instant)>>> = Arc::default();
        let rec = Arc::clone(&arrivals);
        let follower = tokio::spawn(async move {
            for _ in 0..n {
                match b.recv().await {
                    ServerMessage::State(s) => rec.lock().await.push((s.revision, Instant::now())),
                    other => panic!("follower got {other:?}"),
                }
            }
        });
        let mut sent = Vec::with_capacity(n);
        let mut to_result = Vec::with_capacity(n);
        for i in 0..n {
            let action = if i % 2 == 0 {
                Action::PrevPage
            } else {
                Action::NextPage
            };
            let cmd = command(&st, action);
            let t0 = Instant::now();
            a.send(&ClientMessage::Command(cmd)).await;
            let r = a.result().await;
            to_result.push(t0.elapsed());
            assert_eq!(r.status, ResultStatus::Accepted, "{r:?}");
            sent.push((r.revision, t0));
            st = a.state().await;
        }
        follower.await.expect("follower");
        let arrivals = arrivals.lock().await.clone();
        let to_state: Vec<Duration> = sent
            .iter()
            .map(|(rev, t0)| {
                let (_, at) = arrivals
                    .iter()
                    .find(|(r, _)| r == rev)
                    .expect("state for every revision");
                at.duration_since(*t0)
            })
            .collect();
        (to_result, to_state)
    });
    report("command -> result (requester)", to_result);
    report("command -> state (second client)", to_state);
    service.shutdown().expect("shutdown");
}
