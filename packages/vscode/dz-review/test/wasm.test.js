const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

// Loaded the way extension.test.js loads it: through vm, without __dirname,
// so the wasm must come inlined in the bundle rather than read from disk.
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

const SUMMARY = { source: "payload", width: 80 };

test("critique wasm reviews items with UTF-16 offsets and short ids", () => {
  const { items, map } = loadCritique().reviewItems(
    "a.md",
    "😀 {>> é <<}",
    null,
    SUMMARY,
  );

  assert.equal(items.length, 1);
  assert.equal(items[0].start, 3);
  assert.equal(items[0].end, 12);
  assert.match(items[0].id, /^rvw_/);
  assert.ok(items[0].id.slice(4).startsWith(items[0].shortId));
  assert.equal(typeof map, "string");
});

test("critique wasm returns no map once it is up to date", () => {
  const critique = loadCritique();
  const text = "a\n{>> x <<}\n<!-- @agent q\n@me a -->\n";
  const first = critique.reviewItems("a.md", text, null, SUMMARY);
  const again = critique.reviewItems("a.md", text, first.map, SUMMARY);

  assert.deepEqual(
    again.items.map(({ id }) => id),
    first.items.map(({ id }) => id),
  );
  assert.equal(again.map, null);
  // Array.from: arrays built inside the vm context fail strict deepEqual.
  assert.deepEqual(
    Array.from(first.items[1].messages, ({ author }) => author),
    [
      "@agent",
      "@me",
    ],
  );
});

test("critique wasm short ids are unique across the reference map", () => {
  const critique = loadCritique();
  const first = critique.reviewItems("a.md", "{>> x <<}", null, SUMMARY);
  const id = first.items[0].id;
  const map = JSON.parse(first.map);
  // Another file holds an id sharing the 6 first characters of this one.
  map.entries[`${id.slice(0, 10)}zzzzzz`] = {
    file: "b.md",
    range: { startLine: 1, endLine: 1 },
    mrfi: "",
  };
  const { items } = critique.reviewItems(
    "a.md",
    "{>> x <<}",
    JSON.stringify(map),
    SUMMARY,
  );

  assert.equal(first.items[0].shortId.length, 6);
  assert.ok(items[0].shortId.length > 6);
  assert.ok(id.slice(4).startsWith(items[0].shortId));
});

test("critique wasm summarizes items with the given options", () => {
  const { items } = loadCritique().reviewItems(
    "a.md",
    "{~~%1VB66I0Y|old~>new~~} {>> a\n  b <<}",
    null,
    { source: "payload", width: 4 },
  );

  assert.deepEqual(Array.from(items, ({ summary }) => summary), [
    "o...",
    "a b",
  ]);
});

test("critique wasm dates reference-map entries with a clock", () => {
  const critique = loadCritique();
  const text = "{>> a <<}\n\n{>> b <<}\n";
  const created = JSON.parse(
    critique.reviewItems("a.md", text, null, SUMMARY, { now: 100 }).map,
  );
  assert.deepEqual(
    Object.values(created.entries).map((e) => [e.createdAt, e.orphanedAt]),
    [[100, undefined], [100, undefined]],
  );
  const { map } = critique.reviewItems(
    "a.md",
    "{>> a <<}\n",
    JSON.stringify(created),
    SUMMARY,
    { now: 200 },
  );
  assert.deepEqual(
    Object.values(JSON.parse(map).entries).map((e) => e.orphanedAt),
    [undefined, 200],
  );
  assert.throws(() =>
    critique.reviewItems("a.md", text, null, SUMMARY, { now: 1.5 })
  );
});

test("critique wasm purges orphans older than the TTL when writing", () => {
  const critique = loadCritique();
  const day = 86400;
  const created = critique.reviewItems(
    "a.md",
    "{>> a <<}\n\n{>> b <<}\n",
    null,
    SUMMARY,
    { now: 100 },
  ).map;
  const orphaned =
    critique.reviewItems("a.md", "{>> a <<}\n", created, SUMMARY, {
      now: 100,
    }).map;
  // A new item makes the call write the map, which runs the purge.
  const count = (ttlDays) =>
    Object.keys(
      JSON.parse(
        critique.reviewItems(
          "a.md",
          "{>> a <<}\n\nOther.\n\n{>> c <<}\n",
          orphaned,
          SUMMARY,
          { now: 100 + 90 * day, ttlDays },
        ).map,
      ).entries,
    ).length;
  assert.equal(count(undefined), 2);
  assert.equal(count(91), 3);
  assert.equal(count(0), 3);
});

test("critique wasm rejects an invalid reference map", () => {
  assert.throws(() =>
    loadCritique().reviewItems("a.md", "{>> x <<}", "{", SUMMARY)
  );
});

test("critique wasm accepts a lone surrogate without shifting offsets", () => {
  // wasm-bindgen replaces it with U+FFFD, which is one UTF-16 unit as well.
  const { items } = loadCritique().reviewItems(
    "a.md",
    "\uD800 {>> x <<}",
    null,
    SUMMARY,
  );

  assert.equal(items.length, 1);
  assert.equal(items[0].start, 2);
});

const T = { unixSeconds: 1767225600, offsetMinutes: 60 };

test("critique wasm parses timestamps in every format", () => {
  const critique = loadCritique();
  for (
    const value of ["1VB66I0Y", "%갚뚭씀갼", "2026-01-01T01:00:00+01:00"]
  ) {
    assert.deepEqual({ ...critique.parseTimestamp(value) }, T, value);
  }
  assert.equal(critique.parseTimestamp("nope"), undefined);
});

test("critique wasm encodes timestamps in every format", () => {
  const critique = loadCritique();
  assert.equal(critique.encodeTimestamp(T, "compact"), "1VB66I0Y");
  assert.equal(critique.encodeTimestamp(T, "hangul"), "갚뚭씀갼");
  assert.equal(
    critique.encodeTimestamp(T, "iso"),
    "2026-01-01T01:00:00+01:00",
  );
  assert.throws(() =>
    critique.encodeTimestamp({ unixSeconds: 0.5, offsetMinutes: 0 }, "iso")
  );
});

test("critique wasm converts existing timestamps only", () => {
  const iso = "2026-01-01T01:00:00+01:00";
  assert.equal(
    loadCritique().convertTimestamps(
      "<!-- @agent%1VB66I0Y q\n@me%갚뚭씀갼 a\n@me b -->\n" +
        `{++%${iso}|x++} {--y--} 50%discount\n` +
        "<!-- ref%갚뚭씀갼: a.md:1 --> <!-- ref: a.md:2 -->",
      "compact",
    ),
    "<!-- @agent%1VB66I0Y q\n@me%1VB66I0Y a\n@me b -->\n" +
      "{++%1VB66I0Y|x++} {--y--} 50%discount\n" +
      "<!-- ref%1VB66I0Y: a.md:1 --> <!-- ref: a.md:2 -->",
  );
});

test("critique wasm locates the timestamps the core recognizes", () => {
  const spans = loadCritique().timestampSpans(
    "😀 <!-- ref%1VB66I0Y: a.md:1 --> @me%갚뚭씀갼 50%discount {++%1VB66I0Y|x++}",
  );

  assert.deepEqual(Array.from(spans, (span) => ({ ...span })), [
    { start: 12, end: 20, value: "1VB66I0Y" },
    { start: 37, end: 41, value: "갚뚭씀갼" },
    { start: 58, end: 66, value: "1VB66I0Y" },
  ]);
});

test("critique wasm locates reference targets in UTF-16 units", () => {
  const targets = loadCritique().referenceTargets(
    "😀 <!-- ref: é.md:L2-3^id; b.md -->",
  );

  assert.deepEqual(
    Array.from(targets, ({ lineRange, ...target }) => ({
      ...target,
      ...(lineRange ? { lineRange: { ...lineRange } } : {}),
    })),
    [
      {
        start: 13,
        end: 25,
        path: "é.md",
        lineRange: { start: 2, end: 3 },
        canonical: "é.md:2-3^id",
      },
      { start: 27, end: 31, path: "b.md", canonical: "b.md" },
    ],
  );
});

// Plain JSON values: objects built inside the vm context fail strict
// deepEqual.
const plain = (value) => JSON.parse(JSON.stringify(value));

test("critique wasm lays out conversations in UTF-16 units", () => {
  const text = "😀\n<!-- @agent%1VB66I0Y é\n  @me ok -->\n{>> c <<}\n";
  const { conversations, annotations } = loadCritique().layout(text, {
    annotations: false,
  });
  const at = ({ start, end }) => text.slice(start, end);

  assert.equal(annotations, undefined);
  assert.equal(conversations.length, 1);
  const [c] = conversations;
  assert.deepEqual(
    plain({
      span: at(c),
      state: c.state,
      lines: [c.lineStart, c.lineEnd],
      inline: c.inline,
      delimiters: [at(c.open), at(c.close)],
      content: at(c.content),
    }),
    {
      span: "<!-- @agent%1VB66I0Y é\n  @me ok -->",
      state: "resolved",
      lines: [2, 3],
      inline: false,
      delimiters: ["<!--", "-->"],
      content: "@agent%1VB66I0Y é\n  @me ok ",
    },
  );
  assert.deepEqual(
    plain(c.messages.map((m) => ({
      author: m.author,
      line: m.line,
      lineOffset: m.lineOffset,
      body: m.body,
      timestamp: m.timestamp,
      spans: Object.fromEntries(
        Object.entries(m.spans).map(([name, span]) => [name, at(span)]),
      ),
    }))),
    [
      {
        author: "@agent",
        line: 2,
        lineOffset: 3,
        body: "é",
        timestamp: "1VB66I0Y",
        spans: {
          indent: "",
          marker: "@agent%1VB66I0Y",
          role: "@agent",
          stamp: "%1VB66I0Y",
          timestamp: "1VB66I0Y",
          body: "é",
        },
      },
      {
        author: "@me",
        line: 3,
        lineOffset: 26,
        body: "ok",
        spans: {
          indent: "  ",
          marker: "@me",
          role: "@me",
          body: "ok",
          ok: "ok",
        },
      },
    ],
  );
});

test("critique wasm lays out every review item for navigation", () => {
  const text = "😀 {>> c <<}\n<!-- @agent q -->\n";
  const critique = loadCritique();
  const { conversations, annotations } = critique.layout(text);

  assert.equal(conversations.length, 1);
  assert.deepEqual(plain(annotations), [
    { start: 3, end: 12, kind: "comment", lineStart: 1, lineEnd: 1 },
    {
      start: 13,
      end: 30,
      kind: "conversation",
      lineStart: 2,
      lineEnd: 2,
      state: "open",
    },
  ]);
  assert.equal(
    critique.layout(text, { conversations: false }).conversations,
    undefined,
  );
});

test("critique wasm finds the conversation at a UTF-16 offset", () => {
  const critique = loadCritique();
  const text = "😀 <!-- @agent q --><!-- @agent é @me  --> {++x++}";
  const second = text.indexOf("<!-- @agent é");

  assert.deepEqual(plain(critique.conversationAt(text, second)), {
    start: second,
    end: text.indexOf(" {++"),
  });
  assert.equal(critique.conversationAt(text, second - 1).start, 3);
  assert.equal(critique.conversationAt(text, text.indexOf("x++}")), null);
  assert.throws(() => critique.conversationAt(text, 1), /surrogate pair/);
});

test("critique wasm gives the decoration ranges as flat UTF-16 pairs", () => {
  const text = "😀 <!-- @agent%1VB66I0Y é\n@me ok -->\n{?? @ ??}\n";
  const decorations = loadCritique().decorations(text);
  const texts = (flat) =>
    Array.from(
      { length: flat.length / 2 },
      (_, i) => text.slice(flat[2 * i], flat[2 * i + 1]),
    );

  assert.deepEqual(
    Object.fromEntries(
      Object.entries(decorations).filter(([name]) => name !== "starts").map((
        [name, flat],
      ) => [name, texts(flat)]),
    ),
    {
      open: [],
      wip: ["@ "],
      handled: [],
      resolved: ["@agent%1VB66I0Y é\n@me ok "],
      delimiters: ["<!--", "-->", "{??", "??}"],
      agent: ["@agent"],
      me: ["@me"],
      quick: ["@"],
      stamps: ["%1VB66I0Y"],
      oks: ["ok"],
    },
  );
  assert.deepEqual(Array.from(decorations.starts), [3, 37]);
});

test("critique wasm reports the check diagnostics in UTF-16 units", () => {
  const text = "😀 x -->\n<!-- é";
  const found = loadCritique().diagnostics(text).map((d) => ({
    text: text.slice(d.start, d.end),
    severity: d.severity,
    code: d.code,
    message: d.message,
  }));

  assert.deepEqual(plain(found), [
    {
      text: "-->",
      severity: "warning",
      code: "dangling-closer",
      message: "`-->` closes no block; escape it as `--\\>` if it is text",
    },
    {
      text: "<!--",
      severity: "error",
      code: "unclosed-block",
      message:
        "`<!--` is never closed by `-->`: what follows is no review item",
    },
  ]);
});

test("critique wasm editText resolves the item at a UTF-16 offset", () => {
  const critique = loadCritique();
  const text = "😀 {++é++} z";
  const result = critique.editText(text, {
    op: "resolve",
    at: 4,
    resolution: "apply",
  });

  // Array.from: arrays built inside the vm context fail strict deepEqual.
  assert.deepEqual(Array.from(result.edits, (e) => ({ ...e })), [
    { start: 3, end: 10, text: "é" },
  ]);
  assert.equal(result.cursor, 4);
  assert.equal(
    critique.editText(text, { op: "resolve", at: 0, resolution: "cancel" }),
    null,
  );
  assert.throws(
    () =>
      critique.editText(text, { op: "resolve", at: 1, resolution: "apply" }),
    /surrogate pair/,
  );
});

test("critique wasm editText creates notes and wraps selections", () => {
  const critique = loadCritique();
  const stamp = { unixSeconds: 1767259800, offsetMinutes: 60, format: "iso" };
  const note = critique.editText("😀 a", {
    op: "create",
    start: 3,
    end: 3,
    syntax: "html",
    shape: "compact",
    marker: "@me",
    body: "",
    stamp,
  });

  const iso = critique.encodeTimestamp(stamp, "iso");
  assert.deepEqual(Array.from(note.edits, (e) => ({ ...e })), [
    { start: 4, end: 4, text: ` <!-- @me%${iso}  -->` },
  ]);
  assert.equal(note.cursor, `😀 a <!-- @me%${iso} `.length);

  const wrap = critique.editText("😀 a", {
    op: "wrap",
    start: 3,
    end: 4,
    kind: "comment",
    stamp: null,
  });
  assert.deepEqual(Array.from(wrap.edits, (e) => ({ ...e })), [
    { start: 3, end: 4, text: "{>>a<<}" },
  ]);
  assert.equal(wrap.cursor, "😀 {>>a".length);
});

test("critique wasm editText toggles the shape of a conversation", () => {
  const critique = loadCritique();
  const text = "😀 <!-- @agent q -->";
  const expanded = critique.editText(text, { op: "toggleShape", at: 3 });
  assert.deepEqual(Array.from(expanded.edits, (e) => ({ ...e })), [
    { start: 3, end: 20, text: "<!--\n@agent q\n-->" },
  ]);
  assert.equal(expanded.cursor, "😀 <!--\n@agent q".length);

  const compacted = critique.editText("<!--\n@agent q\n-->", {
    op: "toggleShape",
    at: 0,
  });
  assert.equal(compacted.edits[0].text, "<!-- @agent q -->");
  assert.equal(compacted.cursor, undefined);

  assert.equal(critique.editText("x", { op: "toggleShape", at: 0 }), null);
});

test("critique wasm editText writes replies and messages to type", () => {
  const critique = loadCritique();
  const text = "😀 <!-- @agent q -->";
  const reply = critique.editText(text, {
    op: "reply",
    at: 3,
    body: "a --> b",
    marker: "@me",
    stamp: null,
  });
  assert.deepEqual(Array.from(reply.edits, (e) => ({ ...e })), [
    { start: 17, end: 17, text: "@me a --\\> b " },
  ]);
  assert.equal(reply.cursor, undefined);
  assert.equal(
    critique.editText(text, {
      op: "reply",
      at: 3,
      body: " ",
      marker: "@me",
      stamp: null,
    }),
    null,
  );

  const line = critique.editText(text, {
    op: "humanLine",
    at: 3,
    marker: "@",
    stamp: null,
  });
  assert.equal(line.edits[0].text, "@  ");
  assert.equal(line.cursor, "😀 <!-- @agent q @ ".length);

  const multiline = "😀 <!--\n@agent q\n-->";
  const enter = critique.editText(multiline, {
    op: "newLine",
    at: multiline.length,
    marker: "@me",
    stamp: null,
  });
  assert.equal(enter.edits[0].text, "@me \n");
  assert.equal(enter.cursor, "😀 <!--\n@agent q\n@me ".length);
  assert.equal(
    critique.editText(multiline, {
      op: "newLine",
      at: 0,
      marker: "@me",
      stamp: null,
    }),
    null,
  );
});

test("critique wasm editText adds and removes the resolving ok", () => {
  const critique = loadCritique();
  const text = "😀 {?? @agent q @  ??}";
  const ok = (t) =>
    critique.editText(t, { op: "addOk", at: 3, marker: "@me", stamp: null });
  const filled = ok(text);
  assert.equal(filled.edits[0].text, " ok ");
  assert.equal(filled.cursor, "😀 {?? @agent q @ ok ".length);
  const resolved = "😀 {?? @agent q @ ok ??}";
  assert.equal(ok(resolved).edits.length, 0);
  assert.equal(ok("😀 x"), null);
  const removed = critique.editText(resolved, { op: "removeOk", at: 3 });
  assert.deepEqual(Array.from(removed.edits, (e) => ({ ...e })), [
    { start: 15, end: 20, text: "" },
  ]);
});

test("critique wasm editText deletes the conversation at the cursor", () => {
  const critique = loadCritique();
  const text = "😀\n\n<!-- @agent q -->\n\nb";
  const deleted = critique.editText(text, { op: "delete", at: 5 });
  assert.deepEqual(Array.from(deleted.edits, (e) => ({ ...e })), [
    { start: 4, end: 23, text: "" },
  ]);
  assert.equal(deleted.cursor, undefined);
  assert.equal(critique.editText("😀 {++a++}", { op: "delete", at: 4 }), null);
});

test("critique wasm editText stamps the element at the cursor", () => {
  const critique = loadCritique();
  const stamp = { unixSeconds: 1767259800, offsetMinutes: 60, format: "iso" };
  const iso = critique.encodeTimestamp(stamp, "iso");
  const text = "😀 {++a++} <!-- @agent q @ b -->";
  for (
    const [at, start, inserted] of [
      [text.indexOf("a++}"), text.indexOf("a++}"), `%${iso}|`],
      [text.indexOf("<!--"), text.indexOf(" q"), `%${iso}`],
      [text.length, text.indexOf(" b"), `me%${iso}`],
    ]
  ) {
    const result = critique.editText(text, { op: "stamp", at, stamp });
    assert.deepEqual(Array.from(result.edits, (e) => ({ ...e })), [
      { start, end: start, text: inserted },
    ]);
    assert.equal(result.cursor, undefined);
  }
  assert.equal(critique.editText(text, { op: "stamp", at: 0, stamp }), null);
});

test("resolves ref target files like the CLI", () => {
  const critique = loadCritique();

  assert.equal(
    critique.referenceTargetFile("/w", "/w/sub/d.md", "x.md", "/w"),
    "/w/x.md",
  );
  assert.equal(
    critique.referenceTargetFile("/w", "/w/sub/d.md", "x.md", undefined),
    "/w/sub/x.md",
  );
  assert.equal(
    critique.referenceTargetFile("/w", "Untitled-1", "./x.md", undefined),
    "/w/x.md",
  );
});

test("gives ref excerpts as limited lines", () => {
  const critique = loadCritique();

  assert.deepEqual(
    Array.from(
      critique.referenceExcerpt("a\r\nb\rc\nd\n", { start: 1, end: 4 }, 2),
    ),
    ["a", "b", "[ref snapshot truncated: 2 lines omitted]"],
  );
  assert.deepEqual(
    Array.from(critique.referenceExcerpt("a\n", { start: 3, end: 5 }, 10)),
    [],
  );
  // Past 2^32: no wrapping to the first lines.
  assert.deepEqual(
    Array.from(
      critique.referenceExcerpt(
        "a\n",
        { start: 2 ** 32 + 1, end: 2 ** 32 + 1 },
        0,
      ),
    ),
    [],
  );
});
