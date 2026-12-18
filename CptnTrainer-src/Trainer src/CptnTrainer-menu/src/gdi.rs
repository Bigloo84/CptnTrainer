// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The font source on Windows: asks GDI to rasterise the system faces (Arial Black for the
//! banner, Segoe UI for the rows, a CJK face for Chinese) into the painter's atlases.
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

use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateFontW, DEFAULT_CHARSET,
    DEFAULT_PITCH, DeleteDC, DeleteObject, FIXED, FW_NORMAL, FW_SEMIBOLD, GB2312_CHARSET,
    GGO_GRAY8_BITMAP, GLYPHMETRICS, GetGlyphOutlineW, GetTextMetricsW, HDC, HGDIOBJ, MAT2,
    OUT_TT_PRECIS, SelectObject, TEXTMETRICW,
};

use std::sync::Mutex;

use crate::font::{Atlas, CjkGlyphs, Face, FontSource, Glyph};

/// GDI's error return.
const GDI_ERROR: u32 = u32::MAX;

/// The faces by name: Arial Black for the banner (the heavy poster face
/// closest to the title's own on Windows), Segoe UI for the rows (both
/// installed with Windows 10 and 11).
pub struct Gdi;

/// The faces that carry the Chinese glyphs, in the order tried: the
/// Windows 10/11 UI face first, then the older ones. Segoe UI has no
/// CJK shapes, and `GetGlyphOutlineW` does no font linking on its own.
const CJK_FACES: [&str; 4] = ["Microsoft YaHei UI", "Microsoft YaHei", "SimHei", "SimSun"];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

impl FontSource for Gdi {
    fn atlas(&self, face: Face, px: u32) -> Atlas {
        // The third value is the CJK pass's weight: the banner's script
        // face never draws Chinese, so it skips it.
        let (name, weight, cjk) = match face {
            Face::Script => ("Arial Black", FW_NORMAL, None),
            Face::Body => ("Segoe UI", FW_NORMAL, Some(FW_NORMAL as i32)),
            Face::Bold => ("Segoe UI Semibold", FW_SEMIBOLD, Some(FW_SEMIBOLD as i32)),
        };
        made(name, weight as i32, px, cjk).unwrap_or_else(|| crate::font::Dots.atlas(face, px))
    }
}

/// Rasterising at twice the size and averaging the coverage back down
/// gives the glyphs real anti-aliasing: GDI's own 6-bit coverage at the
/// final size still looks stepped on thin stems.
const SS: u32 = 2;

/// `name` at `px` pixels of em height, or `None` if GDI made nothing.
/// `cjk` is the weight of the lazy Chinese session (the same size, a CJK
/// family); `None` leaves the atlas without Chinese glyphs.
fn made(name: &str, weight: i32, px: u32, cjk: Option<i32>) -> Option<Atlas> {
    // SAFETY: plain GDI object creation and queries on a memory DC of our
    // own; every buffer is as large as GDI said; all objects are freed.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        // A negative height asks for the em (character) height; twice it
        // for the supersampled pass.
        let font = font_of(name, weight, px, DEFAULT_CHARSET as u32);
        if font.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, font);
        let mut metrics: TEXTMETRICW = std::mem::zeroed();
        GetTextMetricsW(dc, &mut metrics);
        let mut glyphs = Vec::with_capacity(95 + crate::font::EXTRA.len());
        for c in (32u32..=126).chain(crate::font::EXTRA.iter().map(|&c| c as u32)) {
            glyphs.push(glyph(dc, c));
        }
        SelectObject(dc, old);
        DeleteObject(font);
        DeleteDC(dc);
        if glyphs.iter().all(|g| g.alpha.is_empty()) {
            return None;
        }
        // Chinese is deliberately lazy: creating this atlas only prepares a
        // CJK GDI session. No glyph is rasterised until painting asks for it,
        // so Latin-language users and HUD-only atlases pay no CJK cost.
        let cjk_glyphs = cjk.map(|weight| {
            let session = Mutex::new(LazyCjkSession::new(weight, px));
            CjkGlyphs::new(
                px as i32,
                Box::new(move |c| {
                    session
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .glyph(c)
                }),
            )
        });
        Some(Atlas {
            glyphs,
            ascent: metrics.tmAscent / SS as i32,
            descent: metrics.tmDescent / SS as i32,
            cjk: cjk_glyphs,
        })
    }
}

/// The CJK rasterisation context of one atlas, created only when Chinese is
/// first painted. Latin-language atlases therefore keep neither the extra DC
/// nor the extra font handle.
struct LazyCjkSession {
    weight: i32,
    px: u32,
    session: Option<CjkSession>,
    unavailable: bool,
}

impl LazyCjkSession {
    fn new(weight: i32, px: u32) -> Self {
        Self {
            weight,
            px,
            session: None,
            unavailable: false,
        }
    }

    fn glyph(&mut self, c: char) -> Glyph {
        if self.unavailable {
            return Glyph::default();
        }
        if self.session.is_none() {
            self.session = CjkSession::new(self.weight, self.px);
            self.unavailable = self.session.is_none();
        }
        self.session
            .as_mut()
            .map(|session| session.glyph(c))
            .unwrap_or_default()
    }
}

/// One reusable CJK rasterisation context. The GDI objects live exactly as
/// long as the atlas that owns the session; access is serialised by the
/// closure's mutex, and the raw handles are never shared outside it.
struct CjkSession {
    dc: HDC,
    font: HGDIOBJ,
    old: HGDIOBJ,
}

// The session is only used behind a Mutex inside its owning atlas. GDI
// object handles are process-local values; moving ownership of that wrapper
// to another thread is safe as long as use remains serialised, which the
// mutex guarantees.
unsafe impl Send for CjkSession {}

impl CjkSession {
    fn new(weight: i32, px: u32) -> Option<Self> {
        // SAFETY: plain GDI object creation and queries on a memory DC of
        // our own; every object is released here or in Drop.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            for face in CJK_FACES {
                let font = font_of(face, weight, px, GB2312_CHARSET as u32);
                if font.is_null() {
                    continue;
                }
                let old = SelectObject(dc, font);
                // Probe one common glyph. A completely missing shape means
                // this face is useless; the probe is one glyph, not the table.
                if !glyph(dc, '中' as u32).alpha.is_empty() {
                    return Some(Self { dc, font, old });
                }
                SelectObject(dc, old);
                DeleteObject(font);
            }
            DeleteDC(dc);
            None
        }
    }

    fn glyph(&mut self, c: char) -> Glyph {
        // SAFETY: the session owns a live DC with its CJK font selected.
        unsafe { glyph(self.dc, c as u32) }
    }
}

impl Drop for CjkSession {
    fn drop(&mut self) {
        // SAFETY: the objects belong to this session and are released once.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.font);
            DeleteDC(self.dc);
        }
    }
}

/// A font of `name` at `px` em height, supersampled for the averaging pass.
unsafe fn font_of(name: &str, weight: i32, px: u32, charset: u32) -> HGDIOBJ {
    let name = wide(name);
    // SAFETY: the name is NUL-terminated and outlives the call.
    unsafe {
        CreateFontW(
            -((px * SS) as i32),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            charset,
            OUT_TT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            ANTIALIASED_QUALITY as u32,
            DEFAULT_PITCH as u32,
            name.as_ptr(),
        )
    }
}

/// One character's supersampled coverage from the DC's selected font.
unsafe fn glyph(dc: HDC, c: u32) -> Glyph {
    let identity = MAT2 {
        eM11: FIXED { fract: 0, value: 1 },
        eM12: FIXED { fract: 0, value: 0 },
        eM21: FIXED { fract: 0, value: 0 },
        eM22: FIXED { fract: 0, value: 1 },
    };
    // SAFETY: every buffer is as large as GDI said.
    unsafe {
        let mut gm: GLYPHMETRICS = std::mem::zeroed();
        let size = GetGlyphOutlineW(
            dc,
            c,
            GGO_GRAY8_BITMAP,
            &mut gm,
            0,
            std::ptr::null_mut(),
            &identity,
        );
        if size == GDI_ERROR {
            return Glyph::default();
        }
        let (w, h) = (gm.gmBlackBoxX, gm.gmBlackBoxY);
        let mut alpha = Vec::new();
        if size > 0 && w > 0 && h > 0 {
            let mut raw = vec![0u8; size as usize];
            GetGlyphOutlineW(
                dc,
                c,
                GGO_GRAY8_BITMAP,
                &mut gm,
                size,
                raw.as_mut_ptr().cast(),
                &identity,
            );
            // Rows of one byte a pixel, 0 to 64, each padded to four
            // bytes; every SS by SS block averages back to one.
            let pitch = w.next_multiple_of(4) as usize;
            let (ow, oh) = (w.div_ceil(SS) as usize, h.div_ceil(SS) as usize);
            alpha = Vec::with_capacity(ow * oh);
            for oy in 0..oh {
                for ox in 0..ow {
                    let mut sum = 0u32;
                    let mut n = 0u32;
                    for dy in 0..SS as usize {
                        for dx in 0..SS as usize {
                            let (sx, sy) = (ox * SS as usize + dx, oy * SS as usize + dy);
                            if sx < w as usize && sy < h as usize {
                                sum += u32::from(raw[sy * pitch + sx]);
                                n += 1;
                            }
                        }
                    }
                    alpha.push((sum * 255 / 64 / n.max(1)) as u8);
                }
            }
        }
        let blank = alpha.is_empty();
        let back = |v: i32| (v as i64 / i64::from(SS)) as i32;
        Glyph {
            width: if blank { 0 } else { w.div_ceil(SS) },
            height: if blank { 0 } else { h.div_ceil(SS) },
            left: back(gm.gmptGlyphOrigin.x),
            top: back(gm.gmptGlyphOrigin.y),
            advance: back(i32::from(gm.gmCellIncX)),
            alpha,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_fonts_give_glyphs() {
        let a = Gdi.atlas(Face::Body, 22);
        assert_eq!(a.glyphs.len(), 95 + crate::font::EXTRA.len());
        // The dash and the star are real glyphs, not the question mark.
        assert!(
            a.glyph('\u{2014}').unwrap().advance > 0
                && a.glyph('\u{2605}').unwrap().alpha != a.glyph('?').unwrap().alpha
        );
        let g = a.glyph('W').unwrap();
        assert!(g.width > 4 && g.height > 4 && g.alpha.contains(&255));
        assert!(a.measure("CptnTrainer") > 40);
        assert!(a.glyph(' ').unwrap().advance > 0);
    }

    #[test]
    fn system_fonts_give_accented_glyphs() {
        let a = Gdi.atlas(Face::Body, 22);
        // The accented letters of the French, Spanish and Turkish lines
        // are their own ink now — neither the base-letter fallback nor
        // the question mark.
        for c in "çğıİöşüéèêàâñáíóúÇÉÖÜĞŞ€".chars() {
            let g = a.glyph(c).unwrap();
            assert!(g.advance > 0 && g.alpha.contains(&255), "{c}");
        }
        // The cedilla is not the bare letter, the dotless i is not the
        // dotted one.
        assert_ne!(a.glyph('ç').unwrap().alpha, a.glyph('c').unwrap().alpha);
        assert_ne!(a.glyph('ı').unwrap().alpha, a.glyph('i').unwrap().alpha);
        assert!(a.measure("şart") != a.measure("?art"));
    }

    #[test]

fn system_fonts_give_chinese_glyphs() {
        let a = Gdi.atlas(Face::Body, 22);
        // A real ink shape with a full-width advance — not the fallback.
        let g = a.glyph('中').unwrap();
        assert!(g.advance > 0 && g.alpha.contains(&255), "{g:?}");
        assert_ne!(a.measure("设置"), a.measure("??"));
        // The rows the menu shows first.
        for c in "搜索玩家车辆设置".chars() {
            assert!(a.glyph(c).unwrap().advance > 0, "{c}");
        }
    }
}
