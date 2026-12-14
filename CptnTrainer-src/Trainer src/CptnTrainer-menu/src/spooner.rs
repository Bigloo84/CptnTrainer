// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The Spooner — the menu side. The port of the heart of Kerosene's
//! Spooner (0.12.0, Kyuhl's object creation): spawn objects by their
//! names from the game's own lists, then move, turn, freeze and delete
//! what you placed. Theirs flies a free camera and drags with the
//! mouse; this one is the menu's own way: the object lands in front of
//! you and the rows adjust it, a quarter meter and fifteen degrees at
//! a time.
//!
//! The split is the mod shop's own: this module builds pages and
//! parses ids on the menu thread; the game thread does every create
//! and move inside the script threads and publishes what the pages
//! show through `SHARED`.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use crate::model::{Item, Kind, Page, Value};

pub(crate) mod data {
    include!("game/objects_data.inc");
}

/// What the menu thread asks the game thread.
#[derive(Clone, Copy)]
pub enum Request {
    /// Spawn the object of model key `key` in front of the player.
    Spawn { key: u64 },
    /// Move the last object a quarter meter: axis 0..2 = x y z.
    Nudge { axis: usize, sign: f32 },
    /// Turn the last object fifteen degrees around z.
    Turn { sign: f32 },
    /// Freeze or release the last object.
    Freeze { on: bool },
    /// Delete the last object placed.
    DeleteLast,
    /// Delete everything the spooner placed.
    ClearAll,
}

/// What the game thread publishes: how many objects the spooner
/// placed and stand in the world, and whether a last one is there
/// for the adjustment rows.
#[derive(Default)]
pub struct SpoonerState {
    /// How many stand in the world right now.
    pub count: usize,
    /// A last-placed object exists for the rows to adjust.
    pub has_last: bool,
    /// The last object is frozen in place.
    pub frozen: bool,
}

/// The shared state: written on the game thread, read on the menu one.
pub static SHARED: Mutex<SpoonerState> = Mutex::new(SpoonerState {
    count: 0,
    has_last: false,
    frozen: false,
});

/// Set when the state changed so the pages rebuild.
pub static DIRTY: AtomicBool = AtomicBool::new(false);

/// The request queue — bounded, the trainer's way.
static REQUESTS: Mutex<VecDeque<Request>> = Mutex::new(VecDeque::new());

/// Asks the game thread; the queue keeps the newest sixteen.
pub fn ask(r: Request) {
    let mut q = REQUESTS.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() >= 16 {
        q.pop_front();
    }
    q.push_back(r);
}

/// The game thread's end of the queue.
pub fn take_requests() -> Vec<Request> {
    let mut q = REQUESTS.lock().unwrap_or_else(|e| e.into_inner());
    q.drain(..).collect()
}

/// Interned strings for the runtime-built labels — the mods' own
/// pattern: leaked, never freed, bounded by what the game ships.
fn intern(text: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::OnceLock;
    static SEEN: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut seen = SEEN.get_or_init(|| Mutex::new(HashSet::new())).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&s) = seen.get(text) {
        return s;
    }
    let leaked: &'static str = Box::leak(text.to_owned().into_boxed_str());
    seen.insert(leaked);
    leaked
}

/// The spooner's pages, following `first` pages already in the menu —
/// the mods' own contract: the root, then one page a category.
pub fn pages(first: usize) -> Vec<Page> {
    let state = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let count = state.count;
    let has_last = state.has_last;
    let frozen = state.frozen;
    drop(state);

    let mut root_items: Vec<Item> = Vec::new();
    // The categories first — spawning is the page's first job.
    for (i, (cat, objects)) in data::OBJECT_CATEGORIES.iter().enumerate() {
        root_items.push(Item::new(
            intern(&format!("go.spooner.cat.{i}")),
            intern(cat),
            intern(&format!("{} objects — each lands in front of you, on the ground.", objects.len())),
            Kind::Submenu(first + 1 + i),
        ));
    }
    // Then the adjustment of what was placed.
    if has_last {
        root_items.push(Item::new(
            "spooner.nudge.x+",
            "Last object — move right",
            "A quarter meter along the world's x.",
            Kind::Action,
        ));
        root_items.push(Item::new(
            "spooner.nudge.x-",
            "Last object — move left",
            "A quarter meter along the world's x.",
            Kind::Action,
        ));
        root_items.push(Item::new(
            "spooner.nudge.y+",
            "Last object — move forward",
            "A quarter meter along the world's y.",
            Kind::Action,
        ));
        root_items.push(Item::new(
            "spooner.nudge.y-",
            "Last object — move back",
            "A quarter meter along the world's y.",
            Kind::Action,
        ));
        root_items.push(Item::new(
            "spooner.nudge.z+",
            "Last object — move up",
            "A quarter meter up.",
            Kind::Action,
        ));
        root_items.push(Item::new(
            "spooner.nudge.z-",
            "Last object — move down",
            "A quarter meter down.",
            Kind::Action,
        ));
        root_items.push(Item::new(
            "spooner.turn.+",
            "Last object — turn left",
            "Fifteen degrees around the vertical.",
            Kind::Action,
        ));
        root_items.push(Item::new(
            "spooner.turn.-",
            "Last object — turn right",
            "Fifteen degrees around the vertical.",
            Kind::Action,
        ));
        root_items.push(Item::new(
            "spooner.freeze",
            if frozen { "Last object — unfreeze" } else { "Last object — freeze in place" },
            "Frozen, nothing moves it — gravity, explosions, you walking through it.",
            Kind::Action,
        ));
        root_items.push(Item::new(
            "spooner.delete",
            "Last object — delete",
            "Removes the last object you placed.",
            Kind::Action,
        ));
    }
    if count > 0 {
        root_items.push(Item::new(
            "spooner.clear",
            "Clear everything placed",
            "Deletes every object the spooner placed, in one press.",
            Kind::Action,
        ));
    }
    if count == 0 && !has_last {
        root_items.push(Item::new(
            "spooner.hint",
            "Nothing placed yet",
            "Pick a category above: the object lands in front of you and the adjustment rows appear here.",
            Kind::Action,
        ));
    }

    let mut out = vec![Page {
        title: "Spooner",
        items: root_items,
    }];
    for (cat, objects) in data::OBJECT_CATEGORIES.iter() {
        let mut items = Vec::with_capacity(objects.len());
        for (key, name) in objects.iter() {
            items.push(Item::new(
                intern(&format!("spooner.spawn.{key:x}")),
                intern(name),
                intern(&format!("Spawn a {name} in front of you.")),
                Kind::Action,
            ));
        }
        out.push(Page {
            title: intern(cat),
            items,
        });
    }
    out
}

/// The value item `id` shows — everything here is actions.
pub fn value(_id: &str) -> Value {
    Value::None
}

/// The menu set item `id`.
pub fn apply(id: &str, _value: Value) -> Result<Option<String>, String> {
    if let Some(hex) = id.strip_prefix("spooner.spawn.") {
        let key = u64::from_str_radix(hex, 16).map_err(|_| "Not an object.".to_string())?;
        ask(Request::Spawn { key });
        return Ok(Some("The object is being made — it lands in front of you.".into()));
    }
    match id {
        "spooner.nudge.x+" => ask(Request::Nudge { axis: 0, sign: 1.0 }),
        "spooner.nudge.x-" => ask(Request::Nudge { axis: 0, sign: -1.0 }),
        "spooner.nudge.y+" => ask(Request::Nudge { axis: 1, sign: 1.0 }),
        "spooner.nudge.y-" => ask(Request::Nudge { axis: 1, sign: -1.0 }),
        "spooner.nudge.z+" => ask(Request::Nudge { axis: 2, sign: 1.0 }),
        "spooner.nudge.z-" => ask(Request::Nudge { axis: 2, sign: -1.0 }),
        "spooner.turn.+" => ask(Request::Turn { sign: 1.0 }),
        "spooner.turn.-" => ask(Request::Turn { sign: -1.0 }),
        "spooner.freeze" => {
            let frozen = SHARED.lock().unwrap_or_else(|e| e.into_inner()).frozen;
            ask(Request::Freeze { on: !frozen });
        }
        "spooner.delete" => ask(Request::DeleteLast),
        "spooner.clear" => ask(Request::ClearAll),
        "spooner.hint" => return Ok(Some("Pick a category — the object lands in front of you.".into())),
        _ => return Err("Not a spooner row.".into()),
    }
    Ok(None)
}

// The generated table is read from a running game on this build,
// every model confirmed valid there.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_objects_cover_the_research_numbers() {
        let total: usize = data::OBJECT_CATEGORIES.iter().map(|(_, o)| o.len()).sum();
        assert_eq!(data::OBJECT_CATEGORIES.len(), 19);
        assert_eq!(total, 4760);
    }

    #[test]
    fn every_key_is_nonzero_and_the_names_are_there() {
        for (_, objects) in data::OBJECT_CATEGORIES {
            for (key, name) in objects.iter() {
                assert_ne!(*key, 0);
                assert!(!name.is_empty());
            }
        }
    }
}
