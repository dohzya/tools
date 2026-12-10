//! Review-syntax diagnostics (`critique check`, decided 2026-12-02: E3, E5,
//! E6). Found by the same left-to-right block pass as the scanner, never
//! fatal to it: the scan reads the text the same way whatever is reported.

use crate::escape;
use crate::refs;
use crate::scan::{self, Syntax};
use crate::timestamp::parse_review_timestamp;

/// How bad a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// The text does not mean what it seems (fails `check`).
    Error,
    /// Abnormal but readable (fails `check --strict`).
    Warning,
}

impl Severity {
    /// Name in outputs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

/// One finding, located by byte offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// First byte.
    pub start: usize,
    /// Byte after the last one.
    pub end: usize,
    /// Severity.
    pub severity: Severity,
    /// Stable code.
    pub code: &'static str,
    /// Human message.
    pub message: String,
}

fn diagnostic(
    start: usize,
    end: usize,
    severity: Severity,
    code: &'static str,
    message: String,
) -> Diagnostic {
    Diagnostic {
        start,
        end,
        severity,
        code,
        message,
    }
}

/// Diagnostics of `text`, in document order.
pub fn diagnostics(text: &str) -> Vec<Diagnostic> {
    // Code outside blocks is no review syntax: blocks and stray delimiters
    // are found on the text without it (same offsets).
    let (masked, unclosed_fences) = crate::code::mask_with_unclosed(text);
    let pass = scan::block_pass(&masked, |_| true);
    let mut out = Vec::new();
    for &(at, syntax) in &pass.unclosed {
        let closing = if syntax == Syntax::Substitution {
            "`~>` then `~~}`".to_string()
        } else {
            format!("`{}`", syntax.closer())
        };
        out.push(diagnostic(
            at,
            at + syntax.opener().len(),
            Severity::Error,
            "unclosed-block",
            format!(
                "`{}` is never closed by {closing}: what follows is no review item",
                syntax.opener()
            ),
        ));
    }
    // The blocks are disjoint and in order: only the last one starting at or
    // before `start` can hold the range (a linear search made `check`
    // quadratic).
    let inside = |start: usize, end: usize| {
        let k = pass.blocks.partition_point(|&(a, _, _)| a <= start);
        k > 0 && end <= pass.blocks[k - 1].1
    };
    for d in escape::delimiters(&masked) {
        if !d.opener && d.run == 0 && !inside(d.start, d.end) {
            out.push(diagnostic(
                d.start,
                d.end,
                Severity::Warning,
                "dangling-closer",
                format!(
                    "`{}` closes no block; escape it as `{}` if it is text",
                    d.syntax.closer(),
                    escaped_form(d.syntax, false)
                ),
            ));
        }
    }
    for (a, e) in unclosed_fences {
        out.push(diagnostic(
            a,
            e,
            Severity::Warning,
            "unclosed-fence",
            "this code fence is never closed: the rest of the file is code, its review syntax is not read"
                .to_string(),
        ));
    }
    for &(a, e, syntax) in &pass.blocks {
        let from = a + syntax.opener().len();
        let content = &text[from..e - syntax.closer().len()];
        for d in escape::unbalanced(content, Some(syntax)) {
            let (token, pair) = if d.opener {
                (d.syntax.opener(), d.syntax.closer())
            } else {
                (d.syntax.closer(), d.syntax.opener())
            };
            out.push(diagnostic(
                from + d.start,
                from + d.end,
                Severity::Warning,
                "unbalanced-delimiter",
                format!(
                    "`{token}` has no matching `{pair}` in this `{}` block; escape it as `{}`",
                    syntax.opener(),
                    escaped_form(d.syntax, d.opener)
                ),
            ));
        }
        if syntax.holds_messages() {
            marker_diagnostics(&text[a..e], a, &mut out);
            glued_markers(text, from, e - syntax.closer().len(), syntax, &mut out);
        }
    }
    for (a, e) in scan::timestamp_spans_in(text, &masked) {
        if inside(a, e) && parse_review_timestamp(&text[a..e]).is_none() {
            out.push(diagnostic(
                a,
                e,
                Severity::Error,
                "invalid-timestamp",
                format!(
                    "`{}` has the shape of a timestamp but is no date",
                    &text[a..e]
                ),
            ));
        }
    }
    for reference in refs::collect_references_in(text, &masked) {
        for issue in refs::validate_snapshots(&reference) {
            out.push(diagnostic(
                reference.start,
                reference.end,
                Severity::Warning,
                issue.kind,
                format!("snapshot label {} is invalid", issue.label),
            ));
        }
        for (a, e, target) in refs::target_spans(&reference) {
            // Same rule as `ref check`: a review id needs no lines.
            if target.line_range.is_none() && target.review_id.is_none() {
                let message = target.unparsed.as_ref().map_or_else(
                    || "invalid target".to_string(),
                    |u| format!("invalid target: unexpected text \"{u}\""),
                );
                out.push(diagnostic(
                    a,
                    e,
                    Severity::Warning,
                    "invalid-target",
                    message,
                ));
            }
        }
    }
    out.sort_by_key(|d| (d.start, d.end));
    out
}

fn escaped_form(syntax: Syntax, opener: bool) -> String {
    let (token, head) = if opener {
        (syntax.opener(), 1)
    } else {
        (syntax.closer(), 2)
    };
    format!("{}\\{}", &token[..head], &token[head..])
}

/// End of the non-blank run starting at `at`.
fn word_end(raw: &str, at: usize) -> usize {
    raw[at..]
        .find(|c: char| c.is_whitespace())
        .map_or(raw.len(), |k| at + k)
}

/// Marker look-alikes of a message block (`raw` starts at `base`): the
/// former colon form, a `%` that is no timestamp, a timestamped bare `@`.
fn marker_diagnostics(raw: &str, base: usize, out: &mut Vec<Diagnostic>) {
    let b = raw.as_bytes();
    let close_start = raw.len() - Syntax::of_block(raw).map_or(0, |s| s.closer().len());
    for p in 1..b.len() {
        // A marker follows a blank (so `\@me` and `<!--@me` are text).
        if b[p] != b'@' || !scan::is_ws(b[p - 1]) {
            continue;
        }
        let Some(name) = ["@agent", "@me", "@"]
            .into_iter()
            .find(|n| raw[p..].starts_with(n) && matches!(b.get(p + n.len()), Some(b':' | b'%')))
        else {
            continue;
        };
        let after = p + name.len();
        let mut push = |end: usize, severity, code, message: String| {
            out.push(diagnostic(base + p, base + end, severity, code, message));
        };
        let colon = |end: usize| {
            format!(
                "`{}` is no marker any more (the colon form was removed); write `{name}` then a blank",
                &raw[p..end]
            )
        };
        if b[after] == b':' {
            push(
                after + 1,
                Severity::Warning,
                "colon-marker",
                colon(after + 1),
            );
            continue;
        }
        let at_blank = |e: usize| e == b.len() || scan::blank_at(raw, e);
        if let Some(e) = scan::timestamp_value(raw, after + 1, at_blank) {
            if name == "@" {
                push(
                    e,
                    Severity::Warning,
                    "bare-marker-timestamp",
                    "timestamped bare @ marker should be @me".to_string(),
                );
            }
        } else if let Some(e) = scan::timestamp_value(raw, after + 1, |e| b.get(e) == Some(&b':')) {
            push(e + 1, Severity::Warning, "colon-marker", colon(e + 1));
        } else if scan::timestamp_value(raw, after + 1, |e| e == close_start).is_some() {
            // Glued to the closer: reported as `glued-marker`.
        } else {
            let end = word_end(raw, after);
            push(
                end,
                Severity::Warning,
                "invalid-marker-timestamp",
                format!(
                    "`{}` is no marker: `%` must be followed by a timestamp then a blank",
                    &raw[p..end]
                ),
            );
        }
    }
}

/// End of a marker written at `at` in `content`: a name, then optionally
/// `%` and a timestamp, ending at `end_ok` (else no marker shape).
fn marker_shape(content: &str, at: usize, end_ok: impl Fn(usize) -> bool) -> Option<usize> {
    ["@agent", "@me", "@"].into_iter().find_map(|name| {
        let after = at + name.len();
        if !content[at..].starts_with(name) {
            return None;
        }
        if content.as_bytes().get(after) == Some(&b'%') {
            return scan::timestamp_value(content, after + 1, &end_ok);
        }
        end_ok(after).then_some(after)
    })
}

/// A marker glued to the opener (`<!--@me x`) or to the closer
/// (`q @me-->`) of a message block, which the marker rule reads as text
/// (decided 2026-12-03). `[from, to)` is the block content.
fn glued_markers(text: &str, from: usize, to: usize, syntax: Syntax, out: &mut Vec<Diagnostic>) {
    let content = &text[from..to];
    let b = content.as_bytes();
    let mut push = |a: usize, e: usize, glued: &str| {
        out.push(diagnostic(
            from + a,
            from + e,
            Severity::Warning,
            "glued-marker",
            format!(
                "`{}` is glued to `{glued}`, so it is text: put a blank between them",
                &content[a..e]
            ),
        ));
    };
    // After the opener: a marker followed by a blank, a colon or the closer.
    let opener_end = |e: usize| e == b.len() || scan::blank_at(content, e) || b[e] == b':';
    if let Some(e) = marker_shape(content, 0, opener_end) {
        let e = if b.get(e) == Some(&b':') { e + 1 } else { e };
        push(0, e, syntax.opener());
        return;
    }
    // Before the closer: the last word, after a blank, is a whole marker.
    let start = b.iter().rposition(|&c| scan::is_ws(c)).map_or(0, |k| k + 1);
    if start > 0 && marker_shape(content, start, |e| e == b.len()).is_some() {
        push(start, b.len(), syntax.closer());
    }
}

/// 1-based line and column (in Unicode scalar values) of `offset`.
pub fn position(text: &str, offset: usize) -> (usize, usize) {
    let line_start = text[..offset].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    (
        scan::line_of(text, offset),
        text[line_start..offset].chars().count() + 1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions;

    fn found(text: &str) -> Vec<(&'static str, Severity, &str)> {
        diagnostics(text)
            .into_iter()
            .map(|d| (d.code, d.severity, &text[d.start..d.end]))
            .collect()
    }

    use Severity::{Error, Warning};

    #[test]
    fn foreign_and_dangling_delimiters_warn() {
        assert_eq!(
            found("{?? <!-- ??} -->"),
            [
                ("unbalanced-delimiter", Warning, "<!--"),
                ("dangling-closer", Warning, "-->"),
            ]
        );
        assert_eq!(
            found("<!-- {++ x -->"),
            [("unbalanced-delimiter", Warning, "{++")]
        );
    }

    // Several blocks: a closer or a timestamp is looked up among them by
    // position (before the first, between two, at an edge, after the last).
    #[test]
    fn closers_and_timestamps_between_several_blocks() {
        let text = "--> {++ a ++} ++} <!-- @me x --> --> \
{-- %2026-02-30T00:00:00Z --} @me%2026-02-30T00:00:00Z \
{++%2026-02-30T00:00:00Z|b++}--}";
        assert_eq!(
            found(text),
            [
                ("dangling-closer", Warning, "-->"),
                ("dangling-closer", Warning, "++}"),
                ("dangling-closer", Warning, "-->"),
                ("invalid-timestamp", Error, "2026-02-30T00:00:00Z"),
                ("dangling-closer", Warning, "--}"),
            ]
        );
    }

    #[test]
    fn unclosed_openers_are_errors() {
        assert_eq!(
            found("a <!-- never closed"),
            [("unclosed-block", Error, "<!--")]
        );
        // Without `~>` the closer belongs to no block either.
        assert_eq!(
            found("{~~ a ~~}"),
            [
                ("unclosed-block", Error, "{~~"),
                ("dangling-closer", Warning, "~~}"),
            ]
        );
    }

    #[test]
    fn markers_and_timestamps() {
        assert_eq!(
            found("<!-- @me%2026-02-30T00:00:00Z x -->"),
            [("invalid-timestamp", Error, "2026-02-30T00:00:00Z")]
        );
        assert_eq!(
            found("{++%2026-02-30T00:00:00Z|x++}"),
            [("invalid-timestamp", Error, "2026-02-30T00:00:00Z")]
        );
        assert_eq!(
            found("<!-- @%1VB66I0Y x -->"),
            [("bare-marker-timestamp", Warning, "@%1VB66I0Y")]
        );
        assert_eq!(
            found("<!-- @agent: q\n@me%1VB66I0Y: a @: b -->"),
            [
                ("colon-marker", Warning, "@agent:"),
                ("colon-marker", Warning, "@me%1VB66I0Y:"),
                ("colon-marker", Warning, "@:"),
            ]
        );
        assert_eq!(
            found("{?? @me%1VB66I0Yx y ??}"),
            [("invalid-marker-timestamp", Warning, "@me%1VB66I0Yx")]
        );
    }

    #[test]
    fn a_marker_glued_to_a_delimiter_warns() {
        for (text, marker) in [
            ("<!--@me x -->", "@me"),
            ("{??@agent%1VB66I0Y q ??}", "@agent%1VB66I0Y"),
            ("<!--@ x -->", "@"),
            ("<!--@me: x -->", "@me:"),
            ("<!--@me-->", "@me"),
            ("<!-- @agent q @me-->", "@me"),
            ("{?? @agent q\n@me%1VB66I0Y??}", "@me%1VB66I0Y"),
        ] {
            assert_eq!(found(text), [("glued-marker", Warning, marker)], "{text:?}");
        }
    }

    #[test]
    fn what_only_looks_glued_is_silent() {
        for text in [
            "<!--@mention -->",
            "<!-- @agent mail me@me-->",
            "<!-- @agent q \\@me-->",
            "{++@me x++} {>>@me<<}",
            "<!--\\@me x -->",
        ] {
            assert_eq!(found(text), [], "{text:?}");
        }
    }

    #[test]
    fn ref_statement_syntax() {
        assert_eq!(
            found("<!-- ref: a.md:3 junk -->"),
            [("invalid-target", Warning, "a.md:3 junk")]
        );
    }

    #[test]
    fn what_is_normal_is_silent() {
        for text in [
            "<!-- @agent see {>> x <<} -->",
            "<!-- @agent a --\\> b <\\!-- c -->",
            "Prose @me: hi, 100%, x@me%2026-02-30T00:00:00Z, \\@me: y",
            "{++%1VB66I0Y|add++} <!-- @me%1VB66I0Y ok --> {?? \\@me: x ??}",
            "<!-- ref: a.md:3 -->",
            "<!-- @me%1VB66I0Y\\\nx\\\r\n@agent y -->",
        ] {
            assert_eq!(found(text), [], "{text:?}");
        }
    }

    #[test]
    fn code_outside_blocks_is_not_checked() {
        for text in [
            "Use `{++` to add.",
            "```mermaid\nA --> B\n```",
            "`<!-- ref: a.md:3 junk -->`",
            "`<!-- @me%2026-02-30T00:00:00Z x -->`",
            "`{?? @me: x ??}` and `<!--`",
        ] {
            assert_eq!(found(text), [], "{text:?}");
        }
    }

    #[test]
    fn a_fence_left_open_warns() {
        assert_eq!(
            found("a\n```mermaid\nA --> B\n<!-- @agent q -->"),
            [("unclosed-fence", Warning, "```mermaid")]
        );
        assert_eq!(
            found("  ~~~~\nx\n~~~\n"),
            [("unclosed-fence", Warning, "~~~~")]
        );
        for text in ["```\nx\n```", "~~~\n~~~", "<!-- @me x\n```\n-->", "```"] {
            let want: &[(&str, Severity, &str)] = if text == "```" {
                &[("unclosed-fence", Warning, "```")]
            } else {
                &[]
            };
            assert_eq!(found(text), want, "{text:?}");
        }
    }

    #[test]
    fn inside_a_block_backticks_are_text() {
        assert_eq!(
            found("<!-- @agent `-->` -->"),
            [("dangling-closer", Warning, "-->")]
        );
        assert_eq!(
            found("{?? @agent `<!--` ??}"),
            [("unbalanced-delimiter", Warning, "<!--")]
        );
    }

    #[test]
    fn a_reply_written_by_the_core_is_clean() {
        let bodies = [
            "a --> b",
            "x ??} <!-- y {++ z",
            "quoted {>> n <<} and --\\> kept",
            "{?? <!-- ??} -->",
        ];
        for raw in ["<!-- @agent q -->", "{?? @agent q ??}"] {
            for body in bodies {
                let text = actions::append_human_reply(raw, body);
                assert_eq!(found(&text), [], "{text:?}");
            }
        }
    }

    #[test]
    fn positions_count_scalar_values() {
        let text = "é\r\nab\rc";
        assert_eq!(position(text, 0), (1, 1));
        assert_eq!(position(text, 2), (1, 2));
        assert_eq!(position(text, 4), (2, 1));
        assert_eq!(position(text, 5), (2, 2));
        assert_eq!(position(text, 7), (3, 1));
    }
}
