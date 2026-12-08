//! Steady reviewItems breakdown (native).
use critique_core::refmap::{self, ReferenceMap};
use critique_core::review::{self, Filter, SummaryOptions, SummarySource};
use critique_core::{agent, scan::Kind};
use std::time::Instant;

fn main() {
    let n: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    let dir = std::env::args().nth(2).unwrap();
    let text = std::fs::read_to_string(format!("{dir}/doc-{n}.md")).unwrap();
    let map = ReferenceMap::parse(&std::fs::read_to_string(format!("{dir}/map-{n}.json")).unwrap())
        .unwrap();
    for _ in 0..2 {
        let t = Instant::now();
        let m =
            ReferenceMap::parse(&std::fs::read_to_string(format!("{dir}/map-{n}.json")).unwrap())
                .unwrap();
        let t_parse = t.elapsed();
        let t = Instant::now();
        let collected = review::collect_review_items(&text, false, Filter::All);
        let anns: Vec<_> = collected.iter().map(|i| i.ann.clone()).collect();
        let t_collect = t.elapsed();
        let t = Instant::now();
        let assigned =
            refmap::assign_persistent_ids("doc.md", &text, &anns, &m, Some(1_767_225_600));
        let t_assign = t.elapsed();
        let t = Instant::now();
        let short = refmap::display_ids(&map, &assigned.ids);
        let t_short = t.elapsed();
        let t = Instant::now();
        let summary = SummaryOptions {
            source: SummarySource::Payload,
            width: 80,
        };
        let mut k = 0;
        for (item, id) in collected.iter().zip(&assigned.ids) {
            let v = agent::to_agent_item("doc.md", id, item, &summary);
            k += v.context.len();
            if item.ann.kind == Kind::Conversation {
                k += review::messages(&item.ann.raw).len();
            }
        }
        let t_views = t.elapsed();
        println!(
            "parse {t_parse:?} collect {t_collect:?} assign {t_assign:?} display_ids {t_short:?} views {t_views:?} ({k} {})",
            short.len()
        );
    }
}
