#!/usr/bin/env node
// Generates the TypeScript contract types of @cs/contracts from the JSON Schemas that
// `cs-schema-export` writes from the Rust domain types (M1.3, ADR-0004: Rust is the source of
// truth).
//
// Usage: node scripts/gen-contracts.mjs [--check]
//   no flag  write packages/contracts/src/generated/*.ts
//   --check  write nothing; print missing/differing/extra files and exit 1 on drift
//
// Shared definitions: every schema file is self-contained (its own `$defs`), so BandId, Line,
// PdfView, ... appear in several files. All files are merged into ONE bundle schema (identical
// definitions are merged; a name with two different definitions is an error) and compiled in a
// single json-schema-to-typescript run, so every type is declared exactly once. The output is
// then split by declaration: each root record type goes to `<schema-name>.ts`, every other
// (shared) type to `shared.ts`; type-only imports between the modules are computed from the
// identifiers each declaration uses. `index.ts` re-exports all modules.

import { mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";

import { compile } from "json-schema-to-typescript";
import * as prettier from "prettier";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const schemaDir = join(root, "packages", "contracts", "schema");
const outDir = join(root, "packages", "contracts", "src", "generated");
const SCHEMA_SUFFIX = ".schema.json";
const SHARED_MODULE = "shared";
const BUNDLE_NAME = "ContractsBundle";

const args = process.argv.slice(2);
const unknown = args.filter((a) => a !== "--check");
if (unknown.length > 0) {
  console.error(`unknown argument(s): ${unknown.join(" ")}\nusage: gen-contracts.mjs [--check]`);
  process.exit(2);
}
const checkMode = args.includes("--check");

function fail(message) {
  console.error(`gen-contracts: ${message}`);
  process.exit(2);
}

/** A `oneOf` member that is only a string `enum`/`const` (plus description). */
function stringValues(schema) {
  const keys = Object.keys(schema).filter((k) => k !== "description");
  if (schema.type !== "string" || !keys.every((k) => ["type", "enum", "const"].includes(k))) {
    return null;
  }
  if (Array.isArray(schema.enum)) return schema.enum;
  if (typeof schema.const === "string") return [schema.const];
  return null;
}

/** Schema rewrites with the same meaning that give cleaner TypeScript:
 * - `{ $ref, ...siblings }` becomes `allOf: [{ $ref }, { ...siblings }]` (draft 2020-12
 *   semantics). schemars emits this shape for internally tagged newtype variants
 *   (`ElementKind::PdfView`); json-schema-to-typescript would drop the siblings (the tag).
 * - a `oneOf` of plain string enums/consts (schemars emits it when a unit variant has a doc
 *   comment, e.g. `AssetMime`) becomes one string `enum`. */
function normalize(schema) {
  if (Array.isArray(schema)) return schema.map(normalize);
  if (schema === null || typeof schema !== "object") return schema;
  const out = {};
  for (const [k, v] of Object.entries(schema)) out[k] = normalize(v);
  if (Array.isArray(out.oneOf)) {
    const parts = out.oneOf.map(stringValues);
    if (parts.every((p) => p !== null)) {
      const { oneOf: _oneOf, ...rest } = out;
      return { ...rest, type: "string", enum: parts.flat() };
    }
  }
  const siblings = Object.keys(out).filter((k) => k !== "$ref" && k !== "description");
  if ("$ref" in out && siblings.length > 0) {
    const rest = Object.fromEntries(siblings.map((k) => [k, out[k]]));
    const result = { allOf: [{ $ref: out.$ref }, rest] };
    if (out.description !== undefined) result.description = out.description;
    return result;
  }
  return out;
}

/** Reads all schema files and merges them into one bundle schema. */
function buildBundle() {
  let files;
  try {
    files = readdirSync(schemaDir)
      .filter((f) => f.endsWith(SCHEMA_SUFFIX))
      .sort();
  } catch (e) {
    fail(`cannot read ${schemaDir}: ${e.message}`);
  }
  if (files.length === 0) fail(`no *${SCHEMA_SUFFIX} files in ${schemaDir}`);

  const defs = new Map(); // name -> { schema, source }
  const roots = []; // { name, module }
  const add = (name, schema, source) => {
    const existing = defs.get(name);
    if (existing === undefined) {
      defs.set(name, { schema, source });
    } else if (!isDeepStrictEqual(existing.schema, schema)) {
      fail(`definition ${name} differs between ${existing.source} and ${source}`);
    }
  };
  for (const file of files) {
    const schema = JSON.parse(readFileSync(join(schemaDir, file), "utf8"));
    const name = schema.title;
    if (typeof name !== "string" || !/^[A-Z][A-Za-z0-9]*$/.test(name)) {
      fail(`${file}: missing or invalid title`);
    }
    const { $defs = {}, $id: _id, $schema: _dialect, ...rootSchema } = schema;
    for (const [defName, def] of Object.entries($defs)) {
      add(defName, { ...def, title: defName }, file);
    }
    add(name, rootSchema, file);
    roots.push({ name, module: file.slice(0, -SCHEMA_SUFFIX.length) });
  }
  if (defs.has(BUNDLE_NAME)) fail(`a type must not be called ${BUNDLE_NAME}`);

  const sortedDefs = Object.fromEntries(
    [...defs.keys()].sort().map((name) => [name, normalize(defs.get(name).schema)]),
  );
  const bundle = {
    title: BUNDLE_NAME,
    anyOf: roots.map((r) => ({ $ref: `#/$defs/${r.name}` })),
    $defs: sortedDefs,
  };
  return { bundle, roots };
}

/** Splits the compiled TypeScript into top-level declarations (JSDoc + `export ...`). */
function splitDeclarations(ts) {
  const decls = [];
  let current = null;
  for (const line of ts.split("\n")) {
    const startsDoc = line.startsWith("/**");
    const startsExport = line.startsWith("export ");
    if ((startsDoc || startsExport) && (current === null || current.hasExport)) {
      current = { lines: [], hasExport: false, name: null };
      decls.push(current);
    }
    if (current === null) {
      if (line.trim() !== "") fail(`unexpected text before the first declaration: ${line}`);
      continue;
    }
    if (startsExport) {
      const m = /^export (?:interface|type|enum|const enum) ([A-Za-z0-9_]+)/.exec(line);
      if (m === null) fail(`cannot parse declaration: ${line}`);
      current.hasExport = true;
      current.name = m[1];
    }
    current.lines.push(line);
  }
  for (const d of decls) {
    if (!d.hasExport) fail("dangling comment in generated code");
    d.text = d.lines.join("\n").trimEnd();
  }
  return decls;
}

/** Identifiers used in code (comments and string literals removed). */
function usedIdentifiers(text) {
  const code = text
    .replace(/\/\*[\s\S]*?\*\//g, " ")
    .replace(/\/\/[^\n]*/g, " ")
    .replace(/"(?:[^"\\]|\\.)*"/g, '""')
    .replace(/'(?:[^'\\]|\\.)*'/g, "''");
  return new Set(code.match(/\b[A-Za-z_][A-Za-z0-9_]*\b/g) ?? []);
}

const HEADER = (source) =>
  [
    "// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.",
    "// Do not edit: change the Rust types and run `npm run contracts:gen`.",
    `// Source: ${source}`,
    "",
  ].join("\n");

async function format(fileName, text) {
  const filepath = join(outDir, fileName);
  const config = (await prettier.resolveConfig(filepath)) ?? {};
  return prettier.format(text, { ...config, filepath });
}

/** Generates all output files in memory: Map<fileName, contents>. */
async function generate() {
  const { bundle, roots } = buildBundle();
  const ts = await compile(bundle, BUNDLE_NAME, {
    additionalProperties: false,
    bannerComment: "",
    declareExternallyReferenced: true,
    format: false,
    unknownAny: true,
    unreachableDefinitions: false,
    customName: (_schema, keyNameFromDefinition) => keyNameFromDefinition,
    cwd: schemaDir,
  });

  // Format once before splitting, so that only top-level declarations start in column 0.
  const formatted = await format("bundle.ts", ts);

  const moduleOf = new Map(roots.map((r) => [r.name, r.module]));
  const modules = new Map(); // module -> declarations
  for (const d of splitDeclarations(formatted)) {
    if (d.name === BUNDLE_NAME) continue;
    const module = moduleOf.get(d.name) ?? SHARED_MODULE;
    if (!modules.has(module)) modules.set(module, []);
    modules.get(module).push(d);
  }
  for (const r of roots) {
    if (!modules.has(r.module)) fail(`no declaration generated for ${r.name}`);
  }
  const declaredIn = new Map();
  for (const [module, decls] of modules) {
    for (const d of decls) {
      if (declaredIn.has(d.name)) fail(`type ${d.name} declared twice`);
      declaredIn.set(d.name, module);
    }
  }

  const files = new Map();
  const moduleNames = [...modules.keys()].sort();
  for (const module of moduleNames) {
    const decls = modules.get(module).sort((a, b) => (a.name < b.name ? -1 : 1));
    const imports = new Map(); // other module -> Set<name>
    for (const d of decls) {
      for (const id of usedIdentifiers(d.text)) {
        const from = declaredIn.get(id);
        if (from === undefined || from === module) continue;
        if (!imports.has(from)) imports.set(from, new Set());
        imports.get(from).add(id);
      }
    }
    const importLines = [...imports.keys()]
      .sort()
      .map(
        (from) =>
          `import type { ${[...imports.get(from)].sort().join(", ")} } from "./${from}.js";`,
      );
    const source =
      module === SHARED_MODULE
        ? "definitions shared by packages/contracts/schema/*.schema.json"
        : `packages/contracts/schema/${module}${SCHEMA_SUFFIX}`;
    const body = [HEADER(source), ...importLines, importLines.length > 0 ? "" : null]
      .filter((l) => l !== null)
      .join("\n");
    const text = `${body}\n${decls.map((d) => d.text).join("\n\n")}\n`;
    files.set(`${module}.ts`, await format(`${module}.ts`, text));
  }
  const index = [
    HEADER("all generated modules"),
    ...moduleNames.map((m) => `export type * from "./${m}.js";`),
    "",
  ].join("\n");
  files.set("index.ts", await format("index.ts", index));
  return files;
}

function existingFiles() {
  try {
    return readdirSync(outDir)
      .filter((f) => f.endsWith(".ts"))
      .sort();
  } catch (e) {
    if (e.code === "ENOENT") return [];
    throw e;
  }
}

function readOrNull(path) {
  try {
    return readFileSync(path, "utf8");
  } catch (e) {
    if (e.code === "ENOENT") return null;
    throw e;
  }
}

const files = await generate();

if (checkMode) {
  const drift = [];
  for (const [name, contents] of files) {
    const onDisk = readOrNull(join(outDir, name));
    if (onDisk === null) drift.push(`missing:  ${name}`);
    else if (onDisk !== contents) drift.push(`differs:  ${name}`);
  }
  for (const name of existingFiles()) {
    if (!files.has(name)) drift.push(`extra:    ${name}`);
  }
  if (drift.length > 0) {
    console.error(`contracts drift in ${outDir}:`);
    for (const d of drift) console.error(`  ${d}`);
    console.error("run `npm run contracts:gen` and commit the result");
    process.exit(1);
  }
  console.log(`generated contracts up to date in ${outDir}`);
} else {
  mkdirSync(outDir, { recursive: true });
  for (const [name, contents] of files) {
    const path = join(outDir, name);
    if (readOrNull(path) === contents) {
      console.log(`unchanged: ${name}`);
      continue;
    }
    // Temp file + rename: an interrupted run leaves the old or the new file, never half of one.
    const tmp = join(outDir, `.${name}.tmp`);
    writeFileSync(tmp, contents);
    renameSync(tmp, path);
    console.log(`written:   ${name}`);
  }
  for (const name of existingFiles()) {
    if (!files.has(name)) {
      rmSync(join(outDir, name));
      console.log(`removed:   ${name}`);
    }
  }
}
