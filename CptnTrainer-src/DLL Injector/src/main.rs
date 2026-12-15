// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! ============================================================================

// The exe ships as CptnTrainer-Injector.exe: the crate keeps the branded name.
#![allow(non_snake_case)]

#![windows_subsystem = "windows"]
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

// The Win32 surface is unsafe end to end.
#![allow(unsafe_op_in_unsafe_fn)]

use std::collections::HashSet;
use std::ffi::c_void;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{CloseHandle, FALSE, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
    MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows_sys::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
};
use windows_sys::Win32::System::Threading::{
    CreateRemoteThread, GetExitCodeThread, OpenProcess, WaitForSingleObject, PROCESS_CREATE_THREAD,
    PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
};
use windows_sys::Win32::System::Console::{
    CONSOLE_SCREEN_BUFFER_INFO, COORD, GetConsoleMode, GetConsoleScreenBufferInfo, GetStdHandle,
    ReadConsoleInputW, SetConsoleMode, SetConsoleScreenBufferSize, SetConsoleWindowInfo,
    SMALL_RECT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, INPUT_RECORD, KEY_EVENT, STD_INPUT_HANDLE,
    STD_OUTPUT_HANDLE,
};

mod lang;
mod logs;
#[cfg(windows)]
mod update;
#[cfg(windows)]
mod gui;

/// The crash file's path, wide and NUL-ended, built once at startup.
/// The trap itself must not allocate — it can run in the wreckage of a
/// corrupted heap — so everything it needs is ready before anything
/// can crash.
#[cfg(windows)]
static CRASH_PATH: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();

/// Prepares the crash trap's one runtime need: the file's path.
#[cfg(windows)]
fn arm_crash_path() {
    let mut wide_path: Vec<u16> = log_path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new(""))
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .collect();
    if !wide_path.is_empty() && wide_path.last() != Some(&(b'\\' as u16)) {
        wide_path.push(b'\\' as u16);
    }
    wide_path.extend("injector-crash.txt".encode_utf16());
    wide_path.push(0);
    let _ = CRASH_PATH.set(wide_path);
}

/// The crash trap: an access violation leaves its code, address and
/// the module-relative offset in `injector-crash.txt` beside the log
/// before the process dies — the heap-corruption hunt needs the true
/// site.
///
/// Deliberately minimal: this runs in the wreckage of an exception,
/// possibly with the heap itself corrupt — the old version captured a
/// backtrace, formatted strings and rewrote the file, all of which
/// allocate and can deadlock or crash again inside the trap. So: no
/// allocation, no formatting machinery, no backtrace. Hex digits are
/// written by hand into a stack buffer, the file opened and written
/// with the raw syscalls, once. What it loses in beauty it wins in
/// ever being written at all.
#[cfg(windows)]
unsafe extern "system" fn crash_trap(
    info: *mut windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
) -> i32 {
    use windows_sys::Win32::Storage::FileSystem::{
        CREATE_ALWAYS, CreateFileW, FILE_ATTRIBUTE_NORMAL, WriteFile,
    };
    const GENERIC_WRITE: u32 = 0x4000_0000;
    let (mut code, mut addr) = (0i32, 0usize);
    if !info.is_null() {
        let rec = (*info).ExceptionRecord;
        if !rec.is_null() {
            code = (*rec).ExceptionCode;
            addr = (*rec).ExceptionAddress as usize;
        }
    }
    // First-chance noise (the RPC runtime throws and catches its own
    // exceptions in normal operation) — only fatal status codes matter.
    if (code as u32) & 0xC000_0000 != 0xC000_0000 {
        return 0;
    }
    // The line, formatted without a single allocation: hex nibbles by
    // hand into a stack buffer.
    let base = GetModuleHandleW(std::ptr::null_mut()) as usize;
    let rva = addr.wrapping_sub(base);
    let mut buf = [0u8; 256];
    let mut at = 0usize;
    let put_hex = |buf: &mut [u8; 256], at: &mut usize, mut value: usize| {
        let mut digits = [0u8; 16];
        let mut n = 0;
        loop {
            digits[n] = b"0123456789abcdef"[value & 0xF];
            value >>= 4;
            n += 1;
            if value == 0 || n == 16 {
                break;
            }
        }
        for i in (0..n).rev() {
            if *at < buf.len() {
                buf[*at] = digits[i];
                *at += 1;
            }
        }
    };
    let put_str = |buf: &mut [u8; 256], at: &mut usize, text: &str| {
        for &b in text.as_bytes() {
            if *at < buf.len() {
                buf[*at] = b;
                *at += 1;
            }
        }
    };
    put_str(&mut buf, &mut at, "crash code 0x");
    put_hex(&mut buf, &mut at, code as u32 as usize);
    put_str(&mut buf, &mut at, " at 0x");
    put_hex(&mut buf, &mut at, addr);
    put_str(&mut buf, &mut at, " base 0x");
    put_hex(&mut buf, &mut at, base);
    put_str(&mut buf, &mut at, " rva 0x");
    put_hex(&mut buf, &mut at, rva);
    put_str(&mut buf, &mut at, "
");
    // The precomputed path — taken, never built: no allocation in here.
    static FALLBACK: &[u16] = &[
        b'i' as u16, b'n' as u16, b'j' as u16, b'e' as u16, b'c' as u16, b't' as u16, b'o' as u16,
        b'r' as u16, b'-' as u16, b'c' as u16, b'r' as u16, b'a' as u16, b's' as u16, b'h' as u16,
        b'.' as u16, b't' as u16, b'x' as u16, b't' as u16, 0,
    ];
    let path = CRASH_PATH.get().map(|v| v.as_slice()).unwrap_or(FALLBACK);
    let file = CreateFileW(
        path.as_ptr(),
        GENERIC_WRITE,
        0,
        std::ptr::null(),
        CREATE_ALWAYS,
        FILE_ATTRIBUTE_NORMAL,
        std::ptr::null_mut(),
    );
    if !file.is_null() && file as isize != -1 {
        let mut wrote = 0u32;
        WriteFile(file, buf.as_ptr() as *const _, at as u32, &mut wrote, std::ptr::null_mut());
        windows_sys::Win32::Foundation::CloseHandle(file);
    }
    0 // the search goes on — the process still dies, but the site is written
}

fn main() {
    #[cfg(windows)]
    arm_crash_path();
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::AddVectoredExceptionHandler(
            1,
            Some(crash_trap),
        );
    }
    // `trainer.exe logs`: the coloured, filterable tail of CptnTrainer.log
    // — it leaves on Q, no "press Enter" after.
    if std::env::args().nth(1).is_some_and(|a| a == "logs") {
        // The release executable is a windowed app; bring up a console for
        // the existing text log viewer when it is explicitly requested.
        unsafe { windows_sys::Win32::System::Console::AllocConsole(); }
        std::process::exit(logs::run());
    }
    // A normal launch opens the graphical process picker. Arguments keep
    // the command-line injector available for scripts and the log viewer.
    if std::env::args().nth(1).is_none() {
        #[cfg(windows)]
        gui::run();
        #[cfg(not(windows))]
        eprintln!("The graphical injector is available on Windows only.");
        return;
    }
    unsafe { windows_sys::Win32::System::Console::AllocConsole(); }
    let code = run();
    // Double-clicked, the console would close before a failure is read —
    // a success already exited on its own after a short pause.
    if code == 0 {
        return;
    }
    println!("Press Enter to close.");
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    std::process::exit(code);
}


/// Injection failure codes — a report's code points at the step that
/// failed: INJ-01 staging the DLL, INJ-02 target lookup, INJ-03 picker,
/// INJ-04 already loaded, INJ-05 OpenProcess, INJ-06 VirtualAllocEx,
/// INJ-07 WriteProcessMemory, INJ-08 LoadLibraryW address, INJ-09
/// CreateRemoteThread, INJ-10 the remote load's result.
const E_STAGE: &str = "INJ-01";
const E_TARGET: &str = "INJ-02";
const E_PICK: &str = "INJ-03";
const E_LOADED: &str = "INJ-04";
const E_OPEN: &str = "INJ-05";
const E_ALLOC: &str = "INJ-06";
const E_WRITE: &str = "INJ-07";
const E_LLL: &str = "INJ-08";
const E_THREAD: &str = "INJ-09";
const E_RESULT: &str = "INJ-10";
/// INJ-11: a trainer DLL is already injected in another process — only
/// one exe may carry it at a time.
const E_ANYWHERE: &str = "INJ-11";

fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dll = match stage_dll() {
        Ok(path) => path,
        Err(why) => {
            eprintln!("[{E_STAGE}] cannot stage CptnTrainer.dll: {why}");
            log_line(&format!("injector: [{E_STAGE}] cannot stage CptnTrainer.dll: {why}"));
            return 2;
        }
    };
    let pid = match args.first() {
        Some(arg) => match target(arg) {
            Ok(pid) => pid,
            Err(why) => {
                eprintln!("[{E_TARGET}] {why}");
                log_line(&format!("injector: [{E_TARGET}] {why}"));
                return 2;
            }
        },
        None => match pick() {
            Ok(pid) => pid,
            Err(why) => {
                eprintln!("[{E_PICK}] {why}");
                log_line(&format!("injector: [{E_PICK}] {why}"));
                return 1;
            }
        },
    };
    // A copy still mapped from a previous run (an uninject that could
    // not restore the title's call leaves it loaded, inert): LoadLibraryW
    // on the same path would only bump its refcount — nothing would
    // start. Say so instead of pretending the injection worked.
    if has_trainer_module(pid) {
        eprintln!(
            "[{E_LOADED}] CptnTrainer.dll is already loaded in process {pid} — the previous copy never unloaded. Restart the game, then inject again."
        );
        log_line(&format!(
            "injector: [{E_LOADED}] process {pid} already has CptnTrainer.dll loaded; injection skipped"
        ));
        return 1;
    }
    // One trainer at a time, system-wide: another process already
    // carrying the DLL means this injection would make a second
    // instance — refused before anything is written remotely.
    if let Some(other) = trainer_elsewhere(pid) {
        eprintln!(
            "[{E_ANYWHERE}] CptnTrainer.dll is already injected in {} (pid {}) — only one instance is allowed. Close it first.",
            other.exe, other.pid
        );
        log_line(&format!(
            "injector: [{E_ANYWHERE}] dll already in {} (pid {}); injection into {pid} refused",
            other.exe, other.pid
        ));
        return 1;
    }
    match inject(pid, &dll) {
        Ok(()) => {
            println!("CptnTrainer.dll is in process {pid}.");
            println!("In the game: F5 or RB + A on the pad opens the trainer.");
            println!("Its log: {}", log_path().display());
            log_line(&format!("injector: CptnTrainer.dll injected into process {pid}"));
            // Done: a successful injection closes the injector by
            // itself — the "Press Enter" prompt is for failures only.
            std::thread::sleep(std::time::Duration::from_millis(1_500));
            0
        }
        Err(why) => {
            eprintln!("injection into {pid} failed: {why}");
            log_line(&format!("injector: injection into {pid} failed: {why}"));
            1
        }
    }
}

/// A line for `CptnTrainer.log`, same file and stamp shape the DLL
/// writes — the viewer's Injection filter reads these.
fn log_line(line: &str) {
    let path = log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let s = t.as_secs();
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(
            f,
            "{:02}:{:02}:{:02}.{:03} {line}",
            s / 3600 % 24,
            s / 60 % 60,
            s % 60,
            t.subsec_millis()
        );
    }
}

/// The trainer dll, embedded into this exe at build time — the injector
/// is a single file, nothing needs to sit beside it. `include_bytes`
/// makes cargo rebuild when the dll changes, so BUILD scripts only need
/// to compile the trainer before the injector.
static EMBEDDED_DLL: &[u8] =
    include_bytes!("../../Trainer src/target/release/CptnTrainer.dll");

/// The DLL to inject: a `CptnTrainer.dll` beside this exe wins —
/// whatever is there is what gets loaded, no staging copy. Without
/// one, the embedded bytes are written next to the log and that
/// path is used. A copy already mapped by a running game locks the
/// staged file: when the bytes are already there the path is reused
/// without writing, and when they differ the DLL goes under a free
/// `CptnTrainer-N.dll` name — LoadLibraryW takes any path.
/// FNV-1a of bytes — the report's cheap fingerprint, so a stale copy
/// beside the exe can never hide behind the embedded build silently.
fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn stage_dll() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "the exe has no folder")
    })?;
    let local = dir.join("CptnTrainer.dll");
    if local.is_file() {
        // The beside copy wins by design — but say which one it is:
        // a forgotten stale DLL was the classic "the update does
        // nothing" trap, and the fingerprint settles it in one line.
        let embedded = fnv(EMBEDDED_DLL);
        match std::fs::read(&local) {
            Ok(bytes) => {
                let here = fnv(&bytes);
                if here == embedded {
                    println!("trainer dll: beside the exe, same as embedded ({here:016x})");
                } else {
                    println!(
                        "trainer dll: BESIDE the exe wins ({here:016x}) — embedded is {embedded:016x}; delete the beside copy if this is not on purpose"
                    );
                }
            }
            Err(_) => println!("trainer dll: beside the exe (unreadable for the fingerprint)"),
        }
        return Ok(local);
    }
    println!("trainer dll: embedded ({:016x})", fnv(EMBEDDED_DLL));
    // The embedded bytes stage next to the log — injection and install
    // both need a real file for LoadLibraryW / the mods copy.
    let Some(logs) = log_path().parent().map(|p| p.to_path_buf()) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "the log has no folder",
        ));
    };
    std::fs::create_dir_all(&logs)?;
    let staged = logs.join("CptnTrainer.dll");
    // A copy already staged with the same bytes is reused without a
    // write — the file may be locked by a running game right now.
    let same = std::fs::read(&staged)
        .map(|bytes| bytes == EMBEDDED_DLL)
        .unwrap_or(false);
    if same {
        return Ok(staged);
    }
    if std::fs::write(&staged, EMBEDDED_DLL).is_ok() {
        return Ok(staged);
    }
    // The staged copy is locked (a game is running with it mapped): a
    // free numbered name carries this round instead.
    for n in 1..100u32 {
        let alt = logs.join(format!("CptnTrainer-{n}.dll"));
        let alt_same = std::fs::read(&alt)
            .map(|bytes| bytes == EMBEDDED_DLL)
            .unwrap_or(false);
        if alt_same {
            return Ok(alt);
        }
        if !alt.exists() {
            std::fs::write(&alt, EMBEDDED_DLL)?;
            return Ok(alt);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::Other,
        "no free CptnTrainer-N.dll name left to stage the embedded dll",
    ))
}

/// `CptnTrainer.log` in the trainer's folder
/// (`%LOCALAPPDATA%\victory\CptnTrainer\`) — where the DLL reports, and
/// where the DLL itself is staged for LoadLibraryW. Same path the DLL's.
fn log_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(|dir| {
            PathBuf::from(dir)
                .join("victory")
                .join("CptnTrainer")
                .join("CptnTrainer.log")
        })
        .unwrap_or_else(|| {
            std::env::temp_dir()
                .join("victory-actions")
                .join("CptnTrainer.log")
        })
}

/// The pid `arg` names: a number, an exe's file name, or its full path.
fn target(arg: &str) -> Result<u32, String> {
    if let Ok(pid) = arg.parse::<u32>() {
        return processes()
            .iter()
            .any(|p| p.pid == pid)
            .then_some(pid)
            .ok_or_else(|| format!("no process {pid}"));
    }
    let want = PathBuf::from(arg);
    let name = want
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    // Exact names only: `victory.exe` must never land in
    // `notvictory.exe`. (A full path is fine too — only its file name
    // ever mattered, it is how the processes are listed.)
    let _ = want.is_absolute();
    let found: Vec<u32> = processes()
        .into_iter()
        .filter(|p| p.exe.to_lowercase() == name)
        .map(|p| p.pid)
        .collect();
    match found.len() {
        0 => Err(format!("no running process named {arg}")),
        1 => Ok(found[0]),
        _ => Err(format!("{arg} is running as {} processes; give a pid", found.len())),
    }
}

/// The game ports, in the order the picker lists them first.
const FAVORITES: &[&str] = &[
    "victory.exe",
    "darner.exe",
    "leonida.exe",
    "sixmoon.exe",
    "jaxe.exe",
    "vesper.exe",
    "larp.exe",
    "vodka.exe",
    "game_scarlett_master.exe",
];

/// Processes the picker never lists (browsers, shells, the loader's own
/// windows…). A pid or exe name typed at the prompt still reaches them.
const EXCLUDED: &[&str] = &[
    "explorer.exe",
    "vodka-launcher.exe",
    "Youtube Music.exe",
    "textinputhost.exe",
    "discord.exe",
    "firefox.exe",
    "svchost.exe",
    "svhost.exe",
    "foxhound.exe",
    "ChatGPT.exe",
    "devin.exe",
    "code.exe",
    "notepad.exe",
    "chrome.exe",
    "opera.exe",
    "windowsterminal.exe",
    "CptnTrainer-Injector.exe",
    "taskmgr.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "msedge.exe",
    "brave.exe",
    "telegram.exe",
    "whatsapp.exe",
    "spotify.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "EADesktop.exe",
    "battle.net.exe",
    "riotclientservices.exe",
    "overwolf.exe",
    "applicationframehost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "galaxyclient.exe",
    "curseforge.exe",
    "fork.exe",
    "vortex.exe",
    "modorganizer.exe",
    "lghub.exe",
    "icue.exe",
    "razer synapse 3.exe",
    "nvidia overlay.exe",
    "nvidia share.exe",
    "nvcontainer.exe",
    "radeonsoftware.exe",
    "msiafterburner.exe",
];

/// Whether `exe` is on the picker's exclusion list.
fn excluded(exe: &str) -> bool {
    let exe = exe.to_lowercase();
    // A launcher is never the game — no list needed, the name says it.
    exe.contains("launcher") || EXCLUDED.contains(&exe.as_str())
}

/// Whether `exe` is one of the picker's favorites.
fn favorite(exe: &str) -> bool {
    FAVORITES.iter().any(|f| exe.eq_ignore_ascii_case(f))
}

/// With no argument the user picks the process among the "Applications"
/// — the processes that own a visible window, like Task Manager's list —
/// never the background ones (svchost, system…). The detected game
/// candidates come first whatever their windows; a pid or an exe name
/// typed at the prompt still reaches any process through `target`.
fn pick() -> Result<u32, String> {
    // A favorite port running twice is ambiguous — which copy is the
    // game? Warn until only one remains: the user closes the extra,
    // Enter re-checks, Esc leaves.
    let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    loop {
        let running = processes();
        let mut duplicated = false;
        for fav in FAVORITES {
            let count = running
                .iter()
                .filter(|p| p.exe.eq_ignore_ascii_case(fav) && !excluded(&p.exe))
                .count();
            if count > 1 {
                println!(
                    "\x1b[33m{fav} is running as {count} processes — only one instance is required. Close the extra before injecting.\x1b[0m"
                );
                duplicated = true;
            }
        }
        if !duplicated {
            break;
        }
        println!("Press Enter to check again, Esc to cancel.");
        loop {
            match read_key(input)? {
                0x0D => break,
                0x1B => return Err("cancelled".into()),
                _ => continue,
            }
        }
    }
    let all = processes();
    let apps = app_pids();
    let mut shown_pids: Vec<u32> = Vec::new();
    // The favorites first, in their own order, whenever they run.
    for fav in FAVORITES {
        if let Some(p) = all.iter().find(|p| p.exe.eq_ignore_ascii_case(fav) && !excluded(&p.exe)) {
            shown_pids.push(p.pid);
        }
    }
    // Then the detected candidates (title image or known game exe),
    // then the other applications — exclusions dropped throughout.
    // `ports` remembers which pids are detected ports, whatever list
    // they landed in: the picker paints them white.
    let mut ports: HashSet<u32> = HashSet::new();
    for p in &all {
        if excluded(&p.exe) {
            continue;
        }
        if has_title_image(p.pid) || is_game_exe(&p.exe) {
            ports.insert(p.pid);
            if !shown_pids.contains(&p.pid) {
                shown_pids.push(p.pid);
            }
        }
    }
    for p in &all {
        if apps.contains(&p.pid) && !shown_pids.contains(&p.pid) && !excluded(&p.exe) {
            shown_pids.push(p.pid);
        }
    }
    if shown_pids.is_empty() {
        return Err("no application window found (a pid or exe name still works)".into());
    }
    let shown: Vec<&Proc> = shown_pids
        .iter()
        .filter_map(|pid| all.iter().find(|p| p.pid == *pid))
        .collect();
    choose(&shown, &ports)
}

/// The pids owning at least one visible top-level window.
fn app_pids() -> HashSet<u32> {
    let mut pids = HashSet::new();
    // SAFETY: the callback only inserts into the set it is handed.
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> i32 {
        if IsWindowVisible(hwnd) != 0 {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 {
                (*(lp as *mut HashSet<u32>)).insert(pid);
            }
        }
        1
    }
    // SAFETY: a plain enumeration; `each` keeps the walk going (nonzero).
    unsafe {
        EnumWindows(Some(each), &mut pids as *mut HashSet<u32> as LPARAM);
    }
    pids
}

/// Up/Down move the highlight, Enter picks, Esc cancels. The list is
/// redrawn in place through ANSI escapes (virtual terminal processing
/// is switched on for the console; without it the redraws just scroll).
fn choose(shown: &[&Proc], ports: &HashSet<u32>) -> Result<u32, String> {
    const VK_UP: u16 = 0x26;
    const VK_DOWN: u16 = 0x28;
    const VK_RETURN: u16 = 0x0D;
    const VK_ESCAPE: u16 = 0x1B;

    let out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    let mut mode = 0u32;
    // SAFETY: plain console-mode query/set on our own stdout handle.
    unsafe {
        if GetConsoleMode(out, &mut mode) != 0 {
            let _ = SetConsoleMode(out, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
    }
    let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };

    // The window is sized to the list once, here.
    let cols = shown
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let mark = if favorite(&p.exe) { "* " } else { "  " };
            format!("> {:>2}. {:>7}  {}{}", i + 1, p.pid, mark, p.exe)
                .chars()
                .count()
        })
        .max()
        .unwrap_or(0)
        .max("Applications — pick one:".chars().count())
        + 2;
    fit_window((shown.len() + LEGEND_ROWS + 3) as i16, cols as i16);

    let mut sel = 0usize;
    paint(shown, sel, ports);
    loop {
        let key = read_key(input)?;
        match key {
            VK_UP => sel = if sel == 0 { shown.len() - 1 } else { sel - 1 },
            VK_DOWN => sel = (sel + 1) % shown.len(),
            VK_RETURN => {
                // A blank line, then the result prints below the list.
                println!();
                return Ok(shown[sel].pid);
            }
            VK_ESCAPE => return Err("cancelled".into()),
            _ => continue,
        }
        // Home + clear, then the whole view again: no cursor math to
        // drift, no ghost rows whatever the legend's height.
        print!("\x1b[H\x1b[2J");
        let _ = std::io::stdout().flush();
        paint(shown, sel, ports);
    }
}

/// The whole picker view: its header, then the list and legend.
fn paint(shown: &[&Proc], sel: usize, ports: &HashSet<u32>) {
    println!("Applications — pick one:");
    draw(shown, sel, ports);
}

/// Resizes the console window (and grows its buffer when needed) to
/// `rows` × `cols` cells — the picker shows only what it needs.
fn fit_window(rows: i16, cols: i16) {
    // SAFETY: plain console calls on our own stdout handle; a failure
    // only means the window keeps its size.
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
        if GetConsoleScreenBufferInfo(out, &mut info) == 0 {
            return;
        }
        // The buffer must hold the window: grow it when the content
        // needs more room, never shrink it (that can fail).
        let bw = info.dwSize.X.max(cols);
        let bh = info.dwSize.Y.max(rows);
        if bw != info.dwSize.X || bh != info.dwSize.Y {
            let _ = SetConsoleScreenBufferSize(out, COORD { X: bw, Y: bh });
        }
        let rect = SMALL_RECT {
            Left: 0,
            Top: 0,
            Right: cols - 1,
            Bottom: rows - 1,
        };
        let _ = SetConsoleWindowInfo(out, 1, &rect);
    }
}

/// The legend rows `draw` prints under the list: the window's height
/// counts them.
const LEGEND_ROWS: usize = 4;

/// Prints the list with `>` on the highlighted row: favorite ports in
/// green, other detected ports in white (the console's virtual terminal
/// sequences were enabled above).
fn draw(shown: &[&Proc], sel: usize, ports: &HashSet<u32>) {
    for (i, p) in shown.iter().enumerate() {
        let mark = if favorite(&p.exe) { "* " } else { "  " };
        let body = format!(" {:>2}. {:>7}  {}{}", i + 1, p.pid, mark, p.exe);
        let colour = if favorite(&p.exe) {
            Some("\x1b[32m")
        } else if ports.contains(&p.pid) {
            Some("\x1b[97m")
        } else {
            None
        };
        // The pick marker is always red; the row's colour wraps around it.
        match (i == sel, colour) {
            (true, Some(c)) => println!("\x1b[31m>\x1b[0m{c}{body}\x1b[0m"),
            (true, None) => println!("\x1b[31m>\x1b[0m{body}"),
            (false, Some(c)) => println!("{c} {body}\x1b[0m"),
            (false, None) => println!(" {body}"),
        }
    }
    println!("  (green = favorite port)");
    println!("  (white = unknown classic port)");
    println!(" ");
    println!("  Up/Down move, Enter picks, Esc cancels");
}

/// The next key-down virtual key code, or an error when the console
/// cannot be read.
fn read_key(input: HANDLE) -> Result<u16, String> {
    loop {
        let mut record: INPUT_RECORD = unsafe { std::mem::zeroed() };
        let mut got = 0u32;
        // SAFETY: `record` is a valid INPUT_RECORD and `got` a valid out
        // pointer; the console handle came from GetStdHandle.
        let ok = unsafe {
            ReadConsoleInputW(input, &mut record, 1, &mut got)
        };
        if ok == 0 || got == 0 {
            return Err(format!(
                "cannot read the console: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: the union's KeyEvent is only read when EventType says
        // this record is a key event.
        if u32::from(record.EventType) == KEY_EVENT {
            let key = unsafe { record.Event.KeyEvent };
            if key.bKeyDown != 0 {
                return Ok(key.wVirtualKeyCode);
            }
        }
    }
}

/// Exe names the title is known to run under — a fallback for when the
/// image module is not (yet) mapped or is named differently.
fn is_game_exe(exe: &str) -> bool {
    let exe = exe.to_lowercase();
    exe == "victory.exe"
        || exe == "vodka.exe"
        || exe == "larp.exe"
        || exe.contains("scarlett")
        || exe.contains("darner")
}

struct Proc {
    pid: u32,
    exe: String,
}

/// Every process's pid and exe file name.
fn processes() -> Vec<Proc> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut out = Vec::new();
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let exe = String::from_utf16_lossy(
                    &entry.szExeFile[..entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len())],
                );
                out.push(Proc {
                    pid: entry.th32ProcessID,
                    exe,
                });
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
        out
    }
}

/// Whether `pid`'s module list has a `*-image-*.dll` (the game's
/// executable, mapped by the loader under that name).
fn has_title_image(pid: u32) -> bool {
    unsafe {
        let process = OpenProcess(
            PROCESS_QUERY_INFORMATION | PROCESS_VM_READ,
            FALSE,
            pid,
        );
        if process.is_null() {
            return false;
        }
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
        let mut found = false;
        if snap != INVALID_HANDLE_VALUE {
            let mut entry: MODULEENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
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
                    // Any port's image: `*-image-*.dll`,
                    // `darner-image-*.dll`, `foxhound-image-*.dll`…
                    if name.contains("-image-") && name.ends_with(".dll") {
                        found = true;
                        break;
                    }
                    if Module32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        CloseHandle(process);
        found
    }
}

/// The first other process already running a trainer DLL
/// (`CptnTrainer*.dll`), if any — only one exe may carry it.
fn trainer_elsewhere(pid: u32) -> Option<Proc> {
    processes()
        .into_iter()
        .find(|p| p.pid != pid && has_trainer_module(p.pid))
}

/// Whether a live trainer holds `pid` — whatever name its module
/// carries. The trainer keeps the named mutex `Local\CptnTrainer-
/// running-<pid>` for its whole life, as `CptnTrainer.dll` or as the
/// `winmm.dll`/`version.dll` proxies alike, and even inert copies that
/// could not unload keep it — so this one test is true in exactly the
/// cases a fresh injection must refuse. A module scan never was: it
/// knew only the one file name.
fn has_trainer_module(pid: u32) -> bool {
    use windows_sys::Win32::System::Threading::OpenMutexW;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let name: Vec<u16> = format!("Local\\CptnTrainer-running-{pid} ")
        .encode_utf16()
        .collect();
    // SAFETY: the name is a valid wide string; a null answer is the
    // mutex simply not existing.
    let held = unsafe { OpenMutexW(SYNCHRONIZE, 0, name.as_ptr()) };
    if held.is_null() {
        return false;
    }
    unsafe {
        CloseHandle(held);
    }
    true
}

/// `LoadLibraryW` of `dll` into `pid`, the classic remote thread. Every
/// failure carries its `INJ-` code so a report points at the step.
fn inject(pid: u32, dll: &std::path::Path) -> Result<(), String> {
    let path: Vec<u16> = dll
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let process = OpenProcess(
            PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION | PROCESS_VM_OPERATION
                | PROCESS_VM_WRITE | PROCESS_VM_READ,
            FALSE,
            pid,
        );
        if process.is_null() {
            return Err(format!("[{E_OPEN}] OpenProcess: {}", std::io::Error::last_os_error()));
        }
        let size = path.len() * 2;
        let remote = VirtualAllocEx(
            process,
            std::ptr::null(),
            size,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        );
        if remote.is_null() {
            CloseHandle(process);
            return Err(format!("[{E_ALLOC}] VirtualAllocEx: {}", std::io::Error::last_os_error()));
        }
        let mut wrote = 0usize;
        let written = WriteProcessMemory(
            process,
            remote,
            path.as_ptr() as *const c_void,
            size,
            &mut wrote,
        );
        // The whole string or nothing counts: a partial write leaves a
        // truncated path the remote LoadLibraryW would then read — a
        // dll that does not exist, loaded or errored in ways this
        // report could never untangle.
        if written == 0 || wrote != size {
            VirtualFreeEx(process, remote, 0, MEM_RELEASE);
            CloseHandle(process);
            return Err(format!("[{E_WRITE}] WriteProcessMemory: {}", std::io::Error::last_os_error()));
        }
        let kernel32 = GetModuleHandleW(wide("kernel32.dll").as_ptr());
        let load_library = GetProcAddress(kernel32, b"LoadLibraryW\0".as_ptr());
        let Some(load_library) = load_library else {
            VirtualFreeEx(process, remote, 0, MEM_RELEASE);
            CloseHandle(process);
            return Err(format!("[{E_LLL}] LoadLibraryW export not found"));
        };
        let thread = CreateRemoteThread(
            process,
            std::ptr::null(),
            0,
            Some(std::mem::transmute::<
                usize,
                unsafe extern "system" fn(*mut c_void) -> u32,
            >(load_library as usize)),
            remote,
            0,
            std::ptr::null_mut(),
        );
        if thread.is_null() {
            VirtualFreeEx(process, remote, 0, MEM_RELEASE);
            CloseHandle(process);
            return Err(format!("[{E_THREAD}] CreateRemoteThread: {}", std::io::Error::last_os_error()));
        }
        // Wait for the load itself: a thread still running at the
        // deadline keeps its path string — freeing `remote` under it
        // would crash the target — so the block is left allocated and
        // the failure is reported instead of a false success
        // (STILL_ACTIVE used to pass the code != 0 check).
        const STILL_ACTIVE: u32 = 259;
        const WAIT_TIMEOUT: u32 = 0x102;
        const WAIT_ABANDONED: u32 = 0x80;
        const WAIT_FAILED: u32 = 0xFFFF_FFFF;
        let waited = WaitForSingleObject(thread, 30_000);
        let mut code: u32 = 0;
        GetExitCodeThread(thread, &mut code);
        CloseHandle(thread);
        if waited == WAIT_TIMEOUT || code == STILL_ACTIVE {
            // The load is still running — leave `remote` mapped rather
            // than free memory the thread is reading.
            CloseHandle(process);
            return Err(format!("[{E_RESULT}] LoadLibraryW did not finish in 30 s"));
        }
        if waited == WAIT_FAILED || waited == WAIT_ABANDONED {
            // The wait itself is in doubt: nothing may be concluded
            // from an exit code read in the dark — but the thread's own
            // state was terminal, so the path string is not still
            // being read.
            VirtualFreeEx(process, remote, 0, MEM_RELEASE);
            CloseHandle(process);
            return Err(format!("[{E_RESULT}] the wait on the remote thread failed ({waited:#x})"));
        }
        VirtualFreeEx(process, remote, 0, MEM_RELEASE);
        if code == 0 {
            CloseHandle(process);
            return Err(format!("[{E_RESULT}] LoadLibraryW returned NULL in the target"));
        }
        // The exit code is an HMODULE squeezed into u32 — truncated,
        // and meaningless as proof either way. The proof the trainer
        // actually started is its guard mutex appearing: the thread
        // inside the dll takes it as its very first step, whatever the
        // module is named. Anything less was a loaded-but-dead copy,
        // and the report must not call it a success.
        let mut started = false;
        for _ in 0..50 {
            if has_trainer_module(pid) {
                started = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        CloseHandle(process);
        if !started {
            return Err(format!(
                "[{E_RESULT}] the dll loaded but the trainer never started in it — no guard appeared in 5 s (a launcher host, or a copy asleep by design)"
            ));
        }
        Ok(())
    }
}

/// `text` as a null-terminated UTF-16 string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// -------------------------------------------------------------------
/// The Install: the proxy carried into the title's folder.
///
/// The runners of the port ecosystem (LarpCity and its forks — vodka,
/// CNF, …) load every `.dll`/`.asi` dropped in a `mods` folder beside
/// their exe, before the game starts. The trainer rides that native
/// convention: Install copies the dll as-is, no proxy and nothing
/// injected into foreign files. The byte marker `LARP_MODS_DIR` inside
/// a runner's exe is the sign the support is compiled in.
/// -------------------------------------------------------------------

/// The trainer's name inside the runner's mods folder.
const TRAINER_NAME: &str = "CptnTrainer.dll";
/// The byte markers proving a runner exe carries the mods loader. The
/// newest versions expose `LARP_MODS_DIR`, but the eldest carry only the
/// kill-switch and the log line — any of the three is proof enough.
const MODS_MARKERS: [&[u8]; 3] = [b"LARP_MODS_DIR", b"LARP_NO_MODS", b"mod loaded"];
/// The mods folder's name, beside the runner's exe.
const MODS_DIR: &str = "mods";

/// Where the picked folders are remembered — next to the trainer's own
/// settings and log, `%LOCALAPPDATA%\victory\CptnTrainer\`. One folder
/// a line: several runners can carry the install at once, and every one
/// must stay visible to the uninstall — the single-folder note used to
/// forget the rest.
fn install_state_path() -> PathBuf {
    log_path()
        .parent()
        .map(|dir| dir.join("injector-install.txt"))
        .unwrap_or_else(|| PathBuf::from("injector-install.txt"))
}

/// Every folder the Install wrote, deduplicated, in the note's order.
fn installed_dirs() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Ok(text) = std::fs::read_to_string(install_state_path()) {
        for line in text.lines() {
            let dir = PathBuf::from(line.trim());
            if line.trim().is_empty() || out.iter().any(|d| d == &dir) {
                continue;
            }
            out.push(dir);
        }
    }
    out
}

/// The first folder the Install wrote, if it still exists — the
/// installation page's headline view; the uninstall works the full list.
fn installed_dir() -> Option<PathBuf> {
    installed_dirs().into_iter().find(|dir| dir.is_dir())
}

/// Remembers `dir` among the install's folders — the existing list kept,
/// the new one first, duplicates out.
fn remember_install_dir(dir: &Path) {
    let mut dirs = vec![dir.to_path_buf()];
    dirs.extend(installed_dirs().into_iter().filter(|d| d != dir));
    if let Some(parent) = install_state_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text: String = dirs
        .iter()
        .map(|d| d.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("
");
    let _ = std::fs::write(install_state_path(), text.as_bytes());
}

/// Whether `dir` currently carries the install — the trainer sitting in
/// its mods folder.
fn installed_in(dir: &Path) -> bool {
    dir.join(MODS_DIR).join(TRAINER_NAME).is_file()
}

/// Whether one exe's bytes carry any of the mods markers — streamed in
/// megabyte chunks, with each window overlapping the last by the longest
/// marker so no boundary hides one. The whole file is never in memory at
/// once: runner exes can weigh hundreds of megabytes.
fn exe_carries_mods(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let overlap = MODS_MARKERS.iter().map(|m| m.len()).max().unwrap_or(1) - 1;
    let mut chunk = vec![0u8; 1024 * 1024 + overlap];
    let mut filled = 0usize;
    loop {
        let start = if filled == 0 { 0 } else { overlap };
        match file.read(&mut chunk[start..]) {
            Ok(0) => return false,
            Ok(n) => {
                filled = start + n;
                let window = &chunk[..filled];
                if MODS_MARKERS.iter().any(|m| window.windows(m.len()).any(|w| w == *m)) {
                    return true;
                }
                if n < chunk.len() - start {
                    return false;
                }
                // The tail moves to the front so a marker split across
                // the boundary is still seen whole.
                chunk.copy_within(filled - overlap..filled, 0);
            }
            Err(_) => return false,
        }
    }
}

/// The runner exes in `dir` whose bytes carry the mods loader — the
/// marker is a plain string in the binary, so scanning is enough. One
/// shot at install time, streamed chunk by chunk.
fn mods_carrying_exes(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return out,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("exe")) != Some(true) {
            continue;
        }
        // A launcher is never the game: whatever it advertises, the
        // trainer has no business loading there — it must not even be
        // named as a carrier.
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.to_lowercase().contains("launcher"))
            .unwrap_or(false)
        {
            continue;
        }
        if exe_carries_mods(&path) {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// The folder pick: the modern common item dialog in its folders mode —
/// the real Explorer window with the "Select Folder" button, not the
/// legacy tree. windows-sys carries none of the COM interfaces, so the
/// two vtables are laid out by hand: every entry up to the ones called,
/// in the interface's own order, transmuted at the call site.
fn pick_folder(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    };
    use windows_sys::Win32::UI::Shell::{FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    use windows_sys::core::GUID;

    // CLSID_FileOpenDialog / IID_IFileOpenDialog — the interface ids are
    // fixed parts of the contract, windows-sys does not name them.
    const CLSID_FILE_OPEN_DIALOG: GUID = GUID {
        data1: 0xDC1C5A9C,
        data2: 0xE88A,
        data3: 0x4DDE,
        data4: [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7],
    };
    const IID_IFILE_OPEN_DIALOG: GUID = GUID {
        data1: 0xD57C7288,
        data2: 0xD4AD,
        data3: 0x4768,
        data4: [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60],
    };

    /// IUnknown + IModalWindow + IFileDialog + IFileOpenDialog, in order —
    /// only the slots up to GetResult are ever read.
    #[repr(C)]
    struct FileOpenDialogVtbl {
        query_interface: usize,
        add_ref: usize,
        release: usize,
        show: usize,
        set_file_types: usize,
        set_file_type_index: usize,
        get_file_type_index: usize,
        advise: usize,
        unadvise: usize,
        set_options: usize,
        get_options: usize,
        set_default_folder: usize,
        set_folder: usize,
        get_folder: usize,
        get_current_selection: usize,
        set_file_name: usize,
        get_file_name: usize,
        set_title: usize,
        set_ok_button_label: usize,
        set_file_name_label: usize,
        get_result: usize,
    }

    /// IUnknown + IShellItem, in order — only GetDisplayName is read.
    #[repr(C)]
    struct ShellItemVtbl {
        query_interface: usize,
        add_ref: usize,
        release: usize,
        bind_to_handler: usize,
        get_parent: usize,
        get_display_name: usize,
    }

    // The apartment is balanced whatever path the picker takes: the
    // guard's drop is the only `CoUninitialize` — the success path used
    // to leave the count open, once per pick.
    struct CoGuard;
    impl Drop for CoGuard {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let _co = CoGuard;
        let mut dialog: *mut core::ffi::c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_FILE_OPEN_DIALOG,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IFILE_OPEN_DIALOG,
            &mut dialog,
        );
        if hr < 0 || dialog.is_null() {
            return None;
        }
        let vtbl = *(dialog as *const *const FileOpenDialogVtbl);
        let release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32 =
            std::mem::transmute((*vtbl).release);

        // Folders mode — the dialog becomes the Explorer folder picker.
        let get_options: unsafe extern "system" fn(*mut core::ffi::c_void, *mut u32) -> i32 =
            std::mem::transmute((*vtbl).get_options);
        let set_options: unsafe extern "system" fn(*mut core::ffi::c_void, u32) -> i32 =
            std::mem::transmute((*vtbl).set_options);
        let mut options = 0u32;
        if get_options(dialog, &mut options) == 0 {
            set_options(dialog, options | FOS_PICKFOLDERS);
        }
        let set_title: unsafe extern "system" fn(*mut core::ffi::c_void, *const u16) -> i32 =
            std::mem::transmute((*vtbl).set_title);
        let title = wide(crate::lang::tr().pick_folder_title);
        set_title(dialog, title.as_ptr());

        let show: unsafe extern "system" fn(*mut core::ffi::c_void, windows_sys::Win32::Foundation::HWND) -> i32 =
            std::mem::transmute((*vtbl).show);
        let mut out = None;
        if show(dialog, hwnd) >= 0 {
            let get_result: unsafe extern "system" fn(
                *mut core::ffi::c_void,
                *mut *mut core::ffi::c_void,
            ) -> i32 = std::mem::transmute((*vtbl).get_result);
            let mut item: *mut core::ffi::c_void = std::ptr::null_mut();
            if get_result(dialog, &mut item) >= 0 && !item.is_null() {
                let ivtbl = *(item as *const *const ShellItemVtbl);
                let get_display_name: unsafe extern "system" fn(
                    *mut core::ffi::c_void,
                    i32,
                    *mut *mut u16,
                ) -> i32 = std::mem::transmute((*ivtbl).get_display_name);
                let mut name: *mut u16 = std::ptr::null_mut();
                if get_display_name(item, SIGDN_FILESYSPATH, &mut name) >= 0 && !name.is_null() {
                    let mut len = 0;
                    while *name.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(name, len);
                    out = Some(PathBuf::from(String::from_utf16_lossy(slice)));
                    CoTaskMemFree(name.cast());
                }
                let item_release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32 =
                    std::mem::transmute((*ivtbl).release);
                item_release(item);
            }
        } else {
        }
        release(dialog);
        out
    }
}

/// The install itself: the picked folder must hold at least one exe —
/// the runner — then the trainer lands in its `mods` folder as-is and
/// the folder is remembered. Whether a runner there actually carries
/// the mods loader shapes the verdict line but never blocks: a fork may
/// support it without the marker.
/// Whether the dll at `path` is the trainer — any build of it. The
/// proof is its export signature: it is the one binary carrying the
/// whole `winmm` face and the whole `version` face at once, so both
/// `timeBeginPeriod` and `GetFileVersionInfoW` are in its export table.
/// Nothing else exports the two families together — a foreign dll
/// mentioning the name in a string resource does not pass, and an
/// older or newer build of the trainer does. The parse is bounded and
/// checked at every step: a truncated or malicious file is simply not
/// ours.
fn is_our_dll(path: &Path) -> bool {
    let bytes = std::fs::read(path).unwrap_or_default();
    let exports = pe_export_names(&bytes);
    exports.iter().any(|n| n == "timeBeginPeriod")
        && exports.iter().any(|n| n == "GetFileVersionInfoW")
}

/// The export names of a PE image in memory — empty on any malformation.
/// Every offset is checked against the file's size before use; nothing
/// is trusted because the file says it.
fn pe_export_names(bytes: &[u8]) -> Vec<String> {
    let u32at = |at: usize| -> Option<u32> {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let u16at = |at: usize| -> Option<u16> {
        bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let rva2off = |rva: u32| -> Option<usize> {
        let pe = u32at(0x3C)? as usize;
        let numsec = u16at(pe + 6)? as usize;
        let sizeopt = u16at(pe + 20)? as usize;
        let opt = pe + 24;
        let sec = opt.checked_add(sizeopt)?;
        for i in 0..numsec.min(96) {
            let off = sec.checked_add(i * 40)?;
            let (vs, va, rs, raw) = (
                u32at(off + 8)? as usize,
                u32at(off + 12)? as usize,
                u32at(off + 16)? as usize,
                u32at(off + 20)? as usize,
            );
            let span = vs.max(rs);
            if (rva as usize) >= va && (rva as usize) < va + span {
                return raw.checked_add((rva as usize) - va);
            }
        }
        None
    };
    let mut out = Vec::new();
    let pe = match u32at(0x3C) {
        Some(v) => v as usize,
        None => return out,
    };
    if u32at(pe) != Some(0x0000_4550) {
        return out;
    }
    // PE32+ magic at the optional header's start.
    if u16at(pe + 24) != Some(0x20B) {
        return out;
    }
    let export_rva = match u32at(pe + 24 + 112) {
        Some(v) if v != 0 => v,
        _ => return out,
    };
    let Some(dir) = rva2off(export_rva) else { return out };
    let Some(count) = u32at(dir + 24) else { return out };
    let Some(names_rva) = u32at(dir + 32) else { return out };
    let Some(names) = rva2off(names_rva) else { return out };
    for i in 0..count.min(8192) {
        let Some(entry) = u32at(names + i as usize * 4) else { break };
        let Some(at) = rva2off(entry) else { continue };
        // A name is a NUL-ended ascii string inside the file, capped.
        let end = bytes[at..]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(0)
            .min(64);
        if end == 0 {
            continue;
        }
        if let Some(slice) = bytes.get(at..at + end) {
            if slice.iter().all(|c| c.is_ascii_graphic()) {
                out.push(String::from_utf8_lossy(slice).into_owned());
            }
        }
    }
    out
}

/// Takes our dll out of its place. A dll the game still holds cannot be
/// deleted, but it can be renamed: the next start no longer loads it, and
/// the renamed copy is deleted by a later install or uninstall.
fn take_out(path: &Path) -> std::io::Result<()> {
    if std::fs::remove_file(path).is_ok() {
        return Ok(());
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".{stamp}{ASIDE}"));
    std::fs::rename(path, aside)
}

const ASIDE: &str = ".cptn-old";

/// Deletes the copies [`take_out`] left, once nothing holds them.
fn sweep_aside(dir: &Path) {
    for folder in [dir.to_path_buf(), dir.join(MODS_DIR)] {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().ends_with(ASIDE) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// Drops the trainer beside the exe as a proxy dll of `name`
/// (`winmm.dll`, `version.dll`): a fresh copy where nothing is, an
/// update over a copy of ours, nothing at all over a foreign mod's —
/// the log line says which. Never a hard error: the mods copy is the
/// install's spine, the proxies are its redundancy.
fn drop_proxy(dir: &Path, trainer_src: &Path, name: &str) -> String {
    let proxy = dir.join(name);
    if proxy.is_file() && !is_our_dll(&proxy) {
        return format!(
            "install: a {name} is already there (another mod's) — the proxy copy is skipped, the other paths carry"
        );
    }
    let existed = proxy.is_file();
    if existed {
        // A dll the game still holds cannot be overwritten: move it aside.
        let _ = take_out(&proxy);
    }
    match std::fs::copy(trainer_src, &proxy) {
        Ok(_) if existed => format!("install: {name} proxy updated"),
        Ok(_) => format!("install: {name} proxy placed beside the exe"),
        Err(e) => format!("install: {name} proxy could not be placed: {e}"),
    }
}

/// Whether what is installed in `dir` differs from the trainer this
/// injector carries (a dll beside the exe wins, as for an install).
fn install_outdated(dir: &Path) -> bool {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::read(exe.parent()?.join(TRAINER_NAME)).ok());
    let carried = fnv(beside.as_deref().unwrap_or(EMBEDDED_DLL));
    let mods = dir.join(MODS_DIR).join(TRAINER_NAME);
    [mods, dir.join("winmm.dll"), dir.join("version.dll")]
        .iter()
        .filter(|p| p.is_file() && is_our_dll(p))
        .any(|p| std::fs::read(p).is_ok_and(|bytes| fnv(&bytes) != carried))
}

fn install_in(dir: &Path) -> Result<String, String> {
    let has_exe = std::fs::read_dir(dir)
        .map(|entries| entries.flatten().any(|e| {
            e.path().extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("exe")) == Some(true)
        }))
        .unwrap_or(false);
    if !has_exe {
        return Err(crate::lang::tr().no_runner_exe.to_string());
    }
    let trainer_src = stage_dll().map_err(|e| e.to_string())?;
    let mods = dir.join(MODS_DIR);
    std::fs::create_dir_all(&mods).map_err(|e| format!("cannot create the mods folder: {e}"))?;
    // The mods copy follows the proxies' rule: a file of the same name
    // that is not the trainer's is never overwritten — whatever sits
    // there belongs to someone, and destroying it is not the install's
    // right. Ours — any build of it — is an update.
    let target = mods.join(TRAINER_NAME);
    if target.is_file() && !is_our_dll(&target) {
        return Err(format!(
            "a {TRAINER_NAME} that is not the trainer's is already in the mods folder — nothing was overwritten; move it aside first"
        ));
    }
    sweep_aside(dir);
    if target.is_file() {
        let _ = take_out(&target);
    }
    if let Err(e) = std::fs::copy(&trainer_src, &target) {
        return Err(format!("cannot copy {TRAINER_NAME}: {e}"));
    }
    // The second carrying path: the same dll is a `winmm.dll` and a
    // `version.dll` proxy both (winmm is the runners' own import — the
    // one that loads for certain), so copies beside the exe are loaded
    // by Windows itself at the process's birth — the runner needs no
    // mods support at all for them. All are dropped: whichever loads
    // first runs the trainer, the others bow out (the per-process mutex
    // in DllMain). A foreign file of either name — another mod's — is
    // never overwritten: the remaining paths carry, the log says so.
    // The proxies are redundant carrying paths by design: a skipped or
    // failed one is never fatal — the mods copy is the spine — and the
    // uninstall re-derives exactly what is ours in the folder, so no
    // partial state needs undoing here.
    for name in ["winmm.dll", "version.dll"] {
        log_line(&drop_proxy(dir, &trainer_src, name));
    }
    remember_install_dir(dir);
    let carriers = mods_carrying_exes(dir);
    log_line(&format!(
        "install: trainer copied into {} — mods carriers: {}",
        mods.display(),
        if carriers.is_empty() { "none detected".to_string() } else { carriers.join(", ") }
    ));
    Ok(if carriers.is_empty() {
        crate::lang::tr().installed_warn.to_string()
    } else {
        crate::lang::tr()
            .installed_fmt
            .replace("{c}", &carriers.join(", "))
    })
}

/// The uninstall: only the trainer's own files leave — other mods and
/// the folders themselves stay — worked over every remembered folder,
/// then the note goes. A foreign dll of any of the names is never
/// touched, here exactly as at install.
fn uninstall() -> Result<String, String> {
    let dirs = installed_dirs();
    if dirs.is_empty() {
        return Err(crate::lang::tr().nothing_installed.to_string());
    }
    let mut gone = false;
    let mut stuck = false;
    for dir in &dirs {
        let trainer_path = dir.join(MODS_DIR).join(TRAINER_NAME);
        // The mods copy only leaves when it is provably the trainer's —
        // a foreign file under the same name is nobody's to delete.
        if trainer_path.is_file() {
            if is_our_dll(&trainer_path) {
                match take_out(&trainer_path) {
                    Ok(()) => gone = true,
                    Err(e) => log_line(&format!(
                        "uninstall: {}: cannot remove {TRAINER_NAME}: {e}",
                        dir.display()
                    )),
                }
                stuck |= trainer_path.is_file();
            } else {
                log_line(&format!(
                    "uninstall: {}: {TRAINER_NAME} is not the trainer's — left in place",
                    dir.display()
                ));
            }
        }
        for name in ["winmm.dll", "version.dll"] {
            let proxy = dir.join(name);
            if !proxy.is_file() {
                continue;
            }
            if !is_our_dll(&proxy) {
                log_line(&format!(
                    "uninstall: {}: {name} is not the trainer's — left in place",
                    dir.display()
                ));
                continue;
            }
            match take_out(&proxy) {
                Ok(()) => {
                    log_line(&format!("uninstall: {}: {name} proxy removed", dir.display()));
                    gone = true;
                }
                Err(e) => {
                    stuck = true;
                    log_line(&format!(
                        "uninstall: {}: {name} proxy could not be removed: {e}",
                        dir.display()
                    ));
                }
            }
        }
        sweep_aside(dir);
    }
    // Something stayed: the folder is remembered so a second press can
    // finish the job once the game is closed.
    if stuck {
        return Err(crate::lang::tr().close_game.to_string());
    }
    let _ = std::fs::remove_file(install_state_path());
    log_line(&format!(
        "uninstall: {} over {} folder(s)",
        if gone { "trainer removed" } else { "nothing to remove" },
        dirs.len()
    ));
    Ok(if gone {
        crate::lang::tr().removed_ok.to_string()
    } else {
        crate::lang::tr().removed_none.to_string()
    })
}

