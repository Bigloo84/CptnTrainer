// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The menu's thread and frame loop: reads the keyboard and pads, drives the menu model,
//! builds the draw lists (menu, HUDs, the Emote Wheel, mods) for the painter, and handles what
//! works with the menu closed (preset chords, the trainer and HUD switches).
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

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

use crate::actions::Player;
use crate::font::FontSource;
use crate::input::{Held, Keys};
use crate::knobs;
use crate::model::{Backend, Input, Menu, Value, View};
use crate::paint::{Fonts, Layers, paint};
use crate::tree::{CptnTrainer, MODS, pages_with_mods};

/// Rows shown at once.
pub const VISIBLE: usize = 11;

/// Maps the three closed-menu preset chords. Requiring exactly one number
/// avoids choosing a preset when a second number key is held accidentally.
fn preset_for_chord(f6: bool, digits: [bool; 3]) -> Option<&'static str> {
    if !f6 || digits.into_iter().filter(|down| *down).count() != 1 {
        return None;
    }
    match digits {
        [true, false, false] => Some("preset.drive"),
        [false, true, false] => Some("preset.chaos"),
        [false, false, true] => Some("preset.calm"),
        _ => None,
    }
}

/// Whether the menu is on: unless `CPTNTRAINER_MENU=0`.
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var_os("CPTNTRAINER_MENU").is_none_or(|v| v != "0") && trainer_env()
    })
}

/// `CPTNTRAINER_TRAINER` as the environment gives it, read live each time:
/// on unless set to `0`, `OFF`, `false` or `no` (any case). Reading it
/// per call is cheap and keeps the check honest.
fn trainer_env() -> bool {
    std::env::var_os("CPTNTRAINER_TRAINER").is_none_or(|v| {
        !matches!(
            v.to_string_lossy().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        )
    })
}

/// The Settings page's own switch for this run (the env var cannot
/// change under a running process; this can).
static TRAINER_ON: AtomicBool = AtomicBool::new(true);

/// Whether the trainer's cheats may run this instant: `CPTNTRAINER_TRAINER`
/// allows it and the Settings switch is on. The menu itself stays
/// reachable either way, so the switch can be flipped back.
pub fn trainer_enabled() -> bool {
    trainer_env() && TRAINER_ON.load(Ordering::Relaxed)
}

/// Flips the Settings switch (`settings.trainer`).
pub fn set_trainer(on: bool) {
    TRAINER_ON.store(on, Ordering::Relaxed);
}

/// Whether the menu starts open on its first page: `CPTNTRAINER_MENU_OPEN=1`
/// (a test that cannot press the toggle keys sees it, and what it keeps from the title,
/// from the first present).
fn opens_at_start(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|v| v == "1")
}

/// The height of the picture presented, for the menu's scale.
static HEIGHT: AtomicU32 = AtomicU32::new(1080);
/// The details panel's switch (`display.details`).
static DETAILS_HUD_ON: AtomicBool = AtomicBool::new(false);
static TRAINER_HUD_ON: AtomicBool = AtomicBool::new(false);
/// The presented picture's size in pixels (w << 32 | h), told by the
/// presenter each tick — the details panel's output resolution.
static OUTPUT: AtomicU64 = AtomicU64::new(0);

/// The presented picture's size, for the details panel's output line.
pub fn set_output(width: u32, height: u32) {
    if width != 0 && height != 0 {
        OUTPUT.store(
            (u64::from(width) << 32) | u64::from(height),
            Ordering::Relaxed,
        );
    }
}

/// The presented picture's size last told to [`set_output`].
pub(crate) fn output_size() -> Option<(u32, u32)> {
    let packed = OUTPUT.load(Ordering::Relaxed);
    (packed != 0).then(|| ((packed >> 32) as u32, packed as u32))
}

/// The newest picture of the menu and its number.
static PAINTED: Mutex<(u64, Option<Arc<Layers>>)> = Mutex::new((0, None));

/// Whether the menu is open.
pub fn is_open() -> bool {
    knobs::work() & knobs::DRAW != 0
}

/// What a present draws.
pub struct Frame {
    /// Changes whenever the picture does.
    pub version: u64,
    pub layers: Arc<Layers>,
    /// Where its top-left corner goes on the picture, for an overlay that
    /// has its own place (the Lua mods'); `None`: the menu's corner.
    pub origin: Option<(i32, i32)>,
}

/// The height of the picture presented: the menu is painted for it. Told
/// when the presenter is made or its size changes, and by [`frame`].
pub fn set_height(height: u32) {
    if HEIGHT.load(Ordering::Relaxed) != height {
        HEIGHT.store(height, Ordering::Relaxed);
    }
}

/// The menu's picture while it is open, for a present of a picture
/// `height` lines high. A present asks [`knobs::work`] first and comes here
/// only when that says [`knobs::DRAW`].
pub fn frame(height: u32) -> Option<Frame> {
    set_height(height);
    if !is_open() {
        return None;
    }
    let painted = PAINTED.lock().unwrap_or_else(|e| e.into_inner());
    let layers = painted.1.clone()?;
    Some(Frame {
        version: painted.0,
        layers,
        origin: None,
    })
}

/// Set by [`shutdown`]: the menu's and the panel's loops see it at their
/// next tick and return — the injected build's way out.
static QUIT: AtomicBool = AtomicBool::new(false);

/// The threads [`start`] made, kept so [`shutdown`] can wait on them.
static THREADS: Mutex<Vec<std::thread::JoinHandle<()>>> = Mutex::new(Vec::new());

/// Whether the shutdown was asked for (the game actions' thread reads it
/// too, to stop queueing work).
pub(crate) fn quit_requested() -> bool {
    QUIT.load(Ordering::Relaxed)
}

/// Stops the menu's and the HUD threads and waits for them: the
/// injected build calls it before it restores the title and unloads.
/// The game actions' side is [`crate::game::shutdown`]'s.
pub fn shutdown() {
    QUIT.store(true, Ordering::Relaxed);
    let threads = std::mem::take(&mut *THREADS.lock().unwrap_or_else(|e| e.into_inner()));
    for thread in threads {
        let _ = thread.join();
    }
}

/// The height of the picture presented last told to [`set_height`].
pub(crate) fn height() -> u32 {
    HEIGHT.load(Ordering::Relaxed)
}

/// The scale for a picture `height` lines high.
pub fn scale_for(height: u32) -> f32 {
    (height.max(1) as f32 / 1080.0 * knobs::MENU_SCALE.get()).max(0.25)
}

/// Starts the game side alone (once): the module watch, the sites and
/// the frame hook, the actions — everything invisible, none of it an
/// overlay or an interface. The dormant trainer starts this at the
/// process's birth and nothing else: the windows, the input hooks and
/// the menu's own threads wait for the world. [`start`] calls it too,
/// so either order is safe.
#[cfg(windows)]
pub fn game_side_start() {
    static GAME_ONCE: Once = Once::new();
    GAME_ONCE.call_once(crate::game::start);
}

/// Whether the player ped was seen — the world reached. The dormant
/// overlay's wake signal. Always true off Windows: there is no game to
/// wait for in a test.
pub fn world_reached() -> bool {
    #[cfg(windows)]
    {
        crate::game::world_reached()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// The player's request to wake the cheats (in game).
pub fn request_activation() {
    #[cfg(windows)]
    crate::game::request_activation();
}

/// Whether the cheats still wait for that request.
pub fn waiting_activation() -> bool {
    #[cfg(windows)]
    {
        crate::game::waiting_activation()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Whether the game side's boot conclusively failed — the wake of last
/// resort, so a broken build still gets an openable (greyed) menu
/// instead of a trainer that never answers. Never true off Windows.
pub fn game_side_failed() -> bool {
    #[cfg(windows)]
    {
        crate::game::boot_failed()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Starts the menu's thread (once; nothing when disabled or off Windows).
/// The presenter calls it when it is made.
pub fn start() {
    static STARTED: Once = Once::new();
    if !enabled() {
        return;
    }
    STARTED.call_once(|| {
        knobs::DETAILS_HUD.provide(
            || DETAILS_HUD_ON.load(Ordering::Relaxed),
            |on| {
                DETAILS_HUD_ON.store(on, Ordering::Relaxed);
                Ok(())
            },
        );
        knobs::TRAINER_HUD.provide(
            || TRAINER_HUD_ON.load(Ordering::Relaxed),
            |on| {
                TRAINER_HUD_ON.store(on, Ordering::Relaxed);
                Ok(())
            },
        );
        // The saved settings (`CptnTrainer-Setting.toml`): the panels and
        // the log toggle back on as they were left; the menu's position
        // loads on its first read.
        let saved = crate::settings::Settings::load();
        let num = |path: &str, default: usize| {
            saved
                .integer(path)
                .map(|i| i.max(0) as usize)
                .unwrap_or(default)
        };
        let _ = knobs::DETAILS_HUD.set(saved.boolean("menu.details_panel"));
        let _ = knobs::TRAINER_HUD.set(saved.boolean("menu.trainer_perf"));
        // Presence is on out of the box; only the user's own off is
        // remembered — a key never written is not a refusal.
        crate::discord::set_on(
            saved.boolean("menu.discord") || saved.get("menu.discord").is_none(),
        );
        if let Some(scale) = saved.number("menu.scale") {
            knobs::MENU_SCALE.set((scale as f32).clamp(0.6, 1.6));
        }
        #[cfg(windows)]
        {
            crate::game::set_speedo_mode(saved.index_or_flag("speedo.mode"));
            crate::game::set_speedo_style(num("speedo.style", 1));
            crate::game::set_speedo_colour(num("speedo.colour", 0));
            crate::game::set_speedo_text_colour(num("speedo.text_colour", 5));
            crate::game::set_speedo_units(num("speedo.units", 0));
            crate::game::set_speedo_refresh(num("speedo.refresh", 2));
        }
        #[cfg(windows)]
        // esp.mode is session-only (the owner's rule, 2026-12-15):
        // never restored — the range still is, it harms nothing.
        crate::game::set_esp(0, num("esp.range", 1));
        {
            // Only the black bars off-switch persists across sessions;
            // the other cheats always start off.
            let mut on = [false; 6];
            on[5] = saved.boolean("kept.no_bars");
            crate::game::set_kept_toggles(on);
            crate::game::restore_pos_slots(&saved);
            crate::game::restore_extras(&saved);
            // The player's own pins mirror into memory; the game's
            // restore applies them once the world is there.
            crate::pins::load(&saved);
            // What the last session died right after stays off.
            if let Some(culprit) = crate::crashguard::boot() {
                crate::game::log(&format!("crash guard: the last session ended right after {culprit}: quarantined"));
            }
            crate::game::drop_quarantined();
        }
        // Logs default on; only an explicit false turns them off — a
        // missing key is a new install, and that logs.
        crate::settings::set_logs(
            saved.get("input.logs").map_or(true, |_| saved.boolean("input.logs")),
        );
        crate::knobs::set_pad_backend(num("input.pad", 0));
        #[cfg(windows)]
        {
            game_side_start();
            for spawned in [
                std::thread::Builder::new()
                    .name("CptnTrainer-menu".into())
                    .spawn(run),
                std::thread::Builder::new()
                    .name("CptnTrainer-fps-hud".into())
                    .spawn(hud),
                std::thread::Builder::new()
                    .name("CptnTrainer-pad-scan".into())
                    .spawn(crate::poll::wgi::scanner),
            ] {
                if let Ok(thread) = spawned {
                    THREADS
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(thread);
                }
            }
        }
    });
}

/// The system's RAM in use and installed, GB (0, 0 when unreadable).
#[cfg(windows)]
fn system_ram_gb() -> (f64, f64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a valid struct of its declared size.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 || m.ullTotalPhys == 0 {
        return (0.0, 0.0);
    }
    (
        (m.ullTotalPhys - m.ullAvailPhys) as f64 / 1e9,
        m.ullTotalPhys as f64 / 1e9,
    )
}

/// One value of the game's own saved settings
/// (`%LOCALAPPDATA%\victory\victory-settings.txt`, `KEY=VALUE` lines,
/// `#` comments, an empty value unset) — re-read on every call: the
/// file is small and the panel asks twice a second, so a change the
/// F1 menu just wrote shows at once. The process's own environment
/// wins when it carries the key (what the engine was launched with).
#[cfg(windows)]
fn game_setting(key: &str) -> Option<String> {
    if let Ok(v) = std::env::var(key) {
        let v = v.trim().to_owned();
        if !v.is_empty() {
            return Some(v);
        }
    }
    let path = crate::settings::dir()
        .parent()
        .map(|d| d.join("victory").join("victory-settings.txt"))?;
    let text = std::fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            let v = v.trim();
            if !v.is_empty() {
                return Some(v.to_owned());
            }
        }
    }
    None
}

/// The processor's share of the system's time, 0 to 100 (from the last
/// sample; the first is 0).
#[cfg(windows)]
fn cpu_percent() -> f32 {
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let mut idle = std::mem::MaybeUninit::<windows_sys::Win32::Foundation::FILETIME>::uninit();
    let mut kern = std::mem::MaybeUninit::<windows_sys::Win32::Foundation::FILETIME>::uninit();
    let mut user = std::mem::MaybeUninit::<windows_sys::Win32::Foundation::FILETIME>::uninit();
    // SAFETY: three out-pointers to FILETIMEs.
    if unsafe { GetSystemTimes(idle.as_mut_ptr(), kern.as_mut_ptr(), user.as_mut_ptr()) } == 0 {
        return 0.0;
    }
    let t = |ft: std::mem::MaybeUninit<windows_sys::Win32::Foundation::FILETIME>| -> u64 {
        let ft = unsafe { ft.assume_init() };
        (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
    };
    let (idle, kern, user) = (t(idle), t(kern), t(user));
    static LAST: std::sync::Mutex<Option<(u64, u64, u64)>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let busy = kern + user - idle;
    let total = kern + user;
    let pct = match *last {
        Some((_, pb, pt)) if total > pt => {
            let d_busy = busy - pb;
            let d_total = total - pt;
            if d_total > 0 {
                (d_busy as f64 / d_total as f64 * 100.0) as f32
            } else {
                0.0
            }
        }
        _ => 0.0,
    };
    *last = Some((idle, busy, total));
    pct
}

/// A labelled row of the details panel: the name dim at `x`, the value
/// bright at `vx` — the columns the panel measured.
#[cfg(windows)]
fn row(cmds: &mut Vec<crate::overlay::Cmd>, x: f32, y: f32, vx: f32, label: &str, value: &str) {
    use crate::overlay::Cmd;
    cmds.push(Cmd::Text {
        x,
        y,
        text: label.into(),
        size: 14.0,
        colour: [150, 145, 165, 255],
    });
    cmds.push(Cmd::Text {
        x: vx,
        y,
        text: value.into(),
        size: 14.0,
        colour: [238, 230, 244, 255],
    });
}

/// A separator between the details panel's sections: a thin orange line.
#[cfg(windows)]
fn separator(cmds: &mut Vec<crate::overlay::Cmd>, x: f32, y: f32, w: f32) {
    cmds.push(crate::overlay::Cmd::Rect {
        x,
        y,
        w,
        h: 1.0,
        colour: [255, 140, 40, 160],
    });
}

/// The HUD thread: it publishes the boot note, notices, noclip hints,
/// speedometer, ESP and the optional details readout through [`crate::overlay`].
#[cfg(windows)]
fn hud() {
    use crate::overlay::{Cmd, publish};
    use crate::probe;
    // The boot note: once per launch, a dozen seconds — how to open the
    // trainer, in plain white at the top left.
    let mut boot_until = Some(Instant::now() + Duration::from_secs(17));
    let mut last = Instant::now();
    let mut was_on = false;
    let mut was_details = false;
    let mut was_perf = false;
    let mut smooth_speed: Option<f32> = None;
    let mut smooth_rpm: Option<f32> = None;
    let mut needle_fill = 0.0_f32;
    let mut rpm_needle_fill = 0.0_f32;
    let mut shown_gear: Option<i32> = None;
    let mut gear_shift: Option<(i32, i32, Instant)> = None;
    let mut retained_speedo: Option<crate::game::Speedo> = None;
    let mut speedo_alpha = 0.0_f32;
    let mut details_cmds: Vec<Cmd> = Vec::new();
    let mut details_built: Option<Instant> = None;
    let mut perf_cmds: Vec<Cmd> = Vec::new();
    let mut perf_built: Option<Instant> = None;
    let mut process_cost = Duration::ZERO;
    let animation_start = Instant::now();
    loop {
        if quit_requested() {
            return;
        }
        // Keep the dashboard animation at its configured cadence while it
        // is visible; the game sample itself is refreshed by the game loop.
        let speedo = crate::game::speedo();
        let esp = crate::game::esp_marks();
        let speedo_frame = Duration::from_millis(match crate::game::speedo_refresh() {
            0 => 100,
            1 => 50,
            3 => 22,
            4 => 16,
            _ => 33,
        });
        let editing = crate::spooner::editor_on();
        let emote_hud = crate::emotewheel::any_overlay_active();
        let frame = if speedo.is_some() || speedo_alpha > 0.01 {
            speedo_frame
        } else if editing || crate::race::active() || emote_hud || crate::emotewheel::wheel_enabled() {
            Duration::from_millis(33)
        } else if !esp.is_empty() {
            Duration::from_millis(50)
        } else {
            Duration::from_millis(500)
        };
        // Painting and upload time count toward the selected period: subtracting
        // the previous iteration's work keeps 30 Hz near 30 Hz instead of
        // silently turning 33 ms of sleep plus rasterisation into a lower rate.
        std::thread::sleep(frame.saturating_sub(process_cost));
        let process_start = Instant::now();
        let now = process_start;
        let dt = now.duration_since(last).as_secs_f32().max(0.001);
        if let Some(current) = speedo {
            retained_speedo = Some(current);
        }
        let alpha_target = if speedo.is_some() { 1.0 } else { 0.0 };
        let alpha_blend = 1.0 - (-dt * 8.0).exp();
        speedo_alpha += (alpha_target - speedo_alpha) * alpha_blend;
        let active_speedo = speedo.or_else(|| {
            (speedo_alpha > 0.01).then_some(retained_speedo).flatten()
        });
        let gear_animation = active_speedo.and_then(|s| s.gear).and_then(|gear| {
            if let Some(previous) = shown_gear
                && previous != gear
            {
                gear_shift = Some((previous, gear, now));
            }
            shown_gear = Some(gear);
            gear_shift.and_then(|(from, to, start)| {
                let p = (now.duration_since(start).as_secs_f32() / 0.42).clamp(0.0, 1.0);
                let direction = match (gear_wheel_index(from), gear_wheel_index(to)) {
                    (Some(a), Some(b)) if b < a => -1.0,
                    _ => 1.0,
                };
                (p < 1.0).then(|| (speedo_gear_text(from), speedo_gear_text(to), p, direction))
            })
        });
        if active_speedo.is_none() {
            smooth_speed = None;
            smooth_rpm = None;
        }
        let speedo_draw = active_speedo.map(|speedo| {
            if speedo.rpm.is_none() {
                smooth_rpm = None;
                rpm_needle_fill = 0.0;
            }
            let current = smooth_speed.get_or_insert(speedo.kmh);
            // Exponential smoothing removes native sampling steps without
            // making the needle feel disconnected from the accelerator.
            let blend = 1.0 - (-dt * 16.0).exp();
            *current += (speedo.kmh - *current) * blend;
            let rpm_blend = 1.0 - (-dt * 48.0).exp();
            let rpm = speedo.rpm.map(|target| {
                let rpm = smooth_rpm.get_or_insert(target);
                *rpm += (target - *rpm) * rpm_blend;
                *rpm
            });
            (speedo, *current, rpm)
        });
        let details_on = DETAILS_HUD_ON.load(Ordering::Relaxed);
        let perf_on = TRAINER_HUD_ON.load(Ordering::Relaxed);
        if details_on != was_details {
            diag(&format!("hud: details_panel={details_on}"));
            was_details = details_on;
        }
        if perf_on != was_perf {
            diag(&format!("hud: trainer_perf={perf_on}"));
            was_perf = perf_on;
        }
        // The wire only while the details panel is on: the producer refreshes
        // its slow fields for `wanted`, nothing otherwise.
        probe::want(details_on);
        last = now;
        let boot = boot_until.is_some_and(|t| now < t);
        if boot_until.is_some_and(|t| now >= t) {
            boot_until = None;
        }
        // The noclip hints stay up while it flies, menu closed or not.
        let noclip = crate::game::noclip_on();
        let note = knobs::notice();
        if !details_on
            && !perf_on
            && !boot
            && !noclip
            && !editing
            && !emote_hud
            && note.is_none()
            && speedo_draw.is_none()
            && esp.is_empty()
        {
            if was_on {
                publish(&[]);
                was_on = false;
            }
            process_cost = process_start.elapsed();
            continue;
        }
        was_on = true;
        let mut cmds = Vec::new();
        if boot {
            // Plain white, top left — no banner, nothing in the way.
            cmds.push(Cmd::Text {
                x: 16.0,
                y: 14.0,
                text: "Press F4 or Insert; controller RB + A".into(),
                size: 18.0,
                colour: [255, 255, 255, 255],
            });
        }
        if noclip {
            // Plain white box near the top left: the fly controls,
            // PC and pad, for as long as noclip is on.
            cmds.extend([
                Cmd::Rect {
                    x: 24.0,
                    y: 130.0,
                    w: 590.0,
                    h: 80.0,
                    colour: [12, 10, 18, 165],
                },
                Cmd::Text {
                    x: 32.0,
                    y: 139.0,
                    text: "NOCLIP - move: WASD / left stick | up/down: Space/Ctrl or LT/RT".into(),
                    size: 15.0,
                    colour: [255, 255, 255, 255],
                },
                Cmd::Text {
                    x: 32.0,
                    y: 161.0,
                    text: "camera: right stick | speed: Shift x3 | A x10 | B x20 | X x5".into(),
                    size: 15.0,
                    colour: [255, 255, 255, 255],
                },
            ]);
        }
        if let Some(note) = note {
            // A game-side note (a weapon grant that ended): top centre,
            // title-sized — the outcome must read at a glance — and
            // gone after a few seconds.
            let (w, h) = output_size().unwrap_or((1920, 1080));
            let wide = 1080.0 * (w as f32 / h.max(1) as f32);
            let nw = text_w(&note, 44.0);
            let nx = ((wide - nw) / 2.0).max(24.0);
            let ny = 120.0;
            // A black outline under the letters so the note reads on
            // any background: the same text a couple of pixels out on
            // each side, the fill drawn last on top.
            for (ox, oy) in [
                (-2.5, -2.5),
                (0.0, -2.5),
                (2.5, -2.5),
                (-2.5, 0.0),
                (2.5, 0.0),
                (-2.5, 2.5),
                (0.0, 2.5),
                (2.5, 2.5),
            ] {
                cmds.push(Cmd::Text {
                    x: nx + ox,
                    y: ny + oy,
                    text: note.clone(),
                    size: 44.0,
                    colour: [6, 6, 10, 255],
                });
            }
            cmds.push(Cmd::Text {
                x: nx,
                y: ny,
                text: note,
                size: 44.0,
                colour: [255, 200, 120, 255],
            });
        }
        if details_on {
            // Details is deliberately slower than the dashboard: the expensive
            // PDH/file/process reads are rebuilt at most twice a second, while
            // the already-formatted commands are reused on faster HUD ticks.
            if details_built.is_none_or(|built| {
                now.duration_since(built) >= Duration::from_millis(500)
            }) {
                details_cmds.clear();
                let wire = probe::snapshot();
                // A panic here must not kill this thread: the rest of the HUD
                // shares it — the details panel is skipped, logged once.
                let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    details_panel(&mut details_cmds, wire.as_ref());
                }));
                if built.is_err() {
                    static PANICKED: std::sync::atomic::AtomicBool =
                        std::sync::atomic::AtomicBool::new(false);
                    if !PANICKED.swap(true, Ordering::Relaxed) {
                        diag("hud: the details panel panicked — skipped, the rest goes on");
                    }
                }
                details_built = Some(now);
            }
            cmds.extend(details_cmds.iter().cloned());
        } else if !details_cmds.is_empty() || details_built.is_some() {
            details_cmds.clear();
            details_built = None;
        }
        if perf_on {
            // Trainer Perf rides the details panel's own slow cadence:
            // its numbers come from the same window the regions publish.
            if perf_built.is_none_or(|built| {
                now.duration_since(built) >= Duration::from_millis(500)
            }) {
                perf_cmds.clear();
                let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    trainer_panel(&mut perf_cmds);
                }));
                if built.is_err() {
                    static PANICKED: std::sync::atomic::AtomicBool =
                        std::sync::atomic::AtomicBool::new(false);
                    if !PANICKED.swap(true, Ordering::Relaxed) {
                        diag("hud: the trainer perf panel panicked — skipped, the rest goes on");
                    }
                }
                perf_built = Some(now);
            }
            cmds.extend(perf_cmds.iter().cloned());
        } else if !perf_cmds.is_empty() || perf_built.is_some() {
            perf_cmds.clear();
            perf_built = None;
        }
        // The menu takes the screen's left side: the editor's panels wait.
        if editing && !is_open() {
            let (w, h) = output_size().unwrap_or((1920, 1080));
            crate::spooner::hud(&mut cmds, 1080.0 * (w as f32 / h.max(1) as f32));
        }
        // A race on: the clock, the next checkpoint, an arrow towards it.
        // It reads the player's place and the way they face; nothing else.
        if crate::race::active() {
            let (w, h) = output_size().unwrap_or((1920, 1080));
            crate::race::frame(
                &mut cmds,
                1080.0 * (w as f32 / h.max(1) as f32),
                crate::game::position(),
                crate::game::heading(),
            );
            crate::game::race_poll();
        }
        crate::emotewheel::draw_hud(&mut cmds);
        for m in &esp {
            // CptnMath's ESP frame: a 2 px box in the entity's colour,
            // the distance centred under it, the vehicle's name below.
            let x = m.x * 1920.0;
            let y = m.y * 1080.0;
            let w = m.w * 1920.0;
            let h = m.h * 1080.0;
            let c = [m.colour[0], m.colour[1], m.colour[2], 235];
            let k = 2.0_f32;
            cmds.extend([
                Cmd::Rect {
                    x,
                    y,
                    w,
                    h: k,
                    colour: c,
                },
                Cmd::Rect {
                    x,
                    y: y + h - k,
                    w,
                    h: k,
                    colour: c,
                },
                Cmd::Rect {
                    x,
                    y,
                    w: k,
                    h,
                    colour: c,
                },
                Cmd::Rect {
                    x: x + w - k,
                    y,
                    w: k,
                    h,
                    colour: c,
                },
            ]);
            let cx = x + w / 2.0;
            let tw = text_w(&m.label, 13.0);
            cmds.push(Cmd::Text {
                x: cx - tw / 2.0,
                y: y + h + 2.0,
                text: m.label.clone(),
                size: 13.0,
                colour: c,
            });
            if !m.sub.is_empty() {
                let sw = text_w(&m.sub, 12.0);
                cmds.push(Cmd::Text {
                    x: cx - sw / 2.0,
                    y: y + h + 17.0,
                    text: m.sub.clone(),
                    size: 12.0,
                    colour: c,
                });
            }
        }
        if let Some((speedo, smooth_kmh, smooth_rpm)) = speedo_draw {
            let speedo_cmd_start = cmds.len();
            // The digits are always instantaneous; only needles and bars are
            // smoothed. The scale is fixed, so the needle pins beyond 300 km/h.
            let accent = speedo_accent(speedo.colour);
            let text_colour = speedo_accent(speedo.text_colour);
            let (display_speed, units) = if speedo.units == 1 {
                (speedo.kmh / 1.609_344, "MPH")
            } else {
                (speedo.kmh, "KM/H")
            };
            let speed_text = format!("{display_speed:.0}");
            let pivot_y = 1068.0_f32;
            let speed_target = (smooth_kmh / speedo.top_kmh).clamp(0.0, 1.0);
                    let response = if speed_target < needle_fill { 6.0 } else { 8.0 };
            needle_fill += (speed_target - needle_fill) * (1.0 - (-dt * response).exp());
            let speed_fill = needle_fill.clamp(0.0, 1.0);
            let rpm_top = ((speedo.rpm_top.unwrap_or(9000.0) / 1000.0).ceil() * 1000.0)
                .clamp(1000.0, 20_000.0);
            let rpm_fill_direct = smooth_rpm
                .map(|rpm| (rpm / rpm_top).clamp(0.0, 1.0));
            if let Some(fill) = rpm_fill_direct {
                rpm_needle_fill += (fill - rpm_needle_fill) * (1.0 - (-dt * 48.0).exp());
            }
            let rpm_fill = rpm_needle_fill.clamp(0.0, 1.0);
            let t = animation_start.elapsed().as_secs_f32();

            match speedo.style {
                0 => digital_speedo_cmds(
                    &mut cmds,
                    &speed_text,
                    &units,
                    smooth_rpm,
                    speedo.gear,
                    speedo.mode == 2,
                    accent,
                    text_colour,
                ),
                2 => ultra_speedo_cmds(
                    &mut cmds,
                    &speed_text,
                    &units,
                    speed_fill + limit_flutter(speed_fill, t),
                    smooth_rpm,
                    rpm_fill_direct.unwrap_or(speed_fill),
                    speedo.rpm_top,
                    speedo.top_kmh,
                    speedo.gear,
                    accent,
                    text_colour,
                    speedo.mode == 2,
                    t,
                    gear_animation.as_ref().map(|(from, to, p, direction)| {
                        (from.as_str(), to.as_str(), *p, *direction)
                    }),
                ),
                _ if speedo.mode == 1 => {
                    let phase = t * (2.5 + speed_fill * 3.0);
                    let tremble = (phase.sin() + (phase * 1.73).sin() * 0.28)
                        * (0.001 + limit_flutter(speed_fill, t).abs() * 1.8);
                    gauge_cmds(
                        &mut cmds,
                        960.0,
                        pivot_y,
                        84.0,
                        speed_fill,
                        15,
                        5,
                        if speedo.units == 1 {
                            speedo.top_kmh / 1.609_344
                        } else {
                            speedo.top_kmh
                        },
                        speed_text,
                        units.to_owned(),
                        tremble,
                        accent,
                        text_colour,
                    );
                }
                _ => {
                    // Old School Complete: the two instruments sit closer, with
                    // the gearbox indicator in the centre like a real cluster.
                    let radius = 82.0_f32;
                    let speed_cx = 830.0_f32;
                    let rpm_cx = 1090.0_f32;
                    let speed_phase = t * (2.5 + speed_fill * 3.0);
                    let speed_tremble = (speed_phase.sin() + (speed_phase * 1.73).sin() * 0.28)
                        * (0.001 + limit_flutter(speed_fill, t).abs() * 1.8);
                    gauge_cmds(
                        &mut cmds,
                        speed_cx,
                        pivot_y,
                        radius,
                        speed_fill,
                        15,
                        5,
                        if speedo.units == 1 {
                            speedo.top_kmh / 1.609_344
                        } else {
                            speedo.top_kmh
                        },
                        speed_text,
                        units.to_owned(),
                        speed_tremble,
                        accent,
                        text_colour,
                    );

                    if let Some(rpm) = smooth_rpm {
                        let rpm_phase = t * (3.0 + rpm_fill * 5.0);
                        let rpm_tremble = (rpm_phase.sin() + (rpm_phase * 1.61).sin() * 0.24)
                            * (0.001 + rpm_fill * 0.006);
                        gauge_cmds(
                            &mut cmds,
                            rpm_cx,
                            pivot_y,
                            radius,
                            rpm_fill,
                            (rpm_top / 1000.0).round().clamp(1.0, 20.0) as usize,
                            3,
                            rpm_top / 1000.0,
                            format!("{:.1}", rpm / 1000.0),
                            "x1000 rpm".into(),
                            rpm_tremble,
                            accent,
                            text_colour,
                        );
                    } else {
                        gauge_cmds(
                            &mut cmds,
                            rpm_cx,
                            pivot_y,
                            radius,
                            0.0,
                            9,
                            3,
                            9.0,
                            "--".into(),
                            "rpm unavailable".into(),
                            0.0,
                            accent,
                            text_colour,
                        );
                    }

                    if let Some(gear) = speedo.gear {
                        gear_badge_cmds(
                            &mut cmds,
                            960.0,
                            pivot_y - 64.0,
                            gear,
                            accent,
                            text_colour,
                            gear_animation.as_ref().map(|(from, to, p, direction)| {
                                (from.as_str(), to.as_str(), *p, *direction)
                            }),
                        );
                    }
                }
            }
            fade_speedo_commands(&mut cmds[speedo_cmd_start..], speedo_alpha);
        }        publish(&cmds);
        process_cost = process_start.elapsed();
    }
}

#[cfg(windows)]
fn fade_speedo_commands(commands: &mut [crate::overlay::Cmd], opacity: f32) {
    let opacity = opacity.clamp(0.0, 1.0);
    for command in commands {
        let colour = match command {
            crate::overlay::Cmd::Text { colour, .. }
            | crate::overlay::Cmd::Rect { colour, .. }
            | crate::overlay::Cmd::Line { colour, .. }
            | crate::overlay::Cmd::Circle { colour, .. }
            | crate::overlay::Cmd::RoundRect { colour, .. }
            | crate::overlay::Cmd::SemiCircle { colour, .. } => colour,
            crate::overlay::Cmd::Sprite { .. } => continue,
        };
        colour[3] = (f32::from(colour[3]) * opacity) as u8;
    }
}

/// The speedometer menu's interface accent palettes.
#[cfg(windows)]
fn speedo_accent(index: usize) -> [u8; 4] {
    match index {
        1 => [255, 145, 48, 255],
        2 => [255, 72, 72, 255],
        3 => [80, 235, 135, 255],
        4 => [174, 106, 255, 255],
        5 => [245, 249, 250, 255],
        6 => [255, 205, 72, 255],
        7 => [255, 104, 190, 255],
        _ => [72, 215, 178, 255],
    }
}

/// The gearbox label as the vehicle itself presents it: reverse, neutral,
/// drive for a single-ratio selector, or the numbered forward gear.
#[cfg(windows)]
fn speedo_gear_text(gear: i32) -> String {
    if gear == 0 {
        "R".into()
    } else if gear < 0 {
        "N".into()
    } else if gear == crate::game::SPEEDO_GEAR_DRIVE {
        "D".into()
    } else {
        gear.to_string()
    }
}

/// Position on the physical selector drum: R, N, then forward gears.
#[cfg(windows)]
fn gear_wheel_index(gear: i32) -> Option<i32> {
    match gear {
        0 => Some(0),
        -1 => Some(1),
        crate::game::SPEEDO_GEAR_DRIVE => None,
        1..=8 => Some(gear + 1),
        _ => None,
    }
}

/// The small rounded gearbox badge, used by Old School Complete only.
#[cfg(windows)]
fn gear_badge_cmds(
    cmds: &mut Vec<crate::overlay::Cmd>,
    centre_x: f32,
    y: f32,
    gear: i32,
    accent: [u8; 4],
    text_colour: [u8; 4],
    gear_animation: Option<(&str, &str, f32, f32)>,
) {
    use crate::overlay::Cmd;
    let width = 64.0_f32;
    let height = 62.0_f32;
    let radius = 10.0_f32;
    let left = centre_x - width / 2.0;
    let right = centre_x + width / 2.0;
    let bottom = y + height;
    let panel = [8, 12, 18, 220];
    let edge = [75, 88, 96, 190];

    // One rounded panel in a single primitive: the assembly of crossed
    // rectangles and corner disks it replaces painted its overlaps
    // twice, and a semi-transparent fill darkened where they met.
    cmds.push(Cmd::RoundRect {
        x: left,
        y,
        w: width,
        h: height,
        radius,
        colour: panel,
    });
    for (corner, start_angle) in [
        ((left + radius, y + radius), std::f32::consts::PI),
        ((right - radius, y + radius), 1.5 * std::f32::consts::PI),
        ((right - radius, bottom - radius), 0.0),
        ((left + radius, bottom - radius), 0.5 * std::f32::consts::PI),
    ] {
        let mut previous = None;
        for step in 0..=6 {
            let angle = start_angle + std::f32::consts::FRAC_PI_2 * step as f32 / 6.0;
            let point = (corner.0 + angle.cos() * radius, corner.1 + angle.sin() * radius);
            if let Some((x1, y1)) = previous {
                cmds.push(Cmd::Line { x1, y1, x2: point.0, y2: point.1, width: 1.0, colour: edge });
            }
            previous = Some(point);
        }
    }
    cmds.extend([
        Cmd::Line { x1: left + radius, y1: y, x2: right - radius, y2: y, width: 1.0, colour: edge },
        Cmd::Line { x1: right, y1: y + radius, x2: right, y2: bottom - radius, width: 1.0, colour: edge },
        Cmd::Line { x1: right - radius, y1: bottom, x2: left + radius, y2: bottom, width: 1.0, colour: edge },
        Cmd::Line { x1: left, y1: bottom - radius, x2: left, y2: y + radius, width: 1.0, colour: edge },
        Cmd::Line { x1: left + 17.0, y1: y + 1.0, x2: right - 17.0, y2: y + 1.0, width: 1.5, colour: accent },
    ]);

    let label = "GEAR";
    let label_w = text_w(label, 9.0);
    cmds.push(Cmd::Text {
        x: centre_x - label_w / 2.0,
        y: y + 7.0,
        text: label.into(),
        size: 9.0,
        colour: [153, 176, 187, 230],
    });
    if let Some((from, to, p, direction)) = gear_animation {
        let eased = gear_roll_ease(p);
        let centre = y + 25.0;
        for (text, yy, alpha) in [
            (from, centre + direction * eased * 9.0, (1.0 - eased) * 255.0),
            (to, centre - direction * (1.0 - eased) * 9.0, eased * 255.0),
        ] {
            let text_w = text_w(text, 24.0);
            cmds.push(Cmd::Text {
                x: centre_x - text_w / 2.0,
                y: yy,
                text: text.into(),
                size: 24.0,
                colour: [text_colour[0], text_colour[1], text_colour[2], alpha as u8],
            });
        }
    } else {
        let gear_text = speedo_gear_text(gear);
        let gear_w = text_w(&gear_text, 24.0);
        cmds.push(Cmd::Text {
            x: centre_x - gear_w / 2.0,
            y: y + 22.0,
            text: gear_text,
            size: 24.0,
            colour: text_colour,
        });
    }
}
#[cfg(windows)]
fn gear_roll_ease(p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    if p < 0.78 {
        let q = p / 0.78;
        (q * q * (3.0 - 2.0 * q)) * 0.78
    } else {
        let tail = (p - 0.78) / 0.22;
        0.78 + 0.22 * tail + tail.sin() * (1.0 - tail) * 0.045
    }
}

/// Move each selected interface colour toward a suitable hot-zone colour.
/// White and cool hues resolve to red; red resolves to orange.
#[cfg(windows)]
fn speedo_heat_colour(base: [u8; 4], amount: f32) -> [u8; 4] {
    let hot = if base[0] > 190 && base[1] < 125 {
        [255.0, 157.0, 52.0]
    } else if base[1] > base[0] && base[1] > base[2] {
        [255.0, 165.0, 48.0]
    } else {
        [255.0, 54.0, 48.0]
    };
    let t = ((amount.clamp(0.0, 1.0) - 0.55) / 0.45).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    [
        (f32::from(base[0]) + (hot[0] - f32::from(base[0])) * t) as u8,
        (f32::from(base[1]) + (hot[1] - f32::from(base[1])) * t) as u8,
        (f32::from(base[2]) + (hot[2] - f32::from(base[2])) * t) as u8,
        255,
    ]
}

/// The digital-only speedometer: a compact panel with the same complete-mode
/// RPM and gear data, but no analogue instruments.
#[cfg(windows)]
fn digital_speedo_cmds(
    cmds: &mut Vec<crate::overlay::Cmd>,
    speed_text: &str,
    units: &str,
    rpm: Option<f32>,
    gear: Option<i32>,
    complete: bool,
    accent: [u8; 4],
    text_colour: [u8; 4],
) {
    use crate::overlay::Cmd;
    let cx = 960.0_f32;
    let panel_y = if complete { 982.0_f32 } else { 1000.0_f32 };
    let panel_w = if complete { 244.0_f32 } else { 176.0_f32 };
    let panel_h = if complete { 82.0_f32 } else { 62.0_f32 };
    cmds.push(Cmd::Rect {
        x: cx - panel_w / 2.0,
        y: panel_y,
        w: panel_w,
        h: panel_h,
        colour: [8, 12, 18, 184],
    });
    cmds.push(Cmd::Rect {
        x: cx - panel_w / 2.0,
        y: panel_y,
        w: panel_w,
        h: 2.0,
        colour: accent,
    });
    let sw = text_w(speed_text, if complete { 42.0 } else { 38.0 });
    cmds.push(Cmd::Text {
        x: cx - sw / 2.0,
        y: panel_y + if complete { 7.0 } else { 4.0 },
        text: speed_text.into(),
        size: if complete { 42.0 } else { 38.0 },
        colour: text_colour,
    });
    let unit_size = 10.0;
    let uw = text_w(units, unit_size);
    cmds.push(Cmd::Text {
        x: cx - uw / 2.0,
        y: panel_y + if complete { 56.0 } else { 43.0 },
        text: units.into(),
        size: unit_size,
        colour: [text_colour[0], text_colour[1], text_colour[2], 190],
    });
    if complete {
        let label_colour = [153, 176, 187, 230];
        if let Some(gear) = gear {
            cmds.push(Cmd::Text {
                x: cx - panel_w / 2.0 + 14.0,
                y: panel_y + 15.0,
                text: "GEAR".into(),
                size: 9.0,
                colour: label_colour,
            });
            let gear_text = speedo_gear_text(gear);
            cmds.push(Cmd::Text {
                x: cx - panel_w / 2.0 + 14.0,
                y: panel_y + 31.0,
                text: gear_text,
                size: 23.0,
                colour: text_colour,
            });
        }
        let rpm_text = rpm.map_or("--".into(), |v| format!("{:.1}", v / 1000.0));
        let rw = text_w(&rpm_text, 18.0);
        let right = cx + panel_w / 2.0 - 14.0;
        cmds.push(Cmd::Text {
            x: right - text_w("x1000 RPM", 8.0),
            y: panel_y + 15.0,
            text: "x1000 RPM".into(),
            size: 8.0,
            colour: label_colour,
        });
        cmds.push(Cmd::Text {
            x: right - rw,
            y: panel_y + 32.0,
            text: rpm_text,
            size: 18.0,
            colour: text_colour,
        });
        let track_x = cx - 52.0;
        let track_y = panel_y + 69.0;
        let track_w = 104.0;
        cmds.push(Cmd::Rect { x: track_x, y: track_y, w: track_w, h: 3.0, colour: [48, 59, 69, 200] });
        cmds.push(Cmd::Rect { x: track_x, y: track_y, w: track_w * rpm.map_or(0.0, |v| (v / 9000.0).clamp(0.0, 1.0)), h: 3.0, colour: accent });
    }
}

/// A small, irregular needle flutter against the fixed speed limiter.
#[cfg(windows)]
fn limit_flutter(fill: f32, t: f32) -> f32 {
    let amount = ((fill - 0.94) / 0.06).clamp(0.0, 1.0);
    if amount == 0.0 {
        return 0.0;
    }
    let wave = (t * 31.0).sin() * 0.65 + (t * 47.3).sin() * 0.35;
    wave * amount * 0.018
}

/// A compact luxury digital cluster drawn to match the supplied instrument
/// reference: rounded glass, curved tachometer, central speed and side data.
#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn ultra_speedo_cmds(
    cmds: &mut Vec<crate::overlay::Cmd>,
    speed_text: &str,
    units: &str,
    speed_fill: f32,
    rpm: Option<f32>,
    rpm_fill: f32,
    rpm_top: Option<f32>,
    top_kmh: f32,
    gear: Option<i32>,
    accent: [u8; 4],
    text_colour: [u8; 4],
    complete: bool,
    _t: f32,
    gear_animation: Option<(&str, &str, f32, f32)>,
) {
    use crate::overlay::Cmd;

    let cx = 960.0_f32;
    let width = 484.0_f32;
    let height = 126.0_f32;
    let radius = 18.0_f32;
    let left = cx - width / 2.0;
    let right = left + width;
    // Bottom-aligned with the Old School cluster's pivot line (1068):
    // the styles sit at the same height whichever is picked.
    let top = 1068.0_f32 - height;
    let bottom = top + height;
    let panel = [4, 7, 11, 229];
    let edge = [70, 83, 91, 160];
    let muted = [142, 157, 165, 215];
    let dim = [65, 77, 85, 200];
    let accent_soft = [accent[0], accent[1], accent[2], 170];

    // Real rounded-glass silhouette in one primitive: the crossed
    // rectangles and corner disks it replaces overlapped, and their
    // semi-transparent fill darkened every zone they doubly covered.
    cmds.push(Cmd::RoundRect {
        x: left,
        y: top,
        w: width,
        h: height,
        radius,
        colour: panel,
    });

    // Fine perimeter follows the same rounded corners without boxing the data.
    for (corner, start_angle) in [
        ((left + radius, top + radius), std::f32::consts::PI),
        ((right - radius, top + radius), 1.5 * std::f32::consts::PI),
        ((right - radius, bottom - radius), 0.0),
        ((left + radius, bottom - radius), 0.5 * std::f32::consts::PI),
    ] {
        let mut previous = None;
        for step in 0..=8 {
            let angle = start_angle + std::f32::consts::FRAC_PI_2 * step as f32 / 8.0;
            let point = (
                corner.0 + angle.cos() * radius,
                corner.1 + angle.sin() * radius,
            );
            if let Some((x1, y1)) = previous {
                cmds.push(Cmd::Line {
                    x1,
                    y1,
                    x2: point.0,
                    y2: point.1,
                    width: 1.0,
                    colour: edge,
                });
            }
            previous = Some(point);
        }
    }
    cmds.extend([
        Cmd::Line {
            x1: left + radius,
            y1: top,
            x2: right - radius,
            y2: top,
            width: 1.0,
            colour: accent_soft,
        },
        Cmd::Line {
            x1: right,
            y1: top + radius,
            x2: right,
            y2: bottom - radius,
            width: 1.0,
            colour: edge,
        },
        Cmd::Line {
            x1: right - radius,
            y1: bottom,
            x2: left + radius,
            y2: bottom,
            width: 1.0,
            colour: edge,
        },
        Cmd::Line {
            x1: left,
            y1: bottom - radius,
            x2: left,
            y2: top + radius,
            width: 1.0,
            colour: edge,
        },
    ]);

    // One continuous curved RPM arc, with fine radial marks and live progress.
    let p0 = (left + 28.0, top + 92.9);
    let p1 = (left + 82.0, top + 37.0);
    let p2 = (left + 224.0, top + 17.2);
    let p3 = (left + 350.0, top + 29.2);
    let arc_point = |t: f32| {
        let u = 1.0 - t;
        (
            u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0,
            u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1,
        )
    };
    let arc_tangent = |t: f32| {
        let u = 1.0 - t;
        (
            3.0 * u * u * (p1.0 - p0.0) + 6.0 * u * t * (p2.0 - p1.0) + 3.0 * t * t * (p3.0 - p2.0),
            3.0 * u * u * (p1.1 - p0.1) + 6.0 * u * t * (p2.1 - p1.1) + 3.0 * t * t * (p3.1 - p2.1),
        )
    };
    let scale_top = (rpm_top.unwrap_or(9000.0) / 1000.0)
        .ceil()
        .clamp(4.0, 20.0);
    let tick_count = scale_top as usize;
    let arc_fill = if complete {
        if rpm.is_some() { rpm_fill } else { 0.0 }
    } else {
        speed_fill
    }
    .clamp(0.0, 1.0);
    let steps = 48;
    let mut previous = arc_point(0.0);
    for step in 1..=steps {
        let t = step as f32 / steps as f32;
        let point = arc_point(t);
        let colour = if complete && t <= arc_fill {
            accent
        } else {
            [54, 67, 76, 235]
        };
        cmds.push(Cmd::Line {
            x1: previous.0,
            y1: previous.1,
            x2: point.0,
            y2: point.1,
            width: 1.8,
            colour,
        });
        previous = point;
    }
    if complete {
        for tick in 1..=tick_count {
            let t = tick as f32 / tick_count as f32;
            let point = arc_point(t);
            let tangent = arc_tangent(t);
            let length = (tangent.0 * tangent.0 + tangent.1 * tangent.1).sqrt().max(0.001);
            let nx = tangent.1 / length;
            let ny = -tangent.0 / length;
            let major_len = if tick % 2 == 0 { 8.0 } else { 5.0 };
            cmds.push(Cmd::Line {
                x1: point.0,
                y1: point.1,
                x2: point.0 + nx * major_len,
                y2: point.1 + ny * major_len,
                width: if tick % 2 == 0 { 1.2 } else { 0.8 },
                colour: if t <= arc_fill { accent_soft } else { muted },
            });
            let label = tick.to_string();
            let label_size = 8.0;
            let label_w = text_w(&label, label_size);
            cmds.push(Cmd::Text {
                x: point.0 + nx * 13.0 - label_w / 2.0,
                y: point.1 + ny * 13.0 - 4.0,
                text: label,
                size: label_size,
                colour: if tick == tick_count { accent_soft } else { muted },
            });
        }
        cmds.push(Cmd::Text {
            x: left + 63.0,
            y: top + 24.9,
            text: "x1000".into(),
            size: 7.0,
            colour: muted,
        });
    }

    // Small gear selector at the lower left. Only the live R/N/D state lights.
    if complete {
        let selector_y = top + 100.6;
        let selector_x = left + 12.0;
        let selector = gear.map(|value| {
            if value == 0 { 0 } else if value < 0 { 1 } else { 2 }
        });
        for (index, label) in ["R", "N", "D"].into_iter().enumerate() {
            let x = selector_x + index as f32 * 19.0;
            let active = selector == Some(index);
            if active {
                // One stadium in a single primitive: at this fill's low
                // alpha the rect-and-caps assembly's overlap was nearly
                // twice as opaque as the rest of the pill.
                cmds.push(Cmd::RoundRect {
                    x,
                    y: selector_y - 2.0,
                    w: 15.0,
                    h: 14.0,
                    radius: 6.0,
                    colour: [accent[0], accent[1], accent[2], 48],
                });
            }
            let label_size = 8.0;
            let label_w = text_w(label, label_size);
            cmds.push(Cmd::Text {
                x: x + 7.5 - label_w / 2.0,
                y: selector_y,
                text: label.into(),
                size: label_size,
                colour: if active { accent } else { muted },
            });
        }
        let numeric_animation = gear_animation.filter(|(from, to, _, _)| {
            from.parse::<u8>().is_ok() || to.parse::<u8>().is_ok()
        });
        if let Some((from, to, p, direction)) = numeric_animation {
            let eased = gear_roll_ease(p);
            let centre_y = top + 96.3;
            for (label, y, alpha) in [
                (from, centre_y + direction * eased * 4.0, (1.0 - eased) * 255.0),
                (to, centre_y - direction * (1.0 - eased) * 4.0, eased * 255.0),
            ] {
                let label_w = text_w(label, 12.0);
                cmds.push(Cmd::Text {
                    x: left + 76.0 - label_w / 2.0,
                    y,
                    text: label.into(),
                    size: 12.0,
                    colour: [text_colour[0], text_colour[1], text_colour[2], alpha as u8],
                });
            }
        } else if let Some(value) = gear.filter(|value| *value > 0 && *value != crate::game::SPEEDO_GEAR_DRIVE) {
            let gear_text = value.to_string();
            let gear_w = text_w(&gear_text, 12.0);
            cmds.push(Cmd::Text {
                x: left + 76.0 - gear_w / 2.0,
                y: top + 96.3,
                text: gear_text,
                size: 12.0,
                colour: text_colour,
            });
        }

        // The live RPM sits above two genuine vehicle limits; no inferred
        // temperature, fuel range or pressure values are added to the display.
        let rpm_text = rpm.map_or("--".into(), |value| format!("{value:.0}"));
        let rpm_w = text_w(&rpm_text, 17.0);
        cmds.push(Cmd::Text {
            x: right - 14.0 - rpm_w,
            y: top + 6.9,
            text: rpm_text,
            size: 17.0,
            colour: text_colour,
        });
        let rpm_label_w = text_w("RPM", 7.0);
        cmds.push(Cmd::Text {
            x: right - 14.0 - rpm_label_w,
            y: top + 23.2,
            text: "RPM".into(),
            size: 7.0,
            colour: muted,
        });

        let divider_x = right - 96.0;
        cmds.push(Cmd::Line {
            x1: divider_x,
            y1: top + 47.3,
            x2: divider_x,
            y2: top + 113.5,
            width: 1.0,
            colour: dim,
        });
        let info_x = divider_x + 10.0;
        let max_speed = if units == "MPH" {
            top_kmh / 1.609_344
        } else {
            top_kmh
        };
        let max_speed_value = format!("{max_speed:.0} {units}");
        cmds.push(Cmd::Circle {
            x: info_x + 2.0,
            y: top + 59.3,
            radius: 1.6,
            width: 0.0,
            colour: accent_soft,
        });
        cmds.push(Cmd::Text {
            x: info_x + 7.0,
            y: top + 53.3,
            text: "MAX SPEED".into(),
            size: 7.0,
            colour: muted,
        });
        cmds.push(Cmd::Text {
            x: info_x + 7.0,
            y: top + 62.8,
            text: max_speed_value,
            size: 9.0,
            colour: text_colour,
        });

        let rpm_limit = rpm_top.map_or("-- RPM".into(), |value| format!("{value:.0} RPM"));
        cmds.push(Cmd::Circle {
            x: info_x + 2.0,
            y: top + 89.4,
            radius: 1.6,
            width: 0.0,
            colour: accent_soft,
        });
        cmds.push(Cmd::Text {
            x: info_x + 7.0,
            y: top + 83.4,
            text: "RPM LIMIT".into(),
            size: 7.0,
            colour: muted,
        });
        cmds.push(Cmd::Text {
            x: info_x + 7.0,
            y: top + 92.9,
            text: rpm_limit,
            size: 9.0,
            colour: text_colour,
        });
    }

    // Digital speed sits under the arc with its unit immediately above it.
    let unit_size = 8.0;
    let unit_w = text_w(units, unit_size);
    cmds.push(Cmd::Text {
        x: cx - unit_w / 2.0,
        y: top + 55.9,
        text: units.into(),
        size: unit_size,
        colour: muted,
    });
    let speed_size = 55.0;
    let speed_w = text_w(speed_text, speed_size);
    cmds.push(Cmd::Text {
        x: cx - speed_w / 2.0,
        // Measured on the real font: at this size the digits' ink spans
        // y+20 to y+60 — placed here it lands inside the panel, clear
        // of the lower sweep, not across the frame as a plain
        // compression of the offsets put it.
        y: top + 54.0,
        text: speed_text.into(),
        size: speed_size,
        colour: text_colour,
    });

    // A very shallow lower sweep echoes the bezel curve from the reference.
    let sweep_left = left + 112.0;
    let sweep_right = right - 112.0;
    let sweep_width = sweep_right - sweep_left;
    let mut previous = (sweep_left, top + 118.7);
    for step in 1..=24 {
        let t = step as f32 / 24.0;
        let point = (sweep_left + sweep_width * t, top + 118.7 + 3.0 * (std::f32::consts::PI * t).sin());
        cmds.push(Cmd::Line {
            x1: previous.0,
            y1: previous.1,
            x2: point.0,
            y2: point.1,
            width: 1.0,
            colour: [177, 190, 195, 115],
        });
        previous = point;
    }
}/// One Old School analogue dial: layered bezel, numbered graduations, digital
/// readout and a fine animated needle. Coordinates use the 1920x1080 HUD space.
#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn gauge_cmds(
    cmds: &mut Vec<crate::overlay::Cmd>,
    cx: f32,
    pivot_y: f32,
    radius: f32,
    fill: f32,
    divisions: usize,
    major_every: usize,
    max_value: f32,
    value: String,
    units: String,
    tremble: f32,
    accent: [u8; 4],
    text_colour: [u8; 4],
) {
    use crate::overlay::Cmd;
    let fill = fill.clamp(0.0, 1.0);
    cmds.push(Cmd::SemiCircle {
        x: cx,
        y: pivot_y,
        radius: radius + 19.0,
        colour: [7, 11, 16, 215],
    });
    let point = |f: f32, r: f32| {
        let angle = std::f32::consts::PI * (1.0 - f);
        (cx + angle.cos() * r, pivot_y - angle.sin() * r)
    };
    const ARC_STEPS: usize = 96;

    // A soft outer metal rim, the lit scale and a recessed inner hairline.
    for i in 0..ARC_STEPS {
        let a = i as f32 / ARC_STEPS as f32;
        let b = (i + 1) as f32 / ARC_STEPS as f32;
        let (x1, y1) = point(a, radius + 15.0);
        let (x2, y2) = point(b, radius + 15.0);
        cmds.push(Cmd::Line { x1, y1, x2, y2, width: 1.0, colour: [117, 132, 140, 150] });

        let (x1, y1) = point(a, radius);
        let (x2, y2) = point(b, radius);
        let colour = if b <= fill {
            speedo_heat_colour(accent, (a + b) * 0.5)
        } else {
            [49, 62, 71, 225]
        };
        cmds.push(Cmd::Line { x1, y1, x2, y2, width: 3.5, colour });

        let (x1, y1) = point(a, radius - 10.0);
        let (x2, y2) = point(b, radius - 10.0);
        cmds.push(Cmd::Line { x1, y1, x2, y2, width: 0.8, colour: [55, 69, 78, 155] });
    }

    let divisions = divisions.max(1);
    let major_every = major_every.max(1);
    let scale_max = if max_value.is_finite() && max_value > 0.0 { max_value } else { 1.0 };
    for i in 0..=divisions {
        let f = i as f32 / divisions as f32;
        let major = i.is_multiple_of(major_every) || i == divisions;
        let (x1, y1) = point(f, radius + if major { 15.0 } else { 12.0 });
        let (x2, y2) = point(f, radius - if major { 2.0 } else { -4.0 });
        cmds.push(Cmd::Line {
            x1,
            y1,
            x2,
            y2,
            width: if major { 1.8 } else { 1.0 },
            colour: if major { [223, 231, 234, 245] } else { [139, 155, 163, 205] },
        });

        if major && i > 0 && i < divisions {
            let label = format!("{:.0}", scale_max * f);
            let label_size = (radius * 0.105).clamp(8.0, 9.5);
            let label_w = text_w(&label, label_size);
            let (label_x, label_y) = point(f, radius + 27.0);
            cmds.push(Cmd::Text {
                x: label_x - label_w / 2.0,
                y: label_y - label_size / 2.0,
                text: label,
                size: label_size,
                colour: [183, 197, 203, 225],
            });
        }
    }

    // The needle is layered under the readout so the measured value stays crisp.
    let needle_angle = std::f32::consts::PI * (1.0 - fill) + tremble;
    let (sin, cos) = needle_angle.sin_cos();
    let tip_x = cx + cos * (radius - 12.0);
    let tip_y = pivot_y - sin * (radius - 12.0);
    cmds.push(Cmd::Line { x1: cx, y1: pivot_y, x2: tip_x, y2: tip_y, width: 4.2, colour: [3, 6, 10, 235] });
    cmds.push(Cmd::Line { x1: cx, y1: pivot_y, x2: tip_x, y2: tip_y, width: 2.1, colour: accent });
    cmds.push(Cmd::Circle { x: tip_x, y: tip_y, radius: 2.2, width: 0.0, colour: accent });

    let value_size = (radius * 0.36).clamp(26.0, 34.0);
    let value_w = text_w(&value, value_size);
    cmds.push(Cmd::Text {
        x: cx - value_w / 2.0,
        y: pivot_y - radius * 0.78,
        text: value,
        size: value_size,
        colour: text_colour,
    });
    let unit_size = (radius * 0.15).max(10.0);
    let unit_w = text_w(&units, unit_size);
    cmds.push(Cmd::Text {
        x: cx - unit_w / 2.0,
        y: pivot_y - radius * 0.39,
        text: units,
        size: unit_size,
        colour: [text_colour[0], text_colour[1], text_colour[2], 190],
    });

    // A metal hub with a small colour core completes the analogue face.
    cmds.push(Cmd::Circle { x: cx, y: pivot_y, radius: 8.5, width: 1.4, colour: [205, 216, 221, 235] });
    cmds.push(Cmd::Circle { x: cx, y: pivot_y, radius: 5.2, width: 0.0, colour: [10, 15, 20, 255] });
    cmds.push(Cmd::Circle { x: cx, y: pivot_y, radius: 2.4, width: 0.0, colour: accent });
}
/// `text`'s width in 1080-line units at `size`, measured on the body
/// glyph atlas (built once per pixel size, then cached).
#[cfg(windows)]
fn text_w(text: &str, size: f32) -> f32 {
    use crate::font::{Atlas, Face};
    use std::collections::HashMap;
    use std::sync::Mutex;
    static ATLASES: Mutex<Option<HashMap<u32, Atlas>>> = Mutex::new(None);
    let scale = (height() as f32 / 1080.0).clamp(0.25, 8.0);
    let px = (size.clamp(6.0, 200.0) * scale).round().max(6.0) as u32;
    let mut atlases = ATLASES.lock().unwrap_or_else(|e| e.into_inner());
    let map = atlases.get_or_insert_with(HashMap::new);
    let atlas = map
        .entry(px)
        .or_insert_with(|| system_fonts().atlas(Face::Body, px));
    atlas.measure(text) as f32 / scale
}

/// The big diagnostic readout: components once, the live shares, the
/// console/build (once ever), the picture's treatment, the GPU's counters
/// and the panel's own cost — sections of `label | value` rows sized to
/// their content, from the wire and this machine's own queries, at the
/// HUD thread's twice-a-second tick and nothing more.
#[cfg(windows)]
fn details_panel(cmds: &mut Vec<crate::overlay::Cmd>, wire: Option<&crate::probe::Wire>) {
    let p0 = Instant::now();
    let comp = crate::sysinfo::components();
    let env = |key: &str| {
        std::env::var(key)
            .ok()
            .filter(|v| !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("off"))
    };
    let mut sections: Vec<Vec<(String, String)>> = Vec::new();

    // Section 1 — the machine's components (once).
    let mut s = Vec::new();
    if !comp.cpu_name.is_empty() {
        s.push((
            "CPU".into(),
            format!("{} - {}c", comp.cpu_name, comp.cpu_cores),
        ));
    }
    if !comp.gpu_name.is_empty() {
        s.push((
            "GPU".into(),
            if comp.gpu_vram_gb > 0.0 {
                format!("{} - {:.0} GB", comp.gpu_name, comp.gpu_vram_gb)
            } else {
                comp.gpu_name.clone()
            },
        ));
    }
    if comp.ram_total_gb > 0.0 {
        let kind = if comp.ram_kind.is_empty() {
            String::new()
        } else {
            format!(" {}", comp.ram_kind)
        };
        let mts = if comp.ram_mts != 0 {
            format!(" {} MT/s", comp.ram_mts)
        } else {
            String::new()
        };
        s.push((
            "RAM".into(),
            format!("{:.0} GB{}{}", comp.ram_total_gb, kind, mts),
        ));
    }
    sections.push(s);

    // Section 2 — the live shares (per tick).
    let mut s = vec![("CPU load".to_owned(), format!("{:.0} %", cpu_percent()))];
    s.push((
        "GPU 3D render".into(),
        crate::sysinfo::gpu3d_percent()
            .map(|v| format!("{v:.0} %"))
            .unwrap_or_else(|| "-".into()),
    ));
    let used_gb = crate::sysinfo::gpu_vram_used_gb();
    let vram = if let Some(w) = wire {
        if w.vram_budget_gb > 0.0 {
            format!("{:.1} / {:.1} GB", w.vram_used_gb, w.vram_budget_gb)
        } else if let Some(u) = used_gb {
            match comp.gpu_vram_gb {
                g if g > 0.0 => format!("{u:.1} / {g:.0} GB"),
                _ => format!("{u:.1} GB"),
            }
        } else if comp.gpu_vram_gb > 0.0 {
            format!("- / {:.0} GB", comp.gpu_vram_gb)
        } else {
            "-".into()
        }
    } else if let Some(u) = used_gb {
        match comp.gpu_vram_gb {
            g if g > 0.0 => format!("{u:.1} / {g:.0} GB"),
            _ => format!("{u:.1} GB"),
        }
    } else if comp.gpu_vram_gb > 0.0 {
        format!("- / {:.0} GB", comp.gpu_vram_gb)
    } else {
        "-".into()
    };
    s.push(("GPU VRAM".into(), vram));
    let (ram_used, ram_total) = system_ram_gb();
    s.push((
        "RAM used".into(),
        if ram_total > 0.0 {
            format!("{ram_used:.1} / {ram_total:.1} GB")
        } else {
            "-".into()
        },
    ));
    sections.push(s);

    // Section 3 — console and build: once ever. The console comes from
    // the wire's producer when there is one, else the game's saved
    // settings file, else the engine's own environment variable.
    let mut s = Vec::new();
    let console = wire
        .and_then(|w| w.console())
        .or_else(|| {
            game_setting("VICTORY_MENU_CONSOLE").map(|v| match v.as_str() {
                "series-s" => "Series S".to_owned(),
                "series-x" => "Series X".to_owned(),
                _ => v,
            })
        })
        .or_else(|| env("VICTORY_CONSOLE"))
        .unwrap_or_else(|| "-".into());
    s.push(("Console".into(), console));
    if let Some(build) = crate::game::title_build() {
        s.push(("Build".into(), build));
    }
    sections.push(s);

    // Section 4 — misc: the window's size and the trainer's own logs.
    let mut s = Vec::new();
    let window = output_size();
    s.push((
        "Window res".into(),
        window
            .map(|(a, b)| format!("{a}x{b}"))
            .unwrap_or_else(|| "-".into()),
    ));
    sections.push(s);

    // Section 6 — the panel's own cost, timed as it was built.
    sections.push(vec![(
        "Panel".into(),
        format!("{:.1} ms", p0.elapsed().as_secs_f32() * 1e3),
    )]);

    panel_frame(cmds, "CptnTrainer Details", &sections, false);
}

/// The trainer's own readout — `display.trainer_perf`, on the right of
/// the picture: what the trainer costs the title's threads, broken
/// down per feature. Every region shows, idle or not — the point of
/// the panel is to see where the time goes even when it goes nowhere.
fn trainer_panel(cmds: &mut Vec<crate::overlay::Cmd>) {
    let p0 = Instant::now();
    let mut sections: Vec<Vec<(String, String)>> = Vec::new();

    // The trainer's own cost on the title's threads, as it is measured:
    // the average a frame pays over the last second and the worst
    // single region in it. An idle trainer reads zeroes — honestly.
    let (cost_avg_ns, cost_peak_ns) = crate::game::trainer_cost();
    let mut s = vec![(
        "Trainer".into(),
        format!(
            "{:.3} ms (peak {:.3})",
            cost_avg_ns as f64 / 1e6,
            cost_peak_ns as f64 / 1e6
        ),
    )];
    // The per-region breakdown underneath: which feature pays what of
    // it — every region listed even while it costs nothing, so an
    // idle trainer still reads as the full map of what could run.
    let regions = crate::game::trainer_cost_regions();
    let mut seen_avg = 0u64;
    let mut seen_peak = 0u64;
    for (i, (avg, peak)) in regions.iter().enumerate() {
        seen_avg += avg;
        seen_peak += peak;
        s.push((
            format!("  {}", crate::game::REGION_NAMES[i]),
            format!("{:.3} ms (peak {:.3})", *avg as f64 / 1e6, *peak as f64 / 1e6),
        ));
    }
    // What the named regions do not account for — the loop's own gates
    // and atomics — as the difference the sums used to hide.
    s.push((
        "  Other".into(),
        format!(
            "{:.3} ms (peak {:.3})",
            cost_avg_ns.saturating_sub(seen_avg) as f64 / 1e6,
            cost_peak_ns.saturating_sub(seen_peak) as f64 / 1e6
        ),
    ));
    sections.push(s);

    // The trainer's own logs, then this panel's own build cost.
    let mut s = Vec::new();
    s.push((
        "Logs from Trainer".into(),
        if crate::settings::logs_on() {
            "ON".into()
        } else {
            "OFF".into()
        },
    ));
    s.push((
        "Panel".into(),
        format!("{:.1} ms", p0.elapsed().as_secs_f32() * 1e3),
    ));
    sections.push(s);

    panel_frame(cmds, "Trainer Perf", &sections, true);
}

/// The two diagnostic panels' shared frame: a violet header band, the
/// label/value rows and the section separators, sized to the widest
/// text on the real glyph atlas. `right` anchors it to the picture's
/// right edge instead of the left margin.
fn panel_frame(
    cmds: &mut Vec<crate::overlay::Cmd>,
    title: &str,
    sections: &[Vec<(String, String)>],
    right: bool,
) {
    use crate::overlay::Cmd;
    let pad = 14.0;
    let gap = 22.0;
    let line = 21.0;
    let mut label_w = 0.0f32;
    let mut value_w = 0.0f32;
    for section in sections {
        for (label, value) in section {
            label_w = label_w.max(text_w(label, 14.0));
            value_w = value_w.max(text_w(value, 14.0));
        }
    }
    let title_w = text_w(title, 15.0) * 1.15;
    let w = (pad + label_w + gap + value_w + pad).max(20.0 + title_w);
    let x = if right {
        let (ow, oh) = output_size().unwrap_or((1920, 1080));
        let wide = 1080.0 * (ow as f32 / oh.max(1) as f32);
        (wide - w - 24.0).max(24.0)
    } else {
        24.0
    };
    let value_x = x + pad + label_w + gap;
    let inner_w = w - 2.0 * pad;
    let rows: usize = sections.iter().map(Vec::len).sum();
    let seps = sections.len().saturating_sub(1) as f32;
    let h = 38.0 + line * rows as f32 + 19.0 * seps + 12.0;

    let mut y = 160.0;
    cmds.push(Cmd::Rect {
        x,
        y,
        w,
        h,
        colour: [10, 8, 16, 150],
    });
    // GTA6 violet header band.
    cmds.push(Cmd::Rect {
        x,
        y,
        w,
        h: 30.0,
        colour: [88, 36, 150, 190],
    });
    cmds.push(Cmd::Text {
        x: x + 12.0,
        y: y + 7.0,
        text: title.into(),
        size: 15.0,
        colour: [255, 220, 190, 255],
    });
    y += 38.0;
    for (si, section) in sections.iter().enumerate() {
        for (label, value) in section {
            row(cmds, x + pad, y, value_x, label, value);
            y += line;
        }
        if si + 1 < sections.len() {
            y += 6.0;
            separator(cmds, x + pad, y, inner_w);
            y += 13.0;
        }
    }
}

/// The first time the menu opens it says how to open it next time; a
/// marker in the actions folder keeps the note to once, ever.
fn welcome_once(menu: &mut crate::model::Menu) {
    let marker = crate::settings::dir().join("welcomed");
    if marker.exists() {
        return;
    }
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&marker, b"seen").is_ok() {
        menu.set_notice(Some("F4 / Insert - or RB + A - trainer".into()));
    }
}

/// The menu, its backend and the fonts at the scale painted last.
pub struct App {
    pub menu: Menu,
    pub backend: CptnTrainer,
    fonts: Option<Fonts>,
    source: Box<dyn FontSource + Send>,
    last: Option<(View, f32, u32)>,
    painted_at: Option<Instant>,
    /// What the New PC mouse hovers (the sidebar, the back button, the
    /// page arrows — the parts the view does not carry): a change
    /// repaints.
    hover: u32,
    /// The generation of the Lua mods' pages the menu was made from.
    mods_seen: u64,
}

impl App {
    pub fn new(source: Box<dyn FontSource + Send>) -> App {
        // The menu's tongue first: the pages build translated.
        #[cfg(not(test))]
        {
            let saved = crate::settings::Settings::load();
            if let Some(key) = saved.text("menu.language") {
                crate::lang::set_index(crate::lang::from_key(key));
            }
        }
        #[allow(unused_mut)]
        let mut menu = Menu::new(pages_with_mods(), VISIBLE);
        // The favourites the settings file kept (not under `cargo test`).
        #[cfg(not(test))]
        {
            let saved = crate::settings::Settings::load();
            let favourites = saved.strings("menu.favourites");
            if !favourites.is_empty() {
                menu.set_favourites(&favourites.iter().map(String::as_str).collect::<Vec<_>>());
            }
        }
        App {
            mods_seen: crate::mods::generation(),
            menu,
            backend: CptnTrainer::new(Box::new(Player::default())),
            fonts: None,
            source,
            last: None,
            painted_at: None,
            hover: 0,
        }
    }

    /// Takes in the Lua mods' pages if they changed; whether they did.
    pub fn refresh_mods(&mut self) -> bool {
        let now = crate::mods::generation();
        if now == self.mods_seen {
            return false;
        }
        self.mods_seen = now;
        self.menu.replace_pages(pages_with_mods(), MODS + 1);
        true
    }

    /// Applies `input`; whether something changed.
    pub fn handle(&mut self, input: Input) -> bool {
        self.menu.handle(input, &mut self.backend)
    }

    /// A new picture if the view or the scale changed since the last.
    pub fn repaint(&mut self, scale: f32) -> Option<Layers> {
        let view = self.menu.view(&self.backend);
        // The New PC picture still moving paints again though nothing changed.
        if !(knobs::pc_layout() && crate::paint::pc_animating())
            && self
                .last
                .as_ref()
                .is_some_and(|(v, s, h)| *v == view && *s == scale && *h == self.hover)
        {
            return None;
        }
        if self.fonts.as_ref().is_none_or(|f| f.scale != scale) {
            self.fonts = Some(Fonts::new(&*self.source, scale));
        }
        let layers = paint(&view, self.fonts.as_ref()?);
        self.last = Some((view, scale, self.hover));
        self.painted_at = Some(Instant::now());
        Some(layers)
    }
}

/// The system's fonts where there are, else the dot font.
pub fn system_fonts() -> Box<dyn FontSource + Send> {
    #[cfg(windows)]
    return Box::new(crate::gdi::Gdi);
    #[cfg(not(windows))]
    Box::new(crate::font::Dots)
}

/// A picture of the menu after `inputs` (it is opened first), at `scale`:
/// for previews.
pub fn preview(inputs: &[Input], scale: f32) -> Layers {
    let mut app = App::new(system_fonts());
    app.handle(Input::Toggle);
    for &i in inputs {
        app.handle(i);
    }
    app.repaint(scale).expect("a first picture")
}

/// A diagnostic line in `CptnTrainer.log` (menu thread events),
/// only while the Logs toggle is on.
#[cfg(windows)]
pub(crate) fn diag(line: &str) {
    if !crate::settings::logs_on() {
        return;
    }
    use std::io::Write as _;
    let path = crate::settings::log_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let s = t.as_secs();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(
            f,
            "{:02}:{:02}:{:02}.{:03} menu: {line}",
            s / 3600 % 24,
            s / 60 % 60,
            s % 60,
            t.subsec_millis()
        );
    }
}

/// Once per run: every `VICTORY_*` (and a few renderer-ish) variable of
/// this process's environment, and the config-looking files next to the
/// injected exe — the live sources the details panel can read, dumped so
/// the log shows what is actually there.
#[cfg(windows)]
fn diag_env() {
    let mut vars: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| {
            let k = k.to_ascii_uppercase();
            k.contains("CPTNTRAINER")
                || k.contains("VICTORY")
                || k.contains("DLSS")
                || k.contains("FSR")
                || k.contains("RES")
        })
        .collect();
    vars.sort();
    for (k, v) in vars {
        diag(&format!("env {k}={v}"));
    }
    // The injected exe's own folder: config files the game may keep.
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if let Some(dir) = exe.parent() {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                if [".ini", ".cfg", ".json", ".txt", ".yaml", ".toml"]
                    .iter()
                    .any(|ext| name.ends_with(ext))
                {
                    diag(&format!(
                        "game dir file: {}",
                        e.file_name().to_string_lossy()
                    ));
                }
            }
        }
    }
}

/// The OS's name, version and build from the registry
/// (`SOFTWARE\Microsoft\Windows NT\CurrentVersion`).
#[cfg(windows)]
fn os_version() -> String {
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    let path: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let query = |key: windows_sys::Win32::System::Registry::HKEY, name: &str| -> String {
        let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf = [0u16; 128];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: plain registry queries on an open key.
        unsafe {
            if RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            ) != 0
            {
                return String::new();
            }
        }
        let n = (len as usize / 2).min(buf.len());
        String::from_utf16_lossy(&buf[..n])
            .trim_matches('\0')
            .trim()
            .to_owned()
    };
    // SAFETY: opens the key read-only.
    let mut key = std::ptr::null_mut();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut key) } != 0 {
        return String::new();
    }
    let product = query(key, "ProductName");
    let display = query(key, "DisplayVersion");
    let build = query(key, "CurrentBuild");
    // SAFETY: closes the key opened above.
    unsafe { RegCloseKey(key) };
    let mut os = product;
    if !display.is_empty() {
        os.push(' ');
        os.push_str(&display);
    }
    if !build.is_empty() {
        os.push_str(&format!(" ({build})"));
    }
    os
}

/// Once per run: the machine's components for the log — the same
/// figures the details panel shows, so every log carries what it ran on.
#[cfg(windows)]
fn diag_hw() {
    let c = crate::sysinfo::components();
    let mut parts = Vec::new();
    let os = os_version();
    if !os.is_empty() {
        parts.push(os);
    }
    if !c.cpu_name.is_empty() {
        parts.push(format!("CPU {} ({}c)", c.cpu_name, c.cpu_cores));
    }
    if !c.gpu_name.is_empty() {
        parts.push(format!("GPU {} ({:.0} GB VRAM)", c.gpu_name, c.gpu_vram_gb));
    }
    if c.ram_total_gb > 0.0 {
        let kind = if c.ram_kind.is_empty() {
            String::new()
        } else {
            format!(" {}", c.ram_kind)
        };
        let mts = if c.ram_mts != 0 {
            format!(" {} MT/s", c.ram_mts)
        } else {
            String::new()
        };
        parts.push(format!(
            "RAM {:.0} GB{}{} ({:.1} GB used)",
            c.ram_total_gb, kind, mts, c.ram_used_gb
        ));
    }
    if !parts.is_empty() {
        diag(&format!("hw: {}", parts.join(" | ")));
    }
}

/// The New PC layout's mouse: where it was, which buttons were down,
/// and the slider row a drag holds.
#[cfg(windows)]
#[derive(Default)]
struct PcMouse {
    last: Option<(i32, i32)>,
    left: bool,
    right: bool,
    middle: bool,
    /// The slider row a drag holds and the track position it shows.
    drag: Option<(usize, f64)>,
}

#[cfg(windows)]
impl PcMouse {
    /// Forgets everything: the menu closed or left the PC layout. A
    /// drag cut short sends nothing. The physical button states stay
    /// current, so a button already held outside does not become a fresh
    /// click when the cursor comes back.
    fn reset(&mut self, app: &mut App) {
        if self.drag.is_some() {
            app.menu.cancel_preview();
        }
        let left = Self::button(0, crate::input::VK_LBUTTON);
        let right = Self::button(1, crate::input::VK_RBUTTON);
        let middle = Self::button(2, 0x04);
        *self = PcMouse {
            left,
            right,
            middle,
            ..PcMouse::default()
        };
        knobs::set_cursor(None);
    }

    /// The hook's view of a mouse button when it runs, else the key state.
    fn button(bit: u8, vk: u8) -> bool {
        knobs::ll_button(bit).unwrap_or_else(|| crate::poll::down(vk))
    }

    /// One sample: hover, clicks, drags and the wheel, answered on the
    /// menu. Whether anything changed (a repaint is due).
    fn step(&mut self, app: &mut App) -> bool {
        use crate::input::{VK_LBUTTON, VK_RBUTTON};
        use crate::model::PcHit;
        let (Some(at), Some((sx, sy)), Some((w, h))) = (
            knobs::menu_at(),
            crate::poll::cursor_pos(),
            crate::paint::pc_size(),
        ) else {
            knobs::set_cursor(None);
            return false;
        };
        let (x, y) = (sx - at.0, sy - at.1);
        let over = x >= 0 && y >= 0 && x < w && y < h;
        knobs::set_cursor(over.then_some((x, y)));
        let moved = self.last != Some((x, y));
        self.last = Some((x, y));
        // The hook's view first: the presses it keeps from the title
        // never reach the key state.
        let on_title = knobs::title_under_mouse();
        let left = Self::button(0, VK_LBUTTON);
        let right = Self::button(1, VK_RBUTTON);
        let middle = Self::button(2, 0x04);
        let pressed = on_title && left && !self.left;
        let right_pressed = on_title && right && !self.right;
        let middle_pressed = on_title && middle && !self.middle;
        self.left = left;
        self.right = right;
        self.middle = middle;
        let mut changed = false;
        // A slider drag follows the mouse anywhere and only shows its
        // number; letting go sends it, once.
        if let Some((row, f)) = self.drag {
            if !left {
                self.drag = None;
                changed |= app.menu.mouse_slider(row, f, &mut app.backend);
            } else if moved && let Some(f) = crate::paint::pc_track(row, x) {
                self.drag = Some((row, f));
                changed |= app.menu.mouse_slider_preview(row, f);
            }
            knobs::take_wheel();
            return changed;
        }
        let hit = if over {
            crate::paint::pc_hit(x, y)
        } else {
            PcHit::Nothing
        };
        let hover = match hit {
            PcHit::Back => 1,
            PcHit::Page(down) => 2 + u32::from(down),
            PcHit::Rail(i) => 100 + i as u32,
            PcHit::Search => 4,
            _ => 0,
        };
        if hover != app.hover {
            app.hover = hover;
            changed = true;
        }
        if moved && let PcHit::Row(i) | PcHit::Slider(i, _) = hit {
            changed |= app.menu.mouse_hover(i);
        }
        if pressed {
            changed |= match hit {
                PcHit::Back => app.handle(Input::Back),
                PcHit::Rail(i) => app.menu.mouse_category(i, &mut app.backend),
                PcHit::Row(i) => app.menu.mouse_click(i, &mut app.backend),
                PcHit::Slider(i, f) => {
                    self.drag = Some((i, f));
                    app.menu.mouse_slider_preview(i, f)
                }
                PcHit::Page(down) => app.menu.mouse_page(down),
                PcHit::Search => app.menu.search_open(),
                PcHit::Nothing => false,
            };
        }
        // A right click goes back a page — never closes the menu.
        if right_pressed && over && app.menu.depth() > 0 {
            changed |= app.handle(Input::Back);
        }
        // The middle click stars the row under the pointer.
        if middle_pressed && let PcHit::Row(i) = hit {
            changed |= app.menu.mouse_hover(i);
            changed |= app.menu.toggle_favourite();
        }
        // The wheel steps the selection wherever the pointer is: the
        // title never sees it while this menu is open. It stops at the
        // page's ends — the arrows wrap, the wheel does not.
        let notches = knobs::take_wheel();
        for _ in 0..notches.unsigned_abs().min(10) {
            if !app.menu.mouse_wheel(notches < 0) {
                break;
            }
            changed = true;
        }
        changed
    }
}

/// The text entry's keys, as presses: letters, digits, space, Backspace
/// and Escape on the keyboard; Ctrl+F opens the search, F2 renames the
/// row, H stars it; on the pad the right-stick click stars it.
#[cfg(windows)]
struct TextKeys {
    down: [bool; 256],
    pad: u16,
    primed: bool,
    keys_stale: bool,
}

#[cfg(windows)]
impl Default for TextKeys {
    fn default() -> Self {
        TextKeys {
            down: [false; 256],
            pad: 0,
            primed: false,
            keys_stale: false,
        }
    }
}

#[cfg(windows)]
impl TextKeys {
    const VK_ESCAPE: u8 = 0x1B;
    const VK_SPACE: u8 = 0x20;
    const VK_CONTROL: u8 = 0x11;
    const VK_F2: u8 = 0x71;
    const VK_MINUS: u8 = 0xBD;

    fn edge(&mut self, vk: u8) -> bool {
        let now = crate::poll::down(vk);
        let was = std::mem::replace(&mut self.down[vk as usize], now);
        now && !was
    }

    /// Catches every tracked key edge up with the physical state without
    /// acting on any of them.
    fn sync_keyboard(&mut self) {
        for vk in (b'0'..=b'9').chain(b'A'..=b'Z').chain([
            Self::VK_SPACE,
            Self::VK_MINUS,
            Self::VK_ESCAPE,
            Self::VK_F2,
            crate::input::VK_BACK,
        ]) {
            self.edge(vk);
        }
    }

    /// The menu is closed: the first sample after it opens is a baseline,
    /// never a press that was already held outside it.
    fn unprime(&mut self) {
        self.primed = false;
    }

    fn step(&mut self, app: &mut App, focused: bool, pad: u16) -> bool {
        if !self.primed {
            self.sync_keyboard();
            self.pad = pad;
            self.primed = true;
            self.keys_stale = false;
        }
        let mut changed = false;
        let pressed = pad & !self.pad;
        self.pad = pad;
        let typing = app.menu.entry_typing();
        if !typing && pressed & crate::input::PAD_R3 != 0 {
            changed |= app.menu.toggle_favourite();
        }
        // The left-stick click pins instead — the keep-across-restarts
        // mark, not the favourite's ordering one.
        if !typing && pressed & crate::input::PAD_L3 != 0 {
            changed |= app.menu.toggle_pin(&app.backend);
        }
        // Typing is the keyboard's: the pad writes nothing. Its B backs
        // out of an entry through the usual input path.
        if !focused {
            self.keys_stale = true;
            return changed;
        }
        if self.keys_stale {
            self.sync_keyboard();
            self.keys_stale = false;
        }
        let ctrl = crate::poll::down(Self::VK_CONTROL);
        if ctrl && self.edge(b'F') {
            return app.menu.search_open() | changed;
        }
        // A bare H stars the row — the edge is not consumed while typing,
        // so the letter still writes into a rename or the search. F is the
        // game's own again.
        if !typing && self.edge(b'H') {
            changed |= app.menu.toggle_favourite();
        }
        // A bare J pins the row — same deal as H: never consumed while
        // typing, so the letter still writes into the search or a rename.
        if !typing && self.edge(b'J') {
            changed |= app.menu.toggle_pin(&app.backend);
        }
        if self.edge(Self::VK_F2) {
            changed |= app.menu.rename_selected(&app.backend);
        }
        if !typing {
            // Keep the edges current so a held key does not type at once.
            self.sync_keyboard();
            return changed;
        }
        let shift = crate::poll::down(0x10);
        for vk in (b'0'..=b'9').chain(b'A'..=b'Z') {
            if self.edge(vk) && !ctrl {
                let c = vk as char;
                changed |= app
                    .menu
                    .entry_char(if shift { c } else { c.to_ascii_lowercase() });
            }
        }
        if self.edge(Self::VK_SPACE) {
            changed |= app.menu.entry_char(' ');
        }
        if self.edge(Self::VK_MINUS) {
            changed |= app.menu.entry_char(if shift { '_' } else { '-' });
        }
        if self.edge(crate::input::VK_BACK) && !app.menu.entry_backspace() {
            changed |= app.handle(Input::Back);
        } else {
            changed |= app.menu.entry_typing() != typing;
        }
        if self.edge(Self::VK_ESCAPE) {
            changed |= app.menu.entry_cancel();
        }
        changed
    }
}

/// The thread: samples, moves, paints.
#[cfg(windows)]
fn run() {
    diag("menu thread up");
    diag_env();
    diag_hw();
    let mut app = App::new(system_fonts());
    if opens_at_start(std::env::var_os("CPTNTRAINER_MENU_OPEN").as_deref()) {
        app.handle(Input::Toggle);
    }
    let mut keys = Keys::default();
    let mut pads = crate::poll::Pads::default();
    let mut version = 0u64;
    let mut was_open = false;
    let mut last_preset_chord = None;
    let mut mouse = PcMouse::default();
    let mut text = TextKeys::default();
    loop {
        if quit_requested() {
            // A pinned value changed in the debounce's last breath still
            // owes the file its write — the loop is leaving, do it now.
            crate::pins::flush_final();
            crate::game::flush_npc_shape_final();
            return;
        }
        let now = Instant::now();
        // The keyboard is read with one of our windows in front, and not
        // while something else of ours has it (the F1 settings menu).
        let focused = crate::poll::focused() && !knobs::keyboard_elsewhere();
        let pad = pads.buttons();
        let mut changed = false;
        // Losing the foreground means the player clicked or alt-tabbed away:
        // close the menu at once so the next click on the title belongs to
        // the game, rather than first having to dismiss a still-open overlay.
        if app.menu.is_open() && !crate::poll::focused() {
            changed |= app.menu.close();
        }
        // The text entry (search, rename): its keys first, kept from the
        // menu's own navigation — Backspace deletes instead of going back.
        if app.menu.is_open() {
            changed |= text.step(&mut app, focused, pad);
        } else {
            text.unprime();
        }
        let preset_chord = focused
            .then(|| {
                preset_for_chord(
                    crate::poll::down(0x75), // F6
                    [
                        crate::poll::down(b'1'),
                        crate::poll::down(b'2'),
                        crate::poll::down(b'3'),
                    ],
                )
            })
            .flatten();
        if preset_chord != last_preset_chord {
            if !app.menu.is_open() && !knobs::keyboard_elsewhere() {
                if let Some(id) = preset_chord {
                    let notice = match app.backend.set(id, Value::None) {
                        Ok(Some(notice)) => notice,
                        Ok(None) => format!("{} preset applied.", &id[7..]),
                        Err(error) => error,
                    };
                    knobs::show_notice(notice);
                }
            }
            last_preset_chord = preset_chord;
        }
        let typing = app.menu.entry_typing();
        knobs::set_typing(typing);
        if crate::emotewheel::take_close_menu_request() && app.menu.is_open() {
            changed |= app.menu.close();
        }
        {
            let (out_w, out_h) = output_size().unwrap_or((1920, 1080));
            crate::emotewheel::tick_input(
                app.menu.is_open() || typing || knobs::keyboard_elsewhere(),
                out_w as i32,
                out_h as i32,
                pad,
                pads.sticks(),
            );
        }
        let held = if focused {
            Held::of_keys(
                crate::poll::held_keys().filter(|&vk| !(typing && vk == crate::input::VK_BACK)),
            )
        } else if app.menu.is_open()
            && crate::poll::cursor_pos().is_some_and(|(cx, cy)| {
                knobs::in_game_rect(cx, cy).unwrap_or(false)
            })
        {
            // Another window has the keyboard, but the cursor is back on
            // the title: the toggle keys alone still answer, so F4 closes
            // the menu — everything else stays the foreign window's, so
            // typing there never navigates here.
            Held::of_keys(
                crate::poll::held_keys()
                    .filter(|&vk| vk == crate::input::VK_F4 || vk == crate::input::VK_INSERT),
            )
        } else {
            Held::default()
        };
        let held = held.union(Held::of_pad(pad));
        for input in keys.step(held, now) {
            changed |= app.handle(input);
        }
        changed |= app.refresh_mods();
        if let Some(favs) = app.menu.take_favourites_changed() {
            crate::settings::write_through(|doc| {
                doc.set(
                    "menu.favourites",
                    toml::Value::Array(
                        favs.iter()
                            .map(|f| crate::settings::text(*f))
                            .collect(),
                    ),
                );
            });
        }
        // The shop follows the car only while one of its rows shows.
        crate::vehshop::VIEWING.store(
            is_open()
                && app.menu.selected().is_some_and(|i| {
                    i.id.starts_with("vshop.") || i.id.starts_with("go.vshop.")
                }),
            std::sync::atomic::Ordering::Relaxed,
        );
        // Entering the editor closes the menu: the keys are the editor's.
        if crate::spooner::take_close_menu() && app.menu.close() {
            changed = true;
        }
        // The visual changed: the tree's conditional items are rebuilt.
        if knobs::take_tree_stale()
            || crate::vehshop::DIRTY.swap(false, std::sync::atomic::Ordering::Relaxed)
            || crate::spooner::DIRTY.swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            app.menu
                .refresh_pages(crate::tree::pages_with_mods(), MODS + 1);
            changed = true;
        }
        // The New PC layout's mouse, while it is open and the cursor is
        // on the title's window. The foreground focus does not matter:
        // the overlay is topmost, so hovering it always answers — even
        // after clicking another window and coming back, which never
        // returns the focus by itself. A click meant for a foreign
        // window covering the point is filtered inside the step by the
        // hook's z-order verdict.
        let mouse_here = crate::poll::cursor_pos().is_some_and(|(cx, cy)| {
            knobs::in_game_rect(cx, cy).unwrap_or(false)
        });
        if app.menu.is_open() && knobs::pc_layout() && mouse_here {
            changed |= mouse.step(&mut app);
        } else {
            mouse.reset(&mut app);
            if !crate::emotewheel::wheel_open() && !crate::emotewheel::locker_open() {
                knobs::take_wheel();
            }
        }
        let open = app.menu.is_open();
        if open != was_open {
            // The menu-open slow motion engages or lets go (the world's
            // half/quarter/paused speed while the menu is up).
            crate::game::menu_visibility(open);
        }
        if open && !was_open {
            welcome_once(&mut app.menu);
            diag("menu open");
        } else if !open && was_open {
            diag("menu closed");
            // The pad buttons still down — RB + A — stay hidden
            // from the title until let go: the press that closed the
            // menu must not reach the game.
            crate::input::pad_closed(pad);
        }
        was_open = open;
        if !open {
            crate::input::pad_linger_tick(pad);
        }
        // Closed: presents stop drawing at once. Opened: once its picture
        // is painted (below), so no present shows the one from last time.
        if !open && is_open() {
            knobs::set_work(knobs::DRAW, false);
        }
        if open {
            // Things change behind the menu too (F3, a screenshot saved):
            // looked at twice a second.
            let stale = app
                .painted_at
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(500));
            if changed
                || stale
                || (knobs::pc_layout() && crate::paint::pc_animating())
                || app
                    .last
                    .as_ref()
                    .is_some_and(|(_, s, _)| *s != scale_for(HEIGHT.load(Ordering::Relaxed)))
            {
                if let Some(layers) = app.repaint(scale_for(HEIGHT.load(Ordering::Relaxed))) {
                    version += 1;
                    *PAINTED.lock().unwrap_or_else(|e| e.into_inner()) =
                        (version, Some(Arc::new(layers)));
                } else {
                    app.painted_at = Some(Instant::now());
                }
            }
            if !is_open() {
                knobs::set_work(knobs::DRAW, true);
            }
        }
        // A pinned value that moved settles, then writes through once.
        crate::pins::flush();
        crate::game::flush_npc_shape();
        // The New PC menu follows the mouse: a faster beat while it is up.
        let beat = match (open, knobs::pc_layout()) {
            (true, true) => 4,
            (true, false) => 8,
            _ => 16,
        };
        std::thread::sleep(Duration::from_millis(beat));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speedo_gear_labels_follow_the_vehicle_selector() {
        assert_eq!(speedo_gear_text(0), "R");
        assert_eq!(speedo_gear_text(-1), "N");
        assert_eq!(speedo_gear_text(crate::game::SPEEDO_GEAR_DRIVE), "D");
        assert_eq!(speedo_gear_text(1), "1");
        assert_eq!(speedo_gear_text(8), "8");
    }

    #[test]
    fn a_preview_is_painted_and_repaints_only_on_change() {
        let mut app = App::new(Box::new(crate::font::Dots));
        app.handle(Input::Toggle);
        assert!(app.repaint(1.0).is_some());
        assert!(app.repaint(1.0).is_none());
        app.handle(Input::Down);
        let l = app.repaint(1.0).unwrap();
        assert_eq!((l.highlight, l.rows), (1, 11));
        assert!(app.repaint(1.5).is_some(), "a new scale paints again");
    }

    #[test]
    fn only_one_asks_for_the_menu_open_at_start() {
        use std::ffi::OsStr;
        assert!(opens_at_start(Some(OsStr::new("1"))));
        assert!(!opens_at_start(Some(OsStr::new("0"))));
        assert!(!opens_at_start(Some(OsStr::new(""))));
        assert!(!opens_at_start(None));
        // What the thread does then: the first page, open, painted.
        let mut app = App::new(Box::new(crate::font::Dots));
        app.handle(Input::Toggle);
        assert!(app.menu.is_open() && app.menu.depth() == 0);
        assert_eq!(app.repaint(1.0).map(|l| l.page), Some(0));
    }

    #[test]
    fn closed_menu_preset_chords_require_f6_and_one_number() {
        assert_eq!(
            preset_for_chord(true, [true, false, false]),
            Some("preset.drive")
        );
        assert_eq!(
            preset_for_chord(true, [false, true, false]),
            Some("preset.chaos")
        );
        assert_eq!(
            preset_for_chord(true, [false, false, true]),
            Some("preset.calm")
        );
        assert_eq!(preset_for_chord(false, [true, false, false]), None);
        assert_eq!(preset_for_chord(true, [true, true, false]), None);
        assert_eq!(preset_for_chord(true, [false, false, false]), None);
    }

    #[test]
    fn scale_follows_the_picture() {
        let _one = knobs::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        knobs::MENU_SCALE.set(1.0);
        assert_eq!(scale_for(2160), 2.0);
        assert_eq!(scale_for(1080), 1.0);
    }
}
