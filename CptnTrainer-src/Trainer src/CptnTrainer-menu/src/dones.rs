// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Which collection spots the player already teleported to, kept in a file across runs, so the
//! teleport lists can show "(Done N)" next to them.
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

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// spot key (`"card.12"`) -> its order within its own list (1-based).
static DONE: OnceLock<Mutex<HashMap<String, u32>>> = OnceLock::new();

fn file() -> std::path::PathBuf {
    crate::settings::dir().join("CptnTrainer-Spots.txt")
}

fn map() -> &'static Mutex<HashMap<String, u32>> {
    DONE.get_or_init(|| {
        let mut per_list: HashMap<String, u32> = HashMap::new();
        let mut done = HashMap::new();
        if let Ok(text) = std::fs::read_to_string(file()) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let Some((which, n)) = line.split_once('.') else {
                    continue;
                };
                let Ok(n) = n.parse::<u32>() else {
                    continue;
                };
                let order = per_list.entry(which.to_owned()).or_insert(0);
                *order += 1;
                done.insert(format!("{which}.{n}"), *order);
            }
        }
        Mutex::new(done)
    })
}

/// `id` (`teleport.card.12`) split into its list and spot number —
/// collection cards only: the other teleport lists are not tracked.
fn spot_of(id: &str) -> Option<(&str, usize)> {
    let rest = id.strip_prefix("teleport.card.")?;
    rest.parse().ok().map(|n| ("card", n))
}

/// Records `which.n` as done, once; its order within `which`'s list.
/// Called after the teleport was asked for.
pub fn mark(which: &str, n: usize) {
    let key = format!("{which}.{n}");
    {
        let mut done = map().lock().unwrap_or_else(|e| e.into_inner());
        if done.contains_key(&key) {
            return;
        }
        let order = done
            .keys()
            .filter(|k| k.starts_with(&format!("{which}.")))
            .count() as u32
            + 1;
        done.insert(key.clone(), order);
    }
    let path = file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(f, "{key}");
    }
}

/// `" (Done N)"` for a spot already done — N its order in its list —
/// else none.
pub fn suffix(id: &str) -> Option<String> {
    let (which, n) = spot_of(id)?;
    let done = map().lock().unwrap_or_else(|e| e.into_inner());
    done.get(&format!("{which}.{n}"))
        .map(|order| format!(" (Done {order})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spot_ids_parse() {
        assert_eq!(spot_of("teleport.card.12"), Some(("card", 12)));
        assert_eq!(spot_of("teleport.card"), None);
        // Only the cards are tracked: the other teleport lists are not.
        assert_eq!(spot_of("teleport.easter.3"), None);
        assert_eq!(spot_of("teleport.wand.7"), None);
        assert_eq!(spot_of("teleport.city_london"), None);
        assert_eq!(spot_of("player.god"), None);
    }
}
