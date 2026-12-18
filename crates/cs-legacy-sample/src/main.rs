//! `cs-legacy-sample --source <legacy.sqlite3> --out <dir> [--band-name <name>] [--repo]
//! [--force] [--keep-copy] [--allow-out-anywhere]` – see the library documentation.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use cs_legacy_sample::{DEFAULT_BAND_NAME, Options, run};

const USAGE: &str = "usage: cs-legacy-sample --source <legacy.sqlite3> --out <dir> \
[--band-name <name>] [--repo] [--force] [--keep-copy] [--allow-out-anywhere]\n\
--out must be inside <repo>/legacy/ unless --allow-out-anywhere.";

fn parse(args: &[String]) -> Result<Options, String> {
    let mut source = None;
    let mut out = None;
    let mut opts = Options {
        source: PathBuf::new(),
        out: PathBuf::new(),
        band_name: DEFAULT_BAND_NAME.to_owned(),
        repo: false,
        force: false,
        keep_copy: false,
        allow_out_anywhere: false,
        repo_root: Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(".."),
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--source" => source = Some(PathBuf::from(value()?)),
            "--out" => out = Some(PathBuf::from(value()?)),
            "--band-name" => opts.band_name = value()?,
            "--repo" => opts.repo = true,
            "--force" => opts.force = true,
            "--keep-copy" => opts.keep_copy = true,
            "--allow-out-anywhere" => opts.allow_out_anywhere = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    opts.source = source.ok_or("--source is required")?;
    opts.out = out.ok_or("--out is required")?;
    Ok(opts)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let opts = match parse(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&opts) {
        Ok(report) => {
            print!("{}", report.summary());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
