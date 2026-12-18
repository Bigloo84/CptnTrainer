// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The layout of the emote wheel, after the inventory wheel of Grand Theft
//! Auto VI: not a pie but eight rectangular tiles set around an empty
//! middle (one on top, one below, two pairs on the sides and two on the
//! diagonals), a wide gap between them, the name of the aimed one written
//! in the middle.
//!
//! The numbers are measured on a 675-pixel-high picture of that screen and
//! scaled to the real one by [`scale`]. Pure arithmetic: nothing here reads
//! the game or the window.

/// Tiles around the wheel; the first is straight up, the rest follow
/// clockwise.
pub const SLOTS: usize = 8;
/// The height of the picture the layout was measured on, in pixels.
pub const REF_H: f32 = 675.0;
/// A tile's width and height on that picture.
pub const TILE_W: f32 = 118.0;
pub const TILE_H: f32 = 75.0;
/// The radius of the empty middle, where the name is written.
pub const HUB: f32 = 70.0;
/// How much the aimed tile grows.
pub const GROW: f32 = 1.05;

/// The tiles' centres from the wheel's centre (x right, y down), on the
/// measured picture: top, then clockwise.
const OFFSETS: [(f32, f32); SLOTS] = [
    (0.0, -176.0),
    (145.0, -107.0),
    (182.0, -6.0),
    (145.0, 95.0),
    (0.0, 163.0),
    (-145.0, 95.0),
    (-182.0, -6.0),
    (-145.0, -107.0),
];

/// The factor from the measured picture to a screen `screen_h` high.
pub fn scale(screen_h: f32) -> f32 {
    (screen_h / REF_H).max(0.4)
}

/// Where a tile's centre sits, from the wheel's centre, on a screen scaled
/// by `scale` (x right, y down).
pub fn item_offset(slot: usize, scale: f32) -> (f32, f32) {
    let (x, y) = OFFSETS[slot % SLOTS];
    (x * scale, y * scale)
}

/// The tile a direction points to: `dx` right and `dy` down, any length
/// (a stick, a mouse offset). The tile whose own direction from the centre
/// is the closest wins.
pub fn slot_toward(dx: f32, dy: f32) -> usize {
    let len = dx.hypot(dy);
    if len <= f32::EPSILON {
        return 0;
    }
    let (ux, uy) = (dx / len, dy / len);
    let mut best = (0, f32::MIN);
    for (slot, &(x, y)) in OFFSETS.iter().enumerate() {
        let l = x.hypot(y);
        let dot = ux * x / l + uy * y / l;
        if dot > best.1 {
            best = (slot, dot);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_directions_point_to_the_four_straight_tiles() {
        assert_eq!(slot_toward(0.0, -1.0), 0);
        assert_eq!(slot_toward(1.0, 0.0), 2);
        assert_eq!(slot_toward(0.0, 1.0), 4);
        assert_eq!(slot_toward(-1.0, 0.0), 6);
        assert_eq!(slot_toward(0.0, 0.0), 0);
    }

    #[test]
    fn each_tile_is_reached_by_its_own_direction() {
        for slot in 0..SLOTS {
            let (x, y) = item_offset(slot, 1.0);
            assert_eq!(slot_toward(x, y), slot, "slot {slot}");
            assert_eq!(slot_toward(x * 3.0, y * 3.0), slot, "slot {slot}, far");
        }
    }

    #[test]
    fn the_layout_is_mirrored_left_to_right() {
        for (a, b) in [(1, 7), (2, 6), (3, 5)] {
            let (xa, ya) = item_offset(a, 1.0);
            let (xb, yb) = item_offset(b, 1.0);
            assert_eq!(xa, -xb);
            assert_eq!(ya, yb);
        }
    }

    #[test]
    fn tiles_never_touch_each_other_nor_the_middle() {
        let rect = |s: usize| {
            let (x, y) = item_offset(s, 1.0);
            let (w, h) = (TILE_W * GROW, TILE_H * GROW);
            (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0)
        };
        for a in 0..SLOTS {
            let (l, t, r, b) = rect(a);
            // The middle's disc stays clear: the nearest corner is outside it.
            let nx = 0.0f32.clamp(l, r);
            let ny = 0.0f32.clamp(t, b);
            assert!(nx.hypot(ny) > HUB, "tile {a} reaches the middle");
            for c in (a + 1)..SLOTS {
                let (l2, t2, r2, b2) = rect(c);
                let apart = r <= l2 || r2 <= l || b <= t2 || b2 <= t;
                assert!(apart, "tiles {a} and {c} overlap");
            }
        }
    }

    #[test]
    fn the_scale_follows_the_screen_height() {
        assert!((scale(675.0) - 1.0).abs() < 1e-6);
        assert!((scale(1350.0) - 2.0).abs() < 1e-6);
        assert!(scale(10.0) >= 0.4);
    }
}
