//! Text edits on review items: apply/cancel annotations, human and agent
//! replies, deletion. The string functions return new text; the edit
//! requests ([`resolve`], [`stamp`]) return [`TextEdit`]s, which an editor
//! applies without replacing the whole document. Both are id-free: they never read
//! or write the reference map.

use crate::compose::{self, NewMessage};
use crate::escape;
use crate::layout::{self, ConversationLayout};
use crate::scan::{self, Annotation, Kind, Marker};

/// What to do with an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Remove the block.
    Delete,
    /// Add or remove a trailing human `ok`.
    ToggleOk,
    /// Append a human reply.
    Reply(String),
    /// Accept a CriticMarkup change.
    Apply,
    /// Reject a CriticMarkup change.
    Cancel,
}

pub(crate) fn payload_start(raw: &str, content_start: usize) -> usize {
    match scan::metadata_prefix_end(raw, content_start) {
        Some(end) => end,
        None => content_start,
    }
}

/// `(cancel, apply)` replacements of a CriticMarkup block.
fn critic_replacement(raw: &str) -> Option<(String, String)> {
    let payload = |from: usize| raw[payload_start(raw, from)..raw.len() - 3].to_string();
    let starts =
        |open: &str, close: &str| raw.starts_with(open) && raw.ends_with(close) && raw.len() >= 6;
    if starts("{++", "++}") {
        return Some((String::new(), payload(3)));
    }
    if starts("{--", "--}") {
        return Some((payload(3), String::new()));
    }
    if starts("{==", "==}") {
        let p = payload(3);
        return Some((p.clone(), p));
    }
    if starts("{>>", "<<}") || starts("{??", "??}") {
        return Some((String::new(), String::new()));
    }
    if starts("{~~", "~~}") {
        let content_start = payload_start(raw, 3);
        let sep = content_start + raw[content_start..].find("~>")?;
        return Some((
            raw[content_start..sep].to_string(),
            raw[sep + 2..raw.len() - 3].to_string(),
        ));
    }
    None
}

/// Replacement of `raw` for `action`.
pub fn replacement(raw: &str, action: &Action) -> String {
    if *action == Action::Delete {
        return String::new();
    }
    let kind = scan::annotation_kind(raw);
    if kind == Some(Kind::Conversation) {
        return match action {
            Action::ToggleOk => toggle_ok(raw, 0, ("@me", None))
                .map_or_else(|| raw.to_string(), |e| apply_edits(raw, &e.edits)),
            Action::Reply(body) => append_human_reply(raw, body),
            _ => String::new(),
        };
    }
    if matches!(action, Action::ToggleOk | Action::Reply(_)) {
        return raw.to_string();
    }
    match critic_replacement(raw) {
        Some((cancel, apply)) => {
            if *action == Action::Apply {
                apply
            } else {
                cancel
            }
        }
        None => raw.to_string(),
    }
}

/// A replacement of the bytes `[start, end)` of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    /// Byte offset of the first replaced byte.
    pub start: usize,
    /// Byte offset after the last replaced byte.
    pub end: usize,
    /// Replacement.
    pub text: String,
}

/// What an edit request changes: non-overlapping edits in document order,
/// and where the cursor goes in the edited text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// Edits, offsets in the text before any of them.
    pub edits: Vec<TextEdit>,
    /// Byte offset in the text after the edits.
    pub cursor: Option<usize>,
}

/// Accepting or rejecting a review item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// [`Action::Apply`].
    Apply,
    /// [`Action::Cancel`].
    Cancel,
}

/// The review item holding byte offset `at` (its end included); at a
/// boundary shared by two items, the one starting at `at`. `None` when no
/// item holds `at` (Markdown code holds none).
fn item_at(text: &str, at: usize) -> Option<Annotation> {
    let mut items = scan::collect_annotations(text);
    // Items never overlap: the first one ending at or after `at` holds it,
    // unless it ends exactly there and the next one starts there.
    let k = items.partition_point(|a| a.end < at);
    let k = match (items.get(k), items.get(k + 1)) {
        (Some(a), Some(b)) if a.end == at && b.start == at => k + 1,
        (Some(a), _) if a.start <= at => k,
        _ => return None,
    };
    Some(items.swap_remove(k))
}

/// Applies or cancels the review item at byte offset `at` (see
/// [`item_at`]), as the CLI `review` keys `a` and `x` do: a CriticMarkup
/// change gives its payload as written, a conversation nothing.
pub fn resolve(text: &str, at: usize, resolution: Resolution) -> Option<Edit> {
    let item = item_at(text, at)?;
    let action = match resolution {
        Resolution::Apply => Action::Apply,
        Resolution::Cancel => Action::Cancel,
    };
    let text = replacement(&item.raw, &action);
    Some(Edit {
        cursor: Some(item.start + text.len()),
        edits: vec![TextEdit {
            start: item.start,
            end: item.end,
            text,
        }],
    })
}

/// Writes the timestamp `value` on the review item at byte offset `at` (see
/// [`item_at`]), as the CLI `timestamp` does: `%value|` after the opener of
/// a CriticMarkup annotation, `%value` after the marker of one message of a
/// conversation, a bare `@` becoming `@me`. The message is the last one
/// starting (indent included) at or before `at`, the first one when `at` is
/// before them all. `None` when it has a timestamp already, and for a
/// discussion, which has no place for one.
pub fn stamp(text: &str, at: usize, value: &str) -> Option<Edit> {
    let item = item_at(text, at)?;
    let (offset, text) = match item.kind {
        Kind::Discussion => return None,
        Kind::Conversation => {
            let lines = scan::review_lines(&item.raw);
            let line = lines
                .iter()
                .rfind(|l| item.start + l.spans.indent.start <= at)
                .or(lines.first())
                .filter(|l| l.timestamp.is_none())?;
            let me = if line.marker == Marker::Quick {
                "me"
            } else {
                ""
            };
            (line.spans.role.end, format!("{me}%{value}"))
        }
        _ if item.timestamp.is_some() => return None,
        // Every opener of an annotation is 3 bytes long.
        _ => (3, format!("%{value}|")),
    };
    let start = item.start + offset;
    Some(Edit {
        edits: vec![TextEdit {
            start,
            end: start,
            text,
        }],
        cursor: None,
    })
}

/// `text` with `edits` (non-overlapping, in document order) applied.
pub fn apply_edits(text: &str, edits: &[TextEdit]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for e in edits {
        out.push_str(&text[from..e.start]);
        out.push_str(&e.text);
        from = e.end;
    }
    out.push_str(&text[from..]);
    out
}

/// `text` with `[start, end)` replaced.
pub fn splice(text: &str, start: usize, end: usize, replacement: &str) -> String {
    format!("{}{replacement}{}", &text[..start], &text[end..])
}

fn ends_with_ws(s: &str) -> bool {
    s.ends_with([' ', '\t', '\r', '\n'])
}

/// Dominant line ending of `text` (`\n` when it has none). In a mixed text
/// the most frequent of `\r\n`, `\n`, `\r` wins; ties go to the one found
/// first, so inserted lines look like their neighbours.
pub fn dominant_eol(text: &str) -> &'static str {
    let b = text.as_bytes();
    // (count, first position) for CRLF, LF, CR.
    let mut seen = [(0usize, usize::MAX); 3];
    let mut i = 0;
    while i < b.len() {
        let kind = match b[i] {
            b'\n' => Some(1),
            b'\r' if b.get(i + 1) == Some(&b'\n') => {
                i += 1;
                Some(0)
            }
            b'\r' => Some(2),
            _ => None,
        };
        if let Some(k) = kind {
            seen[k].0 += 1;
            seen[k].1 = seen[k].1.min(i);
        }
        i += 1;
    }
    let best = (0..3)
        .filter(|&k| seen[k].0 > 0)
        .max_by_key(|&k| (seen[k].0, std::cmp::Reverse(seen[k].1)));
    match best {
        Some(0) => "\r\n",
        Some(2) => "\r",
        _ => "\n",
    }
}

/// Offset of the start of the line containing `pos` (any line ending).
fn line_start_before(text: &str, pos: usize) -> usize {
    text[..pos].rfind(['\n', '\r']).map_or(0, |i| i + 1)
}

/// Appends the message `head body` (`head`: the marker with its stamp;
/// `body` escaped) to the conversation block `raw`: on its last line when
/// the block is inline, else on a line of its own before the closer,
/// indented like the last message when only blanks precede its marker, else
/// like the closer's line (D2), and without the blanks that would end the
/// line it breaks (D4). Returns the edit of `raw` and where the body starts
/// in the edited block.
fn append_message(raw: &str, head: &str, body: &str) -> (TextEdit, usize) {
    let close = scan::conversation_close_start(raw);
    let insert = |at: usize, text: String| TextEdit {
        start: at,
        end: at,
        text,
    };
    if scan::is_inline(raw) {
        let prefix = if ends_with_ws(&raw[..close]) { "" } else { " " };
        let text = format!("{prefix}{head} {body} ");
        return (insert(close, text), close + prefix.len() + head.len() + 1);
    }
    let blanks = [' ', '\t'];
    let close_line = line_start_before(raw, close);
    let indent = match scan::review_lines(raw).last() {
        Some(l)
            if raw[..l.marker_start]
                .trim_end_matches(blanks)
                .ends_with(['\n', '\r']) =>
        {
            &raw[l.spans.indent.start..l.spans.indent.end]
        }
        _ => {
            let line = &raw[close_line..close];
            &line[..line.len() - line.trim_start_matches(blanks).len()]
        }
    };
    let eol = dominant_eol(raw);
    let line = format!(
        "{indent}{}{eol}",
        escape::before_line_end(&format!("{head} {body}"))
    );
    let body_in_line = indent.len() + head.len() + 1;
    if raw[close_line..close].trim_start_matches(blanks).is_empty() {
        return (insert(close_line, line), close_line + body_in_line);
    }
    let kept = raw[..close].trim_end_matches(blanks).len();
    let ended = format!(
        "{}{eol}",
        escape::before_line_end(&raw[..kept]).split_at(kept).1
    );
    let body_start = kept + ended.len() + body_in_line;
    let edit = TextEdit {
        start: kept,
        end: close,
        text: format!("{ended}{line}"),
    };
    (edit, body_start)
}

/// Appends a human `@me body` reply (`body` as read, escaped here).
pub fn append_human_reply(raw: &str, body: &str) -> String {
    append_in(raw, ("@me", None), body)
}

/// Appends an `@agent%<timestamp> body` reply. `timestamp` is the ISO value;
/// `body` is the text as read, escaped here.
pub fn append_agent_reply(raw: &str, body: &str, timestamp: &str) -> String {
    append_in(raw, ("@agent", Some(timestamp)), body)
}

/// [`append_to`] on the conversation block `raw` alone.
fn append_in(raw: &str, message: NewMessage, body: &str) -> String {
    match layout::conversation_at(raw, 0) {
        Some(c) => apply_edits(raw, &append_to(raw, &c, message, body).edits),
        None => raw.to_string(),
    }
}

/// `s` with each of its line endings written `eol`.
fn with_line_ends(s: &str, eol: &str) -> String {
    s.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', eol)
}

/// `marker%stamp`.
fn head((marker, stamp): NewMessage) -> String {
    let stamp = stamp.map(|v| format!("%{v}")).unwrap_or_default();
    format!("{marker}{stamp}")
}

/// [`append_message`] on the conversation `c` of `text`, the body as read.
fn append_to(text: &str, c: &ConversationLayout, message: NewMessage, body: &str) -> Edit {
    let raw = &text[c.span.start..c.span.end];
    let eol = compose::block_eol(text, c);
    let body = with_line_ends(&escape::escape_body(body, c.syntax), eol);
    if c.inline && body.contains(eol) {
        // A body on several lines gives the block the line shape.
        let line = escape::before_line_end(&format!("{} {body}", head(message)));
        return compose::expanded(text, c, Some(&line));
    }
    let (edit, body_start) = append_message(raw, &head(message), &body);
    Edit {
        cursor: Some(c.span.start + body_start),
        edits: vec![TextEdit {
            start: c.span.start + edit.start,
            end: c.span.start + edit.end,
            text: edit.text,
        }],
    }
}

/// Appends the reply `body` (as read: trimmed and escaped here) to the
/// conversation holding `at` (see [`layout::conversation_at`]), as the CLI
/// `review` reply does, with `message` as its marker and stamp. An inline
/// block stays inline (D3). `None` for a blank body (D10) and away from a
/// conversation. No cursor: the review panel replies without moving it.
pub fn reply(text: &str, at: usize, message: NewMessage, body: &str) -> Option<Edit> {
    let body = md_manipulator::mrfi::js_trim(body);
    if body.is_empty() {
        return None;
    }
    let c = layout::conversation_at(text, at)?;
    Some(Edit {
        cursor: None,
        ..append_to(text, &c, message, body)
    })
}

/// An empty message to type into at the end of the conversation holding
/// `at`, the cursor at its body: the trailing empty human message when
/// `message` could stand for it (an `@` one, or an `@me` one when `message`
/// is `@me`), else a new one, appended as by [`reply`]. `None` away from a
/// conversation.
pub fn human_line(text: &str, at: usize, message: NewMessage) -> Option<Edit> {
    let c = layout::conversation_at(text, at)?;
    let last = c.messages.last()?;
    let reusable = match last.role {
        Marker::Quick => true,
        Marker::Me => message.0 == Marker::Me.as_str(),
        Marker::Agent => false,
    };
    if reusable && last.spans.body.start == last.spans.body.end {
        let gap = last.spans.gap;
        // A marker ending at a line end or at the closer: the body needs a
        // blank before it.
        let blank = (gap.start == gap.end).then(|| TextEdit {
            start: gap.end,
            end: gap.end,
            text: " ".to_string(),
        });
        return Some(Edit {
            cursor: Some(gap.end + blank.as_ref().map_or(0, |b| b.text.len())),
            edits: blank.into_iter().collect(),
        });
    }
    Some(append_to(text, &c, message, ""))
}

/// The new message of a line break typed in the conversation holding `at`:
/// a compact conversation is expanded with it (see [`compose::expand`]);
/// otherwise it is appended when `at` is on the closer's line, the last
/// message's or the last line holding text. `None` elsewhere, where the
/// editor breaks the line itself.
pub fn new_line(text: &str, at: usize, message: NewMessage) -> Option<Edit> {
    let c = layout::conversation_at(text, at)?;
    if compose::is_compact(text, &c) {
        return compose::expand(text, at, Some(message));
    }
    let b = text.as_bytes();
    let mut end = c.close.start;
    while end > c.open.end && scan::is_ws(b[end - 1]) {
        end -= 1;
    }
    let last = c.messages.last()?;
    let line = line_start_before(text, at);
    let targets = [c.close.start, last.spans.indent.start]
        .into_iter()
        // `end` follows a non-blank byte, so it is on that byte's line.
        .chain((end > c.open.end).then_some(end));
    targets
        .map(|t| line_start_before(text, t))
        .any(|t| t == line)
        .then(|| append_to(text, &c, message, ""))
}

/// Resolves the conversation holding `at` with a human `ok`: a trailing
/// empty human message is filled, its marker kept (D6), the cursor after
/// it; otherwise `message` is appended with `ok` as [`reply`] does, no
/// cursor. An already resolved conversation gives an edit without edits
/// (D5), so that only `None` means no conversation.
pub fn add_ok(text: &str, at: usize, message: NewMessage) -> Option<Edit> {
    let c = layout::conversation_at(text, at)?;
    if c.status == scan::Status::Resolved {
        return Some(Edit {
            edits: Vec::new(),
            cursor: None,
        });
    }
    let empty = c
        .messages
        .last()
        .filter(|m| m.role != Marker::Agent && m.spans.body.start == m.spans.body.end);
    if let Some(m) = empty {
        let gap = m.spans.gap;
        // The blanks up to a closer on the same line are replaced: keep one.
        let tail = if gap.end == c.close.start { " " } else { "" };
        let fill = format!(" ok{tail}");
        return Some(Edit {
            cursor: Some(gap.start + fill.len()),
            edits: vec![TextEdit {
                start: gap.start,
                end: gap.end,
                text: fill,
            }],
        });
    }
    Some(Edit {
        cursor: None,
        ..append_to(text, &c, message, "ok")
    })
}

/// Removes the `ok` resolving the conversation holding `at`: its whole
/// line when it is alone on it, else from the blanks before its marker (a
/// blank is kept before a closer glued to it). `None` when the conversation
/// is not resolved, or away from one.
pub fn remove_ok(text: &str, at: usize) -> Option<Edit> {
    let c = layout::conversation_at(text, at)?;
    if c.status != scan::Status::Resolved {
        return None;
    }
    let s = c.messages.last()?.spans;
    let b = text.as_bytes();
    let mut end = s.body.end;
    while end < c.close.start && matches!(b[end], b' ' | b'\t') {
        end += 1;
    }
    let eol = match (b.get(end), b.get(end + 1)) {
        (Some(b'\r'), Some(b'\n')) => 2,
        (Some(b'\n' | b'\r'), _) => 1,
        _ => 0,
    };
    let own_line = line_start_before(text, s.marker.start) == s.indent.start;
    let (start, end) = if own_line && eol > 0 && end < c.close.start {
        (s.indent.start, end + eol)
    } else {
        let mut start = s.marker.start;
        while start > c.open.end && scan::is_ws(b[start - 1]) {
            start -= 1;
            // A continuation is a blank: left alone, its backslash would
            // read as text.
            let line_end = start - usize::from(b[start] == b'\n' && b[start - 1] == b'\r');
            if line_end > c.open.end && scan::continuation_at(text, line_end - 1).is_some() {
                start = line_end - 1;
            }
        }
        let glued = s.body.end == c.close.start && start < s.marker.start;
        (start + usize::from(glued), s.body.end)
    };
    Some(Edit {
        edits: vec![TextEdit {
            start,
            end,
            text: String::new(),
        }],
        cursor: None,
    })
}

/// [`remove_ok`] on a resolved conversation, else [`add_ok`] (the CLI
/// `review` key `o`).
pub fn toggle_ok(text: &str, at: usize, message: NewMessage) -> Option<Edit> {
    remove_ok(text, at).or_else(|| add_ok(text, at, message))
}

/// Deletes the conversation holding `at` (see [`layout::conversation_at`])
/// with [`deletion`]; no cursor (the editor keeps its own).
pub fn delete(text: &str, at: usize) -> Option<Edit> {
    let c = layout::conversation_at(text, at)?;
    Some(Edit {
        edits: vec![deletion(text, c.span.start, c.span.end)],
        cursor: None,
    })
}

/// Length of the line ending at `at` (`\r\n` is one), 0 if none.
fn eol_len_at(text: &str, at: usize) -> usize {
    match text.as_bytes().get(at) {
        Some(b'\r') if text.as_bytes().get(at + 1) == Some(&b'\n') => 2,
        Some(b'\r' | b'\n') => 1,
        _ => 0,
    }
}

/// Length of the line ending that ends right before `at`, 0 if none.
fn eol_len_before(text: &str, at: usize) -> usize {
    let b = text.as_bytes();
    match at.checked_sub(1).map(|i| b[i]) {
        Some(b'\n') if at >= 2 && b[at - 2] == b'\r' => 2,
        Some(b'\r' | b'\n') => 1,
        _ => 0,
    }
}

/// End of the line holding `at`, before its line ending.
fn line_end_after(text: &str, at: usize) -> usize {
    text[at..].find(['\n', '\r']).map_or(text.len(), |i| at + i)
}

fn blank(s: &str) -> bool {
    s.bytes().all(|c| c == b' ' || c == b'\t')
}

/// The edit removing `[start, end)` and the whitespace it would leave.
/// Alone on its lines (blanks around it), the block goes with its lines,
/// and one blank line is left where it sat between two (D7), none at a
/// document edge. Sharing its line with text, it goes with the blanks
/// separating it from that text, and with those that would end the line.
pub fn deletion(text: &str, start: usize, end: usize) -> TextEdit {
    let (ls, le) = (line_start_before(text, start), line_end_after(text, end));
    let (before, after) = (&text[ls..start], &text[end..le]);
    let (from, to) = match (blank(before), blank(after)) {
        (true, true) => {
            let (mut from, mut to) = (ls, le + eol_len_at(text, le));
            // Where the content of the line before ends: the last line,
            // without a line ending, takes the one before it instead.
            let prev_end = if to == le && from > 0 {
                from -= eol_len_before(text, from);
                from
            } else {
                from - eol_len_before(text, from)
            };
            let prev_start = line_start_before(text, prev_end);
            let prev_blank = from > 0 && blank(&text[prev_start..prev_end]);
            let next_end = line_end_after(text, to);
            let next_blank = to < text.len() && blank(&text[to..next_end]);
            if next_blank && (from == 0 || prev_blank) {
                to = next_end + eol_len_at(text, next_end);
            } else if prev_blank && to == text.len() {
                // The blank line before goes, its line ending or the one
                // before it with it, as the block's line went.
                from = if prev_end == from {
                    prev_start - eol_len_before(text, prev_start)
                } else {
                    prev_start
                };
            }
            (from, to)
        }
        (true, false) => (
            start,
            end + (after.len() - after.trim_start_matches([' ', '\t']).len()),
        ),
        (false, true) => (ls + before.trim_end_matches([' ', '\t']).len(), le),
        (false, false) if after.starts_with([' ', '\t']) => {
            (ls + before.trim_end_matches([' ', '\t']).len(), end)
        }
        (false, false) => (start, end),
    };
    TextEdit {
        start: from,
        end: to,
        text: String::new(),
    }
}

/// Removes `[start, end)` and the whitespace that would be left behind
/// (see [`deletion`]).
pub fn delete_with_whitespace(text: &str, start: usize, end: usize) -> String {
    apply_edits(text, &[deletion(text, start, end)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_line_keeps_its_backslashes_before_a_line_end() {
        assert_eq!(
            append_human_reply("<!--\n@agent q\n-->", "C:\\"),
            "<!--\n@agent q\n@me C:\\\\\n-->"
        );
        assert_eq!(
            append_agent_reply("<!--\n@agent q\n-->", "a\\\nb", "T"),
            "<!--\n@agent q\n@agent%T a\\\\\nb\n-->"
        );
        // Inline, a blank follows: nothing to add.
        assert_eq!(
            append_human_reply("<!-- @agent q -->", "C:\\"),
            "<!-- @agent q @me C:\\ -->"
        );
    }

    #[test]
    fn critic_apply_and_cancel() {
        assert_eq!(replacement("{++new++}", &Action::Apply), "new");
        assert_eq!(replacement("{++new++}", &Action::Cancel), "");
        assert_eq!(replacement("{--old--}", &Action::Apply), "");
        assert_eq!(replacement("{--old--}", &Action::Cancel), "old");
        assert_eq!(replacement("{~~a~>b~~}", &Action::Apply), "b");
        assert_eq!(replacement("{~~a~>b~~}", &Action::Cancel), "a");
        assert_eq!(replacement("{++%1VB66I0Y|new++}", &Action::Apply), "new");
        assert_eq!(replacement("{==hl==}", &Action::Apply), "hl");
        assert_eq!(replacement("{>>note<<}", &Action::Apply), "");
    }

    #[test]
    fn replies() {
        assert_eq!(
            append_human_reply("<!-- @agent q -->", "yes"),
            "<!-- @agent q @me yes -->"
        );
        assert_eq!(
            append_human_reply("<!--\n@agent q\n-->", "yes"),
            "<!--\n@agent q\n@me yes\n-->"
        );
        assert_eq!(
            replacement("<!-- @agent q @me ok -->", &Action::ToggleOk),
            "<!-- @agent q -->"
        );
        assert_eq!(
            append_agent_reply("{?? @me q ??}", "a", "2026-01-01T00:00:00+00:00"),
            "{?? @me q @agent%2026-01-01T00:00:00+00:00 a ??}"
        );
    }

    /// `|` marks the cursor of `marked`, which is also `at`.
    fn at_cursor(marked: &str, f: impl Fn(&str, usize) -> Option<Edit>) -> Option<String> {
        let at = marked.find('|').unwrap();
        let text = marked.replace('|', "");
        f(&text, at).map(|e| edited(&text, &e))
    }

    #[test]
    fn add_ok_resolves_the_conversation() {
        let ok = |marked: &str, m: NewMessage| at_cursor(marked, |t, at| add_ok(t, at, m));
        let me = ("@me", Some("T"));
        // Appended as a reply is (D4: a block spanning lines gets a line).
        assert_eq!(
            ok("<!-- @agent| q -->", me).as_deref(),
            Some("<!-- @agent q @me%T ok -->")
        );
        assert_eq!(
            ok("<!-- @agent q\n@me a| -->", ("@", None)).as_deref(),
            Some("<!-- @agent q\n@me a\n@ ok\n-->")
        );
        assert_eq!(
            ok("- a\n  <!--\n  @agent| q\n  -->", me).as_deref(),
            Some("- a\n  <!--\n  @agent q\n  @me%T ok\n  -->")
        );
        // D6: a trailing empty human message is filled, its marker kept.
        for (marked, expected) in [
            ("{?? @agent x @|  ??}", "{?? @agent x @ ok |??}"),
            (
                "<!--\n@agent x\n@me%1VB66I0Y|\n-->",
                "<!--\n@agent x\n@me%1VB66I0Y ok|\n-->",
            ),
            ("<!-- @agent x @me|-->", "<!-- @agent x @me ok |-->"),
            ("<!-- @agent q\n@me| -->", "<!-- @agent q\n@me ok |-->"),
        ] {
            assert_eq!(ok(marked, me).as_deref(), Some(expected), "{marked:?}");
        }
        // D5: already resolved, nothing to do; no conversation, no edit.
        let done = add_ok("<!-- @agent q @me OK -->", 2, me).unwrap();
        assert_eq!(done.edits, []);
        assert_eq!(add_ok("x {++a++}", 2, me), None);
    }

    #[test]
    fn remove_ok_removes_the_resolving_ok() {
        let rm = |text: &str| {
            let at = text.find("<!--").or_else(|| text.find("{??")).unwrap_or(0);
            remove_ok(text, at).map(|e| apply_edits(text, &e.edits))
        };
        for e in ["\n", "\r\n"] {
            for (marked, expected) in [
                // Alone on its line: the whole line goes.
                ("<!--|@agent q|@me ok|-->", "<!--|@agent q|-->"),
                (
                    "- a|  <!--|  @agent q|  @me%1VB66I0Y ok  |-->",
                    "- a|  <!--|  @agent q|-->",
                ),
                // Sharing a line: from the blanks before it.
                ("<!-- @agent q @me ok -->", "<!-- @agent q -->"),
                ("<!--|@agent q|@me ok -->", "<!--|@agent q -->"),
                ("{?? @agent q @ ok??}", "{?? @agent q ??}"),
                // A continuation before it goes too: its backslash would be text.
                ("<!-- @agent q \\|  @me ok -->", "<!-- @agent q -->"),
            ] {
                let (text, expected) = (marked.replace('|', e), expected.replace('|', e));
                assert_eq!(rm(&text).as_deref(), Some(expected.as_str()), "{text:?}");
            }
        }
        for text in ["<!-- @agent q @me ok then -->", "<!-- @agent ok -->", "x"] {
            assert_eq!(rm(text), None, "{text:?}");
        }
    }

    #[test]
    fn toggle_ok_adds_or_removes() {
        let toggle =
            |text: &str| toggle_ok(text, 0, ("@me", None)).map(|e| apply_edits(text, &e.edits));
        assert_eq!(
            toggle("<!-- @agent q -->").as_deref(),
            Some("<!-- @agent q @me ok -->")
        );
        assert_eq!(
            toggle("<!-- @agent q @me ok -->").as_deref(),
            Some("<!-- @agent q -->")
        );
        assert_eq!(
            toggle("<!-- @agent q @ -->").as_deref(),
            Some("<!-- @agent q @ ok -->")
        );
        // The CLI `review` key `o`.
        assert_eq!(
            replacement("{?? @agent q @me  ??}", &Action::ToggleOk),
            "{?? @agent q @me ok ??}"
        );
    }

    #[test]
    fn replies_escape_what_would_break_the_block() {
        // Decided 2026-12-02 (E2): the block's own delimiters and the
        // unbalanced foreign ones; a balanced quote stays as written.
        assert_eq!(
            append_human_reply("<!-- @agent q -->", "a --> b {>> c <<}"),
            "<!-- @agent q @me a --\\> b {>> c <<} -->"
        );
        assert_eq!(
            append_agent_reply("{?? @me q ??}", "x ??} <!-- y", "T"),
            "{?? @me q @agent%T x ??\\} <\\!-- y ??}"
        );
        let raw = append_human_reply("<!-- @agent q -->", "a --> b");
        assert_eq!(crate::review::messages(&raw)[1].body, "a --> b");
    }

    #[test]
    fn a_continued_block_stays_inline() {
        assert_eq!(
            append_human_reply("<!-- @agent a\\\nb -->", "yes"),
            "<!-- @agent a\\\nb @me yes -->"
        );
        // Document text: a trailing backslash is a hard line break, kept.
        assert_eq!(replacement("{++a\\\nb++}", &Action::Apply), "a\\\nb");
    }

    #[test]
    fn a_reply_line_indents_like_the_last_message_alone_on_its_line() {
        // D2: else like the closer's line.
        for (raw, expected) in [
            ("<!--\n  @agent q\n-->", "<!--\n  @agent q\n  @me yes\n-->"),
            (
                "<!--\n  see @agent q\n    -->",
                "<!--\n  see @agent q\n    @me yes\n    -->",
            ),
            ("<!-- @agent q\n  -->", "<!-- @agent q\n  @me yes\n  -->"),
            (
                "<!--\n\t@agent q\n  -->",
                "<!--\n\t@agent q\n\t@me yes\n  -->",
            ),
        ] {
            assert_eq!(append_human_reply(raw, "yes"), expected, "{raw:?}");
        }
    }

    #[test]
    fn a_reply_line_drops_the_blanks_before_its_line_break() {
        // D4: a block spanning lines gets a new line, without the blanks
        // left before it; a trailing backslash stays text.
        for (raw, expected) in [
            ("<!--\n@agent q -->", "<!--\n@agent q\n@me yes\n-->"),
            (
                "<!-- @agent q\n@me a \t-->",
                "<!-- @agent q\n@me a\n@me yes\n-->",
            ),
            ("<!--\n@agent C:\\ -->", "<!--\n@agent C:\\\\\n@me yes\n-->"),
            (
                "<!--\n@agent C:\\\\ -->",
                "<!--\n@agent C:\\\\\n@me yes\n-->",
            ),
        ] {
            assert_eq!(append_human_reply(raw, "yes"), expected, "{raw:?}");
        }
    }

    fn edited(text: &str, edit: &Edit) -> String {
        let out = apply_edits(text, &edit.edits);
        match edit.cursor {
            Some(c) => format!("{}|{}", &out[..c], &out[c..]),
            None => out,
        }
    }

    #[test]
    fn a_reply_body_on_several_lines_takes_the_line_shape() {
        let me = ("@me", None);
        let reply_at =
            |text: &str, body: &str| reply(text, 2, me, body).map(|e| apply_edits(text, &e.edits));
        // An inline block is expanded, with the document's line ending.
        for e in ["\n", "\r\n"] {
            assert_eq!(
                reply_at(&format!("x <!-- @agent q --> y{e}"), "a\nb").as_deref(),
                Some(format!("x <!--{e}@agent q{e}@me a{e}b{e}--> y{e}").as_str()),
                "eol {e:?}"
            );
            // A block spanning lines writes the body's with its own.
            assert_eq!(
                reply_at(&format!("x <!--{e}@agent q{e}-->"), "a\r\nb\nc C:\\").as_deref(),
                Some(format!("x <!--{e}@agent q{e}@me a{e}b{e}c C:\\\\{e}-->").as_str()),
                "eol {e:?}"
            );
        }
        // So does an agent reply.
        assert_eq!(
            append_agent_reply("{?? @me q ??}", "a\nb", "T"),
            "{??\n@me q\n@agent%T a\nb\n??}"
        );
    }

    #[test]
    fn a_reply_request_writes_the_body_where_the_block_takes_it() {
        let me = ("@me", None);
        let reply_at = |text: &str, body: &str| reply(text, 2, me, body).map(|e| edited(text, &e));
        // D3: an inline block stays inline.
        assert_eq!(
            reply_at("x <!-- @agent q --> y", "yes").as_deref(),
            Some("x <!-- @agent q @me yes --> y")
        );
        assert_eq!(
            reply_at("x <!--\n@agent q\n--> y", "  a --> b \n").as_deref(),
            Some("x <!--\n@agent q\n@me a --\\> b\n--> y")
        );
        // D10: nothing to write.
        assert_eq!(reply_at("x <!-- @agent q --> y", " \n "), None);
        assert_eq!(reply("x {++a++}", 2, me, "yes"), None);
        let stamped = reply("x <!-- @agent q -->", 2, ("@me", Some("T")), "ok").unwrap();
        assert_eq!(
            edited("x <!-- @agent q -->", &stamped),
            "x <!-- @agent q @me%T ok -->"
        );
    }

    #[test]
    fn a_human_line_reuses_a_trailing_empty_message_it_could_be() {
        let line = |text: &str, at: usize, m: NewMessage| {
            human_line(text, at, m).map(|e| edited(text, &e))
        };
        let quick = ("@", None);
        let me = ("@me", Some("T"));
        assert_eq!(
            line("{?? @agent note @  ??}", 5, quick).as_deref(),
            Some("{?? @agent note @  |??}")
        );
        assert_eq!(
            line("{?? @agent note @me  ??}", 5, me).as_deref(),
            Some("{?? @agent note @me  |??}")
        );
        assert_eq!(
            line("<!--\n@agent q\n@ \n-->", 0, me).as_deref(),
            Some("<!--\n@agent q\n@ |\n-->")
        );
        // Without a blank after the marker, one is written to type after.
        assert_eq!(
            line("<!-- @agent q @me-->", 5, me).as_deref(),
            Some("<!-- @agent q @me |-->")
        );
        assert_eq!(
            line("<!--\n@agent q\n@\n-->", 0, quick).as_deref(),
            Some("<!--\n@agent q\n@ |\n-->")
        );
        // Live mode writes `@`: an empty `@me` is not reused.
        assert_eq!(
            line("{?? @agent note @me  ??}", 5, quick).as_deref(),
            Some("{?? @agent note @me  @ | ??}")
        );
        assert_eq!(
            line("{?? @agent note ??}", 5, quick).as_deref(),
            Some("{?? @agent note @ | ??}")
        );
        assert_eq!(
            line("{?? @agent note ??}", 5, me).as_deref(),
            Some("{?? @agent note @me%T | ??}")
        );
        assert_eq!(
            line("<!--\n@agent note\n@me ok\n-->", 20, quick).as_deref(),
            Some("<!--\n@agent note\n@me ok\n@ |\n-->")
        );
        // D4: a block spanning lines gets a line.
        assert_eq!(
            line("<!-- @agent q\n@me a -->", 15, quick).as_deref(),
            Some("<!-- @agent q\n@me a\n@ |\n-->")
        );
        assert_eq!(line("a {++b++}", 3, quick), None);
    }

    #[test]
    fn a_new_line_expands_a_compact_block_or_appends_at_its_end() {
        let new =
            |text: &str, at: usize| new_line(text, at, ("@me", None)).map(|e| edited(text, &e));
        assert_eq!(
            new("foo <!-- @agent note --> baz", 9).as_deref(),
            Some("foo <!--\n@agent note\n@me |\n--> baz")
        );
        let text = "<!--\n@agent note\nmore\n-->\nafter";
        let at_line = |n: usize| {
            text.split_inclusive('\n')
                .take(n)
                .map(str::len)
                .sum::<usize>()
        };
        // The last message's line, the last content line, the closer's.
        for at in [at_line(1), at_line(2) + 4, at_line(3)] {
            assert_eq!(
                new(text, at).as_deref(),
                Some("<!--\n@agent note\nmore\n@me |\n-->\nafter"),
                "{at}"
            );
        }
        // Elsewhere the editor inserts its own line break.
        assert_eq!(new(text, 2), None);
        // Away from the end, past a non-ASCII last character.
        assert_eq!(new("<!--\n@agent é\n-->", 0), None);
        assert_eq!(new("<!--\n@agent q\n@me a\n-->", 5), None);
        assert_eq!(new(text, at_line(4) + 1), None);
        assert_eq!(
            new("<!--\r\n@agent q\r\n-->", 17).as_deref(),
            Some("<!--\r\n@agent q\r\n@me |\r\n-->")
        );
    }

    const EOLS: [&str; 3] = ["\n", "\r\n", "\r"];

    #[test]
    fn replies_follow_the_eol_of_the_block() {
        for e in EOLS {
            assert_eq!(
                append_human_reply(&format!("<!--{e}@agent q{e}-->"), "yes"),
                format!("<!--{e}@agent q{e}@me yes{e}-->"),
                "eol {e:?}"
            );
            assert_eq!(
                append_agent_reply(&format!("{{??{e}@me q{e}??}}"), "a", "T"),
                format!("{{??{e}@me q{e}@agent%T a{e}??}}"),
                "eol {e:?}"
            );
            assert_eq!(
                replacement(
                    &format!("<!--{e}@agent q{e}@me ok{e}-->"),
                    &Action::ToggleOk
                ),
                format!("<!--{e}@agent q{e}-->"),
                "eol {e:?}"
            );
        }
    }

    #[test]
    fn a_mixed_block_uses_its_dominant_eol_first_found_on_ties() {
        // 2 CRLF vs 1 LF: CRLF. 1 vs 1: the first one found.
        assert_eq!(
            append_human_reply("<!--\r\n@agent q\r\n@agent r\n-->", "y"),
            "<!--\r\n@agent q\r\n@agent r\n@me y\r\n-->"
        );
        assert_eq!(
            append_human_reply("<!--\r@agent q\n-->", "y"),
            "<!--\r@agent q\n@me y\r-->"
        );
    }

    #[test]
    fn deletion_is_tidy_for_every_eol() {
        for e in EOLS {
            let text = format!("a{e}<!-- x -->{e}b{e}");
            assert_eq!(
                delete_with_whitespace(&text, 1 + e.len(), 11 + e.len()),
                format!("a{e}b{e}"),
                "eol {e:?}"
            );
            let text = format!("<!-- x -->{e}b{e}");
            assert_eq!(
                delete_with_whitespace(&text, 0, 10),
                format!("b{e}"),
                "eol {e:?}"
            );
            let text = format!("- item <!-- x -->{e}next{e}");
            assert_eq!(
                delete_with_whitespace(&text, 7, 17),
                format!("- item{e}next{e}"),
                "eol {e:?}"
            );
        }
    }

    fn resolved(text: &str, at: usize, resolution: Resolution) -> Option<String> {
        resolve(text, at, resolution).map(|e| apply_edits(text, &e.edits))
    }

    #[test]
    fn resolve_applies_or_cancels_the_item_at_an_offset() {
        let cases = [
            ("{++bla++}", "bla", ""),
            ("{++%1WzvP91W|bla++}", "bla", ""),
            ("{--bla--}", "", "bla"),
            ("{--%2026-06-16T17:35:35+0200|bla--}", "", "bla"),
            ("{==%1WzvP91W|bla==}", "bla", "bla"),
            ("{>>%1WzvP91W|bla<<}", "", ""),
            ("{~~%1WzvP91W|foo~>bar~~}", "bar", "foo"),
            ("{??bla??}", "", ""),
            // A conversation resolves to nothing, either way.
            ("<!-- @me bla -->", "", ""),
            ("<!--\n@agent bla\n-->", "", ""),
        ];
        for (raw, apply, cancel) in cases {
            let text = format!("a {raw} b");
            for at in [2, 4, 2 + raw.len()] {
                assert_eq!(
                    resolved(&text, at, Resolution::Apply),
                    Some(format!("a {apply} b")),
                    "{raw} at {at}"
                );
                assert_eq!(
                    resolved(&text, at, Resolution::Cancel),
                    Some(format!("a {cancel} b")),
                    "{raw} at {at}"
                );
            }
        }
    }

    #[test]
    fn resolve_gives_one_edit_and_the_cursor_after_its_text() {
        let text = "é {~~a~>bé~~} z";
        let edit = resolve(text, 5, Resolution::Apply).unwrap();
        assert_eq!(
            edit.edits,
            [TextEdit {
                start: 3,
                end: 15,
                text: "bé".into()
            }]
        );
        assert_eq!(edit.cursor, Some(3 + "bé".len()));
    }

    #[test]
    fn resolve_finds_nothing_outside_an_item() {
        for (text, at) in [
            ("a {++b++} c", 1),
            ("a {++b++} c", 10),
            // Not items: a comment without marker, a marker look-alike.
            ("<!-- plain note -->", 5),
            ("<!--@mention x -->", 5),
            // Markdown code holds no review syntax.
            ("`{++b++}`", 3),
            ("```\n<!-- @me x -->\n```\n", 8),
        ] {
            assert_eq!(resolve(text, at, Resolution::Apply), None, "{text:?}");
        }
    }

    #[test]
    fn resolve_prefers_the_item_starting_at_a_shared_boundary() {
        // Items never overlap: at `}{` the offset ends one and starts the
        // next. The one starting there wins, so the start of any item
        // (what the panel passes) resolves that item.
        let text = "{==a==}{>>long comment<<}";
        assert_eq!(
            resolved(text, 7, Resolution::Cancel),
            Some("{==a==}".into())
        );
        assert_eq!(
            resolved("{>>long comment<<}{==a==}", 18, Resolution::Cancel),
            Some("{>>long comment<<}a".into())
        );
    }

    #[test]
    fn resolve_keeps_escaped_delimiters_of_the_payload() {
        // Document text, as `agent apply` and `review` write it (spec,
        // Escapes): `--\>` stays as written.
        assert_eq!(
            resolved("{++x --\\> ++\\} y++}", 0, Resolution::Apply),
            Some("x --\\> ++\\} y".into())
        );
    }

    /// `marked` (`|` at the cursor) stamped `TS`.
    fn stamped(marked: &str) -> Option<String> {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let edit = stamp(&text, at, "1VB66I0Y")?;
        // The cursor is the editor's to keep.
        assert_eq!(edit.cursor, None);
        Some(apply_edits(&text, &edit.edits).replace("%1VB66I0Y", "%TS"))
    }

    #[test]
    fn stamp_takes_the_message_the_cursor_points_at() {
        for (marked, expected) in [
            // In a message, its indent included.
            ("<!-- @agent q| @me a -->", "<!-- @agent%TS q @me a -->"),
            ("<!-- @agent q |@me a -->", "<!-- @agent q @me%TS a -->"),
            (
                "{??\n@agent q\n|  @me a\n??}",
                "{??\n@agent q\n  @me%TS a\n??}",
            ),
            (
                "<!-- @agent q \\\n|  @me a -->",
                "<!-- @agent q \\\n  @me%TS a -->",
            ),
            // Before the first one: the first one.
            ("|<!-- @agent q @me a -->", "<!-- @agent%TS q @me a -->"),
            ("<!--| @agent q @me a -->", "<!-- @agent%TS q @me a -->"),
            ("<!-- s|ee @agent q -->", "<!-- see @agent%TS q -->"),
            // Between two, or on the closer: the one before.
            ("<!-- @agent q | @me a -->", "<!-- @agent%TS q  @me a -->"),
            (
                "<!--\n@agent q\n@me a\n--|>",
                "<!--\n@agent q\n@me%TS a\n-->",
            ),
            ("<!-- @agent q @me a -->|", "<!-- @agent q @me%TS a -->"),
        ] {
            assert_eq!(stamped(marked).as_deref(), Some(expected), "{marked:?}");
        }
    }

    #[test]
    fn stamp_writes_a_bare_marker_as_me_and_keeps_the_blanks() {
        for (marked, expected) in [
            ("<!-- @| x -->", "<!-- @me%TS x -->"),
            ("<!-- @agent q @|\t  x -->", "<!-- @agent q @me%TS\t  x -->"),
            ("<!--\n@me|\n-->", "<!--\n@me%TS\n-->"),
            ("<!-- @me|\\\r\n  x -->", "<!-- @me%TS\\\r\n  x -->"),
        ] {
            assert_eq!(stamped(marked).as_deref(), Some(expected), "{marked:?}");
        }
    }

    #[test]
    fn stamp_writes_the_metadata_of_an_annotation() {
        for (marked, expected) in [
            ("{++a|++}", "{++%TS|a++}"),
            ("|{--a--}", "{--%TS|a--}"),
            ("{==a==}|", "{==%TS|a==}"),
            ("{>>|<<}", "{>>%TS|<<}"),
            ("{~~a~>|b~~}", "{~~%TS|a~>b~~}"),
            // Glued items: the one starting at the cursor, as resolve.
            ("{++a++}|{>>bcd<<}", "{++a++}{>>%TS|bcd<<}"),
            ("{==a==}|<!-- @me b -->", "{==a==}<!-- @me%TS b -->"),
            ("<!-- @me b -->|{++a++}", "<!-- @me b -->{++%TS|a++}"),
        ] {
            assert_eq!(stamped(marked).as_deref(), Some(expected), "{marked:?}");
        }
    }

    #[test]
    fn stamp_finds_nothing_to_stamp() {
        // `^` at the cursor: some cases hold a `|`.
        for marked in [
            "a^ b",
            // Already stamped, whatever else the block holds.
            "{++%1VB66I1A|a^++}",
            "<!-- @agent%1VB66I1A q^ @me a -->",
            "<!-- @agent%1VB66I1A see {>> x^ <<} -->",
            "<!-- @agent q @%1VB66I1A a^ -->",
            // No metadata form, no message, code.
            "{?? plain^ ??}",
            "<!-- plain^ -->",
            "<!--@mention^ x -->",
            "`{++a^++}`",
            "```\n<!-- @me a^ -->\n```\n",
        ] {
            let at = marked.find('^').unwrap();
            let text = marked.replace('^', "");
            assert_eq!(stamp(&text, at, "1VB66I0Y"), None, "{marked:?}");
        }
    }

    #[test]
    fn a_stamped_item_reads_back_with_its_timestamp_only() {
        for text in [
            "<!-- @ x \\\n @agent\ty @me -->",
            "{??\r\n  @me a\r\n??}",
            "{>> c <<}",
            "{~~a~>b~~}",
            // A marker glued to its closer.
            "<!-- @agent q @-->",
            "{?? @agent q\n@me??}",
        ] {
            let mut now = text.to_string();
            let mut count = 0;
            // Each call stamps one message, from the last one back.
            for at in (0..=text.len()).rev() {
                if let Some(edit) = stamp(&now, at, "1VB66I0Y") {
                    now = apply_edits(&now, &edit.edits);
                    count += 1;
                }
            }
            let item = scan::collect_annotations(&now).remove(0);
            let lines = scan::review_lines(&item.raw);
            assert_eq!(count, lines.len().max(1), "{now:?}");
            assert!(lines.iter().all(|l| l.timestamp.is_some()), "{now:?}");
            // The CLI stamping writes the same.
            let (_, cli) =
                scan::transform_timestamps(text, "1VB66I0Y", crate::timestamp::Format::Compact)
                    .unwrap();
            assert_eq!(now, cli);
        }
    }

    #[test]
    fn resolve_agrees_with_the_cli_replacement() {
        let text = "a {++b++} <!-- @agent q --> {~~c~>d~~}\n";
        for item in scan::collect_annotations(text) {
            for (resolution, action) in [
                (Resolution::Apply, Action::Apply),
                (Resolution::Cancel, Action::Cancel),
            ] {
                assert_eq!(
                    resolved(text, item.start, resolution),
                    Some(splice(
                        text,
                        item.start,
                        item.end,
                        &replacement(&item.raw, &action)
                    ))
                );
            }
        }
    }

    #[test]
    fn edits_apply_in_document_order() {
        let edits = [
            TextEdit {
                start: 0,
                end: 1,
                text: "AA".into(),
            },
            TextEdit {
                start: 2,
                end: 2,
                text: "-".into(),
            },
        ];
        assert_eq!(apply_edits("abc", &edits), "AAb-c");
    }

    /// `marked` with the block between `[` and `]` deleted.
    fn deleted(marked: &str, eol: &str) -> String {
        let text = marked.replace('|', eol);
        let (start, end) = (text.find('[').unwrap(), text.find(']').unwrap() - 1);
        let text = text.replace(['[', ']'], "");
        delete_with_whitespace(&text, start, end)
    }

    #[test]
    fn deleting_a_block_alone_on_its_lines_leaves_one_blank_line() {
        // D7: one blank line between paragraphs, none at the document edges.
        for eol in EOLS {
            for (marked, expected) in [
                ("a||[<!-- x -->]||b", "a||b"),
                ("a|[<!-- x -->]|b", "a|b"),
                ("a||[<!--|@agent x|-->]||b|", "a||b|"),
                ("[<!-- x -->]||b", "b"),
                ("[<!-- x -->]|b", "b"),
                ("a||[<!-- x -->]|", "a|"),
                ("a||[<!-- x -->]", "a"),
                ("a|[<!-- x -->]", "a"),
                ("[<!-- x -->]", ""),
                ("[<!-- x -->]|", ""),
                // Only the blank line next to it goes with it.
                ("a|||[<!-- x -->]|||b", "a||||b"),
            ] {
                let want = expected.replace('|', eol);
                assert_eq!(deleted(marked, eol), want, "{marked:?} {eol:?}");
            }
        }
    }

    #[test]
    fn deleting_a_block_takes_the_blanks_of_its_line() {
        for eol in EOLS {
            for (marked, expected) in [
                // Indented, or followed by blanks: the whole line goes.
                ("a|  [<!-- x -->]|b", "a|b"),
                ("- a|  [<!-- x -->]  |  b", "- a|  b"),
                // Text after it on its line keeps its line and indent.
                ("a|[<!-- x -->] b", "a|b"),
                ("a|  [<!-- x -->]  b", "a|  b"),
                // After text: the blanks between them go, and those that
                // would end the line.
                ("- item [<!-- x -->]|next", "- item|next"),
                ("a [<!-- x -->]", "a"),
                ("a [<!-- x -->]  |b", "a|b"),
                ("a [<!-- x -->] b", "a b"),
                ("a[<!-- x -->]b", "ab"),
                // Glued to the text after it: the blanks before stay.
                ("a [<!-- x -->]{++b++}", "a {++b++}"),
            ] {
                let want = expected.replace('|', eol);
                assert_eq!(deleted(marked, eol), want, "{marked:?} {eol:?}");
            }
        }
    }

    #[test]
    fn delete_removes_the_conversation_at_an_offset() {
        let removed = |text: &str, at: usize| delete(text, at).map(|e| apply_edits(text, &e.edits));
        let text = "a\n\n<!-- @agent q -->\n\nb";
        for at in [3, 10, 20] {
            assert_eq!(removed(text, at).as_deref(), Some("a\n\nb"), "{at}");
        }
        assert_eq!(removed(text, 0), None);
        // Only conversations: annotations, plain comments and code stay.
        for (text, at) in [
            ("a {++b++} c", 4),
            ("<!-- plain -->", 4),
            ("`<!-- @me x -->`", 5),
        ] {
            assert_eq!(removed(text, at), None, "{text:?}");
        }
        // Between two glued conversations, the one starting at `at`, as the
        // other conversation edits; a conversation ending at `at` before an
        // annotation is still found.
        let glued = "<!-- @agent a --><!-- @agent b -->";
        assert_eq!(removed(glued, 17).as_deref(), Some("<!-- @agent a -->"));
        assert_eq!(
            removed("<!-- @agent a -->{++b++}", 17).as_deref(),
            Some("{++b++}")
        );
        assert_eq!(delete(text, 3).unwrap().cursor, None);
    }

    #[test]
    fn deletion_keeps_lines_tidy() {
        assert_eq!(
            delete_with_whitespace("a\n<!-- x -->\nb\n", 2, 12),
            "a\nb\n"
        );
        assert_eq!(
            delete_with_whitespace("- item <!-- x -->\nnext\n", 7, 17),
            "- item\nnext\n"
        );
    }
}
