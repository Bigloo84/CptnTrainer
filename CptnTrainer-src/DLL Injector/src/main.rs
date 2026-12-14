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
mod gui;

/// The crash trap: an access violation leaves its code, address and the
/// thread's backtrace in `injector-crash.txt` beside the log before the
/// process dies — the heap-corruption hunt needs the true site.
#[cfg(windows)]
unsafe extern "system" fn crash_trap(
    info: *mut windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
) -> i32 {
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
    let bt = std::backtrace::Backtrace::force_capture();
    let mut path = log_path()
        .parent()
        .map(|dir| dir.join("injector-crash.txt"))
        .unwrap_or_else(|| PathBuf::from("injector-crash.txt"));
    if path.as_os_str().is_empty() {
        path = PathBuf::from("injector-crash.txt");
    }
    let mut prev = std::fs::read_to_string(&path).unwrap_or_default();
    let base = unsafe { GetModuleHandleW(std::ptr::null_mut()) } as usize;
    prev.push_str(&format!(
        "=== crash code {code:#x} at {addr:#x} base {base:#x} rva {:#x}\n{bt}\n",
        addr.wrapping_sub(base)
    ));
    let _ = std::fs::write(&path, prev);
    0 // the search goes on — the process still dies, but the site is written
}

fn main() {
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
fn stage_dll() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "the exe has no folder")
    })?;
    let local = dir.join("CptnTrainer.dll");
    if local.is_file() {
        return Ok(local);
    }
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
    let found: Vec<u32> = processes()
        .into_iter()
        .filter(|p| {
            p.exe.to_lowercase() == name
                || (!want.is_absolute() && p.exe.to_lowercase().ends_with(&name))
        })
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

/// Whether `pid` already has a trainer DLL mapped — `CptnTrainer.dll`
/// or any staged alternate (`CptnTrainer-N.dll`): a second copy in the
/// same process would run the trainer twice.
fn has_trainer_module(pid: u32) -> bool {
    unsafe {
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
                    if name.starts_with("cptntrainer") && name.ends_with(".dll") {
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
        found
    }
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
        let written = WriteProcessMemory(
            process,
            remote,
            path.as_ptr() as *const c_void,
            size,
            std::ptr::null_mut(),
        );
        if written == 0 {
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
        let waited = WaitForSingleObject(thread, 30_000);
        let mut code: u32 = 0;
        GetExitCodeThread(thread, &mut code);
        CloseHandle(thread);
        if waited == 0x102 || code == STILL_ACTIVE {
            // WAIT_TIMEOUT: the load is still running — leave `remote`
            // mapped rather than free memory the thread is reading.
            CloseHandle(process);
            return Err(format!("[{E_RESULT}] LoadLibraryW did not finish in 30 s"));
        }
        VirtualFreeEx(process, remote, 0, MEM_RELEASE);
        CloseHandle(process);
        if code == 0 {
            return Err(format!("[{E_RESULT}] LoadLibraryW returned NULL in the target"));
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

/// Where the picked folder is remembered — next to the trainer's own
/// settings and log, `%LOCALAPPDATA%\victory\CptnTrainer\`.
fn install_state_path() -> PathBuf {
    log_path()
        .parent()
        .map(|dir| dir.join("injector-install.txt"))
        .unwrap_or_else(|| PathBuf::from("injector-install.txt"))
}

/// The folder the Install last wrote, if the note still points at an
/// existing folder.
fn installed_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::fs::read_to_string(install_state_path()).ok()?.trim());
    dir.is_dir().then_some(dir)
}

/// Whether `dir` currently carries the install — the trainer sitting in
/// its mods folder.
fn installed_in(dir: &Path) -> bool {
    dir.join(MODS_DIR).join(TRAINER_NAME).is_file()
}

/// The runner exes in `dir` whose bytes carry the mods loader — the
/// marker is a plain string in the binary, so scanning is enough. One
/// shot at install time, the big exes are read whole.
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
        if std::fs::read(&path)
            .map(|bytes| MODS_MARKERS.iter().any(|m| {
                bytes.windows(m.len()).any(|w| w == *m)
            }))
            .unwrap_or(false)
        {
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

    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut dialog: *mut core::ffi::c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_FILE_OPEN_DIALOG,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IFILE_OPEN_DIALOG,
            &mut dialog,
        );
        if hr < 0 || dialog.is_null() {
            CoUninitialize();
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
/// Whether the dll at `path` is the trainer — the name is baked into
/// its bytes many times over, and no system dll carries it.
fn is_our_dll(path: &Path) -> bool {
    std::fs::read(path)
        .map(|bytes| bytes.windows(b"CptnTrainer".len()).any(|w| w == b"CptnTrainer"))
        .unwrap_or(false)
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
    match std::fs::copy(trainer_src, &proxy) {
        Ok(_) if existed => format!("install: {name} proxy updated"),
        Ok(_) => format!("install: {name} proxy placed beside the exe"),
        Err(e) => format!("install: {name} proxy could not be placed: {e}"),
    }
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
    std::fs::copy(&trainer_src, mods.join(TRAINER_NAME))
        .map_err(|e| format!("cannot copy {TRAINER_NAME}: {e}"))?;
    // The second carrying path: the same dll is a `winmm.dll` and a
    // `version.dll` proxy both (winmm is the runners' own import — the
    // one that loads for certain), so copies beside the exe are loaded
    // by Windows itself at the process's birth — the runner needs no
    // mods support at all for them. All are dropped: whichever loads
    // first runs the trainer, the others bow out (the per-process mutex
    // in DllMain). A foreign file of either name — another mod's — is
    // never overwritten: the remaining paths carry, the log says so.
    for name in ["winmm.dll", "version.dll"] {
        log_line(&drop_proxy(dir, &trainer_src, name));
    }
    if let Some(parent) = install_state_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(install_state_path(), dir.to_string_lossy().as_bytes());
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

/// The uninstall: only the trainer's own file leaves the mods folder —
/// other mods and the folder itself stay — then the note goes.
fn uninstall() -> Result<String, String> {
    let dir = installed_dir().ok_or_else(|| crate::lang::tr().nothing_installed.to_string())?;
    let trainer_path = dir.join(MODS_DIR).join(TRAINER_NAME);
    let mut gone = false;
    if trainer_path.is_file() {
        std::fs::remove_file(&trainer_path)
            .map_err(|e| format!("cannot remove {TRAINER_NAME}: {e}"))?;
        gone = true;
    }
    // The proxy copies go too — but only when they are ours: a foreign
    // dll of either name (another mod's, never overwritten at install
    // either) stays untouched whatever happens.
    for name in ["winmm.dll", "version.dll"] {
        let proxy = dir.join(name);
        if !proxy.is_file() {
            continue;
        }
        if !is_our_dll(&proxy) {
            log_line(&format!("uninstall: {name} is not the trainer's — left in place"));
            continue;
        }
        match std::fs::remove_file(&proxy) {
            Ok(()) => {
                log_line(&format!("uninstall: {name} proxy removed"));
                gone = true;
            }
            Err(e) => log_line(&format!("uninstall: {name} proxy could not be removed: {e}")),
        }
    }
    let _ = std::fs::remove_file(install_state_path());
    log_line(&format!("uninstall: {} {}", if gone { "trainer removed from" } else { "nothing to remove in" }, dir.display()));
    Ok(if gone {
        crate::lang::tr().removed_ok.to_string()
    } else {
        crate::lang::tr().removed_none.to_string()
    })
}

