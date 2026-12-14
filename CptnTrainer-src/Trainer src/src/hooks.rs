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

use std::ffi::c_void;
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};

use std::sync::atomic::AtomicU32;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::{
    PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::XboxController::XINPUT_STATE;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GWL_EXSTYLE, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
    GetWindowThreadProcessId, HC_ACTION, KBDLLHOOKSTRUCT, MSLLHOOKSTRUCT, PostThreadMessageW,
    SetWindowsHookExW,
    UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WS_EX_TRANSPARENT, WindowFromPoint,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

use crate::overlay::log;

/// `GetAsyncKeyState`'s real address, once found.
static REAL_GAKS: AtomicUsize = AtomicUsize::new(0);
/// `XInputGetState`'s real address, once found.
static REAL_XINPUT: AtomicUsize = AtomicUsize::new(0);
/// The menu's masked keys still held from before the menu closed:
/// bit `i` is `MASKED_VKS[i]`. A key that closed the menu (Enter,
/// Backspace) stays hidden from the game until it is let go — the
/// press that closed it must not reach the title.
static KEY_HOLD: AtomicU32 = AtomicU32::new(0);
/// The virtual keys the menu masks while open, as [`KEY_HOLD`] bits —
/// every key the menu reads while open, no exceptions: the arrows and
/// their number-pad twins (the classic trainer navigation), Enter,
/// Backspace, Delete, the browsing hotkeys (H stars, J pins, F2
/// renames) and the toggle keys themselves — the close's own F4 or
/// Insert is the menu's too, and Insert hidden while the menu is up
/// keeps a foreign overlay's menu (the scalers' key) from opening
/// under it. A key the menu consumes must never also reach the title;
/// everything else passes.
const MASKED_VKS: [i32; 18] = [
    0x08, 0x0D, 0x25, 0x26, 0x27, 0x28, 0x2E, // Back, Enter, arrows, Delete
    0x60, 0x62, 0x64, 0x65, 0x66, 0x68, // numpad 0, 2, 4, 5, 6, 8
    0x48, 0x4A, 0x71, // H, J, F2
    0x2D, 0x73, // Insert, F4
];
/// The pad buttons the menu masks while open that were down at the
/// close: they stay hidden until let go.
static PAD_HOLD: AtomicU16 = AtomicU16::new(0);
/// The pad buttons the menu consumes while open. Buttons it does not
/// consume — X, Y, LB, the sticks and triggers among them — still reach
/// the title.
const PAD_MASK: u16 = cptn_trainer_menu::input::PAD_MENU;
/// The mouse's buttons (left, right, middle, X1, X2): the New PC menu's
/// own while it is open.
const MOUSE_VKS: [i32; 5] = [0x01, 0x02, 0x04, 0x05, 0x06];
/// The real `SetCursorPos`, `ClipCursor` and `GetRawInputData`.
static REAL_SET_CURSOR: AtomicUsize = AtomicUsize::new(0);
static REAL_CLIP_CURSOR: AtomicUsize = AtomicUsize::new(0);
static REAL_RAW_INPUT: AtomicUsize = AtomicUsize::new(0);
static REAL_RAW_INPUT_BUFFER: AtomicUsize = AtomicUsize::new(0);
/// The user32 imports the New PC menu's mouse detours stand in for.
const MOUSE_HOOKS: [&str; 3] = ["SetCursorPos", "ClipCursor", "GetRawInputData"];

/// Points the imports at the detours (idempotent; [`ensure`] repeats it
/// while something is missing).
pub fn install() {
    ensure();
    install_mouse_ll();
    log("input hooks installed");
}

/// Again, for the modules loaded since (the pads' dll on its first use):
/// one pass patches every target, and already-patched slots are left alone,
/// so repeating it keeps late modules covered without rewriting them all.
pub fn ensure() {
    unsafe {
        let mut gaks = 0usize;
        let mut xinput = 0usize;
        let mut targets = [ImportTarget { name: "", detour: 0 }; 6];
        let mut target_count = 0usize;
        if let Some(addr) = proc("user32.dll", "GetAsyncKeyState") {
            gaks = addr;
            REAL_GAKS.store(addr, Ordering::Relaxed);
            targets[target_count] = ImportTarget {
                name: "GetAsyncKeyState",
                detour: gak_detour as *const () as usize,
            };
            target_count += 1;
        }
        for dll in [
            "xinput1_4.dll",
            "xinput1_3.dll",
            "xinput9_1_0.dll",
            "xinputuap.dll",
        ] {
            if let Some(addr) = proc(dll, "XInputGetState") {
                xinput = addr;
                REAL_XINPUT.store(addr, Ordering::Relaxed);
                targets[target_count] = ImportTarget {
                    name: "XInputGetState",
                    detour: xinput_detour as *const () as usize,
                };
                target_count += 1;
                break;
            }
        }
        // The New PC menu's mouse: the title must neither re-centre
        // nor confine the pointer, nor see its moves and clicks, while
        // that menu is open.
        let mut mouse_targets = [usize::MAX; 4];
        for (mouse_index, (name, real, detour)) in [
            (
                "SetCursorPos",
                &REAL_SET_CURSOR,
                set_cursor_detour as *const () as usize,
            ),
            (
                "ClipCursor",
                &REAL_CLIP_CURSOR,
                clip_cursor_detour as *const () as usize,
            ),
            (
                "GetRawInputData",
                &REAL_RAW_INPUT,
                raw_input_detour as *const () as usize,
            ),
            (
                "GetRawInputBuffer",
                &REAL_RAW_INPUT_BUFFER,
                raw_input_buffer_detour as *const () as usize,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(addr) = proc("user32.dll", name) {
                real.store(addr, Ordering::Relaxed);
                mouse_targets[mouse_index] = target_count;
                targets[target_count] = ImportTarget { name, detour };
                target_count += 1;
            }
        }
        let mut patched = [0usize; 6];
        patch_imports_many(&targets[..target_count], &mut patched[..target_count]);
        for (mouse_index, name) in ["SetCursorPos", "ClipCursor", "GetRawInputData", "GetRawInputBuffer"]
            .into_iter()
            .enumerate()
        {
            let target = mouse_targets[mouse_index];
            if target != usize::MAX && patched[target] == 0 {
                // The title resolves it dynamically: the detour never
                // fires and the lock survives — the unlock beat in
                // overlay.rs is what frees the pointer then.
                log(&format!("mouse hook: {name} patched no import — dynamic resolution likely"));
            }
        }
        // The menu reads the real functions itself: its own import slots
        // are detoured like everyone else's.
        cptn_trainer_menu::poll::set_real_inputs(gaks, xinput);
    }
}

/// Points every patched import slot back at the real functions — the
/// detours are this module's code and go with it, so they must not be
/// left behind.

/// The low-level mouse hook's handle and thread: the wheel and the
/// buttons' swallowing do not depend on how the title reads its mouse
/// (raw input, DirectInput) — the messages are seen before either.
static MOUSE_LL: AtomicUsize = AtomicUsize::new(0);
/// The low-level keyboard hook's handle: the menu's masked keys are
/// kept from the message path too while it is open — the port reads
/// the keyboard by raw input, but in-process overlays (frame
/// generation mods' menus and their like) hook the title's window and
/// read the WM_KEYDOWN stream instead. Unmasked there, the menu's own
/// Backspace opens a foreign menu under the player's hands.
static KB_LL: AtomicUsize = AtomicUsize::new(0);
static MOUSE_LL_TID: AtomicU32 = AtomicU32::new(0);
static MOUSE_LL_THREAD: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> =
    std::sync::Mutex::new(None);

/// The low-level mouse hook: Windows shows it every mouse event before
/// any window or raw input reader gets it. While the New PC menu is
/// open the whole mouse is the menu's — the title gets none of it:
/// - moves are kept from the title and the pointer is put there by
///   hand, so the camera stays still while the pointer travels;
/// - the buttons are kept too (their state is told to the menu, the
///   key state never sees them);
/// - the wheel steps the menu.
///
/// Closed, or in another layout, everything passes untouched.
/// The low-level keyboard hook: the message path's half of the input
/// masking the import detours already do for `GetAsyncKeyState` and raw
/// input. The swallowed set is exactly `gak_detour`'s — the typing keys
/// while text is entered, the menu keys while the menu is open — no
/// more: every other key still reaches the title's window, and the
/// port's own raw input path never reads messages at all. Suppressing
/// here does not touch the async key state, so the menu keeps reading
/// the real keys, and it does not touch raw input, so the title's own
/// input is unchanged. What loses the key presses is only the WndProc
/// stream — where in-process overlays (frame generation menus and the
/// like) listen: the trainer menu's keys are no longer theirs. Menu
/// closed, every event passes at the cost of two atomic reads.
#[inline(never)]
unsafe extern "system" fn keyboard_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: lparam is the hook's KBDLLHOOKSTRUCT.
        let keys = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let vk = keys.vkCode as i32;
        // Presses of the menu's keys die here; releases ALWAYS pass —
        // a key held when the menu opened must still deliver its
        // release to the title, or the title keeps it down forever
        // (the stuck-key bug this split exists to kill). An orphaned
        // release is a no-op in every input handler, a missing one is
        // a stuck key — the choice is not close.
        let release = keys.flags & 0x80 != 0; // LLKHF_UP
        if !release && menu_key_blocked(vk) {
            return 1;
        }
    }
    // SAFETY: standard hook chaining; the handle may be null.
    unsafe { CallNextHookEx(KB_LL.load(Ordering::Relaxed) as _, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use cptn_trainer_menu::knobs;
    if code == HC_ACTION as i32 {
        // SAFETY: lparam is the hook's MSLLHOOKSTRUCT.
        let mouse = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        let msg = wparam as u32;
        // The buttons' state is followed always: a press that began
        // before the menu opened ends right. The gesture bits cover
        // all five buttons; the menu reads them so a press the hook
        // keeps from the title never reaches the key state.
        let gesture = match msg {
            WM_LBUTTONDOWN => Some((0u32, true)),
            WM_LBUTTONUP => Some((0u32, false)),
            WM_RBUTTONDOWN => Some((1u32, true)),
            WM_RBUTTONUP => Some((1u32, false)),
            WM_MBUTTONDOWN => Some((2u32, true)),
            WM_MBUTTONUP => Some((2u32, false)),
            WM_XBUTTONDOWN => Some((if mouse.mouseData >> 16 == 2 { 4u32 } else { 3u32 }, true)),
            WM_XBUTTONUP => Some((if mouse.mouseData >> 16 == 2 { 4u32 } else { 3u32 }, false)),
            _ => None,
        };
        if let Some((bit, down)) = gesture {
            knobs::set_ll_button(bit as u8, down);
        }
        // Releases ALWAYS pass, whatever the press's fate was: a button
        // held when the menu opened (still firing, still aiming) must
        // deliver its release to the title or the title keeps it down
        // forever — the stuck-button bug. A release whose press was
        // swallowed is a harmless no-op in every input handler; a
        // missing release is a stuck button — the choice is not close.
        let is_release = matches!(gesture, Some((_, false)));
        // Only what truly lands on the title: WindowFromPoint answers
        // the window under the cursor in z-order, so a click for
        // another window floating over the game — the very click that
        // would focus it — passes. A fullscreen title with nothing in
        // the way owns the point and the menu keeps the mouse.
        //
        // The query costs real syscalls, and a mouse pours hundreds of
        // events a second into this hook: it runs ONLY while the menu
        // is open and the point is inside the title, and its verdict is
        // cached a few dozen milliseconds — z-order never moves at
        // mouse-event pace, and a click younger than that still sees
        // the window it aimed at. Menu closed, this hook costs two
        // atomics and nothing more.
        let mut swallow = false;
        if !is_release
            && knobs::pc_open()
            && knobs::in_game_rect(mouse.pt.x, mouse.pt.y) == Some(true)
        {
            let point_is_title = {
                use std::sync::atomic::AtomicI64;
                use std::time::Instant;
                // bit 0: the verdict; the rest: fresh while younger than 48 ms.
                static VERDICT: AtomicI64 = AtomicI64::new(-1);
                static AT: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
                let fresh = AT
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(48));
                let cached = VERDICT.load(Ordering::Relaxed);
                if fresh && cached >= 0 {
                    cached != 0
                } else {
                    let mut process = 0u32;
                    // SAFETY: plain queries; a null window gives process 0.
                    let verdict = unsafe {
                        let under = WindowFromPoint(POINT {
                            x: mouse.pt.x,
                            y: mouse.pt.y,
                        });
                        if !under.is_null() {
                            GetWindowThreadProcessId(under, &mut process);
                        }
                        if process == GetCurrentProcessId() {
                            true
                        } else if under.is_null() {
                            false
                        } else {
                            // A foreign window in the way only matters
                            // when it can answer the click. Click-through
                            // glass — the overlays of capture and tuning
                            // tools (WS_EX_TRANSPARENT) — never can: the
                            // click falls to the title beneath, so the
                            // menu keeps the mouse as if it were not there.
                            let style = GetWindowLongPtrW(under, GWL_EXSTYLE) as u32;
                            style & WS_EX_TRANSPARENT != 0
                        }
                    };
                    VERDICT.store(i64::from(verdict), Ordering::Relaxed);
                    *AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                    verdict
                }
            };
            knobs::set_title_under_mouse(point_is_title);
            swallow = point_is_title
                && matches!(
                    msg,
                    WM_MOUSEWHEEL
                        | WM_MOUSEHWHEEL
                        | WM_LBUTTONDOWN
                        | WM_RBUTTONDOWN
                        | WM_MBUTTONDOWN
                        | WM_XBUTTONDOWN
                );
        }
        if swallow {
            if msg == WM_MOUSEWHEEL {
                // The delta is the mouse data's high word, signed.
                let delta = ((mouse.mouseData >> 16) as u16) as i16;
                knobs::add_wheel(i32::from(delta));
            }
            return 1;
        }
    }
    // SAFETY: standard hook chaining; the handle may be null.
    unsafe { CallNextHookEx(MOUSE_LL.load(Ordering::Relaxed) as _, code, wparam, lparam) }
}

/// Starts the low-level mouse hook on its own pumped thread (its
/// callbacks need a message loop). Idempotent.
pub fn install_mouse_ll() {
    let mut thread = MOUSE_LL_THREAD.lock().unwrap_or_else(|e| e.into_inner());
    if thread.is_some() {
        return;
    }
    *thread = Some(std::thread::spawn(|| unsafe {
        let kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_ll_proc), std::ptr::null_mut(), 0);
        if kb_hook.is_null() {
            log("keyboard hook: SetWindowsHookExW failed");
        } else {
            KB_LL.store(kb_hook as usize, Ordering::Relaxed);
        }
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), std::ptr::null_mut(), 0);
        if hook.is_null() {
            log("mouse hook: SetWindowsHookExW failed");
        } else {
            MOUSE_LL.store(hook as usize, Ordering::Relaxed);
        }
        if hook.is_null() && kb_hook.is_null() {
            return;
        }
        MOUSE_LL_TID.store(
            windows_sys::Win32::System::Threading::GetCurrentThreadId(),
            Ordering::Relaxed,
        );
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
        if !hook.is_null() {
            UnhookWindowsHookEx(hook);
        }
        if !kb_hook.is_null() {
            UnhookWindowsHookEx(kb_hook);
        }
        MOUSE_LL.store(0, Ordering::Relaxed);
        KB_LL.store(0, Ordering::Relaxed);
        MOUSE_LL_TID.store(0, Ordering::Relaxed);
        cptn_trainer_menu::knobs::ll_gone();
    }));
}

/// Stops the low-level mouse hook and waits for its thread: nothing of
/// it may run once the module unloads.
pub fn uninstall_mouse_ll() {
    let Some(thread) = MOUSE_LL_THREAD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    else {
        return;
    };
    // The thread may not have its queue yet: asked again until it ends.
    while !thread.is_finished() {
        let tid = MOUSE_LL_TID.load(Ordering::Relaxed);
        if tid != 0 {
            // SAFETY: the hook thread's message loop answers WM_QUIT.
            unsafe { PostThreadMessageW(tid, WM_QUIT, 0, 0) };
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let _ = thread.join();
}

pub fn uninstall() {
    uninstall_mouse_ll();
    unsafe {
        let mut targets = [ImportTarget { name: "", detour: 0 }; 5];
        let mut target_count = 0usize;
        if let Some(addr) = proc("user32.dll", "GetAsyncKeyState") {
            targets[target_count] = ImportTarget {
                name: "GetAsyncKeyState",
                detour: addr,
            };
            target_count += 1;
        }
        for name in MOUSE_HOOKS {
            if let Some(addr) = proc("user32.dll", name) {
                targets[target_count] = ImportTarget {
                    name,
                    detour: addr,
                };
                target_count += 1;
            }
        }
        for dll in [
            "xinput1_4.dll",
            "xinput1_3.dll",
            "xinput9_1_0.dll",
            "xinputuap.dll",
        ] {
            if let Some(addr) = proc(dll, "XInputGetState") {
                targets[target_count] = ImportTarget {
                    name: "XInputGetState",
                    detour: addr,
                };
                target_count += 1;
                break;
            }
        }
        let mut restored = [0usize; 5];
        patch_imports_many(&targets[..target_count], &mut restored[..target_count]);
    }
}

/// `GetProcAddress` of `name` in the module `dll` (already loaded).
unsafe fn proc(dll: &str, name: &str) -> Option<usize> {
    let module = GetModuleHandleW(wide(dll).as_ptr());
    if module.is_null() {
        return None;
    }
    let c_name = std::ffi::CString::new(name).ok()?;
    let f = GetProcAddress(module, c_name.as_ptr() as *const u8);
    f.map(|f| f as usize)
}

/// `GetAsyncKeyState`, with the menu's own keys answering "up" while it
/// is open — the arrows, Enter, Backspace and Delete the menu navigates
/// with; every other key still reaches the game. The menu reads the real
/// function through `poll`'s own pointer. A masked key still held when
/// the menu closes stays "up" until it is let go, so the press that
/// closed the menu never reaches the title.
/// The keys the menu's text entry types: letters, digits, space, minus,
/// Escape and the modifiers — while a search or a rename is written,
/// none of them may walk or shoot in the title.
fn typing_key(vk: i32) -> bool {
    matches!(
        vk,
        0x10 | 0x11 | 0x1B | 0x20 | 0x30..=0x39 | 0x41..=0x5A | 0xA0..=0xA3 | 0xBD
    )
}

/// Whether Ctrl is physically down, read through the real
/// `GetAsyncKeyState` — the detour's own masking must never blind it.
fn ctrl_really_down() -> bool {
    let at = REAL_GAKS.load(Ordering::Relaxed);
    if at == 0 {
        return false;
    }
    let real: unsafe extern "system" fn(i32) -> i16 = unsafe { std::mem::transmute(at) };
    // SAFETY: a plain query of a virtual key.
    let state = unsafe { real(0x11) };
    state < 0
}

/// Whether this key is the menu's while the menu is open — the masking
/// decision every path (key state, raw input, messages) shares. The
/// masked set first; then F, but only while Ctrl is held — bare F is
/// the game's own (it enters vehicles), Ctrl+F is the menu's search,
/// and only the chord may be kept. While typing, every typing key.
fn menu_key_blocked(vk: i32) -> bool {
    if cptn_trainer_menu::knobs::typing() && typing_key(vk) {
        return true;
    }
    if !cptn_trainer_menu::is_open() {
        return false;
    }
    MASKED_VKS.contains(&vk) || (vk == 0x46 && ctrl_really_down())
}

#[inline(never)]
unsafe extern "system" fn gak_detour(vk: i32) -> i16 {
    let real: unsafe extern "system" fn(i32) -> i16 =
        std::mem::transmute(REAL_GAKS.load(Ordering::Relaxed));
    // The mouse's buttons belong to the New PC menu while it is open.
    if MOUSE_VKS.contains(&vk) && cptn_trainer_menu::knobs::pc_open() {
        return 0;
    }
    if !menu_key_blocked(vk) {
        // Not the menu's — except a masked key still held from the
        // close: it stays hidden until let go, so the press that
        // closed the menu never reaches the title.
        let physical = real(vk);
        if let Some(bit) = MASKED_VKS.iter().position(|&k| k == vk).map(|i| 1u32 << i) {
            if physical < 0 {
                if KEY_HOLD.load(Ordering::Relaxed) & bit != 0 {
                    return 0;
                }
            } else {
                KEY_HOLD.fetch_and(!bit, Ordering::Relaxed);
            }
        }
        return physical;
    }
    let Some(bit) = MASKED_VKS.iter().position(|&k| k == vk).map(|i| 1u32 << i) else {
        // A typing key or the chord's F: hidden while the state says
        // so, no hold to track — they are never the close's own press.
        return 0;
    };
    let physical = real(vk);
    let down = physical < 0;
    // Held or not, the game sees "up"; remember which masked keys
    // are down so the ones held at the close stay hidden.
    if down {
        KEY_HOLD.fetch_or(bit, Ordering::Relaxed);
    } else {
        KEY_HOLD.fetch_and(!bit, Ordering::Relaxed);
    }
    0
}

/// `XInputGetState`, with the pad buttons the menu consumes hidden while
/// it is open; every other input still reaches the game. The menu reads
/// the real function through `poll`'s own pointer. A menu button still
/// held when the menu closes stays hidden until it is let go, so the
/// press that closed the menu never reaches the title.
#[inline(never)]
unsafe extern "system" fn xinput_detour(index: u32, state: *mut XINPUT_STATE) -> u32 {
    let real: unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32 =
        std::mem::transmute(REAL_XINPUT.load(Ordering::Relaxed));
    let result = real(index, state);
    if result == 0 && !state.is_null() {
        let buttons = (*state).Gamepad.wButtons;
        if cptn_trainer_menu::is_open() {
            (*state).Gamepad.wButtons = buttons & !PAD_MASK;
            // Which menu buttons are down right now: at the close
            // these are the ones that must stay hidden.
            PAD_HOLD.store(buttons & PAD_MASK, Ordering::Relaxed);
        } else {
            // Keep hiding the buttons still held from the close; a
            // press after it reaches the game. PAD_LINGER is the menu
            // thread's own snapshot: it covers the press that closed
            // the menu, which no open-state poll ever saw down.
            let hold = (PAD_HOLD.load(Ordering::Relaxed) | cptn_trainer_menu::input::pad_linger())
                & buttons;
            PAD_HOLD.store(
                PAD_HOLD.load(Ordering::Relaxed) & buttons,
                Ordering::Relaxed,
            );
            (*state).Gamepad.wButtons = buttons & !hold;
        }
    }
    result
}

/// `SetCursorPos`: while the New PC menu is open the title's re-centring
/// is answered "done" without moving the pointer — the player moves it.
#[inline(never)]
unsafe extern "system" fn set_cursor_detour(x: i32, y: i32) -> i32 {
    if cptn_trainer_menu::knobs::pc_open() {
        return 1;
    }
    let real: unsafe extern "system" fn(i32, i32) -> i32 =
        std::mem::transmute(REAL_SET_CURSOR.load(Ordering::Relaxed));
    real(x, y)
}

/// Whether the foreground window belongs to this process. The cursor's
/// clip is a shared resource: only the foreground title may be unlocked
/// actively; in the background the title's confinement is suppressed
/// without clearing a foreign window's own clip.
fn foreground_is_here() -> bool {
    let mut process = 0u32;
    // SAFETY: plain queries; a null window gives process 0.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
        process == GetCurrentProcessId()
    }
}

/// `ClipCursor`: while the New PC menu is open the title's confinement
/// never applies. In the foreground it is actively lifted; in the
/// background the call is only answered done, leaving other windows'
/// cursor clipping alone.
#[inline(never)]
unsafe extern "system" fn clip_cursor_detour(rect: *const c_void) -> i32 {
    let real: unsafe extern "system" fn(*const c_void) -> i32 =
        std::mem::transmute(REAL_CLIP_CURSOR.load(Ordering::Relaxed));
    if cptn_trainer_menu::knobs::pc_open() && !rect.is_null() {
        if foreground_is_here() {
            return real(std::ptr::null());
        }
        return 1;
    }
    real(rect)
}

/// RID_INPUT: `GetRawInputData`'s command for the whole RAWINPUT.
const RID_INPUT: u32 = 0x1000_0003;
/// RAWINPUTHEADER's size on x64, and its type field's mouse value.
const RAW_HEADER: usize = 24;
const RIM_TYPEMOUSE: u32 = 0;
/// RAWMOUSE's usButtonFlags wheel bit.

/// `GetRawInputData`: while the New PC menu is open a mouse packet's
/// wheel goes to the menu and the packet reaches the title emptied —
/// no camera turn, no shot, no scroll behind the menu. Keyboards and
/// everything else pass untouched.
#[inline(never)]
/// One raw keyboard packet, hollowed when the menu owns the key: the
/// make code zeroed and the vkey pushed out of every table, so no
/// reader can map it back to a key. Presses only — releases pass
/// always, or a key held when the menu opened would stay down in the
/// title forever — the stuck keys this split kills. (RAWKEYBOARD:
/// MakeCode +0, Flags +2, VKey +6 after the header; RI_KEY_BREAK is
/// the flags' low bit.)
unsafe fn hollow_keyboard(kb: *mut u8) {
    unsafe {
        let flags = kb.add(2).cast::<u16>().read_unaligned();
        let vkey = kb.add(6).cast::<u16>().read_unaligned() as i32;
        if flags & 1 == 0 && menu_key_blocked(vkey) {
            kb.cast::<u16>().write_unaligned(0);
            kb.add(6).cast::<u16>().write_unaligned(0xFF);
        }
    }
}

/// One raw mouse packet, hollowed while the New PC menu is open:
/// presses, wheel and moves die here — but the RELEASE bits survive:
/// a button held when the menu opened must still deliver its release
/// to the title, or the title keeps firing forever. (usButtonFlags:
/// the ups are 0x0002/0x0008/0x0020/0x0080/0x0200 — the fifth
/// button's included, its release is as real as the others';
/// writing them back alone clears the downs, the wheel bits and the
/// wheel delta in one pass.)
unsafe fn hollow_mouse(mouse: *mut u8) {
    unsafe {
        // Relative moves only: an absolute packet (a tablet, a remote
        // desktop) keeps its place, a zero there would jump to the corner.
        let absolute = mouse.cast::<u16>().read_unaligned() & 1 != 0;
        let buttons = mouse.add(4).cast::<u16>().read_unaligned();
        mouse
            .add(4)
            .cast::<u32>()
            .write_unaligned(u32::from(buttons & 0x02AA));
        // ulRawButtons carries the same transition bits for the readers
        // that take them there: the ups survive in it too.
        let raw_buttons = mouse.add(8).cast::<u32>().read_unaligned();
        mouse
            .add(8)
            .cast::<u32>()
            .write_unaligned(raw_buttons & 0x02AA);
        if !absolute {
            mouse.add(12).cast::<i32>().write_unaligned(0);
            mouse.add(16).cast::<i32>().write_unaligned(0);
        }
    }
}

/// The shared hollow verdict for one raw packet lying at `data` with
/// the header's type field at its start: keyboard packets through the
/// menu's keys, mouse packets through the pc menu's state. Both read
/// paths — the single-packet `GetRawInputData` and the batched
/// `GetRawInputBuffer` — hollow by the exact same rules.
unsafe fn hollow_packet(data: *mut u8) {
    unsafe {
        let kind = data.cast::<u32>().read_unaligned();
        if kind == 1 {
            hollow_keyboard(data.add(RAW_HEADER));
        } else if kind == RIM_TYPEMOUSE && cptn_trainer_menu::knobs::pc_open() {
            hollow_mouse(data.add(RAW_HEADER));
        }
    }
}

unsafe extern "system" fn raw_input_detour(
    raw: *mut c_void,
    command: u32,
    data: *mut c_void,
    size: *mut u32,
    header_size: u32,
) -> u32 {
    let real: unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut u32, u32) -> u32 =
        std::mem::transmute(REAL_RAW_INPUT.load(Ordering::Relaxed));
    let result = real(raw, command, data, size, header_size);
    // A packet through the single-read path: the port reads input
    // through raw input (the translated image itself imports no input
    // API at all), so this is one of the two input channels into the
    // title. While the menu is open its keys are emptied here — the
    // same set `gak_detour` masks — so navigating the menu never
    // steers the game.
    if command == RID_INPUT
        && !data.is_null()
        && result != u32::MAX
        && (result as usize) >= RAW_HEADER + 16
    {
        hollow_packet(data.cast::<u8>());
    }
    result
}

/// `GetRawInputBuffer`: the batched read — the one SDL3's dedicated
/// raw input thread actually uses, so the channel most of the title's
/// input really flows through. Every packet in the batch is hollowed
/// by the shared rules: masked key presses die, mouse presses and
/// moves die while the pc menu is up, every release passes untouched.
unsafe extern "system" fn raw_input_buffer_detour(
    data: *mut c_void,
    size: *mut u32,
    header_size: u32,
) -> u32 {
    let real: unsafe extern "system" fn(*mut c_void, *mut u32, u32) -> u32 =
        std::mem::transmute(REAL_RAW_INPUT_BUFFER.load(Ordering::Relaxed));
    let count = real(data, size, header_size);
    if count == 0 || count == u32::MAX || data.is_null() {
        return count;
    }
    // The return is the count of RAWINPUT structures written — walk it
    // by NEXTRAWINPUTBLOCK strides: the next entry starts at the first
    // pointer-aligned address past this one's dwSize.
    let mut at = data as usize;
    for _ in 0..count {
        hollow_packet(at as *mut u8);
        let entry_size = (at as *const u32).add(1).read_unaligned() as usize;
        if entry_size == 0 {
            break;
        }
        at = (at + entry_size + 7) & !7;
    }
    count
}

#[derive(Clone, Copy)]
struct ImportTarget<'a> {
    name: &'a str,
    detour: usize,
}

/// Points every import matching one of `targets` in every loaded module at
/// that target's detour, with one module snapshot for the whole batch.
/// `patched` counts the slots holding the wanted detour, whether they were
/// written now or had survived since an earlier pass.
unsafe fn patch_imports_many(targets: &[ImportTarget<'_>], patched: &mut [usize]) {
    if targets.len() != patched.len() {
        return;
    }
    patched.fill(0);
    if targets.is_empty() {
        return;
    }
    let pid = GetCurrentProcessId();
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid);
    if snap == INVALID_HANDLE_VALUE {
        return;
    }
    let mut entry: MODULEENTRY32W = std::mem::zeroed();
    entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
    if Module32FirstW(snap, &mut entry) != 0 {
        loop {
            let base = entry.modBaseAddr as usize;
            if base != 0 {
                patch_module(base, targets, patched);
            }
            if Module32NextW(snap, &mut entry) == 0 {
                break;
            }
        }
    }
    windows_sys::Win32::Foundation::CloseHandle(snap);
}

/// The import slots matching `targets` of the module at `base`.
unsafe fn patch_module(base: usize, targets: &[ImportTarget<'_>], patched: &mut [usize]) {
    let Some((desc, _size)) = import_directory(base) else {
        return;
    };
    let mut at = desc;
    loop {
        // IMAGE_IMPORT_DESCRIPTOR, 20 bytes.
        let original_first = (at as *const u32).read_unaligned();
        let dll_name = (at as *const u32).add(3).read_unaligned();
        let first_thunk = (at as *const u32).add(4).read_unaligned();
        if original_first == 0 && dll_name == 0 && first_thunk == 0 {
            break;
        }
        let names = if original_first != 0 {
            original_first as usize
        } else {
            first_thunk as usize
        };
        let mut i = 0usize;
        loop {
            let thunk = (base + names).wrapping_add(i * 8) as *const u64;
            let entry = thunk.read_unaligned();
            if entry == 0 {
                break;
            }
            // Ordinal imports have the high bit set; ours are by name.
            if entry & (1 << 63) == 0 {
                for (target_index, target) in targets.iter().enumerate() {
                    if !import_name_is(base, entry as u32, target.name.as_bytes()) {
                        continue;
                    }
                    let slot = (base + first_thunk as usize).wrapping_add(i * 8);
                    if (slot as *const usize).read_unaligned() == target.detour {
                        patched[target_index] += 1;
                        break;
                    }
                    let mut old: PAGE_PROTECTION_FLAGS = 0;
                    if VirtualProtect(slot as *mut _, 8, PAGE_EXECUTE_READWRITE, &mut old) != 0 {
                        (slot as *mut usize).write_unaligned(target.detour);
                        VirtualProtect(slot as *mut _, 8, old, &mut old);
                        patched[target_index] += 1;
                    }
                    break;
                }
            }
            i += 1;
        }
        at += 20;
    }
}

/// The import directory (descriptors) of the module at `base`.
unsafe fn import_directory(base: usize) -> Option<(usize, usize)> {
    let lfanew = (base as *const u8).add(0x3C).cast::<u32>().read_unaligned() as usize;
    let nt = base + lfanew;
    // IMAGE_NT_HEADERS64: Signature(4) + FileHeader(20) = OptionalHeader at +24.
    let magic = (nt as *const u16).add(12).read_unaligned();
    if magic != 0x20B {
        return None;
    }
    // OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT=1]: the
    // directories start 112 bytes into the optional header.
    let entry = nt + 24 + 112 + 8;
    let rva = (entry as *const u32).read_unaligned() as usize;
    let size = (entry as *const u32).add(1).read_unaligned() as usize;
    (rva != 0).then_some((base + rva, size))
}

/// Whether the imported function at `rva` is named `name` (an
/// `IMAGE_IMPORT_BY_NAME`: a hint, then the name's bytes).
unsafe fn import_name_is(base: usize, rva: u32, name: &[u8]) -> bool {
    let bytes = (base + rva as usize + 2) as *const u8;
    for (i, &want) in name.iter().enumerate() {
        // SAFETY: forwarded from this function's contract; the import
        // name is NUL-terminated inside the image.
        if unsafe { bytes.add(i).read_unaligned() } != want {
            return false;
        }
    }
    // SAFETY: as above; the byte after the name is its NUL.
    unsafe { bytes.add(name.len()).read_unaligned() == 0 }
}

/// `text` as a null-terminated UTF-16 string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::{
        ImportTarget, PAD_MASK, RAW_HEADER, REAL_RAW_INPUT_BUFFER, patch_module,
        raw_input_buffer_detour,
    };
    use cptn_trainer_menu::input::{PAD_MENU, PAD_R3, PAD_Y};
    use std::ffi::c_void;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
    };

    struct FakeModule {
        base: usize,
        memory: *mut c_void,
    }

    impl FakeModule {
        fn new() -> Self {
            unsafe {
                let memory = VirtualAlloc(
                    std::ptr::null(),
                    0x1000,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                );
                assert!(!memory.is_null());
                let module = Self {
                    base: memory as usize,
                    memory,
                };
                module.write_u32(0x3C, 0x80);
                module.write_u16(0x80 + 24, 0x20B);
                module.write_u32(0x80 + 24 + 112 + 8, 0x200);
                module.write_u32(0x80 + 24 + 112 + 8 + 4, 0x20);
                module.write_u32(0x200, 0x300);
                module.write_u32(0x200 + 12, 0x500);
                module.write_u32(0x200 + 16, 0x400);
                module.write_u64(0x300, 0x600);
                module.write_u64(0x308, 0x620);
                module.write_u64(0x310, 0x640);
                module.write_u64(0x400, 0x1111);
                module.write_u64(0x408, 0x2222);
                module.write_u64(0x410, 0x3333);
                module.write_import_name(0x600, b"GetAsyncKeyState");
                module.write_import_name(0x620, b"ClipCursor");
                module.write_import_name(0x640, b"ClipCursorExtra");
                module
            }
        }

        fn write_u16(&self, rva: usize, value: u16) {
            unsafe { ((self.base + rva) as *mut u16).write_unaligned(value) };
        }

        fn write_u32(&self, rva: usize, value: u32) {
            unsafe { ((self.base + rva) as *mut u32).write_unaligned(value) };
        }

        fn write_u64(&self, rva: usize, value: u64) {
            unsafe { ((self.base + rva) as *mut u64).write_unaligned(value) };
        }

        fn read_u64(&self, rva: usize) -> u64 {
            unsafe { ((self.base + rva) as *const u64).read_unaligned() }
        }

        fn write_import_name(&self, rva: usize, name: &[u8]) {
            self.write_u16(rva, 0);
            unsafe {
                std::ptr::copy_nonoverlapping(
                    name.as_ptr(),
                    (self.base + rva + 2) as *mut u8,
                    name.len(),
                );
                ((self.base + rva + 2 + name.len()) as *mut u8).write(0);
            }
        }
    }

    impl Drop for FakeModule {
        fn drop(&mut self) {
            unsafe { VirtualFree(self.memory, 0, MEM_RELEASE) };
        }
    }

    #[test]
    fn open_menu_hides_r3_but_not_y_from_the_title() {
        assert_eq!(PAD_MASK, PAD_MENU);
        assert_ne!(PAD_MASK & PAD_R3, 0);
        assert_eq!(PAD_MASK & PAD_Y, 0);
    }

    /// A staged fake for the real `GetRawInputBuffer`: copies the bytes
    /// the test prepared into the out buffer and answers the count they
    /// were built with.
    use std::sync::atomic::Ordering as TestOrdering;

    static mut STAGED: [u8; 512] = [0; 512];
    static STAGED_LEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static STAGED_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    unsafe extern "system" fn fake_raw_input_buffer(
        data: *mut c_void,
        size: *mut u32,
        _header_size: u32,
    ) -> u32 {
        unsafe {
            let len = STAGED_LEN.load(TestOrdering::Relaxed);
            if len > size.read_unaligned() as usize {
                return u32::MAX;
            }
            std::ptr::copy_nonoverlapping(std::ptr::addr_of!(STAGED).cast::<u8>(), data.cast::<u8>(), len);
            STAGED_COUNT.load(TestOrdering::Relaxed) as u32
        }
    }

    /// Writes one keyboard packet at `at`: type 1, the given dwSize,
    /// flags and vkey.
    unsafe fn stage_keyboard(at: usize, size: u32, flags: u16, vkey: u16) {
        unsafe {
            (at as *mut u32).write_unaligned(1);
            (at as *mut u32).add(1).write_unaligned(size);
            let kb = (at + RAW_HEADER) as *mut u8;
            kb.cast::<u16>().write_unaligned(0x30);
            kb.add(2).cast::<u16>().write_unaligned(flags);
            kb.add(6).cast::<u16>().write_unaligned(vkey);
        }
    }

    #[test]
    fn buffer_detour_hollows_masked_presses_and_passes_releases() {
        cptn_trainer_menu::knobs::set_typing(true);
        unsafe {
            REAL_RAW_INPUT_BUFFER.store(
                fake_raw_input_buffer as *const () as usize,
                TestOrdering::Relaxed,
            );
            // Three keyboard entries, 40 bytes each (24 header + 16
            // data, already aligned): a typing-key press, its release,
            // and a key the menu never consumes.
            stage_keyboard(std::ptr::addr_of_mut!(STAGED) as usize, 40, 0, 0x1B);
            stage_keyboard(std::ptr::addr_of_mut!(STAGED) as usize + 40, 40, 1, 0x1B);
            stage_keyboard(std::ptr::addr_of_mut!(STAGED) as usize + 80, 40, 0, 0x70);
            STAGED_LEN.store(120, TestOrdering::Relaxed);
            STAGED_COUNT.store(3, TestOrdering::Relaxed);

            let mut out = [0u8; 256];
            let mut size = 256u32;
            let count = raw_input_buffer_detour(
                out.as_mut_ptr().cast::<c_void>(),
                &mut size,
                RAW_HEADER as u32,
            );
            assert_eq!(count, 3);

            let first = out.as_ptr() as usize;
            // The press died: make code zeroed, vkey pushed out of the
            // tables.
            let kb = (first + RAW_HEADER) as *const u8;
            assert_eq!(kb.cast::<u16>().read_unaligned(), 0);
            assert_eq!(kb.add(6).cast::<u16>().read_unaligned(), 0xFF);
            // The release passed whole: same make code, same vkey, the
            // break bit still on.
            let second = first + 40;
            let kb = (second + RAW_HEADER) as *const u8;
            assert_eq!(kb.cast::<u16>().read_unaligned(), 0x30);
            assert_eq!(kb.add(6).cast::<u16>().read_unaligned(), 0x1B);
            assert_eq!(kb.add(2).cast::<u16>().read_unaligned() & 1, 1);
            // The key the menu never touches passed whole too.
            let third = first + 80;
            let kb = (third + RAW_HEADER) as *const u8;
            assert_eq!(kb.cast::<u16>().read_unaligned(), 0x30);
            assert_eq!(kb.add(6).cast::<u16>().read_unaligned(), 0x70);

            cptn_trainer_menu::knobs::set_typing(false);
        }
    }

    #[test]
    fn buffer_detour_walks_entries_by_the_aligned_next_block_formula() {
        cptn_trainer_menu::knobs::set_typing(true);
        unsafe {
            REAL_RAW_INPUT_BUFFER.store(
                fake_raw_input_buffer as *const () as usize,
                TestOrdering::Relaxed,
            );
            // The first entry claims a size that is NOT pointer-aligned
            // (41): the next must start at the first aligned address
            // past it, at 48 — NEXTRAWINPUTBLOCK's exact rule. A walker
            // that strides by the bare size would look for the second
            // entry at 41 and miss it entirely.
            let base = std::ptr::addr_of_mut!(STAGED) as usize;
            stage_keyboard(base, 41, 0, 0x1B);
            stage_keyboard(base + 48, 40, 0, 0x1B);
            STAGED_LEN.store(88, TestOrdering::Relaxed);
            STAGED_COUNT.store(2, TestOrdering::Relaxed);

            let mut out = [0u8; 256];
            let mut size = 256u32;
            let count = raw_input_buffer_detour(
                out.as_mut_ptr().cast::<c_void>(),
                &mut size,
                RAW_HEADER as u32,
            );
            assert_eq!(count, 2);
            // Both presses died — the second only if the walk landed on
            // the aligned 48 exactly.
            let first_kb = (out.as_ptr() as usize + RAW_HEADER) as *const u8;
            assert_eq!(first_kb.add(6).cast::<u16>().read_unaligned(), 0xFF);
            let second_kb = (out.as_ptr() as usize + 48 + RAW_HEADER) as *const u8;
            assert_eq!(second_kb.add(6).cast::<u16>().read_unaligned(), 0xFF);

            cptn_trainer_menu::knobs::set_typing(false);
        }
    }

    #[test]
    fn import_batch_patches_every_target_and_leaves_near_matches() {
        let module = FakeModule::new();
        let targets = [
            ImportTarget {
                name: "GetAsyncKeyState",
                detour: 0xAAAA,
            },
            ImportTarget {
                name: "ClipCursor",
                detour: 0xBBBB,
            },
        ];
        let mut patched = [0usize; 2];
        unsafe { patch_module(module.base, &targets, &mut patched) };
        assert_eq!(patched, [1, 1]);
        assert_eq!(module.read_u64(0x400), 0xAAAA);
        assert_eq!(module.read_u64(0x408), 0xBBBB);
        assert_eq!(module.read_u64(0x410), 0x3333);
    }

    #[test]
    fn import_batch_accepts_current_detours_and_repairs_reverted_slots() {
        let module = FakeModule::new();
        let targets = [
            ImportTarget {
                name: "GetAsyncKeyState",
                detour: 0xAAAA,
            },
            ImportTarget {
                name: "ClipCursor",
                detour: 0xBBBB,
            },
        ];
        let mut patched = [0usize; 2];
        unsafe { patch_module(module.base, &targets, &mut patched) };
        module.write_u64(0x400, 0x1111);
        patched.fill(0);
        unsafe { patch_module(module.base, &targets, &mut patched) };
        assert_eq!(patched, [1, 1]);
        assert_eq!(module.read_u64(0x400), 0xAAAA);
        assert_eq!(module.read_u64(0x408), 0xBBBB);
        let restore = [
            ImportTarget {
                name: "GetAsyncKeyState",
                detour: 0x1111,
            },
            ImportTarget {
                name: "ClipCursor",
                detour: 0x2222,
            },
        ];
        patched.fill(0);
        unsafe { patch_module(module.base, &restore, &mut patched) };
        assert_eq!(patched, [1, 1]);
        assert_eq!(module.read_u64(0x400), 0x1111);
        assert_eq!(module.read_u64(0x408), 0x2222);
    }
}
