//! Shared helpers of the resilience integration tests.

#![allow(dead_code)] // not every test file uses every helper

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Path of the child binary.
pub const CHILD: &str = env!("CARGO_BIN_EXE_cs-resilience-child");

/// What a killed child printed.
pub struct Killed {
    /// Acknowledged lines (stdout), in order.
    pub acks: Vec<String>,
    /// Errors the child reported before it was killed (must be empty).
    pub stderr: String,
}

/// Starts the child with `args`, kills it after `delay` (TerminateProcess on Windows, SIGKILL
/// on Unix), waits for it and returns everything it printed. Lines already written to the pipe
/// before the kill are not lost.
pub fn run_and_kill<S: AsRef<OsStr>>(args: &[S], delay: Duration) -> Killed {
    let mut child = Command::new(CHILD)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn child");
    let stdout = child.stdout.take().expect("stdout");
    let mut stderr = child.stderr.take().expect("stderr");
    let out = std::thread::spawn(move || {
        BufReader::new(stdout)
            .lines()
            .map(|l| l.expect("child stdout"))
            .collect::<Vec<_>>()
    });
    let err = std::thread::spawn(move || {
        let mut s = String::new();
        stderr.read_to_string(&mut s).expect("child stderr");
        s
    });
    std::thread::sleep(delay);
    child.kill().expect("kill child");
    child.wait().expect("wait for child");
    Killed {
        acks: out.join().expect("stdout reader"),
        stderr: err.join().expect("stderr reader"),
    }
}

/// Runs the child to completion (used by modes with a fixed count).
pub fn run_to_end<S: AsRef<OsStr>>(args: &[S]) -> Killed {
    let out = Command::new(CHILD)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("run child");
    assert!(
        out.status.success(),
        "child failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Killed {
        acks: String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_owned)
            .collect(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// Kill delay of iteration `i`: spread over `0..max_ms` with a deterministic stride so the
/// kill lands in different phases (startup, mid-write, between writes).
pub fn delay(i: usize, max_ms: u64) -> Duration {
    let i = i as u64;
    // 37 and 101 are coprime: the sequence visits every bucket before repeating.
    Duration::from_millis(1 + (i * 37 + i / 101) % max_ms.max(1))
}

/// Every regular file below `root` as relative `/`-separated path → bytes.
pub fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).expect("read dir") {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if entry.file_type().expect("file type").is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .expect("below root")
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.insert(rel, std::fs::read(&path).expect("read file"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// Whether a relative path names a writer temp file.
pub fn is_temp(rel: &str) -> bool {
    rel.ends_with(".cs-tmp")
}

/// Copies `src` to a new file `dst`.
pub fn copy(src: &Path, dst: &Path) -> PathBuf {
    std::fs::copy(src, dst).expect("copy file");
    dst.to_path_buf()
}

/// Prints a result line that the test log keeps (`cargo test -- --nocapture` shows it; the
/// numbers go into RESULTS.md).
pub fn report(line: &str) {
    eprintln!("[resilience] {line}");
}
