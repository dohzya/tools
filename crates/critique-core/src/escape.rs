//! Escaped block delimiters (decided 2026-12-02, E1/E2/E4).
//!
//! A closer is escaped by backslashes before its last character (`--\>`,
//! `??\}`), an opener by backslashes after its first one (`<\!--`, `{\??`).
//! The escaped form is not the delimiter as text, so the scanner needs no
//! change, and HTML renderers keep the comment open too (`\-->` would end
//! it). Reading removes one backslash at that place; writing adds one, so
//! a body survives a write and a read unchanged.

use crate::scan::{self, Syntax};

/// A delimiter found in a text, possibly escaped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Delimiter {
    /// First byte.
    pub start: usize,
    /// Where the backslash run sits (and an escape goes).
    pub split: usize,
    /// Backslashes at `split` (0: the delimiter itself).
    pub run: usize,
    /// Byte after the last character.
    pub end: usize,
    /// Its block syntax.
    pub syntax: Syntax,
    /// Opener (else closer).
    pub opener: bool,
}

fn backslashes(b: &[u8], from: usize) -> usize {
    b[from.min(b.len())..]
        .iter()
        .take_while(|&&c| c == b'\\')
        .count()
}

/// `pattern` split after `head` bytes, with a backslash run at the split.
fn split_match(b: &[u8], at: usize, pattern: &str, head: usize) -> Option<(usize, usize, usize)> {
    let p = pattern.as_bytes();
    if !b[at..].starts_with(&p[..head]) {
        return None;
    }
    let split = at + head;
    let run = backslashes(b, split);
    b[split + run..]
        .starts_with(&p[head..])
        .then_some((split, run, split + run + p.len() - head))
}

/// Every opener and closer of `text`, escaped or not, in order.
pub(crate) fn delimiters(text: &str) -> Vec<Delimiter> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    for start in 0..b.len() {
        // The first bytes of the openers and closers: the others start none.
        if !matches!(b[start], b'<' | b'{' | b'-' | b'?' | b'+' | b'=' | b'~') {
            continue;
        }
        for syntax in Syntax::ALL {
            for (pattern, head, opener) in [(syntax.opener(), 1, true), (syntax.closer(), 2, false)]
            {
                if let Some((split, run, end)) = split_match(b, start, pattern, head) {
                    out.push(Delimiter {
                        start,
                        split,
                        run,
                        end,
                        syntax,
                        opener,
                    });
                }
            }
        }
    }
    out
}

/// Unescaped delimiters of `content` that no complete block of `content`
/// holds, ignoring the syntax `own` (the enclosing block's: its own
/// delimiters are handled apart). These are the delimiters that render or
/// scan differently than they read: `{?? <!-- ??}` hides text.
pub(crate) fn unbalanced(content: &str, own: Option<Syntax>) -> Vec<Delimiter> {
    let blocks = scan::find_blocks_with(content, |s| Some(s) != own);
    delimiters(content)
        .into_iter()
        .filter(|d| d.run == 0 && Some(d.syntax) != own)
        .filter(|d| !blocks.iter().any(|&(a, e, _)| a <= d.start && d.end <= e))
        .collect()
}

/// `text` with a backslash at each of `points`.
pub(crate) fn insert_at(text: &str, mut points: Vec<usize>) -> String {
    points.sort_unstable();
    points.dedup();
    let mut out = String::with_capacity(text.len() + points.len());
    let mut cursor = 0;
    for p in points {
        out.push_str(&text[cursor..p]);
        out.push('\\');
        cursor = p;
    }
    out.push_str(&text[cursor..]);
    out
}

/// `body` ready to be written inside a block of syntax `own`: its own
/// opener and closer, the foreign delimiters left unbalanced, every
/// already escaped delimiter and every odd backslash run before a line end
/// get one more backslash. Balanced quoted blocks
/// (`{>> x <<}`) stay as written.
pub fn escape_body(body: &str, own: Syntax) -> String {
    let unbalanced = unbalanced(body, Some(own));
    let points = delimiters(body)
        .into_iter()
        .filter(|d| d.run > 0 || d.syntax == own || unbalanced.contains(d))
        .map(|d| d.split)
        // A line of the body ending with an odd backslash run: see
        // [`before_line_end`].
        .chain((0..body.len()).filter_map(|i| scan::continuation_at(body, i).map(|_| i + 1)))
        .collect();
    insert_at(body, points)
}

/// `text` ready to be followed by a written line end: an odd run of
/// backslashes at its end gets one more, else the line end would make it a
/// continuation (E8) and its last backslash would read as a blank.
pub fn before_line_end(text: &str) -> String {
    let odd = text.ends_with('\\') && !scan::is_escaped_at(text, text.len() - 1);
    insert_at(text, if odd { vec![text.len()] } else { Vec::new() })
}

/// `text` as read: one backslash less in every escaped delimiter.
pub fn unescape(text: &str) -> String {
    // Every escaped delimiter holds a backslash.
    if !text.contains('\\') {
        return text.to_string();
    }
    let mut points: Vec<usize> = delimiters(text)
        .into_iter()
        .filter(|d| d.run > 0)
        .map(|d| d.split)
        .collect();
    points.sort_unstable();
    points.dedup();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for p in points {
        out.push_str(&text[cursor..p]);
        cursor = p + 1;
    }
    out.push_str(&text[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::collect_annotations;

    #[test]
    fn each_delimiter_has_its_escaped_form() {
        let cases = [
            (Syntax::Html, "a --> b <!-- c", "a --\\> b <\\!-- c"),
            (Syntax::Discussion, "a ??} b {?? c", "a ??\\} b {\\?? c"),
            (Syntax::Addition, "++} {++", "++\\} {\\++"),
            (Syntax::Deletion, "--} {--", "--\\} {\\--"),
            (Syntax::Highlight, "==} {==", "==\\} {\\=="),
            (Syntax::Comment, "<<} {>>", "<<\\} {\\>>"),
            (Syntax::Substitution, "~~} {~~", "~~\\} {\\~~"),
        ];
        for (own, body, escaped) in cases {
            assert_eq!(escape_body(body, own), escaped, "{own:?}");
            assert_eq!(unescape(escaped), body, "{own:?}");
        }
    }

    #[test]
    fn reading_removes_one_backslash_of_any_run() {
        assert_eq!(unescape("--\\>"), "-->");
        assert_eq!(unescape("--\\\\>"), "--\\>");
        assert_eq!(unescape("<\\\\\\!--"), "<\\\\!--");
        // Not a delimiter: kept.
        assert_eq!(unescape("C:\\foo \\@me -\\->"), "C:\\foo \\@me -\\->");
    }

    #[test]
    fn an_odd_backslash_run_before_a_line_end_gets_one_more() {
        // Else the line end would be a continuation (E8).
        for eol in ["\n", "\r\n", "\r"] {
            let body = format!("C:\\{eol}x\\\\{eol}y\\\\\\{eol}z\\");
            let written = escape_body(&body, Syntax::Html);
            assert_eq!(
                written,
                format!("C:\\\\{eol}x\\\\{eol}y\\\\\\\\{eol}z\\"),
                "{eol:?}"
            );
        }
        assert_eq!(before_line_end("C:\\"), "C:\\\\");
        assert_eq!(before_line_end("C:\\\\"), "C:\\\\");
        assert_eq!(before_line_end("C:"), "C:");
        assert_eq!(before_line_end(""), "");
    }

    #[test]
    fn writing_round_trips_and_keeps_balanced_quotes() {
        let bodies = [
            "plain",
            "x --> y",
            "x --\\> y",
            "x --\\\\> y",
            "x ==\\} y",
            "see {>> x <<} here",
            "see <!-- x --> here",
            "open {++ only",
            "{?? <!-- ??}",
            "{---}",
            "<!-->",
        ];
        for own in [Syntax::Html, Syntax::Discussion] {
            for body in bodies {
                let written = escape_body(body, own);
                assert_eq!(unescape(&written), body, "{own:?} {body:?}");
                let block = format!("{} @me {written} {}", own.opener(), own.closer());
                let text = format!("a {block} b");
                let items = collect_annotations(&text);
                assert_eq!(items.len(), 1, "{own:?} {body:?} -> {written:?}");
                assert_eq!((items[0].start, items[0].end), (2, 2 + block.len()));
            }
        }
        assert_eq!(
            escape_body("see {>> x <<} and {++ y", Syntax::Html),
            "see {>> x <<} and {\\++ y"
        );
        assert_eq!(escape_body("{?? <!-- ??}", Syntax::Html), "{?? <\\!-- ??}");
    }
}
