#!/usr/bin/env node
// Generates THIRD-PARTY-NOTICES.md: licence notices for everything that ends up in the Windows
// desktop app (Rust normal-dependency closure of cs-desktop + npm production dependencies of
// @cs/management-desktop). `--check` exits 1 if the committed file is stale.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const outFile = join(root, "THIRD-PARTY-NOTICES.md");
const check = process.argv.includes("--check");
const TARGET = "x86_64-pc-windows-msvc";
// Build-time crates whose code is compiled into the binary (vendored C libraries).
const BUNDLED_BUILD_DEPS = new Set(["openssl-src"]);
const LICENCE_FILE = /^(licen[cs]e|copying|notice|unlicense)([-_. ].*)?$/i;
const missing = [];

const norm = (t) => t.replace(/\r\n?/g, "\n").replace(/\s+$/, "") + "\n";
const readLicences = (dir) => {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .filter((e) => e.isFile() && LICENCE_FILE.test(e.name))
    .map((e) => e.name)
    .sort()
    .map((name) => ({ name, text: norm(readFileSync(join(dir, name), "utf8")) }));
};

// ---- Rust
const meta = spawnSync(
  "cargo",
  ["metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET],
  { cwd: root, encoding: "utf8", maxBuffer: 512 * 1024 * 1024 },
);
if (meta.status !== 0) {
  console.error(meta.stderr);
  process.exit(2);
}
const md = JSON.parse(meta.stdout);
const pkgs = new Map(md.packages.map((p) => [p.id, p]));
const nodes = new Map(md.resolve.nodes.map((n) => [n.id, n]));
const start = md.packages.find((p) => p.name === "cs-desktop").id;
const seen = new Set([start]);
const stack = [start];
while (stack.length) {
  const node = nodes.get(stack.pop());
  for (const d of node.deps) {
    const name = pkgs.get(d.pkg).name;
    const ok = d.dep_kinds.some(
      (k) => k.kind === null || (k.kind === "build" && BUNDLED_BUILD_DEPS.has(name)),
    );
    if (ok && !seen.has(d.pkg)) {
      seen.add(d.pkg);
      stack.push(d.pkg);
    }
  }
}
const entries = [];
for (const id of seen) {
  const p = pkgs.get(id);
  if (p.source === null) continue; // workspace crate
  const dir = dirname(p.manifest_path);
  let files = readLicences(dir);
  const extra = [];
  if (p.name === "libgit2-sys") {
    extra.push(
      "Bundles libgit2 (GPL-2.0 with linking exception). Source: https://github.com/libgit2/libgit2 (v1.9.x).",
    );
    files = files.concat(
      readLicences(join(dir, "libgit2")).map((f) => ({ ...f, name: "libgit2/" + f.name })),
    );
  }
  if (p.name === "openssl-src")
    extra.push("Bundles OpenSSL (Apache-2.0). Source: https://github.com/openssl/openssl");
  if (p.name === "libsqlite3-sys")
    extra.push(
      "Bundles SQLite, which is in the public domain: https://www.sqlite.org/copyright.html",
    );
  if (p.name.startsWith("aws-lc"))
    extra.push(
      "Bundles AWS-LC (Apache-2.0 / ISC / OpenSSL / BSD-3-Clause): https://github.com/aws/aws-lc",
    );
  if (!files.length && !extra.length) missing.push(`rust: ${p.name} ${p.version}`);
  entries.push({
    kind: "Rust",
    name: p.name,
    version: p.version,
    licence: p.license ?? p.license_file ?? "unknown",
    repo: p.repository ?? "",
    files,
    extra,
  });
}

// ---- npm
const readJson = (f) => JSON.parse(readFileSync(f, "utf8"));
const resolvePkg = (name, from) => {
  for (let d = from; ; d = dirname(d)) {
    const c = join(d, "node_modules", name);
    if (existsSync(join(c, "package.json"))) return realpathSync(c);
    if (dirname(d) === d) return null;
  }
};
const npmSeen = new Map();
const walk = (dir) => {
  for (const dep of Object.keys(readJson(join(dir, "package.json")).dependencies ?? {})) {
    const pd = resolvePkg(dep, dir);
    if (!pd) {
      missing.push(`npm: ${dep} (not installed)`);
      continue;
    }
    if (npmSeen.has(pd)) continue;
    npmSeen.set(pd, true);
    walk(pd);
    if (dep.startsWith("@cs/")) continue; // workspace packages, our own
    const j = readJson(join(pd, "package.json"));
    const files = readLicences(pd);
    if (!files.length) missing.push(`npm: ${j.name} ${j.version}`);
    const repo = typeof j.repository === "string" ? j.repository : (j.repository?.url ?? "");
    const lic = typeof j.license === "string" ? j.license : (j.license?.type ?? "unknown");
    entries.push({
      kind: "npm",
      name: j.name,
      version: j.version,
      licence: lic,
      repo,
      files,
      extra: [],
    });
  }
};
walk(join(root, "apps/management-desktop"));

// ---- output
entries.sort(
  (a, b) =>
    a.kind.localeCompare(b.kind) ||
    a.name.localeCompare(b.name) ||
    a.version.localeCompare(b.version),
);
const groups = new Map();
for (const e of entries) {
  for (const f of e.files) {
    const h = createHash("sha256").update(f.text).digest("hex");
    if (!groups.has(h)) groups.set(h, { text: f.text, users: [] });
    groups.get(h).users.push(`${e.name} ${e.version}`);
  }
}
const sorted = [...groups.values()].sort((a, b) => a.users[0].localeCompare(b.users[0]));
let out = `# Third-party notices

Centerstage includes the following third-party software. Each component is distributed under
its own licence; the licence texts are reproduced below. Centerstage itself is licensed under
the MIT licence (see LICENSE).

This file is generated by \`scripts/gen-third-party-notices.mjs\`. Do not edit it by hand.

## Summary

| Type | Name | Version | Licence |
| --- | --- | --- | --- |
`;
for (const e of entries)
  out += `| ${e.kind} | ${e.name} | ${e.version} | ${String(e.licence).replace(/\|/g, "/")} |\n`;
const notes = entries.filter((e) => e.extra.length);
if (notes.length) {
  out += "\n## Bundled native libraries\n\n";
  for (const e of notes) for (const x of e.extra) out += `- ${e.name}: ${x}\n`;
}
out += "\n## Licence texts\n";
sorted.forEach((g, i) => {
  out += `\n### Text ${i + 1}\n\nApplies to: ${g.users.join(", ")}\n\n\`\`\`text\n${g.text}\`\`\`\n`;
});

if (check) {
  const cur = existsSync(outFile) ? readFileSync(outFile, "utf8").replace(/\r\n/g, "\n") : "";
  if (cur !== out) {
    console.error(
      "THIRD-PARTY-NOTICES.md is stale: run `node scripts/gen-third-party-notices.mjs`",
    );
    process.exit(1);
  }
  console.log("THIRD-PARTY-NOTICES.md is up to date");
} else {
  writeFileSync(outFile, out);
  console.log(
    `wrote ${outFile}: ${entries.length} components, ${sorted.length} distinct texts, ${(out.length / 1024).toFixed(0)} KiB`,
  );
}
if (missing.length) console.log("No licence file found for:\n  " + missing.join("\n  "));
