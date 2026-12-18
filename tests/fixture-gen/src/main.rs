//! `cs-fixture-gen` command line.
//!
//! ```text
//! cs-fixture-gen write [--profile P] [--seed N] <dir>          band repository tree(s)
//! cs-fixture-gen db [--profile P] [--seed N] <file.sqlite3>    new cs-store database
//! cs-fixture-gen text-import [--seed N] [--stanzas N] <file>   over-long plain-text input
//! cs-fixture-gen check                                         drift check of tests/fixtures
//! cs-fixture-gen bless                                         rewrite tests/fixtures
//! ```
//!
//! Profiles: small (default), medium, two-bands, stress. Seed: decimal or `0x…` (default 1).
//! Multi-band profiles write one sub-directory per band (`band-a`, `band-b`).

use std::path::PathBuf;
use std::process::ExitCode;

use cs_fixture_gen::committed::{bless, check, default_fixtures_dir};
use cs_fixture_gen::{Profile, Spec, generate, text_import, write_db};

const USAGE: &str = "usage:
  cs-fixture-gen write [--profile P] [--seed N] <dir>
  cs-fixture-gen db [--profile P] [--seed N] <file.sqlite3>
  cs-fixture-gen text-import [--seed N] [--stanzas N] <file>
  cs-fixture-gen check
  cs-fixture-gen bless
profiles: small (default), medium, two-bands, stress; seed: decimal or 0x hex (default 1)";

struct Args {
    profile: Profile,
    seed: u64,
    stanzas: usize,
    target: Option<PathBuf>,
}

fn parse_u64(s: &str) -> Result<u64, String> {
    let r = match s.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => s.parse(),
    };
    r.map_err(|_| format!("invalid number {s:?}"))
}

fn parse(rest: &[String]) -> Result<Args, String> {
    let mut a = Args {
        profile: Profile::Small,
        seed: 1,
        stanzas: 12,
        target: None,
    };
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--profile" => a.profile = value()?.parse()?,
            "--seed" => a.seed = parse_u64(value()?)?,
            "--stanzas" => {
                a.stanzas = usize::try_from(parse_u64(value()?)?).map_err(|e| e.to_string())?;
            }
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            s => {
                if a.target.is_some() {
                    return Err(format!("unexpected argument {s}"));
                }
                a.target = Some(PathBuf::from(s));
            }
        }
    }
    Ok(a)
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some((cmd, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let a = parse(rest)?;
    let need_target = || a.target.clone().ok_or_else(|| USAGE.to_owned());
    let spec = Spec {
        seed: a.seed,
        profile: a.profile,
    };
    match cmd.as_str() {
        "write" => {
            let dir = need_target()?;
            let fixture = generate(&spec).map_err(|e| e.to_string())?;
            let multi = fixture.bands.len() > 1;
            for band in &fixture.bands {
                let target = if multi {
                    dir.join(&band.dir_name)
                } else {
                    dir.clone()
                };
                let report = band.write_repo(&target).map_err(|e| e.to_string())?;
                println!(
                    "{}: {} written, {} unchanged, {} removed",
                    target.display(),
                    report.written.len(),
                    report.unchanged.len(),
                    report.removed.len()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        "db" => {
            let file = need_target()?;
            let fixture = generate(&spec).map_err(|e| e.to_string())?;
            write_db(&file, &fixture).map_err(|e| e.to_string())?;
            println!(
                "{}: {} band(s), profile {}, seed {}",
                file.display(),
                fixture.bands.len(),
                spec.profile,
                spec.seed
            );
            Ok(ExitCode::SUCCESS)
        }
        "text-import" => {
            let file = need_target()?;
            let text = text_import::overlong_text(a.seed, a.stanzas);
            std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
            println!("{}", file.display());
            Ok(ExitCode::SUCCESS)
        }
        "check" | "bless" if a.target.is_some() || !rest.is_empty() => {
            Err(format!("{cmd} takes no arguments\n{USAGE}"))
        }
        "check" => {
            let dir = default_fixtures_dir();
            let drift = check(&dir).map_err(|e| e.to_string())?;
            if drift.is_empty() {
                println!("fixtures up to date ({})", dir.display());
                Ok(ExitCode::SUCCESS)
            } else {
                eprintln!(
                    "fixtures drift in {} ({} path(s)); run `cargo run -p cs-fixture-gen -- bless` after a deliberate change and review the diff:",
                    dir.display(),
                    drift.len()
                );
                for d in &drift {
                    eprintln!("  {d}");
                }
                Ok(ExitCode::FAILURE)
            }
        }
        "bless" => {
            let dir = default_fixtures_dir();
            let n = bless(&dir).map_err(|e| e.to_string())?;
            println!("{n} fixture files written to {}", dir.display());
            Ok(ExitCode::SUCCESS)
        }
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!("unknown command {other:?}\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::from(2)
        }
    }
}
