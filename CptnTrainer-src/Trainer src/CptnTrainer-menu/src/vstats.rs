// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The speed, acceleration, handling and braking bars shown for a vehicle, by its id.
//!
//! ============================================================================
//! CptnTrainer
//! Created by CptnMath
//! ============================================================================
//! The spawn catalogue's performance ratings, shown under a vehicle's
//! picture: top speed, acceleration, handling and braking, each 0-100.
//! Ratings: Palmshift by Marco Morra (github.com/Piixell/Palmshift,
//! src/app/Catalog.cs, MIT licence), themselves drawn on Six Explorer
//! and GTABase. A rating Palmshift does not know is -1: that line is
//! not shown; a vehicle it does not list shows none at all.
//! ============================================================================

/// (model, [speed, acceleration, handling, braking]), sorted by model.
static STATS: &[(&str, [i8; 4])] = &[
    ("akane", [59, 54, 64, 52]),
    ("aleutian", [75, 77, 83, 79]),
    ("allander", [64, 60, 81, 85]),
    ("animus", [64, 70, 71, 60]),
    ("arcturus", [66, 59, 69, 63]),
    ("asterope2", [60, 53, 60, 76]),
    ("astron", [72, 76, 80, 77]),
    ("baller2", [85, 85, 86, 86]),
    ("baller8", [88, 87, 87, 79]),
    ("bandito", [98, 95, 98, 98]),
    ("banshee", [59, 55, 48, 48]),
    ("bfinjection4", [98, 93, 97, 95]),
    ("bison", [77, 68, 86, 85]),
    ("bison3800", [61, 58, 76, 83]),
    ("bison4", [97, 90, 96, 96]),
    ("bison900", [60, 64, 69, 88]),
    ("blazer4", [95, 92, 98, 98]),
    ("blista2", [57, 54, 56, 76]),
    ("bobcatxl", [79, 74, 84, 88]),
    ("bogan", [47, 38, 54, 71]),
    ("boxville", [34, 28, 39, 41]),
    ("buccaneer", [43, 37, 52, 53]),
    ("buffalo", [70, 67, 74, 62]),
    ("buffalo6", [83, 78, 70, 56]),
    ("burrito", [37, 36, 36, 41]),
    ("caracara4x4", [92, 89, 89, 91]),
    ("carbonizzare", [45, 39, 40, 43]),
    ("cavalcade3", [71, 71, 65, 52]),
    ("chavosxs", [73, 62, 61, 72]),
    ("cheetah2", [81, 74, 68, 66]),
    ("chino", [48, 44, 53, 54]),
    ("comet7", [46, 40, 41, 42]),
    ("cometretro", [56, 50, 54, 51]),
    ("contender", [96, 91, 93, 93]),
    ("coquette", [50, 48, 51, 50]),
    ("coquette4", [70, 75, 65, -1]),
    ("crawler", [89, 81, 91, 92]),
    ("cypher", [86, 79, 74, 67]),
    ("declasse500", [27, 24, 26, 41]),
    ("devanity", [55, 49, 60, 60]),
    ("deviant", [71, 62, 78, 72]),
    ("dominator", [72, 70, 70, 67]),
    ("dominator7", [79, 69, 69, 64]),
    ("dominator9", [60, 55, 50, 49]),
    ("dominatorbuggy", [99, 93, 95, 95]),
    ("dominatorclassic", [78, 72, 72, 69]),
    ("dorado", [93, 86, 93, 94]),
    ("drafter", [81, 80, 76, 58]),
    ("dubsta", [84, 82, 85, 78]),
    ("elegy", [55, 57, 53, 51]),
    ("emerus", [40, 36, 37, 41]),
    ("emperor", [36, 30, 36, 41]),
    ("feroci", [74, 69, 77, 71]),
    ("fr36", [69, 62, 71, 68]),
    ("furia", [44, 41, 40, 45]),
    ("futo", [52, 50, 59, 75]),
    ("ganado", [73, 66, 76, 62]),
    ("gauntlet4", [43, 40, 43, 44]),
    ("gauntlet5", [76, 64, 79, 74]),
    ("golfcarthotrod", [20, 15, 21, 41]),
    ("granger", [56, 52, 59, 86]),
    ("granger3600lx", [65, 61, 67, 81]),
    ("gresleyxt", [79, 81, 84, 80]),
    ("greta", [52, 45, 62, 68]),
    ("grouse", [38, 34, 44, 41]),
    ("growler", [55, 51, 49, 50]),
    ("guardiantx2", [31, 27, 37, 41]),
    ("hellion", [93, 84, 93, 93]),
    ("hermes", [78, 72, 79, 61]),
    ("hustler", [25, 24, 29, 41]),
    ("impaler5", [53, 49, 57, 64]),
    ("impaler6", [42, 38, 43, 73]),
    ("infernus2", [44, 41, 41, 48]),
    ("intruder", [80, 76, 73, 61]),
    ("italirsx", [49, 50, 48, 44]),
    ("journey", [14, 11, 14, 41]),
    ("jubilee", [88, 86, 88, 80]),
    ("jugular", [66, 66, 51, 50]),
    ("kamacho", [94, 90, 92, 93]),
    ("landstalker2", [81, 78, 86, 79]),
    ("lasso", [57, 52, 60, 68]),
    ("lowline", [63, 60, 68, 57]),
    ("manana", [35, 32, 34, 41]),
    ("marshall", [95, 89, 96, 97]),
    ("meritlx", [67, 61, 61, 56]),
    ("mesa", [95, 91, 94, 95]),
    ("minivan", [50, 46, 56, 55]),
    ("montagne", [74, 71, 83, 81]),
    ("montagnepu", [63, 63, 67, 84]),
    ("montagnexl", [50, 47, 58, 87]),
    ("moocher", [22, 10, 21, 41]),
    ("neon", [82, 83, 52, 47]),
    ("outlaw", [97, 95, 100, 98]),
    ("paragon", [71, 71, 52, 46]),
    ("parkland", [33, 29, 33, 41]),
    ("patriot3", [92, 68, 94, 91]),
    ("penumbra", [76, 69, 62, 65]),
    ("penumbraff", [67, 63, 62, 65]),
    ("phoenix", [54, 51, 66, 70]),
    ("picador", [64, 59, 66, 69]),
    ("pmp700", [80, 75, 75, 54]),
    ("primo", [49, 43, 55, 52]),
    ("raiden", [89, 88, 74, 55]),
    ("rancher", [90, 83, 92, 94]),
    ("rebel", [93, 88, 90, 92]),
    ("reblagts", [83, 83, 85, 81]),
    ("reclaimer", [82, 82, 87, 83]),
    ("reclaimerclassic", [41, 33, 40, 41]),
    ("riata", [96, 92, 91, 89]),
    ("riataclassic", [90, 75, 90, 90]),
    ("ruiner", [51, 47, 55, 69]),
    ("rumpo", [37, 35, 36, 41]),
    ("sandking_4dr", [62, 55, 81, 82]),
    ("sandkingxt", [62, 53, 81, 82]),
    ("schafter3", [87, 81, 79, 55]),
    ("schafters", [69, 67, 77, 70]),
    ("schutzen", [45, 42, 42, 43]),
    ("sentinelclassic2", [45, 45, 45, 76]),
    ("shifter", [37, 36, 36, 41]),
    ("shuttle", [32, 30, 31, 41]),
    ("slamvan", [38, 32, 38, 41]),
    ("speedo", [42, 39, 43, 41]),
    ("spritz", [25, 23, 24, 41]),
    ("stallion", [68, 64, 78, 73]),
    ("stanier", [53, 48, 57, 64]),
    ("stanier55", [40, 35, 45, 41]),
    ("stanierg2", [58, 52, 64, 62]),
    ("sugoi", [67, 65, 63, 74]),
    ("sultan", [75, 77, 72, 75]),
    ("sungrazer", [35, 31, 38, 41]),
    ("swamp", [88, 85, 89, 78]),
    ("tailgater2", [69, 74, 71, 66]),
    ("tempesta", [58, 57, 47, 45]),
    ("thrax", [61, 58, 46, 43]),
    ("toros", [83, 84, 80, 77]),
    ("transgressor", [57, 56, 64, 63]),
    ("tulip", [48, 43, 50, 58]),
    ("tulip2", [46, 38, 49, 74]),
    ("vamos", [43, 37, 45, 71]),
    ("vectre", [76, 73, 73, 57]),
    ("vigero3", [52, 48, 50, 48]),
    ("vitello", [62, 65, 48, 46]),
    ("vivanite", [39, 31, 44, 41]),
    ("vstr", [86, 80, 75, 60]),
    ("walton", [48, 44, 57, 88]),
    ("willard", [70, 60, 63, 60]),
    ("windsor2", [87, 79, 65, 54]),
    ("woodland", [34, 28, 38, 41]),
    ("xls", [77, 79, 83, 87]),
    ("yosemite", [51, 42, 58, 83]),
    ("yosemite1500", [68, 57, 82, 86]),
    ("youga2", [32, 27, 32, 41]),
    ("yougaxl", [36, 33, 35, 41]),
    ("zion2", [54, 56, 55, 57]),
    ("zorrusso", [65, 67, 46, 46]),
];

/// The rating lines' labels, in their order.
pub const LABELS: [&str; 4] = ["Speed", "Accel.", "Handling", "Braking"];

/// Row `id`'s ratings out of ten, one per label — `None` where the
/// rating is unknown; `None` altogether for a row without any.
pub fn of(id: &str) -> Option<[Option<u8>; 4]> {
    let model = id.strip_prefix("spawn.model.")?;
    let at = STATS.binary_search_by(|(m, _)| m.cmp(&model)).ok()?;
    let out = STATS[at].1.map(|v| (v >= 0).then(|| ((v as u8).min(100) + 5) / 10));
    out.iter().any(Option::is_some).then_some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_table_is_sorted_and_reads_out_of_ten() {
        assert!(super::STATS.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(super::of("spawn.model.banshee"), Some([Some(6), Some(6), Some(5), Some(5)]));
        // An unknown rating hides its line only.
        assert_eq!(super::of("spawn.model.coquette4").map(|s| s[3]), Some(None));
        assert_eq!(super::of("spawn.model.nope"), None);
        assert_eq!(super::of("people.model_1"), None);
    }

    #[test]
    fn every_rated_model_is_a_spawn_row() {
        for (model, _) in super::STATS {
            assert!(
                crate::vehicles::VEHICLES.iter().any(|v| v.model.eq_ignore_ascii_case(model)),
                "{model} is not in the roster"
            );
        }
    }
}
