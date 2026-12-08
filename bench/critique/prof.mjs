// node --cpu-prof prof.mjs <glueDir> <docsDir> <n> <scenario: steady|shifted|nomap|layout>
import fs from "node:fs";
import path from "node:path";
const [glueDir, docs, n, scenario] = process.argv.slice(2);
const glue = await import(path.resolve(glueDir, "critique_wasm.js"));
glue.initSync({
  module: fs.readFileSync(path.resolve(glueDir, "critique_wasm_bg.wasm")),
});
const text = fs.readFileSync(
  `${docs}/doc-${n}${scenario === "shifted" ? "-shifted" : ""}.md`,
  "utf8",
);
const map = scenario === "nomap"
  ? null
  : fs.readFileSync(`${docs}/map-${n}.json`, "utf8");
const t = performance.now();
for (
  let i = 0;
  i < (scenario === "layout" ? 20 : Number(process.env.LOOPS ?? 1));
  i++
) {
  if (scenario === "layout") glue.layout(text, true, false);
  else {glue.reviewItems(
      "doc.md",
      text,
      map,
      "payload",
      80,
      1767225600,
      undefined,
    );}
}
console.log(scenario, (performance.now() - t).toFixed(1), "ms");
