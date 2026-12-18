// Release-build smoke test of the desktop app (M3.8a): a dev tool, NOT part of the gate.
//
// 1. Builds the RELEASE app: `npm run tauri -w @cs/management-desktop -- build` (UI embedded,
//    no debug hooks). With --bundle it also turns bundling on for this build only
//    (`--config {"bundle":{"active":true}}`) for the host's default targets, unsigned
//    (Windows: nsis, msi; macOS: app, dmg; Linux: deb, appimage) or for --bundles a,b.
// 2. Checks the binary: no `CS_DESKTOP_` string (debug hooks compiled out).
// 3. Run 1: copies the synthetic fixture tests/fixtures/repos/small to <temp>/repo and starts
//    `cs-desktop --smoke-test <temp>` (release-safe smoke mode, src-tauri/src/smoke.rs). The app
//    starts normally on <temp>/data, imports the repo, opens its main window, waits until the UI
//    has loaded and asked for its data, writes <temp>/smoke-result.json and quits through its
//    normal exit path.
// 4. Run 2: the repo removed, the same data dir again: the band and its counts must still be
//    there (the library survived the clean exit; the instance lock was released). On macOS the
//    executable inside the .app bundle is used for run 2 when the bundle was built.
// 5. Prints a summary and writes it to target/smoke-release-<platform>.json (git-ignored);
//    removes the temp folder (unless --keep).
//
// The app window appears for a few seconds per run (it is the real window). Nothing is captured
// from the screen. Synthetic data only.
//
// Usage (from the repository root):
//   node apps/management-desktop/scripts/smoke-release.mjs [--skip-build] [--bundle]
//     [--bundles nsis,msi] [--keep] [--timeout SECONDS]
// Exit code 0 only if the build and both runs passed.
import { Buffer } from "node:buffer";
import { spawn, spawnSync } from "node:child_process";
import console from "node:console";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { performance } from "node:perf_hooks";
import process from "node:process";
import { clearTimeout, setTimeout } from "node:timers";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..", "..", "..");
const FIXTURE = path.join(ROOT, "tests", "fixtures", "repos", "small");
const RELEASE = path.join(ROOT, "target", "release");
const isWindows = process.platform === "win32";
const isMac = process.platform === "darwin";
const EXE = path.join(RELEASE, isWindows ? "cs-desktop.exe" : "cs-desktop");
const DEFAULT_BUNDLES = isWindows ? ["nsis", "msi"] : isMac ? ["app", "dmg"] : ["deb", "appimage"];

function parseArgs(argv) {
  const opts = { build: true, bundle: false, bundles: null, keep: false, timeout: 150 };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--skip-build") opts.build = false;
    else if (a === "--bundle") opts.bundle = true;
    else if (a === "--keep") opts.keep = true;
    else if (a === "--bundles") {
      opts.bundle = true;
      opts.bundles = String(argv[++i] ?? "")
        .split(",")
        .filter(Boolean);
    } else if (a === "--timeout") opts.timeout = Number(argv[++i]);
    else {
      console.error(`unknown argument: ${a}`);
      process.exit(2);
    }
  }
  if (!Number.isFinite(opts.timeout) || opts.timeout <= 0) {
    console.error("--timeout needs a number of seconds");
    process.exit(2);
  }
  return opts;
}

const MB = (bytes) => Math.round((bytes / 1024 / 1024) * 10) / 10;

function sizeOf(p) {
  const st = fs.statSync(p);
  if (!st.isDirectory()) return st.size;
  return fs.readdirSync(p).reduce((sum, name) => sum + sizeOf(path.join(p, name)), 0);
}

const ARTIFACT = /\.(app|dmg|msi|exe|deb|rpm|AppImage)$/;

/** Bundles under target/release/bundle/<target>/ (files and .app folders), with sizes. */
function listBundles() {
  const dir = path.join(RELEASE, "bundle");
  if (!fs.existsSync(dir)) return [];
  const out = [];
  for (const target of fs.readdirSync(dir)) {
    const tdir = path.join(dir, target);
    if (!fs.statSync(tdir).isDirectory()) continue;
    for (const name of fs.readdirSync(tdir)) {
      const p = path.join(tdir, name);
      if (!ARTIFACT.test(name)) continue; // e.g. bundle_dmg.sh, icon.icns next to the .dmg
      out.push({ target, file: path.relative(ROOT, p), sizeMB: MB(sizeOf(p)) });
    }
  }
  return out;
}

function build(opts) {
  const args = ["run", "tauri", "-w", "@cs/management-desktop", "--", "build"];
  let bundles = [];
  let conf = null;
  if (opts.bundle) {
    bundles = opts.bundles ?? DEFAULT_BUNDLES;
    // JSON on the command line: through a file to avoid shell quoting differences.
    conf = path.join(RELEASE, `cs-smoke-bundle-${process.pid}.json`);
    fs.mkdirSync(RELEASE, { recursive: true });
    fs.writeFileSync(conf, JSON.stringify({ bundle: { active: true } }));
    args.push("--config", conf, "--bundles", bundles.join(","));
  }
  // Remove old bundles so the listing shows only what this build produced.
  fs.rmSync(path.join(RELEASE, "bundle"), { recursive: true, force: true });
  console.log(`> npm ${args.join(" ")}`);
  const started = performance.now();
  // npm is a .cmd shim on Windows; the arguments are fixed strings and a path below the
  // repository's target folder (the repository path must not contain spaces on Windows).
  const r = spawnSync(isWindows ? "npm.cmd" : "npm", args, {
    cwd: ROOT,
    stdio: "inherit",
    shell: isWindows,
  });
  if (conf) fs.rmSync(conf, { force: true });
  const seconds = Math.round((performance.now() - started) / 100) / 10;
  return { ok: r.status === 0, status: r.status, seconds, bundlesRequested: bundles };
}

function binaryHasNoDebugHooks(exe) {
  return !fs.readFileSync(exe).includes(Buffer.from("CS_DESKTOP_"));
}

/** Runs `exe --smoke-test dir`; resolves with the exit code, stderr and the parsed result. */
function runSmoke(exe, dir, timeoutSec) {
  const resultFile = path.join(dir, "smoke-result.json");
  fs.rmSync(resultFile, { force: true });
  return new Promise((resolve) => {
    const started = performance.now();
    const child = spawn(exe, ["--smoke-test", dir], {
      cwd: dir,
      stdio: ["ignore", "ignore", "pipe"],
    });
    let stderr = "";
    child.stderr.on("data", (d) => (stderr += d));
    const timer = setTimeout(() => {
      stderr += `\n[smoke-release] killed after ${timeoutSec} s`;
      child.kill("SIGKILL");
    }, timeoutSec * 1000);
    child.on("error", (e) => (stderr += `\n[smoke-release] ${e.message}`));
    child.on("close", (code, signal) => {
      clearTimeout(timer);
      let result = null;
      try {
        result = JSON.parse(fs.readFileSync(resultFile, "utf8"));
      } catch (e) {
        stderr += `\n[smoke-release] no result: ${e.message}`;
      }
      const seconds = Math.round((performance.now() - started) / 100) / 10;
      resolve({
        exe: path.relative(ROOT, exe),
        code,
        signal,
        seconds,
        stderr: stderr.trim(),
        result,
      });
    });
  });
}

/** Problems of a run (empty = passed). `expect`: { imported, counts } */
function check(run, expect) {
  const p = [];
  const r = run.result;
  if (run.code !== 0) p.push(`exit code ${run.code}${run.signal ? ` (${run.signal})` : ""}`);
  if (!r) return [...p, "no result file"];
  if (r.format !== "cs-desktop-smoke v1") p.push(`format ${r.format}`);
  if (r.ok !== true) p.push(`not ok: ${r.failure}`);
  if (r.debugBuild !== false) p.push("not a release build");
  for (const k of ["libraryOpened", "windowCreated", "pageLoaded", "libraryClosed"]) {
    if (r[k] !== true) p.push(`${k} is ${r[k]}`);
  }
  for (const c of ["app_info", "list_bands", "library_summary", "list_songs"]) {
    if (!r.uiCommands?.includes(c)) p.push(`the UI did not call ${c}`);
  }
  if (r.bands?.length !== 1) p.push(`${r.bands?.length} bands`);
  const counts = r.bands?.[0]?.counts;
  if (!counts || counts.songs < 1 || counts.pages < 1 || counts.shows < 1) {
    p.push(`counts ${JSON.stringify(counts)}`);
  }
  if (expect.imported) {
    if (!r.import) p.push("nothing imported");
    else if (JSON.stringify(r.import.counts) !== JSON.stringify(counts)) {
      p.push("imported counts differ from the library counts");
    }
  } else {
    if (r.import) p.push("imported although no repo was given");
    if (JSON.stringify(counts) !== JSON.stringify(expect.counts)) {
      p.push(`counts changed after the restart: ${JSON.stringify(counts)}`);
    }
  }
  return p;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const report = {
    host: os.hostname(),
    platform: `${process.platform}-${process.arch}`,
    os: `${os.type()} ${os.release()}`,
    date: new Date().toISOString(),
  };
  let failed = false;

  if (opts.build) {
    report.build = build(opts);
    if (!report.build.ok) failed = true;
  } else {
    report.build = { skipped: true };
  }
  if (!failed && !fs.existsSync(EXE)) {
    report.build.error = `no binary at ${path.relative(ROOT, EXE)}`;
    failed = true;
  }

  if (!failed) {
    report.binary = {
      file: path.relative(ROOT, EXE),
      sizeMB: MB(fs.statSync(EXE).size),
      noDebugHooks: binaryHasNoDebugHooks(EXE),
    };
    if (!report.binary.noDebugHooks) failed = true;
    report.bundles = listBundles();
    if (report.build.bundlesRequested) {
      report.bundlesMissing = report.build.bundlesRequested.filter(
        (t) => !report.bundles.some((b) => b.target === (t === "app" ? "macos" : t)),
      );
    }

    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "cs-smoke-"));
    try {
      fs.cpSync(FIXTURE, path.join(tmp, "repo"), { recursive: true });
      const run1 = await runSmoke(EXE, tmp, opts.timeout);
      run1.problems = check(run1, { imported: true });

      fs.rmSync(path.join(tmp, "repo"), { recursive: true, force: true });
      const app = report.bundles.find((b) => b.target === "macos" && b.file.endsWith(".app"));
      const exe2 = app ? path.join(ROOT, app.file, "Contents", "MacOS", "cs-desktop") : EXE;
      const run2 = await runSmoke(exe2, tmp, opts.timeout);
      run2.problems = check(run2, {
        imported: false,
        counts: run1.result?.bands?.[0]?.counts,
      });
      report.runs = [run1, run2];
      if (run1.problems.length > 0 || run2.problems.length > 0) failed = true;
    } finally {
      if (opts.keep) console.log(`kept ${tmp}`);
      else fs.rmSync(tmp, { recursive: true, force: true });
    }
  }

  report.passed = !failed;
  const out = path.join(ROOT, "target", `smoke-release-${process.platform}.json`);
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, JSON.stringify(report, null, 2) + "\n");
  console.log(JSON.stringify(report, null, 2));
  console.log(`${failed ? "SMOKE FAILED" : "SMOKE PASSED"} (report: ${path.relative(ROOT, out)})`);
  process.exit(failed ? 1 : 0);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
