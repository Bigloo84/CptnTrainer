// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The input hooks: `GetAsyncKeyState`, XInput, the GameInput readings, the mouse and the
//! cursor. They hide from the title what the menu, the editor and the wheel consume.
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
/// The real `TranslateMessage` and `DispatchMessageW`.
static REAL_TRANSLATE: AtomicUsize = AtomicUsize::new(0);
static REAL_DISPATCH: AtomicUsize = AtomicUsize::new(0);
/// The threads currently inside one of the import detours — this
/// module's code running on the title's threads. Restoring the slots
/// stops new entries but says nothing of a thread already in: the
/// unload must outwait the last one or it unmaps under it.
static DETOUR_ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// Counts one thread inside a detour until the guard drops.
struct DetourActivity;
impl DetourActivity {
    fn enter() -> DetourActivity {
        DETOUR_ACTIVE.fetch_add(1, Ordering::Relaxed);
        DetourActivity
    }
}
impl Drop for DetourActivity {
    fn drop(&mut self) {
        DETOUR_ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Outwaits the threads inside the detours, in 5 ms slices. `false` on
/// timeout — the module must then stay loaded rather than unmap under
/// a live thread. Relaxed counting is enough: the wait loops for
/// milliseconds, ages past the coherence of one atomic.
pub fn wait_detours_settled(max_ms: u64) -> bool {
    let mut waited = 0;
    while DETOUR_ACTIVE.load(Ordering::Relaxed) != 0 {
        if waited >= max_ms {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        waited += 5;
    }
    true
}

/// One import slot this module rewrote, with everything the restore
/// needs: where it is, which detour of ours it holds, and what the
/// loader had put there. The uninstall walks exactly this list — it
/// never rescans, so it neither misses a slot nor touches one it never
/// wrote.
struct PatchedSlot {
    slot: usize,
    detour: usize,
    original: usize,
}

static PATCHED_SLOTS: std::sync::Mutex<Vec<PatchedSlot>> = std::sync::Mutex::new(Vec::new());

/// The detour addresses of this module — what a slot holding one is
/// allowed to be restored from.
fn our_detours() -> [usize; 9] {
    [
        pad_state_detour as *const () as usize,
        translate_detour as *const () as usize,
        dispatch_detour as *const () as usize,
        gak_detour as *const () as usize,
        xinput_detour as *const () as usize,
        set_cursor_detour as *const () as usize,
        clip_cursor_detour as *const () as usize,
        raw_input_detour as *const () as usize,
        raw_input_buffer_detour as *const () as usize,
    ]
}

unsafe extern "system" {
    fn ReadProcessMemory(
        process: windows_sys::Win32::Foundation::HANDLE,
        address: usize,
        buffer: *mut u8,
        size: usize,
        read: *mut usize,
    ) -> i32;
    fn WriteProcessMemory(
        process: windows_sys::Win32::Foundation::HANDLE,
        address: usize,
        buffer: *const u8,
        size: usize,
        written: *mut usize,
    ) -> i32;
}

/// Fills `out` from `address` in this process; false when any part is
/// not readable. The import parse walks modules it does not own, possibly
/// packed or unloading under it: every byte comes through here, so a bad
/// module is "nothing found", never a crash in the host.
fn read_mem(address: usize, out: &mut [u8]) -> bool {
    let mut got = 0usize;
    // SAFETY: a read of the own process into a buffer of `out.len()` bytes.
    let ok = unsafe {
        ReadProcessMemory(
            windows_sys::Win32::System::Threading::GetCurrentProcess(),
            address,
            out.as_mut_ptr(),
            out.len(),
            &mut got,
        )
    };
    ok != 0 && got == out.len()
}

fn read_u16_at(address: usize) -> Option<u16> {
    let mut bytes = [0u8; 2];
    read_mem(address, &mut bytes).then(|| u16::from_le_bytes(bytes))
}

fn read_u32_at(address: usize) -> Option<u32> {
    let mut bytes = [0u8; 4];
    read_mem(address, &mut bytes).then(|| u32::from_le_bytes(bytes))
}

fn read_u64_at(address: usize) -> Option<u64> {
    let mut bytes = [0u8; 8];
    read_mem(address, &mut bytes).then(|| u64::from_le_bytes(bytes))
}

/// Writes `value` over the eight bytes at `slot`, through the kernel —
/// the write is validated as a whole there, so a module unmapping in
/// the middle of it is an error, not a crash. False when the memory
/// cannot be made writable or written.
fn write_slot(slot: usize, value: usize) -> bool {
    let mut old: PAGE_PROTECTION_FLAGS = 0;
    // SAFETY: changing the protection of those eight bytes only,
    // restored below; both calls fail cleanly on unmapped memory.
    if unsafe { VirtualProtect(slot as *mut _, 8, PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
        return false;
    }
    let bytes = (value as u64).to_le_bytes();
    let mut written = 0usize;
    let ok = unsafe {
        WriteProcessMemory(
            windows_sys::Win32::System::Threading::GetCurrentProcess(),
            slot,
            bytes.as_ptr(),
            bytes.len(),
            &mut written,
        )
    };
    unsafe { VirtualProtect(slot as *mut _, 8, old, &mut old) };
    ok != 0 && written == bytes.len()
}

/// Points the imports at the detours (idempotent; [`ensure`] repeats it
/// while something is missing).
pub fn install() {
    ensure();
    install_mouse_ll();
    log("input hooks installed");
}

/// The last [`ensure_async`] pass's thread, joined before the next one
/// and by the uninstall: nothing of it may still run when the module
/// leaves.
static KEEPER: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);

/// [`ensure`] on a thread of its own: the overlay's loop asks for it on
/// its beat and goes on drawing — a pass over every module's imports
/// never holds up the speedometer or the pointer. A pass still running
/// is left to finish; the next beat asks again.
pub fn ensure_async() {
    let mut keeper = KEEPER.lock().unwrap_or_else(|e| e.into_inner());
    if keeper.as_ref().is_some_and(|h| !h.is_finished()) {
        return;
    }
    if let Some(done) = keeper.take() {
        let _ = done.join();
    }
    *keeper = std::thread::Builder::new()
        .name("CptnTrainer-imports".into())
        .spawn(ensure)
        .ok();
}

/// Again, for the modules loaded since (the pads' dll on its first use):
/// one pass patches every target, and already-patched slots are left alone,
/// so repeating it keeps late modules covered without rewriting them all.
pub fn ensure() {
    unsafe {
        let mut gaks = 0usize;
        let mut xinput = 0usize;
        let mut targets = [ImportTarget { name: "", detour: 0 }; 8];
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
        // The message path: a title reading its keys from WM_KEYDOWN in
        // its window procedure gets them through these two — the second
        // barrier behind the keyboard hook, holding even in the moment
        // Windows has dropped the hook. Neither ever blocks, so a thread
        // inside them is never one the unload must wait for long.
        for (name, real, detour) in [
            ("TranslateMessage", &REAL_TRANSLATE, translate_detour as *const () as usize),
            ("DispatchMessageW", &REAL_DISPATCH, dispatch_detour as *const () as usize),
        ] {
            if let Some(addr) = proc("user32.dll", name) {
                real.store(addr, Ordering::Relaxed);
                targets[target_count] = ImportTarget { name, detour };
                target_count += 1;
            }
        }
        let mut patched = [0usize; 8];
        // A full walk on the first pass and every ten seconds; between,
        // the late-loaded modules only.
        let full = {
            static LAST_FULL: std::sync::Mutex<Option<std::time::Instant>> =
                std::sync::Mutex::new(None);
            let mut last = LAST_FULL.lock().unwrap_or_else(|e| e.into_inner());
            let due = last.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(10));
            if due {
                *last = Some(std::time::Instant::now());
            }
            due
        };
        patch_imports_many(&targets[..target_count], &mut patched[..target_count], full);
        for (mouse_index, name) in ["SetCursorPos", "ClipCursor", "GetRawInputData", "GetRawInputBuffer"]
            .into_iter()
            .enumerate()
        {
            let target = mouse_targets[mouse_index];
            if full && target != usize::MAX && patched[target] == 0 {
                // The title resolves it dynamically: the detour never
                // fires and the lock survives — the unlock beat in
                // overlay.rs is what frees the pointer then.
                log(&format!("mouse hook: {name} patched no import — dynamic resolution likely"));
            }
        }
        // The menu reads the real functions itself: its own import slots
        // are detoured like everyone else's.
        cptn_trainer_menu::poll::set_real_inputs(gaks, xinput);
        // The game's own pad door, past every backend the port has.
        ensure_pad_state();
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
/// The keyboard hook ran since the watchdog last looked.
static KB_LL_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// What the barriers kept from the title while the menu was open,
/// logged at each close: the live evidence of which path carries the
/// title's keys.
static KB_SWALLOWED: AtomicU32 = AtomicU32::new(0);
static MSG_BLOCKED: AtomicU32 = AtomicU32::new(0);
static RAW_HOLLOWED: AtomicU32 = AtomicU32::new(0);
static GAKS_MASKED: AtomicU32 = AtomicU32::new(0);
static LL_REARMS: AtomicU32 = AtomicU32::new(0);
static PAD_HIDDEN: AtomicU32 = AtomicU32::new(0);
/// The hook thread's message asking it to set its hooks afresh.
const WM_REARM: u32 = 0x8000 + 0x31;
/// The hook thread's message asking it to set or remove the mouse hook
/// as the New PC menu's state asks.
const WM_MOUSE_SYNC: u32 = 0x8000 + 0x32;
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
        // The physical state is followed always, swallowed or not: a
        // swallowed press never reaches the key state, and the menu
        // reads this view to still see its own keys.
        if let Ok(vk8) = u8::try_from(vk) {
            cptn_trainer_menu::knobs::set_ll_key(vk8, !release);
        }
        KB_LL_SEEN.store(true, Ordering::Relaxed);
        if !release && menu_key_blocked(vk) {
            KB_SWALLOWED.fetch_add(1, Ordering::Relaxed);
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
            && knobs::mouse_ours()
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
        // The low-level hooks run on this thread, and Windows silently
        // removes a hook whose thread does not answer in time: a game
        // saturating every core starves a normal-priority thread past
        // that limit and the barrier is gone for good, without a word.
        // Time critical, as low-level hooks are meant to run: the
        // callbacks are a few atomics, they cost the game nothing.
        windows_sys::Win32::System::Threading::SetThreadPriority(
            windows_sys::Win32::System::Threading::GetCurrentThread(),
            windows_sys::Win32::System::Threading::THREAD_PRIORITY_TIME_CRITICAL,
        );
        if !arm_ll() {
            return;
        }
        MOUSE_LL_TID.store(
            windows_sys::Win32::System::Threading::GetCurrentThreadId(),
            Ordering::Relaxed,
        );
        let mut msg: windows_sys::Win32::UI::WindowsAndMessaging::MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_REARM {
                arm_ll();
            } else if msg.message == WM_MOUSE_SYNC {
                sync_mouse_ll();
            }
        }
        disarm_ll();
        MOUSE_LL_TID.store(0, Ordering::Relaxed);
        cptn_trainer_menu::knobs::ll_gone();
        cptn_trainer_menu::knobs::clear_ll_keys();
    }));
}

/// Removes both low-level hooks, on the hook thread.
unsafe fn disarm_ll() {
    unsafe {
        let mouse = MOUSE_LL.swap(0, Ordering::Relaxed);
        if mouse != 0 {
            UnhookWindowsHookEx(mouse as _);
            cptn_trainer_menu::knobs::ll_gone();
        }
        let kb = KB_LL.swap(0, Ordering::Relaxed);
        if kb != 0 {
            UnhookWindowsHookEx(kb as _);
        }
    }
}

/// Sets both low-level hooks afresh, on the hook thread: whatever
/// became of the old ones (a silent removal leaves a dead handle, its
/// unhook is a harmless failure), the new ones head the chain. The
/// keyboard view restarts from the key state — nothing is swallowed at
/// this instant, so that state is the truth. False when neither hook
/// could be set.
unsafe fn arm_ll() -> bool {
    unsafe {
        disarm_ll();
        cptn_trainer_menu::knobs::clear_ll_keys();
        let real = REAL_GAKS.load(Ordering::Relaxed);
        if real != 0 {
            let gaks: unsafe extern "system" fn(i32) -> i16 = std::mem::transmute(real);
            for vk in 1u8..=254 {
                if gaks(i32::from(vk)) < 0 {
                    cptn_trainer_menu::knobs::set_ll_key(vk, true);
                }
            }
        }
        let kb_hook =
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_ll_proc), std::ptr::null_mut(), 0);
        if kb_hook.is_null() {
            log("keyboard hook: SetWindowsHookExW failed");
        } else {
            KB_LL.store(kb_hook as usize, Ordering::Relaxed);
        }
        sync_mouse_ll();
        !kb_hook.is_null() || MOUSE_LL.load(Ordering::Relaxed) != 0
    }
}

/// Sets the low-level mouse hook while the New PC menu is open and
/// removes it otherwise, on the hook thread. A mouse hook puts every
/// mouse event of the whole desktop through this thread before anyone
/// gets it — a few microseconds each, but a game thread's camera reads
/// them by the thousand a second, and any delay of this thread is felt
/// as a stutter in the aim. Only that menu needs the mouse kept from
/// the title, so only it pays for the hook. Its button view restarts
/// from the key state at each setting — nothing is swallowed then.
unsafe fn sync_mouse_ll() {
    unsafe {
        let want = cptn_trainer_menu::knobs::mouse_hook_wanted();
        let have = MOUSE_LL.load(Ordering::Relaxed) != 0;
        if want == have {
            return;
        }
        if !want {
            let mouse = MOUSE_LL.swap(0, Ordering::Relaxed);
            if mouse != 0 {
                UnhookWindowsHookEx(mouse as _);
            }
            cptn_trainer_menu::knobs::ll_gone();
            return;
        }
        let real = REAL_GAKS.load(Ordering::Relaxed);
        if real != 0 {
            let gaks: unsafe extern "system" fn(i32) -> i16 = std::mem::transmute(real);
            for (bit, vk) in MOUSE_VKS.iter().enumerate() {
                cptn_trainer_menu::knobs::set_ll_button(bit as u8, gaks(*vk) < 0);
            }
        }
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), std::ptr::null_mut(), 0);
        if hook.is_null() {
            log("mouse hook: SetWindowsHookExW failed");
            cptn_trainer_menu::knobs::ll_gone();
        } else {
            MOUSE_LL.store(hook as usize, Ordering::Relaxed);
        }
    }
}

/// Asks the hook thread to set its hooks afresh.
fn rearm_ll() {
    let tid = MOUSE_LL_TID.load(Ordering::Relaxed);
    if tid != 0 {
        LL_REARMS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: a plain post to the hook thread's queue.
        unsafe { PostThreadMessageW(tid, WM_REARM, 0, 0) };
    }
}

/// The keyboard barrier's keeper, called on the overlay's every beat:
/// - each opening of the menu sets the hooks afresh, so the barrier
///   that matters is never one Windows quietly dropped earlier;
/// - while open, a menu key the key state shows down but the hook
///   never saw proves the hook dead (alive, it records every press,
///   and a press it swallows never reaches the key state): re-armed;
/// - a key the hook's view holds down, up in the key state, with no
///   keyboard event for two seconds is a release lost with a dead hook
///   (a held key repeats): that key's view is cleared;
/// - at each close, what every barrier kept from the title is logged.
pub fn ll_watchdog() {
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};
    static WAS_OPEN: AtomicBool = AtomicBool::new(false);
    static LAST: std::sync::Mutex<Option<(Instant, Instant)>> = std::sync::Mutex::new(None);
    static LAST_CHECK: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let real = REAL_GAKS.load(Ordering::Relaxed);
    if real == 0 || MOUSE_LL_TID.load(Ordering::Relaxed) == 0 {
        return;
    }
    // SAFETY: the real GetAsyncKeyState.
    let gaks: unsafe extern "system" fn(i32) -> i16 = unsafe { std::mem::transmute(real) };
    let open = cptn_trainer_menu::is_open();
    let was_open = WAS_OPEN.swap(open, Ordering::Relaxed);
    static WAS_PC: AtomicBool = AtomicBool::new(false);
    let pc = cptn_trainer_menu::knobs::mouse_hook_wanted();
    if WAS_PC.swap(pc, Ordering::Relaxed) != pc {
        let tid = MOUSE_LL_TID.load(Ordering::Relaxed);
        // SAFETY: a plain post to the hook thread's queue.
        unsafe { PostThreadMessageW(tid, WM_MOUSE_SYNC, 0, 0) };
    }
    let now = Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (last_event, last_rearm) = last.get_or_insert((now, now));
    if KB_LL_SEEN.swap(false, Ordering::Relaxed) {
        *last_event = now;
    }
    if open && !was_open {
        rearm_ll();
        *last_rearm = now;
        return;
    }
    if was_open && !open {
        log(&format!(
            "input barrier while open: hook swallowed {}, messages blocked {}, raw hollowed {}, key state masked {}, pad states hollowed {}, hook re-arms {}",
            KB_SWALLOWED.swap(0, Ordering::Relaxed),
            MSG_BLOCKED.swap(0, Ordering::Relaxed),
            RAW_HOLLOWED.swap(0, Ordering::Relaxed),
            GAKS_MASKED.swap(0, Ordering::Relaxed),
            PAD_HIDDEN.swap(0, Ordering::Relaxed),
            LL_REARMS.swap(0, Ordering::Relaxed),
        ));
    }
    let typing = cptn_trainer_menu::knobs::typing();
    // The key-state sweep at most every 40 ms: a key press lasts far
    // longer, and the beat itself comes every few milliseconds.
    let sweep = {
        let mut at = LAST_CHECK.lock().unwrap_or_else(|e| e.into_inner());
        let due = at.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(40));
        if due {
            *at = Some(now);
        }
        due
    };
    if sweep && (open || typing) && now.duration_since(*last_rearm) >= Duration::from_millis(250) {
        let letters = if typing { 0x30..0x5B } else { 0..0 };
        let dead = MASKED_VKS.iter().copied().chain(letters).any(|vk| {
            // SAFETY: a plain key query.
            let physical = unsafe { gaks(vk) } < 0;
            physical && menu_key_blocked(vk) && !cptn_trainer_menu::knobs::ll_key(vk as u8)
        });
        if dead {
            log("keyboard hook: a menu key reached the key state unseen — the hook was dropped, re-armed");
            rearm_ll();
            *last_rearm = now;
            return;
        }
    }
    if now.duration_since(*last_event) >= Duration::from_secs(2) {
        for vk in 1u8..=254 {
            // SAFETY: a plain key query.
            if cptn_trainer_menu::knobs::ll_key(vk) && unsafe { gaks(i32::from(vk)) } >= 0 {
                cptn_trainer_menu::knobs::set_ll_key(vk, false);
            }
        }
        *last_event = now;
    }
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

/// Points every slot this module ever patched back at what the loader
/// had written, walking exactly the tracked list — never rescanning, so
/// no foreign slot is touched and none of ours is missed. Answers
/// whether the process is clean: a slot that no longer holds our detour
/// was chained over by something else, and a chain through this module
/// still reaches it after the unload — unrestored means the module must
/// stay loaded. An unreadable slot is a module already gone: nothing
/// can call through it any more, it is not counted against the unload.
pub fn uninstall() -> bool {
    uninstall_mouse_ll();
    // A pass in flight would write a slot behind the restore's back.
    if let Some(pass) = KEEPER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = pass.join();
    }
    let slots = std::mem::take(&mut *PATCHED_SLOTS.lock().unwrap_or_else(|e| e.into_inner()));
    let ours = our_detours();
    let mut unrestored = 0usize;
    let mut chained = 0usize;
    for tracked in slots {
        match read_u64_at(tracked.slot) {
            Some(current) if current == tracked.detour as u64 => {
                if !write_slot(tracked.slot, tracked.original) {
                    // The write failing on memory that still reads is a
                    // real failure; on memory gone with its module it is
                    // already harmless.
                    if read_u64_at(tracked.slot).is_some() {
                        unrestored += 1;
                    }
                }
            }
            Some(current) if ours.contains(&(current as usize)) => {
                // A detour of ours, but not the one this slot was
                // tracked with: the tracking and the memory disagree —
                // nothing is written on a guess.
                unrestored += 1;
            }
            Some(_) => {
                // Something chained over the detour after it was
                // written: its chain still leads into this module, so
                // the module is not free to go. The slot is left
                // untouched — cutting the chain from under the other
                // hook would be worse.
                chained += 1;
            }
            None => {
                // The module owning this slot is gone; the slot with it.
            }
        }
    }
    if chained != 0 {
        log(&format!(
            "input hooks: {chained} slot(s) chained over by another hook — the module stays loaded"
        ));
    }
    if unrestored != 0 {
        log(&format!(
            "input hooks: {unrestored} slot(s) could not be restored — the module stays loaded"
        ));
    }
    unrestored == 0 && chained == 0
}

/// This module's base, answered from an address inside it.
fn own_base() -> usize {
    static BASE: AtomicUsize = AtomicUsize::new(0);
    let known = BASE.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        GetModuleHandleExW,
    };
    let mut module = std::ptr::null_mut();
    // SAFETY: an address of this module's own code; no reference taken.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            own_base as *const () as *const u16,
            &mut module,
        )
    };
    let base = if found != 0 { module as usize } else { 0 };
    BASE.store(base, Ordering::Relaxed);
    base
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
    state < 0 || cptn_trainer_menu::knobs::ll_key(0x11)
}

/// Whether this key is the menu's while the menu is open — the masking
/// decision every path (key state, raw input, messages) shares. The
/// masked set first; then F, but only while Ctrl is held — bare F is
/// the game's own (it enters vehicles), Ctrl+F is the menu's search,
/// and only the chord may be kept. While typing, every typing key.
fn emote_owns_pad() -> bool {
    cptn_trainer_menu::emotewheel::wheel_open() || cptn_trainer_menu::emotewheel::locker_open()
}

fn menu_key_blocked(vk: i32) -> bool {
    if cptn_trainer_menu::emotewheel::locker_open()
        && (typing_key(vk) || matches!(vk, 0x08 | 0x09 | 0x0D | 0x21..=0x28 | 0xBC | 0xBE))
    {
        return true;
    }
    if cptn_trainer_menu::emotewheel::wheel_open()
        && matches!(
            vk,
            0x09 | 0x1B | 0x21 | 0x22 | 0x31..=0x38 | 0x45 | 0x46 | 0x51 | 0x52 | 0x59 | 0x5A | 0xBC | 0xBE
        )
    {
        return true;
    }
    if cptn_trainer_menu::knobs::typing() && typing_key(vk) {
        return true;
    }
    if !cptn_trainer_menu::is_open() {
        // The hook is system-wide: the editor keeps its keys only while
        // the game is in front, and never an Alt chord (Alt+Tab).
        let ll = cptn_trainer_menu::knobs::ll_key;
        return cptn_trainer_menu::spooner::editor_blocks(vk)
            && !(ll(0x12) || ll(0xA4) || ll(0xA5))
            && foreground_is_here();
    }
    MASKED_VKS.contains(&vk) || (vk == 0x46 && ctrl_really_down())
}

#[inline(never)]
unsafe extern "system" fn gak_detour(vk: i32) -> i16 {
    let _activity = DetourActivity::enter();
    let real: unsafe extern "system" fn(i32) -> i16 =
        std::mem::transmute(REAL_GAKS.load(Ordering::Relaxed));
    // The mouse's buttons belong to the New PC menu while it is open.
    if MOUSE_VKS.contains(&vk) && cptn_trainer_menu::knobs::mouse_ours() {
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
        GAKS_MASKED.fetch_add(1, Ordering::Relaxed);
        return 0;
    };
    let physical = real(vk);
    let down = physical < 0;
    // Held or not, the game sees "up"; remember which masked keys
    // are down so the ones held at the close stay hidden.
    if down {
        GAKS_MASKED.fetch_add(1, Ordering::Relaxed);
        KEY_HOLD.fetch_or(bit, Ordering::Relaxed);
    } else {
        KEY_HOLD.fetch_and(!bit, Ordering::Relaxed);
    }
    0
}

/// Whether `msg` is a press of a key the menu keeps — what the message
/// detours drop. Releases always pass, as on every other path.
unsafe fn blocked_key_message(msg: *const windows_sys::Win32::UI::WindowsAndMessaging::MSG) -> bool {
    if msg.is_null() {
        return false;
    }
    // SAFETY: the caller's MSG, as for the real functions.
    let msg = unsafe { &*msg };
    // WM_KEYDOWN, WM_SYSKEYDOWN
    matches!(msg.message, 0x0100 | 0x0104) && menu_key_blocked(msg.wParam as i32)
}

/// `TranslateMessage`: a press the menu keeps is not translated, so no
/// WM_CHAR of it is ever made for the title.
#[inline(never)]
unsafe extern "system" fn translate_detour(
    msg: *const windows_sys::Win32::UI::WindowsAndMessaging::MSG,
) -> i32 {
    let _activity = DetourActivity::enter();
    if blocked_key_message(msg) {
        return 0;
    }
    let real: unsafe extern "system" fn(*const windows_sys::Win32::UI::WindowsAndMessaging::MSG) -> i32 =
        std::mem::transmute(REAL_TRANSLATE.load(Ordering::Relaxed));
    real(msg)
}

/// `DispatchMessageW`: a press the menu keeps never reaches the
/// window procedure — the title's, or an overlay's hooked into it.
#[inline(never)]
unsafe extern "system" fn dispatch_detour(
    msg: *const windows_sys::Win32::UI::WindowsAndMessaging::MSG,
) -> LRESULT {
    let _activity = DetourActivity::enter();
    if blocked_key_message(msg) {
        MSG_BLOCKED.fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    let real: unsafe extern "system" fn(*const windows_sys::Win32::UI::WindowsAndMessaging::MSG) -> LRESULT =
        std::mem::transmute(REAL_DISPATCH.load(Ordering::Relaxed));
    real(msg)
}

/// `XInputGetState`, with the pad buttons the menu consumes hidden while
/// it is open; every other input still reaches the game. The menu reads
/// the real function through `poll`'s own pointer. A menu button still
/// held when the menu closes stays hidden until it is let go, so the
/// press that closed the menu never reaches the title.
#[inline(never)]
unsafe extern "system" fn xinput_detour(index: u32, state: *mut XINPUT_STATE) -> u32 {
    let _activity = DetourActivity::enter();
    let real: unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32 =
        std::mem::transmute(REAL_XINPUT.load(Ordering::Relaxed));
    let result = real(index, state);
    if result == 0 && !state.is_null() {
        let buttons = (*state).Gamepad.wButtons;
        if editor_owns_pad() || emote_owns_pad() {
            // The editor or emote wheel/locker owns the pad: keep camera
            // still too while picking slices or browsing the locker.
            PAD_HOLD.store(buttons, Ordering::Relaxed);
            (*state).Gamepad.wButtons = 0;
            (*state).Gamepad.bLeftTrigger = 0;
            (*state).Gamepad.bRightTrigger = 0;
            (*state).Gamepad.sThumbLX = 0;
            (*state).Gamepad.sThumbLY = 0;
            (*state).Gamepad.sThumbRX = 0;
            (*state).Gamepad.sThumbRY = 0;
        } else if cptn_trainer_menu::is_open() {
            (*state).Gamepad.wButtons = buttons & !PAD_MASK;
            // Which menu buttons are down right now: at the close
            // these are the ones that must stay hidden.
            PAD_HOLD.store(buttons & PAD_MASK, Ordering::Relaxed);
        } else {
            // Keep hiding the buttons still held from the close; a
            // press after it reaches the game. PAD_LINGER is the menu
            // thread's own snapshot: it covers the press that closed
            // the menu, which no open-state poll ever saw down.
            let chord = wheel_chord(buttons);
            let hold = (PAD_HOLD.load(Ordering::Relaxed)
                | cptn_trainer_menu::input::pad_linger()
                | chord)
                & buttons;
            PAD_HOLD.store(
                (PAD_HOLD.load(Ordering::Relaxed) | chord) & buttons,
                Ordering::Relaxed,
            );
            (*state).Gamepad.wButtons = buttons & !hold;
        }
    }
    result
}

/// The title's own pad reader. The port hands the game the console's
/// GameInput API, and every pad the port knows — XInput, its native
/// PlayStation HID reader, SDL — is merged into the gamepad state a
/// GameInput reading returns. That reading's `GetGamepadState` is the
/// one door every controller press goes through on its way to the
/// game, whatever the pad and the backend: hollowed there, nothing of
/// the menu's buttons is left for the title.
///
/// The reading's vtable lies in the host image's read-only data; it is
/// found by its shape, not by an address, so a rebuilt port still
/// matches: an array of at least 25 code pointers (IUnknown and the 22
/// methods of `IGameInputReading`) whose `GetInputKind` (slot 3)
/// answers keyboard (0x10) or gamepad (0x40000) and whose
/// `GetGamepadState` (slot 22) begins by testing its out pointer.
const READING_SLOTS: usize = 25;
const SLOT_INPUT_KIND: usize = 3;
const SLOT_GAMEPAD_STATE: usize = 22;

/// The real `GetGamepadState` of the reading vtable(s) patched.
static REAL_PAD_STATE: AtomicUsize = AtomicUsize::new(0);
/// The vtable slots found (patched or due), so the search runs once.
static PAD_SLOTS: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
/// The menu buttons held at the close, in XInput's bit space: hidden
/// until let go, like the XInput path's own hold.
static GI_HOLD: AtomicU16 = AtomicU16::new(0);

/// XInput's buttons against GameInput's `GameInputGamepadButtons`.
const GI_BUTTONS: [(u16, u32); 14] = [
    (0x0001, 0x0040), // D-pad up
    (0x0002, 0x0080), // D-pad down
    (0x0004, 0x0100), // D-pad left
    (0x0008, 0x0200), // D-pad right
    (0x0010, 0x0001), // Start / Menu
    (0x0020, 0x0002), // Back / View
    (0x0040, 0x1000), // L3
    (0x0080, 0x2000), // R3
    (0x0100, 0x0400), // LB
    (0x0200, 0x0800), // RB
    (0x1000, 0x0004), // A
    (0x2000, 0x0008), // B
    (0x4000, 0x0010), // X
    (0x8000, 0x0020), // Y
];

fn gi_to_xinput(gi: u32) -> u16 {
    GI_BUTTONS
        .iter()
        .filter(|(_, g)| gi & g != 0)
        .fold(0, |acc, (x, _)| acc | x)
}

fn xinput_to_gi(x: u16) -> u32 {
    GI_BUTTONS
        .iter()
        .filter(|(b, _)| x & b != 0)
        .fold(0, |acc, (_, g)| acc | g)
}

/// The buttons the title may see of `buttons` (GameInput bits), with
/// the menu's open state and the close's hold applied — the XInput
/// path's exact rules, in GameInput's bit space.
fn pad_visible(buttons: u32) -> u32 {
    let down = gi_to_xinput(buttons);
    let hidden = if editor_owns_pad() || emote_owns_pad() {
        GI_HOLD.store(down, Ordering::Relaxed);
        return 0;
    } else if cptn_trainer_menu::is_open() {
        // Which menu buttons are down right now: at the close these
        // are the ones that must stay hidden.
        GI_HOLD.store(down & PAD_MASK, Ordering::Relaxed);
        PAD_MASK
    } else {
        // The buttons still held from the close stay hidden; a press
        // after it reaches the game. PAD_LINGER is the menu thread's
        // snapshot of the press that closed the menu.
        let chord = wheel_chord(down);
        let hold = (GI_HOLD.load(Ordering::Relaxed) | cptn_trainer_menu::input::pad_linger() | chord) & down;
        GI_HOLD.store((GI_HOLD.load(Ordering::Relaxed) | chord) & down, Ordering::Relaxed);
        hold
    };
    buttons & !xinput_to_gi(hidden)
}

/// RB + B, the Emote Wheel's key: once both are down (wheel enabled) the
/// pair is kept from the title until it is let go, so the press that opens
/// the wheel does not also fire RB's and B's own actions. B never leaks
/// when RB goes down first; RB itself reaches the title for the instant
/// before B lands (and B pressed before RB leaks too) — a pad cannot be
/// read ahead of its own buttons.
fn wheel_chord(buttons: u16) -> u16 {
    const RB_B: u16 = 0x0200 | 0x2000;
    if cptn_trainer_menu::emotewheel::wheel_enabled() && buttons & RB_B == RB_B {
        RB_B
    } else {
        0
    }
}

/// The spooner editor flies with the pad while the menu is closed.
fn editor_owns_pad() -> bool {
    cptn_trainer_menu::spooner::editor_on() && !cptn_trainer_menu::is_open()
}

/// `IGameInputReading::GetGamepadState`: the reading's state, its menu
/// buttons hollowed while the menu is open. The sticks and triggers
/// pass — the menu never reads them.
#[inline(never)]
unsafe extern "system" fn pad_state_detour(this: *mut c_void, state: *mut u32) -> bool {
    let _activity = DetourActivity::enter();
    let real: unsafe extern "system" fn(*mut c_void, *mut u32) -> bool =
        std::mem::transmute(REAL_PAD_STATE.load(Ordering::Relaxed));
    let ok = real(this, state);
    if ok && !state.is_null() {
        // GameInputGamepadState: the buttons word first.
        let buttons = state.read_unaligned();
        let visible = pad_visible(buttons);
        if visible != buttons {
            PAD_HIDDEN.fetch_add(1, Ordering::Relaxed);
            state.write_unaligned(visible);
        }
        if editor_owns_pad() {
            // After the buttons: the two triggers, then the left stick
            // (the right stick, the camera, is left alone).
            for i in 1..=4 {
                state.add(i).write_unaligned(0);
            }
        } else if emote_owns_pad() {
            // Triggers + left stick + right stick zeroed while wheel/locker is open.
            for i in 1..=6 {
                state.add(i).write_unaligned(0);
            }
        }
    }
    ok
}

/// The executable and the read-only spans of the module at `base`, from
/// its section table.
fn image_spans(base: usize) -> Option<(Vec<(usize, usize)>, Vec<(usize, usize)>)> {
    let lfanew = read_u32_at(base + 0x3C)? as usize;
    let nt = base + lfanew;
    if read_u32_at(nt)? != 0x0000_4550 {
        return None;
    }
    let sections = usize::from(read_u16_at(nt + 6)?);
    let optional = usize::from(read_u16_at(nt + 20)?);
    let table = nt + 24 + optional;
    let (mut code, mut data) = (Vec::new(), Vec::new());
    for k in 0..sections.min(96) {
        let at = table + k * 40;
        let size = read_u32_at(at + 8)? as usize;
        let rva = read_u32_at(at + 12)? as usize;
        let flags = read_u32_at(at + 36)?;
        let span = (base + rva, base + rva + size);
        // IMAGE_SCN_MEM_EXECUTE, IMAGE_SCN_MEM_WRITE
        if flags & 0x2000_0000 != 0 {
            code.push(span);
        } else if flags & 0x8000_0000 == 0 && flags & 0x4000_0000 != 0 {
            data.push(span);
        }
    }
    Some((code, data))
}

/// Whether `bytes` holds `needle`.
fn holds(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}

/// The reading vtables' `GetGamepadState` slots in the image at `base`.
fn find_pad_slots(base: usize) -> Vec<usize> {
    let Some((code, data)) = image_spans(base) else {
        return Vec::new();
    };
    let is_code = |q: u64| code.iter().any(|&(a, b)| (a as u64..b as u64).contains(&q));
    let mut found = Vec::new();
    for (start, end) in data {
        let mut bytes = vec![0u8; end - start];
        if !read_mem(start, &mut bytes) {
            continue;
        }
        let word = |i: usize| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap_or([0; 8]));
        let mut i = 0usize;
        while i + READING_SLOTS * 8 <= bytes.len() {
            // A vtable starts after a non-pointer: a run's start only.
            if (i >= 8 && is_code(word(i - 8))) || !(0..READING_SLOTS).all(|k| is_code(word(i + k * 8))) {
                i += 8;
                continue;
            }
            let mut kind = [0u8; 24];
            let mut gamepad = [0u8; 3];
            if read_mem(word(i + SLOT_INPUT_KIND * 8) as usize, &mut kind)
                && read_mem(word(i + SLOT_GAMEPAD_STATE * 8) as usize, &mut gamepad)
                // mov e?x, 0x10 / mov e?x, 0x40000 — keyboard or gamepad
                && holds(&kind, &[0x10, 0, 0, 0])
                && holds(&kind, &[0, 0, 4, 0])
                && kind.contains(&0xC3)
                // test rdx, rdx
                && gamepad == [0x48, 0x85, 0xD2]
            {
                found.push(start + i + SLOT_GAMEPAD_STATE * 8);
            }
            i += 8;
        }
    }
    found
}

/// Finds the reading vtables once and points their `GetGamepadState`
/// at the detour; later calls only re-point a slot something reverted.
/// Logged once: how many were found — none means the controller goes
/// through the XInput detour alone.
fn ensure_pad_state() {
    static SEARCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let mut slots = PAD_SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    if !SEARCHED.swap(true, Ordering::Relaxed) {
        // SAFETY: the process's own exe, always mapped.
        *slots = find_pad_slots(unsafe { GetModuleHandleW(std::ptr::null()) } as usize);
        log(&format!(
            "pad hook: {} GameInput reading vtable(s) found{}",
            slots.len(),
            if slots.is_empty() { " — the controller is masked through XInput only" } else { "" }
        ));
    }
    let detour = pad_state_detour as *const () as usize;
    for &slot in slots.iter() {
        let Some(current) = read_u64_at(slot) else { continue };
        if current as usize == detour {
            continue;
        }
        // Every reading vtable shares the one real function or each has
        // its own: the first real one is kept, a differing one is left
        // alone rather than routed to the wrong function.
        let real = REAL_PAD_STATE.load(Ordering::Relaxed);
        if real != 0 && real != current as usize {
            continue;
        }
        REAL_PAD_STATE.store(current as usize, Ordering::Relaxed);
        if write_slot(slot, detour) {
            let mut tracked = PATCHED_SLOTS.lock().unwrap_or_else(|e| e.into_inner());
            if !tracked.iter().any(|s| s.slot == slot) {
                tracked.push(PatchedSlot {
                    slot,
                    detour,
                    original: current as usize,
                });
            }
        }
    }
}

/// `SetCursorPos`: while the New PC menu is open the title's re-centring
/// is answered "done" without moving the pointer — the player moves it.
#[inline(never)]
unsafe extern "system" fn set_cursor_detour(x: i32, y: i32) -> i32 {
    let _activity = DetourActivity::enter();
    if cptn_trainer_menu::knobs::mouse_ours() {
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
    let _activity = DetourActivity::enter();
    let real: unsafe extern "system" fn(*const c_void) -> i32 =
        std::mem::transmute(REAL_CLIP_CURSOR.load(Ordering::Relaxed));
    if cptn_trainer_menu::knobs::mouse_ours() && !rect.is_null() {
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
            RAW_HOLLOWED.fetch_add(1, Ordering::Relaxed);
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
unsafe fn hollow_packet(data: *mut u8, available: usize) {
    unsafe {
        let kind = data.cast::<u32>().read_unaligned();
        // The hollowing writes fixed fields of the packet's data: the
        // packet must own them — a keyboard's first eight bytes past the
        // header, a mouse's twenty (RAWKEYBOARD's VKey, RAWMOUSE's moves
        // and buttons). A shorter entry is left alone rather than
        // written past.
        if kind == 1 && available >= RAW_HEADER + 8 {
            hollow_keyboard(data.add(RAW_HEADER));
        } else if kind == RIM_TYPEMOUSE
            && available >= RAW_HEADER + 20
            && cptn_trainer_menu::knobs::mouse_ours()
        {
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
    let _activity = DetourActivity::enter();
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
        && (result as usize) >= RAW_HEADER + 8
    {
        hollow_packet(data.cast::<u8>(), result as usize);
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
    let _activity = DetourActivity::enter();
    let real: unsafe extern "system" fn(*mut c_void, *mut u32, u32) -> u32 =
        std::mem::transmute(REAL_RAW_INPUT_BUFFER.load(Ordering::Relaxed));
    let count = real(data, size, header_size);
    if count == 0 || count == u32::MAX || data.is_null() || size.is_null() {
        return count;
    }
    // The return is the count of RAWINPUT structures written — walk it
    // by NEXTRAWINPUTBLOCK strides: the next entry starts at the first
    // pointer-aligned address past this one's dwSize. Every entry is
    // validated against the buffer's own size before it is touched:
    // the sizes in the stream are data, and data is never a proof —
    // a corrupt or truncated entry ends the walk instead of writing
    // a hollowing past the buffer's end.
    let end = (data as usize).saturating_add((*size) as usize);
    let mut at = data as usize;
    for _ in 0..count {
        if at < data as usize || at.checked_add(RAW_HEADER).is_none_or(|limit| limit > end) {
            break;
        }
        let entry_size = (at as *const u32).add(1).read_unaligned() as usize;
        if entry_size < RAW_HEADER || at.checked_add(entry_size).is_none_or(|limit| limit > end) {
            break;
        }
        hollow_packet(at as *mut u8, entry_size);
        at = (at.saturating_add(entry_size).saturating_add(7)) & !7;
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
///
/// `full` walks every module; otherwise only the modules this pass has
/// never seen are walked — the 500 ms beat looks for the late-loaded
/// ones at the cost of one module snapshot, and the full walk (which
/// also repairs a slot something reverted) comes every few seconds.
unsafe fn patch_imports_many(targets: &[ImportTarget<'_>], patched: &mut [usize], full: bool) {
    static SEEN: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());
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
            let size = entry.modBaseSize as usize;
            if base != 0 {
                let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
                let new = !seen.contains(&(base, size));
                if new {
                    seen.push((base, size));
                }
                drop(seen);
                if full || new {
                    patch_module(base, size, targets, patched);
                }
            }
            if Module32NextW(snap, &mut entry) == 0 {
                break;
            }
        }
    }
    windows_sys::Win32::Foundation::CloseHandle(snap);
}

/// How deep the import parse is allowed to go before it calls a module
/// malformed and leaves it alone. Real images carry a few dozen
/// descriptors of a few hundred thunks; these caps are far past either
/// and make a corrupt module's cost bounded instead of endless.
const MAX_DESCRIPTORS: usize = 1024;
const MAX_THUNKS: usize = 16384;

/// The import slots matching `targets` of the module at `base`, whose
/// image spans `image_size` bytes. Every structure byte is read through
/// the kernel and every rva checked against the image's span, so a
/// malformed, packed or concurrently unloading module is a non-event —
/// never a wild read in the host.
unsafe fn patch_module(
    base: usize,
    image_size: usize,
    targets: &[ImportTarget<'_>],
    patched: &mut [usize],
) {
    /// Whether `len` bytes at `rva` lie inside the image.
    fn inside(rva: usize, len: usize, image_size: usize) -> bool {
        rva < image_size && len <= image_size - rva
    }
    let Some((desc_rva, desc_size)) = import_directory(base, image_size) else {
        return;
    };
    // The descriptors run to the directory's end or a zeroed one; both
    // are capped — a corrupt directory must not walk the whole image.
    let max_descriptors = (desc_size / 20).clamp(1, MAX_DESCRIPTORS);
    for d in 0..max_descriptors {
        let at_rva = desc_rva + d * 20;
        if !inside(at_rva, 20, image_size) {
            break;
        }
        // IMAGE_IMPORT_DESCRIPTOR, 20 bytes.
        let at = base + at_rva;
        let Some(original_first) = read_u32_at(at) else { break };
        let Some(dll_name) = read_u32_at(at + 12) else { break };
        let Some(first_thunk) = read_u32_at(at + 16) else { break };
        if original_first == 0 && dll_name == 0 && first_thunk == 0 {
            break;
        }
        let names = if original_first != 0 {
            original_first as usize
        } else {
            first_thunk as usize
        };
        if !inside(names, 8, image_size) || !inside(first_thunk as usize, 8, image_size) {
            continue;
        }
        // The thunks come in blocks of one kernel read each, and every
        // import's name is read once and held against all the targets:
        // a pass over a game's modules is a few thousand reads, not the
        // hundreds of thousands a read per thunk per target came to.
        const BLOCK: usize = 256;
        let mut block = [0u8; BLOCK * 8];
        let mut i = 0usize;
        'thunks: while i < MAX_THUNKS {
            let room = (image_size.saturating_sub(names + i * 8) / 8).min(BLOCK);
            if room == 0 {
                break;
            }
            let chunk = &mut block[..room * 8];
            if !read_mem(base + names + i * 8, chunk) {
                break;
            }
            for k in 0..room {
                let entry = u64::from_le_bytes(chunk[k * 8..k * 8 + 8].try_into().unwrap_or([0; 8]));
                if entry == 0 {
                    break 'thunks;
                }
                let index = i + k;
                // Ordinal imports have the high bit set; ours are by name.
                if entry & (1 << 63) != 0 {
                    continue;
                }
                let Some(name) = import_name(base, image_size, entry as u32) else {
                    continue;
                };
                let Some(target_index) = targets.iter().position(|target| {
                    // The message pair is the title's barrier, never this
                    // module's own: our windows' loops dispatch through
                    // them, and the unload itself must not count as a
                    // thread inside.
                    name.is(target.name.as_bytes())
                        && !(base == own_base()
                            && matches!(target.name, "TranslateMessage" | "DispatchMessageW"))
                }) else {
                    continue;
                };
                let target = &targets[target_index];
                let slot_rva = first_thunk as usize + index * 8;
                if !inside(slot_rva, 8, image_size) {
                    break 'thunks;
                }
                let slot = base + slot_rva;
                let current = read_u64_at(slot);
                if current == Some(target.detour as u64) {
                    patched[target_index] += 1;
                    continue;
                }
                if let Some(current) = current
                    && write_slot(slot, target.detour)
                {
                    patched[target_index] += 1;
                    // Tracked for the restore: the slot, the detour
                    // put there and what the loader had written — a
                    // slot already known keeps its first original,
                    // never a chain through ourselves.
                    let mut slots = PATCHED_SLOTS.lock().unwrap_or_else(|e| e.into_inner());
                    if !slots.iter().any(|s| s.slot == slot) {
                        slots.push(PatchedSlot {
                            slot,
                            detour: target.detour,
                            original: current as usize,
                        });
                    }
                }
            }
            i += room;
        }
    }
}

/// The import directory's rva and size of the module at `base`, or none
/// when the headers are missing, malformed or out of the image's span.
fn import_directory(base: usize, image_size: usize) -> Option<(usize, usize)> {
    if image_size < 0x40 {
        return None;
    }
    let lfanew = read_u32_at(base + 0x3C)? as usize;
    // The optional header's data directories must end inside the image:
    // signature(4) + file header(20) + 112 + two directories of 8.
    let need = lfanew.checked_add(24 + 112 + 16)?;
    if need > image_size {
        return None;
    }
    let nt = base + lfanew;
    // IMAGE_NT_HEADERS64: the PE signature first — a mismatching module
    // is not parsed at all.
    if read_u32_at(nt)? != 0x0000_4550 {
        return None;
    }
    // OptionalHeader magic at +24: 0x20B is PE32+.
    if read_u16_at(nt + 24)? != 0x20B {
        return None;
    }
    // OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT=1]: the
    // directories start 112 bytes into the optional header.
    let entry = nt + 24 + 112 + 8;
    let rva = read_u32_at(entry)? as usize;
    let size = read_u32_at(entry + 4)? as usize;
    if rva == 0 || rva >= image_size {
        return None;
    }
    Some((rva, size.min(image_size - rva)))
}

/// Whether the imported function at `rva` is named `name` (an
/// `IMAGE_IMPORT_BY_NAME`: a hint, then the name's bytes). The compare
/// reads one bounded window through the kernel — an unterminated or
/// truncated name is a mismatch, never an overread.
fn import_name(base: usize, image_size: usize, rva: u32) -> Option<ImportName> {
    // The window covers the hint, the longest target name and its NUL.
    let mut window = [0u8; 2 + 32];
    if rva as usize >= image_size {
        return None;
    }
    // A name near the image's end reads short: the window shrinks to
    // what is inside, so the read never fails on the last import.
    let len = window.len().min(image_size - rva as usize);
    read_mem(base.wrapping_add(rva as usize), &mut window[..len]).then_some(ImportName(window))
}

/// An import's `IMAGE_IMPORT_BY_NAME` window: the hint, then the name.
struct ImportName([u8; 34]);

impl ImportName {
    /// Whether the name is exactly `name` (its NUL right after).
    fn is(&self, name: &[u8]) -> bool {
        let bytes = &self.0[2..];
        name.len() < bytes.len() && bytes[..name.len()] == *name && bytes[name.len()] == 0
    }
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

    /// The tests mutate shared input state (the typing flag) and read
    /// it through the detour: serialized, or two walkers in flight at
    /// once would hollow by a flag the other test just flipped.
    static INPUT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The detour's walk advances by NEXTRAWINPUTBLOCK on ABSOLUTE
    /// addresses — the stride lands on the entries' place only when the
    /// buffer itself is aligned like the real one's (Windows hands out
    /// aligned buffers). A bare `[u8; 256]` has no such guarantee, and
    /// an unaligned one is exactly what made this test flaky.
    #[repr(align(8))]
    struct AlignedBuffer([u8; 256]);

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
                module.write_u32(0x80, 0x0000_4550);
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
    fn gameinput_buttons_map_both_ways() {
        // A, B, the D-pad, RB, L3 and R3 in GameInput's bits.
        assert_eq!(super::xinput_to_gi(PAD_MENU), 0x3BCC);
        for bit in 0..16 {
            let x = 1u16 << bit;
            if super::GI_BUTTONS.iter().any(|(b, _)| *b == x) {
                assert_eq!(super::gi_to_xinput(super::xinput_to_gi(x)), x);
            }
        }
    }

    #[test]
    #[ignore]
    fn the_reading_vtable_is_found_in_the_real_port() {
        use windows_sys::Win32::System::LibraryLoader::{
            DONT_RESOLVE_DLL_REFERENCES, LoadLibraryExW,
        };
        let path: Vec<u16> = "E:/GTA 6/VODKA/vodka.exe".encode_utf16().chain([0]).collect();
        let module = unsafe { LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), DONT_RESOLVE_DLL_REFERENCES) };
        assert!(!module.is_null(), "vodka.exe not loadable here");
        let base = module as usize;
        let slots = super::find_pad_slots(base);
        eprintln!("FOUND {:?}", slots.iter().map(|s| format!("{:#x}", s - base)).collect::<Vec<_>>());
        assert_eq!(slots.len(), 1);
        // The real function through the detour, on a reading laid out
        // as the port lays it: kind byte at +0x28, the state at +0x2C.
        let real = unsafe { (slots[0] as *const usize).read() };
        super::REAL_PAD_STATE.store(real, std::sync::atomic::Ordering::Relaxed);
        let mut reading = [0u8; 0x50];
        reading[0x2C..0x30].copy_from_slice(&0x3BDCu32.to_le_bytes());
        reading[0x30..0x34].copy_from_slice(&0.5f32.to_le_bytes());
        let mut state = [0u32; 7];
        let ok = unsafe { super::pad_state_detour(reading.as_mut_ptr().cast(), state.as_mut_ptr()) };
        assert!(ok);
        // Menu closed: everything passes, the stick value included.
        assert_eq!(state[0], 0x3BDC);
        assert_eq!(f32::from_bits(state[1]), 0.5);
        // A keyboard reading answers false and leaves the state alone.
        reading[0x28] = 1;
        let mut untouched = [7u32; 7];
        let ok = unsafe { super::pad_state_detour(reading.as_mut_ptr().cast(), untouched.as_mut_ptr()) };
        assert!(!ok);
        assert_eq!(untouched, [7; 7]);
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
        let _lock = INPUT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

            let mut out = AlignedBuffer([0u8; 256]);
            let mut size = 256u32;
            let count = raw_input_buffer_detour(
                out.0.as_mut_ptr().cast::<c_void>(),
                &mut size,
                RAW_HEADER as u32,
            );
            assert_eq!(count, 3);

            let first = out.0.as_ptr() as usize;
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
        let _lock = INPUT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

            let mut out = AlignedBuffer([0u8; 256]);
            let mut size = 256u32;
            let count = raw_input_buffer_detour(
                out.0.as_mut_ptr().cast::<c_void>(),
                &mut size,
                RAW_HEADER as u32,
            );
            assert_eq!(count, 2);
            // Both presses died — the second only if the walk landed on
            // the aligned 48 exactly.
            let first_kb = (out.0.as_ptr() as usize + RAW_HEADER) as *const u8;
            assert_eq!(first_kb.add(6).cast::<u16>().read_unaligned(), 0xFF);
            let second_kb = (out.0.as_ptr() as usize + 48 + RAW_HEADER) as *const u8;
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
        unsafe { patch_module(module.base, 0x1000, &targets, &mut patched) };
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
        unsafe { patch_module(module.base, 0x1000, &targets, &mut patched) };
        module.write_u64(0x400, 0x1111);
        patched.fill(0);
        unsafe { patch_module(module.base, 0x1000, &targets, &mut patched) };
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
        unsafe { patch_module(module.base, 0x1000, &restore, &mut patched) };
        assert_eq!(patched, [1, 1]);
        assert_eq!(module.read_u64(0x400), 0x1111);
        assert_eq!(module.read_u64(0x408), 0x2222);
    }
}

