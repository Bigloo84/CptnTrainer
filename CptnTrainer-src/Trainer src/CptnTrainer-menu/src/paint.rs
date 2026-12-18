// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The CPU painter of the menu itself: its layout constants and palette, and the canvas that
//! draws the banner, rows, help and icons into RGBA layers.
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

use crate::font::{Atlas, Face, FontSource};
use crate::model::{PcHit, Right, View};
use std::sync::Arc;

/// Sizes at a 1080-line picture, in pixels.
pub const LEFT: f32 = 28.0;
pub const TOP: f32 = 28.0;

/// The menu's top-left corner on the picture, layout pixels before the
/// scale: its corner plus the Settings > Position offsets.
pub fn origin() -> (f32, f32) {
    let (top, side) = crate::knobs::menu_pos();
    (LEFT + side, TOP + top)
}
const WIDTH: f32 = 460.0;
const SUBTITLE: f32 = 40.0;
const ROW: f32 = 44.0;
const ARROWS: f32 = 34.0;
const GAP: f32 = 10.0;
const LINE: f32 = 3.0;
const PAD: f32 = 18.0;
const TITLE_PX: f32 = 46.0;
const BODY_PX: f32 = 22.0;
const CAPTION_PX: f32 = 20.0;
/// Lines of help at most.
const HELP_LINES: usize = 3;

/// Straight RGBA.
pub(crate) type Colour = [u8; 4];

// The sober trainer palette: a light grey chrome, dark ink, one
// indigo accent — the GTA6 gradient survives only as a hairline.
const MENU_BG: Colour = [229, 231, 237, 225];
const ROW_LIGHT: Colour = [239, 241, 246, 215];
/// The selected layer's rows: a dark slate the white labels sit on.
const ROW_DARK: Colour = [56, 60, 76, 255];
const INK: Colour = [40, 43, 52, 255];
const INK_DIM: Colour = [122, 127, 140, 255];
const INK_ON_DARK: Colour = [236, 239, 246, 255];
const INK_DIM_ON_DARK: Colour = [188, 193, 208, 255];
const ACCENT: Colour = [96, 116, 172, 255];
/// The GTA6 violet-to-orange, kept as a 2 px signature hairline only.
const SIGNATURE: [[u8; 3]; 3] = [[120, 90, 170], [160, 110, 190], [255, 170, 90]];
const TOGGLE_ON_LIGHT: Colour = [22, 138, 80, 255];
const TOGGLE_OFF_LIGHT: Colour = [205, 55, 55, 255];
const TOGGLE_ON_DARK: Colour = [110, 230, 150, 255];
const TOGGLE_OFF_DARK: Colour = [240, 110, 110, 255];
const HELP_BG: Colour = [255, 255, 255, 190];
const WARN: Colour = [185, 115, 15, 255];

// The classic trainer palette: dark chrome, the GTA6 gradient rows —
// what "Old visual" and "GTA5" colours bring back.
const WHITE: Colour = [255, 255, 255, 255];
const OLD_BAR: Colour = [0, 0, 0, 240];
const OLD_CAPTION: Colour = [255, 205, 120, 255];
const OLD_ROW: Colour = [14, 17, 24, 205];
const OLD_GRAD: [[u8; 3]; 3] = [[104, 36, 168], [198, 70, 160], [255, 166, 64]];
const OLD_DIM_DARK: Colour = [128, 132, 140, 255];
const OLD_NOTICE: Colour = [240, 160, 60, 255];
const OLD_HELP: Colour = [0, 0, 0, 205];
const OLD_WARN: Colour = [255, 192, 84, 255];
const OLD_BG: Colour = [10, 11, 15, 235];
/// The header's height with the artwork banner, in 1080-line units.
const HEADER_IMG: f32 = 108.0;
/// Compact rows, in 1080-line units.
const COMPACT_ROW: f32 = 34.0;

// The Discord look: near-black chrome, white ink, the purple→blue→cyan
// signature and the accent colour marking the active row.
const D_BG: Colour = [13, 14, 18, 235];
const D_ROW: Colour = [34, 36, 44, 225];
const D_TEXT: Colour = [240, 242, 248, 255];
const D_DIM: Colour = [148, 152, 163, 255];
const D_OFF: Colour = [96, 100, 112, 255];
const D_GRAD: [[u8; 3]; 3] = [[124, 58, 237], [59, 130, 246], [34, 211, 238]];
const D_BAR: Colour = [7, 8, 11, 240];
const D_HELP: Colour = [15, 16, 21, 215];
const D_WARN: Colour = [251, 146, 60, 255];
const D_ON_WORD: Colour = [52, 211, 153, 255];
const D_OFF_WORD: Colour = [248, 113, 113, 255];
/// GTA 6 New: the cool cyan/teal profile — distinct from Discord's
/// violet, with the rose→violet→cyan RGB line for the selection.
const C_BG: Colour = [8, 13, 22, 235];
const C_ROW: Colour = [26, 40, 58, 225];
const C_TEXT: Colour = [214, 234, 255, 255];
const C_DIM: Colour = [122, 152, 185, 255];
const C_OFF: Colour = [78, 105, 135, 255];
const C_BAR: Colour = [5, 8, 14, 240];
const C_HELP: Colour = [11, 18, 30, 215];
const C_WARN: Colour = [56, 189, 248, 255];
/// The warning mark's own colour: a hot orange that reads on every
/// palette — the profiles' warn tints can be too cool to notice.
const WARN_MARK: Colour = [255, 122, 40, 255];
const C_ON_WORD: Colour = [45, 212, 191, 255];
const C_OFF_WORD: Colour = [251, 113, 133, 255];
const C_ACCENT: Colour = [34, 211, 238, 255];
const C_GRAD: [[u8; 3]; 3] = [[34, 211, 238], [59, 130, 246], [139, 92, 246]];
const C_LINE: [[u8; 3]; 3] = [[255, 80, 170], [139, 92, 246], [34, 211, 238]];
/// The classic banner picture, 994x397 RGB.
const BANNER_IMG: &[u8] = include_bytes!("banner.rgb");
const BANNER_IMG_W: usize = 994;
const BANNER_IMG_H: usize = 422;
/// The new banner picture, 994x310 RGB.
const BANNER2_IMG: &[u8] = include_bytes!("banner2.rgb");
const BANNER2_IMG_W: usize = 994;
const BANNER2_IMG_H: usize = 555;
/// The Discord palette's blurple and its soft gradient.
const DISC_ACCENT: Colour = [88, 101, 242, 255];
const DISC_GRAD: [[u8; 3]; 3] = [[88, 101, 242], [114, 137, 218], [87, 221, 246]];
const G6_ACCENT: Colour = [139, 92, 246, 255];
/// The New layout's geometry, in 1080-line units.
const NEW_WIDTH: f32 = 480.0;
const RAIL_W: f32 = 62.0;
const RAIL_BTN: f32 = 32.0;
const RAIL_GAP: f32 = 8.0;
const NEW_HEADER: f32 = 72.0;
const CAPTION_H: f32 = 34.0;

/// The faces at one scale.
pub struct Fonts {
    pub script: Atlas,
    pub body: Atlas,
    pub bold: Atlas,
    pub scale: f32,
}

impl Fonts {
    pub fn new(source: &dyn FontSource, scale: f32) -> Fonts {
        let px = |base: f32| (base * scale).round().max(6.0) as u32;
        Fonts {
            script: source.atlas(Face::Script, px(TITLE_PX)),
            body: source.atlas(Face::Body, px(BODY_PX)),
            bold: source.atlas(Face::Bold, px(CAPTION_PX)),
            scale,
        }
    }
}

/// The painted menu.
#[derive(Clone, Debug, Default)]
pub struct Layers {
    /// One layer's size.
    pub width: u32,
    pub height: u32,
    /// `width * height` premultiplied RGBA pixels outside the highlight
    /// band. Shared ownership lets a panel with no highlight use the same
    /// allocation for both layers.
    pub normal: Arc<Vec<u8>>,
    /// The same picture inside the highlight band.
    pub selected: Arc<Vec<u8>>,
    /// The rows' place: the first one's top, a row's height, how many.
    pub rows_top: u32,
    pub row_height: u32,
    pub rows: usize,
    /// The selected row among them.
    pub highlight: usize,
    /// Page and scroll of the view: when either changes the band jumps.
    pub page: usize,
    pub scroll: usize,
    pub depth: usize,
    /// The scale it was painted at.
    pub scale: f32,
}

impl Layers {
    /// Where the highlight band's top is. A selection the wheel scrolled
    /// out of sight has no band: it is placed below the picture, where
    /// the compositing never reads.
    pub fn band_top(&self) -> u32 {
        if self.highlight >= self.rows {
            return self.height + self.row_height;
        }
        self.rows_top + self.highlight as u32 * self.row_height
    }

    /// The final picture as straight RGBA over `under` (for previews and
    /// tests): the band on row `highlight`.
    pub fn over(&self, under: Colour) -> Vec<u8> {
        let (w, h) = (self.width as usize, self.height as usize);
        let band = self.band_top() as usize..(self.band_top() + self.row_height) as usize;
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            let layer = if band.contains(&y) && self.rows > 0 {
                &self.selected
            } else {
                &self.normal
            };
            for x in 0..w {
                let p = &layer[(y * w + x) * 4..][..4];
                let a = u32::from(p[3]);
                for c in 0..3 {
                    out.push(
                        (u32::from(p[c]) + u32::from(under[c]) * (255 - a) / 255).min(255) as u8,
                    );
                }
                out.push(255);
            }
        }
        out
    }
}

/// A premultiplied RGBA picture.
pub(crate) struct Canvas {
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) px: Vec<u8>,
    /// The text shadow's offset in pixels (0: none).
    pub(crate) shadow: i32,
    /// Every blend's alpha scale, 0-255 (255: opaque) — the menu's
    /// opacity setting fades the whole picture at once.
    pub(crate) fade: u8,
}

impl Canvas {
    pub(crate) fn new(w: u32, h: u32) -> Canvas {
        Canvas {
            w: w as i32,
            h: h as i32,
            px: vec![0; (w * h * 4) as usize],
            shadow: 0,
            fade: 255,
        }
    }

    /// Lays `colour` with coverage `cover` (0 to 255) over pixel (x, y).
    fn blend(&mut self, x: i32, y: i32, colour: Colour, cover: u8) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || cover == 0 {
            return;
        }
        let at = ((y * self.w + x) * 4) as usize;
        // Opaque over anything: a plain store.
        if cover == 255 && colour[3] == 255 && self.fade == 255 {
            self.px[at..at + 4].copy_from_slice(&colour);
            return;
        }
        let a = u32::from(colour[3]) * u32::from(cover) / 255 * u32::from(self.fade) / 255;
        let p = &mut self.px[at..at + 4];
        for c in 0..3 {
            let src = u32::from(colour[c]) * a / 255;
            p[c] = (src + u32::from(p[c]) * (255 - a) / 255).min(255) as u8;
        }
        p[3] = (a + u32::from(p[3]) * (255 - a) / 255).min(255) as u8;
    }

    pub(crate) fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, colour: Colour) {
        for y in y0.max(0)..y1.min(self.h) {
            for x in x0.max(0)..x1.min(self.w) {
                self.blend(x, y, colour, 255);
            }
        }
    }

    /// Blits a straight-RGBA sprite onto (`dx`, `dy`, `dw`, `dh`) with bilinear sampling
    /// and optional opacity `alpha` (0..=255), without altering RGB channels or aspect.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn blit_rgba(
        &mut self,
        dx: i32,
        dy: i32,
        dw: i32,
        dh: i32,
        sw: u32,
        sh: u32,
        alpha: u8,
        rgba: &[u8],
    ) {
        if dw <= 0 || dh <= 0 || sw == 0 || sh == 0 || alpha == 0 || rgba.len() < (sw * sh * 4) as usize {
            return;
        }
        let alpha_scale = alpha as f32 / 255.0;
        let swf = sw as f32;
        let shf = sh as f32;
        let dwf = dw as f32;
        let dhf = dh as f32;
        let y_start = dy.max(0);
        let y_end = (dy + dh).min(self.h);
        let x_start = dx.max(0);
        let x_end = (dx + dw).min(self.w);
        for py in y_start..y_end {
            let fy = ((py - dy) as f32 + 0.5) * shf / dhf - 0.5;
            let y0 = (fy.floor() as i32).clamp(0, sh as i32 - 1) as usize;
            let y1 = (y0 + 1).min(sh as usize - 1);
            let ty = fy - fy.floor();
            for px in x_start..x_end {
                let fx = ((px - dx) as f32 + 0.5) * swf / dwf - 0.5;
                let x0 = (fx.floor() as i32).clamp(0, sw as i32 - 1) as usize;
                let x1 = (x0 + 1).min(sw as usize - 1);
                let tx = fx - fx.floor();

                let i00 = (y0 * sw as usize + x0) * 4;
                let i10 = (y0 * sw as usize + x1) * 4;
                let i01 = (y1 * sw as usize + x0) * 4;
                let i11 = (y1 * sw as usize + x1) * 4;
                let w00 = (1.0 - tx) * (1.0 - ty);
                let w10 = tx * (1.0 - ty);
                let w01 = (1.0 - tx) * ty;
                let w11 = tx * ty;

                let a = rgba[i00 + 3] as f32 * w00
                    + rgba[i10 + 3] as f32 * w10
                    + rgba[i01 + 3] as f32 * w01
                    + rgba[i11 + 3] as f32 * w11;
                if a <= 0.5 {
                    continue;
                }
                let mut col = [0u8; 4];
                for c in 0..3 {
                    let prem = (rgba[i00 + c] as f32 * rgba[i00 + 3] as f32 * w00
                        + rgba[i10 + c] as f32 * rgba[i10 + 3] as f32 * w10
                        + rgba[i01 + c] as f32 * rgba[i01 + 3] as f32 * w01
                        + rgba[i11 + c] as f32 * rgba[i11 + 3] as f32 * w11)
                        / a;
                    col[c] = prem.round().clamp(0.0, 255.0) as u8;
                }
                col[3] = (a * alpha_scale).round().clamp(0.0, 255.0) as u8;
                self.blend(px, py, col, 255);
            }
        }
    }

    /// Antialiased round-capped line used by the in-game HUD gauges.
    pub(crate) fn stroke_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, width: f32, colour: Colour) {
        let (ax, ay, bx, by) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = dx * dx + dy * dy;
        let radius = width.max(1.0) * 0.5;
        let pad = radius + 1.0;
        for y in ((ay.min(by) - pad).floor() as i32).max(0)..((ay.max(by) + pad).ceil() as i32).min(self.h) {
            for x in ((ax.min(bx) - pad).floor() as i32).max(0)..((ax.max(bx) + pad).ceil() as i32).min(self.w) {
                let t = if len2 > 0.0 { (((x as f32 + 0.5 - ax) * dx + (y as f32 + 0.5 - ay) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
                let dist = ((x as f32 + 0.5 - (ax + t * dx)).powi(2) + (y as f32 + 0.5 - (ay + t * dy)).powi(2)).sqrt();
                let cover = ((radius + 0.5 - dist).clamp(0.0, 1.0) * 255.0) as u8;
                self.blend(x, y, colour, cover);
            }
        }
    }

    /// Antialiased circular outline; width zero draws a filled disk.
    pub(crate) fn stroke_circle(&mut self, cx: i32, cy: i32, radius: i32, width: f32, colour: Colour) {
        let outer = radius as f32 + width.max(1.0) * 0.5;
        let inner = (radius as f32 - width.max(1.0) * 0.5).max(0.0);
        for y in (cy - outer.ceil() as i32 - 1).max(0)..(cy + outer.ceil() as i32 + 1).min(self.h) {
            for x in (cx - outer.ceil() as i32 - 1).max(0)..(cx + outer.ceil() as i32 + 1).min(self.w) {
                let d = ((x as f32 + 0.5 - cx as f32).powi(2) + (y as f32 + 0.5 - cy as f32).powi(2)).sqrt();
                let cover = if width == 0.0 {
                    ((outer + 0.5 - d).clamp(0.0, 1.0) * 255.0) as u8
                } else {
                    ((0.5 + (d - inner).min(outer - d)).clamp(0.0, 1.0) * 255.0) as u8
                };
                self.blend(x, y, colour, cover);
            }
        }
    }

    /// Filled upper half-disk with a clean, flat baseline.
    pub(crate) fn fill_semi_circle(&mut self, cx: i32, cy: i32, radius: i32, colour: Colour) {
        let r = radius.max(1) as f32;
        for y in (cy - radius - 1).max(0)..cy.min(self.h - 1) + 1 {
            for x in (cx - radius - 1).max(0)..(cx + radius + 2).min(self.w) {
                let d = ((x as f32 + 0.5 - cx as f32).powi(2) + (y as f32 + 0.5 - cy as f32).powi(2)).sqrt();
                let cover = ((r + 0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
                self.blend(x, y, colour, cover);
            }
        }
    }

    /// Filled rounded rectangle, antialiased by its signed distance.
    /// One shape, one pass: every pixel is written exactly once, so a
    /// semi-transparent colour stays perfectly even — no overlap of
    /// assembled pieces can darken a cross or the corners.
    pub(crate) fn fill_rounded_rect(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        radius: f32,
        colour: Colour,
    ) {
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let r = radius
            .max(0.0)
            .min((x1 - x0) as f32 / 2.0)
            .min((y1 - y0) as f32 / 2.0);
        let (cx, cy) = ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0);
        // The box's half-extents minus the corner radius: inside those
        // the shape is straight, outside the distance wraps around the
        // corner circles (iq's rounded-box distance).
        let (hx, hy) = ((x1 - x0) as f32 / 2.0 - r, (y1 - y0) as f32 / 2.0 - r);
        for y in (y0 - 1).max(0)..(y1 + 2).min(self.h) {
            for x in (x0 - 1).max(0)..(x1 + 2).min(self.w) {
                let qx = (x as f32 + 0.5 - cx).abs() - hx;
                let qy = (y as f32 + 0.5 - cy).abs() - hy;
                let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                let d = outside + qx.max(qy).min(0.0) - r;
                let cover = ((0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
                self.blend(x, y, colour, cover);
            }
        }
    }

    /// A left-to-right wash through `stops` (RGB triples, 2 or 3), opaque.
    fn hgrad(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, stops: &[[u8; 3]]) {
        let n = stops.len();
        for y in y0.max(0)..y1.min(self.h) {
            for x in x0.max(0)..x1.min(self.w) {
                let t = if x1 > x0 {
                    (x - x0) as f32 / (x1 - x0 - 1).max(1) as f32
                } else {
                    0.0
                }
                .clamp(0.0, 1.0);
                // Two stops lerp once; three lerp over two halves.
                let (a, b, u) = if n == 2 {
                    (0usize, 1usize, t)
                } else if t < 0.5 {
                    (0usize, 1usize, t * 2.0)
                } else {
                    (1usize, 2usize, (t - 0.5) * 2.0)
                };
                let mut c = [0u8; 4];
                for i in 0..3 {
                    c[i] = (f32::from(stops[a][i]) * (1.0 - u) + f32::from(stops[b][i]) * u).round()
                        as u8;
                }
                c[3] = 255;
                self.blend(x, y, c, 255);
            }
        }
    }

    /// The banner: the trainer's artwork, covered into the band and
    /// cropped in the middle — or from the top when `top` is set, for
    /// the short New header where the artwork's head matters.
    /// An RGBA picture stretched over the box, bilinear, its alpha kept.
    fn picture(&mut self, img: &[u8], w: usize, h: usize, x0: i32, y0: i32, x1: i32, y1: i32) {
        if w == 0 || h == 0 || img.len() < w * h * 4 {
            return;
        }
        let (dw, dh) = ((x1 - x0).max(1) as f32, (y1 - y0).max(1) as f32);
        for y in y0..y1 {
            let fy = ((y - y0) as f32 * h as f32 / dh).clamp(0.0, (h - 1) as f32);
            let (sy, wy) = (fy as usize, fy.fract());
            let sy1 = (sy + 1).min(h - 1);
            for x in x0..x1 {
                let fx = ((x - x0) as f32 * w as f32 / dw).clamp(0.0, (w - 1) as f32);
                let (sx, wx) = (fx as usize, fx.fract());
                let sx1 = (sx + 1).min(w - 1);
                let px = |yy: usize, xx: usize, i: usize| f32::from(img[(yy * w + xx) * 4 + i]);
                let mut c = [0u8; 4];
                for (i, out) in c.iter_mut().enumerate() {
                    let top = px(sy, sx, i) * (1.0 - wx) + px(sy, sx1, i) * wx;
                    let bot = px(sy1, sx, i) * (1.0 - wx) + px(sy1, sx1, i) * wx;
                    *out = (top * (1.0 - wy) + bot * wy) as u8;
                }
                let a = c[3];
                c[3] = 255;
                self.blend(x, y, c, a);
            }
        }
    }

    fn banner(
        &mut self,
        img: &[u8],
        w: usize,
        h: usize,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        top: bool,
    ) {
        let (dw, dh) = ((x1 - x0).max(1) as f32, (y1 - y0).max(1) as f32);
        let scale = (dw / w as f32).max(dh / h as f32);
        let (vis_w, vis_h) = (dw / scale, dh / scale);
        let (sx0, sy0) = (
            ((w as f32 - vis_w) / 2.0).max(0.0),
            if top {
                0.0
            } else {
                ((h as f32 - vis_h) / 2.0).max(0.0)
            },
        );
        for y in y0..y1 {
            let fy = (sy0 + (y - y0) as f32 / scale).clamp(0.0, (h - 1) as f32);
            let (sy, wy) = (fy.floor() as usize, fy.fract());
            let sy1 = (sy + 1).min(h - 1);
            for x in x0..x1 {
                let fx = (sx0 + (x - x0) as f32 / scale).clamp(0.0, (w - 1) as f32);
                let (sx, wx) = (fx.floor() as usize, fx.fract());
                let sx1 = (sx + 1).min(w - 1);
                let mut c = [0u8; 4];
                for i in 0..3 {
                    let top = f32::from(img[(sy * w + sx) * 3 + i]) * (1.0 - wx)
                        + f32::from(img[(sy * w + sx1) * 3 + i]) * wx;
                    let bot = f32::from(img[(sy1 * w + sx) * 3 + i]) * (1.0 - wx)
                        + f32::from(img[(sy1 * w + sx1) * 3 + i]) * wx;
                    c[i] = (top * (1.0 - wy) + bot * wy) as u8;
                }
                c[3] = 255;
                self.blend(x, y, c, 255);
            }
        }
    }

    /// `text` with its pen at `x` on baseline `y`, over a black shadow
    /// `self.shadow` pixels down-right when there is one.
    pub(crate) fn text(&mut self, atlas: &Atlas, x: i32, y: i32, text: &str, colour: Colour) {
        if self.shadow > 0 {
            self.glyphs(
                atlas,
                x + self.shadow,
                y + self.shadow,
                text,
                [0, 0, 0, 220],
            );
        }
        self.glyphs(atlas, x, y, text, colour);
    }

    /// The glyph run itself.
    fn glyphs(&mut self, atlas: &Atlas, x: i32, y: i32, text: &str, colour: Colour) {
        let mut pen = x;
        for c in text.chars() {
            let Some(g) = atlas.glyph(c) else { continue };
            for gy in 0..g.height as i32 {
                for gx in 0..g.width as i32 {
                    let cover = g.alpha[(gy * g.width as i32 + gx) as usize];
                    self.blend(pen + g.left + gx, y - g.top + gy, colour, cover);
                }
            }
            pen += g.advance;
        }
    }

    /// A thick segment from (x0, y0) to (x1, y1), coverage-anti-aliased.
    fn seg(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, thick: f32, colour: Colour) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = dx * dx + dy * dy;
        let r = thick / 2.0;
        let (minx, maxx) = (
            (x0.min(x1) - r - 1.0).floor() as i32,
            (x0.max(x1) + r + 1.0).ceil() as i32,
        );
        let (miny, maxy) = (
            (y0.min(y1) - r - 1.0).floor() as i32,
            (y0.max(y1) + r + 1.0).ceil() as i32,
        );
        for y in miny..=maxy {
            for x in minx..=maxx {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = if len2 > 0.0 {
                    (((px - x0) * dx + (py - y0) * dy) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (cx, cy) = (x0 + t * dx, y0 + t * dy);
                let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                let cover = (r + 0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(x, y, colour, (cover * 255.0) as u8);
                }
            }
        }
    }

    /// A filled disc.
    fn disc(&mut self, cx: f32, cy: f32, r: f32, colour: Colour) {
        for y in (cy - r - 1.0).floor() as i32..=(cy + r + 1.0).ceil() as i32 {
            for x in (cx - r - 1.0).floor() as i32..=(cx + r + 1.0).ceil() as i32 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let cover = (r + 0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(x, y, colour, (cover * 255.0) as u8);
                }
            }
        }
    }

    /// A rounded rectangle filled with `colour`, edges anti-aliased by
    /// coverage — the signed distance to the box decides each pixel.
    fn rr(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, colour: Colour) {
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (hx, hy) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
        let r = r.min(hx).min(hy).max(0.0);
        for y in y0.floor() as i32..y1.ceil() as i32 {
            for x in x0.floor() as i32..x1.ceil() as i32 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let (qx, qy) = ((px - cx).abs() - (hx - r), (py - cy).abs() - (hy - r));
                // Well inside (most of a panel): full cover, no root.
                if qx.max(qy) - r <= -0.5 && (qx <= 0.0 && qy <= 0.0) {
                    self.blend(x, y, colour, 255);
                    continue;
                }
                let ax = qx.max(0.0);
                let ay = qy.max(0.0);
                let d = (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r;
                let cover = (0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(x, y, colour, (cover * 255.0) as u8);
                }
            }
        }
    }

    /// The rounded rectangle's edge: `thick` pixels centred on the
    /// border, shaded left-to-right along `stops` like [`Self::hgrad`].
    fn rr_outline(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        r: f32,
        thick: f32,
        stops: &[[u8; 3]],
    ) {
        let n = stops.len();
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (hx, hy) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
        let r = r.min(hx).min(hy).max(0.0);
        let half = thick / 2.0;
        for y in (y0 - half).floor() as i32..(y1 + half).ceil() as i32 {
            for x in (x0 - half).floor() as i32..(x1 + half).ceil() as i32 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let (qx, qy) = ((px - cx).abs() - (hx - r), (py - cy).abs() - (hy - r));
                let ax = qx.max(0.0);
                let ay = qy.max(0.0);
                let d = (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r;
                let cover = (half + 0.5 - d.abs()).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let u = if x1 > x0 { (px - x0) / (x1 - x0) } else { 0.0 };
                let (a, b, v) = if n == 2 {
                    (0usize, 1usize, u.clamp(0.0, 1.0))
                } else if u < 0.5 {
                    (0usize, 1usize, u.clamp(0.0, 1.0) * 2.0)
                } else {
                    (1usize, 2usize, (u.clamp(0.0, 1.0) - 0.5) * 2.0)
                };
                let mut col = [0u8; 4];
                for i in 0..3 {
                    col[i] = (f32::from(stops[a][i]) * (1.0 - v) + f32::from(stops[b][i]) * v)
                        .round() as u8;
                }
                col[3] = 255;
                self.blend(x, y, col, (cover * 255.0) as u8);
            }
        }
    }

    /// The polygon `pts` filled, grown outward by `grow` pixels, its
    /// edge anti-aliased from the signed distance to its outline.
    fn poly(&mut self, pts: &[(f32, f32)], grow: f32, colour: Colour) {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in pts {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let m = grow.max(0.0) + 1.0;
        for py in (y0 - m).floor() as i32..(y1 + m).ceil() as i32 {
            for px in (x0 - m).floor() as i32..(x1 + m).ceil() as i32 {
                let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                let (mut best, mut inside) = (f32::MAX, false);
                for i in 0..pts.len() {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1) {
                        inside = !inside;
                    }
                    let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                    let len2 = ex * ex + ey * ey;
                    let t = if len2 > 0.0 {
                        (((x - a.0) * ex + (y - a.1) * ey) / len2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    best = best.min((a.0 + t * ex - x).powi(2) + (a.1 + t * ey - y).powi(2));
                }
                let d = if inside { -best.sqrt() } else { best.sqrt() };
                let cover = (grow - d + 0.5).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(px, py, colour, (cover * 255.0) as u8);
                }
            }
        }
    }

    /// Outline icon `which` in a `side`-pixel box centred on (cx, cy),
    /// its line `stroke` pixels wide — a cached mask, blended once.
    fn vector(
        &mut self,
        which: crate::vector::Icon,
        cx: f32,
        cy: f32,
        side: f32,
        stroke: f32,
        colour: Colour,
    ) {
        let m = crate::vector::mask(which, side, stroke);
        let (x0, y0) = (
            (cx - side / 2.0).round() as i32,
            (cy - side / 2.0).round() as i32,
        );
        for y in 0..m.h {
            for x in 0..m.w {
                let cover = m.cover[(y * m.w + x) as usize];
                if cover > 0 {
                    self.blend(x0 + m.dx + x, y0 + m.dy + y, colour, cover);
                }
            }
        }
    }

    /// A filled triangle pointing up or down, `size` wide, centred on (cx, cy).
    fn arrow(&mut self, cx: f32, cy: f32, size: f32, up: bool, colour: Colour) {
        let half = size / 2.0;
        let height = size * 0.55;
        let (top, bottom) = (cy - height / 2.0, cy + height / 2.0);
        for y in top.floor() as i32..bottom.ceil() as i32 {
            // How far down the triangle, 0 at its point.
            let from_point = if up {
                (y as f32 + 0.5 - top) / height
            } else {
                (bottom - y as f32 - 0.5) / height
            };
            let reach = half * from_point.clamp(0.0, 1.0);
            for x in (cx - half).floor() as i32..(cx + half).ceil() as i32 {
                let d = reach - (x as f32 + 0.5 - cx).abs();
                let cover = (d + 0.5).clamp(0.0, 1.0);
                self.blend(x, y, colour, (cover * 255.0) as u8);
            }
        }
    }
}

/// The baseline that centres `atlas`'s letters in a band from `top`, `height` high.
fn baseline(atlas: &Atlas, top: i32, height: i32) -> i32 {
    // Capitals are about seven tenths of the ascent (the rest is the
    // accents' room above them): centred on those.
    let cap = (atlas.ascent as f32 * 0.72) as i32;
    top + (height + cap) / 2
}

/// `text` broken into lines no wider than `width`: words first, then any
/// line still too wide is split at the glyph — Chinese has no spaces to
/// break on.
fn wrap(atlas: &Atlas, text: &str, width: i32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if atlas.measure(&candidate) > width && !line.is_empty() {
            lines.push(std::mem::replace(&mut line, word.to_owned()));
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        if atlas.measure(&line) <= width {
            out.push(line);
            continue;
        }
        let mut part = String::new();
        let mut used = 0;
        for c in line.chars() {
            let advance = atlas.advance(c).max(0);
            if used + advance > width && !part.is_empty() {
                out.push(std::mem::take(&mut part));
                used = 0;
            }
            part.push(c);
            used += advance;
        }
        if !part.is_empty() {
            out.push(part);
        }
    }
    out
}

/// The checkbox toggle: a rimmed box, filled when on.
fn checkbox_box(
    c: &mut Canvas,
    right: i32,
    top: i32,
    row: i32,
    on: bool,
    fill: Colour,
    rim: Colour,
    px: impl Fn(f32) -> i32,
) {
    let size = px(16.0);
    let (x1, y0) = (right, top + (row - size) / 2);
    let (x0, y1) = (x1 - size, y0 + size);
    // A dark underlay keeps the box readable on both grounds.
    c.fill(x0, y0, x1, y1, [10, 11, 15, 255]);
    let rim_px = px(2.0).max(1);
    c.fill(x0, y0, x1, y0 + rim_px, rim);
    c.fill(x0, y1 - rim_px, x1, y1, rim);
    c.fill(x0, y0, x0 + rim_px, y1, rim);
    c.fill(x1 - rim_px, y0, x1, y1, rim);
    if on {
        c.fill(
            x0 + rim_px * 2,
            y0 + rim_px * 2,
            x1 - rim_px * 2,
            y1 - rim_px * 2,
            fill,
        );
    }
}

/// Paints `view` at `fonts.scale` (1: a 1080-line picture).
pub fn paint(view: &View, fonts: &Fonts) -> Layers {
    let s = fonts.scale;
    let px = |v: f32| (v * s).round() as i32;
    // The look switches, read live so a change repaints at once.
    let look = crate::knobs::ui_look();
    // The New Controller and New PC arrangements get their own painters.
    match look[0] {
        1 => return paint_new(view, fonts),
        crate::knobs::LAYOUT_PC => return paint_pc(view, fonts),
        _ => {}
    }
    let checkbox = look[1] != 0;
    // The banner pick: 0 the classic artwork, 1 the new one.
    let banner_new = look[3] != 0;
    // The colour profile: 0 Discord, 1 Base (the classic trainer),
    // 2 GTA 6 New — the dark spec look.
    let pal = look[2].min(2);
    // The menu's opacity, percent -> the canvas's alpha scale.
    let fade = (look[4].min(100) * 255 / 100) as u8;
    let dark = pal == 1;
    // Discord and GTA6 New share the dark chrome; only the accent and
    // the gradient differ.
    let discord = pal != 1;
    let accent = match pal {
        0 => DISC_ACCENT,
        2 => C_ACCENT,
        _ => G6_ACCENT,
    };
    let grad: &[[u8; 3]] = match pal {
        0 => &DISC_GRAD,
        2 => &C_GRAD,
        _ => &D_GRAD,
    };
    // The selection's outline in the Base layout too: GTA6 New gets the
    // RGB line, Discord its signature gradient.
    let oline: &[[u8; 3]] = if pal == 2 { &C_LINE } else { grad };
    // The two dark profiles share the layout; only the colours differ.
    let (p_bg, p_row, p_text, p_dim, p_off, p_bar, p_help, p_warn, p_on, p_offw) = if pal == 2 {
        (
            C_BG, C_ROW, C_TEXT, C_DIM, C_OFF, C_BAR, C_HELP, C_WARN, C_ON_WORD, C_OFF_WORD,
        )
    } else {
        (
            D_BG, D_ROW, D_TEXT, D_DIM, D_OFF, D_BAR, D_HELP, D_WARN, D_ON_WORD, D_OFF_WORD,
        )
    };
    let (width, header, subtitle, row, arrows, gap, line, pad) = (
        px(WIDTH),
        px(HEADER_IMG),
        px(SUBTITLE),
        px(if look[5] == 0 { COMPACT_ROW } else { ROW }),
        px(ARROWS),
        px(GAP),
        px(LINE).max(1),
        px(PAD),
    );
    // The air between two buttons, in each dark profile.
    let vgap = px(2.0);
    let help_lines = {
        let lines = wrap(&fonts.body, &view.footer, width - 2 * pad);
        lines.into_iter().take(HELP_LINES).collect::<Vec<_>>()
    };
    let help_line = fonts.body.height().max(1);
    let help_height = if help_lines.is_empty() {
        0
    } else {
        line + pad + help_lines.len() as i32 * help_line + pad / 2
    };
    let rows_top = header + subtitle;
    let rows_bottom = rows_top + row * view.rows.len() as i32;
    let height = rows_bottom
        + arrows
        + if help_height > 0 {
            gap + help_height
        } else {
            0
        };

    let mut layers: [Canvas; 2] = [
        Canvas::new(width as u32, height as u32),
        Canvas::new(width as u32, height as u32),
    ];
    for (selected, c) in layers.iter_mut().enumerate() {
        let selected = selected == 1;
        // Every text gets a soft shadow: readable over the game and
        // over the light chrome alike.
        c.shadow = px(1.0).max(1);
        c.fade = fade;
        // The chrome: near-black Discord, light grey minimalist or the
        // classic dark — the header band and its foot line follow.
        c.fill(
            0,
            0,
            width,
            height,
            if discord {
                p_bg
            } else if dark {
                OLD_BG
            } else {
                MENU_BG
            },
        );
        // The header is always the artwork: the classic banner or the
        // new one, picked in Settings.
        if banner_new {
            c.banner(
                BANNER2_IMG,
                BANNER2_IMG_W,
                BANNER2_IMG_H,
                0,
                0,
                width,
                header,
                false,
            );
        } else {
            c.banner(
                BANNER_IMG,
                BANNER_IMG_W,
                BANNER_IMG_H,
                0,
                0,
                width,
                header,
                false,
            );
        }
        // The trainer's name on the artwork, like the New layout: a
        // scrim for legibility, the name in the accent, the version
        // muted at the right.
        c.fill(0, header - px(30.0), width, header, [0, 0, 0, 150]);
        let ty = baseline(&fonts.script, px(4.0), header - px(10.0));
        c.text(&fonts.script, pad, ty, "CptnTrainer", accent);
        let ver = format!("v{}", env!("CARGO_PKG_VERSION"));
        let vw = fonts.body.measure(&ver);
        let vy = baseline(&fonts.body, px(8.0), header - px(18.0));
        c.text(
            &fonts.body,
            width - pad - vw,
            vy,
            &ver,
            [255, 255, 255, 170],
        );
        // The classic look carries a dark band under the header.
        if dark {
            c.fill(0, header, width, rows_top, OLD_BAR);
        }
        // The signature hairline: Discord's purple→blue→cyan, the
        // GTA6 gradient elsewhere.
        c.hgrad(
            0,
            header,
            width,
            header + px(2.0).max(1),
            if discord { grad } else { &SIGNATURE },
        );

        // The section's caption and the page counter on its band.
        let (cap, cnt, note) = if discord {
            (accent, p_dim, accent)
        } else if dark {
            (OLD_CAPTION, WHITE, OLD_NOTICE)
        } else {
            (ACCENT, INK_DIM, ACCENT)
        };
        let by = baseline(&fonts.bold, header, subtitle);
        c.text(&fonts.bold, pad, by, &view.caption, cap);
        let cw = fonts.bold.measure(&view.counter);
        c.text(&fonts.bold, width - pad - cw, by, &view.counter, cnt);
        if let Some(notice) = &view.notice {
            let nw = fonts.bold.measure(notice);
            c.text(&fonts.bold, (width - nw) / 2, by, notice, note);
        }
        for (i, r) in view.rows.iter().enumerate() {
            let top = rows_top + i as i32 * row;
            let y = baseline(&fonts.body, top, row);
            let right = width - pad;
            if discord {
                // Discord / GTA6 New: rounded buttons with a small gap;
                // the chosen one is washed in the accent and edged with
                // the profile's gradient outline.
                let fg = if r.enabled { p_text } else { p_off };
                let (bx0, bx1) = (px(4.0) as f32, (width - px(4.0)) as f32);
                let (by0, by1) = ((top + vgap) as f32, (top + row - vgap) as f32);
                let rad = px(5.0) as f32;
                c.rr(bx0, by0, bx1, by1, rad, p_row);
                if selected {
                    c.rr(
                        bx0,
                        by0,
                        bx1,
                        by1,
                        rad,
                        [accent[0], accent[1], accent[2], 44],
                    );
                    c.rr_outline(bx0, by0, bx1, by1, rad, px(2.0).max(1) as f32, oline);
                }
                if r.label.eq_ignore_ascii_case("clear area") {
                    warn_icon(
                        c,
                        px(10.0) as f32,
                        (top + row / 2) as f32,
                        px(11.0) as f32,
                        WARN_MARK,
                    );
                }
                c.text(&fonts.body, pad, y, &r.label, fg);
                match &r.right {
                    Right::Nothing => {}
                    Right::Submenu => {
                        let w = fonts.body.measure(">");
                        c.text(&fonts.body, right - w, y, ">", fg);
                    }
                    Right::Toggle(on) => {
                        if checkbox {
                            checkbox_box(c, right, top, row, *on && r.enabled, accent, p_dim, px);
                        } else {
                            let (word, colour) = if *on {
                                (
                                    "ON",
                                    if r.enabled {
                                        p_on
                                    } else {
                                        [p_on[0], p_on[1], p_on[2], 110]
                                    },
                                )
                            } else {
                                (
                                    "OFF",
                                    if r.enabled {
                                        p_offw
                                    } else {
                                        [p_offw[0], p_offw[1], p_offw[2], 110]
                                    },
                                )
                            };
                            let w = fonts.body.measure(word);
                            c.text(&fonts.body, right - w, y, word, colour);
                        }
                    }
                    Right::Value(v) => {
                        let text = if selected {
                            format!("< {v} >")
                        } else {
                            v.clone()
                        };
                        let w = fonts.body.measure(&text);
                        c.text(&fonts.body, right - w, y, &text, fg);
                    }
                }
                continue;
            }
            if dark {
                // Classic: near-black rows, the selected layer washed in
                // the GTA6 gradient, light ink throughout.
                let fg = if r.enabled { WHITE } else { OLD_DIM_DARK };
                if selected {
                    c.hgrad(0, top, width, top + row, &OLD_GRAD);
                } else {
                    c.fill(0, top, width, top + row, OLD_ROW);
                }
                c.fill(0, top + row - 1, width, top + row, [255, 255, 255, 12]);
                if r.label.eq_ignore_ascii_case("clear area") {
                    warn_icon(
                        c,
                        px(10.0) as f32,
                        (top + row / 2) as f32,
                        px(11.0) as f32,
                        WARN_MARK,
                    );
                }
                c.text(&fonts.body, pad, y, &r.label, fg);
                match &r.right {
                    Right::Nothing => {}
                    Right::Submenu => {
                        let w = fonts.body.measure(">");
                        c.text(&fonts.body, right - w, y, ">", fg);
                    }
                    Right::Toggle(on) => {
                        if checkbox {
                            checkbox_box(c, right, top, row, *on && r.enabled, WHITE, WHITE, px);
                        } else {
                            let (word, colour) = if *on {
                                (
                                    "ON",
                                    if r.enabled {
                                        TOGGLE_ON_DARK
                                    } else {
                                        [
                                            TOGGLE_ON_DARK[0],
                                            TOGGLE_ON_DARK[1],
                                            TOGGLE_ON_DARK[2],
                                            130,
                                        ]
                                    },
                                )
                            } else {
                                (
                                    "OFF",
                                    if r.enabled {
                                        TOGGLE_OFF_DARK
                                    } else {
                                        [
                                            TOGGLE_OFF_DARK[0],
                                            TOGGLE_OFF_DARK[1],
                                            TOGGLE_OFF_DARK[2],
                                            130,
                                        ]
                                    },
                                )
                            };
                            let w = fonts.body.measure(word);
                            c.text(&fonts.body, right - w, y, word, colour);
                        }
                    }
                    Right::Value(v) => {
                        let text = if selected {
                            format!("< {v} >")
                        } else {
                            v.clone()
                        };
                        let w = fonts.body.measure(&text);
                        c.text(&fonts.body, right - w, y, &text, fg);
                    }
                }
                continue;
            }
            // The light rows: dark ink, the selected layer's rows all
            // slate so the band can reveal the highlighted one.
            let (fg, dim) = if selected {
                (INK_ON_DARK, INK_DIM_ON_DARK)
            } else {
                (INK, INK_DIM)
            };
            let fg = if r.enabled { fg } else { dim };
            c.fill(
                0,
                top,
                width,
                top + row,
                if selected { ROW_DARK } else { ROW_LIGHT },
            );
            // A hairline keeps the rows apart — faint on both grounds.
            c.fill(0, top + row - 1, width, top + row, [0, 0, 0, 14]);
            if r.label.eq_ignore_ascii_case("clear area") {
                warn_icon(
                    c,
                    px(10.0) as f32,
                    (top + row / 2) as f32,
                    px(11.0) as f32,
                    WARN_MARK,
                );
            }
            c.text(&fonts.body, pad, y, &r.label, fg);
            match &r.right {
                Right::Nothing => {}
                Right::Submenu => {
                    let w = fonts.body.measure(">");
                    c.text(&fonts.body, right - w, y, ">", fg);
                }
                Right::Toggle(on) => {
                    // The state is the word: ON green, OFF red — or the
                    // checkbox when that style is picked.
                    if checkbox {
                        let rim = if selected { INK_ON_DARK } else { INK_DIM };
                        checkbox_box(
                            c,
                            right,
                            top,
                            row,
                            *on && r.enabled,
                            ACCENT,
                            [rim[0], rim[1], rim[2], 255],
                            px,
                        );
                    } else {
                        let (on_c, off_c) = if selected {
                            (TOGGLE_ON_DARK, TOGGLE_OFF_DARK)
                        } else {
                            (TOGGLE_ON_LIGHT, TOGGLE_OFF_LIGHT)
                        };
                        let (word, colour) = if *on {
                            (
                                "ON",
                                if r.enabled {
                                    on_c
                                } else {
                                    [on_c[0], on_c[1], on_c[2], 130]
                                },
                            )
                        } else {
                            (
                                "OFF",
                                if r.enabled {
                                    off_c
                                } else {
                                    [off_c[0], off_c[1], off_c[2], 130]
                                },
                            )
                        };
                        let w = fonts.body.measure(word);
                        c.text(&fonts.body, right - w, y, word, colour);
                    }
                }
                Right::Value(v) => {
                    // `< value >` while selected, the value alone otherwise.
                    let text = if selected {
                        format!("< {v} >")
                    } else {
                        v.clone()
                    };
                    let w = fonts.body.measure(&text);
                    c.text(&fonts.body, right - w, y, &text, fg);
                }
            }
        }

        // The bar with the scroll arrows.
        c.fill(
            0,
            rows_bottom,
            width,
            rows_bottom + arrows,
            if discord {
                p_bar
            } else if dark {
                OLD_BAR
            } else {
                [238, 240, 245, 220]
            },
        );
        let size = px(12.0) as f32;
        let mid = (width / 2) as f32;
        let ay = rows_bottom as f32 + arrows as f32 / 2.0;
        let (lit, dim_a) = if discord {
            (accent, p_off)
        } else if dark {
            (WHITE, [150, 150, 150, 255])
        } else {
            (ACCENT, [168, 173, 186, 255])
        };
        let lit = |more: bool| if more { lit } else { dim_a };
        c.arrow(mid, ay - size * 0.36, size, true, lit(view.more_above));
        c.arrow(mid, ay + size * 0.36, size, false, lit(view.more_below));

        if help_height > 0 {
            let top = rows_bottom + arrows + gap;
            c.hgrad(
                0,
                top,
                width,
                top + line,
                if discord { grad } else { &SIGNATURE },
            );
            c.fill(
                0,
                top + line,
                width,
                top + help_height,
                if discord {
                    p_help
                } else if dark {
                    OLD_HELP
                } else {
                    HELP_BG
                },
            );
            let colour = if view.footer_warns {
                if discord {
                    p_warn
                } else if dark {
                    OLD_WARN
                } else {
                    WARN
                }
            } else if discord {
                p_dim
            } else if dark {
                WHITE
            } else {
                INK_DIM
            };
            for (i, text) in help_lines.iter().enumerate() {
                let y = top + line + pad / 2 + i as i32 * help_line;
                c.text(
                    &fonts.body,
                    pad,
                    baseline(&fonts.body, y, help_line),
                    text,
                    colour,
                );
            }
        }
    }

    let [normal, chosen] = layers;
    Layers {
        width: width as u32,
        height: height as u32,
        normal: Arc::new(normal.px),
        selected: Arc::new(chosen.px),
        rows_top: rows_top as u32,
        row_height: row as u32,
        rows: view.rows.len(),
        highlight: view.highlight,
        page: view.page,
        scroll: view.scroll,
        depth: view.depth,
        scale: s,
    }
}

/// A filled rounded plate, `cut` pixels of corner radius (`bg` is kept
/// for the callers' signature but the edge is anti-aliased now).
fn plate(c: &mut Canvas, x0: i32, y0: i32, x1: i32, y1: i32, col: Colour, cut: i32, _bg: Colour) {
    c.rr(x0 as f32, y0 as f32, x1 as f32, y1 as f32, cut as f32, col);
}

/// A warning mark: a rounded triangle with an exclamation inside,
/// about `size` pixels wide.
fn warn_icon(c: &mut Canvas, cx: f32, cy: f32, size: f32, colour: Colour) {
    let side = size * 1.3;
    c.vector(
        crate::vector::Icon::Warning,
        cx,
        cy,
        side,
        (side / 9.5).max(1.4),
        colour,
    );
}

/// The icon for a category label (person, crosshair, car, pin, globe,
/// cloud and sun, shapes, gear, house, puzzle — a dot otherwise),
/// `size` pixels across.
fn icon(c: &mut Canvas, which: crate::vector::Icon, cx: f32, cy: f32, size: f32, colour: Colour) {
    let side = size * 1.15;
    c.vector(
        which,
        cx,
        cy,
        side,
        (side / 12.0).max(1.35),
        colour,
    );
}

/// The New arrangement: a rail of parent-category icons on the left,
/// the page's options in a single vertical column on the right.
fn paint_new(view: &View, fonts: &Fonts) -> Layers {
    let s = fonts.scale;
    let px = |v: f32| (v * s).round() as i32;
    let look = crate::knobs::ui_look();
    let checkbox = look[1] != 0;
    let banner_new = look[3] != 0;
    let pal = look[2].min(2);
    let fade = (look[4].min(100) * 255 / 100) as u8;
    let comfy = look[5] == 1;
    let (bg, row_bg, text_c, dim_c, off_c, bar_bg, help_bg, warn_c, on_w, off_w, accent, grad): (
        Colour,
        Colour,
        Colour,
        Colour,
        Colour,
        Colour,
        Colour,
        Colour,
        Colour,
        Colour,
        Colour,
        &[[u8; 3]],
    ) = match pal {
        0 => (
            D_BG,
            D_ROW,
            D_TEXT,
            D_DIM,
            D_OFF,
            D_BAR,
            D_HELP,
            D_WARN,
            D_ON_WORD,
            D_OFF_WORD,
            DISC_ACCENT,
            &DISC_GRAD[..],
        ),
        1 => (
            OLD_BG,
            OLD_ROW,
            WHITE,
            OLD_DIM_DARK,
            OLD_DIM_DARK,
            OLD_BAR,
            OLD_HELP,
            OLD_WARN,
            TOGGLE_ON_DARK,
            TOGGLE_OFF_DARK,
            [240, 160, 60, 255],
            &OLD_GRAD[..],
        ),
        _ => (
            C_BG,
            C_ROW,
            C_TEXT,
            C_DIM,
            C_OFF,
            C_BAR,
            C_HELP,
            C_WARN,
            C_ON_WORD,
            C_OFF_WORD,
            C_ACCENT,
            &C_GRAD[..],
        ),
    };
    // The selection's outline: GTA6 New gets the rose→violet→cyan RGB
    // line, the others keep their signature gradient.
    let oline: &[[u8; 3]] = if pal == 2 { &C_LINE } else { grad };

    let width = px(NEW_WIDTH);
    let rail = px(RAIL_W);
    // The rail only exists inside a category: the main page has no
    // parent, so its content takes the whole width.
    let cx = if view.depth > 0 { rail } else { 0 };
    let header = px(NEW_HEADER);
    let caption_h = px(CAPTION_H);
    let row = px(if comfy { ROW } else { COMPACT_ROW });
    let arrows = px(ARROWS);
    let gap = px(GAP);
    let line = px(LINE).max(1);
    let pad = px(PAD);
    // The air between two buttons.
    let vgap = px(2.0);

    let help_lines = {
        let lines = wrap(&fonts.body, &view.footer, width - cx - 2 * pad);
        lines.into_iter().take(HELP_LINES).collect::<Vec<_>>()
    };
    let help_line = fonts.body.height().max(1);
    let help_height = if help_lines.is_empty() {
        0
    } else {
        line + pad + help_lines.len() as i32 * help_line + pad / 2
    };
    let rows_top = header + caption_h;
    let rows_bottom = rows_top + row * view.rows.len() as i32;
    let height = rows_bottom
        + arrows
        + if help_height > 0 {
            gap + help_height
        } else {
            0
        };

    let mut layers: [Canvas; 2] = [
        Canvas::new(width as u32, height as u32),
        Canvas::new(width as u32, height as u32),
    ];
    for (selected, c) in layers.iter_mut().enumerate() {
        let selected = selected == 1;
        c.shadow = px(1.0).max(1);
        c.fade = fade;
        c.fill(0, 0, width, height, bg);

        // The header: the picked banner artwork, a scrim for the title,
        // the name in the accent on the left, the version muted right.
        if banner_new {
            c.banner(
                BANNER2_IMG,
                BANNER2_IMG_W,
                BANNER2_IMG_H,
                0,
                0,
                width,
                header,
                false,
            );
        } else {
            c.banner(
                BANNER_IMG,
                BANNER_IMG_W,
                BANNER_IMG_H,
                0,
                0,
                width,
                header,
                false,
            );
        }
        c.fill(0, header - px(30.0), width, header, [0, 0, 0, 150]);
        let ty = baseline(&fonts.script, px(4.0), header - px(10.0));
        c.text(&fonts.script, pad, ty, "CptnTrainer", accent);
        let ver = format!("v{}", env!("CARGO_PKG_VERSION"));
        let vw = fonts.body.measure(&ver);
        let vy = baseline(&fonts.body, px(8.0), header - px(18.0));
        c.text(&fonts.body, width - pad - vw, vy, &ver, dim_c);
        c.hgrad(0, header, width, header + px(2.0).max(1), grad);

        // The rail: a back chevron first when inside a category, then
        // the parent icons — only inside a category; the main page has
        // no parent and draws none.
        if view.depth > 0 {
            let btn_h = px(RAIL_BTN);
            let btn_gap = px(RAIL_GAP);
            let mut ry = header + px(10.0);
            plate(
                c,
                pad / 2,
                ry,
                rail - pad / 2,
                ry + btn_h,
                [accent[0], accent[1], accent[2], 60],
                px(3.0),
                bg,
            );
            let mark = "<";
            let mw = fonts.bold.measure(mark);
            c.text(
                &fonts.bold,
                rail / 2 - mw / 2,
                baseline(&fonts.bold, ry, btn_h),
                mark,
                accent,
            );
            ry += btn_h + btn_gap;
            for entry in &view.rail {
                let (fill, mark_c) = if entry.active {
                    ([accent[0], accent[1], accent[2], 70], accent)
                } else {
                    ([30, 32, 40, 220], dim_c)
                };
                plate(
                    c,
                    pad / 2,
                    ry,
                    rail - pad / 2,
                    ry + btn_h,
                    fill,
                    px(3.0),
                    bg,
                );
                icon(
                    c,
                    entry.icon,
                    rail as f32 / 2.0,
                    ry as f32 + btn_h as f32 / 2.0,
                    px(20.0) as f32,
                    mark_c,
                );
                ry += btn_h + btn_gap;
            }
        }

        // The content column: the page's caption strip, then the rows.
        let by = baseline(&fonts.bold, header, caption_h);
        c.text(&fonts.bold, cx + pad, by, &view.caption, accent);
        let cw = fonts.bold.measure(&view.counter);
        c.text(&fonts.bold, width - pad - cw, by, &view.counter, dim_c);
        c.fill(
            cx,
            rows_top - px(1.0).max(1),
            width,
            rows_top,
            [0, 0, 0, 30],
        );

        for (i, r) in view.rows.iter().enumerate() {
            let top = rows_top + i as i32 * row;
            let y = baseline(&fonts.body, top, row);
            let right = width - pad;
            let fg = if r.enabled { text_c } else { off_c };
            // Rounded buttons with a small gap all around; a category
            // row carries its icon left of the label.
            let (bx0, bx1) = ((cx + px(2.0)) as f32, (width - px(4.0)) as f32);
            let (by0, by1) = ((top + vgap) as f32, (top + row - vgap) as f32);
            let rad = px(5.0) as f32;
            c.rr(bx0, by0, bx1, by1, rad, row_bg);
            if selected {
                c.rr(
                    bx0,
                    by0,
                    bx1,
                    by1,
                    rad,
                    [accent[0], accent[1], accent[2], 36],
                );
                c.rr_outline(bx0, by0, bx1, by1, rad, px(2.0).max(1) as f32, oline);
            }
            let tx = if let Some(which) = r.icon {
                icon(
                    c,
                    which,
                    bx0 + px(20.0) as f32,
                    (by0 + by1) / 2.0,
                    px(20.0) as f32,
                    fg,
                );
                (bx0 as i32) + px(38.0)
            } else {
                cx + pad
            };
            if r.label.eq_ignore_ascii_case("clear area") {
                warn_icon(
                    c,
                    bx0 + 7.0,
                    (top + row / 2) as f32,
                    px(11.0) as f32,
                    WARN_MARK,
                );
            }
            c.text(&fonts.body, tx, y, &r.label, fg);
            match &r.right {
                Right::Nothing => {}
                Right::Submenu => {
                    let w = fonts.body.measure(">");
                    c.text(&fonts.body, right - w, y, ">", fg);
                }
                Right::Toggle(on) => {
                    if checkbox {
                        checkbox_box(c, right, top, row, *on && r.enabled, accent, dim_c, px);
                    } else {
                        let (word, colour) = if *on {
                            (
                                "ON",
                                if r.enabled {
                                    on_w
                                } else {
                                    [on_w[0], on_w[1], on_w[2], 110]
                                },
                            )
                        } else {
                            (
                                "OFF",
                                if r.enabled {
                                    off_w
                                } else {
                                    [off_w[0], off_w[1], off_w[2], 110]
                                },
                            )
                        };
                        let w = fonts.body.measure(word);
                        c.text(&fonts.body, right - w, y, word, colour);
                    }
                }
                Right::Value(v) => {
                    let text = if selected {
                        format!("< {v} >")
                    } else {
                        v.clone()
                    };
                    let w = fonts.body.measure(&text);
                    c.text(&fonts.body, right - w, y, &text, fg);
                }
            }
        }

        // The scroll bar and the help, inside the content column.
        c.fill(cx, rows_bottom, width, rows_bottom + arrows, bar_bg);
        let size = px(12.0) as f32;
        let mid = cx as f32 + (width - cx) as f32 / 2.0;
        let ay = rows_bottom as f32 + arrows as f32 / 2.0;
        let lit = |more: bool| {
            if more { accent } else { [120, 124, 138, 255] }
        };
        c.arrow(mid, ay - size * 0.36, size, true, lit(view.more_above));
        c.arrow(mid, ay + size * 0.36, size, false, lit(view.more_below));

        if help_height > 0 {
            let top = rows_bottom + arrows + gap;
            c.hgrad(cx, top, width, top + line, grad);
            c.fill(cx, top + line, width, top + help_height, help_bg);
            let colour = if view.footer_warns { warn_c } else { dim_c };
            for (i, text) in help_lines.iter().enumerate() {
                let y = top + line + pad / 2 + i as i32 * help_line;
                c.text(
                    &fonts.body,
                    cx + pad,
                    baseline(&fonts.body, y, help_line),
                    text,
                    colour,
                );
            }
        }
    }

    let [normal, chosen] = layers;
    Layers {
        width: width as u32,
        height: height as u32,
        normal: Arc::new(normal.px),
        selected: Arc::new(chosen.px),
        rows_top: rows_top as u32,
        row_height: row as u32,
        rows: view.rows.len(),
        highlight: view.highlight,
        page: view.page,
        scroll: view.scroll,
        depth: view.depth,
        scale: s,
    }
}

// The New PC look: a flat grey two-column panel made for the mouse —
// the categories on the left, the page on the right, sliders for the
// numbers, switches for the toggles. Sizes in 1080-line units.
const PC_SIDE: f32 = 220.0;
const PC_MAIN: f32 = 500.0;
const PC_HEAD: f32 = 58.0;
const PC_ROW: f32 = 40.0;
const PC_CAT: f32 = 38.0;
const PC_PAGER: f32 = 30.0;
/// The New PC search bar's height.
const PC_SEARCH_H: f32 = 30.0;
/// The picture card beside the rows: the gap, its width.
const PC_CARD_GAP: f32 = 10.0;
const PC_CARD_W: f32 = 170.0;
const PC_TRACK: f32 = 150.0;
const PC_VALUE: f32 = 66.0;
const PC_PAD: f32 = 14.0;

/// A New PC colour theme: the Colours pick's own, made for this layout.
struct PcTheme {
    bg: Colour,
    side: Colour,
    hover: Colour,
    active: Colour,
    text: Colour,
    dim: Colour,
    off: Colour,
    line: Colour,
    track: Colour,
    knob: Colour,
    pill: Colour,
    warn: Colour,
    /// The sliders', toggles' and active marker's fill.
    accent: Colour,
    /// The thin gradient strip under the header, left to right
    /// (empty: none).
    grad: &'static [[u8; 3]],
    /// A faint scanline over the panel, the retro screen's.
    scanlines: bool,
}

/// Classic: the quiet greys, orange on the toggles and sliders.
const PC_CLASSIC: PcTheme = PcTheme {
    bg: [33, 34, 38, 255],
    side: [25, 26, 29, 255],
    hover: [47, 49, 55, 255],
    active: [58, 61, 68, 255],
    text: [228, 230, 235, 255],
    dim: [142, 146, 154, 255],
    off: [96, 99, 106, 255],
    line: [255, 255, 255, 18],
    track: [66, 68, 75, 255],
    knob: [242, 243, 246, 255],
    pill: [45, 47, 53, 255],
    warn: [232, 176, 96, 255],
    accent: [255, 140, 40, 255],
    grad: &[],
    scanlines: false,
};

/// GTA: the GTA 6 sunset — plum chrome, coral accents, a warm
/// gradient strip under the header.
const PC_GTA: PcTheme = PcTheme {
    bg: [31, 23, 41, 255],
    side: [24, 18, 33, 255],
    hover: [54, 37, 67, 255],
    active: [68, 45, 83, 255],
    text: [252, 238, 244, 255],
    dim: [182, 150, 174, 255],
    off: [120, 96, 124, 255],
    line: [255, 214, 234, 22],
    track: [76, 54, 90, 255],
    knob: [255, 228, 238, 255],
    pill: [54, 37, 67, 255],
    warn: [255, 176, 96, 255],
    accent: [255, 122, 89, 255],
    grad: &[[255, 122, 60], [255, 77, 141], [153, 77, 255]],
    scanlines: false,
};

/// Old School: the retro console — dark green-black, phosphor green,
/// a faint scanline over the panel.
const PC_RETRO: PcTheme = PcTheme {
    bg: [16, 18, 16, 255],
    side: [12, 14, 12, 255],
    hover: [34, 44, 32, 255],
    active: [44, 58, 40, 255],
    text: [214, 236, 208, 255],
    dim: [128, 152, 120, 255],
    off: [82, 98, 78, 255],
    line: [180, 255, 180, 16],
    track: [50, 66, 46, 255],
    knob: [228, 246, 218, 255],
    pill: [28, 38, 26, 255],
    warn: [255, 176, 80, 255],
    accent: [124, 232, 138, 255],
    grad: &[],
    scanlines: true,
};

/// The theme the Colours pick names (Classic, GTA, Old School).
fn pc_theme() -> &'static PcTheme {
    match crate::knobs::ui_look()[2].min(2) {
        0 => &PC_CLASSIC,
        1 => &PC_GTA,
        _ => &PC_RETRO,
    }
}

/// A horizontal gradient strip, column by column — painted once into
/// the cached background.
fn grad_strip(c: &mut Canvas, x0: i32, y0: i32, x1: i32, y1: i32, stops: &[[u8; 3]], alpha: u8) {
    if stops.is_empty() || x1 <= x0 {
        return;
    }
    let span = (x1 - x0) as f32;
    for x in x0..x1 {
        let f = (x - x0) as f32 / span * (stops.len() - 1) as f32;
        let a = (f.floor() as usize).min(stops.len() - 1);
        let b = (a + 1).min(stops.len() - 1);
        let t = f - a as f32;
        let mut colour = [0u8; 4];
        for ch in 0..3 {
            colour[ch] =
                (stops[a][ch] as f32 + (stops[b][ch] as f32 - stops[a][ch] as f32) * t) as u8;
        }
        colour[3] = alpha;
        c.fill(x, y0, x + 1, y1, colour);
    }
}

/// Where the New PC picture put its clickable parts, in its own pixels
/// — written by the painter, read by the mouse's hit test. Rectangles
/// are `[x0, y0, x1, y1)`.
#[derive(Clone, Debug, Default)]
struct PcGeom {
    width: i32,
    height: i32,
    back: Option<[i32; 4]>,
    cats: Vec<[i32; 4]>,
    rows_top: i32,
    row: i32,
    rows: usize,
    row_x: (i32, i32),
    /// Each shown row's slider track (x0, x1), for the number rows.
    tracks: Vec<Option<(i32, i32)>>,
    /// How far past a track's ends a press still grabs it.
    grab: i32,
    up: [i32; 4],
    down: [i32; 4],
    /// The search bar at the top of the content column.
    search: [i32; 4],
}

static PC_GEOM: std::sync::Mutex<Option<PcGeom>> = std::sync::Mutex::new(None);

fn inside(r: [i32; 4], x: i32, y: i32) -> bool {
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

/// The New PC picture's size as last painted.
pub fn pc_size() -> Option<(i32, i32)> {
    PC_GEOM
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|g| (g.width, g.height))
}

/// What the mouse at (`x`, `y`) — the New PC picture's pixels — is on.
pub fn pc_hit(x: i32, y: i32) -> PcHit {
    let geom = PC_GEOM.lock().unwrap_or_else(|e| e.into_inner());
    let Some(g) = geom.as_ref() else {
        return PcHit::Nothing;
    };
    if g.back.is_some_and(|r| inside(r, x, y)) {
        return PcHit::Back;
    }
    if inside(g.search, x, y) {
        return PcHit::Search;
    }
    if let Some(i) = g.cats.iter().position(|&r| inside(r, x, y)) {
        return PcHit::Rail(i);
    }
    if inside(g.up, x, y) {
        return PcHit::Page(false);
    }
    if inside(g.down, x, y) {
        return PcHit::Page(true);
    }
    if x >= g.row_x.0 && x < g.row_x.1 && y >= g.rows_top && g.row > 0 {
        let i = ((y - g.rows_top) / g.row) as usize;
        if i < g.rows {
            if let Some(Some((t0, t1))) = g.tracks.get(i)
                && x >= t0 - g.grab
                && x <= t1 + g.grab
            {
                return PcHit::Slider(i, track_fraction(*t0, *t1, x));
            }
            return PcHit::Row(i);
        }
    }
    PcHit::Nothing
}

/// The fraction along row `row`'s slider track at `x` — a drag keeps
/// answering wherever the mouse goes, clamped to the ends.
pub fn pc_track(row: usize, x: i32) -> Option<f64> {
    let geom = PC_GEOM.lock().unwrap_or_else(|e| e.into_inner());
    let (t0, t1) = (*geom.as_ref()?.tracks.get(row)?)?;
    Some(track_fraction(t0, t1, x))
}

fn track_fraction(t0: i32, t1: i32, x: i32) -> f64 {
    if t1 > t0 {
        (f64::from(x - t0) / f64::from(t1 - t0)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// A `<` or `>` chevron centred on (cx, cy).
fn chevron(c: &mut Canvas, cx: f32, cy: f32, size: f32, left: bool, thick: f32, colour: Colour) {
    let h = size / 2.0;
    let q = size / 4.0;
    let (tip, tail) = if left {
        (cx - q, cx + q)
    } else {
        (cx + q, cx - q)
    };
    c.seg(tail, cy - h, tip, cy, thick, colour);
    c.seg(tip, cy, tail, cy + h, thick, colour);
}

/// `colour` at half strength for a row that is not available.
fn dimmed(colour: Colour, on: bool) -> Colour {
    if on {
        colour
    } else {
        [colour[0], colour[1], colour[2], colour[3] / 2]
    }
}

/// The New PC pointer's picture at `scale` and where its tip sits in
/// it: a white arrow with a dark rim and a soft drop shadow.
pub fn pointer(scale: f32) -> (Layers, i32) {
    let s = scale.max(0.5);
    let margin = (4.0 * s).ceil();
    let shape: Vec<(f32, f32)> = [
        (0.0, 0.0),
        (0.0, 16.0),
        (3.9, 12.5),
        (6.4, 18.2),
        (9.0, 17.1),
        (6.5, 11.5),
        (11.4, 11.5),
    ]
    .iter()
    .map(|&(x, y)| (margin + x * s, margin + y * s))
    .collect();
    let (w, h) = (
        (margin * 2.0 + 13.0 * s).ceil() as u32,
        (margin * 2.0 + 20.0 * s).ceil() as u32,
    );
    let mut c = Canvas::new(w, h);
    let shadow: Vec<(f32, f32)> = shape
        .iter()
        .map(|&(x, y)| (x + 0.8 * s, y + 1.4 * s))
        .collect();
    c.poly(&shadow, 1.6 * s, [0, 0, 0, 40]);
    c.poly(&shadow, 0.8 * s, [0, 0, 0, 50]);
    c.poly(&shape, 1.1 * s, [22, 23, 27, 255]);
    c.poly(&shape, 0.0, [250, 250, 252, 255]);
    let pixels = Arc::new(c.px);
    let layers = Layers {
        width: w,
        height: h,
        normal: pixels.clone(),
        selected: pixels,
        rows_top: 0,
        row_height: 0,
        rows: 0,
        highlight: 0,
        page: 0,
        scroll: 0,
        depth: 0,
        scale: s,
    };
    (layers, margin as i32)
}

/// The New PC layout's motion: every animated part (a toggle's knob, a
/// slider's thumb, a hover's shade, a page's fade-in) keeps its shown
/// value here between repaints and walks it toward its target with the
/// time since the last picture. A part seen for the first time starts
/// at its target: entering a page never animates what was already so.
#[derive(Default)]
struct PcAnim {
    last: Option<std::time::Instant>,
    dt: f32,
    /// Motion off: every part snaps to its target at once.
    on: bool,
    vals: std::collections::HashMap<String, f32>,
    seen: std::collections::HashSet<String>,
    page: Option<(String, usize, usize)>,
    page_t: f32,
    busy: bool,
}

impl PcAnim {
    fn begin(&mut self) {
        let now = std::time::Instant::now();
        // A long pause (the menu closed, nothing moved) is not a jump:
        // a change after it starts from one frame's step.
        self.dt = self.last.map_or(0.0, |t| (now - t).as_secs_f32().min(0.02));
        self.last = Some(now);
        self.busy = false;
        self.seen.clear();
    }

    /// A 0-to-1 switch walked linearly over `secs`, shown eased.
    fn toward(&mut self, key: String, on: bool, secs: f32) -> f32 {
        let target = if on { 1.0 } else { 0.0 };
        if !self.on {
            self.seen.insert(key.clone());
            self.vals.insert(key, target);
            return target;
        }
        let step = if secs > 0.0 { self.dt / secs } else { 1.0 };
        let v = self.vals.entry(key.clone()).or_insert(target);
        *v = if *v < target {
            (*v + step).min(target)
        } else {
            (*v - step).max(target)
        };
        let shown = *v;
        self.busy |= shown != target;
        self.seen.insert(key);
        shown * shown * (3.0 - 2.0 * shown)
    }

    /// A value chasing `target` with time constant `tau`, snapped close by.
    fn follow(&mut self, key: String, target: f32, tau: f32) -> f32 {
        if !self.on {
            self.seen.insert(key.clone());
            self.vals.insert(key, target);
            return target;
        }
        let k = 1.0 - (-self.dt / tau.max(1e-3)).exp();
        let v = self.vals.entry(key.clone()).or_insert(target);
        *v += (target - *v) * k;
        if (target - *v).abs() < 0.002 {
            *v = target;
        }
        let shown = *v;
        self.busy |= shown != target;
        self.seen.insert(key);
        shown
    }

    /// The page's fade-in, 0 to 1: restarts when the page changes.
    fn page(&mut self, id: (String, usize, usize)) -> f32 {
        if !self.on {
            self.page = Some(id);
            return 1.0;
        }
        if self.page.as_ref() != Some(&id) {
            // The very first picture is not a change.
            self.page_t = if self.page.is_some() { 0.0 } else { 1.0 };
            self.page = Some(id);
        }
        self.page_t = (self.page_t + self.dt / 0.16).min(1.0);
        self.busy |= self.page_t < 1.0;
        1.0 - (1.0 - self.page_t).powi(3)
    }

    /// Forgets the parts not drawn this time; publishes whether more
    /// pictures are due.
    fn end(&mut self) {
        let seen = std::mem::take(&mut self.seen);
        self.vals.retain(|k, _| seen.contains(k));
        self.seen = seen;
        PC_BUSY.store(self.busy, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The New PC panel's still part, by (width, height, opacity, scale).
#[allow(clippy::type_complexity)]
static PC_BASE: std::sync::Mutex<Option<((i32, i32, u8, u32, usize), std::sync::Arc<Vec<u8>>)>> =
    std::sync::Mutex::new(None);

static PC_ANIM: std::sync::Mutex<Option<PcAnim>> = std::sync::Mutex::new(None);
static PC_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the New PC picture is still moving: the menu thread paints
/// again on its next tick until it settles.
pub fn pc_animating() -> bool {
    PC_BUSY.load(std::sync::atomic::Ordering::Relaxed)
}

/// `a` to `b` by `t` (0 to 1), alpha included.
fn mix(a: Colour, b: Colour, t: f32) -> Colour {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| {
        (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8
    })
}

/// `colour` with its alpha scaled by `t`.
fn faded(colour: Colour, t: f32) -> Colour {
    [
        colour[0],
        colour[1],
        colour[2],
        (f32::from(colour[3]) * t.clamp(0.0, 1.0)).round() as u8,
    ]
}

/// The New PC layout: categories left, the page right, everything
/// clickable; a fixed size so the panel never jumps between pages.
fn paint_pc(view: &View, fonts: &Fonts) -> Layers {
    let s = fonts.scale;
    let px = |v: f32| (v * s).round() as i32;
    let look = crate::knobs::ui_look();
    let fade = (look[4].min(100) * 255 / 100) as u8;
    let theme = pc_theme();
    let side = px(PC_SIDE);
    let width = side + px(PC_MAIN);
    // The picture card's room on the right: always there (transparent
    // when nothing has a picture), so the menu never jumps. The card
    // wraps the picture at the user's size, so a bigger switch means a
    // bigger card — the picture is never cropped small again.
    let pic_scale = crate::knobs::preview_size();
    let card_inset = px(8.0);
    let pic_w = ((px(PC_CARD_W) - 2 * card_inset).max(1) as f32 * pic_scale) as i32;
    let card_w = pic_w + 2 * card_inset;
    let total = width + px(PC_CARD_GAP) + card_w;
    let head = px(PC_HEAD);
    // Density breathes here too: Compact tightens, Comfortable airs.
    let row = px(if crate::knobs::ui_look()[5] == 1 {
        PC_ROW + 6.0
    } else {
        PC_ROW - 4.0
    });
    let cat = px(PC_CAT);
    let pad = px(PC_PAD);
    let line = px(1.0).max(1);
    // The search bar: always at the top of the content, the rows under it.
    let bar_top = head + px(8.0);
    let bar_h = px(PC_SEARCH_H);
    let rows_top = bar_top + bar_h + px(6.0);
    let rows_bottom = rows_top + row * crate::app::VISIBLE as i32;
    let pager = px(PC_PAGER);
    let help_line = fonts.body.height().max(1);
    let help_top = rows_bottom + pager;
    let help_h = pad + help_line * HELP_LINES as i32 + pad / 2;
    let cats_top = head + px(8.0);
    let cats_bottom = cats_top + cat * view.categories.len() as i32 + pad;
    let height = (help_top + help_h).max(cats_bottom);
    let help_lines: Vec<String> = wrap(&fonts.body, &view.footer, px(PC_MAIN) - 2 * pad)
        .into_iter()
        .take(HELP_LINES)
        .collect();
    let (rx0, rx1) = (side + px(10.0), width - px(10.0));
    let right = rx1 - px(12.0);
    let track_x1 = right - px(PC_VALUE) - px(10.0);
    let track_x0 = track_x1 - px(PC_TRACK);
    let back_size = px(30.0);
    let mid = (side + width) / 2;
    let geom = PcGeom {
        width: total,
        height,
        back: (view.depth > 0).then(|| {
            [
                side + pad,
                (head - back_size) / 2,
                side + pad + back_size,
                (head + back_size) / 2,
            ]
        }),
        cats: (0..view.categories.len())
            .map(|i| {
                let y = cats_top + i as i32 * cat;
                [px(10.0), y + px(2.0), side - px(10.0), y + cat - px(2.0)]
            })
            .collect(),
        rows_top,
        row,
        rows: view.rows.len(),
        row_x: (rx0, rx1),
        tracks: view
            .rows
            .iter()
            .map(|r| r.slider.map(|_| (track_x0, track_x1)))
            .collect(),
        grab: px(10.0),
        up: [
            mid - px(44.0),
            rows_bottom,
            mid - px(4.0),
            rows_bottom + pager,
        ],
        down: [
            mid + px(4.0),
            rows_bottom,
            mid + px(44.0),
            rows_bottom + pager,
        ],
        search: [side + pad, bar_top, width - pad, bar_top + bar_h],
    };
    let cursor = crate::knobs::cursor();
    let over = |r: [i32; 4]| cursor.is_some_and(|(x, y)| inside(r, x, y));
    let rad = px(12.0) as f32;
    let small = px(8.0) as f32;

    // The motion, worked out once for both layers.
    let mut anim_lock = PC_ANIM.lock().unwrap_or_else(|e| e.into_inner());
    let anim = anim_lock.get_or_insert_with(PcAnim::default);
    anim.on = crate::knobs::pc_anims();
    anim.begin();
    let page_in = anim.page((view.caption.clone(), view.depth, view.page));
    let cat_fx: Vec<(f32, f32)> = view
        .categories
        .iter()
        .zip(&geom.cats)
        .map(|(e, &r)| {
            (
                anim.toward(format!("ch|{}", e.label), over(r) && !e.active, 0.12),
                anim.toward(format!("ca|{}", e.label), e.active, 0.16),
            )
        })
        .collect();
    let back_fx = geom
        .back
        .map_or(0.0, |r| anim.toward("back".into(), over(r), 0.12));
    let pager_fx = [
        anim.toward("pg|up".into(), view.more_above && over(geom.up), 0.12),
        anim.toward("pg|down".into(), view.more_below && over(geom.down), 0.12),
    ];
    let row_fx: Vec<f32> = view
        .rows
        .iter()
        .map(|r| match (&r.right, r.slider) {
            (Right::Toggle(on), _) => {
                anim.toward(format!("tg|{}|{}", view.caption, r.label), *on, 0.16)
            }
            (Right::Value(_), Some(sl)) => anim.follow(
                format!("sl|{}|{}", view.caption, r.label),
                sl.fraction() as f32,
                0.045,
            ),
            _ => 0.0,
        })
        .collect();
    anim.end();
    drop(anim_lock);

    // The panel's still part — its shapes, the name, the version — is
    // the same for every picture of this size: painted once, copied.
    let base = {
        let mut cache = PC_BASE.lock().unwrap_or_else(|e| e.into_inner());
        let key = (total, height, fade, s.to_bits(), crate::knobs::ui_look()[2]);
        match cache.as_ref() {
            Some((k, px)) if *k == key => px.clone(),
            _ => {
                let mut b = Canvas::new(total as u32, height as u32);
                b.fade = fade;
                let c = &mut b;
                // The panel: the sidebar's shade under the whole, the page's
                // over its right part (square on the seam).
                c.rr(0.0, 0.0, width as f32, height as f32, rad, theme.side);
                c.rr(side as f32, 0.0, width as f32, height as f32, rad, theme.bg);
                c.fill(side, 0, side + rad as i32 + 1, height, theme.bg);
                c.fill(side, 0, side + line, height, theme.line);

                // The sidebar: the name, then every category.
                c.text(
                    &fonts.bold,
                    pad + px(4.0),
                    baseline(&fonts.bold, 0, head),
                    "CptnTrainer",
                    theme.text,
                );
                let ver = format!("v{}", env!("CARGO_PKG_VERSION"));
                let vw = fonts.body.measure(&ver);
                c.text(
                    &fonts.body,
                    side - pad - vw,
                    baseline(&fonts.body, 0, head),
                    &ver,
                    theme.dim,
                );
                c.fill(pad, head, side - pad, head + line, theme.line);
                // The theme's own dressing, once for every repaint: the sunset's
                // gradient strip under the header, the retro scanlines.
                if !theme.grad.is_empty() {
                    grad_strip(
                        c,
                        side + line,
                        head + line,
                        width,
                        head + line + px(3.0).max(2),
                        theme.grad,
                        200,
                    );
                }
                if theme.scanlines {
                    for y in (rad as i32..height - rad as i32).step_by(3) {
                        c.fill(0, y, width, y + 1, [0, 0, 0, 14]);
                    }
                }
                let px = std::sync::Arc::new(b.px);
                *cache = Some((key, px.clone()));
                px
            }
        }
    };
    let mut normal = Canvas::new(0, 0);
    normal.w = total;
    normal.h = height;
    normal.px = base.to_vec();
    normal.fade = fade;
    {
        let c = &mut normal;
        for ((entry, &r), &(hv, av)) in view.categories.iter().zip(&geom.cats).zip(&cat_fx) {
            let [x0, y0, x1, y1] = r.map(|v| v as f32);
            if hv > 0.0 {
                c.rr(x0, y0, x1, y1, small, faded(theme.hover, hv));
            }
            if av > 0.0 {
                c.rr(x0, y0, x1, y1, small, faded(theme.active, av));
                // The marker grows from the middle as the category opens.
                let (mid, half) = ((y0 + y1) / 2.0, ((y1 - y0) / 2.0 - small) * av);
                c.rr(
                    x0,
                    mid - half,
                    x0 + px(3.0) as f32,
                    mid + half,
                    1.5,
                    theme.accent,
                );
            }
            let colour = mix(theme.dim, theme.text, hv.max(av));
            icon(
                c,
                entry.icon,
                x0 + px(18.0) as f32,
                (y0 + y1) / 2.0,
                px(18.0) as f32,
                colour,
            );
            c.text(
                &fonts.body,
                r[0] + px(36.0),
                baseline(&fonts.body, r[1], r[3] - r[1]),
                &entry.label,
                colour,
            );
        }

        // The page's header: back, the caption, the counter (or the
        // welcome note while there is one).
        let mut caption_x = side + pad + px(4.0);
        if let Some(r) = geom.back {
            let [x0, y0, x1, y1] = r.map(|v| v as f32);
            c.rr(
                x0,
                y0,
                x1,
                y1,
                small,
                mix(theme.pill, theme.active, back_fx),
            );
            chevron(
                c,
                (x0 + x1) / 2.0,
                (y0 + y1) / 2.0,
                px(12.0) as f32,
                true,
                px(2.0) as f32,
                theme.text,
            );
            caption_x = r[2] + px(12.0);
        }
        c.text(
            &fonts.bold,
            caption_x,
            baseline(&fonts.bold, 0, head),
            &view.caption,
            theme.text,
        );
        let counter = view.notice.as_deref().unwrap_or(&view.counter);
        let cw = fonts.body.measure(counter);
        c.text(
            &fonts.body,
            width - pad - cw,
            baseline(&fonts.body, 0, head),
            counter,
            theme.dim,
        );
        c.fill(side + line, head, width, head + line, theme.line);

        // The search bar: the typed text while searching or renaming,
        // else the way in — clicked, Ctrl+F, or the pad's Search row.
        {
            let [x0, y0, x1, y1] = geom.search;
            let lit = view.entry.is_some() || over(geom.search);
            let (f0, f1, f2, f3) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
            if view.entry.is_some() {
                c.rr(
                    f0 - 1.0,
                    f1 - 1.0,
                    f2 + 1.0,
                    f3 + 1.0,
                    small + 1.0,
                    theme.accent,
                );
            }
            c.rr(
                f0,
                f1,
                f2,
                f3,
                small,
                if lit { theme.active } else { theme.pill },
            );
            let colour = if view.entry.is_some() {
                theme.text
            } else {
                theme.dim
            };
            icon(
                c,
                crate::vector::Icon::Search,
                f0 + px(16.0) as f32,
                (f1 + f3) / 2.0,
                px(15.0) as f32,
                colour,
            );
            let shown = match (&view.entry, view.entry_rename) {
                (Some(t), true) => format!("Name: {t}"),
                (Some(t), false) => t.clone(),
                (None, _) => crate::lang::tr("Search every cheat, vehicle, place...   Ctrl+F").to_owned(),
            };
            c.text(
                &fonts.body,
                x0 + px(32.0),
                baseline(&fonts.body, y0, y1 - y0),
                &shown,
                colour,
            );
        }

        // The page arrows, lit while there is more that way.
        for ((r, up, more), fx) in [
            (geom.up, true, view.more_above),
            (geom.down, false, view.more_below),
        ]
        .into_iter()
        .zip(pager_fx)
        {
            let [x0, y0, x1, y1] = r.map(|v| v as f32);
            if fx > 0.0 {
                c.rr(
                    x0,
                    y0 + px(3.0) as f32,
                    x1,
                    y1 - px(3.0) as f32,
                    small,
                    faded(theme.hover, fx),
                );
            }
            let colour = if more { theme.text } else { theme.off };
            c.arrow(
                (x0 + x1) / 2.0,
                (y0 + y1) / 2.0,
                px(12.0) as f32,
                up,
                colour,
            );
        }

        // The hovered row's picture (a vehicle's thumbnail), in a card
        // beside it — inflated only for the row shown.
        if let Some(pic) = view.preview.and_then(crate::previews::get) {
            let inset = card_inset;
            let x0 = width + px(PC_CARD_GAP);
            let x1 = x0 + card_w;
            // The card was sized for this picture: it fills it exactly.
            let iw = pic_w;
            let ih = (iw as usize * pic.h / pic.w.max(1)) as i32;
            // The vehicle's ratings under its picture, the known ones
            // only — no line for an unknown rating, no block at all for
            // a vehicle without any.
            let stats: Vec<(&str, u8)> = view
                .preview
                .and_then(crate::vstats::of)
                .map(|known| {
                    crate::vstats::LABELS
                        .iter()
                        .zip(known)
                        .filter_map(|(label, v)| v.map(|v| (crate::lang::tr(label), v)))
                        .collect()
                })
                .unwrap_or_default();
            // A line: the label and the rating, then the ten-step bar
            // under them across the card — the bar keeps its room at
            // any picture size.
            let text_h = fonts.body.height();
            let bar_h = px(4.0).max(2);
            let stat_line = text_h + bar_h + px(7.0);
            let stats_h = if stats.is_empty() {
                0
            } else {
                inset + stats.len() as i32 * stat_line
            };
            let ch = ih + 2 * inset + stats_h;
            let hl = if view.highlight == usize::MAX {
                0
            } else {
                view.highlight as i32
            };
            let y0 = (rows_top + hl * row + row / 2 - ch / 2).clamp(0, (height - ch).max(0));
            c.rr(
                x0 as f32,
                y0 as f32,
                x1 as f32,
                (y0 + ch) as f32,
                small,
                theme.side,
            );
            // Aspect-true inside the card: the width is the scaled one,
            // never wider than the card itself.
            let iw_fit = iw.min(x1 - x0 - 2 * inset);
            c.picture(
                &pic.rgba,
                pic.w,
                pic.h,
                x0 + inset,
                y0 + inset,
                x0 + inset + iw_fit,
                y0 + inset + (iw_fit as usize * pic.h / pic.w.max(1)) as i32,
            );
            // Vitesse                5/10
            // ■■■■■□□□□□
            let (lx, rx) = (x0 + inset, x1 - inset);
            let seg_gap = px(2.0).max(1);
            let seg_w = (rx - lx - 9 * seg_gap) / 10;
            for (k, (label, v)) in stats.iter().enumerate() {
                let ly = y0 + inset + ih + inset + k as i32 * stat_line;
                let base = baseline(&fonts.body, ly, text_h);
                c.text(&fonts.body, lx, base, label, theme.dim);
                let value = format!("{v}/10");
                c.text(
                    &fonts.body,
                    rx - fonts.body.measure(&value),
                    base,
                    &value,
                    theme.text,
                );
                // Too narrow a card keeps the numbers alone.
                if seg_w >= 2 {
                    let by = ly + text_h + px(2.0);
                    for seg in 0..10 {
                        let sx = lx + seg * (seg_w + seg_gap);
                        let colour = if seg < i32::from(*v) {
                            theme.accent
                        } else {
                            theme.track
                        };
                        c.fill(sx, by, sx + seg_w, by + bar_h, colour);
                    }
                }
            }
        }

        // The help, under a hairline.
        c.fill(
            side + pad,
            help_top,
            width - pad,
            help_top + line,
            theme.line,
        );
        let colour = if view.footer_warns {
            theme.warn
        } else {
            theme.dim
        };
        for (i, text) in help_lines.iter().enumerate() {
            let y = help_top + pad / 2 + i as i32 * help_line;
            c.text(
                &fonts.body,
                side + pad,
                baseline(&fonts.body, y, help_line),
                text,
                colour,
            );
        }
    }
    // The rows on both layers: the selected one's shade only on the
    // second — everything else is the first's copy.
    let mut chosen = Canvas::new(0, 0);
    chosen.w = total;
    chosen.h = height;
    chosen.px = normal.px.clone();
    chosen.fade = fade;
    for (c, selected) in [(&mut normal, false), (&mut chosen, true)] {
        // The rows: the selected one (the mouse's hover moves it) on
        // the selected layer only — the band shows it. A new page fades in.
        let panel_fade = c.fade;
        c.fade = (f32::from(panel_fade) * page_in).round() as u8;
        for (i, r) in view.rows.iter().enumerate() {
            let top = rows_top + i as i32 * row;
            let (y0, y1) = ((top + px(2.0)) as f32, (top + row - px(2.0)) as f32);
            let cy = (y0 + y1) / 2.0;
            if selected {
                c.rr(rx0 as f32, y0, rx1 as f32, y1, small, theme.active);
            }
            let fg = if r.enabled { theme.text } else { theme.off };
            let mut tx = rx0 + px(12.0);
            if r.label.eq_ignore_ascii_case("clear area") {
                warn_icon(c, (tx + px(6.0)) as f32, cy, px(11.0) as f32, WARN_MARK);
                tx += px(20.0);
            }
            let y = baseline(&fonts.body, top, row);
            c.text(&fonts.body, tx, y, &r.label, fg);
            match &r.right {
                Right::Nothing => {}
                Right::Submenu => {
                    let colour = dimmed(theme.dim, r.enabled);
                    chevron(
                        c,
                        (right - px(4.0)) as f32,
                        cy,
                        px(10.0) as f32,
                        false,
                        px(2.0) as f32,
                        colour,
                    );
                }
                Right::Toggle(_) => {
                    // The knob slides and the track lights as it goes.
                    let t = row_fx[i];
                    let (w, h) = (px(36.0) as f32, px(20.0) as f32);
                    let (x0, x1) = (right as f32 - w, right as f32);
                    let track = mix(theme.track, theme.accent, t);
                    c.rr(
                        x0,
                        cy - h / 2.0,
                        x1,
                        cy + h / 2.0,
                        h / 2.0,
                        dimmed(track, r.enabled),
                    );
                    let knob_x = x0 + h / 2.0 + (w - h) * t;
                    let knob = mix(theme.dim, theme.bg, t);
                    c.disc(
                        knob_x,
                        cy,
                        h / 2.0 - px(3.0) as f32,
                        dimmed(knob, r.enabled),
                    );
                }
                Right::Value(v) => {
                    if r.slider.is_some() {
                        let (t0, t1) = (track_x0 as f32, track_x1 as f32);
                        let th = px(4.0) as f32;
                        c.rr(
                            t0,
                            cy - th / 2.0,
                            t1,
                            cy + th / 2.0,
                            th / 2.0,
                            dimmed(theme.track, r.enabled),
                        );
                        let kx = t0 + (t1 - t0) * row_fx[i];
                        c.rr(
                            t0,
                            cy - th / 2.0,
                            kx.max(t0 + th),
                            cy + th / 2.0,
                            th / 2.0,
                            dimmed(theme.accent, r.enabled),
                        );
                        c.disc(kx, cy, px(7.0) as f32, dimmed(theme.knob, r.enabled));
                        let w = fonts.body.measure(v);
                        c.text(&fonts.body, right - w, y, v, fg);
                    } else {
                        let text = if selected {
                            format!("<  {v}  >")
                        } else {
                            v.clone()
                        };
                        let w = fonts.body.measure(&text);
                        let ph = px(13.0) as f32;
                        c.rr(
                            (right - w - px(20.0)) as f32,
                            cy - ph,
                            right as f32,
                            cy + ph,
                            ph,
                            theme.pill,
                        );
                        c.text(&fonts.body, right - px(10.0) - w, y, &text, fg);
                    }
                }
            }
        }

        c.fade = panel_fade;
    }
    *PC_GEOM.lock().unwrap_or_else(|e| e.into_inner()) = Some(geom);

    Layers {
        width: total as u32,
        height: height as u32,
        normal: Arc::new(normal.px),
        selected: Arc::new(chosen.px),
        rows_top: rows_top as u32,
        row_height: row as u32,
        rows: view.rows.len(),
        highlight: view.highlight,
        page: view.page,
        scroll: view.scroll,
        depth: view.depth,
        scale: s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::Dots;
    use crate::model::{RailEntry, Row};

    fn view() -> View {
        View {
            caption: "MAIN MENU".into(),
            counter: "2 / 3".into(),
            notice: None,
            rows: vec![
                Row {
                    label: "Player".into(),
                    right: Right::Submenu,
                    enabled: true,
                    slider: None,
                    icon: None,
                },
                Row {
                    label: "God mode".into(),
                    right: Right::Toggle(true),
                    enabled: false,
                    slider: None,
                    icon: None,
                },
                Row {
                    label: "Speed".into(),
                    right: Right::Value("1.0x".into()),
                    enabled: true,
                    slider: Some(crate::model::Slider {
                        min: 0.0,
                        max: 2.0,
                        step: 0.1,
                        value: 1.0,
                    }),
                    icon: None,
                },
            ],
            highlight: 1,
            more_above: false,
            more_below: false,
            footer: "Some help that is long enough to be wrapped onto a second line of the box"
                .into(),
            footer_warns: false,
            depth: 0,
            page: 0,
            scroll: 0,
            rail: vec![
                RailEntry {
                    label: "Player".into(),
                    active: false, icon: crate::vector::Icon::Dot, },
                RailEntry {
                    label: "Weapon".into(),
                    active: true, icon: crate::vector::Icon::Dot, },
            ],
            categories: vec![
                RailEntry {
                    label: "Player".into(),
                    active: false, icon: crate::vector::Icon::Dot, },
                RailEntry {
                    label: "Weapon".into(),
                    active: true, icon: crate::vector::Icon::Dot, },
            ],
            entry: None,
            entry_rename: false,
            preview: None,
        }
    }

    fn at(l: &Layers, layer: usize, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * l.width + x) * 4) as usize;
        let pixels = if layer == 0 { &l.normal } else { &l.selected };
        pixels[i..i + 4].try_into().unwrap()
    }

    /// The look switches are global; tests that change them take turns.
    fn lock() -> std::sync::MutexGuard<'static, ()> {
        crate::knobs::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// The Base layout with the GTA6 palette for the paint tests —
    /// every look slot pinned, so the settings file's own values
    /// (an opacity the user picked, say) cannot leak into a test.
    fn base() {
        for (slot, value) in [(0, 0), (1, 0), (2, 2), (3, 0), (4, 100), (5, 1)] {
            crate::knobs::ui_test(slot, value);
        }
    }

    #[test]
    fn layout_scales_with_the_picture() {
        let _lock = lock();
        base();
        let v = view();
        let one = paint(&v, &Fonts::new(&Dots, 1.0));
        let two = paint(&v, &Fonts::new(&Dots, 2.0));
        // The header is always the banner artwork now: 108 + 40.
        assert_eq!(
            (one.width, one.rows_top, one.row_height, one.rows),
            (460, 148, 44, 3)
        );
        assert_eq!((two.width, two.rows_top, two.row_height), (920, 296, 88));
        assert_eq!(one.normal.len(), (one.width * one.height * 4) as usize);
        assert_eq!(one.selected.len(), one.normal.len());
        assert_eq!(one.band_top(), 148 + 44);
    }

    #[test]
    fn rows_are_dark_unselected_and_accent_selected() {
        let _lock = lock();
        base();
        let l = paint(&view(), &Fonts::new(&Dots, 1.0));
        // Near the right edge of the first row, where there is no text.
        let (x, y) = (200, l.rows_top + 4);
        let normal = at(&l, 0, x, y);
        let chosen = at(&l, 1, x, y);
        // The unselected row is the dark button; the selected layer's
        // is washed in the accent the band reveals.
        assert!(normal[0] < 90 && normal[3] > 150, "{normal:?}");
        assert!(chosen[2] > chosen[0] + 20, "{chosen:?}");
        // The header and the bar are the same in both layers.
        assert_eq!(at(&l, 0, 5, 5), at(&l, 1, 5, 5));
        // The caption band is plain chrome in both layers.
        let band = at(&l, 0, 5, l.rows_top - 3);
        assert_eq!(band, at(&l, 1, 5, l.rows_top - 3));
        // The signature hairline under the banner: cyan on the left,
        // violet on the right (the GTA6 New cool gradient).
        let left = at(&l, 0, 10, 109);
        let right = at(&l, 0, 440, 109);
        assert!(left[1] > 150 && right[2] > right[0], "{left:?} {right:?}");
    }

    #[test]
    fn the_preview_shows_the_band_on_the_selected_row() {
        let _lock = lock();
        base();
        let l = paint(&view(), &Fonts::new(&Dots, 1.0));
        let rgb = l.over([0, 0, 0, 255]);
        let pixel = |x: u32, y: u32| {
            let i = ((y * l.width + x) * 4) as usize;
            rgb[i..i + 4].try_into().unwrap()
        };
        // The band's row carries the accent wash (blue over red).
        let band: [u8; 4] = pixel(200, l.band_top() + 2);
        assert!(band[2] > band[0], "{band:?}");
        // The resting row stays the darker button.
        let rest: [u8; 4] = pixel(200, l.rows_top + 2);
        assert!(rest[0] < band[0] + 30, "{rest:?}");
    }

    #[test]
    fn the_new_layout_has_a_rail_and_a_wider_picture() {
        let _lock = lock();
        crate::knobs::ui_test(0, 1);
        crate::knobs::ui_test(2, 2);
        crate::knobs::ui_test(4, 100);
        crate::knobs::ui_test(5, 0);
        let l = paint(&view(), &Fonts::new(&Dots, 1.0));
        assert_eq!(l.width, 480);
        // rows_top = header (72) + caption strip (34).
        assert_eq!(l.rows_top, 106);
        assert_eq!(l.row_height, 34);
    }

    #[test]
    fn the_pc_layout_has_two_columns_and_answers_the_mouse() {
        let _lock = lock();
        crate::knobs::ui_test(0, crate::knobs::LAYOUT_PC);
        crate::knobs::ui_test(4, 100);
        crate::knobs::ui_test(7, 10);
        let l = paint(&view(), &Fonts::new(&Dots, 1.0));
        assert_eq!(l.width, 720 + 180, "the panel and the picture card");
        assert_eq!(pc_size(), Some((l.width as i32, l.height as i32)));
        // Same height whatever the page: rows for a full screenful.
        assert!(l.height as usize >= l.rows_top as usize + crate::app::VISIBLE * 40);
        // The second category, the first row, the slider's middle.
        let row_y = |i: u32| (l.rows_top + i * l.row_height + l.row_height / 2) as i32;
        assert_eq!(pc_hit(60, 66 + 38 + 19), PcHit::Rail(1));
        assert_eq!(pc_hit(260, row_y(0)), PcHit::Row(0));
        assert_eq!(pc_hit(260, row_y(1)), PcHit::Row(1));
        let PcHit::Slider(2, f) = pc_hit(720 - 10 - 12 - 66 - 10 - 75, row_y(2)) else {
            panic!("the number row's track");
        };
        assert!((f - 0.5).abs() < 0.02, "{f}");
        assert_eq!(pc_track(2, 0), Some(0.0));
        assert_eq!(pc_track(0, 300), None);
        assert_eq!(pc_hit(5, 5), PcHit::Nothing);
        crate::knobs::ui_test(0, 0);
    }

    #[test]
    fn help_wraps_into_lines() {
        let f = Fonts::new(&Dots, 1.0);
        let lines = wrap(&f.body, &view().footer, 400);
        assert!(lines.len() >= 2);
        assert!(lines.iter().all(|l| f.body.measure(l) <= 400));
    }

    #[test]
    fn chinese_wraps_at_the_glyph_when_there_are_no_spaces() {
        let f = Fonts::new(&Dots, 1.0);
        let text = "在屏幕底部显示车辆速度";
        let width = f.body.measure(text) / 3;
        let lines = wrap(&f.body, text, width);
        assert!(lines.len() > 1, "glyph-split lines: {lines:?}");
        assert!(
            lines.iter().all(|l| f.body.measure(l) <= width),
            "{lines:?}"
        );
        assert_eq!(lines.concat(), text, "no glyph is lost");
    }
}
