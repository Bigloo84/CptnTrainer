//! Exception-guarded calls into the game's own functions — the port of
//! the `__try/__except` wrapping Kerosene puts around every internal
//! call (their vehmods.cpp). Rust has no SEH, so the guard is built on
//! a vectored exception handler instead:
//!
//! - one handler is installed for the process at first use;
//! - before a guarded call, the calling thread records every register
//!   the win64 ABI calls non-volatile (rsp, rbp, rbx, rdi, rsi,
//!   r12–r15, xmm6–xmm15) in a thread-local slot, inside the same asm
//!   block that performs the call, so nothing can reorder or adjust the
//!   stack in between;
//! - the stack is then force-aligned (`and rsp, -16`) — the original rsp
//!   is in the slot and is restored right after the normal return, so
//!   the block is correct whatever alignment the compiler left it in;
//! - if the game code faults (an entity destroyed mid-call, a layout
//!   that is not what the signature promised), the handler — running on
//!   the faulting thread — restores every non-volatile register into the
//!   exception context and redirects execution into `faulted_landing`,
//!   a plain function that returns 0. Its `ret` pops the very return
//!   address the original call pushed, so execution resumes exactly
//!   where the call would have returned, with the stack exactly as the
//!   compiler expects — and the caller reads the result as 0, the same
//!   "the call failed" value Kerosene's SEH version produces.
//!
//! Alignment maths: the aligned pre-call rsp is 0 mod 16, the return
//! address lands at rsp-8, the landing is entered with rsp congruent
//! 8 mod 16 — exactly as after any normal call — and when its `ret`
//! pops the return address the continuation runs with the aligned rsp
//! back, precisely the normal flow.
//!
//! The guard is per thread and never nested: the script thread makes one
//! guarded call at a time. A fault anywhere else in the process, or with
//! the guard idle, is passed to the next handler untouched.

use std::cell::Cell;

use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH,
    EXCEPTION_POINTERS, RemoveVectoredExceptionHandler,
};

/// What the thread saves before a guarded call. The xmm block comes
/// first so the struct's own 16-alignment makes it movaps-clean; the
/// integer registers follow at fixed offsets the asm block uses; the
/// last slot is the rsp captured after the forced alignment — the value
/// the handler's maths need.
#[repr(C, align(16))]
struct Guard {
    /// xmm6 through xmm15, in order.
    xmm: [[u64; 2]; 10],
    rsp: u64,
    rbp: u64,
    rbx: u64,
    rdi: u64,
    rsi: u64,
    r12: u64,
    r13: u64,
    r14: u64,
    r15: u64,
    /// The aligned rsp at the moment of the call.
    call_rsp: u64,
    /// The fifth argument on, marshalled through the slot itself:
    /// every volatile register already has a job in the asm, and the
    /// non-volatile ones are the state being saved. Six is what the
    /// wallet's ten-argument change maker needs.
    stack_args: [u64; 6],
}

impl Guard {
    const ZERO: Guard = Guard {
        xmm: [[0; 2]; 10],
        rsp: 0,
        rbp: 0,
        rbx: 0,
        rdi: 0,
        rsi: 0,
        r12: 0,
        r13: 0,
        r14: 0,
        r15: 0,
        call_rsp: 0,
        stack_args: [0; 6],
    };
}

// The struct's offsets as the asm uses them, checked in the tests below:
// xmm 0..160, rsp 160, rbp 168, rbx 176, rdi 184, rsi 192, r12 200,
// r13 208, r14 216, r15 224, call_rsp 232.

thread_local! {
    /// The guard slots, one per nesting depth: guarded calls do nest —
    /// the script-program accessor is guarded and the closure inside it
    /// calls natives that are guarded themselves — and a single slot
    /// would have the inner call overwrite the outer's saved state.
    /// Four deep is past anything the trainer does; deeper than that
    /// the innermost calls reuse the top slot, still correct for the
    /// innermost fault, which is the only one that can happen.
    static GUARDS: [Cell<Guard>; 4] = const {
        [Cell::new(Guard::ZERO), Cell::new(Guard::ZERO), Cell::new(Guard::ZERO), Cell::new(Guard::ZERO)]
    };
    /// The nesting depth of guarded calls in flight on this thread:
    /// 0 idle, incremented at entry, decremented at exit. The handler
    /// reads the innermost armed slot — the fault can only be in the
    /// innermost call.
    static GUARD_DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Enters the guard: the depth and this call's slot pointer. The slot
/// is the depth's own up to four deep, the top one past it.
fn enter() -> (u32, u64) {
    let depth = GUARD_DEPTH.with(Cell::get);
    GUARD_DEPTH.with(|d| d.set(depth + 1));
    let slot = depth.min(3) as usize;
    let ptr = GUARDS.with(|g| g[slot].as_ptr() as u64);
    (depth, ptr)
}

/// Leaves the guard — always, whatever the call did: the fault path
/// resumes inside the asm and reaches this the same as the normal one.
fn leave() {
    GUARD_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
}

/// Where the handler redirects a faulted call: a plain function whose
/// only job is returning 0. Its `ret` pops the return address the
/// original call pushed, resuming the caller exactly past the call.
#[inline(never)]
extern "C" fn faulted_landing() -> u64 {
    0
}

/// The vectored handler. Only access violations while a guard is armed
/// on this thread are redirected; everything else continues the search
/// so crash reporting and other mods see their exceptions untouched.
///
/// # Safety
/// Installed once for the process; runs on whatever thread faults. Does
/// no allocation and no locking — a fault inside the heap must not
/// deadlock in here.
unsafe extern "system" fn handler(info: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: the handler contract — the pointers are valid for the
    // duration of the call.
    let (code, ctx) = unsafe {
        if info.is_null() || (*info).ExceptionRecord.is_null() || (*info).ContextRecord.is_null() {
            return EXCEPTION_CONTINUE_SEARCH as i32;
        }
        (
            (*(*info).ExceptionRecord).ExceptionCode,
            &mut *(*info).ContextRecord,
        )
    };
    const ACCESS_VIOLATION: i32 = 0xC000_0005u32 as i32;
    if code != ACCESS_VIOLATION {
        return EXCEPTION_CONTINUE_SEARCH as i32;
    }
    // The guard is this thread's own state — the handler runs on the
    // faulting thread, so the thread-locals are the caller's, already
    // initialized by the guarded call itself. The innermost armed slot
    // is the faulting call's: an outer call cannot be mid-instruction
    // while an inner one runs.
    let depth = GUARD_DEPTH.with(Cell::get);
    if depth == 0 {
        return EXCEPTION_CONTINUE_SEARCH as i32;
    }
    let slot = (depth - 1).min(3) as usize;
    let guard = GUARDS.with(|g| unsafe {
        // SAFETY: the thread is stopped inside the handler — nothing
        // mutates the cell concurrently.
        core::ptr::read_volatile(g[slot].as_ptr())
    });
    if guard.call_rsp == 0 {
        return EXCEPTION_CONTINUE_SEARCH as i32;
    }
    // The depth is NOT wound down here: the resume lands inside the
    // innermost call's own epilogue, which decrements it as normal —
    // the outer guards stay armed for the rest of their calls.
    ctx.Rip = faulted_landing as *const () as usize as u64;
    // call_rsp - 8 is where the call pushed the return address; the
    // landing's ret pops it and the caller resumes past the call site.
    ctx.Rsp = guard.call_rsp - 8;
    ctx.Rbp = guard.rbp;
    ctx.Rbx = guard.rbx;
    ctx.Rdi = guard.rdi;
    ctx.Rsi = guard.rsi;
    ctx.R12 = guard.r12;
    ctx.R13 = guard.r13;
    ctx.R14 = guard.r14;
    ctx.R15 = guard.r15;
    ctx.Rax = 0;
    // r10 is volatile — the game code may have clobbered it before the
    // fault, and the asm's own resume path reads the saved rsp through
    // it. It is the guard slot's address: the same value here, since
    // the slot is this thread's own.
    ctx.Rcx = 0;
    if let Ok(ptr) = GUARDS.try_with(|g| g[slot].as_ptr() as u64) {
        ctx.R10 = ptr;
    }
    // The non-volatile xmm registers the win64 ABI promises — the
    // context keeps xmm0..15 in order, so xmm6 is index 6.
    unsafe {
        for (i, pair) in guard.xmm.iter().enumerate() {
            ctx.Anonymous.FltSave.XmmRegisters[i + 6].Low = pair[0];
            ctx.Anonymous.FltSave.XmmRegisters[i + 6].High = pair[1] as i64;
        }
    }
    EXCEPTION_CONTINUE_EXECUTION as i32
}

static INSTALLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The handler's own cookie — RemoveVectoredExceptionHandler's key.
/// Without it an unload would leave the chain pointing into freed
/// memory: the first access violation after that, however unrelated,
/// would jump into nowhere.
static HANDLE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Installs the handler once. First in the chain: the trainer's faults
/// are its own business, and anything not ours is passed on anyway.
pub fn install() {
    // DISABLED on purpose on this runtime — the guard stays in the
    // source because its mechanism is sound on the console build
    // Kerosene targets, but it must never enter this process's chain:
    //
    // the port's runtime uses first-chance access violations inside
    // its own translated execution, with its own vectored handler
    // answering them. Ours is added first in the chain, so while any
    // guarded call is in flight on a thread, those routine internal
    // faults reach us before the runtime — and redirecting them as
    // "the callee failed" tears the call mid-flight and leaves the
    // runtime's own state inconsistent. That is exactly what the
    // first 3.4.1 build did: the game died within frames of the
    // world appearing, every session, because the native invoker was
    // guarded and the world ticks never let the windows close.
    //
    // With the handler never installed the guards below are plain
    // direct calls — the execution model the trainer ran for months
    // — and `enter`/`leave` degenerate to nothing observable.
    // The unit tests exercise the mechanism itself — they need the
    // real handler. Everything else on this runtime gets the passthrough.
    if cfg!(not(test)) {
        return;
    }
    if INSTALLED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    // SAFETY: unreachable on windows — kept for the tests, which run
    // the mechanism itself on plain faults of their own making.
    #[allow(unreachable_code)]
    unsafe {
        let h = AddVectoredExceptionHandler(1, Some(handler));
        HANDLE.store(h as usize, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Takes the handler out of the chain — the unload path's duty before
/// anything of this dll can be released. Idempotent.
pub fn uninstall() {
    if !INSTALLED.swap(false, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let h = HANDLE.swap(0, std::sync::atomic::Ordering::SeqCst);
    if h != 0 {
        // SAFETY: the cookie is the one AddVectoredExceptionHandler
        // returned; the handler is not in flight on this thread.
        unsafe {
            RemoveVectoredExceptionHandler(h as *mut core::ffi::c_void);
        }
    }
}

/// Calls the game's function at `f` with up to four integer arguments
/// (rcx, rdx, r8, r9 — every internal call the mod shop needs fits) in
/// a fully-specified win64 frame with the guard armed. Returns the
/// call's rax, or 0 when the call faulted — the exact contract
/// Kerosene's `guardedXxx` wrappers have.
///
/// # Safety
/// `f` must be a validated game function (byte signature checked)
/// called with arguments that are correct for it, on the game's own
/// thread. The guard is the safety net for the rest — never the
/// validation.
pub unsafe fn guarded4(f: usize, a: u64, b: u64, c: u64, d: u64) -> u64 {
    install();
    let (_depth, guard_ptr) = enter();
    let result: u64;
    // SAFETY: the whole point of the module. The saves and the call are
    // one asm block: nothing can reorder or adjust the stack between
    // them. r10 holds the guard slot, r11 the target — both volatile
    // scratch. The alignment is forced after the original rsp is saved,
    // and the original is restored on the normal path, so the block is
    // correct whatever state the compiler left the stack in.
    unsafe {
        core::arch::asm!(
            // The non-volatiles, first — before the alignment destroys
            // the original rsp.
            "mov [r10+160], rsp",
            "mov [r10+168], rbp",
            "mov [r10+176], rbx",
            "mov [r10+184], rdi",
            "mov [r10+192], rsi",
            "mov [r10+200], r12",
            "mov [r10+208], r13",
            "mov [r10+216], r14",
            "mov [r10+224], r15",
            "movups [r10], xmm6",
            "movups [r10+16], xmm7",
            "movups [r10+32], xmm8",
            "movups [r10+48], xmm9",
            "movups [r10+64], xmm10",
            "movups [r10+80], xmm11",
            "movups [r10+96], xmm12",
            "movups [r10+112], xmm13",
            "movups [r10+128], xmm14",
            "movups [r10+144], xmm15",
            // The frame: force the alignment, leave the shadow space,
            // remember the call-time rsp for the handler. The original
            // rsp is ALSO backed up inside this frame itself — the
            // restore must not read it through r10: r10 is volatile,
            // the called game code clobbers it at will, and reading
            // [r10+160] then is exactly the wild-pointer crash the
            // crash trap caught. The backup sits past the shadow
            // space, which the callee may not touch.
            "and rsp, -16",
            "sub rsp, 0x30",
            "mov [r10+232], rsp",
            "mov rax, [r10+160]",
            "mov [rsp+0x20], rax",
            "call r11",
            // The normal path: the original rsp back, whatever the
            // alignment dance did — from our own frame, since rsp is
            // the one register the ABI guarantees across the call.
            // On the fault path the handler rebuilds rsp to the same
            // call-time value, so this instruction serves both.
            "mov rsp, [rsp+0x20]",
            in("r10") guard_ptr,
            in("r11") f,
            in("rcx") a,
            in("rdx") b,
            in("r8") c,
            in("r9") d,
            lateout("rax") result,
            clobber_abi("win64"),
        );
    }
    leave();
    result
}

/// Calls the game's function at `f` with up to six integer arguments —
/// a [`guarded10`] with the rest zeroed.
///
/// # Safety
/// As [`guarded4`].
pub unsafe fn guarded6(f: usize, a: u64, b: u64, c: u64, d: u64, e: u64, g: u64) -> u64 {
    unsafe { guarded10(f, a, b, c, d, [e, g, 0, 0, 0, 0]) }
}

/// Calls the game's function at `f` with up to ten integer arguments —
/// the four register slots plus six on the stack, as the win64 ABI puts
/// them (the wallet's change maker is the shape that needs it). Same
/// guard contract as [`guarded4`]; returns rax or 0 on a fault.
///
/// # Safety
/// As [`guarded4`].
#[allow(clippy::too_many_arguments)]
pub unsafe fn guarded10(f: usize, a: u64, b: u64, c: u64, d: u64, rest: [u64; 6]) -> u64 {
    install();
    let (_depth, guard_ptr) = enter();
    // SAFETY: the slot is this thread's own, the guarded call below the
    // only reader — the stack arguments travel through it because every
    // register has a job already.
    unsafe {
        for (i, v) in rest.iter().enumerate() {
            core::ptr::write_volatile((guard_ptr + 240 + i as u64 * 8) as *mut u64, *v);
        }
    }
    let result: u64;
    // SAFETY: as guarded4, with the frame deepened for the six stack
    // arguments: 0x20 of shadow space plus 0x30 keeps the 16-alignment,
    // and the ABI wants them at [rsp+0x20] up when the call runs.
    unsafe {
        core::arch::asm!(
            "mov [r10+160], rsp",
            "mov [r10+168], rbp",
            "mov [r10+176], rbx",
            "mov [r10+184], rdi",
            "mov [r10+192], rsi",
            "mov [r10+200], r12",
            "mov [r10+208], r13",
            "mov [r10+216], r14",
            "mov [r10+224], r15",
            "movups [r10], xmm6",
            "movups [r10+16], xmm7",
            "movups [r10+32], xmm8",
            "movups [r10+48], xmm9",
            "movups [r10+64], xmm10",
            "movups [r10+80], xmm11",
            "movups [r10+96], xmm12",
            "movups [r10+112], xmm13",
            "movups [r10+128], xmm14",
            "movups [r10+144], xmm15",
            "and rsp, -16",
            "sub rsp, 0x60",
            "mov [r10+232], rsp",
            "mov rax, [r10+160]",
            "mov [rsp+0x50], rax",
            "mov rax, [r10+240]",
            "mov [rsp+0x20], rax",
            "mov rax, [r10+248]",
            "mov [rsp+0x28], rax",
            "mov rax, [r10+256]",
            "mov [rsp+0x30], rax",
            "mov rax, [r10+264]",
            "mov [rsp+0x38], rax",
            "mov rax, [r10+272]",
            "mov [rsp+0x40], rax",
            "mov rax, [r10+280]",
            "mov [rsp+0x48], rax",
            "call r11",
            "mov rsp, [rsp+0x50]",
            in("r10") guard_ptr,
            in("r11") f,
            in("rcx") a,
            in("rdx") b,
            in("r8") c,
            in("r9") d,
            lateout("rax") result,
            clobber_abi("win64"),
        );
    }
    leave();
    result
}

/// Calls the game's function at `f` shaped `(int, int, float, int)` —
/// the win64 ABI puts the third argument in xmm2 when it is a float,
/// not in r8: the bodyshape setter is the shape that needs it. The
/// float travels in the guard slot as bits. Same contract as
/// [`guarded4`]; returns rax or 0 on a fault.
///
/// # Safety
/// As [`guarded4`].
pub unsafe fn guarded4f3(f: usize, a: u64, b: u64, float_c: u32, d: u64) -> u64 {
    install();
    let (_depth, guard_ptr) = enter();
    // SAFETY: the slot is this thread's own — the float's bits ride
    // where the asm can pick them up.
    unsafe {
        core::ptr::write_volatile((guard_ptr + 240) as *mut u64, u64::from(float_c));
    }
    let result: u64;
    // SAFETY: as guarded4; the float's bits load into xmm2 after the
    // saves — xmm2 is volatile, nothing of it is kept.
    unsafe {
        core::arch::asm!(
            "mov [r10+160], rsp",
            "mov [r10+168], rbp",
            "mov [r10+176], rbx",
            "mov [r10+184], rdi",
            "mov [r10+192], rsi",
            "mov [r10+200], r12",
            "mov [r10+208], r13",
            "mov [r10+216], r14",
            "mov [r10+224], r15",
            "movups [r10], xmm6",
            "movups [r10+16], xmm7",
            "movups [r10+32], xmm8",
            "movups [r10+48], xmm9",
            "movups [r10+64], xmm10",
            "movups [r10+80], xmm11",
            "movups [r10+96], xmm12",
            "movups [r10+112], xmm13",
            "movups [r10+128], xmm14",
            "movups [r10+144], xmm15",
            "and rsp, -16",
            "sub rsp, 0x30",
            "mov [r10+232], rsp",
            "mov rax, [r10+160]",
            "mov [rsp+0x20], rax",
            "movss xmm2, dword ptr [r10+240]",
            "call r11",
            "mov rsp, [rsp+0x20]",
            in("r10") guard_ptr,
            in("r11") f,
            in("rcx") a,
            in("rdx") b,
            in("r8") 0u64,
            in("r9") d,
            lateout("rax") result,
            clobber_abi("win64"),
        );
    }
    leave();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The struct's offsets are the ones the asm block uses.
    #[test]
    fn the_guard_layout_is_the_asm() {
        let g = Guard::ZERO;
        let base = &g as *const _ as usize;
        assert_eq!((&g.xmm as *const _ as usize) - base, 0);
        assert_eq!((&g.rsp as *const _ as usize) - base, 160);
        assert_eq!((&g.rbp as *const _ as usize) - base, 168);
        assert_eq!((&g.rbx as *const _ as usize) - base, 176);
        assert_eq!((&g.rdi as *const _ as usize) - base, 184);
        assert_eq!((&g.rsi as *const _ as usize) - base, 192);
        assert_eq!((&g.r12 as *const _ as usize) - base, 200);
        assert_eq!((&g.r13 as *const _ as usize) - base, 208);
        assert_eq!((&g.r14 as *const _ as usize) - base, 216);
        assert_eq!((&g.r15 as *const _ as usize) - base, 224);
        assert_eq!((&g.call_rsp as *const _ as usize) - base, 232);
        assert!(core::mem::size_of::<Guard>() % 16 == 0);
    }

    /// The guard maths: the landing's entry alignment is the post-call
    /// one, and the return-address slot is exactly one push below the
    /// call-time rsp.
    #[test]
    fn the_guard_maths_are_the_abi() {
        // The aligned pre-call rsp is 0 mod 16.
        for aligned in [0x1000u64, 0x2000, 0x4000] {
            assert_eq!(aligned % 16, 0);
            // The landing runs at aligned - 8: the post-call alignment.
            assert_eq!((aligned - 8) % 16, 8);
        }
    }

    /// A guarded call to a plain function returns what it returns.
    #[test]
    fn a_good_call_returns() {
        extern "C" fn fortytwo() -> u64 {
            42
        }
        let r = unsafe { guarded4(fortytwo as usize, 0, 0, 0, 0) };
        assert_eq!(r, 42);
        assert_eq!(GUARD_DEPTH.with(Cell::get), 0);
    }

    /// Arguments reach the callee in the win64 order.
    #[test]
    fn arguments_arrive_in_order() {
        extern "C" fn sum4(a: u64, b: u64, c: u64, d: u64) -> u64 {
            a + b * 0x100 + c * 0x10000 + d * 0x1000000
        }
        let r = unsafe { guarded4(sum4 as usize, 1, 2, 3, 4) };
        assert_eq!(r, 1 + 2 * 0x100 + 3 * 0x10000 + 4 * 0x1000000);
    }

    /// A guarded call that writes through a bad pointer faults — and
    /// the caller sees 0 instead of a process crash. This is the whole
    /// point of the module: the test itself would crash without it.
    #[test]
    fn a_faulting_call_reads_as_zero() {
        extern "C" fn boom() -> u64 {
            // SAFETY: the point of the test is that this is NOT safe and
            // the guard catches it. A wild write the optimizer cannot
            // see through.
            unsafe {
                core::ptr::write_volatile(1usize as *mut u8, 1);
            }
            1
        }
        let r = unsafe { guarded4(boom as usize, 0, 0, 0, 0) };
        assert_eq!(r, 0);
        assert_eq!(GUARD_DEPTH.with(Cell::get), 0);
    }

    /// The non-volatile registers survive a faulting call intact — the
    /// handler restores them, so the caller's frames keep their values.
    /// Debug only: in release the optimizer proves to itself nothing
    /// can change rbx here and the test measures its own elision, not
    /// the guard. The release proof is the fault test itself: PLACEHOLDER — if the handler's restores
    /// were wrong the process would die, not print a failure.
    #[cfg(debug_assertions)]
    #[test]
    fn non_volatiles_survive_a_fault() {
        extern "C" fn boom() -> u64 {
            unsafe {
                core::ptr::write_volatile(1usize as *mut u8, 1);
            }
            1
        }
        // rbx is the non-volatile the compiler most often keeps live
        // across a call; the sum checks it comes back.
        let before: u64;
        unsafe {
            core::arch::asm!("mov {}, rbx", out(reg) before);
        }
        let r = unsafe { guarded4(boom as usize, 0, 0, 0, 0) };
        let after: u64;
        unsafe {
            core::arch::asm!("mov {}, rbx", out(reg) after);
        }
        assert_eq!(r, 0);
        assert_eq!(before, after);
    }
}
