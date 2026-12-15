//! New review items written by an editor: a note (a conversation of one
//! message, compact or on its own lines, anchored on the selection as
//! `{==selection==}`), a CriticMarkup wrap of the selection, and the
//! other shape of a conversation (compact or one message per line). A note's
//! body is escaped for its block as a written body (see
//! [`escape::escape_body`]); a selection, document text that resolving the
//! change gives back as written, only where it would end the block or be
//! read as its metadata (see [`quote`]). Id-free, like
//! [`actions`](crate::actions).

use crate::actions::{Edit, TextEdit, dominant_eol};
use crate::escape;
use crate::layout::{self, ConversationLayout};
use crate::scan::{self, Span, Syntax};

/// How a note is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// `<!-- @me body -->` on the line.
    Compact,
    /// Opener, message and closer each on their own line.
    Multiline,
}

/// What a new note holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note<'a> {
    /// `Html` or `Discussion`.
    pub syntax: Syntax,
    /// Layout.
    pub shape: Shape,
    /// `@` or `@me`.
    pub marker: &'a str,
    /// Message as read (escaped here); empty for a message to type.
    pub body: &'a str,
    /// Timestamp value written after the marker (`%value`).
    pub stamp: Option<&'a str>,
}

/// `[start, end)` of the line holding `at`, its line ending excluded.
fn line_at(text: &str, at: usize) -> (usize, usize) {
    let start = text[..at].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let end = text[at..].find(['\n', '\r']).map_or(text.len(), |i| at + i);
    (start, end)
}

/// Indent of the lines of a note on `line`: the line's own, plus two
/// spaces for a list item (`-`, `+`, `*`, `1.` or `1)` and a blank).
fn body_indent(line: &str) -> String {
    let rest = line.trim_start_matches([' ', '\t']);
    let indent = &line[..line.len() - rest.len()];
    let bullet = match rest.as_bytes().first() {
        Some(b'-' | b'+' | b'*') => 1,
        _ => {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            match rest.as_bytes().get(digits) {
                Some(b'.' | b')') if digits > 0 => digits + 1,
                _ => 0,
            }
        }
    };
    let list_item = bullet > 0 && matches!(rest.as_bytes().get(bullet), Some(b' ' | b'\t'));
    if list_item {
        format!("{indent}  ")
    } else {
        indent.to_string()
    }
}

/// `selection` ready to be the payload of a `kind` change: only the
/// unescaped closers the scanner would end the block at get a backslash,
/// with the opener of a quoted `kind` block they close, so that block stays
/// inert text once the change is resolved. Escaped delimiters and foreign
/// ones stay as written, so applying or cancelling the change gives the
/// selection back. A `~>` in a substitution's selection has no escape.
/// Right after the opener (not `stamped`), the `%` of a selection starting
/// like a `%timestamp|` prefix gets a backslash: the scanner would take it
/// for the metadata of the change, and resolving would drop it.
pub fn quote(selection: &str, kind: Syntax, stamped: bool) -> String {
    let opener = kind.opener();
    let tail = if kind == Syntax::Substitution {
        "~>~~}"
    } else {
        kind.closer()
    };
    let mut block = format!("{opener}{selection}{tail}");
    let mut closers = Vec::new();
    // The block always ends at its tail at worst; each escaped closer moves
    // its end further.
    while let Some(end) = scan::block_end(&block, 0, kind).filter(|&e| e < block.len()) {
        block.insert(end - 1, '\\');
        closers.push(end - 1 - opener.len() - closers.len());
    }
    let openers = scan::find_blocks_with(selection, |s| s == kind)
        .into_iter()
        .filter(|&(_, end, _)| closers.contains(&(end - 1)))
        .map(|(start, _, _)| start + 1);
    let prefix = (!stamped && scan::metadata_prefix_end(selection, 0).is_some()).then_some(0);
    let points = closers.iter().copied().chain(openers).chain(prefix);
    escape::insert_at(selection, points.collect())
}

/// Writes `note` for the selection `[start, end)` of `text`: around the
/// selection, made its anchor, else at the end of the cursor's line, after
/// a blank for an HTML comment when the line does not end with one. A
/// multiline note indents like the line holding `end` and takes the
/// document's line ending. The cursor ends the message body.
pub fn create(text: &str, start: usize, end: usize, note: &Note) -> Edit {
    let stamp = note.stamp.map(|v| format!("%{v}")).unwrap_or_default();
    let body = escape::escape_body(note.body, note.syntax);
    let message = format!("{}{stamp} {body}", note.marker);
    let (open, close) = (note.syntax.opener(), note.syntax.closer());
    let (line_start, line_end) = line_at(text, end);
    let (block, cursor) = match note.shape {
        Shape::Compact => (
            format!("{open} {message} {close}"),
            open.len() + 1 + message.len(),
        ),
        Shape::Multiline => {
            let indent = body_indent(&text[line_start..line_end]);
            let eol = dominant_eol(text);
            let message = escape::before_line_end(&message);
            (
                format!("{open}{eol}{indent}{message}{eol}{indent}{close}"),
                open.len() + eol.len() + indent.len() + message.len(),
            )
        }
    };
    if start < end {
        let anchor = format!(
            "{}{}{}",
            Syntax::Highlight.opener(),
            quote(&text[start..end], Syntax::Highlight, false),
            Syntax::Highlight.closer()
        );
        return Edit {
            cursor: Some(start + anchor.len() + cursor),
            edits: vec![TextEdit {
                start,
                end,
                text: format!("{anchor}{block}"),
            }],
        };
    }
    let glued = note.syntax != Syntax::Html
        || text[line_start..line_end].is_empty()
        || text[..line_end].ends_with([' ', '\t']);
    let prefix = if glued { "" } else { " " };
    Edit {
        cursor: Some(line_end + prefix.len() + cursor),
        edits: vec![TextEdit {
            start: line_end,
            end: line_end,
            text: format!("{prefix}{block}"),
        }],
    }
}

/// Wraps the selection `[start, end)` in a CriticMarkup change of `kind`
/// (not `Html` nor `Discussion`), stamped `%value|` when `stamp` is given.
/// The cursor ends the selection; in a substitution it goes after `~>`,
/// where the new text is typed, unless the selection is empty.
pub fn wrap(text: &str, start: usize, end: usize, kind: Syntax, stamp: Option<&str>) -> Edit {
    let meta = stamp.map(|v| format!("%{v}|")).unwrap_or_default();
    let selection = quote(&text[start..end], kind, stamp.is_some());
    let head = format!("{}{meta}", kind.opener());
    let (inner, cursor) = if kind == Syntax::Substitution {
        let at = if selection.is_empty() {
            0
        } else {
            selection.len() + 2
        };
        (format!("{selection}~>"), at)
    } else {
        let len = selection.len();
        (selection, len)
    };
    Edit {
        cursor: Some(start + head.len() + cursor),
        edits: vec![TextEdit {
            start,
            end,
            text: format!("{head}{inner}{}", kind.closer()),
        }],
    }
}

/// A message to type, `marker` stamped `%value` when given.
pub type NewMessage<'a> = (&'a str, Option<&'a str>);

/// The text of `c` before its first marker as written (an introduction, a
/// `ref:` statement), without the blanks around it. A marker glued to the
/// opener (`<!--@me x`) is text: it is escaped, since the blank written
/// before it would make it a message.
fn leading_text(text: &str, c: &ConversationLayout) -> Option<String> {
    let first = c.messages.first()?.spans.marker.start;
    let joined = scan::join_continuations(&text[c.span.start..first]);
    let open = c.syntax.opener().len();
    let blank = [' ', '\t', '\r', '\n'];
    let end = joined.text.trim_end_matches(blank).len().max(open);
    let start = end - joined.text[open..end].trim_start_matches(blank).len();
    if start == end {
        return None;
    }
    let raw = |at: usize| c.span.start + joined.raw_offsets[at];
    let written = &text[raw(start)..raw(end - 1) + 1];
    let glued = scan::find_markers(written)
        .first()
        .is_some_and(|m| m.marker_start() == 0);
    Some(format!("{}{written}", if glued { "\\" } else { "" }))
}

/// What `c` holds as written: its [`leading_text`], then each message
/// (marker with its `%timestamp`, then the raw body, so escapes and
/// continuations inside a body stay), an empty one keeping its blank.
fn written_parts(text: &str, c: &ConversationLayout) -> Vec<String> {
    let slice = |s: Span| &text[s.start..s.end];
    let messages = c
        .messages
        .iter()
        .map(|m| format!("{} {}", slice(m.spans.marker), slice(m.spans.body)));
    leading_text(text, c).into_iter().chain(messages).collect()
}

/// Lays the conversation holding `at` out one message per line, the text
/// before the first one on its own, with `message` appended to type into,
/// and the cursor at the end of the last line. The lines indent like the opener's line (two more for a list
/// item) and take the block's line ending, else the document's. `None`
/// away from a conversation.
pub fn expand(text: &str, at: usize, message: Option<NewMessage>) -> Option<Edit> {
    let c = layout::conversation_at(text, at)?;
    let last = message.map(|(marker, stamp)| {
        let stamp = stamp.map(|v| format!("%{v}")).unwrap_or_default();
        format!("{marker}{stamp} ")
    });
    Some(expanded(text, &c, last.as_deref()))
}

/// The line ending of `c`, else of the document (D15).
pub(crate) fn block_eol(text: &str, c: &ConversationLayout) -> &'static str {
    let raw = &text[c.span.start..c.span.end];
    dominant_eol(if raw.contains(['\n', '\r']) {
        raw
    } else {
        text
    })
}

/// [`expand`] of `c`, `last` (written as given) appended on a line of its
/// own, the cursor at its end.
pub(crate) fn expanded(text: &str, c: &ConversationLayout, last: Option<&str>) -> Edit {
    let (line_start, line_end) = line_at(text, c.span.start);
    let indent = body_indent(&text[line_start..line_end]);
    let eol = block_eol(text, c);
    let mut lines = vec![c.syntax.opener().to_string()];
    lines.extend(
        written_parts(text, c)
            .into_iter()
            .map(|m| format!("{indent}{}", escape::before_line_end(&m))),
    );
    if let Some(last) = last {
        lines.push(format!("{indent}{last}"));
    }
    let cursor = c.span.start + lines.join(eol).len();
    lines.push(format!("{indent}{}", c.syntax.closer()));
    Edit {
        edits: vec![TextEdit {
            start: c.span.start,
            end: c.span.end,
            text: lines.join(eol),
        }],
        cursor: Some(cursor),
    }
}

/// The opener of `c` shares its line with the content (step 10 (a): the
/// shape the editor toggles, not [`scan::is_inline`]).
pub(crate) fn is_compact(text: &str, c: &ConversationLayout) -> bool {
    !text[c.open.end..]
        .trim_start_matches([' ', '\t'])
        .starts_with(['\n', '\r'])
}

/// Expands the conversation holding `at` (see [`expand`]) when its opener
/// shares its line with the content, else compacts it on one line, the text
/// before its first message and its messages separated by a blank (what is
/// written on several lines keeps them; the cursor stays). `None` away from
/// a conversation.
pub fn toggle_shape(text: &str, at: usize) -> Option<Edit> {
    let c = layout::conversation_at(text, at)?;
    if is_compact(text, &c) {
        return expand(text, at, None);
    }
    let (open, close) = (c.syntax.opener(), c.syntax.closer());
    Some(Edit {
        edits: vec![TextEdit {
            start: c.span.start,
            end: c.span.end,
            text: format!("{open} {} {close}", written_parts(text, &c).join(" ")),
        }],
        cursor: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{Resolution, apply_edits, resolve};
    use crate::scan::{Kind, collect_annotations};
    use crate::timestamp::parse_review_timestamp;

    const TS: &str = "1VB66I1A";

    fn note<'a>(
        syntax: Syntax,
        shape: Shape,
        marker: &'a str,
        body: &'a str,
        stamp: Option<&'a str>,
    ) -> Note<'a> {
        Note {
            syntax,
            shape,
            marker,
            body,
            stamp,
        }
    }

    fn quick(shape: Shape) -> Note<'static> {
        note(Syntax::Html, shape, "@", "", None)
    }

    /// The text after `create`, with `|` at the cursor.
    fn created(text: &str, start: usize, end: usize, note: &Note) -> String {
        shown(text, &create(text, start, end, note))
    }

    fn shown(text: &str, edit: &Edit) -> String {
        let mut out = apply_edits(text, &edit.edits);
        out.insert(edit.cursor.unwrap(), '|');
        out
    }

    #[test]
    fn a_compact_note_goes_at_the_line_end_after_a_blank() {
        let n = quick(Shape::Compact);
        assert_eq!(created("foo", 1, 1, &n), "foo <!-- @ | -->");
        assert_eq!(
            created("foo bar\nnext", 1, 1, &n),
            "foo bar <!-- @ | -->\nnext"
        );
        assert_eq!(created("foo \nnext", 1, 1, &n), "foo <!-- @ | -->\nnext");
        assert_eq!(created("foo\t\nnext", 0, 0, &n), "foo\t<!-- @ | -->\nnext");
        assert_eq!(created("\nnext", 0, 0, &n), "<!-- @ | -->\nnext");
        assert_eq!(created("a\nfoo\nb", 4, 4, &n), "a\nfoo <!-- @ | -->\nb");
        // The edit is an insertion at the line end.
        assert_eq!(
            create("foo\nnext", 1, 1, &n).edits,
            vec![TextEdit {
                start: 3,
                end: 3,
                text: " <!-- @  -->".to_string(),
            }]
        );
    }

    #[test]
    fn a_compact_discussion_is_glued_to_the_line() {
        let n = note(Syntax::Discussion, Shape::Compact, "@me", "", Some(TS));
        assert_eq!(
            created("{++foo++}", 5, 5, &n),
            format!("{{++foo++}}{{?? @me%{TS} | ??}}")
        );
        assert_eq!(created("foo", 0, 0, &n), format!("foo{{?? @me%{TS} | ??}}"));
    }

    #[test]
    fn a_body_is_escaped_and_the_cursor_ends_it() {
        let n = note(Syntax::Discussion, Shape::Compact, "@me", "ok", Some(TS));
        assert_eq!(
            created("{++foo++}", 5, 5, &n),
            format!("{{++foo++}}{{?? @me%{TS} ok| ??}}")
        );
        let n = note(Syntax::Html, Shape::Compact, "@", "a --> b", None);
        assert_eq!(created("x", 0, 0, &n), "x <!-- @ a --\\> b| -->");
    }

    #[test]
    fn a_selection_becomes_the_escaped_highlight_anchor() {
        let n = note(Syntax::Html, Shape::Compact, "@me", "", Some(TS));
        assert_eq!(
            created("foo bar baz", 4, 7, &n),
            format!("foo {{==bar==}}<!-- @me%{TS} | --> baz")
        );
        let n = quick(Shape::Compact);
        // Only what would end the anchor early is escaped.
        assert_eq!(
            created("a ==} b --> c --\\> d", 0, 20, &n),
            "{==a ==\\} b --> c --\\> d==}<!-- @ | -->"
        );
        assert_eq!(created("a\nb c", 0, 3, &n), "{==a\nb==}<!-- @ | --> c");
    }

    #[test]
    fn a_selection_holding_review_items_quotes_them_in_the_anchor() {
        // The anchor's own delimiters are always escaped: the items of the
        // selection become anchor text, a conversation in it no longer an
        // item.
        let text = "{==a==}<!-- @me x -->";
        let n = quick(Shape::Compact);
        let edit = create(text, 0, text.len(), &n);
        let out = apply_edits(text, &edit.edits);
        assert_eq!(out, "{=={\\==a==\\}<!-- @me x -->==}<!-- @  -->");
        let kinds: Vec<_> = collect_annotations(&out).iter().map(|i| i.kind).collect();
        assert_eq!(kinds, [Kind::Highlight, Kind::Conversation]);
        assert_eq!(collect_annotations(&out)[1].raw, "<!-- @  -->");
    }

    #[test]
    fn a_multiline_note_indents_like_its_line() {
        let n = quick(Shape::Multiline);
        assert_eq!(created("foo", 1, 1, &n), "foo <!--\n@ |\n-->");
        assert_eq!(created("a\n  \nb", 3, 3, &n), "a\n  <!--\n  @ |\n  -->\nb");
        assert_eq!(created("", 0, 0, &n), "<!--\n@ |\n-->");
        // List items: their content's indent, two more than the bullet's.
        assert_eq!(created("- item", 6, 6, &n), "- item <!--\n  @ |\n  -->");
        assert_eq!(
            created("  * item", 3, 3, &n),
            "  * item <!--\n    @ |\n    -->"
        );
        assert_eq!(created("1. item", 0, 0, &n), "1. item <!--\n  @ |\n  -->");
        assert_eq!(created("2) item", 0, 0, &n), "2) item <!--\n  @ |\n  -->");
        // Not list items: no blank after the bullet, or no bullet.
        assert_eq!(created("-item", 0, 0, &n), "-item <!--\n@ |\n-->");
        assert_eq!(created("a. item", 0, 0, &n), "a. item <!--\n@ |\n-->");
    }

    #[test]
    fn a_multiline_note_on_a_selection_indents_like_its_last_line() {
        let n = quick(Shape::Multiline);
        assert_eq!(
            created("- foo bar", 6, 9, &n),
            "- foo {==bar==}<!--\n  @ |\n  -->"
        );
        assert_eq!(
            created("a b\n- c d", 2, 7, &n),
            "a {==b\n- c==}<!--\n  @ |\n  --> d"
        );
    }

    #[test]
    fn a_multiline_note_takes_the_document_line_ending() {
        let n = quick(Shape::Multiline);
        assert_eq!(created("a\r\nb", 0, 0, &n), "a <!--\r\n@ |\r\n-->\r\nb");
        assert_eq!(created("a\rb", 2, 2, &n), "a\rb <!--\r@ |\r-->");
        assert_eq!(
            created("a\nb\r\nc\r\nd", 0, 0, &n),
            "a <!--\r\n@ |\r\n-->\nb\r\nc\r\nd"
        );
        // A compact note goes before the line ending too.
        assert_eq!(
            created("a\r\nb", 1, 1, &quick(Shape::Compact)),
            "a <!-- @ | -->\r\nb"
        );
    }

    #[test]
    fn a_note_reads_back_as_one_conversation_with_its_stamp() {
        for shape in [Shape::Compact, Shape::Multiline] {
            for syntax in [Syntax::Html, Syntax::Discussion] {
                for (text, start, end) in [("foo", 1, 1), ("- a ==} b", 2, 9)] {
                    let n = note(syntax, shape, "@me", "x --> ??} y", Some(TS));
                    let edit = create(text, start, end, &n);
                    let out = apply_edits(text, &edit.edits);
                    let items = collect_annotations(&out);
                    let conversation = items
                        .iter()
                        .find(|i| i.kind == Kind::Conversation)
                        .unwrap_or_else(|| panic!("{out:?}"));
                    let messages = crate::review::messages(&conversation.raw);
                    assert_eq!(messages.len(), 1, "{out:?}");
                    assert_eq!(messages[0].body, "x --> ??} y", "{out:?}");
                    let ts = messages[0].timestamp.as_deref().unwrap();
                    assert!(parse_review_timestamp(ts).is_some(), "{out:?}");
                    if start < end {
                        assert_eq!(items[0].kind, Kind::Highlight, "{out:?}");
                        assert_eq!(items.len(), 2, "{out:?}");
                    } else {
                        assert_eq!(items.len(), 1, "{out:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_wrap_puts_the_cursor_at_the_end_of_the_selection() {
        let cases = [
            (Syntax::Addition, "{++foo|++}", "{++|++}"),
            (Syntax::Deletion, "{--foo|--}", "{--|--}"),
            (Syntax::Highlight, "{==foo|==}", "{==|==}"),
            (Syntax::Comment, "{>>foo|<<}", "{>>|<<}"),
            (Syntax::Substitution, "{~~foo~>|~~}", "{~~|~>~~}"),
        ];
        for (kind, selected, empty) in cases {
            assert_eq!(shown("foo", &wrap("foo", 0, 3, kind, None)), selected);
            assert_eq!(shown("", &wrap("", 0, 0, kind, None)), empty);
        }
        assert_eq!(
            shown("a foo b", &wrap("a foo b", 2, 5, Syntax::Addition, None)),
            "a {++foo|++} b"
        );
    }

    #[test]
    fn a_wrap_stamps_its_metadata_prefix() {
        let ts = Some(TS);
        assert_eq!(
            shown("foo", &wrap("foo", 0, 3, Syntax::Addition, ts)),
            format!("{{++%{TS}|foo|++}}")
        );
        assert_eq!(
            shown("foo", &wrap("foo", 0, 3, Syntax::Substitution, ts)),
            format!("{{~~%{TS}|foo~>|~~}}")
        );
        assert_eq!(
            shown("", &wrap("", 0, 0, Syntax::Substitution, ts)),
            format!("{{~~%{TS}||~>~~}}")
        );
    }

    #[test]
    fn a_wrap_escapes_the_selection_like_an_anchor() {
        let text = "x ++} y --> z";
        assert_eq!(
            shown(text, &wrap(text, 0, 13, Syntax::Addition, None)),
            "{++x ++\\} y --> z|++}"
        );
        // The highlight wrap of a selection is its note anchor.
        let wrapped = apply_edits(
            "a ==} b",
            &wrap("a ==} b", 0, 7, Syntax::Highlight, None).edits,
        );
        let noted = created("a ==} b", 0, 7, &quick(Shape::Compact));
        assert!(noted.starts_with(&wrapped), "{wrapped:?} {noted:?}");
        for kind in [
            Syntax::Addition,
            Syntax::Deletion,
            Syntax::Highlight,
            Syntax::Comment,
        ] {
            let out = apply_edits(text, &wrap(text, 0, 13, kind, None).edits);
            let items = collect_annotations(&out);
            assert_eq!(items.len(), 1, "{kind:?} {out:?}");
            assert_eq!((items[0].start, items[0].end), (0, out.len()));
        }
    }

    /// `selection` wrapped in `kind` (stamped or not), then resolved.
    fn wrapped_then(selection: &str, kind: Syntax, stamp: Option<&str>, r: Resolution) -> String {
        let text = format!("a {selection} b");
        let end = 2 + selection.len();
        let wrapped = apply_edits(&text, &wrap(&text, 2, end, kind, stamp).edits);
        let items = collect_annotations(&wrapped);
        assert_eq!(items.len(), 1, "{wrapped:?}");
        assert_eq!((items[0].start, items[0].end), (2, wrapped.len() - 2));
        let edit = resolve(&wrapped, 2, r).unwrap();
        apply_edits(&wrapped, &edit.edits)
    }

    #[test]
    fn a_wrap_then_its_resolution_gives_the_selection_back() {
        // Escaped delimiters (any run), foreign ones, balanced or not, and
        // the kind's own opener: none would end the block, none is escaped.
        let selections = [
            "plain",
            "x --> y",
            "x --\\> y",
            "x --\\\\> y",
            "x --\\\\\\> y",
            "<!-- open",
            "see <!-- @me x --> here",
            "{?? q ??}",
            "x ??} y",
            "x <\\!-- y",
            "x ++\\} y {\\++ z",
            "x ++\\\\} y",
            "x ==\\} --\\} <<\\} ~~\\}",
            "{++ {-- {== {>> {~~ only",
            "x `++}` y",
            "x\\",
            "ends ++",
        ];
        // The resolutions that keep the payload.
        let kinds = [
            (Syntax::Addition, Resolution::Apply),
            (Syntax::Deletion, Resolution::Cancel),
            (Syntax::Highlight, Resolution::Apply),
            (Syntax::Highlight, Resolution::Cancel),
            (Syntax::Substitution, Resolution::Cancel),
        ];
        for selection in selections {
            for (kind, r) in kinds {
                // Its own closer is escaped (see the next test); a code span
                // quoting it is no code inside a block.
                if selection.contains(kind.closer()) {
                    continue;
                }
                for stamp in [None, Some(TS)] {
                    assert_eq!(
                        wrapped_then(selection, kind, stamp, r),
                        format!("a {selection} b"),
                        "{kind:?} {r:?} {stamp:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_wrap_escapes_only_the_closers_that_would_end_it() {
        let shown_wrap = |text: &str, kind| shown(text, &wrap(text, 0, text.len(), kind, None));
        assert_eq!(shown_wrap("x ++} y", Syntax::Addition), "{++x ++\\} y|++}");
        assert_eq!(
            shown_wrap("x `--}` y", Syntax::Deletion),
            "{--x `--\\}` y|--}"
        );
        assert_eq!(
            shown_wrap("x ==} ==} y", Syntax::Highlight),
            "{==x ==\\} ==\\} y|==}"
        );
        assert_eq!(shown_wrap("x <<} y", Syntax::Comment), "{>>x <<\\} y|<<}");
        // An already escaped closer is left as is, an odd run as an even one.
        assert_eq!(
            shown_wrap("x ++\\} y", Syntax::Addition),
            "{++x ++\\} y|++}"
        );
        assert_eq!(
            shown_wrap("x ++\\\\} y", Syntax::Addition),
            "{++x ++\\\\} y|++}"
        );
        // A substitution ends at the first `~~}` after its first `~>`: a
        // `~~}` before it is text, and a `~>` in the selection has no escape.
        assert_eq!(
            shown_wrap("x ~~} y", Syntax::Substitution),
            "{~~x ~~} y~>|~~}"
        );
        assert_eq!(
            shown_wrap("x ~> y ~~} z", Syntax::Substitution),
            "{~~x ~> y ~~\\} z~>|~~}"
        );
        // A quoted block of the same kind: its opener is escaped with its
        // closer, so it stays inert text once the wrap is resolved.
        assert_eq!(
            shown_wrap("{++a++} b", Syntax::Addition),
            "{++{\\++a++\\} b|++}"
        );
        assert_eq!(
            shown_wrap("{~~a~>b~~}", Syntax::Substitution),
            "{~~{\\~~a~>b~~\\}~>|~~}"
        );
        // An opener without its closer would end nothing.
        assert_eq!(shown_wrap("{++ a", Syntax::Addition), "{++{++ a|++}");
    }

    const PREFIXES: [&str; 3] = [
        "%1VB66I1A|",
        "%\u{ac1a}\u{b69a}\u{c500}\u{ac3c}|",
        "%2026-01-01T01:00:00+01:00|",
    ];

    #[test]
    fn a_selection_starting_like_a_metadata_prefix_stays_payload() {
        for prefix in PREFIXES {
            let selection = format!("{prefix}x");
            for kind in [
                Syntax::Addition,
                Syntax::Deletion,
                Syntax::Highlight,
                Syntax::Comment,
                Syntax::Substitution,
            ] {
                let tail = if kind == Syntax::Substitution {
                    "~>"
                } else {
                    ""
                };
                let wrapped = |stamp| {
                    let edit = wrap(&selection, 0, selection.len(), kind, stamp);
                    apply_edits(&selection, &edit.edits)
                };
                // Unstamped, the prefix would be read as the change's own
                // metadata: its `%` is escaped.
                let out = wrapped(None);
                let (open, close) = (kind.opener(), kind.closer());
                assert_eq!(out, format!("{open}\\{selection}{tail}{close}"));
                assert_eq!(collect_annotations(&out)[0].timestamp, None, "{out:?}");
                // Stamped, only the stamp is metadata.
                let out = wrapped(Some(TS));
                assert_eq!(out, format!("{open}%{TS}|{selection}{tail}{close}"));
                assert_eq!(
                    collect_annotations(&out)[0].timestamp.as_deref(),
                    Some(TS),
                    "{out:?}"
                );
            }
            // Resolving keeps the text; unstamped, the backslash stays too
            // (accepted text keeps its escapes).
            for (kind, r) in [
                (Syntax::Addition, Resolution::Apply),
                (Syntax::Deletion, Resolution::Cancel),
                (Syntax::Highlight, Resolution::Apply),
                (Syntax::Highlight, Resolution::Cancel),
                (Syntax::Substitution, Resolution::Cancel),
            ] {
                assert_eq!(
                    wrapped_then(&selection, kind, None, r),
                    format!("a \\{selection} b")
                );
                assert_eq!(
                    wrapped_then(&selection, kind, Some(TS), r),
                    format!("a {selection} b")
                );
            }
            // The cursor still ends the selection.
            let edit = wrap(&selection, 0, selection.len(), Syntax::Addition, None);
            assert_eq!(shown(&selection, &edit), format!("{{++\\{selection}|++}}"));
        }
    }

    #[test]
    fn a_note_anchor_starting_like_a_metadata_prefix_stays_payload() {
        // The anchor is never stamped, the message may be.
        for prefix in PREFIXES {
            for stamp in [None, Some(TS)] {
                let text = format!("a {prefix}x b");
                let n = note(Syntax::Html, Shape::Compact, "@me", "", stamp);
                let edit = create(&text, 2, text.len() - 2, &n);
                let out = apply_edits(&text, &edit.edits);
                assert!(
                    out.starts_with(&format!("a {{==\\{prefix}x==}}<!-- @me")),
                    "{out:?}"
                );
                assert_eq!(collect_annotations(&out)[0].timestamp, None, "{out:?}");
                assert!(shown(&text, &edit).contains(" | -->"), "{out:?}");
            }
        }
    }

    #[test]
    fn only_a_leading_metadata_prefix_is_escaped() {
        for selection in [
            "%1VB66I1A x",
            "%1VB66I1|x",
            "x%1VB66I1A|y",
            " %1VB66I1A|y",
            "\\%1VB66I1A|x",
            "\\\\%1VB66I1A|x",
            "%|x",
            "100%",
        ] {
            for stamp in [None, Some(TS)] {
                assert_eq!(
                    wrapped_then(selection, Syntax::Addition, stamp, Resolution::Apply),
                    format!("a {selection} b"),
                    "{stamp:?}"
                );
            }
        }
    }

    #[test]
    fn a_wrap_keeps_foreign_delimiters_and_check_warns_about_them() {
        let text = "x --> y";
        let out = apply_edits(text, &wrap(text, 0, 7, Syntax::Addition, None).edits);
        assert_eq!(out, "{++x --> y++}");
        let codes: Vec<_> = crate::check::diagnostics(&out)
            .iter()
            .map(|d| d.code)
            .collect();
        // Already a warning before the wrap (a closer outside any block).
        assert_eq!(codes, ["unbalanced-delimiter"]);
        let before: Vec<_> = crate::check::diagnostics(text)
            .iter()
            .map(|d| d.code)
            .collect();
        assert_eq!(before, ["dangling-closer"]);
    }

    #[test]
    fn a_note_on_a_selection_then_its_resolution_gives_the_selection_back() {
        for selection in ["x --> y", "x --\\> y", "a ==\\\\} b", "{>> c <<}"] {
            let text = format!("a {selection} b");
            let end = 2 + selection.len();
            let edit = create(&text, 2, end, &quick(Shape::Compact));
            let noted = apply_edits(&text, &edit.edits);
            let items = collect_annotations(&noted);
            assert_eq!(items[0].kind, Kind::Highlight, "{noted:?}");
            let conversation = (items[1].start, items[1].end);
            let deleted = format!("{}{}", &noted[..conversation.0], &noted[conversation.1..]);
            for r in [Resolution::Apply, Resolution::Cancel] {
                let edit = resolve(&deleted, 2, r).unwrap();
                assert_eq!(apply_edits(&deleted, &edit.edits), text, "{noted:?}");
            }
        }
    }

    /// The text after `toggle_shape` at `at`, with `|` at the cursor if any.
    fn toggled(text: &str, at: usize) -> String {
        let edit = toggle_shape(text, at).unwrap_or_else(|| panic!("{text:?}"));
        match edit.cursor {
            Some(_) => shown(text, &edit),
            None => apply_edits(text, &edit.edits),
        }
    }

    #[test]
    fn toggling_a_compact_conversation_puts_each_message_on_its_line() {
        assert_eq!(toggled("{?? @agent note ??}", 5), "{??\n@agent note|\n??}");
        assert_eq!(
            toggled("{?? @agent note @me question ??}", 5),
            "{??\n@agent note\n@me question|\n??}"
        );
        assert_eq!(
            toggled("foo <!-- @agent q --> baz", 4),
            "foo <!--\n@agent q|\n--> baz"
        );
        // Markers keep their timestamp, bodies their escapes, an empty
        // message its blank.
        assert_eq!(
            toggled(&format!("<!-- @agent%{TS} a --\\> b @me -->"), 0),
            format!("<!--\n@agent%{TS} a --\\> b\n@me |\n-->")
        );
    }

    #[test]
    fn toggling_a_multiline_conversation_compacts_it() {
        assert_eq!(toggled("{??\n@agent note\n??}", 4), "{?? @agent note ??}");
        assert_eq!(
            toggled("{??\n@agent note\n@me question\n??}", 4),
            "{?? @agent note @me question ??}"
        );
        // A message on several lines keeps them.
        assert_eq!(
            toggled("{??\n@agent note\nsuite de la note\n@me question\n??}", 4),
            "{?? @agent note\nsuite de la note @me question ??}"
        );
        assert_eq!(
            toggled("<!--\n@agent q\n@me\n-->", 0),
            "<!-- @agent q @me  -->"
        );
    }

    #[test]
    fn the_shape_is_the_opener_alone_on_its_line() {
        // Not `inline` (no line break at all): a compact block whose message
        // goes on another line expands, then compacts back.
        let text = "<!-- @ Bla\n  - Bla -->";
        let expanded = apply_edits(text, &toggle_shape(text, 5).unwrap().edits);
        assert_eq!(expanded, "<!--\n@ Bla\n  - Bla\n-->");
        assert_eq!(toggled(&expanded, 0), text);
        // Blanks after the opener do not make it compact.
        assert_eq!(toggled("<!--  \n@agent q\n-->", 0), "<!-- @agent q -->");
    }

    #[test]
    fn expanding_drops_the_continuation_between_messages() {
        // A `\` left at the end of the first message would continue it.
        assert_eq!(
            toggled("<!-- @agent q \\\n  @me a -->", 0),
            "<!--\n@agent q\n@me a|\n-->"
        );
    }

    #[test]
    fn an_expanded_conversation_indents_like_the_opener_line() {
        assert_eq!(
            toggled("- item <!-- @agent q -->", 7),
            "- item <!--\n  @agent q|\n  -->"
        );
        assert_eq!(
            toggled("  text <!-- @agent q -->", 7),
            "  text <!--\n  @agent q|\n  -->"
        );
    }

    #[test]
    fn an_expanded_conversation_takes_the_block_else_the_document_line_ending() {
        assert_eq!(
            toggled("a\r\n<!-- @agent q -->", 3),
            "a\r\n<!--\r\n@agent q|\r\n-->"
        );
        assert_eq!(
            toggled("a\r\nb\n<!-- @ x\r  y -->", 7),
            "a\r\nb\n<!--\r@ x\r  y|\r-->"
        );
    }

    #[test]
    fn expanding_can_add_a_message_to_type() {
        let text = "foo {?? @agent note inline ??} baz";
        let edit = expand(text, 8, Some(("@me", Some(TS)))).unwrap();
        assert_eq!(
            shown(text, &edit),
            format!("foo {{??\n@agent note inline\n@me%{TS} |\n??}} baz")
        );
        let edit = expand(text, 8, Some(("@me", None))).unwrap();
        assert_eq!(
            shown(text, &edit),
            "foo {??\n@agent note inline\n@me |\n??} baz"
        );
    }

    #[test]
    fn nothing_to_reshape_away_from_a_conversation() {
        for (text, at) in [
            ("foo", 1),
            ("{++a++}", 3),
            ("`<!-- @me x -->`", 5),
            ("<!--@me x -->", 5),
        ] {
            assert_eq!(toggle_shape(text, at), None, "{text:?}");
            assert_eq!(expand(text, at, Some(("@me", None))), None, "{text:?}");
        }
    }

    #[test]
    fn toggling_keeps_the_messages_as_read() {
        let samples = [
            "<!-- @agent q @me a -->",
            "<!-- @agent q \\\n  @me a -->",
            "{?? @agent%1VB66I1A x ??\\} y @ ok ??}",
            "- item <!-- @agent a --\\> b @me -->",
            "<!-- @ Bla\n  - Bla -->",
            "a\r\n<!-- @agent q\r\n@me a -->",
        ];
        for text in samples {
            let read = |t: &str| {
                let raw = collect_annotations(t)[0].raw.clone();
                crate::review::messages(&raw)
                    .into_iter()
                    .map(|m| (m.marker, m.body, m.timestamp))
                    .collect::<Vec<_>>()
            };
            let at = text.find(['<', '{']).unwrap();
            let once = apply_edits(text, &toggle_shape(text, at).unwrap().edits);
            let twice = apply_edits(&once, &toggle_shape(&once, at).unwrap().edits);
            assert_eq!(read(&once), read(text), "{once:?}");
            assert_eq!(read(&twice), read(text), "{twice:?}");
        }
    }

    #[test]
    fn a_trailing_backslash_stays_text_on_its_own_line() {
        // An odd run before a written line end would be a continuation: it
        // gets one more backslash (the TypeScript expand lost it, `C:`).
        let read = |t: &str| {
            let c = layout::conversation_at(t, 0).unwrap();
            let messages: Vec<_> = c.messages.iter().map(|m| m.body.clone()).collect();
            (
                t[c.open.end..c.messages[0].spans.marker.start]
                    .trim()
                    .to_string(),
                messages,
            )
        };
        for (text, expanded) in [
            (
                "<!-- @agent C:\\ @me b -->",
                "<!--\n@agent C:\\\\\n@me b|\n-->",
            ),
            ("<!-- C:\\ @agent q -->", "<!--\nC:\\\\\n@agent q|\n-->"),
            ("<!-- @agent C:\\\\ -->", "<!--\n@agent C:\\\\|\n-->"),
        ] {
            let once = toggled(text, 0);
            assert_eq!(once, expanded, "{text:?}");
            let once = once.replace('|', "");
            assert_eq!(read(&once).1.len(), read(text).1.len(), "{once:?}");
            // Compacting keeps the escape, expanding again adds none.
            let twice = apply_edits(&once, &toggle_shape(&once, 0).unwrap().edits);
            let thrice = apply_edits(&twice, &toggle_shape(&twice, 0).unwrap().edits);
            assert_eq!(thrice, once, "{twice:?}");
        }
        assert_eq!(read("<!--\n@agent C:\\\\\n-->").1, ["C:\\\\"]);
    }

    #[test]
    fn a_multiline_note_keeps_a_trailing_backslash() {
        let n = note(Syntax::Html, Shape::Multiline, "@me", "C:\\", None);
        assert_eq!(created("a", 1, 1, &n), "a <!--\n@me C:\\\\|\n-->");
        let n = note(Syntax::Html, Shape::Compact, "@me", "C:\\", None);
        assert_eq!(created("a", 1, 1, &n), "a <!-- @me C:\\| -->");
    }

    #[test]
    fn text_before_the_first_marker_stays_at_the_head() {
        let multiline = "<!--\npreface\n@agent q\n-->";
        let compact = "<!-- preface @agent q -->";
        assert_eq!(toggled(multiline, 0), compact);
        assert_eq!(toggled(compact, 0), "<!--\npreface\n@agent q|\n-->");
        // Indented like the messages, its own lines as written.
        assert_eq!(
            toggled("- a <!-- one\n  two @agent q -->", 4),
            "- a <!--\n  one\n  two\n  @agent q|\n  -->"
        );
        assert_eq!(
            toggled("{??\n\n  one\n  two\n\n  @agent q\n??}", 0),
            "{?? one\n  two @agent q ??}"
        );
        // A continuation between it and the first marker is a blank.
        assert_eq!(
            toggled("<!-- a \\\n b \\\n @agent q -->", 0),
            "<!--\na \\\n b\n@agent q|\n-->"
        );
        // So does an expansion that appends a message.
        let edit = expand(compact, 0, Some(("@me", None))).unwrap();
        assert_eq!(shown(compact, &edit), "<!--\npreface\n@agent q\n@me |\n-->");
    }

    #[test]
    fn a_marker_glued_to_the_opener_stays_text() {
        // `<!--@me x` is no message: written after a blank, it would become
        // one, so it is escaped as a marker in a body is.
        for (text, expected) in [
            ("<!--@me x @agent q -->", "<!--\n\\@me x\n@agent q|\n-->"),
            (
                "{??@agent%1VB66I1A x @me a ??}",
                "{??\n\\@agent%1VB66I1A x\n@me a|\n??}",
            ),
            ("<!--@mention @me a -->", "<!--\n@mention\n@me a|\n-->"),
        ] {
            assert_eq!(toggled(text, 0), expected);
        }
    }

    #[test]
    fn a_marker_glued_to_the_closer_toggles_as_the_empty_message_it_is() {
        let text = "<!-- @agent q @me-->";
        let expanded = toggled(text, 0);
        assert_eq!(expanded, "<!--\n@agent q\n@me |\n-->");
        assert_eq!(
            toggled("<!--\n@agent q\n@me\n-->", 0),
            "<!-- @agent q @me  -->"
        );
    }

    #[test]
    fn toggling_keeps_the_leading_text_and_what_it_holds() {
        for eol in ["\n", "\r\n", "\r"] {
            for text in [
                "<!--|preface|@agent q|@me a|-->",
                "<!-- see {>> x <<} \\@me y|@agent%1VB66I1A q -->",
                "<!--|ref: a.md:1;|  b.md:2-3|@agent q|-->",
                "<!--|ref%1VB66I1A: a.md:1 @agent q|-->",
                "<!--|see ref: a.md:1|and ref: b.md:2|@agent q ref: c.md:3|-->",
                "{??|  pre \\|  face|  @ |??}",
                "<!--@me glued @agent q -->",
            ] {
                let text = text.replace('|', eol);
                let read = |t: &str| {
                    let items = collect_annotations(t);
                    assert_eq!(items.len(), 1, "{t:?}");
                    assert_eq!(items[0].kind, Kind::Conversation, "{t:?}");
                    assert_eq!((items[0].start, items[0].end), (0, t.len()), "{t:?}");
                    let c = layout::conversation_at(t, 0).unwrap();
                    let head = &t[c.open.end..c.messages[0].spans.marker.start];
                    let messages: Vec<_> = crate::review::messages(t)
                        .into_iter()
                        .map(|m| (m.marker, m.body, m.timestamp))
                        .collect();
                    let refs: Vec<_> = crate::refs::collect_references(t)
                        .into_iter()
                        .map(|r| {
                            let targets: Vec<_> = r
                                .targets
                                .into_iter()
                                .map(|t| (t.raw, t.line_range, t.unparsed))
                                .collect();
                            (r.timestamp, targets)
                        })
                        .collect();
                    (
                        head.split(|c: char| c.is_whitespace() || c == '\\')
                            .filter(|w| !w.is_empty())
                            .map(str::to_string)
                            .collect::<Vec<_>>(),
                        messages,
                        refs,
                        c.status,
                        crate::ids::assign_stable_ids("a.md", &items),
                    )
                };
                let mut now = text.clone();
                for _ in 0..3 {
                    now = apply_edits(&now, &toggle_shape(&now, 0).unwrap().edits);
                    assert_eq!(read(&now), read(&text), "{text:?} -> {now:?}");
                }
            }
        }
    }
}
