//! Text edits on review items: apply/cancel annotations, human and agent
//! replies, deletion. The string functions return new text; the edit
//! requests ([`resolve`], [`stamp`]) return [`TextEdit`]s, which an editor
//! applies without replacing the whole document. Both are id-free: they never read
//! or write the reference map.

use crate::escape;
use crate::scan::{self, Annotation, Kind, Marker, Syntax};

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
            Action::ToggleOk => toggle_human_ok(raw),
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

/// Appends `line` (a message without trailing newline) before the closing marker.
fn append_line(raw: &str, close: usize, line: &str) -> String {
    if scan::is_inline(raw) {
        let before = &raw[..close];
        let prefix = if ends_with_ws(before) { "" } else { " " };
        return format!("{before}{prefix}{line} {}", &raw[close..]);
    }
    let eol = dominant_eol(raw);
    let close_line_start = line_start_before(raw, close);
    let close_line = &raw[close_line_start..close];
    let indent: String = close_line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let full = format!("{indent}{}{eol}", escape::before_line_end(line));
    if close_line.chars().all(|c| c == ' ' || c == '\t') {
        return format!(
            "{}{full}{}",
            &raw[..close_line_start],
            &raw[close_line_start..]
        );
    }
    let prefix = if raw[..close].ends_with(['\n', '\r']) {
        ""
    } else {
        eol
    };
    format!("{}{prefix}{full}{}", &raw[..close], &raw[close..])
}

/// `body` escaped for the block `raw` (see [`escape::escape_body`]).
fn escaped(raw: &str, body: &str) -> String {
    let own = Syntax::of_block(raw).unwrap_or(Syntax::Html);
    escape::escape_body(body, own)
}

/// Appends a human `@me body` reply (`body` as read, escaped here).
pub fn append_human_reply(raw: &str, body: &str) -> String {
    append_line(
        raw,
        scan::conversation_close_start(raw),
        &format!("@me {}", escaped(raw, body)),
    )
}

/// Appends an `@agent%<timestamp> body` reply. `timestamp` is the ISO value;
/// `body` is the text as read, escaped here.
pub fn append_agent_reply(raw: &str, body: &str, timestamp: &str) -> String {
    let close = if raw.ends_with("-->") {
        raw.rfind("-->").unwrap_or(0)
    } else {
        raw.rfind("??}").unwrap_or(raw.len().saturating_sub(1))
    };
    append_line(
        raw,
        close,
        &format!("@agent%{timestamp} {}", escaped(raw, body)),
    )
}

fn toggle_human_ok(raw: &str) -> String {
    let lines = scan::review_lines(raw);
    if scan::conversation_status(raw) == scan::Status::Resolved
        && let Some(last) = lines.last()
    {
        return remove_trailing_human_ok(raw, last.marker_start);
    }
    append_human_reply(raw, "ok")
}

fn remove_trailing_human_ok(raw: &str, marker_start: usize) -> String {
    let close = scan::conversation_close_start(raw);
    if scan::is_inline(raw) {
        let remove_start =
            if marker_start > 0 && matches!(raw.as_bytes()[marker_start - 1], b' ' | b'\t') {
                marker_start - 1
            } else {
                marker_start
            };
        return format!("{} {}", &raw[..remove_start], &raw[close..]);
    }
    format!("{}{}", &raw[..marker_start], &raw[close..])
}

/// Removes `[start, end)` and the whitespace that would be left behind.
pub fn delete_with_whitespace(text: &str, start: usize, end: usize) -> String {
    let (mut start, mut end) = (start, end);
    let b = text.as_bytes();
    let line_start = line_start_before(text, start);
    let own_line = text[line_start..start]
        .chars()
        .all(|c| c == ' ' || c == '\t');
    if own_line {
        // Alone on its line: eat one adjacent newline so no blank line remains.
        if start > 0 && matches!(b[start - 1], b'\n' | b'\r') {
            // Eat the whole previous terminator (`\r\n` is one).
            start -= if b[start - 1] == b'\n' && start > 1 && b[start - 2] == b'\r' {
                2
            } else {
                1
            };
        } else if end < text.len() && matches!(b[end], b'\n' | b'\r') {
            end += if b[end] == b'\r' && b.get(end + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
        }
    } else {
        // Trailing other content (a list item's inline comment): drop only
        // the separating blanks, never the line's own newline.
        while start > 0 && matches!(b[start - 1], b' ' | b'\t') {
            start -= 1;
        }
    }
    format!("{}{}", &text[..start], &text[end..])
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
            // Not items: a comment without marker, a glued marker (D11).
            ("<!-- plain note -->", 5),
            ("<!--@me x -->", 5),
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
            "<!--@me^ x -->",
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
