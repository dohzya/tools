//! Breakdown of assign_persistent_ids costs on doc-N.md / map-N.json.
use critique_core::scan;
use md_manipulator::mrfi::{
    Format, GenerateOptions, MrfiDoc, Profile, ResolveOptions, SourceRange, Target, generate, rank,
    resolve,
};
use std::time::Instant;

fn main() {
    let n: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    let dir = std::env::args().nth(2).unwrap();
    let text = std::fs::read_to_string(format!("{dir}/doc-{n}.md")).unwrap();
    let shifted = std::fs::read_to_string(format!("{dir}/doc-{n}-shifted.md")).unwrap();
    let anns = scan::collect_annotations(&text);
    let t = Instant::now();
    let doc = MrfiDoc::new(&text);
    println!("MrfiDoc::new {:?}", t.elapsed());
    let opts = GenerateOptions {
        format: Format::Debug,
        profile: Profile::Default,
        ..GenerateOptions::default()
    };
    let t = Instant::now();
    let refs: Vec<String> = anns
        .iter()
        .map(|a| {
            let r = SourceRange {
                start_line: a.line_start as u64,
                start_column: 1,
                end_line: a.line_end as u64,
                end_column: doc.line_end_column(a.line_end) as u64,
            };
            generate(&doc, Target::Range(r), &opts).unwrap()
        })
        .collect();
    println!("generate x{} {:?}", refs.len(), t.elapsed());
    println!("sample ref: {}", refs[1]);
    let t = Instant::now();
    for r in &refs {
        std::hint::black_box(resolve(&doc, r, &ResolveOptions::default()));
    }
    println!("resolve (same doc) x{} {:?}", refs.len(), t.elapsed());
    let mut slow: Vec<(std::time::Duration, usize)> = vec![];
    for (i, r) in refs.iter().enumerate() {
        let t = Instant::now();
        let res = resolve(&doc, r, &ResolveOptions::default());
        slow.push((t.elapsed(), i));
        if i < 3 {
            println!("  {:?} {:?} {:?}", res.status, res.diagnostics, t.elapsed());
        }
    }
    slow.sort();
    for (d, i) in slow.iter().rev().take(3) {
        let res = resolve(&doc, &refs[*i], &ResolveOptions::default());
        println!(
            "  slowest {i} {d:?} {:?} {:?} {}",
            res.status, res.diagnostics, refs[*i]
        );
    }
    let sdoc = MrfiDoc::new(&shifted);
    let t = Instant::now();
    for r in refs.iter().take(10) {
        std::hint::black_box(resolve(&sdoc, r, &ResolveOptions::default()));
    }
    println!("resolve (shifted doc) x10 {:?}", t.elapsed());
    let t = Instant::now();
    for r in refs.iter().take(10) {
        std::hint::black_box(rank(r, &refs));
    }
    println!("rank x10 against {} {:?}", refs.len(), t.elapsed());
}
