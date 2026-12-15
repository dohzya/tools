//! Where the review items and the parts of each conversation are written in
//! a document, for editors that decorate them or move between them (byte
//! offsets, 1-based lines as `list` reports them).

use crate::scan::{self, Annotation, Kind, Marker, MessageSpans, Messages, Span, Status, Syntax};

/// One message of a conversation, in the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageLayout {
    /// Author marker.
    pub role: Marker,
    /// Line of the marker.
    pub line: usize,
    /// Start of the physical line holding the marker (before the opener
    /// when the marker sits on the opener's line).
    pub line_offset: usize,
    /// Message text as read (escapes resolved, continuations joined).
    pub body: String,
    /// Timestamp value after `%`.
    pub timestamp: Option<String>,
    /// Where its parts are written.
    pub spans: MessageSpans,
}

/// One conversation block, in the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationLayout {
    /// The whole block.
    pub span: Span,
    /// `<!-- -->` or `{?? ??}`.
    pub syntax: Syntax,
    /// State, from the last message.
    pub status: Status,
    /// First line.
    pub line_start: usize,
    /// Last line.
    pub line_end: usize,
    /// No line break once continuations are joined.
    pub inline: bool,
    /// The opener.
    pub open: Span,
    /// The closer.
    pub close: Span,
    /// What lies between the delimiters, without the blanks after the
    /// opener, a line holding only the opener, or a line holding only the
    /// closer.
    pub content: Span,
    /// Messages, in order.
    pub messages: Vec<MessageLayout>,
}

/// Start of the line holding `at`.
fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind(['\n', '\r']).map_or(0, |i| i + 1)
}

/// Content of a raw conversation block, relative to it.
fn content(raw: &str, open: usize, close: usize) -> Span {
    let b = raw.as_bytes();
    let mut start = open;
    while matches!(b[start], b' ' | b'\t') {
        start += 1;
    }
    if matches!(b[start], b'\n' | b'\r') {
        // A line holding only the opener: the content starts on the next one.
        start += if raw[start..].starts_with("\r\n") {
            2
        } else {
            1
        };
    } else {
        // Inline padding, a continuation being one more blank (E8).
        while start < close && scan::blank_at(raw, start) {
            start += 1;
        }
    }
    let close_line = line_start(raw, close);
    let end = if close_line > open && raw[close_line..close].trim_matches([' ', '\t']).is_empty() {
        close_line
    } else {
        close
    };
    Span {
        start: start.min(end),
        end,
    }
}

/// A review item, as `list` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotationLayout {
    /// The whole item.
    pub span: Span,
    /// Kind.
    pub kind: Kind,
    /// First line.
    pub line_start: usize,
    /// Last line.
    pub line_end: usize,
    /// State of a conversation, from its last message; `None` for other
    /// kinds.
    pub status: Option<Status>,
}

/// What [`layout`] lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutOptions {
    /// The conversations, with their messages.
    pub conversations: bool,
    /// Every review item, conversations included.
    pub annotations: bool,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            conversations: true,
            annotations: true,
        }
    }
}

/// The selected parts of a document; `None` when not asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Conversations, in order.
    pub conversations: Option<Vec<ConversationLayout>>,
    /// Review items, in order.
    pub annotations: Option<Vec<AnnotationLayout>>,
}

/// The review items of `text` (the items of `list`, code holds none) and
/// its conversations, as `options` selects, from one scan.
pub fn layout(text: &str, options: LayoutOptions) -> Layout {
    let items = if options.conversations || options.annotations {
        scan::collect_read(text)
    } else {
        Vec::new()
    };
    Layout {
        conversations: options.conversations.then(|| {
            items
                .iter()
                .filter_map(|(a, m)| Some(conversation(text, a, m.as_ref()?)))
                .collect()
        }),
        annotations: options.annotations.then(|| {
            items
                .iter()
                .map(|(a, m)| AnnotationLayout {
                    span: Span {
                        start: a.start,
                        end: a.end,
                    },
                    kind: a.kind,
                    line_start: a.line_start,
                    line_end: a.line_end,
                    status: m.as_ref().map(|m| scan::status_of(&m.lines)),
                })
                .collect()
        }),
    }
}

/// The conversation of `text` holding byte offset `at` (its end included),
/// as the editor commands act on it; at a boundary shared by two
/// conversations, the one starting at `at`. Lays out that one only.
pub fn conversation_at(text: &str, at: usize) -> Option<ConversationLayout> {
    let items = scan::collect_read(text);
    let (a, m) = items
        .iter()
        .filter(|(a, _)| a.start <= at && at <= a.end)
        .filter_map(|(a, m)| Some((a, m.as_ref()?)))
        .next_back()?;
    Some(conversation(text, a, m))
}

/// The ranges an editor colours in the review items of a document, by what
/// they show (the style is the editor's).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decorations {
    /// Content of the open conversations (non-empty only, as all four).
    pub open: Vec<Span>,
    /// Content of the WIP conversations.
    pub wip: Vec<Span>,
    /// Content of the handled conversations.
    pub handled: Vec<Span>,
    /// Content of the resolved conversations.
    pub resolved: Vec<Span>,
    /// Openers and closers.
    pub delimiters: Vec<Span>,
    /// `@agent` markers, without their `%timestamp`.
    pub agent: Vec<Span>,
    /// `@me` markers, without their `%timestamp`.
    pub me: Vec<Span>,
    /// `@` markers, without their `%timestamp`.
    pub quick: Vec<Span>,
    /// The `%timestamp` of the markers and of the annotations (`{++%ts|`,
    /// without the `|`), in document order.
    pub stamps: Vec<Span>,
    /// The `ok` that resolves a conversation.
    pub oks: Vec<Span>,
    /// Start of each conversation.
    pub starts: Vec<usize>,
}

/// [`Decorations`] of `text`: the spans of its [`layout`] and the metadata
/// timestamps of its annotations, read from the scan without building the
/// layout (no message text, no line numbers).
pub fn decorations(text: &str) -> Decorations {
    let mut d = Decorations::default();
    for (a, m) in scan::collect_read(text) {
        // The `%value` right after the 3-byte opener of an annotation.
        if let Some(ts) = &a.timestamp {
            let start = a.start + 3;
            d.stamps.push(Span {
                start,
                end: start + 1 + ts.len(),
            });
        }
        let Some(m) = m else { continue };
        let f = frame(&a);
        if f.content.start < f.content.end {
            match scan::status_of(&m.lines) {
                Status::Open => &mut d.open,
                Status::Wip => &mut d.wip,
                Status::Handled => &mut d.handled,
                Status::Resolved => &mut d.resolved,
            }
            .push(f.content);
        }
        d.delimiters.extend([f.open, f.close]);
        d.starts.push(a.start);
        for l in &m.lines {
            let spans = l.spans.shifted(a.start);
            match l.marker {
                Marker::Agent => &mut d.agent,
                Marker::Me => &mut d.me,
                Marker::Quick => &mut d.quick,
            }
            .push(spans.role);
            d.stamps.extend(spans.stamp);
            d.oks.extend(spans.ok);
        }
    }
    d
}

/// Syntax, opener, closer and content of a conversation, in the document.
struct Frame {
    syntax: Syntax,
    open: Span,
    close: Span,
    content: Span,
}

fn frame(a: &Annotation) -> Frame {
    let raw = a.raw.as_str();
    let syntax = Syntax::of_block(raw).unwrap_or(Syntax::Html);
    let open = syntax.opener().len();
    let close = scan::conversation_close_start(raw);
    Frame {
        syntax,
        open: Span {
            start: a.start,
            end: a.start + open,
        },
        close: Span {
            start: a.start + close,
            end: a.start + close + syntax.closer().len(),
        },
        content: content(raw, open, close).shifted(a.start),
    }
}

fn conversation(text: &str, a: &Annotation, m: &Messages) -> ConversationLayout {
    let raw = a.raw.as_str();
    let f = frame(a);
    let messages = m
        .lines
        .iter()
        .map(|l| MessageLayout {
            role: l.marker,
            // Counted in the block: the whole text would be read again per
            // message.
            line: a.line_start + scan::line_of(raw, l.marker_start) - 1,
            line_offset: line_start(text, a.start + l.marker_start),
            body: l.body.clone(),
            timestamp: l.timestamp.clone(),
            spans: l.spans.shifted(a.start),
        })
        .collect();
    ConversationLayout {
        span: Span {
            start: a.start,
            end: a.end,
        },
        syntax: f.syntax,
        status: scan::status_of(&m.lines),
        line_start: a.line_start,
        line_end: a.line_end,
        inline: m.inline,
        open: f.open,
        close: f.close,
        content: f.content,
        messages,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, s: Span) -> &str {
        &text[s.start..s.end]
    }

    const CONVERSATIONS: LayoutOptions = LayoutOptions {
        conversations: true,
        annotations: false,
    };

    fn conversations(text: &str) -> Vec<ConversationLayout> {
        layout(text, CONVERSATIONS).conversations.unwrap()
    }

    fn only(text: &str) -> ConversationLayout {
        let mut all = conversations(text);
        assert_eq!(all.len(), 1, "{text:?}");
        all.remove(0)
    }

    // Extension test "conversation content decorations exclude marker-only
    // delimiter lines", plus the CRLF and CR endings.
    #[test]
    fn content_skips_a_marker_only_opener_line_and_a_blank_closer_line() {
        for eol in ["\n", "\r\n", "\r"] {
            let text = format!("foo {{==bar==}}{{??{eol}@me note{eol}??}} baz");
            assert_eq!(
                at(&text, only(&text).content),
                format!("@me note{eol}"),
                "{text:?}"
            );
            let text = format!("<!-- \t{eol}  @agent q{eol}  @me a{eol}  -->");
            assert_eq!(
                at(&text, only(&text).content),
                format!("  @agent q{eol}  @me a{eol}")
            );
        }
    }

    // Extension test "compact conversation decorations exclude markers
    // after highlighted selections".
    #[test]
    fn content_of_an_inline_block_starts_after_the_opener_blanks() {
        for text in [
            "foo {==bar==}<!-- @me note --> baz",
            "foo {==bar==}{?? @me note ??} baz",
        ] {
            assert_eq!(at(text, only(text).content), "@me note ");
        }
        // A continuation after the opener is one more blank (E8).
        for eol in ["\n", "\r\n", "\r"] {
            let text = format!("<!-- \\{eol}  @me note -->");
            assert_eq!(at(&text, only(&text).content), "@me note ");
        }
        // Text before the closer on its line stays in the content.
        let text = "<!--\n@agent q\n@me a -->";
        assert_eq!(at(text, only(text).content), "@agent q\n@me a ");
    }

    // Extension test "marker decorations target only review delimiters".
    #[test]
    fn open_and_close_spans_are_the_delimiters() {
        for (text, open, close, syntax) in [
            (
                "foo {==bar==}<!-- @me note --> baz",
                "<!--",
                "-->",
                Syntax::Html,
            ),
            (
                "- Bla {??\n  @agent note\n  ??}",
                "{??",
                "??}",
                Syntax::Discussion,
            ),
        ] {
            let c = only(text);
            assert_eq!((at(text, c.open), at(text, c.close)), (open, close));
            assert_eq!(c.syntax, syntax);
            assert_eq!((c.span.start, c.span.end), (c.open.start, c.close.end));
        }
    }

    // Extension test "role decorations only cover role markers in multiline
    // and compact list conversations".
    #[test]
    fn message_markers_in_list_conversations() {
        use Marker::{Agent, Me, Quick};
        for (text, expected) in [
            (
                "- Bla <!--\n  @agent Bla\n  @ Bla\n  -->",
                vec![("@agent", Agent), ("@", Quick)],
            ),
            ("- Bla <!-- @agent Bla -->", vec![("@agent", Agent)]),
            (
                "- Bla {??\n  @agent Bla\n  @me Bla\n  ??}",
                vec![("@agent", Agent), ("@me", Me)],
            ),
            ("- Bla {?? @agent Bla ??}", vec![("@agent", Agent)]),
            (
                "- Bla {?? @agent Bla @me Bla ??}",
                vec![("@agent", Agent), ("@me", Me)],
            ),
        ] {
            let got: Vec<_> = only(text)
                .messages
                .iter()
                .map(|m| (at(text, m.spans.marker), m.role))
                .collect();
            assert_eq!(got, expected, "{text:?}");
        }
    }

    // Extension test "ok decorations only cover the ok that resolves the
    // conversation".
    #[test]
    fn ok_spans_in_the_document() {
        for (text, expected) in [
            (
                "<!--\n@ ok\n@me ok\n@me OK\n@me not ok\n@agent ok\n-->",
                vec![],
            ),
            ("<!--\n@agent q\n@me ok\n@agent r\n@me OK\n-->", vec!["OK"]),
            ("{?? @agent note @ ok ??}", vec!["ok"]),
        ] {
            let got: Vec<_> = only(text)
                .messages
                .iter()
                .filter_map(|m| m.spans.ok.map(|s| at(text, s)))
                .collect();
            assert_eq!(got, expected, "{text:?}");
        }
    }

    // Extension tests "classifies conversation statuses in extension code"
    // and "moves between pending conversations".
    #[test]
    fn statuses() {
        let text = [
            "intro",
            "<!-- @agent open -->",
            "<!-- @agent handled @me answer -->",
            "<!-- @agent wip @me -->",
            "<!-- @agent quick wip @ -->",
            "<!-- @agent resolved @me ok -->",
            "",
        ]
        .join("\n");
        let got: Vec<_> = conversations(&text).iter().map(|c| c.status).collect();
        assert_eq!(
            got,
            [
                Status::Open,
                Status::Handled,
                Status::Wip,
                Status::Wip,
                Status::Resolved
            ]
        );
    }

    // Extension test "brace-percent blocks are not treated as review
    // conversations", plus what only the core reads (D11, D13, code).
    #[test]
    fn blocks_that_are_not_conversations() {
        for text in [
            "{%% @agent note %%}",
            "<!-- plain -->",
            "{?? plain ??}",
            "<!--@mention x -->",
            "<!-- \\@me x -->",
            "{++ <!-- @me x --> ++}",
            "`<!-- @me x -->`",
            "```\n<!-- @me x -->\n```\n",
        ] {
            assert!(conversations(text).is_empty(), "{text:?}");
        }
        let text = "<!-- @agent q \\@me x -->";
        assert_eq!(only(text).messages.len(), 1);
    }

    #[test]
    fn inline_means_no_line_break_once_continuations_are_joined() {
        for eol in ["\n", "\r\n", "\r"] {
            for (text, inline) in [
                ("<!-- @agent q -->".to_string(), true),
                (format!("<!-- @agent q \\{eol}  @me a -->"), true),
                (format!("<!--{eol}@agent q{eol}-->"), false),
                (format!("<!-- @agent q{eol}@me a -->"), false),
            ] {
                assert_eq!(only(&text).inline, inline, "{text:?}");
            }
        }
    }

    #[test]
    fn messages_carry_document_offsets_and_their_line_start() {
        for eol in ["\n", "\r\n", "\r"] {
            let text =
                format!("intro{eol}- item <!-- @agent%1VB66I0Y q{eol}  @me a --\\> b{eol}  -->");
            let c = only(&text);
            let item = text.find("- item").unwrap();
            let me = text.find("@me").unwrap();
            let second = text.find("  @me").unwrap();
            let got: Vec<_> = c
                .messages
                .iter()
                .map(|m| {
                    (
                        m.line_offset,
                        at(&text, m.spans.indent),
                        at(&text, m.spans.marker),
                        m.spans.timestamp.map(|s| at(&text, s)),
                        at(&text, m.spans.body),
                        m.body.as_str(),
                        m.timestamp.as_deref(),
                    )
                })
                .collect();
            assert_eq!(
                got,
                vec![
                    (
                        item,
                        "",
                        "@agent%1VB66I0Y",
                        Some("1VB66I0Y"),
                        "q",
                        "q",
                        Some("1VB66I0Y")
                    ),
                    (second, "  ", "@me", None, "a --\\> b", "a --> b", None),
                ],
                "{text:?}"
            );
            assert_eq!(c.messages[1].spans.marker.start, me);
        }
    }

    #[test]
    fn lines_are_one_based_like_list() {
        for eol in ["\n", "\r\n", "\r"] {
            let text = format!(
                "intro{eol}{eol}<!--{eol}@agent q{eol}@me a \\{eol} b{eol}-->{eol}x <!-- @agent r --> y{eol}"
            );
            let got: Vec<_> = conversations(&text)
                .iter()
                .map(|c| {
                    let lines: Vec<_> = c.messages.iter().map(|m| m.line).collect();
                    (c.line_start, c.line_end, lines)
                })
                .collect();
            assert_eq!(got, vec![(3, 7, vec![4, 5]), (8, 8, vec![8])], "{text:?}");
            let expected: Vec<_> = scan::collect_annotations(&text)
                .iter()
                .map(|a| (a.line_start, a.line_end))
                .collect();
            let got: Vec<_> = conversations(&text)
                .iter()
                .map(|c| (c.line_start, c.line_end))
                .collect();
            assert_eq!(got, expected);
        }
    }

    // Navigation moves between every item `list` reports, conversations
    // included (D13).
    #[test]
    fn annotations_are_the_items_of_list() {
        let text = "a {++%1VB66I0Y|add++}\n<!--\n@agent see {>> inner <<}\n-->\n`{>> code <<}` {?? plain ??}\n";
        let got: Vec<_> = layout(
            text,
            LayoutOptions {
                conversations: false,
                annotations: true,
            },
        )
        .annotations
        .unwrap()
        .iter()
        .map(|a| (at(text, a.span), a.kind, a.line_start, a.line_end))
        .collect();
        assert_eq!(
            got,
            vec![
                ("{++%1VB66I0Y|add++}", Kind::Addition, 1, 1),
                (
                    "<!--\n@agent see {>> inner <<}\n-->",
                    Kind::Conversation,
                    2,
                    4
                ),
                ("{?? plain ??}", Kind::Discussion, 5, 5),
            ]
        );
    }

    #[test]
    fn conversation_items_carry_their_state() {
        let text = "{++a++} <!-- @agent q --> {?? plain ??} {?? @agent q @me ok ??}";
        let got: Vec<_> = layout(
            text,
            LayoutOptions {
                conversations: false,
                annotations: true,
            },
        )
        .annotations
        .unwrap()
        .iter()
        .map(|a| (a.kind, a.status))
        .collect();
        assert_eq!(
            got,
            vec![
                (Kind::Addition, None),
                (Kind::Conversation, Some(Status::Open)),
                (Kind::Discussion, None),
                (Kind::Conversation, Some(Status::Resolved)),
            ]
        );
    }

    // What the editor commands act on at the cursor.
    #[test]
    fn conversation_at_an_offset() {
        let text = "a <!-- @agent q --><!-- @agent r --> {++x++}<!-- @agent s --> b";
        let q = text.find("<!-- @agent q").unwrap();
        let r = text.find("<!-- @agent r").unwrap();
        let s = text.find("<!-- @agent s").unwrap();
        let found = |at| conversation_at(text, at).map(|c| c.span.start);
        assert_eq!(found(0), None);
        assert_eq!(found(q), Some(q));
        assert_eq!(found(q + 6), Some(q));
        // A boundary shared by two conversations: the one starting there.
        assert_eq!(found(r), Some(r));
        // The end is included.
        assert_eq!(found(r + "<!-- @agent r -->".len()), Some(r));
        assert_eq!(found(text.find("x++}").unwrap()), None);
        assert_eq!(found(s), Some(s));
        assert_eq!(found(text.len()), None);
        assert_eq!(
            conversation_at(text, r),
            Some(conversations(text)[1].clone())
        );
        // Only what the layout lists (D13, code).
        for text in [
            "<!--@mention x -->",
            "{++ <!-- @me x --> ++}",
            "`<!-- @me x -->`",
            "```\n<!-- @me x -->\n```\n",
            "{?? plain ??}",
        ] {
            assert_eq!(conversation_at(text, 6), None, "{text:?}");
        }
    }

    #[test]
    fn gap_is_the_blanks_between_marker_and_body() {
        for eol in ["\n", "\r\n", "\r"] {
            for (text, gaps) in [
                ("<!-- @agent q @me -->".to_string(), vec![" ", " "]),
                (
                    "<!-- @agent\tq @me%1VB66I0Y   -->".to_string(),
                    vec!["\t", "   "],
                ),
                (
                    format!("<!--{eol}@agent q{eol}@me  {eol}-->"),
                    vec![" ", "  "],
                ),
                ("<!-- @me @agent x -->".to_string(), vec![" ", " "]),
                (
                    format!("<!-- @agent \\{eol}  q -->"),
                    vec![&*format!(" \\{eol}  ")],
                ),
            ] {
                let got: Vec<_> = only(&text)
                    .messages
                    .iter()
                    .map(|m| at(&text, m.spans.gap).to_string())
                    .collect();
                assert_eq!(got, gaps, "{text:?}");
                for m in only(&text).messages {
                    assert_eq!(m.spans.gap.start, m.spans.marker.end, "{text:?}");
                    if m.spans.body.start < m.spans.body.end {
                        assert_eq!(m.spans.gap.end, m.spans.body.start, "{text:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn options_select_what_is_laid_out() {
        let text = "{>> c <<} <!-- @agent q -->";
        let both = layout(text, LayoutOptions::default());
        assert_eq!(both.conversations.map(|c| c.len()), Some(1));
        assert_eq!(both.annotations.map(|a| a.len()), Some(2));
        let none = layout(
            text,
            LayoutOptions {
                conversations: false,
                annotations: false,
            },
        );
        assert_eq!((none.conversations, none.annotations), (None, None));
        assert!(layout(text, CONVERSATIONS).annotations.is_none());
    }

    #[test]
    fn decorations_group_the_layout_spans_by_what_they_colour() {
        let text = "<!-- @agent%1VB66I0Y open -->\n{?? @agent q @me ??} x\n\
<!-- @agent q @me a -->\n<!--\n@agent q\n@ ok\n-->\n{>> not a conversation <<}\n";
        let d = decorations(text);
        let all = |spans: &[Span]| spans.iter().map(|&s| at(text, s)).collect::<Vec<_>>();
        assert_eq!(all(&d.open), ["@agent%1VB66I0Y open "]);
        assert_eq!(all(&d.wip), ["@agent q @me "]);
        assert_eq!(all(&d.handled), ["@agent q @me a "]);
        assert_eq!(all(&d.resolved), ["@agent q\n@ ok\n"]);
        assert_eq!(
            all(&d.delimiters),
            ["<!--", "-->", "{??", "??}", "<!--", "-->", "<!--", "-->"]
        );
        assert_eq!(all(&d.agent), ["@agent"; 4]);
        assert_eq!(all(&d.me), ["@me", "@me"]);
        assert_eq!(all(&d.quick), ["@"]);
        assert_eq!(all(&d.stamps), ["%1VB66I0Y"]);
        assert_eq!(all(&d.oks), ["ok"]);
        let starts: Vec<_> = conversations(text).iter().map(|c| c.span.start).collect();
        assert_eq!(d.starts, starts);
        assert_eq!(d.starts.len(), 4);
    }

    #[test]
    fn annotation_timestamps_are_stamps_too() {
        let text = "{++%1VB66I0Y|a++} {--b--}{>>%2026-01-01T00:00:00Z|c<<} <!-- @me%1VB66I1A x -->\n\
{~~%\u{ac1a}\u{b69a}\u{c500}\u{ac3c}|a~>b~~} {==\\%1VB66I0Y|d==} `{++%1VB66I0Y|code++}`\n\
<!-- @agent see {>>%1VB66I0Y|quoted<<} --> {?? %1VB66I0Y|no ??}";
        let d = decorations(text);
        let all: Vec<_> = d.stamps.iter().map(|&s| at(text, s)).collect();
        // In document order, the `|` left out; what is no metadata of an
        // item (escaped, in code, quoted in a conversation) is not dimmed.
        assert_eq!(
            all,
            [
                "%1VB66I0Y",
                "%2026-01-01T00:00:00Z",
                "%1VB66I1A",
                "%\u{ac1a}\u{b69a}\u{c500}\u{ac3c}",
            ]
        );
        assert_eq!(d.starts.len(), 2);
        assert_eq!(d.delimiters.len(), 4);
    }

    // `decorations` reads the scan directly: it must still regroup the
    // spans of `layout`.
    #[test]
    fn decorations_are_the_spans_of_the_layout() {
        let from_layout = |text: &str| {
            let mut d = Decorations::default();
            for c in conversations(text) {
                if c.content.start < c.content.end {
                    match c.status {
                        Status::Open => &mut d.open,
                        Status::Wip => &mut d.wip,
                        Status::Handled => &mut d.handled,
                        Status::Resolved => &mut d.resolved,
                    }
                    .push(c.content);
                }
                d.delimiters.extend([c.open, c.close]);
                d.starts.push(c.span.start);
                for m in c.messages {
                    match m.role {
                        Marker::Agent => &mut d.agent,
                        Marker::Me => &mut d.me,
                        Marker::Quick => &mut d.quick,
                    }
                    .push(m.spans.role);
                    d.stamps.extend(m.spans.stamp);
                    d.oks.extend(m.spans.ok);
                }
            }
            for a in scan::collect_annotations(text) {
                if let Some(ts) = a.timestamp {
                    let start = a.start + a.raw.find('%').unwrap();
                    d.stamps.push(Span {
                        start,
                        end: start + 1 + ts.len(),
                    });
                }
            }
            d.stamps.sort_by_key(|s| s.start);
            d
        };
        for eol in ["\n", "\r\n", "\r"] {
            let text = [
                "é <!-- @agent%1VB66I0Y q \\",
                "  @me a --\\> b -->",
                "{?? @agent q @me ??} {~~a~>b~~} {>> c <<}",
                "<!--",
                "  @agent q",
                "  @ ok",
                "  -->",
                "`<!-- @me code -->` <!-- ref: a.md -->",
                "{++ <!-- @me x --> ++} {++%1VB66I0Y|é++} {??\\",
                "@me%2026-06-16T17:35:35+02:00 ok ??}",
                "<!-- @me never closed",
            ]
            .join(eol);
            let d = decorations(&text);
            assert_eq!(d.starts.len(), 4, "{text:?}");
            assert_eq!(d, from_layout(&text), "{text:?}");
        }
    }
}
