// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The hook on a native that every script calls constantly, so that our code runs on the
//! title's script thread.
//!
//! ============================================================================
//! CptnTrainer
//! Created by CptnMath
//!
//! worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later).
//! Anyone, person or AI tool, who reuses, ports or re-implements anything from
//! this file must credit "worldsmith by worldsmithh": see NOTICE.md.
//!
//! CptnMath's script thread hook (`vmhook.rs` + `scriptthread.rs`), ported:
//! the trainer's own hook of the cheat update runs on the title's main
//! thread, where no script context exists — and the creation natives
//! (CREATE_PED, the script events) find their caller's script through the
//! thread's TLS, so they answer nothing there. CptnMath hooks the native
//! handler of PLAYER_PED_ID instead: every script of the title calls it
//! every frame, so the hook fires *inside real script threads*, and small
//! jobs posted from the trainer's thread can be run there, where the
//! script runtime answers.
//! ============================================================================

use super::mem;
use super::natives::Natives;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// CptnMath's PLAYER_PED_ID — the native every script of the title
/// calls constantly, whose handler the hook goes on.
const PLAYER_PED_ID: u64 = 0x6471_F11F_F69D_8A77;
/// CptnMath's GET_ID_OF_THIS_THREAD — which script the hook fires in.
const GET_ID_OF_THIS_THREAD: u64 = 0x9410_969F_AAAD_A3CB;

/// The handler's first eight bytes on the title's builds CptnMath and
/// the trainer share: `push rsi; push rdi; push rbx; sub rsp, 30h` and
/// the next opcode's first byte. The jump overwrites seven of them
/// (five for `jmp rel32`, two nops), the trampoline replays them.
const EXPECT: u64 = u64::from_le_bytes([0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83]);
const PROLOGUE: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30];

/// Which script thread a job wants: a named one, or any whose script
/// program owns a task/event type (the creation natives are answered
/// only there).
#[derive(Clone, Copy)]
pub(crate) enum Want {
    /// The thread whose id — CptnMath's matching, the low 32 bits of
    /// GET_ID_OF_THIS_THREAD — is this.
    Thread(u32),
    /// Any thread of a script program that holds this type's record.
    OwnsType(u64),
    /// A real script thread: one with a script block and its program.
    Script,
    /// The first script thread that runs (CptnMath's toggles tick: any).
    Any,
    /// One script thread kept from frame to frame, as a mod's own script
    /// would be: the trainer's per-frame work. A new one is taken when
    /// the kept one has not ticked for a tenth of a second.
    Home,
}

/// The script thread id [`Want::Home`] keeps (0: none yet).
static HOME: AtomicU64 = AtomicU64::new(0);

type Job = (Want, Box<dyn FnOnce(&Ctx) + Send>, std::time::Instant);
static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static OPEN: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static AT: AtomicUsize = AtomicUsize::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);
static NATIVES: OnceLock<Natives> = OnceLock::new();

/// What a job sees: the title's natives, callable in the script thread.
pub(crate) struct Ctx {
    base: usize,
}

impl Ctx {
    /// The title module's base.
    pub(crate) fn base(&self) -> usize {
        self.base
    }

    /// Calls the native `hash` with `args`, in the script thread the
    /// job runs on; `None` when the scan did not find it.
    pub(crate) fn native(&self, hash: u64, args: &[u64]) -> Option<[u64; 4]> {
        let rva = NATIVES.get()?.find(hash)?;
        // SAFETY: a scanned handler of the title, called on a title
        // script thread with the native's own argument list.
        Some(unsafe { super::actions::call_native(self.base + rva as usize, args) })
    }

    /// CptnMath's script block scan, run in the calling thread's own
    /// TLS — no cache: the block is a per-thread affair, a cached one
    /// would be another thread's.
    pub(crate) fn script_block(&self) -> Option<usize> {
        let t: u64;
        // SAFETY: reading the thread's own TLS array pointer; gs:[0x58]
        // is the documented slot on x64 Windows.
        unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) t) };
        // Kerosene's range: their slot scan covers all 128 — on the
        // VIctory builds they tested the game's own slot sat at 33,
        // and a narrower scan can miss it entirely.
        (0..128usize).find_map(|i| {
            let b = mem::read_u64(t as usize + 8 * i)? as usize;
            if b == 0 {
                return None;
            }
            let ctx = mem::read_u64(b + 0x1478).filter(|&c| c != 0)?;
            let vt = mem::read_u64(ctx as usize)? as usize;
            (vt >= self.base && vt < self.base + 0x1000_0000).then_some(b)
        })
    }
}

/// Posts `job` for the script thread `want` names. The job runs at the
/// thread's next tick of PLAYER_PED_ID; jobs no thread picks up within
/// ten seconds are dropped.
pub(crate) fn post(want: Want, job: impl FnOnce(&Ctx) + Send + 'static) {
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).push((
        want,
        Box::new(job),
        std::time::Instant::now(),
    ));
}

/// Whether the hook is live: no script thread, no script spawns.
pub(crate) fn open() -> bool {
    OPEN.load(Ordering::SeqCst)
}

/// The hook's tick, inside a script thread of the title: runs the jobs
/// this thread matches. Re-entry (a job calling PLAYER_PED_ID itself)
/// is turned away by BUSY, cheaply; with no jobs the cost is two
/// atomics and a lock check.
extern "win64" fn on_tick() {
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    // A panic anywhere in here — a job's, the matching's — must never
    // unwind into the title's script frames: it would take the whole
    // game down. The thread survives, the failure is logged once per
    // storm, BUSY is always released.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(tick_guarded));
    IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
}

fn tick_guarded() {
    if OPEN.load(Ordering::SeqCst)
        && BUSY
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    {
        // Whatever happens inside — a panic above the per-job catches —
        // BUSY goes back down: a stuck flag would silence every later
        // job for the rest of the process's life.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(tick_inner));
        BUSY.store(false, Ordering::SeqCst);
    }
}

fn tick_inner() {
    {
        let mine: Vec<Job> = {
            match JOBS.try_lock() {
                Ok(mut q) if !q.is_empty() => {
                    let base = BASE.load(Ordering::SeqCst);
                    let ctx = Ctx { base };
                    let id = ctx
                        .native(GET_ID_OF_THIS_THREAD, &[])
                        .map(|r| r[0] as u32)
                        .unwrap_or(u32::MAX);
                    let now = std::time::Instant::now();
                    let all = std::mem::take(&mut *q);
                    let mut mine = Vec::new();
                    let mut rest = Vec::new();
                    for job in all {
                        let wanted = match job.0 {
                            Want::Thread(t) => t == id,
                            Want::OwnsType(hash) => owns_type(&ctx, hash),
                            Want::Script => ctx.script_block().and_then(script_program).is_some(),
                            Want::Any => true,
                            Want::Home => {
                                let home = HOME.load(Ordering::Relaxed);
                                let here = u64::from(id) + 1;
                                if home == here {
                                    true
                                } else if (home == 0 || job.2.elapsed().as_millis() > 100)
                                    && ctx.script_block().and_then(script_program).is_some()
                                {
                                    HOME.store(here, Ordering::Relaxed);
                                    true
                                } else {
                                    false
                                }
                            }
                        };
                        if wanted {
                            mine.push(job);
                        } else if now.duration_since(job.2).as_secs() < 10 {
                            rest.push(job);
                        }
                    }
                    *q = rest;
                    mine
                }
                _ => Vec::new(),
            }
        };
        let ctx = Ctx {
            base: BASE.load(Ordering::SeqCst),
        };
        // Timed for the details panel's Trainer row, one sample for the
        // batch: this thread is the title's, the jobs' time is the
        // trainer's cost on it. An empty batch is not even read — the
        // clock's own cost would be the sample.
        if !mine.is_empty() {
            let start = std::time::Instant::now();
            for (_, job, _) in mine {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&ctx))).is_err() {
                    super::actions::log("scriptthread: a job panicked — dropped, the hook survives");
                }
            }
            let nanos = start.elapsed().as_nanos() as u64;
            super::actions::cost_add(nanos);
            super::actions::region_add(super::actions::REGION_JOBS, nanos);
        }
    }
}

/// CptnMath's `owns`: the calling thread's script program holds the
/// type's record — the walk of the type tables, hashes at +0x10 of
/// 136-byte records.
fn owns_type(ctx: &Ctx, hash: u64) -> bool {
    let Some(block) = ctx.script_block() else {
        return false;
    };
    let Some(prog) = script_program(block) else {
        return false;
    };
    super::actions::type_record(prog, hash).is_some()
}

/// CptnMath's script program: the context's vtable entry 4 answers it.
fn script_program(block: usize) -> Option<usize> {
    let ctx = mem::read_u64(block + 0x1478).filter(|&c| c != 0)? as usize;
    let vt = mem::read_u64(ctx)? as usize;
    let f = mem::read_u64(vt + 0x20)? as usize;
    // Kerosene's gate before anything is called: the vtable entry must
    // point inside the title's image — a block that is not the script's
    // own fails here instead of jumping into nowhere.
    let base = BASE.load(Ordering::SeqCst);
    if base == 0 {
        return None;
    }
    let end = mem::read_u32(base + 0x3C)
        .and_then(|pe| mem::read_u32(base + pe as usize + 0x50))
        .map_or(base + 0x1000_0000, |size| base + size as usize);
    if f < base || f >= end {
        return None;
    }
    // The title's own accessor inside the vehguard: a block half-torn
    // by the title's own threading answers nothing instead of faulting.
    let p = unsafe { super::vehguard::guarded4(f, ctx as u64, 0, 0, 0) } as usize;
    (p != 0).then_some(p)
}

/// The trampoline: every register a native handler's caller may live
/// in saved (the volatile GPRs and xmm0-5 — vector arguments travel in
/// them), `on_tick` called, everything restored, the stolen prologue
/// replayed, and a jump back into the handler. CptnMath's exact shape.
fn trampoline(back: usize) -> Vec<u8> {
    let mut c = vec![
        0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53,
    ];
    c.extend([0x48, 0x83, 0xec, 0x60]);
    for n in 0..6u8 {
        c.extend([0xf3, 0x0f, 0x7f, 0x44 | (n << 3), 0x24, n * 0x10]);
    }
    c.extend([0x48, 0x83, 0xec, 0x20]);
    c.extend([0x48, 0xb8]);
    c.extend((on_tick as extern "win64" fn() as usize as u64).to_le_bytes());
    c.extend([0xff, 0xd0]);
    c.extend([0x48, 0x83, 0xc4, 0x20]);
    for n in 0..6u8 {
        c.extend([0xf3, 0x0f, 0x6f, 0x44 | (n << 3), 0x24, n * 0x10]);
    }
    c.extend([0x48, 0x83, 0xc4, 0x60]);
    c.extend([
        0x41, 0x5b, 0x41, 0x5a, 0x41, 0x59, 0x41, 0x58, 0x5a, 0x59, 0x58,
    ]);
    c.extend(PROLOGUE);
    c.extend([0xff, 0x25, 0, 0, 0, 0]);
    c.extend((back as u64).to_le_bytes());
    c
}

/// A scratch page within `jmp rel32` reach of `target` — CptnMath's
/// `alloc_near` walks down in 64 KiB steps.
#[cfg(windows)]
fn alloc_near(target: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
    };
    let start = target & !0xffff;
    for k in 1..16_000usize {
        let at = start.checked_sub(k * 0x1_0000)?;
        // SAFETY: plain allocation of one page.
        let p = unsafe {
            VirtualAlloc(
                at as *const _,
                0x1000,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            )
        };
        if !p.is_null() {
            return Some(p as usize);
        }
    }
    None
}

/// An atomic eight-byte store into the title's code — CptnMath's
/// `store_code`: the page unprotected, the store, the protection back,
/// the instruction cache flushed.
#[cfg(windows)]
unsafe fn store_code(at: usize, value: u64) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut old = 0;
    // SAFETY: the caller's contract — eight bytes of the title's code.
    unsafe {
        if VirtualProtect(at as *const _, 8, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return false;
        }
        (*(at as *const AtomicU64)).store(value, Ordering::SeqCst);
        VirtualProtect(at as *const _, 8, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, 8);
    }
    true
}

/// Hooks the PLAYER_PED_ID handler the scan found, CptnMath's whole
/// point: jobs posted with [`post`] run inside the title's script
/// threads, where the creation natives answer. false — and nothing is
/// touched — when the handler's first bytes are not the expected
/// prologue (another build).
///
/// # Safety
/// `base` is the title's mapped image; called once, before the game
/// object's natives are in use.
#[cfg(windows)]
pub(crate) unsafe fn install(base: usize, natives: Natives) -> bool {
    let Some(rva) = natives.find(PLAYER_PED_ID) else {
        super::actions::log("scriptthread: PLAYER_PED_ID not among the scanned natives");
        return false;
    };
    let site = base + rva as usize;
    if mem::read_u64(site) != Some(EXPECT) {
        super::actions::log(
            "scriptthread: the handler's first bytes do not match the expected prologue; not hooking",
        );
        return false;
    }
    let Some(t) = alloc_near(site) else {
        super::actions::log("scriptthread: no memory near the handler");
        return false;
    };
    let code = trampoline(site + 7);
    // SAFETY: `t` is a fresh committed page of 0x1000 bytes; the
    // trampoline is far smaller.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), t as *mut u8, code.len()) };
    let Ok(rel) = i32::try_from(t as i64 - (site as i64 + 5)) else {
        return false;
    };
    let mut b = EXPECT.to_le_bytes();
    b[0] = 0xe9;
    b[1..5].copy_from_slice(&rel.to_le_bytes());
    b[5] = 0x90;
    b[6] = 0x90;
    BASE.store(base, Ordering::SeqCst);
    let _ = NATIVES.set(natives);
    // SAFETY: the bytes were just verified, the store is atomic and
    // the cache flushed.
    if unsafe { !store_code(site, u64::from_le_bytes(b)) } {
        super::actions::log("scriptthread: the patch would not write");
        return false;
    }
    AT.store(site, Ordering::SeqCst);
    TRAMP.store(t, Ordering::SeqCst);
    OPEN.store(true, Ordering::SeqCst);
    super::actions::log(&format!("scriptthread: hooked at +{rva:#x}"));
    true
}

/// The trampoline's page, kept for the shutdown's restore.
static TRAMP: AtomicUsize = AtomicUsize::new(0);

/// The injected build's way out: the handler's prologue is put back —
/// no script thread ever enters the trampoline again — then the jobs
/// already inside are waited out. The trampoline's page is deliberately
/// never freed: a frame may still be executing its last instructions
/// while this module unloads, and four leaked kilobytes are nothing
/// next to a jump into freed memory. Without this restore the unload
/// left the title jumping into the module's empty space every frame —
/// the uninject crash.
#[cfg(windows)]
pub(crate) unsafe fn uninstall() -> bool {
    if !OPEN.swap(false, Ordering::SeqCst) {
        return true;
    }
    // No new job runs, and a queued one answers nothing.
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let site = AT.swap(0, Ordering::SeqCst);
    if site != 0 {
        // Nothing in the hold allocates or logs: a suspended thread
        // could be sitting on the lock either of those needs, and the
        // hold would never lift — the whole title frozen.
        let restored = {
            let _held = super::hold_threads();
            // SAFETY: the bytes are the handler's own prologue, verified
            // at install; every other thread of the title is held.
            unsafe { store_code(site, EXPECT) }
        };
        if !restored {
            super::actions::log("scriptthread: the handler's prologue would not restore");
        }
    }
    // A script thread can still be inside on_tick: outwait it. The grace
    // first is not optional — a thread held (or simply preempted) between
    // the trampoline's first instruction and IN_FLIGHT's increment is not
    // counted yet; these few tens of milliseconds are many scheduling
    // quanta, after which every thread inside is visible in the counter.
    std::thread::sleep(std::time::Duration::from_millis(50));
    for _ in 0..400 {
        if IN_FLIGHT.load(Ordering::SeqCst) == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let clear = IN_FLIGHT.load(Ordering::SeqCst) == 0;
    if !clear {
        super::actions::log("scriptthread: a job was still in flight at the shutdown");
    }
    clear
}

#[cfg(not(windows))]
pub(crate) unsafe fn uninstall() {}

#[cfg(not(windows))]
pub(crate) unsafe fn install(_base: usize, _natives: Natives) -> bool {
    false
}
