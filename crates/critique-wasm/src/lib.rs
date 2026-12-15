//! wasm-bindgen facade over critique-core for the VS Code extension; positions are converted to UTF-16 only here.
//!
//! The facade exchanges JSON strings so the JS side needs no generated
//! classes. Ids come from `critique-core`, the same code the CLI runs, so
//! the extension and `critique` always agree.

use critique_core::actions;
use critique_core::agent::{self, AgentMessage};
use critique_core::check;
use critique_core::compose;
use critique_core::layout::{self, LayoutOptions};
use critique_core::refmap::{self, ReferenceMap};
use critique_core::refs;
use critique_core::review::{self, Filter, SummaryOptions, SummarySource};
use critique_core::scan::{self, Kind, Span, Syntax};
use critique_core::state;
use critique_core::timestamp::{self, Format, ReviewTimestamp};
use serde::Serialize;
use wasm_bindgen::prelude::*;

/// An item as the extension needs it. Offsets are UTF-16 code units, the unit
/// of JS strings and VS Code positions.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Persistent id.
    pub id: String,
    /// Id as the CLI displays it, unique among the ids of the project (the
    /// reference map, every file, and the ids of this file).
    pub short_id: String,
    /// Kind name.
    pub kind: String,
    /// Conversation state, or `annotation` / `discussion`.
    pub state: String,
    /// UTF-16 offset of the first unit.
    pub start: usize,
    /// UTF-16 offset after the last unit.
    pub end: usize,
    /// First line (1-based).
    pub line_start: usize,
    /// Last line (1-based).
    pub line_end: usize,
    /// One-line summary, rendered with the caller's options.
    pub summary: String,
    /// `%timestamp` value of the annotation metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// Messages, for conversations only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<AgentMessage>>,
}

#[derive(Serialize)]
struct Items {
    items: Vec<Item>,
    map: Option<String>,
}

/// Items of `text` (as the file `file`) with persistent ids, given the current
/// `reference-map.json` content (`None` or blank for none). Returns
/// `{ items, map }` where `map` is the new file content to write, or `null`
/// when nothing changed. Summaries show `summary_source` (`display` or
/// `payload`, see [`SummarySource`]) cut at `summary_width` UTF-16 units.
/// With `now` (unix seconds), the map records entry dates as the CLI does
/// (`createdAt`, `orphanedAt` for the entries of `file` no item adopts), and
/// a map that is written drops the orphans older than `ttl_days` (default
/// [`refmap::DEFAULT_TTL_DAYS`], 0: never).
///
/// Ids are assigned over every item, before any filtering, like `critique
/// list`, `session start` and the `agent` commands: an id must not depend on
/// what the caller shows.
pub fn review_items_json(
    file: &str,
    text: &str,
    map_json: Option<&str>,
    summary_source: &str,
    summary_width: usize,
    now: Option<u64>,
    ttl_days: Option<u64>,
) -> Result<String, String> {
    let summary = SummaryOptions {
        source: match summary_source {
            "display" => SummarySource::Display,
            "payload" => SummarySource::Payload,
            other => return Err(format!("unknown summary source: {other}")),
        },
        width: summary_width,
    };
    let map = match map_json.filter(|m| !m.trim().is_empty()) {
        Some(json) => ReferenceMap::parse(json)?,
        None => ReferenceMap::default(),
    };
    let collected = review::collect_review_items(text, false, Filter::All);
    let anns: Vec<_> = collected.iter().map(|i| i.ann.clone()).collect();
    let mut assigned = refmap::assign_persistent_ids(file, text, &anns, &map, now);
    let ttl = ttl_days.unwrap_or(refmap::DEFAULT_TTL_DAYS);
    if let (Some(now), Some(written)) = (now, &assigned.write)
        && ttl > 0
    {
        let purged = refmap::purge_orphans(written, now, ttl.saturating_mul(refmap::DAY)).0;
        assigned.write = Some(purged);
    }
    let short_ids = refmap::display_ids(assigned.write.as_ref().unwrap_or(&map), &assigned.ids);
    let units = Utf16Index::new(text);
    let items = collected
        .iter()
        .zip(&assigned.ids)
        .zip(short_ids)
        .map(|((item, id), short_id)| {
            let view = agent::to_agent_item(file, id, item, &summary);
            let messages = (item.ann.kind == Kind::Conversation).then(|| {
                review::messages(&item.ann.raw)
                    .into_iter()
                    .map(agent::message)
                    .collect()
            });
            Item {
                id: id.clone(),
                short_id,
                kind: view.kind,
                state: view.state,
                start: units.at(item.ann.start),
                end: units.at(item.ann.end),
                line_start: item.ann.line_start,
                line_end: item.ann.line_end,
                summary: view.context,
                timestamp: item.ann.timestamp.clone(),
                messages,
            }
        })
        .collect();
    let out = Items {
        items,
        map: assigned.write.map(|m| m.to_json()),
    };
    serde_json::to_string(&out).map_err(|e| e.to_string())
}

/// JS entry point of [`review_items_json`].
#[wasm_bindgen(js_name = reviewItems)]
pub fn review_items(
    file: &str,
    text: &str,
    map_json: Option<String>,
    summary_source: &str,
    summary_width: usize,
    now: Option<f64>,
    ttl_days: Option<f64>,
) -> Result<String, JsError> {
    let whole = |name, v: Option<f64>| {
        v.map(|n| whole_number(name, n))
            .transpose()
            .map_err(|e| JsError::new(&e))
    };
    let (now, ttl_days) = (whole("now", now)?, whole("ttlDays", ttl_days)?);
    review_items_json(
        file,
        text,
        map_json.as_deref(),
        summary_source,
        summary_width,
        now,
        ttl_days,
    )
    .map_err(|e| JsError::new(&e))
}

/// State directory: the first non-blank `configured` value by priority, else
/// `.critique` under `base` (the Git root, else the cwd), as the CLI does.
/// Blank stands for unset (no optional strings in a JS array).
#[wasm_bindgen(js_name = stateDir)]
pub fn state_dir(base: Option<String>, configured: Vec<String>) -> String {
    let configured: Vec<_> = configured.iter().map(|v| Some(v.as_str())).collect();
    state::locate(state::STATE_DIR, &configured, base.as_deref())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Timestamp {
    unix_seconds: u64,
    offset_minutes: i32,
}

/// `{ unixSeconds, offsetMinutes }` of a review timestamp in any of the three
/// formats (optional leading `%`), as JSON; `undefined` when unreadable.
#[wasm_bindgen(js_name = parseTimestamp)]
pub fn parse_timestamp(value: &str) -> Option<String> {
    let t = timestamp::parse_review_timestamp(value)?;
    serde_json::to_string(&Timestamp {
        unix_seconds: t.unix_seconds,
        offset_minutes: t.offset_minutes,
    })
    .ok()
}

fn format(name: &str) -> Result<Format, String> {
    match name {
        "compact" => Ok(Format::Compact),
        "hangul" => Ok(Format::Hangul),
        "iso" => Ok(Format::Iso),
        other => Err(format!("unknown timestamp format: {other}")),
    }
}

/// `value` as a whole number: a JS number rather than a `u64`, which
/// wasm-bindgen maps to a `BigInt`; anything but a safe non-negative integer
/// is an error.
fn whole_number(name: &str, value: f64) -> Result<u64, String> {
    const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
    if !(0.0..=MAX_SAFE_INTEGER).contains(&value) || value.fract() != 0.0 {
        return Err(format!(
            "{name} is not a safe non-negative integer: {value}"
        ));
    }
    // Exact: checked above to be an integer in 0..=2^53-1.
    Ok(value as u64)
}

/// The instant `unix_seconds` (offset `offset_minutes`) rendered in `format`
/// (`compact`, `hangul` or `iso`).
///
/// Seconds come as a JS number rather than a `u64`, which wasm-bindgen maps
/// to a `BigInt`; anything but a safe non-negative integer is an error.
pub fn encode_timestamp_value(
    unix_seconds: f64,
    offset_minutes: i32,
    format_name: &str,
) -> Result<String, String> {
    let unix_seconds = whole_number("unixSeconds", unix_seconds)?;
    timestamp::encode(
        ReviewTimestamp {
            unix_seconds,
            offset_minutes,
        },
        format(format_name)?,
    )
    .map_err(|e| e.0)
}

/// JS entry point of [`encode_timestamp_value`].
#[wasm_bindgen(js_name = encodeTimestamp)]
pub fn encode_timestamp(
    unix_seconds: f64,
    offset_minutes: i32,
    format_name: &str,
) -> Result<String, JsError> {
    encode_timestamp_value(unix_seconds, offset_minutes, format_name).map_err(|e| JsError::new(&e))
}

/// `text` with its existing review timestamps rewritten in `format`, nothing
/// stamped (see [`scan::convert_timestamps`]).
pub fn convert_timestamps_text(text: &str, format_name: &str) -> Result<String, String> {
    scan::convert_timestamps(text, format(format_name)?).map(|(_, out)| out)
}

/// JS entry point of [`convert_timestamps_text`].
#[wasm_bindgen(js_name = convertTimestamps)]
pub fn convert_timestamps(text: &str, format_name: &str) -> Result<String, JsError> {
    convert_timestamps_text(text, format_name).map_err(|e| JsError::new(&e))
}

#[derive(Serialize)]
struct TimestampSpan<'a> {
    start: usize,
    end: usize,
    value: &'a str,
}

/// `[{ start, end, value }]` of the timestamp values the core recognizes (see
/// [`scan::timestamp_spans`]), UTF-16 offsets without the `%`, as JSON.
#[wasm_bindgen(js_name = timestampSpans)]
pub fn timestamp_spans(text: &str) -> String {
    let units = Utf16Index::new(text);
    let spans: Vec<_> = scan::timestamp_spans(text)
        .into_iter()
        .map(|(a, e)| TimestampSpan {
            start: units.at(a),
            end: units.at(e),
            value: &text[a..e],
        })
        .collect();
    serde_json::to_string(&spans).unwrap_or_else(|_| "[]".into())
}

/// File a target `path` of a reference in `source` designates, absolute and
/// `/`-separated, as the CLI run from `cwd` (with the Git root `git_root`)
/// resolves it; see `refs::target_file`.
#[wasm_bindgen(js_name = referenceTargetFile)]
pub fn reference_target_file(
    cwd: &str,
    source: &str,
    path: &str,
    git_root: Option<String>,
) -> String {
    refs::target_file(cwd, source, path, git_root.as_deref())
}

/// Lines `start..=end` (1-based, clamped) of `text` as a JSON array of
/// strings, the first `max_lines` then a truncation notice when there are
/// more (`0`: no limit), as `ref snapshots` writes them. Lines are JS numbers
/// (`f64`): a `usize` would wrap those past 2^32 to the first lines.
#[wasm_bindgen(js_name = referenceExcerpt)]
pub fn reference_excerpt(text: &str, start: f64, end: f64, max_lines: usize) -> String {
    // `as` saturates (NaN gives 0), like the line ranges the parser bounds.
    let range = refs::LineRange {
        start: start as u64,
        end: end as u64,
    };
    let lines = refs::limit_excerpt(&refs::excerpt(text, range), max_lines);
    serde_json::to_string(&lines).unwrap_or_else(|_| "[]".into())
}

#[derive(Serialize)]
struct LineRangeView {
    start: u64,
    end: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReferenceTarget {
    start: usize,
    end: usize,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    line_range: Option<LineRangeView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    review_id: Option<String>,
    canonical: String,
}

/// `[{ start, end, path, lineRange?, reviewId?, canonical }]` of every
/// reference target of `text`, in order, as JSON: UTF-16 range of the target,
/// its file with escapes resolved (`a\!b.md` is `a!b.md`; empty for a bare
/// `!id`), its lines (absent when invalid or none), its `!id` review-id hint
/// and its canonical form (path as written).
#[wasm_bindgen(js_name = referenceTargets)]
pub fn reference_targets(text: &str) -> String {
    let references = refs::collect_references(text);
    let units = Utf16Index::new(text);
    let targets: Vec<_> = references
        .iter()
        .flat_map(refs::target_spans)
        .map(|(a, e, target)| ReferenceTarget {
            start: units.at(a),
            end: units.at(e),
            path: target.path.clone(),
            line_range: target.line_range.map(|r| LineRangeView {
                start: r.start,
                end: r.end,
            }),
            review_id: target.review_id.clone(),
            canonical: refs::format_target(target).0,
        })
        .collect();
    serde_json::to_string(&targets).unwrap_or_else(|_| "[]".into())
}

/// Byte offsets of a text to UTF-16 offsets, from its non-ASCII chars alone:
/// counting from the start of the text for each of its items or spans is
/// quadratic, and a table of every byte costs as much as the scan.
struct Utf16Index {
    /// Per non-ASCII char: first byte, end, UTF-16 units before and after.
    wide: Vec<(usize, usize, usize, usize)>,
}

impl Utf16Index {
    fn new(text: &str) -> Self {
        let b = text.as_bytes();
        let mut wide = Vec::new();
        let (mut i, mut units) = (0, 0);
        while i < b.len() {
            if b[i] < 0x80 {
                i += 1;
                units += 1;
                continue;
            }
            // A lead byte: whole chars are skipped.
            let (len, width) = match b[i] {
                0xF0.. => (4, 2),
                0xE0.. => (3, 1),
                _ => (2, 1),
            };
            wide.push((i, i + len, units, units + width));
            i += len;
            units += width;
        }
        Self { wide }
    }

    /// Units before the char holding `byte`.
    fn at(&self, byte: usize) -> usize {
        let k = self.wide.partition_point(|&(start, ..)| start <= byte);
        match k.checked_sub(1).map(|k| self.wide[k]) {
            None => byte,
            Some((_, end, before, _)) if byte < end => before,
            Some((_, end, _, after)) => after + byte - end,
        }
    }

    fn span(&self, s: Span) -> SpanView {
        SpanView {
            start: self.at(s.start),
            end: self.at(s.end),
        }
    }
}

#[derive(Serialize)]
struct SpanView {
    start: usize,
    end: usize,
}

#[derive(Serialize)]
struct MessageSpansView {
    indent: SpanView,
    marker: SpanView,
    role: SpanView,
    #[serde(skip_serializing_if = "Option::is_none")]
    stamp: Option<SpanView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timestamp: Option<SpanView>,
    body: SpanView,
    #[serde(skip_serializing_if = "Option::is_none")]
    ok: Option<SpanView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MessageView {
    author: &'static str,
    line: usize,
    line_offset: usize,
    body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    timestamp: Option<String>,
    spans: MessageSpansView,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConversationView {
    start: usize,
    end: usize,
    state: &'static str,
    line_start: usize,
    line_end: usize,
    inline: bool,
    open: SpanView,
    close: SpanView,
    content: SpanView,
    messages: Vec<MessageView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AnnotationView {
    start: usize,
    end: usize,
    kind: &'static str,
    line_start: usize,
    line_end: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<&'static str>,
}

#[derive(Serialize)]
struct LayoutView {
    #[serde(skip_serializing_if = "Option::is_none")]
    conversations: Option<Vec<ConversationView>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    annotations: Option<Vec<AnnotationView>>,
}

fn message_view(index: &Utf16Index, m: layout::MessageLayout) -> MessageView {
    let s = m.spans;
    let span = |x: Span| index.span(x);
    MessageView {
        author: m.role.as_str(),
        line: m.line,
        line_offset: index.at(m.line_offset),
        body: m.body,
        timestamp: m.timestamp,
        spans: MessageSpansView {
            indent: span(s.indent),
            marker: span(s.marker),
            role: span(s.role),
            stamp: s.stamp.map(span),
            timestamp: s.timestamp.map(span),
            body: span(s.body),
            ok: s.ok.map(span),
        },
    }
}

fn conversation_view(index: &Utf16Index, c: layout::ConversationLayout) -> ConversationView {
    ConversationView {
        start: index.at(c.span.start),
        end: index.at(c.span.end),
        state: agent::status_name(c.status),
        line_start: c.line_start,
        line_end: c.line_end,
        inline: c.inline,
        open: index.span(c.open),
        close: index.span(c.close),
        content: index.span(c.content),
        messages: c
            .messages
            .into_iter()
            .map(|m| message_view(index, m))
            .collect(),
    }
}

/// [`layout::layout`] of `text` as JSON, offsets in UTF-16 units, states and
/// kinds named as in `list --json`; a part not selected is absent.
pub fn layout_json(text: &str, options: LayoutOptions) -> String {
    let index = Utf16Index::new(text);
    let laid = layout::layout(text, options);
    let view = LayoutView {
        conversations: laid.conversations.map(|all| {
            all.into_iter()
                .map(|c| conversation_view(&index, c))
                .collect()
        }),
        annotations: laid.annotations.map(|all| {
            all.into_iter()
                .map(|a| AnnotationView {
                    start: index.at(a.span.start),
                    end: index.at(a.span.end),
                    kind: a.kind.as_str(),
                    line_start: a.line_start,
                    line_end: a.line_end,
                    state: a.status.map(agent::status_name),
                })
                .collect()
        }),
    };
    serde_json::to_string(&view).unwrap_or_else(|_| "{}".into())
}

/// JS entry point of [`layout_json`]: both parts unless turned off.
#[wasm_bindgen(js_name = layout)]
pub fn layout_js(text: &str, conversations: Option<bool>, annotations: Option<bool>) -> String {
    layout_json(
        text,
        LayoutOptions {
            conversations: conversations.unwrap_or(true),
            annotations: annotations.unwrap_or(true),
        },
    )
}

/// [`layout::conversation_at`] the UTF-16 offset `at` of `text` as JSON:
/// the conversation's `{ start, end }`, `null`, or `{ error }` for an offset
/// [`byte_offset`] refuses.
pub fn conversation_at_json(text: &str, at: usize) -> String {
    let out = byte_offset(text, at)
        .map(|at| layout::conversation_at(text, at).map(|c| Utf16Index::new(text).span(c.span)));
    match out {
        Ok(view) => serde_json::to_string(&view),
        Err(error) => serde_json::to_string(&serde_json::json!({ "error": error })),
    }
    .unwrap_or_else(|_| "null".into())
}

/// JS entry point of [`conversation_at_json`].
#[wasm_bindgen(js_name = conversationAt)]
pub fn conversation_at_js(text: &str, at: usize) -> String {
    conversation_at_json(text, at)
}

#[derive(Serialize)]
struct DecorationsView {
    open: Vec<usize>,
    wip: Vec<usize>,
    handled: Vec<usize>,
    resolved: Vec<usize>,
    delimiters: Vec<usize>,
    agent: Vec<usize>,
    me: Vec<usize>,
    quick: Vec<usize>,
    stamps: Vec<usize>,
    oks: Vec<usize>,
    starts: Vec<usize>,
}

/// [`layout::decorations`] of `text` as JSON: per kind a flat array of
/// UTF-16 `start, end` pairs (`starts`: one offset per conversation). Flat
/// numbers keep parsing and validation cheap on every keystroke, where the
/// whole [`layout_json`] costs several times the scan.
pub fn decorations_json(text: &str) -> String {
    let index = Utf16Index::new(text);
    let d = layout::decorations(text);
    let flat = |spans: Vec<Span>| -> Vec<usize> {
        spans
            .into_iter()
            .flat_map(|s| [index.at(s.start), index.at(s.end)])
            .collect()
    };
    let view = DecorationsView {
        starts: d.starts.iter().map(|&s| index.at(s)).collect(),
        open: flat(d.open),
        wip: flat(d.wip),
        handled: flat(d.handled),
        resolved: flat(d.resolved),
        delimiters: flat(d.delimiters),
        agent: flat(d.agent),
        me: flat(d.me),
        quick: flat(d.quick),
        stamps: flat(d.stamps),
        oks: flat(d.oks),
    };
    serde_json::to_string(&view).unwrap_or_else(|_| "{}".into())
}

/// JS entry point of [`decorations_json`].
#[wasm_bindgen(js_name = decorations)]
pub fn decorations_js(text: &str) -> String {
    decorations_json(text)
}

#[derive(Serialize)]
struct DiagnosticView {
    start: usize,
    end: usize,
    severity: &'static str,
    code: &'static str,
    message: String,
}

/// `[{ start, end, severity, code, message }]` of the review-syntax
/// diagnostics of `text` ([`check::diagnostics`], what `critique check`
/// reports), UTF-16 offsets, as JSON.
pub fn diagnostics_json(text: &str) -> String {
    let index = Utf16Index::new(text);
    let found: Vec<_> = check::diagnostics(text)
        .into_iter()
        .map(|d| DiagnosticView {
            start: index.at(d.start),
            end: index.at(d.end),
            severity: d.severity.as_str(),
            code: d.code,
            message: d.message,
        })
        .collect();
    serde_json::to_string(&found).unwrap_or_else(|_| "[]".into())
}

/// JS entry point of [`diagnostics_json`].
#[wasm_bindgen(js_name = diagnostics)]
pub fn diagnostics_js(text: &str) -> String {
    diagnostics_json(text)
}

/// Byte offset of the UTF-16 offset `units` of `text`. An offset inside a
/// surrogate pair or past the end is an error: VS Code never produces one,
/// so failing loudly beats guessing.
pub fn byte_offset(text: &str, units: usize) -> Result<usize, String> {
    let mut seen = 0;
    for (byte, c) in text.char_indices() {
        if seen == units {
            return Ok(byte);
        }
        seen += c.len_utf16();
        if seen > units {
            return Err(format!("offset {units} is inside a surrogate pair"));
        }
    }
    if seen == units {
        Ok(text.len())
    } else {
        Err(format!("offset {units} is past the end ({seen})"))
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
enum ResolutionRequest {
    Apply,
    Cancel,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
enum NoteSyntaxRequest {
    Html,
    Discussion,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
enum ShapeRequest {
    Compact,
    Multiline,
}

#[derive(serde::Deserialize)]
enum MarkerRequest {
    #[serde(rename = "@")]
    Quick,
    #[serde(rename = "@me")]
    Me,
}

impl MarkerRequest {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Quick => "@",
            Self::Me => "@me",
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
enum WrapKindRequest {
    Addition,
    Deletion,
    Substitution,
    Highlight,
    Comment,
}

/// The instant to stamp, encoded by the core: JS has the clock and the
/// time zone.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StampRequest {
    unix_seconds: f64,
    offset_minutes: i32,
    format: String,
}

impl StampRequest {
    fn value(&self) -> Result<String, String> {
        encode_timestamp_value(self.unix_seconds, self.offset_minutes, &self.format)
    }
}

/// An edit request of the extension; offsets are UTF-16 (`at` the cursor,
/// `[start, end)` the selection).
#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum EditRequest {
    Resolve {
        at: usize,
        resolution: ResolutionRequest,
    },
    Create {
        start: usize,
        end: usize,
        syntax: NoteSyntaxRequest,
        shape: ShapeRequest,
        marker: MarkerRequest,
        body: String,
        stamp: Option<StampRequest>,
    },
    Wrap {
        start: usize,
        end: usize,
        kind: WrapKindRequest,
        stamp: Option<StampRequest>,
    },
    ToggleShape {
        at: usize,
    },
    Stamp {
        at: usize,
        stamp: StampRequest,
    },
    Reply {
        at: usize,
        body: String,
        marker: MarkerRequest,
        stamp: Option<StampRequest>,
    },
    HumanLine {
        at: usize,
        marker: MarkerRequest,
        stamp: Option<StampRequest>,
    },
    NewLine {
        at: usize,
        marker: MarkerRequest,
        stamp: Option<StampRequest>,
    },
    AddOk {
        at: usize,
        marker: MarkerRequest,
        stamp: Option<StampRequest>,
    },
    RemoveOk {
        at: usize,
    },
    Delete {
        at: usize,
    },
}

/// Byte range of the UTF-16 selection `[start, end)`.
fn byte_range(text: &str, start: usize, end: usize) -> Result<(usize, usize), String> {
    if start > end {
        return Err(format!("selection start {start} is after its end {end}"));
    }
    Ok((byte_offset(text, start)?, byte_offset(text, end)?))
}

fn stamp_value(stamp: Option<StampRequest>) -> Result<Option<String>, String> {
    stamp.map(|s| s.value()).transpose()
}

#[derive(Serialize)]
struct TextEditView {
    start: usize,
    end: usize,
    text: String,
}

#[derive(Serialize)]
struct EditView {
    edits: Vec<TextEditView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cursor: Option<usize>,
}

fn edit_text(text: &str, request: &str) -> Result<Option<EditView>, String> {
    let request: EditRequest = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let edit = match request {
        EditRequest::Resolve { at, resolution } => {
            let resolution = match resolution {
                ResolutionRequest::Apply => actions::Resolution::Apply,
                ResolutionRequest::Cancel => actions::Resolution::Cancel,
            };
            actions::resolve(text, byte_offset(text, at)?, resolution)
        }
        EditRequest::Create {
            start,
            end,
            syntax,
            shape,
            marker,
            body,
            stamp,
        } => {
            let (start, end) = byte_range(text, start, end)?;
            let stamp = stamp_value(stamp)?;
            let note = compose::Note {
                syntax: match syntax {
                    NoteSyntaxRequest::Html => Syntax::Html,
                    NoteSyntaxRequest::Discussion => Syntax::Discussion,
                },
                shape: match shape {
                    ShapeRequest::Compact => compose::Shape::Compact,
                    ShapeRequest::Multiline => compose::Shape::Multiline,
                },
                marker: marker.as_str(),
                body: &body,
                stamp: stamp.as_deref(),
            };
            Some(compose::create(text, start, end, &note))
        }
        EditRequest::Wrap {
            start,
            end,
            kind,
            stamp,
        } => {
            let (start, end) = byte_range(text, start, end)?;
            let kind = match kind {
                WrapKindRequest::Addition => Syntax::Addition,
                WrapKindRequest::Deletion => Syntax::Deletion,
                WrapKindRequest::Substitution => Syntax::Substitution,
                WrapKindRequest::Highlight => Syntax::Highlight,
                WrapKindRequest::Comment => Syntax::Comment,
            };
            let stamp = stamp_value(stamp)?;
            Some(compose::wrap(text, start, end, kind, stamp.as_deref()))
        }
        EditRequest::ToggleShape { at } => compose::toggle_shape(text, byte_offset(text, at)?),
        EditRequest::Stamp { at, stamp } => {
            actions::stamp(text, byte_offset(text, at)?, &stamp.value()?)
        }
        EditRequest::Reply {
            at,
            body,
            marker,
            stamp,
        } => {
            let at = byte_offset(text, at)?;
            let stamp = stamp_value(stamp)?;
            actions::reply(text, at, (marker.as_str(), stamp.as_deref()), &body)
        }
        EditRequest::HumanLine { at, marker, stamp } => {
            let at = byte_offset(text, at)?;
            let stamp = stamp_value(stamp)?;
            actions::human_line(text, at, (marker.as_str(), stamp.as_deref()))
        }
        EditRequest::NewLine { at, marker, stamp } => {
            let at = byte_offset(text, at)?;
            let stamp = stamp_value(stamp)?;
            actions::new_line(text, at, (marker.as_str(), stamp.as_deref()))
        }
        EditRequest::AddOk { at, marker, stamp } => {
            let at = byte_offset(text, at)?;
            let stamp = stamp_value(stamp)?;
            actions::add_ok(text, at, (marker.as_str(), stamp.as_deref()))
        }
        EditRequest::RemoveOk { at } => actions::remove_ok(text, byte_offset(text, at)?),
        EditRequest::Delete { at } => actions::delete(text, byte_offset(text, at)?),
    };
    let Some(edit) = edit else {
        return Ok(None);
    };
    let before = Utf16Index::new(text);
    let cursor = edit
        .cursor
        .map(|c| Utf16Index::new(&actions::apply_edits(text, &edit.edits)).at(c));
    let edits = edit
        .edits
        .into_iter()
        .map(|e| TextEditView {
            start: before.at(e.start),
            end: before.at(e.end),
            text: e.text,
        })
        .collect();
    Ok(Some(EditView { edits, cursor }))
}

/// Result of the edit `request` (JSON, a tagged `op`: `resolve { at,
/// resolution }`, `create { start, end, syntax, shape, marker, body, stamp
/// }`, `wrap { start, end, kind, stamp }`, `toggleShape { at }`, `stamp {
/// at, stamp }` (the message or annotation at `at`), `reply { at, body,
/// marker, stamp }` (no cursor; `null` for a blank body), `humanLine { at,
/// marker, stamp }` (a message to type, a trailing empty one reused: no
/// edit, the cursor at its body), `newLine { at, marker, stamp }` (`null`
/// where the editor breaks the line itself), `addOk { at, marker, stamp }`
/// (no edit when resolved already), `removeOk { at }` and `delete { at }`, a
/// stamp being `{ unixSeconds, offsetMinutes, format }` or, except for
/// `stamp`, `null`)
/// on `text`, as JSON: `{ edits: [{ start, end, text }], cursor? }` with
/// UTF-16 offsets (edits in document order, offsets of `text`; the cursor in
/// the edited text), `null` when there is nothing to do at `at`, or
/// `{ error }` for a request that cannot run.
pub fn edit_text_json(text: &str, request: &str) -> String {
    let out = match edit_text(text, request) {
        Ok(view) => serde_json::to_value(view),
        Err(error) => Ok(serde_json::json!({ "error": error })),
    };
    out.map(|v| v.to_string())
        .unwrap_or_else(|e| serde_json::json!({ "error": e.to_string() }).to_string())
}

/// JS entry point of [`edit_text_json`].
#[wasm_bindgen(js_name = editText)]
pub fn edit_text_js(text: &str, request: &str) -> String {
    edit_text_json(text, request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use critique_core::refmap::{Entry, LineRange, ReferenceMap, assign_persistent_ids};
    use critique_core::scan::collect_annotations;

    const NOW: u64 = 1_767_225_600;

    const TEXT: &str = "intro @me hi\n<!-- @agent%1VB66I0Y question\n@me answer -->\n{++%1VB66I0Y|add++} {>> note <<} {?? plain ??} {~~a~>b~~}\n";

    fn parse(json: &str) -> serde_json::Value {
        serde_json::from_str(json).unwrap()
    }

    fn ids(out: &serde_json::Value) -> Vec<String> {
        out["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn ids_without_a_map_are_the_historical_ts_values() {
        let out =
            parse(&review_items_json("doc.md", TEXT, None, "payload", 80, None, None).unwrap());
        assert_eq!(
            ids(&out),
            [
                "rvw_BvdxQ04WLz7",
                "rvw_3EuaiDCHDmU",
                "rvw_CGccweYElFj",
                "rvw_LG6BK88trzG",
                "rvw_EjacHmOUF4g"
            ]
        );
    }

    #[test]
    fn a_write_purges_orphans_older_than_the_ttl() {
        let day = 86_400;
        let first = parse(
            &review_items_json(
                "a.md",
                "{>> a <<}\n\n{>> b <<}\n",
                None,
                "payload",
                80,
                Some(NOW),
                None,
            )
            .unwrap(),
        );
        let created = first["map"].as_str().unwrap().to_string();
        let orphaned = parse(
            &review_items_json(
                "a.md",
                "{>> a <<}\n",
                Some(&created),
                "payload",
                80,
                Some(NOW),
                None,
            )
            .unwrap(),
        );
        let orphaned = orphaned["map"].as_str().unwrap().to_string();
        // A new item makes the next call write the map, which runs the purge.
        let text = "{>> a <<}\n\nOther.\n\n{>> c <<}\n";
        let entries = |ttl: Option<u64>| {
            let out = parse(
                &review_items_json(
                    "a.md",
                    text,
                    Some(&orphaned),
                    "payload",
                    80,
                    Some(NOW + 90 * day),
                    ttl,
                )
                .unwrap(),
            );
            let map = parse(out["map"].as_str().unwrap());
            map["entries"].as_object().unwrap().len()
        };
        assert_eq!(entries(None), 2, "default TTL: 90 days");
        assert_eq!(entries(Some(91)), 3);
        assert_eq!(entries(Some(0)), 3, "0 disables the purge");
    }

    #[test]
    fn ids_and_map_equal_the_core_assignment_used_by_the_cli() {
        // With a clock, entry dates included.
        let text = "😀 {>> é <<} and {?? @me 🎉 ??}\n{>> é <<}";
        let core = assign_persistent_ids(
            "a/b.md",
            text,
            &collect_annotations(text),
            &ReferenceMap::default(),
            Some(NOW),
        );
        let out = parse(
            &review_items_json("a/b.md", text, None, "payload", 80, Some(NOW), None).unwrap(),
        );
        assert_eq!(ids(&out), core.ids);
        let map = core.write.map(|m| m.to_json());
        assert!(
            map.as_deref()
                .is_some_and(|m| m.contains("\"createdAt\": 1767225600"))
        );
        assert_eq!(out["map"].as_str(), map.as_deref());
    }

    /// `map` plus an id of `other.md` sharing the 6 first characters of `id`.
    fn with_lookalike(map: ReferenceMap, id: &str) -> String {
        let mut map = map;
        let lookalike = format!("{}zzzzzz", &id[..critique_core::ids::PREFIX.len() + 6]);
        let entry = Entry {
            created_at: None,
            orphaned_at: None,
            file: "other.md".into(),
            range: LineRange {
                start_line: 1,
                end_line: 1,
            },
            mrfi: String::new(),
        };
        map.entries.0.push((lookalike, entry));
        map.to_json()
    }

    #[test]
    fn short_ids_are_unique_across_the_files_of_the_map() {
        let alone =
            parse(&review_items_json("doc.md", TEXT, None, "payload", 80, None, None).unwrap());
        let id = alone["items"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(alone["items"][0]["shortId"].as_str().unwrap().len(), 6);
        let written = ReferenceMap::parse(alone["map"].as_str().unwrap()).unwrap();
        // First call (the map gets this file's entries) and later calls (map
        // unchanged): the lookalike of another file lengthens the short id.
        for map in [ReferenceMap::default(), written] {
            let out = review_items_json(
                "doc.md",
                TEXT,
                Some(&with_lookalike(map, &id)),
                "payload",
                80,
                None,
                None,
            )
            .unwrap();
            let out = parse(&out);
            assert_eq!(out["items"][0]["id"], id.as_str());
            let short = out["items"][0]["shortId"].as_str().unwrap();
            assert!(short.len() > 6, "{short}");
            assert!(id[critique_core::ids::PREFIX.len()..].starts_with(short));
            assert_eq!(out["items"][1]["shortId"], alone["items"][1]["shortId"]);
        }
    }

    #[test]
    fn offsets_are_utf16_units() {
        let text = "😀 {>> é <<}";
        let out = parse(&review_items_json("a.md", text, None, "payload", 80, None, None).unwrap());
        let item = &out["items"][0];
        let (start, end) = (
            item["start"].as_u64().unwrap() as usize,
            item["end"].as_u64().unwrap() as usize,
        );
        let units: Vec<u16> = text.encode_utf16().collect();
        assert_eq!(String::from_utf16(&units[start..end]).unwrap(), "{>> é <<}");
        assert_eq!(start, 3, "the emoji is two UTF-16 units");
    }

    #[test]
    fn the_utf16_index_maps_each_byte_to_the_units_before_its_char() {
        let text = "a é € 😀\r\n{>> ✓ <<}😀";
        let index = Utf16Index::new(text);
        for byte in 0..=text.len() {
            let start = (0..=byte).rev().find(|&b| text.is_char_boundary(b));
            let expected = text[..start.unwrap()].encode_utf16().count();
            assert_eq!(index.at(byte), expected, "byte {byte}");
        }
    }

    #[test]
    fn items_carry_kind_state_lines_timestamp_and_messages() {
        let out =
            parse(&review_items_json("doc.md", TEXT, None, "payload", 80, None, None).unwrap());
        let conversation = &out["items"][0];
        assert_eq!(conversation["kind"], "conversation");
        assert_eq!(conversation["state"], "handled");
        assert_eq!(conversation["lineStart"], 2);
        assert_eq!(conversation["lineEnd"], 3);
        assert_eq!(conversation["messages"][0]["author"], "@agent");
        assert_eq!(conversation["messages"][0]["timestamp"], "1VB66I0Y");
        assert_eq!(conversation["messages"][1]["body"], "answer");
        let addition = &out["items"][1];
        assert_eq!(addition["kind"], "addition");
        assert_eq!(addition["state"], "annotation");
        assert_eq!(addition["timestamp"], "1VB66I0Y");
        assert!(addition.get("messages").is_none());
    }

    #[test]
    fn messages_read_escaped_delimiters_unescaped() {
        let text = "<!-- @agent a --\\> b -->\n";
        let out =
            parse(&review_items_json("doc.md", text, None, "payload", 80, None, None).unwrap());
        assert_eq!(out["items"][0]["messages"][0]["body"], "a --> b");
        assert_eq!(out["items"][0]["summary"], "@agent a --> b");
    }

    #[test]
    fn map_is_null_once_written_back() {
        let first =
            parse(&review_items_json("doc.md", TEXT, None, "payload", 80, None, None).unwrap());
        let map = first["map"].as_str().unwrap().to_string();
        let again = parse(
            &review_items_json("doc.md", TEXT, Some(&map), "payload", 80, None, None).unwrap(),
        );
        assert_eq!(ids(&again), ids(&first));
        assert!(again["map"].is_null());
    }

    #[test]
    fn an_id_assigned_before_ref_prefixes_were_stripped_is_kept_by_the_map() {
        // Before ref%ts: was stripped from the anchor, this item (no own
        // timestamp) hashed to rvw_H8Lsc07bJNL; a map written then keeps it.
        let text = "x {>> see <!-- ref%1VB66I0Y: a.md:1 --> <<}\n";
        let first =
            parse(&review_items_json("doc.md", text, None, "payload", 80, None, None).unwrap());
        let fresh = ids(&first)[0].clone();
        assert_ne!(fresh, "rvw_H8Lsc07bJNL");
        let old_map = first["map"]
            .as_str()
            .unwrap()
            .replace(&fresh, "rvw_H8Lsc07bJNL");
        let converted = convert_timestamps_text(text, "iso").unwrap();
        assert_ne!(converted, text);
        for doc in [text, converted.as_str()] {
            let out = parse(
                &review_items_json("doc.md", doc, Some(&old_map), "payload", 80, None, None)
                    .unwrap(),
            );
            assert_eq!(ids(&out), ["rvw_H8Lsc07bJNL"]);
        }
    }

    #[test]
    fn a_conversation_id_assigned_before_ref_prefixes_were_stripped_is_kept() {
        // Before ref%ts: was stripped from the first message, this
        // untimestamped conversation hashed to rvw_CH8cOiYo4z7.
        let text = "{?? @me see <!-- ref%1VB66I0Y: a.md:1 --> ??}\n";
        let first =
            parse(&review_items_json("doc.md", text, None, "payload", 80, None, None).unwrap());
        let fresh = ids(&first)[0].clone();
        assert_ne!(fresh, "rvw_CH8cOiYo4z7");
        let old_map = first["map"]
            .as_str()
            .unwrap()
            .replace(&fresh, "rvw_CH8cOiYo4z7");
        let converted = convert_timestamps_text(text, "iso").unwrap();
        assert_ne!(converted, text);
        for doc in [text, converted.as_str()] {
            let out = parse(
                &review_items_json("doc.md", doc, Some(&old_map), "payload", 80, None, None)
                    .unwrap(),
            );
            assert_eq!(ids(&out), ["rvw_CH8cOiYo4z7"]);
        }
    }

    #[test]
    fn a_blank_map_is_no_map() {
        assert_eq!(
            review_items_json("doc.md", TEXT, Some("  "), "payload", 80, None, None),
            review_items_json("doc.md", TEXT, None, "payload", 80, None, None)
        );
    }

    #[test]
    fn persistent_ids_follow_the_ranked_pass_two_like_the_cli() {
        // Same scenario as the black-box case `drift/pass-two-closest-stored-reference`.
        let map = r#"{"version":1,"entries":{
"rvw_coarse":{"file":"doc.md","range":{"startLine":100,"endLine":100},"mrfi":"~{v0;r=1:1-3:15;p=h1[1];fh=xxh64:AjAXQ728;hh=smh64:523f49688a480c0b;ctx=suf:rzWtdMwJ;doc=smh64:523f49688a480c0b}"},
"rvw_own":{"file":"doc.md","range":{"startLine":100,"endLine":100},"mrfi":"~{v0;r=3:1-3:15;p=h1[1]/p[1];fh=xxh64:FhAKPVpE;hh=smh64:523f49688a480c0b;ctx=pre:XwovWhJk,suf:rzWtdMwJ;doc=smh64:523f49688a480c0b}"}}}"#;
        let out = parse(
            &review_items_json(
                "doc.md",
                "# T\n\nonly {>> b <<}\n",
                Some(map),
                "payload",
                80,
                None,
                None,
            )
            .unwrap(),
        );
        assert_eq!(ids(&out), ["rvw_own"]);
        assert_eq!(out["items"][0]["shortId"], "own");
    }

    #[test]
    fn crlf_and_lone_cr_give_the_lf_lines_and_ids() {
        let lf = parse(
            &review_items_json(
                "d.md",
                "a\nb\n{?? @me x ??}\n",
                None,
                "payload",
                80,
                None,
                None,
            )
            .unwrap(),
        );
        for eol in ["\r\n", "\r"] {
            let text = format!("a{eol}b{eol}{{?? @me x ??}}{eol}");
            let out =
                parse(&review_items_json("d.md", &text, None, "payload", 80, None, None).unwrap());
            assert_eq!(out["items"][0]["lineStart"], 3);
            assert_eq!(out["items"][0]["id"], lf["items"][0]["id"]);
            let start = out["items"][0]["start"].as_u64().unwrap() as usize;
            assert_eq!(start, 2 + 2 * eol.len());
        }
    }

    #[test]
    fn summaries_follow_the_given_options() {
        let summaries = |source, width| {
            let out =
                parse(&review_items_json("doc.md", TEXT, None, source, width, None, None).unwrap());
            out["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| i["summary"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            summaries("payload", 80),
            [
                "@agent%1VB66I0Y question @me answer",
                "add",
                "note",
                "plain",
                "a -> b"
            ]
        );
        assert_eq!(summaries("display", 10)[1], "{++%202...");
    }

    #[test]
    fn an_unknown_summary_source_is_an_error() {
        assert!(review_items_json("doc.md", TEXT, None, "raw", 80, None, None).is_err());
    }

    #[test]
    fn ids_already_in_the_map_are_kept() {
        // Earlier extension builds minted plain `{?? ??}` ids as conversations,
        // so they differ from what the core mints today.
        let first =
            parse(&review_items_json("doc.md", TEXT, None, "payload", 80, None, None).unwrap());
        let minted = first["items"][3]["id"].as_str().unwrap();
        let map = first["map"]
            .as_str()
            .unwrap()
            .replace(minted, "rvw_fromOldPanel");
        let out = parse(
            &review_items_json("doc.md", TEXT, Some(&map), "payload", 80, None, None).unwrap(),
        );
        assert_eq!(out["items"][3]["kind"], "discussion");
        assert_eq!(out["items"][3]["id"], "rvw_fromOldPanel");
        assert!(out["map"].is_null());
    }

    #[test]
    fn an_invalid_map_is_an_error() {
        assert!(
            review_items_json("doc.md", TEXT, Some("{not json"), "payload", 80, None, None)
                .is_err()
        );
    }

    #[test]
    fn state_dir_is_the_first_non_blank_configured_value_else_the_default() {
        let dir = |configured: &[&str]| {
            let configured = configured.iter().map(ToString::to_string).collect();
            state_dir(Some("/repo".to_string()), configured)
        };
        assert_eq!(dir(&[]), "/repo/.critique");
        assert_eq!(dir(&["", " "]), "/repo/.critique");
        assert_eq!(dir(&["", "env/", "x"]), "env/");
        assert_eq!(state_dir(None, Vec::new()), ".critique");
    }

    const T: f64 = 1_767_225_600.0; // 2026-01-01T00:00:00Z

    #[test]
    fn timestamps_parse_from_any_format_with_an_optional_percent() {
        let expected = Some(r#"{"unixSeconds":1767225600,"offsetMinutes":60}"#.to_string());
        for value in [
            "1VB66I0Y",
            "%갚뚭씀갼",
            "2026-01-01T01:00:00+01:00",
            "%2026-01-01T01:00:00+0100",
        ] {
            assert_eq!(parse_timestamp(value), expected, "{value}");
        }
        assert_eq!(parse_timestamp("nope"), None);
        assert_eq!(parse_timestamp("2026-02-30T00:00:00Z"), None);
    }

    #[test]
    fn timestamps_encode_in_each_format() {
        let encode = |format| encode_timestamp_value(T, 60, format);
        assert_eq!(encode("compact").unwrap(), "1VB66I0Y");
        assert_eq!(encode("hangul").unwrap(), "갚뚭씀갼");
        assert_eq!(encode("iso").unwrap(), "2026-01-01T01:00:00+01:00");
        assert!(encode("none").is_err());
    }

    #[test]
    fn timestamps_reject_seconds_that_are_not_a_valid_instant() {
        for seconds in [-1.0, 0.5, f64::NAN, f64::INFINITY, 1e300] {
            assert!(
                encode_timestamp_value(seconds, 0, "iso").is_err(),
                "{seconds}"
            );
        }
        // Past the 6 base62 digits of the compact epoch.
        assert!(encode_timestamp_value(253_370_764_800.0, 0, "compact").is_err());
    }

    #[test]
    fn timestamp_conversion_is_the_core_one() {
        let text = "<!-- @agent%1VB66I0Y q\n@me a -->\n{++%갚뚭씀갼|x++} 50%discount\n";
        for format in ["compact", "hangul", "iso"] {
            let core_format = match format {
                "compact" => critique_core::timestamp::Format::Compact,
                "hangul" => critique_core::timestamp::Format::Hangul,
                _ => critique_core::timestamp::Format::Iso,
            };
            assert_eq!(
                convert_timestamps_text(text, format).unwrap(),
                critique_core::scan::convert_timestamps(text, core_format)
                    .unwrap()
                    .1
            );
        }
        assert_eq!(
            convert_timestamps_text(text, "iso").unwrap(),
            "<!-- @agent%2026-01-01T01:00:00+01:00 q\n@me a -->\n{++%2026-01-01T01:00:00+01:00|x++} 50%discount\n"
        );
        assert!(convert_timestamps_text(text, "none").is_err());
    }
}

#[cfg(test)]
mod spans_tests {
    use super::*;

    fn parse(json: &str) -> serde_json::Value {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn timestamp_spans_are_utf16_with_their_value() {
        let text = "😀 <!-- @me%1VB66I0Y x --> 50%discount {++%갚뚭씀갼|y++}";
        assert_eq!(
            parse(&timestamp_spans(text)),
            serde_json::json!([
                {"start": 12, "end": 20, "value": "1VB66I0Y"},
                {"start": 43, "end": 47, "value": "갚뚭씀갼"},
            ])
        );
    }

    #[test]
    fn reference_targets_are_utf16_with_their_canonical_form() {
        let text = "😀 <!-- ref: é.md:L2-3~abc; b.md -->";
        assert_eq!(
            parse(&reference_targets(text)),
            serde_json::json!([
                {
                    "start": 13,
                    "end": 26,
                    "path": "é.md",
                    "lineRange": {"start": 2, "end": 3},
                    "canonical": "é.md:2-3~abc",
                },
                {"start": 28, "end": 32, "path": "b.md", "canonical": "b.md"},
            ])
        );
    }

    #[test]
    fn reference_targets_expose_their_review_id() {
        let text = "<!-- ref: a.md:3!Dx5i; !rvw_x -->";
        assert_eq!(
            parse(&reference_targets(text)),
            serde_json::json!([
                {
                    "start": 10,
                    "end": 21,
                    "path": "a.md",
                    "lineRange": {"start": 3, "end": 3},
                    "reviewId": "Dx5i",
                    "canonical": "a.md:3!Dx5i",
                },
                {"start": 23, "end": 29, "path": "", "reviewId": "rvw_x", "canonical": "!rvw_x"},
            ])
        );
    }

    #[test]
    fn reference_targets_resolve_escapes_in_the_path_only() {
        let targets = parse(&reference_targets(r"<!-- ref: a\!b.md:3 -->"));
        assert_eq!(targets[0]["path"], "a!b.md");
        assert_eq!(targets[0]["canonical"], r"a\!b.md:3");
    }

    #[test]
    fn reference_targets_with_unparsed_text_have_no_lines() {
        let targets = parse(&reference_targets("<!-- ref: a.md:3 junk!x -->"));
        assert_eq!(targets[0].get("lineRange"), None);
        assert_eq!(targets[0].get("reviewId"), None);
    }

    #[test]
    fn reference_target_files_follow_the_cli() {
        let root = Some("/w".to_string());
        assert_eq!(
            reference_target_file("/w", "/w/sub/d.md", "x.md", root.clone()),
            "/w/x.md"
        );
        assert_eq!(
            reference_target_file("/w", "/w/sub/d.md", "./x.md", root),
            "/w/sub/x.md"
        );
        assert_eq!(
            reference_target_file("/w", "/w/sub/d.md", "x.md", None),
            "/w/sub/x.md"
        );
        assert_eq!(
            reference_target_file("C:\\w", "C:\\w\\d.md", "../x.md", None),
            "C:/x.md"
        );
    }

    #[test]
    fn reference_excerpts_are_limited_lines() {
        let text = "a\r\nb\rc\nd\n";
        assert_eq!(
            parse(&reference_excerpt(text, 2.0, 3.0, 0)),
            serde_json::json!(["b", "c"])
        );
        assert_eq!(
            parse(&reference_excerpt(text, 1.0, 4.0, 2)),
            serde_json::json!(["a", "b", "[ref snapshot truncated: 2 lines omitted]"])
        );
        assert_eq!(
            parse(&reference_excerpt(text, 9.0, 9.0, 2)),
            serde_json::json!([])
        );
    }

    fn both() -> LayoutOptions {
        LayoutOptions::default()
    }

    #[test]
    fn layout_offsets_are_utf16_units() {
        let text = "😀 é\n<!-- @agent%1VB66I0Y 🙂 q\n  @me ok -->\n";
        let out = parse(&layout_json(text, both()));
        let units: Vec<u16> = text.encode_utf16().collect();
        let at = |v: &serde_json::Value| {
            let (a, e) = (v["start"].as_u64().unwrap(), v["end"].as_u64().unwrap());
            String::from_utf16(&units[a as usize..e as usize]).unwrap()
        };
        let c = &out["conversations"][0];
        assert_eq!(at(c), "<!-- @agent%1VB66I0Y 🙂 q\n  @me ok -->");
        assert_eq!(c["state"], "resolved");
        assert_eq!(
            (c["lineStart"].as_u64(), c["lineEnd"].as_u64()),
            (Some(2), Some(3))
        );
        assert_eq!(c["inline"], false);
        assert_eq!(
            (at(&c["open"]), at(&c["close"])),
            ("<!--".into(), "-->".into())
        );
        let m = &c["messages"];
        assert_eq!(m[0]["author"], "@agent");
        assert_eq!(m[0]["line"], 2);
        assert_eq!(m[0]["lineOffset"], 5);
        assert_eq!(m[0]["body"], "🙂 q");
        assert_eq!(m[0]["timestamp"], "1VB66I0Y");
        let spans = &m[0]["spans"];
        assert_eq!(
            [
                at(&spans["marker"]),
                at(&spans["role"]),
                at(&spans["stamp"]),
                at(&spans["timestamp"]),
                at(&spans["body"])
            ],
            ["@agent%1VB66I0Y", "@agent", "%1VB66I0Y", "1VB66I0Y", "🙂 q"]
        );
        assert!(spans.get("ok").is_none());
        let spans = &m[1]["spans"];
        assert_eq!(
            (at(&spans["indent"]), at(&spans["ok"])),
            ("  ".into(), "ok".into())
        );
        assert!(spans.get("stamp").is_none() && m[1].get("timestamp").is_none());
        let a = &out["annotations"][0];
        assert_eq!(
            (a["kind"].as_str(), a["lineStart"].as_u64()),
            (Some("conversation"), Some(2))
        );
        assert_eq!(at(a), at(c));
    }

    #[test]
    fn layout_gives_conversation_states_and_message_spans() {
        let text = "😀 {>> c <<} <!-- @agent 🙂 q @me  -->";
        let out = parse(&layout_json(text, both()));
        let states: Vec<_> = out["annotations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.get("state").and_then(|s| s.as_str()))
            .collect();
        assert_eq!(states, [None, Some("wip")]);
        let units: Vec<u16> = text.encode_utf16().collect();
        let m = &out["conversations"][0]["messages"];
        let body = &m[0]["spans"]["body"];
        let (a, e) = (
            body["start"].as_u64().unwrap(),
            body["end"].as_u64().unwrap(),
        );
        assert_eq!(
            String::from_utf16(&units[a as usize..e as usize]).unwrap(),
            "🙂 q"
        );
        let keys: Vec<_> = m[1]["spans"].as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["body", "indent", "marker", "role"]);
    }

    #[test]
    fn conversation_at_takes_and_gives_utf16_offsets() {
        let text = "😀 <!-- @agent q --><!-- @agent 🙂 r --> {++x++}";
        let units: Vec<u16> = text.encode_utf16().collect();
        let utf16 = |s: &str| text[..text.find(s).unwrap()].encode_utf16().count();
        let r = utf16("<!-- @agent 🙂");
        let out = parse(&conversation_at_json(text, r));
        let end = r + "<!-- @agent 🙂 r -->".encode_utf16().count();
        assert_eq!(out, serde_json::json!({ "start": r, "end": end }));
        assert_eq!(
            String::from_utf16(&units[r..end]).unwrap(),
            "<!-- @agent 🙂 r -->"
        );
        let q = parse(&conversation_at_json(text, utf16("@agent q")));
        assert_eq!(q["start"].as_u64(), Some(3));
        assert!(parse(&conversation_at_json(text, utf16("x++}"))).is_null());
        assert!(parse(&conversation_at_json(text, 0)).is_null());
        for at in [1, units.len() + 1] {
            assert!(
                parse(&conversation_at_json(text, at))["error"].is_string(),
                "{at}"
            );
        }
    }

    #[test]
    fn layout_lines_count_crlf_and_lone_cr() {
        for eol in ["\r\n", "\r"] {
            let text = format!("é{eol}{eol}{{>> c <<}}{eol}<!--{eol}@agent q{eol}-->{eol}");
            let out = parse(&layout_json(&text, both()));
            let lines: Vec<_> = out["annotations"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| {
                    (
                        a["lineStart"].as_u64().unwrap(),
                        a["lineEnd"].as_u64().unwrap(),
                    )
                })
                .collect();
            assert_eq!(lines, [(3, 3), (4, 6)], "{text:?}");
            let m = &out["conversations"][0]["messages"][0];
            assert_eq!(m["line"], 5);
            let offset = text.find("@agent").unwrap() - 1;
            assert_eq!(m["lineOffset"].as_u64(), Some(offset as u64), "{text:?}");
        }
    }

    #[test]
    fn layout_leaves_out_what_is_not_selected() {
        let text = "{>> c <<} <!-- @agent q -->";
        let only = |conversations, annotations| {
            let out = parse(&layout_json(
                text,
                LayoutOptions {
                    conversations,
                    annotations,
                },
            ));
            (
                out.get("conversations").is_some(),
                out.get("annotations").is_some(),
            )
        };
        assert_eq!(only(true, false), (true, false));
        assert_eq!(only(false, true), (false, true));
        assert_eq!(only(false, false), (false, false));
    }

    #[test]
    fn decorations_are_flat_utf16_pairs_per_kind() {
        let text = "😀 <!-- @agent%1VB66I0Y 🙂 q\n@me ok -->\n{?? @ ??}\n{~~%갚뚭씀갼|é~>a~~}";
        let out = parse(&decorations_json(text));
        let units: Vec<u16> = text.encode_utf16().collect();
        let texts = |key: &str| -> Vec<String> {
            let flat: Vec<usize> = out[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as usize)
                .collect();
            flat.chunks(2)
                .map(|p| String::from_utf16(&units[p[0]..p[1]]).unwrap())
                .collect()
        };
        assert_eq!(texts("resolved"), ["@agent%1VB66I0Y 🙂 q\n@me ok "]);
        assert_eq!(texts("wip"), ["@ "]);
        assert!(texts("open").is_empty() && texts("handled").is_empty());
        assert_eq!(texts("delimiters"), ["<!--", "-->", "{??", "??}"]);
        assert_eq!(
            (texts("agent"), texts("me"), texts("quick")),
            (vec!["@agent".into()], vec!["@me".into()], vec!["@".into()])
        );
        assert_eq!(texts("stamps"), ["%1VB66I0Y", "%갚뚭씀갼"]);
        assert_eq!(texts("oks"), ["ok"]);
        assert_eq!(out["starts"], serde_json::json!([3, 40]));
    }

    #[test]
    fn diagnostics_are_utf16_with_their_severity_code_and_message() {
        let text = "😀 x -->\r\n{?? @me%2026-02-30T00:00:00Z é ??}\r\n<!-- 🙂";
        let out = parse(&diagnostics_json(text));
        let units: Vec<u16> = text.encode_utf16().collect();
        let found: Vec<_> = out
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                let (a, e) = (d["start"].as_u64().unwrap(), d["end"].as_u64().unwrap());
                (
                    d["severity"].as_str().unwrap().to_string(),
                    d["code"].as_str().unwrap().to_string(),
                    String::from_utf16(&units[a as usize..e as usize]).unwrap(),
                )
            })
            .collect();
        let core: Vec<_> = critique_core::check::diagnostics(text)
            .into_iter()
            .map(|d| {
                (
                    d.severity.as_str().to_string(),
                    d.code.to_string(),
                    text[d.start..d.end].to_string(),
                )
            })
            .collect();
        assert_eq!(found, core);
        assert!(
            found
                .iter()
                .any(|(s, c, t)| s == "error" && c == "unclosed-block" && t == "<!--")
        );
        assert!(found.iter().any(|(_, c, _)| c == "dangling-closer"));
        let messages: Vec<_> = critique_core::check::diagnostics(text)
            .into_iter()
            .map(|d| d.message)
            .collect();
        let got: Vec<_> = out
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["message"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(got, messages);
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;

    fn parse(json: &str) -> serde_json::Value {
        serde_json::from_str(json).unwrap()
    }

    fn resolve(text: &str, at: usize, resolution: &str) -> serde_json::Value {
        parse(&edit_text_json(
            text,
            &format!(r#"{{"op":"resolve","at":{at},"resolution":"{resolution}"}}"#),
        ))
    }

    /// `text` (as UTF-16) with the edits of `result` applied.
    fn applied(text: &str, result: &serde_json::Value) -> String {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        for e in result["edits"].as_array().unwrap().iter().rev() {
            let (a, b) = (e["start"].as_u64().unwrap(), e["end"].as_u64().unwrap());
            let new: Vec<u16> = e["text"].as_str().unwrap().encode_utf16().collect();
            units.splice(a as usize..b as usize, new);
        }
        String::from_utf16(&units).unwrap()
    }

    #[test]
    fn byte_offsets_come_from_utf16_offsets() {
        let text = "a😀é\r\nb\rc";
        // a(1) 😀(2 units, 4 bytes) é(1, 2) \r\n b \r c
        let expected = [0, 1, 5, 7, 8, 9, 10, 11, 12];
        for (unit, byte) in [0, 1, 3, 4, 5, 6, 7, 8, 9].into_iter().zip(expected) {
            assert_eq!(byte_offset(text, unit), Ok(byte), "unit {unit}");
        }
    }

    #[test]
    fn a_utf16_offset_inside_a_surrogate_pair_or_past_the_end_is_an_error() {
        assert!(byte_offset("a😀b", 2).is_err());
        assert!(byte_offset("a😀b", 5).is_err());
        assert!(byte_offset("", 1).is_err());
        assert_eq!(byte_offset("", 0), Ok(0));
    }

    #[test]
    fn resolve_edits_and_cursor_are_utf16() {
        let text = "😀 {~~é~>𝄞x~~} z";
        let out = resolve(text, 5, "apply");
        assert_eq!(
            out,
            serde_json::json!({
                "edits": [{ "start": 3, "end": 15, "text": "𝄞x" }],
                "cursor": 6,
            })
        );
        assert_eq!(applied(text, &out), "😀 𝄞x z");
        let out = resolve(text, 3, "cancel");
        assert_eq!(applied(text, &out), "😀 é z");
        assert_eq!(out["cursor"], 4);
    }

    #[test]
    fn resolve_counts_crlf_and_lone_cr_as_their_units() {
        for eol in ["\r\n", "\r", "\n"] {
            let text = format!("a{eol}{{++b{eol}c++}}{eol}<!--{eol}@agent q{eol}-->{eol}");
            let start = 1 + eol.len();
            let out = resolve(&text, start + 1, "apply");
            assert_eq!(
                applied(&text, &out),
                format!("a{eol}b{eol}c{eol}<!--{eol}@agent q{eol}-->{eol}")
            );
            let conversation = text.find("<!--").unwrap();
            let out = resolve(&text, conversation + 2, "cancel");
            assert_eq!(
                applied(&text, &out),
                format!("a{eol}{{++b{eol}c++}}{eol}{eol}")
            );
        }
    }

    #[test]
    fn nothing_to_resolve_is_null() {
        assert_eq!(resolve("a {++b++} c", 0, "apply"), serde_json::Value::Null);
        assert_eq!(resolve("`{++b++}`", 3, "apply"), serde_json::Value::Null);
    }

    fn request(text: &str, json: serde_json::Value) -> serde_json::Value {
        parse(&edit_text_json(text, &json.to_string()))
    }

    const STAMP: f64 = 1_767_259_800.0;

    fn compact_stamp() -> String {
        encode_timestamp_value(STAMP, 60, "compact").unwrap()
    }

    #[test]
    fn create_takes_a_utf16_selection_and_gives_utf16_edits() {
        // 😀 is two units: the selection `é𝄞` is [3, 6).
        let text = "😀 é𝄞 z";
        let out = request(
            text,
            serde_json::json!({
                "op": "create", "start": 3, "end": 6, "syntax": "html",
                "shape": "compact", "marker": "@", "body": "", "stamp": null,
            }),
        );
        assert_eq!(applied(text, &out), "😀 {==é𝄞==}<!-- @  --> z");
        assert_eq!(out["edits"][0]["start"], 3);
        assert_eq!(out["edits"][0]["end"], 6);
        // After `😀 {==é𝄞==}<!-- @ `: 2 + 1 + 3 + 3 + 3 + 5 + 2 units.
        assert_eq!(out["cursor"], 19);
    }

    #[test]
    fn create_stamps_with_the_core_encoding() {
        let text = "- a\r\n";
        let out = request(
            text,
            serde_json::json!({
                "op": "create", "start": 1, "end": 1, "syntax": "discussion",
                "shape": "multiline", "marker": "@me", "body": "ok",
                "stamp": { "unixSeconds": STAMP, "offsetMinutes": 60, "format": "compact" },
            }),
        );
        let ts = compact_stamp();
        assert_eq!(
            applied(text, &out),
            format!("- a{{??\r\n  @me%{ts} ok\r\n  ??}}\r\n")
        );
        assert_eq!(out["cursor"], 3 + 3 + 2 + 2 + 4 + ts.len() + 3);
    }

    #[test]
    fn wrap_takes_a_utf16_selection_and_stamps_its_prefix() {
        let text = "😀 é𝄞 z";
        let out = request(
            text,
            serde_json::json!({
                "op": "wrap", "start": 3, "end": 6, "kind": "substitution",
                "stamp": { "unixSeconds": STAMP, "offsetMinutes": 60, "format": "hangul" },
            }),
        );
        let ts = encode_timestamp_value(STAMP, 60, "hangul").unwrap();
        assert_eq!(applied(text, &out), format!("😀 {{~~%{ts}|é𝄞~>~~}} z"));
        let units = |s: &str| s.encode_utf16().count();
        assert_eq!(out["cursor"], units(&format!("😀 {{~~%{ts}|é𝄞~>")));
        for kind in ["addition", "deletion", "highlight", "comment"] {
            let out = request(
                "ab",
                serde_json::json!({ "op": "wrap", "start": 1, "end": 1, "kind": kind, "stamp": null }),
            );
            assert_eq!(out["cursor"], 4, "{kind}");
        }
    }

    #[test]
    fn a_bad_create_or_wrap_request_is_an_error() {
        let error = |json: serde_json::Value| {
            let out = request("😀ab", json.clone());
            assert!(out["error"].is_string(), "{json}: {out}");
        };
        let create = |patch: serde_json::Value| {
            let mut json = serde_json::json!({
                "op": "create", "start": 2, "end": 3, "syntax": "html",
                "shape": "compact", "marker": "@me", "body": "", "stamp": null,
            });
            for (k, v) in patch.as_object().unwrap() {
                json[k] = v.clone();
            }
            json
        };
        assert!(request("😀ab", create(serde_json::json!({})))["edits"].is_array());
        error(create(serde_json::json!({ "start": 3, "end": 2 })));
        error(create(serde_json::json!({ "start": 1 })));
        error(create(serde_json::json!({ "end": 5 })));
        error(create(serde_json::json!({ "syntax": "comment" })));
        error(create(serde_json::json!({ "shape": "round" })));
        error(create(serde_json::json!({ "marker": "@agent" })));
        error(create(
            serde_json::json!({ "stamp": { "unixSeconds": 1.5, "offsetMinutes": 0, "format": "compact" } }),
        ));
        error(create(
            serde_json::json!({ "stamp": { "unixSeconds": 1, "offsetMinutes": 0, "format": "roman" } }),
        ));
        error(create(serde_json::json!({ "extra": 1 })));
        error(
            serde_json::json!({ "op": "wrap", "start": 2, "end": 3, "kind": "html", "stamp": null }),
        );
        error(
            serde_json::json!({ "op": "wrap", "start": 3, "end": 2, "kind": "addition", "stamp": null }),
        );
    }

    #[test]
    fn toggle_shape_takes_a_utf16_cursor_and_gives_utf16_edits() {
        let text = "😀 <!-- @agent é𝄞 -->\r\nz";
        let out = request(text, serde_json::json!({ "op": "toggleShape", "at": 3 }));
        let expanded = applied(text, &out);
        assert_eq!(expanded, "😀 <!--\r\n@agent é𝄞\r\n-->\r\nz");
        let units = |s: &str| s.encode_utf16().count();
        assert_eq!(out["cursor"], units("😀 <!--\r\n@agent é𝄞"));
        // Compacting leaves the cursor alone.
        let out = request(
            &expanded,
            serde_json::json!({ "op": "toggleShape", "at": 3 }),
        );
        assert_eq!(applied(&expanded, &out), text);
        assert!(out.get("cursor").is_none(), "{out}");
        let out = request("😀 x", serde_json::json!({ "op": "toggleShape", "at": 3 }));
        assert_eq!(out, serde_json::Value::Null);
    }

    #[test]
    fn expand_is_no_request_since_new_line_expands() {
        let text = "- 😀 {?? @agent q ??}";
        for bad in [
            serde_json::json!({ "op": "expand", "at": 5, "marker": "@me", "stamp": null }),
            serde_json::json!({ "op": "newLine", "at": 5, "marker": "@agent", "stamp": null }),
            serde_json::json!({ "op": "newLine", "at": 3, "marker": "@", "stamp": null }),
            serde_json::json!({ "op": "toggleShape", "at": 3 }),
            serde_json::json!({ "op": "toggleShape", "at": 5, "extra": 1 }),
        ] {
            assert!(request(text, bad.clone())["error"].is_string(), "{bad}");
        }
    }

    #[test]
    fn reply_writes_a_message_without_moving_the_cursor() {
        let text = "😀 <!--\r\n  @agent é𝄞\r\n-->";
        let stamp =
            serde_json::json!({ "unixSeconds": STAMP, "offsetMinutes": 60, "format": "compact" });
        let out = request(
            text,
            serde_json::json!({ "op": "reply", "at": 3, "body": " x --> y\n", "marker": "@me", "stamp": stamp }),
        );
        let ts = compact_stamp();
        assert_eq!(
            applied(text, &out),
            format!("😀 <!--\r\n  @agent é𝄞\r\n  @me%{ts} x --\\> y\r\n-->")
        );
        assert!(out.get("cursor").is_none(), "{out}");
        for body in ["", " \n "] {
            let blank = serde_json::json!({ "op": "reply", "at": 3, "body": body, "marker": "@", "stamp": null });
            assert_eq!(request(text, blank), serde_json::Value::Null);
        }
        let bad = serde_json::json!({ "op": "reply", "at": 3, "marker": "@", "stamp": null });
        assert!(request(text, bad)["error"].is_string());
    }

    #[test]
    fn add_ok_and_remove_ok_resolve_and_reopen() {
        let ok = |text: &str, at: usize| {
            request(
                text,
                serde_json::json!({ "op": "addOk", "at": at, "marker": "@me", "stamp": null }),
            )
        };
        let text = "😀 <!--\r\n@agent é\r\n-->";
        assert_eq!(
            applied(text, &ok(text, 3)),
            "😀 <!--\r\n@agent é\r\n@me ok\r\n-->"
        );
        // D6: the empty message is filled, the cursor after it.
        let text = "😀 {?? @agent é @  ??}";
        let out = ok(text, 3);
        assert_eq!(applied(text, &out), "😀 {?? @agent é @ ok ??}");
        assert_eq!(
            out["cursor"],
            "😀 {?? @agent é @ ok ".encode_utf16().count()
        );
        // D5: resolved already, an edit without edits.
        let text = "😀 {?? @agent é @me ok ??}";
        assert_eq!(ok(text, 3)["edits"], serde_json::json!([]));
        assert_eq!(ok("😀 x", 3), serde_json::Value::Null);
        let remove = |text: &str| request(text, serde_json::json!({ "op": "removeOk", "at": 3 }));
        assert_eq!(applied(text, &remove(text)), "😀 {?? @agent é ??}");
        assert_eq!(remove("😀 {?? @agent é ??}"), serde_json::Value::Null);
    }

    #[test]
    fn delete_removes_the_conversation_and_its_whitespace() {
        let delete =
            |text: &str, at: usize| request(text, serde_json::json!({ "op": "delete", "at": at }));
        let text = "😀\r\n\r\n<!-- @agent é -->\r\n\r\nb";
        let out = delete(text, 6);
        assert_eq!(applied(text, &out), "😀\r\n\r\nb");
        assert!(out.get("cursor").is_none());
        assert_eq!(delete("😀 {++a++}", 4), serde_json::Value::Null);
    }

    #[test]
    fn human_line_and_new_line_give_a_message_to_type() {
        let units = |s: &str| s.encode_utf16().count();
        let line = |text: &str, op: &str, at: usize| {
            request(
                text,
                serde_json::json!({ "op": op, "at": at, "marker": "@", "stamp": null }),
            )
        };
        let text = "😀 {?? @agent é ??}";
        let out = line(text, "humanLine", 3);
        assert_eq!(applied(text, &out), "😀 {?? @agent é @  ??}");
        assert_eq!(out["cursor"], units("😀 {?? @agent é @ "));
        // A trailing empty `@` is reused: no edit, the cursor at its body.
        let text = "😀 {?? @agent é @  ??}";
        let out = line(text, "humanLine", 3);
        assert_eq!(out["edits"], serde_json::json!([]));
        assert_eq!(out["cursor"], units("😀 {?? @agent é @  "));
        let text = "😀 <!--\n@agent é\n-->";
        let out = line(text, "newLine", units("😀 <!--\n@agent é\n"));
        assert_eq!(applied(text, &out), "😀 <!--\n@agent é\n@ \n-->");
        assert_eq!(out["cursor"], units("😀 <!--\n@agent é\n@ "));
        assert_eq!(line(text, "newLine", 3), serde_json::Value::Null);
        assert_eq!(line("😀 x", "humanLine", 3), serde_json::Value::Null);
    }

    #[test]
    fn stamp_marks_the_message_or_annotation_at_the_cursor() {
        let stamp =
            serde_json::json!({ "unixSeconds": STAMP, "offsetMinutes": 60, "format": "compact" });
        let ts = compact_stamp();
        let text = "😀 {==é==}<!-- 🙂 @agent q @ x -->";
        let units = |s: &str| s.encode_utf16().count();
        let at = |s: &str| units(&text[..text.find(s).unwrap()]);
        for (at, expected) in [
            (
                at("==}"),
                format!("😀 {{==%{ts}|é==}}<!-- 🙂 @agent q @ x -->"),
            ),
            (
                at("<!--"),
                format!("😀 {{==é==}}<!-- 🙂 @agent%{ts} q @ x -->"),
            ),
            (
                units(text),
                format!("😀 {{==é==}}<!-- 🙂 @agent q @me%{ts} x -->"),
            ),
        ] {
            let request_json = serde_json::json!({ "op": "stamp", "at": at, "stamp": stamp });
            let out = request(text, request_json.clone());
            assert_eq!(applied(text, &out), expected);
            assert!(out.get("cursor").is_none(), "{out}");
            assert_eq!(out["edits"].as_array().unwrap().len(), 1);
            // Once stamped, nothing to do.
            assert_eq!(request(&expected, request_json), serde_json::Value::Null);
        }
        for bad in [
            serde_json::json!({ "op": "stamp", "at": 3, "stamp": null }),
            serde_json::json!({ "op": "stamp", "at": 3 }),
            serde_json::json!({ "op": "stamp", "at": 1, "stamp": stamp }),
        ] {
            assert!(request(text, bad.clone())["error"].is_string(), "{bad}");
        }
    }

    #[test]
    fn a_bad_request_is_an_error() {
        let error = |text: &str, request: &str| {
            let out = parse(&edit_text_json(text, request));
            assert!(out["error"].is_string(), "{request}: {out}");
        };
        error("a", "not json");
        error("a", r#"{"op":"explode","at":0}"#);
        error("a", r#"{"op":"resolve","at":0,"resolution":"maybe"}"#);
        error("a", r#"{"op":"resolve","at":-1,"resolution":"apply"}"#);
        error("a", r#"{"op":"resolve","at":0.5,"resolution":"apply"}"#);
        error("a", r#"{"op":"resolve","at":2,"resolution":"apply"}"#);
        error(
            "😀{++b++}",
            r#"{"op":"resolve","at":1,"resolution":"apply"}"#,
        );
    }
}
