// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The DLL's entry: `DllMain`, the per-process guard, the start and the unload.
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

// The cdylib ships as CptnTrainer.dll: the crate keeps the branded name.
#![allow(non_snake_case)]
// The Win32 surface is unsafe end to end; the unsafe blocks inside the
// unsafe fns would only repeat the signature.
#![allow(unsafe_op_in_unsafe_fn)]
#![allow(clippy::missing_safety_doc)]

mod hooks;
mod overlay;
mod recorder;
mod version_proxy;
mod winmm_proxy;

use windows_sys::Win32::Foundation::HINSTANCE;
use windows_sys::core::BOOL;

/// What `DllMain` is told.
const DLL_PROCESS_ATTACH: u32 = 1;

/// The per-process guard mutex's handle, kept so the unload can close
/// it *before* `FreeLibraryAndExitThread` — a call that never returns,
/// so anything after it (the old cleanup) never ran and a fresh inject
/// in the same session met a stale guard.
static GUARD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Closes the guard mutex if it is still held: the named object dies
/// with its last handle, so a fresh inject afterwards starts clean.
/// Called on the unload path only — while the trainer lives, the guard
/// must stay held or a second copy would not bow out.
pub(crate) fn release_guard() {
    let held = GUARD.swap(0, std::sync::atomic::Ordering::Relaxed);
    if held != 0 {
        // SAFETY: the handle was CreateMutexW's, closed exactly once here.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(held as _) };
    }
}

/// Whether the process the dll loaded into is a launcher — the exe's
/// file name carries the word, case aside. A launcher never runs the
/// game world, so the trainer never has anything to do in one.
fn host_is_launcher() -> bool {
    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    let mut buf = [0u16; 1024];
    // SAFETY: the buffer is ours and its length is passed honestly; a
    // null module handle asks for the process's own exe.
    let len = unsafe { GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 {
        return false;
    }
    let path = String::from_utf16_lossy(&buf[..len]);
    let name = path.rsplit(|c: char| c == '\\' || c == '/').next().unwrap_or(&path).to_lowercase();
    name.contains("launcher")
}

/// The loader's entry: starts the trainer's thread and returns — everything
/// after runs there, out of the loader's lock.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(
    _instance: HINSTANCE,
    reason: u32,
    _reserved: *mut std::ffi::c_void,
) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        // Nothing that touches the loader may run here: the winmm face
        // resolves its forwards lazily on their first call, outside the
        // loader's lock — a LoadLibraryW in DllMain can deadlock the host.
        let _ = std::thread::Builder::new()
            .name("CptnTrainer-trainer".into())
            .spawn(|| {
                // The winmm forwards resolve here, right away, outside the
                // loader's lock: the lazy backstop in the stubs then never
                // fires in practice — the table is full long before the
                // host's first winmm call. It is a no-op when this copy is
                // not the winmm face.
                winmm_proxy::resolve();
                // A launcher is never the game: however the dll got loaded
                // here — a mods chain, a manual inject — the trainer stays
                // asleep in it. (The winmm face keeps serving its forwards:
                // they resolve lazily, the host loses nothing.)
                if host_is_launcher() {
                    overlay::log("host is a launcher — the trainer stays asleep");
                    return;
                }
                // One trainer per process: the mods-folder load and a manual
                // inject would otherwise both live in the same game — the
                // first copy holds the mutex, every later one bows out. The
                // handle is kept in GUARD and closed on the unload path,
                // just before FreeLibraryAndExitThread — never after it,
                // since that call does not return.
                use windows_sys::Win32::Foundation::GetLastError;
                use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
                let name: Vec<u16> = format!("Local\\CptnTrainer-running-{}\0", unsafe {
                    GetCurrentProcessId()
                })
                .encode_utf16()
                .collect();
                let held = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
                if held.is_null() || unsafe { GetLastError() } == 183 {
                    return;
                }
                GUARD.store(held as usize, std::sync::atomic::Ordering::Relaxed);
                overlay::run();
                // The unload path never comes back here (it exits the
                // thread with the module, closing the guard just before).
                // A run that ends otherwise — the trainer staying loaded
                // inert — keeps the guard held: as long as the module is
                // resident, a second copy must not start.
            });
    }
    1
}
