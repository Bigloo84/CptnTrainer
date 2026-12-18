// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The game side: finds the title's image, runs the boot (dormant until the player ped has
//! settled), installs the hook, and holds the state the actions share.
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

mod actions;
pub(crate) mod bodyshape;
mod crashtrap;
mod mem;
mod metaped;
mod natives;
mod pattern;
mod pe;
mod scriptthread;
pub(crate) mod vehguard;
pub(crate) mod vehmods;
mod sites;
mod wallet;

pub(crate) use actions::{
    REGION_NAMES, SPEEDO_GEAR_DRIVE, WEATHER_LABELS, esp_marks, esp_state, extra_saves,
    flush_npc_shape, flush_npc_shape_final, kept_toggles, menu_visibility, noclip_on, renamable,
    rename_slot, WEATHER_EXTRA, WEATHER_GROUPS,
    drop_quarantined, restore_extras, restore_pos_slots, set_esp, set_kept_toggles, set_speedo_colour,
    set_speedo_mode, set_speedo_refresh, set_speedo_style, set_speedo_text_colour, set_speedo_units,
    heading, position, race_poll, race_toggle, slot_suffix, speedo, speedo_colour, speedo_mode, speedo_refresh, speedo_style,
    speedo_text_colour, speedo_units, trainer_cost, trainer_cost_regions, Speedo, weapon_catalog,
    reset_vipose_for_reload,
};

/// The boot's outcome for the dormancy's wake: still looking, the game
/// actions fully in, or conclusively failed (the module never appeared,
/// or the pieces the actions need were not there). On failure the
/// dormant overlay still wakes — a degraded trainer the player can open
/// beats one that never answers.
static BOOT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
const BOOT_READY: u8 = 1;
const BOOT_FAILED: u8 = 2;

/// Whether the world was reached — the player ped seen at least once.
/// The dormant trainer's wake signal: in play already, or the loading's
/// tail end that already wires the ped (the ped is created before the
/// fade-in hands over control, so in practice this fires in the loading,
/// not after it).
pub(crate) fn world_reached() -> bool {
    actions::world_reached()
}

/// Whether the game side's boot conclusively failed — the dormancy's
/// wake of last resort: the interface comes up degraded rather than
/// never.
pub(crate) fn boot_failed() -> bool {
    BOOT.load(std::sync::atomic::Ordering::Relaxed) == BOOT_FAILED
}

/// The title module's base in this process, once the driver found it
/// (`*-image-*.dll`, the largest: the game's own executable).
static MODULE_BASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The title module's path on disk, once the driver found it: the
/// details panel reads its version resource for the build string.
#[cfg(windows)]
static MODULE_PATH: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// The title build's file version ("V2026.12.01.21-34"), read once from
/// the image's version resource; `None` while the module is not mapped
/// or it has no version info.
#[cfg(windows)]
pub fn title_build() -> Option<String> {
    use std::sync::OnceLock;
    static BUILD: OnceLock<Option<String>> = OnceLock::new();
    let path = MODULE_PATH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()?;
    BUILD.get_or_init(|| version_string(&path)).clone()
}

#[cfg(not(windows))]
pub fn title_build() -> Option<String> {
    None
}

/// `FileVersion` of the version resource of the file at `path`, through
/// version.dll (GetFileVersionInfo + VerQueryValue on the translation's
/// StringFileInfo block).
#[cfg(windows)]
fn version_string(path: &std::path::Path) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: plain Win32 version queries on a null-terminated path.
    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, buf.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut trans: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut tlen = 0u32;
        let query = |sub: &str| -> Option<String> {
            let sub: Vec<u16> = OsStr::new(sub)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut len = 0u32;
            if VerQueryValueW(buf.as_ptr().cast(), sub.as_ptr(), &mut ptr, &mut len) == 0
                || ptr.is_null()
                || len < 2
            {
                return None;
            }
            let words = std::slice::from_raw_parts(ptr.cast::<u16>(), (len as usize) / 2);
            let end = words.iter().position(|&c| c == 0).unwrap_or(words.len());
            let text = String::from_utf16_lossy(&words[..end]);
            let text = text.trim_matches('\0').trim().to_owned();
            (!text.is_empty()).then_some(text)
        };
        let trans_name: Vec<u16> = "\\VarFileInfo\\Translation"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        if VerQueryValueW(
            buf.as_ptr().cast(),
            trans_name.as_ptr(),
            &mut trans,
            &mut tlen,
        ) == 0
            || trans.is_null()
            || tlen < 4
        {
            return None;
        }
        let pair = std::slice::from_raw_parts(trans.cast::<u16>(), 2);
        let block = format!(
            "\\StringFileInfo\\{:04x}{:04x}\\FileVersion",
            pair[0], pair[1]
        );
        query(&block).or_else(|| query("\\StringFileInfo\\040904b0\\FileVersion"))
    }
}

/// The title module's file name, once the driver found it: which port's
/// image this is (`darner-image-*.dll`, `victory-image-*.dll`…).
#[cfg(windows)]
pub(crate) fn module_name() -> Option<String> {
    MODULE_PATH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
}

#[cfg(not(windows))]
pub(crate) fn module_name() -> Option<String> {
    None
}

/// The title module's base, or `None` before the driver found it.
pub(crate) fn module_base() -> Option<usize> {
    match MODULE_BASE.load(std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        base => Some(base),
    }
}

/// A line for the console and the actions' log file.
#[cfg(windows)]
pub(crate) fn log(line: &str) {
    actions::log_pub(line);
}

#[cfg(not(windows))]
pub(crate) fn log(_line: &str) {}

/// Holds every other thread of this process still while it lives: used for
/// the one write to the title's code, which must not be seen half changed.
/// A snapshot of the thread list, so a thread that starts meanwhile is not
/// held (it cannot be inside the title's update before the module exists
/// anyway).
#[cfg(windows)]
pub(crate) struct HeldThreads(Vec<u32>);

#[cfg(windows)]
impl Drop for HeldThreads {
    fn drop(&mut self) {
        resume_all(&self.0);
    }
}

#[cfg(windows)]
fn resume_all(ids: &[u32]) {
    use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};
    for &id in ids {
        // SAFETY: opens the thread of this process for resume only.
        let t = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, id) };
        if !t.is_null() {
            // SAFETY: resumes the suspended thread once.
            unsafe {
                ResumeThread(t);
                windows_sys::Win32::Foundation::CloseHandle(t);
            }
        }
    }
}

/// Suspends every thread but the caller's; the returned guard resumes them.
///
/// Two passes, on purpose: the first counts so the vector's memory is
/// reserved before anything is frozen. An allocation while threads are
/// suspended could need the heap lock one of them holds — the hold
/// would then never lift, and the whole title with it. (Threads born
/// between the passes escape the hold; that window existed either way.)
#[cfg(windows)]
pub(crate) fn hold_threads() -> HeldThreads {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentThreadId, OpenThread, ResumeThread, SuspendThread, THREAD_SUSPEND_RESUME,
    };
    unsafe extern "system" {
        fn GetCurrentProcessId() -> u32;
    }
    // SAFETY: a snapshot of this process's threads; the entry is ours.
    unsafe {
        let me = GetCurrentThreadId();
        let process = GetCurrentProcessId();
        let mut count = 0usize;
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap as isize == -1 {
            return HeldThreads(Vec::new());
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        if Thread32First(snap, &mut entry) != 0 {
            loop {
                if entry.th32OwnerProcessID == process && entry.th32ThreadID != me {
                    count += 1;
                }
                if Thread32Next(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        windows_sys::Win32::Foundation::CloseHandle(snap);
        // Sized before the first suspension: no growth can happen while
        // threads are frozen.
        let mut ids = Vec::with_capacity(count + 8);
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap as isize != -1 {
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            if Thread32First(snap, &mut entry) != 0 {
                loop {
                    if entry.th32OwnerProcessID == process && entry.th32ThreadID != me {
                        // SAFETY: opens the thread for suspend only.
                        let t = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                        if !t.is_null() {
                            SuspendThread(t);
                            windows_sys::Win32::Foundation::CloseHandle(t);
                            // The capacity was reserved above; a spurious
                            // extra thread id must never grow the vector
                            // inside the hold.
                            if ids.len() < ids.capacity() {
                                ids.push(entry.th32ThreadID);
                            } else {
                                // SAFETY: not tracked, so not resumed by
                                // the guard: undo the suspension at once.
                                let t = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                                if !t.is_null() {
                                    ResumeThread(t);
                                    windows_sys::Win32::Foundation::CloseHandle(t);
                                }
                            }
                        }
                    }
                    if Thread32Next(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            windows_sys::Win32::Foundation::CloseHandle(snap);
        }
        HeldThreads(ids)
    }
}

/// The base of the title's module in this process: the largest of the
/// `*-image-*.dll`s (the game's own executable; the others are its
/// libraries), from a Toolhelp module snapshot.
#[cfg(windows)]
fn find_module() -> Option<usize> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
        TH32CS_SNAPMODULE32,
    };
    // SAFETY: a snapshot of this process's modules.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, 0) };
    if snap as isize == -1 {
        return None;
    }
    let mut entry: MODULEENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
    let mut found = None;
    // SAFETY: filled by the snapshot calls.
    unsafe {
        if Module32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry
                    .szModule
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szModule.len());
                let name = String::from_utf16_lossy(&entry.szModule[..len]).to_ascii_lowercase();
                // Any port's image: `*-image-*.dll`, `darner-image-*.dll`,
                // `foxhound-image-*.dll`… the game's executable is always the
                // largest of them.
                if name.contains("-image-")
                    && name.ends_with(".dll")
                    && found
                        .as_ref()
                        .is_none_or(|(_, size, _)| entry.modBaseSize as usize > *size)
                {
                    let plen = entry
                        .szExePath
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExePath.len());
                    found = Some((
                        entry.modBaseAddr as usize,
                        entry.modBaseSize as usize,
                        String::from_utf16_lossy(&entry.szExePath[..plen]),
                    ));
                }
                if Module32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
    }
    unsafe { CloseHandle(snap) };
    #[cfg(windows)]
    if let Some((_, _, path)) = &found {
        *MODULE_PATH.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(std::path::PathBuf::from(path));
    }
    found.map(|(base, _, _)| base)
}

/// The mapped title image, once it is there and parses as a PE32+.
#[cfg(windows)]
fn title_image() -> Option<(usize, pe::Image)> {
    let base = find_module()?;
    pe::parse(base).map(|info| (base, info))
}

/// The module-wait thread's handle, kept so the shutdown can wait it
/// out — it must not still run when this module unloads.
static WAIT_THREAD: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> =
    std::sync::Mutex::new(None);

/// Starts the game actions: a thread that waits for the title's module,
/// finds the places of [`sites`], hooks the cheat update and starts the
/// actions. Returns at once; everything after is logged to
/// `%TEMP%\CptnTrainer-actions\log.txt`.
pub fn start() {
    if !sites::wanted() {
        // No game side at all: there is nothing for the dormancy to
        // wait on — the interface may come up at once.
        BOOT.store(BOOT_FAILED, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    #[cfg(windows)]
    {
        let spawned = std::thread::Builder::new()
            .name("CptnTrainer-game-actions".into())
            .spawn(|| {
                // The module is mapped before the first frame; give the loader
                // a moment, then look for up to two minutes.
                for _ in 0..240 {
                    if actions::quit_requested() {
                        return;
                    }
                    if let Some((base, info)) = title_image() {
                        MODULE_BASE.store(base, std::sync::atomic::Ordering::Relaxed);
                        // Nothing of the title is rewritten until the
                        // player says they are in game: no delay or frame
                        // count is right on every computer.
                        // SAFETY: `base`/`info` describe the mapped image.
                        if !unsafe { wait_for_activation(base, &info) } {
                            return;
                        }
                        // SAFETY: `base` is the mapped image `info` was parsed
                        // from; `install` holds every other thread for its one
                        // patch to the title's code.
                        let (found, hooked) = unsafe {
                            sites::install(base, &info, actions::frame_hook as *const () as usize)
                        };
                        // SAFETY: the sites were found in this image and the
                        // hook is in (or `start` says why not); the natives'
                        // scan only reads the image.
                        unsafe { actions::start(base, &info, found, hooked) };
                        BOOT.store(
                            if actions::game_on() {
                                BOOT_READY
                            } else {
                                BOOT_FAILED
                            },
                            std::sync::atomic::Ordering::Relaxed,
                        );
                        // The money scan is not started here: it runs only on
                        // demand, when the menu first asks about the money.
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
                log("the title's module was not found");
                BOOT.store(BOOT_FAILED, std::sync::atomic::Ordering::Relaxed);
            });
        match spawned {
            Ok(thread) => {
                *WAIT_THREAD.lock().unwrap_or_else(|e| e.into_inner()) = Some(thread);
            }
            Err(_) => {
                log("the game actions' thread could not be started");
                // No thread will ever publish the boot: without this the
                // dormancy sleeps forever — the degraded wake, as everywhere.
                BOOT.store(BOOT_FAILED, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = ();
}

static ACTIVATE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How long the same player ped must stand before the cheats wake on
/// their own. A stability proof on the clock, not a frame count: any
/// change of ped, or its absence, starts it over.
#[cfg(windows)]
const SETTLE: std::time::Duration = std::time::Duration::from_secs(8);

/// The player's "now" (the menu row; F8 does the same), ahead of the
/// automatic wake.
pub(crate) fn request_activation() {
    ACTIVATE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the game side is asleep, waiting for the player.
pub(crate) fn waiting_activation() -> bool {
    WAITING.load(std::sync::atomic::Ordering::Relaxed)
}

/// F8 down, with the game in front.
#[cfg(windows)]
fn activation_key() -> bool {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F8};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut front = 0u32;
    // SAFETY: plain window and key queries.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut front);
        front == GetCurrentProcessId()
            && (GetAsyncKeyState(i32::from(VK_F8)) < 0 || crate::knobs::ll_key(VK_F8 as u8))
    }
}

/// Sleeps until the player ped has stood unchanged for [`SETTLE`], or the
/// player asks for the cheats with a ped there (memory reads only).
/// `false` when the trainer is quitting.
///
/// # Safety
/// `base` is the mapped image `info` describes.
#[cfg(windows)]
unsafe fn wait_for_activation(base: usize, info: &pe::Image) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    // SAFETY: a read-only scan of the image's code.
    let place = unsafe { sites::find(base, info) }.get(sites::Site::PlayerPed);
    log("boot: asleep — nothing of the game is touched until the player ped holds still");
    WAITING.store(true, Relaxed);
    let mut was_down = true;
    let mut seen: Option<(u64, std::time::Instant)> = None;
    loop {
        if actions::quit_requested() {
            return false;
        }
        let down = activation_key();
        let pressed = down && !was_down;
        was_down = down;
        let ped = place
            .and_then(|at| mem::read_u64(base + at))
            .filter(|&p| mem::plausible_ptr(p as usize));
        seen = match (ped, seen) {
            (Some(now), Some((before, since))) if now == before => Some((before, since)),
            (Some(now), _) => Some((now, std::time::Instant::now())),
            (None, _) => None,
        };
        let settled = seen.is_some_and(|(_, since)| since.elapsed() >= SETTLE);
        let asked = ACTIVATE.swap(false, Relaxed) || pressed;
        // Without a player-ped place there is nothing to watch: only the
        // player's own request can wake the cheats.
        if settled || (asked && (ped.is_some() || place.is_none())) {
            WAITING.store(false, Relaxed);
            log(if settled {
                "boot: the player ped has settled — hooking now"
            } else {
                "boot: activation asked — hooking now"
            });
            return true;
        }
        if asked {
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

/// The injected build's way out for the game actions: the queue stops, the
/// title's call site is put back the way it was, and the threads already
/// inside the hook are outwaited — the hook's stub and closure pages are
/// never freed, so nothing a preempted thread can resume into is gone.
/// Answers whether the title is clean — `false` when the call site could
/// not be put back or a thread would not leave, in which case this
/// module must stay loaded.
pub fn shutdown() -> bool {
    actions::quit();
    // The module-wait thread, when it is still looking for the title:
    // it must not outlive the module it runs in.
    if let Some(thread) = WAIT_THREAD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    {
        let _ = thread.join();
    }
    #[cfg(windows)]
    unsafe {
        actions::shutdown_vipose();
        // The script-thread hook first: restored after the drain (the
        // drain's own natives need it), before the cheat-update hook —
        // an unrestored one jumps into this module's empty space every
        // frame once unloaded.
        let scripts_clear = scriptthread::uninstall();
        let clean = sites::uninstall();
        // The exception guard's handler lives in this module — leaving
        // it installed past an unload is a dangling pointer in the
        // chain, the next access violation a jump into nowhere.
        vehguard::uninstall();
        // Entries the title's deferred queue still holds must find a
        // `ret`, not this module's code, once it is gone.
        actions::quiet_closures();
        // The quiescence the unload stands on: the call sites are
        // restored, so no thread can newly enter — but a thread already
        // inside the frame hook or a running deferred says nothing
        // through the sites. Every one of them is counted, and the
        // module may only unmap once the last one left. Two seconds is
        // frames upon frames; a timeout means something is stuck and
        // the module stays loaded inert instead of unmapping under it.
        // No fixed sleep can replace this: a preempted thread does not
        // care about our delays.
        let hooks_clear = actions::wait_hooks_settled(2000);
        if !hooks_clear {
            crate::game::log(
                "game actions   shutdown: a thread is still inside the hook — staying loaded",
            );
        }
        // The presence thread is this module's code too: it leaves
        // before the unload, or the unload does not happen.
        let presence_gone = crate::discord::stop();
        // A job still inside the module when it unmapped was the
        // uninject crash: staying loaded inert beats taking the game
        // down — the hooks are restored either way, so nothing of the
        // trainer shows any more.
        return clean && scripts_clear && hooks_clear && presence_gone;
    }
    #[cfg(not(windows))]
    {
        let _ = ();
        true
    }
}
