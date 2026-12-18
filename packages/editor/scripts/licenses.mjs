// Licences of the runtime dependency tree of @cs/editor. Walks the installed package.json files
// (dependencies, optional and peer dependencies that are installed) starting at this package;
// `npm ls -w` crashes on this workspace (npm 11: "reading 'edgesOut'"). Fails (exit 1) unless
// every runtime package is MIT (rule for the editor: MIT only at runtime). Workspace packages
// (@cs/renderer, @cs/contracts) are not followed: their dependencies are covered by their own
// licence records (pdf.js Apache-2.0, Arimo OFL-1.1 in the renderer).
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { URL, fileURLToPath } from "node:url";
import console from "node:console";
import process from "node:process";

const pkgDir = fileURLToPath(new URL("..", import.meta.url));
const root = join(pkgDir, "..", "..");
const read = (dir) => JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));

/** Node resolution: nearest node_modules/<name> from `from` up to the repository root. */
function resolveDir(name, from) {
  for (let d = from; ; d = dirname(d)) {
    const c = join(d, "node_modules", name);
    if (existsSync(join(c, "package.json"))) return c;
    if (d === root || dirname(d) === d) return null;
  }
}

const seen = new Map();
function walk(dir) {
  const pj = read(dir);
  const deps = {
    ...pj.dependencies,
    ...pj.optionalDependencies,
    ...pj.peerDependencies,
  };
  for (const name of Object.keys(deps)) {
    if (name.startsWith("@cs/")) continue;
    const d = resolveDir(name, dir);
    if (!d || seen.has(d)) continue; // optional / peer dependency not installed
    const p = read(d);
    seen.set(d, { name, version: p.version, license: p.license ?? JSON.stringify(p.licenses) });
    walk(d);
  }
}
walk(pkgDir);
const rows = [...seen.values()].sort((a, b) => (a.name < b.name ? -1 : 1));
let bad = 0;
console.log("| package | version | licence |\n| --- | --- | --- |");
for (const p of rows) {
  console.log(`| ${p.name} | ${p.version} | ${p.license} |`);
  if (p.license !== "MIT") bad++;
}
console.log(`\n${String(rows.length)} runtime packages; not MIT: ${String(bad)}`);
process.exit(bad ? 1 : 0);
