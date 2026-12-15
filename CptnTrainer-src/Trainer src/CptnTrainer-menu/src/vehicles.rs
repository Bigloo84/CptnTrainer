// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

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

/// One spawnable vehicle: its kind and the model name tried. The
/// menu shows no game names: rows are numbered per class.
#[derive(Clone, Copy, Debug)]
pub struct Vehicle {
    pub kind: &'static str,
    pub model: &'static str,
    pub name: &'static str,
}

/// The kinds in menu order.
pub const KINDS: [&str; 7] = [
    "Cars",
    "Motorcycles & bicycles",
    "Boats",
    "Aircraft",
    "Trucks, vans & utility",
    "Army & Emergency",
    "Other",
];

/// The models the title's spawn did not make in the test pass
/// (no vehicle near the player two seconds on): kept in the list,
/// shown last in their kind and greyed out.
pub const FAILED_MODELS: &[&str] = &[];

/// Whether a model key belongs to the two-wheeled kind — the
/// speedometer's gearbox reading: a bike has no reverse, its indices
/// slide one down against a car's. Keys are hashed once and sorted;
/// models outside the roster answer false, the car's reading, which
/// is the safe default — a car's decode is the proven one.
pub fn is_bike_key(key: u64) -> bool {
    use std::sync::OnceLock;
    static KEYS: OnceLock<Vec<u64>> = OnceLock::new();
    let keys = KEYS.get_or_init(|| {
        let mut keys: Vec<u64> = VEHICLES
            .iter()
            .filter(|v| v.kind == "Motorcycles & bicycles")
            .map(|v| crate::peds::model_key(v.model))
            .collect();
        keys.sort_unstable();
        keys
    });
    keys.binary_search(&key).is_ok()
}

/// The roster vehicle a model key belongs to — the presence's name
/// lookup: hashed once, then a linear scan of a few hundred entries on
/// the rare read is nothing.
pub fn find(key: u64) -> Option<&'static Vehicle> {
    VEHICLES.iter().find(|v| crate::peds::model_key(v.model) == key)
}

/// Every vehicle, in kind order then roster order.
pub const VEHICLES: &[Vehicle] = &[
    Vehicle {
        kind: "Cars",
        model: "buffalo",
        name: "'07 Bravado Buffalo",
    },
    Vehicle {
        kind: "Cars",
        model: "buffalo6",
        name: "'19 Bravado Buffalo",
    },
    Vehicle {
        kind: "Cars",
        model: "meritlx",
        name: "'20 Declasse Impaler",
    },
    Vehicle {
        kind: "Cars",
        model: "golfcarthotrod",
        name: "'32 Vapid Golfer",
    },
    Vehicle {
        kind: "Cars",
        model: "hustler",
        name: "'32 Vapid Hustler",
    },
    Vehicle {
        kind: "Cars",
        model: "hermes",
        name: "'50 Albany Hermes",
    },
    Vehicle {
        kind: "Cars",
        model: "stanier55",
        name: "'55 Vapid Stanier",
    },
    Vehicle {
        kind: "Cars",
        model: "slamvan",
        name: "'56 Vapid Slamvan",
    },
    Vehicle {
        kind: "Cars",
        model: "devanity",
        name: "'59 Albany Devanity",
    },
    Vehicle {
        kind: "Cars",
        model: "sungrazer",
        name: "'61 Sirius Sungrazer",
    },
    Vehicle {
        kind: "Cars",
        model: "mambagt",
        name: "'64 Declasse Mamba GT",
    },
    Vehicle {
        kind: "Cars",
        model: "coquette2",
        name: "'64 Invetero Coquette",
    },
    Vehicle {
        kind: "Cars",
        model: "buccaneer",
        name: "'65 Albany Buccaneer",
    },
    Vehicle {
        kind: "Cars",
        model: "chino",
        name: "'65 Dundreary Chino",
    },
    Vehicle {
        kind: "Cars",
        model: "dominatorclassic",
        name: "'65 Vapid Dominator",
    },
    Vehicle {
        kind: "Cars",
        model: "yosemite",
        name: "'67 Declasse Yosemite",
    },
    Vehicle {
        kind: "Cars",
        model: "dominatorbuggy",
        name: "'67 Dominator Buggy",
    },
    Vehicle {
        kind: "Cars",
        model: "transgressor",
        name: "'67 Transgressor",
    },
    Vehicle {
        kind: "Cars",
        model: "stallion",
        name: "'68 Classique Stallion",
    },
    Vehicle {
        kind: "Cars",
        model: "gauntlet5",
        name: "'69 Bravado Gauntlet Custom",
    },
    Vehicle {
        kind: "Cars",
        model: "parkland",
        name: "'71 Declasse Parkland",
    },
    Vehicle {
        kind: "Cars",
        model: "tulip",
        name: "'72 Declasse Tulip",
    },
    Vehicle {
        kind: "Cars",
        model: "deviant",
        name: "'72 Schyster Deviant",
    },
    Vehicle {
        kind: "Cars",
        model: "bfinjection4",
        name: "'73 Injection",
    },
    Vehicle {
        kind: "Cars",
        model: "vamos",
        name: "'74 Declasse Vamos",
    },
    Vehicle {
        kind: "Cars",
        model: "manana",
        name: "'77 Albany Manana",
    },
    Vehicle {
        kind: "Cars",
        model: "bandito",
        name: "'77 BF Bandito",
    },
    Vehicle {
        kind: "Cars",
        model: "phoenix",
        name: "'77 Imponte Phoenix",
    },
    Vehicle {
        kind: "Cars",
        model: "tulip2",
        name: "'78 Declasse Tulip M-100",
    },
    Vehicle {
        kind: "Cars",
        model: "impaler6",
        name: "'80 Declasse Impaler",
    },
    Vehicle {
        kind: "Cars",
        model: "ruiner",
        name: "'82 Imponte Ruiner",
    },
    Vehicle {
        kind: "Cars",
        model: "emperor",
        name: "'85 Albany Emperor",
    },
    Vehicle {
        kind: "Cars",
        model: "blista2",
        name: "'85 Dinka Blista",
    },
    Vehicle {
        kind: "Cars",
        model: "futo",
        name: "'85 Karin Futo",
    },
    Vehicle {
        kind: "Cars",
        model: "woodland",
        name: "'85 Schyster Woodland",
    },
    Vehicle {
        kind: "Cars",
        model: "sentinelclassic2",
        name: "'85 Ubermacht Sentinel",
    },
    Vehicle {
        kind: "Cars",
        model: "cometretro",
        name: "'88 Pfister Comet",
    },
    Vehicle {
        kind: "Cars",
        model: "elegy",
        name: "'90 Annis Elegy",
    },
    Vehicle {
        kind: "Cars",
        model: "lasso",
        name: "'90 Willard Lasso",
    },
    Vehicle {
        kind: "Cars",
        model: "patriot3",
        name: "'92 Mammoth Patriot",
    },
    Vehicle {
        kind: "Cars",
        model: "grouse",
        name: "'92 Willard Grouse",
    },
    Vehicle {
        kind: "Cars",
        model: "arcturus",
        name: "'93 Dundreary Arcturus",
    },
    Vehicle {
        kind: "Cars",
        model: "hellion",
        name: "'95 Annis Hellion",
    },
    Vehicle {
        kind: "Cars",
        model: "impaler5",
        name: "'95 Declasse Impaler SZ",
    },
    Vehicle {
        kind: "Cars",
        model: "cheetah2",
        name: "'95 Grotti Cheetah",
    },
    Vehicle {
        kind: "Cars",
        model: "infernus2",
        name: "'96 Pegassi Infernus",
    },
    Vehicle {
        kind: "Cars",
        model: "penumbraff",
        name: "'97 Maibatsu Penumbra FF",
    },
    Vehicle {
        kind: "Cars",
        model: "feroci",
        name: "'98 Karin Feroci",
    },
    Vehicle {
        kind: "Cars",
        model: "stanier",
        name: "'98 Vapid Stanier",
    },
    Vehicle {
        kind: "Cars",
        model: "cavalcade3",
        name: "Albany Cavalcade XL",
    },
    Vehicle {
        kind: "Cars",
        model: "primo",
        name: "Albany Primo",
    },
    Vehicle {
        kind: "Cars",
        model: "vstr",
        name: "Albany V-STR",
    },
    Vehicle {
        kind: "Cars",
        model: "paragon",
        name: "Ascot Paragon",
    },
    Vehicle {
        kind: "Cars",
        model: "schafters",
        name: "Benefactor Schafter S",
    },
    Vehicle {
        kind: "Cars",
        model: "schafter3",
        name: "Benefactor Schafter V12",
    },
    Vehicle {
        kind: "Cars",
        model: "schutzen",
        name: "Benefactor Schutzen",
    },
    Vehicle {
        kind: "Cars",
        model: "xls",
        name: "Benefactor XLS",
    },
    Vehicle {
        kind: "Cars",
        model: "greta",
        name: "BF Greta",
    },
    Vehicle {
        kind: "Cars",
        model: "banshee",
        name: "Bravado Banshee",
    },
    Vehicle {
        kind: "Cars",
        model: "bogan",
        name: "Bravado Bogan",
    },
    Vehicle {
        kind: "Cars",
        model: "dorado",
        name: "Bravado Dorado",
    },
    Vehicle {
        kind: "Cars",
        model: "gauntlet4",
        name: "Bravado Gauntlet Hellfire",
    },
    Vehicle {
        kind: "Cars",
        model: "gresleyxt",
        name: "Bravado Gresley XT",
    },
    Vehicle {
        kind: "Cars",
        model: "swamp",
        name: "Bravado Swamp Blaster",
    },
    Vehicle {
        kind: "Cars",
        model: "jubilee",
        name: "Buckingham Jubilee",
    },
    Vehicle {
        kind: "Cars",
        model: "windsor2",
        name: "Buckingham Windsor Drop",
    },
    Vehicle {
        kind: "Cars",
        model: "mesa",
        name: "Canis Mesa",
    },
    Vehicle {
        kind: "Cars",
        model: "raiden",
        name: "Coil Raiden",
    },
    Vehicle {
        kind: "Cars",
        model: "akane",
        name: "Declasse Akane",
    },
    Vehicle {
        kind: "Cars",
        model: "granger",
        name: "Declasse Granger",
    },
    Vehicle {
        kind: "Cars",
        model: "granger3600lx",
        name: "Declasse Granger 3600LX",
    },
    Vehicle {
        kind: "Cars",
        model: "vigero3",
        name: "Declasse Vigero ZX Convertible",
    },
    Vehicle {
        kind: "Cars",
        model: "chavosxs",
        name: "Dinka Chavos XS",
    },
    Vehicle {
        kind: "Cars",
        model: "sugoi",
        name: "Dinka Sugoi",
    },
    Vehicle {
        kind: "Cars",
        model: "landstalker2",
        name: "Dundreary Landstalker XL",
    },
    Vehicle {
        kind: "Cars",
        model: "sultan",
        name: "Emperor Sultan",
    },
    Vehicle {
        kind: "Cars",
        model: "vectre",
        name: "Emperor Vectre",
    },
    Vehicle {
        kind: "Cars",
        model: "fr36",
        name: "Fathom FR36",
    },
    Vehicle {
        kind: "Cars",
        model: "baller2",
        name: "Gallivanter Baller",
    },
    Vehicle {
        kind: "Cars",
        model: "baller8",
        name: "Gallivanter Baller ST-D",
    },
    Vehicle {
        kind: "Cars",
        model: "zorrusso",
        name: "Granforma Zorrusso",
    },
    Vehicle {
        kind: "Cars",
        model: "carbonizzare",
        name: "Grotti Carbonizzare",
    },
    Vehicle {
        kind: "Cars",
        model: "italirsx",
        name: "Grotti Itali RSX",
    },
    Vehicle {
        kind: "Cars",
        model: "coquette",
        name: "Invetero Coquette",
    },
    Vehicle {
        kind: "Cars",
        model: "coquette4",
        name: "Invetero Coquette D10",
    },
    Vehicle {
        kind: "Cars",
        model: "allander",
        name: "Karin Allander",
    },
    Vehicle {
        kind: "Cars",
        model: "asterope2",
        name: "Karin Asterope GZ",
    },
    Vehicle {
        kind: "Cars",
        model: "intruder",
        name: "Karin Intruder",
    },
    Vehicle {
        kind: "Cars",
        model: "penumbra",
        name: "Maibatsu Penumbra",
    },
    Vehicle {
        kind: "Cars",
        model: "outlaw",
        name: "Mer-Can Outlaw",
    },
    Vehicle {
        kind: "Cars",
        model: "blazer4",
        name: "Nagasaki Street Blazer",
    },
    Vehicle {
        kind: "Cars",
        model: "drafter",
        name: "Obey 8F Drafter",
    },
    Vehicle {
        kind: "Cars",
        model: "animus",
        name: "Obey Animus",
    },
    Vehicle {
        kind: "Cars",
        model: "tailgater2",
        name: "Obey Tailgater S",
    },
    Vehicle {
        kind: "Cars",
        model: "jugular",
        name: "Ocelot Jugular",
    },
    Vehicle {
        kind: "Cars",
        model: "tempesta",
        name: "Pegassi Tempesta",
    },
    Vehicle {
        kind: "Cars",
        model: "toros",
        name: "Pegassi Toros",
    },
    Vehicle {
        kind: "Cars",
        model: "vitello",
        name: "Pegassi Vitello",
    },
    Vehicle {
        kind: "Cars",
        model: "astron",
        name: "Pfister Astron",
    },
    Vehicle {
        kind: "Cars",
        model: "comet7",
        name: "Pfister Comet S2",
    },
    Vehicle {
        kind: "Cars",
        model: "growler",
        name: "Pfister Growler",
    },
    Vehicle {
        kind: "Cars",
        model: "neon",
        name: "Pfister Neon",
    },
    Vehicle {
        kind: "Cars",
        model: "furia",
        name: "Piccia Furia",
    },
    Vehicle {
        kind: "Cars",
        model: "emerus",
        name: "Progen Emerus",
    },
    Vehicle {
        kind: "Cars",
        model: "wymankitcar",
        name: "Reynolds Kit Car",
    },
    Vehicle {
        kind: "Cars",
        model: "pmp700",
        name: "Schyster PMP 700",
    },
    Vehicle {
        kind: "Cars",
        model: "willard",
        name: "Transient",
    },
    Vehicle {
        kind: "Cars",
        model: "thrax",
        name: "Truffade Thrax",
    },
    Vehicle {
        kind: "Cars",
        model: "aleutian",
        name: "Vapid Aleutian",
    },
    Vehicle {
        kind: "Cars",
        model: "dominator",
        name: "Vapid Dominator",
    },
    Vehicle {
        kind: "Cars",
        model: "dominator7",
        name: "Vapid Dominator ASP",
    },
    Vehicle {
        kind: "Cars",
        model: "dominator9",
        name: "Vapid Dominator GT",
    },
    Vehicle {
        kind: "Cars",
        model: "guardiantx2",
        name: "Vapid Guardian TX2",
    },
    Vehicle {
        kind: "Cars",
        model: "lowline",
        name: "Vapid Lowline",
    },
    Vehicle {
        kind: "Cars",
        model: "marshall",
        name: "Vapid Marshall",
    },
    Vehicle {
        kind: "Cars",
        model: "montagne",
        name: "Vapid Montagne",
    },
    Vehicle {
        kind: "Cars",
        model: "montagnexl",
        name: "Vapid Montagne XL",
    },
    Vehicle {
        kind: "Cars",
        model: "stanierg2",
        name: "Vapid Stanier G2",
    },
    Vehicle {
        kind: "Cars",
        model: "zion2",
        name: "Ubermacht APOC",
    },
    Vehicle {
        kind: "Cars",
        model: "cypher",
        name: "Ubermacht Cypher",
    },
    Vehicle {
        kind: "Cars",
        model: "reblagts",
        name: "Ubermacht Rebla GTS",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "enduro",
        name: "'72 Dinka Enduro",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "cliffhanger",
        name: "'72 Western Cliffhanger",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "aphid",
        name: "Bravado Aphid",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "erode",
        name: "Del Perro Erode",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "scorcher",
        name: "Del Perro Scorcher",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "double",
        name: "Dinka Double-T",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "tribike",
        name: "Endurex Aerobike",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "avarus",
        name: "LCC Avarus",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "manchez",
        name: "Maibatsu Manchez",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "sanchez",
        name: "Maibatsu Sanchez",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "carbonrs",
        name: "Nagasaki Carbon RS",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "nimbe",
        name: "Nagasaki Nimbe",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "sfb1000",
        name: "Nagasaki SFB 1000",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "alvinov1",
        name: "Principe Alvino V1",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "esskey",
        name: "Principe Esskey",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "lectro",
        name: "Principe Lectro",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "pulsebike",
        name: "Pulsebike",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "eboost",
        name: "Shift-E FAN-E",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "ragno",
        name: "Taci Ragno",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "bmx",
        name: "Tuff BMX",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "cruiser",
        name: "Walter Cruiser",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "crusher",
        name: "Walter Crusher",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "lombike",
        name: "Walter Lombike",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "nightblade2",
        name: "Western Nightblade",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "sovereign107",
        name: "Western Sovereign 107",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "zombieb",
        name: "Western Zombie Bobber",
    },
    Vehicle {
        kind: "Motorcycles & bicycles",
        model: "fcr",
        name: "Ubermacht FCR 1000",
    },
    Vehicle {
        kind: "Boats",
        model: "airgator",
        name: "Airgator Airboat 09",
    },
    Vehicle {
        kind: "Boats",
        model: "blade500",
        name: "Blade 500",
    },
    Vehicle {
        kind: "Boats",
        model: "bombora",
        name: "Bombora S23 CCS",
    },
    Vehicle {
        kind: "Boats",
        model: "calder",
        name: "Calder CB69",
    },
    Vehicle {
        kind: "Boats",
        model: "dibnah",
        name: "Calder Dibnah",
    },
    Vehicle {
        kind: "Boats",
        model: "marquis",
        name: "Calder Marquis",
    },
    Vehicle {
        kind: "Boats",
        model: "shasa",
        name: "Calder Shasa",
    },
    Vehicle {
        kind: "Boats",
        model: "torlan",
        name: "Calder Torlan",
    },
    Vehicle {
        kind: "Boats",
        model: "yakuruna",
        name: "Calder Yakuruna",
    },
    Vehicle {
        kind: "Boats",
        model: "clarion",
        name: "Clarion",
    },
    Vehicle {
        kind: "Boats",
        model: "kayak",
        name: "Crest Kayak",
    },
    Vehicle {
        kind: "Boats",
        model: "dinghy",
        name: "Dingus Como",
    },
    Vehicle {
        kind: "Boats",
        model: "coastguard",
        name: "Dingus Garda",
    },
    Vehicle {
        kind: "Boats",
        model: "nepa",
        name: "Dingus Nepa",
    },
    Vehicle {
        kind: "Boats",
        model: "flatdeck",
        name: "Hulls Flatdeck",
    },
    Vehicle {
        kind: "Boats",
        model: "pontoon",
        name: "Hulls Pontoon",
    },
    Vehicle {
        kind: "Boats",
        model: "seacab",
        name: "Hulls Seacab",
    },
    Vehicle {
        kind: "Boats",
        model: "seashark",
        name: "Hydroblast",
    },
    Vehicle {
        kind: "Boats",
        model: "inflatableflamingo",
        name: "Inflatable Flamingo",
    },
    Vehicle {
        kind: "Boats",
        model: "inflatabletowring",
        name: "Inflatable Towring",
    },
    Vehicle {
        kind: "Boats",
        model: "jetmax",
        name: "Jetmax",
    },
    Vehicle {
        kind: "Boats",
        model: "lurepredator",
        name: "L35P",
    },
    Vehicle {
        kind: "Boats",
        model: "skivvy",
        name: "Lure Predator L20S",
    },
    Vehicle {
        kind: "Boats",
        model: "tao",
        name: "Nagasaki Tao",
    },
    Vehicle {
        kind: "Boats",
        model: "cretacean",
        name: "Rugger Cretacean",
    },
    Vehicle {
        kind: "Boats",
        model: "fortune",
        name: "Rugger Fortune",
    },
    Vehicle {
        kind: "Boats",
        model: "hemming",
        name: "Rugger Hemming",
    },
    Vehicle {
        kind: "Boats",
        model: "rhode",
        name: "Rugger Rhode",
    },
    Vehicle {
        kind: "Boats",
        model: "seaenchantress",
        name: "Sea Enchantress",
    },
    Vehicle {
        kind: "Boats",
        model: "azure",
        name: "Seashark Azure",
    },
    Vehicle {
        kind: "Boats",
        model: "sedna",
        name: "Seashark Sedna",
    },
    Vehicle {
        kind: "Boats",
        model: "squalo",
        name: "Shitzu Squalo",
    },
    Vehicle {
        kind: "Boats",
        model: "speeder700gt",
        name: "Speeder 700 GT",
    },
    Vehicle {
        kind: "Aircraft",
        model: "jet2",
        name: "Bottcher 015A",
    },
    Vehicle {
        kind: "Aircraft",
        model: "jet",
        name: "Bottcher 020",
    },
    Vehicle {
        kind: "Aircraft",
        model: "buzzard",
        name: "Bottcher Buzzard",
    },
    Vehicle {
        kind: "Aircraft",
        model: "duster",
        name: "Bottcher Duster",
    },
    Vehicle {
        kind: "Aircraft",
        model: "maverick",
        name: "Buckingham Maverick",
    },
    Vehicle {
        kind: "Aircraft",
        model: "polmav",
        name: "Buckingham Police Maverick",
    },
    Vehicle {
        kind: "Aircraft",
        model: "shamal",
        name: "Buckingham Shamal",
    },
    Vehicle {
        kind: "Aircraft",
        model: "swift",
        name: "Buckingham Swift",
    },
    Vehicle {
        kind: "Aircraft",
        model: "valkyrie",
        name: "Buckingham Valkyrie",
    },
    Vehicle {
        kind: "Aircraft",
        model: "volatus",
        name: "Buckingham Volatus",
    },
    Vehicle {
        kind: "Aircraft",
        model: "crake",
        name: "Decker Crake",
    },
    Vehicle {
        kind: "Aircraft",
        model: "dzy200",
        name: "DZY 200",
    },
    Vehicle {
        kind: "Aircraft",
        model: "dzy80",
        name: "DZY 80",
    },
    Vehicle {
        kind: "Aircraft",
        model: "cargobob",
        name: "Hauners Cargobob",
    },
    Vehicle {
        kind: "Aircraft",
        model: "lazer",
        name: "Hauners P-996 LAZER",
    },
    Vehicle {
        kind: "Aircraft",
        model: "duster2",
        name: "Lapwing 300-H",
    },
    Vehicle {
        kind: "Aircraft",
        model: "mallard",
        name: "Lapwing Mallard",
    },
    Vehicle {
        kind: "Aircraft",
        model: "mammatus",
        name: "Lapwing Mammatus",
    },
    Vehicle {
        kind: "Aircraft",
        model: "nimbus",
        name: "Lapwing Nimbus",
    },
    Vehicle {
        kind: "Aircraft",
        model: "dodo",
        name: "Mammoth Dodo",
    },
    Vehicle {
        kind: "Aircraft",
        model: "seasparrow",
        name: "Nagasaki Sea Sparrow",
    },
    Vehicle {
        kind: "Aircraft",
        model: "216cstreamer",
        name: "Streamer 216-C",
    },
    Vehicle {
        kind: "Aircraft",
        model: "supervolito",
        name: "SuperVolito",
    },
    Vehicle {
        kind: "Aircraft",
        model: "airmule",
        name: "Airmule",
    },
    Vehicle {
        kind: "Aircraft",
        model: "annihilator",
        name: "Annihilator",
    },
    Vehicle {
        kind: "Aircraft",
        model: "metromule",
        name: "Metromule",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "declasse500",
        name: "'55 Declasse Bobcat 500",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "ganado",
        name: "'70 Vapid Ganado",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "reclaimerclassic",
        name: "'70 Vapid Reclaimer",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "riataclassic",
        name: "'70 Vapid Riata",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "picador",
        name: "'72 Declasse Picador",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "youga2",
        name: "'74 Bravado Youga",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "journey",
        name: "'78 Osprey Journey",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "yougaxl",
        name: "'79 Bravado Youga XL",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "towtruck",
        name: "'80 Interstate Yankee",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "walton",
        name: "'81 Declasse Walton",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "phantom3",
        name: "'81 JoBuilt Phantom Custom",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "crawler",
        name: "'82 Canis Crawler",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "caddy2",
        name: "'82 Maibatsu Caddy",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "moocher",
        name: "'83 Willard Moocher",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "bobcatxl",
        name: "'84 Declasse Bobcat XL",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "rebel",
        name: "'84 Karin Rebel",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "rancher",
        name: "'86 Declasse Rancher",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "bison4",
        name: "'95 Bravado Bison",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "bison900",
        name: "'95 Bravado Bison 900",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "trotter",
        name: "'95 Willard Trotter",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "benson",
        name: "'97 Interstate Benson",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "burrito",
        name: "'98 Declasse Burrito",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "stockade",
        name: "'99 Interstate Stockade",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "tractor2",
        name: "'99 Jack Sheepe Fieldmaster",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "digger",
        name: "B3000 Excavator",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "dubsta",
        name: "Benefactor Dubsta",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "spritz",
        name: "Benefactor Spritz",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "mobilityscooter",
        name: "Boomazoom",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "bison",
        name: "Bravado Bison",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "bison1800",
        name: "Bravado Bison 1800",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "bison3800",
        name: "Bravado Bison 3800",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "minivan",
        name: "Bravado Sojourn",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "boxville",
        name: "Brute Boxville",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "rentalbus",
        name: "Brute Rental Bus",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "ripley",
        name: "Brute Ripley",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "taco",
        name: "Brute Taco Van",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "bus2_dmg",
        name: "bus2_dmg",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "bus2_frag",
        name: "bus2_frag",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "kamacho",
        name: "Canis Kamacho",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "biff",
        name: "Cartright Biff",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "hauler",
        name: "Cartright Hauler",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "tiptruck",
        name: "Declasse D7700",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "yosemite1500",
        name: "Declasse Yosemite 1500",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "verus",
        name: "Dinka Verus",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "dump",
        name: "Dump",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "furrowtc2350",
        name: "Furrow TC 2350",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "brigade",
        name: "Hauners Brigade",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "airtug",
        name: "HVY Airtug",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "bulldozer",
        name: "HVY Bulldozer",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "wastelander",
        name: "HVY Wastelander",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "mb210",
        name: "JoBuilt MB2-10",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "rubble",
        name: "JoBuilt Rubble",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "contender",
        name: "Karin Contender",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "vivanite",
        name: "Karin Vivanite",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "forklift",
        name: "Lifta",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "caddy",
        name: "Maibatsu Caddy",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "iota",
        name: "Maibatsu Iota",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "mule",
        name: "Maibatsu Mule",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "blast",
        name: "Mer-Can Blast",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "crane",
        name: "MTL CR5013",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "packer",
        name: "MTL Packer",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "muckspreader",
        name: "Mucker",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "sprayer",
        name: "Sprayer",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "spreader",
        name: "Spreader",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "telehandler",
        name: "TH42 Telehandler",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "caracara4x4",
        name: "Vapid Caracara 4x4",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "montagnepu",
        name: "Vapid Montagne Pickup",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "reclaimer",
        name: "Vapid Reclaimer",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "riata",
        name: "Vapid Riata",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "rumpo",
        name: "Vapid Rumpo",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "sandking_4dr",
        name: "Vapid Sandking XL",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "sandkingxt",
        name: "Vapid Sandking XT",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "shifter",
        name: "Vapid Shifter",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "shuttle",
        name: "Vapid Shuttle",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "speedo",
        name: "Vapid Speedo",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "voyager",
        name: "Voyager",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "wheelchair",
        name: "Wheelchair",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "airbus",
        name: "Whiffler Airport Bus",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "bus2",
        name: "Whiffler Bus",
    },
    Vehicle {
        kind: "Trucks, vans & utility",
        model: "coach",
        name: "Whiffler Dashound",
    },
    Vehicle {
        kind: "Army & Emergency",
        model: "riot",
        name: "Brute Police Riot",
    },
    Vehicle {
        kind: "Army & Emergency",
        model: "ambulance",
        name: "Declasse Ambulance",
    },
    Vehicle {
        kind: "Army & Emergency",
        model: "apc",
        name: "Hauners APC",
    },
    Vehicle {
        kind: "Army & Emergency",
        model: "rhino",
        name: "Hauners Rhino Tank",
    },
    Vehicle {
        kind: "Army & Emergency",
        model: "ridgway",
        name: "Hauners Ridgway",
    },
    Vehicle {
        kind: "Army & Emergency",
        model: "ambulance2",
        name: "Interstate Ambulance",
    },
    Vehicle {
        kind: "Army & Emergency",
        model: "firetruk2",
        name: "MTL Pumper",
    },
    Vehicle {
        kind: "Other",
        model: "traileradvert",
        name: "Advert Trailer",
    },
    Vehicle {
        kind: "Other",
        model: "train",
        name: "AML 205",
    },
    Vehicle {
        kind: "Other",
        model: "traincar2",
        name: "AML C2",
    },
    Vehicle {
        kind: "Other",
        model: "trailerbaggage1",
        name: "Baggage Trailer (trailerbaggage1)",
    },
    Vehicle {
        kind: "Other",
        model: "trailerbaggage2",
        name: "Baggage Trailer (trailerbaggage2)",
    },
    Vehicle {
        kind: "Other",
        model: "baletrailer",
        name: "Bale Trailer",
    },
    Vehicle {
        kind: "Other",
        model: "trailerboats1",
        name: "Boat Trailer (trailerboats1)",
    },
    Vehicle {
        kind: "Other",
        model: "trailerboats2",
        name: "Boat Trailer (trailerboats2)",
    },
    Vehicle {
        kind: "Other",
        model: "trailerboats3",
        name: "Boat Trailer (trailerboats3)",
    },
    Vehicle {
        kind: "Other",
        model: "trailerboats4",
        name: "Boat Trailer (trailerboats4)",
    },
    Vehicle {
        kind: "Other",
        model: "trailerboats5",
        name: "Boat Trailer (trailerboats5)",
    },
    Vehicle {
        kind: "Other",
        model: "freight",
        name: "Freight '86",
    },
    Vehicle {
        kind: "Other",
        model: "freightcar",
        name: "Freight Car",
    },
    Vehicle {
        kind: "Other",
        model: "freightgrain",
        name: "Freight Grain",
    },
    Vehicle {
        kind: "Other",
        model: "freighttrailer",
        name: "Freight Trailer",
    },
    Vehicle {
        kind: "Other",
        model: "trailergooseneck",
        name: "Gooseneck Trailer",
    },
    Vehicle {
        kind: "Other",
        model: "graintrailer",
        name: "Grain Trailer",
    },
    Vehicle {
        kind: "Other",
        model: "metrotrain2",
        name: "Metrotrain",
    },
    Vehicle {
        kind: "Other",
        model: "quadtrailer",
        name: "Quad Trailer",
    },
    Vehicle {
        kind: "Other",
        model: "tankercar",
        name: "Tanker",
    },
    Vehicle {
        kind: "Other",
        model: "trailerbox",
        name: "Trailer (trailerbox)",
    },
    Vehicle {
        kind: "Other",
        model: "trailercar",
        name: "Trailer (trailercar)",
    },
    Vehicle {
        kind: "Other",
        model: "trailerfood",
        name: "Trailer (trailerfood)",
    },
    Vehicle {
        kind: "Other",
        model: "trailerfuel",
        name: "Trailer (trailerfuel)",
    },
    Vehicle {
        kind: "Other",
        model: "trailergenerator",
        name: "Trailer (trailergenerator)",
    },
    Vehicle {
        kind: "Other",
        model: "trailerjetfuel",
        name: "Trailer (trailerjetfuel)",
    },
    Vehicle {
        kind: "Other",
        model: "trailerlivestock",
        name: "Trailer (trailerlivestock)",
    },
    Vehicle {
        kind: "Other",
        model: "trailermotorbike",
        name: "Trailer (trailermotorbike)",
    },
    Vehicle {
        kind: "Other",
        model: "trailersmall",
        name: "Trailer (trailersmall)",
    },
    Vehicle {
        kind: "Other",
        model: "trailersmoker",
        name: "Trailer (trailersmoker)",
    },
    Vehicle {
        kind: "Other",
        model: "trailertip",
        name: "Trailer (trailertip)",
    },
    Vehicle {
        kind: "Other",
        model: "traileruld1",
        name: "Trailer (traileruld1)",
    },
    Vehicle {
        kind: "Other",
        model: "traileruld2",
        name: "Trailer (traileruld2)",
    },
    Vehicle {
        kind: "Other",
        model: "trailers",
        name: "Trailers",
    },
    Vehicle {
        kind: "Other",
        model: "trailerwyman",
        name: "Wyman Trailer",
    },
    Vehicle {
        kind: "Other",
        model: "armyflatbed",
        name: "Army Flatbed",
    },
];
