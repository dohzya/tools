//! Stable review item ids: `rvw_` + base62(FNV-1a 64 over the UTF-16 code
//! units of `file\0kind\0anchor`). Kept bit-identical to the TS tool because
//! ids are persisted in user documents and shared with the VS Code extension,
//! except that the value of a `ref%ts:` prefix is left out of the anchors
//! (first message included) and of fingerprints (the TS hashed it), so they
//! ignore the timestamp format.

use crate::scan::{self, Annotation, Kind};
use crate::timestamp::parse_review_timestamp;
use dz_encodings::base62::{self, Alphabet};
use std::collections::HashMap;

/// Prefix of every id.
pub const PREFIX: &str = "rvw_";

/// Collapses JS-whitespace runs to one space and trims (`\s+` -> " ", trim).
pub fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending = false;
    for c in text.chars() {
        if md_manipulator::mrfi::is_js_whitespace(c) {
            pending = true;
        } else {
            if pending && !out.is_empty() {
                out.push(' ');
            }
            pending = false;
            out.push(c);
        }
    }
    out
}

/// FNV-1a 64 over UTF-16 code units, as hex padded to 16 (TS `hashStableReviewText`).
fn fnv1a(units: &[u16]) -> u64 {
    units.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, &u| {
        (hash ^ u64::from(u)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Hash used for fingerprints: `fnv1a` as 16 hex digits.
pub fn fingerprint(raw: &str) -> String {
    // EOL-normalized so the same block hashes alike in a CRLF, CR or LF file
    // (LF text, hence every value persisted so far, is unchanged).
    let joined = scan::join_continuations(raw).text;
    let normalized = md_manipulator::mrfi::normalize_line_endings(&joined);
    let units: Vec<u16> = scan::strip_timestamps(&normalized).encode_utf16().collect();
    format!("{:016x}", fnv1a(&units))
}

fn first_timestamp_anchor(raw: &str) -> Option<String> {
    let mut found: Vec<(usize, &str)> = scan::find_markers(raw)
        .iter()
        .filter_map(|m| m.ts.map(|(a, e)| (a, &raw[a..e])))
        .collect();
    found.extend(
        scan::find_annotation_timestamps(raw)
            .iter()
            .map(|m| (m.ts.0, &raw[m.ts.0..m.ts.1])),
    );
    found.sort_by_key(|&(index, _)| index);
    let (_, value) = *found.first()?;
    Some(match parse_review_timestamp(value) {
        Some(t) => format!("timestamp\0{}\0{}", t.unix_seconds, t.offset_minutes),
        None => format!("timestamp\0{value}"),
    })
}

fn first_message(raw: &str) -> Option<String> {
    let markers = scan::find_markers(raw);
    let first = markers.first()?;
    let start = scan::body_start(raw, first.end);
    let next = markers.get(1).map_or_else(
        || scan::conversation_close_start(raw),
        scan::MarkerMatch::marker_start,
    );
    // Any marker or annotation timestamp would have anchored the id instead,
    // so this only drops `ref%ts:` values, keeping the id format-independent.
    let body = if next > start {
        collapse_whitespace(&scan::strip_timestamps(&raw[start..next]))
    } else {
        String::new()
    };
    Some(format!("{}\0{}", first.marker.as_str(), body))
}

fn anchor(kind: Kind, raw: &str) -> Vec<u16> {
    if let Some(ts) = first_timestamp_anchor(raw) {
        return ts.encode_utf16().collect();
    }
    if kind == Kind::Conversation
        && let Some(message) = first_message(raw)
    {
        return message.encode_utf16().collect();
    }
    // The TS slices 160 UTF-16 units, possibly splitting a surrogate pair:
    // hashing units (not chars) keeps the ids identical in that case too.
    let mut units: Vec<u16> = collapse_whitespace(&scan::strip_timestamps(raw))
        .encode_utf16()
        .collect();
    units.truncate(160);
    units
}

fn key(file: &str, kind: Kind, raw: &str) -> Vec<u16> {
    // A continued message block hashes like its joined twin (E8).
    let raw = &scan::join_continuations(raw).text;
    let mut key: Vec<u16> = file.replace('\\', "/").encode_utf16().collect();
    key.push(0);
    key.extend(kind.as_str().encode_utf16());
    key.push(0);
    key.extend(anchor(kind, raw));
    key
}

fn id_from_key(key: &[u16]) -> String {
    format!(
        "{PREFIX}{}",
        base62::encode_unsigned(u128::from(fnv1a(key)), 0, Alphabet::Mrfi)
    )
}

/// Ids for all `items` of `file`, disambiguating identical anchors by
/// occurrence number.
pub fn assign_stable_ids(file: &str, items: &[Annotation]) -> Vec<String> {
    let keys: Vec<Vec<u16>> = items.iter().map(|i| key(file, i.kind, &i.raw)).collect();
    let mut totals: HashMap<&[u16], usize> = HashMap::new();
    for k in &keys {
        *totals.entry(k).or_default() += 1;
    }
    let mut seen: HashMap<&[u16], usize> = HashMap::new();
    keys.iter()
        .map(|k| {
            let occurrence = seen.entry(k).or_default();
            let id = if totals[k.as_slice()] == 1 {
                id_from_key(k)
            } else {
                let mut suffixed = k.clone();
                suffixed.push(0);
                suffixed.extend(occurrence.to_string().encode_utf16());
                id_from_key(&suffixed)
            };
            *occurrence += 1;
            id
        })
        .collect()
}

/// Like [`assign_stable_ids`], but an id already in `taken` (held by another
/// item of the document) gets a numeric suffix instead of being shared, so
/// that a duplicated block never inherits the id of its original. `taken` is
/// extended with the returned ids.
pub fn assign_stable_ids_avoiding(
    file: &str,
    items: &[Annotation],
    taken: &mut std::collections::HashSet<String>,
) -> Vec<String> {
    let keys: Vec<Vec<u16>> = items.iter().map(|i| key(file, i.kind, &i.raw)).collect();
    assign_stable_ids(file, items)
        .into_iter()
        .zip(keys)
        .map(|(id, key)| {
            let mut id = id;
            let mut n = 1;
            while taken.contains(&id) {
                let mut suffixed = key.clone();
                suffixed.push(0);
                suffixed.extend(format!("dup{n}").encode_utf16());
                id = id_from_key(&suffixed);
                n += 1;
            }
            taken.insert(id.clone());
            id
        })
        .collect()
}

/// Display id: shortest prefix (min 5, plus one) that no other id shares.
pub fn short_id(id: &str, all_ids: &[String]) -> String {
    Others::new(all_ids).short_id(id)
}

/// Id as displayed: [`short_id`] for minted ids, ids from elsewhere in full.
pub fn display_id(id: &str, all_ids: &[String]) -> String {
    Others::new(all_ids).display_id(id)
}

/// [`display_id`] of each of `ids` among `all_ids`, the ids being stripped
/// and lowercased once rather than once per id.
pub fn display_ids(ids: &[String], all_ids: &[String]) -> Vec<String> {
    let others = Others::new(all_ids);
    ids.iter().map(|id| others.display_id(id)).collect()
}

fn strip(id: &str) -> &str {
    id.strip_prefix(PREFIX).unwrap_or(id)
}

/// The ids a display id must not be a prefix of, stripped and lowercased.
struct Others<'a> {
    stripped: Vec<&'a str>,
    lowered: Vec<String>,
    /// Indexes by lowercased id: the ids sharing a prefix are contiguous.
    sorted: Vec<usize>,
}

impl<'a> Others<'a> {
    fn new(all_ids: &'a [String]) -> Self {
        let stripped: Vec<&str> = all_ids.iter().map(|i| strip(i)).collect();
        let lowered: Vec<String> = stripped.iter().map(|s| s.to_lowercase()).collect();
        let mut sorted: Vec<usize> = (0..lowered.len()).collect();
        sorted.sort_by(|&a, &b| lowered[a].cmp(&lowered[b]));
        Self {
            stripped,
            lowered,
            sorted,
        }
    }

    /// Indexes of the other ids whose lowercase starts with `prefix`.
    fn starting_with(&self, prefix: &str, me: &str) -> Vec<usize> {
        let from = self
            .sorted
            .partition_point(|&k| self.lowered[k].as_str() < prefix);
        self.sorted[from..]
            .iter()
            .copied()
            .take_while(|&k| self.lowered[k].starts_with(prefix))
            .filter(|&k| self.stripped[k] != me)
            .collect()
    }

    fn display_id(&self, id: &str) -> String {
        if id.starts_with(PREFIX) {
            self.short_id(id)
        } else {
            id.to_string()
        }
    }

    fn short_id(&self, id: &str) -> String {
        let me = strip(id);
        let display: Vec<char> = me.chars().collect();
        let mut rivals: Option<Vec<usize>> = None;
        let mut len = 5;
        while len < display.len() {
            let prefix: String = display[..len].iter().collect::<String>().to_lowercase();
            // A rival of a longer prefix rivals the shorter one, except
            // through a context-dependent lowercase (final sigma): only an
            // ASCII id may narrow the previous rivals.
            let rivals = match rivals.as_mut().filter(|_| me.is_ascii()) {
                Some(previous) => {
                    previous.retain(|&k| self.lowered[k].starts_with(&prefix));
                    previous
                }
                None => rivals.insert(self.starting_with(&prefix, me)),
            };
            if rivals.is_empty() {
                return display[..(len + 1).min(display.len())].iter().collect();
            }
            len += 1;
        }
        me.to_string()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fingerprint_ignores_the_eol_style_but_not_lf_vectors() {
        let lf = "<!--\n@agent q\n@me a\n-->";
        assert_eq!(fingerprint(&lf.replace('\n', "\r\n")), fingerprint(lf));
        assert_eq!(fingerprint(&lf.replace('\n', "\r")), fingerprint(lf));
        // Historical TS value of an LF block (rawHash in the session fixtures).
        assert_eq!(fingerprint("{>> b <<}"), "e93dfc190eba893f");
    }

    use super::*;
    use crate::scan::collect_annotations;

    #[test]
    fn a_continued_block_has_the_id_and_fingerprint_of_its_joined_twin() {
        // Decided 2026-12-02 (E8): ids hash the joined text.
        for (continued, joined) in [
            ("<!-- @agent a\\\nb -->", "<!-- @agent a b -->"),
            ("{?? plain\\\r\nnote ??}", "{?? plain note ??}"),
            ("<!-- @agent a \\\n   b -->", "<!-- @agent a b -->"),
            // A comment holds review text too (decided 2026-12-03).
            ("{>> a \\\n  b <<}", "{>> a b <<}"),
            (
                "<!-- @agent%1VB66I0Y\\\nq -->",
                "<!-- @agent%1VB66I0Y q -->",
            ),
        ] {
            let ids = |text: &str| assign_stable_ids("doc.md", &collect_annotations(text));
            assert_eq!(ids(continued), ids(joined), "{continued:?}");
            assert_eq!(fingerprint(continued), fingerprint(joined), "{continued:?}");
        }
        // Not a message block: the backslash is document text.
        assert_ne!(fingerprint("{++a\\\nb++}"), fingerprint("{++a b++}"));
        assert_ne!(fingerprint("{==a\\\nb==}"), fingerprint("{==a b==}"));
    }

    /// `short_id` as first ported (allocations per comparison): the oracle
    /// of the batch version.
    fn historical_short_id(id: &str, all_ids: &[String]) -> String {
        let strip = |s: &str| s.strip_prefix(PREFIX).unwrap_or(s).to_string();
        let display: Vec<char> = strip(id).chars().collect();
        let others: Vec<String> = all_ids.iter().map(|i| strip(i)).collect();
        let me: String = display.iter().collect();
        let mut len = 5;
        while len < display.len() {
            let prefix: String = display[..len].iter().collect::<String>().to_lowercase();
            let conflict = others
                .iter()
                .any(|o| *o != me && o.to_lowercase().starts_with(&prefix));
            if !conflict {
                return display[..(len + 1).min(display.len())].iter().collect();
            }
            len += 1;
        }
        me
    }

    proptest::proptest! {
        #[test]
        fn batch_display_ids_equal_the_historical_ones(
            ids in proptest::collection::vec("(rvw_)?[aAbBΣσς]{0,9}", 0..12),
            extra in proptest::collection::vec("(rvw_)?[aAbB]{4,8}", 0..6),
        ) {
            let mut all = ids.clone();
            all.extend(extra);
            let expected: Vec<String> = ids
                .iter()
                .map(|id| if id.starts_with(PREFIX) {
                    historical_short_id(id, &all)
                } else {
                    id.clone()
                })
                .collect();
            proptest::prop_assert_eq!(display_ids(&ids, &all), expected);
        }
    }

    #[test]
    fn a_final_sigma_does_not_hide_a_rival_of_a_longer_prefix() {
        // "aaaaΣ" lowers to "aaaaς", "aaaaΣa" to "aaaaσa": the rival of the
        // longer prefix is not a rival of the shorter one.
        let all: Vec<String> = ["rvw_aaaaΣaZZZ", "rvw_aaaaςb", "rvw_aaaaσa"]
            .map(String::from)
            .to_vec();
        let expected = historical_short_id(&all[0], &all);
        assert_eq!(expected, "aaaaΣaZZ");
        assert_eq!(display_ids(&all[..1], &all), [expected]);
    }

    #[test]
    fn short_ids_extend_until_unique() {
        let all = vec![
            "rvw_abcdeXY".to_string(),
            "rvw_abcdeZW".to_string(),
            "rvw_zzzzzzz".to_string(),
        ];
        assert_eq!(short_id(&all[0], &all), "abcdeXY");
        assert_eq!(short_id(&all[2], &all), "zzzzzz");
    }

    #[test]
    fn display_ids_shorten_only_minted_ids() {
        let all = vec!["rvw_abcdeXY".to_string(), "custom".to_string()];
        assert_eq!(display_id(&all[0], &all), short_id(&all[0], &all));
        assert_eq!(display_id("custom", &all), "custom");
    }

    #[test]
    fn ref_prefixes_do_not_change_text_anchored_ids_nor_fingerprints() {
        let doc = |ts: &str| format!("x {{>> see <!-- ref%{ts}: a.md:1 --> <<}}\n");
        let (compact, iso) = (doc("1VB66I0Y"), doc("2026-01-01T01:00:00+01:00"));
        assert_eq!(
            assign_stable_ids("doc.md", &collect_annotations(&compact)),
            assign_stable_ids("doc.md", &collect_annotations(&iso))
        );
        assert_eq!(
            fingerprint(&collect_annotations(&compact)[0].raw),
            fingerprint(&collect_annotations(&iso)[0].raw)
        );
    }

    #[test]
    fn ref_prefixes_do_not_change_first_message_anchored_ids() {
        let doc = |ts: &str| format!("{{?? @me see <!-- ref%{ts}: a.md:1 --> ??}}\n");
        let (compact, iso) = (doc("1VB66I0Y"), doc("2026-01-01T01:00:00+01:00"));
        let ids = |text: &str| assign_stable_ids("doc.md", &collect_annotations(text));
        assert_eq!(collect_annotations(&compact)[0].kind, Kind::Conversation);
        assert_eq!(ids(&compact), ids(&iso));
        assert_eq!(ids(&compact), ids("{?? @me see <!-- ref: a.md:1 --> ??}\n"));
    }

    #[test]
    fn duplicates_get_occurrence_suffix() {
        let items = collect_annotations("{>> a <<} {>> a <<}");
        let ids = assign_stable_ids("d.md", &items);
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn ids_match_ts() {
        let text = "intro @me hi\n<!-- @agent%1VB66I0Y question\n@me answer -->\n{++%1VB66I0Y|add++} {>> note <<} {?? plain ??} {~~a~>b~~}\n";
        let items = collect_annotations(text);
        assert_eq!(
            assign_stable_ids("doc.md", &items),
            [
                "rvw_BvdxQ04WLz7",
                "rvw_3EuaiDCHDmU",
                "rvw_CGccweYElFj",
                "rvw_LG6BK88trzG",
                "rvw_EjacHmOUF4g"
            ]
        );
    }
}
