// Node bench: raw wasm calls (glue dir) and the TS wrapper (bundle, zod).
// Usage: node bench.mjs <glueDir> <bundle out/extension.js> <docsDir> [sizes...]
//   env ONLY=layout|items to restrict, REPS=n
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { createRequire } from "node:module";

const [glueDir, bundle, docsDir, ...sizeArgs] = process.argv.slice(2);
const sizes = sizeArgs.length ? sizeArgs.map(Number) : [50, 500, 2000];
const only = process.env.ONLY;
const require = createRequire(import.meta.url);

const glue = await import(path.resolve(glueDir, "critique_wasm.js"));
glue.initSync({
  module: fs.readFileSync(path.resolve(glueDir, "critique_wasm_bg.wasm")),
});

function loadWrapper() {
  const source = fs.readFileSync(bundle, "utf8");
  const module = { exports: {} };
  vm.runInNewContext(source, {
    require(name) {
      return name === "vscode" ? {} : require(name);
    },
    module,
    exports: module.exports,
    TextDecoder,
    TextEncoder,
    crypto,
    process,
    Buffer,
  });
  return module.exports.__test;
}
const testExports = loadWrapper();
const critique = testExports.critique;
const oldScan = testExports.collectConversations;

function best(reps, f) {
  let min = Infinity;
  let out;
  for (let i = 0; i < reps; i++) {
    const t = performance.now();
    out = f();
    min = Math.min(min, performance.now() - t);
  }
  return [min, out];
}
const f = (x) => x.toFixed(2);
const NOW = 1767225600;
const S = { source: "payload", width: 80 };

console.log(
  "n\told_ts_scan\tconv_wasm\tconv_parse\tconv_wrapper\tconv_kB\tlayout_both_wrapper\titems_nomap_wasm\titems_map_wasm\titems_map_wrapper\titems_shifted_wasm\titems_kB",
);
for (const n of sizes) {
  const text = fs.readFileSync(path.join(docsDir, `doc-${n}.md`), "utf8");
  const shifted = fs.readFileSync(
    path.join(docsDir, `doc-${n}-shifted.md`),
    "utf8",
  );
  const map = fs.readFileSync(path.join(docsDir, `map-${n}.json`), "utf8");
  const reps = Number(process.env.REPS ?? (n >= 2000 ? 3 : 10));
  const row = [n];
  if (only !== "items") {
    const [old] = best(reps, () => oldScan(text));
    const [lw, json] = best(reps, () => glue.layout(text, true, false));
    const [lp] = best(reps, () => JSON.parse(json));
    const [lt] = best(
      reps,
      () => critique.layout(text, { annotations: false }),
    );
    const [lb] = best(reps, () => critique.layout(text));
    row.push(
      f(old),
      f(lw),
      f(lp),
      f(lt),
      (json.length / 1024).toFixed(0),
      f(lb),
    );
  } else row.push("-", "-", "-", "-", "-", "-");
  if (only !== "layout") {
    const ireps = Math.max(1, Math.min(reps, 3));
    const skipNomap = process.env.NOMAP === "0";
    const [inw] = skipNomap
      ? [NaN]
      : best(1, () =>
        glue.reviewItems("doc.md", text, null, "payload", 80, NOW, undefined));
    const [imw, json] = best(
      ireps,
      () =>
        glue.reviewItems("doc.md", text, map, "payload", 80, NOW, undefined),
    );
    const [imt] = best(
      ireps,
      () => critique.reviewItems("doc.md", text, map, S, { now: NOW }),
    );
    const [isw] = process.env.SHIFT === "0"
      ? [NaN]
      : best(1, () =>
        glue.reviewItems(
          "doc.md",
          shifted,
          map,
          "payload",
          80,
          NOW,
          undefined,
        ));
    row.push(f(inw), f(imw), f(imt), f(isw), (json.length / 1024).toFixed(0));
  }
  console.log(row.join("\t"));
}
