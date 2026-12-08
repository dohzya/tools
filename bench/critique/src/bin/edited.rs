//! Refreshes after an edit, each one fed the map the previous one returned
//! (as the VS Code panel does). Usage: edited N DIR [edit|shifted]
//!
//! - edit: one character changed inside an item (same lines), the same text
//!   refreshed again, then a second character changed in the same item;
//! - shifted: one line inserted at the top, then refreshed again.
//!
//! Prints the time of each call, how many ids differ from the unedited
//! document and whether the call returned a map to write.
use std::time::Instant;

const NOW: u64 = 1_767_225_600;

/// Ids and the map to write, from one `reviewItems` call.
fn items(text: &str, map: &str) -> (Vec<String>, Option<String>) {
    let out =
        critique_wasm::review_items_json("doc.md", text, Some(map), "payload", 80, Some(NOW), None)
            .unwrap();
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    let ids = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect();
    (ids, json["map"].as_str().map(str::to_owned))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let n: usize = args[0].parse().unwrap();
    let dir = &args[1];
    let which = args.get(2).map_or("edit", String::as_str);
    let text = std::fs::read_to_string(format!("{dir}/doc-{n}.md")).unwrap();
    let mut map = std::fs::read_to_string(format!("{dir}/map-{n}.json")).unwrap();
    let (steady_ids, _) = items(&text, &map);
    let rounds: Vec<(&str, String)> = match which {
        "edit" => {
            let once = text.replacen("answer 0, with more words", "answer 0, with more wordz", 1);
            let twice = once.replacen("answer 0, with more wordz", "answer 0, with more wordzz", 1);
            vec![
                ("edited", once.clone()),
                ("same text again", once),
                ("next keystroke", twice),
            ]
        }
        "shifted" => {
            let shifted = format!("Inserted line.\n{text}");
            vec![("shifted", shifted.clone()), ("same text again", shifted)]
        }
        other => panic!("unknown scenario {other}"),
    };
    for (label, doc) in rounds {
        let t = Instant::now();
        let (ids, written) = items(&doc, &map);
        let elapsed = t.elapsed();
        let changed = ids.iter().zip(&steady_ids).filter(|(a, b)| a != b).count();
        println!(
            "{which} / {label}: {elapsed:.1?}, ids changed {changed}/{}, map written {}",
            ids.len(),
            written.is_some()
        );
        if let Some(m) = written {
            map = m;
        }
    }
}
