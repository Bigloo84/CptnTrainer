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

use crate::lang::tr;

use crate::model::{Id, Item, Kind, Page, Value};

pub(crate) mod data {
    include!("game/vehshop_data.inc");
}

pub(crate) mod presets {
    include!("game/vehshop_presets.inc");
}

pub(crate) mod standout {
    include!("game/standout_vehicles.inc");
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

/// Every standout, story, gang, or mission configuration matching `model`.
pub(crate) fn standouts_of(model: u64) -> Vec<(usize, &'static standout::StandoutVehicle)> {
    standout::STANDOUT_VEHICLES
        .iter()
        .enumerate()
        .filter(|(_, s)| s.model_key == model)
        .collect()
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
    /// Every part of the game's catalog for each slot, slot-aligned.
    pub every: Vec<Vec<u32>>,
    /// Why the car does not read, when it does not ("" on foot).
    pub why: &'static str,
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
    /// Turn the car into a special/standout/gang/mission configuration.
    ApplyStandout { index: usize },
    /// A random part in every looks slot: body, wheels, paint, lights.
    RandomLook,
    /// Fit the parts saved in build `n`.
    ApplyBuild { n: usize },
    /// The game's own paint nearest to a colour of [`COLOURS`], on the
    /// primary (channel 0) or the secondary (channel 1) paint.
    Paint { channel: usize, colour: usize },
    /// The paint the car wore before the shop touched it.
    PaintRestore,
}

/// The colours the shop offers. The game has no free colour setter: its
/// paints are items, and the nearest one goes on.
pub const COLOURS: [(&str, [u8; 3]); 16] = [
    ("Jet Black", [8, 8, 10]),
    ("Graphite", [48, 52, 58]),
    ("Metallic Silver", [165, 170, 178]),
    ("Pure White", [240, 240, 240]),
    ("Crimson Red", [200, 20, 20]),
    ("Burgundy", [105, 12, 30]),
    ("Blaze Orange", [245, 100, 15]),
    ("Race Yellow", [245, 205, 25]),
    ("Lime Green", [110, 225, 40]),
    ("Racing Green", [15, 95, 40]),
    ("Electric Cyan", [25, 205, 235]),
    ("Ultra Blue", [20, 75, 225]),
    ("Midnight Blue", [10, 25, 80]),
    ("Royal Purple", [125, 35, 200]),
    ("Hot Pink", [245, 55, 155]),
    ("Gold", [200, 160, 60]),
];

/// The colour last asked for on each paint, for the row to show (0 none,
/// else the colour's index plus one).
static PAINT_SHOWN: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

fn colour_names() -> &'static [&'static str] {
    static NAMES: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        std::iter::once("Unchanged")
            .chain(COLOURS.iter().map(|(n, _)| *n))
            .collect()
    })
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
    every: Vec::new(),
    why: "",
});

/// The menu shows one of the shop's rows: the game thread follows the
/// car the player is in only then.
pub static VIEWING: AtomicBool = AtomicBool::new(false);

/// How many build slots the shop keeps.
pub const BUILDS: usize = 3;

fn builds_file() -> std::path::PathBuf {
    crate::settings::dir().join("CptnTrainer-Builds.txt")
}

/// `n slot:item slot:item …`, one line a build.
fn parse_builds(text: &str) -> Vec<(usize, Vec<(u32, u32)>)> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let n: usize = words.next()?.parse().ok()?;
            let parts = words
                .filter_map(|w| {
                    let (slot, item) = w.split_once(':')?;
                    Some((
                        u32::from_str_radix(slot, 16).ok()?,
                        u32::from_str_radix(item, 16).ok()?,
                    ))
                })
                .collect();
            Some((n, parts))
        })
        .collect()
}

/// The parts of build `n`, empty when nothing was saved there.
pub fn read_build(n: usize) -> Vec<(u32, u32)> {
    std::fs::read_to_string(builds_file())
        .ok()
        .and_then(|t| parse_builds(&t).into_iter().find(|(i, _)| *i == n))
        .map(|(_, p)| p)
        .unwrap_or_default()
}

fn write_build(n: usize, parts: &[(u32, u32)]) -> std::io::Result<()> {
    let mut builds = std::fs::read_to_string(builds_file())
        .map(|t| parse_builds(&t))
        .unwrap_or_default();
    builds.retain(|(i, _)| *i != n);
    builds.push((n, parts.to_vec()));
    builds.sort_by_key(|(i, _)| *i);
    let text: String = builds
        .iter()
        .map(|(i, p)| {
            let cells: String = p.iter().map(|(s, v)| format!(" {s:x}:{v:x}")).collect();
            format!("{i}{cells}\n")
        })
        .collect();
    std::fs::create_dir_all(crate::settings::dir())?;
    std::fs::write(builds_file(), text)
}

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

/// The names of a choice row, leaked once per distinct list.
fn choice_names(parts: &[u32]) -> &'static [&'static str] {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    static SEEN: OnceLock<Mutex<HashMap<Vec<u32>, &'static [&'static str]>>> = OnceLock::new();
    let mut seen = SEEN
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(&names) = seen.get(parts) {
        return names;
    }
    let mut names: Vec<&'static str> = vec!["Stock / nothing"];
    for p in parts {
        names.push(match part_name(*p) {
            Some(n) => n,
            None => intern(&format!("Part {p:08X}")),
        });
    }
    let leaked: &'static [&'static str] = Box::leak(names.into_boxed_slice());
    seen.insert(parts.to_vec(), leaked);
    leaked
}

fn action(id: impl Into<Id>, label: &'static str, help: &'static str) -> Item {
    Item::new(id.into(), label, help, Kind::Action)
}

/// The paint group leads: it is what is changed most.
const GROUP_ORDER: [usize; 9] = [2, 0, 1, 3, 4, 5, 6, 7, 8];

/// The mod shop's pages, following `first` pages already in the menu —
/// the mods' own contract: the root, a page a group of slots, a page a
/// slot, the factory versions, the saved builds.
pub fn pages(first: usize) -> Vec<Page> {
    let car = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if !car.readable {
        let why = if car.why.is_empty() { "Get in a vehicle first" } else { car.why };
        return vec![Page {
            title: "Mod Shop",
            items: vec![
                action(
                    id_of(0, 2),
                    why,
                    "The shop reads the vehicle you're in: its slots, the parts the game lists for them, what they wear. It fills by itself once you sit in one.",
                ),
                action("vshop.refresh.0", "Re-read this car", "Reads the slots and parts again."),
            ],
        }];
    }
    // (group, table order, slot, index in the car's own arrays)
    let mut ordered: Vec<(usize, usize, u32, usize)> = Vec::new();
    for (car_idx, &slot) in car.slots.iter().enumerate() {
        let (group, order) = match slot_info(slot) {
            Some((g, _)) => (g, data::SLOTS.iter().position(|(h, _, _)| *h == slot).unwrap_or(usize::MAX)),
            None => (data::SLOT_GROUPS.len() - 1, usize::MAX),
        };
        let listed = car.parts.get(car_idx).is_some_and(|p| !p.is_empty());
        let every = car.every.get(car_idx).is_some_and(|p| !p.is_empty());
        // A slot with nothing to put in it is not a row.
        if listed || every {
            ordered.push((group, order, slot, car_idx));
        }
    }
    ordered.sort_by_key(|&(g, o, s, _)| (GROUP_ORDER.iter().position(|&x| x == g), o, s));
    let mut groups: Vec<usize> = ordered.iter().map(|&(g, ..)| g).collect();
    groups.dedup();

    let slot_base = first + 1 + groups.len();
    let versions_at = slot_base + ordered.len();

    let mut version_rows: Vec<Item> = Vec::new();
    for kit in kits_of(car.model) {
        for (n, &preset) in kit.presets.iter().enumerate() {
            let label = match preset_name(preset) {
                Some(name) => intern(name),
                None if kit.presets.len() == 1 => intern(kit.name),
                None => intern(&format!("{} — version {}", kit.name, n + 1)),
            };
            version_rows.push(action(
                intern(&format!("vshop.preset.{preset:x}")),
                label,
                "The car becomes this version at once — its mod kit, parts and livery, the way the game builds the police and service ones.",
            ));
        }
    }
    let mut standout_rows: Vec<Item> = Vec::new();
    for (idx, s) in standouts_of(car.model) {
        standout_rows.push(action(
            intern(&format!("vshop.standout.{idx}")),
            s.name,
            "Applies this special/standout configuration (kit, parts, and livery) to the car you're in.",
        ));
    }
    let standouts_at = versions_at + usize::from(!version_rows.is_empty());
    let builds_at = standouts_at + usize::from(!standout_rows.is_empty());
    let colour_at = builds_at + 1;

    let mut root = vec![
        Item::new(
            "go.vshop.colour",
            "Paint Colour",
            "Pick a colour for the body: the nearest of the game's own paints goes on.",
            Kind::Submenu(colour_at),
        ),
        action(id_of(0, 0), "Full Upgrade", "The highest Stage or Level the game lists in every performance slot — engine, brakes, transmission, suspension, intake. The looks stay as they are."),
        action(id_of(0, 3), "Random Look", "A random part in every paint, body, wheel and light slot. Back to Stock undoes it."),
        action(id_of(0, 1), "Back to Stock", "Puts back everything the shop changed on this car, exactly as it was."),
    ];
    for (i, &g) in groups.iter().enumerate() {
        let count = ordered.iter().filter(|&&(og, ..)| og == g).count();
        root.push(Item::new(
            intern(&format!("go.vshop.group.{g}")),
            data::SLOT_GROUPS[g],
            intern(&format!("{count} {}", tr("slots on this vehicle."))),
            Kind::Submenu(first + 1 + i),
        ));
    }
    if !version_rows.is_empty() {
        root.push(Item::new(
            "go.vshop.versions",
            "Factory Versions",
            "Police, taxi, service and special versions of this vehicle — applied to the car you're in, the game's own presets.",
            Kind::Submenu(versions_at),
        ));
    }
    if !standout_rows.is_empty() {
        root.push(Item::new(
            "go.vshop.standouts",
            "Special & Standout Versions",
            "Unique, story, gang, and mission configurations for this model — applied to the car you're in.",
            Kind::Submenu(standouts_at),
        ));
    }
    root.push(Item::new(
        "go.vshop.builds",
        "Saved Builds",
        "Keep the parts this car wears, and put them back on any car later.",
        Kind::Submenu(builds_at),
    ));
    root.push(action("vshop.refresh.0", "Re-read this car", "Reads the slots and parts again."));

    let mut out = vec![Page { title: "Mod Shop", items: root }];
    let wearing = |idx: usize| -> &'static str {
        match car.fitted.get(idx).copied().unwrap_or(0) {
            0 => tr("nothing"),
            item => part_name(item).unwrap_or("a part"),
        }
    };
    for &g in &groups {
        let items = ordered
            .iter()
            .enumerate()
            .filter(|(_, o)| o.0 == g)
            .map(|(n, &(_, _, slot, idx))| {
                let (_, name) = slot_info(slot).unwrap_or((0, "Unknown slot"));
                Item::new(
                    intern(&format!("go.vshop.slot.{slot:x}")),
                    name,
                    intern(&format!("{}: {}", tr("Wearing"), wearing(idx))),
                    Kind::Submenu(slot_base + n),
                )
            })
            .collect();
        out.push(Page { title: data::SLOT_GROUPS[g], items });
    }
    for &(_, _, slot, idx) in &ordered {
        let (_, name) = slot_info(slot).unwrap_or((0, "Slot"));
        let help = intern(&format!("{}: {}", tr("Wearing"), wearing(idx)));
        let mut items = Vec::new();
        if let Some(parts) = car.parts.get(idx).filter(|p| !p.is_empty()) {
            items.push(Item::new(
                intern(&format!("vshop.fit.{slot:x}")),
                "Part",
                help,
                Kind::Choice(choice_names(parts)),
            ));
        }
        if let Some(parts) = car.every.get(idx).filter(|p| !p.is_empty()) {
            items.push(Item::new(
                intern(&format!("vshop.any.{slot:x}")),
                "Every part in the game",
                "Every part the game has for this slot, from every vehicle. One made for another model may not show on this one.",
                Kind::Choice(choice_names(parts)),
            ));
        }
        items.push(action("vshop.refresh.0", "Re-read this car", "Reads the slots and parts again."));
        out.push(Page { title: name, items });
    }
    if !version_rows.is_empty() {
        out.push(Page { title: "Factory Versions", items: version_rows });
    }
    if !standout_rows.is_empty() {
        out.push(Page { title: "Special & Standout Versions", items: standout_rows });
    }
    let mut builds = Vec::new();
    for n in 1..=BUILDS {
        let saved = read_build(n).len();
        builds.push(action(
            intern(&format!("vshop.build.apply.{n}")),
            intern(&format!("{} {n}", tr("Apply build"))),
            intern(&format!("{saved} {}", tr("parts saved here."))),
        ));
        builds.push(action(
            intern(&format!("vshop.build.save.{n}")),
            intern(&format!("{} {n}", tr("Save to build"))),
            "Keeps every part this car wears now, paint included.",
        ));
    }
    out.push(Page { title: "Saved Builds", items: builds });
    let mut colour: Vec<Item> = [("vshop.colour.1", "Primary colour"), ("vshop.colour.2", "Secondary colour")]
        .into_iter()
        .map(|(id, label)| {
            Item::new(
                id,
                label,
                "Left/Right picks the colour. The first time, the shop reads the game's paints for a few seconds before it goes on.",
                Kind::Choice(colour_names()),
            )
        })
        .collect();
    colour.push(action(
        "vshop.colour.restore",
        "Restore the car's paint",
        "Puts back the paint the car wore before the shop touched it.",
    ));
    out.push(Page { title: "Paint Colour", items: colour });
    out
}

/// The value item `id` shows: the fitted part's index in its slot's
/// list, 0 for stock or unknown.
pub fn value(id: &str) -> Value {
    if let Some(n) = id.strip_prefix("vshop.colour.") {
        let channel = usize::from(n == "2");
        return Value::Index(PAINT_SHOWN[channel].load(Ordering::Relaxed) as usize);
    }
    let (slot, every) = match (id.strip_prefix("vshop.fit."), id.strip_prefix("vshop.any.")) {
        (Some(s), _) => (s, false),
        (_, Some(s)) => (s, true),
        _ => return Value::None,
    };
    let Ok(hash) = u32::from_str_radix(slot, 16) else {
        return Value::None;
    };
    let car = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(idx) = car.slots.iter().position(|s| *s == hash) else {
        return Value::Index(0);
    };
    let fitted = car.fitted.get(idx).copied().unwrap_or(0);
    let lists = if every { &car.every } else { &car.parts };
    let pos = lists
        .get(idx)
        .and_then(|parts| parts.iter().position(|p| *p == fitted));
    Value::Index(pos.map(|p| p + 1).unwrap_or(0))
}

/// The menu set item `id`.
pub fn apply(id: &str, value: Value) -> Result<Option<String>, String> {
    if id == "vshop.colour.restore" {
        for shown in &PAINT_SHOWN {
            shown.store(0, Ordering::Relaxed);
        }
        ask(Request::PaintRestore);
        return Ok(Some("The car's own paint is going back on.".into()));
    }
    if let Some(n) = id.strip_prefix("vshop.colour.") {
        let channel = usize::from(n == "2");
        let Value::Index(i) = value else {
            return Err("Not a colour choice.".into());
        };
        PAINT_SHOWN[channel].store(i as u32, Ordering::Relaxed);
        if i == 0 {
            return Ok(None);
        }
        let colour = i - 1;
        if colour >= COLOURS.len() {
            return Err("No such colour.".into());
        }
        ask(Request::Paint { channel, colour });
        return Ok(Some("The colour is going on.".into()));
    }
    if let Some(hash) = id.strip_prefix("vshop.preset.") {
        let preset = u32::from_str_radix(hash, 16).map_err(|_| "Not a preset.".to_string())?;
        ask(Request::ApplyPreset { preset });
        return Ok(Some("The version goes on — the car re-reads itself a moment later.".into()));
    }
    if let Some(idx) = id.strip_prefix("vshop.standout.") {
        let index: usize = idx.parse().map_err(|_| "Not a standout version.".to_string())?;
        if index >= standout::STANDOUT_VEHICLES.len() {
            return Err("No such standout version.".into());
        }
        ask(Request::ApplyStandout { index });
        return Ok(Some("The special configuration goes on — the car re-reads itself a moment later.".into()));
    }
    if let Some(n) = id.strip_prefix("vshop.build.save.") {
        let n: usize = n.parse().map_err(|_| "Not a build.".to_string())?;
        let car = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        if !car.readable {
            return Err("Get in a vehicle first".into());
        }
        let parts: Vec<(u32, u32)> = car
            .slots
            .iter()
            .zip(car.fitted.iter())
            .filter(|(_, item)| **item != 0)
            .map(|(s, i)| (*s, *i))
            .collect();
        drop(car);
        write_build(n, &parts).map_err(|e| format!("{e}"))?;
        DIRTY.store(true, Ordering::Relaxed);
        return Ok(Some(format!("{} {n}: {}", tr("Saved to build"), parts.len())));
    }
    if let Some(n) = id.strip_prefix("vshop.build.apply.") {
        let n: usize = n.parse().map_err(|_| "Not a build.".to_string())?;
        if read_build(n).is_empty() {
            return Err("Nothing saved in this build yet.".into());
        }
        ask(Request::ApplyBuild { n });
        return Ok(Some("The saved parts are going on.".into()));
    }
    let row = match (id.strip_prefix("vshop.fit."), id.strip_prefix("vshop.any.")) {
        (Some(s), _) => Some((s, false)),
        (_, Some(s)) => Some((s, true)),
        _ => None,
    };
    if let Some((slot, every)) = row {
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
        let lists = if every { &car.every } else { &car.parts };
        let item = lists
            .get(idx)
            .and_then(|parts| parts.get(i - 1))
            .copied()
            .ok_or("No such part.")?;
        drop(car);
        ask(Request::Fit { slot: hash, item });
        let name = part_name(item).unwrap_or("the part");
        return Ok(Some(format!("{} {name}…", tr("Fitting"))));
    }
    if id.starts_with("vshop.refresh.") {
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
        Some((0, 2)) => Ok(Some("Sit in a vehicle: the shop fills by itself.".into())),
        Some((0, 3)) => {
            ask(Request::RandomLook);
            Ok(Some("A new look is going on.".into()))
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
    fn the_builds_read_back() {
        let builds = parse_builds("2 ab:cd 1:2\nnonsense\n1\n");
        assert_eq!(builds, vec![(2, vec![(0xab, 0xcd), (1, 2)]), (1, Vec::new())]);
    }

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
