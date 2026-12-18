//! Plain log lines on stderr: `cs-stage-server <LEVEL>: <message>` (journald adds timestamps).

/// Writes one log line to stderr.
pub fn log(level: &str, msg: &str) {
    eprintln!("cs-stage-server {level}: {msg}");
}
