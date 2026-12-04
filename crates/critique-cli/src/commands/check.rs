//! `check [file...] [--json] [--strict]`: review-syntax diagnostics.

use crate::args::{Result, err};
use crate::commands::list::slash;
use crate::ctx::Ctx;
use crate::files;
use crate::subargs::{self, Spec};
use critique_core::check::{self, Severity};
use serde_json::{Value, json};

const SPEC: Spec = Spec {
    flags: &["--json", "--strict"],
    values: &[],
};

/// A diagnostic located in a file.
pub struct Located {
    /// File as given.
    pub file: String,
    /// 1-based line and column of the start.
    pub start: (usize, usize),
    /// 1-based line and column of the end.
    pub end: (usize, usize),
    /// The diagnostic.
    pub diagnostic: check::Diagnostic,
}

impl Located {
    /// `file:line:col severity code message`
    pub fn line(&self) -> String {
        let d = &self.diagnostic;
        format!(
            "{}:{}:{} {} {} {}",
            slash(&self.file),
            self.start.0,
            self.start.1,
            d.severity.as_str(),
            d.code,
            d.message
        )
    }
}

/// Diagnostics of `text` (the content of `file`).
pub fn locate(file: &str, text: &str) -> Vec<Located> {
    check::diagnostics(text)
        .into_iter()
        .map(|diagnostic| Located {
            file: file.to_string(),
            start: check::position(text, diagnostic.start),
            end: check::position(text, diagnostic.end),
            diagnostic,
        })
        .collect()
}

fn to_json(l: &Located) -> Value {
    let d = &l.diagnostic;
    json!({
        "file": slash(&l.file),
        "line": l.start.0,
        "column": l.start.1,
        "endLine": l.end.0,
        "endColumn": l.end.1,
        "severity": d.severity.as_str(),
        "code": d.code,
        "message": d.message,
    })
}

/// Runs `check`.
pub fn run(ctx: &mut Ctx<'_>, rest: &[String]) -> Result<()> {
    let parsed = subargs::parse(rest, &SPEC)?;
    // Same guard as `list`: checking nothing must not read as "check ok".
    if parsed.positional.is_empty() && !files::inside_work_tree(ctx) && !ctx.has_session() {
        return err(format!(
            "{} requires at least one Markdown file, an active agent session, or a Git worktree.",
            ctx.program()
        ));
    }
    let rules = files::read_rules(ctx);
    let resolved = files::resolve_review_files(ctx, &parsed.positional, &rules)?;
    let file_list = files::filter_implicit_ignored(ctx, resolved, &rules, &parsed.positional);
    let mut found = Vec::new();
    for file in &file_list {
        if ctx.host.exists(file) {
            found.extend(locate(file, &ctx.read_file(file)?));
        }
    }
    if parsed.flag("json") {
        let body =
            serde_json::to_string_pretty(&json!(found.iter().map(to_json).collect::<Vec<_>>()))
                .unwrap_or_default()
                .replace('\n', "\n  ");
        ctx.print(&format!(
            "{{\n  \"version\": 1,\n  \"diagnostics\": {body}\n}}\n"
        ));
    } else if found.is_empty() {
        ctx.print("check ok\n");
    } else {
        let text: String = found.iter().map(|l| format!("{}\n", l.line())).collect();
        ctx.print(&text);
    }
    // Decided 2026-12-02 (E6): errors fail, warnings only with --strict.
    let strict = parsed.flag("strict");
    if found
        .iter()
        .any(|l| l.diagnostic.severity == Severity::Error || strict)
    {
        return err("check failed");
    }
    Ok(())
}
