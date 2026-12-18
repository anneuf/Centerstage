//! Loopback HTTP/WebSocket API (M2.7, contract `docs/architecture/contracts/loopback-api.md`).
//!
//! Threads:
//!
//! - **writer** (`stage-writer`, one OS thread): owns the [`StageServer`] and handles work
//!   items one at a time from an unbounded channel ([`writer`]). SQLite commits happen here, so
//!   they never block the async runtime.
//! - **network** (`loopback-net` + a 2-worker Tokio runtime): axum on `127.0.0.1:<port>`
//!   (`TCP_NODELAY` on every accepted socket), one task per WebSocket connection. Connections
//!   send work to the writer; the writer answers through a bounded per-connection queue
//!   (`result`/`load_result` to the requester, `state` to everybody). HTTP reads ask the writer
//!   over a oneshot reply.
//! - Producers outside the runtime (stdin harness, foot-switch pump, Linux device scan) use a
//!   cloneable [`Handle`].
//!
//! Shutdown has one path: the writer stops (on [`Handle::shutdown`], a signal, or stdout loss in
//! harness mode), closes the stage DB and signals the network thread, which closes the
//! WebSocket connections and stops axum (bounded by 2 s).

mod http;
mod writer;
mod ws;

use std::net::{Ipv4Addr, SocketAddr, TcpListener as StdListener};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use axum::serve::ListenerExt;
use tokio::sync::{mpsc, oneshot, watch};

use crate::config::Config;
use crate::input::GestureEvent;
use crate::log::log;
use crate::server::{ServerError, StageServer};

pub use http::{host_allowed, origin_allowed, resolve};

use writer::Work;

/// How long the network side may take to wind down after the writer stopped.
const NET_SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// Service settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceOptions {
    /// Port on `127.0.0.1`; `0` = any free port.
    pub port: u16,
    pub web_root: Option<PathBuf>,
    /// Stdin harness mode: the writer prints the `ready` line and the control responses on
    /// stdout.
    pub control_stdout: bool,
    /// Stop on SIGINT/SIGTERM (Ctrl-C on Windows). Off in tests.
    pub handle_signals: bool,
}

impl ServiceOptions {
    /// From the config's `http` section; no stdout harness, no signal handling.
    #[must_use]
    pub fn from_config(config: &Config) -> Self {
        ServiceOptions {
            port: config.http.port,
            web_root: config.http.web_root.clone(),
            control_stdout: false,
            handle_signals: false,
        }
    }
}

/// Sends work to the writer from any thread. Every method returns `false` (or does nothing)
/// once the writer has stopped.
#[derive(Clone)]
pub struct Handle {
    work: mpsc::UnboundedSender<Work>,
}

impl Handle {
    /// A foot-switch gesture (applied as a local command).
    pub fn gesture(&self, g: GestureEvent) -> bool {
        self.work.send(Work::Gesture(g)).is_ok()
    }

    /// Foot-switch attach state changed (at least one evdev device open or none).
    pub fn foot_switch_attached(&self, attached: bool) -> bool {
        self.work.send(Work::FootSwitch { attached }).is_ok()
    }

    /// One stdin control line (`--control-stdin` harness).
    pub fn control_line(&self, line: String) -> bool {
        self.work.send(Work::ControlLine(line)).is_ok()
    }

    /// Asks the writer to stop (after the work queued before this).
    pub fn shutdown(&self) {
        let _ = self.work.send(Work::Shutdown);
    }
}

/// The running service.
pub struct Service {
    port: u16,
    handle: Handle,
    net: JoinHandle<()>,
    writer: JoinHandle<Result<(), ServerError>>,
}

impl Service {
    /// Binds `127.0.0.1:<port>`, starts the writer (taking ownership of `server`) and the
    /// network thread, and logs `listening on 127.0.0.1:<port>`.
    pub fn start(server: StageServer, opts: ServiceOptions) -> std::io::Result<Service> {
        let listener = StdListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, opts.port)))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("loopback-rt")
            .enable_all()
            .build()?;
        if let Some(root) = &opts.web_root
            && !root.is_dir()
        {
            log(
                "WARN",
                &format!(
                    "http.web_root {} is not a directory: static files answer 404",
                    root.display()
                ),
            );
        }

        let (work_tx, work_rx) = mpsc::unbounded_channel();
        let (done_tx, done_rx) = oneshot::channel();
        let (stop_tx, stop_rx) = watch::channel(false);
        let ctx = http::AppContext {
            work: work_tx.clone(),
            port,
            web_root: opts.web_root.clone().map(Arc::new),
            snapshot_dir: Arc::new(server.config().snapshot_dir()),
            asset_dir: Arc::new(server.config().asset_dir()),
            stop: stop_rx,
        };
        let control_stdout = opts.control_stdout;
        let writer = std::thread::Builder::new()
            .name("stage-writer".into())
            .spawn(move || writer::run(server, work_rx, done_tx, port, control_stdout))?;
        let handle_signals = opts.handle_signals;
        let net = std::thread::Builder::new()
            .name("loopback-net".into())
            .spawn(move || {
                runtime.block_on(serve(listener, ctx, stop_tx, done_rx, handle_signals));
                runtime.shutdown_timeout(Duration::from_secs(1));
            });
        let net = match net {
            Ok(n) => n,
            Err(e) => {
                let _ = work_tx.send(Work::Shutdown);
                let _ = writer.join();
                return Err(e);
            }
        };
        log("INFO", &format!("listening on 127.0.0.1:{port}"));
        Ok(Service {
            port,
            handle: Handle { work: work_tx },
            net,
            writer,
        })
    }

    /// The bound port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    #[must_use]
    pub fn handle(&self) -> Handle {
        self.handle.clone()
    }

    /// Blocks until the service has stopped; returns the result of closing the stage DB.
    pub fn wait(self) -> Result<(), ServerError> {
        let Service {
            handle,
            net,
            writer,
            ..
        } = self;
        drop(handle);
        let writer_result = writer.join().unwrap_or_else(|_| {
            Err(ServerError::Io(std::io::Error::other(
                "stage writer thread panicked",
            )))
        });
        let _ = net.join();
        writer_result
    }

    /// Stops the service and waits for it ([`Handle::shutdown`] + [`Service::wait`]).
    pub fn shutdown(self) -> Result<(), ServerError> {
        self.handle.shutdown();
        self.wait()
    }
}

async fn serve(
    listener: StdListener,
    ctx: http::AppContext,
    stop_tx: watch::Sender<bool>,
    mut done_rx: oneshot::Receiver<()>,
    handle_signals: bool,
) {
    let work = ctx.work.clone();
    let listener = match tokio::net::TcpListener::from_std(listener) {
        Ok(l) => l,
        Err(e) => {
            log("ERROR", &format!("cannot use the listening socket: {e}"));
            let _ = work.send(Work::Shutdown);
            let _ = done_rx.await;
            return;
        }
    };
    // Small, latency-critical frames: without TCP_NODELAY, Nagle + delayed ACK add ~40 ms
    // (ADR-0012, P2).
    let listener = listener.tap_io(|tcp| {
        if let Err(e) = tcp.set_nodelay(true) {
            log("WARN", &format!("cannot set TCP_NODELAY: {e}"));
        }
    });
    let mut graceful = stop_tx.subscribe();
    let app = http::router(ctx);
    let server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = graceful.wait_for(|stop| *stop).await;
            })
            .await
    });
    let mut writer_done = false;
    tokio::select! {
        () = shutdown_signal(), if handle_signals => {
            log("INFO", "signal received: shutting down");
            let _ = work.send(Work::Shutdown);
        }
        _ = &mut done_rx => writer_done = true,
    }
    if !writer_done {
        let _ = done_rx.await;
    }
    let _ = stop_tx.send(true);
    match tokio::time::timeout(NET_SHUTDOWN_GRACE, server).await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(e))) => log("WARN", &format!("HTTP server: {e}")),
        Ok(Err(e)) => log("WARN", &format!("HTTP server task: {e}")),
        Err(_) => log("WARN", "HTTP server did not stop in time"),
    }
}

/// Resolves on SIGINT (Ctrl-C) or, on Unix, SIGTERM. Never resolves if no handler can be
/// installed (logged).
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            log("WARN", &format!("cannot listen for Ctrl-C: {e}"));
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    () = ctrl_c => {}
                    _ = term.recv() => {}
                }
            }
            Err(e) => {
                log("WARN", &format!("cannot listen for SIGTERM: {e}"));
                ctrl_c.await;
            }
        }
    }
    #[cfg(not(unix))]
    ctrl_c.await;
}
