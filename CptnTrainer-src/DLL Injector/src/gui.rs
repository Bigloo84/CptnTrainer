// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Small, self-contained Win32 front end for the existing injector.
//! The process ordering and exclusions are shared with the console picker.

use super::*;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_GUI_FONT, DeleteObject, EndPaint,
    FillRect, GetStockObject, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT, TextOutW, UpdateWindow,
};
use windows_sys::Win32::System::Console::GetConsoleWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const W: i32 = 560;
const H: i32 = 450;
const ROW_H: i32 = 38;
const LIST_TOP: i32 = 82;
const LIST_BOTTOM: i32 = 272;
const ROWS_SHOWN: usize = ((LIST_BOTTOM - LIST_TOP) / ROW_H) as usize;
const ACCENT: COLORREF = rgb(222, 125, 196);
const WARM: COLORREF = rgb(255, 174, 89);
const BG: COLORREF = rgb(15, 17, 23);
const PANEL: COLORREF = rgb(24, 27, 35);
const ROW: COLORREF = rgb(29, 33, 42);
const ROW_SELECTED: COLORREF = rgb(64, 43, 69);
const WHITE: COLORREF = rgb(240, 241, 245);
const MUTED: COLORREF = rgb(151, 158, 171);
const GREEN: COLORREF = rgb(102, 210, 156);
const PURPLE: COLORREF = rgb(193, 128, 224);

const fn rgb(r: u32, g: u32, b: u32) -> COLORREF {
    r | (g << 8) | (b << 16)
}

/// The status line's colour class, set next to the text — string
/// matching on the message itself was fragile.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Neutral,
    Ok,
    Err,
}

struct App {
    hwnd: HWND,
    scale: f32,
    shown: Vec<Proc>,
    ports: HashSet<u32>,
    selected: usize,
    scroll: usize,
    status: String,
    tone: Tone,
    busy: bool,
    /// The exe the injection succeeded into — the Inject button greys
    /// out for good: the trainer is in, nothing left to do here.
    injected: Option<String>,
    /// The running injection's result, drained on the next timer tick.
    rx: Option<std::sync::mpsc::Receiver<(String, Result<(), String>)>>,
    /// While set and fresh, `refresh` leaves the status line alone —
    /// an injection's outcome is not wiped by the 5 s auto-refresh.
    status_hold: Option<std::time::Instant>,
}

pub fn run() {
    unsafe {
        // The executable still has a console entry point for `logs` and
        // scripted injection, but a normal launch presents only this window.
        let console = GetConsoleWindow();
        if !console.is_null() {
            ShowWindow(console, SW_HIDE);
        }
        let instance = GetModuleHandleW(null_mut());
        let class = wide("CptnTrainerInjectorWindow");
        let title = wide("CptnTrainer — Injector");
        let scale = screen_scale();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            // Icon 1, embedded by build.rs: Explorer and the window share it.
            // The stock application icon stands in if the resource is missing.
            hIcon: {
                let icon = LoadIconW(instance, 1usize as *const u16);
                if icon.is_null() {
                    LoadIconW(null_mut(), IDI_APPLICATION)
                } else {
                    icon
                }
            },
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null_mut(),
            lpszClassName: class.as_ptr(),
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let state = Box::new(App {
            hwnd: null_mut(),
            scale,
            shown: Vec::new(),
            ports: HashSet::new(),
            selected: 0,
            scroll: 0,
            status: "Looking for open applications…".into(),
            tone: Tone::Neutral,
            busy: false,
            injected: None,
            rx: None,
            status_hold: None,
        });
        // Ownership moves into the window: WM_DESTROY reclaims the box
        // through GWLP_USERDATA — anything else drops nothing.
        let raw = Box::into_raw(state);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW & !(WS_MAXIMIZEBOX | WS_THICKFRAME),
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            (W as f32 * scale).round() as i32,
            (H as f32 * scale).round() as i32,
            null_mut(),
            null_mut(),
            instance,
            raw.cast(),
        );
        if hwnd.is_null() {
            drop(Box::from_raw(raw));
            return;
        }
        let state = &mut *raw;
        state.hwnd = hwnd;
        refresh(state);
        SetTimer(hwnd, 1, 5_000, None);
        // The injection's answer lands fast — polling it on the 5 s
        // refresh timer made a quick inject look like it took seconds.
        SetTimer(hwnd, 3, 100, None);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Picks up a finished injection's answer, if one is waiting: the UI
/// never blocks on the remote thread's wait. Answers whether the
/// status changed (a redraw is due).
fn drain_result(_hwnd: HWND, app: &mut App) -> bool {
    let Some(rx) = &app.rx else { return false };
    let Ok((exe, result)) = rx.try_recv() else { return false };
    app.rx = None;
    app.busy = false;
    app.status_hold = Some(std::time::Instant::now());
    match result {
        Ok(()) => {
            app.status = format!(
                "Injected into {exe} — everything is in place; you can close this window."
            );
            app.tone = Tone::Ok;
            app.injected = Some(exe);
            log_line("injector: CptnTrainer.dll injected");
        }
        Err(e) => {
            app.status = format!("Injection into {exe} failed: {e}");
            app.tone = Tone::Err;
            log_line(&format!("injector: injection failed: {e}"));
        }
    }
    true
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lp as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let app = &mut *ptr;
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            draw(hwnd, app);
            0
        }
        WM_TIMER if wp == 3 => {
            // The fast poll: only the injection's answer, nothing else.
            let got = drain_result(hwnd, app);
            if got {
                InvalidateRect(hwnd, null_mut(), 0);
            }
            0
        }
        WM_TIMER => {
            drain_result(hwnd, app);
            refresh(app);
            InvalidateRect(hwnd, null_mut(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            let x = ((lp as i16) as f32 / app.scale) as i32;
            let y = (((lp >> 16) as i16) as f32 / app.scale) as i32;
            if (LIST_TOP..LIST_BOTTOM).contains(&y) {
                let i = app.scroll + ((y - LIST_TOP) / ROW_H) as usize;
                if i < app.shown.len() {
                    app.selected = i;
                }
            } else if (360..=400).contains(&y) {
                let mut client: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut client);
                let client_width = (client.right as f32 / app.scale) as i32;
                if (client_width - 190..=client_width - 20).contains(&x) {
                    inject_selected(app);
                } else if (20..=190).contains(&x) {
                    open_install_window();
                }
            }
            InvalidateRect(hwnd, null_mut(), 0);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) as i16) as i32;
            if delta < 0 {
                app.selected = (app.selected + 1).min(app.shown.len().saturating_sub(1));
            } else {
                app.selected = app.selected.saturating_sub(1);
            }
            keep_visible(app);
            InvalidateRect(hwnd, null_mut(), 0);
            0
        }
        WM_KEYDOWN => {
            match wp as u32 {
                0x26 => app.selected = app.selected.saturating_sub(1),
                0x28 => app.selected = (app.selected + 1).min(app.shown.len().saturating_sub(1)),
                0x0D => inject_selected(app),
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            keep_visible(app);
            InvalidateRect(hwnd, null_mut(), 0);
            0
        }
        WM_DESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn refresh(app: &mut App) {
    let selected_pid = app.shown.get(app.selected).map(|p| p.pid);
    let old_scroll = app.scroll;
    let all = processes();
    let apps = app_pids();
    let mut ids = Vec::new();
    for fav in FAVORITES {
        if let Some(p) = all
            .iter()
            .find(|p| p.exe.eq_ignore_ascii_case(fav) && !excluded(&p.exe))
        {
            ids.push(p.pid);
        }
    }
    app.ports.clear();
    for p in &all {
        if excluded(&p.exe) {
            continue;
        }
        if has_title_image(p.pid) || is_game_exe(&p.exe) {
            app.ports.insert(p.pid);
            if !ids.contains(&p.pid) {
                ids.push(p.pid);
            }
        }
    }
    for p in &all {
        if apps.contains(&p.pid) && !ids.contains(&p.pid) && !excluded(&p.exe) {
            ids.push(p.pid);
        }
    }
    app.shown = ids
        .iter()
        .filter_map(|id| all.iter().find(|p| p.pid == *id))
        .map(|p| Proc {
            pid: p.pid,
            exe: p.exe.clone(),
        })
        .collect();
    app.selected = selected_pid
        .and_then(|pid| app.shown.iter().position(|p| p.pid == pid))
        .unwrap_or_else(|| app.selected.min(app.shown.len().saturating_sub(1)));
    app.scroll = old_scroll.min(app.shown.len().saturating_sub(ROWS_SHOWN));
    keep_visible(app);
    // An injection's status stays up for a while instead of being
    // replaced by the process count on the next refresh.
    let hold = app.busy
        || app
            .status_hold
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(30));
    if !hold {
        app.status = if app.shown.is_empty() {
            app.tone = Tone::Neutral;
            "No process detected · searching again in 5 s".into()
        } else {
            app.tone = Tone::Neutral;
            format!("{} processes · auto-refresh: 5 s", app.shown.len())
        };
    }
}

fn keep_visible(app: &mut App) {
    if app.selected < app.scroll {
        app.scroll = app.selected;
    }
    if app.selected >= app.scroll + ROWS_SHOWN {
        app.scroll = app.selected + 1 - ROWS_SHOWN;
    }
}

fn inject_selected(app: &mut App) {
    if app.busy {
        return;
    }
    if let Some(exe) = &app.injected {
        app.status = format!(
            "Already injected into {exe} — close this window, or restart it for another round."
        );
        app.tone = Tone::Neutral;
        return;
    }
    let Some(proc) = app.shown.get(app.selected) else {
        app.status = "Select an application from the list first.".into();
        app.tone = Tone::Err;
        return;
    };
    let pid = proc.pid;
    let exe = proc.exe.clone();
    if has_trainer_module(pid) {
        app.status = format!(
            "CptnTrainer.dll is already loaded in {exe}. Restart the game before re-injecting."
        );
        app.tone = Tone::Err;
        log_line(&format!(
            "injector: [{E_LOADED}] process {pid} already has CptnTrainer.dll loaded; injection skipped"
        ));
        return;
    }
    // The remote thread's wait runs on its own thread — the window
    // stays responsive and the result lands on the next timer tick.
    let (tx, rx) = std::sync::mpsc::channel();
    app.rx = Some(rx);
    app.busy = true;
    app.tone = Tone::Neutral;
    app.status = format!("Injecting into {exe}…");
    std::thread::spawn(move || {
        // One trainer at a time, system-wide: another process already
        // carrying the DLL refuses this injection (INJ-11).
        let result = match trainer_elsewhere(pid) {
            Some(other) => Err(format!(
                "[{E_ANYWHERE}] CptnTrainer.dll is already injected in {} (pid {}) — only one instance is allowed. Close it first.",
                other.exe, other.pid
            )),
            None => stage_dll()
                .map_err(|e| format!("[{E_STAGE}] cannot stage CptnTrainer.dll: {e}"))
                .and_then(|dll| inject(pid, &dll)),
        };
        let _ = tx.send((exe, result));
    });
    unsafe {
        InvalidateRect(app.hwnd, null_mut(), 1);
        UpdateWindow(app.hwnd);
    }
}

unsafe fn draw(hwnd: HWND, app: &App) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);
    fill(dc, &client, BG);
    let font = GetStockObject(DEFAULT_GUI_FONT) as HGDIOBJ;
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    let s = app.scale;
    text_scaled(dc, s, 20, 14, "CptnTrainer", 22, WHITE);
    text_scaled(
        dc,
        s,
        20,
        43,
        "RUNNING PROCESSES · REFRESH 5 S",
        11,
        ACCENT,
    );
    {
        let end = (app.scroll + ROWS_SHOWN).min(app.shown.len());
        for (visible_i, i) in (app.scroll..end).enumerate() {
        let p = &app.shown[i];
        let y = LIST_TOP + visible_i as i32 * ROW_H;
        let rect = RECT {
            left: px(s, 20),
            top: px(s, y),
            right: client.right - px(s, 20),
            bottom: px(s, y + ROW_H - 2),
        };
        fill(
            dc,
            &rect,
            if i == app.selected { ROW_SELECTED } else { ROW },
        );
        if i == app.selected {
            let marker = RECT {
                left: px(s, 20),
                top: px(s, y),
                right: px(s, 23),
                bottom: px(s, y + ROW_H - 2),
            };
            fill(dc, &marker, ACCENT);
        }
        let color = if favorite(&p.exe) {
            WARM
        } else if app.ports.contains(&p.pid) {
            PURPLE
        } else {
            MUTED
        };
        text(
            dc,
            px(s, 34),
            px(s, y + 8),
            if favorite(&p.exe) {
                "★"
            } else if app.ports.contains(&p.pid) {
                "◆"
            } else {
                "·"
            },
            px(s, 18),
            color,
        );
        text(
            dc,
            px(s, 58),
            px(s, y + 8),
            &shorten(&p.exe, 40),
            px(s, 17),
            if i == app.selected { WHITE } else { color },
        );
        text(
            dc,
            client.right - px(s, 92),
            px(s, y + 9),
            &format!("PID {}", p.pid),
            px(s, 14),
            MUTED,
        );
    }
        if app.shown.is_empty() {
            text(
                dc,
                px(s, 28),
                px(s, LIST_TOP + 23),
                "No window detected yet.",
                px(s, 17),
                MUTED,
            );
        }
    }
    let top = RECT {
        left: px(s, 20),
        top: px(s, 286),
        right: client.right - px(s, 20),
        bottom: px(s, 330),
    };
    fill(dc, &top, PANEL);
    text(
        dc,
        px(s, 32),
        px(s, 300),
        &shorten(&app.status, 62),
        px(s, 13),
        match app.tone {
            Tone::Ok => GREEN,
            Tone::Err => rgb(242, 123, 123),
            Tone::Neutral => MUTED,
        },
    );
    text_scaled(
        dc,
        s,
        20,
        341,
        "↑ ↓ select     Enter / click Inject",
        15,
        MUTED,
    );
    let client_width = (client.right as f32 / s) as i32;
    button(
        dc,
        s,
        client_width - 190,
        360,
        170,
        40,
        if app.injected.is_some() {
            "Injected ✓"
        } else if app.busy {
            "Injecting…"
        } else {
            "Inject"
        },
        app.injected.is_none(),
    );
    button(dc, s, 20, 360, 170, 40, "Installation", false);
    SelectObject(dc, old);
    EndPaint(hwnd, &ps);
}

// ---------------------------------------------------------------------
// The Installation window — detached from the injector so the mechanism
// can be explained properly: what it does, what you do, where it stands.
// ---------------------------------------------------------------------

/// Logical size of the Installation window.
const IW: i32 = 620;
const IH: i32 = 600;
/// The button row of the Installation window.
const IBTN_Y: i32 = 478;
const IBTN_H: i32 = 42;

/// The Installation window's handle while open — zero when closed. The
/// injector's one UI thread is the only accessor.
static INSTALL_HWND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct InstallApp {
    scale: f32,
    /// The folder the Install last wrote, from the note beside the log.
    dir: Option<std::path::PathBuf>,
    /// The runner exes carrying the mods loader in `dir`, scanned on
    /// open and after each action — reading exes is too slow for paint.
    carriers: Vec<String>,
    /// The outcome of the last action, shown under the buttons' row.
    status: String,
    tone: Tone,
}

impl InstallApp {
    /// Reads the world again: the remembered folder, whether the files
    /// are really there, and which runners inside it load mods.
    fn reload(&mut self) {
        self.dir = installed_dir();
        self.carriers = self
            .dir
            .as_ref()
            .filter(|dir| installed_in(dir))
            .map(|dir| mods_carrying_exes(dir))
            .unwrap_or_default();
    }
}

/// Opens the Installation window, or brings it back to the front when
/// it already exists.
fn open_install_window() {
    use std::sync::atomic::Ordering;
    unsafe {
        let existing = INSTALL_HWND.load(Ordering::Relaxed);
        if existing != 0 {
            SetForegroundWindow(existing as HWND);
            return;
        }
        let instance = GetModuleHandleW(null_mut());
        let class = wide("CptnTrainerInstallWindow");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(install_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: LoadIconW(instance, 1usize as *const u16),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null_mut(),
            lpszClassName: class.as_ptr(),
        };
        // Already registered when the window was opened once before —
        // a failure there is not fatal.
        RegisterClassW(&wc);
        let scale = screen_scale();
        let mut state = Box::new(InstallApp {
            scale,
            dir: None,
            carriers: Vec::new(),
            status: String::new(),
            tone: Tone::Neutral,
        });
        state.reload();
        // Same ownership transfer as the main window — the box lives as
        // long as the window does, WM_DESTROY is its only graveyard.
        let raw = Box::into_raw(state);
        let title = wide("CptnTrainer — Installation");
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW & !(WS_MAXIMIZEBOX | WS_THICKFRAME),
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            (IW as f32 * scale).round() as i32,
            (IH as f32 * scale).round() as i32,
            null_mut(),
            null_mut(),
            instance,
            raw.cast(),
        );
        if hwnd.is_null() {
            drop(Box::from_raw(raw));
            return;
        }
        INSTALL_HWND.store(hwnd as usize, Ordering::Relaxed);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
    }
}

unsafe extern "system" fn install_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lp as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut InstallApp;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let app = &mut *ptr;
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            draw_install_window(hwnd, app);
            0
        }
        WM_LBUTTONDOWN => {
            let x = ((lp as i16) as f32 / app.scale) as i32;
            let y = (((lp >> 16) as i16) as f32 / app.scale) as i32;
            if (IBTN_Y..=IBTN_Y + IBTN_H).contains(&y) {
                if (20..=200).contains(&x) {
                    match pick_folder(hwnd) {
                        Some(dir) => match install_in(&dir) {
                            Ok(msg) => {
                                app.status = msg;
                                app.tone = Tone::Ok;
                            }
                            Err(e) => {
                                app.status = e;
                                app.tone = Tone::Err;
                            }
                        },
                        None => {
                            app.status = "No folder picked.".into();
                            app.tone = Tone::Neutral;
                        }
                    }
                    app.reload();
                } else if (220..=400).contains(&x) {
                    match uninstall() {
                        Ok(msg) => {
                            app.status = msg;
                            app.tone = Tone::Ok;
                        }
                        Err(e) => {
                            app.status = e;
                            app.tone = Tone::Err;
                        }
                    }
                    app.reload();
                } else if (420..=600).contains(&x) {
                    DestroyWindow(hwnd);
                    return 0;
                }
            }
            InvalidateRect(hwnd, null_mut(), 0);
            0
        }
        WM_KEYDOWN => {
            if wp as u32 == 0x1B {
                DestroyWindow(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_DESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            INSTALL_HWND.store(0, std::sync::atomic::Ordering::Relaxed);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// The Installation window's paint: three explained sections, the live
/// status, then the actions.
unsafe fn draw_install_window(hwnd: HWND, app: &InstallApp) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);
    fill(dc, &client, BG);
    let font = GetStockObject(DEFAULT_GUI_FONT) as HGDIOBJ;
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    let s = app.scale;

    text_scaled(dc, s, 20, 14, "Installation", 22, WHITE);
    text_scaled(
        dc,
        s,
        20,
        44,
        "The trainer rides with every launch — nothing to open, ever.",
        13,
        MUTED,
    );

    // HOW IT WORKS
    panel(dc, s, &client, 76, 200);
    text_scaled(dc, s, 34, 88, "HOW IT WORKS", 11, ACCENT);
    let how = [
        "CptnTrainer.dll is copied into the runner's mods folder, beside its exe.",
        "Port runners of the LarpCity family (vodka, CNF, forks…) natively load",
        "every dll in that folder before the game starts — the trainer simply",
        "rides along, whichever port you use. Nothing of the game is modified.",
    ];
    for (i, line) in how.iter().enumerate() {
        text_scaled(dc, s, 34, 112 + i as i32 * 21, line, 13, MUTED);
    }

    // WHAT YOU DO
    panel(dc, s, &client, 214, 336);
    text_scaled(dc, s, 34, 226, "WHAT YOU DO", 11, ACCENT);
    let steps = [
        ("1.", "Press Install and pick the runner's folder — the one holding"),
        ("", "vodka.exe or larp.exe — NOT the game's own folder."),
        ("2.", "Launch the game as usual. The trainer comes up by itself."),
        ("3.", "Uninstall deletes the copied file — nothing else is touched."),
    ];
    for (i, (num, line)) in steps.iter().enumerate() {
        let y = 250 + i as i32 * 21;
        text_scaled(dc, s, 34, y, num, 13, WARM);
        text_scaled(dc, s, 56, y, line, 13, MUTED);
    }

    // STATUS
    panel(dc, s, &client, 350, 462);
    text_scaled(dc, s, 34, 362, "STATUS", 11, ACCENT);
    match &app.dir {
        Some(dir) if installed_in(dir) => {
            text_scaled(dc, s, 34, 386, "Installed — the trainer loads with every launch.", 13, GREEN);
            text_scaled(dc, s, 34, 409, &shorten(&dir.to_string_lossy(), 66), 13, WHITE);
            if app.carriers.is_empty() {
                text_scaled(
                    dc, s, 34, 432,
                    "No runner here advertises mods support — it may not load.",
                    13, WARM,
                );
            } else {
                text_scaled(
                    dc, s, 34, 432,
                    &shorten(&format!("Mods loaders detected there: {}", app.carriers.join(", ")), 66),
                    13, GREEN,
                );
            }
        }
        Some(dir) => {
            text_scaled(dc, s, 34, 386, "Folder remembered, but the files are missing:", 13, WARM);
            text_scaled(dc, s, 34, 409, &shorten(&dir.to_string_lossy(), 66), 13, MUTED);
            text_scaled(dc, s, 34, 432, "Press Install to place them again.", 13, MUTED);
        }
        None => {
            text_scaled(dc, s, 34, 386, "Not installed — press Install to set it up.", 13, MUTED);
        }
    }

    // ACTIONS
    button(dc, s, 20, IBTN_Y, 180, IBTN_H, "Install", true);
    button(dc, s, 220, IBTN_Y, 180, IBTN_H, "Uninstall", false);
    button(dc, s, 420, IBTN_Y, 180, IBTN_H, "Close", false);
    if !app.status.is_empty() {
        text_scaled(
            dc,
            s,
            20,
            IBTN_Y + IBTN_H + 12,
            &shorten(&app.status, 74),
            12,
            match app.tone {
                Tone::Ok => GREEN,
                Tone::Err => rgb(242, 123, 123),
                Tone::Neutral => MUTED,
            },
        );
    }

    SelectObject(dc, old);
    EndPaint(hwnd, &ps);
}

/// One of the Installation window's section panels.
unsafe fn panel(
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    s: f32,
    client: &RECT,
    top: i32,
    bottom: i32,
) {
    let rect = RECT {
        left: px(s, 20),
        top: px(s, top),
        right: client.right - px(s, 20),
        bottom: px(s, bottom),
    };
    fill(dc, &rect, PANEL);
}

unsafe fn fill(dc: windows_sys::Win32::Graphics::Gdi::HDC, rect: &RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, rect, brush);
    DeleteObject(brush as HGDIOBJ);
}

unsafe fn text(
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    x: i32,
    y: i32,
    value: &str,
    size: i32,
    color: COLORREF,
) {
    let font = windows_sys::Win32::Graphics::Gdi::CreateFontW(
        size,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        5,
        0,
        wide("Segoe UI").as_ptr(),
    );
    let old = SelectObject(dc, font as HGDIOBJ);
    SetTextColor(dc, color);
    let s = wide(value);
    TextOutW(dc, x, y, s.as_ptr(), s.len() as i32);
    SelectObject(dc, old);
    DeleteObject(font as HGDIOBJ);
}

unsafe fn button(
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    scale: f32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    primary: bool,
) {
    let rect = RECT {
        left: px(scale, x),
        top: px(scale, y),
        right: px(scale, x + w),
        bottom: px(scale, y + h),
    };
    fill(dc, &rect, if primary { WARM } else { rgb(42, 46, 57) });
    text(
        dc,
        px(scale, x + 14),
        px(scale, y + 10),
        label,
        px(scale, 16),
        if primary { rgb(30, 24, 23) } else { WHITE },
    );
}

fn screen_scale() -> f32 {
    unsafe {
        let width = GetSystemMetrics(SM_CXSCREEN).max(1920) as f32;
        (width / 1920.0).clamp(1.0, 1.6)
    }
}

fn px(scale: f32, value: i32) -> i32 {
    (value as f32 * scale).round() as i32
}

fn shorten(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let clipped: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!(
            "{}…",
            clipped
                .chars()
                .take(max_chars.saturating_sub(1))
                .collect::<String>()
        )
    } else {
        clipped
    }
}

unsafe fn text_scaled(
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    scale: f32,
    x: i32,
    y: i32,
    value: &str,
    size: i32,
    color: COLORREF,
) {
    text(
        dc,
        px(scale, x),
        px(scale, y),
        value,
        px(scale, size),
        color,
    );
}
