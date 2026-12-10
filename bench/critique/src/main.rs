//! Native bench of critique-core / critique-wasm (as rlib) on synthetic docs.
//!
//! Usage: critique-bench [--write DIR] [SIZES...]
//! With --write, writes doc-N.md, doc-N-shifted.md and map-N.json (map of
//! doc-N) to DIR for the Node bench, then benches.

use critique_core::layout::{self, LayoutOptions};
use critique_core::refmap::{self, ReferenceMap};
use critique_core::review::{self, Filter};
use critique_core::scan;
use std::time::{Duration, Instant};

/// `n` conversations and `n` CriticMarkup annotations, mixed multiline /
/// inline, some timestamps, some refs, a heading every 10 items.
pub fn doc(n: usize) -> String {
    let mut s = String::from("# Synthetic review document\n\nIntro paragraph.\n\n");
    for i in 0..n {
        if i % 10 == 0 {
            s += &format!("## Section {i}\n\n");
        }
        s += &format!("Paragraph {i} explains a point about item {i} in some detail. ");
        match i % 5 {
            0 => s += &format!("Some {{++added text {i}++}} here.\n\n"),
            1 => s += &format!("Some {{--%2026-06-16T17:35:35+02:00|removed {i}--}} here.\n\n"),
            2 => s += &format!("Some {{~~old {i}~>new {i}~~}} here.\n\n"),
            3 => s += &format!("Some {{==highlight {i}==}}{{>> comment {i} <<}} here.\n\n"),
            _ => s += &format!("See <!-- ref: other.md:{} --> too.\n\n", i + 1),
        }
        match i % 4 {
            0 => {
                s += &format!(
                    "<!--\n@agent%2026-06-16T17:35:35+02:00 question {i} about the paragraph above?\n@me%2026-06-16T17:36:35+02:00 answer {i}, with more words\n@agent follow-up {i}\n-->\n\n"
                )
            }
            1 => s += &format!("Inline {{?? @me remark {i} @agent reply {i} ??}} end.\n\n"),
            2 => s += &format!("{{??\n@me%1WzvP91W first {i}\n@agent second {i}\n@me ok\n??}}\n\n"),
            _ => s += &format!("<!-- @me quick note {i} -->\n\n"),
        }
    }
    s
}

fn time<T>(reps: u32, mut f: impl FnMut() -> T) -> Duration {
    let mut best = Duration::MAX;
    for _ in 0..reps {
        let t = Instant::now();
        std::hint::black_box(f());
        best = best.min(t.elapsed());
    }
    best
}

fn ms(d: Duration) -> String {
    format!("{:.2}", d.as_secs_f64() * 1e3)
}

fn items_json(text: &str, map: Option<&str>) -> String {
    critique_wasm::review_items_json(
        "doc.md",
        text,
        map,
        "payload",
        80,
        Some(1_767_225_600),
        None,
    )
    .unwrap()
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut write: Option<String> = None;
    if args.first().map(String::as_str) == Some("--write") {
        args.remove(0);
        write = Some(args.remove(0));
    }
    let sizes: Vec<usize> = if args.is_empty() {
        vec![50, 500, 2000]
    } else {
        args.iter().map(|a| a.parse().unwrap()).collect()
    };
    println!(
        "n\tchars\titems\tcollect\tconvs\tids\tlayout_core\tlayout_json\tdecorations_json\tcheck\titems_nomap\titems_map\titems_shifted"
    );
    for n in sizes {
        let text = doc(n);
        let shifted = format!("Inserted line.\n{text}");
        let anns = scan::collect_annotations(&text);
        let reps = if n >= 2000 { 1 } else { 3 };
        let collect = time(reps, || scan::collect_annotations(&text));
        let convs = time(reps, || scan::collect_conversations(&text));
        let ids = time(reps, || {
            critique_core::ids::assign_stable_ids("doc.md", &anns)
        });
        let both = LayoutOptions {
            conversations: true,
            annotations: true,
        };
        let layout_core = time(reps, || layout::layout(&text, both));
        let layout_json = time(reps, || critique_wasm::layout_json(&text, both));
        let decorations_json = time(reps, || critique_wasm::decorations_json(&text));
        let check = time(reps, || critique_core::check::diagnostics(&text));
        let only = std::env::var("ONLY").unwrap_or_default();
        let (mut nomap, mut withmap, mut shifted_t) =
            (Duration::ZERO, Duration::ZERO, Duration::ZERO);
        let mut map = String::new();
        if only != "layout" {
            let t = Instant::now();
            let collected = review::collect_review_items(&text, false, Filter::All);
            let anns2: Vec<_> = collected.iter().map(|i| i.ann.clone()).collect();
            let assigned = refmap::assign_persistent_ids(
                "doc.md",
                &text,
                &anns2,
                &ReferenceMap::default(),
                Some(1_767_225_600),
            );
            map = assigned.write.unwrap().to_json();
            eprintln!("map built in {} ms", ms(t.elapsed()));
            nomap = time(1, || items_json(&text, None));
            withmap = time(reps, || items_json(&text, Some(&map)));
            if only != "noshift" {
                shifted_t = time(1, || items_json(&shifted, Some(&map)));
            }
        }
        println!(
            "{n}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            text.len(),
            anns.len(),
            ms(collect),
            ms(convs),
            ms(ids),
            ms(layout_core),
            ms(layout_json),
            ms(decorations_json),
            ms(check),
            ms(nomap),
            ms(withmap),
            ms(shifted_t)
        );
        if let Some(dir) = &write {
            std::fs::write(format!("{dir}/doc-{n}.md"), &text).unwrap();
            std::fs::write(format!("{dir}/doc-{n}-shifted.md"), &shifted).unwrap();
            if !map.is_empty() {
                std::fs::write(format!("{dir}/map-{n}.json"), &map).unwrap();
            }
        }
    }
}
