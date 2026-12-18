// Bundle size of @cs/editor (not a gate): production library build of src/index.ts with React,
// React DOM and @cs/renderer external (every app has them already), minified, gzip level 9.
// Output: dist/size-check/ (git-ignored).
import { readFileSync, readdirSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { URL, fileURLToPath } from "node:url";
import console from "node:console";
import { build } from "vite";

const here = (p) => fileURLToPath(new URL(p, import.meta.url));
const outDir = here("../dist/size-check");
const modules = {};
await build({
  plugins: [
    {
      // Pre-minification length per module, for the per-package breakdown below.
      name: "module-sizes",
      generateBundle(_o, bundle) {
        for (const c of Object.values(bundle))
          if (c.type === "chunk")
            for (const [id, m] of Object.entries(c.modules))
              modules[id] = (modules[id] ?? 0) + m.renderedLength;
      },
    },
  ],
  logLevel: "warn",
  configFile: false,
  build: {
    outDir,
    emptyOutDir: true,
    minify: true,
    lib: { entry: here("../src/index.ts"), formats: ["es"], fileName: "editor" },
    rolldownOptions: {
      external: (id) =>
        /^(react|react-dom|react\/jsx-runtime|scheduler|@cs\/renderer|@cs\/contracts)(\/|$)/.test(
          id,
        ),
    },
  },
});
console.log("| file | raw KB | gzip KB |\n| --- | ---: | ---: |");
for (const f of readdirSync(outDir).filter((n) => n.endsWith(".js"))) {
  const b = readFileSync(`${outDir}/${f}`);
  const kb = (n) => (n / 1024).toFixed(1);
  console.log(`| ${f} | ${kb(b.length)} | ${kb(gzipSync(b, { level: 9 }).length)} |`);
}

const per = {};
let total = 0;
for (const [id, len] of Object.entries(modules)) {
  const m = /node_modules\/((?:@[^/]+\/)?[^/]+)/.exec(id.split("\\").join("/"));
  const k = m ? m[1] : "@cs/editor (own code)";
  per[k] = (per[k] ?? 0) + len;
  total += len;
}
console.log("\n| package | share of pre-minification size |\n| --- | ---: |");
for (const [k, v] of Object.entries(per).sort((a, b) => b[1] - a[1]))
  console.log(`| ${k} | ${((100 * v) / total).toFixed(1)} % |`);
