//! The crash trap: a vectored exception handler installed LAST in the
//! chain — never ahead of the runtime's own handlers, never redirecting
//! anything. Its only job is evidence: when an access violation is
//! about to take the process down, it writes the faulting RIP, the
//! module-relative offsets it can resolve, and the registers to
//! `crash.txt` beside the trainer's other logs, then passes the
//! exception on untouched. The runtime's own recorder sees exactly
//! what it would have seen without us.
//!
//! Why last and never first: the port's runtime uses first-chance
//! access violations inside its normal translated execution. Anything
//! earlier in the chain that acts on them corrupts its mechanics —
//! that was the first 3.4.1 build's world-entry crash. This trap only
//! ever observes; on the faults that matter (the fatal ones) the
//! handlers before it have already passed.

use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleHandleExW,
};

/// The trainer's own module base, captured at install.
static OWN_BASE: AtomicUsize = AtomicUsize::new(0);
/// The title image's base and size, fed by the boot when it knows them.
static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);
static TITLE_SIZE: AtomicUsize = AtomicUsize::new(0);

/// The boot tells the trap where the title image sits, so the report
/// can say `larp-image+0x…` for frames in it.
pub fn note_title(base: usize, size: usize) {
    TITLE_BASE.store(base, Ordering::SeqCst);
    TITLE_SIZE.store(size, Ordering::SeqCst);
}

/// Writes bytes to the report — append mode, one file per process.
fn report(text: &str) {
    let dir = std::env::temp_dir().join("CptnTrainer-actions");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("crash.txt");
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(text.as_bytes());
    }
}

/// hex without allocation beyond the small String.
fn hex(v: u64) -> String {
    format!("{v:#x}")
}

/// Resolves `rip` against the known modules; the trap's own lines.
fn resolve(rip: u64) -> String {
    let own = OWN_BASE.load(Ordering::SeqCst);
    if own != 0 && rip as usize >= own {
        // the dll is a few tens of MB — anything below it and not too
        // far is plausibly ours
        if (rip as usize) - own < 0x0400_0000 {
            return format!("CptnTrainer+{:#x}", (rip as usize) - own);
        }
    }
    let tb = TITLE_BASE.load(Ordering::SeqCst);
    let ts = TITLE_SIZE.load(Ordering::SeqCst);
    if tb != 0 && (rip as usize) >= tb && (rip as usize) - tb < ts.max(0x2000_0000) {
        return format!("larp-image+{:#x}", (rip as usize) - tb);
    }
    hex(rip)
}

/// The handler: observe, write, pass on. NEVER continue-execution.
///
/// # Safety
/// Installed once; runs on the faulting thread. It allocates (the
/// report path) — acceptable here because it only runs when the
/// process is already dying, never in the runtime's routine first-
/// chance traffic: those are answered by handlers ahead of us, and
/// the ones that reach us are fatal by construction.
unsafe extern "system" fn trap(info: *mut EXCEPTION_POINTERS) -> i32 {
    unsafe {
        if info.is_null() || (*info).ExceptionRecord.is_null() || (*info).ContextRecord.is_null() {
            return EXCEPTION_CONTINUE_SEARCH as i32;
        }
        let rec = &*(*info).ExceptionRecord;
        let ctx = &*(*info).ContextRecord;
        let code = rec.ExceptionCode;
        const ACCESS_VIOLATION: i32 = 0xC000_0005u32 as i32;
        if code != ACCESS_VIOLATION {
            return EXCEPTION_CONTINUE_SEARCH as i32;
        }
        // One report per process is plenty — the first fault is the
        // honest one; everything after is the wreck falling apart.
        static DONE: AtomicUsize = AtomicUsize::new(0);
        if DONE.swap(1, Ordering::SeqCst) != 0 {
            return EXCEPTION_CONTINUE_SEARCH as i32;
        }
        let rip = ctx.Rip;
        let fault_addr = if rec.NumberParameters >= 2 {
            *rec.ExceptionInformation.get_unchecked(1)
        } else {
            0
        };
        let mut text = String::with_capacity(600);
        text.push_str(&format!(
            "crash: av at {} faulting-address {:#x}\n",
            resolve(rip),
            fault_addr
        ));
        text.push_str(&format!(
            "rip {:#x} rsp {:#x} rax {:#x} rbx {:#x} rcx {:#x} rdx {:#x}\n",
            rip, ctx.Rsp, ctx.Rax, ctx.Rbx, ctx.Rcx, ctx.Rdx
        ));
        text.push_str(&format!(
            "r8 {:#x} r9 {:#x} rsi {:#x} rdi {:#x} rbp {:#x}\n",
            ctx.R8, ctx.R9, ctx.Rsi, ctx.Rdi, ctx.Rbp
        ));
        // A few return addresses off the stack — coarse but often the
        // whole story. The reads go through the checked memory path,
        // never raw dereferences.
        text.push_str("stack-scan:");
        for i in 0..24usize {
            let at = ctx.Rsp as usize + i * 8;
            if let Some(v) = super::mem::read_u64(at) {
                let own = OWN_BASE.load(Ordering::SeqCst);
                let tb = TITLE_BASE.load(Ordering::SeqCst);
                let ts = TITLE_SIZE.load(Ordering::SeqCst);
                if own != 0 && v as usize >= own && (v as usize) - own < 0x0400_0000 {
                    text.push_str(&format!(" CptnTrainer+{:#x}", (v as usize) - own));
                } else if tb != 0 && v as usize >= tb && (v as usize) - tb < ts.max(0x2000_0000) {
                    text.push_str(&format!(" larp-image+{:#x}", (v as usize) - tb));
                }
            }
        }
        text.push('\n');
        report(&text);
        EXCEPTION_CONTINUE_SEARCH as i32
    }
}

static INSTALLED: AtomicUsize = AtomicUsize::new(0);

/// Installs the trap last in the chain. Idempotent.
pub fn install() {
    if INSTALLED.swap(1, Ordering::SeqCst) != 0 {
        return;
    }
    unsafe {
        // The dll's own base for module-relative reporting.
        let mut module: usize = 0;
        if GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            install as *const () as usize as *const u16,
            &mut module as *mut usize as _,
        ) != 0
        {
            OWN_BASE.store(module, Ordering::SeqCst);
        }
        // 0 = last: the runtime's handlers answer their routine faults
        // first; what reaches us is already fatal.
        AddVectoredExceptionHandler(0, Some(trap));
    }
}
