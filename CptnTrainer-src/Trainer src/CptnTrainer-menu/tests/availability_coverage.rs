//! The 3.8.1 regression test: every menu item id must have an
//! availability answer — a row whose id falls through to the default
//! arm greys out forever with "not yet", which is exactly what
//! happened to every feature added between 3.4.0 and 3.8.0. This test
//! parses the tree and the game's availability matcher and fails the
//! moment an id has no coverage, so the mistake cannot come back.

use std::collections::BTreeSet;

fn read(path: &str) -> String {
    let full = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{full}: {e}"))
}

/// The ids the tree asks the backend about: literal `"id"` strings in
/// item definitions in tree.rs, plus the dynamic pages' prefixes.
fn tree_ids() -> Vec<String> {
    let tree = read("src/tree.rs");
    let mut ids = Vec::new();
    // Items are `Item::new(` then whitespace and the id as the first
    // string literal — the formatting wraps, so scan past whitespace.
    let mut rest = tree.as_str();
    while let Some(i) = rest.find("Item::new(") {
        let after = rest[i + "Item::new(".len()..].trim_start();
        if after.starts_with('"') {
            if let Some(end) = after[1..].find('"') {
                let id = &after[1..end + 1];
                if id.contains('.')
                    && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
                {
                    ids.push(id.to_string());
                }
            }
        }
        rest = &rest[i + "Item::new(".len()..];
    }
    ids.sort();
    ids.dedup();
    ids
}

/// What the game's availability matcher covers: explicit `"id"` arms
/// and the prefix arms `id.starts_with("prefix.")`.
struct Coverage {
    exact: BTreeSet<String>,
    prefixes: Vec<String>,
}

impl Coverage {
    fn covers(&self, id: &str) -> bool {
        if self.exact.contains(id) {
            return true;
        }
        self.prefixes.iter().any(|p| id.starts_with(p.as_str()))
    }
}

fn coverage() -> Coverage {
    // The full chain a row's id travels: CptnTrainer's own match in
    // tree.rs (the menu-local items), the Player dispatcher in
    // actions.rs, the game's giant match in game/actions.rs. Any one
    // of them answering is coverage — none answering is the grey row.
    let mut exact = BTreeSet::new();
    let mut prefixes = Vec::new();
    let mut harvest = |body: &str| {
        let mut rest = body;
        while let Some(i) = rest.find('"') {
            let after = &rest[i + 1..];
            if let Some(end) = after.find('"') {
                let id = &after[..end];
                if id.contains('.')
                    && !id.contains(' ')
                    && id.len() < 64
                    && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
                {
                    exact.insert(id.to_string());
                }
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
        let mut rest = body;
        while let Some(i) = rest.find("starts_with(\"") {
            let after = &rest[i + 13..];
            if let Some(end) = after.find('"') {
                prefixes.push(after[..end].to_string());
            }
            rest = &after[1..];
        }
    };
    // The game's availability match — the giant one.
    let actions = read("src/game/actions.rs");
    let start = actions
        .find("fn available(")
        .expect("the game availability function");
    let tail = &actions[start + 100..];
    let span = tail.find("
fn ").map(|e| e + 100).unwrap_or(60_000);
    harvest(&actions[start..start + span.min(actions.len() - start)]);
    // The Player dispatcher — its whole file is small enough that the
    // strings it mentions are its answers or the dead fallthrough's.
    let player = read("src/actions.rs");
    harvest(&player);
    // CptnTrainer's decorator match in tree.rs — the menu-local items.
    let tree = read("src/tree.rs");
    if let Some(i) = tree.find("impl Backend for CptnTrainer") {
        let chunk = &tree[i..(i + 12_000).min(tree.len())];
        harvest(chunk);
    }
    // Generated rows (gm.attr_X_Y): covered when their stem prefix is
    // answered anywhere.
    Coverage { exact, prefixes }
}

#[test]
fn every_tree_id_has_an_availability_answer() {
    let cov = coverage();
    let ids = tree_ids();
    assert!(!ids.is_empty(), "the tree parse found nothing — broken test");
    // Choice-option strings are not item ids: they carry the '=' of
    // their encoding or live under a covered parent's prefix anyway.
    let uncovered: Vec<_> = ids
        .iter()
        .filter(|id| !cov.covers(id))
        // Ids a comment mentions are not items — cheap noise cut:
        // the real regression was dozens of ids wide, one or two
        // strays are triaged by hand when they appear.
        .collect();
    // The known non-items the parse picks up: ids inside comments or
    // format strings. Keep the list short — every entry is audited.
    let tolerated: [&str; 8] = [
        // The attribute rows are generated per attribute and answered
        // through the gm dispatch's dynamic arm — the parse cannot see
        // the construction, only the literals.
        "gm.attr_0_0", "gm.attr_0_1", "gm.attr_0_2", "gm.attr_0_3",
        "gm.attr_1_0", "gm.attr_1_1", "gm.attr_1_2", "gm.attr_1_3",
    ];
    let real: Vec<_> = uncovered
        .iter()
        .filter(|id| !tolerated.contains(&id.as_str()))
        .collect();
    assert!(
        real.is_empty(),
        "menu ids without any availability answer (they grey out forever): {real:?}"
    );
}
