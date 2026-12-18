// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! A button (or chord) told apart: a short press is not the trainer's (it reaches the
//! title untouched), a press held long enough is.

use std::time::{Duration, Instant};

/// Follows one button, a sample at a time.
#[derive(Debug, Default)]
pub struct LongPress {
    /// When the button went down, while it is down.
    since: Option<Instant>,
    /// The press already answered: it answers once, however long it lasts.
    spent: bool,
}

impl LongPress {
    pub const fn new() -> Self {
        Self {
            since: None,
            spent: false,
        }
    }

    /// One sample: whether `down` now, at `now`. `true` once per press, on
    /// the first sample at which it has been held for `long`.
    pub fn step(&mut self, down: bool, now: Instant, long: Duration) -> bool {
        if !down {
            self.since = None;
            self.spent = false;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if !self.spent && now.saturating_duration_since(since) >= long {
            self.spent = true;
            return true;
        }
        false
    }

    /// Forgets the press (the window lost its focus, a menu opened over it).
    pub fn reset(&mut self) {
        self.since = None;
        self.spent = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_millis(450);

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn a_short_press_never_answers() {
        let t0 = Instant::now();
        let mut b = LongPress::new();
        assert!(!b.step(true, at(t0, 0), LONG));
        assert!(!b.step(true, at(t0, 200), LONG));
        assert!(!b.step(true, at(t0, 449), LONG));
        assert!(!b.step(false, at(t0, 460), LONG));
        // And the next press starts again from nothing.
        assert!(!b.step(true, at(t0, 470), LONG));
        assert!(!b.step(true, at(t0, 800), LONG));
    }

    #[test]
    fn a_long_press_answers_once() {
        let t0 = Instant::now();
        let mut b = LongPress::new();
        assert!(!b.step(true, at(t0, 0), LONG));
        assert!(b.step(true, at(t0, 450), LONG));
        assert!(!b.step(true, at(t0, 500), LONG));
        assert!(!b.step(true, at(t0, 5000), LONG));
        // Let go, press again, hold again: answers again.
        assert!(!b.step(false, at(t0, 5100), LONG));
        assert!(!b.step(true, at(t0, 5200), LONG));
        assert!(b.step(true, at(t0, 5650), LONG));
    }

    #[test]
    fn reset_forgets_a_press_in_progress() {
        let t0 = Instant::now();
        let mut b = LongPress::new();
        assert!(!b.step(true, at(t0, 0), LONG));
        b.reset();
        // Still down, but counted from here.
        assert!(!b.step(true, at(t0, 600), LONG));
        assert!(b.step(true, at(t0, 1050), LONG));
    }
}
