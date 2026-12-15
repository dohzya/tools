import { z } from "zod/mini";
import {
  conversationAt as conversationAtJson,
  convertTimestamps as convertTimestampsWasm,
  decorations as decorationsJson,
  diagnostics as diagnosticsJson,
  editText as editTextJson,
  encodeTimestamp as encodeTimestampWasm,
  initSync,
  layout as layoutJson,
  parseTimestamp as parseTimestampJson,
  referenceExcerpt as referenceExcerptJson,
  referenceTargetFile as referenceTargetFileWasm,
  referenceTargets as referenceTargetsJson,
  reviewItems as reviewItemsJson,
  stateDir as stateDirWasm,
  timestampSpans as timestampSpansJson,
} from "../wasm/critique_wasm.js";
import wasmBytes from "../wasm/critique_wasm_bg.wasm";

const kindSchema = z.enum([
  "addition",
  "deletion",
  "substitution",
  "highlight",
  "comment",
  "discussion",
  "conversation",
]);

const conversationStateSchema = z.enum(["open", "wip", "handled", "resolved"]);

const reviewItemsSchema = z.object({
  items: z.array(z.object({
    id: z.string(),
    shortId: z.string(),
    kind: kindSchema,
    state: z.enum([
      "open",
      "wip",
      "handled",
      "resolved",
      "annotation",
      "discussion",
    ]),
    start: z.number(),
    end: z.number(),
    lineStart: z.number(),
    lineEnd: z.number(),
    summary: z.string(),
    timestamp: z.optional(z.string()),
    messages: z.optional(z.array(z.object({
      author: z.string(),
      body: z.string(),
      timestamp: z.optional(z.string()),
    }))),
  })),
  map: z.nullable(z.string()),
});

export type ReviewItems = z.infer<typeof reviewItemsSchema>;
export type ReviewItem = ReviewItems["items"][number];

/**
 * How `summary` is rendered: `display` shows the block as written, `payload`
 * what it is about (inserted text, comment, `old -> new`...); both are cut at
 * `width` UTF-16 units.
 */
export interface SummaryOptions {
  source: "display" | "payload";
  width: number;
}

let initialized = false;

// Instantiated on first use rather than at load, so activation does not pay
// for compiling the module until a feature actually calls into it.
function ensureInitialized(): void {
  if (!initialized) {
    initSync({ module: wasmBytes });
    initialized = true;
  }
}

/**
 * Clock of the reference-map dates, in unix seconds, and TTL in days of the
 * orphaned entries a written map drops (default 90, 0: never).
 */
export interface IdsClock {
  now: number;
  ttlDays?: number;
}

/**
 * Review items of `text` (as the file `file`) with persistent ids, offsets in
 * UTF-16 units. `mapJson` is the current `reference-map.json` content (`null`
 * for none); `map` is the content to write back, `null` when unchanged. With
 * a `clock`, the map records entry dates like the CLI (`createdAt`, and
 * `orphanedAt` for this file's entries no item adopts any more).
 */
export function reviewItems(
  file: string,
  text: string,
  mapJson: string | null,
  summary: SummaryOptions,
  clock?: IdsClock,
): ReviewItems {
  ensureInitialized();
  return reviewItemsSchema.parse(
    JSON.parse(
      reviewItemsJson(
        file,
        text,
        mapJson,
        summary.source,
        summary.width,
        clock?.now,
        clock?.ttlDays,
      ),
    ),
  );
}

/**
 * State directory: the first non-blank `configured` value by priority, else
 * `.critique` under `base` (the Git root, else the cwd), as the CLI does.
 */
export function stateDir(base: string, configured: string[]): string {
  ensureInitialized();
  return stateDirWasm(base, configured);
}

const reviewTimestampSchema = z.object({
  unixSeconds: z.number(),
  offsetMinutes: z.number(),
});

/** An instant with the UTC offset (minutes east) it was written in. */
export type ReviewTimestamp = z.infer<typeof reviewTimestampSchema>;

export type TimestampFormat = "compact" | "hangul" | "iso";

/**
 * Instant of a review timestamp in any format (optional leading `%`),
 * `undefined` when unreadable.
 */
export function parseTimestamp(value: string): ReviewTimestamp | undefined {
  ensureInitialized();
  const json = parseTimestampJson(value);
  return json === undefined
    ? undefined
    : reviewTimestampSchema.parse(JSON.parse(json));
}

/**
 * `timestamp` rendered in `format` (`iso` is the display form). Throws when
 * the value is out of the format's range.
 */
export function encodeTimestamp(
  timestamp: ReviewTimestamp,
  format: TimestampFormat,
): string {
  ensureInitialized();
  return encodeTimestampWasm(
    timestamp.unixSeconds,
    timestamp.offsetMinutes,
    format,
  );
}

/**
 * `text` with its existing review timestamps (`@marker%ts`, `{++%ts|`)
 * rewritten in `format`; nothing is stamped. Throws when a value is out of the
 * format's range.
 */
export function convertTimestamps(
  text: string,
  format: TimestampFormat,
): string {
  ensureInitialized();
  return convertTimestampsWasm(text, format);
}

const timestampSpansSchema = z.array(z.object({
  start: z.number(),
  end: z.number(),
  value: z.string(),
}));

/** A timestamp value of a document, UTF-16 range without the `%`. */
export type TimestampSpan = z.infer<typeof timestampSpansSchema>[number];

/**
 * Timestamp values the core recognizes in `text` (`@marker%ts`, `{++%ts|`,
 * `ref%ts:`), in order; a value may still be unparsable.
 */
export function timestampSpans(text: string): TimestampSpan[] {
  ensureInitialized();
  return timestampSpansSchema.parse(JSON.parse(timestampSpansJson(text)));
}

const referenceTargetsSchema = z.array(z.object({
  start: z.number(),
  end: z.number(),
  path: z.string(),
  lineRange: z.optional(z.object({ start: z.number(), end: z.number() })),
  reviewId: z.optional(z.string()),
  canonical: z.string(),
}));

/**
 * A target of a `ref` statement: UTF-16 range in the document, file with
 * its escapes resolved (empty for a bare `!id`), 1-based lines (absent when
 * invalid or none), `!id` review-id hint, canonical form (path as written).
 */
export type ReferenceTarget = z.infer<typeof referenceTargetsSchema>[number];

/** Every reference target of `text`, in order. */
export function referenceTargets(text: string): ReferenceTarget[] {
  ensureInitialized();
  return referenceTargetsSchema.parse(JSON.parse(referenceTargetsJson(text)));
}

/**
 * File the target `path` of a ref in `source` designates, as the CLI run
 * from `cwd` resolves it: `./` and `../` against `source`, other relative
 * paths against `gitRoot` (else `source`'s folder); absolute, `/`-separated.
 */
export function referenceTargetFile(
  cwd: string,
  source: string,
  path: string,
  gitRoot: string | undefined,
): string {
  ensureInitialized();
  return referenceTargetFileWasm(cwd, source, path, gitRoot);
}

/**
 * Lines `range` of `text` (any line ending, clamped to the text), the first
 * `maxLines` then a truncation notice when there are more (`0`: no limit).
 */
export function referenceExcerpt(
  text: string,
  range: { start: number; end: number },
  maxLines: number,
): string[] {
  ensureInitialized();
  return z.array(z.string()).parse(
    JSON.parse(referenceExcerptJson(text, range.start, range.end, maxLines)),
  );
}

const spanSchema = z.object({ start: z.number(), end: z.number() });

/** A UTF-16 range `[start, end)` of a document. */
export type Span = z.infer<typeof spanSchema>;

const conversationLayoutSchema = z.object({
  start: z.number(),
  end: z.number(),
  state: conversationStateSchema,
  lineStart: z.number(),
  lineEnd: z.number(),
  inline: z.boolean(),
  open: spanSchema,
  close: spanSchema,
  content: spanSchema,
  messages: z.array(z.object({
    author: z.enum(["@agent", "@me", "@"]),
    line: z.number(),
    lineOffset: z.number(),
    body: z.string(),
    timestamp: z.optional(z.string()),
    spans: z.object({
      indent: spanSchema,
      marker: spanSchema,
      role: spanSchema,
      stamp: z.optional(spanSchema),
      timestamp: z.optional(spanSchema),
      body: spanSchema,
      ok: z.optional(spanSchema),
    }),
  })),
});

const layoutSchema = z.object({
  conversations: z.optional(z.array(conversationLayoutSchema)),
  annotations: z.optional(z.array(z.object({
    start: z.number(),
    end: z.number(),
    kind: kindSchema,
    lineStart: z.number(),
    lineEnd: z.number(),
    state: z.optional(conversationStateSchema),
  }))),
});

/**
 * Where the review items and conversations of a document are written: UTF-16
 * ranges, 1-based lines as `critique list` reports them. A conversation
 * gives its delimiters (`open`, `close`), the text between them (`content`)
 * and per message the line of its marker, the start of that line
 * (`lineOffset`) and the ranges of its parts: `marker` is `role` then
 * `stamp` (`%` and the timestamp value), `ok` is only on the human `ok`
 * that resolves the conversation. A conversation item carries its `state`.
 */
export type Layout = z.infer<typeof layoutSchema>;
export type ConversationLayout = z.infer<typeof conversationLayoutSchema>;

/**
 * Layout of `text`: its conversations and its review items (conversations
 * included), each unless turned off in `options`.
 */
export function layout(
  text: string,
  options: { conversations?: boolean; annotations?: boolean } = {},
): Layout {
  ensureInitialized();
  return layoutSchema.parse(
    JSON.parse(layoutJson(text, options.conversations, options.annotations)),
  );
}

const conversationAtSchema = z.union([
  z.null(),
  spanSchema,
  z.object({ error: z.string() }),
]);

/**
 * The range of the conversation of `text` holding the UTF-16 offset `at` (its
 * end included); at a boundary shared by two conversations, the one starting
 * at `at`. Throws on an offset inside a surrogate pair or past the end.
 */
export function conversationAt(text: string, at: number): Span | null {
  ensureInitialized();
  const result = conversationAtSchema.parse(
    JSON.parse(conversationAtJson(text, at)),
  );
  if (result !== null && "error" in result) {
    throw new Error(result.error);
  }
  return result;
}

const offsetsSchema = z.array(z.number());

const decorationsSchema = z.object({
  open: offsetsSchema,
  wip: offsetsSchema,
  handled: offsetsSchema,
  resolved: offsetsSchema,
  delimiters: offsetsSchema,
  agent: offsetsSchema,
  me: offsetsSchema,
  quick: offsetsSchema,
  stamps: offsetsSchema,
  oks: offsetsSchema,
  starts: offsetsSchema,
});

/**
 * What to colour in the review items of a document, per kind a flat array
 * of UTF-16 `start, end` pairs: the content of each conversation by state
 * (non-empty only), the `delimiters`, the role of each marker by author
 * (`quick` is `@`), the `stamps` (`%` and the value, of messages and of
 * `{++%ts|` annotations) and the `oks` that resolve a conversation; `starts` holds one offset per conversation.
 */
export type Decorations = z.infer<typeof decorationsSchema>;

/**
 * Decoration ranges of `text`: conversations as in `layout`, flat, as
 * every keystroke needs it.
 */
export function decorations(text: string): Decorations {
  ensureInitialized();
  return decorationsSchema.parse(JSON.parse(decorationsJson(text)));
}

const diagnosticsSchema = z.array(z.object({
  start: z.number(),
  end: z.number(),
  severity: z.enum(["error", "warning"]),
  code: z.string(),
  message: z.string(),
}));

/**
 * A review-syntax diagnostic, as `critique check` reports it: UTF-16 range,
 * severity, stable code and message.
 */
export type Diagnostic = z.infer<typeof diagnosticsSchema>[number];

/** Review-syntax diagnostics of `text`, in document order. */
export function diagnostics(text: string): Diagnostic[] {
  ensureInitialized();
  return diagnosticsSchema.parse(JSON.parse(diagnosticsJson(text)));
}

/** An instant to stamp, rendered in `format` by the core. */
export type Stamp = ReviewTimestamp & { readonly format: TimestampFormat };

/** A new conversation of one message (an empty body: a message to type). */
export type Note = {
  readonly syntax: "html" | "discussion";
  readonly shape: "compact" | "multiline";
  readonly marker: "@" | "@me";
  readonly body: string;
  readonly stamp: Stamp | null;
};

export type WrapKind =
  | "addition"
  | "deletion"
  | "substitution"
  | "highlight"
  | "comment";

/**
 * An edit request; offsets are UTF-16 units of the text: `at` the cursor or
 * the start of a panel item, `[start, end)` the selection.
 */
export type EditRequest =
  | {
    readonly op: "resolve";
    readonly at: number;
    readonly resolution: "apply" | "cancel";
  }
  | (
    & { readonly op: "create"; readonly start: number; readonly end: number }
    & Note
  )
  | {
    readonly op: "wrap";
    readonly start: number;
    readonly end: number;
    readonly kind: WrapKind;
    readonly stamp: Stamp | null;
  }
  | { readonly op: "toggleShape"; readonly at: number }
  | {
    readonly op: "humanLine" | "newLine" | "addOk";
    readonly at: number;
    readonly marker: Note["marker"];
    readonly stamp: Stamp | null;
  }
  | {
    readonly op: "reply";
    readonly at: number;
    readonly body: string;
    readonly marker: Note["marker"];
    readonly stamp: Stamp | null;
  }
  | { readonly op: "stamp"; readonly at: number; readonly stamp: Stamp }
  | { readonly op: "removeOk"; readonly at: number }
  | { readonly op: "delete"; readonly at: number };

const textEditSchema = z.object({
  start: z.number(),
  end: z.number(),
  text: z.string(),
});

const editResultSchema = z.nullable(z.union([
  z.object({
    edits: z.array(textEditSchema),
    cursor: z.optional(z.number()),
  }),
  z.object({ error: z.string() }),
]));

/**
 * Edits of a request: UTF-16 offsets of the text it ran on, non-overlapping
 * and in document order, and the cursor in the edited text.
 */
export type EditResult = {
  readonly edits: readonly z.infer<typeof textEditSchema>[];
  readonly cursor?: number;
};

/**
 * Runs an edit request of the core on `text`: `null` when there is nothing
 * to do at `request.at`. Throws when the core refuses the request.
 */
export function editText(
  text: string,
  request: EditRequest,
): EditResult | null {
  ensureInitialized();
  const result = editResultSchema.parse(
    JSON.parse(editTextJson(text, JSON.stringify(request))),
  );
  if (result !== null && "error" in result) {
    throw new Error(result.error);
  }
  return result;
}
