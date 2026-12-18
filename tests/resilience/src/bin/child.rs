//! Child process for the kill tests. Writes in a loop and prints one line to stdout (flushed)
//! after every write that **returned successfully**; the parent kills it at a random-ish point
//! and checks what is on disk. Any error goes to stderr with exit code 2. Every loop stops on
//! its own after [`DEADLINE`] so a stray child never runs forever.
//!
//! Modes:
//! - `store <db> <band0> <band1> <start> <count>`: opens the store, prints `ready`, then writes
//!   member `n` (`start..`) to band `n % 2` in one transaction each and prints `n`. `count > 0`:
//!   after `count` commits, exit immediately **without** closing the store (no checkpoint, the
//!   WAL keeps the commits); `count = 0`: until killed.
//! - `repo <dir>`: alternately writes data set B and A into the repository `dir`, prints the
//!   iteration number.
//! - `bundle <file>`: alternately writes bundle B and A to `file`, prints the iteration number.
//! - `extract <bundle> <dir>`: restores `bundle` into `dir/t<k>` for `k = 0..`; odd targets are
//!   created as empty directories first. Prints `k`.

use std::error::Error;
use std::fs::File;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cs_domain::id::BandId;
use cs_repo_format::{export, write_to_dir};
use cs_resilience::{band_for, member, variants};
use cs_store::Store;

const DEADLINE: Duration = Duration::from_secs(30);

type Res<T = ()> = Result<T, Box<dyn Error>>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("ERROR: {e}");
        std::process::exit(2);
    }
}

fn ack(line: impl std::fmt::Display) -> Res {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}")?;
    out.flush()?;
    Ok(())
}

fn arg(args: &[String], i: usize) -> Res<&str> {
    args.get(i)
        .map(String::as_str)
        .ok_or_else(|| format!("missing argument {i}").into())
}

fn run(args: &[String]) -> Res {
    let start = Instant::now();
    match arg(args, 0)? {
        "store" => {
            let db = PathBuf::from(arg(args, 1)?);
            let bands: [BandId; 2] = [arg(args, 2)?.parse()?, arg(args, 3)?.parse()?];
            let first: u64 = arg(args, 4)?.parse()?;
            let count: u64 = arg(args, 5)?.parse()?;
            let store = Store::open(&db)?;
            ack("ready")?;
            let mut n = first;
            while start.elapsed() < DEADLINE {
                let band = band_for(bands, n);
                let m = member(band, n);
                store.write(move |w| w.upsert_member(band, &m))?;
                ack(n)?; // only after COMMIT returned
                n += 1;
                if count > 0 && n - first == count {
                    // Simulated crash right after the last ack: no close, no checkpoint.
                    std::process::exit(0);
                }
            }
            Ok(())
        }
        "repo" => {
            let dir = PathBuf::from(arg(args, 1)?);
            let v = variants()?;
            let files = [export(&v.b)?, export(&v.a)?];
            let mut i = 0usize;
            while start.elapsed() < DEADLINE {
                write_to_dir(&dir, &files[i % 2], &v.assets)?;
                ack(i)?;
                i += 1;
            }
            Ok(())
        }
        "bundle" => {
            let file = PathBuf::from(arg(args, 1)?);
            let v = variants()?;
            let data = [&v.b, &v.a];
            let mut i = 0usize;
            while start.elapsed() < DEADLINE {
                cs_backup::create_bundle_file(data[i % 2], &v.assets, &file)?;
                ack(i)?;
                i += 1;
            }
            Ok(())
        }
        "extract" => {
            let bundle = Path::new(arg(args, 1)?);
            let dir = Path::new(arg(args, 2)?);
            let mut k = 0usize;
            while start.elapsed() < DEADLINE {
                let target = dir.join(format!("t{k}"));
                if k % 2 == 1 {
                    std::fs::create_dir(&target)?;
                }
                cs_backup::extract_to_dir(BufReader::new(File::open(bundle)?), &target)?;
                ack(k)?;
                k += 1;
            }
            Ok(())
        }
        other => Err(format!("unknown mode {other:?}").into()),
    }
}
