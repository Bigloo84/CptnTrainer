// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The Mod Shop — the menu side. The port of Kerosene's vehshop.cpp
//! (0.11.1, their pull request #133 validated in game on this build):
//! every slot the car has, every part the game lists for it, fitted
//! live with left/right, Full Upgrade on the performance slots and
//! Back to Stock.
//!
//! The split is the trainer's own: this module builds pages and parses
//! ids on the menu thread; the game thread (actions.rs, `vshop_tick`)
//! does every read and fit inside the native pump and publishes what
//! the pages show through `SHARED`. The two never call across.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::model::{Id, Item, Kind, Page, Value};

pub(crate) mod data {
    include!("game/vehshop_data.inc");
}

pub(crate) mod presets {
    include!("game/vehshop_presets.inc");
}

/// The model key is the game's own: the low 64 bits of
/// MurmurHash3_x64_128 (seed 0) of the lower-case model name. The
/// tables are keyed by it ahead of time; this is here so the tests
/// can prove the keys right.
#[cfg(test)]
pub(crate) fn model_key(name: &str) -> u64 {
    fn rotl(x: u64, r: u32) -> u64 {
        x.rotate_left(r)
    }
    let data = name.to_lowercase();
    let bytes = data.as_bytes();
    let len = bytes.len();
    let mut h1: u64 = 0;
    let mut h2: u64 = 0;
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;
    for block in bytes.chunks_exact(16) {
        let mut k1 = u64::from_le_bytes(block[..8].try_into().unwrap());
        let mut k2 = u64::from_le_bytes(block[8..].try_into().unwrap());
        k1 = k1.wrapping_mul(C1);
        k1 = rotl(k1, 31);
        k1 = k1.wrapping_mul(C2);
        h1 ^= k1;
        h1 = rotl(h1, 27);
        h1 = h1.wrapping_add(h2);
        h1 = h1.wrapping_mul(5).wrapping_add(0x52dc_e729);
        k2 = k2.wrapping_mul(C2);
        k2 = rotl(k2, 33);
        k2 = k2.wrapping_mul(C1);
        h2 ^= k2;
        h2 = rotl(h2, 31);
        h2 = h2.wrapping_add(h1);
        h2 = h2.wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }
    let tail = &bytes[bytes.len() / 16 * 16..];
    let rem = len & 15;
    let mut k1: u64 = 0;
    let mut k2: u64 = 0;
    for (j, &b) in tail.iter().enumerate() {
        if j < 8 {
            k1 ^= (b as u64) << (8 * j);
        } else {
            k2 ^= (b as u64) << (8 * (j - 8));
        }
    }
    if rem > 8 {
        k2 = k2.wrapping_mul(C2);
        k2 = rotl(k2, 33);
        k2 = k2.wrapping_mul(C1);
        h2 ^= k2;
    }
    if rem > 0 {
        k1 = k1.wrapping_mul(C1);
        k1 = rotl(k1, 31);
        k1 = k1.wrapping_mul(C2);
        h1 ^= k1;
    }
    h1 ^= len as u64;
    h2 ^= len as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    fn fmix(mut k: u64) -> u64 {
        k ^= k >> 33;
        k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
        k ^= k >> 33;
        k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        k ^= k >> 33;
        k
    }
    h1 = fmix(h1);
    h2 = fmix(h2);
    h1 = h1.wrapping_add(h2);
    h1
}

/// The kits of a model key, when the game files list any for it.
pub(crate) fn kits_of(model: u64) -> &'static [presets::KitRow] {
    presets::MODEL_KITS
        .binary_search_by_key(&model, |(k, _)| *k)
        .ok()
        .map(|i| presets::MODEL_KITS[i].1)
        .unwrap_or(&[])
}

/// A preset's service name when vehicles.txt gives one (police,
/// taxi, military versions).
pub(crate) fn preset_name(hash: u32) -> Option<&'static str> {
    presets::PRESET_NAMES
        .binary_search_by_key(&hash, |(h, _)| *h)
        .ok()
        .map(|i| presets::PRESET_NAMES[i].1)
}

/// The parts a model's other versions carry, by its key.
pub(crate) fn model_parts(model: u64) -> &'static [u32] {
    presets::MODEL_PARTS
        .binary_search_by_key(&model, |(k, _)| *k)
        .ok()
        .map(|i| presets::MODEL_PARTS[i].1)
        .unwrap_or(&[])
}

/// The part names by hash, looked up in the generated table.
pub fn part_name(hash: u32) -> Option<&'static str> {
    data::PART_NAMES
        .binary_search_by_key(&hash, |(h, _)| *h)
        .ok()
        .map(|i| data::PART_NAMES[i].1)
}

/// A slot's group and name from the generated table.
pub fn slot_info(hash: u32) -> Option<(usize, &'static str)> {
    data::SLOTS
        .iter()
        .find(|(h, _, _)| *h == hash)
        .map(|(_, g, n)| (*g, *n))
}

/// What the game thread publishes about the car the player is in:
/// the slots it has, the parts each accepts, what each slot wears.
#[derive(Default)]
pub struct CarState {
    /// The vehicle's two-cell handle, so a stale read never dresses
    /// the wrong car.
    pub vehicle: [u64; 2],
    /// The car has been inspected and answered.
    pub readable: bool,
    /// The slots the game lists for it, in the mod shop's group order.
    pub slots: Vec<u32>,
    /// The parts each slot accepts, slot-aligned with `slots`.
    pub parts: Vec<Vec<u32>>,
    /// The item each slot wears now (0: empty or unknown).
    pub fitted: Vec<u32>,
    /// The mod kit the car was made with.
    pub kit: u32,
    /// The car's model key — the factory versions and the parts of
    /// its other versions are looked up by it.
    pub model: u64,
}

/// What the menu thread asks the game thread to do.
#[derive(Clone, Copy)]
pub enum Request {
    /// Re-read the car (a page opened, or the car may have changed).
    Inspect,
    /// Fit `item` in `slot`, the mod shop's way: what's there off first.
    Fit { slot: u32, item: u32 },
    /// Take off what the slot wears.
    Remove { slot: u32 },
    /// The highest stage everywhere performance.
    FullUpgrade,
    /// Put back everything the shop changed on this car.
    BackToStock,
    /// Turn the car into one of its factory versions: the preset's
    /// kit, parts and livery at once.
    ApplyPreset { preset: u32 },
}

/// The shared state: written on the game thread, read on the menu
/// thread. Requests travel the other way through `REQUESTS`.
pub static SHARED: Mutex<CarState> = Mutex::new(CarState {
    vehicle: [0, 0],
    readable: false,
    slots: Vec::new(),
    parts: Vec::new(),
    fitted: Vec::new(),
    kit: 0,
    model: 0,
});

/// The custom paint channels the menu edits — the game thread reads
/// them when the ask lands. primary R G B, secondary R G B.
pub static PAINT_CHANNELS: [AtomicU32; 6] = [
    AtomicU32::new(200),
    AtomicU32::new(20),
    AtomicU32::new(20),
    AtomicU32::new(12),
    AtomicU32::new(12),
    AtomicU32::new(14),
];
/// Set on every slider move and preset: the paint goes on live.
pub static PAINT_ASKED: AtomicBool = AtomicBool::new(false);
/// The restore ask.
pub static PAINT_RESTORE_ASKED: AtomicBool = AtomicBool::new(false);

/// The request queue — bounded, oldest dropped, the trainer's way.
static REQUESTS: Mutex<VecDeque<Request>> = Mutex::new(VecDeque::new());
/// Set when a fit batch finished: the menu pages rebuild to show it.
pub static DIRTY: AtomicBool = AtomicBool::new(false);
/// The last fit's outcome, for the row's reply (1 took, -1 refused).
pub static LAST_FIT: AtomicU32 = AtomicU32::new(0);

/// Asks the game thread; the queue keeps the newest sixteen, plenty
/// for anything a menu can click.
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

/// The id of item `item` of page `page` — the mods' pattern, the
/// vshop namespace.
fn id_of(page: usize, item: usize) -> Id {
    intern(&format!("vshop.{page}.{item}"))
}

/// `(page, item)` of an id `id_of` made.
pub fn parse(id: &str) -> Option<(usize, usize)> {
    let rest = id.strip_prefix("vshop.")?;
    if rest == "root" {
        return None;
    }
    let (page, item) = rest.split_once('.')?;
    Some((page.parse().ok()?, item.parse().ok()?))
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

/// The mod shop's pages, following `first` pages already in the menu —
/// the mods' own contract. Rebuilt whenever the menu asks: the car is
/// re-inspected at most once a second by the game thread, and an
/// Set the first time the mod shop's pages are built: the paint
/// catalog's probe waits for it — a thousand native probes must not
/// fire by themselves at the trainer's wake, in the game's fragile
/// first minute. The probe is for these pages; it starts with them.
pub static OPENED: AtomicBool = AtomicBool::new(false);

/// Inspect is asked every build so a fresh car shows.
pub fn pages(first: usize) -> Vec<Page> {
    OPENED.store(true, Ordering::Relaxed);
    ask(Request::Inspect);
    let car = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let mut root_items = vec![
        Item::new(
            id_of(0, 0),
            "Full Upgrade",
            "The highest Stage or Level the game lists in every performance slot — engine, brakes, transmission, suspension, intake. The looks stay as they are.",
            Kind::Action,
        ),
        Item::new(
            id_of(0, 1),
            "Back to Stock",
            "Puts back everything the shop changed on this car, exactly as it was.",
            Kind::Action,
        ),
        Item::new(
            "vshop.paint.r1",
            "Primary paint — red",
            "The primary colour, matched live to the nearest of the game's own paints.",
            Kind::Number {
                min: 0.0,
                max: 255.0,
                step: 1.0,
                decimals: 0,
                suffix: "",
            },
        ),
        Item::new(
            "vshop.paint.g1",
            "Primary paint — green",
            "The primary colour's green channel.",
            Kind::Number {
                min: 0.0,
                max: 255.0,
                step: 1.0,
                decimals: 0,
                suffix: "",
            },
        ),
        Item::new(
            "vshop.paint.b1",
            "Primary paint — blue",
            "The primary colour's blue channel.",
            Kind::Number {
                min: 0.0,
                max: 255.0,
                step: 1.0,
                decimals: 0,
                suffix: "",
            },
        ),
        Item::new(
            "vshop.paint.r2",
            "Secondary paint — red",
            "The secondary colour, matched live to the nearest of the game's own paints.",
            Kind::Number {
                min: 0.0,
                max: 255.0,
                step: 1.0,
                decimals: 0,
                suffix: "",
            },
        ),
        Item::new(
            "vshop.paint.g2",
            "Secondary paint — green",
            "The secondary colour's green channel.",
            Kind::Number {
                min: 0.0,
                max: 255.0,
                step: 1.0,
                decimals: 0,
                suffix: "",
            },
        ),
        Item::new(
            "vshop.paint.b2",
            "Secondary paint — blue",
            "The secondary colour's blue channel.",
            Kind::Number {
                min: 0.0,
                max: 255.0,
                step: 1.0,
                decimals: 0,
                suffix: "",
            },
        ),
        Item::new(
            "vshop.paint.restore",
            "Restore the car's paint",
            "Puts back the paint the car wore the first time the shop touched it.",
            Kind::Action,
        ),
    ];
    if !car.readable {
        root_items.push(Item::new(
            id_of(0, 2),
            "Get in a vehicle first",
            "The shop reads the vehicle you're in: its slots, the parts the game lists for them, what they wear.",
            Kind::Action,
        ));
        return vec![Page {
            title: "Mod Shop",
            items: root_items,
        }];
    }
    // The slot pages, in the shop's group order: one item a slot on the
    // root, each slot its page of parts.
    let mut out = Vec::new();
    let mut slot_pages: Vec<(u32, usize)> = Vec::new(); // (slot hash, page index)
    // (group, table order, hash, index in the car's own arrays) — the
    // display sorts by the first two; the reads index by the last, or
    // the wrong slot's parts would show.
    let mut ordered: Vec<(usize, usize, u32, usize)> = Vec::new();
    for (car_idx, &slot) in car.slots.iter().enumerate() {
        let (group, order) = match slot_info(slot) {
            Some((g, _)) => (g, data::SLOTS.iter().position(|(h, _, _)| *h == slot).unwrap_or(usize::MAX)),
            None => (data::SLOT_GROUPS.len() - 1, usize::MAX),
        };
        ordered.push((group, order, slot, car_idx));
    }
    ordered.sort();
    let mut n = 0usize;
    for (_, _, slot, car_idx) in ordered.iter().copied() {
        let idx = car_idx;
        let (_, name) = slot_info(slot).unwrap_or((0, "Unknown slot"));
        let fitted = car.fitted.get(idx).copied().unwrap_or(0);
        let wearing = if fitted != 0 {
            part_name(fitted).unwrap_or("a part")
        } else {
            "nothing"
        };
        let group_name = slot_info(slot).map(|(g, _)| data::SLOT_GROUPS[g]).unwrap_or("Advanced");
        let page_index = first + 1 + n;
        root_items.push(Item::new(
            intern(&format!("go.vshop.slot.{slot:x}")),
            intern(&format!("{group_name} — {name}")),
            intern(&format!("Wearing: {wearing}. Left and right fit the parts the game lists, live.")),
            Kind::Submenu(page_index),
        ));
        slot_pages.push((slot, idx));
        n += 1;
    }
    // Factory Versions: the presets of the model's kits — police,
    // taxi, service and special versions the game builds from them.
    let mut version_rows: Vec<Item> = Vec::new();
    let kits = kits_of(car.model);
    for kit in kits {
        for (n, &preset) in kit.presets.iter().enumerate() {
            let label = match preset_name(preset) {
                Some(name) => intern(name),
                None if kit.presets.len() == 1 => intern(kit.name),
                None => intern(&format!("{} — version {}", kit.name, n + 1)),
            };
            version_rows.push(Item::new(
                intern(&format!("vshop.preset.{preset:x}")),
                label,
                "The car becomes this version at once — its mod kit, parts and livery, the way the game builds the police and service ones.",
                Kind::Action,
            ));
        }
    }
    let versions_page = if version_rows.is_empty() {
        None
    } else {
        Some(first + 1 + n)
    };
    if let Some(page_index) = versions_page {
        root_items.push(Item::new(
            "go.vshop.versions",
            "Factory Versions",
            "Police, taxi, service and special versions of this vehicle — applied to the car you're in, the game's own presets.",
            Kind::Submenu(page_index),
        ));
    }
    out.push(Page {
        title: "Mod Shop",
        items: root_items,
    });

    // The slot pages: one choice row with the parts the game lists —
    // index 0 is always "Stock / nothing", then the parts in the game's
    // own order, named from the catalog.
    for (slot, car_idx) in slot_pages {
        let parts = car.parts.get(car_idx).cloned().unwrap_or_default();
        let fitted = car.fitted.get(car_idx).copied().unwrap_or(0);
        let mut names: Vec<&'static str> = vec!["Stock / nothing"];
        for p in &parts {
            names.push(intern(part_name(*p).unwrap_or(&format!("Part {p:08X}"))));
        }
        let leaked_names: &'static [&'static str] = Box::leak(names.into_boxed_slice());
        let (_, slot_name) = slot_info(slot).unwrap_or((0, "Slot"));
        let help = if fitted != 0 {
            format!(
                "{} — wearing: {}",
                slot_name,
                part_name(fitted).unwrap_or("a part")
            )
        } else {
            format!("{slot_name} — nothing fitted")
        };
        out.push(Page {
            title: intern(slot_name),
            items: vec![
                Item::new(
                    intern(&format!("vshop.fit.{slot:x}")),
                    "Part",
                    intern(&help),
                    Kind::Choice(leaked_names),
                ),
                Item::new(
                    intern(&format!("vshop.refresh.{slot:x}")),
                    "Re-read this car",
                    "The slots and parts are read again — after a game update of the car, or if something looks stale.",
                    Kind::Action,
                ),
            ],
        });
    }
    // The versions page is the last: the slot pages before it keep
    // their first+1..first+n positions.
    if versions_page.is_some() {
        out.push(Page {
            title: "Factory Versions",
            items: version_rows,
        });
    }
    out
}

/// The value item `id` shows: the fitted part's index in its slot's
/// list, 0 for stock or unknown.
pub fn value(id: &str) -> Value {
    if let Some(ch) = id.strip_prefix("vshop.paint.") {
        let idx = match ch {
            "r1" => 0,
            "g1" => 1,
            "b1" => 2,
            "r2" => 3,
            "g2" => 4,
            "b2" => 5,
            _ => return Value::None,
        };
        return Value::Number(f64::from(PAINT_CHANNELS[idx].load(Ordering::Relaxed)));
    }
    if let Some(slot) = id.strip_prefix("vshop.fit.") {
        let Ok(hash) = u32::from_str_radix(slot, 16) else {
            return Value::None;
        };
        let car = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let Some(idx) = car.slots.iter().position(|s| *s == hash) else {
            return Value::Index(0);
        };
        let fitted = car.fitted.get(idx).copied().unwrap_or(0);
        if fitted == 0 {
            return Value::Index(0);
        }
        let pos = car
            .parts
            .get(idx)
            .map(|parts| parts.iter().position(|p| *p == fitted))
            .unwrap_or(None);
        return Value::Index(pos.map(|p| p + 1).unwrap_or(0));
    }
    Value::None
}

/// The menu set item `id`.
pub fn apply(id: &str, value: Value) -> Result<Option<String>, String> {
    if let Some(ch) = id.strip_prefix("vshop.paint.") {
        if ch == "restore" {
            PAINT_RESTORE_ASKED.store(true, Ordering::Relaxed);
            return Ok(Some("The car's own paint goes back on.".into()));
        }
        let idx = match ch {
            "r1" => 0,
            "g1" => 1,
            "b1" => 2,
            "r2" => 3,
            "g2" => 4,
            "b2" => 5,
            _ => return Err("Not a paint row.".into()),
        };
        let Value::Number(v) = value else {
            return Err("Not a channel value.".into());
        };
        PAINT_CHANNELS[idx].store(v.clamp(0.0, 255.0) as u32, Ordering::Relaxed);
        PAINT_ASKED.store(true, Ordering::Relaxed);
        return Ok(None);
    }
    if let Some(hash) = id.strip_prefix("vshop.preset.") {
        let preset = u32::from_str_radix(hash, 16).map_err(|_| "Not a preset.".to_string())?;
        ask(Request::ApplyPreset { preset });
        return Ok(Some("The version goes on — the car re-reads itself a moment later.".into()));
    }
    if let Some(slot) = id.strip_prefix("vshop.fit.") {
        let hash = u32::from_str_radix(slot, 16).map_err(|_| "Not a slot.".to_string())?;
        let Value::Index(i) = value else {
            return Err("Not a part choice.".into());
        };
        if i == 0 {
            ask(Request::Remove { slot: hash });
            return Ok(Some("Back to stock on this slot.".into()));
        }
        let car = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let idx = car.slots.iter().position(|s| *s == hash).ok_or("The car changed.")?;
        let item = car
            .parts
            .get(idx)
            .and_then(|parts| parts.get(i - 1))
            .copied()
            .ok_or("No such part.")?;
        drop(car);
        ask(Request::Fit { slot: hash, item });
        let name = part_name(item).unwrap_or("the part");
        return Ok(Some(format!("Fitting {name}…")));
    }
    if id.strip_prefix("vshop.refresh.").is_some() {
        ask(Request::Inspect);
        return Ok(Some("Re-reading the car.".into()));
    }
    match parse(id) {
        Some((0, 0)) => {
            ask(Request::FullUpgrade);
            Ok(Some("Full upgrade asked: the highest stage in every performance slot.".into()))
        }
        Some((0, 1)) => {
            ask(Request::BackToStock);
            Ok(Some("Back to stock asked.".into()))
        }
        _ => Err("Not a mod shop row.".into()),
    }
}


// The keys in the generated tables are the game's own — proven here
// against the models vehicles.txt keys explicitly, and every table
// sorted, or the binary searches would lie.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_keys_are_the_games_own() {
        // vehicles.txt keys these models explicitly.
        assert_eq!(model_key("lowline"), 0xE72C_8698_3FEF_4C16);
        assert_eq!(model_key("apc"), 0x3E44_C05A_19E2_EBBD);
        assert_eq!(model_key("blast"), 0xFDA9_BEA1_D416_F987);
        assert_eq!(model_key("bison1800"), 0x0900_32E0_9079_F6FE);
    }

    #[test]
    fn the_preset_tables_are_sorted_for_the_binary_searches() {
        let keys: Vec<u64> = presets::MODEL_KITS.iter().map(|(k, _)| *k).collect();
        assert!(keys.windows(2).all(|w| w[0] < w[1]));
        let names: Vec<u32> = presets::PRESET_NAMES.iter().map(|(h, _)| *h).collect();
        assert!(names.windows(2).all(|w| w[0] < w[1]));
        let parts: Vec<u64> = presets::MODEL_PARTS.iter().map(|(k, _)| *k).collect();
        assert!(parts.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn the_kits_cover_the_research_numbers() {
        // Kerosene's extraction on this build: 365 kits and 3 344
        // presets over the models.
        let kits: usize = presets::MODEL_KITS.iter().map(|(_, k)| k.len()).sum();
        let count: usize = presets::MODEL_KITS
            .iter()
            .flat_map(|(_, k)| k.iter())
            .map(|k| k.presets.len())
            .sum();
        assert_eq!(kits, 365);
        assert_eq!(count, 3344);
        // lowline is in there with its police kit.
        let lowline = kits_of(model_key("lowline"));
        assert!(!lowline.is_empty());
        // The police Lowline's presets are named.
        assert_eq!(preset_name(0x25A2_17E7), Some("Police Lowline"));
    }
}
