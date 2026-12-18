//! `cs-stage-server` – stage server process.
//!
//! ```text
//! cs-stage-server [--control-stdin] <config.json>   run the server
//! cs-stage-server import <config.json> <repo-dir>   import a band repository into the stage DB
//! ```
//!
//! Run mode: opens the stage DB, restores the live session, serves the loopback HTTP/WebSocket
//! API on `127.0.0.1:<http.port>` ([`cs_stage_server::loopback`]) and reads the foot switch
//! (Linux evdev). Runs until SIGINT/SIGTERM (Ctrl-C on Windows), then closes the stage DB and
//! exits 0. With `--control-stdin` the line-delimited JSON harness on stdin/stdout is enabled
//! as well (dev/test only, [`cs_stage_server::control`]); then the end of stdin also stops the
//! server. Logs plain lines to stderr, always including `listening on 127.0.0.1:<port>`.
//!
//! Exit codes (run): 0 clean stop, 1 runtime error (stage DB, port in use), 2 usage/config.
//! Exit codes (import): see [`cs_stage_server::import`] (0 ok, 1 failed, 2 usage/config,
//! 3 refused).

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
#[cfg(target_os = "linux")]
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Instant;

use cs_stage_server::import::{EXIT_USAGE, import_repository};
use cs_stage_server::input;
use cs_stage_server::log::log;
use cs_stage_server::loopback::{Handle, Service, ServiceOptions};
use cs_stage_server::{Config, StageServer};

const USAGE: &str = "usage:\n  cs-stage-server [--control-stdin] <config.json>\n  \
                     cs-stage-server import <config.json> <repo-dir>";

enum Cli {
    Run {
        config: PathBuf,
        control_stdin: bool,
    },
    Import {
        config: PathBuf,
        repo: PathBuf,
    },
}

fn parse_args(args: &[String]) -> Option<Cli> {
    let mut control_stdin = false;
    let mut rest: Vec<&str> = Vec::new();
    for a in args {
        match a.as_str() {
            "--control-stdin" => control_stdin = true,
            "-h" | "--help" => return None,
            other => rest.push(other),
        }
    }
    match rest.as_slice() {
        ["import", config, repo] if !control_stdin => Some(Cli::Import {
            config: PathBuf::from(config),
            repo: PathBuf::from(repo),
        }),
        ["--config", p] | [p] if !p.starts_with('-') && *p != "import" => Some(Cli::Run {
            config: PathBuf::from(p),
            control_stdin,
        }),
        _ => None,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Some(Cli::Run {
            config,
            control_stdin,
        }) => run(&config, control_stdin),
        Some(Cli::Import { config, repo }) => import(&config, &repo),
        None => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn load_config(path: &Path) -> Option<Config> {
    match Config::from_file(path) {
        Ok(c) => Some(c),
        Err(e) => {
            log("ERROR", &e.to_string());
            None
        }
    }
}

fn import(config: &Path, repo: &Path) -> ExitCode {
    let Some(config) = load_config(config) else {
        return ExitCode::from(EXIT_USAGE);
    };
    match import_repository(&config, repo) {
        Ok(summary) => {
            for w in &summary.warnings {
                log("WARN", &format!("repository: {w}"));
            }
            for p in &summary.unfit_pages {
                log(
                    "WARN",
                    &format!("page does not fit the stage (shows using it cannot be loaded): {p}"),
                );
            }
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            log("ERROR", &e.to_string());
            ExitCode::from(e.exit_code())
        }
    }
}

fn run(path: &Path, control_stdin: bool) -> ExitCode {
    let Some(config) = load_config(path) else {
        return ExitCode::from(2);
    };
    log(
        "INFO",
        &format!(
            "band {}, data dir {}",
            config.band_id,
            config.data_dir.display()
        ),
    );
    let server = match StageServer::open(config.clone()) {
        Ok(s) => s,
        Err(e) => {
            log("ERROR", &format!("cannot open the stage DB: {e}"));
            return ExitCode::from(1);
        }
    };
    if let Some(r) = server.recovery() {
        log(
            "WARN",
            &format!(
                "started without a show (operator must reload): {}",
                r.reason
            ),
        );
    }
    if let Some(r) = server
        .restore_report()
        .filter(|r| r.plan_changed || r.adjusted.is_some())
    {
        log("WARN", &format!("restore adjusted the session: {r:?}"));
    }
    let opts = ServiceOptions {
        control_stdout: control_stdin,
        handle_signals: true,
        ..ServiceOptions::from_config(&config)
    };
    let service = match Service::start(server, opts) {
        Ok(s) => s,
        Err(e) => {
            log(
                "ERROR",
                &format!("cannot listen on 127.0.0.1:{}: {e}", config.http.port),
            );
            return ExitCode::from(1);
        }
    };
    start_foot_switch(&config, &service.handle());
    if control_stdin && let Err(e) = start_stdin(service.handle()) {
        log("ERROR", &format!("cannot start the stdin reader: {e}"));
        service.handle().shutdown();
    }
    match service.wait() {
        Ok(()) => {
            log("INFO", "stopped; stage DB closed");
            ExitCode::SUCCESS
        }
        Err(e) => {
            log("ERROR", &format!("close: {e}"));
            ExitCode::from(1)
        }
    }
}

/// `--control-stdin`: every stdin line goes to the writer; the end of stdin (or a read error)
/// stops the server.
fn start_stdin(handle: Handle) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("stdin".into())
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                match line {
                    Ok(l) => {
                        if !handle.control_line(l) {
                            return;
                        }
                    }
                    Err(e) => {
                        log("ERROR", &format!("stdin: {e}"));
                        break;
                    }
                }
            }
            handle.shutdown();
        })
        .map(|_| ())
}

/// Starts the foot-switch input (Linux evdev) unless disabled; gestures and attach/detach go
/// to the writer.
fn start_foot_switch(config: &Config, handle: &Handle) {
    let fs = &config.foot_switch;
    if !fs.enabled {
        log("INFO", "foot switch disabled in the config");
        return;
    }
    if !cfg!(target_os = "linux") {
        log(
            "INFO",
            "foot switch: evdev input is Linux-only (browser keys still work)",
        );
        return;
    }
    let epoch = Instant::now();
    let (src_tx, src_rx) = mpsc::channel();
    let timing = fs.timing;
    let gestures = handle.clone();
    let pump = std::thread::Builder::new()
        .name("foot-switch".into())
        .spawn(move || {
            input::pump(&src_rx, epoch, timing, |g| gestures.gesture(g));
        });
    if let Err(e) = pump {
        log("WARN", &format!("foot switch: cannot start: {e}"));
        return;
    }
    #[cfg(target_os = "linux")]
    {
        let status = handle.clone();
        let on_count: input::linux::AttachFn = Arc::new(move |open: usize| {
            status.foot_switch_attached(open > 0);
        });
        if let Err(e) = input::linux::spawn(fs, epoch, src_tx, log, on_count) {
            log(
                "WARN",
                &format!("foot switch: cannot start the device scan: {e}"),
            );
        }
    }
    #[cfg(not(target_os = "linux"))]
    drop(src_tx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn command_line() {
        assert!(matches!(
            parse_args(&args(&["c.json"])),
            Some(Cli::Run {
                control_stdin: false,
                ..
            })
        ));
        assert!(matches!(
            parse_args(&args(&["--control-stdin", "c.json"])),
            Some(Cli::Run {
                control_stdin: true,
                ..
            })
        ));
        assert!(matches!(
            parse_args(&args(&["--config", "c.json", "--control-stdin"])),
            Some(Cli::Run {
                control_stdin: true,
                ..
            })
        ));
        assert!(matches!(
            parse_args(&args(&["import", "c.json", "repo"])),
            Some(Cli::Import { .. })
        ));
        for bad in [
            &[][..],
            &["-h"],
            &["import", "c.json"],
            &["--control-stdin", "import", "c.json", "repo"],
            &["a", "b"],
            &["--verbose", "c.json"],
        ] {
            assert!(parse_args(&args(bad)).is_none(), "{bad:?}");
        }
    }
}
