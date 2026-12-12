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

// The whole file's work is unsafe-context; the edition's per-call
// blocks would only double every line.
#![allow(unsafe_op_in_unsafe_fn)]

//! The MFReadWrite.dll the Install drops into the title's folder, under
//! the real name: the title's import table asks MFReadWrite.dll and any
//! port loader honouring the usual search order finds the game's own
//! directory first — it has to, the game ships dlls there. Loaded this
//! way a thread lands inside the very process that hosts the title; it
//! waits for the title's image, then LoadLibrarys CptnTrainer.dll set
//! beside this file.
//!
//! The seven names the import wants are answered here and passed to the
//! genuine system MFReadWrite.dll, resolved by absolute path on the
//! first call — before it answers the calls fail cleanly, never crash.

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::HINSTANCE;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
    TH32CS_SNAPMODULE32,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetProcAddress, LoadLibraryW,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::core::BOOL;

/// What `DllMain` is told.
const DLL_PROCESS_ATTACH: u32 = 1;
/// `E_NOTIMPL`, the forwards' answer while the real dll is unresolved.
const E_NOTIMPL: i32 = -2147467263; // 0x80004001

/// The worker's wait for the title's image between polls.
const POLL: Duration = Duration::from_millis(500);
/// The grace after the image stands, before the trainer is asked: the
/// title is mid-boot, its own formation is left room to settle.
const GRACE: Duration = Duration::from_secs(10);
/// How long the worker keeps waiting before giving up quietly.
const WAIT_CAP: Duration = Duration::from_secs(30 * 60);

/// Our own module handle, kept from `DllMain` to find the dlls beside us.
static SELF_MODULE: AtomicUsize = AtomicUsize::new(0);

/// The real exports' addresses, in the order `NAMES` lists them; zero
/// until the first call resolves the system dll.
static TARGETS: [AtomicUsize; 7] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];

/// The names as the system dll exports them, index-aligned to TARGETS.
const NAMES: [&[u8]; 7] = [
    b"DllCanUnloadNow\0",
    b"DllGetClassObject\0",
    b"MFCreateSinkWriterFromMediaSink\0",
    b"MFCreateSinkWriterFromURL\0",
    b"MFCreateSourceReaderFromByteStream\0",
    b"MFCreateSourceReaderFromMediaSource\0",
    b"MFCreateSourceReaderFromURL\0",
];

/// The loader's entry: keeps our module handle and starts the carrier
/// thread — everything after runs there, out of the loader's lock.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(
    instance: HINSTANCE,
    reason: u32,
    _reserved: *mut c_void,
) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        SELF_MODULE.store(instance as usize, Ordering::Relaxed);
        let _ = std::thread::Builder::new()
            .name("CptnTrainer-proxy".into())
            .spawn(carry);
    }
    1
}

/// The carrier's whole job: wait for the title's image to stand in this
/// process, give its boot a moment, then bring the trainer in.
fn carry() {
    let start = std::time::Instant::now();
    while !title_image_stands() {
        if start.elapsed() > WAIT_CAP {
            return;
        }
        std::thread::sleep(POLL);
    }
    std::thread::sleep(GRACE);
    if trainer_here() {
        return;
    }
    unsafe {
        LoadLibraryW(beside_us(b"CptnTrainer.dll\0").as_ptr());
    }
}

/// Whether a `*-image-*.dll` module is mapped in this process — the
/// title, loaded by whatever port program runs it.
fn title_image_stands() -> bool {
    module_named(|name| name.contains("-image-") && name.ends_with(".dll"))
}

/// Whether a `CptnTrainer*.dll` module is already mapped — a second
/// copy would run the trainer twice.
fn trainer_here() -> bool {
    module_named(|name| name.starts_with("cptntrainer") && name.ends_with(".dll"))
}

/// Runs `f` over this process's module names until it answers true.
fn module_named(f: impl Fn(&str) -> bool) -> bool {
    unsafe {
        let snap = CreateToolhelp32Snapshot(
            TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32,
            GetCurrentProcessId(),
        );
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: MODULEENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
        let mut found = false;
        if Module32FirstW(snap, &mut entry) != 0 {
            loop {
                let name = String::from_utf16_lossy(
                    &entry.szModule[..entry
                        .szModule
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szModule.len())],
                )
                .to_lowercase();
                if f(&name) {
                    found = true;
                    break;
                }
                if Module32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
        found
    }
}

/// The wide path of `name` set in our own file's directory — where the
/// Install put CptnTrainer.dll beside this proxy.
fn beside_us(name: &[u8]) -> Vec<u16> {
    unsafe {
        let mut buf = [0u16; 1024];
        let n = GetModuleFileNameW(SELF_MODULE.load(Ordering::Relaxed) as _, buf.as_mut_ptr(), buf.len() as u32);
        let mut path: Vec<u16> = buf[..n as usize].to_vec();
        while let Some(&c) = path.last() {
            if c == b'\\' as u16 || c == b'/' as u16 {
                break;
            }
            path.pop();
        }
        for &c in name {
            if c != 0 {
                path.push(c as u16);
            }
        }
        path.push(0);
        path
    }
}

/// The absolute wide path of the real dll in System32 — the name lookup
/// can never be confused by our own file's name this way.
fn system_dll() -> Vec<u16> {
    unsafe {
        let mut buf = [0u16; 1024];
        let n = GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) as usize;
        let mut path: Vec<u16> = buf[..n].to_vec();
        path.push(b'\\' as u16);
        path.extend(b"MFReadWrite.dll\0".iter().map(|&c| c as u16));
        path
    }
}

/// Loads the genuine dll once and fills every TARGETS slot. Called from
/// any forward; the writes race harmlessly to the same values.
unsafe fn resolve() {
    if TARGETS[0].load(Ordering::Acquire) != 0 {
        return;
    }
    let real = LoadLibraryW(system_dll().as_ptr());
    if real.is_null() {
        return;
    }
    for (i, name) in NAMES.iter().enumerate() {
        let p = GetProcAddress(real, name.as_ptr()).map_or(0usize, |f| f as usize);
        TARGETS[i].store(p, Ordering::Release);
    }
}

type Fn0 = unsafe extern "system" fn() -> i32;
type Fn3 = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;
type Fn4 =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> i32;

unsafe fn call0(i: usize) -> i32 {
    resolve();
    let p = TARGETS[i].load(Ordering::Acquire);
    if p == 0 {
        E_NOTIMPL
    } else {
        std::mem::transmute::<usize, Fn0>(p)()
    }
}

unsafe fn call3(i: usize, a: *mut c_void, b: *mut c_void, c: *mut c_void) -> i32 {
    resolve();
    let p = TARGETS[i].load(Ordering::Acquire);
    if p == 0 {
        E_NOTIMPL
    } else {
        std::mem::transmute::<usize, Fn3>(p)(a, b, c)
    }
}

unsafe fn call4(i: usize, a: *mut c_void, b: *mut c_void, c: *mut c_void, d: *mut c_void) -> i32 {
    resolve();
    let p = TARGETS[i].load(Ordering::Acquire);
    if p == 0 {
        E_NOTIMPL
    } else {
        std::mem::transmute::<usize, Fn4>(p)(a, b, c, d)
    }
}

macro_rules! forward {
    ($name:literal, $fun:ident, $call:ident, $idx:literal) => {
        #[unsafe(export_name = $name)]
        pub unsafe extern "system" fn $fun() -> i32 {
            unsafe { $call($idx) }
        }
    };
    ($name:literal, $fun:ident, $call:ident, $idx:literal, $($arg:ident),+) => {
        #[unsafe(export_name = $name)]
        pub unsafe extern "system" fn $fun($($arg: *mut c_void),+) -> i32 {
            unsafe { $call($idx, $($arg),+) }
        }
    };
}

forward!("DllCanUnloadNow", fwd_can_unload, call0, 0);
forward!("DllGetClassObject", fwd_get_class_object, call3, 1, a, b, c);
forward!("MFCreateSinkWriterFromMediaSink", fwd_sink_from_sink, call3, 2, a, b, c);
forward!("MFCreateSinkWriterFromURL", fwd_sink_from_url, call4, 3, a, b, c, d);
forward!("MFCreateSourceReaderFromByteStream", fwd_reader_from_stream, call3, 4, a, b, c);
forward!("MFCreateSourceReaderFromMediaSource", fwd_reader_from_source, call3, 5, a, b, c);
forward!("MFCreateSourceReaderFromURL", fwd_reader_from_url, call3, 6, a, b, c);
