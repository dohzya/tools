#!/usr/bin/env node
// Compares what the extension gets from critique-wasm (the bundled
// out/extension.js) with what the `critique` CLI prints, over a corpus of
// Markdown files: review items (ids, short ids, kind, state, lines,
// messages), the reference map, references (targets, their resolved file and
// excerpt, also from a Git subfolder, and limited snapshots), timestamp
// conversion, and the
// layout (items and conversations: kind, state, lines), the decorations
// (the layout regrouped), the diagnostics (`check --json`) and the edits:
// `editText` resolve and reply against `critique review` driven on stdin,
// and stamp against `critique timestamp`.
//
// Usage: node test/cli-parity.js [file-or-dir...]
//   CRITIQUE_BIN  critique binary (default: <repo>/target/debug/critique)
// Without arguments the corpus is every Markdown file of the black-box
// fixtures, docs, plugins and packages/tools, plus the top-level ones and
// the inline SAMPLES.
//
// Each file is copied alone as doc.md into a fresh dir with its own state
// dir, so both sides hash the same path and shorten ids over the same set.
// Not compared: the item summary (the panel renders payload/display text cut
// to a width, the CLI prints the raw block as context) and rawHash (not
// exposed to the extension). UTF-16 ranges are checked against the CLI lines.
//
// Not a node:test file on purpose (npm test must not need the CLI).

const childProcess = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const vm = require("node:vm");

const ROOT = path.resolve(__dirname, "..", "..", "..", "..");
const BIN = process.env.CRITIQUE_BIN ??
  path.join(ROOT, "target", "debug", "critique");
// Guards against a vacuous pass (empty corpus, everything skipped).
const MIN_FILES = 250;
const MIN_ITEMS = 150;
const MIN_CONVERSATIONS = 80;
// Every code `critique check` reports (ref-statement ones included) must be
// compared at least once: the samples and fixtures cover all 10
// (no `glued-marker` since a marker glued to the opener is one, 2026-12-15).
const MIN_DIAGNOSTIC_CODES = 10;
// CLI `review` runs compared with `editText` (apply and cancel per item).
const MIN_EDITS = 150;
// Items whose messages or metadata `editText` stamp and the CLI both stamp.
const MIN_STAMPS = 100;
// CLI `review` replies compared with `editText` (per conversation and body).
const MIN_REPLIES = 150;
// A plain reply, and one holding what the core escapes in a body.
const REPLY_BODIES = ["Thanks", "x --> y ??} z C:\\"];
// CLI `review` ok toggles compared with `editText` (per conversation, twice).
const MIN_OKS = 150;
// CLI `review` deletions compared with `editText` (per conversation).
const MIN_DELETES = 100;
// Ref targets resolved from the Git fixture (see compareRefResolution).
const MIN_RESOLVED = 40;

// The repo's Markdown has almost no CR-only, CRLF or astral text around
// items: the cases where the wasm facade converts offsets and lines.
const SAMPLES = [
  [
    "cr-only",
    "# CR\r\rA {?? @me cr ??}\r\r<!--\r@agent q\r@me%1VB66I0Y ok\r-->\r",
  ],
  [
    "crlf",
    "# CRLF\r\n\r\n<!--\r\n@agent%갚뚭씀갼 q\r\n@me a\r\n-->\r\nx {++%2026-01-01T01:00:00+01:00|y++}\r\n",
  ],
  [
    "replies",
    "- a\n  <!--\n  @agent q\n-->\n\n- b\n  <!--\n  see @agent q\n  -->\n\n<!--\n@agent q -->\n\n<!-- @agent q\n@me a -->\n\n<!--\n@agent C:\\ -->\n\n<!-- @agent q @me-->\n\n<!-- @agent a \\\n  b -->\n",
  ],
  [
    "oks",
    "{?? @agent q @  ??}\n\n<!--\n@agent q\n@me\n-->\n\n<!-- @agent q @me-->\n\n- a\n  <!--\n  @agent q\n  @me%1VB66I0Y ok\n-->\n\n<!--\n@agent q\n@me ok -->\n\n{?? @agent q @ ok??}\n",
  ],
  [
    "astral",
    "😀 {>> é 😀 <<} 𝄞 {~~a~>b~~}\n\n{?? @me%1VB66I0Y 🙂 ??} <!-- ref%1VB66I0Y: a.md:1 -->\n",
  ],
  ["duplicates", "{>> a <<} {>> a <<}\n\n{>> a <<}\n"],
  // One per diagnostic code, around astral text and each line ending.
  [
    "diagnostics-crlf",
    "😀 x -->\r\n<!-- @agent é -->\r\n{?? <!-- 🙂 ??}\r\n<!-- @me: hi\r\n@%1VB66I0Y q\r\n@me%2026-02-30T00:00:00Z a\r\n@agent%1VB66I0Yx b\r\n-->\r\n<!-- ref: a.md:x -->\r\n<!--@me glued -->\r\n<!--@me: glued -->\r\n```\rcode\r",
  ],
  ["diagnostics-cr", "𝄞 {++ x\r\r<!-- @agent é 😀 ??}\r"],
  ["nested", "<!--\n@agent see {>> inner <<}\n@me\n-->\n{== hl ==}{>> c <<}\n"],
  // Resolution: escaped payloads (kept as written), adjacent items, code,
  // astral text and CRLF around the edits.
  [
    "edits",
    "a {++x --\\> ++\\} y++}{>>c<<} b\r\n{--%1VB66I0Y|é😀--}{~~a~>𝄞~~}\r\n`{++code++}` {==%2026-01-01T00:00:00Z|h==}\r\n",
  ],
  // Stamping: blanks and continuations after a marker, bare `@`, text before
  // the first message, every annotation kind, an escaped `%ts|`.
  [
    "stamps",
    "😀 <!-- see @agent\tq 🙂 @ x \\\n  @me\\\n a -->\r\n{??\r\n  @\r\n@me%1VB66I0Y b\r\n??}{++é++}{--b--}\r\n{==\\%1VB66I0Y|c==}{>>d<<}{~~e~>f~~} {?? g ??}\r\n",
  ],
  [
    "refs",
    "<!--\n  ref%갚뚭씀갼:\n  a.md:2;\n  b.md\n-->\n{>> see <!-- ref%1VB66I0Y: a.md:1 --> <<}\n",
  ],
];

function loadCritique() {
  const source = fs.readFileSync(
    path.join(__dirname, "..", "out", "extension.js"),
    "utf8",
  );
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
  return module.exports.__test.critique;
}

function markdownFiles(entry) {
  const stat = fs.statSync(entry);
  if (stat.isFile()) return entry.endsWith(".md") ? [entry] : [];
  return fs.readdirSync(entry).sort()
    .filter((name) => name !== "node_modules")
    .flatMap((name) => markdownFiles(path.join(entry, name)));
}

function run(cwd, args, input, ceiling = path.dirname(cwd)) {
  const result = childProcess.spawnSync(BIN, args, {
    cwd,
    input,
    encoding: "utf8",
    env: {
      ...process.env,
      // The CLI's own identity, not the black box's dz-review compat mode.
      CRITIQUE_COMPAT_DZ_REVIEW: "",
      CRITIQUE_STATE_DIR: "",
      CRITIQUE_IGNORE_FILE: "",
      GIT_CEILING_DIRECTORIES: ceiling,
      TZ: "UTC",
      NO_COLOR: "1",
      CRITIQUE_NOW: String(NOW),
    },
  });
  if (result.error) throw result.error;
  return result;
}

// Same clock on both sides: the reference maps carry entry dates.
const NOW = 1767225600;

const NO_ITEMS = "No review annotations found.\n";

function cliItems(cwd, file, stateDir) {
  const args = ["list", file, "--state-dir", stateDir];
  const json = run(cwd, [...args, "--json"]);
  if (json.status !== 0) {
    return { error: `list --json exited ${json.status}: ${json.stderr}` };
  }
  const items = json.stdout === NO_ITEMS ? [] : JSON.parse(json.stdout).items;
  const text = run(cwd, [...args, "--no-pager"]);
  // Item headers: `1/2 handled conversation 3l8ict doc.md:3-3`.
  const shortIds = [
    ...text.stdout.matchAll(/^\d+\/\d+ .* (\S+) doc\.md:\d+-\d+$/gm),
  ].map((m) => m[1]);
  const mapFile = path.join(stateDir, "reference-map.json");
  const map = fs.existsSync(mapFile)
    ? JSON.parse(fs.readFileSync(mapFile, "utf8"))
    : null;
  return { items, shortIds, map };
}

function message(m) {
  return m && { author: m.author, body: m.body, timestamp: m.timestamp };
}

// Instant of the metadata timestamp of an annotation, as the CLI context
// shows it (`{++%ts|...`); conversations carry theirs in messages.
const CONTEXT_TS = /^\{(?:\+\+|--|==|>>|~~)%([^|\s]+)\|/;

function instant(critique, value) {
  const t = value === undefined ? undefined : critique.parseTimestamp(value);
  return t && t.unixSeconds;
}

function compareItems(report, rel, text, wasm, cli, critique) {
  const pick = (i) => ({
    id: i.id,
    kind: i.kind,
    state: i.state,
    lineStart: i.lineStart,
    lineEnd: i.lineEnd,
  });
  same(report, rel, "items", cli.items.map(pick), wasm.items.map(pick));
  same(
    report,
    rel,
    "short ids",
    cli.shortIds,
    wasm.items.map((i) => i.shortId),
  );
  same(
    report,
    rel,
    "messages",
    cli.items.map((i) => [message(i.firstMessage), message(i.lastMessage)]),
    wasm.items.map((i) =>
      i.messages
        ? [message(i.messages[0]), message(i.messages.at(-1))]
        : [undefined, undefined]
    ),
  );
  same(
    report,
    rel,
    "timestamps",
    cli.items.map((i) =>
      i.kind === "conversation"
        ? undefined
        : instant(critique, CONTEXT_TS.exec(i.context ?? "")?.[1])
    ),
    wasm.items.map((i) =>
      i.kind === "conversation" ? undefined : instant(critique, i.timestamp)
    ),
  );
  // The UTF-16 range must cover the lines the CLI reports (the CLI JSON has
  // no offsets: this is line-granular).
  const lineOf = (offset) => text.slice(0, offset).split(/\r\n|\r|\n/).length;
  same(
    report,
    rel,
    "ranges",
    cli.items.map((i) => [i.lineStart, i.lineEnd]),
    wasm.items.map((
      i,
    ) => [lineOf(i.start), lineOf(Math.max(i.start, i.end - 1))]),
  );
  same(
    report,
    rel,
    "reference map",
    cli.map,
    wasm.map === null ? null : JSON.parse(wasm.map),
  );
}

// The layout feeds decorations and navigation: it must list the items and
// conversations of `list`, on the same lines.
function compareLayout(report, rel, text, items, cli, critique) {
  const { conversations, annotations } = critique.layout(text);
  const lines = (i) => [i.lineStart, i.lineEnd];
  same(
    report,
    rel,
    "layout annotations",
    cli.items.map((i) => [i.kind, ...lines(i)]),
    annotations.map((a) => [a.kind, ...lines(a)]),
  );
  same(
    report,
    rel,
    "layout conversations",
    cli.items.filter((i) => i.kind === "conversation").map((i) => [
      i.state,
      ...lines(i),
    ]),
    conversations.map((c) => [c.state, ...lines(c)]),
  );
  // Message lines against the UTF-16 offsets of the markers.
  const lineOf = (offset) => text.slice(0, offset).split(/\r\n|\r|\n/).length;
  same(
    report,
    rel,
    "layout message lines",
    conversations.flatMap((c) =>
      c.messages.map((m) => lineOf(m.spans.marker.start))
    ),
    conversations.flatMap((c) => c.messages.map((m) => m.line)),
  );
  report.conversations += conversations.length;
  compareDecorations(
    report,
    rel,
    critique.decorations(text),
    conversations,
    items,
  );
}

// The flat decorations call is the layout's conversations regrouped, plus
// the metadata timestamps of the annotations (`items`, compared with the
// CLI's): same ranges, nothing scanned differently.
function compareDecorations(
  report,
  rel,
  decorations,
  conversations,
  items,
) {
  const expected = {
    open: [],
    wip: [],
    handled: [],
    resolved: [],
    delimiters: [],
    agent: [],
    me: [],
    quick: [],
    stamps: [],
    oks: [],
    starts: [],
  };
  const roles = { "@agent": "agent", "@me": "me", "@": "quick" };
  const pair = (s) => [s.start, s.end];
  for (const c of conversations) {
    if (c.content.start < c.content.end) {
      expected[c.state].push(...pair(c.content));
    }
    expected.delimiters.push(...pair(c.open), ...pair(c.close));
    expected.starts.push(c.start);
    for (const { author, spans } of c.messages) {
      expected[roles[author]].push(...pair(spans.role));
      if (spans.stamp) expected.stamps.push(...pair(spans.stamp));
      if (spans.ok) expected.oks.push(...pair(spans.ok));
    }
  }
  const stamps = [];
  for (let i = 0; i < expected.stamps.length; i += 2) {
    stamps.push(expected.stamps.slice(i, i + 2));
  }
  for (const { kind, start, timestamp } of items) {
    // `{++%ts|`: the `%` follows the 3 units of the opener.
    if (kind !== "conversation" && timestamp !== undefined) {
      stamps.push([start + 3, start + 4 + timestamp.length]);
    }
  }
  expected.stamps = stamps.sort((a, b) => a[0] - b[0]).flat();
  same(report, rel, "decorations", expected, decorations);
}

function compareRefs(report, rel, cwd, file, text, critique) {
  const out = run(cwd, ["ref", "list", file, "--json", "--no-pager"]);
  if (out.status !== 0) {
    report.divergences.push(`${rel}: ref list exited ${out.status}`);
    return;
  }
  const cli = JSON.parse(out.stdout).refs.map((r) => ({
    raw: r.target.raw,
    path: r.target.path,
    lineRange: r.target.lineRange,
  }));
  const wasm = critique.referenceTargets(text).map((t) => ({
    raw: text.slice(t.start, t.end),
    path: t.path,
    lineRange: t.lineRange &&
      { end: t.lineRange.end, start: t.lineRange.start },
  }));
  same(report, rel, "references", cli, wasm);
  report.refs += wasm.length;
}

// The Git root the extension passes (`git rev-parse` from the workspace),
// under the same ceiling as the CLI run.
function gitRoot(cwd, ceiling) {
  const result = childProcess.spawnSync(
    "git",
    ["rev-parse", "--show-toplevel"],
    {
      cwd,
      encoding: "utf8",
      env: { ...process.env, GIT_CEILING_DIRECTORIES: ceiling },
    },
  );
  const root = result.status === 0 ? result.stdout.trim() : "";
  return root.length > 0 ? root : undefined;
}

// `<doc>` in `sub/` of a tree whose targets differ by folder (a bare path
// must find the root's x.md in Git and sub/x.md outside), with CRLF,
// lone-CR and missing targets and ranges past the end.
const REF_TREE = {
  "x.md": Array.from({ length: 14 }, (_, i) => `root ${i + 1}`).join("\n") +
    "\n",
  "sub/x.md": "sub 1\nsub 2\nsub 3\n",
  "sub/crlf.md": "a\r\nb\r\nc\r\n",
  "sub/cr.md": "a\rb\rc\n",
  "sub/doc.md": [
    "<!-- ref: x.md:1-12; ./x.md:2; ../x.md:3-4; sub/../x.md:1 -->",
    "<!-- ref: ./crlf.md:1-3; ./cr.md:1-2; crlf.md:2; x.md:13-40 -->",
    "<!-- ref: missing.md:1; C:/x.md:1; ./doc.md:1; !rvw_x -->",
    "<!-- ref: <ABS>/x.md:2-3; ../sub/./cr.md:2 -->",
    "",
  ].join("\n"),
};

// `ref list` and `ref snapshots` against the wasm resolution and excerpts,
// in a Git repo (run from the root and from sub/) and outside Git.
function compareRefResolution(report, tmp, critique) {
  for (const git of [true, false]) {
    const base = fs.mkdtempSync(path.join(tmp, git ? "git-" : "plain-"));
    for (const [name, content] of Object.entries(REF_TREE)) {
      fs.mkdirSync(path.dirname(path.join(base, name)), { recursive: true });
      fs.writeFileSync(path.join(base, name), content.replace("<ABS>", base));
    }
    if (git) {
      childProcess.spawnSync("git", ["init", "--quiet"], { cwd: base });
    }
    // A failed `git init` would leave both sides without a root, agreeing.
    if (gitRoot(base, tmp) !== (git ? fs.realpathSync(base) : undefined)) {
      report.divergences.push(`ref tree: Git root of ${base} not as set up`);
    }
    for (
      const [cwd, file] of [[base, "sub/doc.md"], [
        path.join(base, "sub"),
        "doc.md",
      ]]
    ) {
      const rel = `ref tree (${git ? "Git" : "no Git"}, ${file})`;
      const root = gitRoot(cwd, tmp);
      const source = path.join(cwd, file);
      const list = run(
        cwd,
        ["ref", "list", file, "--json", "--no-pager"],
        undefined,
        tmp,
      );
      if (list.status !== 0) {
        report.divergences.push(`${rel}: ref list exited ${list.status}`);
        continue;
      }
      for (const r of JSON.parse(list.stdout).refs) {
        const targetFile = critique.referenceTargetFile(
          cwd,
          source,
          r.target.path,
          root,
        );
        same(
          report,
          rel,
          `targetFile of ${r.target.raw}`,
          r.targetFile,
          targetFile,
        );
        const excerpt = r.target.lineRange && fs.existsSync(targetFile)
          ? critique.referenceExcerpt(
            fs.readFileSync(targetFile, "utf8"),
            r.target.lineRange,
            0,
          ).join("\n")
          : undefined;
        same(report, rel, `excerpt of ${r.target.raw}`, r.excerpt, excerpt);
        report.resolved += 1;
      }
      for (const max of [0, 1, 2, 10]) {
        const out = run(
          cwd,
          ["ref", "snapshots", file, "--json", "--snapshot-lines", String(max)],
          undefined,
          tmp,
        );
        if (out.status !== 0) {
          report.divergences.push(`${rel}: ref snapshots exited ${out.status}`);
          continue;
        }
        for (const item of JSON.parse(out.stdout).snapshots) {
          const range = item.target.lineRange;
          const targetFile = critique.referenceTargetFile(
            cwd,
            source,
            item.target.path,
            root,
          );
          if (!range || !fs.existsSync(targetFile)) continue;
          const lines = critique.referenceExcerpt(
            fs.readFileSync(targetFile, "utf8"),
            range,
            max,
          );
          same(
            report,
            rel,
            `snapshot of ${item.target.raw} (${max} lines)`,
            item.snapshot,
            `{&&${item.label}\n${lines.join("\n")}\n${item.label}&&}`,
          );
          report.snapshots += 1;
        }
      }
    }
  }
}

// The CLI `timestamp` also stamps untimestamped items, which the wasm
// conversion never does: stamp everything with the CLI first, then compare
// the pure conversions of that text.
function compareTimestamps(report, rel, cwd, file, critique) {
  const stamped = run(cwd, ["timestamp", file, "--stdout", "--compact"]);
  if (stamped.status !== 0) {
    report.divergences.push(`${rel}: timestamp exited ${stamped.status}`);
    return;
  }
  for (const format of ["iso", "hangul", "compact"]) {
    const cli = run(
      cwd,
      ["timestamp", "--stdin", `--${format}`],
      stamped.stdout,
    );
    let wasm;
    try {
      wasm = critique.convertTimestamps(stamped.stdout, format);
    } catch (error) {
      wasm = `error: ${error.message}`;
    }
    const expected = cli.status === 0 ? cli.stdout : `exit ${cli.status}`;
    if (expected !== wasm && !(cli.status !== 0 && wasm.startsWith("error"))) {
      report.divergences.push(`${rel}: timestamp --${format} differs`);
    }
  }
  report.spans += critique.timestampSpans(stamped.stdout).length;
}

// The Problems panel shows what `critique check` reports: same findings,
// the UTF-16 ranges on the CLI's 1-based lines and columns (Unicode scalar
// values).
function compareDiagnostics(report, rel, cwd, file, text, critique) {
  const out = run(cwd, ["check", file, "--json"]);
  if (out.status !== 0 && out.status !== 1) {
    report.divergences.push(`${rel}: check exited ${out.status}`);
    return;
  }
  const cli = JSON.parse(out.stdout).diagnostics.map((d) => ({
    start: [d.line, d.column],
    end: [d.endLine, d.endColumn],
    severity: d.severity,
    code: d.code,
    message: d.message,
  }));
  const position = (offset) => {
    const lines = text.slice(0, offset).split(/\r\n|\r|\n/);
    return [lines.length, [...lines.at(-1)].length + 1];
  };
  const wasm = critique.diagnostics(text).map((d) => ({
    start: position(d.start),
    end: position(d.end),
    severity: d.severity,
    code: d.code,
    message: d.message,
  }));
  same(report, rel, "diagnostics", cli, wasm);
  report.diagnostics += wasm.length;
  for (const d of wasm) report.codes.add(d.code);
}

// Apply and cancel: `critique review` answers `n` k times, then `a` or
// `x`, then `q`, on a fresh copy of the file; the CLI splices the
// replacement of its own `review` path, the extension applies the edits of
// `editText` (at the item start, as the panel, and inside it, as the
// cursor). The CLI has no apply or cancel for conversations: there the
// edit must remove the block.
// `text` with the edits of `request` applied, `null`, or the error.
function editedText(critique, text, request) {
  let result;
  try {
    result = critique.editText(text, request);
  } catch (error) {
    return `error: ${error.message}`;
  }
  if (result === null) return null;
  let out = text;
  for (const e of [...result.edits].reverse()) {
    out = out.slice(0, e.start) + e.text + out.slice(e.end);
  }
  return out;
}

// The (k+1)th item header of a `critique review` run, `3/7 addition 5SUMpH
// doc.md:4-4`, as [index, total, short id] (the next one is shown before
// the `q`).
function reviewHeader(stdout, k) {
  const header = [
    ...stdout.matchAll(/^(\d+)\/(\d+) .* (\S+) doc\.md:\d+-\d+$/gm),
  ][k];
  return header && [Number(header[1]), Number(header[2]), header[3]];
}

function compareEdits(report, rel, cwd, file, stateDir, text, items, critique) {
  const edited = (request) => editedText(critique, text, request);
  // Inside the item, not between the two units of a surrogate pair.
  const inside = (item) => {
    const at = item.start + Math.floor((item.end - item.start) / 2);
    const unit = text.charCodeAt(at);
    return unit >= 0xdc00 && unit <= 0xdfff ? at + 1 : at;
  };
  items.forEach((item, k) => {
    for (const resolution of ["apply", "cancel"]) {
      const at = [item.start, inside(item)];
      const wasm = at.map((at) => edited({ op: "resolve", at, resolution }));
      if (item.kind === "conversation") {
        const removed = text.slice(0, item.start) + text.slice(item.end);
        same(report, rel, `${resolution} conversation ${k + 1}`, [
          removed,
          removed,
        ], wasm);
        continue;
      }
      fs.writeFileSync(path.join(cwd, file), text);
      const key = resolution === "apply" ? "a" : "x";
      const out = run(
        cwd,
        ["review", file, "--state-dir", stateDir],
        `${"n\n".repeat(k)}${key}\nq\n`,
      );
      if (out.status !== 0) {
        report.divergences.push(`${rel}: review exited ${out.status}`);
        continue;
      }
      same(
        report,
        rel,
        `review item ${k + 1}`,
        [k + 1, items.length, item.shortId],
        reviewHeader(out.stdout, k),
      );
      const cli = fs.readFileSync(path.join(cwd, file), "utf8");
      same(report, rel, `${resolution} item ${k + 1}`, [cli, cli], wasm);
      report.edits += 1;
    }
  });
  fs.writeFileSync(path.join(cwd, file), text);
}

// Replies: `critique review` answers `n` k times, then `r` and the body,
// then `q`; the extension's panel sends `reply` at the item start, `@me`
// unstamped like the CLI reply.
function compareReplies(
  report,
  rel,
  cwd,
  file,
  stateDir,
  text,
  items,
  critique,
) {
  items.forEach((item, k) => {
    if (item.kind !== "conversation") return;
    for (const body of REPLY_BODIES) {
      fs.writeFileSync(path.join(cwd, file), text);
      const out = run(
        cwd,
        ["review", file, "--state-dir", stateDir],
        `${"n\n".repeat(k)}r\n${body}\nq\n`,
      );
      if (out.status !== 0) {
        report.divergences.push(`${rel}: review exited ${out.status}`);
        continue;
      }
      same(
        report,
        rel,
        `review item ${k + 1}`,
        [k + 1, items.length, item.shortId],
        reviewHeader(out.stdout, k),
      );
      const wasm = editedText(critique, text, {
        op: "reply",
        at: item.start,
        body,
        marker: "@me",
        stamp: null,
      });
      const cli = fs.readFileSync(path.join(cwd, file), "utf8");
      same(
        report,
        rel,
        `reply ${JSON.stringify(body)} to item ${k + 1}`,
        cli,
        wasm,
      );
      report.replies += 1;
    }
  });
  fs.writeFileSync(path.join(cwd, file), text);
}

// `ok`: `critique review` answers `n` k times, then `o` (toggle) and `q`,
// on the text then on its result, so both directions are compared; the
// extension sends `removeOk`, else `addOk` (`@me` unstamped like the CLI).
function compareOks(report, rel, cwd, file, stateDir, text, items, critique) {
  items.forEach((item, k) => {
    if (item.kind !== "conversation") return;
    let before = text;
    for (const pass of [1, 2]) {
      fs.writeFileSync(path.join(cwd, file), before);
      const out = run(
        cwd,
        ["review", file, "--state-dir", stateDir],
        `${"n\n".repeat(k)}o\nq\n`,
      );
      if (out.status !== 0) {
        report.divergences.push(`${rel}: review exited ${out.status}`);
        break;
      }
      // The item starts at the same offset in both texts: only it changes.
      const wasm =
        editedText(critique, before, { op: "removeOk", at: item.start }) ??
          editedText(critique, before, {
            op: "addOk",
            at: item.start,
            marker: "@me",
            stamp: null,
          });
      const cli = fs.readFileSync(path.join(cwd, file), "utf8");
      same(report, rel, `ok toggle ${pass} of item ${k + 1}`, cli, wasm);
      report.oks += 1;
      before = cli;
    }
  });
  fs.writeFileSync(path.join(cwd, file), text);
}

// Delete: `critique review` answers `n` k times, then `d` and `q`; the
// extension sends `delete` at the item's start (conversations only, as its
// command and panel; the CLI deletes any item the same way).
function compareDeletes(
  report,
  rel,
  cwd,
  file,
  stateDir,
  text,
  items,
  critique,
) {
  items.forEach((item, k) => {
    if (item.kind !== "conversation") return;
    fs.writeFileSync(path.join(cwd, file), text);
    const out = run(
      cwd,
      ["review", file, "--state-dir", stateDir],
      `${"n\n".repeat(k)}d\nq\n`,
    );
    if (out.status !== 0) {
      report.divergences.push(`${rel}: review exited ${out.status}`);
      return;
    }
    same(
      report,
      rel,
      `review item ${k + 1}`,
      [k + 1, items.length, item.shortId],
      reviewHeader(out.stdout, k),
    );
    const wasm = editedText(critique, text, { op: "delete", at: item.start });
    const cli = fs.readFileSync(path.join(cwd, file), "utf8");
    same(report, rel, `delete item ${k + 1}`, cli, wasm);
    report.deletes += 1;
  });
  fs.writeFileSync(path.join(cwd, file), text);
}

// "Add timestamp" on every message and annotation of an item against
// `critique timestamp` on the item alone, with the same clock. The CLI also
// rewrites the existing timestamps in the format, so both are converted, and
// it stamps what is quoted inside an item (`{>> x <<}` in a conversation, a
// marker in an annotation), never the item at the cursor: those are left out.
function compareStamps(report, rel, cwd, text, items, critique) {
  const stamp = { unixSeconds: NOW, offsetMinutes: 0, format: "compact" };
  const layouts = new Map(
    critique.layout(text, { annotations: false }).conversations.map((c) => [
      c.start,
      c,
    ]),
  );
  for (const [k, item] of items.entries()) {
    const raw = text.slice(item.start, item.end);
    const conversation = layouts.get(item.start);
    const quoted = conversation
      ? /\{(?:\+\+|--|==|>>|~~)(?!%)/.test(raw)
      : /[ \t\r\n]@(?:agent|me)?[ \t\r\n\\]/.test(raw.slice(3)) ||
        /\{(?:\+\+|--|==|>>|~~)(?!%)/.test(raw.slice(3));
    if (quoted) {
      report.quoted += 1;
      continue;
    }
    const edits = conversation
      ? conversation.messages.map((m) =>
        critique.editText(text, {
          op: "stamp",
          at: m.spans.marker.start,
          stamp,
        })
      )
      : [critique.editText(text, { op: "stamp", at: item.start, stamp })];
    let wasm = raw;
    for (const result of edits.reverse()) {
      for (const e of result?.edits ?? []) {
        wasm = wasm.slice(0, e.start - item.start) + e.text +
          wasm.slice(e.end - item.start);
      }
    }
    const cli = run(cwd, ["timestamp", "--stdin", "--compact"], raw);
    if (cli.status !== 0) {
      report.divergences.push(`${rel}: timestamp exited ${cli.status}`);
      continue;
    }
    same(
      report,
      rel,
      `stamp item ${k + 1}`,
      cli.stdout,
      critique.convertTimestamps(wasm, "compact"),
    );
    if (wasm !== raw) report.stamps += 1;
  }
}

function same(report, rel, what, expected, actual) {
  const a = JSON.stringify(expected);
  const b = JSON.stringify(actual);
  if (a !== b) {
    report.divergences.push(`${rel}: ${what}\n  cli:  ${a}\n  wasm: ${b}`);
  }
}

function main() {
  const critique = loadCritique();
  const roots = process.argv.length > 2 ? process.argv.slice(2) : [
    path.join(ROOT, "tests", "blackbox", "fixtures"),
    ...["docs", "plugins", path.join("packages", "tools")].map((dir) =>
      path.join(ROOT, dir)
    ),
    ...fs.readdirSync(ROOT).filter((name) => name.endsWith(".md")).map((
      name,
    ) => path.join(ROOT, name)),
  ];
  const files = roots.flatMap((r) => markdownFiles(path.resolve(r)));
  const sources = [
    ...files.map((f) => ({
      rel: path.relative(ROOT, f).split(path.sep).join("/"),
      read: () => fs.readFileSync(f),
    })),
    ...(process.argv.length > 2 ? [] : SAMPLES.map(([name, text]) => ({
      rel: `sample:${name}`,
      read: () => Buffer.from(text),
    }))),
  ];
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const report = {
    files: 0,
    items: 0,
    conversations: 0,
    refs: 0,
    spans: 0,
    diagnostics: 0,
    edits: 0,
    stamps: 0,
    replies: 0,
    oks: 0,
    deletes: 0,
    resolved: 0,
    snapshots: 0,
    quoted: 0,
    codes: new Set(),
    skipped: [],
    divergences: [],
  };
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "critique-parity-"));
  try {
    compareRefResolution(report, tmp, critique);
    for (const { rel, read } of sources) {
      let text;
      try {
        text = decoder.decode(read());
      } catch {
        report.skipped.push(`${rel} (not UTF-8)`);
        continue;
      }
      // One work dir per file: the wasm side gets no map, so the CLI must
      // not see other files' ids either (both shorten over the whole map).
      const cwd = fs.mkdtempSync(path.join(tmp, "f-"));
      const file = "doc.md";
      fs.writeFileSync(path.join(cwd, file), text);
      const stateDir = path.join(cwd, ".state");
      const cli = cliItems(cwd, file, stateDir);
      if (cli.error) {
        report.divergences.push(`${rel}: ${cli.error}`);
        continue;
      }
      const wasm = critique.reviewItems(file, text, null, {
        source: "payload",
        width: 80,
      }, { now: NOW });
      compareItems(report, rel, text, wasm, cli, critique);
      compareLayout(report, rel, text, wasm.items, cli, critique);
      compareRefs(report, rel, cwd, file, text, critique);
      compareTimestamps(report, rel, cwd, file, critique);
      compareDiagnostics(report, rel, cwd, file, text, critique);
      compareEdits(
        report,
        rel,
        cwd,
        file,
        stateDir,
        text,
        wasm.items,
        critique,
      );
      compareReplies(
        report,
        rel,
        cwd,
        file,
        stateDir,
        text,
        wasm.items,
        critique,
      );
      compareOks(report, rel, cwd, file, stateDir, text, wasm.items, critique);
      compareDeletes(
        report,
        rel,
        cwd,
        file,
        stateDir,
        text,
        wasm.items,
        critique,
      );
      compareStamps(report, rel, cwd, text, wasm.items, critique);
      report.files += 1;
      report.items += wasm.items.length;
      fs.rmSync(cwd, { recursive: true, force: true });
    }
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
  console.log(
    `${report.files} files, ${report.items} items, ${report.conversations} conversations, ${report.refs} references, ${report.spans} timestamps, ${report.diagnostics} diagnostics (${report.codes.size} codes), ${report.edits} review edits, ${report.stamps} stamped items (${report.quoted} left out: quoted syntax), ${report.replies} review replies, ${report.oks} ok toggles, ${report.deletes} deletions, ${report.resolved} resolved ref targets, ${report.snapshots} ref snapshots compared`,
  );
  for (const s of report.skipped) console.log(`skipped: ${s}`);
  for (const d of report.divergences) console.log(`DIVERGENCE ${d}`);
  if (process.argv.length <= 2) {
    if (
      report.files < MIN_FILES || report.items < MIN_ITEMS ||
      report.conversations < MIN_CONVERSATIONS ||
      report.codes.size < MIN_DIAGNOSTIC_CODES || report.edits < MIN_EDITS ||
      report.stamps < MIN_STAMPS || report.replies < MIN_REPLIES ||
      report.oks < MIN_OKS || report.deletes < MIN_DELETES ||
      report.resolved < MIN_RESOLVED
    ) {
      console.log(
        `too little compared (minimum ${MIN_FILES} files, ${MIN_ITEMS} items, ${MIN_CONVERSATIONS} conversations, ${MIN_DIAGNOSTIC_CODES} diagnostic codes, ${MIN_EDITS} review edits, ${MIN_STAMPS} stamped items, ${MIN_REPLIES} review replies, ${MIN_OKS} ok toggles, ${MIN_DELETES} deletions, ${MIN_RESOLVED} resolved ref targets)`,
      );
      process.exitCode = 1;
    }
  }
  if (report.divergences.length > 0) process.exitCode = 1;
}

main();
