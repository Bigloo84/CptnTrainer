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
    // With Ctrl: duplicate, redo, undo, save.
    b'D', b'Y', b'Z', b'S',
    // F8: the scenes panel, F9: the race panel.
    0x77, 0x78,
];
/// The freecam's own keys, and the shifts and controls by side.
const FLIGHT_KEYS: &[u8] = &[
    b'W', b'A', b'S', b'D', b'Z', b'Q', 0x20, 0x10, 0x11, 0xA0, 0xA1, 0xA2, 0xA3,
];

/// The most objects the editor keeps standing.
pub const MAX_OBJECTS: usize = 300;

/// Whether a held key acts again and again.
pub fn repeats(vk: u8) -> bool {
    matches!(vk, 0x21 | 0x22 | 0x25..=0x28 | b'E' | b'F' | b'I' | b'J' | b'K' | b'L' | b'Q' | b'R' | b'Y' | b'Z')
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

/// The menu closes at its next look: a row of it started something that
/// is played in the world.
pub fn close_menu_soon() {
    CLOSE_MENU.store(true, Ordering::Relaxed);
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
        && u8::try_from(vk).is_ok_and(|v| {
            EDITOR_KEYS.contains(&v)
                || FLIGHT_KEYS.contains(&v)
                // A name being typed is nobody else's.
                || (NAMING.load(Ordering::Relaxed) && is_text_key(v))
                // Nor is a value of the selection.
                || (FIELD.load(Ordering::Relaxed) && is_field_key(v))
        })
}

/// The keys a scene name is typed with, and Enter, Escape, Backspace.
fn is_text_key(vk: u8) -> bool {
    matches!(vk, 0x08 | 0x0D | 0x1B | 0x20 | 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x69 | 0x6D | 0xBD)
}

/// The keys a value is typed with: digits, the sign, the point (and the
/// comma), Backspace, Tab, Enter, Escape.
fn is_field_key(vk: u8) -> bool {
    matches!(vk, 0x08 | 0x09 | 0x0D | 0x1B | 0x30..=0x39 | 0x60..=0x69 | 0x6D | 0x6E | 0xBC | 0xBD | 0xBE)
}

/// The move and turn steps: name, metres, degrees.
pub const STEPS: [(&str, f32, f32); 4] =
    [("Fine", 0.02, 1.0), ("Normal", 0.1, 5.0), ("Coarse", 0.5, 15.0), ("Huge", 2.0, 45.0)];
/// The turn axes, in the order of a rotation's three values.
pub const AXES: [&str; 3] = ["Pitch", "Roll", "Yaw"];

static STEP: AtomicUsize = AtomicUsize::new(1);
static AXIS: AtomicUsize = AtomicUsize::new(2);
static HELP: AtomicBool = AtomicBool::new(false);
/// A scene name is being typed.
static NAMING: AtomicBool = AtomicBool::new(false);
/// A value of the selection is being typed.
static FIELD: AtomicBool = AtomicBool::new(false);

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
    /// Every object of the scene, in the order they were placed.
    pub objects: Vec<HierRow>,
    /// The pointer on the picture, when it is free.
    pub pointer: Option<[f32; 2]>,
    /// Whether the history has something to take back / bring again.
    pub can_undo: bool,
    pub can_redo: bool,
    /// The race markers of the scene, on the picture.
    pub markers: Vec<MarkerView>,
    /// The route through them (the spawn point, then the checkpoints in
    /// order), in picture fractions; NaN where a stretch is not shown.
    pub route: Vec<[f32; 2]>,
}

/// A race marker on the picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkerView {
    /// What it is for.
    pub kind: crate::race::Kind,
    /// Its number among the markers of its kind (1 is the one in use for
    /// a spawn, a start or a finish).
    pub tag: u16,
    /// Where it is on the picture, in fractions; none behind the camera.
    pub at: Option<[f32; 2]>,
    /// Its radius on the ground, one point per step; NaN where behind.
    pub ring: Vec<[f32; 2]>,
    pub distance: f32,
    pub selected: bool,
}

/// One line of the hierarchy.
#[derive(Clone, Debug, PartialEq)]
pub struct HierRow {
    /// The object's identity, kept when an undo brings it back.
    pub uid: u32,
    pub key: u64,
    pub selected: bool,
    pub hidden: bool,
    /// The number of a race marker among its kind, 0 for any other prop.
    pub tag: u16,
}

/// What a click in the hierarchy asks of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HierAct {
    Select(u32),
    Focus(u32),
    Delete(u32),
    Hide(u32),
    /// The buttons under the list, on the selection.
    Duplicate,
    DeleteSelected,
    Undo,
    Redo,
}

/// The pages before the game's categories.
const FAVOURITES: usize = 0;
const RECENT: usize = 1;
/// The race markers: the spawn / TP point and the checkpoint.
const RACE: usize = 2;
const FIXED_PAGES: usize = 3;
const RECENT_MAX: usize = 30;

/// The editor's HUD state.
struct Editor {
    page: usize,
    row: usize,
    favourites: Option<Vec<u64>>,
    recent: Vec<u64>,
    view: View,
    status: Option<(Instant, String)>,
    /// The first line of the hierarchy shown, the object that was
    /// selected when it last followed the selection, and the last click.
    hier_first: usize,
    hier_seen: Option<u32>,
    hier_click: Option<(Instant, u32)>,
    /// The value of the selection being typed, and the one to apply.
    field: Option<FieldEdit>,
    field_apply: Option<(usize, f32)>,
}

/// A value of the selection being typed: 0-2 its place (X, Y, Z), 3-5 its
/// turn (pitch, roll, yaw).
#[derive(Clone, Debug, PartialEq)]
struct FieldEdit {
    field: usize,
    text: String,
    /// Nothing typed yet: the first key replaces the value.
    fresh: bool,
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
        objects: Vec::new(),
        pointer: None,
        can_undo: false,
        can_redo: false,
        markers: Vec::new(),
        route: Vec::new(),
    },
    status: None,
    hier_first: 0,
    hier_seen: None,
    hier_click: None,
    field: None,
    field_apply: None,
});

fn editor() -> std::sync::MutexGuard<'static, Editor> {
    EDITOR.lock().unwrap_or_else(|e| e.into_inner())
}

fn folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("victory").join("CptnTrainer"))
}

pub fn name_of(key: u64) -> &'static str {
    if let Some(name) = crate::race::marker_name(key) {
        return name;
    }
    data::OBJECT_CATEGORIES
        .iter()
        .flat_map(|(_, o)| o.iter())
        .find(|(k, _)| *k == key)
        .map_or("?", |(_, name)| name)
}

fn category_of(key: u64) -> &'static str {
    if crate::race::is_marker(key) {
        return "Race";
    }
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
        RACE => "Race",
        _ => data::OBJECT_CATEGORIES.get(page - FIXED_PAGES).map_or("?", |(c, _)| c),
    }
}

/// How many objects the page shown holds.
fn page_len(e: &mut Editor) -> usize {
    match e.page {
        FAVOURITES => favourites(e).len(),
        RECENT => e.recent.len(),
        RACE => crate::race::MARKERS.len(),
        p => data::OBJECT_CATEGORIES.get(p - FIXED_PAGES).map_or(0, |(_, o)| o.len()),
    }
}

fn page_key(e: &mut Editor, row: usize) -> Option<u64> {
    match e.page {
        FAVOURITES => favourites(e).get(row).copied(),
        RECENT => e.recent.get(row).copied(),
        RACE => crate::race::MARKERS.get(row).map(|(k, _)| *k),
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
    if panel_open() {
        step_scene(by);
        return;
    }
    if race_open() {
        return;
    }
    let mut e = editor();
    let len = page_len(&mut e);
    if len > 0 {
        e.row = (e.row as isize + by).rem_euclid(len as isize) as usize;
    }
}

pub fn step_category(by: isize) {
    if panel_open() || race_open() {
        return;
    }
    let mut e = editor();
    e.page = (e.page as isize + by).rem_euclid(page_count() as isize) as usize;
    e.row = 0;
}

pub fn show_favourites() {
    set_panel(false);
    set_race_panel(false);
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
    let mut e = editor();
    let selected = view.objects.iter().position(|r| r.selected);
    let uid = selected.map(|i| view.objects[i].uid);
    // The list follows a new selection, and is left alone otherwise so
    // the wheel can scroll it.
    if uid != e.hier_seen {
        if let Some(i) = selected {
            if i < e.hier_first {
                e.hier_first = i;
            } else if i >= e.hier_first + HIER_ROWS {
                e.hier_first = i + 1 - HIER_ROWS;
            }
        }
        e.hier_seen = uid;
    }
    e.hier_first = e.hier_first.min(view.objects.len().saturating_sub(HIER_ROWS));
    e.view = view;
}

/// The wheel over the hierarchy: `by` lines down.
pub fn scroll_hierarchy(by: isize) {
    let mut e = editor();
    let last = e.view.objects.len().saturating_sub(HIER_ROWS);
    e.hier_first = e.hier_first.saturating_add_signed(by).min(last);
}

/// The model being placed, if any.
pub fn ghost_key() -> Option<u64> {
    editor().view.ghost
}

pub use crate::scenes::SceneRow;

// ---- the scenes: any number, named, saved, exported, imported ----

/// What the race panel asks of the game: the player is moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaceAct {
    /// Put the player on the spawn point and start the clock.
    Start,
    /// Put the player on the spawn point, nothing more.
    GoSpawn,
}

/// What a click or a typed name asks of the game: what touches the
/// world. The files' own work is done here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SceneAct {
    /// Save the scene being edited.
    Save,
    /// Save it under another name, and edit that one from now on.
    SaveAs(String),
    /// A new, empty scene (the one being edited is saved first).
    New,
    /// Replace the world by this scene (the one being edited is saved first).
    Load(String),
    /// Put this scene's objects in the world as well.
    Add(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NameFor {
    Rename,
    SaveAs,
}

struct Naming {
    purpose: NameFor,
    text: String,
    /// The scene being renamed.
    target: String,
}

/// The unsaved scene's object count in the list.
const UNSAVED: usize = usize::MAX;

struct Scenes {
    open: bool,
    /// The scene being edited; none until the first look.
    current: Option<String>,
    list: Vec<crate::scenes::SceneInfo>,
    selected: usize,
    first: usize,
    naming: Option<Naming>,
    /// A delete waiting for its second click.
    armed: Option<(Instant, String)>,
    /// The last click on a line, for the double-click.
    clicked: Option<(Instant, usize)>,
}

static SCENES: Mutex<Scenes> = Mutex::new(Scenes {
    open: false,
    current: None,
    list: Vec::new(),
    selected: 0,
    first: 0,
    naming: None,
    armed: None,
    clicked: None,
});

fn scenes() -> std::sync::MutexGuard<'static, Scenes> {
    SCENES.lock().unwrap_or_else(|e| e.into_inner())
}

impl Scenes {
    /// The name of the scene being edited, chosen on the first ask: one
    /// no file has, so a save never lands on someone's work by surprise.
    fn current(&mut self) -> String {
        if self.current.is_none() {
            crate::scenes::migrate_legacy();
            self.current = Some(crate::scenes::next_default_name());
        }
        self.current.clone().unwrap_or_default()
    }

    /// The folder's scenes, and the one being edited on top when it has
    /// no file yet; the selection stays on its scene.
    fn refresh(&mut self) {
        let keep = self.list.get(self.selected).map(|s| s.name.clone());
        let current = self.current();
        let mut list = crate::scenes::list();
        if !list.iter().any(|s| s.name.eq_ignore_ascii_case(&current)) {
            list.insert(0, crate::scenes::SceneInfo { name: current, objects: UNSAVED });
        }
        self.list = list;
        let at = keep.and_then(|k| self.list.iter().position(|s| s.name.eq_ignore_ascii_case(&k)));
        self.selected = at.unwrap_or(0).min(self.list.len().saturating_sub(1));
        self.scroll_to_selection();
    }

    fn scroll_to_selection(&mut self) {
        if self.selected < self.first {
            self.first = self.selected;
        } else if self.selected >= self.first + SC_ROWS {
            self.first = self.selected + 1 - SC_ROWS;
        }
        self.first = self.first.min(self.list.len().saturating_sub(SC_ROWS));
    }

    fn select_name(&mut self, name: &str) {
        if let Some(i) = self.list.iter().position(|s| s.name.eq_ignore_ascii_case(name)) {
            self.selected = i;
            self.scroll_to_selection();
        }
    }

    /// The selected scene, when it has a file.
    fn saved_selection(&self) -> Option<String> {
        self.list.get(self.selected).filter(|s| s.objects != UNSAVED).map(|s| s.name.clone())
    }
}

pub fn panel_open() -> bool {
    scenes().open
}

pub fn set_panel(open: bool) {
    let mut sc = scenes();
    if open && !sc.open {
        sc.refresh();
    }
    sc.open = open;
    if open {
        RACE_OPEN.store(false, Ordering::Relaxed);
    }
    if !open {
        sc.naming = None;
        NAMING.store(false, Ordering::Relaxed);
    }
}

pub fn toggle_panel() {
    set_panel(!panel_open());
}

/// The race panel takes the place of the categories and the list too.
static RACE_OPEN: AtomicBool = AtomicBool::new(false);

pub fn race_open() -> bool {
    RACE_OPEN.load(Ordering::Relaxed)
}

pub fn set_race_panel(open: bool) {
    if open {
        set_panel(false);
    }
    RACE_OPEN.store(open, Ordering::Relaxed);
}

pub fn toggle_race_panel() {
    set_race_panel(!race_open());
}

/// The tab `i` of the title block: 0 the library, 1 the scenes, 2 the race.
fn set_tab(i: usize) {
    match i {
        1 => set_panel(true),
        2 => set_race_panel(true),
        _ => {
            set_panel(false);
            set_race_panel(false);
        }
    }
}

/// The scene being edited.
pub fn current_scene() -> String {
    scenes().current()
}

/// A scene is being edited from now on.
pub fn set_current(name: &str) {
    let mut sc = scenes();
    sc.current = Some(name.to_owned());
    sc.refresh();
    sc.select_name(name);
}

/// A fresh name for a new scene.
pub fn new_scene_name() -> String {
    crate::scenes::next_default_name()
}

/// The folder's list again, after a file changed.
pub fn refresh_scenes() {
    scenes().refresh();
}

/// The selected scene, if it has a file.
pub fn selected_scene() -> Option<String> {
    scenes().saved_selection()
}

pub fn step_scene(by: isize) {
    let mut sc = scenes();
    if sc.list.is_empty() {
        sc.refresh();
    }
    let len = sc.list.len();
    if len > 0 {
        sc.selected = (sc.selected as isize + by).rem_euclid(len as isize) as usize;
        sc.scroll_to_selection();
    }
}

pub fn scroll_scenes(by: isize) {
    let mut sc = scenes();
    let last = sc.list.len().saturating_sub(SC_ROWS);
    sc.first = sc.first.saturating_add_signed(by).min(last);
}

/// F5: the next scene of the list, said aloud.
pub fn cycle_scene() {
    step_scene(1);
    let (name, count) = {
        let sc = scenes();
        match sc.list.get(sc.selected) {
            Some(s) => (s.name.clone(), s.objects),
            None => return,
        }
    };
    if count == UNSAVED {
        note(format!("{name} — {}", tr("not saved yet")));
    } else {
        note(format!("{name} — {count} {}", tr("objects saved")));
    }
}

// A value of the selection, typed.

pub fn field_active() -> bool {
    FIELD.load(Ordering::Relaxed)
}

/// What a field shows when it opens: the value as it stands.
fn field_text(s: &Selected, field: usize) -> String {
    let v = if field < 3 { s.pos[field] } else { s.rot[field - 3] };
    let text = format!("{v:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" || text == "-0" { "0".to_owned() } else { text.to_owned() }
}

fn field_start(e: &mut Editor, field: usize) {
    let Some(s) = e.view.selected else { return };
    e.field = Some(FieldEdit { field, text: field_text(&s, field), fresh: true });
    FIELD.store(true, Ordering::Relaxed);
}

pub fn field_cancel() {
    editor().field = None;
    FIELD.store(false, Ordering::Relaxed);
}

/// A key typed into the value.
pub fn field_type(c: char) {
    let mut e = editor();
    let Some(f) = e.field.as_mut() else { return };
    if f.fresh {
        f.text.clear();
        f.fresh = false;
    }
    let c = if c == ',' { '.' } else { c };
    let ok = match c {
        '0'..='9' => true,
        '-' => f.text.is_empty(),
        '.' => !f.text.contains('.'),
        _ => false,
    };
    if ok && f.text.chars().count() < 12 {
        f.text.push(c);
    }
}

pub fn field_back() {
    let mut e = editor();
    if let Some(f) = e.field.as_mut() {
        if f.fresh {
            f.text.clear();
            f.fresh = false;
        } else {
            f.text.pop();
        }
    }
}

/// The text of a value as a number the game may be given.
fn field_value(field: usize, text: &str) -> Option<f32> {
    let v: f32 = text.trim().parse().ok().filter(|v: &f32| v.is_finite())?;
    if field < 3 {
        let limit = if field == 2 { 5000.0 } else { 30000.0 };
        (v.abs() < limit).then_some(v)
    } else {
        Some(v.rem_euclid(360.0))
    }
}

/// Enter (or Tab, which goes on to the next value): the value is taken.
pub fn field_commit(next: bool) {
    let mut e = editor();
    let Some(f) = e.field.take() else { return };
    FIELD.store(false, Ordering::Relaxed);
    match field_value(f.field, &f.text) {
        Some(v) => {
            e.field_apply = Some((f.field, v));
            if next {
                field_start(&mut e, (f.field + 1) % 6);
            }
        }
        None => {
            e.status = Some((Instant::now(), tr("Not a number: the value is left as it was.").to_owned()));
        }
    }
}

/// The value to put on the selection, once.
pub fn take_field_apply() -> Option<(usize, f32)> {
    editor().field_apply.take()
}

// The typed name.

pub fn naming_active() -> bool {
    NAMING.load(Ordering::Relaxed)
}

fn start_naming(sc: &mut Scenes, purpose: NameFor, text: String, target: String) {
    sc.naming = Some(Naming { purpose, text, target });
    NAMING.store(true, Ordering::Relaxed);
}

/// A character typed into the name.
pub fn naming_type(c: char) {
    let mut sc = scenes();
    if let Some(n) = sc.naming.as_mut()
        && n.text.chars().count() < crate::scenes::NAME_MAX
        && (c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
    {
        n.text.push(c);
    }
}

pub fn naming_back() {
    if let Some(n) = scenes().naming.as_mut() {
        n.text.pop();
    }
}

pub fn naming_cancel() {
    scenes().naming = None;
    NAMING.store(false, Ordering::Relaxed);
}

/// Enter: the name is taken. A rename is done here; a save under a new
/// name is the game's.
pub fn naming_enter() -> Option<SceneAct> {
    let (purpose, text, target) = {
        let mut sc = scenes();
        let n = sc.naming.take()?;
        NAMING.store(false, Ordering::Relaxed);
        (n.purpose, crate::scenes::clean_name(&n.text), n.target)
    };
    if text.is_empty() {
        status("A name needs letters or digits.");
        return None;
    }
    match purpose {
        NameFor::SaveAs => Some(SceneAct::SaveAs(text)),
        NameFor::Rename => {
            match crate::scenes::rename(&target, &text) {
                Ok(name) => {
                    {
                        let mut sc = scenes();
                        if sc.current.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(&target)) {
                            sc.current = Some(name.clone());
                        }
                        sc.refresh();
                        sc.select_name(&name);
                    }
                    note(format!("{}: {name}", tr("Renamed")));
                }
                Err(_) => status("The scene could not be renamed."),
            }
            None
        }
    }
}

/// What a button of the panel does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SceneButton {
    Load,
    Add,
    Save,
    SaveAs,
    New,
    Rename,
    Delete,
    Folder,
    Export,
    Import,
    Copy,
    Paste,
}

const SC_BUTTONS: [(SceneButton, &str); 12] = [
    (SceneButton::Load, "Load"),
    (SceneButton::Add, "Add"),
    (SceneButton::Save, "Save"),
    (SceneButton::SaveAs, "Save as"),
    (SceneButton::New, "New"),
    (SceneButton::Rename, "Rename"),
    (SceneButton::Delete, "Delete"),
    (SceneButton::Folder, "Folder"),
    (SceneButton::Export, "Export"),
    (SceneButton::Import, "Import"),
    (SceneButton::Copy, "Copy"),
    (SceneButton::Paste, "Paste"),
];

/// A click on a button, `selected` the scene of the list: what the
/// game is to do, if anything.
fn scene_button(button: SceneButton, selected: Option<String>) -> Option<SceneAct> {
    use crate::scenes as files;
    let selected_name = selected.clone();
    // The buttons that need a saved scene, when the selection has none.
    if selected.is_none()
        && matches!(
            button,
            SceneButton::Load
                | SceneButton::Add
                | SceneButton::Rename
                | SceneButton::Delete
                | SceneButton::Export
                | SceneButton::Copy
        )
    {
        status("Select a saved scene first.");
        return None;
    }
    let name = selected.unwrap_or_default();
    match button {
        SceneButton::Load => return Some(SceneAct::Load(name)),
        SceneButton::Add => return Some(SceneAct::Add(name)),
        SceneButton::Save => return Some(SceneAct::Save),
        SceneButton::New => return Some(SceneAct::New),
        SceneButton::SaveAs => {
            let mut sc = scenes();
            let now = sc.current();
            start_naming(&mut sc, NameFor::SaveAs, now, String::new());
        }
        SceneButton::Rename => {
            let mut sc = scenes();
            start_naming(&mut sc, NameFor::Rename, name.clone(), name);
        }
        SceneButton::Delete => {
            let confirmed = {
                let mut sc = scenes();
                let sure = sc
                    .armed
                    .as_ref()
                    .is_some_and(|(at, n)| n == &name && at.elapsed() < Duration::from_secs(3));
                sc.armed = if sure { None } else { Some((Instant::now(), name.clone())) };
                sure
            };
            if confirmed {
                match files::delete(&name) {
                    Ok(()) => {
                        refresh_scenes();
                        note(format!("{}: {name}", tr("Deleted")));
                    }
                    Err(_) => status("The scene could not be deleted."),
                }
            } else {
                status("Click Delete again to delete the scene.");
            }
        }
        SceneButton::Folder => {
            if !files::open_folder() {
                status("The folder could not be opened.");
            }
        }
        SceneButton::Export => match files::export(&name) {
            Ok(path) => {
                note(format!("{}: {}", tr("Exported to"), path.display()));
            }
            Err(_) => status("The scene could not be exported."),
        },
        SceneButton::Import => {
            let (names, folder) = files::import_folder();
            refresh_scenes();
            match (names.len(), folder) {
                (0, Some(dir)) => note(format!("{}: {}", tr("Nothing to import. Drop .cptnscene files in"), dir.display())),
                (0, None) => status("The folder could not be opened."),
                (n, _) => {
                    set_selected_name(&names[0]);
                    note(format!("{} ({n}): {}", tr("Imported"), names.join(", ")));
                }
            }
        }
        SceneButton::Copy => match files::text_of(&name) {
            Some(text) if files::clipboard_set(&text) => note(format!("{}: {name}", tr("Copied to the clipboard"))),
            _ => status("The clipboard could not be written."),
        },
        SceneButton::Paste => match files::clipboard_get() {
            Some(text) => match files::import_text(&text, "Pasted") {
                Some(new) => {
                    refresh_scenes();
                    set_selected_name(&new);
                    note(format!("{}: {new}", tr("Pasted")));
                }
                None => status("The clipboard holds no scene."),
            },
            None => status("The clipboard holds no scene."),
        },
    }
    let _ = selected_name;
    None
}

fn set_selected_name(name: &str) {
    scenes().select_name(name);
}

// ---- the HUD's layout, on a picture 1080 lines tall ----

const TOP: f32 = 132.0;
const CAT_X: f32 = 24.0;
const CAT_W: f32 = 236.0;
const CAT_ROW: f32 = 26.0;
const LIST_X: f32 = 268.0;
const LIST_W: f32 = 380.0;
const LIST_ROW: f32 = 31.0;
const ROWS: usize = 19;
/// The panels' heading, above the first row.
const HEAD: f32 = 46.0;
const PANEL_H: f32 = HEAD + ROWS as f32 * LIST_ROW + 8.0;
/// The right column: the tools, the selection, the hierarchy.
const INSPECT_W: f32 = 372.0;
const INSPECT_H: f32 = 282.0;
const HIER_Y: f32 = TOP + INSPECT_H + 10.0;
const HIER_ROW: f32 = 28.0;
const HIER_ROWS: usize = 15;
const HIER_FOOT: f32 = 44.0;
const HIER_H: f32 = HEAD + HIER_ROWS as f32 * HIER_ROW + 6.0 + HIER_FOOT;
const BAR_Y: f32 = 974.0;

/// The scenes panel takes the place of the categories and the list.
const SC_W: f32 = LIST_X + LIST_W - CAT_X;
const SC_ROW: f32 = 31.0;
const SC_ROWS: usize = 16;
const SC_LIST_W: f32 = 340.0;
const SC_BTN_X: f32 = CAT_X + SC_LIST_W + 20.0;
const SC_BTN_W: f32 = 118.0;
const SC_BTN_H: f32 = 40.0;
const SC_BTN_GAP: f32 = 8.0;
/// The three tabs of the title block: library, scenes, race.
const TAB_X: f32 = CAT_X + 250.0;
const TAB_Y: f32 = 34.0;
const TAB_W: f32 = 110.0;
const TAB_H: f32 = 32.0;

fn tab_hit(x: f32, y: f32) -> Option<usize> {
    if y < TAB_Y || y >= TAB_Y + TAB_H || x < TAB_X {
        return None;
    }
    let i = ((x - TAB_X) / (TAB_W + 8.0)).floor();
    let inside = (x - TAB_X) - i * (TAB_W + 8.0) < TAB_W;
    (i >= 0.0 && i < 3.0 && inside).then_some(i as usize)
}

fn sc_button_rect(i: usize) -> (f32, f32, f32, f32) {
    let (col, row) = ((i % 2) as f32, (i / 2) as f32);
    (
        SC_BTN_X + col * (SC_BTN_W + SC_BTN_GAP),
        TOP + HEAD + row * (SC_BTN_H + SC_BTN_GAP),
        SC_BTN_W,
        SC_BTN_H,
    )
}

/// The buttons of the race panel, in the grid of the scenes' ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RaceButton {
    Start,
    Stop,
    GoSpawn,
    ResetBest,
    LapsDown,
    LapsUp,
    RadiusDown,
    RadiusUp,
}

const RACE_BUTTONS: [(RaceButton, &str); 8] = [
    (RaceButton::Start, "Start race"),
    (RaceButton::Stop, "Stop"),
    (RaceButton::GoSpawn, "Go to spawn"),
    (RaceButton::ResetBest, "Reset best"),
    (RaceButton::LapsDown, "Laps -"),
    (RaceButton::LapsUp, "Laps +"),
    (RaceButton::RadiusDown, "Radius -"),
    (RaceButton::RadiusUp, "Radius +"),
];

/// Whether a race button does anything now.
fn race_button_on(button: RaceButton) -> bool {
    let course = crate::race::course();
    match button {
        RaceButton::Start => !course.stops().is_empty(),
        RaceButton::Stop => crate::race::active(),
        RaceButton::GoSpawn => course.spawn.is_some(),
        RaceButton::ResetBest => crate::race::best().is_some(),
        _ => true,
    }
}

/// A click on the race panel (open): a button.
fn race_click(x: f32, y: f32) -> Option<Click> {
    if x < CAT_X || x >= CAT_X + SC_W || y < TOP || y >= TOP + PANEL_H {
        return None;
    }
    for (i, (button, _)) in RACE_BUTTONS.into_iter().enumerate() {
        let (bx, by, bw, bh) = sc_button_rect(i);
        if x < bx || x >= bx + bw || y < by || y >= by + bh || !race_button_on(button) {
            continue;
        }
        return Some(match button {
            RaceButton::Start => Click::Race(RaceAct::Start),
            RaceButton::GoSpawn => Click::Race(RaceAct::GoSpawn),
            RaceButton::Stop => {
                crate::race::stop();
                status("Race stopped.");
                Click::Panel
            }
            RaceButton::ResetBest => {
                crate::race::reset_best();
                Click::Panel
            }
            RaceButton::LapsDown => {
                crate::race::adjust_laps(-1);
                Click::Panel
            }
            RaceButton::LapsUp => {
                crate::race::adjust_laps(1);
                Click::Panel
            }
            RaceButton::RadiusDown => {
                crate::race::adjust_radius(-1);
                Click::Panel
            }
            RaceButton::RadiusUp => {
                crate::race::adjust_radius(1);
                Click::Panel
            }
        });
    }
    Some(Click::Panel)
}

/// A click on the scenes panel (open): a line of the list, a button.
fn scenes_click(x: f32, y: f32) -> Option<Click> {
    if x < CAT_X || x >= CAT_X + SC_W || y < TOP || y >= TOP + PANEL_H {
        return None;
    }
    // A name being typed ends with any click.
    if naming_active() {
        naming_cancel();
        return Some(Click::Panel);
    }
    for (i, (button, _)) in SC_BUTTONS.into_iter().enumerate() {
        let (bx, by, bw, bh) = sc_button_rect(i);
        if x >= bx && x < bx + bw && y >= by && y < by + bh {
            let selected = scenes().saved_selection();
            return Some(scene_button(button, selected).map_or(Click::Panel, Click::Scene));
        }
    }
    let line = y - TOP - HEAD;
    if x < CAT_X + SC_LIST_W && line >= 0.0 {
        let shown = (line / SC_ROW) as usize;
        let mut sc = scenes();
        let i = sc.first + shown;
        if shown < SC_ROWS && i < sc.list.len() {
            sc.selected = i;
            let twice = sc.clicked.is_some_and(|(at, last)| last == i && at.elapsed() < Duration::from_millis(450));
            sc.clicked = if twice { None } else { Some((Instant::now(), i)) };
            // Twice on a saved scene: it is loaded.
            if twice && let Some(name) = sc.saved_selection() {
                return Some(Click::Scene(SceneAct::Load(name)));
            }
        }
    }
    Some(Click::Panel)
}

/// The left edge of the right column on a picture `wide` across.
fn right_x(wide: f32) -> f32 {
    wide - INSPECT_W - 24.0
}

/// The first row drawn of a list `len` long showing `rows`.
fn first_row(row: usize, len: usize, rows: usize) -> usize {
    row.saturating_sub(rows / 2).min(len.saturating_sub(rows))
}

/// The tool bar, top of the right column.
const TB_Y: f32 = 30.0;
const TB_W: f32 = INSPECT_W;
const TB_H: f32 = 92.0;
const TB_BTN_W: f32 = 84.0;
const TB_GAP: f32 = 4.0;

/// The button of the tool bar at (`x`, `y`): 0-2 the tools, 3 the
/// handles' space.
fn toolbar_hit(x: f32, y: f32, wide: f32) -> Option<usize> {
    let tx = right_x(wide);
    if x < tx || x >= tx + TB_W || y < TB_Y || y >= TB_Y + TB_H {
        return None;
    }
    let i = ((x - tx - 12.0) / (TB_BTN_W + TB_GAP)).floor();
    (i >= 0.0 && i < 4.0).then_some(i as usize)
}

/// Whether (`x`, `y`) is on the right column: tools, selection, hierarchy.
fn on_right_column(x: f32, y: f32, wide: f32) -> bool {
    x >= right_x(wide) && y >= TB_Y && y < HIER_Y + HIER_H
}

/// Whether (`x`, `y`) is over the hierarchy's list.
pub fn over_hierarchy(x: f32, y: f32, wide: f32) -> bool {
    x >= right_x(wide) && y >= HIER_Y && y < HIER_Y + HIER_H
}

/// The four buttons under the hierarchy.
const FOOT_BUTTONS: [HierAct; 4] =
    [HierAct::Duplicate, HierAct::DeleteSelected, HierAct::Undo, HierAct::Redo];

fn foot_rect(wide: f32, i: usize) -> (f32, f32, f32, f32) {
    let gap = 6.0;
    let w = (INSPECT_W - 24.0 - gap * 3.0) / 4.0;
    let x = right_x(wide) + 12.0 + i as f32 * (w + gap);
    (x, HIER_Y + HEAD + HIER_ROWS as f32 * HIER_ROW + 6.0, w, HIER_FOOT - 8.0)
}

/// A click in the hierarchy: the line's parts are the eye (hide), the
/// name (select; twice, focus) and the cross (delete).
fn hierarchy_click(x: f32, y: f32, wide: f32) -> Option<HierAct> {
    if !over_hierarchy(x, y, wide) {
        return None;
    }
    let mut e = editor();
    let rx = right_x(wide);
    for (i, act) in FOOT_BUTTONS.into_iter().enumerate() {
        let (bx, by, bw, bh) = foot_rect(wide, i);
        if x >= bx && x < bx + bw && y >= by && y < by + bh {
            let on = match act {
                HierAct::Duplicate | HierAct::DeleteSelected => e.view.objects.iter().any(|r| r.selected),
                HierAct::Undo => e.view.can_undo,
                _ => e.view.can_redo,
            };
            return on.then_some(act);
        }
    }
    let line = y - HIER_Y - HEAD;
    if line < 0.0 {
        return None;
    }
    let shown = (line / HIER_ROW) as usize;
    let i = e.hier_first + shown;
    if shown >= HIER_ROWS || i >= e.view.objects.len() {
        return None;
    }
    let uid = e.view.objects[i].uid;
    if x >= rx + INSPECT_W - 44.0 {
        return Some(HierAct::Delete(uid));
    }
    if x < rx + 44.0 {
        return Some(HierAct::Hide(uid));
    }
    let twice = e.hier_click.is_some_and(|(at, last)| last == uid && at.elapsed() < Duration::from_millis(450));
    e.hier_click = if twice { None } else { Some((Instant::now(), uid)) };
    Some(if twice { HierAct::Focus(uid) } else { HierAct::Select(uid) })
}

/// The switches of the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Frozen,
    Collision,
}

/// Where a click of the free pointer fell.
#[derive(Debug, PartialEq, Eq)]
pub enum Click {
    /// Handled here, or on a panel with nothing to do.
    Panel,
    /// A line or a button of the hierarchy: the game does it.
    Hierarchy(HierAct),
    /// A button of the scenes panel that touches the world.
    Scene(SceneAct),
    /// A button of the race panel that touches the world.
    Race(RaceAct),
    /// A switch of the selection.
    Inspect(Flag),
    /// A row of the list: its model is to be placed.
    Pick,
    /// Outside every panel: the world's.
    World,
}

/// Where the selection's values and switches are: a value (X, Y, Z, then
/// pitch, roll, yaw) and a switch.
const FIELD_ROWS: f32 = 28.0;

/// The box of value `field` of the inspector at `rx`.
fn field_rect(rx: f32, field: usize) -> (f32, f32, f32, f32) {
    if field < 3 {
        (rx + 14.0, TOP + 110.0 + field as f32 * FIELD_ROWS - 4.0, 170.0, 26.0)
    } else {
        let line = [1usize, 2, 0][field - 3];
        (rx + 192.0, TOP + 110.0 + line as f32 * FIELD_ROWS - 4.0, 164.0, 26.0)
    }
}

/// The box of a switch of the inspector at `rx`.
fn flag_rect(rx: f32, flag: Flag) -> (f32, f32, f32, f32) {
    let y = match flag {
        Flag::Frozen => TOP + 208.0,
        Flag::Collision => TOP + 236.0,
    };
    (rx + 14.0, y - 4.0, 196.0, 26.0)
}

/// A click on the inspector of the selection: a value opens to be typed,
/// a switch is the game's. None when it is not on one of them.
fn inspector_click(x: f32, y: f32, wide: f32) -> Option<Click> {
    let rx = right_x(wide);
    let inside = |r: (f32, f32, f32, f32)| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3;
    let mut e = editor();
    e.view.selected?;
    if let Some(field) = (0..6).find(|&f| inside(field_rect(rx, f))) {
        if field >= 3 {
            AXIS.store(field - 3, Ordering::Relaxed);
        }
        field_start(&mut e, field);
        return Some(Click::Panel);
    }
    [Flag::Frozen, Flag::Collision].into_iter().find(|&f| inside(flag_rect(rx, f))).map(Click::Inspect)
}

/// Whether (`x`, `y`) is on one of the six values.
fn field_hit(x: f32, y: f32, wide: f32) -> bool {
    let rx = right_x(wide);
    (0..6).any(|f| {
        let r = field_rect(rx, f);
        x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
    })
}

/// Whether (`x`, `y`) is over the object list.
pub fn over_list(x: f32, y: f32) -> bool {
    let from = if panel_open() || race_open() { CAT_X } else { LIST_X };
    y >= TOP && y < TOP + PANEL_H && x >= from && x < LIST_X + LIST_W
}

/// Whether (`x`, `y`) is on the world itself, under no panel.
pub fn in_world(x: f32, y: f32, wide: f32) -> bool {
    if over_list(x, y) {
        return false;
    }
    let categories = y >= TOP && y < TOP + PANEL_H && x >= CAT_X && x < CAT_X + CAT_W;
    let header = y < TOP && x < LIST_X + LIST_W;
    let low = if ghost_key().is_some() { 134.0 } else { 48.0 };
    !(categories || on_right_column(x, y, wide) || header || y >= BAR_Y - low)
}

/// A left click at (`x`, `y`) on the HUD, `wide` across.
pub fn click(x: f32, y: f32, wide: f32) -> Click {
    if let Some(button) = toolbar_hit(x, y, wide) {
        if button < TOOLS.len() {
            set_tool(button);
        } else {
            toggle_local();
        }
        return Click::Panel;
    }
    // A click anywhere but on a value leaves the one being typed.
    if field_active() && !field_hit(x, y, wide) {
        field_cancel();
    }
    if over_hierarchy(x, y, wide) {
        return hierarchy_click(x, y, wide).map_or(Click::Panel, Click::Hierarchy);
    }
    if let Some(click) = inspector_click(x, y, wide) {
        return click;
    }
    if let Some(tab) = tab_hit(x, y) {
        set_tab(tab);
        return Click::Panel;
    }
    if panel_open()
        && let Some(click) = scenes_click(x, y)
    {
        return click;
    }
    if race_open()
        && let Some(click) = race_click(x, y)
    {
        return click;
    }
    if y >= TOP && y < TOP + PANEL_H && !race_open() {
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
    let header = y < TOP && x < LIST_X + LIST_W;
    // The banner of what is being placed is no click for the world.
    let low = if ghost_key().is_some() { 134.0 } else { 48.0 };
    if on_right_column(x, y, wide) || header || y >= BAR_Y - low {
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
    let (scene_open, scene_name) = {
        let mut sc = scenes();
        (sc.open, sc.current())
    };
    let race_panel = race_open();
    d.text(CAT_X + 20.0, 88.0, 17.0, PINK, format!("{} / {MAX_OBJECTS} {}", e.view.count, tr("objects")));
    d.text(CAT_X + 190.0, 88.0, 17.0, WHITE, format!("{}: {}", tr("Scene"), clip(&scene_name, 18)));
    d.text(CAT_X + 440.0, 88.0, 17.0, TEAL, format!("{}: {}", tr("Step"), tr(step_name)));

    // The tools, top of the right column.
    let rx = right_x(wide);
    let pointer = e.view.pointer;
    let near = |x: f32, y: f32, w: f32, h: f32| {
        pointer.is_some_and(|p| p[0] >= x && p[0] < x + w && p[1] >= y && p[1] < y + h)
    };
    // The two tabs of the title block.
    for (i, label) in ["Library", "Scenes", "Race"].into_iter().enumerate() {
        let x = TAB_X + i as f32 * (TAB_W + 8.0);
        let lit = match i {
            1 => scene_open,
            2 => race_panel,
            _ => !scene_open && !race_panel,
        };
        let back = if lit {
            ROW_LIT
        } else if near(x, TAB_Y, TAB_W, TAB_H) {
            [104, 88, 146, 200]
        } else {
            GLASS_SOFT
        };
        d.round(x, TAB_Y, TAB_W, TAB_H, 8.0, back);
        if lit {
            d.rect(x + 10.0, TAB_Y + TAB_H - 4.0, TAB_W - 20.0, 3.0, PINK);
        }
        d.text(x + 14.0, TAB_Y + 7.0, 17.0, if lit { WHITE } else { SOFT }, tr(label));
    }
    d.panel(rx, TB_Y, TB_W, TB_H);
    let keys: [&str; 3] = if zqsd { ["A", "Z", "E"] } else { ["Q", "W", "E"] };
    for i in 0..4 {
        let x = rx + 12.0 + i as f32 * (TB_BTN_W + TB_GAP);
        let lit = i < TOOLS.len() && i == tool_now;
        let back = if lit {
            ROW_LIT
        } else if near(x, TB_Y + 14.0, TB_BTN_W, 64.0) {
            [104, 88, 146, 200]
        } else {
            GLASS_SOFT
        };
        d.round(x, TB_Y + 14.0, TB_BTN_W, 64.0, 8.0, back);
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
            d.text(x + 38.0, TB_Y + 55.0, 12.0, SOFT, tr("Handles"));
        }
    }

    if scene_open {
        draw_scenes(&mut d, pointer);
    } else if race_panel {
        draw_race(&mut d, pointer);
    } else {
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
    }

    // The inspector.
    let x = rx;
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
            let blink = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .is_ok_and(|t| t.as_millis() % 1000 < 520);
            // What the box shows: the value, or the text being typed.
            let shown = |field: usize, value: String| match &e.field {
                Some(f) if f.field == field => {
                    let caret = if blink && !f.fresh { "|" } else { "" };
                    (format!("{}{caret}", f.text), true)
                }
                _ => (value, false),
            };
            let boxed = |d: &mut Draw, field: usize, editing: bool| {
                let (bx, by, bw, bh) = field_rect(rx, field);
                if editing {
                    d.rect(bx, by, bw, bh, [255, 255, 255, 46]);
                    d.rect(bx, by + bh - 2.0, bw, 2.0, PINK);
                } else if near(bx, by, bw, bh) {
                    d.rect(bx, by, bw, bh, [255, 255, 255, 22]);
                }
            };
            for (i, label) in ["X", "Y", "Z"].into_iter().enumerate() {
                let y = TOP + 110.0 + i as f32 * 28.0;
                let (text, editing) = shown(i, format!("{:.2}", s.pos[i]));
                boxed(&mut d, i, editing);
                d.text(x + 18.0, y, 17.0, AXIS_COLOURS[i], label);
                d.text(x + 44.0, y, 17.0, WHITE, text);
            }
            // Yaw first: the one that is turned most.
            for (line, i) in [2usize, 0, 1].into_iter().enumerate() {
                let y = TOP + 110.0 + line as f32 * 28.0;
                let active = i == axis();
                let (text, editing) = shown(3 + i, format!("{:.1}°", s.rot[i]));
                if active && !editing {
                    d.rect(x + 192.0, y - 4.0, 164.0, 26.0, ROW_LIT);
                }
                boxed(&mut d, 3 + i, editing);
                d.text(x + 202.0, y, 17.0, if active { PINK } else { SOFT }, tr(AXES[i]));
                d.text(x + 266.0, y, 17.0, WHITE, text);
            }
            for (flag, label, on) in [(Flag::Frozen, "Frozen", s.frozen), (Flag::Collision, "Collision", s.collision)] {
                let (fx, fy, fw, fh) = flag_rect(rx, flag);
                if near(fx, fy, fw, fh) {
                    d.rect(fx, fy, fw, fh, [255, 255, 255, 22]);
                }
                d.flag(x + 18.0, fy + 4.0, label, on);
            }
            let hint = if e.field.is_some() { "Enter: apply · Tab: next · Esc: cancel" } else { "Click a value to type it." };
            d.text(x + 16.0, TOP + 262.0, 13.0, SOFT, clip(tr(hint), 52));
        }
        None => {
            d.text(x + 16.0, TOP + 46.0, 17.0, SOFT, tr("Nothing selected."));
            d.text(x + 16.0, TOP + 76.0, 15.0, SOFT, tr("Click one of your objects."));
        }
    }
    // The hierarchy: everything placed in the scene.
    let (hx, hy) = (rx, HIER_Y);
    d.panel(hx, hy, INSPECT_W, HIER_H);
    d.text(hx + 16.0, hy + 16.0, 17.0, WHITE, tr("HIERARCHY"));
    d.text(
        hx + INSPECT_W - 112.0,
        hy + 16.0,
        16.0,
        SOFT,
        format!("{} / {MAX_OBJECTS}", e.view.objects.len()),
    );
    let total = e.view.objects.len();
    let first = e.hier_first.min(total.saturating_sub(HIER_ROWS));
    for (line, i) in (first..total.min(first + HIER_ROWS)).enumerate() {
        let row = &e.view.objects[i];
        let y = hy + HEAD + line as f32 * HIER_ROW;
        let hover = near(hx + 6.0, y, INSPECT_W - 12.0, HIER_ROW - 2.0);
        if row.selected {
            d.rect(hx + 6.0, y, INSPECT_W - 12.0, HIER_ROW - 2.0, ROW_LIT);
            d.rect(hx + 6.0, y, 4.0, HIER_ROW - 2.0, PINK);
        } else if hover {
            d.rect(hx + 6.0, y, INSPECT_W - 12.0, HIER_ROW - 2.0, [255, 255, 255, 22]);
        }
        // The eye: filled while the object is shown.
        let (ex, ey) = (hx + 26.0, y + HIER_ROW / 2.0 - 1.0);
        let eye = if row.hidden { [120, 108, 150, 255] } else { TEAL };
        d.0.push(Cmd::Circle { x: ex, y: ey, radius: 7.0, width: 1.8, colour: eye });
        if !row.hidden {
            d.rect(ex - 2.5, ey - 2.5, 5.0, 5.0, eye);
        }
        let name_colour = if row.hidden {
            [120, 108, 150, 255]
        } else if row.selected {
            WHITE
        } else {
            SOFT
        };
        d.text(hx + 48.0, y + 5.0, 15.0, name_colour, format!("{}  {}", clip(&hier_label(row), 27), i + 1));
        // The cross: lit under the pointer.
        let over_cross = near(hx + INSPECT_W - 44.0, y, 36.0, HIER_ROW - 2.0);
        let (cx, cy) = (hx + INSPECT_W - 26.0, y + HIER_ROW / 2.0 - 1.0);
        let cross = if over_cross { [255, 90, 110, 255] } else { [150, 138, 180, 255] };
        let r = if over_cross { 5.5 } else { 4.5 };
        d.0.push(Cmd::Line { x1: cx - r, y1: cy - r, x2: cx + r, y2: cy + r, width: 2.0, colour: cross });
        d.0.push(Cmd::Line { x1: cx - r, y1: cy + r, x2: cx + r, y2: cy - r, width: 2.0, colour: cross });
    }
    if total == 0 {
        d.text(hx + 18.0, hy + HEAD + 6.0, 16.0, SOFT, tr("Nothing placed yet."));
        d.text(hx + 18.0, hy + HEAD + 32.0, 14.0, SOFT, clip(tr("Pick a model on the left, then click in the world."), 40));
    } else if total > HIER_ROWS {
        // A thin scroll bar.
        let track = HIER_ROWS as f32 * HIER_ROW;
        let bar = (track * HIER_ROWS as f32 / total as f32).max(24.0);
        let at = (track - bar) * first as f32 / (total - HIER_ROWS) as f32;
        d.round(hx + INSPECT_W - 9.0, hy + HEAD + at, 4.0, bar, 2.0, [255, 255, 255, 70]);
    }
    for (i, act) in FOOT_BUTTONS.into_iter().enumerate() {
        let (bx, by, bw, bh) = foot_rect(wide, i);
        let (label, on) = match act {
            HierAct::Duplicate => ("Duplicate", e.view.selected.is_some()),
            HierAct::DeleteSelected => ("Delete", e.view.selected.is_some()),
            HierAct::Undo => ("Undo", e.view.can_undo),
            _ => ("Redo", e.view.can_redo),
        };
        let back = if on && near(bx, by, bw, bh) { [104, 88, 146, 220] } else { GLASS_SOFT };
        d.round(bx, by, bw, bh, 7.0, back);
        d.text(bx + 8.0, by + 8.0, 14.0, if on { WHITE } else { [120, 108, 150, 255] }, clip(tr(label), 10));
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

    draw_markers(&mut d, &e.view, wide);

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
    let second: [(&str, &str); 8] = [
        ("Wheel", "Dolly"),
        ("Ctrl", "Snap"),
        ("P", "Step"),
        ("Ctrl + D", "Duplicate"),
        ("Del", "Delete"),
        ("Ctrl + Z / Y", "Undo / redo"),
        ("Ctrl + S / F8 / F9", "Save / scenes / race"),
        ("Backspace", "Quit"),
    ];
    for (row, chips) in [&first[..], &second[..]].into_iter().enumerate() {
        let mut x = bx + 18.0;
        for &(key, label) in chips {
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

/// The scenes panel, where the categories and the list are.
fn draw_scenes(d: &mut Draw, pointer: Option<[f32; 2]>) {
    let near = |x: f32, y: f32, w: f32, h: f32| {
        pointer.is_some_and(|p| p[0] >= x && p[0] < x + w && p[1] >= y && p[1] < y + h)
    };
    let sc = scenes();
    d.panel(CAT_X, TOP, SC_W, PANEL_H);
    d.text(CAT_X + 14.0, TOP + 16.0, 17.0, WHITE, tr("SCENES"));
    d.text(
        CAT_X + SC_LIST_W - 118.0,
        TOP + 16.0,
        16.0,
        SOFT,
        format!("{} {}", sc.list.len(), tr("scenes")),
    );
    let current = sc.current.clone().unwrap_or_default();
    let last = (sc.first + SC_ROWS).min(sc.list.len());
    for (line, i) in (sc.first..last).enumerate() {
        let scene = &sc.list[i];
        let y = TOP + HEAD + line as f32 * SC_ROW;
        let lit = i == sc.selected;
        if lit {
            d.rect(CAT_X + 6.0, y, SC_LIST_W - 12.0, SC_ROW - 2.0, ROW_LIT);
            d.rect(CAT_X + 6.0, y, 4.0, SC_ROW - 2.0, PINK);
        } else if near(CAT_X + 6.0, y, SC_LIST_W - 12.0, SC_ROW - 2.0) {
            d.rect(CAT_X + 6.0, y, SC_LIST_W - 12.0, SC_ROW - 2.0, [255, 255, 255, 22]);
        }
        let is_current = scene.name.eq_ignore_ascii_case(&current);
        if is_current {
            d.round(CAT_X + 16.0, y + 10.0, 9.0, 9.0, 4.5, TEAL);
        }
        d.text(CAT_X + 34.0, y + 6.0, 16.0, if lit { WHITE } else { SOFT }, clip(&scene.name, 24));
        let right = if scene.objects == UNSAVED {
            tr("not saved yet").to_owned()
        } else {
            format!("{}", scene.objects)
        };
        let colour = if scene.objects == UNSAVED { ORANGE } else { SOFT };
        d.text(CAT_X + SC_LIST_W - 12.0 - right.chars().count() as f32 * 8.6, y + 7.0, 15.0, colour, right);
    }
    if sc.list.len() > SC_ROWS {
        let track = SC_ROWS as f32 * SC_ROW;
        let bar = (track * SC_ROWS as f32 / sc.list.len() as f32).max(24.0);
        let at = (track - bar) * sc.first as f32 / (sc.list.len() - SC_ROWS) as f32;
        d.round(CAT_X + SC_LIST_W - 8.0, TOP + HEAD + at, 4.0, bar, 2.0, [255, 255, 255, 70]);
    }
    let saved = sc.saved_selection().is_some();
    let armed = sc.armed.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(3)).map(|a| a.1.clone());
    for (i, (button, label)) in SC_BUTTONS.into_iter().enumerate() {
        let (bx, by, bw, bh) = sc_button_rect(i);
        let needs_scene = matches!(
            button,
            SceneButton::Load
                | SceneButton::Add
                | SceneButton::Rename
                | SceneButton::Delete
                | SceneButton::Export
                | SceneButton::Copy
        );
        let on = saved || !needs_scene;
        let sure = button == SceneButton::Delete
            && armed.as_ref().is_some_and(|n| sc.list.get(sc.selected).is_some_and(|s| &s.name == n));
        let back = if sure {
            [255, 62, 90, 150]
        } else if on && near(bx, by, bw, bh) {
            [104, 88, 146, 220]
        } else {
            GLASS_SOFT
        };
        d.round(bx, by, bw, bh, 8.0, back);
        let text = if sure { tr("Confirm") } else { tr(label) };
        d.text(bx + 14.0, by + 11.0, 17.0, if on { WHITE } else { [120, 108, 150, 255] }, clip(text, 12));
    }
    // What is selected, under the buttons.
    let info_y = TOP + HEAD + 6.0 * (SC_BTN_H + SC_BTN_GAP) + 4.0;
    if let Some(s) = sc.list.get(sc.selected) {
        d.text(SC_BTN_X, info_y, 15.0, SOFT, tr("SELECTED"));
        d.text(SC_BTN_X, info_y + 22.0, 17.0, WHITE, clip(&s.name, 24));
        let detail = if s.objects == UNSAVED {
            tr("not saved yet").to_owned()
        } else {
            format!("{} {}", s.objects, tr("objects"))
        };
        d.text(SC_BTN_X, info_y + 46.0, 15.0, SOFT, detail);
    }
    // The footer: the name being typed, else a word of help.
    let fy = TOP + HEAD + SC_ROWS as f32 * SC_ROW + 10.0;
    match &sc.naming {
        Some(n) => {
            let what = match n.purpose {
                NameFor::Rename => tr("RENAME"),
                NameFor::SaveAs => tr("SAVE AS"),
            };
            d.text(CAT_X + 14.0, fy, 15.0, TEAL, what);
            d.round(CAT_X + 14.0, fy + 22.0, SC_W - 28.0, 36.0, 6.0, [255, 255, 255, 30]);
            let blink = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .is_ok_and(|t| t.as_millis() % 1000 < 520);
            d.text(CAT_X + 26.0, fy + 29.0, 19.0, WHITE, format!("{}{}", n.text, if blink { "|" } else { "" }));
            d.text(CAT_X + 14.0, fy + 64.0, 14.0, SOFT, tr("Enter keeps the name, Escape cancels."));
        }
        None => {
            d.text(CAT_X + 14.0, fy, 14.0, SOFT, tr("Ctrl + S saves, F5 / F7: next / load, F8: this panel."));
            d.text(CAT_X + 14.0, fy + 24.0, 14.0, SOFT, tr("Import takes every file of the Import folder."));
            d.text(CAT_X + 14.0, fy + 48.0, 14.0, SOFT, tr("A save keeps the scene it replaces in Backup."));
        }
    }
}

/// What the hierarchy calls a row: the model's name, a marker with its
/// number.
fn hier_label(row: &HierRow) -> String {
    use crate::race::Kind;
    match (crate::race::kind_of(row.key), row.tag) {
        (Some(Kind::Checkpoint), n) if n > 0 => format!("{} {n}", tr("Checkpoint")),
        (Some(Kind::Spawn | Kind::Start | Kind::Finish), n) if n > 1 => {
            format!("{} ({})", tr(name_of(row.key)), tr("not used"))
        }
        _ => tr(name_of(row.key)).to_owned(),
    }
}

/// The race panel: what the scene holds, the race on, the buttons.
fn draw_race(d: &mut Draw, pointer: Option<[f32; 2]>) {
    let near = |x: f32, y: f32, w: f32, h: f32| {
        pointer.is_some_and(|p| p[0] >= x && p[0] < x + w && p[1] >= y && p[1] < y + h)
    };
    d.panel(CAT_X, TOP, SC_W, PANEL_H);
    d.text(CAT_X + 14.0, TOP + 16.0, 17.0, WHITE, tr("RACE"));
    let course = crate::race::course();
    let line = |d: &mut Draw, row: f32, label: &'static str, value: String, colour: [u8; 4]| {
        let y = TOP + HEAD + row * 30.0;
        d.text(CAT_X + 14.0, y, 16.0, SOFT, tr(label));
        d.text(CAT_X + 14.0 + 168.0, y, 16.0, colour, value);
    };
    let placed = |there: bool| (tr(if there { "placed" } else { "none" }).to_owned(), if there { TEAL } else { ORANGE });
    let (v, c) = placed(course.spawn.is_some());
    line(d, 0.0, "Spawn / TP point", v, c);
    let (v, c) = placed(course.start.is_some());
    line(d, 1.0, "Start line", v, c);
    let cps = course.checkpoints.len();
    line(d, 2.0, "Checkpoints", cps.to_string(), if cps > 0 { TEAL } else { ORANGE });
    let (v, c) = placed(course.finish.is_some());
    line(d, 3.0, "Finish line", v, c);
    line(d, 4.0, "Laps", crate::race::laps().to_string(), WHITE);
    line(d, 5.0, "Radius", format!("{:.0} m", crate::race::radius()), WHITE);
    line(
        d,
        6.0,
        "Best time",
        crate::race::best().map_or_else(|| "-".to_owned(), crate::race::clock),
        WHITE,
    );
    if let Some(state) = crate::race::state_line() {
        d.text(CAT_X + 14.0, TOP + HEAD + 7.0 * 30.0 + 8.0, 17.0, ORANGE, state);
    }
    for (i, (button, label)) in RACE_BUTTONS.into_iter().enumerate() {
        let (bx, by, bw, bh) = sc_button_rect(i);
        let on = race_button_on(button);
        let back = if on && near(bx, by, bw, bh) { [104, 88, 146, 220] } else { GLASS_SOFT };
        d.round(bx, by, bw, bh, 8.0, back);
        d.text(bx + 14.0, by + 11.0, 17.0, if on { WHITE } else { [120, 108, 150, 255] }, clip(tr(label), 12));
    }
    // A few words of help, under everything.
    let fy = TOP + HEAD + 9.0 * 30.0 + 30.0;
    for (i, text) in [
        "Pick a marker on the Race page of the library,",
        "then click in the world to place it.",
        "Start puts you on the start line (else the spawn point),",
        "the checkpoints count in the order they were placed,",
        "then the finish line. Without one, the last checkpoint",
        "is the finish. At the finish you go back to the spawn.",
        "In a race, F10 puts you back on the last checkpoint.",
        "Markers are saved with the scene. F9 opens this panel.",
    ]
    .into_iter()
    .enumerate()
    {
        d.text(CAT_X + 14.0, fy + i as f32 * 24.0, 14.0, SOFT, clip(tr(text), 72));
    }
}

/// The race markers over the world: the route, the radius of each
/// checkpoint, a diamond and a label on every marker.
fn draw_markers(d: &mut Draw, view: &View, wide: f32) {
    let px = |p: [f32; 2]| (p[0] * wide, p[1] * 1080.0);
    for pair in view.route.windows(2) {
        if pair[0][0].is_nan() || pair[1][0].is_nan() {
            continue;
        }
        let (x1, y1) = px(pair[0]);
        let (x2, y2) = px(pair[1]);
        d.0.push(Cmd::Line { x1, y1, x2, y2, width: 2.0, colour: [64, 224, 208, 120] });
    }
    use crate::race::Kind;
    let checkpoints = view.markers.iter().filter(|m| m.kind == Kind::Checkpoint).count();
    let has_finish = view.markers.iter().any(|m| m.kind == Kind::Finish);
    for m in &view.markers {
        let colour = if m.selected {
            PINK
        } else {
            match m.kind {
                Kind::Spawn => TEAL,
                Kind::Start => [120, 226, 130, 255],
                Kind::Checkpoint => ORANGE,
                Kind::Finish => [255, 226, 96, 255],
            }
        };
        let faint = [colour[0], colour[1], colour[2], 140];
        for pair in m.ring.windows(2) {
            if pair[0][0].is_nan() || pair[1][0].is_nan() {
                continue;
            }
            let (x1, y1) = px(pair[0]);
            let (x2, y2) = px(pair[1]);
            d.0.push(Cmd::Line { x1, y1, x2, y2, width: 2.0, colour: faint });
        }
        let Some(at) = m.at else { continue };
        let (x, y) = px(at);
        if x < -40.0 || x > wide + 40.0 || y < -40.0 || y > 1120.0 {
            continue;
        }
        let r = if m.selected { 13.0 } else { 10.0 };
        for (a, b) in [((0.0, -r), (r, 0.0)), ((r, 0.0), (0.0, r)), ((0.0, r), (-r, 0.0)), ((-r, 0.0), (0.0, -r))] {
            d.0.push(Cmd::Line { x1: x + a.0, y1: y + a.1, x2: x + b.0, y2: y + b.1, width: 3.0, colour });
        }
        let unused = |name: &'static str| {
            if m.tag > 1 { format!("{} ({})", tr(name), tr("not used")) } else { tr(name).to_owned() }
        };
        let label = match m.kind {
            Kind::Spawn => unused("SPAWN"),
            Kind::Start => unused("START"),
            Kind::Finish => unused("FINISH"),
            // Without a finish line, the last checkpoint is the finish.
            Kind::Checkpoint if !has_finish && m.tag as usize == checkpoints => {
                format!("{} {}", tr("FINISH"), m.tag)
            }
            Kind::Checkpoint => format!("CP {}", m.tag),
        };
        d.text(x - 6.0 * label.chars().count() as f32 / 1.4, y - r - 24.0, 15.0, colour, label);
        d.text(x - 18.0, y + r + 4.0, 13.0, SOFT, format!("{:.0} m", m.distance));
    }
}

/// Every control, over the whole picture.
fn help(d: &mut Draw, wide: f32, zqsd: bool) {
    let (w, h) = (1100.0, 900.0);
    let (x, y) = ((wide - w) / 2.0, 70.0);
    d.rect(0.0, 0.0, wide, 1080.0, [6, 4, 16, 150]);
    d.panel(x, y, w, h);
    d.text(x + 30.0, y + 24.0, 28.0, WHITE, tr("CONTROLS"));
    d.text(x + w - 190.0, y + 32.0, 16.0, SOFT, tr("H closes this"));
    let fly = if zqsd { "ZQSD" } else { "WASD" };
    let tools_keys = if zqsd { "A Z E" } else { "Q W E" };
    let down_up = if zqsd { "A / E" } else { "Q / E" };
    let keyboard: [(&str, &str); 27] = [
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
        ("Ctrl + D / Del", "Duplicate / delete the selection"),
        ("Ctrl + Z / Y", "Undo / redo (Ctrl + Shift + Z too)"),
        ("Hierarchy", "Click selects, twice frames, cross deletes"),
        ("N / X / O", "Ground / freeze / collision"),
        ("U", "Undo"),
        ("F5 / F7 / F8 / F9", "Next scene / load it / scenes and race panels"),
        ("Ctrl + S", "Save the scene being edited"),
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

    /// The panels' state is shared: tests that click go one at a time.
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        static SERIAL: Mutex<()> = Mutex::new(());
        SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn the_objects_cover_the_research_numbers() {
        let total: usize = data::OBJECT_CATEGORIES.iter().map(|(_, o)| o.len()).sum();
        assert_eq!(data::OBJECT_CATEGORIES.len(), 19);
        assert_eq!(total, 4760);
    }

    #[test]
    fn the_scenes_panel_lists_selects_renames_deletes_and_asks_the_game() {
        let _serial = serial();
        let _g = crate::scenes::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("cptn-panel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        *crate::scenes::TEST_ROOT.lock().unwrap() = Some(root);
        let row = SceneRow { key: 5, pos: [0.0; 3], rot: [0.0; 3], frozen: true, collision: true };
        crate::scenes::write("Harbour", &[row, row, row]).unwrap();
        crate::scenes::write("Airport", &[row]).unwrap();
        {
            let mut sc = scenes();
            *sc = Scenes {
                open: false,
                current: None,
                list: Vec::new(),
                selected: 0,
                first: 0,
                naming: None,
                armed: None,
                clicked: None,
            };
        }
        let wide = 1920.0;
        // The scenes tab opens the panel; the scene being edited is a new one.
        assert_eq!(click(TAB_X + TAB_W + 8.0 + 20.0, TAB_Y + 10.0, wide), Click::Panel);
        assert!(panel_open() && over_list(CAT_X + 5.0, TOP + 5.0));
        assert_eq!(current_scene(), "Scene 1");
        // Unsaved current on top, then the files by name.
        let names: Vec<String> = scenes().list.iter().map(|s| s.name.clone()).collect();
        assert_eq!(names, ["Scene 1", "Airport", "Harbour"]);
        let line = |i: usize| TOP + HEAD + i as f32 * SC_ROW + 6.0;
        assert_eq!(selected_scene(), None, "the unsaved one has no file to load");
        // A click selects; the load button asks the game.
        assert_eq!(click(CAT_X + 100.0, line(2), wide), Click::Panel);
        assert_eq!(selected_scene().as_deref(), Some("Harbour"));
        let (bx, by, bw, bh) = sc_button_rect(0);
        assert_eq!(
            click(bx + bw / 2.0, by + bh / 2.0, wide),
            Click::Scene(SceneAct::Load("Harbour".into()))
        );
        let (bx, by, ..) = sc_button_rect(1);
        assert_eq!(click(bx + 5.0, by + 5.0, wide), Click::Scene(SceneAct::Add("Harbour".into())));
        let (bx, by, ..) = sc_button_rect(4);
        assert_eq!(click(bx + 5.0, by + 5.0, wide), Click::Scene(SceneAct::New));
        let (bx, by, ..) = sc_button_rect(2);
        assert_eq!(click(bx + 5.0, by + 5.0, wide), Click::Scene(SceneAct::Save));
        // Twice on a line loads it.
        assert_eq!(click(CAT_X + 100.0, line(1), wide), Click::Panel);
        assert_eq!(click(CAT_X + 100.0, line(1), wide), Click::Scene(SceneAct::Load("Airport".into())));
        // Rename: the name is typed, then taken.
        let (bx, by, ..) = sc_button_rect(5);
        assert_eq!(click(bx + 5.0, by + 5.0, wide), Click::Panel);
        assert!(naming_active() && editor_blocks_text());
        for _ in 0..8 {
            naming_back();
        }
        for c in "Old town".chars() {
            naming_type(c);
        }
        naming_type('/');
        assert_eq!(naming_enter(), None);
        assert!(!naming_active());
        assert!(crate::scenes::exists("Old town") && !crate::scenes::exists("Airport"));
        assert_eq!(selected_scene().as_deref(), Some("Old town"));
        // Save as: the game is asked, under the cleaned name.
        let (bx, by, ..) = sc_button_rect(3);
        click(bx + 5.0, by + 5.0, wide);
        for _ in 0..12 {
            naming_back();
        }
        for c in "My  race".chars() {
            naming_type(c);
        }
        assert_eq!(naming_enter(), Some(SceneAct::SaveAs("My race".into())));
        // Delete takes two clicks.
        let (bx, by, ..) = sc_button_rect(6);
        click(bx + 5.0, by + 5.0, wide);
        assert!(crate::scenes::exists("Old town"));
        click(bx + 5.0, by + 5.0, wide);
        assert!(!crate::scenes::exists("Old town"));
        // F5 walks the list; a click on the world closes nothing but is the world's.
        let before = scenes().selected;
        cycle_scene();
        assert_ne!(scenes().selected, before);
        assert_eq!(click(960.0, 540.0, wide), Click::World);
        // Back to the library.
        click(TAB_X + 20.0, TAB_Y + 10.0, wide);
        assert!(!panel_open());
        set_panel(false);
    }

    fn editor_blocks_text() -> bool {
        set_editor(true);
        let blocked = editor_blocks(i32::from(b'M')) && editor_blocks(0x1B);
        set_editor(false);
        blocked
    }

    #[test]
    fn the_race_page_and_panel_work() {
        let _serial = serial();
        use crate::race;
        let _race = race::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_panel(false);
        set_race_panel(false);
        // The library has a Race page with the two markers.
        assert_eq!(page_name(RACE), "Race");
        {
            let mut e = editor();
            e.page = RACE;
            e.row = 0;
        }
        assert_eq!(current_key(), Some(race::SPAWN_KEY));
        step_object(1);
        assert_eq!(current_key(), Some(race::START_KEY));
        step_object(1);
        assert_eq!(current_key(), Some(race::CHECKPOINT_KEY));
        step_object(1);
        assert_eq!(current_key(), Some(race::FINISH_KEY));
        step_object(-1);
        assert_eq!(current_key(), Some(race::CHECKPOINT_KEY));
        assert_eq!(name_of(race::CHECKPOINT_KEY), "Checkpoint");
        assert_eq!(category_of(race::SPAWN_KEY), "Race");
        // Every page of the library fits in the category list.
        let last = TOP + HEAD + (page_count() - 1) as f32 * CAT_ROW + CAT_ROW;
        assert!(last <= TOP + PANEL_H, "the last category is cut: {last} > {}", TOP + PANEL_H);
        // The third tab opens the race panel, which takes the list's place.
        let wide = 1920.0;
        let race_tab = TAB_X + 2.0 * (TAB_W + 8.0) + 20.0;
        assert_eq!(click(race_tab, TAB_Y + 10.0, wide), Click::Panel);
        assert!(race_open() && !panel_open() && over_list(CAT_X + 5.0, TOP + 5.0));
        assert_eq!(click(LIST_X + 40.0, TOP + HEAD + 4.0, wide), Click::Panel, "no model is picked behind it");
        // The buttons: a course is needed to start, a spawn point to go there.
        race::stop();
        race::publish(race::Course::default());
        let button = |i: usize| {
            let (bx, by, ..) = sc_button_rect(i);
            (bx + 5.0, by + 5.0)
        };
        let (x, y) = button(0);
        assert_eq!(click(x, y, wide), Click::Panel, "no checkpoint: Start does nothing");
        race::publish(race::Course {
            spawn: Some(race::Spot { pos: [0.0; 3], yaw: 0.0 }),
            checkpoints: vec![[10.0, 0.0, 0.0]],
            ..race::Course::default()
        });
        assert_eq!(click(x, y, wide), Click::Race(RaceAct::Start));
        let (x2, y2) = button(2);
        assert_eq!(click(x2, y2, wide), Click::Race(RaceAct::GoSpawn));
        let laps = race::laps();
        let (x4, y4) = button(5);
        assert_eq!(click(x4, y4, wide), Click::Panel);
        assert_eq!(race::laps(), laps + 1);
        let (x3, y3) = button(4);
        click(x3, y3, wide);
        assert_eq!(race::laps(), laps);
        let radius = race::radius();
        let (x6, y6) = button(7);
        click(x6, y6, wide);
        assert_eq!(race::radius(), radius + 2.0);
        let (x5, y5) = button(6);
        click(x5, y5, wide);
        assert_eq!(race::radius(), radius);
        // Stop works while a race is on.
        let (xs, ys) = button(1);
        assert_eq!(race::start().is_ok(), true);
        assert_eq!(click(xs, ys, wide), Click::Panel);
        assert!(!race::active());
        // The scenes tab takes over, and the first tab closes both.
        click(TAB_X + (TAB_W + 8.0) + 20.0, TAB_Y + 10.0, wide);
        assert!(panel_open() && !race_open());
        set_race_panel(true);
        assert!(race_open() && !panel_open());
        click(TAB_X + 20.0, TAB_Y + 10.0, wide);
        assert!(!race_open() && !panel_open());
        // A marker's hierarchy name.
        let row = |key, tag| HierRow { uid: 1, key, selected: false, hidden: false, tag };
        assert_eq!(hier_label(&row(race::CHECKPOINT_KEY, 3)), "Checkpoint 3");
        assert_eq!(hier_label(&row(race::SPAWN_KEY, 1)), "Spawn / TP point");
        assert_eq!(hier_label(&row(race::SPAWN_KEY, 2)), "Spawn / TP point (not used)");
        assert_eq!(hier_label(&row(race::START_KEY, 1)), "Start line");
        assert_eq!(hier_label(&row(race::FINISH_KEY, 2)), "Finish line (not used)");
        assert_eq!(hier_label(&row(0x1234, 0)), "?");
        race::publish(race::Course::default());
        {
            let mut e = editor();
            e.page = FIXED_PAGES;
            e.row = 0;
        }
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
        let _serial = serial();
        assert_eq!(click(960.0, 540.0, 1920.0), Click::World);
        assert_eq!(click(CAT_X + 10.0, TOP + 10.0, 1920.0), Click::Panel);
        assert_eq!(click(1900.0, TOP + 10.0, 1920.0), Click::Panel);
    }

    #[test]
    fn a_click_on_a_row_picks_it_and_the_tool_bar_changes_the_tool() {
        let _serial = serial();
        {
            let mut e = editor();
            e.page = FIXED_PAGES;
            e.row = 0;
        }
        assert_eq!(click(LIST_X + 40.0, TOP + HEAD + 4.0, 1920.0), Click::Pick);
        assert!(current_key().is_some());
        // The tool bar: the third button is the rotation.
        let rotate = right_x(1920.0) + 12.0 + 2.0 * (TB_BTN_W + TB_GAP) + 10.0;
        assert_eq!(click(rotate, TB_Y + 40.0, 1920.0), Click::Panel);
        assert_eq!(tool(), 2);
        set_tool(1);
        assert!(over_list(LIST_X + 5.0, TOP + 5.0) && !over_list(960.0, 540.0));
    }

    fn selected_view() -> View {
        View {
            selected: Some(Selected {
                number: 1,
                key: 0x10,
                pos: [10.0, 20.5, 3.0],
                rot: [0.0, 0.0, 90.0],
                frozen: false,
                collision: true,
            }),
            objects: vec![HierRow { uid: 1, key: 0x11, selected: true, hidden: false, tag: 0 }],
            ..View::default()
        }
    }

    #[test]
    fn the_selection_values_are_typed_and_its_switches_flip() {
        let _serial = serial();
        let wide = 1920.0;
        let rx = right_x(wide);
        field_cancel();
        publish_view(selected_view());
        let at = |field: usize| {
            let (x, y, w, h) = field_rect(rx, field);
            (x + w / 2.0, y + h / 2.0)
        };
        // Nothing is being typed; a click on X opens it with the value.
        assert!(!field_active());
        let (x, y) = at(0);
        assert_eq!(click(x, y, wide), Click::Panel);
        assert!(field_active());
        assert_eq!(editor().field.as_ref().unwrap().text, "10");
        // The text is the game's no more: the keys are the editor's.
        assert!(editor_blocks_text_keys());
        // The first key replaces the value; a comma is a point; the sign only first.
        for c in ['-', '3', ',', '5', '-', '.', '2'] {
            field_type(c);
        }
        assert_eq!(editor().field.as_ref().unwrap().text, "-3.52");
        field_back();
        assert_eq!(editor().field.as_ref().unwrap().text, "-3.5");
        field_commit(false);
        assert!(!field_active());
        assert_eq!(take_field_apply(), Some((0, -3.5)));
        assert_eq!(take_field_apply(), None, "only once");
        // Tab applies and opens the next one.
        let (x, y) = at(1);
        click(x, y, wide);
        field_type('7');
        field_commit(true);
        assert_eq!(take_field_apply(), Some((1, 7.0)));
        assert_eq!(editor().field.as_ref().map(|f| f.field), Some(2));
        field_cancel();
        assert_eq!(take_field_apply(), None, "cancelled: nothing applied");
        // A turn is in degrees, taken round the circle; the box picks the axis.
        let (x, y) = at(5);
        click(x, y, wide);
        assert_eq!(axis(), 2);
        field_type('4');
        field_type('5');
        field_type('0');
        field_commit(false);
        assert_eq!(take_field_apply(), Some((5, 90.0)));
        // Not a number, or out of range: nothing is applied.
        let (x, y) = at(0);
        click(x, y, wide);
        field_type('-');
        field_commit(false);
        assert_eq!(take_field_apply(), None);
        click(x, y, wide);
        for c in "99999".chars() {
            field_type(c);
        }
        field_commit(false);
        assert_eq!(take_field_apply(), None, "30 km away is out of the world");
        // A click away leaves the value as it was.
        click(x, y, wide);
        field_type('5');
        assert_eq!(click(960.0, 540.0, wide), Click::World);
        assert!(!field_active());
        assert_eq!(take_field_apply(), None);
        // The switches.
        let (fx, fy, fw, fh) = flag_rect(rx, Flag::Frozen);
        assert_eq!(click(fx + fw / 2.0, fy + fh / 2.0, wide), Click::Inspect(Flag::Frozen));
        let (fx, fy, fw, fh) = flag_rect(rx, Flag::Collision);
        assert_eq!(click(fx + fw / 2.0, fy + fh / 2.0, wide), Click::Inspect(Flag::Collision));
        // With nothing selected they are not there.
        publish_view(View::default());
        assert_eq!(click(fx + fw / 2.0, fy + fh / 2.0, wide), Click::Panel);
        assert!(!field_active());
        let (x, y) = at(0);
        click(x, y, wide);
        assert!(!field_active(), "no selection: no value to type");
        // No two boxes overlap, and none leaves the inspector.
        let boxes: Vec<_> = (0..6).map(|f| field_rect(rx, f)).collect();
        for (i, a) in boxes.iter().enumerate() {
            assert!(a.0 >= rx && a.0 + a.2 <= rx + INSPECT_W && a.1 + a.3 <= TOP + INSPECT_H);
            for b in &boxes[i + 1..] {
                let apart = a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1;
                assert!(apart, "{a:?} {b:?}");
            }
        }
        for f in [Flag::Frozen, Flag::Collision] {
            let r = flag_rect(rx, f);
            assert!(r.1 + r.3 <= TOP + INSPECT_H);
        }
    }

    fn editor_blocks_text_keys() -> bool {
        set_editor(true);
        let blocked = [i32::from(b'5'), 0xBE, 0x6E, 0xBD, 0x08, 0x0D, 0x1B, 0x09].into_iter().all(editor_blocks);
        set_editor(false);
        blocked
    }

    fn scene_of(n: u32) -> View {
        View {
            objects: (1..=n)
                .map(|uid| HierRow { uid, key: 0x10 + u64::from(uid), selected: uid == 2, hidden: false, tag: 0 })
                .collect(),
            can_undo: true,
            ..View::default()
        }
    }

    #[test]
    fn the_hierarchy_selects_frames_hides_deletes_and_follows_the_selection() {
        let _serial = serial();
        let wide = 1920.0;
        let rx = right_x(wide);
        let line = |i: usize| HIER_Y + HEAD + i as f32 * HIER_ROW + 6.0;
        publish_view(scene_of(40));
        // The selected object (the second) is in view.
        assert_eq!(editor().hier_first, 0);
        assert_eq!(click(rx + 100.0, line(4), wide), Click::Hierarchy(HierAct::Select(5)));
        // Again at once: the camera goes to it.
        assert_eq!(click(rx + 100.0, line(4), wide), Click::Hierarchy(HierAct::Focus(5)));
        assert_eq!(click(rx + 100.0, line(4), wide), Click::Hierarchy(HierAct::Select(5)));
        assert_eq!(click(rx + 20.0, line(1), wide), Click::Hierarchy(HierAct::Hide(2)));
        assert_eq!(click(rx + INSPECT_W - 20.0, line(0), wide), Click::Hierarchy(HierAct::Delete(1)));
        // Scrolled: the lines move.
        scroll_hierarchy(10);
        assert_eq!(click(rx + 100.0, line(0), wide), Click::Hierarchy(HierAct::Select(11)));
        scroll_hierarchy(1000);
        assert_eq!(editor().hier_first, 40 - HIER_ROWS);
        scroll_hierarchy(-1000);
        assert_eq!(editor().hier_first, 0);
        // A selection out of view brings the list to it.
        let mut far = scene_of(40);
        far.objects[1].selected = false;
        far.objects[30].selected = true;
        publish_view(far);
        let first = editor().hier_first;
        assert_eq!(first, 30 + 1 - HIER_ROWS);
        // Under the last line: nothing.
        publish_view(scene_of(3));
        assert_eq!(click(rx + 100.0, line(5), wide), Click::Panel);
        // The buttons: undo is on, redo is not.
        let (bx, by, bw, _) = foot_rect(wide, 2);
        assert_eq!(click(bx + bw / 2.0, by + 8.0, wide), Click::Hierarchy(HierAct::Undo));
        let (bx, by, bw, _) = foot_rect(wide, 3);
        assert_eq!(click(bx + bw / 2.0, by + 8.0, wide), Click::Panel);
        // The hierarchy is no click for the world, the wheel is its own.
        assert!(!in_world(rx + 50.0, HIER_Y + 100.0, wide) && over_hierarchy(rx + 50.0, HIER_Y + 100.0, wide));
        assert!(in_world(rx - 20.0, HIER_Y + 100.0, wide));
        publish_view(View::default());
    }

    #[test]
    fn the_hierarchy_fits_above_the_context_bar() {
        let _serial = serial();
        assert!(HIER_Y + HIER_H < BAR_Y);
        assert!(TB_Y + TB_H < TOP);
        assert!(TOP + INSPECT_H < HIER_Y);
    }

    #[test]
    fn the_editor_reads_its_tool_keys() {
        for vk in [b'Q', b'W', b'E', 0x6B, 0x6D, b'D', b'Y', b'Z'] {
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
