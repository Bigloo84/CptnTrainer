// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The crash guard. What was switched on last is written down and crossed
//! out a few seconds later. A note still there at the next start means the
//! game closed right after it: that row goes into quarantine, and nothing
//! switches it on by itself again (pins, kept switches) until the player
//! does. A crash inside the title cannot be caught from here; this only
//! keeps one from coming back at every launch.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a row has to stay harmless to be crossed out.
const WINDOW: Duration = Duration::from_secs(8);

struct State {
    /// The row written down, and when.
    armed: Option<(String, Instant)>,
    quarantine: BTreeSet<String>,
    /// What the message at the next menu opening says.
    notice: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State {
    armed: None,
    quarantine: BTreeSet::new(),
    notice: None,
});
/// Whether a row is written down: the frame's cheap read.
static ARMED: AtomicBool = AtomicBool::new(false);

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn last_file() -> PathBuf {
    crate::settings::dir().join("CptnTrainer-lastaction.txt")
}

fn quarantine_file() -> PathBuf {
    crate::settings::dir().join("CptnTrainer-quarantine.txt")
}

fn save(list: &BTreeSet<String>) {
    let text: String = list.iter().map(|id| format!("{id}\n")).collect();
    let _ = std::fs::write(quarantine_file(), text);
}

/// Rows that only draw or navigate: nothing in them reaches the title.
fn harmless(id: &str) -> bool {
    ["menu.", "settings.", "display.", "go.", "misc.screenshot"]
        .iter()
        .any(|p| id.starts_with(p))
}

/// Once at startup, before anything is restored. The row of a session that
/// ended inside its window, if any.
pub fn boot() -> Option<String> {
    let mut s = state();
    s.quarantine = std::fs::read_to_string(quarantine_file())
        .map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default();
    let culprit = std::fs::read_to_string(last_file())
        .ok()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())?;
    let _ = std::fs::remove_file(last_file());
    if s.quarantine.insert(culprit.clone()) {
        save(&s.quarantine);
    }
    s.notice = Some(format!(
        "Anti-crash: the game closed right after \"{culprit}\" — it will not be switched on by itself."
    ));
    Some(culprit)
}

/// The player (or a pin) switches `id` on: written down until [`tick`]
/// crosses it out.
pub fn arm(id: &str) {
    if harmless(id) {
        return;
    }
    let mut s = state();
    let same = s.armed.as_ref().is_some_and(|(a, _)| a == id);
    s.armed = Some((id.to_owned(), Instant::now()));
    ARMED.store(true, Ordering::Relaxed);
    // A held arrow asks many times a second: one write is enough.
    if !same {
        let _ = std::fs::create_dir_all(crate::settings::dir());
        let _ = std::fs::write(last_file(), id);
    }
}

/// Every frame of the title: the row written down survived its window.
pub fn tick() {
    if !ARMED.load(Ordering::Relaxed) {
        return;
    }
    let Ok(mut s) = STATE.try_lock() else { return };
    if s.armed.as_ref().is_some_and(|(_, at)| at.elapsed() >= WINDOW) {
        s.armed = None;
        ARMED.store(false, Ordering::Relaxed);
        let _ = std::fs::remove_file(last_file());
    }
}

/// The trainer leaves cleanly: nothing to blame.
pub fn disarm() {
    state().armed = None;
    ARMED.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_file(last_file());
}

/// Whether `id` must not be switched on by itself.
pub fn quarantined(id: &str) -> bool {
    state().quarantine.contains(id)
}

/// The player switches `id` on themselves: it gets its chance back.
pub fn forgive(id: &str) {
    let mut s = state();
    if s.quarantine.remove(id) {
        save(&s.quarantine);
    }
}

/// Empties the quarantine; how many rows it held.
pub fn clear() -> usize {
    let mut s = state();
    let n = s.quarantine.len();
    s.quarantine.clear();
    save(&s.quarantine);
    n
}

/// The message owed to the player, once.
pub fn take_notice() -> Option<String> {
    state().notice.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_that_dies_inside_the_window_quarantines_its_last_row() {
        arm("sbx.gun");
        assert_eq!(boot().as_deref(), Some("sbx.gun"));
        assert!(quarantined("sbx.gun"));
        forgive("sbx.gun");
        assert!(!quarantined("sbx.gun"));
        arm("menu.scale");
        assert_eq!(boot(), None);
    }
}
