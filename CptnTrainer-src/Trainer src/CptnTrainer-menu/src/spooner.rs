// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The Editor Mode — the menu side. It grew out of the port of
//! Kerosene's Spooner (0.12.0, Kyuhl's object creation): objects are
//! spawned by their names from the game's own lists, then moved, turned,
//! snapped, frozen, copied, undone and saved as scenes.
//!
//! Navigation as in Unity's scene view: the pointer is free, a held
//! right button turns it into the camera (look, ZQSD/WASD to fly), the
//! left button selects, drags the handles (move along an axis, turn
//! around a ring) and places. An object picked in the library is a ghost
//! at the pointer until it is placed. The camera-creation native
//! crashes this build, so the freecam is the invisible player flown
//! around.
//!
//! This module owns what the HUD shows and the files; the game thread
//! does every create and move inside the script threads.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::lang::tr;
use crate::overlay::Cmd;

pub(crate) mod data {
    include!("game/objects_data.inc");
}

/// Every key the editor reads; the game is kept from seeing them, and
/// the flight keys, while the editor is on.
pub const EDITOR_KEYS: &[u8] = &[
    0x08, 0x09, 0x0D, 0x21, 0x22, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2E, b'B', b'C', b'E', b'F',
    b'G', b'H', b'I', b'J', b'K', b'L', b'N', b'O', b'P', b'Q', b'R', b'T', b'U', b'V', b'W',
    b'X', 0x6B, 0x6D, 0x74, 0x75, 0x76,
];
/// The freecam's own keys, and the shifts and controls by side.
const FLIGHT_KEYS: &[u8] = &[
    b'W', b'A', b'S', b'D', b'Z', b'Q', 0x20, 0x10, 0x11, 0xA0, 0xA1, 0xA2, 0xA3,
];

/// The most objects the editor keeps standing.
pub const MAX_OBJECTS: usize = 300;

/// Whether a held key acts again and again.
pub fn repeats(vk: u8) -> bool {
    matches!(vk, 0x21 | 0x22 | 0x25..=0x28 | b'E' | b'F' | b'I' | b'J' | b'K' | b'L' | b'Q' | b'R')
}

static EDITOR_ON: AtomicBool = AtomicBool::new(false);
/// The menu is to close: the editor was just entered from it.
static CLOSE_MENU: AtomicBool = AtomicBool::new(false);
/// Set when the menu's row changed its label.
pub static DIRTY: AtomicBool = AtomicBool::new(false);

pub fn editor_on() -> bool {
    EDITOR_ON.load(Ordering::Relaxed)
}

pub fn set_editor(on: bool) {
    // Entering the editor leaves the pointer free, as in Unity.
    crate::knobs::set_editor_cursor(on);
    if EDITOR_ON.swap(on, Ordering::Relaxed) != on {
        DIRTY.store(true, Ordering::Relaxed);
    }
}

/// Once, after the menu's row entered the editor.
pub fn take_close_menu() -> bool {
    CLOSE_MENU.swap(false, Ordering::Relaxed)
}

/// The menu's one row: enter or leave the editor.
pub fn toggle_from_menu() -> String {
    set_editor(!editor_on());
    if editor_on() {
        CLOSE_MENU.store(true, Ordering::Relaxed);
        tr("Editor on. H shows every control.").into()
    } else {
        tr("Editor off.").into()
    }
}

/// Whether the game must not see `vk`: the editor owns it.
pub fn editor_blocks(vk: i32) -> bool {
    editor_on()
        && u8::try_from(vk).is_ok_and(|v| EDITOR_KEYS.contains(&v) || FLIGHT_KEYS.contains(&v))
}

/// The move and turn steps: name, metres, degrees.
pub const STEPS: [(&str, f32, f32); 4] =
    [("Fine", 0.02, 1.0), ("Normal", 0.1, 5.0), ("Coarse", 0.5, 15.0), ("Huge", 2.0, 45.0)];
/// The turn axes, in the order of a rotation's three values.
pub const AXES: [&str; 3] = ["Pitch", "Roll", "Yaw"];
/// Scene files.
pub const SLOTS: usize = 5;

static STEP: AtomicUsize = AtomicUsize::new(1);
static AXIS: AtomicUsize = AtomicUsize::new(2);
static SLOT: AtomicUsize = AtomicUsize::new(0);
static HELP: AtomicBool = AtomicBool::new(false);

pub fn step() -> (f32, f32) {
    let s = STEPS[STEP.load(Ordering::Relaxed) % STEPS.len()];
    (s.1, s.2)
}

pub fn cycle_step() {
    let next = (STEP.load(Ordering::Relaxed) + 1) % STEPS.len();
    STEP.store(next, Ordering::Relaxed);
    note(format!("{}: {}", tr("Step"), tr(STEPS[next].0)));
}

/// The axis Q and E turn: 0 pitch, 1 roll, 2 yaw.
pub fn axis() -> usize {
    AXIS.load(Ordering::Relaxed) % 3
}

pub fn cycle_axis() {
    let next = (axis() + 1) % 3;
    AXIS.store(next, Ordering::Relaxed);
    note(format!("{}: {}", tr("Turn axis"), tr(AXES[next])));
}

pub fn slot() -> usize {
    SLOT.load(Ordering::Relaxed) % SLOTS
}

pub fn cycle_slot() {
    let next = (slot() + 1) % SLOTS;
    SLOT.store(next, Ordering::Relaxed);
    let used = read_scene(next).map(|r| r.len()).unwrap_or(0);
    note(format!("{} {} — {used} {}", tr("Scene slot"), next + 1, tr("objects saved")));
}

pub fn toggle_help() {
    HELP.fetch_xor(true, Ordering::Relaxed);
}

/// The tools: the hand (select only), move and rotate.
pub const TOOLS: [&str; 3] = ["Hand", "Move", "Rotate"];
static TOOL: AtomicUsize = AtomicUsize::new(1);
/// Whether the move handles follow the object's own axes.
static LOCAL: AtomicBool = AtomicBool::new(false);

pub fn tool() -> usize {
    TOOL.load(Ordering::Relaxed) % TOOLS.len()
}

pub fn set_tool(n: usize) {
    let n = n % TOOLS.len();
    if TOOL.swap(n, Ordering::Relaxed) != n {
        note(format!("{}: {}", tr("Tool"), tr(TOOLS[n])));
    }
}

/// Whether the move handles use the object's own axes (else the world's).
pub fn local_axes() -> bool {
    LOCAL.load(Ordering::Relaxed)
}

pub fn toggle_local() {
    let now = !LOCAL.fetch_xor(true, Ordering::Relaxed);
    note(format!("{}: {}", tr("Handles"), tr(if now { "Object" } else { "World" })));
}

/// The selected object, as the HUD shows it.
#[derive(Clone, Copy, Debug)]
pub struct Selected {
    pub number: usize,
    pub key: u64,
    pub pos: [f32; 3],
    /// Pitch, roll, yaw in degrees.
    pub rot: [f32; 3],
    pub frozen: bool,
    pub collision: bool,
}

/// The handles of the selection on the picture, in picture fractions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gizmo {
    pub origin: [f32; 2],
    /// Move: the ends of the three axes.
    pub arrows: Vec<[f32; 2]>,
    /// Rotate: one ring of points per axis; NaN where it is behind.
    pub rings: Vec<Vec<[f32; 2]>>,
    /// The handle under the pointer or being dragged: 0-2 an axis or a
    /// ring, 3 the centre.
    pub hot: Option<usize>,
    pub dragging: bool,
}

/// What the game side tells the HUD each tick.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub count: usize,
    pub selected: Option<Selected>,
    pub held: bool,
    pub gizmo: Option<Gizmo>,
    /// The model being placed, and whether its preview is in the world.
    pub ghost: Option<u64>,
    pub ghost_ready: bool,
    /// The right button is down: the pointer is the camera.
    pub looking: bool,
    /// The pointer has moved lately: else the crosshair aims.
    pub mouse_active: bool,
    /// The fly speed, as a factor.
    pub speed: f32,
}

/// The pages before the game's categories.
const FAVOURITES: usize = 0;
const RECENT: usize = 1;
const FIXED_PAGES: usize = 2;
const RECENT_MAX: usize = 30;

/// The editor's HUD state.
struct Editor {
    page: usize,
    row: usize,
    favourites: Option<Vec<u64>>,
    recent: Vec<u64>,
    view: View,
    status: Option<(Instant, String)>,
}

static EDITOR: Mutex<Editor> = Mutex::new(Editor {
    page: FIXED_PAGES,
    row: 0,
    favourites: None,
    recent: Vec::new(),
    view: View {
        count: 0,
        selected: None,
        held: false,
        gizmo: None,
        ghost: None,
        ghost_ready: false,
        looking: false,
        mouse_active: false,
        speed: 1.0,
    },
    status: None,
});

fn editor() -> std::sync::MutexGuard<'static, Editor> {
    EDITOR.lock().unwrap_or_else(|e| e.into_inner())
}

fn folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("victory").join("CptnTrainer"))
}

pub fn name_of(key: u64) -> &'static str {
    data::OBJECT_CATEGORIES
        .iter()
        .flat_map(|(_, o)| o.iter())
        .find(|(k, _)| *k == key)
        .map_or("?", |(_, name)| name)
}

fn category_of(key: u64) -> &'static str {
    data::OBJECT_CATEGORIES
        .iter()
        .find(|(_, o)| o.iter().any(|(k, _)| *k == key))
        .map_or("", |(c, _)| c)
}

fn favourites(e: &mut Editor) -> &mut Vec<u64> {
    e.favourites.get_or_insert_with(|| {
        folder()
            .and_then(|d| std::fs::read_to_string(d.join("CptnTrainer-SpoonerFav.txt")).ok())
            .map(|t| t.lines().filter_map(|l| u64::from_str_radix(l.trim(), 16).ok()).collect())
            .unwrap_or_default()
    })
}

fn page_count() -> usize {
    data::OBJECT_CATEGORIES.len() + FIXED_PAGES
}

fn page_name(page: usize) -> &'static str {
    match page {
        FAVOURITES => "Favourites",
        RECENT => "Recent",
        _ => data::OBJECT_CATEGORIES.get(page - FIXED_PAGES).map_or("?", |(c, _)| c),
    }
}

/// How many objects the page shown holds.
fn page_len(e: &mut Editor) -> usize {
    match e.page {
        FAVOURITES => favourites(e).len(),
        RECENT => e.recent.len(),
        p => data::OBJECT_CATEGORIES.get(p - FIXED_PAGES).map_or(0, |(_, o)| o.len()),
    }
}

fn page_key(e: &mut Editor, row: usize) -> Option<u64> {
    match e.page {
        FAVOURITES => favourites(e).get(row).copied(),
        RECENT => e.recent.get(row).copied(),
        p => data::OBJECT_CATEGORIES
            .get(p - FIXED_PAGES)
            .and_then(|(_, o)| o.get(row))
            .map(|(k, _)| *k),
    }
}

pub fn current_key() -> Option<u64> {
    let mut e = editor();
    let row = e.row;
    page_key(&mut e, row)
}

/// `key` was just placed: it leads the recent page.
pub fn remember(key: u64) {
    let mut e = editor();
    // The page being read does not reshuffle under the cursor.
    if e.page == RECENT {
        return;
    }
    e.recent.retain(|&k| k != key);
    e.recent.insert(0, key);
    e.recent.truncate(RECENT_MAX);
}

pub fn step_object(by: isize) {
    let mut e = editor();
    let len = page_len(&mut e);
    if len > 0 {
        e.row = (e.row as isize + by).rem_euclid(len as isize) as usize;
    }
}

pub fn step_category(by: isize) {
    let mut e = editor();
    e.page = (e.page as isize + by).rem_euclid(page_count() as isize) as usize;
    e.row = 0;
}

pub fn show_favourites() {
    let mut e = editor();
    e.page = FAVOURITES;
    e.row = 0;
}

pub fn toggle_favourite() {
    let Some(key) = current_key() else { return };
    let mut e = editor();
    let list = favourites(&mut e);
    let added = match list.iter().position(|&k| k == key) {
        Some(i) => {
            list.remove(i);
            false
        }
        None => {
            list.push(key);
            true
        }
    };
    let text: String = list.iter().map(|k| format!("{k:x}\n")).collect();
    if let Some(d) = folder() {
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join("CptnTrainer-SpoonerFav.txt"), text);
    }
    let len = page_len(&mut e);
    e.row = e.row.min(len.saturating_sub(1));
    let line = if added { "Added to favourites." } else { "Removed from favourites." };
    e.status = Some((Instant::now(), tr(line).to_owned()));
}

/// A message of the HUD's, in the menu's language.
pub fn status(text: &'static str) {
    note(tr(text).to_owned());
}

/// A message already worded.
pub fn note(text: String) {
    editor().status = Some((Instant::now(), text));
}

pub fn publish_view(view: View) {
    editor().view = view;
}

/// The model being placed, if any.
pub fn ghost_key() -> Option<u64> {
    editor().view.ghost
}

/// One object of a scene: model, place, pitch/roll/yaw in radians,
/// frozen, solid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneRow {
    pub key: u64,
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub frozen: bool,
    pub collision: bool,
}

/// `key x y z yaw frozen pitch roll collision` — the first six as the
/// earlier builds wrote them, so their scenes still load.
fn scene_text(rows: &[SceneRow]) -> String {
    rows.iter()
        .map(|r| {
            format!(
                "{:x} {} {} {} {} {} {} {} {}\n",
                r.key,
                r.pos[0],
                r.pos[1],
                r.pos[2],
                r.rot[2],
                u8::from(r.frozen),
                r.rot[0],
                r.rot[1],
                u8::from(r.collision)
            )
        })
        .collect()
}

/// The rows of a scene file; a damaged line is skipped.
fn parse_scene(text: &str) -> Vec<SceneRow> {
    text.lines()
        .filter_map(|line| {
            let mut w = line.split_whitespace();
            let key = u64::from_str_radix(w.next()?, 16).ok()?;
            let numbers: Vec<f32> = w
                .map(|v| v.parse::<f32>().ok().filter(|v| v.is_finite()))
                .collect::<Option<_>>()?;
            let [x, y, z, yaw, frozen, rest @ ..] = numbers.as_slice() else {
                return None;
            };
            let (pitch, roll, collision) = match rest {
                [p, r, c, ..] => (*p, *r, *c != 0.0),
                _ => (0.0, 0.0, true),
            };
            Some(SceneRow {
                key,
                pos: [*x, *y, *z],
                rot: [pitch, roll, *yaw],
                frozen: *frozen != 0.0,
                collision,
            })
        })
        .collect()
}

/// The first slot keeps the earlier builds' file name.
fn scene_file(slot: usize) -> Option<PathBuf> {
    let name = match slot {
        0 => "CptnTrainer-SpoonerScene.txt".to_owned(),
        n => format!("CptnTrainer-SpoonerScene{}.txt", n + 1),
    };
    Some(folder()?.join(name))
}

pub fn write_scene(slot: usize, rows: &[SceneRow]) -> std::io::Result<()> {
    let file = scene_file(slot).ok_or(std::io::ErrorKind::NotFound)?;
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(file, scene_text(rows))
}

pub fn read_scene(slot: usize) -> std::io::Result<Vec<SceneRow>> {
    let file = scene_file(slot).ok_or(std::io::ErrorKind::NotFound)?;
    Ok(parse_scene(&std::fs::read_to_string(file)?))
}

// ---- the HUD's layout, on a picture 1080 lines tall ----

const TOP: f32 = 132.0;
const CAT_X: f32 = 24.0;
const CAT_W: f32 = 236.0;
const CAT_ROW: f32 = 28.0;
const LIST_X: f32 = 268.0;
const LIST_W: f32 = 380.0;
const LIST_ROW: f32 = 31.0;
const ROWS: usize = 19;
/// The panels' heading, above the first row.
const HEAD: f32 = 46.0;
const PANEL_H: f32 = HEAD + ROWS as f32 * LIST_ROW + 8.0;
const INSPECT_W: f32 = 372.0;
const INSPECT_H: f32 = 392.0;
const BAR_Y: f32 = 974.0;

/// The first row drawn of a list `len` long showing `rows`.
fn first_row(row: usize, len: usize, rows: usize) -> usize {
    row.saturating_sub(rows / 2).min(len.saturating_sub(rows))
}

/// The tool bar, top of the picture.
const TB_X: f32 = 668.0;
const TB_Y: f32 = 30.0;
const TB_W: f32 = 404.0;
const TB_H: f32 = 92.0;
const TB_BTN_W: f32 = 88.0;

/// The button of the tool bar at (`x`, `y`): 0-2 the tools, 3 the
/// handles' space.
fn toolbar_hit(x: f32, y: f32) -> Option<usize> {
    if x < TB_X || x >= TB_X + TB_W || y < TB_Y || y >= TB_Y + TB_H {
        return None;
    }
    let i = ((x - TB_X - 12.0) / (TB_BTN_W + 6.0)).floor();
    (i >= 0.0 && i < 4.0).then_some(i as usize)
}

/// Where a click of the free pointer fell.
#[derive(Debug, PartialEq, Eq)]
pub enum Click {
    /// Handled here, or on a panel with nothing to do.
    Panel,
    /// A row of the list: its model is to be placed.
    Pick,
    /// Outside every panel: the world's.
    World,
}

/// Whether (`x`, `y`) is over the object list.
pub fn over_list(x: f32, y: f32) -> bool {
    y >= TOP && y < TOP + PANEL_H && x >= LIST_X && x < LIST_X + LIST_W
}

/// Whether (`x`, `y`) is on the world itself, under no panel.
pub fn in_world(x: f32, y: f32, wide: f32) -> bool {
    if toolbar_hit(x, y).is_some() || over_list(x, y) {
        return false;
    }
    let categories = y >= TOP && y < TOP + PANEL_H && x >= CAT_X && x < CAT_X + CAT_W;
    let inspector = x >= wide - INSPECT_W - 24.0 && y >= TOP && y < TOP + INSPECT_H;
    let header = y < TOP && x < TB_X + TB_W;
    let low = if ghost_key().is_some() { 134.0 } else { 48.0 };
    !(categories || inspector || header || y >= BAR_Y - low)
}

/// A left click at (`x`, `y`) on the HUD, `wide` across.
pub fn click(x: f32, y: f32, wide: f32) -> Click {
    if let Some(button) = toolbar_hit(x, y) {
        if button < TOOLS.len() {
            set_tool(button);
        } else {
            toggle_local();
        }
        return Click::Panel;
    }
    if y >= TOP && y < TOP + PANEL_H {
        let line = y - TOP - HEAD;
        if x >= CAT_X && x < CAT_X + CAT_W {
            let i = (line.max(0.0) / CAT_ROW) as usize;
            if line >= 0.0 && i < page_count() {
                let mut e = editor();
                e.page = i;
                e.row = 0;
            }
            return Click::Panel;
        }
        if x >= LIST_X && x < LIST_X + LIST_W {
            let shown = (line.max(0.0) / LIST_ROW) as usize;
            let mut e = editor();
            let len = page_len(&mut e);
            let i = first_row(e.row, len, ROWS) + shown;
            if line >= 0.0 && shown < ROWS && i < len {
                e.row = i;
                return Click::Pick;
            }
            return Click::Panel;
        }
    }
    let inspector = x >= wide - INSPECT_W - 24.0 && y >= TOP && y < TOP + INSPECT_H;
    let header = y < TOP && x < TB_X + TB_W;
    // The banner of what is being placed is no click for the world.
    let low = if ghost_key().is_some() { 134.0 } else { 48.0 };
    if inspector || header || y >= BAR_Y - low {
        Click::Panel
    } else {
        Click::World
    }
}

// The Vice City palette: night glass, hot pink to sunset orange, teal.
const GLASS: [u8; 4] = [14, 10, 30, 218];
const GLASS_SOFT: [u8; 4] = [70, 56, 104, 180];
const PINK: [u8; 4] = [255, 62, 150, 255];
const ORANGE: [u8; 4] = [255, 150, 82, 255];
const TEAL: [u8; 4] = [64, 224, 208, 255];
const WHITE: [u8; 4] = [248, 246, 255, 255];
const SOFT: [u8; 4] = [178, 166, 208, 255];
const ROW_LIT: [u8; 4] = [255, 62, 150, 70];
const AXIS_COLOURS: [[u8; 4]; 3] = [[255, 82, 82, 255], [96, 230, 120, 255], [86, 160, 255, 255]];

struct Draw<'a>(&'a mut Vec<Cmd>);

impl Draw<'_> {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, colour: [u8; 4]) {
        self.0.push(Cmd::Rect { x, y, w, h, colour });
    }
    fn round(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, colour: [u8; 4]) {
        self.0.push(Cmd::RoundRect { x, y, w, h, radius, colour });
    }
    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.round(x, y, w, h, 12.0, GLASS);
        self.sunset(x + 12.0, y, w - 24.0, 3.0);
    }
    /// A pink-to-orange rule, the style's signature.
    fn sunset(&mut self, x: f32, y: f32, w: f32, h: f32) {
        const PARTS: usize = 16;
        let part = w / PARTS as f32;
        for i in 0..PARTS {
            let t = i as f32 / (PARTS - 1) as f32;
            let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t) as u8;
            let c = [mix(PINK[0], ORANGE[0]), mix(PINK[1], ORANGE[1]), mix(PINK[2], ORANGE[2]), 255];
            self.rect(x + part * i as f32, y, part + 0.5, h, c);
        }
    }
    fn text(&mut self, x: f32, y: f32, size: f32, colour: [u8; 4], text: impl Into<String>) {
        self.0.push(Cmd::Text { x, y, text: text.into(), size, colour });
    }
    /// A key cap and what it does; the width it took.
    fn chip(&mut self, x: f32, y: f32, key: &'static str, label: &'static str) -> f32 {
        let (key, label) = (tr(key), tr(label));
        let cap = 14.0 + key.chars().count() as f32 * 9.0;
        self.round(x, y, cap, 24.0, 5.0, [255, 255, 255, 36]);
        self.text(x + 7.0, y + 4.0, 15.0, TEAL, key);
        self.text(x + cap + 7.0, y + 4.0, 15.0, WHITE, label);
        cap + 7.0 + label.chars().count() as f32 * 7.4 + 20.0
    }
    /// A named switch of the inspector.
    fn flag(&mut self, x: f32, y: f32, label: &'static str, on: bool) {
        self.text(x, y, 16.0, SOFT, tr(label));
        let back = if on { [64, 224, 208, 90] } else { GLASS_SOFT };
        self.round(x + 122.0, y - 1.0, 54.0, 21.0, 10.0, back);
        self.text(x + 136.0, y + 1.0, 15.0, if on { TEAL } else { SOFT }, if on { "ON" } else { "OFF" });
    }
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        text.chars().take(max - 1).chain(['…']).collect()
    }
}

/// A colour a shade brighter, for what the pointer is on.
fn bright(c: [u8; 4]) -> [u8; 4] {
    let up = |v: u8| v.saturating_add(((255 - u16::from(v)) * 6 / 10) as u8);
    [up(c[0]), up(c[1]), up(c[2]), 255]
}

/// The editor's HUD on a picture 1080 lines tall and `wide` across.
pub fn hud(cmds: &mut Vec<Cmd>, wide: f32) {
    let zqsd = crate::knobs::zqsd();
    let step_name = STEPS[STEP.load(Ordering::Relaxed) % STEPS.len()].0;
    let tool_now = tool();
    let mut e = editor();
    let mut d = Draw(cmds);

    // The title block.
    d.panel(CAT_X, 30.0, LIST_X + LIST_W - CAT_X, 92.0);
    d.text(CAT_X + 18.0, 42.0, 34.0, WHITE, tr("EDITOR MODE"));
    d.text(CAT_X + 20.0, 88.0, 17.0, PINK, format!("{} / {MAX_OBJECTS} {}", e.view.count, tr("objects")));
    d.text(CAT_X + 230.0, 88.0, 17.0, SOFT, format!("{} {}", tr("Scene slot"), slot() + 1));
    d.text(CAT_X + 400.0, 88.0, 17.0, TEAL, format!("{}: {}", tr("Step"), tr(step_name)));

    // The tools.
    d.panel(TB_X, TB_Y, TB_W, TB_H);
    let keys: [&str; 3] = if zqsd { ["A", "Z", "E"] } else { ["Q", "W", "E"] };
    for i in 0..4 {
        let x = TB_X + 12.0 + i as f32 * (TB_BTN_W + 6.0);
        let lit = i < TOOLS.len() && i == tool_now;
        d.round(x, TB_Y + 14.0, TB_BTN_W, 64.0, 8.0, if lit { ROW_LIT } else { GLASS_SOFT });
        if lit {
            d.rect(x + 8.0, TB_Y + 76.0, TB_BTN_W - 16.0, 3.0, PINK);
        }
        let (label, cap) = if i < TOOLS.len() {
            (tr(TOOLS[i]), keys[i])
        } else {
            (tr(if local_axes() { "Object" } else { "World" }), "V")
        };
        d.text(x + 10.0, TB_Y + 24.0, 17.0, if lit { WHITE } else { SOFT }, label);
        d.round(x + 10.0, TB_Y + 50.0, 22.0, 20.0, 4.0, [255, 255, 255, 36]);
        d.text(x + 15.0, TB_Y + 53.0, 14.0, TEAL, cap);
        if i == 3 {
            d.text(x + 38.0, TB_Y + 53.0, 14.0, SOFT, tr("Handles"));
        }
    }

    // The categories.
    d.panel(CAT_X, TOP, CAT_W, PANEL_H);
    d.text(CAT_X + 14.0, TOP + 16.0, 17.0, SOFT, tr("CATEGORIES"));
    for page in 0..page_count() {
        let y = TOP + HEAD + page as f32 * CAT_ROW;
        if y + CAT_ROW > TOP + PANEL_H {
            break;
        }
        let lit = page == e.page;
        if lit {
            d.rect(CAT_X + 6.0, y, CAT_W - 12.0, CAT_ROW - 2.0, ROW_LIT);
            d.rect(CAT_X + 6.0, y, 4.0, CAT_ROW - 2.0, PINK);
        }
        let colour = if lit {
            WHITE
        } else if page < FIXED_PAGES {
            ORANGE
        } else {
            SOFT
        };
        d.text(CAT_X + 18.0, y + 5.0, 15.0, colour, clip(tr(page_name(page)), 27));
    }

    // The objects of the category.
    let len = page_len(&mut e);
    d.panel(LIST_X, TOP, LIST_W, PANEL_H);
    let shown_row = if len == 0 { 0 } else { e.row + 1 };
    d.text(LIST_X + 14.0, TOP + 16.0, 17.0, WHITE, clip(tr(page_name(e.page)), 26).to_uppercase());
    d.text(LIST_X + LIST_W - 90.0, TOP + 16.0, 16.0, SOFT, format!("{shown_row} / {len}"));
    let favs = favourites(&mut e).clone();
    let first = first_row(e.row, len, ROWS);
    let placing = e.view.ghost;
    for (line, i) in (first..len.min(first + ROWS)).enumerate() {
        let y = TOP + HEAD + line as f32 * LIST_ROW;
        let lit = i == e.row;
        if lit {
            d.rect(LIST_X + 6.0, y, LIST_W - 12.0, LIST_ROW - 2.0, ROW_LIT);
            d.rect(LIST_X + 6.0, y, 4.0, LIST_ROW - 2.0, PINK);
        }
        let Some(key) = page_key(&mut e, i) else { continue };
        if placing == Some(key) {
            d.rect(LIST_X + 6.0, y, 4.0, LIST_ROW - 2.0, TEAL);
            d.text(LIST_X + LIST_W - 112.0, y + 8.0, 14.0, TEAL, tr("PLACING"));
        }
        if favs.contains(&key) {
            d.round(LIST_X + LIST_W - 28.0, y + 10.0, 9.0, 9.0, 4.5, ORANGE);
        }
        d.text(LIST_X + 18.0, y + 6.0, 16.0, if lit { WHITE } else { SOFT }, clip(name_of(key), 34));
    }
    if len == 0 {
        let why = match e.page {
            FAVOURITES => tr("No favourite yet: B adds one."),
            _ => tr("Nothing placed yet."),
        };
        d.text(LIST_X + 18.0, TOP + HEAD + 6.0, 16.0, SOFT, why);
    }

    // The inspector.
    let x = wide - INSPECT_W - 24.0;
    d.panel(x, TOP, INSPECT_W, INSPECT_H);
    d.text(x + 16.0, TOP + 16.0, 17.0, SOFT, tr("SELECTION"));
    match e.view.selected {
        Some(s) => {
            d.text(x + 16.0, TOP + 46.0, 20.0, WHITE, clip(name_of(s.key), 30));
            let what = format!("#{}  ·  {}", s.number, clip(tr(category_of(s.key)), 30));
            d.text(x + 16.0, TOP + 76.0, 15.0, PINK, what);
            if e.view.held {
                d.text(x + INSPECT_W - 76.0, TOP + 16.0, 17.0, ORANGE, tr("HELD"));
            }
            for (i, label) in ["X", "Y", "Z"].into_iter().enumerate() {
                let y = TOP + 110.0 + i as f32 * 28.0;
                d.text(x + 18.0, y, 17.0, AXIS_COLOURS[i], label);
                d.text(x + 44.0, y, 17.0, WHITE, format!("{:.2}", s.pos[i]));
            }
            // Yaw first: the one that is turned most.
            for (line, i) in [2usize, 0, 1].into_iter().enumerate() {
                let y = TOP + 110.0 + line as f32 * 28.0;
                let active = i == axis();
                if active {
                    d.rect(x + 192.0, y - 4.0, 164.0, 26.0, ROW_LIT);
                }
                d.text(x + 202.0, y, 17.0, if active { PINK } else { SOFT }, tr(AXES[i]));
                d.text(x + 276.0, y, 17.0, WHITE, format!("{:.0}°", s.rot[i]));
            }
            d.flag(x + 18.0, TOP + 208.0, "Frozen", s.frozen);
            d.flag(x + 18.0, TOP + 236.0, "Collision", s.collision);
        }
        None => {
            d.text(x + 16.0, TOP + 46.0, 17.0, SOFT, tr("Nothing selected."));
            d.text(x + 16.0, TOP + 76.0, 15.0, SOFT, tr("Click one of your objects."));
        }
    }
    // The keys that act on the selection.
    let actions: [(&str, &str); 6] = [
        ("G", "Grab / drop"),
        ("C", "Duplicate"),
        ("N", "To ground"),
        ("F", "Focus"),
        ("Del", "Delete"),
        ("U", "Undo"),
    ];
    for (i, (key, label)) in actions.into_iter().enumerate() {
        let cx = x + 16.0 + (i % 2) as f32 * 180.0;
        let cy = TOP + 276.0 + (i / 2) as f32 * 34.0;
        d.chip(cx, cy, key, label);
    }

    // The handles on the selection.
    if let Some(g) = &e.view.gizmo {
        let px = |p: [f32; 2]| (p[0] * wide, p[1] * 1080.0);
        let (ox, oy) = px(g.origin);
        let hot = |i: usize| g.hot == Some(i);
        match tool_now {
            1 => {
                for (i, end) in g.arrows.iter().enumerate() {
                    let (ex, ey) = px(*end);
                    let colour = if hot(i) { bright(AXIS_COLOURS[i]) } else { AXIS_COLOURS[i] };
                    let width = if hot(i) { 6.0 } else { 3.5 };
                    d.0.push(Cmd::Line { x1: ox, y1: oy, x2: ex, y2: ey, width, colour });
                    let tip = if hot(i) { 8.0 } else { 6.0 };
                    d.rect(ex - tip, ey - tip, tip * 2.0, tip * 2.0, colour);
                }
            }
            2 => {
                for (i, ring) in g.rings.iter().enumerate() {
                    let colour = if hot(i) { bright(AXIS_COLOURS[i]) } else { AXIS_COLOURS[i] };
                    let width = if hot(i) { 5.0 } else { 3.0 };
                    for pair in ring.windows(2) {
                        if pair[0][0].is_nan() || pair[1][0].is_nan() {
                            continue;
                        }
                        let (x1, y1) = px(pair[0]);
                        let (x2, y2) = px(pair[1]);
                        d.0.push(Cmd::Line { x1, y1, x2, y2, width, colour });
                    }
                }
            }
            _ => {}
        }
        let colour = if g.dragging || e.view.held {
            ORANGE
        } else if hot(3) {
            WHITE
        } else {
            PINK
        };
        d.0.push(Cmd::Circle { x: ox, y: oy, radius: if hot(3) { 15.0 } else { 11.0 }, width: 2.5, colour });
    }

    // The crosshair: only where the camera aims, not under a free pointer.
    if e.view.looking || !e.view.mouse_active {
        let (cx, cy) = (wide / 2.0, 540.0);
        d.0.push(Cmd::Circle { x: cx, y: cy, radius: 9.0, width: 1.5, colour: WHITE });
        d.rect(cx - 1.5, cy - 1.5, 3.0, 3.0, PINK);
    }
    if e.view.looking {
        let text = format!("{} x{:.1}", tr("Fly speed"), e.view.speed);
        d.panel(wide / 2.0 - 120.0, 30.0, 240.0, 40.0);
        d.text(wide / 2.0 - 100.0, 40.0, 18.0, TEAL, text);
    }

    // The context bar.
    let bar_w = (wide - 48.0).min(1500.0);
    let bx = (wide - bar_w) / 2.0;
    d.panel(bx, BAR_Y, bar_w, 84.0);
    let fly = if zqsd { "ZQSD" } else { "WASD" };
    let tools_keys = if zqsd { "A Z E" } else { "Q W E" };
    let first: [(&str, &str); 7] = if e.view.held {
        [
            ("Click / Enter", "Put down"),
            ("R / F", "Raise / lower"),
            (fly, "Fly"),
            ("Right mouse", "Look"),
            ("P", "Step"),
            ("U", "Undo"),
            ("H", "All controls"),
        ]
    } else if e.view.ghost.is_some() {
        [
            ("Click", "Place"),
            ("Shift + click", "Place several"),
            ("Wheel / R", "Turn"),
            ("Right click", "Cancel"),
            ("Right mouse", "Look"),
            (fly, "Fly"),
            ("H", "All controls"),
        ]
    } else {
        [
            ("Right mouse", "Look and fly"),
            (fly, "Fly"),
            ("Click", "Select / pick"),
            (tools_keys, "Tools"),
            ("F", "Focus"),
            ("V", "Handles"),
            ("H", "All controls"),
        ]
    };
    let second: [(&str, &str); 7] = [
        ("Wheel", "Dolly"),
        ("Ctrl", "Snap"),
        ("P", "Step"),
        ("C", "Duplicate"),
        ("Del", "Delete"),
        ("F6 / F7", "Save / load"),
        ("Backspace", "Quit"),
    ];
    for (row, chips) in [first, second].into_iter().enumerate() {
        let mut x = bx + 18.0;
        for (key, label) in chips {
            x += d.chip(x, BAR_Y + 14.0 + row as f32 * 34.0, key, label);
        }
    }

    if let Some(key) = e.view.ghost {
        let w = 780.0;
        let gx = (wide - w) / 2.0;
        d.panel(gx, BAR_Y - 130.0, w, 76.0);
        d.text(gx + 20.0, BAR_Y - 120.0, 16.0, TEAL, tr("PLACING"));
        let name = if e.view.ghost_ready {
            clip(name_of(key), 48)
        } else {
            format!("{}  ({})", clip(name_of(key), 38), tr("loading"))
        };
        d.text(gx + 20.0, BAR_Y - 98.0, 22.0, WHITE, name);
        d.text(
            gx + 20.0,
            BAR_Y - 70.0,
            15.0,
            SOFT,
            tr("Click in the world to place it. Another object in the list replaces it."),
        );
    }
    if let Some((at, note)) = &e.status
        && at.elapsed() < Duration::from_secs(4)
    {
        let w = (note.chars().count() as f32 * 9.0 + 48.0).min(bar_w);
        d.panel((wide - w) / 2.0, BAR_Y - 48.0, w, 38.0);
        d.text((wide - w) / 2.0 + 24.0, BAR_Y - 39.0, 18.0, WHITE, note.clone());
    }

    if HELP.load(Ordering::Relaxed) {
        help(&mut d, wide, zqsd);
    }
}

/// Every control, over the whole picture.
fn help(d: &mut Draw, wide: f32, zqsd: bool) {
    let (w, h) = (1100.0, 860.0);
    let (x, y) = ((wide - w) / 2.0, 100.0);
    d.rect(0.0, 0.0, wide, 1080.0, [6, 4, 16, 150]);
    d.panel(x, y, w, h);
    d.text(x + 30.0, y + 24.0, 28.0, WHITE, tr("CONTROLS"));
    d.text(x + w - 190.0, y + 32.0, 16.0, SOFT, tr("H closes this"));
    let fly = if zqsd { "ZQSD" } else { "WASD" };
    let tools_keys = if zqsd { "A Z E" } else { "Q W E" };
    let down_up = if zqsd { "A / E" } else { "Q / E" };
    let keyboard: [(&str, &str); 24] = [
        ("Right mouse", "Hold: look around and fly"),
        (fly, "Fly (Shift: faster)"),
        (down_up, "Down / up while flying"),
        ("+ / - numpad", "Fly speed"),
        ("Wheel", "Dolly (turns the object being placed)"),
        ("Click", "Select, place, drag the handles"),
        ("Shift + click", "Place several"),
        ("Right click", "Cancel the object being placed"),
        (tools_keys, "Hand / move / rotate"),
        ("V", "Handles: world / object"),
        ("Ctrl (dragging)", "Snap to the step size"),
        ("P", "Step size"),
        ("F", "Focus the selection"),
        ("Up / Down", "Browse objects (PgUp / PgDn: ten)"),
        ("Left / Right", "Category"),
        ("Enter", "Pick the object / place it"),
        ("Home / B", "Favourites / star an object"),
        ("G", "Grab / put down"),
        ("I J K L / R", "Nudge (Shift + R: lower)"),
        ("C / Del", "Duplicate / delete"),
        ("N / X / O", "Ground / freeze / collision"),
        ("U", "Undo"),
        ("F5 / F6 / F7", "Scene slot / save / load"),
        ("H / Backspace", "This help / cancel or quit"),
    ];
    let pad: [(&str, &str); 19] = [
        ("Sticks", "Fly and look"),
        ("RT / LT", "Up / down"),
        ("D-pad left/right", "Category"),
        ("D-pad up/down", "Object (height when held)"),
        ("A / B", "Pick or place / delete or cancel"),
        ("X / Y", "Select aimed / grab"),
        ("LB / RB", "Turn"),
        ("R3 / Start", "Freeze / duplicate"),
        ("Back + A / Y", "Save / load"),
        ("Back + X", "Collision"),
        ("Back + left", "Undo"),
        ("Back + right", "Step size"),
        ("Back + R3", "Turn axis"),
        ("Back + LB", "Snap to ground"),
        ("Back + RB", "Next placed object"),
        ("Back + up/down", "Objects by ten"),
        ("Back + Start", "Star an object"),
        ("Back + L3", "This help"),
        ("Back + B", "Quit"),
    ];
    let columns: [(&str, &[(&str, &str)], f32); 2] =
        [("MOUSE AND KEYBOARD", &keyboard, 620.0), ("GAMEPAD", &pad, 440.0)];
    let mut cx = x + 30.0;
    for (title, rows, width) in columns {
        d.text(cx, y + 80.0, 17.0, ORANGE, tr(title));
        for (i, &(key, what)) in rows.iter().enumerate() {
            let cy = y + 114.0 + i as f32 * 29.0;
            d.text(cx, cy, 16.0, TEAL, tr(key));
            d.text(cx + 176.0, cy, 16.0, WHITE, tr(what));
        }
        cx += width;
    }
}

// The generated table is read from a running game on this build,
// every model confirmed valid there.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_objects_cover_the_research_numbers() {
        let total: usize = data::OBJECT_CATEGORIES.iter().map(|(_, o)| o.len()).sum();
        assert_eq!(data::OBJECT_CATEGORIES.len(), 19);
        assert_eq!(total, 4760);
    }

    #[test]
    fn a_scene_comes_back_as_it_was_saved_and_old_files_still_load() {
        let rows = vec![
            SceneRow { key: 0xAB, pos: [1.5, -2.0, 30.25], rot: [0.25, -0.5, 0.5], frozen: true, collision: false },
            SceneRow { key: 7, pos: [0.0, 0.0, 1.0], rot: [0.0; 3], frozen: false, collision: true },
        ];
        assert_eq!(parse_scene(&scene_text(&rows)), rows);
        let old = parse_scene("ab 1 2 3 0.5 1\n");
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].rot, [0.0, 0.0, 0.5]);
        assert!(old[0].collision);
        assert!(parse_scene("garbage\nab 1 2 NaN 0 0\nab 1 2\n").is_empty());
    }

    #[test]
    fn the_editor_keeps_its_keys_only_while_on() {
        set_editor(false);
        assert!(!editor_blocks(i32::from(b'W')));
        set_editor(true);
        assert!(editor_blocks(i32::from(b'W')) && editor_blocks(0x09));
        assert!(!editor_blocks(0x73), "F4 must still open the menu");
        set_editor(false);
    }

    #[test]
    fn a_click_off_the_panels_lands_in_the_world() {
        assert_eq!(click(960.0, 540.0, 1920.0), Click::World);
        assert_eq!(click(CAT_X + 10.0, TOP + 10.0, 1920.0), Click::Panel);
        assert_eq!(click(1900.0, TOP + 10.0, 1920.0), Click::Panel);
    }

    #[test]
    fn a_click_on_a_row_picks_it_and_the_tool_bar_changes_the_tool() {
        {
            let mut e = editor();
            e.page = FIXED_PAGES;
            e.row = 0;
        }
        assert_eq!(click(LIST_X + 40.0, TOP + HEAD + 4.0, 1920.0), Click::Pick);
        assert!(current_key().is_some());
        // The tool bar: the third button is the rotation.
        let rotate = TB_X + 12.0 + 2.0 * (TB_BTN_W + 6.0) + 10.0;
        assert_eq!(click(rotate, TB_Y + 40.0, 1920.0), Click::Panel);
        assert_eq!(tool(), 2);
        set_tool(1);
        assert!(over_list(LIST_X + 5.0, TOP + 5.0) && !over_list(960.0, 540.0));
    }

    #[test]
    fn the_editor_reads_its_tool_keys() {
        for vk in [b'Q', b'W', b'E', 0x6B, 0x6D] {
            assert!(EDITOR_KEYS.contains(&vk), "{vk:#x}");
        }
        assert!(!EDITOR_KEYS.contains(&b'M'));
    }

    #[test]
    fn every_key_is_nonzero_and_the_names_are_there() {
        for (_, objects) in data::OBJECT_CATEGORIES {
            for (key, name) in objects.iter() {
                assert_ne!(*key, 0);
                assert!(!name.is_empty());
            }
        }
    }
}
