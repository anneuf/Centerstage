//! `cs-schema-export [--check] [--out <dir>]`
//!
//! - no flag: writes `packages/contracts/schema/<name>.schema.json` for every root record type.
//! - `--check`: writes nothing; prints every missing, differing or extra file and exits 1 on
//!   drift (used by `scripts/check.mjs`).
//! - `--out <dir>`: target directory instead of the workspace default.
//!
//! Exit codes: 0 ok, 1 drift (check mode), 2 usage or I/O error.

use std::path::PathBuf;
use std::process::ExitCode;

use cs_schema_export::{WriteAction, check, default_out_dir, write};

const USAGE: &str = "usage: cs-schema-export [--check] [--out <dir>]";

fn main() -> ExitCode {
    let mut check_mode = false;
    let mut out: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check" => check_mode = true,
            "--out" => match args.next() {
                Some(dir) => out = Some(PathBuf::from(dir)),
                None => {
                    eprintln!("--out needs a directory\n{USAGE}");
                    return ExitCode::from(2);
                }
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument {other:?}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let dir = out.unwrap_or_else(default_out_dir);

    if check_mode {
        match check(&dir) {
            Ok(drift) if drift.is_empty() => {
                println!("schemas up to date in {}", dir.display());
                ExitCode::SUCCESS
            }
            Ok(drift) => {
                eprintln!("schema drift in {}:", dir.display());
                for d in &drift {
                    eprintln!("  {d}");
                }
                eprintln!("run `npm run contracts:gen` and commit the result");
                ExitCode::from(1)
            }
            Err(e) => {
                eprintln!("cannot check {}: {e}", dir.display());
                ExitCode::from(2)
            }
        }
    } else {
        match write(&dir) {
            Ok(actions) => {
                for a in &actions {
                    match a {
                        WriteAction::Written(n) => println!("written:   {n}"),
                        WriteAction::Unchanged(n) => println!("unchanged: {n}"),
                        WriteAction::Removed(n) => println!("removed:   {n}"),
                    }
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("cannot write {}: {e}", dir.display());
                ExitCode::from(2)
            }
        }
    }
}
