//! Where the parts of each conversation are written in a document, for
//! editors that decorate them or move between them (byte offsets).

use crate::scan::{self, Kind, Marker, MessageSpans, Span, Status, Syntax};

/// One message of a conversation, in the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageLayout {
    /// Author marker.
    pub role: Marker,
    /// Start of the physical line holding the marker (before the opener
    /// when the marker sits on the opener's line).
    pub line_start: usize,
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

/// Every conversation of `text`, in order: the items `list` reports as
/// conversations (code holds none).
pub fn conversation_layout(text: &str) -> Vec<ConversationLayout> {
    scan::collect_annotations(text)
        .into_iter()
        .filter(|a| a.kind == Kind::Conversation)
        .map(|a| {
            let raw = a.raw.as_str();
            let syntax = Syntax::of_block(raw).unwrap_or(Syntax::Html);
            let open = syntax.opener().len();
            let close = scan::conversation_close_start(raw);
            let lines = scan::review_lines(raw);
            let messages = lines
                .iter()
                .map(|l| MessageLayout {
                    role: l.marker,
                    line_start: line_start(text, a.start + l.marker_start),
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
                syntax,
                status: scan::status_of(&lines),
                inline: scan::is_inline(raw),
                open: Span {
                    start: a.start,
                    end: a.start + open,
                },
                close: Span {
                    start: a.start + close,
                    end: a.start + close + syntax.closer().len(),
                },
                content: content(raw, open, close).shifted(a.start),
                messages,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{Marker, Span, Status, Syntax};

    fn at(text: &str, s: Span) -> &str {
        &text[s.start..s.end]
    }

    fn only(text: &str) -> ConversationLayout {
        let mut all = conversation_layout(text);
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

    // Extension test "ok decorations only cover ok replies".
    #[test]
    fn ok_spans_in_the_document() {
        for (text, expected) in [
            (
                "<!--\n@ ok\n@me ok\n@me OK\n@me not ok\n@agent ok\n-->",
                vec!["ok", "ok", "OK"],
            ),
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
        let got: Vec<_> = conversation_layout(&text)
            .iter()
            .map(|c| c.status)
            .collect();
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
            "<!--@me x -->",
            "<!-- \\@me x -->",
            "{++ <!-- @me x --> ++}",
            "`<!-- @me x -->`",
            "```\n<!-- @me x -->\n```\n",
        ] {
            assert!(conversation_layout(text).is_empty(), "{text:?}");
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
                        m.line_start,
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
}
