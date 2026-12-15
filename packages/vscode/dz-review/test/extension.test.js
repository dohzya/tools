const assert = require("node:assert/strict");
const childProcess = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

// Panel timestamps render in the host's local zone, and the expectations are
// written for Paris. Set here rather than in the npm script so it also holds
// on Windows shells and when this file is run directly with `node --test`.
process.env.TZ = "Europe/Paris";
// The bundle shares this `process`: a developer's own value would move the
// review panel's state directory. Tests that need it set it themselves.
delete process.env.CRITIQUE_STATE_DIR;

function offsetAt(text, position) {
  const lines = text.split("\n");
  return lines.slice(0, position.line).join("\n").length +
    (position.line === 0 ? 0 : 1) +
    position.character;
}

function positionAt(text, offset) {
  let remaining = offset;
  const lines = text.split("\n");

  for (let line = 0; line < lines.length; line += 1) {
    if (remaining <= lines[line].length) {
      return { line, character: remaining };
    }

    remaining -= lines[line].length + 1;
  }

  return { line: lines.length - 1, character: lines.at(-1).length };
}

// The review panel persists .critique/reference-map.json at the Git root of
// the workspace (else in the workspace itself). Each harness gets a
// throwaway repository as its workspace folder, so tests never write into
// this checkout.
// They are removed when the process exits: each holds a whole repository and
// one is made per harness, so leaving them filled /tmp's inodes.
const isolatedDirs = [];
process.on("exit", () => {
  for (const dir of isolatedDirs) {
    fs.rmSync(dir, { force: true, recursive: true });
  }
});

function createIsolatedDzReviewStateDir() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "dz-review-vscode-test-"));
  isolatedDirs.push(dir);
  childProcess.spawnSync("git", ["init", "--quiet"], { cwd: dir });
  return dir;
}

// A `Date` frozen at `now` (ms) when built without arguments, for exact
// timestamps in edits.
function fixedDate(now) {
  return class FixedDate extends Date {
    constructor(...args) {
      super(...(args.length === 0 ? [now] : args));
    }

    static now() {
      return now;
    }
  };
}

const NOW = Date.UTC(2026, 0, 1, 9, 30);

/** The `%` value the extension writes at NOW (the harness runs in Paris). */
function stampAt(harness, format) {
  return harness.api.critique.encodeTimestamp({
    unixSeconds: NOW / 1000,
    offsetMinutes: -new Date(NOW).getTimezoneOffset(),
  }, format);
}

async function panelAction(harness, editor, message) {
  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);
  const [conversation] = await harness.api.collectReviewPanelItems(
    editor.document,
  );
  await view.postMessageFromWebview({ ...message, item: conversation });
}

function createHarness({ now } = {}) {
  let commentSyntax = "html";
  let timestampFormat = "none";
  let refSnapshotLines = 10;
  let stateDir;
  let deferSetContext = false;
  let quickPickLabel;
  const quickPickCalls = [];
  const executedCommands = [];
  const executedCommandCalls = [];
  const pendingSetContextResolutions = [];
  const definitionProviders = [];
  const hoverProviders = [];
  const statusBarItems = [];
  const webviewViewProviders = [];
  const statusBarCalls = [];
  const isolatedStateDir = createIsolatedDzReviewStateDir();
  const documentChangeListeners = [];
  const documentOpenListeners = [];
  const documentCloseListeners = [];
  const diagnosticCollections = [];
  const informationMessages = [];
  const errorMessages = [];
  // Fake timers for the bundle: a test runs them explicitly.
  const timers = {
    next: 1,
    pending: new Map(),
    setTimeout(callback, delay) {
      const id = timers.next++;
      timers.pending.set(id, { callback, delay });
      return id;
    },
    clearTimeout(id) {
      timers.pending.delete(id);
    },
    runAll() {
      const due = [...timers.pending.values()];
      timers.pending.clear();
      for (const { callback } of due) {
        callback();
      }
    },
  };
  const mockVscode = {
    window: {
      activeTextEditor: undefined,
      createTextEditorDecorationType(options) {
        return { options };
      },
      createStatusBarItem() {
        const item = {
          command: undefined,
          text: "",
          tooltip: "",
          backgroundColor: undefined,
          dispose() {},
          hide() {
            statusBarCalls.push("hide");
          },
          show() {
            statusBarCalls.push("show");
          },
        };
        statusBarItems.push(item);
        return item;
      },
      registerWebviewViewProvider(id, provider) {
        const registration = {
          id,
          provider,
          dispose() {},
        };
        webviewViewProviders.push(registration);
        return registration;
      },
      onDidChangeActiveTextEditor() {
        return {};
      },
      showQuickPick(items, options) {
        quickPickCalls.push({ items, options });
        return Promise.resolve(
          items.find((item) => item.label === quickPickLabel) ?? items[0],
        );
      },
      showInformationMessage(message) {
        informationMessages.push(message);
      },
      showErrorMessage(message) {
        errorMessages.push(message);
      },
    },
    workspace: {
      workspaceFolders: [{ uri: { fsPath: isolatedStateDir } }],
      fs: {
        readFile(uri) {
          return Promise.resolve(fs.readFileSync(uri.fsPath));
        },
      },
      openTextDocument() {
        return Promise.resolve(undefined);
      },
      getConfiguration() {
        return {
          get(key) {
            if (key === "timestampFormat") {
              return timestampFormat;
            }

            if (key === "refSnapshotLines") {
              return refSnapshotLines;
            }

            if (key === "stateDir") {
              return stateDir;
            }

            return commentSyntax;
          },
        };
      },
      onDidChangeTextDocument(listener) {
        documentChangeListeners.push(listener);
        return {};
      },
      onDidOpenTextDocument(listener) {
        documentOpenListeners.push(listener);
        return {};
      },
      onDidCloseTextDocument(listener) {
        documentCloseListeners.push(listener);
        return {};
      },
      textDocuments: [],
      asRelativePath(target) {
        const value = typeof target === "string" ? target : target.fsPath;
        return value.startsWith("/workspace/")
          ? value.slice("/workspace/".length)
          : value;
      },
    },
    languages: {
      createDiagnosticCollection(name) {
        const collection = {
          name,
          entries: new Map(),
          set(uri, diagnostics) {
            collection.entries.set(uri, diagnostics);
          },
          delete(uri) {
            collection.entries.delete(uri);
          },
          dispose() {},
        };
        diagnosticCollections.push(collection);
        return collection;
      },
      registerHoverProvider(selector, provider) {
        hoverProviders.push({ selector, provider });
        return {};
      },
      registerDefinitionProvider(selector, provider) {
        definitionProviders.push({ selector, provider });
        return {};
      },
    },
    commands: {
      registerCommand() {
        return {};
      },
      executeCommand(command, ...args) {
        executedCommands.push(command);
        executedCommandCalls.push([command, ...args]);
        if (command === "setContext" && deferSetContext) {
          return new Promise((resolve) => {
            pendingSetContextResolutions.push(resolve);
          });
        }

        return Promise.resolve();
      },
    },
    EventEmitter: class EventEmitter {
      constructor() {
        this.listeners = [];
        this.event = (listener) => {
          this.listeners.push(listener);
          return { dispose() {} };
        };
      }

      fire(value) {
        for (const listener of this.listeners) {
          listener(value);
        }
      }

      dispose() {}
    },
    Diagnostic: class Diagnostic {
      constructor(range, message, severity) {
        this.range = range;
        this.message = message;
        this.severity = severity;
      }
    },
    DiagnosticSeverity: {
      Error: 0,
      Warning: 1,
    },
    ThemeIcon: class ThemeIcon {
      constructor(id) {
        this.id = id;
      }
    },
    ThemeColor: class ThemeColor {
      constructor(id) {
        this.id = id;
      }
    },
    TreeItem: class TreeItem {
      constructor(label, collapsibleState) {
        this.label = label;
        this.collapsibleState = collapsibleState;
      }
    },
    TreeItemCollapsibleState: {
      None: 0,
    },
    Uri: {
      file(file) {
        return { fsPath: file };
      },
      joinPath() {
        return "icon";
      },
    },
    Location: class Location {
      constructor(uri, range) {
        this.uri = uri;
        this.range = range;
      }
    },
    OverviewRulerLane: {
      Right: 1,
    },
    StatusBarAlignment: {
      Left: 1,
    },
    Position: class Position {
      constructor(line, character) {
        this.line = line;
        this.character = character;
      }
    },
    Range: class Range {
      constructor(start, endOrStartCharacter, endLine, endCharacter) {
        if (typeof endOrStartCharacter === "number") {
          this.start = { line: start, character: endOrStartCharacter };
          this.end = { line: endLine, character: endCharacter };
        } else {
          this.start = start;
          this.end = endOrStartCharacter;
        }
      }
    },
    MarkdownString: class MarkdownString {
      constructor(value) {
        this.value = value;
      }
    },
    Hover: class Hover {
      constructor(contents, range) {
        this.contents = contents;
        this.range = range;
      }
    },
    Selection: class Selection {
      constructor(start, end) {
        this.start = start;
        this.end = end;
        this.active = end;
        this.isEmpty = start.line === end.line &&
          start.character === end.character;
      }
    },
    TextEditorRevealType: {
      InCenterIfOutsideViewport: 1,
    },
  };
  const module = { exports: {} };
  const source = fs.readFileSync(
    path.join(
      __dirname,
      "..",
      "out",
      "extension.js",
    ),
    "utf8",
  );

  vm.runInNewContext(source, {
    require(name) {
      if (name === "vscode") {
        return mockVscode;
      }

      return require(name);
    },
    module,
    exports: module.exports,
    TextDecoder,
    // The wasm-bindgen glue uses it as a global, not through `require` -- a
    // fresh vm context lacks it, unlike the real extension host.
    TextEncoder,
    process,
    // esbuild decodes the inlined wasm with Buffer, a global of the real
    // extension host.
    Buffer,
    setTimeout: timers.setTimeout,
    clearTimeout: timers.clearTimeout,
    ...(now === undefined ? {} : { Date: fixedDate(now) }),
  });

  function createEditor(text, start, end = start) {
    const editor = {
      selection: new mockVscode.Selection(start, end),
      document: {
        languageId: "markdown",
        text,
        uri: { fsPath: "/workspace/doc.md" },
        fileName: "/workspace/doc.md",
        get lineCount() {
          return this.text.split("\n").length;
        },
        getText(range) {
          if (!range) {
            return this.text;
          }

          return this.text.slice(
            offsetAt(this.text, range.start),
            offsetAt(this.text, range.end),
          );
        },
        lineAt(line) {
          const lines = this.text.split("\n");
          return {
            text: lines[line],
            range: {
              start: { line, character: 0 },
              end: { line, character: lines[line].length },
            },
          };
        },
        offsetAt(position) {
          return offsetAt(this.text, position);
        },
        positionAt(offset) {
          return positionAt(this.text, offset);
        },
      },
      replacedTexts: [],
      async edit(callback) {
        const edits = [];
        callback({
          insert: (position, value) =>
            edits.push({ type: "insert", position, value }),
          replace: (range, value) =>
            edits.push({ type: "replace", range, value }),
          delete: (range) => edits.push({ type: "replace", range, value: "" }),
        });

        for (const edit of edits) {
          if (edit.type === "replace") {
            this.replacedTexts.push(
              this.document.text.slice(
                offsetAt(this.document.text, edit.range.start),
                offsetAt(this.document.text, edit.range.end),
              ),
            );
          }
        }
        for (const edit of edits.reverse()) {
          if (edit.type === "insert") {
            const offset = offsetAt(this.document.text, edit.position);
            this.document.text = this.document.text.slice(0, offset) +
              edit.value +
              this.document.text.slice(offset);
          } else {
            const startOffset = offsetAt(this.document.text, edit.range.start);
            const endOffset = offsetAt(this.document.text, edit.range.end);
            this.document.text = this.document.text.slice(0, startOffset) +
              edit.value +
              this.document.text.slice(endOffset);
          }
        }
      },
      revealedRanges: [],
      revealRange(range, revealType) {
        this.revealedRanges.push({ range, revealType });
      },
      decorations: new Map(),
      setDecorations(type, ranges) {
        this.decorations.set(type, ranges);
      },
    };

    mockVscode.window.activeTextEditor = editor;
    return editor;
  }

  function createWebviewView() {
    let messageListener;
    return {
      webview: {
        html: "",
        options: undefined,
        onDidReceiveMessage(listener) {
          messageListener = listener;
          return { dispose() {} };
        },
      },
      async postMessageFromWebview(message) {
        await messageListener(message);
      },
    };
  }

  return {
    api: module.exports.__test,
    stateDir: isolatedStateDir,
    createEditor,
    createWebviewView,
    definitionProviders,
    errorMessages,
    executedCommandCalls,
    executedCommands,
    informationMessages,
    fireDocumentChange(document) {
      for (const listener of documentChangeListeners) {
        listener({ document, contentChanges: [] });
      }
    },
    fireDocumentOpen(document) {
      for (const listener of documentOpenListeners) {
        listener(document);
      }
    },
    fireDocumentClose(document) {
      for (const listener of documentCloseListeners) {
        listener(document);
      }
    },
    diagnosticCollections,
    hoverProviders,
    timers,
    quickPickCalls,
    resolveSetContexts() {
      for (const resolve of pendingSetContextResolutions.splice(0)) {
        resolve();
      }
    },
    setCommentSyntax(value) {
      commentSyntax = value;
    },
    setTimestampFormat(value) {
      timestampFormat = value;
    },
    setRefSnapshotLines(value) {
      refSnapshotLines = value;
    },
    setWorkspaceFolder(dir) {
      mockVscode.workspace.workspaceFolders = [{ uri: { fsPath: dir } }];
    },
    setStateDir(value) {
      stateDir = value;
    },
    setQuickPickLabel(value) {
      quickPickLabel = value;
    },
    setDeferSetContext(value) {
      deferSetContext = value;
    },
    statusBarCalls,
    statusBarItems,
    webviewViewProviders,
    window: mockVscode.window,
    workspace: mockVscode.workspace,
  };
}

test("review modes update the VS Code keybinding context", async () => {
  const harness = createHarness();

  await harness.api.enterBatchMode();
  await harness.api.enterLiveMode();
  await harness.api.enterEditMode();

  assert.deepEqual(harness.executedCommandCalls, [
    ["setContext", "dzMdReview.mode", "batch"],
    ["setContext", "dzMdReview.inBatchMode", true],
    ["setContext", "dzMdReview.mode", "live"],
    ["setContext", "dzMdReview.inBatchMode", false],
    ["setContext", "dzMdReview.mode", "edit"],
    ["setContext", "dzMdReview.inBatchMode", false],
  ]);
});

test("status bar command cycles through review modes", async () => {
  const harness = createHarness();

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  await new Promise((resolve) => setImmediate(resolve));

  assert.equal(harness.statusBarItems[0].command, "dzMdReview.cycleReviewMode");

  harness.executedCommandCalls.length = 0;
  await harness.api.cycleReviewMode();
  await harness.api.cycleReviewMode();
  await harness.api.cycleReviewMode();

  assert.deepEqual(harness.executedCommandCalls, [
    ["setContext", "dzMdReview.mode", "batch"],
    ["setContext", "dzMdReview.inBatchMode", true],
    ["setContext", "dzMdReview.mode", "live"],
    ["setContext", "dzMdReview.inBatchMode", false],
    ["setContext", "dzMdReview.mode", "edit"],
    ["setContext", "dzMdReview.inBatchMode", false],
  ]);
});

test("review modes keep the status bar visible while changing modes", async () => {
  const harness = createHarness();

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  await Promise.resolve();
  harness.statusBarCalls.length = 0;

  await harness.api.enterBatchMode();
  assert.deepEqual(harness.statusBarCalls, ["show"]);

  await harness.api.enterEditMode();

  assert.deepEqual(harness.statusBarCalls, ["show", "show"]);
});

test("review panel webview lists review items from the active Markdown editor", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    [
      "# Draft",
      "<!-- @agent%2026-06-16T17:35:35+02:00 open issue -->",
      "{++new text++}",
      "{--old text--}",
      "{?? plain discussion ??}",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();

  assert.equal(harness.webviewViewProviders[0].id, "dzMdReview.reviewItems");
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);

  assert.match(view.webview.html, /Open conversation/);
  assert.match(view.webview.html, /#1 · [0-9A-Za-z]{6} · LINE 2/);
  assert.doesNotMatch(view.webview.html, /<div class="meta">[^<]*rvw_/);
  assert.match(view.webview.html, /"id":"rvw_[0-9A-Za-z]{1,11}"/);
  assert.match(
    view.webview.html,
    /Agent · <span class="message-timestamp" title="2026-06-16T17:35:35\+02:00">2026-06-16 17:35:35<\/span>/,
  );
  assert.match(view.webview.html, /new text/);
  assert.match(view.webview.html, /old text/);
  assert.match(view.webview.html, /plain discussion/);
  assert.match(view.webview.html, /<textarea/);
  assert.match(view.webview.html, /data-action="ok"/);
  assert.match(view.webview.html, /data-action="reply"/);
  assert.doesNotMatch(view.webview.html, /data-action="reveal"/);
  assert.doesNotMatch(view.webview.html, /data-filter="all"/);
  assert.doesNotMatch(view.webview.html, /data-filter="pending"/);
  assert.match(view.webview.html, /closest\("button, textarea"\)/);
  assert.match(view.webview.html, /addEventListener\("keydown"/);
  assert.match(
    view.webview.html,
    /event\.key === "Enter" && \(event\.metaKey \|\| event\.ctrlKey\)/,
  );
  assert.match(
    view.webview.html,
    /vscode\.postMessage\(\{ type: "reveal", item \}\)/,
  );

  const [conversation] = await harness.api.collectReviewPanelItems(
    editor.document,
  );
  assert.match(conversation.id, /^rvw_[0-9A-Za-z]{1,11}$/);
  assert.equal(conversation.displayId, conversation.id.slice(4, 10));
});

test("review panel refreshes after a pause in edits, decorations at once", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "# Draft\n<!-- @agent first question -->\n",
    { line: 0, character: 0 },
  );
  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);
  assert.match(view.webview.html, /first question/);
  const decorated = () =>
    [...editor.decorations.values()].reduce((n, r) => n + r.length, 0);
  const before = decorated();

  editor.document.text += "<!-- @agent second question -->\n";
  harness.fireDocumentChange(editor.document);
  editor.document.text += "<!-- @agent third question -->\n";
  harness.fireDocumentChange(editor.document);

  assert.ok(decorated() > before);
  assert.doesNotMatch(view.webview.html, /second question/);
  // The second edit replaced the refreshes the first one scheduled (the
  // panel's and the diagnostics').
  const pending = [...harness.timers.pending.values()];
  assert.equal(pending.length, 2);
  for (const { delay } of pending) {
    assert.ok(delay >= 200 && delay <= 300);
  }

  harness.timers.runAll();
  await new Promise((resolve) => setImmediate(resolve));
  assert.match(view.webview.html, /third question/);
});

test("review panel refreshes at once on an editor switch and drops a pending refresh", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "# Draft\n<!-- @agent first question -->\n",
    { line: 0, character: 0 },
  );
  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);

  editor.document.text += "<!-- @agent second question -->\n";
  harness.fireDocumentChange(editor.document);
  await harness.webviewViewProviders[0].provider.refresh();

  assert.match(view.webview.html, /second question/);
  // Only the diagnostics refresh is left: running it does not refresh the
  // panel.
  assert.equal(harness.timers.pending.size, 1);
  editor.document.text += "<!-- @agent unseen question -->\n";
  harness.timers.runAll();
  await new Promise((resolve) => setImmediate(resolve));
  assert.doesNotMatch(view.webview.html, /unseen question/);
});

test("review panel drops a pending refresh when the extension is disposed", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("# Draft\n", { line: 0, character: 0 });
  const subscriptions = [];
  harness.api.activate({ subscriptions, extensionUri: "extension-uri" });
  await harness.webviewViewProviders[0].provider.resolveWebviewView(
    harness.createWebviewView(),
  );

  harness.fireDocumentChange(editor.document);
  assert.equal(harness.timers.pending.size, 2, "panel and diagnostics");
  for (const subscription of subscriptions) {
    subscription.dispose?.();
  }

  assert.equal(harness.timers.pending.size, 0);
});

test("review panel lists a {?? ??} without roles as a discussion, like the CLI", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "{?? plain\n  discussion ??}",
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const [item] = await harness.api.collectReviewPanelItems(editor.document);

  assert.equal(item.kind, "discussion");
  assert.equal(item.label, "Discussion");
  assert.equal(item.summary, "plain discussion");
});

test("review panel webview lists items with hangul timestamps", async () => {
  const harness = createHarness();
  harness.createEditor(
    [
      "# Draft",
      "<!-- @agent%\uada8\ub22d\ub147\uac78 open issue -->",
      "{++%\uada8\ub22d\ub147\uac78|new text++}",
      "{++%\uada8\ub22f\uaeff\uac78|foo++}",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);

  assert.match(view.webview.html, /Open conversation/);
  assert.match(
    view.webview.html,
    /Agent · <span class="message-timestamp" title="2026-06-16T17:35:35\+02:00">2026-06-16 17:35:35<\/span>/,
  );
  assert.match(view.webview.html, /new text/);
  assert.match(view.webview.html, /foo/);
  assert.doesNotMatch(view.webview.html, /%\uada8\ub22d\ub147\uac78\|new text/);
  assert.doesNotMatch(view.webview.html, /%\uada8\ub22f\uaeff\uac78\|foo/);
});

test("review panel webview supports review status filters", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    [
      "# Draft",
      "<!-- @agent open issue -->",
      "<!-- @me handled issue -->",
      "<!-- @me ok -->",
      "<!--",
      "@agent unfinished issue",
      "@me ",
      "-->",
      "{++new text++}",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);

  const labelsFor = async (filter) =>
    Array.from(
      await harness.api.collectReviewPanelItems(editor.document, filter),
      (item) => item.label,
    );

  assert.deepEqual(await labelsFor("all"), [
    "Open conversation",
    "Handled conversation",
    "Resolved conversation",
    "WIP conversation",
    "Addition",
  ]);
  assert.deepEqual(await labelsFor("unresolved"), [
    "Open conversation",
    "Handled conversation",
    "WIP conversation",
    "Addition",
  ]);
  assert.deepEqual(await labelsFor("pending"), [
    "Open conversation",
    "WIP conversation",
    "Addition",
  ]);
  assert.deepEqual(await labelsFor("open"), ["Open conversation"]);
  assert.deepEqual(await labelsFor("wip"), ["WIP conversation"]);
  assert.deepEqual(await labelsFor("handled"), ["Handled conversation"]);
  assert.deepEqual(await labelsFor("resolved"), ["Resolved conversation"]);

  assert.equal(view.description, "unresolved");
  assert.match(view.webview.html, /Open conversation/);
  assert.match(view.webview.html, /Handled conversation/);
  assert.match(view.webview.html, /WIP conversation/);
  assert.match(view.webview.html, /new text/);
  assert.doesNotMatch(view.webview.html, /Resolved conversation/);
  assert.deepEqual(
    harness.executedCommandCalls.find((call) =>
      call[0] === "setContext" && call[1] === "dzMdReview.reviewItemsFilter"
    ),
    [
      "setContext",
      "dzMdReview.reviewItemsFilter",
      "unresolved",
    ],
  );

  await harness.api.showPendingReviewItems();

  assert.equal(view.description, "pending");
  assert.match(view.webview.html, /Open conversation/);
  assert.match(view.webview.html, /WIP conversation/);
  assert.match(view.webview.html, /new text/);
  assert.doesNotMatch(view.webview.html, /Handled conversation/);
  assert.doesNotMatch(view.webview.html, /Resolved conversation/);
  assert.deepEqual(
    harness.executedCommandCalls
      .filter((call) =>
        call[0] === "setContext" && call[1] === "dzMdReview.reviewItemsFilter"
      )
      .at(-1),
    [
      "setContext",
      "dzMdReview.reviewItemsFilter",
      "pending",
    ],
  );

  await harness.api.showResolvedReviewItems();

  assert.equal(view.description, "resolved");
  assert.match(view.webview.html, /Resolved conversation/);
  assert.doesNotMatch(view.webview.html, /Open conversation/);
  assert.doesNotMatch(view.webview.html, /WIP conversation/);
  assert.doesNotMatch(view.webview.html, /new text/);
  assert.deepEqual(harness.executedCommandCalls.at(-1), [
    "setContext",
    "dzMdReview.reviewItemsFilter",
    "resolved",
  ]);

  await harness.api.showAllReviewItems();

  assert.equal(view.description, undefined);
  assert.match(view.webview.html, /Open conversation/);
  assert.match(view.webview.html, /Handled conversation/);
  assert.match(view.webview.html, /Resolved conversation/);
  assert.deepEqual(harness.executedCommandCalls.at(-1), [
    "setContext",
    "dzMdReview.reviewItemsFilter",
    "all",
  ]);
});

test("review panel filter command prompts for a status filter", async () => {
  const harness = createHarness();
  harness.createEditor(
    [
      "# Draft",
      "<!-- @agent open issue -->",
      "<!-- @me handled issue -->",
      "<!-- @me ok -->",
    ].join("\n"),
    { line: 0, character: 0 },
  );
  harness.setQuickPickLabel("Handled");

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);

  await harness.api.filterReviewItems();

  assert.deepEqual(
    Array.from(harness.quickPickCalls[0].items, (item) => item.label),
    [
      "All",
      "Unresolved",
      "Pending",
      "Open",
      "WIP",
      "Handled",
      "Resolved",
    ],
  );
  assert.equal(view.description, "handled");
  assert.match(view.webview.html, /Handled conversation/);
  assert.doesNotMatch(view.webview.html, /Open conversation/);
  assert.doesNotMatch(view.webview.html, /Resolved conversation/);
});

test("review panel filter still applies when the funnel icon steals editor focus", async () => {
  // Clicking the toolbar funnel icon (or the QuickPick it opens) focuses the
  // webview/quick-input, not a text editor -- vscode.window.activeTextEditor
  // goes undefined for that moment, same as it does for any other
  // non-editor UI grabbing focus (e.g. the Output panel). The panel must
  // keep showing the markdown file's items using its own filter, not clear
  // itself just because no editor happens to have focus right now.
  const harness = createHarness();
  harness.createEditor(
    [
      "# Draft",
      "<!-- @agent open issue -->",
      "<!-- @me handled issue -->",
      "<!-- @me ok -->",
    ].join("\n"),
    { line: 0, character: 0 },
  );
  harness.setQuickPickLabel("Handled");

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);

  harness.window.activeTextEditor = undefined;
  await harness.api.filterReviewItems();

  assert.equal(view.description, "handled");
  assert.match(view.webview.html, /Handled conversation/);
  assert.doesNotMatch(view.webview.html, /Open conversation/);
});

test("review panel webview can reply to a conversation", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    [
      "# Draft",
      "<!--",
      "@agent open issue",
      "-->",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);
  const [conversation] = await harness.api.collectReviewPanelItems(
    editor.document,
  );

  await view.postMessageFromWebview({
    type: "reply",
    item: conversation,
    body: "ça marche",
  });

  assert.equal(
    editor.document.text,
    [
      "# Draft",
      "<!--",
      "@agent open issue",
      "@me ça marche",
      "-->",
    ].join("\n"),
  );
  assert.match(view.webview.html, /Handled conversation/);
});

test("D3: a panel reply to an inline block stays inline", async () => {
  // Before step 12 the panel split it: `<!-- @agent q \n@me yes\n-->`.
  for (
    const [text, expected] of [
      ["<!-- @agent q -->", "<!-- @agent q @me yes -->"],
      ["<!-- @agent q\n-->", "<!-- @agent q\n@me yes\n-->"],
    ]
  ) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 0 });

    harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
    const view = harness.createWebviewView();
    await harness.webviewViewProviders[0].provider.resolveWebviewView(view);
    const [conversation] = await harness.api.collectReviewPanelItems(
      editor.document,
    );

    await view.postMessageFromWebview({
      type: "reply",
      item: conversation,
      body: "yes",
    });

    assert.equal(editor.document.text, expected);
  }
});

test("review panel webview resolves stale conversation offsets by stable id", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    [
      "# Draft",
      "<!--",
      "@agent open issue",
      "-->",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);
  const [conversation] = await harness.api.collectReviewPanelItems(
    editor.document,
  );
  editor.document.text = ["Preamble", editor.document.text].join("\n");

  await view.postMessageFromWebview({
    type: "reply",
    item: conversation,
    body: "offset refreshed",
  });

  assert.equal(
    editor.document.text,
    [
      "Preamble",
      "# Draft",
      "<!--",
      "@agent open issue",
      "@me offset refreshed",
      "-->",
    ].join("\n"),
  );
});

test("review panel webview keeps the same id when an annotation's own text is edited", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    [
      "# Draft",
      "<!--",
      "@agent open issue",
      "-->",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const [before] = await harness.api.collectReviewPanelItems(editor.document);

  // Same line range, different text -- the old scheme (a pure hash of
  // file + kind + the annotation's own text) would have minted a
  // different id here. The persistent mapping's fast path only cares
  // about the line range, so it survives this edit.
  editor.document.text = [
    "# Draft",
    "<!--",
    "@agent open issue, rephrased",
    "-->",
  ].join("\n");

  const [after] = await harness.api.collectReviewPanelItems(editor.document);

  assert.equal(after.id, before.id);
});

test("review panel ids are the CLI's, whatever the panel filter", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    [
      "# Draft",
      "<!-- @me ok -->",
      "{?? plain discussion ??}",
      "{++new text++}",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  // The default filter hides the resolved conversation: ids are minted first
  // with that view, and must not depend on it.
  const pending = await harness.api.collectReviewPanelItems(
    editor.document,
    "pending",
  );
  const all = await harness.api.collectReviewPanelItems(editor.document);

  // From `critique list --json doc.md` on the same text in a fresh repository.
  assert.deepEqual(Array.from(all, ({ id }) => id), [
    "rvw_5D6Lg2o7oGL",
    "rvw_JLYsTn3SeRo",
    "rvw_I6B6YzzFIHD",
  ]);
  assert.deepEqual(
    Array.from(pending, ({ id }) => id),
    ["rvw_JLYsTn3SeRo", "rvw_I6B6YzzFIHD"],
  );
});

test("review panel stores its reference map in .critique/", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("# Draft\n{++new text++}\n", {
    line: 0,
    character: 0,
  });

  const [item] = await harness.api.collectReviewPanelItems(editor.document);

  const map = JSON.parse(
    fs.readFileSync(
      path.join(harness.stateDir, ".critique", "reference-map.json"),
      "utf8",
    ),
  );
  assert.deepEqual(Object.keys(map.entries), [item.id]);
  assert.equal(fs.existsSync(path.join(harness.stateDir, ".dz-review")), false);
});

test("review panel ignores a legacy .dz-review/ reference map", async () => {
  const harness = createHarness();
  const text = "# Draft\n{++kept++}\n";
  const { map } = harness.api.critique.reviewItems("doc.md", text, null, {
    source: "payload",
    width: 80,
  });
  // An id no fresh assignment would mint: finding it would prove the legacy
  // map was read.
  const legacy = JSON.stringify({
    version: 1,
    entries: { rvw_LegacyDoc: Object.values(JSON.parse(map).entries)[0] },
  });
  const legacyFile = path.join(
    harness.stateDir,
    ".dz-review",
    "reference-map.json",
  );
  fs.mkdirSync(path.dirname(legacyFile));
  fs.writeFileSync(legacyFile, legacy);
  const editor = harness.createEditor(text, { line: 0, character: 0 });

  const [item] = await harness.api.collectReviewPanelItems(editor.document);

  assert.notEqual(item.id, "rvw_LegacyDoc");
  const written = JSON.parse(
    fs.readFileSync(
      path.join(harness.stateDir, ".critique", "reference-map.json"),
      "utf8",
    ),
  );
  assert.deepEqual(Object.keys(written.entries), [item.id]);
  assert.equal(fs.readFileSync(legacyFile, "utf8"), legacy);
});

async function withStateDirEnv(value, callback) {
  process.env.CRITIQUE_STATE_DIR = value;
  try {
    await callback();
  } finally {
    delete process.env.CRITIQUE_STATE_DIR;
  }
}

function writtenMapIds(file) {
  return Object.keys(JSON.parse(fs.readFileSync(file, "utf8")).entries);
}

test("review panel state directory setting wins over CRITIQUE_STATE_DIR", async () => {
  const harness = createHarness();
  harness.setStateDir("from-setting");
  const editor = harness.createEditor("{++a++}\n", { line: 0, character: 0 });

  await withStateDirEnv(path.join(harness.stateDir, "from-env"), async () => {
    const [item] = await harness.api.collectReviewPanelItems(editor.document);

    assert.deepEqual(
      writtenMapIds(
        path.join(harness.stateDir, "from-setting", "reference-map.json"),
      ),
      [item.id],
    );
  });
  assert.equal(fs.existsSync(path.join(harness.stateDir, "from-env")), false);
  assert.equal(fs.existsSync(path.join(harness.stateDir, ".critique")), false);
});

test("review panel uses CRITIQUE_STATE_DIR without a setting", async () => {
  const harness = createHarness();
  harness.setStateDir("  ");
  const editor = harness.createEditor("{++a++}\n", { line: 0, character: 0 });

  await withStateDirEnv("from-env", async () => {
    const [item] = await harness.api.collectReviewPanelItems(editor.document);

    assert.deepEqual(
      writtenMapIds(
        path.join(harness.stateDir, "from-env", "reference-map.json"),
      ),
      [item.id],
    );
  });
  assert.equal(fs.existsSync(path.join(harness.stateDir, ".critique")), false);
});

test("review panel resolves a relative state directory against the workspace folder", async () => {
  const harness = createHarness();
  const workspace = path.join(harness.stateDir, "sub");
  fs.mkdirSync(workspace);
  harness.workspace.workspaceFolders = [{ uri: { fsPath: workspace } }];
  harness.setStateDir("state");
  const editor = harness.createEditor("{++a++}\n", { line: 0, character: 0 });

  const [item] = await harness.api.collectReviewPanelItems(editor.document);

  assert.deepEqual(
    writtenMapIds(path.join(workspace, "state", "reference-map.json")),
    [item.id],
  );
  assert.equal(fs.existsSync(path.join(harness.stateDir, "state")), false);
});

test("review panel default state directory stays at the Git root", async () => {
  const harness = createHarness();
  const workspace = path.join(harness.stateDir, "sub");
  fs.mkdirSync(workspace);
  harness.workspace.workspaceFolders = [{ uri: { fsPath: workspace } }];
  const editor = harness.createEditor("{++a++}\n", { line: 0, character: 0 });

  const [item] = await harness.api.collectReviewPanelItems(editor.document);

  assert.deepEqual(
    writtenMapIds(
      path.join(harness.stateDir, ".critique", "reference-map.json"),
    ),
    [item.id],
  );
});

test("review panel names a document relative to the Git root, as the CLI", async () => {
  // The workspace is a subfolder of the repository: map paths and ids must
  // not depend on it, like the CLI's do not depend on its cwd.
  const harness = createHarness();
  const workspace = path.join(harness.stateDir, "sub");
  fs.mkdirSync(workspace);
  harness.workspace.workspaceFolders = [{ uri: { fsPath: workspace } }];
  const text = "{++a++}\n";
  const editor = harness.createEditor(text, { line: 0, character: 0 });
  editor.document.uri = { fsPath: path.join(workspace, "doc.md") };
  editor.document.fileName = path.join(workspace, "doc.md");

  const [item] = await harness.api.collectReviewPanelItems(editor.document);

  const expected = harness.api.critique.reviewItems("sub/doc.md", text, null, {
    source: "payload",
    width: 80,
  });
  assert.equal(item.id, expected.items[0].id);
  const map = JSON.parse(
    fs.readFileSync(
      path.join(harness.stateDir, ".critique", "reference-map.json"),
      "utf8",
    ),
  );
  assert.equal(map.entries[item.id].file, "sub/doc.md");
});

test("review panel webview can mark a conversation ok", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    [
      "# Draft",
      "<!--",
      "@agent open issue",
      "-->",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);
  const [conversation] = await harness.api.collectReviewPanelItems(
    editor.document,
  );

  await view.postMessageFromWebview({
    type: "ok",
    item: conversation,
  });

  assert.equal(
    editor.document.text,
    [
      "# Draft",
      "<!--",
      "@agent open issue",
      "@me ok",
      "-->",
    ].join("\n"),
  );
  assert.match(view.webview.html, /No unresolved review items/);
  assert.doesNotMatch(view.webview.html, /Resolved conversation/);
});

test("review panel webview can delete a conversation", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    [
      "# Draft",
      "<!-- @agent open issue -->",
      "After",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);
  const [conversation] = await harness.api.collectReviewPanelItems(
    editor.document,
  );

  await view.postMessageFromWebview({
    type: "delete",
    item: conversation,
  });

  assert.equal(editor.document.text, "# Draft\nAfter");
  assert.doesNotMatch(view.webview.html, /open issue/);
});

test("review panel webview can resolve annotations", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "Before {++new text++} after {--old text--}",
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);
  const [addition, deletion] = await harness.api.collectReviewPanelItems(
    editor.document,
  );

  await view.postMessageFromWebview({
    type: "resolveAnnotation",
    item: addition,
    resolution: "apply",
  });
  assert.equal(editor.document.text, "Before new text after {--old text--}");

  const [remainingDeletion] = await harness.api.collectReviewPanelItems(
    editor.document,
  );
  await view.postMessageFromWebview({
    type: "resolveAnnotation",
    item: remainingDeletion,
    resolution: "cancel",
  });
  assert.equal(editor.document.text, "Before new text after old text");
});

test("review panel resolves the second of two adjacent annotations", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("{==a==}{>>long comment<<}", {
    line: 0,
    character: 0,
  });

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const view = harness.createWebviewView();
  await harness.webviewViewProviders[0].provider.resolveWebviewView(view);
  const [, comment] = await harness.api.collectReviewPanelItems(
    editor.document,
  );

  await view.postMessageFromWebview({
    type: "resolveAnnotation",
    item: comment,
    resolution: "cancel",
  });

  assert.equal(editor.document.text, "{==a==}");
  assert.deepEqual(harness.informationMessages, []);
});

test("review panel reveal command moves the active editor to the selected item", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    [
      "# Draft",
      "<!-- @agent open issue -->",
      "{++new text++}",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const [conversation] = await harness.api.collectReviewPanelItems(
    editor.document,
  );

  await harness.api.revealReviewPanelItem(conversation);

  assert.deepEqual(editor.selection.active, { line: 1, character: 0 });
  assert.deepEqual(
    editor.revealedRanges.map(({ range, revealType }) => ({
      start: range.start,
      end: range.end,
      revealType,
    })),
    [{
      start: { line: 1, character: 0 },
      end: { line: 1, character: 0 },
      revealType: 1,
    }],
  );
});

test("shows readable hover text for hangul timestamps", () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "<!-- @agent%\uada8\ub22d\ub147\uac78 note -->",
    { line: 0, character: 13 },
  );

  const hover = harness.api.provideTimestampHover(editor.document, {
    line: 0,
    character: 16,
  });

  assert.equal(hover.contents.value, "2026-06-16T17:35:35+02:00");
});

test("shows readable hover text for compact timestamps", () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "<!-- @agent%1WzvP91W note -->",
    { line: 0, character: 13 },
  );

  const hover = harness.api.provideTimestampHover(editor.document, {
    line: 0,
    character: 16,
  });

  assert.equal(hover.contents.value, "2026-06-16T17:35:35+02:00");
});

test("shows timestamp hover on annotation and ref prefixes", () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "{++%1WzvP91W|x++} <!-- ref%1WzvP91W: a.md:1 -->",
    { line: 0, character: 0 },
  );

  for (const character of [6, 30]) {
    const hover = harness.api.provideTimestampHover(editor.document, {
      line: 0,
      character,
    });
    assert.equal(hover.contents.value, "2026-06-16T17:35:35+02:00");
  }
});

test("shows no timestamp hover where the core sees no timestamp", () => {
  const harness = createHarness();
  const editor = harness.createEditor("50%discount a%20bcdefgh", {
    line: 0,
    character: 0,
  });

  for (const character of [5, 16]) {
    assert.equal(
      harness.api.provideTimestampHover(editor.document, {
        line: 0,
        character,
      }),
      undefined,
    );
  }
});

test("shows referenced passage on ref hover", async () => {
  const harness = createHarness();
  const dir = fs.mkdtempSync(path.join(__dirname, "ref-hover-"));
  fs.writeFileSync(path.join(dir, "source.md"), "one\ntwo\nthree\n");
  const editor = harness.createEditor("<!-- ref: ./source.md:2 -->\n", {
    line: 0,
    character: 12,
  });
  editor.document.uri = { fsPath: path.join(dir, "doc.md") };
  editor.document.fileName = path.join(dir, "doc.md");

  try {
    const hover = await harness.api.provideReviewHover(editor.document, {
      line: 0,
      character: 12,
    });

    assert.match(hover.contents.value, /source\.md:2/);
    assert.match(hover.contents.value, /> two/);
  } finally {
    fs.rmSync(dir, { force: true, recursive: true });
  }
});

test("resolves an escaped marker in a ref path on hover", async () => {
  const harness = createHarness();
  const dir = fs.mkdtempSync(path.join(__dirname, "ref-hover-escape-"));
  fs.writeFileSync(path.join(dir, "a!b.md"), "one\ntwo\n");
  const editor = harness.createEditor("<!-- ref: ./a\\!b.md:2 -->\n", {
    line: 0,
    character: 12,
  });
  editor.document.uri = { fsPath: path.join(dir, "doc.md") };
  editor.document.fileName = path.join(dir, "doc.md");

  try {
    const hover = await harness.api.provideReviewHover(editor.document, {
      line: 0,
      character: 12,
    });

    assert.match(hover.contents.value, /> two/);
  } finally {
    fs.rmSync(dir, { force: true, recursive: true });
  }
});

test("shows the review-id hint of a ref without lines on hover", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("<!-- ref: !Dx5iWD -->\n", {
    line: 0,
    character: 12,
  });

  const hover = await harness.api.provideReviewHover(editor.document, {
    line: 0,
    character: 12,
  });

  assert.match(hover.contents.value, /\*\*!Dx5iWD\*\*/);
});

test("shows referenced HTML conversation text on ref hover", async () => {
  const harness = createHarness();
  const dir = fs.mkdtempSync(path.join(__dirname, "ref-hover-comment-"));
  fs.writeFileSync(
    path.join(dir, "source.md"),
    "<!-- @agent%궩거깇걸 Pourquoi parler du SAS ici ? -->\n",
  );
  const editor = harness.createEditor("<!-- ref: ./source.md:1 -->\n", {
    line: 0,
    character: 12,
  });
  editor.document.uri = { fsPath: path.join(dir, "doc.md") };
  editor.document.fileName = path.join(dir, "doc.md");

  try {
    const hover = await harness.api.provideReviewHover(editor.document, {
      line: 0,
      character: 12,
    });

    assert.match(hover.contents.value, /source\.md:1/);
    assert.match(
      hover.contents.value,
      /&lt;!-- @agent%궩거깇걸 Pourquoi parler du SAS ici \? --&gt;/,
    );
  } finally {
    fs.rmSync(dir, { force: true, recursive: true });
  }
});

test("limits referenced passage lines on ref hover", async () => {
  const harness = createHarness();
  const dir = fs.mkdtempSync(path.join(__dirname, "ref-hover-limit-"));
  const sourceLines = Array.from(
    { length: 12 },
    (_, index) => `line ${index + 1}`,
  );
  fs.writeFileSync(path.join(dir, "source.md"), `${sourceLines.join("\n")}\n`);
  const editor = harness.createEditor("<!-- ref: ./source.md:1-12 -->\n", {
    line: 0,
    character: 12,
  });
  editor.document.uri = { fsPath: path.join(dir, "doc.md") };
  editor.document.fileName = path.join(dir, "doc.md");

  try {
    const hover = await harness.api.provideReviewHover(editor.document, {
      line: 0,
      character: 12,
    });

    assert.match(hover.contents.value, /> line 10/);
    assert.doesNotMatch(hover.contents.value, /line 11/);
    assert.match(
      hover.contents.value,
      /> \[ref snapshot truncated: 2 lines omitted\]/,
    );
  } finally {
    fs.rmSync(dir, { force: true, recursive: true });
  }
});

test("goes to referenced line from a ref", () => {
  const harness = createHarness();
  const dir = fs.mkdtempSync(path.join(__dirname, "ref-definition-"));
  const editor = harness.createEditor("<!-- ref: ./source.md:2 -->\n", {
    line: 0,
    character: 12,
  });
  editor.document.uri = { fsPath: path.join(dir, "doc.md") };
  editor.document.fileName = path.join(dir, "doc.md");

  try {
    const definition = harness.api.provideReferenceDefinition(
      editor.document,
      {
        line: 0,
        character: 12,
      },
    );

    assert.equal(definition.uri.fsPath, path.join(dir, "source.md"));
    assert.deepEqual({ ...definition.range.start }, { line: 1, character: 0 });
  } finally {
    fs.rmSync(dir, { force: true, recursive: true });
  }
});

// `<root>/x.md` and `<root>/sub/x.md`, with `<root>/sub/doc.md` referring to
// them; the harness workspace is a Git repository.
function refFixture(harness) {
  const root = harness.stateDir;
  fs.mkdirSync(path.join(root, "sub"));
  fs.writeFileSync(path.join(root, "x.md"), "root x\n");
  fs.writeFileSync(path.join(root, "sub", "x.md"), "sub x\n");
  return root;
}

function refDefinition(harness, docPath, ref) {
  const text = `<!-- ref: ${ref} -->\n`;
  const editor = harness.createEditor(text, { line: 0, character: 11 });
  editor.document.uri = { fsPath: docPath };
  editor.document.fileName = docPath;
  return harness.api.provideReferenceDefinition(editor.document, {
    line: 0,
    character: 11,
  });
}

async function refHover(harness, docPath, ref) {
  const text = `<!-- ref: ${ref} -->\n`;
  const editor = harness.createEditor(text, { line: 0, character: 11 });
  editor.document.uri = { fsPath: docPath };
  editor.document.fileName = docPath;
  const hover = await harness.api.provideReviewHover(editor.document, {
    line: 0,
    character: 11,
  });
  return hover?.contents.value;
}

test("resolves ref targets of a document in a Git subfolder", async () => {
  const harness = createHarness();
  const root = refFixture(harness);
  const doc = path.join(root, "sub", "doc.md");
  const cases = [
    ["x.md:1", path.join(root, "x.md")],
    ["./x.md:1", path.join(root, "sub", "x.md")],
    ["../x.md:1", path.join(root, "x.md")],
    ["sub/../x.md:1", path.join(root, "x.md")],
    [`${path.join(root, "x.md")}:1`, path.join(root, "x.md")],
    [".\\x.md:1", path.join(root, "sub", "x.md")],
    ["..\\x.md:1", path.join(root, "x.md")],
  ];

  for (const [ref, file] of cases) {
    assert.equal(refDefinition(harness, doc, ref).uri.fsPath, file, ref);
  }
  assert.equal(
    await refHover(harness, doc, "x.md:1"),
    "**x.md:1**\n\n> root x",
  );
});

test("resolves ref targets of a document outside the workspace", () => {
  const harness = createHarness();
  const root = refFixture(harness);
  const other = fs.mkdtempSync(path.join(os.tmpdir(), "dz-review-other-"));

  try {
    assert.equal(
      refDefinition(harness, path.join(other, "doc.md"), "x.md:1").uri.fsPath,
      path.join(root, "x.md"),
    );
    assert.equal(
      refDefinition(harness, path.join(other, "doc.md"), "./x.md:1").uri
        .fsPath,
      path.join(other, "x.md"),
    );
  } finally {
    fs.rmSync(other, { force: true, recursive: true });
  }
});

test("resolves a bare ref path against the folder outside Git", () => {
  const harness = createHarness();
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "dz-review-no-git-"));
  harness.setWorkspaceFolder(root);
  fs.mkdirSync(path.join(root, "sub"));

  try {
    assert.equal(
      refDefinition(harness, path.join(root, "sub", "doc.md"), "x.md:1").uri
        .fsPath,
      path.join(root, "sub", "x.md"),
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("resolves the ref targets of an untitled document", () => {
  const harness = createHarness();
  const root = refFixture(harness);

  assert.equal(
    refDefinition(harness, "Untitled-1", "x.md:1").uri.fsPath,
    path.join(root, "x.md"),
  );
});

test("resolves the ref targets of a Windows document path", () => {
  const harness = createHarness();
  const doc = "C:\\w\\sub\\doc.md";

  assert.equal(
    refDefinition(harness, doc, "./x.md:2").uri.fsPath,
    "C:/w/sub/x.md",
  );
  assert.equal(
    refDefinition(harness, doc, "../x.md:2").uri.fsPath,
    "C:/w/x.md",
  );
  assert.equal(refDefinition(harness, doc, "D:/y.md:2").uri.fsPath, "D:/y.md");
});

test("shows ref excerpts line by line on hover", async () => {
  const harness = createHarness();
  const root = refFixture(harness);
  const doc = path.join(root, "sub", "doc.md");
  fs.writeFileSync(path.join(root, "sub", "crlf.md"), "a\r\nb\r\nc\r\n");
  fs.writeFileSync(path.join(root, "sub", "cr.md"), "a\rb\rc\n");

  assert.equal(
    await refHover(harness, doc, "./crlf.md:1-2"),
    "**./crlf.md:1-2**\n\n> a\n> b",
  );
  assert.equal(
    await refHover(harness, doc, "./cr.md:1-2"),
    "**./cr.md:1-2**\n\n> a\n> b",
  );
  assert.equal(
    await refHover(harness, doc, "./x.md:2-5"),
    "**./x.md:2-5**\n\n> ",
  );
  assert.equal(await refHover(harness, doc, "./missing.md:1"), undefined);
  harness.setRefSnapshotLines(1);
  assert.equal(
    await refHover(harness, doc, "./crlf.md:1-3"),
    "**./crlf.md:1-3**\n\n> a\n> [ref snapshot truncated: 2 lines omitted]",
  );
});

test("cmd+enter expands a compact inline note and adds @me", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("foo {?? @agent note inline ??} baz", {
    line: 0,
    character: 8,
  });

  await harness.api.addHumanComment();

  assert.equal(
    editor.document.text,
    "foo {??\n@agent note inline\n@me \n??} baz",
  );
  assert.deepEqual(harness.executedCommands, []);
  assert.deepEqual(editor.selection.active, { line: 2, character: 4 });
});

test("cmd+enter expands a compact HTML note and adds @me", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("foo <!-- @agent note inline --> baz", {
    line: 0,
    character: 9,
  });

  await harness.api.addHumanComment();

  assert.equal(
    editor.document.text,
    "foo <!--\n@agent note inline\n@me \n--> baz",
  );
  assert.deepEqual(harness.executedCommands, []);
  assert.deepEqual(editor.selection.active, { line: 2, character: 4 });
});

test("cmd+alt+enter appends a quick reply inline in a compact inline note", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("foo {?? @agent note inline ??} baz", {
    line: 0,
    character: 8,
  });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "foo {?? @agent note inline @  ??} baz");
  assert.deepEqual(editor.selection.active, { line: 0, character: 29 });
});

test("cmd+alt+enter appends a quick reply inline in a compact HTML note", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("foo <!-- @agent note inline --> baz", {
    line: 0,
    character: 9,
  });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "foo <!-- @agent note inline @  --> baz");
  assert.deepEqual(editor.selection.active, { line: 0, character: 30 });
});

test("cmd+alt+enter reuses a trailing inline quick reply", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("{?? @agent note @  ??}", {
    line: 0,
    character: 5,
  });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "{?? @agent note @  ??}");
  assert.deepEqual(editor.selection.active, { line: 0, character: 19 });
});

test("addHumanOk only adds ok and removeHumanOk only removes ok", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("{?? @agent note ??}", {
    line: 0,
    character: 5,
  });

  await harness.api.addHumanOk();
  assert.match(
    editor.document.text,
    /^\{\?\? @agent note @me%[0-9A-Za-z]{8} ok \?\?\}$/,
  );

  await harness.api.addHumanOk();
  assert.match(
    editor.document.text,
    /^\{\?\? @agent note @me%[0-9A-Za-z]{8} ok \?\?\}$/,
  );

  await harness.api.removeHumanOk();
  assert.equal(editor.document.text, "{?? @agent note ??}");

  await harness.api.removeHumanOk();
  assert.equal(editor.document.text, "{?? @agent note ??}");
});

test("cmd+ctrl+alt+enter adds mode-aware ok replies", async () => {
  const editHarness = createHarness();
  editHarness.setTimestampFormat("compact");
  const editEditor = editHarness.createEditor("{?? @agent note ??}", {
    line: 0,
    character: 5,
  });

  await editHarness.api.enterEditMode();
  await editHarness.api.addHumanOk();

  assert.match(
    editEditor.document.text,
    /^\{\?\? @agent note @me%[0-9A-Za-z]{8} ok \?\?\}$/,
  );

  const batchHarness = createHarness();
  batchHarness.setTimestampFormat("compact");
  const batchEditor = batchHarness.createEditor("{?? @agent note ??}", {
    line: 0,
    character: 5,
  });

  await batchHarness.api.enterBatchMode();
  await batchHarness.api.addHumanOk();

  assert.match(
    batchEditor.document.text,
    /^\{\?\? @agent note @me%[0-9A-Za-z]{8} ok \?\?\}$/,
  );

  const liveHarness = createHarness();
  liveHarness.setTimestampFormat("compact");
  const liveEditor = liveHarness.createEditor("{?? @agent note ??}", {
    line: 0,
    character: 5,
  });

  await liveHarness.api.enterLiveMode();
  await liveHarness.api.addHumanOk();

  assert.equal(liveEditor.document.text, "{?? @agent note @ ok ??}");
});

test("addHumanOk recognizes timestamped quick ok replies", async () => {
  const timestamp = "2026-06-16T17:35:35+02:00";
  const cases = [
    [
      `{?? @agent note @%${timestamp} ok ??}`,
      "{?? @agent note ??}",
    ],
    [
      `<!--\n@agent note\n@%${timestamp} ok\n-->`,
      "<!--\n@agent note\n-->",
    ],
  ];

  for (const [text, expectedAfterRemoval] of cases) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 5 });

    await harness.api.addHumanOk();
    assert.equal(editor.document.text, text);

    await harness.api.removeHumanOk();
    assert.equal(editor.document.text, expectedAfterRemoval);
  }
});

test("addHumanOk fills a trailing empty human reply", async () => {
  const cases = [
    ["{?? @agent note @  ??}", "{?? @agent note @ ok ??}"],
    ["{?? @agent note @me  ??}", "{?? @agent note @me ok ??}"],
    ["<!--\n@agent note\n@ \n-->", "<!--\n@agent note\n@ ok\n-->"],
    ["<!--\n@agent note\n@me \n-->", "<!--\n@agent note\n@me ok\n-->"],
  ];

  for (const [text, expected] of cases) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 5 });

    await harness.api.addHumanOk();

    assert.equal(editor.document.text, expected);
  }
});

test("compact inline notes in list items keep inline quick replies", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("- B {?? @agent note ??}", {
    line: 0,
    character: 8,
  });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "- B {?? @agent note @  ??}");
  assert.deepEqual(editor.selection.active, { line: 0, character: 22 });
});

test("cmd+alt+enter appends a quick reply after a trailing @me ok line", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent note\n@me ok\n-->", {
    line: 3,
    character: 0,
  });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "<!--\n@agent note\n@me ok\n@ \n-->");
  assert.deepEqual(editor.selection.active, { line: 3, character: 2 });
});

test("cmd+alt+enter preserves colonless @me ok lines and appends a quick reply", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent note\n@me ok\n-->", {
    line: 3,
    character: 0,
  });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "<!--\n@agent note\n@me ok\n@ \n-->");
  assert.deepEqual(editor.selection.active, { line: 3, character: 2 });
});

test("cmd+alt+enter adds a quick reply when the conversation does not end with ok", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent note\n@me question\n-->", {
    line: 3,
    character: 0,
  });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(
    editor.document.text,
    "<!--\n@agent note\n@me question\n@ \n-->",
  );
  assert.deepEqual(editor.selection.active, { line: 3, character: 2 });
});

test("cmd+alt+enter reuses a trailing multiline quick reply", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent note\n@ \n-->", {
    line: 3,
    character: 0,
  });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "<!--\n@agent note\n@ \n-->");
  assert.deepEqual(editor.selection.active, { line: 2, character: 2 });
});

test("cmd+enter delegates to native newline away from the end of a conversation", async () => {
  const harness = createHarness();
  harness.createEditor("<!--\n@agent note\n@me question\n-->", {
    line: 1,
    character: 0,
  });

  await harness.api.addHumanComment();

  assert.deepEqual(harness.executedCommands, ["editor.action.insertLineAfter"]);
});

test("cmd+enter inserts @me on the close marker line", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent note\n-->", {
    line: 2,
    character: 0,
  });

  await harness.api.addHumanComment();

  assert.equal(editor.document.text, "<!--\n@agent note\n@me \n-->");
  assert.deepEqual(harness.executedCommands, []);
});

test("cmd+enter inserts @me from the @agent line of a simple HTML conversation", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent note isolée\n-->", {
    line: 1,
    character: 0,
  });

  await harness.api.addHumanComment();

  assert.equal(editor.document.text, "<!--\n@agent note isolée\n@me \n-->");
  assert.deepEqual(harness.executedCommands, []);
  assert.deepEqual(editor.selection.active, { line: 2, character: 4 });
});

test("cmd+enter inserts @me after the last message before the close marker", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "- B {??\n  @agent note custom sur un élément d'une liste\n  @me réponse humaine\n  ??}",
    { line: 2, character: 2 },
  );

  await harness.api.addHumanComment();

  assert.equal(
    editor.document.text,
    "- B {??\n  @agent note custom sur un élément d'une liste\n  @me réponse humaine\n  @me \n  ??}",
  );
  assert.deepEqual(harness.executedCommands, []);
  assert.deepEqual(editor.selection.active, { line: 3, character: 6 });
});

test("cmd+enter inserts @me after a colonless last message at line end", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "<!--\n@agent note sans deux-points\n-->",
    { line: 1, character: "@agent note sans deux-points".length },
  );

  await harness.api.addHumanComment();

  assert.equal(
    editor.document.text,
    "<!--\n@agent note sans deux-points\n@me \n-->",
  );
  assert.deepEqual(harness.executedCommands, []);
  assert.deepEqual(editor.selection.active, { line: 2, character: 4 });
});

test("cmd+enter inserts @me after the last content line of a multiline message", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "<!--\n@agent note sur plusieurs lignes\nsuite de la note\n-->",
    { line: 2, character: "suite de la note".length },
  );

  await harness.api.addHumanComment();

  assert.equal(
    editor.document.text,
    "<!--\n@agent note sur plusieurs lignes\nsuite de la note\n@me \n-->",
  );
  assert.deepEqual(harness.executedCommands, []);
  assert.deepEqual(editor.selection.active, { line: 3, character: 4 });
});

test("cmd+alt+enter creates a compact HTML quick note at the end of the line", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("foo", { line: 0, character: 1 });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "foo <!-- @  -->");
  assert.deepEqual(editor.selection.active, { line: 0, character: 11 });
});

test("cmd+alt+enter uses @me and the configured timestamp format in edit mode", async () => {
  const harness = createHarness({ now: NOW });
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor("foo", { line: 0, character: 1 });

  await harness.api.approveAgentMessage();

  const ts = stampAt(harness, "compact");
  assert.equal(editor.document.text, `foo <!-- @me%${ts}  -->`);
  assert.deepEqual(editor.selection.active, {
    line: 0,
    character: `foo <!-- @me%${ts} `.length,
  });
});

test("timestampFormat none keeps workshop quick notes timestamp-free", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("none");
  const editor = harness.createEditor("foo", { line: 0, character: 1 });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "foo <!-- @  -->");
});

test("cmd+alt+shift+enter creates a multiline HTML quick note at the end of the line", async () => {
  const harness = createHarness();
  harness.setCommentSyntax("custom");
  const editor = harness.createEditor("foo", { line: 0, character: 1 });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "foo <!--\n@ \n-->");
  assert.deepEqual(editor.selection.active, { line: 1, character: 2 });
});

test("cmd+alt+shift+enter creates a multiline HTML quick note for selected text", async () => {
  const harness = createHarness();
  harness.setCommentSyntax("custom");
  const editor = harness.createEditor(
    "foo bar baz",
    { line: 0, character: 4 },
    { line: 0, character: 7 },
  );

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "foo {==bar==}<!--\n@ \n--> baz");
  assert.deepEqual(editor.selection.active, { line: 1, character: 2 });
});

test("cmd+alt+shift+enter creates an indented multiline quick note in list items", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("- item", { line: 0, character: 6 });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "- item <!--\n  @ \n  -->");
  assert.deepEqual(editor.selection.active, { line: 1, character: 4 });
});

test("expanding a conversation drops the continuation between its messages", async () => {
  // Each message gets its own line: a `\` left at the end of the first
  // one would continue it into the next.
  const harness = createHarness();
  const editor = harness.createEditor("<!-- @agent q \\\n  @me a -->", {
    line: 0,
    character: 0,
  });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "<!--\n@agent q\n@me a\n-->");
});

test("cmd+alt+k o compact custom ok notes are inserted without a leading space", async () => {
  const harness = createHarness({ now: NOW });
  harness.setCommentSyntax("custom");
  const editor = harness.createEditor("{++foo++}", { line: 0, character: 5 });

  await harness.api.addHumanOk();

  const ts = stampAt(harness, "compact");
  assert.equal(editor.document.text, `{++foo++}{?? @me%${ts} ok ??}`);
  assert.deepEqual(editor.selection.active, {
    line: 0,
    character: `{++foo++}{?? @me%${ts} ok`.length,
  });
});

test("discussion shortcut always creates a custom note", async () => {
  const harness = createHarness();
  harness.setCommentSyntax("html");
  const editor = harness.createEditor("{++foo++}", { line: 0, character: 5 });

  await harness.api.createCompactCriticMarkupReviewNote();

  assert.equal(editor.document.text, "{++foo++}{?? @me  ??}");
});

test("discussion shortcut uses the configured timestamp format", async () => {
  const harness = createHarness({ now: NOW });
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor("{++foo++}", { line: 0, character: 5 });

  await harness.api.createCompactCriticMarkupReviewNote();

  assert.equal(
    editor.document.text,
    `{++foo++}{?? @me%${stampAt(harness, "compact")}  ??}`,
  );
});

test("timestampFormat none keeps discussion shortcut timestamp-free", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("none");
  const editor = harness.createEditor("{++foo++}", { line: 0, character: 5 });

  await harness.api.createCompactCriticMarkupReviewNote();

  assert.equal(editor.document.text, "{++foo++}{?? @me  ??}");
});

test("wraps selections with custom review annotations", async () => {
  const cases = [
    ["addition", "{++foo++}", { line: 0, character: 6 }],
    ["deletion", "{--foo--}", { line: 0, character: 6 }],
    ["highlight", "{==foo==}", { line: 0, character: 6 }],
    ["comment", "{>>foo<<}", { line: 0, character: 6 }],
    ["substitution", "{~~foo~>~~}", { line: 0, character: 8 }],
  ];

  for (const [kind, expectedText, expectedCursor] of cases) {
    const harness = createHarness();
    const editor = harness.createEditor("foo", { line: 0, character: 0 }, {
      line: 0,
      character: 3,
    });

    await harness.api.wrapCriticMarkupAnnotation(kind);

    assert.equal(editor.document.text, expectedText);
    assert.deepEqual(editor.selection.active, expectedCursor);
  }
});

test("wraps selections with timestamped custom review annotations when configured", async () => {
  const cases = [
    ["addition", "{++%TS|foo++}", "{++%TS|foo"],
    ["deletion", "{--%TS|foo--}", "{--%TS|foo"],
    ["highlight", "{==%TS|foo==}", "{==%TS|foo"],
    ["comment", "{>>%TS|foo<<}", "{>>%TS|foo"],
    ["substitution", "{~~%TS|foo~>~~}", "{~~%TS|foo~>"],
  ];

  for (const [kind, expectedText, beforeCursor] of cases) {
    const harness = createHarness({ now: NOW });
    harness.setTimestampFormat("hangul");
    const editor = harness.createEditor("foo", { line: 0, character: 0 }, {
      line: 0,
      character: 3,
    });

    await harness.api.wrapCriticMarkupAnnotation(kind);

    const ts = stampAt(harness, "hangul");
    assert.equal(editor.document.text, expectedText.replace("TS", ts));
    assert.deepEqual(editor.selection.active, {
      line: 0,
      character: beforeCursor.replace("TS", ts).length,
    });
  }
});

test("adds a timestamp to the current review annotation", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor("{++foo++}", { line: 0, character: 5 });

  await harness.api.addTimestampToCurrentReviewElement();

  assert.match(editor.document.text, /^\{\+\+%[0-9A-Za-z]{8}\|foo\+\+\}$/);
});

test("adds a timestamp to the current conversation message", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor("<!-- @agent note @me ok -->", {
    line: 0,
    character: 16,
  });

  await harness.api.addTimestampToCurrentReviewElement();

  assert.match(
    editor.document.text,
    /^<!-- @agent%[0-9A-Za-z]{8} note @me ok -->$/,
  );
});

test("add timestamp keeps a colon after a marker in the body", async () => {
  // `@agent:` is not a marker any more (decided 2026-11-27): a colon after
  // the marker's blank is message text, as in the core.
  const harness = createHarness();
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor("<!-- @agent : note @me: x -->", {
    line: 0,
    character: 16,
  });

  await harness.api.addTimestampToCurrentReviewElement();

  assert.match(
    editor.document.text,
    /^<!-- @agent%[0-9A-Za-z]{8} : note @me: x -->$/,
  );
});

test("add timestamp command does not duplicate existing timestamp metadata", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor("{++%1WzvP91W|foo++}", {
    line: 0,
    character: 8,
  });

  await harness.api.addTimestampToCurrentReviewElement();

  assert.equal(editor.document.text, "{++%1WzvP91W|foo++}");
});

test("explicit add timestamp command uses compact timestamps when automatic timestamps are disabled", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("none");
  const editor = harness.createEditor("{==foo==}", { line: 0, character: 5 });

  await harness.api.addTimestampToCurrentReviewElement();

  assert.match(editor.document.text, /^\{==%[0-9A-Za-z]{8}\|foo==\}$/);
});

test("converts all timestamps in the active editor to the configured format", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("iso");
  const editor = harness.createEditor(
    "{++%1WzvP91W|foo++}\n<!-- @agent%1WzvP91W note -->",
    { line: 0, character: 0 },
  );

  await harness.api.convertTimestampsInActiveEditor();

  assert.equal(
    editor.document.text,
    "{++%2026-06-16T17:35:35+02:00|foo++}\n<!-- @agent%2026-06-16T17:35:35+02:00 note -->",
  );
});

test("converts only the timestamps the core reads, as the core does", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("iso");
  const text =
    "<!-- @agent%1VB66I0Y q\n@me%\uac1a\ub6ad\uc500\uac3c a\n@me b -->\n" +
    "{++%2026-01-01T03:00:00+03:00|x++} {--y--}\n" +
    "50%discount, see https://example.com/a%20bcdefgh\n";
  const editor = harness.createEditor(text, { line: 0, character: 0 });

  await harness.api.convertTimestampsInActiveEditor();

  const iso = "2026-01-01T01:00:00+01:00";
  assert.equal(
    editor.document.text,
    `<!-- @agent%${iso} q\n@me%${iso} a\n@me b -->\n` +
      "{++%2026-01-01T03:00:00+03:00|x++} {--y--}\n" +
      "50%discount, see https://example.com/a%20bcdefgh\n",
  );
  assert.equal(
    editor.document.text,
    harness.api.critique.convertTimestamps(text, "iso"),
  );
});

test("converting timestamps replaces only their values", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("iso");
  const editor = harness.createEditor(
    "a\n<!-- @agent%1VB66I0Y q @me%1VB66I0Y ok -->\n{++%1VB66I0Y|x++}\n",
    { line: 1, character: 5 },
  );

  await harness.api.convertTimestampsInActiveEditor();

  assert.deepEqual(editor.replacedTexts, [
    "1VB66I0Y",
    "1VB66I0Y",
    "1VB66I0Y",
  ]);
  assert.match(editor.document.text, /@me%2026-[^ ]+ ok -->\n\{\+\+%2026-/);
});

test("wraps empty selections with custom review annotations and places the cursor inside", async () => {
  const cases = [
    ["addition", "{++++}", { line: 0, character: 3 }],
    ["deletion", "{----}", { line: 0, character: 3 }],
    ["highlight", "{====}", { line: 0, character: 3 }],
    ["comment", "{>><<}", { line: 0, character: 3 }],
    ["substitution", "{~~~>~~}", { line: 0, character: 3 }],
  ];

  for (const [kind, expectedText, expectedCursor] of cases) {
    const harness = createHarness();
    const editor = harness.createEditor("", { line: 0, character: 0 });

    await harness.api.wrapCriticMarkupAnnotation(kind);

    assert.equal(editor.document.text, expectedText);
    assert.deepEqual(editor.selection.active, expectedCursor);
  }
});

test("cancels custom review annotations", async () => {
  const cases = [
    ["{++bla++}", ""],
    ["{++%1WzvP91W|bla++}", ""],
    ["{--bla--}", "bla"],
    ["{--%2026-06-16T17:35:35+0200|bla--}", "bla"],
    ["{==bla==}", "bla"],
    ["{==%1WzvP91W|bla==}", "bla"],
    ["{>>bla<<}", ""],
    ["{>>%1WzvP91W|bla<<}", ""],
    ["{~~foo~>bar~~}", "foo"],
    ["{~~%1WzvP91W|foo~>bar~~}", "foo"],
    ["{??bla??}", ""],
    ["<!-- @me bla -->", ""],
    ["<!--\n@agent bla\n-->", ""],
  ];

  for (const [text, expected] of cases) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 4 });

    await harness.api.cancelCriticMarkupAnnotation();

    assert.equal(editor.document.text, expected);
  }
});

test("cancel ignores plain HTML comments without review roles", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("<!-- plain note -->", {
    line: 0,
    character: 5,
  });

  await harness.api.cancelCriticMarkupAnnotation();

  assert.equal(editor.document.text, "<!-- plain note -->");
});

test("resolution ignores review syntax in Markdown code", async () => {
  for (const text of ["`{++b++}`", "```\n{--b--}\n```"]) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 4 });

    await harness.api.applyCriticMarkupAnnotation();

    assert.equal(editor.document.text, text);
    assert.deepEqual(harness.informationMessages, [
      "No review annotation at cursor.",
    ]);
  }
});

test("resolution inside a conversation resolves the conversation", async () => {
  // A block quoted in a conversation is conversation text, not an item
  // (D13): the conversation goes, as the panel lists it.
  const harness = createHarness();
  const editor = harness.createEditor(
    "a\n<!--\n@agent see {>> inner <<}\n-->\nb",
    { line: 2, character: 14 },
  );

  await harness.api.cancelCriticMarkupAnnotation();

  assert.equal(editor.document.text, "a\n\nb");
});

test("apply places the cursor after the accepted text", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("😀 {++é𝄞++} z", {
    line: 0,
    character: 5,
  });

  await harness.api.applyCriticMarkupAnnotation();

  assert.equal(editor.document.text, "😀 é𝄞 z");
  assert.deepEqual(editor.selection.active, { line: 0, character: 6 });
});

test("applies custom review annotations", async () => {
  const cases = [
    ["{++bla++}", "bla"],
    ["{++%1WzvP91W|bla++}", "bla"],
    ["{--bla--}", ""],
    ["{--%1WzvP91W|bla--}", ""],
    ["{==bla==}", "bla"],
    ["{==%2026-06-16T17:35:35+0200|bla==}", "bla"],
    ["{>>bla<<}", ""],
    ["{>>%1WzvP91W|bla<<}", ""],
    ["{~~foo~>bar~~}", "bar"],
    ["{~~%1WzvP91W|foo~>bar~~}", "bar"],
    ["{??bla??}", ""],
  ];

  for (const [text, expected] of cases) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 4 });

    await harness.api.applyCriticMarkupAnnotation();

    assert.equal(editor.document.text, expected);
  }
});

test("cmd+alt+shift+enter compacts a one-message multiline conversation", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("{??\n@agent note\n??}", {
    line: 1,
    character: 0,
  });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "{?? @agent note ??}");
});

test("cmd+alt+shift+enter expands a one-message compact conversation", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("{?? @agent note ??}", {
    line: 0,
    character: 5,
  });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "{??\n@agent note\n??}");
  assert.deepEqual(editor.selection.active, { line: 1, character: 11 });
});

test("cmd+alt+shift+enter preserves inline continuation lines while toggling", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("<!-- @ Bla\n  - Bla -->", {
    line: 0,
    character: 5,
  });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "<!--\n@ Bla\n  - Bla\n-->");

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "<!-- @ Bla\n  - Bla -->");
});

test("cmd+alt+shift+enter expands a multi-message compact conversation", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("{?? @agent note @me question ??}", {
    line: 0,
    character: 5,
  });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "{??\n@agent note\n@me question\n??}");
  assert.deepEqual(editor.selection.active, { line: 2, character: 12 });
});

test("cmd+alt+shift+enter compacts a multi-message multiline conversation", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("{??\n@agent note\n@me question\n??}", {
    line: 1,
    character: 0,
  });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "{?? @agent note @me question ??}");
});

test("cmd+alt+shift+enter compacts continuation lines without flattening them", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "{??\n@agent note\nsuite de la note\n@me question\n??}",
    { line: 1, character: 0 },
  );

  await harness.api.createCompactReviewNote();

  assert.equal(
    editor.document.text,
    "{?? @agent note\nsuite de la note @me question ??}",
  );
});

test("cmd+alt+enter appends a quick reply inline in a compact conversation", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("{?? @agent note ??}", {
    line: 0,
    character: 5,
  });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "{?? @agent note @  ??}");
  assert.deepEqual(editor.selection.active, { line: 0, character: 18 });
});

test("cmd+alt+enter appends a timestamped @me reply in edit mode", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor("{?? @agent note ??}", {
    line: 0,
    character: 5,
  });

  await harness.api.enterEditMode();
  await harness.api.approveAgentMessage();

  assert.match(
    editor.document.text,
    /^\{\?\? @agent note @me%[0-9A-Za-z]{8}  \?\?\}$/,
  );
  assert.deepEqual(editor.selection.active, { line: 0, character: 29 });
});

test("cmd+alt+enter appends a timestamped @me reply and leaves batch mode", async () => {
  const harness = createHarness();
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor("{?? @agent note ??}", {
    line: 0,
    character: 5,
  });

  await harness.api.enterBatchMode();
  harness.executedCommandCalls.length = 0;
  await harness.api.approveAgentMessage();

  assert.match(
    editor.document.text,
    /^\{\?\? @agent note @me%[0-9A-Za-z]{8}  \?\?\}$/,
  );
  assert.deepEqual(editor.selection.active, { line: 0, character: 29 });
  assert.deepEqual(harness.executedCommandCalls, [
    ["setContext", "dzMdReview.mode", "edit"],
    ["setContext", "dzMdReview.inBatchMode", false],
  ]);
});

test("cmd+alt+enter preserves a trailing inline ok reply and appends a quick reply", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("{?? @agent note @me ok ??}", {
    line: 0,
    character: 5,
  });

  await harness.api.enterLiveMode();
  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "{?? @agent note @me ok @  ??}");
  assert.deepEqual(editor.selection.active, { line: 0, character: 25 });
});

test("moves between custom review annotations and review conversations", () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "intro\n{++add++}\ntext\n{?? @me discuss ??}\ntext\n{~~old~>new~~}\ntext\n<!-- @me html -->",
    { line: 0, character: 0 },
  );

  harness.api.moveToReviewBlock("next");
  assert.deepEqual(editor.selection.active, { line: 1, character: 0 });

  harness.api.moveToReviewBlock("next");
  assert.deepEqual(editor.selection.active, { line: 3, character: 0 });

  harness.api.moveToReviewBlock("next");
  assert.deepEqual(editor.selection.active, { line: 5, character: 0 });

  harness.api.moveToReviewBlock("next");
  assert.deepEqual(editor.selection.active, { line: 7, character: 0 });

  harness.api.moveToReviewBlock("previous");
  assert.deepEqual(editor.selection.active, { line: 5, character: 0 });
});

test("moves between pending conversations", () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    [
      "intro",
      "<!-- @agent open -->",
      "<!-- @agent handled @me answer -->",
      "<!-- @agent wip @me -->",
      "<!-- @agent resolved @me ok -->",
      "",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.moveToConversation("next", "pending");
  assert.deepEqual(editor.selection.active, { line: 1, character: 0 });

  harness.api.moveToConversation("next", "pending");
  assert.deepEqual(editor.selection.active, { line: 3, character: 0 });

  harness.api.moveToConversation("previous", "pending");
  assert.deepEqual(editor.selection.active, { line: 1, character: 0 });
});

test("classifies conversation statuses in extension code", () => {
  const harness = createHarness();
  const statusOf = (text) =>
    harness.api.critique.layout(text).conversations[0].state;

  assert.equal(statusOf("<!-- @agent note -->"), "open");
  assert.equal(statusOf("<!-- @agent note @me -->"), "wip");
  assert.equal(statusOf("<!-- @agent note @ -->"), "wip");
  assert.equal(statusOf("<!-- @agent note @me answer -->"), "handled");
  assert.equal(statusOf("<!-- @agent note @me ok -->"), "resolved");
});

test("brace-percent blocks are not treated as review conversations", () => {
  const harness = createHarness();

  assert.equal(
    harness.api.critique.conversationAt("{%% @agent note %%}", 4),
    null,
  );
});

test("navigation stops where the review panel lists items (D11, D13)", () => {
  const harness = createHarness();
  // A block quoted in a conversation is conversation text; code holds no
  // conversation, a marker glued to the opener makes one (2026-12-15).
  const editor = harness.createEditor(
    [
      "intro",
      "<!--",
      "@agent see {>> inner <<}",
      "-->",
      "`<!-- @agent code -->` <!--@me glued -->",
      "{++add++}",
      "<!-- @agent last -->",
    ].join("\n"),
    { line: 0, character: 0 },
  );

  harness.api.moveToReviewBlock("next");
  assert.deepEqual(editor.selection.active, { line: 1, character: 0 });
  harness.api.moveToReviewBlock("next");
  assert.deepEqual(editor.selection.active, { line: 4, character: 23 });
  harness.api.moveToReviewBlock("next");
  assert.deepEqual(editor.selection.active, { line: 5, character: 0 });
  harness.api.moveToReviewBlock("next");
  assert.deepEqual(editor.selection.active, { line: 6, character: 0 });

  harness.api.moveToConversation("previous");
  assert.deepEqual(editor.selection.active, { line: 4, character: 23 });
  harness.api.moveToConversation("previous");
  assert.deepEqual(editor.selection.active, { line: 1, character: 0 });
  harness.api.moveToConversation("next", "pending");
  assert.deepEqual(editor.selection.active, { line: 6, character: 0 });
});

test("conversation commands ignore review syntax in code", async () => {
  const text = "`<!-- @me ok -->`";
  const harness = createHarness();
  const editor = harness.createEditor(text, { line: 0, character: 6 });

  await harness.api.removeHumanOk();

  assert.equal(editor.document.text, text);
});

test("a marker glued to the opener is a marker", async () => {
  // Decided 2026-12-15 (Etienne), symmetric with the closer: `<!--@me x`
  // reads as `<!-- @me x` (it was text, D11).
  for (
    const [text, command, expected] of [
      ["<!--@me ok -->", "removeHumanOk", "<!-- -->"],
      ["<!--@me x -->", "applyCriticMarkupAnnotation", ""],
    ]
  ) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 6 });

    await harness.api[command]();

    assert.equal(editor.document.text, expected, text);
  }
  const harness = createHarness();
  const shown = decorated(harness, "<!--@me x -->");
  assert.deepEqual([shown.me, shown.handled, shown.delimiter], [
    ["@me"],
    ["@me x "],
    ["<!--", "-->"],
  ]);
});

test("conversation commands at a boundary act on the conversation starting there", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "<!-- @agent a @me ok --><!-- @agent b @me ok -->",
    { line: 0, character: 24 },
  );

  await harness.api.removeHumanOk();

  assert.equal(
    editor.document.text,
    "<!-- @agent a @me ok --><!-- @agent b -->",
  );
});

// Text under each decoration of `text`, by decoration name (plain arrays:
// the ones built in the vm context fail strict deepEqual).
function decorated(harness, text) {
  return Object.fromEntries(
    Object.entries(harness.api.getConversationDecorations(text)).map((
      [name, spans],
    ) => [name, Array.from(spans, ({ start, end }) => text.slice(start, end))]),
  );
}

test("conversation content decorations exclude marker-only delimiter lines", () => {
  const harness = createHarness();

  assert.deepEqual(
    decorated(harness, "foo {==bar==}{??\n@me note\n??} baz").handled,
    ["@me note\n"],
  );
});

test("compact conversation decorations exclude markers after highlighted selections", () => {
  const harness = createHarness();

  for (
    const text of [
      "foo {==bar==}<!-- @me note --> baz",
      "foo {==bar==}{?? @me note ??} baz",
    ]
  ) {
    assert.deepEqual(decorated(harness, text).handled, ["@me note "]);
  }
});

test("content decorations follow the conversation state", () => {
  const harness = createHarness();
  const text = [
    "<!-- @agent open -->",
    "<!-- @agent q @me -->",
    "<!-- @agent q @me a -->",
    "<!-- @agent q @me ok -->",
  ].join("\n");
  const got = decorated(harness, text);

  assert.deepEqual(
    [got.open, got.wip, got.handled, got.resolved],
    [["@agent open "], ["@agent q @me "], ["@agent q @me a "], [
      "@agent q @me ok ",
    ]],
  );
  assert.deepEqual(got.gutter, ["", "", "", ""]);
  assert.deepEqual(
    Array.from(
      harness.api.getConversationDecorations(text).gutter,
      ({ start }) => positionAt(text, start).line,
    ),
    [0, 1, 2, 3],
  );
});

test("marker decorations target only review delimiters", () => {
  const harness = createHarness();

  for (
    const text of [
      "foo {==bar==}<!-- @me note --> baz",
      "- Bla {??\n  @agent note\n  ??}",
    ]
  ) {
    assert.deepEqual(
      decorated(harness, text).delimiter,
      text.includes("<!--") ? ["<!--", "-->"] : ["{??", "??}"],
    );
  }
});

test("role decorations only cover role markers in multiline and compact list conversations", () => {
  const harness = createHarness();

  for (
    const [text, agent, me, quick] of [
      ["- Bla <!--\n  @agent Bla\n  @ Bla\n  -->", ["@agent"], [], ["@"]],
      ["- Bla <!-- @agent Bla -->", ["@agent"], [], []],
      ["- Bla {??\n  @agent Bla\n  @me Bla\n  ??}", ["@agent"], ["@me"], []],
      ["- Bla {?? @agent Bla ??}", ["@agent"], [], []],
      ["- Bla {?? @agent Bla @me Bla ??}", ["@agent"], ["@me"], []],
    ]
  ) {
    const got = decorated(harness, text);
    assert.deepEqual([got.agent, got.me, got.quick], [agent, me, quick], text);
  }
});

test("timestamps get their own decoration, apart from the role", () => {
  const harness = createHarness();
  const got = decorated(
    harness,
    "<!-- @agent%1VB66I0Y q\n@me%갚뚭씀갼 a\n@ b -->",
  );

  assert.deepEqual(
    [got.agent, got.me, got.quick, got.timestamp],
    [["@agent"], ["@me"], ["@"], ["%1VB66I0Y", "%갚뚭씀갼"]],
  );
});

test("annotation timestamps get the timestamp decoration", () => {
  // Not dimmed before step 11: only those of the messages were.
  const harness = createHarness();
  const got = decorated(
    harness,
    "😀 {++%1VB66I0Y|a++} <!-- @me%갚뚭씀갼 b --> {==c==}{>>%2026-01-01T00:00:00Z|d<<} `{++%1VB66I0Y|e++}`",
  );

  assert.deepEqual(got.timestamp, [
    "%1VB66I0Y",
    "%갚뚭씀갼",
    "%2026-01-01T00:00:00Z",
  ]);
  assert.deepEqual(got.gutter, [""]);
});

test("ok decorations only cover the ok that resolves the conversation", () => {
  const harness = createHarness();

  for (
    const [text, expected] of [
      ["<!--\n@ ok\n@me ok\n@me OK\n@me not ok\n@agent ok\n-->", []],
      ["<!--\n@agent q\n@me ok\n@agent r\n@me OK\n-->", ["OK"]],
      ["{?? @agent note @ ok ??}", ["ok"]],
    ]
  ) {
    assert.deepEqual(decorated(harness, text).ok, expected, text);
  }
});

test("decorations follow the core reading of blocks (D11, D12)", () => {
  const harness = createHarness();

  assert.deepEqual(
    Object.values(decorated(harness, "<!--@mention x --> <!-- \\@me y -->"))
      .flat(),
    [],
  );
  assert.deepEqual(decorated(harness, "{?? @me a ?} b ??}").handled, [
    "@me a ?} b ",
  ]);
});

test("decorations are set on the editor with a discreet timestamp style", () => {
  const harness = createHarness();
  const text = "intro\n<!-- @agent%1VB66I0Y q @me ok -->\n";
  const editor = harness.createEditor(text, { line: 0, character: 0 });

  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });

  const byStyle = (match) => {
    const ranges = [...editor.decorations].find(([type]) =>
      Object.entries(match).every(([key, value]) => type.options[key] === value)
    )?.[1];
    return ranges &&
      Array.from(ranges, (range) =>
        range.start.line === range.end.line &&
          range.start.character === range.end.character
          ? `gutter ${range.start.line}`
          : text.slice(offsetAt(text, range.start), offsetAt(text, range.end)));
  };
  assert.deepEqual(byStyle({ opacity: "0.6" }), ["%1VB66I0Y"]);
  assert.deepEqual(byStyle({ gutterIconSize: "contain" }), ["gutter 1"]);
  assert.deepEqual(byStyle({ fontWeight: "bold", color: undefined }), ["ok"]);
});

// Diagnostics `harness` shows for `document`, as plain data.
function shownDiagnostics(harness, document) {
  const [collection] = harness.diagnosticCollections;
  const shown = collection.entries.get(document.uri);
  return shown && plain(shown.map((d) => ({
    text: document.text.slice(
      document.offsetAt(d.range.start),
      document.offsetAt(d.range.end),
    ),
    message: d.message,
    severity: d.severity,
    source: d.source,
    code: d.code,
  })));
}

const plain = (value) => JSON.parse(JSON.stringify(value));

test("diagnostics show the review-syntax check of open Markdown documents", () => {
  const harness = createHarness();
  const { document } = harness.createEditor("é x -->\n<!-- @agent q\n", {
    line: 0,
    character: 0,
  });
  harness.workspace.textDocuments.push(document);
  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });

  assert.equal(harness.diagnosticCollections.length, 1);
  assert.equal(harness.diagnosticCollections[0].name, "critique");
  assert.deepEqual(shownDiagnostics(harness, document), [
    {
      text: "-->",
      message: "`-->` closes no block; escape it as `--\\>` if it is text",
      severity: 1,
      source: "critique",
      code: "dangling-closer",
    },
    {
      text: "<!--",
      message:
        "`<!--` is never closed by `-->`: what follows is no review item",
      severity: 0,
      source: "critique",
      code: "unclosed-block",
    },
  ]);
});

test("diagnostics refresh at once on open, after a pause in edits, and clear on close", () => {
  const harness = createHarness();
  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const { document } = harness.createEditor("<!-- @agent q -->\n", {
    line: 0,
    character: 0,
  });

  harness.fireDocumentOpen(document);
  assert.deepEqual(shownDiagnostics(harness, document), []);

  document.text += "x -->\n";
  harness.fireDocumentChange(document);
  document.text += "y -->\n";
  harness.fireDocumentChange(document);
  assert.deepEqual(shownDiagnostics(harness, document), []);
  harness.timers.runAll();
  assert.deepEqual(
    shownDiagnostics(harness, document).map((d) => d.code),
    ["dangling-closer", "dangling-closer"],
  );

  document.text += "z -->\n";
  harness.fireDocumentChange(document);
  harness.fireDocumentClose(document);
  assert.equal(shownDiagnostics(harness, document), undefined);
  harness.timers.runAll();
  assert.equal(shownDiagnostics(harness, document), undefined);
});

test("diagnostics leave other languages alone", () => {
  const harness = createHarness();
  harness.api.activate({ subscriptions: [], extensionUri: "extension-uri" });
  const { document } = harness.createEditor("x -->\n", {
    line: 0,
    character: 0,
  });
  document.languageId = "plaintext";

  harness.fireDocumentOpen(document);
  harness.fireDocumentChange(document);
  harness.timers.runAll();

  assert.equal(shownDiagnostics(harness, document), undefined);
});

// Plan step 0 (docs/plans/2026-11-26-vscode-edit-logic-to-core.md, written
// after step 8): the behaviour of HEAD for the differences D2-D14 that the
// later steps change, so each change shows as a diff of these tests.

test("deleteConversation deletes the conversation at the cursor", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("# Draft\n<!--\n@agent q\n-->\nAfter", {
    line: 2,
    character: 2,
  });

  await harness.api.deleteConversation();

  assert.equal(editor.document.text, "# Draft\nAfter");
});

test("deleteConversation says so when no conversation holds the cursor", async () => {
  const harness = createHarness();
  const text = "a {++b++} <!-- c -->";
  const editor = harness.createEditor(text, { line: 0, character: 4 });

  await harness.api.deleteConversation();

  assert.equal(editor.document.text, text);
  assert.deepEqual(harness.informationMessages, [
    "No Markdown review conversation at cursor.",
  ]);
});

// D7: the command and the panel delete through the core (step 14), with
// the whitespace the block leaves: they ate up to two line breaks after it
// (`- item next`, `a `).
const D7_DELETIONS = [
  ["- item <!-- @agent x -->\nnext", "- item\nnext"],
  ["a\n\n<!-- @agent x -->\n\nb", "a\n\nb"],
  ["a\n<!-- @agent x -->\nb", "a\nb"],
  ["a <!-- @agent x -->", "a"],
  ["a\r\n  <!-- @agent x -->  \r\nb", "a\r\nb"],
];

test("D7: deleteConversation removes the block with its whitespace", async () => {
  for (const [text, expected] of D7_DELETIONS) {
    const harness = createHarness();
    const start = text.indexOf("<!--");
    const editor = harness.createEditor(text, positionAt(text, start + 6));

    await harness.api.deleteConversation();

    assert.equal(editor.document.text, expected, JSON.stringify(text));
  }
});

test("D7: the panel delete removes the block with its whitespace", async () => {
  for (const [text, expected] of D7_DELETIONS) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 0 });

    await panelAction(harness, editor, { type: "delete" });

    assert.equal(editor.document.text, expected, JSON.stringify(text));
  }
});

test("D2: a reply line indents like the last message alone on its line", async () => {
  // Else like the close line (step 12; before, the second case and
  // cmd+enter wrote the reply unindented).
  for (
    const [text, expected] of [
      [
        "- a\n  <!--\n  @agent q\n  -->",
        "- a\n  <!--\n  @agent q\n  @me yes\n  -->",
      ],
      [
        "- a <!-- @agent q\n  -->",
        "- a <!-- @agent q\n  @me yes\n  -->",
      ],
    ]
  ) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 0 });

    await panelAction(harness, editor, { type: "reply", body: "yes" });

    assert.equal(editor.document.text, expected, JSON.stringify(text));
  }

  // cmd+enter on the close line follows the same rule (text before the
  // last marker: no indent of its own).
  const harness = createHarness();
  const editor = harness.createEditor("- a\n  <!--\n  see @agent q\n  -->", {
    line: 3,
    character: 2,
  });
  await harness.api.addHumanComment();
  assert.equal(
    editor.document.text,
    "- a\n  <!--\n  see @agent q\n  @me \n  -->",
  );
});

test("D15: expanding a conversation of a CRLF document keeps CRLF", async () => {
  // Before step 10 the expanded lines were joined by LF; the core takes the
  // block's line ending, else the document's.
  const harness = createHarness();
  const editor = harness.createEditor("a\r\n<!-- @agent q -->", {
    line: 1,
    character: 0,
  });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "a\r\n<!--\r\n@agent q\r\n-->");
});

test("compacting drops a continuation right after a marker", async () => {
  // `@me\` then a line end is the marker and its blank. Before step 10 the
  // compact message kept the backslash (`@me\ body`, no longer a marker).
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@me\\\nbody\n-->", {
    line: 0,
    character: 0,
  });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "<!-- @me body -->");
});

test("D15: a block whose opener ends a CR line is expanded: it compacts", async () => {
  // Before step 10 the TS took only `\n` as the end of the opener's line,
  // so `<!--\r@agent q\r-->` was expanded again, with LF lines.
  const harness = createHarness();
  const editor = harness.createEditor("<!--\r@agent q\r-->", {
    line: 0,
    character: 0,
  });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "<!-- @agent q -->");
});

test("compacting and expanding keep the text before the first message", async () => {
  // Until after step 10 it was dropped: only the messages were written back.
  for (
    const [text, compacted, expanded] of [
      [
        "<!--\npreface\n@agent q\n-->",
        "<!-- preface @agent q -->",
        "<!--\npreface\n@agent q\n-->",
      ],
      [
        "- a {??\n  one\n  two\n  @agent q\n  ??}",
        "- a {?? one\n  two @agent q ??}",
        "- a {??\n  one\n  two\n  @agent q\n  ??}",
      ],
    ]
  ) {
    const harness = createHarness();
    const editor = harness.createEditor(
      text,
      positionAt(text, text.indexOf("\n")),
    );

    await harness.api.createCompactReviewNote();
    assert.equal(editor.document.text, compacted);

    await harness.api.createCompactReviewNote();
    assert.equal(editor.document.text, expanded);
  }

  // cmd+enter expands too.
  const harness = createHarness();
  const editor = harness.createEditor("<!-- preface @agent q -->", {
    line: 0,
    character: 8,
  });
  await harness.api.addHumanComment();
  assert.equal(editor.document.text, "<!--\npreface\n@agent q\n@me \n-->");
});

test("expanding drops a continuation right after a marker", async () => {
  // Before step 10 the expanded line kept it: `@me\ body`, no marker.
  const harness = createHarness();
  const editor = harness.createEditor("<!-- @agent q @me\\\nbody -->", {
    line: 0,
    character: 0,
  });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "<!--\n@agent q\n@me body\n-->");
});

test("D4: a block spanning lines gets a reply line", async () => {
  // The core calls a block spanning lines multiline. Replies since step 12
  // (before: `<!-- @agent q\n@me a @  -->`), `ok` since step 13 (before:
  // `<!-- @agent q\n@me a @me ok -->`, live `<!-- @agent q\n@me a @ ok -->`).
  const text = "<!-- @agent q\n@me a -->";
  const panel = createHarness();
  const panelEditor = panel.createEditor(text, { line: 0, character: 0 });
  await panelAction(panel, panelEditor, { type: "ok" });
  assert.equal(panelEditor.document.text, "<!-- @agent q\n@me a\n@me ok\n-->");

  const ok = createHarness();
  const okEditor = ok.createEditor(text, { line: 1, character: 2 });
  await ok.api.enterLiveMode();
  await ok.api.addHumanOk();
  assert.equal(okEditor.document.text, "<!-- @agent q\n@me a\n@ ok\n-->");

  const reply = createHarness();
  const replyEditor = reply.createEditor(text, { line: 1, character: 2 });
  await reply.api.enterLiveMode();
  await reply.api.approveAgentMessage();
  assert.equal(replyEditor.document.text, "<!-- @agent q\n@me a\n@ \n-->");
  assert.deepEqual(replyEditor.selection.active, { line: 2, character: 2 });
});

test("D8: a panel reply escapes the delimiters of its block", async () => {
  // As `agent respond` does; before step 12 it was written raw, `x --> y`
  // closing the block early.
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent q\n-->", {
    line: 0,
    character: 0,
  });

  await panelAction(harness, editor, { type: "reply", body: "x --> y" });

  assert.equal(editor.document.text, "<!--\n@agent q\n@me x --\\> y\n-->");
});

test("D8: a note anchor and a wrap escape only what would end them", async () => {
  // Before step 9, the selection was written raw: `{==a ==} b --> c==}`
  // closed the anchor early. Step 9 escaped it as a written body (`-->`
  // became `--\>`, `--\>` became `--\\>`); Etienne revised that: only the
  // closers that would end the block get a backslash, so resolving the
  // change gives the selection back.
  const text = "a ==} b --> c --\\> d";
  const selection = [{ line: 0, character: 0 }, {
    line: 0,
    character: text.length,
  }];

  const note = createHarness();
  const noteEditor = note.createEditor(text, ...selection);
  await note.api.enterLiveMode();
  await note.api.approveAgentMessage();
  assert.equal(
    noteEditor.document.text,
    "{==a ==\\} b --> c --\\> d==}<!-- @  -->",
  );

  const wrap = createHarness();
  const wrapEditor = wrap.createEditor(
    "x ++} y --\\> z",
    { line: 0, character: 0 },
    { line: 0, character: 14 },
  );
  await wrap.api.wrapCriticMarkupAnnotation("addition");
  assert.equal(wrapEditor.document.text, "{++x ++\\} y --\\> z++}");

  // The wrap leaves the cursor inside the change.
  await wrap.api.applyCriticMarkupAnnotation();
  assert.equal(wrapEditor.document.text, "x ++\\} y --\\> z");
});

test("a wrap and a note anchor keep a selection starting with a timestamp prefix", async () => {
  // The `%ts|` of the selection was read as the change's own metadata:
  // applying `{++%1VB66I1A|x++}` gave `x`.
  const text = "%1VB66I1A|x";
  const selection = [{ line: 0, character: 0 }, {
    line: 0,
    character: text.length,
  }];
  for (
    const [format, wrapped, applied] of [
      ["none", "{++\\%1VB66I1A|x++}", "\\%1VB66I1A|x"],
      ["hangul", "{++%TS|%1VB66I1A|x++}", "%1VB66I1A|x"],
    ]
  ) {
    const harness = createHarness({ now: NOW });
    harness.setTimestampFormat(format);
    const editor = harness.createEditor(text, ...selection);
    await harness.api.wrapCriticMarkupAnnotation("addition");
    assert.equal(
      editor.document.text,
      wrapped.replace("TS", stampAt(harness, "hangul")),
    );
    await harness.api.applyCriticMarkupAnnotation();
    assert.equal(editor.document.text, applied);
  }

  const note = createHarness();
  const editor = note.createEditor(text, ...selection);
  await note.api.enterLiveMode();
  await note.api.approveAgentMessage();
  assert.equal(editor.document.text, "{==\\%1VB66I1A|x==}<!-- @  -->");
});

test("D10: an empty panel reply does nothing", async () => {
  // Before step 12 it added an empty `@me` message (the conversation became
  // WIP).
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent q\n-->", {
    line: 0,
    character: 0,
  });

  for (const body of ["", " \n "]) {
    await panelAction(harness, editor, { type: "reply", body });
    assert.equal(editor.document.text, "<!--\n@agent q\n-->", body);
  }
});

test("replies drop the blanks before the line break they insert", async () => {
  // D4, since step 12 (before: `<!--\n@agent q \n@me yes\n-->`).
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent q -->", {
    line: 0,
    character: 0,
  });

  await panelAction(harness, editor, { type: "reply", body: "yes" });

  assert.equal(editor.document.text, "<!--\n@agent q\n@me yes\n-->");
});

test("D15: a reply in a CRLF document takes the block's line ending", async () => {
  // Before step 12, LF. VS Code itself normalizes inserted line endings to
  // the document's (TextEditorEdit), so only this harness sees the LF.
  for (const run of ["panel", "cmd+enter"]) {
    const harness = createHarness();
    const editor = harness.createEditor("<!--\r\n@agent q\r\n-->", {
      line: 2,
      character: 0,
    });

    if (run === "panel") {
      await panelAction(harness, editor, { type: "reply", body: "yes" });
    } else {
      await harness.api.addHumanComment();
    }

    assert.equal(
      editor.document.text,
      run === "panel"
        ? "<!--\r\n@agent q\r\n@me yes\r\n-->"
        : "<!--\r\n@agent q\r\n@me \r\n-->",
      run,
    );
  }
});

test("a trailing backslash gets one more before a written line end", async () => {
  // Step 12 adds a backslash, so `C:\` stays text: `C:\\` (the core reads
  // both). Expanding, before step 12: `<!--\n@agent C:\\\n-->`, read `C:`.
  for (
    const [text, expanded] of [
      ["<!-- @agent C:\\ -->", "<!--\n@agent C:\\\\\n-->"],
      ["<!-- C:\\ @agent q -->", "<!--\nC:\\\\\n@agent q\n-->"],
    ]
  ) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 0 });

    await harness.api.createCompactReviewNote();

    assert.equal(editor.document.text, expanded);
  }

  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent q\n-->", {
    line: 0,
    character: 0,
  });
  // The panel reply too (before step 12: `@me C:\\\n-->`).
  await panelAction(harness, editor, { type: "reply", body: "C:\\" });
  assert.equal(editor.document.text, "<!--\n@agent q\n@me C:\\\\\n-->");
});

test("a panel reply is trimmed", async () => {
  // As the CLI `review` reply (step 12; before: `@me   yes \n\n-->`).
  const harness = createHarness();
  const editor = harness.createEditor("<!--\n@agent q\n-->", {
    line: 0,
    character: 0,
  });

  await panelAction(harness, editor, { type: "reply", body: "  yes \n" });

  assert.equal(editor.document.text, "<!--\n@agent q\n@me yes\n-->");
});

test("D1: a panel reply is stamped with the configured format", async () => {
  const harness = createHarness({ now: NOW });
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor("<!--\n@agent q\n-->", {
    line: 0,
    character: 0,
  });

  await panelAction(harness, editor, { type: "reply", body: "yes" });

  const ts = stampAt(harness, "compact");
  assert.equal(editor.document.text, `<!--\n@agent q\n@me%${ts} yes\n-->`);
});

test("a multi-line panel reply expands an inline block", async () => {
  // As `agent respond -m` (shared core rule, 2026-12-15, Etienne to
  // confirm). Step 12 wrote it in place (`<!-- @agent q @me a\nb -->`),
  // before it `<!-- @agent q \n@me a\nb\n-->`.
  const harness = createHarness();
  const editor = harness.createEditor("<!-- @agent q -->", {
    line: 0,
    character: 0,
  });

  await panelAction(harness, editor, { type: "reply", body: "a\nb" });

  assert.equal(editor.document.text, "<!--\n@agent q\n@me a\nb\n-->");
});

test("a marker glued to the closer is an empty message", async () => {
  // Decided 2026-12-15 (Etienne): `@me-->` reads as `@me -->`. Before, the
  // glued `@me` was text (an open conversation) until a reply wrote a blank
  // after it, and edit-mode cmd+alt+enter appended a second `@me`.
  const text = "<!-- @agent q @me-->";
  const harness = createHarness({ now: NOW });
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor(text, { line: 0, character: 0 });
  const [conversation] = harness.api.critique.layout(text).conversations;
  assert.equal(conversation.state, "wip");
  assert.equal(
    conversation.messages.map((message) => message.author).join(" "),
    "@agent @me",
  );

  await harness.api.approveAgentMessage();

  assert.equal(editor.document.text, "<!-- @agent q @me -->");
  assert.deepEqual(editor.selection.active, { line: 0, character: 18 });
});

test("D14: add timestamp stamps a bare @ marker as @me%ts", async () => {
  // Before step 11, `@%ts`: a timestamped bare `@` is a check warning.
  const harness = createHarness({ now: NOW });
  harness.setTimestampFormat("compact");
  const editor = harness.createEditor("<!-- @agent q @ x -->", {
    line: 0,
    character: 17,
  });

  await harness.api.addTimestampToCurrentReviewElement();

  assert.equal(
    editor.document.text,
    `<!-- @agent q @me%${stampAt(harness, "compact")} x -->`,
  );
});

// The text after "add timestamp" on `marked` (`|` at the cursor), with `%TS`
// for the stamp written, or the message shown when nothing is stamped.
async function stamped(marked) {
  const harness = createHarness({ now: NOW });
  harness.setTimestampFormat("compact");
  const at = marked.indexOf("|");
  const text = marked.slice(0, at) + marked.slice(at + 1);
  const editor = harness.createEditor(text, positionAt(text, at));

  await harness.api.addTimestampToCurrentReviewElement();

  if (editor.document.text === text) {
    return harness.informationMessages[0];
  }
  return editor.document.text.replaceAll(
    `%${stampAt(harness, "compact")}`,
    "%TS",
  );
}
const NOT_STAMPABLE = "No timestampable review element at cursor.";

test("add timestamp: the message the cursor of a conversation points at", async () => {
  for (
    const [marked, expected] of [
      ["<!-- @agent q| @me a -->", "<!-- @agent%TS q @me a -->"],
      ["<!-- @agent q |@me a -->", "<!-- @agent q @me%TS a -->"],
      ["<!--\n@agent q\n|  @me a\n-->", "<!--\n@agent q\n  @me%TS a\n-->"],
      // Before the first message, that one; elsewhere outside a message,
      // the one before (nothing between steps 8 and 11).
      ["|<!-- @agent q @me a -->", "<!-- @agent%TS q @me a -->"],
      ["<!--| @agent q @me a -->", "<!-- @agent%TS q @me a -->"],
      ["<!-- see| @agent q @me a -->", "<!-- see @agent%TS q @me a -->"],
      ["<!-- @agent q  | @me a -->", "<!-- @agent%TS q   @me a -->"],
      ["<!--\n@agent q\n@me a\n--|>", "<!--\n@agent q\n@me%TS a\n-->"],
      ["<!-- @agent q @me a -->|", "<!-- @agent q @me%TS a -->"],
      // The message pointed at has its timestamp: nothing.
      ["<!-- @agent q @me%1VB66I0Y a| -->", NOT_STAMPABLE],
    ]
  ) {
    assert.equal(await stamped(marked), expected, marked);
  }
});

test("add timestamp: the blanks after the marker", async () => {
  // Kept (before step 11: the marker was rewritten up to the body, with one
  // blank after it).
  for (
    const [marked, expected] of [
      ["<!-- @agent|\t  q -->", "<!-- @agent%TS\t  q -->"],
      ["<!-- @agent|\\\n  q -->", "<!-- @agent%TS\\\n  q -->"],
      ["<!--\n@me|\n-->", "<!--\n@me%TS\n-->"],
    ]
  ) {
    assert.equal(await stamped(marked), expected, marked);
  }
});

test("add timestamp: annotations the core does not list", async () => {
  // Quoted in a conversation or in Markdown code: no item (before step 11,
  // a regex found them).
  for (
    const [marked, expected] of [
      ["<!-- @agent%1VB66I0Y see {>> x| <<} -->", NOT_STAMPABLE],
      ["`{++a|++}`", NOT_STAMPABLE],
      ["{?? plain| ??}", NOT_STAMPABLE],
    ]
  ) {
    assert.equal(await stamped(marked), expected, marked);
  }
});

test("add timestamp: between two glued items", async () => {
  // The one starting at the cursor, as for apply and cancel (before step
  // 11: an annotation before a conversation, else the shortest annotation).
  for (
    const [marked, expected] of [
      ["{==a==}|<!-- @me b -->", "{==a==}<!-- @me%TS b -->"],
      ["{++a++}|{>>bcd<<}", "{++a++}{>>%TS|bcd<<}"],
      ["{++abc++}|{>>d<<}", "{++abc++}{>>%TS|d<<}"],
      ["<!-- @me b -->|{++a++}", "<!-- @me b -->{++%TS|a++}"],
    ]
  ) {
    assert.equal(await stamped(marked), expected, marked);
  }
});

// Step 9 moves note creation and wrapping to the core: what they write today.

test("a new note goes at the end of the cursor's line, after a blank", async () => {
  for (
    const [text, expected] of [
      ["foo bar\nnext", "foo bar <!-- @  -->\nnext"],
      ["foo \nnext", "foo <!-- @  -->\nnext"],
      ["\nnext", "<!-- @  -->\nnext"],
    ]
  ) {
    const harness = createHarness();
    const editor = harness.createEditor(text, { line: 0, character: 0 });

    await harness.api.enterLiveMode();
    await harness.api.approveAgentMessage();

    assert.equal(editor.document.text, expected, JSON.stringify(text));
  }
});

test("a new multiline note keeps the indent of a blank line", async () => {
  const harness = createHarness();
  const editor = harness.createEditor("a\n  \nb", { line: 1, character: 1 });

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "a\n  <!--\n  @ \n  -->\nb");
  assert.deepEqual(editor.selection.active, { line: 2, character: 4 });
});

test("a new multiline note on a selection indents like the selection's last line", async () => {
  const harness = createHarness();
  const editor = harness.createEditor(
    "- foo bar",
    { line: 0, character: 6 },
    { line: 0, character: 9 },
  );

  await harness.api.createCompactReviewNote();

  assert.equal(editor.document.text, "- foo {==bar==}<!--\n  @ \n  -->");
  assert.deepEqual(editor.selection.active, { line: 1, character: 4 });
});

test("a note on a selection anchors it, in the configured syntax and timestamp format", async () => {
  // Coverage of the deleted createReviewConversation tests (D17), through
  // the reachable edit-mode cmd+alt+enter.
  for (
    const [syntax, format, expected] of [
      ["html", "compact", "foo {==bar==}<!-- @me%TS  --> baz"],
      ["custom", "hangul", "foo {==bar==}{?? @me%TS  ??} baz"],
    ]
  ) {
    const harness = createHarness({ now: NOW });
    harness.setCommentSyntax(syntax);
    harness.setTimestampFormat(format);
    const editor = harness.createEditor(
      "foo bar baz",
      { line: 0, character: 4 },
      { line: 0, character: 7 },
    );

    await harness.api.approveAgentMessage();

    const text = expected.replace("TS", stampAt(harness, format));
    assert.equal(editor.document.text, text);
    assert.deepEqual(editor.selection.active, {
      line: 0,
      character: text.indexOf("  ") + 1,
    });
  }
});

test("D6: the panel ok fills a trailing empty message", async () => {
  // Since step 13 the panel ok leaves the cursor where it was, as the panel
  // reply does (before: after the filled `ok `).
  const harness = createHarness();
  const editor = harness.createEditor("x\n{?? @agent note @  ??}", {
    line: 0,
    character: 0,
  });

  await panelAction(harness, editor, { type: "ok" });

  assert.equal(editor.document.text, "x\n{?? @agent note @ ok ??}");
  assert.deepEqual(editor.selection.active, { line: 0, character: 0 });
});
