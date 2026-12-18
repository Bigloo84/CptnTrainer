// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The overlay's draw list (`Cmd`) and the painter that turns it into a picture: what the Emote
//! Wheel, the HUDs, the Editor Mode and mods draw on top of the game.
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
use std::sync::{Arc, Mutex};

/// Pointer-compared RGBA buffer so static/cached sprites never force repaints.
#[derive(Clone, Debug)]
pub struct SpriteData(pub Arc<Vec<u8>>);

impl PartialEq for SpriteData {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

use crate::app::{Frame, height, system_fonts};
use crate::font::{Atlas, Face, FontSource};
use crate::knobs;
use crate::paint::{Canvas, Colour, Layers};

/// Draw commands kept per frame at most; the rest are dropped.
pub const MAX_COMMANDS: usize = 1024;
/// The picture's largest size, in pixels (an 8-bit 4K picture and a bit more).
const MAX_W: i32 = 4096;
const MAX_H: i32 = 2304;
/// Text size when a mod gives none, in pixels of a 1080-line picture.
pub const DEFAULT_SIZE: f32 = 20.0;
const MIN_SIZE: f32 = 6.0;
const MAX_SIZE: f32 = 200.0;
/// Sizes kept as glyph atlases at once.
const ATLASES: usize = 12;

/// One thing to draw. Colours are straight RGBA.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// `text` with its top-left corner at (`x`, `y`), `size` pixels tall (the em).
    Text {
        x: f32,
        y: f32,
        text: String,
        size: f32,
        colour: Colour,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        colour: Colour,
    },
    Line { x1: f32, y1: f32, x2: f32, y2: f32, width: f32, colour: Colour },
    Circle { x: f32, y: f32, radius: f32, width: f32, colour: Colour },
    SemiCircle { x: f32, y: f32, radius: f32, colour: Colour },
    /// A filled rounded rectangle in one primitive: painted in a single
    /// pass it carries no overlaps, so a semi-transparent colour stays
    /// even — what an assembly of rectangles and corner disks cannot do.
    RoundRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        colour: Colour,
    },
    Sprite {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        src_w: u32,
        src_h: u32,
        alpha: u8,
        pixels: SpriteData,
    },
}

/// Paints draw lists; keeps the glyph atlases of the sizes it has met.
pub struct Painter {
    source: Box<dyn FontSource + Send>,
    atlases: HashMap<u32, Atlas>,
}

/// A painted list: its top-left corner on the picture and its pixels.
pub struct Painted {
    pub origin: (i32, i32),
    pub layers: Layers,
}

impl Painter {
    pub fn new(source: Box<dyn FontSource + Send>) -> Painter {
        Painter {
            source,
            atlases: HashMap::new(),
        }
    }

    fn atlas(&mut self, px: u32) -> &Atlas {
        if self.atlases.len() >= ATLASES && !self.atlases.contains_key(&px) {
            self.atlases.clear();
        }
        self.atlases
            .entry(px)
            .or_insert_with(|| self.source.atlas(Face::Body, px))
    }

    /// `cmds` painted for a picture whose scale against 1080 lines is
    /// `scale`; `None` when nothing is to be seen.
    pub fn paint(&mut self, cmds: &[Cmd], scale: f32) -> Option<Painted> {
        let scale = if scale.is_finite() {
            scale.clamp(0.25, 8.0)
        } else {
            1.0
        };
        let px_of = |size: f32| {
            let size = if size.is_finite() { size } else { DEFAULT_SIZE };
            (size.clamp(MIN_SIZE, MAX_SIZE) * scale).round().max(6.0) as u32
        };
        let int = |v: f32| (v * scale).round().clamp(-1e6, 1e6) as i32;
        // Boxes in picture pixels: (x0, y0, x1, y1) and the command's baseline.
        let mut boxes = Vec::with_capacity(cmds.len().min(MAX_COMMANDS));
        for cmd in cmds.iter().take(MAX_COMMANDS) {
            boxes.push(match cmd {
                Cmd::Text {
                    x,
                    y,
                    text,
                    size,
                    colour,
                } => {
                    if colour[3] == 0 || text.is_empty() {
                        continue;
                    }
                    let atlas = self.atlas(px_of(*size));
                    let (w, h, ascent) = (atlas.measure(text), atlas.height(), atlas.ascent);
                    let (x0, y0) = (int(*x), int(*y));
                    (x0, y0, x0 + w, y0 + h, ascent)
                }
                Cmd::Rect { x, y, w, h, colour } => {
                    if colour[3] == 0 || !(*w > 0.0 && *h > 0.0) {
                        continue;
                    }
                    let (x0, y0) = (int(*x), int(*y));
                    (x0, y0, x0 + int(*w).max(1), y0 + int(*h).max(1), 0)
                }
                Cmd::Line { x1, y1, x2, y2, width, colour } => {
                    if colour[3] == 0 { continue; }
                    let r = (width.abs() * scale / 2.0).max(0.5).ceil() as i32 + 1;
                    let (a, b, c, d) = (int(*x1), int(*y1), int(*x2), int(*y2));
                    (a.min(c) - r, b.min(d) - r, a.max(c) + r + 1, b.max(d) + r + 1, 0)
                }
                Cmd::Circle { x, y, radius, width, colour } => {
                    if colour[3] == 0 || *radius <= 0.0 { continue; }
                    let r = int(*radius + width.abs() / 2.0) + 1;
                    let (cx, cy) = (int(*x), int(*y));
                    (cx-r, cy-r, cx+r+1, cy+r+1, 0)
                }
                Cmd::SemiCircle { x, y, radius, colour } => {
                    if colour[3] == 0 || *radius <= 0.0 { continue; }
                    let r = int(*radius) + 1;
                    let (cx, cy) = (int(*x), int(*y));
                    (cx-r, cy-r, cx+r+1, cy+1, 0)
                }
                Cmd::RoundRect { x, y, w, h, colour, .. } => {
                    if colour[3] == 0 || !(*w > 0.0 && *h > 0.0) {
                        continue;
                    }
                    // A pixel of margin: the antialiased edge bleeds
                    // outside the box the corners are rounded into.
                    let (x0, y0) = (int(*x), int(*y));
                    (
                        x0 - 1,
                        y0 - 1,
                        x0 + int(*w).max(1) + 2,
                        y0 + int(*h).max(1) + 2,
                        0,
                    )
                }
                Cmd::Sprite { x, y, w, h, alpha, .. } => {
                    if *alpha == 0 || !(*w > 0.0 && *h > 0.0) {
                        continue;
                    }
                    let (x0, y0) = (int(*x), int(*y));
                    (x0, y0, x0 + int(*w).max(1) + 1, y0 + int(*h).max(1) + 1, 0)
                }
            });
        }
        // The union of what is drawn, kept on the picture (no negative
        // corner) and within a side's limit.
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(a, b, c, d, _) in &boxes {
            if c <= 0 || d <= 0 || a >= MAX_W || b >= MAX_H || c <= a || d <= b {
                continue;
            }
            x0 = x0.min(a.max(0));
            y0 = y0.min(b.max(0));
            x1 = x1.max(c.min(MAX_W));
            y1 = y1.max(d.min(MAX_H));
        }
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let mut canvas = Canvas::new(w, h);
        let mut at = boxes.iter();
        for cmd in cmds.iter().take(MAX_COMMANDS) {
            // The same commands were skipped above, in the same order.
            match cmd {
                Cmd::Text {
                    text, size, colour, ..
                } => {
                    if colour[3] == 0 || text.is_empty() {
                        continue;
                    }
                    let Some(&(a, b, _, _, ascent)) = at.next() else {
                        break;
                    };
                    let atlas = self.atlas(px_of(*size));
                    canvas.text(atlas, a - x0, b - y0 + ascent, text, *colour);
                }
                Cmd::Rect { w, h, colour, .. } => {
                    if colour[3] == 0 || !(*w > 0.0 && *h > 0.0) {
                        continue;
                    }
                    let Some(&(a, b, c, d, _)) = at.next() else {
                        break;
                    };
                    canvas.fill(a - x0, b - y0, c - x0, d - y0, *colour);
                }
                Cmd::Line { x1, y1, x2, y2, width, colour } => {
                    if colour[3] == 0 { continue; }
                    let Some(&(a, b, _, _, _)) = at.next() else { break; };
                    canvas.stroke_line(int(*x1) - x0, int(*y1) - y0, int(*x2) - x0, int(*y2) - y0,
                        (*width * scale).abs().max(1.0), *colour);
                    let _ = (a, b);
                }
                Cmd::Circle { x, y, radius, width, colour } => {
                    if colour[3] == 0 || *radius <= 0.0 { continue; }
                    let Some(&(a, b, _, _, _)) = at.next() else { break; };
                    canvas.stroke_circle(int(*x) - x0, int(*y) - y0, int(*radius),
                        (*width * scale).abs(), *colour);
                    let _ = (a, b);
                }
                Cmd::SemiCircle { x, y, radius, colour } => {
                    if colour[3] == 0 || *radius <= 0.0 { continue; }
                    let Some(&(a, b, _, _, _)) = at.next() else { break; };
                    canvas.fill_semi_circle(int(*x) - x0, int(*y) - y0, int(*radius), *colour);
                    let _ = (a, b);
                }
                Cmd::RoundRect { x, y, w, h, radius, colour } => {
                    if colour[3] == 0 || !(*w > 0.0 && *h > 0.0) {
                        continue;
                    }
                    let Some(&(a, b, _, _, _)) = at.next() else { break; };
                    let xi = int(*x);
                    let yi = int(*y);
                    canvas.fill_rounded_rect(
                        xi - x0,
                        yi - y0,
                        xi + int(*w).max(1) - x0,
                        yi + int(*h).max(1) - y0,
                        (*radius * scale).max(0.0),
                        *colour,
                    );
                    let _ = (a, b);
                }
                Cmd::Sprite { x, y, w, h, src_w, src_h, alpha, pixels } => {
                    if *alpha == 0 || !(*w > 0.0 && *h > 0.0) {
                        continue;
                    }
                    let Some(_) = at.next() else { break; };
                    canvas.blit_rgba(
                        int(*x) - x0,
                        int(*y) - y0,
                        int(*w).max(1),
                        int(*h).max(1),
                        *src_w,
                        *src_h,
                        *alpha,
                        &pixels.0,
                    );
                }
            }
        }
        // There is no highlight band here: both layers share the same
        // allocation.
        let pixels = Arc::new(canvas.px);
        Some(Painted {
            origin: (x0, y0),
            layers: Layers {
                width: w,
                height: h,
                normal: pixels.clone(),
                selected: pixels,
                scale,
                ..Layers::default()
            },
        })
    }
}

/// The newest picture of the overlay and its number.
struct Current {
    version: u64,
    painted: Option<(Arc<Layers>, (i32, i32))>,
    /// What it was painted from: an unchanged list is not painted again.
    from: Option<(Vec<Cmd>, u32)>,
}

static CURRENT: Mutex<Current> = Mutex::new(Current {
    version: 0,
    painted: None,
    from: None,
});
static PAINTER: Mutex<Option<Painter>> = Mutex::new(None);

/// Sets what the overlay shows from the next present on: `cmds` (an empty
/// list: nothing). Called by the mods' thread once a frame, and only paints
/// when the list or the picture's height changed.
pub fn publish(cmds: &[Cmd]) {
    publish_with(cmds, height(), || system_fonts());
}

fn publish_with(cmds: &[Cmd], height: u32, source: impl FnOnce() -> Box<dyn FontSource + Send>) {
    let mut now = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    if cmds.is_empty() {
        if now.painted.take().is_some() || now.from.take().is_some() {
            now.version += 1;
        }
        knobs::set_work(knobs::LUA_DRAW, false);
        return;
    }
    let cmds = &cmds[..cmds.len().min(MAX_COMMANDS)];
    if now
        .from
        .as_ref()
        .is_some_and(|(c, h)| c == cmds && *h == height)
    {
        return;
    }
    let mut painter = PAINTER.lock().unwrap_or_else(|e| e.into_inner());
    let painter = painter.get_or_insert_with(|| Painter::new(source()));
    let painted = painter
        .paint(cmds, height.max(1) as f32 / 1080.0)
        .map(|p| (Arc::new(p.layers), p.origin));
    now.from = Some((cmds.to_vec(), height));
    now.version += 1;
    let seen = painted.is_some();
    now.painted = painted;
    knobs::set_work(knobs::LUA_DRAW, seen);
}

/// What a present draws for the mods, while `knobs::work()` says
/// [`knobs::LUA_DRAW`].
pub fn frame() -> Option<Frame> {
    let now = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    let (layers, origin) = now.painted.clone()?;
    Some(Frame {
        version: now.version,
        layers,
        origin: Some(origin),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::Dots;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Cmd {
        Cmd::Rect {
            x,
            y,
            w,
            h,
            colour: [255, 0, 0, 255],
        }
    }

    fn pixel(p: &Painted, layer: usize, x: u32, y: u32) -> [u8; 4] {
        let w = p.layers.width as usize;
        let at = (y as usize * w + x as usize) * 4;
        let pixels = if layer == 0 {
            &p.layers.normal
        } else {
            &p.layers.selected
        };
        pixels[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn a_rectangle_is_painted_at_its_place_and_scaled_with_the_picture() {
        let mut painter = Painter::new(Box::new(Dots));
        let p = painter.paint(&[rect(10.0, 20.0, 30.0, 8.0)], 1.0).unwrap();
        assert_eq!(
            (p.origin, p.layers.width, p.layers.height),
            ((10, 20), 30, 8)
        );
        assert_eq!(pixel(&p, 0, 0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&p, 1, 29, 7), [255, 0, 0, 255]);
        let p = painter.paint(&[rect(10.0, 20.0, 30.0, 8.0)], 2.0).unwrap();
        assert_eq!(
            (p.origin, p.layers.width, p.layers.height),
            ((20, 40), 60, 16)
        );
    }

    #[test]
    fn text_lands_inside_its_box_and_the_box_is_the_union() {
        let mut painter = Painter::new(Box::new(Dots));
        let text = Cmd::Text {
            x: 100.0,
            y: 50.0,
            text: "AB".into(),
            size: 20.0,
            colour: [255, 255, 255, 255],
        };
        let p = painter.paint(std::slice::from_ref(&text), 1.0).unwrap();
        assert_eq!(p.origin, (100, 50));
        // Two 20-pixel dot letters, 12 wide each.
        assert_eq!((p.layers.width, p.layers.height), (24, 20));
        assert!(
            (0..p.layers.height).any(|y| (0..p.layers.width).any(|x| pixel(&p, 0, x, y)[3] != 0)),
            "some of the letters are drawn"
        );
        let both = painter
            .paint(&[text, rect(0.0, 0.0, 10.0, 10.0)], 1.0)
            .unwrap();
        assert_eq!(both.origin, (0, 0));
        assert_eq!((both.layers.width, both.layers.height), (124, 70));
    }

    #[test]
    fn nothing_visible_gives_nothing() {
        let mut painter = Painter::new(Box::new(Dots));
        assert!(painter.paint(&[], 1.0).is_none());
        assert!(painter.paint(&[rect(0.0, 0.0, 0.0, 5.0)], 1.0).is_none());
        let clear = Cmd::Rect {
            x: 0.0,
            y: 0.0,
            w: 5.0,
            h: 5.0,
            colour: [1, 2, 3, 0],
        };
        assert!(painter.paint(&[clear], 1.0).is_none());
        // Off the picture on the left or the top: clipped to nothing.
        assert!(painter.paint(&[rect(-20.0, 0.0, 10.0, 5.0)], 1.0).is_none());
        // Partly off: what is on it.
        let p = painter.paint(&[rect(-5.0, -5.0, 10.0, 10.0)], 1.0).unwrap();
        assert_eq!((p.origin, p.layers.width, p.layers.height), ((0, 0), 5, 5));
    }

    #[test]
    fn nonsense_numbers_do_not_panic() {
        let mut painter = Painter::new(Box::new(Dots));
        let odd = [
            rect(f32::NAN, 0.0, 5.0, 5.0),
            rect(0.0, f32::INFINITY, 5.0, 5.0),
            rect(0.0, 0.0, f32::INFINITY, 5.0),
            Cmd::Text {
                x: 1e30,
                y: 0.0,
                text: "x".into(),
                size: f32::NAN,
                colour: [255; 4],
            },
        ];
        let _ = painter.paint(&odd, f32::NAN);
        let _ = painter.paint(&odd, 1.0);
    }

    #[test]
    fn publishing_sets_the_work_bit_and_an_unchanged_list_is_not_painted_again() {
        let _one = knobs::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        publish_with(&[], 1080, || Box::new(Dots));
        assert_eq!(knobs::work() & knobs::LUA_DRAW, 0);
        assert!(frame().is_none());
        let cmds = [rect(4.0, 4.0, 40.0, 10.0)];
        publish_with(&cmds, 1080, || Box::new(Dots));
        assert_eq!(knobs::work() & knobs::LUA_DRAW, knobs::LUA_DRAW);
        let first = frame().unwrap();
        assert_eq!(first.origin, Some((4, 4)));
        publish_with(&cmds, 1080, || Box::new(Dots));
        assert_eq!(frame().unwrap().version, first.version);
        publish_with(&cmds, 540, || Box::new(Dots));
        let second = frame().unwrap();
        assert!(second.version > first.version);
        assert_eq!(second.layers.width, 20);
        publish_with(&[], 1080, || Box::new(Dots));
        assert_eq!(knobs::work() & knobs::LUA_DRAW, 0);
        assert!(frame().is_none());
    }
}
