//! Passage references written in documents: `<!-- ref: path:12-14~mrfi^id -->`
//! with optional `{&&label ... label&&}` snapshots.

use crate::scan::{self, LineIndex, is_escaped_at, is_ws, timestamp_value};
use md_manipulator::mrfi::{is_js_whitespace, js_trim};

/// Inclusive 1-based lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineRange {
    /// First line.
    pub start: u64,
    /// Last line.
    pub end: u64,
}

/// `{&&label ... label&&}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Trimmed inner text.
    pub content: String,
    /// Label.
    pub label: String,
    /// Whole block.
    pub raw: String,
}

/// One `;`-separated target of a reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Parsed lines (absent when the target is invalid).
    pub line_range: Option<LineRange>,
    /// `~...` locator.
    pub mrfi: Option<String>,
    /// File, with its escapes resolved (`a\!b.md` names `a!b.md`).
    pub path: String,
    /// File as written (escapes kept), for the canonical form.
    pub written_path: String,
    /// Source text of the target.
    pub raw: String,
    /// `!id` of a review item (any unique prefix of its id).
    pub review_id: Option<String>,
    /// Inline snapshot.
    pub snapshot: Option<Snapshot>,
    /// `^id` anchor.
    pub stable_id: Option<String>,
    /// Text after the lines that is no hint (from its first character): the
    /// target is then invalid (no lines, no hints).
    pub unparsed: Option<String>,
}

/// A `ref` statement and where it sits (byte offsets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// Offset after the last character.
    pub end: usize,
    /// 1-based position among the references.
    pub index: usize,
    /// Last line.
    pub line_end: usize,
    /// First line.
    pub line_start: usize,
    /// Statement text.
    pub raw: String,
    /// First byte.
    pub start: usize,
    /// Targets (never empty).
    pub targets: Vec<Target>,
    /// Timestamp of `ref%ts:`.
    pub timestamp: Option<String>,
}

/// Problem with snapshot labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotIssue {
    /// `duplicate-nested-label` or `unclosed-snapshot`.
    pub kind: &'static str,
    /// Label.
    pub label: String,
}

fn is_label_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-'
}

/// Length of `{&&label` at `at`, with the label.
fn snapshot_open(s: &str, at: usize) -> Option<(usize, &str)> {
    let rest = s.get(at..)?.strip_prefix("{&&")?;
    let n = rest.bytes().take_while(|&b| is_label_char(b)).count();
    (n > 0).then(|| (3 + n, &rest[..n]))
}

/// Length of `label&&}` at `at`.
fn any_snapshot_close(s: &str, at: usize) -> Option<usize> {
    let rest = s.get(at..)?;
    let n = rest.bytes().take_while(|&b| is_label_char(b)).count();
    (n > 0 && rest[n..].starts_with("&&}")).then_some(n + 3)
}

struct Parsed {
    duplicates: Vec<String>,
    snapshot: Option<Snapshot>,
    unclosed: Vec<String>,
}

fn unique(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in values {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

fn parse_labelled_snapshot(raw: &str) -> Parsed {
    struct Entry<'a> {
        content_start: usize,
        label: &'a str,
        start: usize,
    }
    let mut duplicates = Vec::new();
    let mut stack: Vec<Entry<'_>> = Vec::new();
    let mut first: Option<Snapshot> = None;
    let mut i = 0;
    while i < raw.len() {
        if !raw.is_char_boundary(i) {
            i += 1;
            continue;
        }
        if is_escaped_at(raw, i) {
            i += 1;
            continue;
        }
        if let Some((len, label)) = snapshot_open(raw, i) {
            if stack.iter().any(|e| e.label == label) {
                duplicates.push(label.to_string());
            }
            stack.push(Entry {
                content_start: i + len,
                label,
                start: i,
            });
            i += len;
            continue;
        }
        if let Some(current) = stack.last() {
            let close = format!("{}&&}}", current.label);
            if raw[i..].starts_with(&close) {
                let entry = stack.pop();
                if let Some(entry) = entry
                    && stack.is_empty()
                    && first.is_none()
                {
                    let end = i + close.len();
                    first = Some(Snapshot {
                        content: js_trim(&raw[entry.content_start..i]).to_string(),
                        label: entry.label.to_string(),
                        raw: raw[entry.start..end].to_string(),
                    });
                }
                i += close.len();
                continue;
            }
        }
        i += 1;
    }
    Parsed {
        duplicates: unique(duplicates),
        snapshot: first,
        unclosed: unique(stack.iter().map(|e| e.label.to_string())),
    }
}

/// Snapshot label problems of a reference.
pub fn validate_snapshots(reference: &Reference) -> Vec<SnapshotIssue> {
    let mut issues = Vec::new();
    for target in &reference.targets {
        let parsed = parse_labelled_snapshot(&target.raw);
        issues.extend(parsed.duplicates.into_iter().map(|label| SnapshotIssue {
            kind: "duplicate-nested-label",
            label,
        }));
        issues.extend(parsed.unclosed.into_iter().map(|label| SnapshotIssue {
            kind: "unclosed-snapshot",
            label,
        }));
    }
    issues
}

/// `L?\d+(-L?\d+)?` to a range (`None` when malformed or reversed).
pub fn parse_line_range(value: &str) -> Option<LineRange> {
    let (first, second) = match value.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (value, None),
    };
    let number = |s: &str| -> Option<(bool, u64)> {
        let (l, digits) = match s.strip_prefix('L') {
            Some(d) => (true, d),
            None => (false, s),
        };
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| digits.parse().ok().map(|n| (l, n)))?
    };
    let (start_l, start) = number(first)?;
    let (end_l, end) = match second {
        Some(s) => number(s)?,
        None => (false, start),
    };
    if !start_l && end_l {
        return None;
    }
    (start >= 1 && end >= start).then_some(LineRange { start, end })
}

/// `12` or `12-14`.
pub fn format_line_range(range: LineRange) -> String {
    if range.start == range.end {
        range.start.to_string()
    } else {
        format!("{}-{}", range.start, range.end)
    }
}

/// `(canonical, location)` of a target.
pub fn format_target(target: &Target) -> (String, String) {
    let opt =
        |v: &Option<String>, mark: &str| v.as_ref().map_or(String::new(), |v| format!("{mark}{v}"));
    let lines = target
        .line_range
        .map_or(String::new(), |r| format!(":{}", format_line_range(r)));
    let mrfi = target.mrfi.as_deref().unwrap_or("");
    let review = opt(&target.review_id, "!");
    let canonical = format!(
        "{}{lines}{mrfi}{review}{}",
        target.written_path,
        opt(&target.stable_id, "^")
    );
    // Without lines, the review id is what locates the target.
    let location = match target.line_range {
        Some(_) => format!("{}{lines}", target.written_path),
        None => format!("{}{review}", target.written_path),
    };
    (canonical, location)
}

fn replace_label_runs(value: &str, open: bool) -> String {
    let b = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < b.len() {
        if open {
            if let Some((len, _)) = snapshot_open(value, i) {
                out.push_str("{&&");
                i += len;
                continue;
            }
        } else if is_label_char(b[i])
            && (i == 0 || !is_label_char(b[i - 1]))
            && let Some(len) = any_snapshot_close(value, i)
        {
            out.push_str("&&}");
            i += len;
            continue;
        }
        let ch = value[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Comparable form of a snapshot: labels erased, whitespace collapsed.
pub fn normalize_snapshot_content(value: &str) -> String {
    normalize_labels_and_space(value)
}

/// Labels replaced by `{&&` / `&&}` only.
pub fn normalize_snapshot_labels(value: &str) -> String {
    replace_label_runs(&replace_label_runs(value, true), false)
}

fn normalize_labels_and_space(value: &str) -> String {
    crate::ids::collapse_whitespace(&normalize_snapshot_labels(value))
}

/// Characters that end a compact MRFI.
fn is_mrfi_stop(c: char) -> bool {
    matches!(c, '^' | '~' | '{' | ':' | '!')
}

fn parse_mrfi_target(value: &str) -> Option<String> {
    let start = value.find('~')?;
    if value[start..].starts_with("~{") {
        let end = value[start + 2..].find('}')? + start + 2;
        return Some(value[start..=end].to_string());
    }
    let rest = &value[start + 1..];
    let n: usize = rest
        .chars()
        .take_while(|c| !is_js_whitespace(*c) && !is_mrfi_stop(*c))
        .map(char::len_utf8)
        .sum();
    (n > 0).then(|| value[start..start + 1 + n].to_string())
}

struct Ids {
    mrfi: Option<String>,
    review_id: Option<String>,
    stable_id: Option<String>,
}

/// `~mrfi`, `!review-id` and `^stable-id` hints of `value`, separated by
/// optional whitespace, and the text from the first character that starts
/// no hint. `~` is only an MRFI: a `~{...}` debug block is taken whole (its
/// keys may start with `!`).
fn parse_target_ids(value: &str) -> (Ids, Option<String>) {
    let mrfi = parse_mrfi_target(value);
    let (mut review_id, mut stable_id, mut unparsed) = (None, None, None);
    let b = value.as_bytes();
    let label_len = |at: usize| b[at..].iter().take_while(|&&c| is_label_char(c)).count();
    let mut i = 0;
    while let Some(c) = value[i..].chars().next() {
        if is_js_whitespace(c) {
            i += c.len_utf8();
            continue;
        }
        let token = match c {
            '~' if b[i..].starts_with(b"~{") => {
                b[i..].iter().position(|&c| c == b'}').map(|k| k + 1)
            }
            '~' => {
                let n: usize = value[i + 1..]
                    .chars()
                    .take_while(|c| !is_js_whitespace(*c) && !is_mrfi_stop(*c))
                    .map(char::len_utf8)
                    .sum();
                (n > 0).then_some(1 + n)
            }
            '!' | '^' => {
                let n = label_len(i + 1);
                let id = value[i + 1..i + 1 + n].to_string();
                match c {
                    _ if n == 0 => {}
                    '!' => review_id = Some(id),
                    _ => stable_id = Some(id),
                }
                (n > 0).then_some(1 + n)
            }
            _ => None,
        };
        match token {
            Some(len) => i += len,
            None => {
                unparsed = Some(js_trim(&value[i..]).to_string());
                break;
            }
        }
    }
    (
        Ids {
            mrfi,
            review_id,
            stable_id,
        },
        unparsed,
    )
}

/// Characters a backslash escapes in a target path: the target markers.
fn is_escapable(c: u8) -> bool {
    matches!(c, b'\\' | b'!' | b'~' | b'^' | b';')
}

/// `path` without the backslashes that escape a marker; any other
/// backslash (`C:\foo`) is kept.
fn unescape_path(path: &str) -> String {
    let b = path.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && b.get(i + 1).is_some_and(|&c| is_escapable(c)) {
            i += 1;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| path.to_string())
}

/// Offset of the `!` of a target without lines whose path is followed by a
/// review id: the last unescaped `!` followed by an id, then the end or
/// another hint. Any other `!` belongs to the path.
fn review_hint_start(spec: &str) -> Option<usize> {
    let b = spec.as_bytes();
    let (mut bang, mut i) = (None, 0);
    while i < b.len() {
        match b[i] {
            b'\\' if b.get(i + 1).is_some_and(|&c| is_escapable(c)) => i += 1,
            b'!' => bang = Some(i),
            _ => {}
        }
        i += 1;
    }
    let bang = bang?;
    let tail = &spec[bang + 1..];
    let n = tail.bytes().take_while(|&c| is_label_char(c)).count();
    let ends = tail[n..]
        .chars()
        .next()
        .is_none_or(|c| matches!(c, '~' | '^' | '{') || is_js_whitespace(c));
    (n > 0 && ends).then_some(bang)
}

fn has_line_terminator(s: &str) -> bool {
    s.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// `^(.+?):((?:L?\d+)(?:-L?\d+)?)(?=$|[~^!\s{])(.*)?$` -> (path, spec, rest).
fn match_target_spec(spec: &str) -> Option<(&str, &str, &str)> {
    for (colon, _) in spec.match_indices(':') {
        let path = &spec[..colon];
        if path.is_empty() || has_line_terminator(path) {
            continue;
        }
        let b = spec.as_bytes();
        let mut k = colon + 1;
        let digits = |k: &mut usize| {
            if b.get(*k) == Some(&b'L') {
                *k += 1;
            }
            let s = *k;
            while b.get(*k).is_some_and(u8::is_ascii_digit) {
                *k += 1;
            }
            *k > s
        };
        if !digits(&mut k) {
            continue;
        }
        if b.get(k) == Some(&b'-') {
            let mut k2 = k + 1;
            if digits(&mut k2) {
                k = k2;
            }
        }
        let ok = k == spec.len()
            || spec[k..]
                .chars()
                .next()
                .is_some_and(|c| matches!(c, '~' | '^' | '!' | '{') || is_js_whitespace(c));
        let rest = &spec[k..];
        if ok && !has_line_terminator(rest) {
            return Some((path, &spec[colon + 1..k], rest));
        }
    }
    None
}

/// `^(.+?):([^~^]+)(.*)?$` -> (path, rest).
fn match_loose_spec(spec: &str) -> Option<(&str, &str)> {
    for (colon, _) in spec.match_indices(':') {
        let path = &spec[..colon];
        if path.is_empty() || has_line_terminator(path) {
            continue;
        }
        let after = &spec[colon + 1..];
        let n = after.find(['~', '^']).unwrap_or(after.len());
        if n == 0 {
            continue;
        }
        let rest = &after[n..];
        if !has_line_terminator(rest) {
            return Some((path, rest));
        }
    }
    None
}

fn parse_target(raw: &str) -> Target {
    let parsed = parse_labelled_snapshot(raw);
    let snapshot = parsed.snapshot;
    let spec = js_trim(match &snapshot {
        Some(s) => &raw[..raw.find(&s.raw).unwrap_or(raw.len())],
        None => raw,
    });
    let target = |line_range, path: &str, ids: Ids, unparsed| Target {
        line_range,
        mrfi: ids.mrfi,
        path: unescape_path(js_trim(path)),
        written_path: js_trim(path).to_string(),
        raw: raw.to_string(),
        review_id: ids.review_id,
        snapshot: snapshot.clone(),
        stable_id: ids.stable_id,
        unparsed,
    };
    let mut unparsed = None;
    if let Some((path, range, rest)) = match_target_spec(spec) {
        if let Some(line_range) = parse_line_range(range) {
            match parse_target_ids(rest) {
                (ids, None) => return target(Some(line_range), path, ids, None),
                (_, left) => unparsed = left,
            }
        }
    } else if let Some(bang) = review_hint_start(spec) {
        match parse_target_ids(&spec[bang..]) {
            (ids, None) => return target(None, &spec[..bang], ids, None),
            (_, left) => unparsed = left,
        }
    }
    let loose = match_loose_spec(spec);
    let (ids, _) = parse_target_ids(loose.map_or("", |(_, rest)| rest));
    let ids = if unparsed.is_some() {
        Ids {
            mrfi: None,
            review_id: None,
            stable_id: None,
        }
    } else {
        ids
    };
    target(None, loose.map_or(spec, |(p, _)| p), ids, unparsed)
}

fn split_targets(statement: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let (mut start, mut depth, mut debug_depth) = (0, 0usize, 0usize);
    let mut i = 0;
    while i < statement.len() {
        if !statement.is_char_boundary(i) {
            i += 1;
            continue;
        }
        if is_escaped_at(statement, i) {
            i += 1;
            continue;
        }
        if statement[i..].starts_with("~{") {
            debug_depth += 1;
            i += 2;
            continue;
        }
        let byte = statement.as_bytes()[i];
        if byte == b'}' && debug_depth > 0 {
            debug_depth -= 1;
            i += 1;
            continue;
        }
        if let Some((len, _)) = snapshot_open(statement, i) {
            depth += 1;
            i += len;
            continue;
        }
        if let Some(len) = any_snapshot_close(statement, i) {
            depth = depth.saturating_sub(1);
            i += len;
            continue;
        }
        if byte == b';' && depth == 0 && debug_depth == 0 {
            targets.push(js_trim(&statement[start..i]).to_string());
            start = i + 1;
        }
        i += 1;
    }
    targets.push(js_trim(&statement[start..]).to_string());
    targets.into_iter().filter(|t| !t.is_empty()).collect()
}

fn parse_targets(statement: &str) -> Vec<Target> {
    split_targets(statement)
        .iter()
        .map(|t| parse_target(t))
        .collect()
}

/// `<!-- -->` blocks, code skipped (see [`crate::code`]).
fn html_comments(text: &str) -> Vec<(usize, usize)> {
    html_comments_in(&crate::code::mask(text))
}

/// [`html_comments`] of an already masked text.
fn html_comments_in(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(k) = text[i..].find("<!--") {
        let start = i + k;
        match text[start + 4..].find("-->") {
            Some(e) => {
                let end = start + 4 + e + 3;
                out.push((start, end));
                i = end;
            }
            None => i = start + 1,
        }
    }
    out
}

/// `ref(%ts)?(:|\s+)` at the start of `content`: (timestamp, prefix length).
fn block_prefix(content: &str) -> Option<(Option<String>, usize)> {
    let rest = content.strip_prefix("ref")?;
    let b = rest.as_bytes();
    let after = |pos: usize| -> Option<usize> {
        // `(?::|\s+)`
        if b.get(pos) == Some(&b':') {
            return Some(pos + 1);
        }
        let n: usize = rest[pos..]
            .chars()
            .take_while(|c| is_js_whitespace(*c))
            .map(char::len_utf8)
            .sum();
        (n > 0).then_some(pos + n)
    };
    if b.first() == Some(&b'%') {
        let e = timestamp_value(rest, 1, |e| after(e).is_some())?;
        return Some((Some(rest[1..e].to_string()), 3 + after(e)?));
    }
    after(0).map(|e| (None, 3 + e))
}

/// A block reference heading `content` (the inside of a comment): its
/// `ref%ts:` timestamp and the range of its statement, which ends at the
/// first message marker (the rest of the block is a conversation).
fn block_statement(content: &str) -> Option<(Option<String>, usize, usize)> {
    let head = content.len() - content.trim_start_matches(is_js_whitespace).len();
    let (timestamp, len) = block_prefix(&content[head..])?;
    let st = head + len;
    // From the byte before the statement: a marker needs a blank before it,
    // and `ref @agent` ends the prefix with that blank.
    let en = next_review_marker(content, st - 1).unwrap_or(content.len());
    Some((timestamp, st, en.max(st)))
}

/// Start of the next message marker at or after `from`, by the scan's own
/// marker rule, so a statement ends where the scan starts a message.
fn next_review_marker(content: &str, from: usize) -> Option<usize> {
    let b = content.as_bytes();
    (from..b.len()).find_map(|i| {
        if i == 0 && scan::marker_at(content, 0).is_some() {
            return Some(0);
        }
        (is_ws(b[i]) && b.get(i + 1) == Some(&b'@') && scan::marker_at(content, i + 1).is_some())
            .then_some(i + 1)
    })
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn make(
    index: usize,
    raw: &str,
    start: usize,
    end: usize,
    lines: &LineIndex,
    timestamp: Option<String>,
    targets: Vec<Target>,
) -> Reference {
    Reference {
        end,
        index,
        line_end: lines.line_of(start.max(end.saturating_sub(1))),
        line_start: lines.line_of(start),
        raw: raw.to_string(),
        start,
        targets,
        timestamp,
    }
}

/// All references of a document, in order.
pub fn collect_references(text: &str) -> Vec<Reference> {
    collect_references_in(text, &crate::code::mask(text))
}

/// [`collect_references`], `masked` being [`crate::code::mask`] of `text`.
pub(crate) fn collect_references_in(text: &str, masked: &str) -> Vec<Reference> {
    let lines = LineIndex::new(text);
    let mut refs: Vec<Reference> = Vec::new();
    for (start, end) in html_comments_in(masked) {
        let raw = &text[start..end];
        let content = &raw[4..raw.len() - 3];
        let mut from = 0;
        if let Some((timestamp, st, en)) = block_statement(content) {
            let targets = parse_targets(&content[st..en]);
            refs.push(make(
                refs.len() + 1,
                raw,
                start,
                end,
                &lines,
                timestamp,
                targets,
            ));
            from = en;
        }
        let cb = content.as_bytes();
        while let Some(k) = content[from..].find("ref:") {
            let at = from + k;
            from = at + 4;
            if at > 0 && is_word(cb[at - 1]) {
                continue;
            }
            let ws: usize = content[at + 4..]
                .chars()
                .take_while(|c| is_js_whitespace(*c))
                .map(char::len_utf8)
                .sum();
            let st = at + 4 + ws;
            let marker = next_review_marker(content, st).unwrap_or(content.len());
            // A line continuation ends the statement like the line end.
            let nl = (st..content.len()).find(|&k| {
                content.as_bytes()[k] == b'\n' || scan::continuation_at(content, k).is_some()
            });
            let en = match nl {
                Some(n) if n < marker => n,
                _ => marker,
            };
            let statement = js_trim(&content[st..en.max(st)]);
            if statement.is_empty() {
                continue;
            }
            let targets = parse_targets(statement);
            refs.push(make(
                refs.len() + 1,
                statement,
                start + 4 + st,
                start + 4 + en,
                &lines,
                None,
                targets,
            ));
        }
    }
    refs.into_iter().filter(|r| !r.targets.is_empty()).collect()
}

/// Byte range of each target of `reference` in the document, with the target.
/// A target is searched in the statement after the previous one found, so a
/// repeated target gets its own span; one not found is left out.
pub fn target_spans(reference: &Reference) -> Vec<(usize, usize, &Target)> {
    let mut out = Vec::new();
    let mut from = 0;
    for target in &reference.targets {
        let Some(k) = reference.raw[from..].find(&target.raw) else {
            continue;
        };
        let start = reference.start + from + k;
        out.push((start, start + target.raw.len(), target));
        from += k + target.raw.len();
    }
    out
}

/// Byte ranges of the `ref%ts:` timestamp values, one per reference block
/// that has one.
pub fn reference_timestamp_spans(text: &str) -> Vec<(usize, usize)> {
    reference_timestamp_spans_in(text, &crate::code::mask(text))
}

/// [`reference_timestamp_spans`], `masked` being [`crate::code::mask`] of
/// `text`.
pub(crate) fn reference_timestamp_spans_in(text: &str, masked: &str) -> Vec<(usize, usize)> {
    html_comments_in(masked)
        .into_iter()
        .filter_map(|(start, end)| {
            let content = &text[start + 4..end - 3];
            let (timestamp, st, en) = block_statement(content)?;
            let timestamp = timestamp?;
            if parse_targets(&content[st..en]).is_empty() {
                return None;
            }
            // After `<!--`, the leading whitespace and `ref%`.
            let head = content.len() - content.trim_start_matches(is_js_whitespace).len();
            let at = start + 4 + head + 4;
            Some((at, at + timestamp.len()))
        })
        .collect()
}

/// `^id` anchors defined by `<!-- ref-id: ^id -->` comments.
pub fn collect_reference_ids(text: &str) -> Vec<String> {
    html_comments(text)
        .into_iter()
        .filter_map(|(s, e)| {
            let inner = text[s + 4..e - 3].trim_matches(is_js_whitespace);
            let inner = match inner.strip_prefix("ref-id:") {
                Some(rest) => rest.trim_start_matches(is_js_whitespace),
                None => inner,
            };
            let id = inner.strip_prefix('^')?;
            (!id.is_empty() && id.bytes().all(is_label_char)).then(|| id.to_string())
        })
        .collect()
}

/// File a target `path` of a reference in `source` designates, as the CLI
/// run from `cwd` reads it: `./x` and `../x` are relative to `source`, other
/// relative paths to `git_root` (else to `source`); no path (`!id`) is
/// `source` itself. An absolute `path` is kept as written. Lexical and
/// `/`-separated, for wasm too: `\` separates as well, and `X:/` or `X:\`
/// starts an absolute path whatever the platform.
pub fn target_file(cwd: &str, source: &str, path: &str, git_root: Option<&str>) -> String {
    if path.is_empty() {
        return normalize_path(&join_path(cwd, source));
    }
    if is_absolute_path(path) {
        return path.to_string();
    }
    let source_dir = join_path(cwd, parent_path(source));
    if ["./", "../", ".\\", "..\\"]
        .iter()
        .any(|p| path.starts_with(p))
    {
        return normalize_path(&join_path(&source_dir, path));
    }
    normalize_path(&join_path(git_root.unwrap_or(&source_dir), path))
}

fn is_absolute_path(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with(['/', '\\'])
        || (b.len() > 2
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && matches!(b[2], b'/' | b'\\'))
}

fn join_path(base: &str, path: &str) -> String {
    if base.is_empty() || is_absolute_path(path) {
        path.to_string()
    } else {
        format!("{base}/{path}")
    }
}

fn parent_path(path: &str) -> &str {
    match path.rfind(['/', '\\']) {
        // A root (`/`, `X:/`) keeps its separator.
        Some(i) if i == 0 || (i == 2 && is_absolute_path(path)) => &path[..=i],
        Some(i) => &path[..i],
        None => "",
    }
}

/// `.` and `..` resolved, `/` separators; `..` never climbs above the root.
fn normalize_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let (root, rest) = if let Some(rest) = path.strip_prefix('/') {
        ("/", rest)
    } else if is_absolute_path(&path) {
        (&path[..3], &path[3..])
    } else {
        ("", path.as_str())
    };
    let mut segments: Vec<&str> = Vec::new();
    for segment in rest.split('/') {
        match segment {
            "" | "." => {}
            ".." if segments.last().is_some_and(|s| *s != "..") => {
                segments.pop();
            }
            ".." if !root.is_empty() => {}
            other => segments.push(other),
        }
    }
    let joined = format!("{root}{}", segments.join("/"));
    if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

/// Lines `range` of `text` (any EOL), clamped to the text, `\n`-joined.
pub fn excerpt(text: &str, range: LineRange) -> String {
    let lines = scan::lines(text);
    let index = |line: u64| usize::try_from(line).unwrap_or(usize::MAX).min(lines.len());
    let start = index(range.start.saturating_sub(1));
    let end = index(range.end).max(start);
    lines[start..end].join("\n")
}

/// Lines of `excerpt`, the first `max` then a truncation notice when it has
/// more (`0`: no limit); none for an empty excerpt.
pub fn limit_excerpt(excerpt: &str, max: usize) -> Vec<String> {
    if excerpt.is_empty() {
        return Vec::new();
    }
    let lines: Vec<String> = excerpt
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    if max == 0 || lines.len() <= max {
        return lines;
    }
    let omitted = lines.len() - max;
    let mut out = lines;
    out.truncate(max);
    out.push(format!(
        "[ref snapshot truncated: {omitted} {} omitted]",
        if omitted == 1 { "line" } else { "lines" }
    ));
    out
}

/// Number of UTF-16 units before byte offset `byte`.
pub fn utf16_offset(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_files_resolve_like_the_cli() {
        let root = Some("/w");
        let t = |source, path, git_root| target_file("/w", source, path, git_root);
        assert_eq!(t("sub/doc.md", "x.md", root), "/w/x.md");
        assert_eq!(t("sub/doc.md", "x.md", None), "/w/sub/x.md");
        assert_eq!(t("sub/doc.md", "./x.md", root), "/w/sub/x.md");
        assert_eq!(t("sub/doc.md", "../x.md", root), "/w/x.md");
        assert_eq!(t("sub/doc.md", "a/../../x.md", root), "/x.md");
        assert_eq!(t("sub/doc.md", "../../../x.md", root), "/x.md");
        assert_eq!(t("sub/doc.md", "", root), "/w/sub/doc.md");
        assert_eq!(t("/v/doc.md", "./x.md", root), "/v/x.md");
        assert_eq!(t("doc.md", "./x.md", None), "/w/x.md");
        assert_eq!(t("/doc.md", "./x.md", None), "/x.md");
        assert_eq!(t("sub/doc.md", "/a/./b.md", root), "/a/./b.md");
        assert_eq!(t("sub/doc.md", "D:/y.md", root), "D:/y.md");
        assert_eq!(t("sub/doc.md", "D:\\y.md", root), "D:\\y.md");
        assert_eq!(t("sub/doc.md", ".\\x.md", root), "/w/sub/x.md");
        assert_eq!(t("sub/doc.md", "..\\x.md", root), "/w/x.md");
    }

    #[test]
    fn target_files_of_windows_paths() {
        let t = |source, path, git_root| target_file("C:\\w", source, path, git_root);
        assert_eq!(t("C:\\w\\sub\\doc.md", "./x.md", None), "C:/w/sub/x.md");
        assert_eq!(t("C:\\w\\sub\\doc.md", "../../../x.md", None), "C:/x.md");
        assert_eq!(t("sub\\doc.md", "x.md", None), "C:/w/sub/x.md");
        assert_eq!(t("sub\\doc.md", "x.md", Some("C:\\w")), "C:/w/x.md");
        assert_eq!(t("C:/doc.md", "./x.md", None), "C:/x.md");
        assert_eq!(
            t("sub\\doc.md", "\\\\srv\\share\\x.md", None),
            "\\\\srv\\share\\x.md"
        );
        assert_eq!(t("sub\\doc.md", "\\x.md", Some("C:\\w")), "\\x.md");
    }

    #[test]
    fn excerpts_are_clamped_lines() {
        let range = |start, end| LineRange { start, end };
        assert_eq!(excerpt("a\r\nb\r\nc\r\n", range(1, 2)), "a\nb");
        assert_eq!(excerpt("a\rb\rc\n", range(1, 2)), "a\nb");
        assert_eq!(excerpt("a\n", range(2, 5)), "");
        assert_eq!(excerpt("a\n", range(3, 5)), "");
        assert_eq!(excerpt("a\nb", range(0, 1)), "a");
    }

    #[test]
    fn limited_excerpts_end_with_the_omitted_count() {
        assert_eq!(limit_excerpt("a\nb\nc", 0), ["a", "b", "c"]);
        assert_eq!(limit_excerpt("a\nb\nc", 3), ["a", "b", "c"]);
        assert_eq!(
            limit_excerpt("a\nb\nc", 1),
            ["a", "[ref snapshot truncated: 2 lines omitted]"]
        );
        assert_eq!(
            limit_excerpt("a\r\nb\r\nc", 2),
            ["a", "b", "[ref snapshot truncated: 1 line omitted]"]
        );
        assert_eq!(limit_excerpt("", 1), Vec::<String>::new());
        assert_eq!(
            limit_excerpt("\n", 1),
            ["", "[ref snapshot truncated: 1 line omitted]"]
        );
    }

    #[test]
    fn references_in_code_are_text() {
        let text = "`<!-- ref: a.md:3 -->`\n```\n<!-- ref%1VB66I0Y: c.md:1 -->\n<!-- ^x -->\n```\n<!-- ref: b.md:1 -->";
        let refs = collect_references(text);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].targets[0].path, "b.md");
        assert_eq!(reference_timestamp_spans(text), []);
        assert!(collect_reference_ids(text).is_empty());
    }

    #[test]
    fn block_and_inline_references() {
        let text = "a <!-- ref: source.md:3; other.md:8-10 -->\n<!--\n@me why\n@agent ref: source.md:6\n-->\n";
        let refs = collect_references(text);
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].targets.len(), 2);
        assert_eq!(
            refs[0].targets[1].line_range,
            Some(LineRange { start: 8, end: 10 })
        );
        assert_eq!(refs[1].line_start, 4);
    }

    #[test]
    fn a_colon_marker_does_not_end_a_reference() {
        // `@me:` is text (decided 2026-11-27), so it stays in the statement.
        let refs = collect_references("<!--\n@agent ref: a.md:3 @me: x\n-->\n");
        assert_eq!(refs[0].targets[0].unparsed.as_deref(), Some("@me: x"));
    }

    #[test]
    fn a_continuation_ends_an_inline_reference_and_follows_a_marker() {
        // A statement ends at its line end, a continuation included, and a
        // marker before a continuation still ends it (as for messages).
        for text in [
            "<!-- @agent see ref: a.md:3 \\\nmore -->\n",
            "<!-- @agent ref: a.md:3 @me\\\nx -->\n",
            "<!-- @agent ref: a.md:3\\\r\nmore -->\n",
        ] {
            let refs = collect_references(text);
            assert_eq!(refs.len(), 1, "{text:?}");
            assert_eq!(refs[0].raw, "a.md:3", "{text:?}");
            assert_eq!(refs[0].targets[0].unparsed, None, "{text:?}");
        }
    }

    #[test]
    fn a_block_reference_ends_at_the_first_message() {
        // The block keeps its whole span and its `ref%ts:`; its statement
        // stops at the marker, in both shapes, and may span lines before it.
        for (text, block) in [
            (
                "<!--\nref: a.md:1\n@agent q\n-->",
                "<!--\nref: a.md:1\n@agent q\n-->",
            ),
            (
                "x <!-- ref: a.md:1 @agent q -->",
                "<!-- ref: a.md:1 @agent q -->",
            ),
            (
                "<!--\nref: a.md:1;\nb.md:2\n@me x\n-->",
                "<!--\nref: a.md:1;\nb.md:2\n@me x\n-->",
            ),
            (
                "<!-- ref%1VB66I0Y: a.md:1 @agent%1VB66I0Y q -->",
                "<!-- ref%1VB66I0Y: a.md:1 @agent%1VB66I0Y q -->",
            ),
        ] {
            let refs = collect_references(text);
            assert_eq!(refs.len(), 1, "{text:?}");
            assert_eq!(refs[0].raw, block, "{text:?}");
            for target in &refs[0].targets {
                assert_eq!(target.unparsed, None, "{text:?}");
                assert!(target.line_range.is_some(), "{text:?}");
            }
        }
        // The scan's marker rule: a line end after the marker counts.
        for text in [
            "<!--\nref: a.md:1\n@agent\nq\n-->",
            "<!--\r\nref: a.md:1\r\n@me\r\n-->",
            "<!-- @agent q\n@me see ref: a.md:1 @me\nx -->",
        ] {
            let refs = collect_references(text);
            assert_eq!(refs[0].targets[0].raw, "a.md:1", "{text:?}");
            assert_eq!(refs[0].targets[0].unparsed, None, "{text:?}");
        }
        // A snapshot holding a marker is cut there, as the scan reads a
        // message from it: the snapshot is reported unclosed.
        let refs = collect_references("<!--\nref: a.md:1 {&&s\nmeet @ noon\ns&&}\n-->");
        assert_eq!(refs[0].targets[0].raw, "a.md:1 {&&s\nmeet");
        let refs = collect_references("<!-- ref: a.md:1 @agent see ref: b.md:2 -->");
        let targets: Vec<_> = refs.iter().map(|r| r.targets[0].raw.as_str()).collect();
        assert_eq!(targets, ["a.md:1", "b.md:2"]);
        // An escaped marker is statement text; no target before the marker
        // is no reference, like `<!-- ref: -->`.
        assert_eq!(
            collect_references(r"<!-- ref: a.md:1 \@agent q -->")[0].targets[0]
                .unparsed
                .as_deref(),
            Some(r"\@agent q")
        );
        assert!(collect_references("<!-- ref%1VB66I0Y: @agent q -->").is_empty());
        assert!(collect_references("<!-- ref @agent q -->").is_empty());
        assert_eq!(
            collect_references("<!-- ref:@agent q -->")[0].targets[0].raw,
            "@agent q"
        );
        assert!(reference_timestamp_spans("<!-- ref%1VB66I0Y: @agent q -->").is_empty());
    }

    #[test]
    fn target_ids_and_snapshots() {
        let t = parse_target("a.md:6~{v0;r=6:1-6:30}^anchor");
        assert_eq!(t.mrfi.as_deref(), Some("~{v0;r=6:1-6:30}"));
        assert_eq!(t.stable_id.as_deref(), Some("anchor"));
        let t = parse_target("a.md:2 {&&r1\nbody\nr1&&}");
        assert_eq!(
            t.snapshot.as_ref().map(|s| s.content.as_str()),
            Some("body")
        );
        let bad = parse_target("a.md:0");
        assert_eq!(bad.line_range, None);
        assert_eq!(bad.path, "a.md");
        assert_eq!(
            parse_line_range("L8-L10"),
            Some(LineRange { start: 8, end: 10 })
        );
        assert_eq!(parse_line_range("8-L10"), None);
        assert_eq!(parse_line_range("9-3"), None);
    }

    #[test]
    fn review_id_hint() {
        let ids = |raw: &str| {
            let t = parse_target(raw);
            (
                t.path,
                t.line_range.map(|r| (r.start, r.end)),
                t.mrfi,
                t.review_id,
                t.stable_id,
            )
        };
        let s = |v: &str| Some(v.to_string());
        assert_eq!(
            ids("source.md:82!rvw_x"),
            ("source.md".into(), Some((82, 82)), None, s("rvw_x"), None)
        );
        assert_eq!(
            ids("source.md:3-4~abc!x^st"),
            ("source.md".into(), Some((3, 4)), s("~abc"), s("x"), s("st"))
        );
        assert_eq!(
            ids("source.md!rvw_x^st"),
            ("source.md".into(), None, None, s("rvw_x"), s("st"))
        );
        assert_eq!(ids("!x"), (String::new(), None, None, s("x"), None));
        // A `!` that does not end the path is part of it.
        assert_eq!(
            ids("a!b.md:3"),
            ("a!b.md".into(), Some((3, 3)), None, None, None)
        );
        assert_eq!(ids("a!b.md").3, None);
        // Debug MRFI keys may start with `!`: not a review id.
        assert_eq!(ids("a.md:1~{v0;!k=1}").3, None);
        assert_eq!(ids("a.md:1~떪!x").3, s("x"));
        assert_eq!(
            parse_target("a.md:1 떪!x").unparsed.as_deref(),
            Some("떪!x")
        );
        // `~` is only an MRFI.
        assert_eq!(ids("a.md:3~~x").3, None);
        let (canonical, _) = format_target(&parse_target("a.md:3~abc!x^st"));
        assert_eq!(canonical, "a.md:3~abc!x^st");
        assert_eq!(format_target(&parse_target("!x")).0, "!x");
        // Without lines, the id is what locates the target.
        assert_eq!(format_target(&parse_target("a.md!x^st")).1, "a.md!x");
        assert_eq!(format_target(&parse_target("!x")).1, "!x");
    }

    #[test]
    fn unparsed_text_makes_a_target_invalid() {
        let t = parse_target("a.md:3~~x");
        assert_eq!((t.line_range, t.unparsed.as_deref()), (None, Some("~~x")));
        let t = parse_target("a.md:3 junk^st");
        assert_eq!(
            (t.line_range, t.unparsed.as_deref()),
            (None, Some("junk^st"))
        );
        assert_eq!(parse_target("a.md!x junk").review_id, None);
        // A rangeless id hint is not tried after lines that failed to parse.
        assert_eq!(parse_target("a.md:3 junk!x").review_id, None);
        for ok in [
            "a.md:3",
            "a.md:3 ",
            "a.md:3~abc ^st !x",
            "a.md:3~{v0;r=1}^s",
            "!x ^s",
        ] {
            assert_eq!(parse_target(ok).unparsed, None, "{ok}");
        }
    }

    #[test]
    fn escaped_markers_in_paths() {
        let t = parse_target(r"a\!b.md:3");
        assert_eq!(
            (t.path.as_str(), t.written_path.as_str()),
            ("a!b.md", r"a\!b.md")
        );
        assert_eq!(format_target(&t).0, r"a\!b.md:3");
        let t = parse_target(r"a\!b.md!x");
        assert_eq!(
            (t.path.as_str(), t.review_id.as_deref()),
            ("a!b.md", Some("x"))
        );
        // Only the escaped `!` is literal: it is not the review-id hint.
        assert_eq!(parse_target(r"a.md\!x").review_id, None);
        assert_eq!(parse_target(r"a\\b\~c\^d.md:1").path, r"a\b~c^d.md");
        // A backslash before anything else stays.
        assert_eq!(parse_target(r"C:\foo.md:1").path, r"C:\foo.md");
        let refs = collect_references(r"<!-- ref: a\;b.md:1; c.md:2 -->");
        let paths: Vec<_> = refs[0].targets.iter().map(|t| t.path.as_str()).collect();
        assert_eq!(paths, ["a;b.md", "c.md"]);
    }

    #[test]
    fn target_spans_locate_each_target_in_the_document() {
        let text = "é <!-- ref: a.md:1; a.md:1 -->\n<!-- @me ref: b.md:2 @agent x -->";
        let refs = collect_references(text);
        let spans: Vec<_> = refs
            .iter()
            .flat_map(target_spans)
            .map(|(a, e, t)| (&text[a..e], t.path.as_str()))
            .collect();
        // The repeated target is found after the first one, not on it.
        assert_eq!(
            spans,
            [("a.md:1", "a.md"), ("a.md:1", "a.md"), ("b.md:2", "b.md")]
        );
        let starts: Vec<_> = target_spans(&refs[0]).iter().map(|s| s.0).collect();
        assert_eq!(starts, [13, 21]);
    }

    #[test]
    fn snapshot_normalization() {
        assert_eq!(
            normalize_snapshot_content("{&&rA1\n x  y\nrA1&&}"),
            "{&& x y &&}"
        );
    }
}
