// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The artwork of the emote wheel, in the manner of the weapon wheel of
//! the Grand Theft Auto games: eight dark, translucent wedges around an
//! empty hub, thin pale edges, the wedge under the aim lit in white with
//! a bright outline, a faint rim around the whole.
//!
//! Drawn once into RGBA pictures (straight alpha, 4x4 samples a pixel for
//! smooth edges), then scaled to the screen by the overlay's own sprite
//! blit. Pure arithmetic: nothing here reads the game or the window.

use std::f32::consts::{FRAC_PI_4, PI, TAU};
use std::sync::{Arc, OnceLock};

/// Wedges around the wheel; the first is straight up, the rest follow
/// clockwise.
pub const SLOTS: usize = 8;
/// The width, in wheel units, of the picture the artwork is drawn in; the
/// screen's wheel is scaled from it (`size / UNITS`).
pub const UNITS: f32 = 512.0;
/// The hub's radius, where the wedges begin.
pub const HUB: f32 = 96.0;
/// The wedges' outer radius.
pub const RIM: f32 = 248.0;
/// Where an item sits in its wedge, from the centre.
pub const MID: f32 = (HUB + RIM) * 0.5;
/// The pixels the artwork is drawn in, a side.
const PIXELS: usize = 512;
/// The empty width between two wedges, in wheel units.
const GAP: f32 = 6.0;
/// Samples a pixel along a side.
const SUB: usize = 4;

/// The wheel's pictures.
pub struct Art {
    /// A side, in pixels (the pictures are square).
    pub px: u32,
    /// The hub, the eight dark wedges and the rim.
    pub back: Arc<Vec<u8>>,
    /// One lit wedge each, transparent elsewhere: drawn over `back`.
    pub lit: Vec<Arc<Vec<u8>>>,
}

/// The wedge an angle belongs to: `angle` is clockwise from straight up,
/// in radians, any turn.
pub fn slice_of(angle: f32) -> usize {
    let turn = angle.rem_euclid(TAU);
    (((turn + PI / SLOTS as f32) / FRAC_PI_4).floor() as usize) % SLOTS
}

/// The angle of a wedge's centre, clockwise from straight up.
pub fn slice_angle(slot: usize) -> f32 {
    slot as f32 * FRAC_PI_4
}

/// Where a wedge's item sits, from the wheel's centre, on a wheel `scale`
/// times the artwork (x right, y down).
pub fn item_offset(slot: usize, scale: f32) -> (f32, f32) {
    let a = slice_angle(slot);
    (a.sin() * MID * scale, -a.cos() * MID * scale)
}

/// What one sample of the picture is.
#[derive(Clone, Copy)]
enum Spot {
    /// Nothing of the wheel.
    Clear,
    /// In wedge `slot`, `edge` units from its edge.
    Wedge { slot: usize, edge: f32 },
    /// In the hub disc, `edge` units from its edge.
    Hub { edge: f32 },
    /// On the rim line around the wedges.
    Rim,
}

/// The wheel's point at (`x`, `y`) units from its centre (y down).
fn spot(x: f32, y: f32) -> Spot {
    let r = x.hypot(y);
    if r < HUB - GAP {
        return Spot::Hub { edge: (HUB - GAP) - r };
    }
    if (RIM + 4.0..=RIM + 5.6).contains(&r) {
        return Spot::Rim;
    }
    if r < HUB || r > RIM {
        return Spot::Clear;
    }
    let angle = x.atan2(-y);
    let slot = slice_of(angle);
    let off = (angle - slice_angle(slot) + PI).rem_euclid(TAU) - PI;
    // The distance to the wedge's side: the point's own radius times the
    // sine of the angle left to the boundary.
    let side = r * (PI / SLOTS as f32 - off.abs()).max(0.0).sin() - GAP * 0.5;
    if side < 0.0 {
        return Spot::Clear;
    }
    Spot::Wedge {
        slot,
        edge: side.min(r - HUB).min(RIM - r),
    }
}

/// A colour of the artwork: straight RGB and an alpha in 0..=1.
type Paint = ([f32; 3], f32);

/// The dark wedge's fill and its pale edge.
const DARK: Paint = ([8.0, 10.0, 16.0], 0.62);
const EDGE: Paint = ([214.0, 220.0, 232.0], 0.46);
/// The lit wedge's fill and its bright outline, over the dark one.
const LIT: Paint = ([255.0, 255.0, 255.0], 0.30);
const LIT_EDGE: Paint = ([255.0, 255.0, 255.0], 0.96);
const RIM_LINE: Paint = ([214.0, 220.0, 232.0], 0.34);
const HUB_FILL: Paint = ([8.0, 10.0, 16.0], 0.42);
const HUB_EDGE: Paint = ([214.0, 220.0, 232.0], 0.36);

/// `edge` units from a border `width` wide: how much of the border colour
/// shows (1 inside it, fading over one unit past it).
fn border(edge: f32, width: f32) -> f32 {
    (width + 0.5 - edge).clamp(0.0, 1.0)
}

/// `over` laid on `under`, both straight.
fn lay(under: Paint, over: Paint) -> Paint {
    let a = over.1 + under.1 * (1.0 - over.1);
    if a <= 0.0 {
        return ([0.0; 3], 0.0);
    }
    let mut c = [0.0; 3];
    for (k, v) in c.iter_mut().enumerate() {
        *v = (over.0[k] * over.1 + under.0[k] * under.1 * (1.0 - over.1)) / a;
    }
    (c, a)
}

/// What the dark artwork is at a sample.
fn back_paint(s: Spot) -> Paint {
    match s {
        Spot::Clear => ([0.0; 3], 0.0),
        Spot::Rim => RIM_LINE,
        Spot::Hub { edge } => {
            let e = border(edge, 1.2);
            lay(HUB_FILL, (HUB_EDGE.0, HUB_EDGE.1 * e))
        }
        Spot::Wedge { edge, .. } => {
            let e = border(edge, 1.0);
            lay(DARK, (EDGE.0, EDGE.1 * e))
        }
    }
}

/// What the lit artwork of `slot` is at a sample.
fn lit_paint(s: Spot, slot: usize) -> Paint {
    match s {
        Spot::Wedge { slot: at, edge } if at == slot => {
            let e = border(edge, 2.4);
            lay(LIT, (LIT_EDGE.0, LIT_EDGE.1 * e))
        }
        _ => ([0.0; 3], 0.0),
    }
}

/// Averages `SUB * SUB` samples of a paint over each pixel (premultiplied,
/// so a half-covered edge does not darken) into straight RGBA bytes.
fn render(paint: impl Fn(f32, f32) -> Paint) -> Vec<u8> {
    let unit = UNITS / PIXELS as f32;
    let half = UNITS * 0.5;
    let mut out = vec![0u8; PIXELS * PIXELS * 4];
    let n = (SUB * SUB) as f32;
    for py in 0..PIXELS {
        for px in 0..PIXELS {
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let x = (px as f32 + (sx as f32 + 0.5) / SUB as f32) * unit - half;
                    let y = (py as f32 + (sy as f32 + 0.5) / SUB as f32) * unit - half;
                    let (c, al) = paint(x, y);
                    r += c[0] * al;
                    g += c[1] * al;
                    b += c[2] * al;
                    a += al;
                }
            }
            if a <= 0.0 {
                continue;
            }
            let at = (py * PIXELS + px) * 4;
            out[at] = (r / a).round().clamp(0.0, 255.0) as u8;
            out[at + 1] = (g / a).round().clamp(0.0, 255.0) as u8;
            out[at + 2] = (b / a).round().clamp(0.0, 255.0) as u8;
            out[at + 3] = (a / n * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// The wheel's artwork, drawn on first use and kept.
pub fn art() -> &'static Art {
    static ART: OnceLock<Art> = OnceLock::new();
    ART.get_or_init(|| Art {
        px: PIXELS as u32,
        back: Arc::new(render(|x, y| back_paint(spot(x, y)))),
        lit: (0..SLOTS)
            .map(|slot| Arc::new(render(move |x, y| lit_paint(spot(x, y), slot))))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(img: &[u8], x: f32, y: f32) -> u8 {
        let unit = UNITS / PIXELS as f32;
        let px = ((x + UNITS * 0.5) / unit) as usize;
        let py = ((y + UNITS * 0.5) / unit) as usize;
        img[(py * PIXELS + px) * 4 + 3]
    }

    #[test]
    fn slices_turn_clockwise_from_the_top() {
        assert_eq!(slice_of(0.0), 0);
        assert_eq!(slice_of(slice_angle(3)), 3);
        assert_eq!(slice_of(-0.1), 0);
        assert_eq!(slice_of(-FRAC_PI_4), 7);
        assert_eq!(slice_of(TAU + slice_angle(5)), 5);
        // The boundary between 0 and 1 is 22.5 degrees.
        assert_eq!(slice_of(0.38), 0);
        assert_eq!(slice_of(0.40), 1);
    }

    #[test]
    fn items_sit_in_their_own_wedge() {
        for slot in 0..SLOTS {
            let (x, y) = item_offset(slot, 1.0);
            match spot(x, y) {
                Spot::Wedge { slot: at, edge } => {
                    assert_eq!(at, slot);
                    assert!(edge > 20.0, "the item sits well inside its wedge");
                }
                _ => panic!("slot {slot} is not on a wedge"),
            }
        }
    }

    #[test]
    fn the_artwork_has_wedges_gaps_hub_and_rim() {
        let a = art();
        assert_eq!(a.back.len(), PIXELS * PIXELS * 4);
        assert_eq!(a.lit.len(), SLOTS);
        for slot in 0..SLOTS {
            let (x, y) = item_offset(slot, 1.0);
            assert!(alpha(&a.back, x, y) > 100, "wedge {slot} is dark");
        }
        // Between wedge 0 and 1, on the boundary at 22.5 degrees.
        let b = FRAC_PI_4 * 0.5;
        let (bx, by) = (b.sin() * MID, -b.cos() * MID);
        assert_eq!(alpha(&a.back, bx, by), 0, "a gap between wedges");
        // The hub is lightly filled, the space between hub and wedges is not.
        assert!(alpha(&a.back, 0.0, 0.0) > 50);
        assert_eq!(alpha(&a.back, 0.0, -(HUB - GAP * 0.5)), 0);
        // The rim line.
        assert!(alpha(&a.back, 0.0, -(RIM + 4.8)) > 30);
        assert_eq!(alpha(&a.back, 0.0, -(RIM + 12.0)), 0);
    }

    #[test]
    fn a_lit_wedge_is_only_its_own() {
        let a = art();
        for slot in 0..SLOTS {
            let (x, y) = item_offset(slot, 1.0);
            assert!(alpha(&a.lit[slot], x, y) > 40, "wedge {slot} lights");
            for other in (0..SLOTS).filter(|&o| o != slot) {
                let (ox, oy) = item_offset(other, 1.0);
                assert_eq!(alpha(&a.lit[slot], ox, oy), 0);
            }
            assert_eq!(alpha(&a.lit[slot], 0.0, 0.0), 0, "never the hub");
        }
    }

    #[test]
    fn the_artwork_is_the_same_turned_by_a_wedge() {
        // Wedge 2 is wedge 0 turned a quarter: same pixels, rotated.
        let a = art();
        let (x0, y0) = (0.0, -MID);
        let (x2, y2) = (MID, 0.0);
        assert_eq!(alpha(&a.lit[0], x0, y0), alpha(&a.lit[2], x2, y2));
    }

    /// Writes the artwork's picture (the dark wheel and wedge 1 lit) for a
    /// look: `target/wheelgfx.rgba`, 512x512.
    #[test]
    fn dump() {
        let a = art();
        let mut img = vec![0u8; PIXELS * PIXELS * 4];
        for i in 0..PIXELS * PIXELS {
            img[i * 4] = 70;
            img[i * 4 + 1] = 96;
            img[i * 4 + 2] = 70;
            img[i * 4 + 3] = 255;
        }
        for layer in [&a.back, &a.lit[1]] {
            for i in 0..PIXELS * PIXELS {
                let al = layer[i * 4 + 3] as f32 / 255.0;
                for c in 0..3 {
                    let under = img[i * 4 + c] as f32;
                    img[i * 4 + c] = (layer[i * 4 + c] as f32 * al + under * (1.0 - al)) as u8;
                }
            }
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("wheelgfx.rgba"), img);
    }
}
