#!/usr/bin/env node
// Local quality gate for Centerstage Mk4 (ADR-0004). Runs on Windows, Linux and macOS.
//
// Usage: node scripts/check.mjs [--rust] [--ts]
//   no flag  run everything
//   --rust   Rust steps only
//   --ts     TypeScript steps only
// Requires: cargo on PATH, rustup target wasm32-unknown-unknown; `npm ci` done for the
// TypeScript steps.
// Exit code 0 only if every step passed; stops at the first failure.

import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const args = new Set(process.argv.slice(2));
const unknown = [...args].filter((a) => a !== "--rust" && a !== "--ts");
if (unknown.length > 0) {
  console.error(`unknown argument(s): ${unknown.join(" ")}`);
  process.exit(2);
}
const runAll = args.size === 0;
const runRust = runAll || args.has("--rust");
const runTs = runAll || args.has("--ts");

const isWindows = process.platform === "win32";
// npm/npx are .cmd shims on Windows; Node refuses to spawn those without a shell.
// All arguments below are fixed strings, so using the shell there is safe.
const npm = isWindows ? "npm.cmd" : "npm";

const steps = [];
if (runRust) {
  steps.push(
    ["cargo fmt", "cargo", ["fmt", "--all", "--check"]],
    [
      "cargo clippy",
      "cargo",
      ["clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"],
    ],
    // cs-app without the `host` feature, as the stage server builds it (M4.5a).
    [
      "cargo clippy (cs-app without host)",
      "cargo",
      [
        "clippy",
        "-p",
        "cs-app",
        "--no-default-features",
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
      ],
    ],
    ["cargo test", "cargo", ["test", "--workspace", "--locked"]],
    // The stage server must not link the Git host client (M4.8 security review, L5).
    ["stage server dependencies", process.execPath, ["scripts/check-stage-deps.mjs"]],
    // THIRD-PARTY-NOTICES.md must match the dependency tree (release review, beta).
    ["third-party notices", process.execPath, ["scripts/gen-third-party-notices.mjs", "--check"]],
    // Rust types vs. packages/contracts/schema (M1.3): fails if a type changed without
    // `npm run contracts:gen`.
    ["schema drift", "cargo", ["run", "-q", "-p", "cs-schema-export", "--locked", "--", "--check"]],
    // Generator vs. committed tests/fixtures (M1.6): fails if the generator changed without
    // `cargo run -p cs-fixture-gen -- bless`, or a fixture file was edited by hand.
    ["fixtures drift", "cargo", ["run", "-q", "-p", "cs-fixture-gen", "--locked", "--", "check"]],
    // cs-live, cs-snapshot, cs-input and cs-protocol must build for the browser (ADR-0015, M2.1/M2.2/M2.6/M2.7). Needs
    // `rustup target add wasm32-unknown-unknown` once per host.
    [
      "wasm build (cs-live, cs-snapshot, cs-input, cs-protocol)",
      "cargo",
      [
        "build",
        "-q",
        "-p",
        "cs-live",
        "-p",
        "cs-snapshot",
        "-p",
        "cs-input",
        "-p",
        "cs-protocol",
        "--target",
        "wasm32-unknown-unknown",
        "--locked",
      ],
    ],
  );
}
if (runTs) {
  if (!existsSync(join(root, "node_modules"))) {
    console.error("node_modules missing: run `npm ci` in the repository root first.");
    process.exit(2);
  }
  steps.push(
    // packages/contracts/schema vs. the generated TypeScript types (M1.3).
    ["contracts drift", process.execPath, ["scripts/gen-contracts.mjs", "--check"]],
    // Arimo font files (node_modules/@fontsource/arimo) vs. the generated cs-domain advance
    // tables (M2.4b): fails if the font package changed without regenerating them.
    [
      "font metrics drift",
      process.execPath,
      ["packages/renderer/scripts/gen-metrics.mjs", "--check"],
    ],
    ["typecheck (tsc -b)", npm, ["run", "--silent", "typecheck"]],
    ["lint (eslint)", npm, ["run", "--silent", "lint"]],
    ["format (prettier)", npm, ["run", "--silent", "format:check"]],
    ["test (vitest)", npm, ["run", "--silent", "test"]],
  );
}

const results = [];
for (const [name, cmd, cmdArgs] of steps) {
  console.log(`\n=== ${name}: ${cmd} ${cmdArgs.join(" ")}`);
  const started = performance.now();
  const r = spawnSync(cmd, cmdArgs, {
    cwd: root,
    stdio: "inherit",
    shell: isWindows && cmd === npm,
  });
  const seconds = ((performance.now() - started) / 1000).toFixed(1);
  const ok = r.status === 0 && !r.error;
  results.push({ name, ok, seconds });
  if (!ok) {
    if (r.error) console.error(r.error.message);
    break;
  }
}

console.log("\n=== summary");
for (const { name, ok, seconds } of results) {
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}  (${seconds} s)`);
}
const skipped = steps.length - results.length;
if (skipped > 0) console.log(`SKIP  ${skipped} step(s) after the failure`);
const allOk = results.length === steps.length && results.every((r) => r.ok);
console.log(allOk ? "CHECK PASSED" : "CHECK FAILED");
process.exit(allOk ? 0 : 1);
