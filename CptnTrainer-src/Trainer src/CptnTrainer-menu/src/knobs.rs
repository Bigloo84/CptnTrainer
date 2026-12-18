// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! State shared by the menu, the hooks and the game side without locks: atomics, the bits that
//! say what a present must do, injected keys, and the accessors by which menu rows read and
//! write live values.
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

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, Ordering};

/// An `f32` in an atomic.
pub struct F32(AtomicU32);

impl F32 {
    pub const fn new(v: f32) -> F32 {
        F32(AtomicU32::new(v.to_bits()))
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed);
    }
}

/// What a present has to do for the menu, as bits ([`DRAW`], [`SHOT`]).
static WORK: AtomicU32 = AtomicU32::new(0);
/// [`work`]: the menu is open and to be drawn.
pub const DRAW: u32 = 1;
/// [`work`]: a screenshot is asked for.
pub const SHOT: u32 = 2;
/// [`work`]: a Lua mod's overlay (`crate::overlay`) has something to draw.
pub const LUA_DRAW: u32 = 4;

/// What a present has to do for the menu: 0 while it is closed and no
/// screenshot is asked for, so that such a present pays this one load.
#[inline]
pub fn work() -> u32 {
    WORK.load(Ordering::Relaxed)
}

pub(crate) fn set_work(bit: u32, on: bool) {
    if on {
        WORK.fetch_or(bit, Ordering::AcqRel);
    } else {
        WORK.fetch_and(!bit, Ordering::AcqRel);
    }
}

/// Keys (virtual-key codes 0 to 255) the Lua modding API holds down for the
/// title, as `CPTNTRAINER_KEYS_FILE` does for a test; the input shim adds them
/// to what it reports ([`injected_keys`]).
static INJECTED: [AtomicU64; 4] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];
static INJECTING: AtomicBool = AtomicBool::new(false);

/// Holds exactly these keys down for the title (virtual-key codes); an empty
/// list lets them all go.
pub fn set_injected_keys(keys: &[u8]) {
    let mut mask = [0u64; 4];
    for &vk in keys {
        mask[usize::from(vk >> 6)] |= 1 << (vk & 63);
    }
    for (slot, bits) in INJECTED.iter().zip(mask) {
        slot.store(bits, Ordering::Release);
    }
    INJECTING.store(mask != [0; 4], Ordering::Release);
}

/// The keys held down for the title now (none unless a mod holds some).
pub fn injected_keys() -> Vec<u8> {
    if !INJECTING.load(Ordering::Acquire) {
        return Vec::new();
    }
    (0..=255u8)
        .filter(|&vk| INJECTED[usize::from(vk >> 6)].load(Ordering::Acquire) >> (vk & 63) & 1 != 0)
        .collect()
}

/// How an [`Owned`] setting is read and set; a setter says why it could not.
type Access<T> = (fn() -> T, fn(T) -> Result<(), String>);

/// A setting something else owns: the owner says how it is read and set
/// ([`Owned::provide`]); until then the menu shows it as unavailable. The
/// functions are called on the menu's thread.
pub struct Owned<T: 'static> {
    access: OnceLock<Access<T>>,
}

impl<T> Owned<T> {
    pub const fn new() -> Owned<T> {
        Owned {
            access: OnceLock::new(),
        }
    }
    /// The owner is there (once; later calls change nothing).
    pub fn provide(&self, get: fn() -> T, set: fn(T) -> Result<(), String>) {
        let _ = self.access.set((get, set));
    }
    pub fn there(&self) -> bool {
        self.access.get().is_some()
    }
    /// The value now; `None` without an owner.
    pub fn get(&self) -> Option<T> {
        self.access.get().map(|(get, _)| get())
    }
    pub fn set(&self, value: T) -> Result<(), String> {
        match self.access.get() {
            Some((_, set)) => set(value),
            None => Err("Not available in this run.".into()),
        }
    }
}

impl<T> Default for Owned<T> {
    fn default() -> Self {
        Owned::new()
    }
}

/// Tests that change these settings take turns.
/// What the runtime can do with the local player by reading and writing the
/// title's memory (`apps/victory/src/player.rs`), for the Teleport page and
/// `victory.teleport`. Set once by the runtime; without it every teleport
/// says it is not available.
pub struct PlayerHook {
    /// `Ok` when the player's position can be found now, else why not.
    pub ready: fn() -> Result<(), String>,
    /// Where the player is, in the title's world units (metres).
    pub position: fn() -> Result<[f32; 3], String>,
    /// The horizontal direction the player faces, as a unit vector (x, y).
    pub heading: fn() -> Option<[f32; 2]>,
    /// Moves the player there and keeps it there for `hold_ms` milliseconds
    /// (so that the physics and the unloaded ground do not take it back or
    /// let it fall); a line for the menu.
    pub teleport: fn(to: [f32; 3], hold_ms: u32) -> Result<String, String>,
    /// A named place (`"vice"`) the user has told the runtime about.
    pub place: fn(name: &str) -> Option<[f32; 3]>,
}

static PLAYER: OnceLock<PlayerHook> = OnceLock::new();

/// The runtime can move the player (once; later calls change nothing).
pub fn provide_player(hook: PlayerHook) {
    let _ = PLAYER.set(hook);
}

/// The player hook, when the runtime provided one.
pub fn player() -> Option<&'static PlayerHook> {
    PLAYER.get()
}

/// What the runtime can do in the title itself, through the title's own code on the title's own thread
/// (`apps/victory/src/game_actions.rs`, `CPTNTRAINER_GAME_ACTIONS=1`): wanted level, time of day, weather, the
/// title's cheats. Each answers `None` for an item that is not its own, and the menu then asks elsewhere.
pub struct GameHook {
    /// `Ok` when the item can work now, else why not.
    pub available: fn(id: &str) -> Option<Result<(), String>>,
    /// The item's value now.
    pub value: fn(id: &str) -> Option<crate::model::Value>,
    /// Does it (asks the title's thread to): a line for the menu.
    pub apply: fn(id: &str, value: crate::model::Value) -> Option<Result<Option<String>, String>>,
    /// Left/Right moved item `id`'s draft: fetch what the scroll needs
    /// (the wallet's memory scan runs here, once).
    pub wake: fn(id: &str),
}

static GAME: OnceLock<GameHook> = OnceLock::new();

/// The runtime can act in the title (once; later calls change nothing).
pub fn provide_game(hook: GameHook) {
    let _ = GAME.set(hook);
}

/// The game hook, when the runtime provided one.
pub fn game() -> Option<&'static GameHook> {
    GAME.get()
}

/// Why nothing can be done with the player.
pub const NO_PLAYER: &str =
    "Not available: this run has no way to find the player in the title's memory.";

#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

/// The frame-rate cap (`VICTORY_FPS_CAP`, the renderer's frame clock).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    /// The title's own pace (the variable unset).
    Title,
    /// None (`0`).
    Unlimited,
    /// This many frames a second at most.
    Fps(u32),
}

/// The details panel's switch (`display.details`): the big diagnostic
/// readout, while on.
pub static DETAILS_HUD: Owned<bool> = Owned::new();

/// The Trainer Perf panel's switch (`display.trainer_perf`): the
/// trainer's own cost broken down per feature, on the right, while on.
pub static TRAINER_HUD: Owned<bool> = Owned::new();

/// The frame recorder (diagnostics builds with `CPTNTRAINER_CAPTURE`): every
/// presented frame saved while on.
pub static RECORD: Owned<bool> = Owned::new();

/// The screen recorder's frames a second (`rec_fps` in the settings, 30
/// as saved; higher follows the frame generation's smoothness at the
/// encoder's cost). 0 in the atomic means "not read from the file yet".
static REC_FPS: AtomicU64 = AtomicU64::new(0);

/// The recording rate now, the file's or the default.
pub fn rec_fps() -> u32 {
    let v = REC_FPS.load(Ordering::Relaxed);
    if v != 0 {
        return v as u32;
    }
    let doc = crate::settings::Settings::load();
    let loaded = doc
        .integer("input.rec_fps")
        .map(|i| i as u32)
        .unwrap_or(30)
        .clamp(5, 120);
    REC_FPS.store(loaded as u64, Ordering::Relaxed);
    loaded
}

/// The recording rate from now on, kept for the next run.
pub fn set_rec_fps(fps: u32) {
    REC_FPS.store(fps.clamp(5, 120).max(1) as u64, Ordering::Relaxed);
    crate::settings::save_current();
}
/// The frame-rate cap: the renderer's own, which its F1 menu changes too.
pub static FPS_CAP: Owned<Cap> = Owned::new();
/// DLSS's sharpness, 0 to 1 (`VICTORY_DLSS_SHARPNESS`): there when the
/// title's upscale is DLSS.
pub static SHARPNESS: Owned<f32> = Owned::new();

/// Whether something else has the keyboard now (the renderer's F1 settings
/// menu while it is shown): the menu then reads the pads only.
static KEYBOARD_ELSEWHERE: OnceLock<fn() -> bool> = OnceLock::new();

pub fn provide_keyboard_elsewhere(taken: fn() -> bool) {
    let _ = KEYBOARD_ELSEWHERE.set(taken);
}

pub fn keyboard_elsewhere() -> bool {
    KEYBOARD_ELSEWHERE.get().is_some_and(|taken| taken())
}

/// The menu's size against its 1080-line layout.
pub static MENU_SCALE: F32 = F32::new(1.0);

/// The menu's place on the picture, in layout pixels before the scale:
/// how far down of its corner ("top") and right of it ("side") it sits.
/// NaN bits until [`menu_pos`] first reads the file.
static MENU_TOP: AtomicU32 = AtomicU32::new(f32::NAN.to_bits());
static MENU_SIDE: AtomicU32 = AtomicU32::new(f32::NAN.to_bits());

/// The saved (top, side) from `CptnTrainer-Setting.toml`'s `menu.top` /
/// `menu.side`; (0, 0) when there is no file or they do not parse.
fn menu_pos_load() -> (f32, f32) {
    let doc = crate::settings::Settings::load();
    clamp_menu_pos(
        doc.number("menu.top").unwrap_or(0.0) as f32,
        doc.number("menu.side").unwrap_or(0.0) as f32,
    )
}

/// The furthest the menu's offsets may go: negative tucks it a little
/// past the top/left edge, the maxima keep its far corner inside the
/// picture — in the 1080-line layout space, which the scale makes the
/// same proportion of the picture at every output resolution. What
/// does shrink the room is the menu's own size multiplier, and the
/// aspect for the width: a wider picture has more layout columns, a
/// bigger menu scale fewer. The menu's reference frame is the classic
/// layout's — 460 wide, about 550 tall in its usual states.
fn clamp_menu_pos(top: f32, side: f32) -> (f32, f32) {
    let (width, height) = crate::app::output_size().unwrap_or((1920, 1080));
    let aspect = width.max(1) as f32 / height.max(1) as f32;
    let scale = MENU_SCALE.get().max(0.25);
    let view_h = 1080.0 / scale;
    let view_w = view_h * aspect;
    let max_top = (view_h - 550.0 - 28.0).max(0.0).min(700.0);
    let max_side = (view_w - 460.0 - 28.0).max(0.0).min(1700.0);
    let clamp = |v: f32, hi: f32| {
        if v.is_finite() {
            v.clamp(-100.0, hi)
        } else {
            0.0
        }
    };
    (clamp(top, max_top), clamp(side, max_side))
}

fn menu_pos_ready() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let (top, side) = menu_pos_load();
        MENU_TOP.store(top.to_bits(), Ordering::Relaxed);
        MENU_SIDE.store(side.to_bits(), Ordering::Relaxed);
    });
}

/// The menu's offsets now, (top, side) in layout pixels.
pub fn menu_pos() -> (f32, f32) {
    menu_pos_ready();
    (
        f32::from_bits(MENU_TOP.load(Ordering::Relaxed)),
        f32::from_bits(MENU_SIDE.load(Ordering::Relaxed)),
    )
}

/// Moves the menu by these offsets (layout pixels, never negative) and
/// keeps them for the next run.
pub fn set_menu_pos(top: f32, side: f32) {
    menu_pos_ready();
    let (top, side) = clamp_menu_pos(top, side);
    MENU_TOP.store(top.to_bits(), Ordering::Relaxed);
    MENU_SIDE.store(side.to_bits(), Ordering::Relaxed);
    crate::settings::save_current();
}

/// The menu's look, six switches packed one per byte of a word —
/// layout, toggle widget, colour profile, banner art, opacity, density.
/// `CptnTrainer-Setting.toml`'s `ui.layout` / `ui.toggle` / `ui.palette` /
/// `ui.banner` / `ui.opacity` / `ui.density`. All-ones until read.
static UI_STYLE: AtomicU64 = AtomicU64::new(u64::MAX);

fn ui_load() -> u64 {
    let doc = crate::settings::Settings::load();
    let num = |path: &str| doc.integer(path).map(|i| i.max(0) as usize);
    let layout = num("ui.layout").unwrap_or(2).min(2);
    let toggle = num("ui.toggle").unwrap_or(1).min(1);
    let colors = num("ui.palette").unwrap_or(1).min(2);
    let banner = num("ui.banner").map(|v| if v == 1 { 0 } else { v }).unwrap_or(0).min(1);
    let density = num("ui.density").unwrap_or(0).min(1);
    let opacity = num("ui.opacity").unwrap_or(100).clamp(10, 100);
    // The New PC layout always animates now — it is the layout's look,
    // not an option. The preview pictures' size rides the top byte.
    let preview_size = num("ui.preview_size").unwrap_or(100).clamp(50, 300);
    (layout
        | toggle << 8
        | colors << 16
        | banner << 24
        | opacity << 32
        | density << 40
        | 1usize << 48
        | (preview_size / 10) << 56) as u64
}
fn ui_word() -> u64 {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| UI_STYLE.store(ui_load(), Ordering::Relaxed));
    UI_STYLE.load(Ordering::Relaxed)
}

/// The menu's look switches now: (layout, toggle, colours, banner,
/// opacity %, density) — layout (Base, New Controller, New PC) and
/// colours run 0..=2, toggle/banner 0..=1,
/// opacity 10..=100, density 0 compact / 1 comfortable.
pub fn ui_look() -> [usize; 6] {
    let w = ui_word();
    [0usize, 8, 16, 24, 32, 40].map(|s| ((w >> s) & 0xFF) as usize)
}

/// Stores a look switch without keeping it — tests only.
#[cfg(test)]
pub(crate) fn ui_test(which: usize, value: usize) {
    ui_word();
    let shift = which.min(7) * 8;
    let w = (UI_STYLE.load(Ordering::Relaxed) & !(0xFFu64 << shift)) | ((value as u64) << shift);
    UI_STYLE.store(w, Ordering::Relaxed);
}

/// Set when the visual changed: the tree's conditional items (the PC
/// animations toggle, the PC colour names) are rebuilt by the menu's
/// thread.
static TREE_STALE: AtomicBool = AtomicBool::new(false);

pub fn set_tree_stale() {
    TREE_STALE.store(true, Ordering::Relaxed);
}

pub fn take_tree_stale() -> bool {
    TREE_STALE.swap(false, Ordering::Relaxed)
}

/// Sets one look switch — 0 visual, 1 toggle, 2 colours, 3 banner,
/// 4 accent, 5 density — and keeps it for the next run.
pub fn set_ui_look(which: usize, value: usize) {
    ui_word();
    let shift = which.min(7) * 8;
    let w = (UI_STYLE.load(Ordering::Relaxed) & !(0xFFu64 << shift)) | ((value as u64) << shift);
    UI_STYLE.store(w, Ordering::Relaxed);
    crate::settings::save_current();
}

/// A transient note the game side posts for the HUD (an async action's
/// outcome, like a weapon grant that ended): shown for a few seconds.
static NOTICE: Mutex<Option<(std::time::Instant, String)>> = Mutex::new(None);

/// Shows `text` as a HUD note for a few seconds.
pub fn show_notice(text: impl Into<String>) {
    *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((std::time::Instant::now(), text.into()));
}

/// Drops the HUD note now — a grant that looked refused but ended up
/// succeeding must not leave its warning on screen.
pub fn clear_notice() {
    *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The note to show now, if it is still fresh.
pub fn notice() -> Option<String> {
    let mut slot = NOTICE.lock().unwrap_or_else(|e| e.into_inner());
    match slot.as_ref() {
        Some((at, text)) if at.elapsed() < std::time::Duration::from_secs(6) => Some(text.clone()),
        _ => {
            *slot = None;
            None
        }
    }
}

/// A screenshot of the next frame, to be saved at this path.
static SCREENSHOT: Mutex<Option<PathBuf>> = Mutex::new(None);
/// Whether presents take the screenshots asked for (the renderer says so).
static SCREENSHOTS_THERE: AtomicBool = AtomicBool::new(false);

/// Presents take the screenshots asked for from here on.
pub fn provide_screenshots() {
    SCREENSHOTS_THERE.store(true, Ordering::Release);
}

pub fn screenshots_there() -> bool {
    SCREENSHOTS_THERE.load(Ordering::Acquire)
}

/// Asks for a screenshot of the next frame ([`work`] says [`SHOT`] until a
/// present takes it).
pub fn ask_screenshot(path: PathBuf) {
    *SCREENSHOT.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    set_work(SHOT, true);
}

/// The path of the screenshot asked for, taken.
pub fn take_screenshot() -> Option<PathBuf> {
    let mut asked = SCREENSHOT.lock().unwrap_or_else(|e| e.into_inner());
    set_work(SHOT, false);
    asked.take()
}

/// The folder screenshots go to: `CPTNTRAINER_SCREENSHOTS`, else `screenshots`
/// in the trainer's own folder.
pub fn screenshot_folder() -> PathBuf {
    if let Some(dir) = std::env::var_os("CPTNTRAINER_SCREENSHOTS") {
        return PathBuf::from(dir);
    }
    crate::settings::dir().join("screenshots")
}

/// Whether this run can take the trainer back out: only the injected DLL
/// can (the standalone runtime has nothing to remove); it provides this.
static UNINJECT_THERE: AtomicBool = AtomicBool::new(false);
/// The Settings item's ask, for the injected build's own thread.
static UNINJECT_ASKED: AtomicBool = AtomicBool::new(false);

/// This run is an injected DLL that can unload itself.
pub fn provide_uninject() {
    UNINJECT_THERE.store(true, Ordering::Release);
}

pub fn uninject_there() -> bool {
    UNINJECT_THERE.load(Ordering::Acquire)
}

/// Asks for the trainer's injection to be removed (the overlay's loop
/// sees it at its next tick and restores everything before the DLL goes).
pub fn ask_uninject() {
    UNINJECT_ASKED.store(true, Ordering::Release);
}

pub fn uninject_asked() -> bool {
    UNINJECT_ASKED.load(Ordering::Acquire)
}

/// The title's clock: what its `QueryPerformanceCounter` reads, at a rate
/// against the host's. Continuous: a change of rate starts from the value
/// read at that moment, so the title's time never jumps or goes back.
pub mod clock {
    use super::*;

    /// A sequence lock over (host count, title count, rate) at the last
    /// change: odd while being written.
    static SEQ: AtomicU64 = AtomicU64::new(0);
    static HOST_AT: AtomicU64 = AtomicU64::new(0);
    static TITLE_AT: AtomicU64 = AtomicU64::new(0);
    static RATE: AtomicU64 = AtomicU64::new(0x3FF0_0000_0000_0000); // 1.0
    /// Whether the rate was ever changed: until then the host's count is
    /// passed through untouched.
    static CHANGED: AtomicBool = AtomicBool::new(false);
    static WRITER: Mutex<()> = Mutex::new(());

    fn read() -> (i64, i64, f64) {
        loop {
            let s = SEQ.load(Ordering::Acquire);
            if s & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let v = (
                HOST_AT.load(Ordering::Acquire) as i64,
                TITLE_AT.load(Ordering::Acquire) as i64,
                f64::from_bits(RATE.load(Ordering::Acquire)),
            );
            if SEQ.load(Ordering::Acquire) == s {
                return v;
            }
        }
    }

    /// The title's count for host count `host`.
    pub fn title(host: i64) -> i64 {
        if !CHANGED.load(Ordering::Relaxed) {
            return host;
        }
        let (host_at, title_at, rate) = read();
        title_at + ((host - host_at) as f64 * rate) as i64
    }

    /// The rate now.
    pub fn rate() -> f64 {
        read().2
    }

    /// Sets the rate (clamped to 0.05 to 4), at host count `host`.
    pub fn set_rate(rate: f64, host: i64) {
        let _one = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        let rate = if rate.is_finite() {
            rate.clamp(0.05, 4.0)
        } else {
            1.0
        };
        let now = title(host);
        SEQ.fetch_add(1, Ordering::AcqRel);
        HOST_AT.store(host as u64, Ordering::Release);
        TITLE_AT.store(now as u64, Ordering::Release);
        RATE.store(rate.to_bits(), Ordering::Release);
        SEQ.fetch_add(1, Ordering::AcqRel);
        CHANGED.store(true, Ordering::Release);
    }

    /// Whether the title's clock is ours (the runtime put it in).
    pub static HOOKED: AtomicBool = AtomicBool::new(false);

    /// The host's count now.
    #[cfg(windows)]
    pub fn host_now() -> i64 {
        let mut count = 0i64;
        // SAFETY: a valid out pointer.
        unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut count) };
        count
    }

    /// The host's count now: nanoseconds since the first look.
    #[cfg(not(windows))]
    pub fn host_now() -> i64 {
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_nanos() as i64
    }

    #[cfg(test)]
    pub(crate) fn reset() {
        SEQ.store(0, Ordering::SeqCst);
        CHANGED.store(false, Ordering::SeqCst);
        RATE.store(1f64.to_bits(), Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_passes_through_then_scales_without_jumps() {
        let _one = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clock::reset();
        assert_eq!(clock::title(1000), 1000);
        clock::set_rate(0.5, 1000);
        assert_eq!(clock::title(1000), 1000);
        assert_eq!(clock::title(3000), 2000);
        clock::set_rate(2.0, 3000);
        assert_eq!(clock::title(3000), 2000);
        assert_eq!(clock::title(3500), 3000);
        clock::set_rate(1.0, 4000);
        assert_eq!(clock::title(4000), 4000);
        assert_eq!(clock::title(5000), 5000);
        assert_eq!(clock::rate(), 1.0);
        clock::set_rate(100.0, 5000);
        assert_eq!(clock::rate(), 4.0);
        clock::reset();
    }

    #[test]
    fn owned_settings_are_unavailable_until_provided_and_keep_their_first_owner() {
        static VALUE: AtomicU32 = AtomicU32::new(7);
        let s: Owned<u32> = Owned::new();
        assert!(!s.there() && s.get().is_none() && s.set(1).is_err());
        s.provide(
            || VALUE.load(Ordering::Relaxed),
            |v| {
                if v > 100 {
                    return Err("too much".into());
                }
                VALUE.store(v, Ordering::Relaxed);
                Ok(())
            },
        );
        s.provide(|| 0, |_| Ok(()));
        assert!(s.there());
        assert_eq!(s.get(), Some(7));
        assert_eq!(s.set(9), Ok(()));
        assert_eq!(s.get(), Some(9));
        assert_eq!(s.set(101), Err("too much".into()));
    }

    #[test]
    fn a_screenshot_asked_for_is_work_until_taken() {
        let _one = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(work() & SHOT, 0);
        assert!(take_screenshot().is_none());
        ask_screenshot(PathBuf::from("a.png"));
        assert_eq!(work() & SHOT, SHOT);
        assert_eq!(take_screenshot(), Some(PathBuf::from("a.png")));
        assert_eq!(work() & SHOT, 0);
        assert!(take_screenshot().is_none());
    }

    #[test]
    fn injected_keys_are_held_until_released() {
        let _one = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(injected_keys().is_empty());
        set_injected_keys(&[b'W', 0x20, 0xA0, b'W']);
        assert_eq!(injected_keys(), [0x20, b'W', 0xA0]);
        set_injected_keys(b"D");
        assert_eq!(injected_keys(), [b'D']);
        set_injected_keys(&[]);
        assert!(injected_keys().is_empty());
    }

    #[test]
    fn work_bits_are_set_and_cleared_apart() {
        let _one = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_work(DRAW, true);
        ask_screenshot(PathBuf::from("b.png"));
        assert_eq!(work(), DRAW | SHOT);
        set_work(DRAW, false);
        assert_eq!(work(), SHOT);
        take_screenshot();
        assert_eq!(work(), 0);
    }
}

/// The New PC layout's index among the `menu.visual` choices.
pub const LAYOUT_PC: usize = 2;

/// Whether the menu's text entry is taking typed keys: the input hooks
/// keep the letters from the title then (no walking while typing).
static TYPING: AtomicBool = AtomicBool::new(false);

pub fn set_typing(on: bool) {
    TYPING.store(on, Ordering::Relaxed);
}

pub fn typing() -> bool {
    TYPING.load(Ordering::Relaxed) || crate::emotewheel::locker_open()
}

/// The New PC layout animates (toggles, hovers, page fades): always —
/// the motion is part of the layout, no longer an option.
pub fn pc_anims() -> bool {
    true
}

/// The menu pictures' size in percent (50-300, 100 natural). The byte
/// keeps the percent in tens (5-30) — the range does not fit a byte
/// raw; the settings file holds the true percent.
pub fn preview_size() -> f32 {
    (((ui_word() >> 56) & 0xFF) as f32 * 10.0 / 100.0).clamp(0.5, 3.0)
}

/// Whether the New PC layout is the one picked.
pub fn pc_layout() -> bool {
    ui_look()[0] == LAYOUT_PC
}

/// Whether the New PC menu is open — the mouse belongs to the menu
/// then, and the input hooks keep it from the title.
pub fn pc_open() -> bool {
    work() & DRAW != 0 && pc_layout()
}

/// The editor's mouse pointer, set free to click in the library.
static EDITOR_CURSOR: AtomicBool = AtomicBool::new(false);

pub fn set_editor_cursor(free: bool) {
    EDITOR_CURSOR.store(free, Ordering::Relaxed);
}

/// Whether the editor's pointer is free right now (never under the menu).
pub fn editor_cursor() -> bool {
    EDITOR_CURSOR.load(Ordering::Relaxed)
        && crate::spooner::editor_on()
        && work() & DRAW == 0
}

/// Whether the mouse is the trainer's: the New PC menu is open, the
/// editor's pointer is free, or the Emote Wheel is open.
pub fn mouse_ours() -> bool {
    pc_open()
        || editor_cursor()
        || crate::emotewheel::wheel_open()
        || crate::emotewheel::locker_open()
}

/// Whether the low-level mouse hook must run: the mouse is the trainer's,
/// or the editor is on. The editor needs it while the right button holds
/// the camera too: the press was kept from the title, so the key state
/// never shows it down, and only the hook's view tells a hold from a tap.
/// It swallows nothing then; `mouse_ours` alone decides that.
pub fn mouse_hook_wanted() -> bool {
    mouse_ours() || (crate::spooner::editor_on() && work() & DRAW == 0)
}

/// The keyboard is read as ZQSD when the menu's language is French.
pub fn zqsd() -> bool {
    matches!(crate::lang::current(), crate::lang::Lang::Fr)
}

/// The flight keys: forward, back, left, right.
pub fn move_keys() -> [u8; 4] {
    if zqsd() {
        [b'Z', b'S', b'Q', b'D']
    } else {
        [b'W', b'S', b'A', b'D']
    }
}

/// Nothing packed: no place known.
const NO_POINT: u64 = u64::MAX;

fn pack(at: Option<(i32, i32)>) -> u64 {
    at.map_or(NO_POINT, |(x, y)| {
        (u64::from(x as u32) << 32) | u64::from(y as u32)
    })
}

fn unpack(v: u64) -> Option<(i32, i32)> {
    (v != NO_POINT).then(|| ((v >> 32) as u32 as i32, v as u32 as i32))
}

/// The menu's top-left corner on the screen, told by the overlay at
/// each present (none while hidden): the mouse's menu coordinates are
/// the cursor's screen place less this.
static MENU_AT: AtomicU64 = AtomicU64::new(NO_POINT);

pub fn set_menu_at(at: Option<(i32, i32)>) {
    MENU_AT.store(pack(at), Ordering::Relaxed);
}

pub fn menu_at() -> Option<(i32, i32)> {
    unpack(MENU_AT.load(Ordering::Relaxed))
}

/// The title window's screen rectangle, told by the overlay at each
/// frame (none unknown): the low-level mouse hook keeps only what lands
/// inside it — the rest of the desktop answers the mouse as ever.
static GAME_RECT_HI: AtomicU64 = AtomicU64::new(NO_POINT);
static GAME_RECT_LO: AtomicU64 = AtomicU64::new(NO_POINT);

pub fn set_game_rect(rect: Option<(i32, i32, i32, i32)>) {
    match rect {
        Some((x0, y0, x1, y1)) => {
            GAME_RECT_LO.store(pack(Some((x1, y1))), Ordering::Relaxed);
            GAME_RECT_HI.store(pack(Some((x0, y0))), Ordering::Relaxed);
        }
        None => {
            GAME_RECT_HI.store(NO_POINT, Ordering::Relaxed);
            GAME_RECT_LO.store(NO_POINT, Ordering::Relaxed);
        }
    }
}

/// Whether the screen point lies inside the title's window; none when
/// the rectangle is unknown (nothing is kept then).
pub fn in_game_rect(x: i32, y: i32) -> Option<bool> {
    match (
        unpack(GAME_RECT_HI.load(Ordering::Relaxed)),
        unpack(GAME_RECT_LO.load(Ordering::Relaxed)),
    ) {
        (Some((x0, y0)), Some((x1, y1))) => Some(x >= x0 && x < x1 && y >= y0 && y < y1),
        _ => None,
    }
}

/// The title window's screen rectangle now (none unknown), corners
/// (x0, y0, x1, y1) — the recorder captures exactly this.
pub fn game_rect() -> Option<(i32, i32, i32, i32)> {
    match (
        unpack(GAME_RECT_HI.load(Ordering::Relaxed)),
        unpack(GAME_RECT_LO.load(Ordering::Relaxed)),
    ) {
        (Some((x0, y0)), Some((x1, y1))) => Some((x0, y0, x1, y1)),
        _ => None,
    }
}

/// Whether the mouse point truly lands on the title right now — the
/// low-level mouse hook's z-order verdict: false while a foreign window
/// covers it. Hover is fine either way, but a click for another window
/// must not also click the menu.
static TITLE_UNDER_MOUSE: AtomicU8 = AtomicU8::new(1);

pub fn set_title_under_mouse(yes: bool) {
    TITLE_UNDER_MOUSE.store(u8::from(yes), Ordering::Relaxed);
}

pub fn title_under_mouse() -> bool {
    TITLE_UNDER_MOUSE.load(Ordering::Relaxed) != 0
}

/// The mouse in menu pixels while it is over the New PC menu (none
/// elsewhere): the overlay draws the pointer there, the painter lights
/// what it hovers.
static CURSOR: AtomicU64 = AtomicU64::new(NO_POINT);

pub fn set_cursor(at: Option<(i32, i32)>) {
    CURSOR.store(pack(at), Ordering::Relaxed);
}

pub fn cursor() -> Option<(i32, i32)> {
    unpack(CURSOR.load(Ordering::Relaxed))
}

/// The mouse buttons as the low-level mouse hook saw them (bit 0 the
/// left, bit 1 the right, bit 2 the middle, bits 3 and 4 X1/X2), bit 7
/// set while the hook runs: a press the hook keeps from the title never
/// reaches `GetAsyncKeyState`.
static LL_BUTTONS: AtomicU8 = AtomicU8::new(0);

pub fn set_ll_button(bit: u8, down: bool) {
    let mask = 1u8 << bit;
    if down {
        LL_BUTTONS.fetch_or(mask | 0x80, Ordering::Relaxed);
    } else {
        LL_BUTTONS.fetch_and(!mask, Ordering::Relaxed);
        LL_BUTTONS.fetch_or(0x80, Ordering::Relaxed);
    }
}

/// The hook's view of button `bit`; none while no hook runs.
pub fn ll_button(bit: u8) -> Option<bool> {
    let v = LL_BUTTONS.load(Ordering::Relaxed);
    (v & 0x80 != 0).then_some(v & (1 << bit) != 0)
}

/// The hook stopped: its view is gone.
pub fn ll_gone() {
    LL_BUTTONS.store(0, Ordering::Relaxed);
}

/// The keyboard as the low-level keyboard hook saw it: every key's
/// physical state, the presses it swallows included. The hook sits
/// upstream of the key state — a press it keeps from the title never
/// reaches `GetAsyncKeyState` either, so without this view the menu
/// would be blind to the very keys it keeps for itself.
static LL_KEYS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub fn set_ll_key(vk: u8, down: bool) {
    let (word, bit) = (usize::from(vk >> 6), 1u64 << (vk & 63));
    if down {
        LL_KEYS[word].fetch_or(bit, Ordering::Relaxed);
    } else {
        LL_KEYS[word].fetch_and(!bit, Ordering::Relaxed);
    }
}

/// Whether the keyboard hook last saw `vk` go down.
pub fn ll_key(vk: u8) -> bool {
    let one = |k: u8| LL_KEYS[usize::from(k >> 6)].load(Ordering::Relaxed) & (1u64 << (k & 63)) != 0;
    // The hook sees the left and right modifiers (0xA0..=0xA5), never the
    // generic Shift, Ctrl and Alt: a query for the generic key asks for
    // either side. Without this a swallowed Ctrl was invisible to every
    // `key_is_down(0x11)`, and Ctrl+Z never read as a chord.
    match vk {
        0x10 => one(0x10) || one(0xA0) || one(0xA1),
        0x11 => one(0x11) || one(0xA2) || one(0xA3),
        0x12 => one(0x12) || one(0xA4) || one(0xA5),
        _ => one(vk),
    }
}

/// The hook's view forgotten — re-armed or gone, it starts over.
pub fn clear_ll_keys() {
    for word in &LL_KEYS {
        word.store(0, Ordering::Relaxed);
    }
}

/// The wheel turned while the New PC menu was open, in notches'
/// 120ths — gathered by the raw input hook, taken by the menu thread.
static WHEEL: AtomicI32 = AtomicI32::new(0);

pub fn add_wheel(delta: i32) {
    WHEEL.fetch_add(delta, Ordering::Relaxed);
}

/// The wheel's whole notches since the last take (up positive); the
/// remainder of a part-notch stays for the next.
pub fn take_wheel() -> i32 {
    let total = WHEEL.load(Ordering::Relaxed);
    let notches = total / 120;
    if notches != 0 {
        WHEEL.fetch_sub(notches * 120, Ordering::Relaxed);
    }
    notches
}

/// How the pad is read: 0 is XInput ("Xbox Controller", the default),
/// 1 is Windows.Gaming.Input ("DualSens Controller") — the modern API
/// that sees the pads XInput cannot: a DualSense, a DualShock 4, a
/// Switch Pro. The choice is exclusive and live.
static PAD_BACKEND: AtomicU8 = AtomicU8::new(0);

/// The pad backend choice: 0 XInput, 1 Windows.Gaming.Input.
pub fn pad_backend() -> usize {
    PAD_BACKEND.load(Ordering::Relaxed) as usize
}

/// Switches the pad backend (the Settings choice; the caller saves):
/// 0 automatic (both backends merged), 1 XInput only, 2 WinRT only.
pub fn set_pad_backend(i: usize) {
    PAD_BACKEND.store(i.min(2) as u8, Ordering::Relaxed);
}
