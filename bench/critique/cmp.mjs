// `reviewItems` (raw wasm glue) on edited variants of the bench documents,
// each with the map of the unedited document: times one glue build, or two
// and checks they return the same JSON.
// Usage: node cmp.mjs <glueDir> [<otherGlueDir>] -- <docsDir> <sizes...>
//   env ONLY=steady,shift1,...  variants to run; DIFF_DIR=dir  write both
//   outputs of a variant that differs there.
import fs from "node:fs";
import path from "node:path";

async function load(dir) {
  const glue = await import(path.resolve(dir, "critique_wasm.js") + "?" + dir);
  glue.initSync({
    module: fs.readFileSync(path.resolve(dir, "critique_wasm_bg.wasm")),
  });
  return glue;
}

const args = process.argv.slice(2);
const sep = args.indexOf("--");
const glues = await Promise.all(args.slice(0, sep).map(load));
const [docs, ...sizes] = args.slice(sep + 1);
const only = process.env.ONLY?.split(",");
const NOW = 1767225600;
let differing = 0;

for (const n of sizes.map(Number)) {
  const text = fs.readFileSync(`${docs}/doc-${n}.md`, "utf8");
  const map = fs.readFileSync(`${docs}/map-${n}.json`, "utf8");
  const half = `## Section ${Math.floor(n / 20) * 10}\n`;
  const variants = {
    steady: text,
    // One line at the top: no item lands on lines an entry stores.
    shift1: "Inserted line.\n" + text,
    // Two lines: most items land on the lines stored for the next one.
    shift2: text.replace(
      "Intro paragraph.\n\n",
      "Intro paragraph.\n\nInserted paragraph.\n\n",
    ),
    mid: text.replace(half, "Inserted line.\n" + half),
    edited: text.replace(
      "answer 0, with more words",
      "answer 0, with more wordz",
    ),
    moved: text.replace(
      /(Paragraph 2 [^\n]*\n\n)([\s\S]*)(## Section 10\n)/,
      "$2$1$3",
    ),
  };
  for (const [name, variant] of Object.entries(variants)) {
    if (only && !only.includes(name)) continue;
    const outputs = glues.map((glue) => {
      const start = performance.now();
      const out = glue.reviewItems(
        "doc.md",
        variant,
        map,
        "payload",
        80,
        NOW,
        undefined,
      );
      return [performance.now() - start, out];
    });
    let line = `${n} ${name}: ` +
      outputs.map(([ms]) => `${ms.toFixed(1)} ms`).join(" vs ");
    if (outputs.length === 2 && outputs[0][1] !== outputs[1][1]) {
      differing++;
      const [a, b] = outputs.map(([, out]) => JSON.parse(out));
      const ids = (o) => o.items.map((item) => item.id);
      const changed = ids(a).filter((id, i) => id !== ids(b)[i]).length;
      line += `, DIFF (ids differ: ${changed}/${a.items.length})`;
      if (process.env.DIFF_DIR) {
        for (const [tag, o] of [["a", a], ["b", b]]) {
          fs.writeFileSync(
            path.join(process.env.DIFF_DIR, `${n}-${name}-${tag}.json`),
            JSON.stringify(o, null, 1),
          );
        }
      }
    } else if (outputs.length === 2) line += ", same";
    console.log(line);
  }
}
process.exit(differing ? 1 : 0);
