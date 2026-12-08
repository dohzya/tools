//! Persistent review item ids: an id is minted once, then kept in
//! `reference-map.json` as `id -> { file, range, mrfi }` so that it survives
//! edits of the item's own text (the stable ids of [`crate::ids`] are
//! recomputed from content and change with every edit of the anchor).
//!
//! Pure: the host reads and writes the file; this module only transforms the
//! parsed map. Passes, cheapest first (1 to 3 as in the TS tool):
//! 0. same text on shifted lines (the stored `fh` of an entry equals the
//!    `fh` of an item's lines elsewhere): adopt it without resolving
//!    (`shifted_pairs`);
//! 1. same `{lineStart, lineEnd}` as a stored entry of the file: adopt it;
//! 2. resolve the stored MRFI against the current document and adopt the
//!    first `exact`/`confident` resolution overlapping the item's lines;
//! 3. mint a new id from [`crate::ids::assign_stable_ids`].
//!
//! Pass 2 tries the stored candidates in `rank` order against a fresh
//! reference of the item. The TS meant to do that but passed `item.raw` (the
//! item's text, never a reference) as target, so every candidate was
//! "invalid" and the stored order stayed: a wiring bug, fixed here
//! (`docs/specs/critique.md`).

use crate::ids::{self, assign_stable_ids_avoiding};
use crate::scan::Annotation;
use md_manipulator::mrfi::{
    Format, GenerateOptions, MrfiDoc, Profile, ResolveOptions, SourceRange, Status, Target,
    generate, parse_reference, rank, resolve, xxh64_prefix,
};
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// Current file format version.
pub const VERSION: i64 = 1;

/// Inclusive 1-based line range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineRange {
    /// First line.
    pub start_line: i64,
    /// Last line.
    pub end_line: i64,
}

/// Locator of one assigned id.
///
/// The dates come first so that a reader dropping them (black-box suite)
/// gets the exact layout of a map without them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Unix seconds when the entry was created; absent on entries created
    /// before dates were recorded (never invented afterwards).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<u64>,
    /// Unix seconds since when no item of its file adopts the entry (item
    /// gone, file emptied or missing); cleared when an item adopts it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orphaned_at: Option<u64>,
    /// File the item belongs to (`/` separators).
    pub file: String,
    /// Last known lines.
    pub range: LineRange,
    /// MRFI (debug format) of those lines.
    pub mrfi: String,
}

/// Insertion-ordered `id -> entry` object (JS key order).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entries(pub Vec<(String, Entry)>);

impl<'de> Deserialize<'de> for Entries {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Entries;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object of reference map entries")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Entries, A::Error> {
                let mut out: Vec<(String, Entry)> = Vec::new();
                let mut seen: HashMap<String, usize> = HashMap::new();
                while let Some((k, v)) = map.next_entry::<String, Entry>()? {
                    // JS objects keep the first position of a duplicated key, last value.
                    match seen.get(&k) {
                        Some(&i) => out[i].1 = v,
                        None => {
                            seen.insert(k.clone(), out.len());
                            out.push((k, v));
                        }
                    }
                }
                Ok(Entries(out))
            }
        }
        d.deserialize_map(V)
    }
}

impl Serialize for Entries {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            m.serialize_entry(k, v)?;
        }
        m.end()
    }
}

/// The persisted map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReferenceMap {
    /// Format version (kept as read).
    pub version: serde_json::Number,
    /// Entries by id.
    pub entries: Entries,
}

impl Default for ReferenceMap {
    fn default() -> Self {
        Self {
            version: VERSION.into(),
            entries: Entries::default(),
        }
    }
}

impl ReferenceMap {
    /// Strict parse (a malformed or foreign file is an error, like the TS zod schema).
    pub fn parse(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    /// `JSON.stringify(map, null, 2)` plus a final newline.
    pub fn to_json(&self) -> String {
        let mut out = serde_json::to_string_pretty(self).unwrap_or_default();
        out.push('\n');
        out
    }
}

fn normalize_file(file: &str) -> String {
    file.replace('\\', "/")
}

fn full_line_range(doc: &MrfiDoc, start: i64, end: i64) -> SourceRange {
    let (start, end) = (start.max(1) as u64, end.max(1) as u64);
    SourceRange {
        start_line: start,
        start_column: 1,
        end_line: end,
        end_column: doc.line_end_column(end as usize) as u64,
    }
}

fn debug_reference(doc: &MrfiDoc, start: i64, end: i64) -> String {
    let options = GenerateOptions {
        format: Format::Debug,
        profile: Profile::Default,
        ..GenerateOptions::default()
    };
    // Lines come from the scanner on the same text: the range is in the document.
    generate(
        doc,
        Target::Range(full_line_range(doc, start, end)),
        &options,
    )
    .unwrap_or_default()
}

/// Result of an assignment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assigned {
    /// One id per item, in order.
    pub ids: Vec<String>,
    /// The map to persist, when it must be (re)written.
    pub write: Option<ReferenceMap>,
}

/// Assigns a persistent id to every item of `file` (all items must belong to it).
///
/// With a clock (`now`, unix seconds), new entries get `createdAt` and the
/// entries of `file` no item adopts get `orphanedAt` (kept at its first
/// date), cleared when an item adopts them again. `items` must be every item
/// of the file, or present items would be marked orphaned.
pub fn assign_persistent_ids(
    file: &str,
    content: &str,
    items: &[Annotation],
    map: &ReferenceMap,
    now: Option<u64>,
) -> Assigned {
    let normalized = normalize_file(file);
    let mut entries = map.entries.clone();
    // Entry positions by id: entries are only replaced in place or appended,
    // so positions stay valid (a linear lookup per id made the passes cubic).
    let mut index: HashMap<String, usize> = entries
        .0
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id.clone(), i))
        .collect();
    let ids_for_file: Vec<String> = entries
        .0
        .iter()
        .filter(|(_, e)| normalize_file(&e.file) == normalized)
        .map(|(k, _)| k.clone())
        .collect();
    if items.is_empty() {
        let marked = now
            .is_some_and(|t| mark_orphans(&mut entries, &index, &ids_for_file, &HashSet::new(), t));
        return Assigned {
            ids: Vec::new(),
            write: marked.then(|| ReferenceMap {
                version: map.version.clone(),
                entries,
            }),
        };
    }
    let mut results: Vec<Option<String>> = vec![None; items.len()];
    let mut consumed: HashSet<String> = HashSet::new();
    // Whether an entry was rewritten: the map must then be persisted.
    let mut changed = false;
    let doc = MrfiDoc::new(content);
    // Reference of an item's lines: the pass-2 target and the locator an
    // adopted or minted entry stores.
    let mut item_refs: HashMap<usize, String> = HashMap::new();
    let mut item_ref = |i: usize| -> String {
        item_refs
            .entry(i)
            .or_insert_with(|| {
                debug_reference(&doc, items[i].line_start as i64, items[i].line_end as i64)
            })
            .clone()
    };

    // Pass 0: same text on shifted lines, adopted without resolving
    // (`shifted_pairs`).
    if !ids_for_file.is_empty() {
        let file_entries: Vec<(&String, &Entry)> = ids_for_file
            .iter()
            .map(|id| (id, &entries.0[index[id]].1))
            .collect();
        let pairs: Vec<(usize, String)> = shifted_pairs(&doc, items, &file_entries)
            .into_iter()
            .map(|(i, k)| (i, file_entries[k].0.clone()))
            .collect();
        for (i, id) in pairs {
            let pos = index[&id];
            entries.0[pos].1 = Entry {
                created_at: entries.0[pos].1.created_at,
                orphaned_at: None,
                file: normalized.clone(),
                range: LineRange {
                    start_line: items[i].line_start as i64,
                    end_line: items[i].line_end as i64,
                },
                mrfi: item_ref(i),
            };
            consumed.insert(id.clone());
            results[i] = Some(id);
            changed = true;
        }
    }

    // Pass 1: exact range match. The TS adopts any entry with the same range,
    // so inserting lines above made items swap ids (an item took the id of
    // the one that used to sit on its lines). Here an entry whose locator
    // still resolves with confidence to a place *not overlapping* the item
    // is skipped.
    // An adopted entry whose locator no longer passes the resolver's check
    // in place (item edited on the same lines) gets a fresh one, or every
    // later call would scan the document for it again.
    // Where each stored locator resolves with confidence, by id, and whether
    // it did in place. Resolving does not depend on the item, so each
    // locator is resolved once for both passes.
    let mut resolved: HashMap<String, (Option<(i64, i64)>, bool)> = HashMap::new();
    let resolve_entry = |doc: &MrfiDoc, mrfi: &str| {
        let r = resolve(doc, mrfi, &ResolveOptions::default());
        let confident = matches!(r.status, Status::Exact | Status::Confident);
        // Only the check of the stored range starts with this diagnostic;
        // the scans build their own (pinned by the `md` black-box cases).
        let in_place = confident && r.diagnostics.first().is_some_and(|d| d == "range matched");
        let at = r
            .range
            .filter(|_| confident)
            .map(|range| (range.start_line as i64, range.end_line as i64));
        (at, in_place)
    };
    let mut by_range: HashMap<(i64, i64), Vec<&String>> = HashMap::new();
    for id in &ids_for_file {
        let range = entries.0[index[id]].1.range;
        by_range
            .entry((range.start_line, range.end_line))
            .or_default()
            .push(id);
    }
    for (i, item) in items.iter().enumerate() {
        if results[i].is_some() {
            continue;
        }
        let (s, e) = (item.line_start as i64, item.line_end as i64);
        let Some(candidates) = by_range.get(&(s, e)) else {
            continue;
        };
        let hit = candidates
            .iter()
            .filter(|id| !consumed.contains(**id))
            .find(|id| {
                let at = resolved
                    .entry((**id).clone())
                    .or_insert_with(|| resolve_entry(&doc, &entries.0[index[**id]].1.mrfi));
                // A coarser resolution (the whole section) still covers the item.
                at.0.is_none_or(|(rs, re)| rs <= e && re >= s)
            });
        if let Some(id) = hit {
            if !resolved[*id].1 {
                let pos = index[*id];
                entries.0[pos].1.mrfi = item_ref(i);
                entries.0[pos].1.orphaned_at = None;
                changed = true;
            }
            consumed.insert((*id).clone());
            results[i] = Some((*id).clone());
        }
    }
    let unresolved: Vec<usize> = (0..items.len()).filter(|&i| results[i].is_none()).collect();
    if unresolved.is_empty() {
        let marked =
            now.is_some_and(|t| mark_orphans(&mut entries, &index, &ids_for_file, &consumed, t));
        return Assigned {
            ids: results.into_iter().flatten().collect(),
            write: (changed || marked).then(|| ReferenceMap {
                version: map.version.clone(),
                entries,
            }),
        };
    }

    // Pass 2: resolve stored locators against the current document, closest
    // first. The target is a real reference of the item's current lines, so
    // `rank` can tell which stored locator describes this item best; the
    // order only matters when several of them resolve over the item (the TS
    // passed the item's raw text as target, which never parsed: stored order).
    for &i in &unresolved {
        let item = &items[i];
        let pool: Vec<&String> = ids_for_file
            .iter()
            .filter(|id| !consumed.contains(*id))
            .collect();
        if pool.is_empty() {
            break;
        }
        let stored: Vec<&str> = pool
            .iter()
            .map(|id| entries.0[index[*id]].1.mrfi.as_str())
            .collect();
        let target = item_ref(i);
        for ranked in rank(&target, &stored) {
            let id = pool[ranked.index];
            let pos = index[id];
            let at = resolved
                .entry(id.clone())
                .or_insert_with(|| resolve_entry(&doc, &entries.0[pos].1.mrfi));
            let (Some((rs, re)), _) = *at else {
                continue;
            };
            if !(rs <= item.line_end as i64 && re >= item.line_start as i64) {
                continue;
            }
            consumed.insert(id.clone());
            results[i] = Some(id.clone());
            entries.0[pos].1 = Entry {
                created_at: entries.0[pos].1.created_at,
                orphaned_at: None,
                file: normalized.clone(),
                range: LineRange {
                    start_line: rs,
                    end_line: re,
                },
                mrfi: debug_reference(&doc, rs, re),
            };
            break;
        }
    }

    // Pass 3: mint ids for the rest, in one batch (occurrence suffixes).
    let still: Vec<usize> = unresolved
        .into_iter()
        .filter(|&i| results[i].is_none())
        .collect();
    if !still.is_empty() {
        let batch: Vec<Annotation> = still.iter().map(|&i| items[i].clone()).collect();
        let mut taken: HashSet<String> = results.iter().flatten().cloned().collect();
        for (&i, id) in still
            .iter()
            .zip(assign_stable_ids_avoiding(file, &batch, &mut taken))
        {
            let item = &items[i];
            let (s, e) = (item.line_start as i64, item.line_end as i64);
            let existing = index.get(&id).copied();
            let entry = Entry {
                // A reminted id keeps the creation date of its stale entry.
                created_at: match existing {
                    Some(pos) => entries.0[pos].1.created_at,
                    None => now,
                },
                orphaned_at: None,
                file: normalized.clone(),
                range: LineRange {
                    start_line: s,
                    end_line: e,
                },
                mrfi: item_ref(i),
            };
            match existing {
                Some(pos) => entries.0[pos].1 = entry,
                None => {
                    index.insert(id.clone(), entries.0.len());
                    entries.0.push((id.clone(), entry));
                }
            }
            consumed.insert(id.clone());
            results[i] = Some(id);
        }
    }
    if let Some(t) = now {
        mark_orphans(&mut entries, &index, &ids_for_file, &consumed, t);
    }
    Assigned {
        ids: results.into_iter().flatten().collect(),
        write: Some(ReferenceMap {
            version: map.version.clone(),
            entries,
        }),
    }
}

/// `fh` prefix of a stored locator, when it is the `xxh64` one items are
/// compared with.
fn stored_fh(mrfi: &str) -> Option<String> {
    parse_reference(mrfi)
        .ok()
        .flatten()?
        .exact_hash
        .filter(|h| h.algorithm == "xxh64")
        .map(|h| h.prefix)
}

/// Pass 0, same text on shifted lines: pairs items with the `entries` (of
/// their file, map order) whose stored `fh` equals the `fh` of the item's
/// full lines, before any locator is resolved. A moved locator makes the
/// resolver scan the whole document, so inserting a line above many items
/// cost minutes.
///
/// A text qualifies when all the items showing it sit on one line range and
/// all the entries storing it on one stored range with as many lines, as
/// many entries as items (one, or the items sharing those lines, paired in
/// order like pass 1), and no entry of it is in place (at the lines of an
/// item with that text: pass 1 keeps those). Of these pairs, by item order,
/// only the longest run whose stored positions increase is kept; the other
/// items go through passes 1 to 3. Returns (item index, entry index) pairs.
fn shifted_pairs(
    doc: &MrfiDoc,
    items: &[Annotation],
    entries: &[(&String, &Entry)],
) -> Vec<(usize, usize)> {
    let lines = |a: &Annotation| (a.line_start as i64, a.line_end as i64);
    let item_fh: Vec<String> = items
        .iter()
        .map(|a| {
            let (s, e) = lines(a);
            xxh64_prefix(&doc.range_text(&full_line_range(doc, s, e)), 8)
        })
        .collect();
    let entry_fh: Vec<Option<String>> = entries.iter().map(|(_, e)| stored_fh(&e.mrfi)).collect();
    let mut items_by_text: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut texts: Vec<&str> = Vec::new();
    for (i, fh) in item_fh.iter().enumerate() {
        let group = items_by_text.entry(fh).or_default();
        if group.is_empty() {
            texts.push(fh);
        }
        group.push(i);
    }
    let mut entries_by_text: HashMap<&str, Vec<usize>> = HashMap::new();
    for (k, fh) in entry_fh.iter().enumerate() {
        if let Some(fh) = fh {
            entries_by_text.entry(fh).or_default().push(k);
        }
    }
    let stored = |k: usize| {
        let r = entries[k].1.range;
        (r.start_line, r.end_line)
    };
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for text in texts {
        let group = &items_by_text[text];
        let Some(found) = entries_by_text.get(text) else {
            continue;
        };
        let (s, e) = lines(&items[group[0]]);
        let (rs, re) = stored(found[0]);
        let one_place = group.iter().all(|&i| lines(&items[i]) == (s, e))
            && found.iter().all(|&k| stored(k) == (rs, re));
        if one_place && found.len() == group.len() && re - rs == e - s && (rs, re) != (s, e) {
            pairs.extend(group.iter().copied().zip(found.iter().copied()));
        }
    }
    pairs.sort_unstable();
    let keys: Vec<(i64, usize)> = pairs.iter().map(|&(_, k)| (stored(k).0, k)).collect();
    longest_increasing(&keys)
        .into_iter()
        .map(|p| pairs[p])
        .collect()
}

/// Indices of a longest strictly increasing subsequence of `keys` (patience
/// sorting; deterministic: of equally long runs, the one ending on the
/// smallest keys).
fn longest_increasing<K: Ord>(keys: &[K]) -> Vec<usize> {
    let mut tails: Vec<usize> = Vec::new();
    let mut previous: Vec<Option<usize>> = vec![None; keys.len()];
    for (i, key) in keys.iter().enumerate() {
        let at = tails.partition_point(|&t| keys[t] < *key);
        previous[i] = at.checked_sub(1).map(|p| tails[p]);
        if at == tails.len() {
            tails.push(i);
        } else {
            tails[at] = i;
        }
    }
    let mut run = Vec::with_capacity(tails.len());
    let mut at = tails.last().copied();
    while let Some(i) = at {
        run.push(i);
        at = previous[i];
    }
    run.reverse();
    run
}

/// Marks the entries `file_ids` not in `adopted` as orphaned since `now`
/// (first date kept) and clears the mark of adopted ones. Returns whether
/// anything changed.
fn mark_orphans(
    entries: &mut Entries,
    index: &HashMap<String, usize>,
    file_ids: &[String],
    adopted: &HashSet<String>,
    now: u64,
) -> bool {
    let mut changed = false;
    for id in file_ids {
        let Some(&pos) = index.get(id) else {
            continue;
        };
        let mark = &mut entries.0[pos].1.orphaned_at;
        let wanted = if adopted.contains(id) {
            None
        } else {
            Some(mark.unwrap_or(now))
        };
        if *mark != wanted {
            *mark = wanted;
            changed = true;
        }
    }
    changed
}

/// Seconds in a day, the unit of the purge TTL.
pub const DAY: u64 = 86_400;

/// Default TTL of orphaned entries before an automatic purge (decided
/// 2026-11-20).
pub const DEFAULT_TTL_DAYS: u64 = 90;

/// `map` without the entries orphaned for at least `older_than` seconds at
/// `now` (0: every orphan), and the removed entries. Adopted entries (no
/// `orphanedAt`) are never removed.
pub fn purge_orphans(
    map: &ReferenceMap,
    now: u64,
    older_than: u64,
) -> (ReferenceMap, Vec<(String, Entry)>) {
    let (removed, kept): (Vec<_>, Vec<_>) = map.entries.0.iter().cloned().partition(|(_, e)| {
        e.orphaned_at
            .is_some_and(|t| now.saturating_sub(t) >= older_than)
    });
    let map = ReferenceMap {
        version: map.version.clone(),
        entries: Entries(kept),
    };
    (map, removed)
}

/// Marks the entries whose file `exists` rejects as orphaned since `now`
/// (first date kept). Returns whether anything changed.
pub fn mark_missing_files(map: &mut ReferenceMap, exists: impl Fn(&str) -> bool, now: u64) -> bool {
    let mut changed = false;
    for (_, e) in &mut map.entries.0 {
        if e.orphaned_at.is_none() && !exists(&e.file) {
            e.orphaned_at = Some(now);
            changed = true;
        }
    }
    changed
}

/// Every id of the project, the set display ids are shortened over: those
/// of `map` (all files) and `ids` themselves (not persisted yet, or no map).
pub fn project_ids(map: &ReferenceMap, ids: &[String]) -> Vec<String> {
    let mut all: Vec<String> = map.entries.0.iter().map(|(id, _)| id.clone()).collect();
    all.extend_from_slice(ids);
    all
}

/// Display ids of `ids`, unique among every id of the project ([`project_ids`]).
pub fn display_ids(map: &ReferenceMap, ids: &[String]) -> Vec<String> {
    ids::display_ids(ids, &project_ids(map, ids))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::collect_annotations;

    const DOC: &str = "# T\n\nfirst {>> a <<}\n\nsecond {>> b <<}\n";

    fn assign(content: &str, map: &ReferenceMap) -> Assigned {
        assign_persistent_ids("doc.md", content, &collect_annotations(content), map, None)
    }

    const NOW: u64 = 1_767_225_600;

    fn assign_at(content: &str, map: &ReferenceMap, now: u64) -> Assigned {
        assign_persistent_ids(
            "doc.md",
            content,
            &collect_annotations(content),
            map,
            Some(now),
        )
    }

    fn orphan_marks(map: &ReferenceMap) -> Vec<Option<u64>> {
        map.entries.0.iter().map(|(_, e)| e.orphaned_at).collect()
    }

    #[test]
    fn mints_then_reuses_by_range_without_writing() {
        let first = assign(DOC, &ReferenceMap::default());
        assert_eq!(first.ids.len(), 2);
        let map = first.write.expect("new ids must be persisted");
        assert_eq!(map.entries.0.len(), 2);
        let again = assign(DOC, &map);
        assert_eq!(again.ids, first.ids);
        assert_eq!(again.write, None);
    }

    #[test]
    fn id_survives_a_typo_in_the_item() {
        let first = assign(DOC, &ReferenceMap::default());
        let map = first.write.unwrap();
        let edited = DOC.replace("{>> a <<}", "{>> a typo fixed <<}");
        let moved = assign(&edited, &map);
        assert_eq!(moved.ids, first.ids);
    }

    #[test]
    fn id_follows_an_insertion_above() {
        let first = assign(DOC, &ReferenceMap::default());
        let map = first.write.unwrap();
        let edited = format!("intro line\n\n{DOC}");
        let moved = assign(&edited, &map);
        assert_eq!(moved.ids, first.ids);
        let written = moved.write.unwrap();
        assert_eq!(written.entries.0[0].1.range.start_line, 5);
    }

    #[test]
    fn duplicated_block_gets_its_own_id() {
        let first = assign(DOC, &ReferenceMap::default());
        let map = first.write.unwrap();
        let duplicated = format!("{DOC}\nfirst {{>> a <<}}\n");
        let got = assign(&duplicated, &map);
        assert_eq!(&got.ids[..2], &first.ids[..]);
        assert_eq!(got.ids.len(), 3);
        assert!(got.ids[2] != got.ids[0] && got.ids[2] != got.ids[1]);
    }

    const FOUR: &str =
        "# T\n\nfirst {>> a <<}\n\nsecond {>> b <<}\n\nthird {>> c <<}\n\nfourth {>> d <<}\n";

    /// Pass-0 pairs of `content` against `map`, as (item index, entry id).
    fn shifted(content: &str, map: &ReferenceMap) -> Vec<(usize, String)> {
        let doc = MrfiDoc::new(content);
        let entries: Vec<(&String, &Entry)> = map.entries.0.iter().map(|(k, e)| (k, e)).collect();
        shifted_pairs(&doc, &collect_annotations(content), &entries)
            .into_iter()
            .map(|(i, e)| (i, entries[e].0.clone()))
            .collect()
    }

    fn numbered(ids: &[String], which: &[usize]) -> Vec<(usize, String)> {
        which.iter().map(|&i| (i, ids[i].clone())).collect()
    }

    #[test]
    fn pass_zero_pairs_items_shifted_by_an_insertion() {
        let first = assign(FOUR, &ReferenceMap::default());
        let map = first.write.unwrap();
        // Two lines: every item now sits on the lines stored for the next one.
        let edited = FOUR.replace("first", "intro\n\nfirst");
        assert_eq!(shifted(&edited, &map), numbered(&first.ids, &[0, 1, 2, 3]));
        let moved = assign(&edited, &map);
        assert_eq!(moved.ids, first.ids);
        let written = moved.write.expect("moved entries must be persisted");
        let starts: Vec<i64> = written
            .entries
            .0
            .iter()
            .map(|(_, e)| e.range.start_line)
            .collect();
        assert_eq!(starts, [5, 7, 9, 11]);
        assert_eq!(assign(&edited, &written).write, None);
    }

    #[test]
    fn pass_zero_leaves_items_in_place_to_pass_one() {
        let map = assign(FOUR, &ReferenceMap::default()).write.unwrap();
        assert_eq!(shifted(FOUR, &map), []);
        // Shifted below an insertion, in place above it.
        let edited = FOUR.replace("third", "intro\n\nthird");
        let ids = assign(FOUR, &map).ids;
        assert_eq!(shifted(&edited, &map), numbered(&ids, &[2, 3]));
    }

    #[test]
    fn pass_zero_skips_duplicated_text() {
        let content = FOUR.replace("second {>> b <<}", "first {>> a <<}");
        let first = assign(&content, &ReferenceMap::default());
        let map = first.write.unwrap();
        let edited = content.replace("# T\n", "# T\n\nintro\n");
        assert_eq!(shifted(&edited, &map), numbered(&first.ids, &[2, 3]));
        assert_eq!(assign(&edited, &map).ids, first.ids);
    }

    #[test]
    fn pass_zero_keeps_the_longest_order_preserving_subset() {
        let first = assign(FOUR, &ReferenceMap::default());
        let map = first.write.unwrap();
        // `first` moved to the end: b, c, d keep their order, a breaks it.
        let edited = format!(
            "{}\nfirst {{>> a <<}}\n",
            FOUR.replace("first {>> a <<}\n\n", "")
        );
        let ids = &first.ids;
        assert_eq!(
            shifted(&edited, &map),
            [
                (0, ids[1].clone()),
                (1, ids[2].clone()),
                (2, ids[3].clone())
            ]
        );
        // The full resolver still finds `a`.
        assert_eq!(
            assign(&edited, &map).ids,
            [&ids[1], &ids[2], &ids[3], &ids[0]].map(String::clone)
        );
    }

    #[test]
    fn pass_zero_pairs_the_items_sharing_lines_in_order() {
        let content = "# T\n\nx {>> a <<} y {>> b <<}\n\nthird {>> c <<}\n";
        let first = assign(content, &ReferenceMap::default());
        let map = first.write.unwrap();
        let edited = content.replace("# T\n", "# T\n\nintro\n");
        assert_eq!(shifted(&edited, &map), numbered(&first.ids, &[0, 1, 2]));
        assert_eq!(assign(&edited, &map).ids, first.ids);
    }

    #[test]
    fn pass_zero_requires_the_same_line_count() {
        // Same normalized text (whitespace collapses), not the same lines.
        let content = "# T\n\nfirst {>> a\nb <<}\n";
        let map = assign(content, &ReferenceMap::default()).write.unwrap();
        assert_eq!(shifted("# T\n\nintro\n\nfirst {>> a b <<}\n", &map), []);
    }

    #[test]
    fn pass_one_refreshes_the_locator_of_an_item_edited_in_place() {
        // Another section: its item's locator still passes in place.
        let content = "# A\n\nfirst {>> a <<}\n\n# B\n\nsecond {>> b <<}\n";
        let first = assign(content, &ReferenceMap::default());
        let map = first.write.unwrap();
        let edited = content.replace("{>> a <<}", "{>> a typo fixed <<}");
        let got = assign(&edited, &map);
        assert_eq!(got.ids, first.ids);
        let written = got
            .write
            .expect("the edited item's locator must be refreshed");
        let doc = MrfiDoc::new(&edited);
        assert_eq!(written.entries.0[0].1.mrfi, debug_reference(&doc, 3, 3));
        assert_eq!(written.entries.0[0].1.range, map.entries.0[0].1.range);
        assert_eq!(written.entries.0[1], map.entries.0[1]);
        assert_eq!(assign(&edited, &written).write, None);
    }

    fn stale_entry(file: &str, mrfi: String) -> Entry {
        // Stale range: pass 1 must not adopt it, only the locator can.
        Entry {
            created_at: None,
            orphaned_at: None,
            file: file.to_owned(),
            range: LineRange {
                start_line: 100,
                end_line: 100,
            },
            mrfi,
        }
    }

    #[test]
    fn pass_two_tries_the_closest_stored_reference_first() {
        // Two stored locators both resolve over the item: the coarse one is
        // stored first. The item must take the one that matches its own
        // fresh reference, whatever the storage order.
        let content = "# T\n\nonly {>> b <<}\n";
        let doc = MrfiDoc::new(content);
        let coarse = stale_entry("doc.md", debug_reference(&doc, 1, 3));
        let own = stale_entry("doc.md", debug_reference(&doc, 3, 3));
        let map = ReferenceMap {
            version: VERSION.into(),
            entries: Entries(vec![("rvw_coarse".into(), coarse), ("rvw_own".into(), own)]),
        };
        assert_eq!(assign(content, &map).ids, ["rvw_own"]);
    }

    #[test]
    fn display_ids_are_unique_across_every_file_of_the_map() {
        let minted = assign(DOC, &ReferenceMap::default()).ids;
        let alone = display_ids(&ReferenceMap::default(), &minted);
        assert_eq!(alone[0].len(), 6);
        // Another file holds an id sharing the 6 first characters of minted[0].
        let other = format!("{}{}", &minted[0][..ids::PREFIX.len() + 6], "zzzzzz");
        let map = ReferenceMap {
            version: VERSION.into(),
            entries: Entries(vec![(other, stale_entry("other.md", String::new()))]),
        };
        let shown = display_ids(&map, &minted);
        assert!(shown[0].len() > 6);
        assert!(minted[0][ids::PREFIX.len()..].starts_with(&shown[0]));
        assert_eq!(shown[1], alone[1]);
    }

    #[test]
    fn json_roundtrip_is_byte_stable() {
        let map = assign(DOC, &ReferenceMap::default()).write.unwrap();
        let json = map.to_json();
        assert!(json.starts_with("{\n  \"version\": 1,\n  \"entries\": {\n    \"rvw_"));
        assert_eq!(ReferenceMap::parse(&json).unwrap().to_json(), json);
        assert!(ReferenceMap::parse("{\"nope\":1}").is_err());
    }

    #[test]
    fn new_entries_record_their_creation_only_with_a_clock() {
        let map = assign_at(DOC, &ReferenceMap::default(), NOW).write.unwrap();
        assert!(map.entries.0.iter().all(|(_, e)| e.created_at == Some(NOW)));
        assert_eq!(orphan_marks(&map), [None, None]);
        assert!(
            map.to_json()
                .contains("{\n      \"createdAt\": 1767225600,\n      \"file\"")
        );
        let undated = assign(DOC, &ReferenceMap::default()).write.unwrap();
        assert!(
            undated
                .entries
                .0
                .iter()
                .all(|(_, e)| e.created_at.is_none())
        );
    }

    #[test]
    fn an_entry_no_item_adopts_is_orphaned_until_an_item_adopts_it_again() {
        let map = assign_at(DOC, &ReferenceMap::default(), NOW).write.unwrap();
        let without_b = DOC.replace("second {>> b <<}\n", "");
        let marked = assign_at(&without_b, &map, NOW + 10)
            .write
            .expect("mark persisted");
        assert_eq!(orphan_marks(&marked), [None, Some(NOW + 10)]);
        // Still absent later: the first date is kept, nothing to write.
        assert_eq!(assign_at(&without_b, &marked, NOW + 20).write, None);
        let back = assign_at(DOC, &marked, NOW + 30);
        assert_eq!(back.ids, assign(DOC, &map).ids);
        let back = back.write.expect("cleared mark persisted");
        assert_eq!(orphan_marks(&back), [None, None]);
        assert!(
            back.entries
                .0
                .iter()
                .all(|(_, e)| e.created_at == Some(NOW))
        );
    }

    #[test]
    fn a_file_without_items_orphans_its_entries_only() {
        let mut map = assign_at(DOC, &ReferenceMap::default(), NOW).write.unwrap();
        let other = stale_entry("other.md", String::new());
        map.entries.0.push(("rvw_other".into(), other));
        let got = assign_at("# T\n", &map, NOW + 5);
        assert!(got.ids.is_empty());
        let marks = orphan_marks(&got.write.expect("marks persisted"));
        assert_eq!(marks, [Some(NOW + 5), Some(NOW + 5), None]);
        // Without a clock nothing is marked, as before.
        assert_eq!(assign("# T\n", &map).write, None);
    }

    #[test]
    fn entries_without_a_creation_date_never_get_one() {
        let legacy = assign(DOC, &ReferenceMap::default()).write.unwrap();
        let moved = assign_at(&format!("intro line\n\n{DOC}"), &legacy, NOW);
        let written = moved.write.unwrap();
        assert!(
            written
                .entries
                .0
                .iter()
                .all(|(_, e)| e.created_at.is_none())
        );
    }

    #[test]
    fn purge_removes_orphans_older_than_the_threshold_only() {
        let mut map = assign_at(DOC, &ReferenceMap::default(), NOW).write.unwrap();
        map.entries.0[1].1.orphaned_at = Some(NOW);
        let day = 86_400;
        let (kept, removed) = purge_orphans(&map, NOW + 90 * day - 1, 90 * day);
        assert!(removed.is_empty());
        assert_eq!(kept, map);
        let (kept, removed) = purge_orphans(&map, NOW + 90 * day, 90 * day);
        assert_eq!(removed, [map.entries.0[1].clone()]);
        assert_eq!(kept.entries.0, [map.entries.0[0].clone()]);
        // A zero threshold removes every orphan, never an adopted entry.
        let (kept, removed) = purge_orphans(&map, NOW, 0);
        assert_eq!((kept.entries.0.len(), removed.len()), (1, 1));
    }

    #[test]
    fn entries_of_missing_files_are_marked_orphaned_once() {
        let mut map = assign_at(DOC, &ReferenceMap::default(), NOW).write.unwrap();
        map.entries
            .0
            .push(("rvw_gone".into(), stale_entry("gone.md", String::new())));
        let exists = |f: &str| f == "doc.md";
        assert!(mark_missing_files(&mut map, exists, NOW + 1));
        assert_eq!(orphan_marks(&map), [None, None, Some(NOW + 1)]);
        assert!(!mark_missing_files(&mut map, exists, NOW + 2));
        assert_eq!(orphan_marks(&map), [None, None, Some(NOW + 1)]);
    }

    #[test]
    fn a_duplicated_id_keeps_its_first_position_and_last_entry() {
        let entry = |file: &str| {
            format!(r#"{{"file":"{file}","range":{{"startLine":1,"endLine":1}},"mrfi":"m"}}"#)
        };
        let json = format!(
            r#"{{"version":1,"entries":{{"a":{},"b":{},"a":{}}}}}"#,
            entry("one.md"),
            entry("two.md"),
            entry("three.md")
        );
        let files: Vec<(String, String)> = ReferenceMap::parse(&json)
            .unwrap()
            .entries
            .0
            .into_iter()
            .map(|(id, e)| (id, e.file))
            .collect();
        assert_eq!(
            files,
            [
                ("a".to_string(), "three.md".to_string()),
                ("b".to_string(), "two.md".to_string())
            ]
        );
    }
}
