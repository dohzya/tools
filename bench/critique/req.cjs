// Wrapper timings: loads the extension bundle with plain require, as the
// extension host does (vscode stubbed). Usage: node req.cjs <out/extension.js>
// <docs/doc-N.md>; env ITEMS=0 skips reviewItems, EDITED=1 adds the in-place
// edit scenario, IREPS=n repetitions.
const Module = require("node:module");
const fs = require("node:fs");
const orig = Module._load;
Module._load = function (req, ...rest) {
  return req === "vscode" ? {} : orig.call(this, req, ...rest);
};
const [bundle, doc] = process.argv.slice(2);
const t = require(bundle).__test;
const text = fs.readFileSync(doc, "utf8");
function best(reps, f) {
  let m = Infinity;
  for (let i = 0; i < reps; i++) {
    const s = performance.now();
    f();
    m = Math.min(m, performance.now() - s);
  }
  return m.toFixed(2);
}
// Builds before plan step 8 only.
if (t.collectConversations) {
  console.log(
    "old TS collectConversations",
    best(20, () => t.collectConversations(text)),
  );
}
console.log(
  "wrapper layout(conversations)",
  best(20, () => t.critique.layout(text, { annotations: false })),
);
console.log("wrapper layout(both)", best(20, () => t.critique.layout(text)));
// What a keystroke costs: the decoration ranges of the active editor, and
// the diagnostics of the document (builds without them print nothing).
console.log(
  "getConversationDecorations",
  best(20, () => t.getConversationDecorations(text)),
);
for (const name of ["decorations", "diagnostics"]) {
  if (t.critique[name]) {
    console.log(`wrapper ${name}`, best(20, () => t.critique[name](text)));
  }
}
// An edit request (on command, not per keystroke): resolve an item in the
// middle of the document; the core scans the whole text for it.
if (t.critique.editText) {
  const at = text.indexOf("{", Math.floor(text.length / 2)) + 1;
  console.log(
    "wrapper editText(resolve)",
    best(
      20,
      () =>
        t.critique.editText(text, { op: "resolve", at, resolution: "apply" }),
    ),
  );
}
const mapFile = doc.replace(/doc-(\d+)\.md$/, "map-$1.json");
if (fs.existsSync(mapFile) && process.env.ITEMS !== "0") {
  const map = fs.readFileSync(mapFile, "utf8");
  const reps = Number(process.env.IREPS ?? 3);
  console.log(
    "wrapper reviewItems(map)",
    best(reps, () =>
      t.critique.reviewItems("doc.md", text, map, {
        source: "payload",
        width: 80,
      }, { now: 1767225600 })),
  );
}
if (fs.existsSync(mapFile) && process.env.EDITED === "1") {
  // One item edited on its lines: the first refresh after the edit, then the
  // same text refreshed with the map that refresh returned (the panel
  // writes it back).
  const map = fs.readFileSync(mapFile, "utf8");
  const edited = text.replace(
    "answer 0, with more words",
    "answer 0, with more wordz",
  );
  const call = (m) =>
    t.critique.reviewItems("doc.md", edited, m, {
      source: "payload",
      width: 80,
    }, { now: 1767225600 });
  const start = performance.now();
  const first = call(map);
  console.log(
    "wrapper reviewItems(map, one item edited in place), first refresh",
    (performance.now() - start).toFixed(2),
  );
  const next = first.map ?? map;
  console.log(
    "wrapper reviewItems(same text, map returned by the first refresh)",
    best(3, () => call(next)),
  );
}
