// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The menu tree: every page and item with its id, label and help text. This is where a row is
//! added (its translation goes in `lang`, what it does in `game::actions`).
//!
//! ============================================================================
//! CptnTrainer
//! Created by CptnMath
//!
//! Created by CptnMath for CptnTrainer.
//!
//! You are welcome to learn from, reference, and build upon this project.
//! If you use, modify, redistribute, or include any part of this code in
//! your own project, please give proper credit.
//!
//! Attribution is appreciated:
//! - Credit: CptnMath
//! - Original project: CptnTrainer
//! - GitHub: https://github.com/CptnMathh/CptnTrainer
//!
//! Please do not claim this project or its original code as your own.
//!
//! If you share a project based on CptnTrainer, please mention the original
//! author and link back to the original repository.
//!
//! Thanks for respecting the work behind this project.
//!
//! ============================================================================
//! Copyright (c) 2026 CptnMath
//! ============================================================================

use std::sync::atomic::Ordering;

use crate::actions::GameActions;
use crate::knobs::{self, Cap};
use crate::model::{Backend, Id, Item, Kind, Page, Value};

const MAIN: usize = 0;
const PLAYER: usize = 1;
const VEHICLE: usize = 2;
const SPAWN: usize = 3;
const WEAPONS: usize = 4;
const WORLD: usize = 5;
const WX_TIME: usize = 6;
const TELEPORT: usize = 7;
const MISC: usize = 8;
const SETTINGS: usize = 9;
const DISPLAY: usize = 10;
const MENU: usize = 11;
const TP_CITIES: usize = 12;
const TP_CARDS: usize = 13;
const TP_WAND: usize = 14;
const SPAWN_CARS: usize = 15;
const SPAWN_BIKES: usize = 16;
const SPAWN_BOATS: usize = 17;
const SPAWN_AIR: usize = 18;
const SPAWN_TRUCKS: usize = 19;
const SPAWN_EMERGENCY: usize = 20;
const SPAWN_OTHER: usize = 21;
const SPAWN_CAR_SUV: usize = 22;
const SPAWN_CAR_MUSCLE: usize = 23;
const SPAWN_CAR_RACE: usize = 24;
const SPAWN_CAR_SUPER: usize = 25;
const SPAWN_CAR_OFFROAD: usize = 26;
const SPAWN_CAR_CITY: usize = 27;
const SPAWN_CAR_OTHER: usize = 28;
const SPAWN_BIKE_BICYCLE: usize = 29;
const SPAWN_BIKE_MOTO: usize = 30;
const SPAWN_EMERGENCY_ARMY: usize = 31;
const SPAWN_EMERGENCY_SERVICES: usize = 32;
const OTHER: usize = 33;
const TP_UNIQUE: usize = 34;
const TP_SHOP: usize = 35;
const TP_EASTER: usize = 36;
/// The Weapons page's one sub-page per catalog category
/// `weapon_catalog.inc` order).
const WPN_FIRST: usize = 37;
const WPN_PAGES: usize = 14;
/// The Weapon page's "Give Weapon" sub-page: the catalog's categories.
const WPN_GIVE: usize = WPN_FIRST + WPN_PAGES;
/// The per-character stats pages under Player attributes
/// and criminal record, one page each).
const LUCIA_STATS: usize = WPN_GIVE + 1;
const JASON_STATS: usize = WPN_GIVE + 2;
/// The Keypad & Safe Codes page (the CE table's list).
const CODES: usize = JASON_STATS + 1;
/// The "Other" spawn page's variant pages: a name several models
/// share gets one page each, every model its own row.
const SPAWN_V_TRAILER: usize = CODES + 1;
const SPAWN_V_BOAT_TRAILER: usize = CODES + 2;
const SPAWN_V_BAGGAGE_TRAILER: usize = CODES + 3;
/// Player's kept-up abilities, off the main page.
const PLAYER_ABILITIES: usize = SPAWN_V_BAGGAGE_TRAILER + 1;
/// Vehicle's kept-up toggles, off the main page.
const VEHICLE_MODS: usize = PLAYER_ABILITIES + 1;
/// The Boats, Aircraft and Motorcycles spawn sub-categories.
const SPAWN_BOAT_BIG: usize = VEHICLE_MODS + 1;
const SPAWN_BOAT_MID: usize = SPAWN_BOAT_BIG + 1;
const SPAWN_BOAT_SMALL: usize = SPAWN_BOAT_MID + 1;
const SPAWN_AIR_HELI: usize = SPAWN_BOAT_SMALL + 1;
const SPAWN_AIR_BIG: usize = SPAWN_AIR_HELI + 1;
const SPAWN_AIR_MID: usize = SPAWN_AIR_BIG + 1;
const SPAWN_AIR_SMALL: usize = SPAWN_AIR_MID + 1;
const SPAWN_BIKE_OFFROAD: usize = SPAWN_AIR_SMALL + 1;
const SPAWN_BIKE_CRUISER: usize = SPAWN_BIKE_OFFROAD + 1;
const SPAWN_BIKE_STANDARD: usize = SPAWN_BIKE_CRUISER + 1;

/// The Lua mods' page, when the mods run (`crate::mods`): the first page
/// after CptnTrainer's own, and the mods' pages follow it.
/// The People page: body-switching and the rest of the NPC side.
const PEOPLE: usize = SPAWN_BIKE_STANDARD + 1;
const TP_SLOTS: usize = PEOPLE + 1;
const PLAYER_WANTED: usize = TP_SLOTS + 1;
const VEHICLE_CARE: usize = PLAYER_WANTED + 1;
const MISC_CAMERA: usize = VEHICLE_CARE + 1;
/// The Fun page: presets, superpowers, chaos.
const FUN: usize = MISC_CAMERA + 1;
/// Vehicle > the speedometer's dedicated page.
const SPEEDOMETER: usize = FUN + 1;
/// Vehicle > My vehicle, Vehicle > Controls, Misc > Story helpers.
const VEHICLE_CONTROLS: usize = SPEEDOMETER + 1;
const MISC_STORY: usize = VEHICLE_CONTROLS + 1;
/// People > the ten named character model slots.
/// People > the built-in, searchable model catalogue.
const PEOPLE_MODEL_ROOT: usize = MISC_STORY + 1;
const PEOPLE_MODEL_FILTERS: usize = PEOPLE_MODEL_ROOT + 1;
const PEOPLE_MODEL_FIRST: usize = PEOPLE_MODEL_FILTERS + 1;
/// One catalogue tree's pages: the people categories, the animal
/// families' own filter page, and one page per animal family.
const PEOPLE_MODEL_COUNT: usize =
    crate::peds::PED_CATEGORIES.len() + 1 + crate::peds::ANIMAL_CATEGORIES.len();
/// The spawn-only copy of the catalogue, right after the play one.
const SPAWN_MODEL_ROOT: usize = PEOPLE_MODEL_FIRST + PEOPLE_MODEL_COUNT;
const SPAWN_MODEL_FILTERS: usize = SPAWN_MODEL_ROOT + 1;
const SPAWN_MODEL_FIRST: usize = SPAWN_MODEL_FILTERS + 1;
/// Player > Character & money > Body shape: the root page and its six
/// body part pages, in `bodyshape::CONTROLS` group order.
const BODY_SHAPE: usize = SPAWN_MODEL_FIRST + PEOPLE_MODEL_COUNT;
const BODY_GROUP_FIRST: usize = BODY_SHAPE + 1;
/// Weather & Time > More weather types: the index page and the six
/// group pages (classic, the four seasons, mission).
const WX_MORE: usize = BODY_GROUP_FIRST + crate::game::bodyshape::GROUPS;
const WX_GROUP_FIRST: usize = WX_MORE + 1;
/// Fun > Sandbox: the physics toys.
const SANDBOX: usize = WX_GROUP_FIRST + 6;
/// Spawn vehicle > Special & Standout: the root page and its five category pages.
const SPAWN_SPECIAL: usize = SANDBOX + 1;
const SPAWN_SPECIAL_FIRST: usize = SPAWN_SPECIAL + 1;
const EMOTE_HUD: usize = SPAWN_SPECIAL_FIRST + 5;
pub const MODS: usize = EMOTE_HUD + 1;

/// The weapon catalog's category names, in `weapon_catalog.inc` order.
const WPN_CATS: [&str; WPN_PAGES] = [
    "Pistols",
    "Revolvers",
    "Submachine Guns",
    "Shotguns",
    "Assault Rifles",
    "Tactical Rifles",
    "Sniper Rifles",
    "Machine Guns",
    "Launchers",
    "Explosives",
    "Special",
    "Melee",
    "Sports",
    "Equipment",
];

/// The weapon sub-pages' items, built once: the catalog's `&'static`
/// names and 32-bit keys become menu items whose ids carry the key
/// (`gm.weapon_<key>`).
fn weapon_pages() -> &'static [Vec<Item>] {
    static PAGES: std::sync::OnceLock<Vec<Vec<Item>>> = std::sync::OnceLock::new();
    PAGES.get_or_init(|| {
        let mut pages = vec![Vec::new(); WPN_CATS.len()];
        for &(hash, name, category) in crate::game::weapon_catalog() {
            let category = category as usize;
            if category >= pages.len() {
                continue;
            }
            let id: &'static str = Box::leak(format!("gm.weapon_{hash:08X}").into_boxed_str());
            let label: &'static str = Box::leak(name.to_string().into_boxed_str());
            pages[category].push(Item::new(
                id,
                label,
                "Gives this weapon to the current character; the weapon slots are cleared first.",
                Kind::Action,
            ));
        }
        pages
    })
}

/// The body shape part pages' rows, built once: every control of
/// `game::bodyshape::CONTROLS` becomes a percent row whose id carries
/// its key (`player.bodyctl.<key>`), on its body part's page.
fn body_pages() -> &'static [Vec<Item>] {
    static PAGES: std::sync::OnceLock<Vec<Vec<Item>>> = std::sync::OnceLock::new();
    PAGES.get_or_init(|| {
        let mut pages = vec![Vec::new(); crate::game::bodyshape::GROUPS];
        for c in crate::game::bodyshape::CONTROLS.iter() {
            let id: &'static str =
                Box::leak(format!("player.bodyctl.{}", c.key).into_boxed_str());
            pages[c.group as usize].push(Item::new(
                id,
                c.label,
                "Right is more, left is less; 0 is the character's own. Kept on the body every frame — saved for Jason, Lucia and the saved body swap.",
                Kind::Number {
                    min: -100.0,
                    max: 150.0,
                    step: 5.0,
                    decimals: 0,
                    suffix: "%",
                },
            ));
        }
        pages
    })
}

/// The named people and animal models, grouped by the source list's
/// filters. `play` picks the row action: becoming the model or only
/// spawning it nearby.
/// The catalogue label for a model — moved to the peds module, the
/// presence uses it too.
fn npc_label(model: &str, keep_tail: bool) -> String {
    crate::peds::npc_label(model, keep_tail)
}


fn ped_catalog_pages(play: bool) -> &'static [Vec<Item>] {
    static PLAY: std::sync::OnceLock<Vec<Vec<Item>>> = std::sync::OnceLock::new();
    static SPAWN: std::sync::OnceLock<Vec<Vec<Item>>> = std::sync::OnceLock::new();
    let cell = if play { &PLAY } else { &SPAWN };
    cell.get_or_init(|| {
        crate::peds::PED_CATEGORIES
            .iter()
            .copied()
            .chain(crate::peds::ANIMAL_CATEGORIES)
            .map(|category| {
                // The menu carries no game proper nouns: the rows are
                // numbered within their category page, in the source
                // list's stable order.
                crate::peds::all()
                    .iter()
                    .filter(|model| model.category == category)
                    .map(|model| {
                        let pretty: &'static str =
                            Box::leak(npc_label(model.name, true).into_boxed_str());
                        let (id_prefix, help) = if play {
                            ("people.model_", "Play as this model. The title checks it before loading.")
                        } else {
                            ("people.spawnped_", "Spawn this model nearby as a plain person. The title checks it before loading.")
                        };
                        Item::new(
                            Box::leak(format!("{id_prefix}{:016X}", model.key).into_boxed_str()),
                            pretty,
                            help,
                            Kind::Action,
                        )
                    })
                    .collect()
            })
            .collect()
    })
}

/// Frame-rate caps offered: the title's own pace, frames a second, none.
const CAPS: [&str; 8] = ["Game", "30", "40", "60", "90", "120", "144", "None"];
/// The drift tyre tier choice's names, in the game assets' order.
const DRIFT_TIERS: [&str; 5] = ["Tier 1", "Tier 2", "Tier 3", "Tier 4", "Tier 5"];

/// The engine power row's multipliers — Off is the game's own engine.
/// The ladder is the title's cheat scale's, x1.5 to x50.
/// The weather choice labels — the list itself lives with the
/// internal names in the game module, so the two never drift out of
/// order.
use crate::game::WEATHER_LABELS as WEATHERS;

const BOOST_MULTS: [&str; 8] = ["Off", "x1.5", "x2", "x3", "x5", "x10", "x25", "x50"];
const BRAKE_POWERS: [&str; 4] = ["Stock", "x2", "x3", "Instant"];
const MENU_SLOWMO_MODES: [&str; 4] = ["Off", "Half speed", "Quarter speed", "Paused"];
const RAIN_NAMES: [&str; 6] = [
    "Weather Decides",
    "None",
    "Drizzle",
    "Light Rain",
    "Rain",
    "Heavy Rain",
];
const WIND_NAMES: [&str; 6] = [
    "Weather Decides",
    "Calm",
    "Breeze",
    "Windy",
    "Strong",
    "Gale",
];
const DENSITY_NAMES: [&str; 7] = [
    "None",
    "x0.25",
    "x0.5",
    "x0.75",
    "Normal",
    "x1.5",
    "x2",
];
const GRAVITY_NAMES: [&str; 4] = ["Normal", "Low", "Very Low", "None"];
const SBX_GUN_NAMES: [&str; 9] = ["Off", "Freeze", "Gravity", "Ragdoll", "Delete", "Money", "Slingshot", "Teleport", "Vehicle"];
const SEA_NAMES: [&str; 9] = [
    "Normal",
    "+2 m",
    "+5 m",
    "+10 m",
    "+20 m",
    "+40 m",
    "-2 m",
    "-5 m",
    "-10 m",
];
const SNOW_NAMES: [&str; 6] = [
    "Off",
    "Flurries",
    "Light",
    "Medium",
    "Heavy",
    "Blizzard",
];

const LAYOUTS: [&str; 3] = ["Base", "New Controller", "New PC"];
const TOGGLE_STYLES: [&str; 2] = ["ON / OFF", "CheckBox"];
const PALETTES: [&str; 3] = ["Discord", "Base", "GTA 6 New"];
/// The New PC layout's own colour themes, in the same order: the
/// classic grey and orange, the GTA 6 sunset, the retro look.
const PC_PALETTES: [&str; 3] = ["Classic", "GTA", "Old School"];
const BANNERS: [&str; 2] = ["Old", "New"];
const DENSITIES: [&str; 2] = ["Compact", "Comfortable"];
/// The pad backends: automatic reads XInput and Windows.Gaming.Input
/// together — an Xbox pad answers through the first, a DualSense, a
/// DualShock 4 or a Switch Pro through the second, no switching needed.
/// The other two choices force one backend each.
const PAD_INPUTS: [&str; 3] = ["Automatic", "DualSens Controller", "Xbox Controller"];
/// The criminal status choice's names (the CE table's modes).
const CRIM_MODES: [&str; 5] = [
    "Natural",
    "Psycho (1/4)",
    "Violent (2/4)",
    "Hardened (3/4)",
    "Professional (4/4)",
];

const fn toggle(id: Id, label: &'static str, help: &'static str) -> Item {
    Item::new(id, label, help, Kind::Toggle)
}
const fn action(id: Id, label: &'static str, help: &'static str) -> Item {
    Item::new(id, label, help, Kind::Action)
}
const fn page(id: Id, label: &'static str, help: &'static str, to: usize) -> Item {
    Item::new(id, label, help, Kind::Submenu(to))
}

/// One spawn item for a vehicle of the roster. The menu carries no
/// game proper nouns: rows are numbered within their class page
/// (`prefix` is the class's singular tag, `n` the row's number there).
fn vehicle_item(v: &crate::vehicles::Vehicle, _prefix: &str, _n: usize) -> Item {
    Item::new(
        Box::leak(format!("spawn.model.{}", v.model).into_boxed_str()),
        Box::leak(v.name.to_string().into_boxed_str()),
        Box::leak(format!("Asks the title's spawn for \"{}\".", v.model).into_boxed_str()),
        Kind::Action,
    )
}

fn variant_item(v: &crate::vehicles::Vehicle, _prefix: &str, _n: usize) -> Item {
    Item::new(
        Box::leak(format!("spawn.model.{}", v.model).into_boxed_str()),
        Box::leak(format!("{} ({})", v.name, v.model).into_boxed_str()),
        Box::leak(format!("Asks the title's spawn for \"{}\".", v.model).into_boxed_str()),
        Kind::Action,
    )
}

/// A car's body style, guessed from its name (the classes are the
/// title's own guesses; tell me which file a model under and it moves).
fn car_class(name: &str) -> &'static str {
    let n = name.to_lowercase();
    const HAS: &[(&str, &str)] = &[
        // Off-road first: these names also say "truck" or "suv".
        ("bfin", "Off-road"),
        ("kamacho", "Off-road"),
        ("riata", "Off-road"),
        ("sandking", "Off-road"),
        ("technical", "Off-road"),
        ("insurgent", "Off-road"),
        ("caracara", "Off-road"),
        ("blazer", "Off-road"),
        ("outlaw", "Off-road"),
        ("rebel", "Off-road"),
        ("squaddie", "Off-road"),
        ("bodhi", "Off-road"),
        ("dune", "Off-road"),
        ("boor", "Off-road"),
        ("menacer", "Off-road"),
        // SUVs and crossovers.
        ("cavalcade", "SUVs"),
        ("granger", "SUVs"),
        ("habenero", "SUVs"),
        ("huntley", "SUVs"),
        ("patriot", "SUVs"),
        ("radi", "SUVs"),
        ("seminole", "SUVs"),
        ("toros", "SUVs"),
        ("xls", "SUVs"),
        ("cognoscenti", "SUVs"),
        ("dubsta", "SUVs"),
        ("fq2", "SUVs"),
        ("landstalker", "SUVs"),
        ("paleto", "SUVs"),
        ("rocoto", "SUVs"),
        ("rumpo", "SUVs"),
        ("sadler", "SUVs"),
        ("schafter", "SUVs"),
        ("solar", "SUVs"),
        ("warrener", "SUVs"),
        ("baller", "SUVs"),
        ("contender", "SUVs"),
        ("dorado", "SUVs"),
        ("yosemite", "SUVs"),
        ("everon", "SUVs"),
        ("roundwood", "SUVs"),
        ("zion", "SUVs"),
        ("astron", "SUVs"),
        ("draugur", "SUVs"),
        ("jefferies", "SUVs"),
        ("tahoma", "SUVs"),
        ("futo", "SUVs"),
        ("mesa", "SUVs"),
        // Supercars first: the fastest names win over "sports".
        ("osiris", "Supercars"),
        ("zentorno", "Supercars"),
        ("t20", "Supercars"),
        ("prototipo", "Supercars"),
        ("italirsx", "Supercars"),
        ("italigtb", "Supercars"),
        ("nero", "Supercars"),
        ("pariah", "Supercars"),
        ("reaper", "Supercars"),
        ("tyrus", "Supercars"),
        ("entity xf", "Supercars"),
        ("vacca", "Supercars"),
        ("infernus", "Supercars"),
        ("turismo", "Supercars"),
        ("sultan rs", "Supercars"),
        ("jester rr", "Supercars"),
        ("comet sr", "Supercars"),
        ("elegy rh8", "Supercars"),
        ("pfister", "Supercars"),
        ("emerus", "Supercars"),
        ("lazer", "Supercars"),
        ("thrax", "Supercars"),
        ("tigon", "Supercars"),
        ("visione", "Supercars"),
        ("ninef", "Supercars"),
        ("811", "Supercars"),
        // Muscle.
        ("hermes", "Muscle"),
        ("manana", "Muscle"),
        ("primo", "Muscle"),
        ("gauntlet", "Muscle"),
        ("blade", "Muscle"),
        ("stanier", "Muscle"),
        ("slamvan", "Muscle"),
        ("hellion", "Muscle"),
        ("tampa", "Muscle"),
        ("buccaneer", "Muscle"),
        ("tulip", "Muscle"),
        ("chavos", "Muscle"),
        ("vamos", "Muscle"),
        ("walton", "Muscle"),
        ("chino", "Muscle"),
        ("impaler", "Muscle"),
        ("rhapsody", "Muscle"),
        ("surfer", "Muscle"),
        ("hotring", "Muscle"),
        ("pigalle", "Muscle"),
        ("euros", "Muscle"),
        ("sabre", "Muscle"),
        ("ruiner", "Muscle"),
        ("vigero", "Muscle"),
        ("virgo", "Muscle"),
        ("washington", "Muscle"),
        ("yankton", "Muscle"),
        ("sabregt", "Muscle"),
        ("phoenix", "Muscle"),
        ("nightshade", "Muscle"),
        ("clique", "Muscle"),
        ("deviant", "Muscle"),
        ("stafford", "Muscle"),
        // Sports cars and GTs.
        ("banshee", "Race cars"),
        ("elegy", "Race cars"),
        ("comet", "Race cars"),
        ("jester", "Race cars"),
        ("massacro", "Race cars"),
        ("specter", "Race cars"),
        ("sultan", "Race cars"),
        ("vectre", "Race cars"),
        ("zr350", "Race cars"),
        ("dominator", "Race cars"),
        ("jugular", "Race cars"),
        ("tempesta", "Race cars"),
        ("coquette", "Race cars"),
        ("feltzer", "Race cars"),
        ("furoregt", "Race cars"),
        ("mamba", "Race cars"),
        ("neo", "Race cars"),
        ("omnis", "Race cars"),
        ("rapid gt", "Race cars"),
        ("seven", "Race cars"),
        ("superd", "Race cars"),
        ("tailgater", "Race cars"),
        ("torero", "Race cars"),
        ("brawler", "Race cars"),
        ("felon", "Race cars"),
        ("kuruma", "Race cars"),
        ("entity", "Race cars"),
        ("calico", "Race cars"),
        ("ninef", "Race cars"),
    ];
    // City compacts: the small runabouts by name.
    const CITY: &[&str] = &[
        "premier",
        "faction",
        "ingot",
        "issi",
        "panto",
        "pony",
        "rhapsody",
        "stanier",
        "weevil",
        "brioso",
        "blista",
        "prairie",
        "surge",
        "cogcognoscenti",
        "cog55",
        "futo",
        "jester",
        "kanjo",
        "panto",
        "rhapsody",
        "surge",
        "weevil",
        "youga",
        "bison",
        "dilettante",
        "emperor",
        "fugitive",
        "glendale",
        "ingot",
        "issi",
        "premier",
        "prairie",
        "rhapsody",
        "stanier",
        "surge",
        "weevil",
    ];
    for (key, class) in HAS {
        if n.contains(key) {
            return class;
        }
    }
    for key in CITY {
        if n.contains(key) {
            return "City cars";
        }
    }
    "Other cars"
}

/// Bicycles among the two-wheelers, by model and name: "Bicycles" or
/// "Motos". The bicycle names carry bike/bmx/velo or are the few
/// exact models; everything else is a motorcycle.
fn bike_class(v: &crate::vehicles::Vehicle) -> &'static str {
    const SUB: &[&str] = &[
        "bike",
        "bmx",
        "tribike",
        "velo",
        "bicycle",
        "fatbike",
        "mtb",
        "fixer",
        "fixter",
        "aerobike",
        "lombike",
        "pulsebike",
        "shiftefane",
    ];
    let m = v.model.to_lowercase();
    if SUB.iter().any(|k| m.contains(k))
        || matches!(m.as_str(), "blazer" | "scorcher" | "cruiser" | "tuff")
    {
        "Bicycles"
    } else {
        "Motorcycle"
    }
}

/// A motorcycle's class among the "Motorcycles & bicycles" kind, by
/// model name: the dirt bikes, the sportbikes, the cruisers and the
/// rest of the standards and scooters. Bicycles are `bike_class`'s.
fn moto_class(v: &crate::vehicles::Vehicle) -> &'static str {
    let m = v.model.to_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| m.contains(k));
    if has(&["enduro", "cliffhanger", "sanchez", "manchez", "avarus"]) {
        "Off-road"
    } else if has(&[
        "alvinov1",
        "ragno",
        "fcr",
        "sovereign",
        "carbonrs",
        "nightblade",
        "sfb1000",
        "thrust",
        "vindicator",
        "bati",
        "chimera",
        "sanctus",
    ]) {
        "Sport"
    } else if has(&[
        "cruiser",
        "crusher",
        "zombieb",
        "bagger",
        "daemon",
        "chiron",
        "peyote",
        "sandstorm",
    ]) {
        "Cruisers"
    } else {
        "Standard"
    }
}

/// A boat's size class, by name: the big hulls (yachts, the airboat,
/// the patrol ship), the small craft (kayaks, dinghies, inflatables,
/// jet skis) and the mid-size runabouts in between.
fn boat_class(v: &crate::vehicles::Vehicle) -> &'static str {
    let m = v.model.to_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| m.contains(k));
    if has(&["fortune", "marquis", "airgator", "coastguard"]) {
        "Big"
    } else if has(&[
        "kayak",
        "dinghy",
        "nepa",
        "inflatable",
        "skivvy",
        "lurepredator",
        "speeder",
        "squalo",
        "dingus",
        "seashark",
        "azure",
        "sedna",
    ]) {
        "Small"
    } else {
        "Mid"
    }
}

/// An aircraft's class, by model: the rotorcraft, the jets, the
/// mid-size planes and the small ones.
fn air_class(v: &crate::vehicles::Vehicle) -> &'static str {
    let m = v.model.to_lowercase();
    const HELI: &[&str] = &[
        "buzzard",
        "maverick",
        "polmav",
        "valkyrie",
        "cargobob",
        "annihilator",
        "frogger",
        "swift",
        "volatus",
        "seasparrow",
        "supervolito",
    ];
    if HELI.iter().any(|k| m.contains(k)) {
        "Helicopters"
    } else if m.starts_with("jet") {
        "Big planes"
    } else if m.starts_with("duster") || has_any(&m, &["dodo", "streamer"]) {
        "Small planes"
    } else {
        "Mid planes"
    }
}

fn has_any(hay: &str, keys: &[&str]) -> bool {
    keys.iter().any(|k| hay.contains(k))
}

/// Army vehicles among the emergency kind, by model name: the
/// military airframes, armour and transports; the rest are the
/// services' (police, fire, medical, rescue).
fn is_army(v: &crate::vehicles::Vehicle) -> bool {
    const ARMY: &[&str] = &[
        "valkyrie",
        "apc",
        "brigade",
        "cargobob",
        "lazer",
        "rhino",
        "ridgway",
        "buzzard",
        "hunter",
        "savanna",
        "annihilator",
        "akula",
        "crusader",
        "savage",
        "khanjali",
        "thruster",
        "volatol",
        "halftrack",
        "barrage",
        "oppressor",
    ];
    let m = v.model.to_lowercase();
    ARMY.iter().any(|k| m.contains(k))
}

/// One action per bundled spot (`crate::spots`): the ids, labels and
/// helps are made once and kept for the program's life.
fn spot_items(which: &str, spots: &[crate::spots::Spot], prefix: &str) -> Vec<Item> {
    spots
        .iter()
        .enumerate()
        .map(|(i, spot)| {
            let n = i + 1;
            Item::new(
                Box::leak(format!("{prefix}.{n}").into_boxed_str()),
                Box::leak(spot.name.clone().into_boxed_str()),
                Box::leak(format!("Teleport to {which} spot {n}.").into_boxed_str()),
                Kind::Action,
            )
        })
        .collect()
}

/// The extended weather types' rows, built once: each of the 133
/// types beyond the main list becomes an action on its group's page,
/// its id carrying the type's own name (`weather.more.<id>`).
fn weather_group_pages() -> &'static [Vec<Item>; 6] {
    static PAGES: std::sync::OnceLock<[Vec<Item>; 6]> = std::sync::OnceLock::new();
    PAGES.get_or_init(|| {
        let mut pages: [Vec<Item>; 6] = Default::default();
        for &(id, label, group) in crate::game::WEATHER_EXTRA.iter() {
            if !(1..=6).contains(&group) {
                continue;
            }
            let item_id: &'static str =
                Box::leak(format!("weather.more.{id}").into_boxed_str());
            let help: &'static str = Box::leak(
                format!("{} weather ({id}), forced now and kept.", crate::game::WEATHER_GROUPS[group])
                    .into_boxed_str(),
            );
            pages[group - 1].push(Item::new(item_id, label, help, Kind::Action));
        }
        pages
    })
}

/// The pages; the first is the main menu.
pub fn pages() -> Vec<Page> {
    let mut pages = vec![
        Page {
            title: "",
            items: Vec::new()
        };
        MODS
    ];
    pages[MAIN] = Page {
        title: "Main menu",
        items: vec![
            action(
                "menu.favourites",
                "Favourites",
                "Your starred rows in one page: H, the pad's right-stick click or the middle mouse click on any row adds or removes it here. J or the pad's left-stick click pins a row instead — its value is kept and applied at the next start.",
            ),
            page(
                "go.player",
                "Player",
                "God mode, wanted level, noclip, abilities, money and stats.",
                PLAYER,
            ),
            page(
                "go.vehicle",
                "Vehicle",
                "Spawn, protect, repair, tune and drive vehicles.",
                VEHICLE,
            ),
            page(
                "go.people",
                "NPC",
                "Play as a person, manage bodyguards, spawn people and save character slots.",
                PEOPLE,
            ),
            page(
                "go.weapons",
                "Weapon",
                "Weapons by category, then ammunition.",
                WEAPONS,
            ),
            page(
                "go.teleport",
                "Teleport",
                "The waypoint, the mission objective, saved positions and every place.",
                TELEPORT,
            ),
            page(
                "go.world",
                "World",
                "ESP through walls, clearing the area, pedestrians, police and the map.",
                WORLD,
            ),
            page(
                "go.wx_time",
                "Weather & Time",
                "The weather, then the time of day.",
                WX_TIME,
            ),
            page(
                "go.fun",
                "Fun",
                "Presets, flight, superpowers and chaos.",
                FUN,
            ),
            page(
                "go.misc",
                "Misc",
                "Screenshots, keypad and safe codes, and the rest.",
                MISC,
            ),
            page(
                "go.settings",
                "Settings",
                "Display settings and the menu itself.",
                SETTINGS,
            ),
        ],
    };
    pages[PLAYER] = Page {
        title: "Player",
        items: vec![
            toggle("player.god", "God mode", "The player takes no damage."),
            toggle(
                "player.never_wanted",
                "Never wanted",
                "The police never come after the player.",
            ),
            Item::new(
                "player.wanted",
                "Wanted level",
                "Set the wanted level directly — up to six stars with the ceiling raised.",
                Kind::Number {
                    min: 0.0,
                    max: 6.0,
                    step: 1.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            action("player.heal", "Heal and armour", "Full health and armour."),
            toggle(
                "gm.noclip",
                "Noclip",
                "WASD or left stick to move, Space/Ctrl or triggers up/down, Shift triple speed. Right stick stays on the camera. Follows the camera; moves the vehicle when occupied.",
            ),
            toggle(
                "player.invisible",
                "Invisible",
                "Ghost mode: others cannot see you, everyone ignores you and the wanted level is frozen and cleared.",
            ),
            page(
                "go.player_abilities",
                "Abilities",
                "Stamina, invisibility, regenerations and the rest.",
                PLAYER_ABILITIES,
            ),
            page(
                "go.player_wanted",
                "Character & money",
                "Cash, bank, criminal status, relationship and the two leads' stats.",
                PLAYER_WANTED,
            ),
            // step of the number grants that much cash
            // action("gm.moneydump", "Dump money registries", "Writes the title's currency and reward descriptor tables to the log."),
        ],
    };
    pages[PLAYER_ABILITIES] = Page {
        title: "Player abilities",
        items: vec![
            toggle(
                "player.stamina",
                "Unlimited stamina",
                "Run and swim without tiring.",
            ),
            toggle(
                "player.no_ragdoll",
                "No ragdoll",
                "The player does not fall over (tested on foot; vehicles not tested).",
            ),
            toggle(
                "player.damage_proofs",
                "Damage proofs",
                "Bullets, fire and explosions do not hurt you.",
            ),
            toggle(
                "player.no_fall_damage",
                "No fall damage",
                "Falls do not hurt.",
            ),
            toggle(
                "player.unflinching",
                "No hit reactions",
                "Hits, bumps and blasts do not stagger you (unflinching).",
            ),
            toggle(
                "player.fast_run",
                "Fast run",
                "Sprint up to half again as fast (x1.5; the write is verified on this build first).",
            ),
            toggle(
                "player.focus",
                "Unlimited focus",
                "The concentration meter stays active.",
            ),
            toggle(
                "player.long_breath",
                "Extended breathing",
                "Underwater breath multiplier.",
            ),
            toggle(
                "player.noiseless",
                "Noiseless",
                "Everyone ignores the player: nobody flees, stares or reacts (the wanted level still works — Invisible covers that).",
            ),
            toggle(
                "player.regen",
                "Fast health regen",
                "A moment and a half after the last hit, health climbs back: empty to full in about 13 seconds.",
            ),
            toggle(
                "player.super_jump",
                "Super jump",
                "Jumps climb to the height below. You cannot be hurt or knocked down from the take-off until a second after landing, and you land on your feet.",
            ),
            Item::new(
                "player.jump_height",
                "Jump height",
                "How high a super jump goes, in metres (a normal jump is about one).",
                Kind::Number {
                    min: 2.0,
                    max: 50.0,
                    step: 1.0,
                    decimals: 0,
                    suffix: " m",
                },
            ),
        ],
    };
    pages[LUCIA_STATS] = Page {
        title: "Lucia stats",
        items: vec![
            Item::new(
                "gm.attr_0_0",
                "Max Health",
                "Attribute 1: max health rank, steps of 10.",
                Kind::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            Item::new(
                "gm.attr_0_1",
                "Max Stamina",
                "Attribute 2: max stamina rank, steps of 10.",
                Kind::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            Item::new(
                "gm.attr_0_2",
                "Attribute 3",
                "Attribute 3: rank, steps of 10.",
                Kind::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            Item::new(
                "gm.attr_0_3",
                "Max Focus",
                "Attribute 4: max focus rank, steps of 10.",
                Kind::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
        ],
    };
    pages[JASON_STATS] = Page {
        title: "Jason stats",
        items: vec![
            Item::new(
                "gm.attr_1_0",
                "Max Health",
                "Attribute 1: max health rank, steps of 10.",
                Kind::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            Item::new(
                "gm.attr_1_1",
                "Max Stamina",
                "Attribute 2: max stamina rank, steps of 10.",
                Kind::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            Item::new(
                "gm.attr_1_2",
                "Attribute 3",
                "Attribute 3: rank, steps of 10.",
                Kind::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            Item::new(
                "gm.attr_1_3",
                "Max Focus",
                "Attribute 4: max focus rank, steps of 10.",
                Kind::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
        ],
    };
    pages[CODES] = Page {
        title: "Keypad & Safe Codes",
        items: crate::actions::KEYPAD_CODES
            .iter()
            .enumerate()
            .map(|(i, (name, _))| {
                Item::new(
                    Box::leak(format!("code.{i}").into_boxed_str()),
                    Box::leak(name.to_string().into_boxed_str()),
                    "Enter shows the code.",
                    Kind::Action,
                )
            })
            .collect(),
    };
    pages[VEHICLE] = Page {
        title: "Vehicle",
        items: vec![
            page(
                "go.spawn",
                "Spawn vehicle",
                "Pick a kind of vehicle to spawn.",
                SPAWN,
            ),
            toggle(
                "spawn.inside",
                "Get in after spawn",
                "You take the driver's seat as soon as the spawned vehicle lands.",
            ),
            toggle(
                "vehicle.god",
                "Indestructible",
                "The current vehicle takes no damage.",
            ),
            action("vehicle.repair", "Repair", "Fix the current vehicle."),
            action(
                "vehicle.flip",
                "Flip upright",
                "Put the current vehicle back on its wheels.",
            ),
            action(
                "vehicle.summon_last",
                "Summon last vehicle",
                "Teleports your last driven vehicle 4 m in front of you.",
            ),
            action(
                "vehicle.warp_nearest",
                "Hop into nearest vehicle",
                "Warps you into the driver's seat of the closest vehicle within 100 m.",
            ),
            toggle(
                "vehicle.autopilot",
                "Autopilot to waypoint",
                "The car drives you to the map waypoint on its own; press again to take the wheel back.",
            ),
            page(
                "go.speedometer",
                "Speedometer",
                "Mode, display style and interface colour for the vehicle speedometer.",
                SPEEDOMETER,
            ),
            page(
                "go.vehicle_mods",
                "Performance",
                "Top speed, engine and brake power, nitro, fuel, drift and tyres.",
                VEHICLE_MODS,
            ),
            page(
                "go.vehicle_stunts",
                "Driving & stunts",
                "Jumps, dashes, doors, seatbelt, keys and tracker.",
                VEHICLE_CARE,
            ),
            page(
                "go.vehicle_look",
                "Look & physics",
                "See-through, invisible, no collision, no gravity.",
                VEHICLE_CONTROLS,
            ),
        ],
    };
    pages[SPEEDOMETER] = Page {
        title: "Speedometer",
        items: vec![
            Item::new(
                "vehicle.speedo",
                "Mode",
                "None hides it. Basic shows the vehicle's real speed. Complete adds engine RPM and the engaged gear read from the powertrain.",
                Kind::Choice(&SPEEDO_MODES),
            ),
            Item::new(
                "vehicle.speedo_style",
                "Display type",
                "Luxury sports-car digital layout with a continuous performance rail and discreet gear and RPM readouts.",
                Kind::Choice(&SPEEDO_STYLES),
            ),
            Item::new(
                "vehicle.speedo_colour",
                "Interface colour",
                "The accent colour used by the speedometer gauges, bars and interface.",
                Kind::Choice(&SPEEDO_COLOURS),
            ),
            Item::new(
                "vehicle.speedo_text_colour",
                "Text colour",
                "The colour used by the speedometer numbers and text readouts.",
                Kind::Choice(&SPEEDO_COLOURS),
            ),
            Item::new(
                "vehicle.speedo_units",
                "Speed unit",
                "Choose whether the speedometer displays kilometres per hour or miles per hour.",
                Kind::Choice(&SPEEDO_UNITS),
            ),
            Item::new(
                "vehicle.speedo_refresh",
                "Refresh rate",
                "How often the speedometer overlay is redrawn. Lower rates save CPU; higher rates make the needle smoother.",
                Kind::Choice(&SPEEDO_REFRESH_RATES),
            ),
        ],
    };
    pages[VEHICLE_MODS] = Page {
        title: "Performance",
        items: vec![
            toggle(
                "vehicle.top_speed",
                "Unlock Top speed",
                "The top speed cap times ten — effectively uncapped, the physics may not survive it. Off is the game's own cap.",
            ),
            Item::new(
                "vehicle.boost",
                "Engine power",
                "The engine's power multiplier — stronger acceleration and pull, held every frame in every vehicle you drive.",
                Kind::Choice(&BOOST_MULTS),
            ),
            Item::new(
                "vehicle.brake_power",
                "Brake power",
                "The brakes bite harder — x2, x3 or instant: the car stops dead the moment you brake.",
                Kind::Choice(&BRAKE_POWERS),
            ),
            toggle(
                "vehicle.nitro",
                "Nitro",
                "Installs the nitro mod on the vehicle and keeps it charged; every new vehicle gets it while on.",
            ),
            toggle(
                "vehicle.fuel",
                "Infinite fuel",
                "Fuel and nitro never run out.",
            ),
            toggle(
                "vehicle.drift",
                "Drift tyres",
                "Fits the game's drift tyre mod on the vehicle you use; every new vehicle gets it while on. Off puts the vehicle's own tyres back when they were saved. Tuner-compatible vehicles accept it, others may refuse it outside the mod shop.",
            ),
            Item::new(
                "vehicle.drift_tier",
                "Drift Level",
                "Which of the game's five drift tyres is fitted — applied while Drift tyres is on, refitted when changed.",
                Kind::Choice(&DRIFT_TIERS),
            ),
            Item::new(
                "vehicle.steer_bias",
                "Steering bias",
                "The steering pulled to one side — negative leans left, positive right; applies to the current vehicle.",
                Kind::Number {
                    min: -1.0,
                    max: 1.0,
                    step: 0.1,
                    decimals: 1,
                    suffix: "",
                },
            ),
            toggle(
                "vehicle.wip_tyres",
                "Tyres never burst",
                "The vehicle's tyres cannot burst.",
            ),
        ],
    };
    pages[VEHICLE_CARE] = Page {
        title: "Driving & stunts",
        items: vec![
            action(
                "vehicle.launch",
                "Launch forward",
                "Pushes the vehicle to 30 m/s at once.",
            ),
            action(
                "vehicle.dashfwd",
                "Dash forward",
                "The vehicle is kicked ahead along its nose — Menyoo's stunt, a burst of speed on demand.",
            ),
            action(
                "vehicle.bigjump",
                "Big jump",
                "The vehicle leaps into the air, nose up — clears traffic, walls, most of a block.",
            ),
            action(
                "vehicle.sidejump",
                "Side jump",
                "The vehicle hops sideways — a dodge, right of the way it faces.",
            ),
            action(
                "vehicle.stop_dead",
                "Stop dead",
                "The vehicle halts on the spot.",
            ),
            toggle(
                "vehicle.burnout",
                "Burnout",
                "The vehicle spins its tyres in place, held while on.",
            ),
            action(
                "vehicle.bring_nearest",
                "Bring nearest vehicle",
                "The closest vehicle within 60 m is moved 3 m in front of you, on its wheels.",
            ),
            action(
                "vehicle.doors",
                "Doors open/shut",
                "Any door open shuts them all, otherwise they all open — hood and trunk too.",
            ),
            action(
                "vehicle.break_doors",
                "Break doors off",
                "Tears every door off the current vehicle.",
            ),
            toggle(
                "vehicle.seatbelt",
                "Seatbelt",
                "Never thrown through the windscreen.",
            ),
            toggle(
                "vehicle.no_key",
                "No key needed",
                "The vehicle you're in never asks for the Key Cloner: its engine starts at once — stolen or spawned, every vehicle you enter while on.",
            ),
            action(
                "vehicle.remove_tracker",
                "Remove tracker",
                "Strips the anti-theft tracker from the car you are in or next to — it is yours to keep or sell.",
            ),
            action(
                "vehicle.clean",
                "Wash vehicle",
                "Washes all dirt off the current vehicle.",
            ),
            toggle(
                "vehicle.always_clean",
                "Keep vehicle clean",
                "Automatically keeps the current vehicle spotless while driving.",
            ),
            Item::new(
                "vehicle.dirt",
                "Dirt level",
                "Set dirt level on the current vehicle (0 spotless to 15 muddy).",
                Kind::Number {
                    min: 0.0,
                    max: 15.0,
                    step: 1.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            toggle(
                "vehicle.lock_doors",
                "Lock doors",
                "Locks or unlocks the doors of the current vehicle.",
            ),
        ],
    };
    pages[VEHICLE_CONTROLS] = Page {
        title: "Look & physics",
        items: vec![
            Item::new(
                "vehicle.opacity",
                "Opacity",
                "How see-through the current vehicle is — 100% is its own look, lower fades it.",
                Kind::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 5.0,
                    decimals: 0,
                    suffix: "%",
                },
            ),
            toggle(
                "vehicle.invisible",
                "Invisible vehicle",
                "The current vehicle cannot be seen.",
            ),
            toggle(
                "vehicle.no_collision",
                "No collision",
                "The current vehicle passes through everything.",
            ),
            toggle(
                "vehicle.gravity_off",
                "No gravity",
                "The current vehicle floats as if weightless.",
            ),
        ],
    };
    pages[PEOPLE] = Page {
        title: "NPC",
        items: vec![
            action(
                "people.play_nearest",
                "Play as nearest person",
                "Become the closest person within 10 m — never a story character, never mid-mission or mid-cutscene.",
            ),
            action(
                "people.back_to_me",
                "Back to yourself",
                "Return to your own body after playing as someone else.",
            ),
            toggle(
                "people.save_bodyswap",
                "Save Body Swap",
                "On: the person you play as is written to the settings file and comes back next session. Off: nothing is saved. Playing as Jason or Lucia never counts as a swap — they are the title's own leads.",
            ),
            page(
                "go.people_models",
                "Play as NPC",
                "Browse named people and animals by category, then switch into a model.",
                PEOPLE_MODEL_ROOT,
            ),
            page(
                "go.people_spawn_models",
                "Spawn NPC",
                "The same catalogue, but the model spawns nearby as a plain person — you keep your body.",
                SPAWN_MODEL_ROOT,
            ),
            Item::new(
                "people.guards",
                "Spawn bodyguards",
                "Left/Right picks how many, Enter spawns them: armed, they follow you on foot and into your car.",
                Kind::Choice(&GUARD_COUNTS),
            ),
            Item::new(
                "people.guards_dismiss",
                "Dismiss bodyguards",
                "Send the bodyguards away.",
                Kind::Action,
            ),
            toggle(
                "people.story_killable",
                "Story characters killable",
                "Lifts the protection of story characters near you — they can be hurt and killed like anyone. Off puts the protection back.",
            ),
        ],
    };
    pages[SPAWN] = Page {
        title: "Spawn vehicle",
        items: vec![
            page("go.spawn_cars", "Cars", "Cars and compacts.", SPAWN_CARS),
            page(
                "go.spawn_bikes",
                "Motorcycles & Bicycles",
                "Motorcycles and bicycles.",
                SPAWN_BIKES,
            ),
            page(
                "go.spawn_boats",
                "Boats",
                "Boats and jet skis.",
                SPAWN_BOATS,
            ),
            page(
                "go.spawn_air",
                "Aircraft",
                "Planes and helicopters.",
                SPAWN_AIR,
            ),
            page(
                "go.spawn_trucks",
                "Trucks & utility",
                "Trucks, vans and work vehicles.",
                SPAWN_TRUCKS,
            ),
            page(
                "go.spawn_emergency",
                "Army & Emergency",
                "Military, police, fire and medical.",
                SPAWN_EMERGENCY,
            ),
            page(
                "go.spawn_special",
                "Special & Standout",
                "Story, gang, mission, and unique custom vehicles.",
                SPAWN_SPECIAL,
            ),
            page("go.spawn_other", "Other", "The rest.", SPAWN_OTHER),
        ],
    };
    pages[SPAWN_BIKES] = Page {
        title: "Motorcycles & Bicycles",
        items: vec![
            page(
                "go.spawn_bike_bicycle",
                "Bicycles",
                "Bicycles and e-bikes.",
                SPAWN_BIKE_BICYCLE,
            ),
            page(
                "go.spawn_bike_moto",
                "Sport bikes",
                "Sportbikes and superbikes.",
                SPAWN_BIKE_MOTO,
            ),
            page(
                "go.spawn_bike_offroad",
                "Off-road",
                "Dirt bikes and enduros.",
                SPAWN_BIKE_OFFROAD,
            ),
            page(
                "go.spawn_bike_cruiser",
                "Cruisers",
                "Cruisers, baggers and choppers.",
                SPAWN_BIKE_CRUISER,
            ),
            page(
                "go.spawn_bike_standard",
                "Standard",
                "Standards, scooters and mopeds.",
                SPAWN_BIKE_STANDARD,
            ),
        ],
    };
    pages[SPAWN_BOATS] = Page {
        title: "Boats",
        items: vec![
            page(
                "go.spawn_boat_big",
                "Big boats",
                "Yachts, the airboat and the patrol ship.",
                SPAWN_BOAT_BIG,
            ),
            page(
                "go.spawn_boat_mid",
                "Mid boats",
                "Runabouts and cruisers.",
                SPAWN_BOAT_MID,
            ),
            page(
                "go.spawn_boat_small",
                "Small boats",
                "Kayaks, dinghies, inflatables and jet skis.",
                SPAWN_BOAT_SMALL,
            ),
        ],
    };
    pages[SPAWN_AIR] = Page {
        title: "Aircraft",
        items: vec![
            page(
                "go.spawn_air_heli",
                "Helicopters",
                "Rotorcraft.",
                SPAWN_AIR_HELI,
            ),
            page(
                "go.spawn_air_big",
                "Big planes",
                "Jets and airliners.",
                SPAWN_AIR_BIG,
            ),
            page(
                "go.spawn_air_mid",
                "Mid planes",
                "Commute, cargo and twin props.",
                SPAWN_AIR_MID,
            ),
            page(
                "go.spawn_air_small",
                "Small planes",
                "Ultralights, crop dusters and seaplanes.",
                SPAWN_AIR_SMALL,
            ),
        ],
    };
    pages[SPAWN_EMERGENCY] = Page {
        title: "Army & Emergency",
        items: vec![
            page(
                "go.spawn_army",
                "Army",
                "Military vehicles and aircraft.",
                SPAWN_EMERGENCY_ARMY,
            ),
            page(
                "go.spawn_emergency_services",
                "Emergency",
                "Police, fire, medical and rescue.",
                SPAWN_EMERGENCY_SERVICES,
            ),
        ],
    };
    // One action per vehicle of each kind: Enter asks the title's spawn
    // for the model's key. Boats, aircraft and motorcycles split into
    // their size/class sub-pages below; trucks stay flat.
    {
        let mut of_kind: Vec<_> = crate::vehicles::VEHICLES
            .iter()
            .filter(|v| v.kind == "Trucks, vans & utility")
            .collect();
        pages[SPAWN_TRUCKS] = Page {
            title: "Trucks, vans & utility",
            items: of_kind
                .drain(..)
                .enumerate()
                .map(|(i, v)| vehicle_item(v, "Utility", i + 1))
                .collect(),
        };
    }
    for (to, class) in [
        (SPAWN_BOAT_BIG, "Big"),
        (SPAWN_BOAT_MID, "Mid"),
        (SPAWN_BOAT_SMALL, "Small"),
    ] {
        pages[to] = Page {
            title: Box::leak(format!("{} boats", class).into_boxed_str()),
            items: crate::vehicles::VEHICLES
                .iter()
                .filter(|v| v.kind == "Boats" && boat_class(v) == class)
                .enumerate()
                .map(|(i, v)| vehicle_item(v, "Boat", i + 1))
                .collect(),
        };
    }
    for (to, class) in [
        (SPAWN_AIR_HELI, "Helicopters"),
        (SPAWN_AIR_BIG, "Big planes"),
        (SPAWN_AIR_MID, "Mid planes"),
        (SPAWN_AIR_SMALL, "Small planes"),
    ] {
        pages[to] = Page {
            title: Box::leak(class.to_string().into_boxed_str()),
            items: crate::vehicles::VEHICLES
                .iter()
                .filter(|v| v.kind == "Aircraft" && air_class(v) == class)
                .enumerate()
                .map(|(i, v)| {
                    vehicle_item(v, if class == "Helicopters" { "Helicopter" } else { "Plane" }, i + 1)
                })
                .collect(),
        };
    }
    // "Other" groups the trailer families into one page each, by
    // model prefix (the longest first — "trailerboats" before
    // "trailer"): the flat list showed rows with no way to tell them
    // apart.
    const VARIANTS: &[(&str, usize, &str, &str)] = &[
        (
            "Trailer",
            SPAWN_V_TRAILER,
            "zzz_never",
            "The box, car, food, fuel and tipper trailers.",
        ),
        (
            "Boat Trailer",
            SPAWN_V_BOAT_TRAILER,
            "trailerboats",
            "The five boat-hauling trailers.",
        ),
        (
            "Baggage Trailer",
            SPAWN_V_BAGGAGE_TRAILER,
            "trailerbaggage",
            "The two baggage trailers.",
        ),
    ];
    /// Which trailer family a model belongs to: the boat and baggage
    /// prefixes win over the plain "trailer" catch-all.
    fn variant_family(v: &crate::vehicles::Vehicle) -> Option<&'static str> {
        if v.kind != "Other" {
            return None;
        }
        if v.model.starts_with("trailerboats") {
            return Some("Boat Trailer");
        }
        if v.model.starts_with("trailerbaggage") {
            return Some("Baggage Trailer");
        }
        if v.model.starts_with("trailer") {
            return Some("Trailer");
        }
        None
    }
    let mut other: Vec<Item> = crate::vehicles::VEHICLES
        .iter()
        .filter(|v| v.kind == "Other" && variant_family(v).is_none())
        .enumerate()
        .map(|(i, v)| vehicle_item(v, "Misc", i + 1))
        .collect();
    for (name, to, slug, help) in VARIANTS {
        let count = crate::vehicles::VEHICLES
            .iter()
            .filter(|v| variant_family(v) == Some(*name))
            .count();
        other.push(Item::new(
            Box::leak(format!("go.spawn_v_{slug}").into_boxed_str()),
            Box::leak(format!("{name} ({count})").into_boxed_str()),
            *help,
            Kind::Submenu(*to),
        ));
        let variants: Vec<_> = crate::vehicles::VEHICLES
            .iter()
            .filter(|v| variant_family(v) == Some(*name))
            .collect();
        pages[*to] = Page {
            title: Box::leak(name.to_string().into_boxed_str()),
            items: variants
                .into_iter()
                .enumerate()
                .map(|(i, v)| variant_item(v, name, i + 1))
                .collect(),
        };
    }
    pages[SPAWN_OTHER] = Page {
        title: "Other",
        items: other,
    };
    pages[SPAWN_BIKE_BICYCLE] = Page {
        title: "Bicycles",
        items: crate::vehicles::VEHICLES
            .iter()
            .filter(|v| v.kind == "Motorcycles & bicycles" && bike_class(v) == "Bicycles")
            .enumerate()
            .map(|(i, v)| vehicle_item(v, "Bicycle", i + 1))
            .collect(),
    };
    for (to, class) in [
        (SPAWN_BIKE_MOTO, "Sport"),
        (SPAWN_BIKE_OFFROAD, "Off-road"),
        (SPAWN_BIKE_CRUISER, "Cruisers"),
        (SPAWN_BIKE_STANDARD, "Standard"),
    ] {
        pages[to] = Page {
            title: Box::leak(format!("{} bikes", class).into_boxed_str()),
            items: crate::vehicles::VEHICLES
                .iter()
                .filter(|v| {
                    v.kind == "Motorcycles & bicycles"
                        && bike_class(v) == "Motorcycle"
                        && moto_class(v) == class
                })
                .enumerate()
                .map(|(i, v)| vehicle_item(v, class.trim_end_matches('s'), i + 1))
                .collect(),
        };
    }
    pages[SPAWN_EMERGENCY_ARMY] = Page {
        title: "Army",
        items: crate::vehicles::VEHICLES
            .iter()
            .filter(|v| v.kind == "Army & Emergency" && is_army(v))
            .enumerate()
            .map(|(i, v)| vehicle_item(v, "Army", i + 1))
            .collect(),
    };
    pages[SPAWN_EMERGENCY_SERVICES] = Page {
        title: "Emergency",
        items: crate::vehicles::VEHICLES
            .iter()
            .filter(|v| v.kind == "Army & Emergency" && !is_army(v))
            .enumerate()
            .map(|(i, v)| vehicle_item(v, "Emergency", i + 1))
            .collect(),
    };
    // Cars by body style: the names are guesses at the title's classes,
    // tell me which file a model under and it moves.
    pages[SPAWN_CARS] = Page {
        title: "Cars",
        items: vec![
            page(
                "go.spawn_car_suv",
                "SUVs",
                "Sport-utility vehicles.",
                SPAWN_CAR_SUV,
            ),
            page(
                "go.spawn_car_muscle",
                "Muscle",
                "V8 muscle cars.",
                SPAWN_CAR_MUSCLE,
            ),
            page(
                "go.spawn_car_race",
                "Race cars",
                "Track and race machinery.",
                SPAWN_CAR_RACE,
            ),
            page(
                "go.spawn_car_super",
                "Supercars",
                "The fastest supercars.",
                SPAWN_CAR_SUPER,
            ),
            page(
                "go.spawn_car_offroad",
                "Off-road",
                "Trucks and buggies for the dirt.",
                SPAWN_CAR_OFFROAD,
            ),
            page(
                "go.spawn_car_city",
                "City cars",
                "Compacts, sedans and coupes.",
                SPAWN_CAR_CITY,
            ),
            page(
                "go.spawn_car_other",
                "Other cars",
                "The rest of the cars.",
                SPAWN_CAR_OTHER,
            ),
        ],
    };
    for (to, class) in [
        (SPAWN_CAR_SUV, "SUVs"),
        (SPAWN_CAR_MUSCLE, "Muscle"),
        (SPAWN_CAR_RACE, "Race cars"),
        (SPAWN_CAR_SUPER, "Supercars"),
        (SPAWN_CAR_OFFROAD, "Off-road"),
        (SPAWN_CAR_CITY, "City cars"),
        (SPAWN_CAR_OTHER, "Other cars"),
    ] {
        let prefix = match class {
            "SUVs" => "SUV",
            "Race cars" => "Race",
            "Supercars" => "Ultra",
            "City cars" => "City",
            "Other cars" => "Car",
            c => c,
        };
        let of_class: Vec<_> = crate::vehicles::VEHICLES
            .iter()
            .filter(|v| v.kind == "Cars" && car_class(v.model) == class)
            .collect();
        pages[to] = Page {
            title: Box::leak(class.to_string().into_boxed_str()),
            items: of_class
                .into_iter()
                .enumerate()
                .map(|(i, v)| vehicle_item(v, prefix, i + 1))
                .collect(),
        };
    }
    pages[WEAPONS] = Page {
        title: "Weapon",
        items: vec![
            page(
                "go.wpn_give",
                "Give Weapon",
                "The weapon catalog by category.",
                WPN_GIVE,
            ),
            toggle(
                "weapons.infinite_ammo",
                "Infinite ammo",
                "Ammunition never runs out.",
            ),
            toggle("weapons.no_reload", "No reload", "The clip never empties."),
            toggle(
                "weapons.explosive_ammo",
                "Explosive ammo",
                "Every bullet explodes on impact — without the title's own crashing cheat.",
            ),
            toggle(
                "weapons.fire_ammo",
                "Fire ammo",
                "Bullets set people and things on fire.",
            ),
            Item::new(
                "weapons.dmg_mult",
                "Damage multiplier",
                "The weapon in hand hits this many times harder; 1x is off.",
                Kind::Number {
                    min: 1.0,
                    max: 100.0,
                    step: 1.0,
                    decimals: 0,
                    suffix: "x",
                },
            ),
            toggle(
                "weapons.one_hit",
                "One-hit kills",
                "Whatever you shoot dies or wrecks in one hit — the weapon's damage multiplier is forced huge while on.",
            ),
            action(
                "weapons.max_ammo",
                "Ammo max",
                "Refills the ammunition of the weapon in hand.",
            ),
            action(
                "weapons.give_all",
                "Give all weapons",
                "Grants every weapon in the catalog with full ammunition.",
            ),
            action(
                "weapons.refill_all",
                "Refill all ammo",
                "Refills ammunition for every weapon currently in your inventory.",
            ),
            action(
                "weapons.remove_all",
                "Remove all weapons",
                "Removes every weapon from your inventory.",
            ),
            toggle(
                "weapons.anywhere",
                "Weapons anywhere",
                "Weapons stay out where the game would holster them.",
            ),
            // one sub-page per category; each grant clears the weapon
            // slots first.
            // Ammunition and damage.
        ],
    };
    pages[WPN_GIVE] = Page {
        title: "Give Weapon",
        items: vec![
            page("go.wpn_pistols", "Pistols", "Handguns.", WPN_FIRST + 0),
            page(
                "go.wpn_revolvers",
                "Revolvers",
                "Six-shooters.",
                WPN_FIRST + 1,
            ),
            page(
                "go.wpn_smg",
                "Submachine Guns",
                "Machine pistols and SMGs.",
                WPN_FIRST + 2,
            ),
            page(
                "go.wpn_shotguns",
                "Shotguns",
                "Pump and automatic shotguns.",
                WPN_FIRST + 3,
            ),
            page(
                "go.wpn_rifles",
                "Assault Rifles",
                "Carbines and battle rifles.",
                WPN_FIRST + 4,
            ),
            page(
                "go.wpn_marksman",
                "Tactical Rifles",
                "Marksman and DMR rifles.",
                WPN_FIRST + 5,
            ),
            page(
                "go.wpn_sniper",
                "Sniper Rifles",
                "Anti-materiel rifles.",
                WPN_FIRST + 6,
            ),
            page(
                "go.wpn_mg",
                "Machine Guns",
                "Light and heavy machine guns.",
                WPN_FIRST + 7,
            ),
            page(
                "go.wpn_launchers",
                "Launchers",
                "Rocket and grenade launchers.",
                WPN_FIRST + 8,
            ),
            page(
                "go.wpn_explosives",
                "Explosives",
                "Throwables.",
                WPN_FIRST + 9,
            ),
            page(
                "go.wpn_special",
                "Special",
                "Heavy and exotic weapons.",
                WPN_FIRST + 10,
            ),
            page(
                "go.wpn_melee",
                "Melee",
                "Blades, clubs and tools.",
                WPN_FIRST + 11,
            ),
            page("go.wpn_sports", "Sports", "Balls and gear.", WPN_FIRST + 12),
            page(
                "go.wpn_equipment",
                "Equipment",
                "Tools and gadgets.",
                WPN_FIRST + 13,
            ),
        ],
    };
    for (i, category) in WPN_CATS.iter().enumerate() {
        pages[WPN_FIRST + i] = Page {
            title: *category,
            items: weapon_pages()[i].clone(),
        };
    }
    pages[WORLD] = Page {
        title: "World",
        items: vec![
            Item::new(
                "display.esp",
                "ESP",
                "Boxes around people and vehicles through walls, the distance under each — police blue, hostile red, dead grey, vehicles amber, the rest white.",
                Kind::Choice(&ESP_MODES),
            ),
            Item::new(
                "display.esp_range",
                "ESP range",
                "How far the ESP sees around the player.",
                Kind::Choice(&ESP_RANGES),
            ),
            Item::new(
                "world.clear_area",
                "Clear area",
                "Left/Right picks the radius, Enter clears it: vehicles and people go; you, your car and your bodyguards stay.",
                Kind::Number {
                    min: 5.0,
                    max: 120.0,
                    step: 5.0,
                    decimals: 0,
                    suffix: " m",
                },
            ),
            toggle(
                "world.clear_area_loop",
                "Clear area continuously",
                "Keeps the area around you empty: the sweep runs twice a second at the radius below.",
            ),
            toggle("world.no_peds", "No pedestrians", "Empty pavements."),
            toggle("world.no_traffic", "No traffic", "No ambient, random or parked vehicles."),
            Item::new(
                "world.traffic_density",
                "Traffic density",
                "How many vehicles the game spawns, None to x2 — held every frame.",
                Kind::Choice(&DENSITY_NAMES),
            ),
            Item::new(
                "world.ped_density",
                "Pedestrian density",
                "How many people the game spawns, None to x2 — held every frame.",
                Kind::Choice(&DENSITY_NAMES),
            ),
            toggle(
                "world.freeze_traffic",
                "Freeze traffic",
                "The vehicles around you stop dead (80 m, rescanned every second) — never your own. Off lets them all go.",
            ),
            toggle(
                "world.freeze_peds",
                "Freeze pedestrians",
                "The people around you stop dead (80 m, rescanned every second) — never anyone in your vehicle. Off lets them all go.",
            ),
            Item::new(
                "world.gravity",
                "World gravity",
                "The world's gravity for everything — Normal, Low, Very Low or None.",
                Kind::Choice(&GRAVITY_NAMES),
            ),
            Item::new(
                "world.sea_level",
                "Sea level",
                "The sea raised or lowered, the quads and waves shifting together — Normal hands the exact heights back.",
                Kind::Choice(&SEA_NAMES),
            ),
            toggle(
                "preset.empty_city",
                "Empty City",
                "Pedestrian and vehicle densities at zero plus continuous clearing at 120 m.",
            ),
            toggle("world.no_police", "No random police", "No police patrols."),
            action(
                "world.reveal_map",
                "Reveal map",
                "Reveals the whole map through the fog of war.",
            ),
        ],
    };
    pages[WX_TIME] = Page {
        title: "Weather & Time",
        items: vec![
            Item::new(
                "weather.type",
                "Weather",
                "Pick the weather.",
                Kind::Choice(&WEATHERS),
            ),
            toggle(
                "weather.freeze",
                "Freeze weather",
                "The weather does not change.",
            ),
            toggle(
                "weather.keep",
                "Keep this weather",
                "If a mission or the cycle pushes the picked weather away, it is forced back — twice a second.",
            ),
            Item::new(
                "weather.rain",
                "Rain",
                "The falling rain, independent of the weather type — the sky's precipitation module, from none to heavy rain.",
                Kind::Choice(&RAIN_NAMES),
            ),
            Item::new(
                "weather.wind",
                "Wind",
                "The wind speed in m/s, independent of the weather type.",
                Kind::Choice(&WIND_NAMES),
            ),
            Item::new(
                "weather.snow",
                "Snow",
                "Snow instead of rain: white pellets in the sky and the game's snow level rising, on a precipitating weather. The level is written straight to the game's own override, validated on this build.",
                Kind::Choice(&SNOW_NAMES),
            ),
            action(
                "weather.lightning",
                "Lightning strike",
                "A lightning flash and thunder, now.",
            ),
            action(
                "weather.normal",
                "Back to normal weather",
                "Hands the sky back to the game's own cycle — rain, wind, snow and the freeze are let go too.",
            ),
            page(
                "go.wx_more",
                "More weather types",
                "The other 133 types the game loads: the classic list, the four seasons' variants and the mission weathers.",
                WX_MORE,
            ),
            Item::new(
                "time.hour",
                "Hour",
                "Set the time of day.",
                Kind::Number {
                    min: 0.0,
                    max: 23.0,
                    step: 1.0,
                    decimals: 0,
                    suffix: ":00",
                },
            ),
            toggle(
                "time.paused",
                "Clock paused",
                "The time of day stands still.",
            ),
            toggle(
                "time.system",
                "Sync with system",
                "The time of day follows the PC's clock.",
            ),
        ],
    };
    pages[SANDBOX] = Page {
        title: "Sandbox",
        items: vec![
            action(
                "sbx.shockwave",
                "Shockwave",
                "One push away from you — everything within 15 m is thrown.",
            ),
            toggle(
                "sbx.forcefield",
                "Force field",
                "The same push, several times a second, for anything that comes within 6 m.",
            ),
            action(
                "sbx.earthquake",
                "Earthquake",
                "Ten seconds of it: the camera jolts, vehicles hop and slide, people are shaken.",
            ),
            toggle(
                "sbx.inverter",
                "Gravity inverter",
                "Everything around you loses its gravity and floats up; off hands it back.",
            ),
            toggle(
                "sbx.lowgrav",
                "Low-gravity cars",
                "Vehicles keep a quarter of their gravity as a push down — they float over bumps.",
            ),
            toggle(
                "sbx.meteor",
                "Meteor shower",
                "Explosions at random spots around you — never inside twelve metres.",
            ),
            toggle(
                "sbx.chain",
                "Chain explosions",
                "A wrecked vehicle sets off the ones next to it.",
            ),
            Item::new(
                "sbx.gun",
                "Fun gun",
                "What you shoot, your choice: pinned where it is, floated up, knocked over — or deleted, no undo.",
                Kind::Choice(&SBX_GUN_NAMES),
            ),
            action(
                "sbx.tk_pick",
                "Telekinesis — pick up",
                "What you look at floats in front of you and follows your aim.",
            ),
            action(
                "sbx.tk_throw",
                "Telekinesis — throw",
                "The held thing is thrown the way you look.",
            ),
            toggle(
                "sbx.tornado",
                "Tornado",
                "A funnel wanders around you: what it reaches spins, rises and is thrown out.",
            ),
            toggle(
                "sbx.hole",
                "Black hole",
                "A point ahead of you pulls everything in — what reaches the core is gone.",
            ),
            action("sbx.dash", "Dash", "A short jump the way you look, stopped before walls."),
            action(
                "sbx.slam",
                "Ground slam",
                "In the air on foot: straight down fast, and everything around the landing is thrown away.",
            ),
            action(
                "sbx.eject",
                "Ejector seat",
                "Out of the vehicle and straight up.",
            ),
            toggle(
                "sbx.firetrail",
                "Fire trail",
                "Fires behind you as you move.",
            ),
            toggle(
                "sbx.ignition",
                "Ignition touch",
                "People you brush against catch fire.",
            ),
            toggle(
                "sbx.carrain",
                "Car rain",
                "Vehicles fall out of the sky around you — thirty kept, the oldest removed past that.",
            ),
            toggle(
                "sbx.pedrain",
                "Ped rain",
                "People fall out of the sky around you — thirty kept, the oldest removed past that.",
            ),
            toggle(
                "sbx.zombie",
                "Zombie mode",
                "Half the people around turn — fists only, after the nearest unturned, and you. Off lets them go.",
            ),
        ],
    };
    pages[WX_MORE] = Page {
        title: "More weather types",
        items: vec![
            page(
                "go.wx_classic",
                "Classic",
                "The older weather types the game still has (GTA V style), Sandstorm among them.",
                WX_GROUP_FIRST,
            ),
            page(
                "go.wx_winter",
                "Winter",
                "The winter versions of the weathers, as the game uses them in winter.",
                WX_GROUP_FIRST + 1,
            ),
            page(
                "go.wx_spring",
                "Spring",
                "The spring versions of the weathers.",
                WX_GROUP_FIRST + 2,
            ),
            page(
                "go.wx_summer",
                "Summer",
                "The summer versions of the weathers.",
                WX_GROUP_FIRST + 3,
            ),
            page(
                "go.wx_autumn",
                "Autumn",
                "The autumn versions of the weathers.",
                WX_GROUP_FIRST + 4,
            ),
            page(
                "go.wx_mission",
                "Mission weather",
                "Weathers made for single story missions.",
                WX_GROUP_FIRST + 5,
            ),
        ],
    };
    {
        let groups = weather_group_pages();
        let names = ["Classic", "Winter", "Spring", "Summer", "Autumn", "Mission weather"];
        for (i, items) in groups.iter().enumerate() {
            pages[WX_GROUP_FIRST + i] = Page {
                title: names[i],
                items: items.clone(),
            };
        }
    }
    pages[TELEPORT] = Page {
        title: "Teleport",
        items: vec![
            action(
                "teleport.waypoint",
                "To waypoint",
                "To the waypoint set on the map.",
            ),
            action(
                "teleport.undo",
                "Undo last teleport",
                "Back to where you stood before the last teleport — pressing again jumps you back and forth.",
            ),
            action(
                "teleport.objective",
                "To mission objective",
                "Jump to the end of the mission GPS route — the objective itself.",
            ),
            page(
                "go.tp_slots",
                "Saved positions — 10 slots",
                "Save the player's place into ten slots and jump back to them — kept across sessions.",
                TP_SLOTS,
            ),
            page(
                "go.tp_cities",
                "Cities",
                "Direct teleports to the main cities.",
                TP_CITIES,
            ),
            page(
                "go.tp_shop",
                "Vice City shops",
                "Teleport to a different Vice City shop.",
                TP_SHOP,
            ),
            page(
                "go.tp_unique",
                "Unique vehicles",
                "Teleport to a unique vehicle's spot.",
                TP_UNIQUE,
            ),
            page(
                "go.tp_cards",
                "Collection cards",
                "Teleport to a collectible card. The last selected card is remembered.",
                TP_CARDS,
            ),
            page(
                "go.tp_wand",
                "WAiNK spots",
                "Teleport to a WAiNK scan spot.",
                TP_WAND,
            ),
            page(
                "go.tp_easter",
                "Easter eggs",
                "Teleport to an easter egg.",
                TP_EASTER,
            ),
            action(
                "teleport.forward50",
                "50 m forward",
                "Jump 50 metres ahead, through whatever is in the way — the vehicle comes along.",
            ),
            action(
                "teleport.up20",
                "20 m up",
                "Jump 20 metres straight up — the vehicle comes along.",
            ),
            action(
                "teleport.where",
                "Where am I",
                "Logs the player's position — use it in each city and send me the numbers for the city teleports.",
            ),
        ],
    };
    pages[PLAYER_WANTED] = Page {
        title: "Character & money",
        items: vec![
            Item::new(
                "player.cash",
                "Cash balance",
                "The cash on hand, read from the title's stat engine; Enter tops the wallet up to this total through the reward path.",
                Kind::Number {
                    min: 0.0,
                    max: 20_000.0,
                    step: 1000.0,
                    decimals: 0,
                    suffix: "$",
                },
            ),
            Item::new(
                "player.bank",
                "Bank balance",
                "The bank balance, read from the title's stat engine; Enter tops the account up to this total through the game's own deposit transaction; it only goes up here.",
                Kind::Number {
                    min: 0.0,
                    max: 999_999_999.0,
                    step: 1000.0,
                    decimals: 0,
                    suffix: "$",
                },
            ),
            toggle(
                "player.lock_cash",
                "Lock cash",
                "The cash on hand never drops: what you spend is paid back within a second, through the game's own reward path.",
            ),
            toggle(
                "player.lock_bank",
                "Lock bank",
                "The bank balance never drops: what you spend, transfer or withdraw is deposited back within a second, through the game's own transaction — never a hand write.",
            ),
            Item::new(
                "gm.crim_status",
                "Criminal status",
                "Applies to BOTH Jason and Lucia — the protagonists' criminal status: Natural, Psycho, Violent, Hardened or Professional.",
                Kind::Choice(&CRIM_MODES),
            ),
            Item::new(
                "gm.relationship",
                "Relationship Jason-Lucia",
                "Relationship points 0-100 for the current character.",
                Kind::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            toggle(
                "people.toggle_outfit",
                "Remove/Restore Outfits",
                "One button for both: takes every safe clothing and accessory category off the body you currently control, or puts the saved pieces back when they are off.",
            ),
            page(
                "go.bodyshape",
                "Body shape",
                "Fat and muscle on every part at once or part by part, kept on the body every frame — works on any body you play; saved for Jason, Lucia and the saved body swap.",
                BODY_SHAPE,
            ),
            page(
                "go.lucia_stats",
                "Lucia stats",
                "Lucia's attributes.",
                LUCIA_STATS,
            ),
            page(
                "go.jason_stats",
                "Jason stats",
                "Jason's attributes.",
                JASON_STATS,
            ),
        ],
    };
    // writes over the per-part rows — then the six part pages, and a
    // reset. Everything lives on the played character only.
    pages[BODY_SHAPE] = Page {
        title: "Body shape",
        items: vec![
            Item::new(
                "player.bodyfat",
                "Body fat",
                "Fat on every part of the body at once, on top of the character's own (-100% less, +120% most). The part pages below fine-tune each part.",
                Kind::Number {
                    min: -100.0,
                    max: 120.0,
                    step: 5.0,
                    decimals: 0,
                    suffix: "%",
                },
            ),
            Item::new(
                "player.bodymuscle",
                "Body muscle",
                "Muscle on every part of the body at once, on top of the character's own (-40% less, +120% most). The part pages below fine-tune each part.",
                Kind::Number {
                    min: -40.0,
                    max: 120.0,
                    step: 5.0,
                    decimals: 0,
                    suffix: "%",
                },
            ),
            page(
                "go.bodyshape_chest",
                "Chest",
                "Chest fat and muscle, breast size, height, spacing and roundness, cleavage, chest height.",
                BODY_GROUP_FIRST,
            ),
            page(
                "go.bodyshape_belly",
                "Belly & Waist",
                "Belly fat, muscle and roundness, love handles.",
                BODY_GROUP_FIRST + 1,
            ),
            page(
                "go.bodyshape_hips",
                "Hips & Butt",
                "Hip fat, muscle, width and height; butt fat, muscle and size.",
                BODY_GROUP_FIRST + 2,
            ),
            page(
                "go.bodyshape_legs",
                "Legs",
                "Thigh and calf fat and muscle.",
                BODY_GROUP_FIRST + 3,
            ),
            page(
                "go.bodyshape_arms",
                "Arms & Shoulders",
                "Shoulder, upper arm and forearm fat and muscle, biceps, triceps.",
                BODY_GROUP_FIRST + 4,
            ),
            page(
                "go.bodyshape_back",
                "Back & Neck",
                "Back fat and muscle, neck fat and muscle.",
                BODY_GROUP_FIRST + 5,
            ),
            action(
                "player.bodyreset",
                "Reset body",
                "Every body slider of both characters back to zero — the natural shapes are restored part by part.",
            ),
        ],
    };
    for (group, rows) in body_pages().iter().enumerate() {
        const GROUP_TITLES: [&str; 6] = [
            "Chest",
            "Belly & Waist",
            "Hips & Butt",
            "Legs",
            "Arms & Shoulders",
            "Back & Neck",
        ];
        pages[BODY_GROUP_FIRST + group] = Page {
            title: GROUP_TITLES[group],
            items: rows.clone(),
        };
    }
    pages[PEOPLE_MODEL_ROOT] = Page {
        title: "Model catalogue",
        items: vec![
            page(
                "go.people_models_people",
                "People",
                "Browse protagonists, story characters, police, gangs and other people.",
                PEOPLE_MODEL_FILTERS,
            ),
            page(
                "go.people_models_animals",
                "Animals",
                "Browse animal models by family. The game checks each model before switching.",
                PEOPLE_MODEL_FIRST + crate::peds::PED_CATEGORIES.len(),
            ),
        ],
    };
    pages[PEOPLE_MODEL_FIRST + crate::peds::PED_CATEGORIES.len()] = Page {
        title: "Animals",
        items: crate::peds::ANIMAL_CATEGORIES
            .iter()
            .enumerate()
            .map(|(i, family)| {
                page(
                    Box::leak(format!("go.animal_group_{i}").into_boxed_str()),
                    family,
                    "Browse this family's models; the global search also finds every animal.",
                    PEOPLE_MODEL_FIRST + crate::peds::PED_CATEGORIES.len() + 1 + i,
                )
            })
            .collect(),
    };
    pages[PEOPLE_MODEL_FILTERS] = Page {
        title: "People",
        items: crate::peds::PED_CATEGORIES
            .iter()
            .enumerate()
            .map(|(i, category)| {
                page(
                    Box::leak(format!("go.people_model_group_{i}").into_boxed_str()),
                    category,
                    "Browse named models in this category; the global search also finds every model.",
                    PEOPLE_MODEL_FIRST + i,
                )
            })
            .collect(),
    };
    for (i, category) in crate::peds::PED_CATEGORIES
        .iter()
        .copied()
        .enumerate()
    {
        pages[PEOPLE_MODEL_FIRST + i] = Page {
            title: category,
            items: ped_catalog_pages(true)[i].clone(),
        };
    }
    // The animal families sit after their filter page: catalog index
    // 8 + i is the family, its page 8 + 1 + i.
    for (i, family) in crate::peds::ANIMAL_CATEGORIES.iter().copied().enumerate() {
        pages[PEOPLE_MODEL_FIRST + crate::peds::PED_CATEGORIES.len() + 1 + i] = Page {
            title: family,
            items: ped_catalog_pages(true)[crate::peds::PED_CATEGORIES.len() + i].clone(),
        };
    }
    // The spawn-only copy of the same tree: same layout, same rows,
    // but every row spawns the model instead of switching into it.
    pages[SPAWN_MODEL_ROOT] = Page {
        title: "Spawn NPC",
        items: vec![
            page(
                "go.spawn_models_people",
                "People",
                "Browse protagonists, story characters, police, gangs and other people.",
                SPAWN_MODEL_FILTERS,
            ),
            page(
                "go.spawn_models_animals",
                "Animals",
                "Browse animal models by family. The game checks each model before spawning.",
                SPAWN_MODEL_FIRST + crate::peds::PED_CATEGORIES.len(),
            ),
        ],
    };
    pages[SPAWN_MODEL_FIRST + crate::peds::PED_CATEGORIES.len()] = Page {
        title: "Animals",
        items: crate::peds::ANIMAL_CATEGORIES
            .iter()
            .enumerate()
            .map(|(i, family)| {
                page(
                    Box::leak(format!("go.spawn_animal_group_{i}").into_boxed_str()),
                    family,
                    "Browse this family's models; the global search also finds every animal.",
                    SPAWN_MODEL_FIRST + crate::peds::PED_CATEGORIES.len() + 1 + i,
                )
            })
            .collect(),
    };
    pages[SPAWN_MODEL_FILTERS] = Page {
        title: "People",
        items: crate::peds::PED_CATEGORIES
            .iter()
            .enumerate()
            .map(|(i, category)| {
                page(
                    Box::leak(format!("go.spawn_model_group_{i}").into_boxed_str()),
                    category,
                    "Browse named models in this category; the global search also finds every model.",
                    SPAWN_MODEL_FIRST + i,
                )
            })
            .collect(),
    };
    for (i, category) in crate::peds::PED_CATEGORIES
        .iter()
        .copied()
        .enumerate()
    {
        pages[SPAWN_MODEL_FIRST + i] = Page {
            title: category,
            items: ped_catalog_pages(false)[i].clone(),
        };
    }
    for (i, family) in crate::peds::ANIMAL_CATEGORIES.iter().copied().enumerate() {
        pages[SPAWN_MODEL_FIRST + crate::peds::PED_CATEGORIES.len() + 1 + i] = Page {
            title: family,
            items: ped_catalog_pages(false)[crate::peds::PED_CATEGORIES.len() + i].clone(),
        };
    }
    pages[MISC_CAMERA] = Page {
        title: "Camera & capture",
        items: vec![
            toggle(
                "camera.freecam",
                "Freecam",
                "Free-flying camera — your body turns invisible and flies through everything, WASD + Space/Ctrl move, Shift x3, the look follows your mouse. Back where you started on exit.",
            ),
            toggle(
                "player.first_person",
                "First person (FPS) view",
                "The first-person camera.",
            ),
            toggle(
                "misc.hide_hud",
                "Hide HUD",
                "The game's interface is not drawn — clean footage for the recorder. This menu still shows.",
            ),
            toggle(
                "misc.no_black_bars",
                "No black bars",
                "Cinematics play without the letterbox strips — cleaner footage (verified on this build before any write).",
            ),
            toggle(
                "player.see_through",
                "See-through me",
                "You turn half transparent.",
            ),
        ],
    };
    pages[FUN] = Page {
        title: "Fun",
        items: vec![
            page(
                "go.sandbox",
                "Sandbox",
                "The physics toys: shockwaves, fun guns, tornado, black hole, telekinesis and more.",
                SANDBOX,
            ),
            page(
                "go.emote_hud",
                "Emote Wheel & Fortnite HUD",
                "Toggle the radial Emote Wheel overlay/audio and Fortnite-style HUD.",
                EMOTE_HUD,
            ),
            action(
                "preset.drive",
                "Preset: Drive",
                "Car indestructible + auto-repair + never wanted — one press here or F6 + 1 with the menu closed.",
            ),
            action(
                "preset.chaos",
                "Preset: Chaos",
                "Riot + explosive ammo + no reload — one press here or F6 + 2 with the menu closed.",
            ),
            action(
                "preset.calm",
                "Preset: Calm",
                "Everything the other two presets turned on goes back off — one press here or F6 + 3 with the menu closed.",
            ),
            toggle(
                "player.super_strength",
                "Super strength",
                "Your punches launch people through the air.",
            ),
            Item::new(
                "world.slow_motion",
                "Slow motion",
                "The time scale: 1.00x is normal speed, lower is slower, higher is the world's fast forward.",
                Kind::Number {
                    min: 0.05,
                    max: 2.0,
                    step: 0.05,
                    decimals: 2,
                    suffix: "x",
                },
            ),
            toggle(
                "world.pause",
                "Pause game",
                "The world's time stops entirely — everything freezes in place while the menu keeps working.",
            ),
            toggle(
                "world.moon_gravity",
                "Weightless player",
                "Your character's own gravity switched off. For low gravity everywhere, use World gravity.",
            ),
            action(
                "world.nuke",
                "Nuke the waypoint",
                "Nine type-55 explosions at the map waypoint — never closer than 150 m to you.",
            ),
            toggle(
                "people.riot",
                "Riot",
                "The people within 40 m arm themselves and fight each other; off calms the turned ones.",
            ),
            toggle(
                "player.wip_panic",
                "[WIP] Panic mode",
                "Every pedestrian around you runs away, every frame.",
            ),
            action("player.drunk", "Get drunk", "The player gets drunk."),
        ],
    };
    pages[MISC_STORY] = Page {
        title: "Story helpers",
        items: vec![
            action(
                "misc.skip_checkpoint",
                "[WIP] Skip checkpoint",
                "The mission jumps to its next stage — the game's own skip, sent as a script event.",
            ),
            toggle(
                "misc.auto_skip",
                "Auto-skip on fail",
                "When you go down or get arrested, the fail screen's skip option is pressed for you — the game offers it from the third fail.",
            ),
            toggle(
                "misc.skip_cutscenes",
                "Skip cutscenes",
                "Holds the game's own skip input for you while a cutscene plays; one that will not go is left alone after ten seconds.",
            ),
        ],
    };
    pages[TP_SLOTS] = Page {
        title: "Saved positions",
        items: vec![
            Item::new(
                "teleport.slot_save",
                "Save position to slot",
                "Left/Right picks the slot, Enter saves where you stand and asks for its name right after — both kept in the settings file across sessions. A taken slot is overwritten.",
                Kind::Number {
                    min: 1.0,
                    max: 10.0,
                    step: 1.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            Item::new(
                "teleport.slot_rename",
                "Rename slot",
                "Left/Right picks the slot, Enter, then type its name (F2 on a slot row works too). An empty name clears it.",
                Kind::Number {
                    min: 1.0,
                    max: 10.0,
                    step: 1.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            action(
                "teleport.slot1",
                "Slot 1",
                "Jump to the saved place (empty slots say so).",
            ),
            action("teleport.slot2", "Slot 2", "Jump to the saved place."),
            action("teleport.slot3", "Slot 3", "Jump to the saved place."),
            action("teleport.slot4", "Slot 4", "Jump to the saved place."),
            action("teleport.slot5", "Slot 5", "Jump to the saved place."),
            action("teleport.slot6", "Slot 6", "Jump to the saved place."),
            action("teleport.slot7", "Slot 7", "Jump to the saved place."),
            action("teleport.slot8", "Slot 8", "Jump to the saved place."),
            action("teleport.slot9", "Slot 9", "Jump to the saved place."),
            action("teleport.slot10", "Slot 10", "Jump to the saved place."),
        ],
    };
    pages[TP_CITIES] = Page {
        title: "Cities",
        items: vec![
            action(
                "teleport.city_mount_kalaga",
                "Mount Kalaga NP",
                "Mount Kalaga National Park.",
            ),
            action(
                "teleport.city_grassrivers",
                "Grassrivers",
                "Grassrivers, Leonida.",
            ),
            action("teleport.city_ambrosia", "Ambrosia", "Ambrosia."),
            action("teleport.city_leonida_key", "Leonida Key", "Leonida Key."),
            action(
                "teleport.city_port_gellhorn",
                "Port Gellhorn",
                "Port Gellhorn.",
            ),
            action("teleport.city_vice_beach", "Vice Beach", "Vice Beach."),
            action("teleport.city_vice_city", "Vice City", "Vice City."),
        ],
    };
    pages[TP_CARDS] = Page {
        title: "Collection cards",
        items: spot_items("card", crate::spots::card_spots(), "teleport.card"),
    };
    pages[TP_WAND] = Page {
        title: "WAiNK spots",
        items: spot_items("wand", crate::spots::wand_spots(), "teleport.wand"),
    };
    pages[TP_UNIQUE] = Page {
        title: "Unique vehicles",
        items: spot_items("unique", crate::spots::unique_spots(), "teleport.unique"),
    };
    pages[TP_SHOP] = Page {
        title: "Vice City shops",
        items: spot_items("shop", crate::spots::shop_spots(), "teleport.shop"),
    };
    pages[TP_EASTER] = Page {
        title: "Easter eggs",
        items: spot_items("easter", crate::spots::easter_spots(), "teleport.easter"),
    };
    pages[MISC] = Page {
        title: "Misc",
        items: vec![
            page(
                "go.misc_story",
                "Story helpers",
                "Skip a checkpoint, skip on fail, skip cutscenes.",
                MISC_STORY,
            ),
            page(
                "go.misc_camera",
                "Camera & capture",
                "Freecam, hide HUD, no black bars — the recorder's page.",
                MISC_CAMERA,
            ),
            action(
                "misc.screenshot",
                "Save screenshot",
                "Saves the next frame, without the menu, as a PNG (CPTNTRAINER_SCREENSHOTS, else screenshots beside the runtime).",
            ),
            toggle(
                "misc.record",
                "Record screen",
                "Records what is on the game's window — the game, frame generation and this menu — with the game's sound, as an AVI beside the screenshots, until switched off.",
            ),
            Item::new(
                "misc.rec_fps",
                "Recording fps",
                "The video's frames a second: higher follows the frame generation's smoothness, lower costs less machine.",
                Kind::Choice(&REC_FPSES),
            ),
            page(
                "go.codes",
                "Keypad & Safe Codes",
                "Safe and keypad codes.",
                CODES,
            ),
        ],
    };
    pages[SETTINGS] = Page {
        title: "Settings",
        items: vec![
            Item::new(
                "menu.pad_input",
                "Pad input",
                "How the controller is read: automatic detects every pad — Xbox through XInput, DualSense and the other pads through Windows.Gaming.Input. The other choices force one backend. The switch is live.",
                Kind::Choice(&PAD_INPUTS),
            ),
            page("go.display", "Overlay", "The panels and the log.", DISPLAY),
            page(
                "go.menu",
                "Display",
                "The menu's size and place on the picture.",
                MENU,
            ),
            toggle(
                "settings.trainer",
                "Trainer actions",
                "The game's cheats, money and teleports. CPTNTRAINER_TRAINER=OFF turns the whole trainer off at start; this switch is live.",
            ),
            action(
                "settings.uninject",
                "Remove trainer injection",
                "Injected build only: turns the trainer actions off, restores the game's hooks and unloads the trainer DLL.",
            ),
            page(
                "go.other",
                "Other",
                "The log and the trainer's folders.",
                OTHER,
            ),
            action("settings.about", "About", "What this menu is."),
        ],
    };
    pages[DISPLAY] = Page {
        title: "Overlay",
        items: vec![
            toggle(
                "display.details",
                "Details panel",
                "The diagnostic readout: components, console, build, picture settings and GPU counters.",
            ),
            toggle(
                "display.trainer_perf",
                "Trainer Perf",
                "The trainer's own cost on the game's threads, broken down per feature — a second readout on the right of the picture.",
            ),
            toggle(
                "display.no_vignette",
                "No vignette",
                "Zeroes the title's postfx stacks' strength — an experiment.",
            ),
        ],
    };
    pages[MENU] = Page {
        title: "Display",
        items: vec![
            action(
                "menu.favourites_clear",
                "Clear favourites",
                "H (pad: right-stick click) on any row stars it: it moves to the top of its page, kept across sessions. This puts every page back in its own order.",
            ),
            Item::new(
                "menu.language",
                "Language",
                "The menu's tongue. The pages rebuild on the switch; lines not yet translated stay in English.",
                Kind::Choice(&crate::lang::NAMES),
            ),
            Item::new(
                "menu.slowmo",
                "Slow motion while open",
                "The world's speed while the menu is up — half, quarter or fully paused, weapon-wheel style.",
                Kind::Choice(&MENU_SLOWMO_MODES),
            ),
            Item::new(
                "menu.visual",
                "Visual",
                "The menu's arrangement: the classic list, the icon-rail style made for the pad, or the PC panel — mouse and keyboard, columns and sliders.",
                Kind::Choice(&LAYOUTS),
            ),
            Item::new(
                "menu.toggle_style",
                "Toggle style",
                "How a toggle shows its state: the ON/OFF word or a checkbox.",
                Kind::Choice(&TOGGLE_STYLES),
            ),
            Item::new(
                "menu.colors",
                "Colours",
                if crate::knobs::pc_layout() {
                    "The New PC colour theme: the classic grey and orange, the GTA 6 sunset or the retro look."
                } else {
                    "The colour profile: Discord dark, the base trainer palette or the GTA6 style."
                },
                Kind::Choice(if crate::knobs::pc_layout() {
                    &PC_PALETTES
                } else {
                    &PALETTES
                }),
            ),
            Item::new(
                "menu.banner",
                "Banner",
                "The header artwork: the classic banner or the new one.",
                Kind::Choice(&BANNERS),
            ),
            Item::new(
                "menu.density",
                "Density",
                "Row height: compact for more on screen, comfortable for air.",
                Kind::Choice(&DENSITIES),
            ),
            Item::new(
                "menu.opacity",
                "Opacity",
                "The menu's transparency, in percent — lower lets the game show through.",
                Kind::Number {
                    min: 10.0,
                    max: 100.0,
                    step: 5.0,
                    decimals: 0,
                    suffix: "%",
                },
            ),
            Item::new(
                "menu.scale",
                "Menu size",
                "The menu's size against the picture's height.",
                Kind::Number {
                    min: 0.6,
                    max: 1.6,
                    step: 0.05,
                    decimals: 2,
                    suffix: "x",
                },
            ),
            Item::new(
                "menu.preview_size",
                "Picture size",
                "The menu pictures' size — the vehicle shown beside this row answers at once.",
                Kind::Number {
                    min: 50.0,
                    max: 300.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: "%",
                },
            ),
            Item::new(
                "menu.pos_top",
                "Top",
                "How far down the menu sits, in pixels (kept between runs).",
                Kind::Number {
                    min: -100.0,
                    max: 700.0,
                    step: 8.0,
                    decimals: 0,
                    suffix: "px",
                },
            ),
            Item::new(
                "menu.pos_side",
                "Side",
                "How far right the menu sits, in pixels (kept between runs).",
                Kind::Number {
                    min: -100.0,
                    max: 1700.0,
                    step: 8.0,
                    decimals: 0,
                    suffix: "px",
                },
            ),
        ],
    };
    pages[OTHER] = Page {
        title: "Other",
        items: vec![
            toggle(
                "settings.logs",
                "Logs",
                "Writes the trainer's log to %LOCALAPPDATA%\\CptnTrainer\\CptnTrainer.log while on.",
            ),
            toggle(
                "settings.discord",
                "Discord presence",
                "Shows the game in your Discord status: who you play, on foot or driving what, the in-game time. Needs the Discord app running.",
            ),
            action(
                "settings.open_cache",
                "Open caches folder",
                "Where the trainer's caches, save, logs, screenshot are saved.",
            ),
        ],
    };
    const STANDOUT_CATS: [(&str, &str, &str); 5] = [
        ("Story & Garage Standouts", "story", "Unique story-mode and garage standout builds."),
        ("Game Variants", "variants", "Custom variants and special editions from the game data."),
        ("Mission Looks", "mission", "Mission-specific vehicle configurations."),
        ("Special Configurations", "configs", "Special factory configurations."),
        ("Aircraft Standouts", "aircraft", "Unique aircraft builds."),
    ];
    let mut special_root = Vec::with_capacity(STANDOUT_CATS.len());
    for (i, &(cat, slug, help)) in STANDOUT_CATS.iter().enumerate() {
        let items: Vec<Item> = crate::vehshop::standout::STANDOUT_VEHICLES
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind == cat)
            .map(|(idx, s)| {
                action(
                    Box::leak(format!("spawn.standout.{idx}").into_boxed_str()),
                    s.name,
                    Box::leak(format!("Spawns {} ({}) with its special configuration.", s.name, s.model).into_boxed_str()),
                )
            })
            .collect();
        special_root.push(page(
            Box::leak(format!("go.spawn_special_{slug}").into_boxed_str()),
            Box::leak(format!("{cat} ({})", items.len()).into_boxed_str()),
            help,
            SPAWN_SPECIAL_FIRST + i,
        ));
        pages[SPAWN_SPECIAL_FIRST + i] = Page {
            title: cat,
            items,
        };
    }
    pages[SPAWN_SPECIAL] = Page {
        title: "Special & Standout",
        items: special_root,
    };
    pages[EMOTE_HUD] = Page {
        title: "Emote Wheel & Fortnite HUD",
        items: vec![
            toggle(
                "fun.emote_wheel",
                "Emote Wheel",
                "Turn on/off the Emote Wheel. Hold View/Select (controller) or press Z (keyboard) to show it; a short press of View stays the game's.",
            ),
            action(
                "fun.emote_locker",
                "Emotes Locker (Browse & Favorites)",
                "Open the full-screen Emotes Locker to search, filter by rarity/sound/traversal, play emotes, and star Favorites for your dynamic Wheel.",
            ),
            action(
                "fun.emote_download_pack",
                "Download Full Emotes Pack (1,391)",
                "Download & install 1,276+ extended Fortnite emotes, MP3 music & HD Locker icons (~569 MiB) from VEmotesPack.",
            ),
            toggle(
                "fun.emote_music",
                "Emote music",
                "Play each emote's intro and looping music through Windows audio.",
            ),
            toggle(
                "fun.emote_party",
                "Party Mode (NPC Sync)",
                "Make nearby pedestrians dance in sync with your active emote (hotkey: Y).",
            ),
            Item::new(
                "fun.emote_party_radius",
                "Party sync radius",
                "Search radius in metres for recruiting nearby pedestrians into Party Mode.",
                Kind::Number {
                    min: 10.0,
                    max: 500.0,
                    step: 10.0,
                    decimals: 0,
                    suffix: " m",
                },
            ),
            Item::new(
                "fun.emote_party_max",
                "Party max NPCs",
                "Maximum number of nearby pedestrians synced to dance at once.",
                Kind::Number {
                    min: 1.0,
                    max: 500.0,
                    step: 8.0,
                    decimals: 0,
                    suffix: "",
                },
            ),
            action(
                "fun.emote_stop",
                "Stop emote",
                "Stops active emote animation, Party Mode NPCs, and music.",
            ),
            toggle(
                "fun.fortnite_hud",
                "Fortnite HUD",
                "Turn on/off the Fortnite-style compass, health/shield bars, and weapon quickbar (or press F7).",
            ),
        ],
    };
    pages
}

/// CptnTrainer's pages and, while the Lua mods run, the Mods page and theirs
/// (a "Mods" item last on the main page).
/// The language pass: every page title, item label and help line in
/// the menu's current tongue. English short-circuits — the pass costs
/// nothing where it changes nothing. Choice arrays and built-at-runtime
/// names (catalogue models, slots) are not translated.
fn translate(pages: &mut [Page]) {
    if crate::lang::is_en() {
        return;
    }
    for page in pages.iter_mut() {
        page.title = crate::lang::tr(page.title);
        for item in page.items.iter_mut() {
            item.label = crate::lang::tr(item.label);
            item.help = crate::lang::tr(item.help);
        }
    }
}

pub fn pages_with_mods() -> Vec<Page> {
    let mut all = with_mods(pages(), crate::mods::enabled());
    translate(&mut all);
    all
}

fn with_mods(mut all: Vec<Page>, on: bool) -> Vec<Page> {
    if on {
        all[MAIN].items.push(page(
            "go.mods",
            "Mods",
            "Pages the Lua mods add, and a reload of them.",
            MODS,
        ));
        all.extend(crate::mods::pages(MODS));
    }
    // The Mod Shop's pages follow everything static: their root is
    // whatever index the vec is at, the slot pages after it — the
    // mods' own contract, the vshop namespace.
    let vshop_first = all.len();
    // Right under "Spawn vehicle": it is what is opened most.
    all[VEHICLE].items.insert(1, page(
        "go.vshop",
        "Mod Shop",
        "Every slot the vehicle you're in has, every part the game lists for it — fitted live with left and right. Full upgrade, back to stock.",
        vshop_first,
    ));
    all.extend(crate::vehshop::pages(vshop_first));
    // The Editor Mode leads the World page: the one place objects are
    // made from.
    let label = if crate::spooner::editor_on() { "Editor Mode - turn off" } else { "Editor Mode" };
    all[WORLD].items.insert(
        0,
        Item::new(
            "spooner.editor",
            label,
            "Build your own scene the way Unity's scene view works: hold the right mouse button to look and fly, left click to select, drag the handles to move and turn, pick one of 4760 objects and click to place it. Gamepad works too.",
            Kind::Action,
        ),
    );
    // Right under it: a race on the markers of the scene.
    let race_label = if crate::race::active() { "Race - stop" } else { "Race - start" };
    all[WORLD].items.insert(
        1,
        Item::new(
            "spooner.race",
            race_label,
            "Race the scene: place a Spawn / TP point, a start line, checkpoints and a finish line in the Editor Mode (Race page of the library), then start here or from its Race tab. You are put on the start line, a countdown runs, the checkpoints count in the order they were placed, then the finish line; there you go back to the spawn. F10 puts you back on the last checkpoint.",
            Kind::Action,
        ),
    );
    all
}

/// Why a runtime feature is missing.
const NO_PANEL: &str =
    "Not in this build: the details panel is part of diagnostics builds (--features diagnostics).";
static REC_FPSES: [&str; 4] = ["24", "30", "60", "120"];
/// The speedometer's modes.
static SPEEDO_MODES: [&str; 3] = ["None", "Basic", "Complet"];
/// The speedometer's display styles.
static SPEEDO_STYLES: [&str; 3] = ["Only Value", "Compteur Old School", "Luxury Sport Digital"];
/// The speedometer's interface accent colours.
static SPEEDO_COLOURS: [&str; 8] = [
    "Cyan",
    "Orange",
    "Red",
    "Green",
    "Purple",
    "White",
    "Gold",
    "Pink",
];
static SPEEDO_UNITS: [&str; 2] = ["km/h", "mph"];
/// The speedometer overlay's repaint rates. Index 2, 30 Hz, is the default.
static SPEEDO_REFRESH_RATES: [&str; 5] = ["10 fps", "20 fps", "30 fps", "45 fps", "60 fps"];
/// The ESP's modes (CptnMath's, without the loot half for now).
/// The bodyguard count's choices: CptnMath's sizes.
static GUARD_COUNTS: [&str; 4] = ["1 guard", "2 guards", "3 guards", "5 guards"];
/// The Fly row: off, then CptnMath's four speeds.
static ESP_MODES: [&str; 4] = ["Off", "People", "Vehicles", "People & vehicles"];
/// The ESP's range steps.
static ESP_RANGES: [&str; 4] = ["50 m", "100 m", "200 m", "400 m"];

const NO_RECORD: &str =
    "Not available: screen recording is the injected trainer's (CptnTrainer.dll in the game).";
const NO_CLOCK: &str = "Not available: the title's clock is not the runtime's in this run (CPTNTRAINER_MENU=0, or no title loaded).";
const NO_SHARPNESS: &str = "Not available: the game does not upscale with DLSS in this run.";
const NO_CAP: &str = "Not available: nothing is presented by this runtime yet.";
const NO_SHOT: &str = "Not in this build: screenshots are read back by the diagnostics builds' frame capture (--features diagnostics).";

/// The backend: runtime settings, else the game's scripts.
pub struct CptnTrainer {
    pub game: Box<dyn GameActions>,
}

impl CptnTrainer {
    pub fn new(game: Box<dyn GameActions>) -> CptnTrainer {
        CptnTrainer { game }
    }
}

/// The cap of `CAPS[index]`.
fn rec_fps_index() -> usize {
    match knobs::rec_fps() {
        24 => 0,
        60 => 2,
        120 => 3,
        _ => 1,
    }
}

fn cap_of(index: usize) -> Cap {
    match CAPS.get(index) {
        Some(&"None") => Cap::Unlimited,
        Some(c) => c.parse().map_or(Cap::Title, Cap::Fps),
        None => Cap::Title,
    }
}

/// Where `cap` is among `CAPS`; a rate that is not offered (set with
/// `VICTORY_FPS_CAP` or in the F1 menu) shows as the nearest that is.
fn cap_index(cap: Cap) -> usize {
    match cap {
        Cap::Title => 0,
        Cap::Unlimited => CAPS.len() - 1,
        Cap::Fps(n) => CAPS
            .iter()
            .enumerate()
            .filter_map(|(i, c)| Some((i, c.parse::<u32>().ok()?)))
            .min_by_key(|(_, c)| c.abs_diff(n))
            .map_or(0, |(i, _)| i),
    }
}

impl Backend for CptnTrainer {
    fn value(&self, id: Id) -> Value {
        match id {
            "display.sharpen" => {
                // Rounded to the item's two decimals: the owner keeps it as
                // a text read as an f32.
                let v = f64::from(knobs::SHARPNESS.get().unwrap_or(0.0));
                Value::Number((v.clamp(0.0, 1.0) * 100.0).round() / 100.0)
            }
            "display.details" => Value::Bool(knobs::DETAILS_HUD.get().unwrap_or(false)),
            "display.trainer_perf" => Value::Bool(knobs::TRAINER_HUD.get().unwrap_or(false)),
            "settings.logs" => Value::Bool(crate::settings::logs_on()),
            "settings.discord" => Value::Bool(crate::discord::on()),
            "settings.trainer" => Value::Bool(crate::trainer_enabled()),
            "misc.record" => Value::Bool(knobs::RECORD.get().unwrap_or(false)),
            "misc.rec_fps" => Value::Index(rec_fps_index()),
            "misc.fps_cap" => Value::Index(cap_index(knobs::FPS_CAP.get().unwrap_or(Cap::Title))),
            "menu.scale" => Value::Number(f64::from(knobs::MENU_SCALE.get())),
            "menu.preview_size" => Value::Number(f64::from(knobs::preview_size() * 100.0).round()),
            "menu.pos_top" => Value::Number(f64::from(knobs::menu_pos().0)),
            "menu.pos_side" => Value::Number(f64::from(knobs::menu_pos().1)),
            "menu.pad_input" => Value::Index(knobs::pad_backend()),
            "menu.language" => Value::Index(crate::lang::index()),
            "menu.visual" => Value::Index(knobs::ui_look()[0]),
            "menu.toggle_style" => Value::Index(knobs::ui_look()[1]),
            "menu.colors" => Value::Index(knobs::ui_look()[2]),
            "menu.banner" => Value::Index(knobs::ui_look()[3]),
            "menu.density" => Value::Index(knobs::ui_look()[5]),
            "menu.opacity" => Value::Number(knobs::ui_look()[4] as f64),
            id if id.starts_with("mod.") => crate::mods::value(id),
            id if id.starts_with("vshop.") => crate::vehshop::value(id),
            "world.speed" => Value::Number(knobs::clock::rate()),
            id if id.starts_with("go.")
                || id == "misc.screenshot"
                || id == "settings.about"
                || id == "settings.uninject"
                || id.starts_with("settings.open_") =>
            {
                Value::None
            }
            id => self.game.value(id),
        }
    }

    fn set(&mut self, id: Id, value: Value) -> Result<Option<String>, String> {
        match (id, value) {
            ("display.sharpen", Value::Number(v)) => {
                knobs::SHARPNESS.set((v as f32).clamp(0.0, 1.0))?
            }
            ("display.details", Value::Bool(on)) => {
                knobs::DETAILS_HUD.set(on)?;
                crate::settings::save_current();
            }
            ("display.trainer_perf", Value::Bool(on)) => {
                knobs::TRAINER_HUD.set(on)?;
                crate::settings::save_current();
            }
            ("settings.logs", Value::Bool(on)) => {
                crate::settings::set_logs(on);
                crate::settings::save_current();
            }
            ("settings.discord", Value::Bool(on)) => {
                crate::discord::set_on(on);
                crate::settings::save_current();
            }
            ("settings.trainer", Value::Bool(on)) => {
                crate::set_trainer(on);
                return Ok(Some(
                    if on {
                        "Trainer actions on."
                    } else {
                        "Trainer actions off; every cheat item is disabled until it is on again."
                    }
                    .into(),
                ));
            }
            ("misc.record", Value::Bool(on)) => {
                knobs::RECORD.set(on)?;
                return Ok(Some(
                    if on {
                        "Recording — switch off to save."
                    } else {
                        "Recording saved beside the screenshots."
                    }
                    .into(),
                ));
            }
            ("misc.fps_cap", Value::Index(i)) => knobs::FPS_CAP.set(cap_of(i))?,
            ("misc.rec_fps", Value::Index(i)) => knobs::set_rec_fps([24u32, 30, 60, 120][i.min(3)]),
            ("menu.pad_input", Value::Index(i)) => {
                knobs::set_pad_backend(i);
                crate::settings::save_current();
            }
            ("menu.language", Value::Index(i)) => {
                crate::lang::set_index(i);
                // The settings file keeps the key (`menu.language`); the
                // pages rebuild translated on the same frame.
                crate::settings::write_through(|doc| {
                    doc.set("menu.language", crate::settings::text(crate::lang::key()));
                });
                knobs::set_tree_stale();
            }
            ("menu.visual", Value::Index(i)) => {
                knobs::set_ui_look(0, i);
                knobs::set_tree_stale();
            }
            ("menu.toggle_style", Value::Index(i)) => knobs::set_ui_look(1, i),
            ("menu.colors", Value::Index(i)) => knobs::set_ui_look(2, i),
            ("menu.banner", Value::Index(i)) => knobs::set_ui_look(3, i),
            ("menu.density", Value::Index(i)) => knobs::set_ui_look(5, i),
            ("menu.opacity", Value::Number(v)) => {
                knobs::set_ui_look(4, v.round().clamp(10.0, 100.0) as usize)
            }
            ("menu.scale", Value::Number(v)) => {
                knobs::MENU_SCALE.set(v as f32);
                crate::settings::save_current();
            }
            ("menu.preview_size", Value::Number(v)) => {
                knobs::set_ui_look(7, (v.round().clamp(50.0, 300.0) / 10.0) as usize)
            }
            ("menu.pos_top", Value::Number(v)) => {
                let (_top, side) = knobs::menu_pos();
                knobs::set_menu_pos(v as f32, side)
            }
            ("menu.pos_side", Value::Number(v)) => {
                let (top, _side) = knobs::menu_pos();
                knobs::set_menu_pos(top, v as f32)
            }
            ("world.speed", Value::Number(v)) => {
                knobs::clock::set_rate(v, knobs::clock::host_now())
            }
            // world.slow_motion falls through to the game backend: it
            // runs on the title's SET_TIME_SCALE native now (the CE
            // table's), not the clock hook.
            ("misc.screenshot", _) => {
                let folder = knobs::screenshot_folder();
                let path = folder.join(format!("CptnTrainer-{}.png", stamp()));
                knobs::ask_screenshot(path.clone());
                return Ok(Some(format!("Saving {}", path.display())));
            }
            ("settings.about", _) => {
                return Ok(Some(format!(
                    "CptnTrainer Release-V{} - Still in development - https://github.com/CptnMathh/CptnTrainer",
                    env!("CARGO_PKG_VERSION")
                )));
            }
            ("settings.open_cache", _) => {
                return open_for_user(&crate::settings::dir());
            }
            ("settings.uninject", _) => {
                // The trainer's own switch goes off first; the injected
                // build's overlay thread takes it from there at its next
                // tick: threads stop, hooks restored, the DLL unloads.
                crate::set_trainer(false);
                crate::knobs::ask_uninject();
                crate::settings::save_current();
                return Ok(Some("Trainer actions off; removing the injection…".into()));
            }
            (id, value) if id.starts_with("vshop.") => return crate::vehshop::apply(id, value),
            ("spooner.editor", _) => return Ok(Some(crate::spooner::toggle_from_menu())),
            ("spooner.race", _) => return crate::game::race_toggle().map(Some),
            (id, value) if id.starts_with("mod.") => return crate::mods::apply(id, value),
            (id, value) if !id.starts_with("go.") => return self.game.apply(id, value),
            _ => {}
        }
        Ok(None)
    }

    fn wake(&self, id: Id) {
        self.game.wake(id);
    }

    fn confirm(&self, id: Id) -> bool {
        // The big one-shot writes wait for Enter: a held arrow would
        // otherwise fire a request per repeat — the character stats
        // (attributes), the cash and bank amounts and the relationship
        // points. Everything else answers the arrows live.
        id.starts_with("gm.attr_")
            || matches!(
                id,
                "gm.relationship"
                    | "player.cash"
                    | "player.bank"
                    | "people.guards"
                    | "people.slot_save"
                    | "people.slot_rename"
                    | "teleport.slot_save"
                    | "teleport.slot_rename"
                    | "world.clear_area"
            )
    }

    fn available(&self, id: Id) -> Result<(), String> {
        match id {
            id if id.starts_with("go.") => Ok(()),
            "menu.scale"
            | "menu.pad_input"
            | "menu.language"
            | "menu.preview_size"
            | "menu.pos_top"
            | "menu.pos_side"
            | "menu.visual"
            | "menu.toggle_style"
            | "menu.colors"
            | "menu.banner"
            | "menu.density"
            | "menu.opacity"
            | "settings.about"
            | "settings.trainer"
            | "settings.logs"
            | "settings.discord"
            | "settings.open_cache"
            | "menu.search"
            | "menu.favourites"
            | "menu.favourites_clear" => Ok(()),
            "settings.uninject" => {
                if crate::knobs::uninject_there() {
                    Ok(())
                } else {
                    Err("Only in the injected build (CptnTrainer.dll); the standalone runtime has nothing to remove.".into())
                }
            }
            id if id.starts_with("mod.") => Ok(()),
            "display.sharpen" if !knobs::SHARPNESS.there() => Err(NO_SHARPNESS.into()),
            "misc.fps_cap" if !knobs::FPS_CAP.there() => Err(NO_CAP.into()),
            "misc.screenshot" if !knobs::screenshots_there() => Err(NO_SHOT.into()),
            "display.details" if !knobs::DETAILS_HUD.there() => Err(NO_PANEL.into()),
            "display.trainer_perf" if !knobs::TRAINER_HUD.there() => Err(NO_PANEL.into()),
            "misc.record" | "misc.rec_fps" if !knobs::RECORD.there() => Err(NO_RECORD.into()),
            "display.sharpen" | "misc.fps_cap" | "misc.screenshot" | "display.details"
            | "display.trainer_perf" | "misc.record" | "misc.rec_fps" => Ok(()),
            "world.speed" if !knobs::clock::HOOKED.load(Ordering::Relaxed) => Err(NO_CLOCK.into()),
            "world.speed" => Ok(()),
            id => self.game.available(id),
        }
    }

    fn label_suffix(&self, id: Id) -> Option<String> {
        #[cfg(windows)]
        if let Some(s) = crate::game::slot_suffix(id) {
            return Some(s);
        }
        crate::dones::suffix(id)
    }

    fn renamable(&self, id: Id) -> bool {
        #[cfg(windows)]
        return crate::game::renamable(id);
        #[cfg(not(windows))]
        {
            let _ = id;
            false
        }
    }

    fn rename(&mut self, id: Id, name: &str) -> Result<Option<String>, String> {
        #[cfg(windows)]
        return crate::game::rename_slot(id, name);
        #[cfg(not(windows))]
        {
            let _ = (id, name);
            Err("no slots here".into())
        }
    }
}

/// Opens a folder for the user in Explorer. It spawns and returns at
/// once; the menu thread is not held.
fn open_for_user(path: &std::path::Path) -> Result<Option<String>, String> {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    Ok(Some(format!("Opened {}", path.display())))
}

/// The local time as `YYYYMMDD-HHMMSS-mmm`, from the system clock (UTC: the
/// standard library has no time zones; good enough to order files).
fn stamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs();
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}-{:03}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        now.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::NotYet;
    use crate::model::{Input, Menu};

    #[test]
    fn every_submenu_points_at_a_page_and_ids_are_unique() {
        let pages = pages();
        let mut ids = std::collections::HashSet::new();
        for p in &pages {
            assert!(!p.title.is_empty() && !p.items.is_empty(), "{}", p.title);
            for item in &p.items {
                assert!(ids.insert(item.id), "{} twice", item.id);
                if let Kind::Submenu(to) = item.kind {
                    assert!(to < pages.len() && to != 0);
                }
            }
        }
        let main: Vec<_> = pages[MAIN].items.iter().map(|i| i.label).collect();
        assert_eq!(
            main,
            [
                "Favourites",
                "Player",
                "Vehicle",
                "NPC",
                "Weapon",
                "Teleport",
                "World",
                "Weather & Time",
                "Fun",
                "Misc",
                "Settings"
            ]
        );
    }

    #[test]
    fn empty_city_is_a_toggle() {
        let pages = pages();
        let item = pages[WORLD]
            .items
            .iter()
            .find(|item| item.id == "preset.empty_city")
            .expect("the Empty City row");
        assert!(matches!(&item.kind, Kind::Toggle));
    }

    #[test]
    fn model_catalogue_exposes_every_candidate_under_role_filters() {
        let all = pages();
        assert_eq!(
            all[PEOPLE_MODEL_FILTERS].items.len(),
            crate::peds::PED_CATEGORIES.len()
        );
        let models: Vec<_> = all
            .iter()
            .flat_map(|page| page.items.iter())
            .filter(|item| item.id.starts_with("people.model_"))
            .collect();
        assert_eq!(models.len(), crate::peds::all().len());
        assert!(models.iter().all(|item| item.kind == Kind::Action));
        // The animals filter page lists the families; the family pages
        // behind it hold the 94 animal rows between them.
        assert_eq!(
            all[PEOPLE_MODEL_FIRST + crate::peds::PED_CATEGORIES.len()]
                .items
                .len(),
            crate::peds::ANIMAL_CATEGORIES.len()
        );
        let animal_rows: usize = (0..crate::peds::ANIMAL_CATEGORIES.len())
            .map(|i| {
                all[PEOPLE_MODEL_FIRST + crate::peds::PED_CATEGORIES.len() + 1 + i]
                    .items
                    .len()
            })
            .sum();
        assert_eq!(animal_rows, 273);
    }

    #[test]
    fn the_mods_page_is_last_and_reachable_from_the_main_menu() {
        let _one = knobs::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::mods::set_pages(vec![crate::mods::ModPage {
            title: "Mine".into(),
            items: vec![crate::mods::ModItem {
                label: "Go".into(),
                help: String::new(),
                kind: crate::mods::ModKind::Action,
            }],
        }]);
        // The Mod Shop appends one root page after everything static
        // (no car to read — the tests never sit in one).
        assert_eq!(with_mods(pages(), false).len(), MODS + 1);
        let all = with_mods(pages(), true);
        assert_eq!(all.len(), MODS + 3);
        // The mods' link ends the main page; the shop's lives on the
        // vehicle page.
        assert_eq!(all[MAIN].items.last().unwrap().kind, Kind::Submenu(MODS));
        assert_eq!(all[MODS].title, "Mods");
        assert_eq!(all[MODS + 1].title, "Mine");
        assert_eq!(all[MODS + 2].title, "Mod Shop");
        // Through the menu: Mods > Mine > Go reaches the mods' queue.
        let mut b = CptnTrainer::new(Box::new(NotYet));
        let mut m = Menu::new(all, 11);
        m.handle(Input::Toggle, &mut b);
        m.handle(Input::Up, &mut b); // Mods, the last item
        m.handle(Input::Select, &mut b);
        assert_eq!(m.view(&b).caption, "MODS");
        m.handle(Input::Down, &mut b);
        m.handle(Input::Select, &mut b);
        assert_eq!(m.view(&b).caption, "MINE");
        crate::mods::take_events();
        m.handle(Input::Select, &mut b);
        let events = crate::mods::take_events();
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].page, events[0].item), (0, 0));
        crate::mods::set_pages(vec![]);
    }

    #[test]
    fn script_features_say_why_they_are_not_there() {
        let mut b = CptnTrainer::new(Box::new(NotYet));
        let mut m = Menu::new(pages(), 11);
        m.handle(Input::Toggle, &mut b);
        m.handle(Input::Down, &mut b); // past Favourites
        m.handle(Input::Select, &mut b); // Player
        let v = m.view(&b);
        assert_eq!(v.caption, "PLAYER");
        assert!(!v.rows[0].enabled);
        assert!(v.footer_warns && v.footer.contains("natives"));
        m.handle(Input::Select, &mut b);
        assert!(m.view(&b).footer.starts_with("Not available yet"));
    }

    /// Stand-ins for the renderer's settings: the owned settings are
    /// provided once a process, so every test that needs them asks here.
    mod owner {
        use super::*;
        use std::sync::Mutex;

        pub static SHARPNESS: knobs::F32 = knobs::F32::new(0.0);
        pub static CAP: Mutex<Cap> = Mutex::new(Cap::Title);

        pub fn provide() {
            knobs::SHARPNESS.provide(
                || SHARPNESS.get(),
                |v| {
                    SHARPNESS.set(v);
                    Ok(())
                },
            );
            knobs::FPS_CAP.provide(
                || *CAP.lock().unwrap_or_else(|e| e.into_inner()),
                |cap| {
                    *CAP.lock().unwrap_or_else(|e| e.into_inner()) = cap;
                    Ok(())
                },
            );
        }
    }

    #[test]
    fn runtime_settings_change_for_real() {
        let _one = knobs::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        owner::provide();
        let mut b = CptnTrainer::new(Box::new(NotYet));
        // Sharpen is out of the menu (no live DLSS write standalone) but
        // its knob path stays: set it directly.
        b.set("display.sharpen", Value::Number(0.4)).unwrap();
        owner::SHARPNESS.set(0.4);
        assert!((owner::SHARPNESS.get() - 0.4).abs() < 1e-6);
        assert_eq!(b.value("display.sharpen"), Value::Number(0.4));
    }

    #[test]
    fn the_frame_rate_cap_is_the_renderers() {
        let _one = knobs::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        owner::provide();
        let cap = || *owner::CAP.lock().unwrap_or_else(|e| e.into_inner());
        let mut b = CptnTrainer::new(Box::new(NotYet));
        assert!(b.available("misc.fps_cap").is_ok());
        b.set("misc.fps_cap", Value::Index(3)).unwrap();
        assert_eq!(cap(), Cap::Fps(60));
        assert_eq!(b.value("misc.fps_cap"), Value::Index(3));
        b.set("misc.fps_cap", Value::Index(CAPS.len() - 1)).unwrap();
        assert_eq!(cap(), Cap::Unlimited);
        assert_eq!(b.value("misc.fps_cap"), Value::Index(CAPS.len() - 1));
        b.set("misc.fps_cap", Value::Index(0)).unwrap();
        assert_eq!(cap(), Cap::Title);
        // A rate set elsewhere that is not offered shows as the nearest.
        *owner::CAP.lock().unwrap_or_else(|e| e.into_inner()) = Cap::Fps(80);
        assert_eq!(b.value("misc.fps_cap"), Value::Index(4));
        *owner::CAP.lock().unwrap_or_else(|e| e.into_inner()) = Cap::Title;
    }

    #[test]
    fn discord_presence_needs_no_game() {
        // The presence is a thread and a pipe of the trainer's own:
        // toggleable on the loading screens as in the world, whatever
        // the game backend answers — with no game at all included.
        let mut b = CptnTrainer::new(Box::new(NotYet));
        assert!(b.available("settings.discord").is_ok());
        b.set("settings.discord", Value::Bool(true)).unwrap();
        assert!(crate::discord::on());
        assert_eq!(b.value("settings.discord"), Value::Bool(true));
        b.set("settings.discord", Value::Bool(false)).unwrap();
        assert!(!crate::discord::on());
    }

    #[test]
    fn caps_map_both_ways() {
        for (i, name) in CAPS.iter().enumerate() {
            assert_eq!(cap_index(cap_of(i)), i, "{name}");
        }
        assert_eq!(cap_of(0), Cap::Title);
        assert_eq!(cap_of(1), Cap::Fps(30));
        assert_eq!(cap_of(7), Cap::Unlimited);
        assert_eq!(cap_index(Cap::Fps(1000)), 6);
    }

    #[test]
    fn the_search_finds_items_on_any_page_and_closes_cleanly() {
        let mut b = CptnTrainer::new(Box::new(NotYet));
        let mut m = Menu::new(pages(), 11);
        m.handle(Input::Toggle, &mut b);
        assert!(m.search_open()); // Ctrl+F or the New PC bar — no row any more
        assert!(m.entry_typing());
        for c in "nuke".chars() {
            assert!(m.entry_char(c));
        }
        let v = m.view(&b);
        assert_eq!(v.caption, "SEARCH: nuke_");
        assert!(
            v.rows[0].label.starts_with("Nuke the waypoint"),
            "{}",
            v.rows[0].label
        );
        assert!(v.rows[0].label.contains("Fun"), "the page it is on");
        assert!(v.entry.is_some());
        // Backspace empties, then Back leaves the search.
        for _ in 0..4 {
            assert!(m.entry_backspace());
        }
        assert!(!m.entry_backspace());
        m.handle(Input::Back, &mut b);
        assert!(!m.entry_typing());
        assert_eq!(m.view(&b).caption, "MAIN MENU");
        assert!(m.view(&b).entry.is_none());
        // Toggle closes the entry too.
        assert!(m.search_open());
        assert!(m.entry_char('c'));
        assert_eq!(m.view(&b).caption, "SEARCH: c_");
        m.handle(Input::Toggle, &mut b);
        assert!(!m.entry_typing());
    }

    #[test]
    fn favourites_lead_their_page_and_go_home_when_given_back() {
        let mut b = CptnTrainer::new(Box::new(NotYet));
        let mut m = Menu::new(pages(), 11);
        m.handle(Input::Toggle, &mut b);
        m.handle(Input::Down, &mut b); // past Favourites
        m.handle(Input::Select, &mut b); // Player
        let first = m.view(&b).rows[0].label.clone();
        m.handle(Input::Down, &mut b);
        m.handle(Input::Down, &mut b);
        let picked = m.selected().unwrap().id;
        assert!(m.toggle_favourite());
        // It leads the page, starred, and the cursor followed it.
        assert_eq!(m.selected().unwrap().id, picked);
        let v = m.view(&b);
        assert!(
            v.rows[0].label.starts_with('\u{2605}'),
            "{}",
            v.rows[0].label
        );
        assert_eq!(m.take_favourites_changed(), Some(vec![picked]));
        assert_eq!(m.take_favourites_changed(), None);
        // The main menu's Favourites row opens the favourites page: the
        // starred row is there, live, under its bare label — the page
        // it comes from is not named.
        m.handle(Input::Back, &mut b); // Main again, the cursor on Player
        m.handle(Input::Up, &mut b); // back to the Favourites row
        m.handle(Input::Select, &mut b); // the Favourites row
        let v = m.view(&b);
        assert_eq!(v.caption, "FAVOURITES");
        assert_eq!(v.rows.len(), 1);
        assert!(v.rows[0].label.starts_with('\u{2605}'), "{}", v.rows[0].label);
        assert!(!v.rows[0].label.contains('\u{b7}'), "no page named: {}", v.rows[0].label);
        assert_eq!(m.selected().unwrap().id, picked);
        // Unstarring from inside the page empties it.
        assert!(m.toggle_favourite());
        assert!(m.view(&b).rows.is_empty());
        m.handle(Input::Back, &mut b);
        assert_eq!(m.view(&b).caption, "MAIN MENU");
        // Star it again for the rest, from its own page.
        m.handle(Input::Down, &mut b); // past Favourites
        m.handle(Input::Select, &mut b); // Player
        m.handle(Input::Down, &mut b);
        m.handle(Input::Down, &mut b);
        assert!(m.toggle_favourite());
        assert_eq!(m.selected().unwrap().id, picked);
        // Given back: home again.
        assert!(m.toggle_favourite());
        assert_eq!(m.view(&b).rows[0].label, first);
        // Loaded from the file.
        m.set_favourites(&[picked]);
        assert!(m.view(&b).rows[0].label.starts_with('\u{2605}'));
        m.set_favourites(&[]);
    }

    #[test]
    fn what_no_one_provides_says_why() {
        let _one = knobs::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Nothing provides the panel, the recorder or screenshots in a test.
        let mut b = CptnTrainer::new(Box::new(NotYet));
        for id in ["misc.record", "misc.screenshot"] {
            assert!(b.available(id).is_err(), "{id}");
        }
        let mut m = Menu::new(pages(), 11);
        m.handle(Input::Toggle, &mut b);
        for _ in 0..9 {
            m.handle(Input::Down, &mut b);
        }
        m.handle(Input::Select, &mut b); // Misc
        assert_eq!(m.view(&b).caption, "MISC");
        m.handle(Input::Down, &mut b); // past Camera & capture
        m.handle(Input::Down, &mut b); // past Story helpers
        assert_eq!(m.selected().map(|i| i.id), Some("misc.screenshot"));
        m.handle(Input::Select, &mut b); // Save screenshot
        assert!(m.view(&b).footer_warns);
        assert_eq!(knobs::work() & knobs::SHOT, 0, "nothing was asked for");
    }

    #[test]
    fn stamps_look_like_dates() {
        let s = stamp();
        assert_eq!(s.len(), 19);
        assert!(s.starts_with("20"));
    }
}
