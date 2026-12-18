// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Reading input without the title's help: the real `GetAsyncKeyState`, XInput and Windows
//! Gaming Input readers, and the focus and cursor queries.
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

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId,
};

use crate::input::KEYS;

/// The real `GetAsyncKeyState`/`XInputGetState` addresses, told by the
/// DLL's input hooks: the game's import slots are detoured while the
/// menu is open, so the menu must call the real functions itself.
static REAL_GAKS: AtomicUsize = AtomicUsize::new(0);
static REAL_XINPUT: AtomicUsize = AtomicUsize::new(0);

/// Remembers the real input functions (0: none yet).
pub fn set_real_inputs(gaks: usize, xinput: usize) {
    REAL_GAKS.store(gaks, Ordering::Relaxed);
    REAL_XINPUT.store(xinput, Ordering::Relaxed);
}

/// `GetAsyncKeyState`'s real address when the hooks gave it, else the
/// import (unhooked).
/// # Safety
/// A plain query, like `GetAsyncKeyState` itself.
unsafe fn gak(vk: i32) -> i16 {
    let real = REAL_GAKS.load(Ordering::Relaxed);
    unsafe {
        if real != 0 {
            let f: unsafe extern "system" fn(i32) -> i16 = std::mem::transmute(real);
            return f(vk);
        }
        GetAsyncKeyState(vk)
    }
}

/// `XInputGetState`'s real address when the hooks gave it, else the
/// import (unhooked).
/// # Safety
/// `state` must hold an `XINPUT_STATE`, as for `XInputGetState`.
unsafe fn xinput(index: u32, state: *mut XINPUT_STATE) -> u32 {
    let real = REAL_XINPUT.load(Ordering::Relaxed);
    unsafe {
        if real != 0 {
            let f: unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32 =
                std::mem::transmute(real);
            return f(index, state);
        }
        XInputGetState(index, state)
    }
}

/// Whether the window in front is one of this process's.
pub fn focused() -> bool {
    let mut process = 0;
    // SAFETY: plain queries; a null window gives process 0.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
        process == GetCurrentProcessId()
    }
}

/// Whether virtual key `vk` is down: the key state, or the keyboard
/// hook's view — a press the hook keeps from the title is missing from
/// the key state, but it is still the menu's own press.
pub fn down(vk: u8) -> bool {
    // SAFETY: a plain query.
    let state = unsafe { gak(i32::from(vk)) } < 0;
    state || crate::knobs::ll_key(vk)
}

/// The mouse pointer's place on the screen.
pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: a plain query into a local.
    (unsafe { GetCursorPos(&mut at) } != 0).then_some((at.x, at.y))
}

/// The menu's keys that are down.
pub fn held_keys() -> impl Iterator<Item = u8> {
    KEYS.iter().map(|(vk, _)| *vk).filter(|&vk| down(vk))
}

/// The Windows.Gaming.Input backend. WinRT is initialised lazily on
/// the first poll of each thread that reads pads — the automatic
/// detection's half of it runs on the scanner thread, never the
/// input one. Microsoft's own pads are never read raw here: their
/// HID order is the Xbox protocol's and XInput already serves them.
/// Every failure (the runtime missing, no pad, a dead one) reads as
/// "no pad": nothing here may panic inside the game.
pub(crate) mod wgi {
    use std::cell::Cell;

    use windows::Gaming::Input::{GameControllerSwitchPosition, RawGameController};
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

    thread_local! {
        /// Whether this thread's COM/WinRT init was tried and how it
        /// ended (tried always — a failure is not retried every frame).
        static COM: Cell<Option<bool>> = const { Cell::new(None) };
    }

    /// COM/WinRT ready on this thread. `RPC_E_CHANGED_MODE` — the game
    /// already made the thread single-threaded — is fine: the gamepad
    /// classes activate from either apartment.
    fn ready() -> bool {
        COM.with(|com| {
            if let Some(ok) = com.get() {
                return ok;
            }
            // SAFETY: a plain per-thread initialisation; no balancing
            // uninit — Windows reclaims it with the thread.
            const RPC_E_CHANGED_MODE: i32 = -2147417850;
            let ok = match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
                Ok(()) => true,
                Err(e) => e.code().0 == RPC_E_CHANGED_MODE,
            };
            com.set(Some(ok));
            ok
        })
    }

    /// The XInput-layout button bits (`XINPUT_GAMEPAD_*` values) for one
    /// raw HID reading — the menu speaks one button language.
    ///
    /// `RawGameController` reports the buttons in the pad's fixed HID
    /// order. Sony's pads (DualSense 054C:0CE6, DualSense Edge 054C:0DF2,
    /// DualShock 4) are: square, cross, circle, triangle, L1, R1, L2, R2,
    /// share, options, L3, R3 — so cross is index 1. The common PC order
    /// (XInput pads included) has A, B, X, Y at 0-3 and the same shoulder,
    /// back/start and stick-click places; every other pad uses that.
    pub fn map_buttons(sony: bool, buttons: &[bool], switches: &[GameControllerSwitchPosition]) -> u16 {
        let mut out = 0u16;
        let b = |i: usize| buttons.get(i).copied().unwrap_or(false);
        // Sony: cross 1, circle 2, square 0, triangle 3. Others: A 0, B 1, X 2, Y 3.
        let (a, bb, x, y) = if sony { (1, 2, 0, 3) } else { (0, 1, 2, 3) };
        if b(a) {
            out |= 0x1000;
        }
        if b(bb) {
            out |= 0x2000;
        }
        if b(x) {
            out |= 0x4000;
        }
        if b(y) {
            out |= 0x8000;
        }
        if b(4) {
            out |= 0x0100;
        }
        if b(5) {
            out |= 0x0200;
        }
        if b(8) {
            out |= 0x0020;
        }
        if b(9) {
            out |= 0x0010;
        }
        if b(10) {
            out |= 0x0040;
        }
        if b(11) {
            out |= 0x0080;
        }
        // The d-pad is a hat switch, not buttons: center or each of the
        // eight winds clockwise from up.
        if let Some(&pos) = switches.first() {
            use GameControllerSwitchPosition as S;
            const WINDS: [(GameControllerSwitchPosition, u16); 8] = [
                (S::Up, 0x0001),
                (S::UpRight, 0x0001 | 0x0008),
                (S::Right, 0x0008),
                (S::DownRight, 0x0008 | 0x0002),
                (S::Down, 0x0002),
                (S::DownLeft, 0x0002 | 0x0004),
                (S::Left, 0x0004),
                (S::UpLeft, 0x0004 | 0x0001),
            ];
            for (wind, bit) in WINDS {
                if pos == wind {
                    out |= bit;
                }
            }
        }
        out
    }

    /// One connected pad's mapped buttons and raw axes (axes normalized
    /// 0..1 by the runtime, in HID order: LX, LY, RX, RY, LT, RT).
    fn read_pads() -> Option<Vec<(u16, u16, [f64; 8])>> {
        if !ready() {
            return None;
        }
        let pads = RawGameController::RawGameControllers().ok()?;
        let mut out = Vec::new();
        for i in 0..pads.Size().unwrap_or(0) {
            let Ok(pad) = pads.GetAt(i) else { continue };
            let bn = pad.ButtonCount().unwrap_or(0);
            let an = pad.AxisCount().unwrap_or(0);
            let sn = pad.SwitchCount().unwrap_or(0);
            // A negative or absurd count must never reach the slicing
            // below: this runs inside the game, nothing here may panic.
            if !(0..=32).contains(&bn)
                || !(0..=8).contains(&an)
                || !(0..=2).contains(&sn)
                || (bn == 0 && an == 0)
            {
                continue;
            }
            let (bn, sn) = (bn as usize, sn as usize);
            let mut buttons = [false; 32];
            let mut switches = [GameControllerSwitchPosition::Center; 2];
            let mut axes = [0.0f64; 8];
            // The runtime fills the first counts and asks for arrays at
            // least that long: the full fixed arrays are valid even for a
            // pad with no switch or no axis at all, where an exactly sized
            // empty slice could be refused instead.
            if pad
                .GetCurrentReading(&mut buttons, &mut switches, &mut axes)
                .is_err()
            {
                continue;
            }
            // Axes the pad does not have must read as a resting
            // stick, not a full deflection: the scan's input test
            // must never fire on padding.
            for axis in axes.iter_mut().take(4).skip(an as usize) {
                *axis = 0.5;
            }
            let vid = pad.HardwareVendorId().unwrap_or(0);
            // Microsoft's own pads are XInput pads: their raw HID
            // order is the Xbox protocol's, not the PC one this
            // backend speaks, and XInput already serves them
            // correctly — reading them here would only ever add
            // scrambled phantom bits. They are never read raw.
            if vid == 0x045E {
                continue;
            }
            // Sony's vendor id: its pads keep their own fixed button
            // order; everything else is read with the common PC one.
            out.push((vid, map_buttons(vid == 0x054C, &buttons[..bn], &switches[..sn]), axes));
        }
        Some(out)
    }

    /// A stick or trigger's value reshaped like XInput's deadzone
    /// handling: inside the zone zero, beyond it rescaled over what
    /// is left — the menu behaves the same whatever the backend.
    /// `zone` is the fraction (XInput's stick zone is about 0.24,
    /// the triggers' about 0.12).
    pub fn deadzone(v: f64, zone: f64) -> f32 {
        let a = v.abs();
        if a <= zone {
            return 0.0;
        }
        let scaled = ((a - zone) / (1.0 - zone)).min(1.0);
        (if v < 0.0 { -scaled } else { scaled }) as f32
    }

    /// The pads XInput cannot see — Sony's and Nintendo's vendor
    /// ids — scanned once: their buttons OR-ed, and whether any of
    /// them shows input right now, a button down or a stick or a
    /// trigger past its deadzone. `None` while no such pad answers:
    /// the raw enumeration also lists the XInput pads, and those
    /// must never count as a reason to leave XInput.
    fn scan_non_xinput() -> Option<(u16, bool)> {
        let pads = read_pads()?;
        let mut bits = 0u16;
        let mut touched = false;
        let mut any = false;
        for (vid, b, axes) in &pads {
            // 054C Sony (DualSense, DualShock 4), 057E Nintendo (Switch Pro).
            if !matches!(vid, 0x054C | 0x057E) {
                continue;
            }
            any = true;
            bits |= b;
            let stick = axes[..4].iter().any(|v| (v * 2.0 - 1.0).abs() > 0.24);
            let trigger = axes[4..6].iter().any(|v| *v > 0.1176);
            if *b != 0 || stick || trigger {
                touched = true;
            }
        }
        any.then_some((bits, touched))
    }

    // The scanner thread: the WinRT enumeration can cost — the HID
    // stack answers in its own time, a sleepy Bluetooth pad worst of
    // all — so no scan of it may ever run on the menu's input thread,
    // where a stall would freeze the keyboard, the mouse and the pads
    // together. The thread below owns every automatic-scan read and
    // publishes each snapshot in one atomic; the input thread only
    // ever loads it. `SCAN_ENABLED` is the input thread's side: the
    // scan matters only while the backend is undefined — locked or
    // forced, the scanner idles.
    const SCAN_PRESENT: usize = 1 << 16;
    const SCAN_TOUCHED: usize = 1 << 17;
    static SCAN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static SCAN_ENABLED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    /// The scanner's on switch, the input thread's side. Cheap to
    /// ask again.
    pub fn scan_enable(on: bool) {
        SCAN_ENABLED.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// The scanner thread's loop, spawned with the menu's threads so
    /// the uninject's shutdown joins it like the others.
    pub(crate) fn scanner() {
        loop {
            if crate::app::quit_requested() {
                return;
            }
            if SCAN_ENABLED.load(std::sync::atomic::Ordering::Relaxed) {
                let packed = match scan_non_xinput() {
                    Some((bits, touched)) => {
                        usize::from(bits)
                            | SCAN_PRESENT
                            | if touched { SCAN_TOUCHED } else { 0 }
                    }
                    None => 0,
                };
                SCAN.store(packed, std::sync::atomic::Ordering::Relaxed);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    /// The last published snapshot: (buttons, a pad XInput cannot see
    /// is there, one of them shows input). Never blocks — a plain load.
    pub fn scan_snapshot() -> (u16, bool, bool) {
        let packed = SCAN.load(std::sync::atomic::Ordering::Relaxed);
        (
            packed as u16,
            packed & SCAN_PRESENT != 0,
            packed & SCAN_TOUCHED != 0,
        )
    }

    /// Two stick readings as one, component by component: the larger
    /// magnitude wins. A resting pad reads zero past its deadzone, so
    /// the pad in play carries every axis it moves — merging an idle
    /// pad never eats the active one's input.
    pub fn merge_sticks(
        a: (f32, f32, f32, f32, f32, f32),
        b: (f32, f32, f32, f32, f32, f32),
    ) -> (f32, f32, f32, f32, f32, f32) {
        let pick = |x: f32, y: f32| {
            if x.abs() >= y.abs() {
                x
            } else {
                y
            }
        };
        (
            pick(a.0, b.0),
            pick(a.1, b.1),
            pick(a.2, b.2),
            pick(a.3, b.3),
            pick(a.4, b.4),
            pick(a.5, b.5),
        )
    }

    /// Every connected pad's buttons OR-ed. `None` when the runtime
    /// or the enumeration itself failed — the caller falls back to
    /// silence, not to the other backend.
    pub fn buttons() -> Option<u16> {
        let pads = read_pads()?;
        Some(pads.iter().fold(0u16, |all, (_, bits, _)| all | bits))
    }

    /// The first connected pad's sticks and triggers, normalized like
    /// the XInput path's. `None` while no pad answers.
    pub fn sticks() -> Option<(f32, f32, f32, f32, f32, f32)> {
        let pads = read_pads()?;
        let (_, _, axes) = pads.into_iter().next()?;
        // The runtime normalizes every axis to 0..1, sticks resting at
        // 0.5 and up/left low. XInput speaks -1..1 with up positive, so
        // the Y axes flip. The XInput stick deadzone is 7849/32767, the
        // triggers' 30/255 — the same feel as XInput.
        let stick = |v: f64| v * 2.0 - 1.0;
        let stick_y = |v: f64| 1.0 - v * 2.0;
        Some((
            deadzone(stick(axes[0]), 0.24),
            deadzone(stick_y(axes[1]), 0.24),
            deadzone(stick(axes[2]), 0.24),
            deadzone(stick_y(axes[3]), 0.24),
            deadzone(axes[4].clamp(0.0, 1.0), 0.1176),
            deadzone(axes[5].clamp(0.0, 1.0), 0.1176),
        ))
    }
}

/// Asking XInput about an empty slot is slow: looked at again this often.
const EMPTY_RECHECK: Duration = Duration::from_secs(1);

/// The pads' buttons, all slots together.
#[derive(Default)]
pub struct Pads {
    empty_until: [Option<Instant>; 4],
    /// The automatic scan ends for good at the first input on either
    /// side — the backend is defined. Its WinRT half runs on the
    /// scanner thread: nothing here ever waits on it.
    locked: bool,
}

impl Pads {
    /// The XInput slots' buttons OR-ed, and whether any of them shows
    /// input right now. Asking an empty slot is slow, so a silent one
    /// is left alone for a second.
    fn xinput_scan(&mut self) -> (u16, bool) {
        let mut all = 0u16;
        let mut touched = false;
        for slot in 0..4 {
            if self.empty_until[slot].is_some_and(|t| Instant::now() < t) {
                continue;
            }
            let mut state: XINPUT_STATE = XINPUT_STATE::default();
            // SAFETY: room for the state.
            if unsafe { xinput(slot as u32, &mut state) } != 0 {
                self.empty_until[slot] = Some(Instant::now() + EMPTY_RECHECK);
                continue;
            }
            let pad = &state.Gamepad;
            all |= pad.wButtons;
            // XINPUT_GAMEPAD_*_THUMB_DEADZONE is 7849; triggers 30.
            if pad.wButtons != 0
                || pad.sThumbLX.unsigned_abs() > 7849
                || pad.sThumbLY.unsigned_abs() > 7849
                || pad.sThumbRX.unsigned_abs() > 7849
                || pad.sThumbRY.unsigned_abs() > 7849
                || pad.bLeftTrigger > 30
                || pad.bRightTrigger > 30
            {
                touched = true;
            }
        }
        (all, touched)
    }

    pub fn buttons(&mut self) -> u16 {
        let mode = crate::knobs::pad_backend();
        let (mut all, touched) = self.xinput_scan();
        if mode == 1 {
            // The forced WinRT mode is a merger, not an exclusion:
            // XInput pads keep their correct mapping through XInput —
            // their raw HID order is the Xbox protocol's, never read
            // here — while the pads XInput cannot see answer through
            // the filtered WinRT read.
            wgi::scan_enable(false);
            return all | wgi::buttons().unwrap_or(0);
        }
        // The forced XInput mode: the automatic scan has nothing to
        // do — XInput is the whole story.
        if mode == 2 {
            wgi::scan_enable(false);
            return all;
        }
        // The automatic scan ends for good at the first input on
        // either side — the backend is defined. An XInput input locks
        // it at once: the pad is an XInput one, the other backend is
        // never read again. The lock is memory-only — XInput is the
        // default either way, nothing needs saving.
        if touched {
            self.locked = true;
        }
        if self.locked {
            wgi::scan_enable(false);
            return all;
        }
        // The scan only looks at pads XInput cannot see — an Xbox pad
        // must never count. It runs on the scanner thread: the reads
        // below are plain atomic loads, never a wait, whatever the
        // HID stack is doing. The pad already answers through the
        // merged bits, and its first input — a button, a stick, a
        // trigger — locks the backend for good. That lock is saved:
        // the next sessions start on the right backend directly.
        wgi::scan_enable(true);
        let (bits, _present, wgi_touched) = wgi::scan_snapshot();
        all |= bits;
        if wgi_touched {
            crate::knobs::set_pad_backend(1);
            crate::settings::save_current();
            wgi::scan_enable(false);
        }
        all
    }

    /// The first connected pad's sticks and triggers, normalized:
    /// (left x, left y, right x, right y, left trigger, right trigger),
    /// each -1..1 (triggers 0..1) with the XInput deadzones taken out.
    /// `None` while no pad is connected.
    pub fn sticks(&mut self) -> Option<(f32, f32, f32, f32, f32, f32)> {
        let xi = self.xinput_sticks();
        let mode = crate::knobs::pad_backend();
        if mode == 1 || (mode == 0 && (xi.is_none() || wgi::scan_snapshot().1)) {
            return match (xi, wgi::sticks()) {
                (Some(a), Some(b)) => Some(wgi::merge_sticks(a, b)),
                (a, None) => a,
                (None, b) => b,
            };
        }
        xi
    }

    /// The first XInput pad's sticks and triggers, normalized. `None`
    /// while no XInput pad answers.
    fn xinput_sticks(&mut self) -> Option<(f32, f32, f32, f32, f32, f32)> {
        let axis = |v: i16, dz: i16| -> f32 {
            let over = v.unsigned_abs().saturating_sub(dz as u16) as f32;
            let scale = (i16::MAX as u16 - dz as u16) as f32;
            let d = if scale > 0.0 { over / scale } else { 0.0 };
            if v < 0 { -d } else { d }
        };
        for slot in 0..4 {
            if self.empty_until[slot].is_some_and(|t| Instant::now() < t) {
                continue;
            }
            let mut state: XINPUT_STATE = XINPUT_STATE::default();
            // SAFETY: room for the state.
            if unsafe { xinput(slot as u32, &mut state) } != 0 {
                self.empty_until[slot] = Some(Instant::now() + EMPTY_RECHECK);
                continue;
            }
            let pad = &state.Gamepad;
            // XINPUT_GAMEPAD_*_THUMB_DEADZONE is 7849; triggers 30.
            return Some((
                axis(pad.sThumbLX, 7849),
                axis(pad.sThumbLY, 7849),
                axis(pad.sThumbRX, 7849),
                axis(pad.sThumbRY, 7849),
                (u16::from(pad.bLeftTrigger).saturating_sub(30) as f32) / 225.0,
                (u16::from(pad.bRightTrigger).saturating_sub(30) as f32) / 225.0,
            ));
        }
        None
    }
}


#[cfg(test)]
mod tests {
    use super::wgi;
    use windows::Gaming::Input::GameControllerSwitchPosition;

    fn pressed(indices: &[usize]) -> [bool; 32] {
        let mut b = [false; 32];
        for &i in indices {
            b[i] = true;
        }
        b
    }

    #[test]
    fn raw_buttons_map_to_xinput_bits() {
        let none = [GameControllerSwitchPosition::Center];
        // A generic pad: A and RB together are the menu's open chord
        // (0x1000 | 0x0200) at indexes 0 and 5.
        assert_eq!(
            wgi::map_buttons(false, &pressed(&[0, 5]), &none),
            0x1000 | 0x0200
        );
        // A Sony pad keeps its own fixed order: cross is index 1 and
        // R1 index 5, square index 0 is X, triangle index 3 is Y.
        assert_eq!(
            wgi::map_buttons(true, &pressed(&[1, 5]), &none),
            0x1000 | 0x0200
        );
        assert_eq!(wgi::map_buttons(true, &pressed(&[0]), &none), 0x4000);
        assert_eq!(wgi::map_buttons(true, &pressed(&[3]), &none), 0x8000);
        // The right-stick click reaches input.rs as R3 (the favourite
        // key) at index 11 on both layouts.
        assert_eq!(wgi::map_buttons(true, &pressed(&[11]), &none), 0x0080);
        assert_eq!(wgi::map_buttons(false, &pressed(&[11]), &none), 0x0080);
        // Nothing pressed: nothing mapped.
        assert_eq!(wgi::map_buttons(true, &pressed(&[]), &none), 0);
    }

    #[test]
    fn the_dpad_hat_maps_to_xinput_bits() {
        let pressed = [false; 32];
        assert_eq!(
            wgi::map_buttons(true, &pressed, &[GameControllerSwitchPosition::Up]),
            0x0001
        );
        assert_eq!(
            wgi::map_buttons(true, &pressed, &[GameControllerSwitchPosition::Left]),
            0x0004
        );
        // A diagonal is both winds at once; center is silence.
        assert_eq!(
            wgi::map_buttons(true, &pressed, &[GameControllerSwitchPosition::DownRight]),
            0x0002 | 0x0008
        );
        assert_eq!(
            wgi::map_buttons(true, &pressed, &[GameControllerSwitchPosition::Center]),
            0
        );
    }

    #[test]
    fn merged_sticks_the_active_pad_wins() {
        let rest = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        let play = (0.8, -0.6, 0.0, 0.0, 1.0, 0.0);
        // A resting pad contributes nothing: the one in play carries
        // every component it moves, sign included.
        assert_eq!(wgi::merge_sticks(rest, play), play);
        assert_eq!(wgi::merge_sticks(play, rest), play);
        // The stronger component wins field by field, not pad by pad.
        let other = (0.3, -0.9, 0.0, 0.0, 0.4, 0.0);
        assert_eq!(
            wgi::merge_sticks(play, other),
            (0.8, -0.9, 0.0, 0.0, 1.0, 0.0)
        );
    }

    #[test]
    fn deadzone_matches_xinput_feel() {
        // Inside the zone: silence.
        assert_eq!(wgi::deadzone(0.1, 0.24), 0.0);
        assert_eq!(wgi::deadzone(-0.2, 0.24), 0.0);
        // Full deflection stays full.
        assert_eq!(wgi::deadzone(1.0, 0.24), 1.0);
        assert_eq!(wgi::deadzone(-1.0, 0.24), -1.0);
        // Just past the zone rescales from zero, keeping the sign.
        let v = wgi::deadzone(0.5, 0.24);
        assert!(v > 0.0 && v < 0.5, "mid stick rescales, got {v}");
        assert!(wgi::deadzone(-0.5, 0.24) < 0.0);
    }
}
