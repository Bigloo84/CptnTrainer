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
use crate::update;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_GUI_FONT, DeleteObject, EndPaint,
    FillRect, GetStockObject, HDC, HGDIOBJ, InvalidateRect, NULL_PEN, PAINTSTRUCT, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT, TextOutW, UpdateWindow,
};
use windows_sys::Win32::Graphics::Gdi as gdi;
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
const H: i32 = 580;
const PAD: i32 = 24;

// The header: language top-left, branding centered.
const LANG_X: i32 = PAD;
const LANG_Y: i32 = 18;
const LANG_W: i32 = 78;
const LANG_H: i32 = 28;
const DROP_W: i32 = 156;
const DROP_ROW: i32 = 32;
const DROP_PAD: i32 = 4;
const DROP_TOP: i32 = LANG_Y + LANG_H + 6;

// The tab strip.
const TAB_Y: i32 = 84;
const TAB_H: i32 = 34;
const TAB_W: i32 = 150;
const TAB_INJ_X: i32 = PAD;
const TAB_INS_X: i32 = PAD + TAB_W + 8;

// The Injection page.
const ROW_H: i32 = 40;
const LIST_TOP: i32 = 160;
const LIST_BOTTOM: i32 = 400;
const ROWS_SHOWN: usize = ((LIST_BOTTOM - LIST_TOP) / ROW_H) as usize;
const STATUS_TOP: i32 = 412;
const STATUS_BOTTOM: i32 = 452;
// The Update button, top right of the header.
const UPD_W: i32 = 116;
const UPD_H: i32 = 30;
const UPD_X: i32 = W - PAD - UPD_W;
const UPD_Y: i32 = 17;

const INJBTN_Y: i32 = 470;
const INJBTN_H: i32 = 54;

// The Installation page.
const HOW_TOP: i32 = 132;
const DO_TOP: i32 = 256;
const NOTE_Y: i32 = 370;
const ISTATUS_TOP: i32 = 412;
const IBTN_Y: i32 = 498;
const IBTN_H: i32 = 44;
const INSTALL_X: i32 = PAD;
const INSTALL_W: i32 = 190;
const UNINSTALL_X: i32 = PAD + INSTALL_W + 12;
const UNINSTALL_W: i32 = 170;

// Palette — a Vice City dusk: night violet, hot pink, sunset orange.
const BG: COLORREF = rgb(12, 9, 22);
const DUSK_MID: COLORREF = rgb(70, 20, 82);
const PANEL_EDGE: COLORREF = rgb(44, 34, 68);
const POPUP: COLORREF = rgb(30, 22, 50);
const ROW: COLORREF = rgb(24, 18, 41);
const ROW_SELECTED: COLORREF = rgb(52, 22, 62);
const BTN_IDLE: COLORREF = rgb(38, 29, 60);
const PINK: COLORREF = rgb(255, 56, 142);
const ORANGE: COLORREF = rgb(255, 146, 61);
const WHITE: COLORREF = rgb(246, 244, 252);
const SOFT: COLORREF = rgb(190, 176, 216);
const MUTED: COLORREF = rgb(140, 129, 168);
const GREEN: COLORREF = rgb(72, 226, 178);
const RED: COLORREF = rgb(255, 98, 112);

const SEMI: i32 = 600;
const BOLD: i32 = 700;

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
    UpdateBtn,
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
const FADE_UPDATE: usize = 4;

/// What the update's worker answers.
enum Updated {
    Checked(Result<update::Found, String>),
    Installed(Result<std::path::PathBuf, String>),
}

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
    fades: [f32; 5],
    /// The update in flight, drained like the injection's.
    update_rx: Option<std::sync::mpsc::Receiver<Updated>>,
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
    /// The installed trainer is not the one this injector carries.
    outdated: bool,
    install_status: String,
    install_tone: Tone,
    /// The running install/uninstall's outcome, drained like the
    /// injection's — the copies and the exe scan never block the UI.
    install_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// The carrier scan's answer (its folder, the exes found): the
    /// runner exes are hundreds of megabytes streamed chunk by chunk —
    /// a thread's work, never the window's.
    scan_rx: Option<std::sync::mpsc::Receiver<(std::path::PathBuf, Vec<String>)>>,
}

pub fn run() {
    unsafe {
        // The executable still has a console entry point for `logs` and
        // scripted injection, but a normal launch presents only this window.
        let console = GetConsoleWindow();
        if !console.is_null() {
            ShowWindow(console, SW_HIDE);
        }
        update::cleanup();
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
            fades: [0.0; 5],
            update_rx: None,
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
            outdated: false,
            install_status: String::new(),
            install_tone: Tone::Neutral,
            install_rx: None,
            scan_rx: None,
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

/// A message box over the window; `true` on Yes (or OK).
unsafe fn ask_box(hwnd: HWND, text: &str, yes_no: bool) -> bool {
    let flags = if yes_no { MB_YESNO | MB_ICONQUESTION } else { MB_OK | MB_ICONINFORMATION };
    let answer = MessageBoxW(hwnd, wide(text).as_ptr(), wide("CptnTrainer - Update").as_ptr(), flags);
    answer == IDYES || answer == IDOK
}

/// Picks up the update worker's answer. The channel is taken out before
/// any box opens: the boxes pump this window's messages.
unsafe fn drain_update(hwnd: HWND) {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if ptr.is_null() {
        return;
    }
    let message = {
        let app = &mut *ptr;
        let Some(rx) = &app.update_rx else { return };
        match rx.try_recv() {
            Ok(message) => message,
            Err(_) => return,
        }
    };
    // `update_rx` stays set while a box is up, so a second click waits.
    let fr = matches!(lang::current(), Lang::Fr);
    let t = |french: &str, english: &str| if fr { french.to_owned() } else { english.to_owned() };
    let open_page = || {
        let _ = std::process::Command::new("explorer.exe").arg(update::PAGE).spawn();
    };
    let mut next = None;
    match message {
        Updated::Checked(Ok(update::Found::UpToDate)) => {
            ask_box(hwnd, &t("Tu as déjà la dernière version.", "You already have the latest version."), false);
        }
        Updated::Checked(Ok(update::Found::Ready(release))) => {
            let question = format!(
                "{} {}\n{}",
                t("Nouvelle version :", "New version:"),
                release.tag,
                t("La télécharger et redémarrer l'injecteur ?", "Download it and restart the injector?"),
            );
            if ask_box(hwnd, &question, true) {
                let (tx, rx) = std::sync::mpsc::channel();
                next = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(Updated::Installed(update::install(&release)));
                });
            }
        }
        Updated::Checked(Ok(update::Found::Manual(tag))) => {
            let question = format!(
                "{} {tag}\n{}",
                t("Nouvelle version :", "New version:"),
                t("Pas de fichier vérifiable dans la release. Ouvrir la page ?", "No verifiable file in the release. Open its page?"),
            );
            if ask_box(hwnd, &question, true) {
                open_page();
            }
        }
        Updated::Installed(Ok(exe)) => {
            ask_box(
                hwnd,
                &t(
                    "Mise à jour installée, l'injecteur redémarre.\nSi tu utilises Installation, refais INSTALL.",
                    "Updated, the injector restarts.\nIf you use Installation, press INSTALL again.",
                ),
                false,
            );
            if std::process::Command::new(exe).spawn().is_ok() {
                std::process::exit(0);
            }
        }
        Updated::Checked(Err(e)) | Updated::Installed(Err(e)) => {
            let question = format!(
                "{} {e}\n{}",
                t("Mise à jour impossible :", "Update failed:"),
                t("Ouvrir la page des releases ?", "Open the releases page?"),
            );
            if ask_box(hwnd, &question, true) {
                open_page();
            }
        }
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if !ptr.is_null() {
        (*ptr).update_rx = next;
        InvalidateRect(hwnd, null_mut(), 0);
    }
}

/// The Installation page's view of the world: where the dll was put,
/// which exes there would load it, and the shape of the status panel.
fn reload_install(app: &mut App) {
    app.dir = installed_dir();
    app.outdated = app
        .dir
        .as_deref()
        .is_some_and(|dir| installed_in(dir) && install_outdated(dir));
    // The scan streams big exes chunk by chunk: a worker's job, picked
    // up by the fast timer. One scan at a time — a folder unchanged
    // keeps its answer rather than scanning again.
    if let Some(dir) = app.dir.as_ref().filter(|dir| installed_in(dir)) {
        if app.scan_rx.is_none() {
            let dir = dir.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            app.scan_rx = Some(rx);
            std::thread::spawn(move || {
                let found = mods_carrying_exes(&dir);
                let _ = tx.send((dir, found));
            });
        }
    } else {
        app.carriers = Vec::new();
        app.scan_rx = None;
    }
}

/// Picks up the install/uninstall and carrier-scan answers, if any are
/// waiting. Answers whether a redraw is due.
fn drain_install(app: &mut App) -> bool {
    let mut changed = false;
    if let Some(rx) = &app.install_rx {
        if let Ok(result) = rx.try_recv() {
            app.install_rx = None;
            match result {
                Ok(msg) => {
                    app.install_status = msg;
                    app.install_tone = Tone::Ok;
                }
                Err(e) => {
                    app.install_status = e;
                    app.install_tone = Tone::Err;
                }
            }
            changed = true;
        }
    }
    if let Some(rx) = &app.scan_rx {
        if let Ok((dir, found)) = rx.try_recv() {
            app.scan_rx = None;
            if app.dir.as_ref() == Some(&dir) {
                app.carriers = found;
                changed = true;
            }
        }
    }
    if changed {
        // The install view of the world may have moved under the work —
        // a fresh install needs its carriers scanned too.
        reload_install(app);
    }
    changed
}

/// A point's membership in a logical rectangle.
fn inside(x: i32, y: i32, rx: i32, ry: i32, rw: i32, rh: i32) -> bool {
    (rx..rx + rw).contains(&x) && (ry..ry + rh).contains(&y)
}

/// Whether a logical point is inside the open language dropdown.
fn in_dropdown(x: i32, y: i32) -> bool {
    inside(x, y, LANG_X, DROP_TOP, DROP_W, DROP_ROW * lang::COUNT as i32 + DROP_PAD * 2)
}

/// The dropdown row under a logical y.
fn dropdown_row(y: i32) -> usize {
    ((y - DROP_TOP - DROP_PAD) / DROP_ROW).clamp(0, lang::COUNT as i32 - 1) as usize
}

/// The interactive zone under a logical point — the hit-test both the
/// hover and the click share, so what lights up is always what fires.
fn zone_at(app: &App, x: i32, y: i32) -> Hover {
    // The open dropdown covers the page — its rows answer first.
    if app.lang_open {
        return if in_dropdown(x, y) {
            Hover::Drop(dropdown_row(y))
        } else {
            Hover::None
        };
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
    if inside(x, y, UPD_X, UPD_Y, UPD_W, UPD_H) {
        return Hover::UpdateBtn;
    }
    match app.tab {
        Tab::Inject => {
            if inside(x, y, PAD, INJBTN_Y, W - PAD * 2, INJBTN_H) {
                Hover::InjectBtn
            } else if (LIST_TOP..LIST_BOTTOM).contains(&y) {
                let i = app.scroll + ((y - LIST_TOP) / ROW_H) as usize;
                if i < app.shown.len() { Hover::Row(i) } else { Hover::None }
            } else {
                Hover::None
            }
        }
        Tab::Install => {
            if inside(x, y, INSTALL_X, IBTN_Y, INSTALL_W, IBTN_H) {
                Hover::InstallBtn
            } else if inside(x, y, UNINSTALL_X, IBTN_Y, UNINSTALL_W, IBTN_H) {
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
    ease(&mut app.fades[FADE_UPDATE], lit(Hover::UpdateBtn));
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
            // The fast poll: the workers' answers, nothing else.
            drain_update(hwnd);
            // The update's boxes pump messages: the state is taken again.
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
            if ptr.is_null() {
                return 0;
            }
            let app = &mut *ptr;
            let got = drain_result(hwnd, app) | drain_install(app);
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
        if in_dropdown(x, y) {
            lang::set_index(dropdown_row(y));
        }
        app.lang_open = false;
        return;
    }
    // The language button.
    if inside(x, y, LANG_X, LANG_Y, LANG_W, LANG_H) {
        app.lang_open = true;
        return;
    }
    if inside(x, y, UPD_X, UPD_Y, UPD_W, UPD_H) {
        // Not during an injection or an install: the files are in use.
        if app.update_rx.is_none() && !app.busy && app.install_rx.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            app.update_rx = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(Updated::Checked(update::check()));
            });
        }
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
    } else if inside(x, y, PAD, INJBTN_Y, W - PAD * 2, INJBTN_H) {
        inject_selected(app);
    }
}

/// The Installation page's hit zones: Install and Uninstall.
fn click_install(hwnd: HWND, app: &mut App, x: i32, y: i32) {
    if !(IBTN_Y..IBTN_Y + IBTN_H).contains(&y) {
        return;
    }
    if (INSTALL_X..INSTALL_X + INSTALL_W).contains(&x) {
        // One install pass at a time: the buttons go quiet while the
        // worker copies and scans — the window stays alive meanwhile.
        if app.install_rx.is_some() {
            return;
        }
        // Over an existing install (its folder is known) the button just
        // updates it in place; the picker only comes for a first install.
        let known = app
            .dir
            .clone()
            .filter(|dir| installed_in(dir));
        let target = match known {
            Some(dir) => Some(dir),
            None => pick_folder(hwnd),
        };
        match target {
            // A cancelled picker says nothing — the user cancelled on purpose.
            None => return,
            Some(dir) => {
                log_line(&format!("install: folder: {}", dir.display()));
                let (tx, rx) = std::sync::mpsc::channel();
                app.install_rx = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(install_in(&dir));
                });
            }
        }
    } else if (UNINSTALL_X..UNINSTALL_X + UNINSTALL_W).contains(&x) {
        if app.install_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        app.install_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(uninstall());
        });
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
    // A process the picker does not know as a game port gets one
    // explicit confirmation: a misclick here writes into whatever the
    // row really is — the browser, the chat, the launcher — and the
    // trainer would run inside it.
    if !crate::FAVORITES.iter().any(|f| exe.eq_ignore_ascii_case(f)) {
        let text = tr().confirm_inject_fmt.replace("{c}", &exe);
        let wide_text: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let wide_title: Vec<u16> = tr()
            .confirm_inject_title
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND
        let answer = unsafe {
            MessageBoxW(
                app.hwnd,
                wide_text.as_ptr(),
                wide_title.as_ptr(),
                0x4 | 0x30 | 0x1_0000,
            )
        };
        if answer != 6 {
            // Refused: nothing happens, the status simply stays put.
            return;
        }
    }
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
    let bmp = if mem.is_null() {
        std::ptr::null_mut()
    } else {
        windows_sys::Win32::Graphics::Gdi::CreateCompatibleBitmap(dc, w, h)
    };
    if mem.is_null() || bmp.is_null() {
        // Out of GDI memory the frame simply does not paint — better a
        // blank beat than a cascade of draws into a null device.
        if !mem.is_null() {
            windows_sys::Win32::Graphics::Gdi::DeleteDC(mem);
        }
        if !bmp.is_null() {
            DeleteObject(bmp as HGDIOBJ);
        }
        EndPaint(hwnd, &ps);
        return;
    }
    let old_bmp = SelectObject(mem, bmp as HGDIOBJ);
    fill(mem, &client, BG);
    let font = GetStockObject(DEFAULT_GUI_FONT) as HGDIOBJ;
    let old = SelectObject(mem, font);
    SetBkMode(mem, TRANSPARENT as i32);
    let s = app.scale;
    draw_backdrop(mem, &client, s);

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

/// The backdrop: one soft dusk gradient behind the header, nothing else.
unsafe fn draw_backdrop(dc: HDC, client: &RECT, s: f32) {
    let sky = RECT { left: 0, top: 0, right: client.right, bottom: px(s, 150) };
    gradient(dc, &sky, blend(DUSK_MID, BG, 0.3), BG, true);
}

/// The header: the language pill at the top-left, the branding centered.
unsafe fn draw_header(dc: HDC, width: i32, s: f32, app: &App) {
    let fade = app.fades[FADE_LANG];
    if fade > 0.0 {
        let pill = RECT {
            left: px(s, LANG_X),
            top: px(s, LANG_Y),
            right: px(s, LANG_X + LANG_W),
            bottom: px(s, LANG_Y + LANG_H),
        };
        round_fill(dc, &pill, px(s, LANG_H / 2), blend(BG, WHITE, 0.14 * fade));
    }
    draw_flag(dc, s, LANG_X + 11, LANG_Y + 8, lang::current());
    let word = match lang::current() {
        Lang::En => "EN",
        Lang::Fr => "FR",
        Lang::Es => "ES",
        Lang::Tr => "TR",
        Lang::Zh => "简",
        Lang::ZhHant => "繁",
    };
    put(dc, s, LANG_X + 35, LANG_Y + 7, word, 13, SEMI, 1, Align::Left, blend(SOFT, WHITE, fade));
    put(dc, s, LANG_X + LANG_W - 11, LANG_Y + 8, "▾", 11, 400, 0, Align::Right, SOFT);

    let label = if app.update_rx.is_some() { "UPDATE…" } else { "UPDATE" };
    button(dc, s, UPD_X, UPD_Y, UPD_W, UPD_H, label, false, app.fades[FADE_UPDATE]);

    // The branding: wide-tracked caps, the second half in pink.
    let size = px(s, 30);
    let track = px(s, 6);
    let (left, right) = ("CPTN", "TRAINER");
    let wl = measure(dc, left, size, BOLD, track);
    let wr = measure(dc, right, size, BOLD, track);
    let x0 = width / 2 - (wl + wr) / 2;
    put_px(dc, x0, px(s, 14), left, size, BOLD, track, Align::Left, WHITE);
    put_px(dc, x0 + wl, px(s, 14), right, size, BOLD, track, Align::Left, PINK);
    put_px(
        dc,
        width / 2,
        px(s, 54),
        &caps(tr().tagline),
        px(s, 11),
        SEMI,
        px(s, 3),
        Align::Center,
        SOFT,
    );
}

/// The tab strip — spaced caps, a hairline, and a sunset underline that
/// slides under the active tab.
unsafe fn draw_tabs(dc: HDC, s: f32, app: &App) {
    let line = RECT {
        left: px(s, PAD),
        top: px(s, TAB_Y + TAB_H - 1),
        right: px(s, W - PAD),
        bottom: px(s, TAB_Y + TAB_H),
    };
    fill(dc, &line, PANEL_EDGE);
    for (tx, label, active, zone) in [
        (TAB_INJ_X, tr().tab_inject, app.tab == Tab::Inject, Hover::TabInj),
        (TAB_INS_X, tr().tab_install, app.tab == Tab::Install, Hover::TabIns),
    ] {
        put(
            dc,
            s,
            tx + TAB_W / 2,
            TAB_Y + 9,
            &caps(label),
            13,
            SEMI,
            2,
            Align::Center,
            if active || app.hover == zone { WHITE } else { MUTED },
        );
    }
    // tab_pos eases between 0 (Injection) and 1 (Installation).
    let slide = ((TAB_INS_X - TAB_INJ_X) as f32 * app.tab_pos) as i32;
    let bar = RECT {
        left: px(s, TAB_INJ_X + 14 + slide),
        top: px(s, TAB_Y + TAB_H - 2),
        right: px(s, TAB_INJ_X + TAB_W - 14 + slide),
        bottom: px(s, TAB_Y + TAB_H),
    };
    gradient(dc, &bar, PINK, ORANGE, false);
}

/// The Injection page: the process list, the status strip, the big
/// Inject button — the launcher's home.
unsafe fn draw_inject_page(dc: HDC, client: &RECT, s: f32, app: &App) {
    put(dc, s, PAD, 132, tr().inject_explainer, 13, 400, 0, Align::Left, MUTED);

    // The process rows.
    let end = (app.scroll + ROWS_SHOWN).min(app.shown.len());
    for (visible_i, i) in (app.scroll..end).enumerate() {
        let p = &app.shown[i];
        let y = LIST_TOP + visible_i as i32 * ROW_H;
        let rect = RECT {
            left: px(s, PAD),
            top: px(s, y),
            right: client.right - px(s, PAD),
            bottom: px(s, y + ROW_H - 4),
        };
        let selected = i == app.selected;
        let body = if selected {
            ROW_SELECTED
        } else if app.hover == Hover::Row(i) {
            blend(ROW, WHITE, 0.05)
        } else {
            ROW
        };
        round_fill(dc, &rect, px(s, 8), body);
        if selected {
            let marker = RECT {
                left: px(s, PAD + 10),
                top: px(s, y + 8),
                right: px(s, PAD + 13),
                bottom: px(s, y + ROW_H - 12),
            };
            gradient(dc, &marker, PINK, ORANGE, true);
        }
        let fav = favorite(&p.exe);
        let game = app.ports.contains(&p.pid);
        let (glyph, tint) = if fav {
            ("★", ORANGE)
        } else if game {
            ("◆", PINK)
        } else {
            ("·", MUTED)
        };
        let name_color = if selected {
            WHITE
        } else if fav {
            ORANGE
        } else if game {
            SOFT
        } else {
            MUTED
        };
        let mid = y + (ROW_H - 4) / 2;
        put(dc, s, PAD + 24, mid - 8, glyph, 15, 400, 0, Align::Left, tint);
        put(
            dc,
            s,
            PAD + 48,
            mid - 8,
            &shorten(&p.exe, 44),
            15,
            if selected { SEMI } else { 400 },
            0,
            Align::Left,
            name_color,
        );
        put(
            dc,
            s,
            W - PAD - 16,
            mid - 6,
            &format!("PID {}", p.pid),
            12,
            400,
            0,
            Align::Right,
            MUTED,
        );
    }
    if app.shown.is_empty() {
        put(dc, s, PAD + 8, LIST_TOP + 14, tr().no_processes, 15, 400, 0, Align::Left, MUTED);
    }
    // A slim scroll thumb, only when the list overflows.
    if app.shown.len() > ROWS_SHOWN {
        let track_h = LIST_BOTTOM - LIST_TOP - 4;
        let thumb_h = ((track_h as f32 * ROWS_SHOWN as f32 / app.shown.len() as f32) as i32).max(24);
        let max_scroll = (app.shown.len() - ROWS_SHOWN) as f32;
        let top = LIST_TOP + ((track_h - thumb_h) as f32 * app.scroll as f32 / max_scroll) as i32;
        let thumb = RECT {
            left: px(s, W - 15),
            top: px(s, top),
            right: px(s, W - 12),
            bottom: px(s, top + thumb_h),
        };
        round_fill(dc, &thumb, px(s, 2), blend(PANEL_EDGE, PINK, 0.45));
    }

    // The status: a tone dot and one line, no box around it.
    let dot = if app.busy { ORANGE } else { tone_color(&app.tone, MUTED) };
    disc(
        dc,
        px(s, PAD + 6),
        px(s, (STATUS_TOP + STATUS_BOTTOM) / 2),
        px(s, 4),
        dot,
    );
    put(
        dc,
        s,
        PAD + 22,
        STATUS_TOP + (STATUS_BOTTOM - STATUS_TOP - 13) / 2,
        &shorten(&app.status, 66),
        13,
        400,
        0,
        Align::Left,
        tone_color(&app.tone, SOFT),
    );

    // The big Inject button — sunset gradient and a neon halo.
    let enabled = app.injected.is_none();
    let label = if app.injected.is_some() {
        tr().injected_btn
    } else if app.busy {
        tr().injecting_btn
    } else {
        tr().inject_btn
    };
    let rect = RECT {
        left: px(s, PAD),
        top: px(s, INJBTN_Y),
        right: client.right - px(s, PAD),
        bottom: px(s, INJBTN_Y + INJBTN_H),
    };
    let fade = app.fades[FADE_INJECT];
    let pill = px(s, INJBTN_H / 2);
    if enabled {
        round_gradient(
            dc,
            &rect,
            pill,
            blend(PINK, WHITE, 0.14 * fade),
            blend(ORANGE, WHITE, 0.14 * fade),
        );
    } else {
        round_fill(dc, &rect, pill, BTN_IDLE);
    }
    put_px(
        dc,
        (rect.left + rect.right) / 2,
        px(s, INJBTN_Y + (INJBTN_H - 17) / 2),
        &caps(label),
        px(s, 17),
        BOLD,
        px(s, 3),
        Align::Center,
        if enabled { WHITE } else { MUTED },
    );
    put(
        dc,
        s,
        W / 2,
        INJBTN_Y + INJBTN_H + 14,
        tr().inject_hint,
        12,
        400,
        0,
        Align::Center,
        MUTED,
    );
}

/// The Installation page: how it works, what to do, the compatibility
/// note, the status, and the two action buttons.
unsafe fn draw_install_page(dc: HDC, client: &RECT, s: f32, app: &App) {
    let x = PAD;

    section(dc, s, client, HOW_TOP, tr().install_how_title);
    for (i, line) in tr().install_how.iter().enumerate() {
        put(dc, s, x, HOW_TOP + 32 + i as i32 * 19, line, 13, 400, 0, Align::Left, SOFT);
    }

    section(dc, s, client, DO_TOP, tr().install_do_title);
    for (i, line) in tr().install_steps.iter().enumerate() {
        put(dc, s, x, DO_TOP + 32 + i as i32 * 17, line, 13, 400, 0, Align::Left, SOFT);
    }

    // The compatibility note — the honest caveat about ports.
    for (i, line) in tr().install_note.iter().enumerate() {
        put(dc, s, PAD, NOTE_Y + i as i32 * 17, line, 13, 400, 0, Align::Left, ORANGE);
    }

    section(dc, s, client, ISTATUS_TOP, tr().install_status_title);
    match &app.dir {
        Some(dir) if installed_in(dir) => {
            let (state, colour) = if app.outdated {
                (tr().outdated_status, ORANGE)
            } else {
                (tr().installed_status, GREEN)
            };
            put(dc, s, x, ISTATUS_TOP + 28, state, 13, SEMI, 0, Align::Left, colour);
            put(
                dc,
                s,
                x,
                ISTATUS_TOP + 46,
                &shorten(&dir.to_string_lossy(), 68),
                13,
                400,
                0,
                Align::Left,
                WHITE,
            );
            if app.carriers.is_empty() {
                put(dc, s, x, ISTATUS_TOP + 62, tr().no_loaders, 12, 400, 0, Align::Left, ORANGE);
            } else {
                put(
                    dc,
                    s,
                    x,
                    ISTATUS_TOP + 62,
                    &shorten(&tr().loaders_fmt.replace("{c}", &app.carriers.join(", ")), 68),
                    12,
                    400,
                    0,
                    Align::Left,
                    GREEN,
                );
            }
        }
        Some(dir) => {
            put(dc, s, x, ISTATUS_TOP + 28, tr().missing_status, 13, SEMI, 0, Align::Left, ORANGE);
            put(
                dc,
                s,
                x,
                ISTATUS_TOP + 46,
                &shorten(&dir.to_string_lossy(), 68),
                13,
                400,
                0,
                Align::Left,
                MUTED,
            );
            put(dc, s, x, ISTATUS_TOP + 62, tr().place_again, 12, 400, 0, Align::Left, MUTED);
        }
        None => {
            put(dc, s, x, ISTATUS_TOP + 28, tr().install_not_installed, 13, 400, 0, Align::Left, MUTED);
        }
    }

    // ACTIONS
    // Over an older install the same button updates it in place.
    let label = if app.outdated { tr().update_install_btn } else { tr().install_btn };
    button(dc, s, INSTALL_X, IBTN_Y, INSTALL_W, IBTN_H, label, true, app.fades[FADE_INSTALL]);
    button(
        dc,
        s,
        UNINSTALL_X,
        IBTN_Y,
        UNINSTALL_W,
        IBTN_H,
        tr().uninstall_btn,
        false,
        app.fades[FADE_UNINSTALL],
    );
    if !app.install_status.is_empty() {
        put(
            dc,
            s,
            PAD,
            IBTN_Y + IBTN_H + 10,
            &shorten(&app.install_status, 74),
            12,
            400,
            0,
            Align::Left,
            tone_color(&app.install_tone, SOFT),
        );
    }
}

/// The language dropdown, open over the page: one row per language —
/// flag, name — the current one highlighted.
unsafe fn draw_dropdown(dc: HDC, s: f32, app: &App) {
    let rows = lang::COUNT as i32;
    // The cascade: the card grows into its full height while the rows
    // drop in one after another.
    let full = DROP_ROW * rows + DROP_PAD * 2;
    let grown = (full as f32 * app.drop_anim).round() as i32;
    let rect = RECT {
        left: px(s, LANG_X),
        top: px(s, DROP_TOP),
        right: px(s, LANG_X + DROP_W),
        bottom: px(s, DROP_TOP + grown.max(4)),
    };
    round_fill(dc, &rect, px(s, 10), POPUP);
    for (row, name) in lang::NAMES.iter().enumerate() {
        let offset = DROP_PAD + row as i32 * DROP_ROW;
        if offset + DROP_ROW > grown {
            break;
        }
        let lang = lang::at(row);
        let y = DROP_TOP + offset;
        let highlight = if lang::current() == lang {
            Some(ROW_SELECTED)
        } else if app.hover == Hover::Drop(row) {
            Some(blend(POPUP, WHITE, 0.10))
        } else {
            None
        };
        if let Some(color) = highlight {
            let hl = RECT {
                left: px(s, LANG_X + 4),
                top: px(s, y),
                right: px(s, LANG_X + DROP_W - 4),
                bottom: px(s, y + DROP_ROW),
            };
            round_fill(dc, &hl, px(s, 6), color);
        }
        draw_flag(dc, s, LANG_X + 14, y + 10, lang);
        put(dc, s, LANG_X + 42, y + (DROP_ROW - 14) / 2, name, 14, 400, 0, Align::Left, WHITE);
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

/// A tone's text color — `neutral` is the caller's resting shade.
fn tone_color(tone: &Tone, neutral: COLORREF) -> COLORREF {
    match tone {
        Tone::Ok => GREEN,
        Tone::Err => RED,
        Tone::Neutral => neutral,
    }
}

/// Uppercase for the spaced-caps labels — Turkish keeps its own case,
/// since a plain `to_uppercase` would turn the dotted i into a dotless one.
fn caps(value: &str) -> String {
    if matches!(lang::current(), Lang::Tr) {
        value.to_string()
    } else {
        value.to_uppercase()
    }
}

/// A flat rounded rectangle (radius in device pixels).
unsafe fn round_fill(dc: HDC, rect: &RECT, radius: i32, color: COLORREF) {
    let rgn = gdi::CreateRoundRectRgn(
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
        radius * 2,
        radius * 2,
    );
    let brush = CreateSolidBrush(color);
    gdi::FillRgn(dc, rgn, brush);
    DeleteObject(brush as HGDIOBJ);
    DeleteObject(rgn as HGDIOBJ);
}

/// A linear gradient laid down in thin strips — no msimg32 needed.
unsafe fn gradient(dc: HDC, rect: &RECT, from: COLORREF, to: COLORREF, vertical: bool) {
    let (start, end) = if vertical {
        (rect.top, rect.bottom)
    } else {
        (rect.left, rect.right)
    };
    let len = (end - start).max(1) as f32;
    let mut a = start;
    while a < end {
        let b = (a + 4).min(end);
        let t = ((a + b) as f32 / 2.0 - start as f32) / len;
        let strip = if vertical {
            RECT { left: rect.left, top: a, right: rect.right, bottom: b }
        } else {
            RECT { left: a, top: rect.top, right: b, bottom: rect.bottom }
        };
        fill(dc, &strip, blend(from, to, t));
        a = b;
    }
}

/// A horizontal gradient clipped to a rounded rectangle.
unsafe fn round_gradient(dc: HDC, rect: &RECT, radius: i32, from: COLORREF, to: COLORREF) {
    let rgn = gdi::CreateRoundRectRgn(
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
        radius * 2,
        radius * 2,
    );
    gdi::SelectClipRgn(dc, rgn);
    gradient(dc, rect, from, to, false);
    gdi::SelectClipRgn(dc, null_mut());
    DeleteObject(rgn as HGDIOBJ);
}

/// A section heading: a hairline across the page and a spaced pink title.
unsafe fn section(dc: HDC, s: f32, client: &RECT, top: i32, title: &str) {
    let y = px(s, top);
    let line = RECT { left: px(s, PAD), top: y, right: client.right - px(s, PAD), bottom: y + 1 };
    fill(dc, &line, PANEL_EDGE);
    put(dc, s, PAD, top + 12, &caps(title), 11, BOLD, 2, Align::Left, PINK);
}

unsafe fn fill(dc: HDC, rect: &RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, rect, brush);
    DeleteObject(brush as HGDIOBJ);
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

unsafe fn make_font(size: i32, weight: i32) -> HGDIOBJ {
    gdi::CreateFontW(
        size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        5,
        0,
        wide("Segoe UI").as_ptr(),
    ) as HGDIOBJ
}

/// Width in device pixels of a string at a size, weight and tracking.
unsafe fn measure(dc: HDC, value: &str, size: i32, weight: i32, track: i32) -> i32 {
    let font = make_font(size, weight);
    let old = SelectObject(dc, font);
    gdi::SetTextCharacterExtra(dc, track);
    let w = wide(value);
    let len = if w.last() == Some(&0) { w.len() - 1 } else { w.len() };
    let mut extent: windows_sys::Win32::Foundation::SIZE = std::mem::zeroed();
    gdi::GetTextExtentPoint32W(dc, w.as_ptr(), len as i32, &mut extent);
    gdi::SetTextCharacterExtra(dc, 0);
    SelectObject(dc, old);
    DeleteObject(font);
    extent.cx
}

/// Text at a device-pixel anchor: size and tracking in device pixels,
/// the anchor being the left edge, the center or the right edge.
#[allow(clippy::too_many_arguments)]
unsafe fn put_px(
    dc: HDC,
    x: i32,
    y: i32,
    value: &str,
    size: i32,
    weight: i32,
    track: i32,
    align: Align,
    color: COLORREF,
) {
    let font = make_font(size, weight);
    let old = SelectObject(dc, font);
    gdi::SetTextCharacterExtra(dc, track);
    let w = wide(value);
    let len = if w.last() == Some(&0) { w.len() - 1 } else { w.len() };
    let mut extent: windows_sys::Win32::Foundation::SIZE = std::mem::zeroed();
    gdi::GetTextExtentPoint32W(dc, w.as_ptr(), len as i32, &mut extent);
    // The tracking trails the last letter too — taken off so a centered
    // label is truly centered.
    let left = match align {
        Align::Left => x,
        Align::Center => x - (extent.cx - track) / 2,
        Align::Right => x - (extent.cx - track),
    };
    SetTextColor(dc, color);
    TextOutW(dc, left, y, w.as_ptr(), len as i32);
    gdi::SetTextCharacterExtra(dc, 0);
    SelectObject(dc, old);
    DeleteObject(font);
}

/// Text at a logical anchor — the everyday call.
#[allow(clippy::too_many_arguments)]
unsafe fn put(
    dc: HDC,
    s: f32,
    x: i32,
    y: i32,
    value: &str,
    size: i32,
    weight: i32,
    track: i32,
    align: Align,
    color: COLORREF,
) {
    put_px(dc, px(s, x), px(s, y), value, px(s, size), weight, px(s, track), align, color);
}

/// An action button — the Installation page's pair. `primary` takes the
/// sunset gradient; the other is a quiet outlined card.
#[allow(clippy::too_many_arguments)]
unsafe fn button(
    dc: HDC,
    s: f32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    primary: bool,
    fade: f32,
) {
    let rect = RECT {
        left: px(s, x),
        top: px(s, y),
        right: px(s, x + w),
        bottom: px(s, y + h),
    };
    let pill = px(s, h / 2);
    if primary {
        round_gradient(
            dc,
            &rect,
            pill,
            blend(PINK, WHITE, 0.14 * fade),
            blend(ORANGE, WHITE, 0.14 * fade),
        );
    } else {
        round_fill(dc, &rect, pill, blend(BTN_IDLE, WHITE, 0.08 * fade));
    }
    put(dc, s, x + w / 2, y + (h - 13) / 2, &caps(label), 13, BOLD, 2, Align::Center, WHITE);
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