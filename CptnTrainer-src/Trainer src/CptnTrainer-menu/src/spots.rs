// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The teleport lists (collection cards, wands, unique vehicles, shops, easter eggs), parsed
//! from the data files compiled into the library.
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

use std::sync::OnceLock;

const CARD_DATA: &str = include_str!("../data/card.txt");
const WAND_DATA: &str = include_str!("../data/wand.txt");
const UNIQUE_DATA: &str = include_str!("../data/uniquevehicle.txt");
const SHOP_DATA: &str = include_str!("../data/easyvicecityshop.txt");
const EASTER_DATA: &str = include_str!("../data/eastereggs.txt");

/// One spot: its name and place (x, y, z), in file order.
#[derive(Clone, Debug)]
pub struct Spot {
    pub name: String,
    pub at: [f32; 3],
}

fn parse(data: &str) -> Vec<Spot> {
    data.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("//"))
        .filter_map(|line| {
            let at = coords3(line)?;
            let name = line
                .split("\"name\":")
                .nth(1)
                .and_then(|rest| rest.split('"').nth(1))
                .unwrap_or("spot")
                .to_owned();
            Some(Spot { name, at })
        })
        .collect()
}

/// The last three numbers of `text` as a place (x, y, z), when finite.
fn coords3(text: &str) -> Option<[f32; 3]> {
    let mut n: Vec<f32> = Vec::new();
    for token in
        text.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
    {
        if let Ok(v) = token.parse::<f32>() {
            n.push(v);
        }
    }
    if n.len() < 3 {
        return None;
    }
    let [x, y, z] = [n[n.len() - 3], n[n.len() - 2], n[n.len() - 1]];
    [x, y, z].iter().all(|v| v.is_finite()).then_some([x, y, z])
}

fn list(which: &str) -> &'static [Spot] {
    static LISTS: OnceLock<std::collections::HashMap<&'static str, Vec<Spot>>> = OnceLock::new();
    let lists = LISTS.get_or_init(|| {
        [
            ("card", parse(CARD_DATA)),
            ("wand", parse(WAND_DATA)),
            ("unique", parse(UNIQUE_DATA)),
            ("shop", parse(SHOP_DATA)),
            ("easter", parse(EASTER_DATA)),
        ]
        .into_iter()
        .collect()
    });
    lists.get(which).map(Vec::as_slice).unwrap_or(&[])
}

/// The collection cards, in file order.
pub fn card_spots() -> &'static [Spot] {
    list("card")
}

/// The WAiNK scan spots, in file order.
pub fn wand_spots() -> &'static [Spot] {
    list("wand")
}

/// The unique vehicles' spots, in file order.
pub fn unique_spots() -> &'static [Spot] {
    list("unique")
}

/// The Vice City shops' spots, in file order.
pub fn shop_spots() -> &'static [Spot] {
    list("shop")
}

/// The easter eggs' spots, in file order.
pub fn easter_spots() -> &'static [Spot] {
    list("easter")
}

/// Spot `n` (1-based) of `which` ("card", "wand", "unique", "shop" or
/// "easter").
pub fn spot(which: &str, n: usize) -> Option<&'static Spot> {
    list(which).get(n.checked_sub(1)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_lists_parse() {
        assert_eq!(card_spots().len(), 479, "cards: {}", card_spots().len());
        assert_eq!(wand_spots().len(), 108, "wands: {}", wand_spots().len());
        assert_eq!(unique_spots().len(), 28, "unique: {}", unique_spots().len());
        assert_eq!(shop_spots().len(), 6, "shop: {}", shop_spots().len());
        assert_eq!(easter_spots().len(), 28, "easter: {}", easter_spots().len());
        let first = &wand_spots()[0];
        assert!(first.name.contains("waink"));
        assert!(first.at[0].is_finite() && first.at[2] != 0.0);
    }
}
