// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The `version.dll` proxy face: this one binary doubles as a proxy for
//! the runner's own startup. Renamed `version.dll` next to the runner's
//! exe it is loaded by Windows itself at the process's birth — no mods
//! folder, no injector — because every module that imports the version
//! API resolves it from the exe's directory first. The technique is the
//! one Menyoo DX12 documents for the same runners.
//!
//! For the host nothing may change: the seventeen exports of the real
//! `version.dll` are all here, and each forwards to the genuine one —
//! loaded by its absolute System32 path, never by name (the name is
//! ours now, and a name lookup would find this module again). The
//! forwards are exact in arity and pass every argument through
//! positionally: all of these functions take integer or pointer
//! arguments, so in the win64 calling convention a `usize` per slot is
//! a faithful representation, and a result in `rax` reads as their
//! BOOL/DWORD either way. No state, no filtering, no opinion — the
//! trainer's own life is DllMain's, entirely separate.
//!
//! The resolution is lazy on purpose: DllMain runs under the loader
//! lock, and the first version-API call almost always lands long after
//! startup, when loading the real dll is safe. The functions are leaf
//! utilities — the cost is one atomic read per call.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The real `version.dll`'s module handle, resolved once.
static REAL_MODULE: AtomicUsize = AtomicUsize::new(0);

/// The exports of the real `version.dll`, in their usual order. The
/// arity beside each is what the forwarder must pass through — the
/// five-and-more-parameter ones carry stack arguments, which only an
/// exact signature conveys.
const EXPORTS: [&str; 17] = [
    "GetFileVersionInfoA",
    "GetFileVersionInfoByHandle",
    "GetFileVersionInfoExA",
    "GetFileVersionInfoExW",
    "GetFileVersionInfoSizeA",
    "GetFileVersionInfoSizeExA",
    "GetFileVersionInfoSizeExW",
    "GetFileVersionInfoSizeW",
    "GetFileVersionInfoW",
    "VerFindFileA",
    "VerFindFileW",
    "VerInstallFileA",
    "VerInstallFileW",
    "VerLanguageNameA",
    "VerLanguageNameW",
    "VerQueryValueA",
    "VerQueryValueW",
];

/// The real dll's module handle: `System32\version.dll` by absolute
/// path, loaded once. 0 when it cannot be had — the forwarders then
/// answer failure values rather than crash the host.
fn real_module() -> usize {
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let cached = REAL_MODULE.load(Ordering::Acquire);
    if cached != 0 {
        return cached;
    }
    // System32\version.dll as a wide string.
    let mut dir = [0u16; 260];
    // SAFETY: `dir` is room for the system's directory path.
    let len = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32) } as usize;
    if len == 0 || len >= dir.len() {
        return 0;
    }
    let mut path = dir[..len].to_vec();
    for c in "\\version.dll\0".encode_utf16() {
        path.push(c);
    }
    // SAFETY: a full absolute path — never the bare name, which this
    // very module answers to now.
    let module = unsafe { LoadLibraryW(path.as_ptr()) };
    if module.is_null() {
        return 0;
    }
    REAL_MODULE.store(module as usize, Ordering::Release);
    module as usize
}

/// The real dll's `name` export, or null.
fn real_proc(name: &str) -> usize {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    let module = real_module();
    if module == 0 {
        return 0;
    }
    let mut cname = name.as_bytes().to_vec();
    cname.push(0);
    // SAFETY: the module is a live system dll, the name a NUL-ended
    // export name of it.
    unsafe { GetProcAddress(module as _, cname.as_ptr()) }.map_or(0, |p| p as usize)
}

/// One forwarder's body: resolve `name`, call it with the arity-matched
/// arguments. A macro because the arity varies and Rust has no variadic
/// externs — each expansion is the exact signature its callers expect.
/// The symbols are `vp_`-prefixed here and carry their true names only
/// in the export table (build.rs's `/export:` renames): the import
/// thunks of the same names ride along inside windows-sys already, and
/// defining them twice fails the link.
macro_rules! forward {
    ($name:ident, $index:expr, []) => {
        /// Forwards to the real `version.dll` (see the module doc).
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name() -> usize {
            let at = real_proc(EXPORTS[$index]);
            if at == 0 {
                return 0;
            }
            let f: unsafe extern "system" fn() -> usize = unsafe { std::mem::transmute(at) };
            unsafe { f() }
        }
    };
    ($name:ident, $index:expr, [$($a:ident),+]) => {
        /// Forwards to the real `version.dll` (see the module doc).
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($a: usize),+) -> usize {
            let at = real_proc(EXPORTS[$index]);
            if at == 0 {
                return 0;
            }
            let f: unsafe extern "system" fn($($a: usize),+) -> usize =
                unsafe { std::mem::transmute(at) };
            unsafe { f($($a),+) }
        }
    };
}

forward!(vp_GetFileVersionInfoA, 0, [a, b, c, d]);
// Declared with one slot more than the truth (3): an extra register
// argument is never read by a callee that takes fewer, where a missing
// one would corrupt the call — the safe side of an undocumented export.
forward!(vp_GetFileVersionInfoByHandle, 1, [a, b, c, d]);
forward!(vp_GetFileVersionInfoExA, 2, [a, b, c, d, e]);
forward!(vp_GetFileVersionInfoExW, 3, [a, b, c, d, e]);
forward!(vp_GetFileVersionInfoSizeA, 4, [a, b]);
forward!(vp_GetFileVersionInfoSizeExA, 5, [a, b, c]);
forward!(vp_GetFileVersionInfoSizeExW, 6, [a, b, c]);
forward!(vp_GetFileVersionInfoSizeW, 7, [a, b]);
forward!(vp_GetFileVersionInfoW, 8, [a, b, c, d]);
forward!(vp_VerFindFileA, 9, [a, b, c, d, e, f, g, h]);
forward!(vp_VerFindFileW, 10, [a, b, c, d, e, f, g, h]);
forward!(vp_VerInstallFileA, 11, [a, b, c, d, e, f, g, h]);
forward!(vp_VerInstallFileW, 12, [a, b, c, d, e, f, g, h]);
forward!(vp_VerLanguageNameA, 13, [a, b, c]);
forward!(vp_VerLanguageNameW, 14, [a, b, c]);
forward!(vp_VerQueryValueA, 15, [a, b, c, d]);
forward!(vp_VerQueryValueW, 16, [a, b, c, d]);
