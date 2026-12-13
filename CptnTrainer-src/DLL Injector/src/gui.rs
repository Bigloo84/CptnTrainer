// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The launcher's front end: one window, two pages — Injection and
//! Installation — picked from the tab strip, with the language dropdown
//! at the top-left. Custom-drawn Win32 throughout: no widgets, just
//! panels, text and hit zones.

use super::*;
use crate::lang::{self, Lang, tr};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_GUI_FONT, DeleteObject, EndPaint,
    FillRect, GetStockObject, HDC, HGDIOBJ, InvalidateRect, NULL_PEN, PAINTSTRUCT, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT, TextOutW, UpdateWindow,
};
use windows_sys::Win32::System::Console::GetConsoleWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// TrackMouseEvent is not in the crate's enabled features — declared
// here, the struct word for word, so the hover can know when the
// cursor steps out of the window.
#[repr(C)]
struct TRACKMOUSEEVENT {
    cbSize: u32,
    dwFlags: u32,
    hwndTrack: HWND,
    dwHoverTime: u32,
}

// user32.lib is not in the default link set — asked for explicitly.
#[link(name = "user32")]
unsafe extern "system" {
    fn TrackMouseEvent(lpEventTrack: *mut TRACKMOUSEEVENT) -> i32;
}

// WM_MOUSELEAVE is missing from the crate's windows-sys version.
const WM_MOUSELEAVE: u32 = 0x02A3;

// ---------------------------------------------------------------------
// Layout — logical units, scaled by `app.scale` at paint time.
// ---------------------------------------------------------------------

const W: i32 = 620;
const H: i32 = 560;

// The header: language top-left, branding centered.
const LANG_X: i32 = 16;
const LANG_Y: i32 = 11;
const LANG_W: i32 = 102;
const LANG_H: i32 = 27;
const DROP_W: i32 = 150;
const DROP_ROW: i32 = 30;
const DROP_TOP: i32 = LANG_Y + LANG_H + 2;

// The tab strip.
const TAB_Y: i32 = 52;
const TAB_H: i32 = 32;
const TAB_W: i32 = 186;
const TAB_INJ_X: i32 = 16;
const TAB_INS_X: i32 = 210;

// The Injection page.
const ROW_H: i32 = 38;
const LIST_TOP: i32 = 118;
const LIST_BOTTOM: i32 = 346;
const ROWS_SHOWN: usize = ((LIST_BOTTOM - LIST_TOP) / ROW_H) as usize;
const STATUS_TOP: i32 = 356;
const STATUS_BOTTOM: i32 = 402;
const INJBTN_Y: i32 = 414;
const INJBTN_H: i32 = 46;

// The Installation page.
const HOW_TOP: i32 = 96;
const HOW_BOTTOM: i32 = 210;
const DO_TOP: i32 = 220;
const DO_BOTTOM: i32 = 326;
const NOTE_Y: i32 = 334;
const ISTATUS_TOP: i32 = 368;
const ISTATUS_BOTTOM: i32 = 450;
const IBTN_Y: i32 = 462;
const IBTN_H: i32 = 44;

const ACCENT: COLORREF = rgb(255, 174, 89);
const WARM: COLORREF = rgb(255, 174, 89);
const BG: COLORREF = rgb(15, 17, 23);
const PANEL: COLORREF = rgb(24, 27, 35);
const ROW: COLORREF = rgb(29, 33, 42);
const ROW_SELECTED: COLORREF = rgb(88, 58, 32);
const WHITE: COLORREF = rgb(240, 241, 245);
const MUTED: COLORREF = rgb(151, 158, 171);
const GREEN: COLORREF = rgb(102, 210, 156);
const RED: COLORREF = rgb(242, 123, 123);

const fn rgb(r: u32, g: u32, b: u32) -> COLORREF {
    r | (g << 8) | (b << 16)
}

enum Tone {
    Neutral,
    Ok,
    Err,
}

/// The two pages the tab strip switches between.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Inject,
    Install,
}

/// What the cursor floats over — every interactive zone. Buttons and
/// the language control fade their highlight in and out; the list and
/// dropdown rows answer instantly.
#[derive(Clone, Copy, PartialEq)]
enum Hover {
    None,
    Lang,
    InjectBtn,
    InstallBtn,
    UninstallBtn,
    Row(usize),
    Drop(usize),
    TabInj,
    TabIns,
}

/// The fading zones' indexes in `App::fades`.
const FADE_LANG: usize = 0;
const FADE_INJECT: usize = 1;
const FADE_INSTALL: usize = 2;
const FADE_UNINSTALL: usize = 3;

struct App {
    hwnd: HWND,
    scale: f32,
    tab: Tab,
    /// Whether the language dropdown is open over the page.
    lang_open: bool,
    /// The zone the cursor floats over.
    hover: Hover,
    /// The buttons' highlight fades, 0.0 off to 1.0 fully lit — the
    /// animation timer eases them toward the hover's targets.
    fades: [f32; 4],
    /// The tab underline's slide, 0.0 on Injection to 1.0 on
    /// Installation — eased like the fades.
    tab_pos: f32,
    /// The dropdown's cascade as it opens, 0.0 shut to 1.0 fully
    /// revealed — the rows drop in one after another.
    drop_anim: f32,
    /// Whether TrackMouseEvent's leave watch is armed.
    tracking: bool,
    // The Injection page's state.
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
    // The Installation page's state.
    dir: Option<std::path::PathBuf>,
    carriers: Vec<String>,
    install_status: String,
    install_tone: Tone,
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
        let title = wide("CptnTrainer");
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
            tab: Tab::Inject,
            lang_open: false,
            hover: Hover::None,
            fades: [0.0; 4],
            tab_pos: 0.0,
            drop_anim: 0.0,
            tracking: false,
            shown: Vec::new(),
            ports: HashSet::new(),
            selected: 0,
            scroll: 0,
            status: tr().no_process_status.into(),
            tone: Tone::Neutral,
            busy: false,
            injected: None,
            rx: None,
            status_hold: None,
            dir: None,
            carriers: Vec::new(),
            install_status: String::new(),
            install_tone: Tone::Neutral,
        });
        // Ownership moves into the window: WM_DESTROY reclaims the box
        // through GWLP_USERDATA — anything else drops nothing.
        let raw = Box::into_raw(state);
        // The size asked for is the CLIENT's — CreateWindowExW takes the
        // outer frame, so the borders and title bar are added back with
        // AdjustWindowRect or the page's bottom rows end up clipped.
        let style = WS_OVERLAPPEDWINDOW & !(WS_MAXIMIZEBOX | WS_THICKFRAME);
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: (W as f32 * scale).round() as i32,
            bottom: (H as f32 * scale).round() as i32,
        };
        AdjustWindowRect(&mut frame, style, 0);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            frame.right - frame.left,
            frame.bottom - frame.top,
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
        reload_install(state);
        SetTimer(hwnd, 1, 5_000, None);
        // The injection's answer lands fast — polling it on the 5 s
        // refresh timer made a quick inject look like it took seconds.
        SetTimer(hwnd, 3, 100, None);
        // The animation tick: hovers fade, the underline slides, the
        // dropdown cascades — it repaints only while something moves.
        SetTimer(hwnd, 4, 16, None);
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
            app.status = tr().injected_into_fmt.replace("{c}", &exe);
            app.tone = Tone::Ok;
            app.injected = Some(exe);
            log_line("injector: CptnTrainer.dll injected");
        }
        Err(e) => {
            app.status = tr()
                .inject_failed_fmt
                .replace("{c}", &exe)
                .replace("{e}", &e);
            app.tone = Tone::Err;
            log_line(&format!("injector: injection failed: {e}"));
        }
    }
    true
}

/// The Installation page's view of the world: where the dll was put,
/// which exes there would load it, and the shape of the status panel.
fn reload_install(app: &mut App) {
    app.dir = installed_dir();
    app.carriers = app
        .dir
        .as_ref()
        .filter(|dir| installed_in(dir))
        .map(|dir| mods_carrying_exes(dir))
        .unwrap_or_default();
}

/// A point's membership in a logical rectangle.
fn inside(x: i32, y: i32, rx: i32, ry: i32, rw: i32, rh: i32) -> bool {
    (rx..rx + rw).contains(&x) && (ry..ry + rh).contains(&y)
}

/// The interactive zone under a logical point — the hit-test both the
/// hover and the click share, so what lights up is always what fires.
fn zone_at(app: &App, x: i32, y: i32) -> Hover {
    // The open dropdown covers the page — its rows answer first.
    if app.lang_open {
        if inside(x, y, LANG_X, DROP_TOP, DROP_W, DROP_ROW * lang::COUNT as i32) {
            return Hover::Drop(((y - DROP_TOP) / DROP_ROW).clamp(0, lang::COUNT as i32 - 1) as usize);
        }
        return Hover::None;
    }
    if inside(x, y, LANG_X, LANG_Y, LANG_W, LANG_H) {
        return Hover::Lang;
    }
    if (TAB_Y..TAB_Y + TAB_H).contains(&y) {
        if (TAB_INJ_X..TAB_INJ_X + TAB_W).contains(&x) {
            return Hover::TabInj;
        }
        if (TAB_INS_X..TAB_INS_X + TAB_W).contains(&x) {
            return Hover::TabIns;
        }
    }
    match app.tab {
        Tab::Inject => {
            if inside(x, y, 16, INJBTN_Y, W - 32, INJBTN_H) {
                Hover::InjectBtn
            } else if (LIST_TOP..LIST_BOTTOM).contains(&y) {
                let i = app.scroll + ((y - LIST_TOP) / ROW_H) as usize;
                if i < app.shown.len() { Hover::Row(i) } else { Hover::None }
            } else {
                Hover::None
            }
        }
        Tab::Install => {
            if !(IBTN_Y..IBTN_Y + IBTN_H).contains(&y) {
                Hover::None
            } else if (16..196).contains(&x) {
                Hover::InstallBtn
            } else if (206..386).contains(&x) {
                Hover::UninstallBtn
            } else {
                Hover::None
            }
        }
    }
}

/// One animation frame: eases every moving value toward its target —
/// the buttons' fades chase the hover, the underline slides to its
/// tab, the dropdown cascades open. Answers whether anything still
/// moves (and so whether a repaint is due). The step of a quarter of
/// the remaining distance per 16 ms frame reads as a smooth ease-out.
fn animate(app: &mut App) -> bool {
    let mut moving = false;
    let mut ease = |value: &mut f32, target: f32| {
        if (*value - target).abs() > 0.002 {
            *value += (target - *value) * 0.25;
            moving = true;
        } else if *value != target {
            *value = target;
        }
    };
    let lit = |zone: Hover| if app.hover == zone { 1.0 } else { 0.0 };
    ease(&mut app.fades[FADE_LANG], lit(Hover::Lang));
    ease(&mut app.fades[FADE_INJECT], lit(Hover::InjectBtn));
    ease(&mut app.fades[FADE_INSTALL], lit(Hover::InstallBtn));
    ease(&mut app.fades[FADE_UNINSTALL], lit(Hover::UninstallBtn));
    ease(
        &mut app.tab_pos,
        if app.tab == Tab::Install { 1.0 } else { 0.0 },
    );
    ease(&mut app.drop_anim, if app.lang_open { 1.0 } else { 0.0 });
    moving
}

/// A color lerped toward another — the fades' lightening pass.
fn blend(a: COLORREF, b: COLORREF, t: f32) -> COLORREF {
    let ch = |shift: u32| {
        let ca = ((a >> shift) & 0xFF) as f32;
        let cb = ((b >> shift) & 0xFF) as f32;
        (ca + (cb - ca) * t) as u32
    };
    ch(0) | (ch(8) << 8) | (ch(16) << 16)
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
        WM_TIMER if wp == 4 => {
            if animate(app) {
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
            click(hwnd, app, x, y);
            InvalidateRect(hwnd, null_mut(), 0);
            0
        }
        WM_MOUSEMOVE => {
            let x = ((lp as i16) as f32 / app.scale) as i32;
            let y = (((lp >> 16) as i16) as f32 / app.scale) as i32;
            let zone = zone_at(app, x, y);
            if zone != app.hover {
                app.hover = zone;
                InvalidateRect(hwnd, null_mut(), 0);
            }
            // The hand over anything clickable — the launcher feels it.
            SetCursor(if zone == Hover::None {
                LoadCursorW(null_mut(), IDC_ARROW)
            } else {
                LoadCursorW(null_mut(), IDC_HAND)
            });
            // Asked once per entry: Windows posts WM_MOUSELEAVE when the
            // cursor steps out, so the highlight never sticks.
            if !app.tracking {
                let mut tme: TRACKMOUSEEVENT = std::mem::zeroed();
                tme.cbSize = std::mem::size_of::<TRACKMOUSEEVENT>() as u32;
                tme.dwFlags = 0x2; // TME_LEAVE
                tme.hwndTrack = hwnd;
                TrackMouseEvent(&mut tme);
                app.tracking = true;
            }
            0
        }
        WM_MOUSELEAVE => {
            app.tracking = false;
            if app.hover != Hover::None {
                app.hover = Hover::None;
                InvalidateRect(hwnd, null_mut(), 0);
                SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            }
            0
        }
        WM_MOUSEWHEEL => {
            if app.tab == Tab::Inject {
                let delta = ((wp >> 16) as i16) as i32;
                if delta < 0 {
                    app.selected = (app.selected + 1).min(app.shown.len().saturating_sub(1));
                } else {
                    app.selected = app.selected.saturating_sub(1);
                }
                keep_visible(app);
            }
            InvalidateRect(hwnd, null_mut(), 0);
            0
        }
        WM_KEYDOWN => {
            match wp as u32 {
                // Escape closes the language dropdown first.
                0x1B if app.lang_open => app.lang_open = false,
                0x26 if app.tab == Tab::Inject => {
                    app.selected = app.selected.saturating_sub(1);
                    keep_visible(app);
                }
                0x28 if app.tab == Tab::Inject => {
                    app.selected = (app.selected + 1).min(app.shown.len().saturating_sub(1));
                    keep_visible(app);
                }
                0x0D if app.tab == Tab::Inject => inject_selected(app),
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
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

/// One left click, routed through the window's hit zones in their
/// stacking order: the open dropdown first, then the header, the tabs,
/// and the active page's own controls.
fn click(hwnd: HWND, app: &mut App, x: i32, y: i32) {
    // The open dropdown swallows the click wherever it lands.
    if app.lang_open {
        if inside(x, y, LANG_X, DROP_TOP, DROP_W, DROP_ROW * lang::COUNT as i32) {
            let row = (y - DROP_TOP) / DROP_ROW;
            lang::set_index(row as usize);
        }
        app.lang_open = false;
        return;
    }
    // The language button.
    if inside(x, y, LANG_X, LANG_Y, LANG_W, LANG_H) {
        app.lang_open = true;
        return;
    }
    // The tab strip.
    if (TAB_Y..TAB_Y + TAB_H).contains(&y) {
        if (TAB_INJ_X..TAB_INJ_X + TAB_W).contains(&x) {
            app.tab = Tab::Inject;
            return;
        }
        if (TAB_INS_X..TAB_INS_X + TAB_W).contains(&x) {
            app.tab = Tab::Install;
            reload_install(app);
            return;
        }
    }
    match app.tab {
        Tab::Inject => click_inject(app, x, y),
        Tab::Install => click_install(hwnd, app, x, y),
    }
}

/// The Injection page's hit zones: the process rows and the big button.
fn click_inject(app: &mut App, x: i32, y: i32) {
    if (LIST_TOP..LIST_BOTTOM).contains(&y) {
        let i = app.scroll + ((y - LIST_TOP) / ROW_H) as usize;
        if i < app.shown.len() {
            app.selected = i;
        }
    } else if inside(x, y, 16, INJBTN_Y, W - 32, INJBTN_H) {
        inject_selected(app);
    }
}

/// The Installation page's hit zones: Install and Uninstall.
fn click_install(hwnd: HWND, app: &mut App, x: i32, y: i32) {
    if !(IBTN_Y..IBTN_Y + IBTN_H).contains(&y) {
        return;
    }
    if (16..196).contains(&x) {
        match pick_folder(hwnd) {
            // A cancelled picker says nothing — the user cancelled on purpose.
            None => return,
            Some(dir) => {
                log_line(&format!("install: folder picked: {}", dir.display()));
                match install_in(&dir) {
                    Ok(msg) => {
                        app.install_status = msg;
                        app.install_tone = Tone::Ok;
                    }
                    Err(e) => {
                        app.install_status = e;
                        app.install_tone = Tone::Err;
                    }
                }
            }
        }
    } else if (206..386).contains(&x) {
        match uninstall() {
            Ok(msg) => {
                app.install_status = msg;
                app.install_tone = Tone::Ok;
            }
            Err(e) => {
                app.install_status = e;
                app.install_tone = Tone::Err;
            }
        }
    } else {
        return;
    }
    reload_install(app);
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
            tr().no_process_status.into()
        } else {
            app.tone = Tone::Neutral;
            tr()
                .process_count_fmt
                .replace("{c}", &app.shown.len().to_string())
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
        app.status = tr().already_injected_fmt.replace("{c}", exe);
        app.tone = Tone::Neutral;
        return;
    }
    let Some(proc) = app.shown.get(app.selected) else {
        app.status = tr().select_first.into();
        app.tone = Tone::Err;
        return;
    };
    let pid = proc.pid;
    let exe = proc.exe.clone();
    if has_trainer_module(pid) {
        app.status = tr().already_loaded_fmt.replace("{c}", &exe);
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
    app.status = tr().injecting_fmt.replace("{c}", &exe);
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

// ---------------------------------------------------------------------
// Painting.
// ---------------------------------------------------------------------

// The window paints through a memory bitmap: every panel, row and
// letter lands off-screen first and the finished frame is copied over
// in one BitBlt — the animation timer repaints up to sixty times a
// second, and without this each repaint would flash the background
// through the half-drawn page.
unsafe fn draw(hwnd: HWND, app: &App) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);
    let w = client.right;
    let h = client.bottom;
    let mem = windows_sys::Win32::Graphics::Gdi::CreateCompatibleDC(dc);
    let bmp = windows_sys::Win32::Graphics::Gdi::CreateCompatibleBitmap(dc, w, h);
    let old_bmp = SelectObject(mem, bmp as HGDIOBJ);
    fill(mem, &client, BG);
    let font = GetStockObject(DEFAULT_GUI_FONT) as HGDIOBJ;
    let old = SelectObject(mem, font);
    SetBkMode(mem, TRANSPARENT as i32);
    let s = app.scale;

    draw_header(mem, client.right, s, app);
    draw_tabs(mem, s, app);
    match app.tab {
        Tab::Inject => draw_inject_page(mem, &client, s, app),
        Tab::Install => draw_install_page(mem, &client, s, app),
    }
    // The dropdown paints last — over the page, like any popup.
    if app.lang_open {
        draw_dropdown(mem, s, app);
    }

    windows_sys::Win32::Graphics::Gdi::BitBlt(
        dc,
        0,
        0,
        w,
        h,
        mem,
        0,
        0,
        windows_sys::Win32::Graphics::Gdi::SRCCOPY,
    );
    SelectObject(mem, old);
    SelectObject(mem, old_bmp);
    DeleteObject(bmp as HGDIOBJ);
    windows_sys::Win32::Graphics::Gdi::DeleteDC(mem);
    EndPaint(hwnd, &ps);
}

/// The header: the language button at the top-left, the branding
/// centered — flag, language name and a chevron for the dropdown.
unsafe fn draw_header(dc: HDC, width: i32, s: f32, app: &App) {
    // The language button — the panel lightens as the hover fade comes in.
    let rect = RECT {
        left: px(s, LANG_X),
        top: px(s, LANG_Y),
        right: px(s, LANG_X + LANG_W),
        bottom: px(s, LANG_Y + LANG_H),
    };
    fill(dc, &rect, blend(PANEL, WHITE, 0.10 * app.fades[FADE_LANG]));
    draw_flag(dc, s, LANG_X + 8, LANG_Y + 7, lang::current());
    let word = match lang::current() {
        Lang::En => "EN",
        Lang::Fr => "FR",
        Lang::Es => "ES",
        Lang::Tr => "TR",
        Lang::Zh => "简",
        Lang::ZhHant => "繁",
    };
    text_scaled(dc, s, LANG_X + 32, LANG_Y + 4, word, 14, WHITE);
    text_scaled(dc, s, LANG_X + LANG_W - 22, LANG_Y + 6, "▾", 12, MUTED);

    // The branding, centered over the window's width.
    let center = width / 2;
    centered(dc, s, center, 5, "CptnTrainer", 26, WHITE);
    centered(dc, s, center, 33, tr().tagline, 12, ACCENT);
}

/// The tab strip — active tab bright with the accent underline, the
/// other muted.
unsafe fn draw_tabs(dc: HDC, s: f32, app: &App) {
    for (tx, label, active, zone) in [
        (TAB_INJ_X, tr().tab_inject, app.tab == Tab::Inject, Hover::TabInj),
        (TAB_INS_X, tr().tab_install, app.tab == Tab::Install, Hover::TabIns),
    ] {
        let cx = px(s, tx) + px(s, TAB_W) / 2;
        centered(
            dc,
            s,
            cx,
            TAB_Y + 5,
            label,
            15,
            if active || app.hover == zone { WHITE } else { MUTED },
        );
    }
    // The underline slides from tab to tab instead of jumping —
    // tab_pos eases between 0 (Injection) and 1 (Installation).
    let slide = (TAB_INS_X - TAB_INJ_X) as f32 * app.tab_pos;
    let bar = RECT {
        left: px(s, TAB_INJ_X + 20 + slide as i32),
        top: px(s, TAB_Y + TAB_H - 3),
        right: px(s, TAB_INJ_X + TAB_W - 20 + slide as i32),
        bottom: px(s, TAB_Y + TAB_H - 1),
    };
    fill(dc, &bar, ACCENT);
}

/// The Injection page: the process list, the status strip, the big
/// Inject button — the launcher's home.
unsafe fn draw_inject_page(dc: HDC, client: &RECT, s: f32, app: &App) {
    text_scaled(dc, s, 20, 94, tr().inject_explainer, 14, MUTED);

    // The process rows.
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
            if i == app.selected {
                ROW_SELECTED
            } else if app.hover == Hover::Row(i) {
                blend(ROW, WHITE, 0.10)
            } else {
                ROW
            },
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
            ACCENT
        } else {
            MUTED
        };
        text(
            dc,
            px(s, 34),
            px(s, y + 7),
            if favorite(&p.exe) {
                "★"
            } else if app.ports.contains(&p.pid) {
                "◆"
            } else {
                "·"
            },
            px(s, 17),
            color,
        );
        text(
            dc,
            px(s, 58),
            px(s, y + 8),
            &shorten(&p.exe, 44),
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
        text_scaled(dc, s, 28, LIST_TOP + 20, tr().no_processes, 16, MUTED);
    }

    // The status strip.
    panel(dc, s, client, STATUS_TOP, STATUS_BOTTOM);
    text(
        dc,
        px(s, 32),
        px(s, STATUS_TOP + 14),
        &shorten(&app.status, 66),
        px(s, 13),
        match app.tone {
            Tone::Ok => GREEN,
            Tone::Err => RED,
            Tone::Neutral => MUTED,
        },
    );

    // The big Inject button — the launcher's primary action.
    let label = if app.injected.is_some() {
        tr().injected_btn
    } else if app.busy {
        tr().injecting_btn
    } else {
        tr().inject_btn
    };
    big_button(
        dc,
        s,
        16,
        INJBTN_Y,
        W - 32,
        INJBTN_H,
        label,
        app.injected.is_none(),
        app.fades[FADE_INJECT],
    );
    text_scaled(dc, s, 20, INJBTN_Y + INJBTN_H + 10, tr().inject_hint, 13, MUTED);
}

/// The Installation page: how it works, what to do, the compatibility
/// note, the status, and the two action buttons.
unsafe fn draw_install_page(dc: HDC, client: &RECT, s: f32, app: &App) {
    // HOW IT WORKS
    panel(dc, s, client, HOW_TOP, HOW_BOTTOM);
    text_scaled(dc, s, 34, HOW_TOP + 10, tr().install_how_title, 12, ACCENT);
    for (i, line) in tr().install_how.iter().enumerate() {
        text_scaled(dc, s, 34, HOW_TOP + 32 + i as i32 * 19, line, 13, MUTED);
    }

    // WHAT YOU DO
    panel(dc, s, client, DO_TOP, DO_BOTTOM);
    text_scaled(dc, s, 34, DO_TOP + 10, tr().install_do_title, 12, ACCENT);
    for (i, line) in tr().install_steps.iter().enumerate() {
        text_scaled(dc, s, 34, DO_TOP + 32 + i as i32 * 17, line, 13, MUTED);
    }

    // The compatibility note — the honest caveat about ports.
    for (i, line) in tr().install_note.iter().enumerate() {
        text_scaled(dc, s, 20, NOTE_Y + i as i32 * 17, line, 13, WARM);
    }

    // STATUS
    panel(dc, s, client, ISTATUS_TOP, ISTATUS_BOTTOM);
    text_scaled(dc, s, 34, ISTATUS_TOP + 10, tr().install_status_title, 12, ACCENT);
    match &app.dir {
        Some(dir) if installed_in(dir) => {
            text_scaled(dc, s, 34, ISTATUS_TOP + 28, tr().installed_status, 13, GREEN);
            text_scaled(
                dc,
                s,
                34,
                ISTATUS_TOP + 46,
                &shorten(&dir.to_string_lossy(), 68),
                13,
                WHITE,
            );
            if app.carriers.is_empty() {
                text_scaled(dc, s, 34, ISTATUS_TOP + 62, tr().no_loaders, 12, WARM);
            } else {
                text_scaled(
                    dc,
                    s,
                    34,
                    ISTATUS_TOP + 60,
                    &shorten(&tr().loaders_fmt.replace("{c}", &app.carriers.join(", ")), 68),
                    12,
                    GREEN,
                );
            }
        }
        Some(dir) => {
            text_scaled(dc, s, 34, ISTATUS_TOP + 28, tr().missing_status, 13, WARM);
            text_scaled(
                dc,
                s,
                34,
                ISTATUS_TOP + 46,
                &shorten(&dir.to_string_lossy(), 68),
                13,
                MUTED,
            );
            text_scaled(dc, s, 34, ISTATUS_TOP + 62, tr().place_again, 12, MUTED);
        }
        None => {
            text_scaled(dc, s, 34, ISTATUS_TOP + 28, tr().install_not_installed, 13, MUTED);
        }
    }

    // ACTIONS
    button(
        dc,
        s,
        16,
        IBTN_Y,
        180,
        IBTN_H,
        tr().install_btn,
        true,
        app.fades[FADE_INSTALL],
    );
    button(
        dc,
        s,
        206,
        IBTN_Y,
        180,
        IBTN_H,
        tr().uninstall_btn,
        false,
        app.fades[FADE_UNINSTALL],
    );
    if !app.install_status.is_empty() {
        text_scaled(
            dc,
            s,
            20,
            IBTN_Y + IBTN_H + 10,
            &shorten(&app.install_status, 74),
            12,
            match app.install_tone {
                Tone::Ok => GREEN,
                Tone::Err => RED,
                Tone::Neutral => MUTED,
            },
        );
    }
}

/// The language dropdown, open over the page: one row per language —
/// flag, name — the current one highlighted.
unsafe fn draw_dropdown(dc: HDC, s: f32, app: &App) {
    let rows = lang::COUNT as i32;
    // The cascade: the panel grows into its full height while the rows
    // drop in one after another — a row appears when the panel's edge
    // passes it.
    let full = DROP_ROW * rows + 2;
    let grown = (full as f32 * app.drop_anim).round() as i32;
    let rect = RECT {
        left: px(s, LANG_X),
        top: px(s, DROP_TOP),
        right: px(s, LANG_X + DROP_W),
        bottom: px(s, DROP_TOP + grown.max(2)),
    };
    fill(dc, &rect, rgb(34, 38, 48));
    for (row, name) in lang::NAMES.iter().enumerate() {
        if DROP_ROW * (row as i32 + 1) + 2 > grown {
            break;
        }
        let lang = lang::at(row);
        let y = DROP_TOP + 1 + row as i32 * DROP_ROW;
        let highlighted = if lang::current() == lang {
            Some(ROW_SELECTED)
        } else if app.hover == Hover::Drop(row) {
            Some(blend(rgb(34, 38, 48), WHITE, 0.12))
        } else {
            None
        };
        if let Some(color) = highlighted {
            let hl = RECT {
                left: px(s, LANG_X + 1),
                top: px(s, y),
                right: px(s, LANG_X + DROP_W - 1),
                bottom: px(s, y + DROP_ROW),
            };
            fill(dc, &hl, color);
        }
        draw_flag(dc, s, LANG_X + 10, y + 9, lang);
        text_scaled(dc, s, LANG_X + 38, y + 7, name, 14, WHITE);
    }
}

/// A language's flag, hand-drawn at 18×12 logical pixels — emoji flags
/// do not render in GDI, stripes and crosses do.
unsafe fn draw_flag(dc: HDC, s: f32, x: i32, y: i32, lang: Lang) {
    let w = px(s, 18);
    let h = px(s, 12);
    match lang {
        Lang::Fr => {
            // Three vertical stripes: blue, white, red.
            for (i, color) in [rgb(0, 85, 164), rgb(255, 255, 255), rgb(239, 65, 53)]
                .iter()
                .enumerate()
            {
                let rect = RECT {
                    left: px(s, x) + w * i as i32 / 3,
                    top: px(s, y),
                    right: px(s, x) + w * (i as i32 + 1) / 3,
                    bottom: px(s, y) + h,
                };
                fill(dc, &rect, *color);
            }
        }
        Lang::En => {
            // A simplified Union Jack: blue field, the white cross of
            // the superimposed saints, the red cross inside it — close
            // enough to read at this size.
            let base = RECT {
                left: px(s, x),
                top: px(s, y),
                right: px(s, x) + w,
                bottom: px(s, y) + h,
            };
            fill(dc, &base, rgb(1, 33, 105));
            let white_v = RECT {
                left: px(s, x) + w / 2 - px(s, 3),
                top: px(s, y),
                right: px(s, x) + w / 2 + px(s, 3),
                bottom: px(s, y) + h,
            };
            fill(dc, &white_v, rgb(255, 255, 255));
            let white_h = RECT {
                left: px(s, x),
                top: px(s, y) + h / 2 - px(s, 2),
                right: px(s, x) + w,
                bottom: px(s, y) + h / 2 + px(s, 2),
            };
            fill(dc, &white_h, rgb(255, 255, 255));
            let red_v = RECT {
                left: px(s, x) + w / 2 - px(s, 1),
                top: px(s, y),
                right: px(s, x) + w / 2 + px(s, 1),
                bottom: px(s, y) + h,
            };
            fill(dc, &red_v, rgb(200, 16, 46));
            let red_h = RECT {
                left: px(s, x),
                top: px(s, y) + h / 2 - px(s, 1),
                right: px(s, x) + w,
                bottom: px(s, y) + h / 2 + px(s, 1),
            };
            fill(dc, &red_h, rgb(200, 16, 46));
        }
        Lang::Es => {
            // Three horizontal stripes: red, a double yellow, red.
            for (i, color) in [
                rgb(170, 21, 27),
                rgb(241, 191, 0),
                rgb(241, 191, 0),
                rgb(170, 21, 27),
            ]
            .iter()
            .enumerate()
            {
                let rect = RECT {
                    left: px(s, x),
                    top: px(s, y) + h * i as i32 / 4,
                    right: px(s, x) + w,
                    bottom: px(s, y) + h * (i as i32 + 1) / 4,
                };
                fill(dc, &rect, *color);
            }
        }
        Lang::Tr => {
            // Türkiye: a red field, the white crescent — a white disc
            // partly covered by a red one — and the star beside it.
            let base = RECT {
                left: px(s, x),
                top: px(s, y),
                right: px(s, x) + w,
                bottom: px(s, y) + h,
            };
            fill(dc, &base, rgb(227, 10, 23));
            let cy = px(s, y) + h / 2;
            disc(dc, px(s, x) + w / 3, cy, (h / 3).max(2), rgb(255, 255, 255));
            disc(
                dc,
                px(s, x) + w / 3 + (h / 12).max(1),
                cy,
                (h * 5 / 18).max(1),
                rgb(227, 10, 23),
            );
            star(
                dc,
                px(s, x) + w * 3 / 5,
                cy,
                (h / 6).max(1),
                rgb(255, 255, 255),
            );
        }
        Lang::Zh => {
            // China: a red field, the big yellow star of the canton.
            let base = RECT {
                left: px(s, x),
                top: px(s, y),
                right: px(s, x) + w,
                bottom: px(s, y) + h,
            };
            fill(dc, &base, rgb(222, 41, 16));
            star(
                dc,
                px(s, x) + w / 4,
                px(s, y) + h / 3,
                (h / 4).max(2),
                rgb(255, 222, 0),
            );
        }
        Lang::ZhHant => {
            // Taiwan: a red field, the blue canton, the white sun a
            // plain disc at this size.
            let base = RECT {
                left: px(s, x),
                top: px(s, y),
                right: px(s, x) + w,
                bottom: px(s, y) + h,
            };
            fill(dc, &base, rgb(222, 41, 16));
            let canton = RECT {
                left: px(s, x),
                top: px(s, y),
                right: px(s, x) + w / 2,
                bottom: px(s, y) + h / 2,
            };
            fill(dc, &canton, rgb(0, 14, 149));
            disc(
                dc,
                px(s, x) + w / 4,
                px(s, y) + h / 4,
                (h / 8).max(1),
                rgb(255, 255, 255),
            );
        }
    }
}

/// A five-pointed star filled through GDI's Polygon — China's canton.
unsafe fn star(dc: HDC, cx: i32, cy: i32, radius: i32, color: COLORREF) {
    let mut points = [windows_sys::Win32::Foundation::POINT { x: 0, y: 0 }; 10];
    for i in 0..10 {
        let angle = -std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::PI / 5.0;
        let r = if i % 2 == 0 {
            radius as f64
        } else {
            radius as f64 * 0.382
        };
        points[i] = windows_sys::Win32::Foundation::POINT {
            x: cx + (r * angle.cos()) as i32,
            y: cy + (r * angle.sin()) as i32,
        };
    }
    let brush = CreateSolidBrush(color);
    let old_brush = SelectObject(dc, brush as HGDIOBJ);
    let null_pen = GetStockObject(NULL_PEN as i32) as HGDIOBJ;
    let old_pen = SelectObject(dc, null_pen);
    windows_sys::Win32::Graphics::Gdi::Polygon(dc, points.as_ptr(), 10);
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    DeleteObject(brush as HGDIOBJ);
}

/// A small filled disc — Taiwan's sun at flag size.
unsafe fn disc(dc: HDC, cx: i32, cy: i32, radius: i32, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    let old_brush = SelectObject(dc, brush as HGDIOBJ);
    let null_pen = GetStockObject(NULL_PEN as i32) as HGDIOBJ;
    let old_pen = SelectObject(dc, null_pen);
    windows_sys::Win32::Graphics::Gdi::Ellipse(
        dc,
        cx - radius,
        cy - radius,
        cx + radius + 1,
        cy + radius + 1,
    );
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    DeleteObject(brush as HGDIOBJ);
}

/// One of the section panels.
unsafe fn panel(dc: HDC, s: f32, client: &RECT, top: i32, bottom: i32) {
    let rect = RECT {
        left: px(s, 20),
        top: px(s, top),
        right: client.right - px(s, 20),
        bottom: px(s, bottom),
    };
    fill(dc, &rect, PANEL);
}

unsafe fn fill(dc: HDC, rect: &RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, rect, brush);
    DeleteObject(brush as HGDIOBJ);
}

unsafe fn text(dc: HDC, x: i32, y: i32, value: &str, size: i32, color: COLORREF) {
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

/// Text centered horizontally on `cx` — the branding, the tabs and the
/// big button all want true centering, not a guessed offset.
unsafe fn centered(dc: HDC, s: f32, cx: i32, y: i32, value: &str, size: i32, color: COLORREF) {
    let font = windows_sys::Win32::Graphics::Gdi::CreateFontW(
        px(s, size),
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
    let wide_text = wide(value);
    let mut extent: windows_sys::Win32::Foundation::SIZE = std::mem::zeroed();
    windows_sys::Win32::Graphics::Gdi::GetTextExtentPoint32W(
        dc,
        wide_text.as_ptr(),
        wide_text.len() as i32,
        &mut extent,
    );
    SetTextColor(dc, color);
    TextOutW(
        dc,
        cx - extent.cx / 2,
        px(s, y),
        wide_text.as_ptr(),
        wide_text.len() as i32,
    );
    SelectObject(dc, old);
    DeleteObject(font as HGDIOBJ);
}

/// A small action button — the Installation page's pair.
#[allow(clippy::too_many_arguments)]
unsafe fn button(
    dc: HDC,
    scale: f32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    primary: bool,
    fade: f32,
) {
    let rect = RECT {
        left: px(scale, x),
        top: px(scale, y),
        right: px(scale, x + w),
        bottom: px(scale, y + h),
    };
    let base = if primary { WARM } else { rgb(42, 46, 57) };
    fill(dc, &rect, blend(base, WHITE, 0.14 * fade));
    text(
        dc,
        px(scale, x + 14),
        px(scale, y + 10),
        label,
        px(scale, 15),
        if primary { rgb(30, 24, 23) } else { WHITE },
    );
}

/// The launcher's big primary button — full width, centered label.
/// `primary` false greys it out: the injection already happened.
unsafe fn big_button(
    dc: HDC,
    scale: f32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    primary: bool,
    fade: f32,
) {
    let rect = RECT {
        left: px(scale, x),
        top: px(scale, y),
        right: px(scale, x + w),
        bottom: px(scale, y + h),
    };
    let base = if primary { ACCENT } else { rgb(42, 46, 57) };
    fill(dc, &rect, blend(base, WHITE, 0.14 * fade));
    let cx = px(scale, x) + px(scale, w) / 2;
    centered(
        dc,
        scale,
        cx,
        y + 12,
        label,
        18,
        if primary { rgb(30, 24, 23) } else { MUTED },
    );
}

fn screen_scale() -> f32 {
    unsafe {
        // Readable everywhere: 1.0 at 720p and below, 1.2 at 1080p,
        // 1.6 at 2K, 2.2 at 4K — the fonts keep their size on the eye,
        // not on the pixel grid.
        let width = GetSystemMetrics(SM_CXSCREEN) as f32;
        (width / 1600.0).clamp(1.0, 2.2)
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

unsafe fn text_scaled(dc: HDC, scale: f32, x: i32, y: i32, value: &str, size: i32, color: COLORREF) {
    text(dc, px(scale, x), px(scale, y), value, px(scale, size), color);
}
