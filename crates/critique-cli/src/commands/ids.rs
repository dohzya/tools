//! `ids list` / `ids purge`: inspect and clean the reference map.

use crate::args::{Result, err};
use crate::ctx::Ctx;
use crate::subargs::{self, Parsed, Spec};
use critique_core::refmap::{self, Entry, ReferenceMap};
use critique_core::review::{self, Filter};
use critique_core::timestamp::{ReviewTimestamp, format_for_display};
use serde::Serialize;

const LIST: Spec = Spec {
    flags: &["--json"],
    values: &[],
};
const PURGE: Spec = Spec {
    flags: &["--json", "--dry-run"],
    values: &["--older-than"],
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryView<'a> {
    id: &'a str,
    file: &'a str,
    line_start: i64,
    line_end: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    created_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    orphaned_at: Option<u64>,
}

fn view<'a>(id: &'a str, e: &'a Entry) -> EntryView<'a> {
    EntryView {
        id,
        file: &e.file,
        line_start: e.range.start_line,
        line_end: e.range.end_line,
        created_at: e.created_at,
        orphaned_at: e.orphaned_at,
    }
}

fn utc(unix_seconds: u64) -> String {
    format_for_display(ReviewTimestamp {
        unix_seconds,
        offset_minutes: 0,
    })
}

fn line(id: &str, e: &Entry) -> String {
    let mut out = format!(
        "{id} {}:{}-{}",
        e.file, e.range.start_line, e.range.end_line
    );
    if let Some(t) = e.created_at {
        out.push_str(&format!(" created {}", utc(t)));
    }
    if let Some(t) = e.orphaned_at {
        out.push_str(&format!(" orphaned {}", utc(t)));
    }
    out
}

fn json_text<T: Serialize>(value: &T) -> String {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    text
}

fn list(ctx: &mut Ctx<'_>, parsed: &Parsed) -> Result<()> {
    let map = ctx.read_map()?;
    let text = if parsed.flag("json") {
        #[derive(Serialize)]
        struct Out<'a> {
            version: u32,
            entries: Vec<EntryView<'a>>,
        }
        json_text(&Out {
            version: 1,
            entries: map.entries.0.iter().map(|(id, e)| view(id, e)).collect(),
        })
    } else if map.entries.0.is_empty() {
        "No reference-map entries.\n".to_string()
    } else {
        let lines: Vec<String> = map.entries.0.iter().map(|(id, e)| line(id, e)).collect();
        format!("{}\n", lines.join("\n"))
    };
    ctx.print(&text);
    Ok(())
}

/// The map after assigning ids over every existing file it names (map paths
/// resolved from the project root), so that entries no item adopts, or of
/// missing files, are marked orphaned.
fn refreshed(ctx: &Ctx<'_>, now: u64) -> Result<ReferenceMap> {
    let mut map = ctx.read_map()?;
    let mut files: Vec<String> = map.entries.0.iter().map(|(_, e)| e.file.clone()).collect();
    files.sort();
    files.dedup();
    for file in files {
        let path = ctx.resolve_map_path(&file);
        if !ctx.host.is_file(&path) {
            continue;
        }
        let text = ctx.read_file(&path)?;
        let items = review::collect_review_items(&text, false, Filter::All);
        let anns: Vec<_> = items.into_iter().map(|i| i.ann).collect();
        let assigned = refmap::assign_persistent_ids(&file, &text, &anns, &map, Some(now));
        if let Some(written) = assigned.write {
            map = written;
        }
    }
    refmap::mark_missing_files(
        &mut map,
        |f| ctx.host.is_file(&ctx.resolve_map_path(f)),
        now,
    );
    Ok(map)
}

fn purge(ctx: &mut Ctx<'_>, parsed: &Parsed) -> Result<()> {
    let older_than = match parsed.value("older-than") {
        Some(v) => crate::config::parse_days("--older-than", v)?,
        None => 0,
    };
    let dry_run = parsed.flag("dry-run");
    let now = ctx.now()?.unix_seconds;
    let before = ctx.read_map()?;
    let (map, purged) = refmap::purge_orphans(
        &refreshed(ctx, now)?,
        now,
        older_than.saturating_mul(refmap::DAY),
    );
    if !dry_run && map != before {
        ctx.write_map(&map)?;
    }
    if !dry_run && !purged.is_empty() && ctx.has_session() {
        let warning = "warning: a review session is active; its snapshot may name purged ids\n";
        let _ = ctx.errw.write_all(warning.as_bytes());
    }
    let text = if parsed.flag("json") {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Out<'a> {
            version: u32,
            dry_run: bool,
            purged: Vec<EntryView<'a>>,
        }
        json_text(&Out {
            version: 1,
            dry_run,
            purged: purged.iter().map(|(id, e)| view(id, e)).collect(),
        })
    } else {
        let n = purged.len();
        let mut lines = vec![format!(
            "{} {n} {}",
            if dry_run { "would purge" } else { "purged" },
            if n == 1 { "entry" } else { "entries" }
        )];
        lines.extend(purged.iter().map(|(id, e)| format!("- {}", line(id, e))));
        format!("{}\n", lines.join("\n"))
    };
    ctx.print(&text);
    Ok(())
}

/// `ids <sub>`; `false` when `sub` is unknown.
pub fn run(ctx: &mut Ctx<'_>, sub: &str, rest: &[String]) -> Result<bool> {
    type Handler = fn(&mut Ctx<'_>, &Parsed) -> Result<()>;
    let (spec, handler): (Spec, Handler) = match sub {
        "list" => (LIST, list),
        "purge" => (PURGE, purge),
        _ => return Ok(false),
    };
    let parsed = subargs::parse(rest, &spec)?;
    if !parsed.positional.is_empty() {
        return err(format!("ids {sub} takes no file arguments."));
    }
    handler(ctx, &parsed)?;
    Ok(true)
}
