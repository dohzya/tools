//! Markdown code outside review blocks (decided 2026-12-03): fenced code
//! blocks and inline code spans hold no review syntax. Code is only looked
//! for outside review blocks: inside a block, backticks are plain text, as
//! renderers read an HTML comment whole.

use std::borrow::Cow;

use crate::scan::{self, Syntax};

/// Start of the line after the one holding `i` (or the text end).
fn next_line(b: &[u8], i: usize) -> usize {
    match b[i..].iter().position(|&c| matches!(c, b'\n' | b'\r')) {
        None => b.len(),
        Some(k) if b[i + k] == b'\r' && b.get(i + k + 1) == Some(&b'\n') => i + k + 2,
        Some(k) => i + k + 1,
    }
}

/// End of the line holding `i`, before its terminator.
fn line_end(b: &[u8], i: usize) -> usize {
    b[i..]
        .iter()
        .position(|&c| matches!(c, b'\n' | b'\r'))
        .map_or(b.len(), |k| i + k)
}

/// The fence run of the line starting at `i`: up to 3 spaces, then 3 or more
/// backticks or tildes (character, run start, run length).
fn fence_run(b: &[u8], i: usize) -> Option<(u8, usize, usize)> {
    let indent = b[i..].iter().take(4).take_while(|&&c| c == b' ').count();
    if indent > 3 {
        return None;
    }
    let at = i + indent;
    let c = *b.get(at).filter(|&&c| c == b'`' || c == b'~')?;
    let n = b[at..].iter().take_while(|&&x| x == c).count();
    (n >= 3).then_some((c, at, n))
}

/// A fence opening at the line start `i` (CommonMark: no backtick in the
/// info string of a backtick fence): character and run length.
fn fence_open(b: &[u8], i: usize) -> Option<(u8, usize)> {
    let (c, at, n) = fence_run(b, i)?;
    (c == b'~' || !b[at + n..line_end(b, at)].contains(&b'`')).then_some((c, n))
}

/// End of the fenced block opened on the line starting at `i`: the end of
/// its closing line (the same character, a run at least as long, then only
/// blanks), or `None` when no line closes it.
fn fence_end(b: &[u8], i: usize, c: u8, n: usize) -> Option<usize> {
    let mut line = next_line(b, i);
    while line < b.len() {
        let end = line_end(b, line);
        if let Some((k, at, m)) = fence_run(b, line)
            && k == c
            && m >= n
            && b[at + m..end].iter().all(|&x| x == b' ' || x == b'\t')
        {
            return Some(end);
        }
        line = next_line(b, line);
    }
    None
}

/// Whether the line starting at `i` holds only blanks.
fn blank_line(b: &[u8], i: usize) -> bool {
    b[i..line_end(b, i)]
        .iter()
        .all(|&x| x == b' ' || x == b'\t')
}

/// Whether the line starting at `i` opens an HTML comment after up to 3
/// spaces (a CommonMark HTML block, which ends a paragraph).
fn html_comment_line(b: &[u8], i: usize) -> bool {
    let indent = b[i..].iter().take(4).take_while(|&&c| c == b' ').count();
    indent <= 3 && b[i + indent..].starts_with(b"<!--")
}

/// End of the code span opened by the backtick run `[i, i + n)`: the next
/// run of exactly `n` backticks before a blank line, a fence line or a
/// line opening an HTML comment.
fn span_end(b: &[u8], i: usize, n: usize) -> Option<usize> {
    let mut k = i + n;
    while k < b.len() {
        match b[k] {
            b'`' => {
                let m = b[k..].iter().take_while(|&&x| x == b'`').count();
                if m == n {
                    return Some(k + m);
                }
                k += m;
            }
            b'\n' | b'\r' => {
                let line = next_line(b, k);
                if line == b.len()
                    || blank_line(b, line)
                    || fence_open(b, line).is_some()
                    || html_comment_line(b, line)
                {
                    return None;
                }
                k = line;
            }
            _ => k += 1,
        }
    }
    None
}

/// Byte ranges of the code of `text`, in order.
#[cfg(test)]
fn code_ranges(text: &str) -> Vec<(usize, usize)> {
    scan_code(text).ranges
}

struct CodeScan {
    ranges: Vec<(usize, usize)>,
    unclosed: Vec<(usize, usize)>,
}

/// Left to right, the first of a review block, a fence (at a line start)
/// and a code span wins.
fn scan_code(text: &str) -> CodeScan {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut unclosed = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let line_start = i == 0 || matches!(b[i - 1], b'\n' | b'\r');
        if line_start && let Some((c, n)) = fence_open(b, i) {
            let end = fence_end(b, i, c, n).unwrap_or_else(|| {
                let at = i + b[i..].iter().take_while(|&&x| x == b' ').count();
                unclosed.push((at, line_end(b, at)));
                b.len()
            });
            out.push((i, end));
            i = end;
            continue;
        }
        if let Some(s) = scan::opener_at(text, i, &|_: Syntax| true) {
            match scan::block_end(text, i, s) {
                Some(e) => i = e,
                None => i += 1,
            }
            continue;
        }
        if b[i] == b'`' {
            if scan::is_escaped_at(text, i) {
                i += 1;
                continue;
            }
            let n = b[i..].iter().take_while(|&&x| x == b'`').count();
            match span_end(b, i, n) {
                Some(e) => {
                    out.push((i, e));
                    i = e;
                }
                // CommonMark: an unmatched run is text, whole.
                None => i += n,
            }
            continue;
        }
        i += 1;
    }
    CodeScan {
        ranges: out,
        unclosed,
    }
}

/// `text` with every code byte but line ends replaced by a backtick: same
/// offsets and lines, no delimiter, marker or blank left in code, and a
/// character glued to code stays glued (a backtick is no blank, no word
/// character and no delimiter).
pub(crate) fn mask(text: &str) -> Cow<'_, str> {
    mask_with_unclosed(text).0
}

/// [`mask`], and the opening fence runs (from the first fence character to
/// the line end) of the fences no line closes: they run to the end of the
/// text.
pub(crate) fn mask_with_unclosed(text: &str) -> (Cow<'_, str>, Vec<(usize, usize)>) {
    let CodeScan { ranges, unclosed } = scan_code(text);
    if ranges.is_empty() {
        return (Cow::Borrowed(text), unclosed);
    }
    let mut bytes = text.as_bytes().to_vec();
    for (a, e) in ranges {
        for b in &mut bytes[a..e] {
            if !matches!(*b, b'\n' | b'\r') {
                *b = b'`';
            }
        }
    }
    // Whole UTF-8 sequences are replaced by ASCII: still valid.
    (
        Cow::Owned(String::from_utf8(bytes).unwrap_or_default()),
        unclosed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str) -> Vec<&str> {
        code_ranges(text)
            .into_iter()
            .map(|(a, e)| &text[a..e])
            .collect()
    }

    #[test]
    fn inline_spans_need_a_closing_run_of_the_same_length() {
        assert_eq!(code("Use `{++` to add."), ["`{++`"]);
        assert_eq!(code("a ``x ` y`` b `c`"), ["``x ` y``", "`c`"]);
        // No run of the same length: the backticks are text.
        assert_eq!(code("a `` b ` c"), Vec::<&str>::new());
        assert_eq!(code("```x`` y"), Vec::<&str>::new());
        // A span may cross a line end, not a blank line.
        assert_eq!(code("a `b\nc` d"), ["`b\nc`"]);
        assert_eq!(code("a `b\n\nc` d"), Vec::<&str>::new());
        assert_eq!(code("a `b\r\n \t\r\nc` d"), Vec::<&str>::new());
    }

    #[test]
    fn an_escaped_backtick_opens_nothing() {
        assert_eq!(code("\\`a` b"), Vec::<&str>::new());
        assert_eq!(code("\\``a` b"), ["`a`"]);
        // Backslashes are literal in code: they do not escape the closer.
        assert_eq!(code("`a\\` b"), ["`a\\`"]);
    }

    #[test]
    fn fences_run_to_a_closing_fence_or_the_end() {
        let text = "a\n```mermaid\nA --> B\n```\nb";
        assert_eq!(code(text), ["```mermaid\nA --> B\n```"]);
        assert_eq!(code("~~~~\nx\n~~~\n~~~~~ \ny"), ["~~~~\nx\n~~~\n~~~~~ "]);
        assert_eq!(code("  ```\n{++\n   ```"), ["  ```\n{++\n   ```"]);
        // A fence line with an info string does not close.
        assert_eq!(code("```\n```rust\nx"), ["```\n```rust\nx"]);
        // Unclosed: to the end of the file.
        assert_eq!(code("x\n```\n{++ y"), ["```\n{++ y"]);
        // A different character, a shorter run: no close.
        assert_eq!(code("````\n```\n~~~~\n````"), ["````\n```\n~~~~\n````"]);
        for eol in ["\r\n", "\r"] {
            let text = format!("a{eol}```{eol}-->{eol}```{eol}b");
            assert_eq!(code(&text), [format!("```{eol}-->{eol}```")]);
        }
    }

    #[test]
    fn what_is_no_fence() {
        // Four spaces: an indented code block, not handled (ambiguous with
        // list items); its backticks are then read as spans.
        assert_eq!(code("    ```\nx"), Vec::<&str>::new());
        // Not at a line start, or a backtick in the info string.
        assert_eq!(code("a ```\nx"), Vec::<&str>::new());
        assert_eq!(code("```a`\nb"), Vec::<&str>::new());
        assert_eq!(code("``\nx"), Vec::<&str>::new());
        // `~~~` in a backtick info string is fine.
        assert_eq!(code("```a~~~\nb"), ["```a~~~\nb"]);
    }

    #[test]
    fn a_fence_ends_a_span_search() {
        assert_eq!(code("a `b\n```\nc`\n```\nd"), ["```\nc`\n```"]);
    }

    #[test]
    fn an_html_comment_line_ends_a_span_search() {
        // CommonMark: a line starting an HTML block ends the paragraph.
        let text = "Use the ` key.\n<!-- @agent what about `x`? -->";
        assert_eq!(code(text), Vec::<&str>::new());
        assert_eq!(code("a ` b\n   <!-- c ` -->"), Vec::<&str>::new());
        // Not at a line start, or indented by 4: the span goes on.
        assert_eq!(code("a `b\nc <!-- d` e -->"), ["`b\nc <!-- d`"]);
        assert_eq!(code("a `b\n    <!-- d` e"), ["`b\n    <!-- d`"]);
    }

    #[test]
    fn review_blocks_hide_code() {
        // Inside a block backticks are text; the leftmost construct wins.
        assert_eq!(code("{++ `a ++} b `c`"), ["`c`"]);
        assert_eq!(code("`<!--` -->"), ["`<!--`"]);
        assert_eq!(code("<!-- @me x\n```\n-->\n```"), ["```"]);
        // An unclosed opener is skipped, code after it still counts.
        assert_eq!(code("{++ a `{??` b"), ["`{??`"]);
    }

    #[test]
    fn mask_keeps_offsets_and_line_ends() {
        let text = "é `<!-- é` x\n```\ny\r\n```";
        let masked = mask(text);
        assert_eq!(masked.len(), text.len());
        assert_eq!(masked, format!("é {} x\n```\n`\r\n```", "`".repeat(9)));
        assert!(matches!(mask("no code"), Cow::Borrowed(_)));
    }
}
