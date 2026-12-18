// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Finding the title's money structure and editing cash and bank in it.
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

use std::sync::Mutex;

use super::mem;

/// The money structure once found: where cash and bank are, plus the
/// provider pointer used to revalidate the find on every access (the
/// structure can be reallocated when the save changes).
#[derive(Clone, Copy)]
struct Money {
    /// Address of the provider pointer field; cash is at +8, bank at +12.
    base: usize,
    /// The provider object the structure points back to.
    provider: usize,
}

/// Where the search stands.
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    /// Nothing asked yet.
    Idle,
    /// A scan is reading memory on the asking thread.
    Scanning,
    /// Found (the value is in `MONEY`) — revalidated on each access.
    Found,
    /// The last scan found nothing; the next ask scans again.
    Failed,
}

static MONEY: Mutex<Option<Money>> = Mutex::new(None);
static PHASE: Mutex<Phase> = Mutex::new(Phase::Idle);

/// Module offsets (from the image base) of the pointers that identify the
/// money object, the 1.0.2.1 build.
const TYPE_A: usize = 0xABC_4750; // at object +0x80
const TYPE_B: usize = 0xABC_4288; // at object +0x98
const PROVIDER_TYPE: usize = 0xABC_3CB0; // at provider +0x20

/// The base of the title's module in this process (`*-image-*.dll`,
/// the biggest one: the game's own executable).
fn module_base() -> Option<usize> {
    crate::game::module_base()
}

/// The `u64` a module pointer has for `rva` in this run.
fn module_ptr(rva: usize) -> Option<u64> {
    Some(module_base()? as u64 + rva as u64)
}

/// A heap pointer sanity check: userspace, above the null page, and not
/// inside the title's module (those are the module pointers we compare).
fn looks_heap(p: u64) -> bool {
    p >= 0x1_0000 && p < 0x8000_0000_0000
}

/// Verifies the object at `base` (the provider-pointer field of the money
/// structure) against the module pointers and returns the structure.
fn verify(base: usize) -> Option<Money> {
    let provider = mem::read_u64(base)? as usize;
    if !looks_heap(provider as u64) {
        return None;
    }
    // The provider carries the class marker at +0x20.
    if mem::read_u64(provider + 0x20)? != module_ptr(PROVIDER_TYPE)? {
        return None;
    }
    // The two module pointers at +0x80/+0x98 of the same object.
    if mem::read_u64(base + 0x80)? != module_ptr(TYPE_A)? {
        return None;
    }
    if mem::read_u64(base + 0x98)? != module_ptr(TYPE_B)? {
        return None;
    }
    // cash and bank are u32s right after the provider pointer; both must
    // be plausible amounts (positive, under a billion).
    let cash = mem::read_u32(base + 8)?;
    let bank = mem::read_u32(base + 12)?;
    if cash >= 1_000_000_000 || bank >= 1_000_000_000 {
        return None;
    }
    Some(Money { base, provider })
}

/// One committed, writable, readable region of this process's memory.
#[cfg(windows)]
fn regions() -> Vec<(usize, usize)> {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_MAPPED, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE,
        PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_NOACCESS, PAGE_READWRITE, PAGE_WRITECOPY,
        VirtualQueryEx,
    };
    unsafe extern "system" {
        fn GetCurrentProcess() -> windows_sys::Win32::Foundation::HANDLE;
    }
    let mut out = Vec::new();
    let mut addr = 0usize;
    // SAFETY: queries this process's own address space; `mbi` is ours.
    unsafe {
        loop {
            let mut mbi: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            if VirtualQueryEx(
                GetCurrentProcess(),
                addr as *const _,
                &mut mbi,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            ) == 0
            {
                break;
            }
            let base = mbi.BaseAddress as usize;
            let size = mbi.RegionSize;
            if size == 0 {
                break;
            }
            let protect = mbi.Protect as u32;
            // Private heaps and writable mapped views: the money object was
            // seen in a private heap, but a mapped view costs little to
            // include and some builds place it there.
            let kind = mbi.Type == MEM_PRIVATE || mbi.Type == MEM_MAPPED;
            let readable = mbi.State == MEM_COMMIT
                && kind
                && protect
                    & (PAGE_READWRITE
                        | PAGE_WRITECOPY
                        | PAGE_EXECUTE_READWRITE
                        | PAGE_EXECUTE_WRITECOPY)
                    != 0
                && protect & (PAGE_GUARD | PAGE_NOACCESS) == 0;
            // The wallet is a small heap object: the giant regions are
            // texture/audio/streaming pools it can never live in, and
            // skipping them is what makes the scan finish in seconds
            // instead of minutes.
            let small_enough = size <= 512 << 20;
            if readable && small_enough {
                out.push((base, size));
            }
            addr = base.wrapping_add(size);
            if addr <= base {
                break;
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn regions() -> Vec<(usize, usize)> {
    Vec::new()
}

/// Scans this process's writable memory for the money object's signature.
/// Returns every verified candidate (usually one). Gentle on purpose: it
/// pauses briefly between chunks so the game keeps its share of the CPU.
fn scan() -> Vec<Money> {
    let Some(needle) = module_ptr(TYPE_A) else {
        return Vec::new();
    };
    let needle2 = module_ptr(TYPE_B);
    let needle_bytes = needle.to_le_bytes();
    let mut found = Vec::new();
    const CHUNK: usize = 4 << 20;
    const OVERLAP: usize = 16;
    /// Pause after this many bytes read, so one core is not saturated for
    /// the whole scan on setups that cannot spare it.
    const YIELD_EVERY: usize = 256 << 20;
    let mut buf = vec![0u8; CHUNK];
    let mut since_yield = 0usize;
    for (base, size) in regions() {
        let mut off = 0usize;
        while off < size {
            // A scan can outlive the menu: an uninject while it runs
            // must not leave it reading a freed image.
            if super::actions::quit_requested() {
                return found;
            }
            let want = (size - off).min(CHUNK);
            let at = base + off;
            // ReadProcessMemory on self; a region can unmap under us, in
            // which case the read simply comes back short and we move on.
            let mut got = 0usize;
            // SAFETY: `buf` is CHUNK bytes; `got` receives the count.
            let ok = unsafe {
                windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory(
                    windows_sys::Win32::System::Threading::GetCurrentProcess(),
                    at as *const _,
                    buf.as_mut_ptr() as *mut core::ffi::c_void,
                    want,
                    &mut got,
                )
            };
            if ok == 0 || got < 8 {
                off += CHUNK;
                continue;
            }
            since_yield += got;
            if since_yield >= YIELD_EVERY {
                since_yield = 0;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let data = &buf[..got];
            // memmem, not a byte-wise `windows` walk: the whole address
            // space is searched, so the inner loop must be SIMD-fast.
            let mut cursor = 0usize;
            while let Some(i) = memchr::memmem::find(&data[cursor..], &needle_bytes) {
                let hit = at + cursor + i;
                // The second module pointer sits 0x18 bytes later; the
                // provider's own class marker is checked in `verify`.
                if needle2.is_some_and(|v| mem::read_u64(hit + 0x18) == Some(v))
                    && hit >= 0x80
                    && (hit - 0x80) % 16 == 0
                {
                    // Object base is 0x80 before the first type pointer.
                    if let Some(m) = verify(hit - 0x80) {
                        if !found.iter().any(|f: &Money| f.base == m.base) {
                            found.push(m);
                        }
                    }
                }
                cursor += i + 1;
            }
            if got < CHUNK {
                break;
            }
            off += CHUNK - OVERLAP;
        }
    }
    found
}

/// Whether the scan may run at all: the trainer's switch allows it and
/// `CPTNTRAINER_MONEY_SCAN=0` did not turn it off.
fn wanted() -> bool {
    crate::trainer_enabled() && std::env::var_os("CPTNTRAINER_MONEY_SCAN").is_none_or(|v| v != "0")
}

/// The scan's thread, so the shutdown can wait it out — an uninject
/// while it still reads must never leave it inside the module.
static SCAN_THREAD: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> =
    std::sync::Mutex::new(None);

/// Waits the scan out at the shutdown (it answers the quit flag inside
/// one chunk read — fast); joined once, never detached.
pub(super) fn join_scan() {
    if let Some(thread) = SCAN_THREAD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    {
        let _ = thread.join();
    }
}

/// Runs the scan once, on a thread of its own — the menu's thread pays
/// nothing for it: a synchronous whole-memory read froze the menu for
/// seconds and read as a crash. Only [`ready`] gets here: reads and
/// writes never start a search.
fn ensure() {
    if !wanted() {
        *PHASE.lock().unwrap() = Phase::Failed;
        return;
    }
    {
        let mut phase = PHASE.lock().unwrap();
        match *phase {
            Phase::Found | Phase::Scanning | Phase::Failed => return,
            Phase::Idle => {}
        }
        if module_base().is_none() {
            return;
        }
        *phase = Phase::Scanning;
    }
    let thread = std::thread::spawn(|| {
        let found = scan();
        super::log(&format!(
            "money scan: {} candidate{}",
            found.len(),
            if found.len() == 1 { "" } else { "s" }
        ));
        for m in &found {
            super::log(&format!(
                "money at {:#x} (provider {:#x})",
                m.base, m.provider
            ));
        }
        let mut phase = PHASE.lock().unwrap();
        match found.into_iter().next() {
            Some(m) => {
                *MONEY.lock().unwrap() = Some(m);
                *phase = Phase::Found;
            }
            None => *phase = Phase::Failed,
        }
    });
    *SCAN_THREAD
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(thread);
}

/// The money structure if one is held and still valid — never scans:
/// revalidated against the provider's class marker so a stale address
/// (save reload, object freed) drops the find and the next ask searches
/// again.
fn found() -> Option<Money> {
    let stored = *MONEY.lock().unwrap();
    let Some(m) = stored else {
        return None;
    };
    let ok = mem::read_u64(m.provider + 0x20).is_some_and(|v| module_ptr(PROVIDER_TYPE) == Some(v));
    if ok {
        return Some(m);
    }
    *MONEY.lock().unwrap() = None;
    *PHASE.lock().unwrap() = Phase::Idle;
    None
}

/// The money, searching first when nothing is held: only [`ready`] asks
/// for that — the plain reads and writes below never start a scan.
fn money() -> Option<Money> {
    found().or_else(|| {
        ensure();
        found()
    })
}

/// `Ok` when the amounts can be read and written now, else why not.
/// Asking here is what starts the search — on its own thread, so the
/// menu keeps its frames while it runs; a press during the scan gets
/// "still looking" and the next one finds the wallet.
pub fn ready() -> Result<(), String> {
    if money().is_some() {
        return Ok(());
    }
    // A failed search is asked again on the next press.
    if *PHASE.lock().unwrap() == Phase::Failed {
        *PHASE.lock().unwrap() = Phase::Idle;
        ensure();
        if money().is_some() {
            return Ok(());
        }
    }
    match *PHASE.lock().unwrap() {
        Phase::Found => Ok(()),
        Phase::Failed => Err("The player's money could not be found in memory.".to_owned()),
        _ => Err("Still looking for the player's money in this run.".to_owned()),
    }
}

/// The menu's Left/Right on a money item: start the scan so the arrows
/// have a real value to move from. It runs on its own thread now, so
/// this returns at once; a failed scan waits for Enter's [`ready`],
/// which asks again — the arrows do not rescan on every press.
pub fn wake() {
    if *PHASE.lock().unwrap() == Phase::Idle {
        let _ = ready();
    }
}

/// The cash on hand (no scan: [`ready`] is what finds the wallet).
pub fn cash() -> Option<u32> {
    mem::read_u32(found()?.base + 8)
}

/// The bank balance.
pub fn bank() -> Option<u32> {
    mem::read_u32(found()?.base + 12)
}
