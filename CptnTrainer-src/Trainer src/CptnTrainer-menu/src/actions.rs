// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The seam between the menu and the game: the `GameActions` trait the menu calls for every
//! feature (is it available, what is its value, do it), and `NotYet`, the answer while the
//! title's scripts cannot be reached. The real implementation is `game::actions`.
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

use crate::knobs::{self, NO_PLAYER};
use crate::model::{Id, Value};

/// The features that need the title's scripts. Single player only: nothing
/// here touches other players, money or anything online.
pub trait GameActions: Send {
    /// `Err` with why the feature cannot work now.
    fn available(&self, id: Id) -> Result<(), String>;
    /// Its value now (a toggle's state, a number).
    fn value(&self, id: Id) -> Value;
    /// Does it: `Ok` with an optional line for the menu.
    fn apply(&mut self, id: Id, value: Value) -> Result<Option<String>, String>;
    /// Left/Right moved item `id`'s draft: fetch what the scroll needs
    /// (the wallet's memory scan runs here, once).
    fn wake(&self, _id: Id) {}
}

/// The reason given for every script feature today.
pub const NOT_YET: &str = "Not available yet: needs the title's script natives, which the runtime cannot call yet (docs/mod-menu.md).";

/// No script features.
pub struct NotYet;

impl GameActions for NotYet {
    fn available(&self, _: Id) -> Result<(), String> {
        Err(NOT_YET.into())
    }
    fn value(&self, _: Id) -> Value {
        Value::None
    }
    fn apply(&mut self, _: Id, _: Value) -> Result<Option<String>, String> {
        Err(NOT_YET.into())
    }
}

/// How long a teleport from the menu holds the player at its new place.
const HOLD_MS: u32 = 3000;
/// "Forward 10 m".
const HOP_M: f32 = 10.0;

/// The Keypad & Safe Codes page's entries (the CE table's list): the
/// name shown and the code Enter reveals.
pub const KEYPAD_CODES: &[(&str, &str)] = &[
    ("Blanc & Giroux", "1632"),
    ("Brian's Lockup", "7700"),
    ("Brian's Rent Keypad", "0420"),
    ("Burg Facility #1", "80085"),
    ("Casa de Empeno", "1680"),
    ("Covgari", "0502"),
    ("Crosstown PD Lot", "5270"),
    ("Donovan Banks & Co.", "0104"),
    ("Fleeca Ocean Beach", "9283"),
    ("ICEGEM Jewelry", "2532"),
    ("Kowalski", "1282"),
    ("La Perle Laptop Clue", "92665"),
    ("Nancy's House Garage", "6156"),
    ("Richardson Jewelry", "6815"),
    ("Rococo Rich", "5853"),
    ("Roval Jewelry", "7256"),
    ("ShoreFront Ambrosia", "7468"),
    ("ShoreFront Downtown", "3101"),
    ("ShoreFront Ocean Beach", "0161"),
    ("Skala", "2407"),
    ("Tyson Kowalski Safe", "7869"),
];

/// The saved teleport's place as the settings file keeps it
/// (`teleport.saved.pos`), or none while it has no readable triple.
fn saved_stored() -> Option<[f32; 3]> {
    let doc = crate::settings::Settings::load();
    let pos = doc.numbers("teleport.saved.pos");
    if pos.len() == 3 {
        Some([pos[0] as f32, pos[1] as f32, pos[2] as f32])
    } else {
        None
    }
}

/// Writes the saved teleport's place into the settings file, keeping
/// everything else it already has.
fn saved_persist(p: [f32; 3]) {
    crate::settings::write_through(|doc| {
        doc.set(
            "teleport.saved.pos",
            toml::Value::Array(vec![
                crate::settings::float(p[0] as f64),
                crate::settings::float(p[1] as f64),
                crate::settings::float(p[2] as f64),
            ]),
        );
    });
}

/// The script features through [`NotYet`], and the teleports through the
/// runtime's player hook.
#[derive(Default)]
pub struct Player {
    /// The remembered place: "Save position" then "Go to saved position".
    saved: Option<[f32; 3]>,
    /// The collection card and WAiNK spot numbers last picked (for the
    /// arrows; 0 until one is).
    card: f64,
    wand: f64,
}

fn hook() -> Result<&'static knobs::PlayerHook, String> {
    knobs::player().ok_or_else(|| NO_PLAYER.to_string())
}

fn at(p: [f32; 3]) -> String {
    format!("({:.1}, {:.1}, {:.1})", p[0], p[1], p[2])
}

impl GameActions for Player {
    fn available(&self, id: Id) -> Result<(), String> {
        if let Some(answer) = knobs::game().and_then(|game| (game.available)(id)) {
            return answer;
        }
        // teleport.saveN / teleport.loadN: N is 1 to 3; no N is the first.
        let slot = |id: &str, prefix: &str| -> Option<usize> {
            let rest = id.strip_prefix(prefix)?;
            if rest.is_empty() {
                return Some(0);
            }
            rest.parse::<usize>()
                .ok()
                .map(|n| n.saturating_sub(1))
                .filter(|&n| n < 3)
        };
        if slot(id, "teleport.save").is_some() || id == "teleport.load" {
            return (hook()?.ready)();
        }
        // teleport.city_<name>: a named place the runtime was given
        // coordinates for (vp_<name>.txt or CPTNTRAINER_TP_<NAME>).
        if let Some(name) = id.strip_prefix("teleport.city_") {
            let hook = hook()?;
            (hook.ready)()?;
            return (hook.place)(name).map(|_| ()).ok_or_else(|| {
                format!("No coordinates for {name} yet: drop vp_{name}.txt (x y z, metres) in the CptnTrainer folder, or set CPTNTRAINER_TP_{}.", name.to_uppercase())
            });
        }
        if matches!(id, "teleport.card" | "teleport.wand" | "teleport.where")
            || id.starts_with("teleport.card.")
            || id.starts_with("teleport.wand.")
            || id.starts_with("teleport.unique.")
            || id.starts_with("teleport.shop.")
            || id.starts_with("teleport.easter.")
        {
            return (hook()?.ready)();
        }
        match id {
            "teleport.forward" => (hook()?.ready)(),
            "teleport.vice" => {
                let hook = hook()?;
                (hook.ready)()?;
                (hook.place)("vice").map(|_| ()).ok_or_else(|| {
                    "No Vice City position: set CPTNTRAINER_VICE_CITY=x,y,z (docs/mod-menu.md)."
                        .into()
                })
            }
            // The keypad page's entries need no hook: they are the
            // menu's own list.
            id if id.starts_with("code.") => Ok(()),
            _ => NotYet.available(id),
        }
    }

    fn value(&self, id: Id) -> Value {
        match id {
            "teleport.card" => return Value::Number(self.card.max(1.0)),
            "teleport.wand" => return Value::Number(self.wand.max(1.0)),
            _ => {}
        }
        knobs::game()
            .and_then(|game| (game.value)(id))
            .unwrap_or(Value::None)
    }

    fn apply(&mut self, id: Id, value: Value) -> Result<Option<String>, String> {
        self.available(id)?;
        if let Some(answer) = knobs::game().and_then(|game| (game.apply)(id, value)) {
            return answer;
        }
        // code.N: the keypad page's entries — Enter shows the code,
        // no hook needed.
        if let Some(rest) = id.strip_prefix("code.") {
            let n: usize = rest
                .parse()
                .map_err(|_| format!("{id}: not a code entry."))?;
            let (name, code) = KEYPAD_CODES
                .get(n)
                .ok_or_else(|| format!("{id}: no such code entry."))?;
            return Ok(Some(format!("{name}: {code}")));
        }
        let hook = hook()?;
        let slot = |id: &str, prefix: &str| -> Option<usize> {
            let rest = id.strip_prefix(prefix)?;
            if rest.is_empty() {
                return Some(0);
            }
            rest.parse::<usize>()
                .ok()
                .map(|n| n.saturating_sub(1))
                .filter(|&n| n < 3)
        };
        if slot(id, "teleport.save").is_some() {
            let here = (hook.position)()?;
            self.saved = Some(here);
            // The place survives the session in the settings file.
            saved_persist(here);
            return Ok(Some(format!("Saved {}.", at(here))));
        }
        if id == "teleport.load" {
            // This session's save first, then the settings file's.
            let to = self
                .saved
                .or_else(saved_stored)
                .ok_or("Nothing saved yet: use Save position first.")?;
            return (hook.teleport)(to, HOLD_MS).map(Some);
        }
        // teleport.city_<name>: the named place's coordinates.
        if let Some(name) = id.strip_prefix("teleport.city_") {
            let to = (hook.place)(name).ok_or_else(|| format!("No coordinates for {name}."))?;
            return (hook.teleport)(to, HOLD_MS * 2).map(Some);
        }
        // teleport.<list>.N: one bundled spot each.
        for (prefix, which) in [
            ("teleport.card.", "card"),
            ("teleport.wand.", "wand"),
            ("teleport.unique.", "unique"),
            ("teleport.shop.", "shop"),
            ("teleport.easter.", "easter"),
        ] {
            if let Some(rest) = id.strip_prefix(prefix) {
                let n: usize = rest
                    .parse()
                    .map_err(|_| format!("{id}: not a spot number."))?;
                let spot =
                    crate::spots::spot(which, n).ok_or_else(|| format!("No {which} spot {n}."))?;
                let out = (hook.teleport)(spot.at, HOLD_MS * 2);
                if which == "card" && out.is_ok() {
                    crate::dones::mark(which, n);
                }
                return out.map(Some);
            }
        }
        match id {
            "teleport.where" => {
                let here = (hook.position)()?;
                Ok(Some(format!("Here: {}.", at(here))))
            }
            "teleport.card" | "teleport.wand" => {
                let (which, count) = if id == "teleport.card" {
                    ("card", crate::spots::card_spots().len())
                } else {
                    ("wand", crate::spots::wand_spots().len())
                };
                let Value::Number(v) = value else {
                    return Err(format!("{which}: a spot number from 1 to {count}."));
                };
                let n = (v.round() as usize).clamp(1, count);
                let spot =
                    crate::spots::spot(which, n).ok_or_else(|| format!("No {which} spot {n}."))?;
                if id == "teleport.card" {
                    self.card = n as f64;
                } else {
                    self.wand = n as f64;
                }
                let out = (hook.teleport)(spot.at, HOLD_MS * 2);
                if which == "card" && out.is_ok() {
                    crate::dones::mark(which, n);
                }
                out.map(Some)
            }
            "teleport.forward" => {
                let here = (hook.position)()?;
                let [hx, hy] = (hook.heading)().ok_or("The player's heading is not known.")?;
                let to = [here[0] + hx * HOP_M, here[1] + hy * HOP_M, here[2]];
                (hook.teleport)(to, HOLD_MS / 3).map(Some)
            }
            "teleport.vice" => {
                let to = (hook.place)("vice").ok_or("No Vice City position.")?;
                (hook.teleport)(to, HOLD_MS * 2).map(Some)
            }
            _ => NotYet.apply(id, value),
        }
    }

    fn wake(&self, id: Id) {
        if let Some(game) = knobs::game() {
            (game.wake)(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game hook that owns the wanted level and nothing else.
    fn available(id: &str) -> Option<Result<(), String>> {
        (id == "player.wanted").then_some(Ok(()))
    }
    fn value(id: &str) -> Option<Value> {
        (id == "player.wanted").then_some(Value::Number(2.0))
    }
    fn apply(id: &str, value: Value) -> Option<Result<Option<String>, String>> {
        (id == "player.wanted").then(|| Ok(Some(format!("asked for {value:?}"))))
    }

    #[test]
    fn the_game_hook_answers_its_items_and_the_rest_say_why_not() {
        let _one = knobs::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Without a hook every script feature says why it is not there.
        let mut player = Player::default();
        if knobs::game().is_none() {
            assert_eq!(player.available("player.wanted"), Err(NOT_YET.into()));
            assert_eq!(player.value("player.wanted"), Value::None);
        }
        knobs::provide_game(knobs::GameHook {
            available,
            value,
            apply,
            wake: |_| {},
        });
        assert_eq!(player.available("player.wanted"), Ok(()));
        assert_eq!(player.value("player.wanted"), Value::Number(2.0));
        assert_eq!(
            player.apply("player.wanted", Value::Number(3.0)),
            Ok(Some("asked for Number(3.0)".into()))
        );
        // What the hook does not own goes on as before.
        assert_eq!(player.available("player.god"), Err(NOT_YET.into()));
        assert_eq!(player.value("player.god"), Value::None);
        assert!(player.apply("player.god", Value::Bool(true)).is_err());
        assert!(player.available("teleport.save").is_err() || knobs::player().is_some());
    }
}
