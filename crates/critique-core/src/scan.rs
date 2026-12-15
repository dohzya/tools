//! Scanner for the review syntax: `<!-- ... -->` and `{?? ... ??}`
//! conversations, CriticMarkup annotations, `@me` / `@agent` messages.

/// Who wrote a message line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Marker {
    /// `@`
    Quick,
    /// `@me`
    Me,
    /// `@agent`
    Agent,
}

impl Marker {
    /// Source spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quick => "@",
            Self::Me => "@me",
            Self::Agent => "@agent",
        }
    }
}

/// Kind of a review annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `{++ ++}`
    Addition,
    /// `{-- --}`
    Deletion,
    /// `{~~ ~> ~~}`
    Substitution,
    /// `{== ==}`
    Highlight,
    /// `{>> <<}`
    Comment,
    /// `{?? ??}` without any marker
    Discussion,
    /// A block with at least one `@` marker
    Conversation,
}

impl Kind {
    /// Name used in ids and JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Addition => "addition",
            Self::Deletion => "deletion",
            Self::Substitution => "substitution",
            Self::Highlight => "highlight",
            Self::Comment => "comment",
            Self::Discussion => "discussion",
            Self::Conversation => "conversation",
        }
    }
}

/// A located review item (byte offsets, 1-based lines).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotation {
    /// 1-based position among the collected items.
    pub index: usize,
    /// Byte offset of the first character.
    pub start: usize,
    /// Byte offset after the last character.
    pub end: usize,
    /// Source slice.
    pub raw: String,
    /// Kind.
    pub kind: Kind,
    /// First line (1-based).
    pub line_start: usize,
    /// Last line (1-based).
    pub line_end: usize,
    /// Timestamp value written in `{++%ts|`.
    pub timestamp: Option<String>,
}

/// `[ \t\r\n]`
pub(crate) fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// 1-based line of a byte offset. `\n`, `\r\n` and a lone `\r` each end one
/// line (as in `md`; the TS counted only `\n`, so a CR-only file was one line).
pub(crate) fn line_of(text: &str, offset: usize) -> usize {
    let bytes = text.as_bytes();
    let before = &bytes[..offset.min(bytes.len())];
    // A `\r` is a line end unless its `\n` follows; looking past `offset`
    // keeps an offset between the two bytes of a CRLF on the same line.
    1 + before
        .iter()
        .enumerate()
        .filter(|&(i, &b)| b == b'\n' || (b == b'\r' && bytes.get(i + 1) != Some(&b'\n')))
        .count()
}

/// [`line_of`] for many offsets of one text: the line ends are found once,
/// so numbering every item of a document stays linear.
pub(crate) struct LineIndex(Vec<usize>);

impl LineIndex {
    pub(crate) fn new(text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut ends = Vec::new();
        for (i, &b) in bytes.iter().enumerate() {
            // One comparison for most bytes (`\n` and `\r` are below it).
            if b > b'\r' {
                continue;
            }
            if b == b'\n' || (b == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
                ends.push(i);
            }
        }
        Self(ends)
    }

    /// 1-based line of a byte offset, as [`line_of`].
    pub(crate) fn line_of(&self, offset: usize) -> usize {
        1 + self.0.partition_point(|&end| end < offset)
    }
}

/// Source lines without their terminator (`\n`, `\r\n` or `\r`); a final
/// terminator leaves an empty last line, like `split('\n')` did.
pub fn lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            b'\r' => {
                out.push(&text[start..i]);
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(&text[start..]);
    out
}

/// End of `[A-Za-z0-9]{8}` at `at`.
fn alnum8(s: &str, at: usize) -> Option<usize> {
    let b = s.as_bytes().get(at..at + 8)?;
    b.iter().all(u8::is_ascii_alphanumeric).then_some(at + 8)
}

/// End of `[\uac00-\ucbff]{4}` at `at`.
fn hangul4(s: &str, at: usize) -> Option<usize> {
    let mut end = at;
    let mut chars = s.get(at..)?.chars();
    for _ in 0..4 {
        let c = chars.next()?;
        if !('\u{ac00}'..='\u{cbff}').contains(&c) {
            return None;
        }
        end += c.len_utf8();
    }
    Some(end)
}

/// End of the ISO 8601 form accepted by the TS regex (shape only).
fn iso(s: &str, at: usize) -> Option<usize> {
    let b = s.as_bytes();
    let digits = |from: usize, n: usize| {
        b.get(from..from + n)
            .is_some_and(|d| d.iter().all(u8::is_ascii_digit))
    };
    let sep = |i: usize, c: u8| b.get(at + i) == Some(&c);
    if !(digits(at, 4)
        && sep(4, b'-')
        && digits(at + 5, 2)
        && sep(7, b'-')
        && digits(at + 8, 2)
        && sep(10, b'T')
        && digits(at + 11, 2)
        && sep(13, b':')
        && digits(at + 14, 2)
        && sep(16, b':')
        && digits(at + 17, 2))
    {
        return None;
    }
    let tz = at + 19;
    match b.get(tz)? {
        b'Z' => Some(tz + 1),
        b'+' | b'-' => {
            if digits(tz + 1, 2) {
                if b.get(tz + 3) == Some(&b':') && digits(tz + 4, 2) {
                    return Some(tz + 6);
                }
                if digits(tz + 3, 2) {
                    return Some(tz + 5);
                }
            }
            None
        }
        _ => None,
    }
}

/// The three timestamp alternatives, tried in the TS regex order, followed by
/// `accept`.
pub(crate) fn timestamp_value(s: &str, at: usize, accept: impl Fn(usize) -> bool) -> Option<usize> {
    [alnum8, hangul4, iso]
        .iter()
        .find_map(|alt| alt(s, at).filter(|&e| accept(e)))
}

/// One `@`, `@me` or `@agent` message marker (TS `REVIEW_MARKER_RE`).
#[derive(Debug, Clone)]
pub(crate) struct MarkerMatch {
    /// Start of the delimiter before the marker (equals `marker_start` at the string start).
    pub index: usize,
    pub prefix_len: usize,
    pub marker: Marker,
    /// Byte range of the `%timestamp` value (without the `%`).
    pub ts: Option<(usize, usize)>,
    pub end: usize,
}

impl MarkerMatch {
    pub fn marker_start(&self) -> usize {
        self.index + self.prefix_len
    }
}

/// Marker, byte range of its `%timestamp` value, end of the match.
type MarkerParts = (Marker, Option<(usize, usize)>, usize);

/// End of the opener and start of the closer of `s` when `s` is a whole
/// message block: a marker may start right after the opener and end right
/// before the closer (decided 2026-12-15, Etienne: `q @me-->` reads as
/// `q @me -->`, HTML ending a comment at `x-->` too, and `<!--@me x` as
/// `<!-- @me x`, by symmetry).
pub(crate) fn own_delimiters(s: &str) -> Option<(usize, usize)> {
    let syntax = Syntax::of_block(s).filter(|x| x.holds_messages())?;
    let (open, close) = (syntax.opener().len(), syntax.closer().len());
    (s.len() >= open + close && s.ends_with(syntax.closer())).then(|| (open, s.len() - close))
}

/// `p` starts a marker name in `s`; `ends(e)` says whether a marker may end
/// at `e`.
fn marker_with(s: &str, p: usize, ends: impl Fn(usize) -> bool) -> Option<MarkerParts> {
    for (name, marker) in [
        ("@agent", Marker::Agent),
        ("@me", Marker::Me),
        ("@", Marker::Quick),
    ] {
        if !s[p..].starts_with(name) {
            continue;
        }
        let after = p + name.len();
        if s.as_bytes().get(after) == Some(&b'%') {
            if let Some(e) = timestamp_value(s, after + 1, &ends) {
                return Some((marker, Some((after + 1, e)), e));
            }
            continue;
        }
        if ends(after) {
            return Some((marker, None, after));
        }
    }
    None
}

pub(crate) fn marker_at(s: &str, p: usize) -> Option<MarkerParts> {
    let closer = own_delimiters(s).map(|(_, close)| close);
    marker_with(s, p, |e| {
        e == s.len() || blank_at(s, e) || Some(e) == closer
    })
}

/// The opener ends and closer starts of the message blocks of a masked
/// text, found on first use: the scanners of a whole document rarely need
/// them. Blocks are those of the item scan, so a `<!--` quoted in a
/// CriticMarkup change is text.
pub(crate) struct Edges<'a> {
    masked: &'a str,
    edges: std::cell::OnceCell<(Vec<usize>, Vec<usize>)>,
}

impl<'a> Edges<'a> {
    pub(crate) fn new(masked: &'a str) -> Self {
        Self {
            masked,
            edges: std::cell::OnceCell::new(),
        }
    }

    fn get(&self) -> &(Vec<usize>, Vec<usize>) {
        self.edges.get_or_init(|| {
            find_blocks_with(self.masked, |_| true)
                .into_iter()
                .filter(|(_, _, syntax)| syntax.holds_messages())
                .map(|(start, end, syntax)| {
                    (start + syntax.opener().len(), end - syntax.closer().len())
                })
                .unzip()
        })
    }

    /// Whether a marker may start at `p`: after a blank, or right after the
    /// opener of a message block.
    pub(crate) fn marker_starts(&self, p: usize) -> bool {
        let b = self.masked.as_bytes();
        if p > 0 && is_ws(b[p - 1]) {
            return true;
        }
        let after_opener = self.masked[..p].ends_with("<!--") || self.masked[..p].ends_with("{??");
        after_opener && self.get().0.binary_search(&p).is_ok()
    }

    /// Whether a marker may end at `e`: a blank, the end, or the closer of
    /// the message block holding it.
    pub(crate) fn marker_ends(&self, e: usize) -> bool {
        let s = self.masked;
        if e == s.len() || blank_at(s, e) {
            return true;
        }
        if !(s[e..].starts_with("-->") || s[e..].starts_with("??}")) {
            return false;
        }
        self.get().1.binary_search(&e).is_ok()
    }
}

pub(crate) fn find_markers(s: &str) -> Vec<MarkerMatch> {
    let b = s.as_bytes();
    let opener_end = own_delimiters(s).map(|(open, _)| open);
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let (prefix_len, p) = if (i == 0 || Some(i) == opener_end) && b[i] == b'@' {
            (0, i)
        } else if is_ws(b[i]) && b.get(i + 1) == Some(&b'@') {
            (1, i + 1)
        } else {
            i += 1;
            continue;
        };
        match marker_at(s, p) {
            Some((marker, ts, end)) => {
                out.push(MarkerMatch {
                    index: i,
                    prefix_len,
                    marker,
                    ts,
                    end,
                });
                i = end.max(i + 1);
            }
            None => i += 1,
        }
    }
    out
}

/// A `{++%ts|` style metadata prefix (TS `REVIEW_ANNOTATION_TIMESTAMP_RE`).
#[derive(Debug, Clone)]
pub(crate) struct AnnotationTs {
    /// Start of the 3-byte opener.
    pub index: usize,
    /// Byte range of the timestamp value.
    pub ts: (usize, usize),
    /// Byte offset after the closing `|`.
    pub end: usize,
}

pub(crate) fn find_annotation_timestamps(s: &str) -> Vec<AnnotationTs> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 < s.len() {
        if let Some(m) = annotation_timestamp_at(s, i) {
            i = m.end;
            out.push(m);
            continue;
        }
        i += 1;
    }
    out
}

/// The `{++%ts|` prefix at `i`, if any (`i + 4 < s.len()`).
fn annotation_timestamp_at(s: &str, i: usize) -> Option<AnnotationTs> {
    let b = s.as_bytes();
    let opener = b[i] == b'{' && matches!(&b[i + 1..i + 3], b"++" | b"--" | b"==" | b">>" | b"~~");
    if !(opener && b[i + 3] == b'%') {
        return None;
    }
    let e = timestamp_value(s, i + 4, |e| b.get(e) == Some(&b'|'))?;
    Some(AnnotationTs {
        index: i,
        ts: (i + 4, e),
        end: e + 1,
    })
}

/// End of a `%timestamp|` metadata prefix starting at `at` (the `%`).
pub fn metadata_prefix_end(s: &str, at: usize) -> Option<usize> {
    if s.as_bytes().get(at) != Some(&b'%') {
        return None;
    }
    timestamp_value(s, at + 1, |e| s.as_bytes().get(e) == Some(&b'|')).map(|e| e + 1)
}

/// Removes `%timestamp` parts (TS `stripReviewTimestamps`), plus the
/// `%timestamp` of `ref%timestamp:` prefixes, which the TS kept: the text
/// anchors of ids and the fingerprints then ignore the timestamp format.
pub(crate) fn strip_timestamps(text: &str) -> String {
    let mut first = String::with_capacity(text.len());
    let mut cursor = 0;
    for m in find_markers(text) {
        first.push_str(&text[cursor..m.end.min(m.marker_start() + m.marker.as_str().len())]);
        cursor = m.end;
    }
    first.push_str(&text[cursor..]);
    let mut out = String::with_capacity(first.len());
    let mut cursor = 0;
    for m in find_annotation_timestamps(&first) {
        out.push_str(&first[cursor..m.index + 3]);
        cursor = m.end;
    }
    out.push_str(&first[cursor..]);
    let mut stripped = String::with_capacity(out.len());
    let mut cursor = 0;
    for (a, e) in crate::refs::reference_timestamp_spans(&out) {
        // `a - 1` is the `%`.
        stripped.push_str(&out[cursor..a - 1]);
        cursor = e;
    }
    stripped.push_str(&out[cursor..]);
    stripped
}

pub(crate) fn is_escaped_at(text: &str, offset: usize) -> bool {
    text.as_bytes()[..offset]
        .iter()
        .rev()
        .take_while(|&&b| b == b'\\')
        .count()
        % 2
        == 1
}

/// Length of the line continuation (`\` then `\n`, `\r\n` or `\r`) at `i`,
/// if the backslash there is the last of an odd run (decided 2026-12-02,
/// E8; an even run is escaped backslashes, as for markers).
pub(crate) fn continuation_at(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'\\') || is_escaped_at(s, i) {
        return None;
    }
    match b.get(i + 1) {
        Some(b'\n') => Some(2),
        Some(b'\r') if b.get(i + 2) == Some(&b'\n') => Some(3),
        Some(b'\r') => Some(2),
        _ => None,
    }
}

/// A blank for the marker rules: whitespace, or a line continuation.
pub(crate) fn blank_at(s: &str, i: usize) -> bool {
    s.as_bytes().get(i).is_some_and(|&c| is_ws(c)) || continuation_at(s, i).is_some()
}

/// A message block with its continuations joined, and where each byte of
/// the joined text comes from.
pub(crate) struct Joined {
    pub text: String,
    /// Offset in the raw block of each joined byte, plus the end.
    pub raw_offsets: Vec<usize>,
}

/// `raw` with every line continuation replaced by one space when the block
/// holds review text (see [`Syntax::continues_lines`]); other blocks are
/// document text, where a trailing backslash is a CommonMark hard line break.
pub(crate) fn join_continuations(raw: &str) -> Joined {
    let messages = Syntax::of_block(raw).is_some_and(Syntax::continues_lines);
    // A continuation needs a backslash: without one the joined text is the
    // block itself.
    if !(messages && raw.contains('\\')) {
        return Joined {
            text: raw.to_string(),
            raw_offsets: (0..=raw.len()).collect(),
        };
    }
    let mut text = String::with_capacity(raw.len());
    let mut raw_offsets = Vec::with_capacity(raw.len() + 1);
    let mut i = 0;
    while i < raw.len() {
        if messages && let Some(len) = continuation_at(raw, i) {
            // The blanks around it collapse into its one space (decided
            // 2026-12-03); the space maps to the first blank removed.
            let mut at = i;
            while text.ends_with([' ', '\t']) {
                text.pop();
                at = raw_offsets.pop().unwrap_or(at);
            }
            text.push(' ');
            raw_offsets.push(at);
            i += len;
            while matches!(raw.as_bytes().get(i), Some(b' ' | b'\t')) {
                i += 1;
            }
            continue;
        }
        let c = raw[i..].chars().next().unwrap_or_default();
        text.push(c);
        raw_offsets.extend(i..i + c.len_utf8());
        i += c.len_utf8();
    }
    raw_offsets.push(raw.len());
    Joined { text, raw_offsets }
}

/// `lastIndexOf(close)`; every conversation block ends with its closer.
pub(crate) fn conversation_close_start(raw: &str) -> usize {
    let close = if raw.starts_with("<!--") {
        "-->"
    } else {
        "??}"
    };
    raw.rfind(close).unwrap_or(raw.len())
}

/// A byte range `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// First byte.
    pub start: usize,
    /// Byte after the last one.
    pub end: usize,
}

impl Span {
    /// The empty span at `at`.
    pub fn empty(at: usize) -> Self {
        Self { start: at, end: at }
    }

    /// The span moved `by` bytes forward.
    pub fn shifted(self, by: usize) -> Self {
        Self {
            start: self.start + by,
            end: self.end + by,
        }
    }
}

/// Where the parts of a message line are written, as raw byte ranges: they
/// keep escapes and line continuations as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageSpans {
    /// The blanks before the marker when only blanks precede it on its
    /// physical line (a line after a continuation counts); otherwise empty,
    /// at the marker.
    pub indent: Span,
    /// The marker with its `%timestamp` (`@me%1VB66I0Y`).
    pub marker: Span,
    /// The marker without its `%timestamp` (`@me`).
    pub role: Span,
    /// The `%timestamp` after the role (`%1VB66I0Y`), so the two can be
    /// coloured apart.
    pub stamp: Option<Span>,
    /// The timestamp value, without the `%`.
    pub timestamp: Option<Span>,
    /// The blanks between the marker and the body (a continuation included);
    /// for an empty message, the blanks after the marker on its line.
    pub gap: Span,
    /// The trimmed message text; empty at the marker end for an empty message.
    pub body: Span,
    /// The body of the last message of the conversation when it is a human
    /// `ok` (any case), the one that resolves it; earlier ones have none.
    pub ok: Option<Span>,
}

impl MessageSpans {
    /// The spans moved `by` bytes forward.
    pub fn shifted(self, by: usize) -> Self {
        Self {
            indent: self.indent.shifted(by),
            marker: self.marker.shifted(by),
            role: self.role.shifted(by),
            stamp: self.stamp.map(|s| s.shifted(by)),
            timestamp: self.timestamp.map(|s| s.shifted(by)),
            gap: self.gap.shifted(by),
            body: self.body.shifted(by),
            ok: self.ok.map(|s| s.shifted(by)),
        }
    }
}

/// No line break once continuations are joined (E8).
pub fn is_inline(raw: &str) -> bool {
    !join_continuations(raw).text.contains(['\n', '\r'])
}

/// One message line of a conversation.
#[derive(Debug, Clone)]
pub struct ReviewLine {
    /// Author marker.
    pub marker: Marker,
    /// Byte offset of the marker in the raw block.
    pub marker_start: usize,
    /// Trimmed message text, escaped delimiters read as text (`--\>` is `-->`).
    pub body: String,
    /// Timestamp value after `%`.
    pub timestamp: Option<String>,
    /// Where its parts are written in the raw block.
    pub spans: MessageSpans,
}

/// Offset of the message text after a marker (skips blanks).
pub(crate) fn body_start(raw: &str, offset: usize) -> usize {
    let b = raw.as_bytes();
    let mut k = offset;
    while matches!(b.get(k), Some(b' ' | b'\t')) {
        k += 1;
    }
    k
}

/// Message lines of a raw block (escaped markers skipped), read on its
/// joined text (see [`join_continuations`]); `marker_start` is in `raw`.
pub fn review_lines(raw: &str) -> Vec<ReviewLine> {
    read_messages(raw).lines
}

/// The messages of a block and [`is_inline`], from one join.
pub(crate) struct Messages {
    pub lines: Vec<ReviewLine>,
    pub inline: bool,
}

fn read_messages(raw: &str) -> Messages {
    let joined = join_continuations(raw);
    let text = joined.text.as_str();
    // Raw range of the joined bytes `[a, e)`, `e > a`.
    let to_raw = |a: usize, e: usize| Span {
        start: joined.raw_offsets[a],
        end: joined.raw_offsets[e - 1] + 1,
    };
    let matches: Vec<_> = find_markers(text)
        .into_iter()
        .filter(|m| !is_escaped_at(text, m.marker_start()))
        .collect();
    let close = conversation_close_start(text);
    let lines = matches
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let start = body_start(text, m.end);
            let next = matches.get(i + 1).map_or(close, MarkerMatch::marker_start);
            let slice = if next > start { &text[start..next] } else { "" };
            let body = md_manipulator::mrfi::js_trim(slice);
            let marker = to_raw(m.marker_start(), m.end);
            let body_span = if body.is_empty() {
                Span::empty(marker.end)
            } else {
                let lead = slice.len()
                    - slice
                        .trim_start_matches(md_manipulator::mrfi::is_js_whitespace)
                        .len();
                to_raw(start + lead, start + lead + body.len())
            };
            // Only a last human `ok` closes the conversation (Resolved).
            let closing = m.marker != Marker::Agent && i + 1 == matches.len();
            ReviewLine {
                marker: m.marker,
                marker_start: marker.start,
                body: crate::escape::unescape(body),
                timestamp: m.ts.map(|(a, e)| text[a..e].to_string()),
                spans: MessageSpans {
                    indent: indent(raw, marker.start),
                    marker,
                    // `marker_at` reads the `%` right after the role.
                    role: m
                        .ts
                        .map_or(marker, |(a, _)| to_raw(m.marker_start(), a - 1)),
                    stamp: m.ts.map(|(a, e)| to_raw(a - 1, e)),
                    timestamp: m.ts.map(|(a, e)| to_raw(a, e)),
                    // Up to where the byte after the blanks comes from:
                    // `to_raw` would stop in the blanks a continuation
                    // collapses.
                    gap: Span {
                        start: marker.end,
                        end: joined.raw_offsets[start],
                    },
                    body: body_span,
                    ok: (closing && body.eq_ignore_ascii_case("ok")).then_some(body_span),
                },
            }
        })
        .collect();
    Messages {
        lines,
        inline: !text.contains(['\n', '\r']),
    }
}

/// The blanks before `marker` when nothing else precedes it on its line.
fn indent(raw: &str, marker: usize) -> Span {
    let before = raw[..marker].trim_end_matches([' ', '\t']);
    if before.ends_with(['\n', '\r']) {
        Span {
            start: before.len(),
            end: marker,
        }
    } else {
        Span::empty(marker)
    }
}

fn has_roles(raw: &str) -> bool {
    !review_lines(raw).is_empty()
}

/// A block syntax: its opener and closer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    /// `<!-- -->`
    Html,
    /// `{?? ??}`
    Discussion,
    /// `{++ ++}`
    Addition,
    /// `{-- --}`
    Deletion,
    /// `{== ==}`
    Highlight,
    /// `{>> <<}`
    Comment,
    /// `{~~ ~> ~~}`
    Substitution,
}

impl Syntax {
    /// Every block syntax.
    pub const ALL: [Self; 7] = [
        Self::Html,
        Self::Discussion,
        Self::Addition,
        Self::Deletion,
        Self::Highlight,
        Self::Comment,
        Self::Substitution,
    ];

    /// Opening delimiter.
    pub fn opener(self) -> &'static str {
        match self {
            Self::Html => "<!--",
            Self::Discussion => "{??",
            Self::Addition => "{++",
            Self::Deletion => "{--",
            Self::Highlight => "{==",
            Self::Comment => "{>>",
            Self::Substitution => "{~~",
        }
    }

    /// Closing delimiter.
    pub fn closer(self) -> &'static str {
        match self {
            Self::Html => "-->",
            Self::Discussion => "??}",
            Self::Addition => "++}",
            Self::Deletion => "--}",
            Self::Highlight => "==}",
            Self::Comment => "<<}",
            Self::Substitution => "~~}",
        }
    }

    /// Syntax of a raw block, from its opener.
    pub fn of_block(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| raw.starts_with(s.opener()))
    }

    /// Whether the block may hold messages (`<!-- -->`, `{?? ??}`).
    pub fn holds_messages(self) -> bool {
        matches!(self, Self::Html | Self::Discussion)
    }

    /// Whether a trailing backslash continues a line in the block: the
    /// message blocks and `{>> <<}` comments (decided 2026-12-03), whose
    /// text is review text, not document text.
    pub fn continues_lines(self) -> bool {
        self.holds_messages() || self == Self::Comment
    }
}

/// End of the block opened by `syntax` at `i` (its first closer), if closed.
pub(crate) fn block_end(text: &str, i: usize, syntax: Syntax) -> Option<usize> {
    let from = i + syntax.opener().len();
    text.get(from..)?;
    let closer = syntax.closer();
    if syntax == Syntax::Substitution {
        let after = find_from(text, from, "~>")? + 2;
        return find_from(text, after, closer).map(|j| j + closer.len());
    }
    find_from(text, from, closer).map(|k| k + closer.len())
}

/// Offset of the first `pat` in `text` at or after `from`. A plain byte
/// search: `str::find` sets up a searcher on every call, which costs more
/// than the search for the short distances between delimiters.
pub(crate) fn find_from(text: &str, from: usize, pat: &str) -> Option<usize> {
    let (h, p) = (text.as_bytes(), pat.as_bytes());
    let mut i = from;
    while i + p.len() <= h.len() {
        i += h[i..].iter().position(|&b| b == p[0])?;
        if h[i..].starts_with(p) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Opener at `i` among the syntaxes `accept` keeps.
pub(crate) fn opener_at(text: &str, i: usize, accept: &impl Fn(Syntax) -> bool) -> Option<Syntax> {
    // Every opener starts with one of these: most bytes are rejected here,
    // not by seven comparisons (the scans call this at every byte).
    if !matches!(text.as_bytes().get(i), Some(b'<' | b'{')) {
        return None;
    }
    let rest = text.get(i..)?;
    Syntax::ALL
        .into_iter()
        .find(|&s| accept(s) && rest.starts_with(s.opener()))
}

/// Result of the block pass.
pub(crate) struct BlockPass {
    /// Complete blocks: start, end, syntax.
    pub blocks: Vec<(usize, usize, Syntax)>,
    /// Openers without closer: start, syntax.
    pub unclosed: Vec<(usize, Syntax)>,
}

/// Blocks of the syntaxes `accept` keeps, scanning left to right: the
/// leftmost opener wins and its first closer ends the block, so other
/// delimiters inside it are text (no nesting, no backtracking). An opener
/// without closer is skipped (and recorded).
pub(crate) fn block_pass(text: &str, accept: impl Fn(Syntax) -> bool) -> BlockPass {
    let mut pass = BlockPass {
        blocks: Vec::new(),
        unclosed: Vec::new(),
    };
    let mut i = 0;
    while i < text.len() {
        // Openers are ASCII: a match always sits on a char boundary.
        if let Some(s) = opener_at(text, i, &accept) {
            match block_end(text, i, s) {
                Some(e) => {
                    pass.blocks.push((i, e, s));
                    i = e;
                    continue;
                }
                None => pass.unclosed.push((i, s)),
            }
        }
        i += 1;
    }
    pass
}

/// Complete blocks of [`block_pass`].
pub(crate) fn find_blocks_with(
    text: &str,
    accept: impl Fn(Syntax) -> bool,
) -> Vec<(usize, usize, Syntax)> {
    block_pass(text, accept).blocks
}

/// Raw blocks. `critic` adds the CriticMarkup annotations to the two block
/// syntaxes of conversations (JS regex alternation, lazy).
/// Code outside the blocks is skipped (see [`crate::code`]).
fn find_blocks(text: &str, critic: bool) -> Vec<(usize, usize)> {
    find_blocks_with(&crate::code::mask(text), |s| critic || s.holds_messages())
        .into_iter()
        .map(|(a, e, _)| (a, e))
        .collect()
}

pub(crate) fn annotation_kind(raw: &str) -> Option<Kind> {
    read_block(raw).map(|(k, _)| k)
}

/// Kind of a raw block, with the messages of a conversation (read once:
/// the layout needs them too).
fn read_block(raw: &str) -> Option<(Kind, Option<Messages>)> {
    let messages = || Some(read_messages(raw)).filter(|m| !m.lines.is_empty());
    if raw.starts_with("<!--") && raw.ends_with("-->") {
        return messages().map(|m| (Kind::Conversation, Some(m)));
    }
    let pairs = [
        ("{++", "++}", Kind::Addition),
        ("{--", "--}", Kind::Deletion),
        ("{==", "==}", Kind::Highlight),
        ("{>>", "<<}", Kind::Comment),
        ("{~~", "~~}", Kind::Substitution),
    ];
    for (open, close, kind) in pairs {
        if raw.starts_with(open) && raw.ends_with(close) {
            return Some((kind, None));
        }
    }
    if raw.starts_with("{??") && raw.ends_with("??}") {
        return Some(match messages() {
            Some(m) => (Kind::Conversation, Some(m)),
            None => (Kind::Discussion, None),
        });
    }
    None
}

/// Metadata timestamp of `{++%ts|...`, looked up right after the opener.
fn metadata_timestamp(raw: &str) -> Option<String> {
    if raw.len() <= 4 {
        return None;
    }
    let ts = annotation_timestamp_at(raw, 0)?;
    Some(raw[ts.ts.0..ts.ts.1].to_string())
}

fn make(
    text: &str,
    lines: &LineIndex,
    index: usize,
    start: usize,
    end: usize,
    kind: Kind,
    timestamp: Option<String>,
) -> Annotation {
    Annotation {
        index,
        start,
        end,
        raw: text[start..end].to_string(),
        kind,
        line_start: lines.line_of(start),
        line_end: lines.line_of(start.max(end - 1)),
        timestamp,
    }
}

/// Collects every annotation, in document order.
pub fn collect_annotations(text: &str) -> Vec<Annotation> {
    collect_read(text).into_iter().map(|(a, _)| a).collect()
}

/// [`collect_annotations`], with the messages of each conversation.
pub(crate) fn collect_read(text: &str) -> Vec<(Annotation, Option<Messages>)> {
    let lines = LineIndex::new(text);
    let mut out = Vec::new();
    for (start, end) in find_blocks(text, true) {
        let raw = &text[start..end];
        let Some((kind, messages)) = read_block(raw) else {
            continue;
        };
        let a = make(
            text,
            &lines,
            out.len() + 1,
            start,
            end,
            kind,
            metadata_timestamp(raw),
        );
        out.push((a, messages));
    }
    out
}

/// Conversation blocks only (`<!-- -->` or `{?? ??}` holding at least one marker).
pub fn collect_conversations(text: &str) -> Vec<Annotation> {
    let lines = LineIndex::new(text);
    let mut out = Vec::new();
    for (start, end) in find_blocks(text, false) {
        if has_roles(&text[start..end]) {
            out.push(make(
                text,
                &lines,
                out.len() + 1,
                start,
                end,
                Kind::Conversation,
                None,
            ));
        }
    }
    out
}

/// Conversation state, from the last message line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// No message, or last message by the agent.
    Open,
    /// Last message by a human, empty.
    Wip,
    /// Last message by a human.
    Handled,
    /// Last message by a human is `ok`.
    Resolved,
}

/// Status of a raw conversation block.
pub fn conversation_status(raw: &str) -> Status {
    status_of(&review_lines(raw))
}

/// Status of the message lines of a conversation.
pub fn status_of(lines: &[ReviewLine]) -> Status {
    let Some(last) = lines.last() else {
        return Status::Open;
    };
    if last.marker == Marker::Agent {
        return Status::Open;
    }
    let body = md_manipulator::mrfi::js_trim(&last.body);
    if body.is_empty() {
        Status::Wip
    } else if body.eq_ignore_ascii_case("ok") {
        Status::Resolved
    } else {
        Status::Handled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "intro @me hi\n<!-- @agent%1VB66I0Y question\n@me answer -->\n{++%1VB66I0Y|add++} {>> note <<} {?? plain ??} {~~a~>b~~}\n";

    #[test]
    fn find_from_is_str_find_from_an_offset() {
        let text = "é --> -- ->--> ~~ ~>~~} -";
        for pat in ["-->", "~>", "~~}", "--}", "é"] {
            for from in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
                let expected = text[from..].find(pat).map(|k| from + k);
                assert_eq!(find_from(text, from, pat), expected, "{pat} {from}");
            }
        }
    }

    #[test]
    fn the_line_index_numbers_like_line_of() {
        let text = "a\nb\r\nc\rd\n\r\n\re";
        let index = LineIndex::new(text);
        for at in 0..=text.len() {
            assert_eq!(index.line_of(at), line_of(text, at), "{at}");
        }
    }

    #[test]
    fn annotations_match_ts() {
        let got: Vec<_> = collect_annotations(TEXT)
            .iter()
            .map(|a| {
                (
                    a.kind,
                    a.start,
                    a.end,
                    a.line_start,
                    a.line_end,
                    a.timestamp.clone(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (Kind::Conversation, 13, 57, 2, 3, None),
                (Kind::Addition, 58, 77, 4, 4, Some("1VB66I0Y".into())),
                (Kind::Comment, 78, 90, 4, 4, None),
                (Kind::Discussion, 91, 104, 4, 4, None),
                (Kind::Substitution, 105, 115, 4, 4, None),
            ]
        );
    }

    #[test]
    fn statuses() {
        assert_eq!(
            conversation_status("<!-- @agent q\n@me answer -->"),
            Status::Handled
        );
        assert_eq!(conversation_status("<!-- @agent q -->"), Status::Open);
        assert_eq!(conversation_status("<!-- @agent q @me -->"), Status::Wip);
        assert_eq!(
            conversation_status("<!-- @agent q @me OK -->"),
            Status::Resolved
        );
        assert_eq!(conversation_status("{++x++}"), Status::Open);
    }

    #[test]
    fn unclosed_and_escaped() {
        assert!(collect_annotations("<!-- @me never closed").is_empty());
        assert!(collect_annotations("<!-- \\@me nothing -->").is_empty());
        assert_eq!(collect_annotations("a\r\nb {++x++}\r\n")[0].line_start, 2);
    }

    #[test]
    fn crlf_lf_and_lone_cr_number_lines_alike() {
        for eol in ["\n", "\r\n", "\r"] {
            let text = format!("a{eol}b{eol}{{?? @me x{eol}y ??}}{eol}c {{++z++}}{eol}");
            let lines: Vec<_> = collect_annotations(&text)
                .iter()
                .map(|a| (a.line_start, a.line_end))
                .collect();
            assert_eq!(lines, [(3, 4), (5, 5)], "eol {eol:?}");
        }
    }

    #[test]
    fn mixed_endings_and_a_cr_before_the_offset_pair() {
        // \r\n counts once, a lone \r counts, and an offset between the two
        // bytes of a CRLF is still on the line the pair terminates.
        let text = "a\r\nb\rc {++x++}";
        assert_eq!(collect_annotations(text)[0].line_start, 3);
        assert_eq!(line_of(text, 2), 1);
        assert_eq!(line_of(text, 3), 2);
    }

    proptest::proptest! {
        #[test]
        fn a_line_index_numbers_offsets_like_line_of(
            text in "[a\r\n\u{e9}]{0,40}",
            at in 0usize..48,
        ) {
            let index = LineIndex::new(&text);
            proptest::prop_assert_eq!(index.line_of(at), line_of(&text, at));
        }
    }

    #[test]
    fn lines_splits_at_every_ending() {
        assert_eq!(lines("a\r\nb\rc\nd"), ["a", "b", "c", "d"]);
        assert_eq!(lines("a\r\n"), ["a", ""]);
        assert_eq!(lines(""), [""]);
    }

    use crate::timestamp::Format;

    const MIXED: &str = "<!-- @agent%1VB66I0Y q\n@me%갚뚭씀갼 a\n@me: bare -->\n{++%2026-01-01T01:00:00+01:00|add++} {--del--}\n";

    #[test]
    fn convert_rewrites_every_existing_timestamp() {
        let iso = "2026-01-01T01:00:00+01:00";
        assert_eq!(
            convert_timestamps(MIXED, Format::Iso).unwrap(),
            (
                2,
                format!(
                    "<!-- @agent%{iso} q\n@me%{iso} a\n@me: bare -->\n{{++%{iso}|add++}} {{--del--}}\n"
                )
            )
        );
        assert_eq!(
            convert_timestamps(MIXED, Format::Compact).unwrap(),
            (
                2,
                "<!-- @agent%1VB66I0Y q\n@me%1VB66I0Y a\n@me: bare -->\n{++%1VB66I0Y|add++} {--del--}\n"
                    .to_string()
            )
        );
    }

    #[test]
    fn convert_leaves_what_the_parser_does_not_read_as_a_timestamp() {
        let text = "100%discount a%20bcdefgh x @me%1VB66I0Yx {++%1VB66I0Y add++}\n";
        assert_eq!(
            convert_timestamps(text, Format::Iso).unwrap(),
            (0, text.to_string())
        );
    }

    #[test]
    fn convert_is_transform_without_stamping() {
        let text =
            "<!-- @agent%1VB66I0Y q\n@me%갚뚭씀갼 a -->\n{++%2026-01-01T01:00:00+01:00|add++}\n";
        for format in [Format::Compact, Format::Hangul, Format::Iso] {
            assert_eq!(
                convert_timestamps(text, format).unwrap(),
                transform_timestamps(text, "unused", format).unwrap()
            );
        }
    }

    #[test]
    fn timestamp_spans_are_the_values_convert_rewrites() {
        let text = "<!-- ref%1VB66I0Y: a.md:1 -->\n50%discount a%20bcdefgh x@me%1VB66I0Y\n{++%갚뚭씀갼|add++}\n";
        let values: Vec<_> = timestamp_spans(text)
            .into_iter()
            .map(|(a, e)| &text[a..e])
            .collect();
        assert_eq!(values, ["1VB66I0Y", "1VB66I0Y", "갚뚭씀갼"]);
        let (count, _) = convert_timestamps(text, Format::Iso).unwrap();
        assert_eq!(timestamp_spans(text).len(), count);
    }

    const REFS: &str = "<!-- ref%1VB66I0Y: a.md:1 -->\n<!--\n  ref%갚뚭씀갼:\n  a.md:2;\n  b.md\n-->\n<!-- ref: a.md:3 --> <!-- ref%1VB66I0Y: -->\n";

    #[test]
    fn convert_rewrites_reference_prefixes() {
        let iso = "2026-01-01T01:00:00+01:00";
        assert_eq!(
            convert_timestamps(REFS, Format::Iso).unwrap(),
            (
                2,
                format!(
                    "<!-- ref%{iso}: a.md:1 -->\n<!--\n  ref%{iso}:\n  a.md:2;\n  b.md\n-->\n<!-- ref: a.md:3 --> <!-- ref%1VB66I0Y: -->\n"
                )
            )
        );
    }

    #[test]
    fn format_stats_count_reference_prefixes() {
        // The `ref%` of a comment without target is not a reference.
        assert_eq!(
            timestamp_format_stats(REFS),
            FormatStats {
                compact: 1,
                hangul: 1,
                iso: 0
            }
        );
    }

    #[test]
    fn transform_rewrites_reference_prefixes_without_stamping_bare_ones() {
        let (count, out) = transform_timestamps(REFS, "STAMPED0", Format::Compact).unwrap();
        assert_eq!(count, 1);
        assert_eq!(
            out,
            "<!-- ref%1VB66I0Y: a.md:1 -->\n<!--\n  ref%1VB66I0Y:\n  a.md:2;\n  b.md\n-->\n<!-- ref: a.md:3 --> <!-- ref%1VB66I0Y: -->\n"
        );
    }

    #[test]
    fn only_the_long_closer_ends_a_discussion_block() {
        // Decided 2026-11-27 (D12): `?}` is text inside `{?? ... ??}`.
        let text = "x {?? @me a ?} b ??} y";
        let whole = (2, text.len() - 2);
        let spans = |items: Vec<Annotation>| -> Vec<(usize, usize, Kind)> {
            items.iter().map(|a| (a.start, a.end, a.kind)).collect()
        };
        assert_eq!(
            spans(collect_conversations(text)),
            [(whole.0, whole.1, Kind::Conversation)]
        );
        assert_eq!(
            spans(collect_annotations(text)),
            [(whole.0, whole.1, Kind::Conversation)]
        );
        assert_eq!(review_lines(&text[whole.0..whole.1])[0].body, "a ?} b");
        assert!(collect_annotations("{?? a ?}").is_empty());
    }

    #[test]
    fn a_colon_after_a_marker_is_text() {
        // Decided 2026-11-27: `@me: y` is not a marker; a marker ends at a
        // blank or the end of the content, and a colon after that blank is
        // part of the body.
        let messages = |raw: &str| -> Vec<(Marker, String)> {
            review_lines(raw)
                .into_iter()
                .map(|l| (l.marker, l.body))
                .collect()
        };
        assert!(messages("<!--\n@agent: question ?\n@me: y\n-->").is_empty());
        assert!(messages("{?? @me:c @: d @me:??}").is_empty());
        assert_eq!(
            messages("{?? @agent : b @me:c @: d ??}"),
            [(Marker::Agent, ": b @me:c @: d".to_string())]
        );
        let (count, out) = transform_timestamps(
            "<!-- @me: y -->\n{?? @agent : b @me:c ??}",
            "1VB66I0Y",
            Format::Compact,
        )
        .unwrap();
        assert_eq!(
            (count, out.as_str()),
            (1, "<!-- @me: y -->\n{?? @agent%1VB66I0Y : b @me:c ??}")
        );
    }

    #[test]
    fn a_continuation_is_one_blank_inside_message_blocks() {
        // Decided 2026-12-02 (E8): `\`-newline reads as one space.
        let read = |raw: &str| -> Vec<(Marker, String, Option<String>)> {
            review_lines(raw)
                .into_iter()
                .map(|l| (l.marker, l.body, l.timestamp))
                .collect()
        };
        for eol in ["\n", "\r\n", "\r"] {
            for (continued, joined) in [
                (
                    format!("<!-- @agent a\\{eol}@me b -->"),
                    "<!-- @agent a @me b -->",
                ),
                (format!("{{?? @me\\{eol}body ??}}"), "{?? @me body ??}"),
                (
                    format!("<!-- @agent%1VB66I0Y\\{eol}q -->"),
                    "<!-- @agent%1VB66I0Y q -->",
                ),
                (
                    format!("<!-- @agent one\\{eol}two -->"),
                    "<!-- @agent one two -->",
                ),
                // Blanks around a continuation collapse into its one space
                // (decided 2026-12-03).
                (
                    format!("<!-- @agent question \\{eol}  next -->"),
                    "<!-- @agent question next -->",
                ),
                (format!("{{?? @me a\t\\{eol}\tb ??}}"), "{?? @me a b ??}"),
                (
                    format!("<!-- @agent a \\{eol} \\{eol}b -->"),
                    "<!-- @agent a b -->",
                ),
                (
                    format!("<!-- @agent q @me \\{eol}   body -->"),
                    "<!-- @agent q @me body -->",
                ),
            ] {
                assert_eq!(read(&continued), read(joined), "{continued:?}");
                assert_eq!(conversation_status(&continued), conversation_status(joined));
            }
        }
        let raw = "<!-- @agent a\\\n@me b -->";
        assert_eq!(review_lines(raw)[1].marker_start, raw.find("@me").unwrap());
        let raw = "<!-- @agent a \\\n  @me b -->";
        assert_eq!(review_lines(raw)[1].marker_start, raw.find("@me").unwrap());
        // An even run is escaped backslashes, not a continuation.
        assert_eq!(
            read("<!-- @agent a\\\\\nb -->")[0].1,
            "a\\\\\nb".to_string()
        );
    }

    #[test]
    fn a_marker_glued_to_its_closer_is_a_marker() {
        let read = |raw: &str| {
            review_lines(raw)
                .into_iter()
                .map(|l| (l.marker, l.body, l.timestamp))
                .collect::<Vec<_>>()
        };
        let q = (Marker::Agent, "q".to_string(), None);
        let empty = |ts: Option<&str>| (Marker::Me, String::new(), ts.map(String::from));
        assert_eq!(read("<!-- @agent q @me-->"), [q.clone(), empty(None)]);
        assert_eq!(read("{?? @agent q @me??}"), [q.clone(), empty(None)]);
        assert_eq!(
            read("<!-- @agent q\n@me%1VB66I0Y-->"),
            [q.clone(), empty(Some("1VB66I0Y"))]
        );
        assert_eq!(read("<!-- @agent q @-->")[1].0, Marker::Quick);
        assert_eq!(conversation_status("<!-- @agent q @me-->"), Status::Wip);
        // Another block's closer is text, and so is an escaped marker.
        assert_eq!(read("<!-- @agent q @me??} -->").len(), 1);
        assert_eq!(read("{?? @agent q @me--> ??}").len(), 1);
        assert_eq!(read("<!-- @agent q \\@me-->").len(), 1);
        // `{>> <<}` holds no messages at all.
        assert_eq!(
            collect_annotations("{>> @agent q @me<<}")[0].kind,
            Kind::Comment
        );
    }

    #[test]
    fn a_marker_glued_to_its_opener_is_a_marker() {
        let read = |raw: &str| {
            review_lines(raw)
                .into_iter()
                .map(|l| (l.marker, l.body, l.timestamp))
                .collect::<Vec<_>>()
        };
        let me =
            |body: &str, ts: Option<&str>| (Marker::Me, body.to_string(), ts.map(String::from));
        assert_eq!(read("<!--@me x -->"), [me("x", None)]);
        assert_eq!(read("{??@me x ??}"), [me("x", None)]);
        assert_eq!(
            read("<!--@me%1VB66I0Y x @agent q -->"),
            [
                me("x", Some("1VB66I0Y")),
                (Marker::Agent, "q".to_string(), None)
            ]
        );
        assert_eq!(read("<!--@me\nx\n-->"), [me("x", None)]);
        // Glued to both delimiters: an empty message.
        assert_eq!(read("<!--@me-->"), [me("", None)]);
        assert_eq!(read("<!--@-->")[0].0, Marker::Quick);
        assert_eq!(read("{??@??}")[0].0, Marker::Quick);
        // A discussion whose only marker is glued is a conversation.
        assert_eq!(
            collect_annotations("{??@agent q ??}")[0].kind,
            Kind::Conversation
        );
        assert_eq!(conversation_status("<!--@agent q -->"), Status::Open);
        // Not a marker: another word, an escape, a block holding no messages.
        assert_eq!(read("<!--@mention -->"), []);
        assert_eq!(read("<!--@include: a.md-->"), []);
        assert_eq!(read("<!--@me: x -->"), []);
        assert_eq!(read("<!--\\@me x -->"), []);
        assert_eq!(collect_annotations("{>>@me x<<}")[0].kind, Kind::Comment);
        assert!(
            collect_annotations("{++ <!--@me x --> ++}")
                .iter()
                .all(|a| a.kind == Kind::Addition)
        );
    }

    #[test]
    fn stamping_reads_back_a_marker_glued_to_its_opener() {
        let stamp = |text: &str| transform_timestamps(text, "STAMPED0", Format::Compact).unwrap();
        for (text, stamped) in [
            ("<!--@me x -->", "<!--@me%STAMPED0 x -->"),
            ("{??@ q ??}", "{??@me%STAMPED0 q ??}"),
            ("<!--@-->", "<!--@me%STAMPED0-->"),
        ] {
            assert_eq!(stamp(text), (1, stamped.to_string()));
            assert_eq!(
                review_lines(stamped)[0].timestamp.as_deref(),
                Some("STAMPED0")
            );
        }
        // Not the opener of a message block: text, left alone.
        for text in [
            "{++ <!--@me x --> ++}",
            "{>>@me x<<}",
            "<!--@me x",
            "<\\!--@me x -->",
            "`<!--@me x -->`",
        ] {
            assert!(!stamp(text).1.contains("@me%"), "{text:?}");
        }
        // The closer of a message block quoted in a change is text too.
        assert!(!stamp("{++ <!-- q @me--> ++}").1.contains("@me%"));
    }

    #[test]
    fn stamping_reads_back_a_marker_glued_to_its_closer() {
        let stamp = |text: &str| transform_timestamps(text, "STAMPED0", Format::Compact).unwrap();
        for (text, stamped) in [
            ("<!-- q @me-->", "<!-- q @me%STAMPED0-->"),
            ("{?? q @??}", "{?? q @me%STAMPED0??}"),
        ] {
            assert_eq!(stamp(text), (1, stamped.to_string()));
            assert_eq!(
                review_lines(stamped)[0].timestamp.as_deref(),
                Some("STAMPED0")
            );
        }
        // Not the closer of a message block: text, left alone.
        for text in [
            "<!-- q @me??} -->",
            "{?? q @me--> ??}",
            "q @me-->",
            "{>> q @me<<}",
        ] {
            assert!(!stamp(text).1.contains("@me%"), "{text:?}");
        }
        let iso = "<!-- @agent q @me%2026-01-01T01:00:00+01:00-->";
        assert_eq!(timestamp_spans(iso).len(), 1);
        assert_eq!(
            convert_timestamps(iso, Format::Compact).unwrap().1,
            "<!-- @agent q @me%1VB66I0Y-->"
        );
        assert_eq!(timestamp_spans("<!-- q @me%1VB66I0Y??} -->"), []);
    }

    #[test]
    fn stamping_and_converting_see_a_continuation_as_a_blank() {
        let (count, out) =
            transform_timestamps("<!-- @me\\\nx -->", "STAMPED0", Format::Compact).unwrap();
        assert_eq!((count, out.as_str()), (1, "<!-- @me%STAMPED0\\\nx -->"));
        let (count, out) =
            convert_timestamps("<!-- @me%2026-01-01T00:00:00Z\\\nx -->", Format::Compact).unwrap();
        assert_eq!(count, 1, "{out}");
    }

    #[test]
    fn timestamp_spans_keep_unparsable_values_of_a_valid_shape() {
        let text = "@me%2026-02-30T00:00:00Z x";
        assert_eq!(timestamp_spans(text), [(4, 24)]);
    }

    /// Review syntax quoted in code, around one real conversation (line 5).
    const CODE: &str = "Use `{++` and `@me x` to add.\n```mermaid\nA --> B {?? @agent q ??}\n```\n<!-- @agent `a` b -->\n";

    #[test]
    fn code_outside_blocks_holds_no_item() {
        let spans = |items: Vec<Annotation>| -> Vec<_> {
            items
                .iter()
                .map(|a| (a.raw.clone(), a.line_start))
                .collect()
        };
        let want = vec![("<!-- @agent `a` b -->".to_string(), 5)];
        assert_eq!(spans(collect_annotations(CODE)), want);
        assert_eq!(spans(collect_conversations(CODE)), want);
    }

    #[test]
    fn stamping_and_conversion_skip_code() {
        let (count, out) = transform_timestamps(CODE, "STAMPED0", Format::Compact).unwrap();
        assert_eq!(count, 1);
        assert_eq!(out, CODE.replace("<!-- @agent `", "<!-- @agent%STAMPED0 `"));
        let quoted = "`<!-- @me%2026-01-01T00:00:00Z x -->` `{++%2026-01-01T00:00:00Z|a++}`";
        assert_eq!(timestamp_spans(quoted), []);
        assert_eq!(
            convert_timestamps(quoted, Format::Compact).unwrap(),
            (0, quoted.to_string())
        );
    }

    /// Text of each span of every message of `raw`: indent, marker,
    /// timestamp, body, ok.
    type SpanTexts<'a> = (&'a str, &'a str, Option<&'a str>, &'a str, Option<&'a str>);

    fn span_texts(raw: &str) -> Vec<SpanTexts<'_>> {
        let at = |s: Span| &raw[s.start..s.end];
        review_lines(raw)
            .iter()
            .map(|l| {
                let s = l.spans;
                (
                    at(s.indent),
                    at(s.marker),
                    s.timestamp.map(at),
                    at(s.body),
                    s.ok.map(at),
                )
            })
            .collect()
    }

    #[test]
    fn message_spans_of_a_multiline_block() {
        for eol in ["\n", "\r\n", "\r"] {
            let raw = format!("<!--{eol}  @agent%1VB66I0Y q{eol}\t@me ok{eol}-->");
            assert_eq!(
                span_texts(&raw),
                vec![
                    ("  ", "@agent%1VB66I0Y", Some("1VB66I0Y"), "q", None),
                    ("\t", "@me", None, "ok", Some("ok")),
                ],
                "{raw:?}"
            );
        }
    }

    #[test]
    fn a_marker_after_other_text_has_an_empty_indent_at_the_marker() {
        let raw = "<!-- @agent q @me OK -->";
        assert_eq!(
            span_texts(raw),
            vec![
                ("", "@agent", None, "q", None),
                ("", "@me", None, "OK", Some("OK")),
            ]
        );
        for l in review_lines(raw) {
            assert_eq!(l.spans.indent, Span::empty(l.spans.marker.start));
            assert_eq!(l.spans.marker.start, l.marker_start);
        }
        // `- item` before the opener is not an indent either.
        assert_eq!(span_texts("- item <!-- @me x -->")[0].0, "");
    }

    // Only the `ok` that closes the conversation is one: an earlier `ok`
    // was answered since, and an agent `ok` resolves nothing.
    #[test]
    fn an_ok_span_marks_only_a_final_human_ok() {
        for (raw, expected) in [
            (
                "<!--\n@ ok\n@me ok\n@me OK\n@me not ok\n@agent ok\n-->",
                vec![None; 5],
            ),
            ("<!-- @agent q @me ok @agent sure -->", vec![None; 3]),
            (
                "<!-- @agent q @me ok @me OK -->",
                vec![None, None, Some("OK")],
            ),
            ("{?? @agent note @ ok ??}", vec![None, Some("ok")]),
            ("<!-- @agent q @agent ok -->", vec![None, None]),
        ] {
            let oks: Vec<_> = span_texts(raw).iter().map(|t| t.4).collect();
            assert_eq!(oks, expected, "{raw:?}");
            let lines = review_lines(raw);
            assert_eq!(
                lines.last().unwrap().spans.ok.is_some(),
                status_of(&lines) == Status::Resolved,
                "{raw:?}"
            );
        }
    }

    // The role and its `%timestamp` are coloured apart, so the marker is
    // split in two spans that tile it.
    #[test]
    fn role_and_stamp_spans_tile_the_marker() {
        for eol in ["\n", "\r\n", "\r"] {
            let raw = format!(
                "<!--{eol}  @agent%1VB66I0Y q \\{eol}  @me%2026-01-01T00:00:00Z \\{eol} @ ok{eol}-->"
            );
            let got: Vec<_> = review_lines(&raw)
                .iter()
                .map(|l| {
                    let s = l.spans;
                    let at = |s: Span| &raw[s.start..s.end];
                    assert_eq!(s.role.start, s.marker.start);
                    match s.stamp {
                        Some(stamp) => {
                            assert_eq!((s.role.end, stamp.end), (stamp.start, s.marker.end));
                            assert_eq!(stamp.start + 1, s.timestamp.unwrap().start);
                            assert_eq!(stamp.end, s.timestamp.unwrap().end);
                        }
                        None => assert_eq!(s.role.end, s.marker.end),
                    }
                    (at(s.role), s.stamp.map(at))
                })
                .collect();
            assert_eq!(
                got,
                vec![
                    ("@agent", Some("%1VB66I0Y")),
                    ("@me", Some("%2026-01-01T00:00:00Z")),
                    ("@", None),
                ],
                "{raw:?}"
            );
        }
    }

    #[test]
    fn an_empty_body_is_an_empty_span_at_the_marker_end() {
        for raw in [
            "<!-- @agent q @me -->",
            "<!-- @agent q @me%1VB66I0Y -->",
            "<!--\n@agent q\n@me\n-->",
            "<!-- @agent q @me \\\n -->",
        ] {
            let lines = review_lines(raw);
            let s = lines[1].spans;
            assert_eq!(s.body, Span::empty(s.marker.end), "{raw:?}");
        }
    }

    #[test]
    fn spans_of_continued_messages_are_raw_ranges() {
        for eol in ["\n", "\r\n", "\r"] {
            // A body spanning a continuation keeps its raw bytes; a marker
            // at the start of a continued line is indented by its blanks.
            let raw = format!("<!-- @agent long \\{eol}  text \\{eol}  @me \\{eol} ok -->");
            assert_eq!(
                span_texts(&raw),
                vec![
                    (
                        "",
                        "@agent",
                        None,
                        format!("long \\{eol}  text").as_str(),
                        None
                    ),
                    ("  ", "@me", None, "ok", Some("ok")),
                ],
                "{raw:?}"
            );
        }
        let raw = "<!-- @agent%1VB66I0Y\\\nq -->";
        assert_eq!(
            span_texts(raw),
            vec![("", "@agent%1VB66I0Y", Some("1VB66I0Y"), "q", None)]
        );
    }

    #[test]
    fn body_spans_keep_escapes_as_written() {
        let raw = "<!-- @agent a --\\> b \\@me c -->";
        let lines = review_lines(raw);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].body, "a --> b \\@me c");
        assert_eq!(span_texts(raw)[0].3, "a --\\> b \\@me c");
    }

    #[test]
    fn without_continuation_or_escape_the_body_span_is_the_body() {
        for raw in [
            "<!-- @agent%1VB66I0Y q\n  @me a  b \n@ ok -->",
            "{?? @agent q ?} r @me ??}",
            "<!--\r\n  @agent é ü\r\n-->",
        ] {
            for l in review_lines(raw) {
                let s = l.spans;
                assert_eq!(&raw[s.body.start..s.body.end], l.body, "{raw:?}");
                assert!(s.ok.is_none_or(|ok| ok == s.body));
                assert_eq!(s.marker.start, l.marker_start);
            }
        }
    }

    #[test]
    fn convert_reports_values_out_of_the_target_range() {
        // Year 9999 is past the 6 base62 digits of the compact epoch.
        let text = "@me%9999-01-01T00:00:00Z x";
        assert!(convert_timestamps(text, Format::Compact).is_err());
    }
}

/// `(@agent|@me|@)%TS` followed by whitespace or the end, anywhere in the
/// text (TS `DISPLAY_CONVERSATION_TIMESTAMP_RE`, no delimiter required);
/// returns the byte ranges of the values. Code is skipped.
fn conversation_ts_matches(text: &str) -> Vec<(usize, usize)> {
    conversation_ts_matches_in(&crate::code::mask(text))
}

/// [`conversation_ts_matches`] of an already masked text.
fn conversation_ts_matches_in(text: &str) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let closers = Edges::new(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'@' {
            i += 1;
            continue;
        }
        let found = ["@agent", "@me", "@"].iter().find_map(|name| {
            if !text[i..].starts_with(name) {
                return None;
            }
            let after = i + name.len();
            if b.get(after) != Some(&b'%') {
                return None;
            }
            let e = timestamp_value(text, after + 1, |e| closers.marker_ends(e))?;
            Some((after + 1, e))
        });
        match found {
            Some(ts) => {
                i = ts.1;
                out.push(ts);
            }
            None => i += 1,
        }
    }
    out
}

/// Number of timestamps per encoding found in `text`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FormatStats {
    /// 8-character base62.
    pub compact: usize,
    /// 4 Hangul syllables.
    pub hangul: usize,
    /// ISO 8601.
    pub iso: usize,
}

/// Counts the timestamps of each encoding: the ones [`timestamp_spans`]
/// locates, `ref%ts:` prefixes included.
pub fn timestamp_format_stats(text: &str) -> FormatStats {
    let mut stats = FormatStats::default();
    for (a, e) in timestamp_spans(text) {
        let v = &text[a..e];
        if v.len() == 8 && v.bytes().all(|b| b.is_ascii_alphanumeric()) {
            stats.compact += 1;
        } else if crate::timestamp::is_hangul_timestamp(v) {
            stats.hangul += 1;
        } else {
            stats.iso += 1;
        }
    }
    stats
}

fn render_value(value: &str, format: crate::timestamp::Format) -> Result<Option<String>, String> {
    let Some(t) = crate::timestamp::parse_review_timestamp(value) else {
        return Ok(None);
    };
    crate::timestamp::encode(t, format)
        .map(Some)
        .map_err(|e| e.0)
}

/// Rewrites the value ranges `spans` of `text` in `format`, skipping the
/// unparsable and unchanged ones; adds the rewrites to `count`.
fn convert_spans(
    text: &str,
    spans: impl IntoIterator<Item = (usize, usize)>,
    format: crate::timestamp::Format,
    count: &mut usize,
) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for (a, e) in spans {
        let value = &text[a..e];
        match render_value(value, format)? {
            Some(rendered) if rendered != value => {
                out.push_str(&text[cursor..a]);
                out.push_str(&rendered);
                cursor = e;
                *count += 1;
            }
            _ => {}
        }
    }
    out.push_str(&text[cursor..]);
    Ok(out)
}

/// Converts `@marker%ts` and the `ref%ts:` prefixes of references.
fn convert_marker_timestamps(
    text: &str,
    format: crate::timestamp::Format,
    count: &mut usize,
) -> Result<String, String> {
    let mut spans: Vec<_> = conversation_ts_matches(text)
        .into_iter()
        .chain(crate::refs::reference_timestamp_spans(text))
        .collect();
    spans.sort_unstable();
    convert_spans(text, spans, format, count)
}

/// Converts `{++%ts|`.
fn convert_annotation_timestamps(
    text: &str,
    format: crate::timestamp::Format,
    count: &mut usize,
) -> Result<String, String> {
    let spans = find_annotation_timestamps(&crate::code::mask(text))
        .into_iter()
        .map(|m| m.ts);
    convert_spans(text, spans, format, count)
}

/// Byte ranges (without the `%`) of the timestamp values of `text`, in order:
/// the ones [`convert_timestamps`] rewrites (markers, annotations and the
/// `ref%ts:` prefixes of references). A value is located by its shape;
/// whether it is a real instant is for the caller to parse.
pub fn timestamp_spans(text: &str) -> Vec<(usize, usize)> {
    timestamp_spans_in(text, &crate::code::mask(text))
}

/// [`timestamp_spans`], `masked` being [`crate::code::mask`] of `text`.
pub(crate) fn timestamp_spans_in(text: &str, masked: &str) -> Vec<(usize, usize)> {
    let mut spans: Vec<_> = conversation_ts_matches_in(masked)
        .into_iter()
        .chain(find_annotation_timestamps(masked).into_iter().map(|m| m.ts))
        .chain(crate::refs::reference_timestamp_spans_in(text, masked))
        .collect();
    spans.sort_unstable();
    spans.dedup();
    spans
}

/// Rewrites the existing review timestamps in `format`, without stamping
/// anything: the ones [`transform_timestamps`] converts, nothing else (a `%`
/// followed by 8 alphanumerics elsewhere is prose or a URL escape).
/// Returns the number of changes and the new text.
pub fn convert_timestamps(
    text: &str,
    format: crate::timestamp::Format,
) -> Result<(usize, String), String> {
    let mut count = 0;
    let markers = convert_marker_timestamps(text, format, &mut count)?;
    let out = convert_annotation_timestamps(&markers, format, &mut count)?;
    Ok((count, out))
}

/// Rewrites every review timestamp in `format` and stamps the untimestamped
/// markers and annotations with `fallback` (an already encoded value), not
/// the untimestamped `ref:` blocks.
/// Returns the number of changes and the new text.
pub fn transform_timestamps(
    text: &str,
    fallback: &str,
    format: crate::timestamp::Format,
) -> Result<(usize, String), String> {
    let mut count = 0;

    // 1. Convert `@marker%ts` and `ref%ts:`.
    let step1 = convert_marker_timestamps(text, format, &mut count)?;

    // 2. Stamp bare markers (found on the text without code).
    let masked = crate::code::mask(&step1);
    let b = masked.as_bytes();
    let edges = Edges::new(&masked);
    let mut step2 = String::with_capacity(step1.len());
    let mut cursor = 0;
    let mut i = 0;
    while i < b.len() {
        let p = if b[i] == b'@' && (i == 0 || edges.marker_starts(i)) {
            i
        } else if is_ws(b[i]) && b.get(i + 1) == Some(&b'@') {
            i + 1
        } else {
            i += 1;
            continue;
        };
        let hit = ["@agent", "@me", "@"].iter().find_map(|name| {
            if !masked[p..].starts_with(name) {
                return None;
            }
            let after = p + name.len();
            if matches!(b.get(after), Some(b'%' | b'(')) {
                return None;
            }
            edges.marker_ends(after).then_some((*name, after))
        });
        match hit {
            Some((name, after)) => {
                step2.push_str(&step1[cursor..p]);
                step2.push_str(if name == "@" { "@me" } else { name });
                step2.push('%');
                step2.push_str(fallback);
                cursor = after;
                count += 1;
                i = after.max(i + 1);
            }
            None => i += 1,
        }
    }
    step2.push_str(&step1[cursor..]);

    // 3. Convert `{++%ts|`.
    let step3 = convert_annotation_timestamps(&step2, format, &mut count)?;

    // 4. Stamp bare `{++` (found on the text without code).
    let masked = crate::code::mask(&step3);
    let b = masked.as_bytes();
    let mut out = String::with_capacity(step3.len());
    let mut cursor = 0;
    let mut i = 0;
    while i + 2 < b.len() {
        let opener =
            b[i] == b'{' && matches!(&b[i + 1..i + 3], b"++" | b"--" | b"==" | b">>" | b"~~");
        if opener && b.get(i + 3) != Some(&b'%') {
            out.push_str(&step3[cursor..i + 3]);
            out.push('%');
            out.push_str(fallback);
            out.push('|');
            cursor = i + 3;
            count += 1;
            i += 3;
        } else {
            i += 1;
        }
    }
    out.push_str(&step3[cursor..]);
    Ok((count, out))
}
