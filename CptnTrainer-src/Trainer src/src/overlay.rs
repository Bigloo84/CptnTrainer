// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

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

use std::cell::RefCell;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use crate::recorder;
use cptn_trainer_menu::knobs;
use cptn_trainer_menu::paint::{self, Layers};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt,
    ClientToScreen, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    GetDC, GetMonitorInfoW, HBITMAP, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

use crate::hooks;

// `PrintWindow` (user32) — windows-sys 0.61 does not export it.
// `flags` 2 is `PW_RENDERFULLCONTENT`.
#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(hwnd: HWND, hdc: HDC, flags: u32) -> BOOL;
}

// winmm: the timer resolution. Without this Windows rounds every short
// sleep to ~15.6ms — the menu's whole pipeline (input, paint, present)
// would crawl at ~60 uneven frames a second.
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(period: u32) -> u32;
    fn timeEndPeriod(period: u32) -> u32;
}

/// How often the loop looks at the game's window and the menu's work.
const TICK: Duration = Duration::from_millis(8);
/// The beat while the New PC menu is open: the pointer and hover follow
/// the mouse at ~250 Hz.
const PC_TICK: Duration = Duration::from_millis(4);
/// How often the game's window is found again (its rect can change).
const FIND_EVERY: Duration = Duration::from_millis(500);
/// How often the surfaces' relative order is verified while they are up.
/// Doing it at pointer pace only floods the window system; ordering does
/// not meaningfully change faster than this.
const ORDER_EVERY: Duration = Duration::from_millis(100);
/// The highlight band's slide is given up after this (as the GPU's).
const AWAY: f32 = 0.25;

/// The class both surfaces share.
const CLASS: &[u16] = &[
    b'V' as u16,
    b'I' as u16,
    b'C' as u16,
    b'T' as u16,
    b'R' as u16,
    b'Y' as u16,
    0,
];

thread_local! {
    /// The largest window `visit` kept for [`GameWindow::find`].
    static LAST: RefCell<Option<(HWND, i32)>> = const { RefCell::new(None) };
}

/// One layered window and the bitmap it shows.
struct Surface {
    hwnd: HWND,
    dc: HDC,
    dib: HBITMAP,
    /// The bitmap the fresh DC held before ours — selecting it back is
    /// the only way our DIB ever leaves the DC, and a bitmap still
    /// selected cannot be deleted. (The old code selected
    /// `GetStockObject(0)` — WHITE_BRUSH, never a bitmap: the call
    /// failed and every resize leaked the old DIB.)
    original: HBITMAP,
    bits: *mut u8,
    width: i32,
    height: i32,
    /// Where it was last put, in screen pixels.
    at: (i32, i32),
    /// The highlight band's sliding position and what it was placed for.
    band: f32,
    place: (usize, usize, usize),
    last: Option<Instant>,
    /// The band interval last composited into the bitmap.
    composited_band: Option<(f32, f32)>,
    /// The picture version last uploaded.
    shown: u64,
    /// Whether the window is visible. ShowWindow is only called on a real
    /// transition: repeating it is a real window-system operation on every
    /// platform, and a particularly expensive one under compatibility layers.
    visible: bool,
    /// Whether the presented window is cropped to the picture's visible
    /// pixels. The HUD surface is the game's whole size while its content
    /// is a few small panels: presented whole, the transparent window
    /// occludes the game for the window system — with frame generation
    /// (lsfg-vk) the swapchain then starves and the game stays black.
    crop: bool,
    /// The visible pixels' box in the bitmap, valid for `shown`.
    bbox: Option<(i32, i32, i32, i32)>,
}

impl Surface {
    fn new(title: &str, topmost: bool, crop: bool) -> Option<Surface> {
        unsafe {
            // Interactive menu surfaces are topmost: activating another
            // window and then the game must never put the game back over
            // an open menu. Passive surfaces are not topmost; the loop
            // glues those directly above the game instead.
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let style = if topmost { style | WS_EX_TOPMOST } else { style };
            let hwnd = CreateWindowExW(
                style,
                CLASS.as_ptr(),
                wide(title).as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return None;
            }
            // No display affinity: the surfaces stay in every capture —
            // screenshots and recordings show the menu like any other
            // window (the trainer's own screenshot hides them itself).
            // No initial ShowWindow: a window created without WS_VISIBLE is
            // already hidden.
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            Some(Surface {
                hwnd,
                dc,
                dib: std::ptr::null_mut(),
                original: std::ptr::null_mut(),
                bits: std::ptr::null_mut(),
                width: 0,
                height: 0,
                at: (i32::MIN, i32::MIN),
                band: 0.0,
                place: (usize::MAX, 0, 0),
                last: None,
                composited_band: None,
                shown: 0,
                visible: false,
                crop,
                bbox: None,
            })
        }
    }

    /// Releases the GDI side — the DC and any DIB still in it. The
    /// window itself is DestroyWindow's. Called on the uninject path:
    /// the module leaves, the process stays, and GDI objects belong to
    /// the process — unreleased ones leak for the game's whole life.
    fn destroy(&mut self) {
        unsafe {
            if !self.dib.is_null() {
                SelectObject(self.dc, self.original);
                DeleteObject(self.dib);
                self.dib = std::ptr::null_mut();
                self.bits = std::ptr::null_mut();
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
                self.dc = std::ptr::null_mut();
            }
        }
    }

    /// Makes the bitmap `width`x`height` pixels if it is not already.
    /// # Safety
    /// This thread only.
    unsafe fn fit(&mut self, width: u32, height: u32) {
        if self.width == width as i32 && self.height == height as i32 {
            return;
        }
        if !self.dib.is_null() {
            // Let go of the old bitmap before it is deleted (a bitmap
            // selected into a DC cannot be).
            SelectObject(self.dc, self.original);
            DeleteObject(self.dib);
            self.dib = std::ptr::null_mut();
            self.bits = std::ptr::null_mut();
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width as i32;
        // Negative: the rows run top to bottom, as the painter's do.
        info.bmiHeader.biHeight = -(height as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(
            self.dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if dib.is_null() {
            self.width = 0;
            self.height = 0;
            return;
        }
        let was = SelectObject(self.dc, dib);
        if self.original.is_null() {
            // The first selection says what the fresh DC held; every
            // later one answers the DIB being replaced.
            self.original = was;
        }
        self.dib = dib;
        self.bits = bits.cast();
        self.width = width as i32;
        self.height = height as i32;
        self.composited_band = None;
    }

    /// The band's top on this frame: snapped on a new page, scroll or a
    /// reopened menu, else sliding (as the GPU's record does).
    fn band_top(&mut self, layers: &Layers) -> f32 {
        let to = layers.band_top() as f32;
        let place = (layers.page, layers.scroll, layers.depth);
        let now = Instant::now();
        match self.last.map(|last| (now - last).as_secs_f32()) {
            Some(dt) if place == self.place && dt < AWAY => {
                self.band += (to - self.band) * (1.0 - (-dt.min(0.1) * 28.0).exp());
                if (to - self.band).abs() < 0.5 {
                    self.band = to;
                }
            }
            _ => self.band = to,
        }
        self.place = place;
        self.last = Some(now);
        self.band
    }

    /// Puts `layers` (picture `version`) on the window at screen point `at`.
    /// Uploads only when the picture, the place or the sliding band moved;
    /// returns whether the band still slides (the caller comes back).
    /// # Safety
    /// This thread only.
    unsafe fn present(&mut self, layers: &Layers, version: u64, at: (i32, i32)) -> bool {
        let band = self.band_top(layers);
        let band_end = band + layers.row_height as f32;
        let animating = layers.rows > 0 && (band - layers.band_top() as f32).abs() > 0.5;
        let current_band = (band, band_end);
        let band_changed = self.composited_band != Some(current_band);
        let resized = self.width != layers.width as i32 || self.height != layers.height as i32;
        let moved = at != self.at || resized;
        let same_picture = self.shown == version && !resized && self.composited_band.is_some();
        if !moved && same_picture && !animating && !band_changed {
            return animating;
        }
        self.fit(layers.width, layers.height);
        if self.bits.is_null() {
            return animating;
        }
        let mut pixels_changed = false;
        if same_picture {
            if animating || band_changed {
                // Only the rows entering or leaving the moving band can
                // differ from the bitmap already in the window. During a
                // slide this is a few dozen rows instead of the whole panel.
                let previous = self.composited_band.unwrap_or(current_band);
                let top = previous.0.min(current_band.0);
                let bottom = previous.1.max(current_band.1);
                let y0 = (top.floor() as i32 - 1).max(0) as usize;
                let y1 = (bottom.ceil() as i32 + 1).clamp(0, layers.height as i32) as usize;
                composite_rows(self.bits, layers, current_band, y0, y1);
                pixels_changed = true;
            }
            // A pure move needs the UpdateLayeredWindow call below, but no
            // pixel copy at all: the bitmap already contains this picture.
        } else {
            composite(self.bits, layers, current_band);
            pixels_changed = true;
        }
        // The crop surfaces (the HUD): the window is cut to what is really
        // painted instead of spanning the game. A fully transparent frame
        // shows no window at all. The box is rescanned only when pixels
        // changed; a pure move reuses it.
        let mut origin = (0, 0);
        let mut extent = (self.width, self.height);
        if self.crop {
            if pixels_changed || self.bbox.is_none() {
                self.bbox = unsafe { alpha_bbox(self.bits, self.width, self.height) };
            }
            let Some((x0, y0, x1, y1)) = self.bbox else {
                // Nothing painted: no window. The picture's bookkeeping is
                // still kept — without it the same empty frame would be
                // composited and scanned again on every tick instead of
                // hitting the early return above like any quiet frame.
                if self.visible {
                    ShowWindow(self.hwnd, SW_HIDE);
                    self.visible = false;
                }
                self.at = at;
                self.shown = version;
                self.composited_band = Some(current_band);
                return animating;
            };
            origin = (x0, y0);
            extent = ((x1 - x0).max(1), (y1 - y0).max(1));
        }
        if !self.visible {
            ShowWindow(self.hwnd, SW_SHOWNA);
            self.visible = true;
        }
        let size = SIZE {
            cx: extent.0,
            cy: extent.1,
        };
        let dst = POINT {
            x: at.0 + origin.0,
            y: at.1 + origin.1,
        };
        let src = POINT {
            x: origin.0,
            y: origin.1,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            self.hwnd,
            std::ptr::null_mut(),
            &dst,
            &size,
            self.dc,
            &src,
            0,
            &blend,
            ULW_ALPHA,
        );
        self.at = at;
        self.shown = version;
        self.composited_band = Some(current_band);
        animating
    }

    /// Hides the window when it is not already hidden.
    fn hide(&mut self) {
        if self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
        self.shown = 0;
        self.composited_band = None;
        self.bbox = None;
        self.at = (i32::MIN, i32::MIN);
    }
}

/// The surfaces: the menu, the mods' panels, the New PC pointer.
struct Overlay {
    menu: Surface,
    mods: Surface,
    pointer: Surface,
}

/// The trainer's sleep until the world is there. A mods-folder load puts
/// the trainer inside the runner at the process's birth, long before the
/// game: everything created past this point — the layered windows, the
/// input hooks, the menu's threads — would live through the port's own
/// boot, whose pipeline-compilation overlay does not survive the
/// company. So the boot is not timed but watched: the game side alone
/// starts (an invisible memory watch — no window, no hook, nothing the
/// player or another overlay can see), and the trainer's whole interface
/// waits for the player ped. The ped is wired before the loading's
/// fade-in hands over control, so the wake fires in the loading, not
/// after it — the first frame of play already has the trainer. A classic
/// injection lands in a process whose world long exists: the same watch
/// answers inside a second, so the classic flow is unchanged. Only a
/// conclusively failed game side wakes the trainer without the world —
/// a greyed menu the player can open beats one that never answers.
fn wait_for_world() {
    log("the trainer sleeps until the world is there");
    loop {
        std::thread::sleep(Duration::from_millis(500));
        if cptn_trainer_menu::world_reached() {
            log("the world is there — the trainer wakes");
            return;
        }
        if cptn_trainer_menu::game_side_failed() {
            log("the game side did not start — the trainer wakes without the world");
            return;
        }
    }
}

/// The trainer starts here (the DLL's thread): the menu's own threads, the
/// input hooks, the window loop.
pub fn run() {
    // The game side first and alone: the module watch, the scan, the
    // frame hook — the invisible pieces the wake is read from.
    cptn_trainer_menu::game_side_start();
    wait_for_world();
    unsafe {
        timeBeginPeriod(1);
        register_class();
        // A failure halfway owes the process what was already taken:
        // the earlier surfaces, the class, the timer resolution — the
        // game outlives the trainer and keeps whatever is leaked here.
        let mut menu = Surface::new("CptnTrainer menu", true, false);
        let mut mods = Surface::new("CptnTrainer overlay", false, true);
        let mut pointer = Surface::new("CptnTrainer pointer", true, false);
        if menu.is_none() || mods.is_none() || pointer.is_none() {
            for surface in [&mut menu, &mut mods, &mut pointer]
                .into_iter()
                .filter_map(Option::take)
            {
                DestroyWindow(surface.hwnd);
                let mut surface = surface;
                surface.destroy();
            }
            UnregisterClassW(CLASS.as_ptr(), GetModuleHandleW(std::ptr::null()));
            timeEndPeriod(1);
            log("the overlay's surfaces would not all build — the trainer stays asleep");
            return;
        }
        // A failure returned above: the three are built.
        let (menu, mods, pointer) = (
            menu.unwrap_or_else(|| unreachable!()),
            mods.unwrap_or_else(|| unreachable!()),
            pointer.unwrap_or_else(|| unreachable!()),
        );
        // Menu and pointer are topmost, so they are already above the
        // passive mods surface by z-order band; no cross-band ordering is
        // needed here.
        hooks::install();
        knobs::provide_screenshots();
        knobs::provide_uninject();
        recorder::start_service();
        started();
        cptn_trainer_menu::start();
        let mut overlay = Overlay {
            menu,
            mods,
            pointer,
        };
        // The pointer's picture, made again when the menu's scale changes.
        let mut arrow: Option<(f32, Layers, i32)> = None;
        let mut game = GameWindow::default();
        let mut last_find = Instant::now() - FIND_EVERY;
        let mut last_z = Instant::now() - FIND_EVERY;
        let mut last_order = Instant::now() - ORDER_EVERY;
        let mut mods_topmost = false;
        let mut had_window = false;
        let mut capture_excluded = false;
        let mut scaler: Option<RECT> = None;
        let mut scaler_gone = 0u32;
        loop {
            if cptn_trainer_menu::knobs::uninject_asked() {
                break;
            }
            // The New PC menu follows the mouse: a faster beat while up.
            let pc_up = knobs::pc_open();
            if pc_up && title_in_front() {
                // The title's confinement is lifted every beat, whether
                // the import detours reached its ClipCursor or not: a
                // dynamically resolved lock is undone at most a beat
                // after the title re-applies it — the pointer stays the
                // player's for the menu's whole life. Only the foreground
                // title owns the clip: while another window is in front a
                // focus change or that window may own it instead, and the
                // trainer must not fight them.
                // SAFETY: a plain call with a null rectangle (unclip).
                windows_sys::Win32::UI::WindowsAndMessaging::ClipCursor(std::ptr::null());
            }
            std::thread::sleep(if pc_up { PC_TICK } else { TICK });
            hooks::ll_watchdog();
            if last_find.elapsed() >= FIND_EVERY {
                last_find = Instant::now();
                game.find();
                // Modules loaded since (the pads' dll on first use), off
                // this thread: the drawing never waits on the walk.
                hooks::ensure_async();
                match (had_window, game.rect) {
                    (false, Some((_, _, w, h))) => {
                        had_window = true;
                        log(&format!("game window found {w}x{h}"));
                    }
                    (true, None) => {
                        had_window = false;
                        log("game window lost");
                    }
                    _ => {}
                }
                // A scaler's output (Lossless Scaling) photographs the
                // game window's area with the surfaces in it and shows
                // that copy scaled up next to the real windows — the
                // doubled, blurry menu. Only while such an output covers
                // the game are the surfaces out of captures: screenshots
                // and recordings keep them the rest of the time.
                let detected = game.hwnd.and_then(|hwnd| scaler_output(hwnd));
                // Only a real blow-up counts: an output no larger than
                // the game itself scales nothing — there is no doubled
                // picture to fix then, and the view must never jump for
                // a look-alike fullscreen window (another app's overlay).
                let detected = match (detected, game.rect) {
                    (Some(out), Some((_, _, gw, gh))) if gw > 0 && gh > 0 => {
                        let ow = (out.right - out.left) as f32;
                        let oh = (out.bottom - out.top) as f32;
                        if (ow / gw as f32).min(oh / gh as f32) < 1.15 {
                            None
                        } else {
                            Some(out)
                        }
                    }
                    (other, _) => other,
                };
                // The output's z-order can drop under the game for a
                // scan (a click, a focus change): scaling is held until
                // a few scans in a row see it gone, so the surfaces'
                // place and size never flap — a flapping view is a HUD
                // that appears and disappears.
                if detected.is_some() {
                    scaler = detected;
                    scaler_gone = 0;
                } else if scaler.is_some() {
                    scaler_gone += 1;
                    if scaler_gone >= 3 {
                        scaler = None;
                    }
                }
                let scaling = scaler.is_some();
                if scaling != capture_excluded {
                    capture_excluded = scaling;
                    let affinity = if scaling {
                        WDA_EXCLUDEFROMCAPTURE
                    } else {
                        WDA_NONE
                    };
                    for surface in [&overlay.menu, &overlay.mods, &overlay.pointer] {
                        SetWindowDisplayAffinity(surface.hwnd, affinity);
                    }
                    log(if scaling {
                        "scaler output over the game: surfaces excluded from capture"
                    } else {
                        "no scaler over the game: surfaces capturable"
                    });
                }
            }
            let Some(rect) = game.rect else {
                overlay.menu.hide();
                overlay.mods.hide();
                overlay.pointer.hide();
                knobs::set_game_rect(None);
                continue;
            };
            // What the surfaces dress. Normally the game's own client
            // area; while a scaler blows the game up over its output,
            // the scaled picture instead — the small window behind the
            // output is not what the player looks at. Everything is
            // proportional to this rectangle (the fonts rasterize
            // crisply at every size), so the menu and panels land on
            // the scaled game at the scaled size. Only the screenshots
            // keep the real window's rectangle: the capture reads the
            // window itself, not the scaler's picture.
            let view = match scaler {
                Some(out) => scaled_view(rect, out),
                None => rect,
            };
            // The mouse hook keeps only what lands inside this window.
            knobs::set_game_rect(Some((
                view.0,
                view.1,
                view.0 + view.2 as i32,
                view.1 + view.3 as i32,
            )));
            let height = view.3.max(1);
            cptn_trainer_menu::set_height(height);
            cptn_trainer_menu::set_output(view.2, height);
            let work = cptn_trainer_menu::work();
            if work & knobs::SHOT != 0 {
                // Out of the shot: the surfaces would photograph themselves.
                overlay.menu.hide();
                overlay.mods.hide();
                overlay.pointer.hide();
                shot(game.hwnd, rect);
            }
            // The menu: shown while open, repainted when its picture, its
            // place or the sliding band changed.
            let mut shown_now = false;
            if cptn_trainer_menu::is_open()
                && let Some(frame) = cptn_trainer_menu::frame(height)
            {
                let scale = frame.layers.scale;
                let (left, top) = paint::origin();
                let at = (
                    view.0 + (left * scale).round() as i32,
                    view.1 + (top * scale).round() as i32,
                );
                overlay.menu.present(&frame.layers, frame.version, at);
                knobs::set_menu_at(Some(at));
                shown_now = true;
            } else {
                overlay.menu.hide();
                knobs::set_menu_at(None);
            }
            // The New PC layout's own pointer (the title hides the
            // system one): a small window of its own that only moves,
            // read from the cursor every beat — the menu's picture is
            // never uploaded again for it.
            let mut pointer_now = false;
            if shown_now && knobs::pc_layout() {
                let mut p = POINT { x: 0, y: 0 };
                let (gx, gy, gw, gh) = (view.0, view.1, view.2 as i32, view.3 as i32);
                if GetCursorPos(&mut p) != 0
                    && p.x >= gx
                    && p.y >= gy
                    && p.x < gx + gw
                    && p.y < gy + gh
                {
                    let scale = (height as f32 / 1080.0).max(1.0);
                    if arrow.as_ref().is_none_or(|(s, _, _)| *s != scale) {
                        let (layers, tip) = paint::pointer(scale);
                        arrow = Some((scale, layers, tip));
                        overlay.pointer.shown = 0;
                    }
                    if let Some((_, layers, tip)) = &arrow {
                        overlay.pointer.present(layers, 1, (p.x - tip, p.y - tip));
                        pointer_now = true;
                    }
                }
            }
            if !pointer_now {
                overlay.pointer.hide();
            }
            let order_due = last_order.elapsed() >= ORDER_EVERY;
            if order_due {
                last_order = Instant::now();
            }
            // Right above the menu, always.
            if pointer_now
                && order_due
                && GetWindow(overlay.menu.hwnd, GW_HWNDPREV) != overlay.pointer.hwnd
            {
                let above = GetWindow(overlay.menu.hwnd, GW_HWNDPREV);
                SetWindowPos(
                    overlay.pointer.hwnd,
                    if above.is_null() {
                        HWND_TOPMOST
                    } else {
                        above
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW | SWP_NOSENDCHANGING,
                );
            }
            // The mods' and HUD drawing, on its own origin.
            let mut mods_now = false;
            if work & knobs::LUA_DRAW != 0
                && let Some(frame) = cptn_trainer_menu::overlay::frame()
            {
                let at = match frame.origin {
                    Some((x, y)) => (view.0 + x, view.1 + y),
                    None => (view.0, view.1),
                };
                overlay.mods.present(&frame.layers, frame.version, at);
                mods_now = true;
            } else {
                overlay.mods.hide();
            }
            // Z-order, kept like fixed indexes: the menu on top of the
            // panels' surface — the mods' window right under the menu's.
            // Checked, not forced: `GW_HWNDPREV` answers the window above
            // the mods' one; only a real disorder earns a SetWindowPos,
            // so presents never fight a constant reinsert.
            if shown_now && mods_now && order_due && game.topmost {
                if GetWindow(overlay.mods.hwnd, GW_HWNDPREV) != overlay.menu.hwnd {
                    SetWindowPos(
                        overlay.mods.hwnd,
                        overlay.menu.hwnd,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOACTIVATE
                            | SWP_NOREDRAW
                            | SWP_NOSENDCHANGING,
                    );
                }
            }
            // Z-order against the game: not topmost, the lowest shown
            // surface is kept directly over the game's window — other
            // windows can then cover the trainer like they cover the
            // game. The window under it must be the game's; the anchor
            // is whatever sits right above the game. Only re-checked a
            // few times a second: z-order moves slowly, and a topmost
            // game can never sit under a normal window — skip it.
            if last_z.elapsed() >= FIND_EVERY
                && let Some(game_hwnd) = game.hwnd
            {
                last_z = Instant::now();
                // Band match: a topmost game needs a topmost passive
                // surface (a normal window can never sit above it). The
                // menu and pointer stay topmost independently: an open
                // menu must survive focus changes instead of falling
                // behind the game.
                if game.topmost != mods_topmost {
                    mods_topmost = game.topmost;
                    SetWindowPos(
                        overlay.mods.hwnd,
                        if game.topmost {
                            HWND_TOPMOST
                        } else {
                            HWND_NOTOPMOST
                        },
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOACTIVATE
                            | SWP_NOREDRAW
                            | SWP_NOSENDCHANGING,
                    );
                }
                if !game.topmost && mods_now {
                    let bottom = overlay.mods.hwnd;
                    if next_visible_after(bottom) != game_hwnd {
                        let above = visible_above(game_hwnd);
                        if !above.is_null() && above != bottom {
                            SetWindowPos(
                                bottom,
                                above,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE
                                    | SWP_NOSIZE
                                    | SWP_NOACTIVATE
                                    | SWP_NOREDRAW
                                    | SWP_NOSENDCHANGING,
                            );
                        } else {
                            // The game tops the z-order (or only our
                            // surfaces are above it): the top of the
                            // normal band.
                            SetWindowPos(
                                bottom,
                                HWND_TOP,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE
                                    | SWP_NOSIZE
                                    | SWP_NOACTIVATE
                                    | SWP_NOREDRAW
                                    | SWP_NOSENDCHANGING,
                            );
                        }
                    }
                }
            }
        }
        // "Remove trainer injection": the menu's own switch is already
        // off; every thread of ours stops, the title's call and the
        // input detours are restored, the windows go, the DLL unloads.
        log("uninject asked: shutting the trainer down");
        let clean = cptn_trainer_menu::shutdown();
        log("uninject: trainer threads stopped, title call handled");
        recorder::stop();
        log("uninject: recorder stopped, any recording saved");
        let slots_clean = hooks::uninstall();
        log("uninject: input hooks restored");
        // The input detours' quiescence, like the game hooks' inside
        // shutdown(): the slots are restored, so no thread can newly
        // enter — but one already inside a detour must leave before
        // the module unmaps. Counted entries outwaited, never a fixed
        // sleep: a preempted thread does not care about our delays.
        let detours_clear = hooks::wait_detours_settled(2000);
        if !detours_clear {
            log("uninject: a thread is still inside an input detour — the trainer stays loaded, inert");
        }
        DestroyWindow(overlay.menu.hwnd);
        DestroyWindow(overlay.mods.hwnd);
        DestroyWindow(overlay.pointer.hwnd);
        // The GDI side too: the DCs and DIBs are the process's, not the
        // module's — unreleased they leak for the game's whole life.
        overlay.menu.destroy();
        overlay.mods.destroy();
        overlay.pointer.destroy();
        UnregisterClassW(CLASS.as_ptr(), GetModuleHandleW(std::ptr::null()));
        timeEndPeriod(1);
        if !clean || !slots_clean || !detours_clear {
            // The title's call site could not be put back, or a hook
            // chain or a live thread still leads into this module: it
            // stays loaded — quiet, but alive, rather than a crash in
            // the game.
            log("uninject: something still leads into the module; the trainer stays loaded, inert");
            return;
        }
        log("uninject: unloading");
        unload();
    }
}

/// The next visible window under `hwnd` in the z-order. Hidden windows
/// keep z-order slots but neither paint nor occlude; the trainer's menu
/// surfaces stay topmost even while hidden, so ordering decisions must
/// look through them.
/// # Safety
/// Plain window queries.
unsafe fn next_visible_after(hwnd: HWND) -> HWND {
    let mut at = GetWindow(hwnd, GW_HWNDNEXT);
    while !at.is_null() && IsWindowVisible(at) == 0 {
        at = GetWindow(at, GW_HWNDNEXT);
    }
    at
}

/// The nearest visible window above `hwnd` in the z-order, or null when
/// `hwnd` is the top visible window of its band.
/// # Safety
/// Plain window queries.
unsafe fn visible_above(hwnd: HWND) -> HWND {
    let mut at = GetWindow(hwnd, GW_HWNDPREV);
    while !at.is_null() && IsWindowVisible(at) == 0 {
        at = GetWindow(at, GW_HWNDPREV);
    }
    at
}

/// Whether the window in front is the title's (one of this process's).
fn title_in_front() -> bool {
    let mut process = 0;
    // SAFETY: plain queries; a null window gives process 0.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
        process == GetCurrentProcessId()
    }
}

/// `FreeLibraryAndExitThread` on this module: every other thread of ours
/// has already returned, and this one exits with the unload.
///
/// # Safety
/// Called only from the trainer's own thread, after [`run`]'s cleanup.
unsafe fn unload() {
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::LibraryLoader::{
        FreeLibraryAndExitThread, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW,
    };
    let mut module: HMODULE = std::ptr::null_mut();
    // SAFETY: this function's own address names this module.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            unload as *const () as *const u16,
            &mut module,
        )
    };
    if found != 0 && !module.is_null() {
        // The guard goes first: the next call never returns, and a
        // handle left open past it would keep the named mutex alive
        // forever — a fresh inject in this same session would meet the
        // stale guard and bow out. Closed now, the object dies with the
        // process's last handle and reinjection works.
        crate::release_guard();
        // SAFETY: the module is ours; nothing of ours runs after this.
        unsafe { FreeLibraryAndExitThread(module, 0) };
    }
}

/// Copies `layers` into `out` as premultiplied BGRA (what
/// `UpdateLayeredWindow` wants): each row takes the selected layer inside
/// the highlight band, the other outside it.
/// # Safety
/// `out` is the surface's `width`x`height` bitmap; each layer holds
/// `width * height` RGBA pixels. Writes rows `y0..y1` only.
/// # Safety
/// `out` must be the surface's bitmap memory, large enough for the layer.
unsafe fn composite_rows(
    out: *mut u8,
    layers: &Layers,
    band: (f32, f32),
    y0: usize,
    y1: usize,
) {
    let w = layers.width as usize;
    let h = layers.height as usize;
    for y in y0..y1.min(h) {
        let selected = layers.rows > 0 && band.0 <= y as f32 && (y as f32) < band.1;
        let src = if selected {
            layers.selected.as_ptr()
        } else {
            layers.normal.as_ptr()
        };
        for x in 0..w {
            let at = (y * w + x) * 4;
            // SAFETY: the layers are exactly width*height RGBA pixels and
            // `out` is the matching bitmap. Windows targets are little-endian:
            // one unaligned u32 swaps R and B without four byte-wise copies.
            unsafe {
                let p = (src.add(at) as *const u32).read_unaligned();
                let bgra = (p & 0xff00_ff00) | ((p & 0x0000_00ff) << 16) | ((p >> 16) & 0x0000_00ff);
                (out.add(at) as *mut u32).write_unaligned(bgra);
            }
        }
    }
}

/// Composite the whole picture.
/// # Safety
/// As [`composite_rows`].
unsafe fn composite(out: *mut u8, layers: &Layers, band: (f32, f32)) {
    composite_rows(out, layers, band, 0, layers.height as usize);
}

/// The bounding box `(x0, y0, x1, y1)` of the bitmap's visible pixels,
/// or `None` when every pixel is transparent. The bitmap is premultiplied
/// BGRA: a fully transparent pixel is all zero, so one u32 test answers
/// both color and alpha at once. The scan is a memory-linear pass, far
/// cheaper than the composite write that precedes it.
/// # Safety
/// `bits` is the surface's `width`x`height` 32-bit bitmap.
unsafe fn alpha_bbox(bits: *const u8, width: i32, height: i32) -> Option<(i32, i32, i32, i32)> {
    let (w, h) = (width.max(0) as usize, height.max(0) as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    for y in 0..h {
        // SAFETY: the bitmap is w*h u32 pixels; row y is inside it.
        let row = unsafe { bits.add(y * w * 4) } as *const u32;
        for x in 0..w {
            // SAFETY: x is inside the row.
            if unsafe { row.add(x).read_unaligned() } != 0 {
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x1 > x0).then_some((x0 as i32, y0 as i32, x1 as i32, y1 as i32))
}

/// The game's window: its client area's screen rectangle, found again
/// every [`FIND_EVERY`].
#[derive(Default)]
struct GameWindow {
    /// (left, top, width, height) of the client area, screen pixels.
    rect: Option<(i32, i32, u32, u32)>,
    /// The game's window, for PrintWindow captures.
    hwnd: Option<HWND>,
    /// The game's window is itself topmost: our surfaces can never sit
    /// above it without being topmost too, so the z-order glue is off.
    topmost: bool,
}

impl GameWindow {
    fn find(&mut self) {
        LAST.with(|l| *l.borrow_mut() = None);
        let pid = unsafe { GetCurrentProcessId() };
        unsafe {
            EnumWindows(Some(visit), pid as LPARAM);
        }
        let found = LAST.with(|l| *l.borrow());
        self.rect = found.and_then(|(hwnd, _)| client_rect(hwnd));
        self.hwnd = found.map(|(hwnd, _)| hwnd);
        self.topmost = found.is_some_and(|(hwnd, _)| unsafe {
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
        });
    }
}

/// `EnumWindows`' callback: keeps the largest visible, non-layered window
/// of the process (the trainer's own surfaces are layered; the game's
/// never is).
unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut theirs = 0u32;
    GetWindowThreadProcessId(hwnd, &mut theirs);
    if theirs != lparam as u32
        || IsWindowVisible(hwnd) == 0
        || IsIconic(hwnd) != 0
        || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED != 0
    {
        return 1;
    }
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect) == 0 {
        return 1;
    }
    let area = (rect.right - rect.left) * (rect.bottom - rect.top);
    LAST.with(|l| {
        let mut last = l.borrow_mut();
        if last.is_none_or(|(_, a)| area > a) {
            *last = Some((hwnd, area));
        }
    });
    1
}

/// The client area's screen rectangle of `hwnd`.
fn client_rect(hwnd: HWND) -> Option<(i32, i32, u32, u32)> {
    unsafe {
        let mut rc = RECT::default();
        if GetClientRect(hwnd, &mut rc) == 0 {
            return None;
        }
        let mut corner = POINT {
            x: rc.left,
            y: rc.top,
        };
        if ClientToScreen(hwnd, &mut corner) == 0 {
            return None;
        }
        Some((
            corner.x,
            corner.y,
            (rc.right - rc.left).max(0) as u32,
            (rc.bottom - rc.top).max(0) as u32,
        ))
    }
}

/// Whether `win` covers the whole monitor rectangle (a few pixels of
/// slack: fullscreen outputs are borderless but not always exact).
fn covers_monitor(win: RECT, mon: RECT) -> bool {
    const SLACK: i32 = 8;
    win.left <= mon.left + SLACK
        && win.top <= mon.top + SLACK
        && win.right >= mon.right - SLACK
        && win.bottom >= mon.bottom - SLACK
}

/// `scaler_output`'s enumeration state, passed through the callback's
/// lparam.
struct Scan {
    /// The game's window: the scan stops there — windows under it do
    /// not cover it.
    game: HWND,
    /// The monitor rectangle a scaler's output fills.
    monitor: RECT,
    /// This process (the game and the trainer's own surfaces share it).
    pid: u32,
    /// The covering output's rectangle once found.
    found: Option<RECT>,
}

/// `EnumWindows`' callback for [`scaler_output`]. Enumeration is in
/// z-order, top first: the scan only looks at what sits above the game.
unsafe extern "system" fn above_scan(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let scan = &mut *(lparam as *mut Scan);
    if scan.found.is_some() || hwnd == scan.game {
        return 0;
    }
    let mut theirs = 0u32;
    GetWindowThreadProcessId(hwnd, &mut theirs);
    if theirs == scan.pid || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
        return 1;
    }
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc) != 0 && covers_monitor(rc, scan.monitor) {
        scan.found = Some(rc);
        return 0;
    }
    1
}

/// The rectangle of a foreign fullscreen window covering the game's
/// monitor above the game's window — a scaler's output, as Lossless
/// Scaling's is when it scales — if there is one. Anything overlapping
/// the game window, the trainer's surfaces included, is then
/// photographed into the scaled picture and shown twice on screen:
/// once baked in and scaled up (blurry), once as the real crisp
/// windows. While this is on the surfaces are excluded from capture,
/// which kills the baked copy, and they dress the scaled picture
/// instead of the hidden window; the rest of the time they stay in
/// every capture like any window.
fn scaler_output(game: HWND) -> Option<RECT> {
    unsafe {
        let monitor = MonitorFromWindow(game, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..std::mem::zeroed()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let mut scan = Scan {
            game,
            monitor: info.rcMonitor,
            pid: GetCurrentProcessId(),
            found: None,
        };
        EnumWindows(Some(above_scan), &mut scan as *mut Scan as LPARAM);
        scan.found
    }
}

/// Where the game's picture lands inside a scaler's output, the
/// scalers' aspect-preserving default: the window scaled uniformly as
/// large as fits, centered (black bars fill what is left).
fn scaled_view(rect: (i32, i32, u32, u32), out: RECT) -> (i32, i32, u32, u32) {
    let (gw, gh) = (rect.2 as f32, rect.3 as f32);
    let (ow, oh) = ((out.right - out.left) as f32, (out.bottom - out.top) as f32);
    if gw <= 0.0 || gh <= 0.0 || ow <= 1.0 || oh <= 1.0 {
        return rect;
    }
    let scale = (ow / gw).min(oh / gh);
    let w = (gw * scale).round().max(1.0);
    let h = (gh * scale).round().max(1.0);
    let x = out.left as f32 + (ow - w) / 2.0;
    let y = out.top as f32 + (oh - h) / 2.0;
    (x.round() as i32, y.round() as i32, w as u32, h as u32)
}

/// A screenshot asked for from the menu: the game's client area, saved
/// where the menu said ([`knobs::ask_screenshot`]'s path). The screen
/// DC's BitBlt reads black under a flip-model swapchain, so the game's
/// own window is asked first (PrintWindow renders its content into our
/// bitmap); the screen grab stays the fallback.
fn shot(hwnd: Option<HWND>, rect: (i32, i32, u32, u32)) {
    let Some(path) = knobs::take_screenshot() else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match capture(hwnd, rect, &path) {
        Ok(()) => log(&format!("screenshot saved to {}", path.display())),
        Err(why) => log(&format!("screenshot failed: {why}")),
    }
}

/// A line for `CptnTrainer.log` in the trainer's folder, where the
/// menu's own messages go (the DLL has no console of its own) — only
/// while the menu's Logs toggle is on.
pub(crate) fn log(line: &str) {
    if !cptn_trainer_menu::settings::logs_on() {
        return;
    }
    let path = cptn_trainer_menu::settings::log_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let s = t.as_secs();
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(
            f,
            "{:02}:{:02}:{:02}.{:03} trainer-dll: {line}",
            s / 3600 % 24,
            s / 60 % 60,
            s % 60,
            t.subsec_millis()
        );
    }
}

/// A DIB section of `w`x`h` 32-bit pixels selected into a new memory DC;
/// the DC and the section's handle come back with the pixel pointer.
#[cfg(windows)]
pub(crate) struct Dib {
    pub(crate) dc: windows_sys::Win32::Graphics::Gdi::HDC,
    bmp: windows_sys::Win32::Graphics::Gdi::HBITMAP,
    /// The bitmap the fresh DC held before ours: what must be selected
    /// back before the delete — a bitmap still selected into a DC is
    /// never destroyed, it only leaks.
    original: windows_sys::Win32::Graphics::Gdi::HBITMAP,
    pub(crate) bits: *mut std::ffi::c_void,
}

#[cfg(windows)]
impl Dib {
    /// A top-down (negative height) BGRA bitmap.
    pub(crate) fn new(w: i32, h: i32) -> Option<Dib> {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            if dc.is_null() {
                return None;
            }
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bmp.is_null() {
                DeleteDC(dc);
                return None;
            }
            let original = SelectObject(dc, bmp);
            Some(Dib {
                dc,
                bmp,
                original,
                bits,
            })
        }
    }
}

#[cfg(windows)]
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            // Ours out of the DC first: a selected bitmap is not
            // deletable, the call would only pretend.
            SelectObject(self.dc, self.original);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

/// Captures the screen rectangle `rect` to a PNG at `path`. The game's
/// window is asked to render itself into a bitmap first (`PrintWindow`
/// with `PW_RENDERFULLCONTENT`, which sees hardware swapchains the
/// screen DC cannot); the plain screen grab stays the fallback.
fn capture(
    hwnd: Option<HWND>,
    rect: (i32, i32, u32, u32),
    path: &std::path::Path,
) -> Result<(), String> {
    let (x, y, w, h) = rect;
    let (w, h) = (w as i32, h as i32);
    unsafe {
        let out = Dib::new(w, h).ok_or("no dib")?;
        let mut got = false;
        if let Some(game) = hwnd
            && !game.is_null()
        {
            let mut wrc = RECT::default();
            if GetWindowRect(game, &mut wrc) != 0 {
                let (ww, wh) = (wrc.right - wrc.left, wrc.bottom - wrc.top);
                if let Some(win) = Dib::new(ww, wh)
                    && PrintWindow(game, win.dc, 2) != 0
                {
                    // Where the client area sits inside the window.
                    let mut cr = RECT::default();
                    let (cx, cy) = if GetClientRect(game, &mut cr) != 0 {
                        let mut p = POINT {
                            x: cr.left,
                            y: cr.top,
                        };
                        ClientToScreen(game, &mut p);
                        (p.x - wrc.left, p.y - wrc.top)
                    } else {
                        (0, 0)
                    };
                    got = BitBlt(out.dc, 0, 0, w, h, win.dc, cx, cy, SRCCOPY) != 0;
                }
            }
        }
        if !got {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return Err("no screen dc".into());
            }
            got = BitBlt(out.dc, 0, 0, w, h, screen, x, y, SRCCOPY) != 0;
            ReleaseDC(std::ptr::null_mut(), screen);
        }
        if !got {
            return Err("capture failed".into());
        }
        // BGRA -> RGBA for the encoder.
        let pixels = std::slice::from_raw_parts(out.bits.cast::<u8>(), (w * h * 4) as usize);
        let mut rgba = Vec::with_capacity(pixels.len());
        for px in pixels.chunks_exact(4) {
            rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
        let png = cptn_trainer_menu::png::encode(w as u32, h as u32, 4, (w * 4) as usize, &rgba);
        std::fs::write(path, png).map_err(|e| e.to_string())
    }
}

/// Registers the surfaces' window class. A copy unloaded by "Remove
/// trainer injection" leaves the class registered with a window proc
/// inside the module it has since freed: it is dropped first, or the new
/// surfaces would be born calling dead code.
fn register_class() {
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        UnregisterClassW(CLASS.as_ptr(), inst);
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(def_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: CLASS.as_ptr(),
        };
        RegisterClassW(&class);
    }
}

unsafe extern "system" fn def_wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// `text` as a null-terminated UTF-16 string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The DLL is up (logged once, for the injector's benefit too).
pub(crate) fn started() {
    log("loaded");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn scaled_view_places_the_blown_up_picture() {
        let out = RECT {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        };
        // 1920x1080 scaled to a 2560x1440 output: same aspect, fills.
        assert_eq!(scaled_view((320, 180, 1920, 1080), out), (0, 0, 2560, 1440));
        // 1280x720: same aspect at exactly half — fills too.
        assert_eq!(scaled_view((100, 100, 1280, 720), out), (0, 0, 2560, 1440));
        // A 4:3 window keeps its aspect: pillarboxed in the middle.
        assert_eq!(scaled_view((0, 0, 1024, 768), out), (320, 0, 1920, 1440));
        // An output not at the origin (second monitor) offsets the view.
        let out2 = RECT {
            left: 2560,
            top: 0,
            right: 5120,
            bottom: 1440,
        };
        assert_eq!(scaled_view((0, 0, 1024, 768), out2), (2880, 0, 1920, 1440));
        // A degenerate size never divides by zero: the real rect stays.
        assert_eq!(scaled_view((5, 6, 0, 0), out), (5, 6, 0, 0));
    }

    #[test]
    fn covers_monitor_reads_a_fullscreen_output() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        };
        let rect = |l, t, r, b| RECT {
            left: l,
            top: t,
            right: r,
            bottom: b,
        };
        // The scaler's exact fullscreen output, and one a few pixels
        // over or under (borderless outputs are not always exact).
        assert!(covers_monitor(rect(0, 0, 2560, 1440), mon));
        assert!(covers_monitor(rect(-2, -2, 2562, 1442), mon));
        assert!(covers_monitor(rect(2, 2, 2558, 1438), mon));
        // A maximized window above a visible taskbar is not fullscreen:
        // it must not read as a scaler's output.
        assert!(!covers_monitor(rect(0, 0, 2560, 1392), mon));
        // The game's own windowed rectangle is not one either.
        assert!(!covers_monitor(rect(320, 180, 2240, 1260), mon));
        // On a second monitor the monitor rectangle is offset.
        let mon2 = RECT {
            left: 2560,
            top: 0,
            right: 5120,
            bottom: 1440,
        };
        assert!(covers_monitor(rect(2560, 0, 5120, 1440), mon2));
        assert!(!covers_monitor(rect(0, 0, 2560, 1440), mon2));
    }

    #[test]
    fn alpha_bbox_frames_only_the_visible_pixels() {
        // 8x8, one visible pixel at (5, 2) and one at (2, 6): the box is
        // (2, 2)-(6, 7). Premultiplied invisible pixels are all zero.
        let mut bmp = vec![0u8; 8 * 8 * 4];
        let put = |bmp: &mut Vec<u8>, x: usize, y: usize| {
            let at = (y * 8 + x) * 4;
            bmp[at + 3] = 200;
        };
        put(&mut bmp, 5, 2);
        put(&mut bmp, 2, 6);
        assert_eq!(
            unsafe { alpha_bbox(bmp.as_ptr(), 8, 8) },
            Some((2, 2, 6, 7))
        );
        // An empty frame has no box: the surface hides instead of
        // covering the game with a transparent window.
        assert_eq!(unsafe { alpha_bbox(vec![0u8; 8 * 8 * 4].as_ptr(), 8, 8) }, None);
        // A colorless-but-present alpha counts (black text pixels).
        let mut dark = vec![0u8; 4 * 4];
        dark[3] = 255;
        assert_eq!(unsafe { alpha_bbox(dark.as_ptr(), 2, 2) }, Some((0, 0, 1, 1)));
    }

    fn test_layers() -> Layers {
        let mut normal = Vec::new();
        let mut selected = Vec::new();
        for y in 0..4u8 {
            for x in 0..2u8 {
                normal.extend_from_slice(&[10 + y, 20 + x, 30, 240]);
                selected.extend_from_slice(&[110 + y, 120 + x, 130, 250]);
            }
        }
        Layers {
            width: 2,
            height: 4,
            normal: Arc::new(normal),
            selected: Arc::new(selected),
            rows_top: 1,
            row_height: 1,
            rows: 1,
            highlight: 0,
            ..Layers::default()
        }
    }

    #[test]
    fn composite_swaps_rgba_to_bgra_and_picks_the_band_layer() {
        let layers = test_layers();
        let mut out = vec![0u8; 2 * 4 * 4];
        unsafe { composite_rows(out.as_mut_ptr(), &layers, (1.0, 2.0), 0, 4) };
        // Row 0 is the normal layer, RGBA [10, 20, 30, 240] as BGRA.
        assert_eq!(&out[..4], &[30, 20, 10, 240]);
        // Row 1 is inside the highlight band and uses the selected layer.
        let at = (1 * 2 * 4) as usize;
        assert_eq!(&out[at..at + 4], &[130, 120, 111, 250]);
    }

    #[test]
    fn composite_rows_leaves_rows_outside_its_range_untouched() {
        let layers = test_layers();
        let mut out = vec![77u8; 2 * 4 * 4];
        unsafe { composite_rows(out.as_mut_ptr(), &layers, (1.0, 2.0), 1, 2) };
        assert!(out[..2 * 4].iter().all(|&b| b == 77));
        assert!(out[2 * 2 * 4..].iter().all(|&b| b == 77));
    }

    #[test]
    fn partial_band_updates_match_a_full_recomposite() {
        let layers = test_layers();
        for (old, new) in [
            ((1.0, 2.0), (1.4, 2.4)),
            ((1.8, 2.8), (0.7, 1.7)),
            ((0.2, 1.2), (2.6, 3.6)),
            ((-1.0, 0.5), (3.5, 5.0)),
        ] {
            let mut actual = vec![0u8; 2 * 4 * 4];
            let mut expected = vec![0u8; 2 * 4 * 4];
            unsafe {
                composite_rows(actual.as_mut_ptr(), &layers, old, 0, 4);
                composite_rows(expected.as_mut_ptr(), &layers, new, 0, 4);
                let top = old.0.min(new.0);
                let bottom = old.1.max(new.1);
                let y0 = (top.floor() as i32 - 1).max(0) as usize;
                let y1 = (bottom.ceil() as i32 + 1).clamp(0, layers.height as i32) as usize;
                composite_rows(actual.as_mut_ptr(), &layers, new, y0, y1);
            }
            assert_eq!(actual, expected, "old {old:?}, new {new:?}");
        }
    }
}
