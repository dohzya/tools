const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const ts = require("typescript");

// Plan step 15: the core reads and writes the review syntax; the extension
// only asks it. This guard fails when `src/` matches review syntax itself:
// a regex literal, a `new RegExp`, or a string search whose pattern holds a
// review delimiter, a marker or a timestamp `%`. Data passed to the core
// (`marker: "@me"`) and comments are fine.
const SYNTAX = [
  "<!--",
  "-->",
  "{??",
  "??}",
  "{++",
  "++}",
  "{--",
  "--}",
  "{~~",
  "~~}",
  "~>",
  "{>>",
  "<<}",
  "{==",
  "==}",
  "@",
  "%",
];
// A regex can split a delimiter (`\{(?:\+\+|--)`, `[{]\?\?`, `<!-{2}`): its
// doubled core is enough.
const REGEX_SYNTAX = [
  ...SYNTAX,
  "++",
  "--",
  "==",
  ">>",
  "<<",
  "~~",
  "??",
  "<!-",
];
const SEARCHES = new Set([
  "indexOf",
  "lastIndexOf",
  "includes",
  "startsWith",
  "endsWith",
  "split",
  "match",
  "matchAll",
  "replace",
  "replaceAll",
  "search",
]);

function reviewSyntaxMatches(source) {
  const found = [];
  const file = ts.createSourceFile("src.ts", source, ts.ScriptTarget.Latest);
  const holdsSyntax = (pattern, tokens = SYNTAX) => {
    // `\{\?\?` is `{??` once the escapes are gone.
    const plain = pattern.replace(/\\/g, "");
    return tokens.some((token) => plain.includes(token));
  };
  const literalText = (node) =>
    ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)
      ? node.text
      : ts.isRegularExpressionLiteral(node)
      ? node.text
      : undefined;
  const templateText = (node) =>
    ts.isNoSubstitutionTemplateLiteral(node)
      ? node.text
      : ts.isTemplateExpression(node)
      ? node.head.text +
        node.templateSpans.map((span) => `0${span.literal.text}`).join("")
      : undefined;
  const visit = (node) => {
    if (
      ts.isRegularExpressionLiteral(node) &&
      holdsSyntax(node.text, REGEX_SYNTAX)
    ) {
      found.push(node.text);
    } else if (
      ts.isNewExpression(node) && ts.isIdentifier(node.expression) &&
      node.expression.text === "RegExp"
    ) {
      // A pattern built at run time cannot be checked.
      const pattern = node.arguments?.[0] && literalText(node.arguments[0]);
      if (pattern === undefined || holdsSyntax(pattern, REGEX_SYNTAX)) {
        found.push(node.getText(file));
      }
    } else if (
      ts.isCallExpression(node) &&
      ts.isPropertyAccessExpression(node.expression) &&
      SEARCHES.has(node.expression.name.text) && node.arguments[0] &&
      !ts.isRegularExpressionLiteral(node.arguments[0])
    ) {
      const pattern = literalText(node.arguments[0]);
      if (pattern !== undefined && holdsSyntax(pattern)) {
        found.push(node.getText(file));
      }
    }
    // The review panel's script is a template string: check it as code.
    const text = templateText(node);
    if (text !== undefined) {
      for (const [, script] of text.matchAll(/<script>([\s\S]*?)<\/script>/g)) {
        found.push(...reviewSyntaxMatches(script));
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return found;
}

test("the guard flags review syntax matched in code", () => {
  const flagged = [
    "const open = /<!--/;",
    "text.match(/\\{\\?\\?/);",
    "/[ \\t]@(?:agent|me)?[ \\t]/.test(raw);",
    "const ts = /%[0-9A-Za-z]{8}/;",
    'text.indexOf("-->");',
    'line.startsWith("@me");',
    "line.endsWith(`??}`);",
    'new RegExp("\\\\{\\\\+\\\\+");',
    "new RegExp(pattern);",
    "const html = `<script>const r = /\\{==/;</script>`;",
    "const html = `${a}<script>x.includes('<<}')</script>`;",
    // What src/ held before the plan (step 8 deleted it).
    "const REVIEW_BLOCK_RE = /<!--[\\s\\S]*?-->|\\{\\?\\?[\\s\\S]*?\\?\\?\\}/g;",
    "const RE = /\\{\\+\\+[\\s\\S]*?\\+\\+\\}|\\{~~[\\s\\S]*?~>[\\s\\S]*?~~\\}/g;",
    "const RE = new RegExp(String.raw`(^|[ \\t])(@agent|@me|@)`, 'g');",
    "/^(?:<!--|\\{\\?\\?)[ \\t]*\\r?\\n/.test(raw);",
    // Delimiters split by an alternation or a character class.
    "/\\{(?:\\+\\+|--|==|>>|~~)(?!%)/.test(raw);",
    "/[{]\\?\\?/.test(raw);",
    "/<!-{2}/.test(raw);",
  ];
  for (const source of flagged) {
    assert.notDeepEqual(reviewSyntaxMatches(source), [], source);
  }
});

test("the guard lets data, comments and other patterns through", () => {
  const allowed = [
    'value.replace(/&/g, "&amp;").replace(/</g, "&lt;");',
    "text.split(/\\r?\\n/);",
    "/^[A-Za-z]:[\\\\/]/.test(value);",
    "/^\\d+$/.test(env);",
    'requestEdit(text, { op: "addOk", marker: "@me" });',
    "// a regex like /<!--/ used to live here",
    'const QUICK = { marker: "@", body: "<!-- x -->" };',
    'value.startsWith("/");',
    "const html = `<script>vscode.postMessage({ type: 'ok' });</script>`;",
  ];
  for (const source of allowed) {
    assert.deepEqual(reviewSyntaxMatches(source), [], source);
  }
});

test("src/ leaves the review syntax to the core", () => {
  const dir = path.join(__dirname, "..", "src");
  for (const name of fs.readdirSync(dir).filter((f) => f.endsWith(".ts"))) {
    const source = fs.readFileSync(path.join(dir, name), "utf8");
    assert.deepEqual(reviewSyntaxMatches(source), [], `src/${name}`);
  }
});
