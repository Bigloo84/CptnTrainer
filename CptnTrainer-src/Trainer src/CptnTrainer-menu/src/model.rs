// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The menu's model, with no drawing and no game in it: pages, items, values, the inputs, and
//! the `Menu` that navigates them.
//!
//! ============================================================================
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

/// An item's name, by which the backend knows it.
pub type Id = &'static str;

/// What an item is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Opens the page of that index.
    Submenu(usize),
    /// On or off; Left turns it off, Right on (Enter still flips it).
    Toggle,
    /// A number between `min` and `max`, moved by `step` with Left and
    /// Right, applied at once.
    Number {
        min: f64,
        max: f64,
        step: f64,
        decimals: u8,
        suffix: &'static str,
    },
    /// One of these, cycled with Left and Right (round), applied at once.
    Choice(&'static [&'static str]),
    /// Does something once, on Enter.
    Action,
}

/// One line of a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: Id,
    pub label: &'static str,
    /// The line under the menu while the item is selected.
    pub help: &'static str,
    pub kind: Kind,
}

impl Item {
    pub const fn new(id: Id, label: &'static str, help: &'static str, kind: Kind) -> Item {
        Item {
            id,
            label,
            help,
            kind,
        }
    }
}

/// A page: its caption (in the bar under the banner) and its items.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub title: &'static str,
    pub items: Vec<Item>,
}

/// An item's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Number(f64),
    Index(usize),
    /// An action's (or a submenu's): nothing.
    None,
}

/// Holds the values and does what the items ask.
pub trait Backend {
    /// The value item `id` shows now.
    fn value(&self, id: Id) -> Value;
    /// Item `id` was given `value` (a flipped toggle, a moved number, a
    /// chosen option, `Value::None` for an action). `Ok` with an optional
    /// line to show, or `Err` with why it did not happen.
    fn set(&mut self, id: Id, value: Value) -> Result<Option<String>, String>;
    /// `Err` with the reason when item `id` cannot work in this build or run
    /// (it is shown dimmed, and selecting it shows the reason).
    fn available(&self, id: Id) -> Result<(), String>;
    /// Text shown after item `id`'s label (a done mark on a collection
    /// spot); none for most items.
    fn label_suffix(&self, _id: Id) -> Option<String> {
        None
    }
    /// Left/Right reached item `id`: fetch what the scroll needs
    /// (the wallet's memory scan runs here, once).
    fn wake(&self, _id: Id) {}
    /// Whether item `id`'s number or choice waits for Select: its
    /// arrows only move a pick shown on the row and Enter applies it —
    /// the big one-shot grants (attributes, cash, relationship) where a
    /// held arrow would fire a request per repeat. Everything else
    /// answers the arrows at once. Default: live.
    fn confirm(&self, _id: Id) -> bool {
        false
    }
    /// Whether item `id` takes a typed name (F2, or Enter on a rename
    /// action, opens the text entry for it).
    fn renamable(&self, _id: Id) -> bool {
        false
    }
    /// Item `id` was given the typed `name`.
    fn rename(&mut self, _id: Id, _name: &str) -> Result<Option<String>, String> {
        Err("this row takes no name".into())
    }
}

/// The main menu's search row: Enter opens the search entry (the pad's
/// way in; the keyboard has Ctrl+F anywhere).
pub const SEARCH_ID: Id = "menu.search";
/// The Settings row that empties the favourites.
pub const FAV_CLEAR_ID: Id = "menu.favourites_clear";
/// The main menu's favourites row: Enter opens the favourites page.
pub const FAV_ID: Id = "menu.favourites";
/// The star a favourite wears before its label.
const STAR: &str = "\u{2605} ";
/// The flag a pinned row wears before its label, after the favourite's
/// star: its value is kept in the settings file and applied back at the
/// next start.
const PIN: &str = "\u{2690} ";
/// The search results' page, outside the page list.
const SEARCH_PAGE: usize = usize::MAX;
/// The favourites' page, outside the page list too.
const FAV_PAGE: usize = usize::MAX - 1;
/// The most results one search lists.
const MAX_HITS: usize = 80;
/// The longest typed text.
const MAX_TEXT: usize = 32;

/// What the text entry is typing.
#[derive(Clone, Debug, PartialEq)]
enum EntryKind {
    Search,
    Rename(Id),
}

/// The text entry: what it is for and the text so far. Typing is the
/// keyboard's — the pad opens and closes entries but does not write.
/// A rename keeps its row's label so the window can say what is named.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    kind: EntryKind,
    text: String,
    label: String,
}

/// What the player asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Input {
    /// Open or close the menu.
    Toggle,
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
}

/// Where the cursor is on one page of the stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cursor {
    page: usize,
    selected: usize,
    /// The first item shown.
    scroll: usize,
}

/// What a row shows on its right.
#[derive(Clone, Debug, PartialEq)]
pub enum Right {
    Nothing,
    /// `>`: the item opens a page.
    Submenu,
    /// A box, filled when on.
    Toggle(bool),
    /// A number or an option, between `<` and `>` while selected.
    Value(String),
}

/// A number row's slider data: the PC layout draws it as a track the
/// mouse drags, the value read live.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slider {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub value: f64,
}

impl Slider {
    /// Where the value sits on the track, 0 to 1.
    pub fn fraction(&self) -> f64 {
        if self.max > self.min {
            ((self.value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The value at `fraction` (0 to 1) on the track, on the step grid.
    pub fn at(&self, fraction: f64) -> f64 {
        let v = self.min + fraction.clamp(0.0, 1.0) * (self.max - self.min);
        ((v / self.step).round() * self.step).clamp(self.min, self.max)
    }
}

/// One row as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub right: Right,
    /// Dimmed when not.
    pub enabled: bool,
    /// The number rows' slider data (the PC layout's tracks); none for
    /// everything else.
    pub slider: Option<Slider>,
    /// A submenu row's icon, keyed on the untranslated item id — never
    /// on the label, which the language rewrites.
    pub icon: Option<crate::vector::Icon>,
}

/// Where the mouse is on the PC layout, answered by the hit test and
/// handed to the menu's mouse operations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PcHit {
    Nothing,
    /// The header's back chevron.
    Back,
    /// A rail category, its index among the first page's submenu items.
    Rail(usize),
    /// A visible row (its index among the rows shown).
    Row(usize),
    /// A visible row's slider track, the fraction the mouse is at.
    Slider(usize, f64),
    /// The page arrows under the rows: up (false) or down (true).
    Page(bool),
    /// The search bar at the top of the content column.
    Search,
}

/// A parent-category button on the New layout's left rail: its label
/// and whether it is the open category.
#[derive(Clone, Debug, PartialEq)]
pub struct RailEntry {
    pub label: String,
    pub active: bool,
    /// Keyed on the item id, language-proof.
    pub icon: crate::vector::Icon,
}

/// Everything there is to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// The caption on the left of the bar under the banner.
    pub caption: String,
    /// `selected / count` on its right.
    pub counter: String,
    /// A one-time note in the middle of the bar (the first-open welcome);
    /// `None` once it has been seen.
    pub notice: Option<String>,
    /// The rows shown (at most [`Menu::visible`]).
    pub rows: Vec<Row>,
    /// Which of them is selected.
    pub highlight: usize,
    pub more_above: bool,
    pub more_below: bool,
    /// The line under the rows: the item's help, the backend's answer, or
    /// why the item is not available.
    pub footer: String,
    /// The footer is a refusal.
    pub footer_warns: bool,
    /// How deep the cursor is (0: the first page).
    pub depth: usize,
    /// The page shown and its first row: when either changes the
    /// highlight jumps instead of sliding.
    pub page: usize,
    pub scroll: usize,
    /// The New layout's left rail: every top-level category on the
    /// first page, only the open one inside a category.
    pub rail: Vec<RailEntry>,
    /// The PC layout's sidebar: every top-level category, the open one
    /// marked active.
    pub categories: Vec<RailEntry>,
    /// The text entry while one is open: what is typed, and whether
    /// it is a rename.
    pub entry: Option<String>,
    pub entry_rename: bool,
    /// The selected row's picture key (a vehicle's thumbnail), when it
    /// has one — the New PC layout shows it beside the row.
    pub preview: Option<Id>,
}

/// The menu: its pages and where the cursor is.
pub struct Menu {
    pages: Vec<Page>,
    stack: Vec<Cursor>,
    open: bool,
    /// Rows shown at once.
    visible: usize,
    /// The backend's last answer, until the cursor moves.
    message: Option<(String, bool)>,
    /// The welcome note, until it has been shown (the bar's middle).
    notice: Option<String>,
    /// A confirmed item's number or choice picked with Left and Right
    /// but not yet sent: Enter (Select) applies it. Per item, so
    /// leaving the row keeps the pick.
    drafts: std::collections::HashMap<Id, Value>,
    /// The New PC slider being dragged: the number shown while the
    /// mouse holds it, sent only when it lets go.
    preview: Option<(Id, Value)>,
    /// The text entry (search or rename), while open.
    entry: Option<Entry>,
    /// The search results: the matched items and the page each is from.
    results: Page,
    hits_from: Vec<usize>,
    /// The pages the current search is scoped to: the section the
    /// searcher sits in and every page under it, captured when the
    /// search opens. Empty means the whole menu.
    search_scope: Vec<usize>,
    /// The favourites' own page: the starred items and the page each
    /// is from, rebuilt when the page opens or a star moves.
    fav_results: Page,
    /// The favourites: first on their page, starred. `home` is every
    /// page's own order, kept so a row given back goes home.
    favourites: std::collections::HashSet<Id>,
    home: Vec<Vec<Id>>,
    fav_changed: bool,
}

impl Menu {
    /// A closed menu on `pages[0]`, showing `visible` rows at once.
    pub fn new(pages: Vec<Page>, visible: usize) -> Menu {
        assert!(!pages.is_empty(), "a menu has a first page");
        Menu {
            pages,
            stack: vec![Cursor {
                page: 0,
                selected: 0,
                scroll: 0,
            }],
            open: false,
            visible: visible.max(1),
            message: None,
            notice: None,
            drafts: std::collections::HashMap::new(),
            preview: None,
            entry: None,
            results: Page {
                title: "Search",
                items: Vec::new(),
            },
            hits_from: Vec::new(),
            search_scope: Vec::new(),
            fav_results: Page {
                title: "Favourites",
                items: Vec::new(),
            },
            favourites: std::collections::HashSet::new(),
            home: Vec::new(),
            fav_changed: false,
        }
        .with_home()
    }

    fn with_home(mut self) -> Menu {
        self.home = self
            .pages
            .iter()
            .map(|p| p.items.iter().map(|i| i.id).collect())
            .collect();
        self
    }

    /// The favourites as the settings file left them.
    pub fn set_favourites(&mut self, ids: &[&str]) {
        let known: Vec<Id> = self
            .pages
            .iter()
            .flat_map(|p| p.items.iter().map(|i| i.id))
            .filter(|id| ids.contains(id))
            .collect();
        self.favourites = known.into_iter().collect();
        self.reorder();
    }

    /// The favourites, when they changed since the last ask (to save).
    pub fn take_favourites_changed(&mut self) -> Option<Vec<Id>> {
        if !std::mem::take(&mut self.fav_changed) {
            return None;
        }
        let mut v: Vec<Id> = self.favourites.iter().copied().collect();
        v.sort_unstable();
        Some(v)
    }

    /// F3 / the pad's right-stick click: the selected row in or out of the favourites.
    pub fn toggle_favourite(&mut self) -> bool {
        if !self.open || self.entry_typing() {
            return false;
        }
        let Some(id) = self
            .selected()
            .map(|i| i.id)
            .filter(|&id| id != SEARCH_ID && id != FAV_CLEAR_ID && id != FAV_ID)
        else {
            return false;
        };
        let added = self.favourites.insert(id);
        if !added {
            self.favourites.remove(id);
        }
        self.reorder();
        if self.stack.iter().any(|c| c.page == FAV_PAGE) {
            self.refresh_favourites_page();
        }
        self.fav_changed = true;
        self.message = Some((
            if added {
                "Added to favourites: it leads its page and is in the main menu's Favourites.".into()
            } else {
                "Removed from favourites.".into()
            },
            false,
        ));
        true
    }

    /// J / the pad's left-stick click: the selected row pinned or not.
    /// A pinned row's value lives in the settings file from then on —
    /// every later change follows it — and is applied back once the
    /// player is in the world at the next start. Parents and actions
    /// are out (no state of theirs exists), and the rows whose boot-time
    /// apply would be destructive or meaningless are denied by name.
    pub fn toggle_pin(&mut self, backend: &dyn Backend) -> bool {
        if !self.open || self.entry_typing() {
            return false;
        }
        let Some(item) = self.selected().cloned() else {
            return false;
        };
        if matches!(item.id, SEARCH_ID | FAV_CLEAR_ID | FAV_ID) {
            return false;
        }
        if matches!(item.kind, Kind::Submenu(_) | Kind::Action) || crate::pins::denied(item.id) {
            self.message = Some((
                crate::lang::tr("This row cannot be pinned: it has no setting to keep, or applying it at start would be unsafe.").into(),
                true,
            ));
            return true;
        }
        if crate::pins::is_pinned(item.id) {
            crate::pins::unpin(item.id);
            self.message = Some((
                crate::lang::tr("Pin removed: the row is no longer restored at start.").into(),
                false,
            ));
            return true;
        }
        // The value pinned is the live one, not a draft — a pick the
        // row still holds for Enter was never applied. A row without
        // one (a feature not there) has nothing to keep either.
        let value = backend.value(item.id);
        if matches!(value, Value::None) {
            self.message = Some((
                crate::lang::tr("This row cannot be pinned: it has no setting to keep, or applying it at start would be unsafe.").into(),
                true,
            ));
            return true;
        }
        crate::pins::pin(item.id, value);
        self.message = Some((
            crate::lang::tr("Pinned: the row's value is kept and restored at the next start.").into(),
            false,
        ));
        true
    }

    /// Every page: the favourites first, then the rest in the page's own
    /// order; each cursor stays on the row it was on.
    fn reorder(&mut self) {
        let picked: Vec<Option<Id>> = self
            .stack
            .iter()
            .map(|c| {
                (c.page != SEARCH_PAGE)
                    .then(|| {
                        self.pages
                            .get(c.page)
                            .and_then(|p| p.items.get(c.selected))
                            .map(|i| i.id)
                    })
                    .flatten()
            })
            .collect();
        for (pi, page) in self.pages.iter_mut().enumerate() {
            let home = self.home.get(pi);
            let at = |id: Id| {
                home.and_then(|h| h.iter().position(|&x| x == id))
                    .unwrap_or(usize::MAX)
            };
            let fav = &self.favourites;
            page.items.sort_by_key(|i| (!fav.contains(i.id), at(i.id)));
        }
        for (c, id) in self.stack.iter_mut().zip(picked) {
            if let Some(id) = id
                && let Some(i) = self
                    .pages
                    .get(c.page)
                    .and_then(|p| p.items.iter().position(|x| x.id == id))
            {
                c.selected = i;
            }
        }
        self.scroll_to_selection();
    }

    /// The note the bar shows until it is cleared (the first-open
    /// welcome; `None` again once seen).
    pub fn set_notice(&mut self, notice: Option<String>) {
        self.notice = notice;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Closes the menu without toggling it back open. Whether anything changed.
    pub fn close(&mut self) -> bool {
        if !self.open {
            return false;
        }
        self.close_entry();
        self.open = false;
        self.message = None;
        true
    }

    /// Replaces the pages (the Lua mods' pages come and go at a reload).
    /// Cursors on pages from `volatile` on are left (the stack pops back to
    /// the first page that is not one of those); the others stay where
    /// they were, kept inside their page.
    pub fn replace_pages(&mut self, pages: Vec<Page>, volatile: usize) {
        assert!(!pages.is_empty(), "a menu has a first page");
        self.close_entry();
        self.pages = pages;
        self.home = self
            .pages
            .iter()
            .map(|p| p.items.iter().map(|i| i.id).collect())
            .collect();
        self.reorder();
        while self.stack.len() > 1
            && self
                .stack
                .last()
                .is_some_and(|c| c.page >= volatile || c.page >= self.pages.len())
        {
            self.stack.pop();
        }
        for c in &mut self.stack {
            let count = self.pages.get(c.page).map_or(0, |p| p.items.len());
            c.selected = c.selected.min(count.saturating_sub(1));
            c.scroll = c.scroll.min(c.selected);
        }
        self.scroll_to_selection();
        self.message = None;
    }

    /// [`Menu::replace_pages`] for pages whose content changed in place
    /// (the shop after a fit): the player stays where they are as long as
    /// the page there is still the same page.
    pub fn refresh_pages(&mut self, pages: Vec<Page>, volatile: usize) {
        let titles: Vec<(usize, &'static str)> = self
            .stack
            .iter()
            .filter_map(|c| self.pages.get(c.page).map(|p| (c.page, p.title)))
            .collect();
        let same = titles
            .iter()
            .all(|&(i, title)| pages.get(i).is_some_and(|p| p.title == title));
        let volatile = if same { pages.len() } else { volatile };
        self.replace_pages(pages, volatile);
    }

    pub fn visible(&self) -> usize {
        self.visible
    }

    /// The page shown.
    pub fn page(&self) -> &Page {
        match self.cursor().page {
            SEARCH_PAGE => &self.results,
            FAV_PAGE => &self.fav_results,
            p => &self.pages[p],
        }
    }

    /// The selected item, if the page has any.
    pub fn selected(&self) -> Option<&Item> {
        self.page().items.get(self.cursor().selected)
    }

    /// The pages open, the first page first.
    pub fn depth(&self) -> usize {
        self.stack.len() - 1
    }

    fn cursor(&self) -> &Cursor {
        self.stack.last().expect("the stack keeps its first page")
    }

    fn cursor_mut(&mut self) -> &mut Cursor {
        self.stack
            .last_mut()
            .expect("the stack keeps its first page")
    }

    /// Applies `input`; whether anything changed (a redraw is due).
    pub fn handle(&mut self, input: Input, backend: &mut dyn Backend) -> bool {
        if input == Input::Toggle {
            self.close_entry();
            self.open = !self.open;
            self.message = if self.open {
                crate::crashguard::take_notice().map(|note| (note, false))
            } else {
                None
            };
            return true;
        }
        if !self.open {
            return false;
        }
        // A rename takes the keys: Enter keeps the name, Back drops it.
        if let Some(Entry {
            kind: EntryKind::Rename(id),
            text,
            ..
        }) = self.entry.clone()
        {
            match input {
                Input::Select => {
                    self.entry = None;
                    self.message = Some(match backend.rename(id, text.trim()) {
                        Ok(line) => (line.unwrap_or_else(|| "Renamed.".into()), false),
                        Err(why) => (why, true),
                    });
                }
                Input::Back => {
                    self.entry = None;
                    self.message = Some(("Rename cancelled.".into(), false));
                }
                _ => return false,
            }
            return true;
        }
        // Back out of the results closes the search.
        if input == Input::Back && self.cursor().page == SEARCH_PAGE {
            self.close_entry();
            self.message = None;
            return true;
        }
        let count = self.page().items.len();
        match input {
            Input::Toggle => unreachable!(),
            Input::Up | Input::Down => {
                if count == 0 {
                    return false;
                }
                let c = self.cursor_mut();
                c.selected = match input {
                    Input::Up => (c.selected + count - 1) % count,
                    _ => (c.selected + 1) % count,
                };
                self.scroll_to_selection();
                self.message = None;
                true
            }
            Input::Left | Input::Right => {
                let Some(item) = self.selected().cloned() else {
                    return false;
                };
                // The scroll's first move fetches what it needs (the
                // wallet's memory scan runs here, once).
                backend.wake(item.id);
                let forward = input == Input::Right;
                // Right opens a submenu like Select does; Left on a
                // row with no left-right pick goes back like Back.
                // Toggles, numbers and choices answer the arrows at
                // once: Right on/forward/up, Left off/back/down —
                // except the items the backend marks as confirmed,
                // whose arrows only move a pick Enter applies.
                match item.kind {
                    Kind::Submenu(page) if forward => {
                        if page < self.pages.len() {
                            self.stack.push(Cursor {
                                page,
                                selected: 0,
                                scroll: 0,
                            });
                            self.message = None;
                        }
                    }
                    Kind::Toggle => {
                        let on = matches!(backend.value(item.id), Value::Bool(true));
                        if on == forward {
                            return false;
                        }
                        self.apply(&item, Value::Bool(forward), backend);
                    }
                    Kind::Number { min, max, step, .. } => {
                        // The pick in progress when there is one, else
                        // the backend's value: confirmed items keep
                        // stepping from their draft.
                        let current = self.shown(&item, backend);
                        let Value::Number(v) = current else {
                            return false;
                        };
                        let v = if forward { v + step } else { v - step };
                        // Steps land on the grid, not on the sum's rounding error.
                        let v = (v / step).round() * step;
                        let value = Value::Number(v.clamp(min, max));
                        if value == current {
                            return false;
                        }
                        if backend.confirm(item.id) {
                            self.drafts.insert(item.id, value);
                            self.message = None;
                        } else {
                            self.apply(&item, value, backend);
                        }
                    }
                    Kind::Choice(options) => {
                        let current = self.shown(&item, backend);
                        let Value::Index(i) = current else {
                            return false;
                        };
                        if options.is_empty() {
                            return false;
                        }
                        let n = options.len();
                        let value = Value::Index(if forward {
                            (i + 1) % n
                        } else {
                            (i + n - 1) % n
                        });
                        if backend.confirm(item.id) {
                            self.drafts.insert(item.id, value);
                            self.message = None;
                        } else {
                            self.apply(&item, value, backend);
                        }
                    }
                    // Left on a page or an action is Back; Right on an
                    // action still waits for Select.
                    _ if !forward => {
                        if self.stack.len() > 1 {
                            self.stack.pop();
                        } else {
                            self.open = false;
                        }
                        self.message = None;
                    }
                    _ => return false,
                }
                true
            }
            Input::Select => {
                let Some(item) = self.selected().cloned() else {
                    return false;
                };
                match item.kind {
                    Kind::Submenu(page) => {
                        if page < self.pages.len() {
                            self.stack.push(Cursor {
                                page,
                                selected: 0,
                                scroll: 0,
                            });
                            self.message = None;
                        }
                    }
                    Kind::Toggle => {
                        let on = matches!(backend.value(item.id), Value::Bool(true));
                        self.apply(&item, Value::Bool(!on), backend);
                    }
                    Kind::Action if item.id == SEARCH_ID => {
                        self.search_open();
                    }
                    Kind::Action if item.id == FAV_ID => {
                        self.favourites_open();
                    }
                    Kind::Action if item.id == FAV_CLEAR_ID => {
                        self.favourites.clear();
                        self.reorder();
                        if self.stack.iter().any(|c| c.page == FAV_PAGE) {
                            self.refresh_favourites_page();
                        }
                        self.fav_changed = true;
                        self.message = Some((
                            "Favourites cleared: every page is back in its own order.".into(),
                            false,
                        ));
                    }
                    // Enter opens the rename window on the dedicated
                    // rename rows only: a saved slot's own row executes
                    // (the teleport, the character), F2 renames it.
                    Kind::Action if item.id.ends_with("slot_rename") && backend.renamable(item.id) => {
                        self.rename_open(item.id, &item.label);
                    }
                    Kind::Action => self.apply(&item, Value::None, backend),
                    // Confirmed items: Enter applies the picked value
                    // (or the backend's when nothing was picked). Live
                    // items already answered the arrows.
                    Kind::Number { .. } | Kind::Choice(_) => {
                        if backend.confirm(item.id) {
                            let value = self.shown(&item, backend);
                            self.drafts.remove(item.id);
                            self.apply(&item, value, backend);
                            // A save row's name is asked right after a
                            // successful save — not when the save failed.
                            let failed = matches!(&self.message, Some((_, true)));
                            if !failed && backend.renamable(item.id) {
                                // "Save position to slot" just wrote the
                                // picked number: the window names that slot.
                                let label = match value {
                                    Value::Number(n) => {
                                        format!("{} {}", item.label, n.round() as i32)
                                    }
                                    _ => item.label.to_owned(),
                                };
                                self.rename_open(item.id, &label);
                            }
                        }
                    }
                }
                true
            }
            Input::Back => {
                if self.stack.len() > 1 {
                    self.stack.pop();
                } else {
                    self.open = false;
                }
                self.message = None;
                true
            }
        }
    }

    /// The PC layout's hover: visible row `row` (its index among the
    /// rows shown) becomes the selection. Whether anything changed.
    pub fn mouse_hover(&mut self, row: usize) -> bool {
        if !self.open {
            return false;
        }
        let count = self.page().items.len();
        if count == 0 {
            return false;
        }
        let c = *self.cursor();
        let at = c.scroll + row;
        if at >= count || at == c.selected {
            return false;
        }
        self.cursor_mut().selected = at;
        self.scroll_to_selection();
        self.message = None;
        true
    }

    /// The PC layout's click on visible row `row`: the selection moves
    /// there and the item answers like Enter pressed it.
    pub fn mouse_click(&mut self, row: usize, backend: &mut dyn Backend) -> bool {
        let moved = self.mouse_hover(row);
        // A live choice has no Enter of its own: the click cycles it
        // forward, as Right does.
        let live_choice = self
            .selected()
            .is_some_and(|item| matches!(item.kind, Kind::Choice(_)) && !backend.confirm(item.id));
        let acted = self.handle(
            if live_choice {
                Input::Right
            } else {
                Input::Select
            },
            backend,
        );
        moved || acted
    }

    /// The PC layout's slider drag: visible row `row`'s number set to
    /// the track position `fraction` (0 to 1). Live items apply at
    /// once; confirmed ones keep the pick as a draft Enter applies.
    pub fn mouse_slider(&mut self, row: usize, fraction: f64, backend: &mut dyn Backend) -> bool {
        let previewed = self.preview.take().is_some();
        if !self.open {
            return previewed;
        }
        let moved = self.mouse_hover(row);
        let Some(item) = self.selected().cloned() else {
            return moved || previewed;
        };
        let Kind::Number { min, max, step, .. } = item.kind else {
            return moved || previewed;
        };
        backend.wake(item.id);
        let value = Value::Number(
            Slider {
                min,
                max,
                step,
                value: min,
            }
            .at(fraction),
        );
        if value == self.shown(&item, backend) {
            return moved || previewed;
        }
        if backend.confirm(item.id) {
            self.drafts.insert(item.id, value);
            self.message = None;
        } else {
            self.apply(&item, value, backend);
        }
        true
    }

    /// The PC layout's slider drag in progress: visible row `row`'s
    /// number shown at track position `fraction`, nothing sent — the
    /// release ([`Self::mouse_slider`]) applies it once.
    pub fn mouse_slider_preview(&mut self, row: usize, fraction: f64) -> bool {
        if !self.open {
            return false;
        }
        let moved = self.mouse_hover(row);
        let Some(item) = self.selected() else {
            return moved;
        };
        let Kind::Number { min, max, step, .. } = item.kind else {
            return moved;
        };
        let pick = (
            item.id,
            Value::Number(
                Slider {
                    min,
                    max,
                    step,
                    value: min,
                }
                .at(fraction),
            ),
        );
        if self.preview == Some(pick) {
            return moved;
        }
        self.preview = Some(pick);
        true
    }

    /// Drops a drag's shown number without sending it.
    pub fn cancel_preview(&mut self) -> bool {
        self.preview.take().is_some()
    }

    /// The PC layout's wheel: the page scrolls under a still selection
    /// — the rows move, the picked line does not change. Stops at the
    /// page's ends: no wrap, unlike the pad's arrows.
    pub fn mouse_wheel(&mut self, down: bool) -> bool {
        if !self.open {
            return false;
        }
        let count = self.page().items.len();
        if count == 0 {
            return false;
        }
        let max_scroll = count.saturating_sub(self.visible);
        let step = 3;
        let c = self.cursor_mut();
        let to = if down {
            (c.scroll + step).min(max_scroll)
        } else {
            c.scroll.saturating_sub(step)
        };
        if to == c.scroll {
            return false;
        }
        c.scroll = to;
        self.message = None;
        true
    }

    /// The PC layout's page arrows: the selection moves a screenful up
    /// or down, stopping at the page's ends (no wrap).
    pub fn mouse_page(&mut self, down: bool) -> bool {
        if !self.open {
            return false;
        }
        let count = self.page().items.len();
        if count == 0 {
            return false;
        }
        let jump = self.visible.saturating_sub(1).max(1);
        let c = self.cursor_mut();
        let to = if down {
            (c.selected + jump).min(count - 1)
        } else {
            c.selected.saturating_sub(jump)
        };
        if to == c.selected {
            return false;
        }
        c.selected = to;
        self.scroll_to_selection();
        self.message = None;
        true
    }

    /// The PC layout's rail click: category `index` (among the first
    /// page's submenu items) is entered from wherever the cursor is —
    /// the stack pops back to the first page, then into the category.
    pub fn mouse_category(&mut self, index: usize, backend: &mut dyn Backend) -> bool {
        if !self.open {
            return false;
        }
        self.close_entry();
        // On the first page the rail leads with the favourites: their
        // click opens the starred rows instead of a category.
        if self.stack.len() <= 1 {
            if index == 0 {
                return self.favourites_open();
            }
            return self.mouse_category_submenu(index - 1, backend);
        }
        self.mouse_category_submenu(index, backend)
    }

    fn mouse_category_submenu(&mut self, index: usize, backend: &mut dyn Backend) -> bool {
        let Some(pos) = self.pages[0]
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| matches!(item.kind, Kind::Submenu(_)))
            .nth(index)
            .map(|(i, _)| i)
        else {
            return false;
        };
        // Already inside this very category: nothing to do.
        if self.stack.len() > 1
            && matches!(self.pages[0].items[pos].kind, Kind::Submenu(p) if self.stack[1].page == p)
        {
            return false;
        }
        self.stack.truncate(1);
        self.stack[0].selected = pos;
        self.message = None;
        self.handle(Input::Select, backend)
    }

    /// Whether typed keys go to the text entry now: a rename, or the
    /// search while its results are the page shown.
    pub fn entry_typing(&self) -> bool {
        self.open
            && match &self.entry {
                Some(Entry {
                    kind: EntryKind::Rename(_),
                    ..
                }) => true,
                Some(_) => self.cursor().page == SEARCH_PAGE,
                None => false,
            }
    }

    /// Opens the search (Ctrl+F, the search row, the PC bar): the
    /// results page goes on top, empty until something is typed. Again
    /// while searching, it just comes back to the results.
    pub fn search_open(&mut self) -> bool {
        if !self.open {
            return false;
        }
        if matches!(
            self.entry,
            Some(Entry {
                kind: EntryKind::Search,
                ..
            })
        ) {
            while self.stack.len() > 1 && self.cursor().page != SEARCH_PAGE {
                self.stack.pop();
            }
            return true;
        }
        self.close_entry();
        self.entry = Some(Entry {
            kind: EntryKind::Search,
            text: String::new(),
            label: String::new(),
        });
        // The search scopes itself to the section it was opened in:
        // inside Vehicle only vehicle pages answer, at the main menu
        // everything does. The scope is the section's page plus every
        // page reachable under it.
        self.search_scope.clear();
        if self.stack.len() > 1 && self.cursor().page != SEARCH_PAGE {
            let root = self.stack[1].page;
            let mut scope = vec![root];
            let mut at = 0;
            while at < scope.len() {
                let pi = scope[at];
                at += 1;
                if let Some(page) = self.pages.get(pi) {
                    for item in &page.items {
                        if let Kind::Submenu(to) = item.kind {
                            if !scope.contains(&to) {
                                scope.push(to);
                            }
                        }
                    }
                }
            }
            self.search_scope = scope;
        }
        self.refresh_results();
        self.stack.push(Cursor {
            page: SEARCH_PAGE,
            selected: 0,
            scroll: 0,
        });
        self.message = None;
        true
    }

    /// The favourites page: every starred row in its page's order,
    /// live like a search result. Opens even empty — the footer there
    /// says how a row is starred.
    pub fn favourites_open(&mut self) -> bool {
        if !self.open {
            return false;
        }
        self.refresh_favourites_page();
        if self.cursor().page != FAV_PAGE {
            self.stack.push(Cursor {
                page: FAV_PAGE,
                selected: 0,
                scroll: 0,
            });
        }
        self.message = None;
        true
    }

    /// The favourites' page rebuilt from the stars: the menu's page
    /// order, then each page's own row order.
    fn refresh_favourites_page(&mut self) {
        self.fav_results.items.clear();
        for page in &self.pages {
            for item in &page.items {
                if self.favourites.contains(item.id) {
                    self.fav_results.items.push(item.clone());
                }
            }
        }
        if self.cursor().page == FAV_PAGE {
            let count = self.fav_results.items.len();
            let c = self.cursor_mut();
            c.selected = c.selected.min(count.saturating_sub(1));
            c.scroll = c.scroll.min(c.selected);
        }
    }

    /// F2 on a row: its rename entry, when the row takes a name.
    pub fn rename_selected(&mut self, backend: &dyn Backend) -> bool {
        match self.selected() {
            Some(item) if self.open && backend.renamable(item.id) => {
                let id = item.id;
                let label = item.label.to_owned();
                self.rename_open(id, &label)
            }
            _ => false,
        }
    }

    fn rename_open(&mut self, id: Id, label: &str) -> bool {
        self.entry = Some(Entry {
            kind: EntryKind::Rename(id),
            text: String::new(),
            label: label.to_owned(),
        });
        self.message = None;
        true
    }

    /// A typed character.
    pub fn entry_char(&mut self, c: char) -> bool {
        if !self.entry_typing() || c.is_control() {
            return false;
        }
        let Some(e) = self.entry.as_mut() else {
            return false;
        };
        if e.text.chars().count() >= MAX_TEXT {
            return false;
        }
        e.text.push(c);
        self.after_edit();
        true
    }

    /// Backspace: whether there was something to delete (none: the
    /// caller goes back instead).
    pub fn entry_backspace(&mut self) -> bool {
        if !self.entry_typing() {
            return false;
        }
        let Some(e) = self.entry.as_mut() else {
            return false;
        };
        if e.text.pop().is_none() {
            return false;
        }
        self.after_edit();
        true
    }

    /// Escape: the entry closes (a search leaves its results page).
    pub fn entry_cancel(&mut self) -> bool {
        match &self.entry {
            Some(Entry {
                kind: EntryKind::Rename(_),
                ..
            }) => {
                self.entry = None;
                self.message = Some(("Rename cancelled.".into(), false));
                true
            }
            Some(_) => {
                self.close_entry();
                true
            }
            None => false,
        }
    }


    fn after_edit(&mut self) {
        self.message = None;
        if matches!(
            self.entry,
            Some(Entry {
                kind: EntryKind::Search,
                ..
            })
        ) {
            self.refresh_results();
            if let Some(c) = self.stack.last_mut().filter(|c| c.page == SEARCH_PAGE) {
                c.selected = 0;
                c.scroll = 0;
            }
        }
    }

    /// The entry gone, the search's pages off the stack.
    fn close_entry(&mut self) {
        self.entry = None;
        if let Some(at) = self.stack.iter().position(|c| c.page == SEARCH_PAGE) {
            self.stack.truncate(at.max(1));
        }
        self.results.items.clear();
        self.hits_from.clear();
    }

    /// The results for the typed text: every word in the label or the
    /// page's title, labels that start with it first.
    fn refresh_results(&mut self) {
        let query = self
            .entry
            .as_ref()
            .map(|e| e.text.to_lowercase())
            .unwrap_or_default();
        let query = query.trim().to_owned();
        let words: Vec<&str> = query.split_whitespace().collect();
        self.results.items.clear();
        self.hits_from.clear();
        if words.is_empty() {
            return;
        }
        let mut hits: Vec<(u8, usize, &Item)> = Vec::new();
        for (pi, page) in self.pages.iter().enumerate() {
            if !self.search_scope.is_empty() && !self.search_scope.contains(&pi) {
                continue;
            }
            let title = page.title.to_lowercase();
            for item in &page.items {
                if item.id == SEARCH_ID {
                    continue;
                }
                let label = item.label.to_lowercase();
                let rank = if label.starts_with(&query) || label.contains(&format!("] {query}")) {
                    0
                } else if words.iter().all(|w| label.contains(w)) {
                    1
                } else if words.iter().all(|w| label.contains(w) || title.contains(w)) {
                    2
                } else {
                    continue;
                };
                hits.push((rank, pi, item));
            }
        }
        hits.sort_by_key(|h| h.0);
        let picked: Vec<(usize, Item)> = hits
            .into_iter()
            .take(MAX_HITS)
            .map(|(_, pi, item)| (pi, item.clone()))
            .collect();
        for (pi, item) in picked {
            self.results.items.push(item);
            self.hits_from.push(pi);
        }
    }

    fn apply(&mut self, item: &Item, value: Value, backend: &mut dyn Backend) {
        let page = self.page().title.to_owned();
        Self::menu_log(format!("menu: {page} > {} = {value:?}", item.id));
        if let Err(why) = backend.available(item.id) {
            Self::menu_log(format!("menu:   not available: {why}"));
            self.message = Some((why, true));
            return;
        }
        let applied = backend.set(item.id, value);
        // A pinned row's value follows every change — written through
        // (debounced) so the next start restores what the player last
        // chose, not what the pin first captured.
        if applied.is_ok() {
            crate::pins::refresh(item.id, &value);
        }
        self.message = match applied {
            Ok(Some(line)) => {
                Self::menu_log(format!("menu:   {line}"));
                Some((line, false))
            }
            Ok(None) => None,
            Err(why) => {
                Self::menu_log(format!("menu:   {why}"));
                Some((why, true))
            }
        };
    }

    /// A menu press for `CptnTrainer.log`; silent under `cargo test`.
    fn menu_log(line: String) {
        #[cfg(not(test))]
        crate::game::log(&line);
        #[cfg(test)]
        let _ = line;
    }

    /// The value an item shows: a confirmed item's pick when there is
    /// one, else the backend's.
    fn shown(&self, item: &Item, backend: &dyn Backend) -> Value {
        if let Some((id, v)) = self.preview
            && id == item.id
        {
            return v;
        }
        self.drafts
            .get(item.id)
            .copied()
            .unwrap_or_else(|| backend.value(item.id))
    }

    /// Keeps the selected item among the rows shown.
    fn scroll_to_selection(&mut self) {
        let visible = self.visible;
        let c = self.cursor_mut();
        if c.selected < c.scroll {
            c.scroll = c.selected;
        } else if c.selected >= c.scroll + visible {
            c.scroll = c.selected + 1 - visible;
        }
    }

    /// What to draw.
    pub fn view(&self, backend: &dyn Backend) -> View {
        let c = *self.cursor();
        let page = self.page();
        let count = page.items.len();
        let end = (c.scroll + self.visible).min(count);
        let searching = c.page == SEARCH_PAGE;
        let rows = page.items[c.scroll.min(end)..end]
            .iter()
            .enumerate()
            .map(|(k, item)| {
                let value = self.shown(item, backend);
                let slider = match (&item.kind, &value) {
                    (&Kind::Number { min, max, step, .. }, &Value::Number(v)) => Some(Slider {
                        min,
                        max,
                        step,
                        value: v,
                    }),
                    _ => None,
                };
                let star = if self.favourites.contains(item.id) {
                    STAR
                } else {
                    ""
                };
                let pin = if crate::pins::is_pinned(item.id) {
                    PIN
                } else {
                    ""
                };
                let mut label = match backend.label_suffix(item.id) {
                    Some(suffix) => format!("{star}{pin}{}{suffix}", item.label),
                    None => format!("{star}{pin}{}", item.label),
                };
                // Only the search results wear their page's name:
                // a favourite is the player's own pick, its row
                // shows the bare label.
                let origin = if searching {
                    self.hits_from.get(c.scroll + k)
                } else {
                    None
                };
                if let Some(from) = origin.and_then(|&p| self.pages.get(p)) {
                    label = format!("{label}   \u{b7} {}", from.title);
                }
                Row {
                    label,
                    right: right(item, value),
                    enabled: backend.available(item.id).is_ok(),
                    slider,
                    icon: matches!(item.kind, Kind::Submenu(_))
                        .then(|| crate::vector::Icon::for_id(item.id)),
                }
            })
            .collect();
        let (footer, footer_warns) = match (&self.message, self.selected()) {
            (Some((line, warns)), _) => (line.clone(), *warns),
            (None, Some(item)) => match backend.available(item.id) {
                Ok(()) => (item.help.to_owned(), false),
                Err(why) => (why, true),
            },
            (None, None) if c.page == FAV_PAGE => (
                crate::lang::tr("No favourites yet: H on any row (or the pad's right-stick click) stars it — it leads its page and lands here.").into(),
                false,
            ),
            (None, None) if searching => (
                if self
                    .entry
                    .as_ref()
                    .is_some_and(|e| e.text.trim().is_empty())
                {
                    "Type to search every page; arrows pick a result, Enter opens it, Esc closes.".into()
                } else {
                    "Nothing found: fewer letters, or another word.".into()
                },
                false,
            ),
            (None, None) => (String::new(), false),
        };
        let (footer, footer_warns) = match &self.entry {
            Some(Entry { kind: EntryKind::Rename(_), label, .. }) if self.message.is_none() => (
                format!("Type the name for \"{label}\": Enter keeps it, Esc or B cancels, an empty name clears it."),
                false,
            ),
            _ => (footer, footer_warns),
        };
        let entry = self.entry.as_ref().map(|e| e.text.clone());
        let entry_rename = matches!(
            self.entry,
            Some(Entry {
                kind: EntryKind::Rename(_),
                ..
            })
        );
        // The PC layout's sidebar: every category, always, the open one
        // marked.
        let categories: Vec<RailEntry> = {
            let cur = self.stack.get(1).map(|c| c.page);
            self.pages[0]
                .items
                .iter()
                .filter_map(|item| match item.kind {
                    Kind::Submenu(page) => Some(RailEntry {
                        label: item.label.to_owned(),
                        active: cur == Some(page),
                        icon: crate::vector::Icon::for_id(item.id),
                    }),
                    _ => None,
                })
                .collect()
        };
        // The rail's categories: the first page's submenu items. Inside
        // one of them only that icon stays; back on the first page all
        // of them show again.
        let rail = {
            let cats: Vec<(String, usize, crate::vector::Icon)> = self.pages[0]
                .items
                .iter()
                .filter_map(|item| match item.kind {
                    Kind::Submenu(page) => Some((
                        item.label.to_owned(),
                        page,
                        crate::vector::Icon::for_id(item.id),
                    )),
                    _ => None,
                })
                .collect();
            let entries = if self.stack.len() > 1 {
                let cur = self.stack[1].page;
                let mut entries: Vec<RailEntry> = cats
                    .iter()
                    .filter(|(_, p, _)| *p == cur)
                    .map(|(l, _, icon)| RailEntry {
                        label: l.clone(),
                        active: true,
                        icon: *icon,
                    })
                    .collect();
                if entries.is_empty() {
                    entries.push(RailEntry {
                        label: self
                            .pages
                            .get(cur)
                            .map_or_else(String::new, |p| p.title.to_owned()),
                        active: true,
                        icon: crate::vector::Icon::Dot,
                    });
                }
                entries
            } else {
                // The favourites lead the rail, ahead of every
                // category — the starred rows are the user's own home.
                let mut entries = vec![RailEntry {
                    label: "Favourites".to_owned(),
                    active: false,
                    icon: crate::vector::Icon::House,
                }];
                entries.extend(cats.into_iter().map(|(l, _, icon)| RailEntry {
                    label: l,
                    active: false,
                    icon,
                }));
                entries
            };
            entries
        };
        let caption = match (&self.entry, searching) {
            (
                Some(Entry {
                    kind: EntryKind::Rename(_),
                    text,
                    ..
                }),
                _,
            ) => format!("RENAME: {text}_"),
            (Some(e), true) => format!("SEARCH: {}_", e.text),
            _ => page.title.to_uppercase(),
        };
        View {
            caption,
            counter: if count == 0 {
                "0 / 0".into()
            } else if searching {
                format!("{} / {count} found", c.selected + 1)
            } else {
                format!("{} / {}", c.selected + 1, count)
            },
            notice: self.notice.clone(),
            rows,
            // The wheel can scroll the selection out of sight: then no
            // row wears the band (usize::MAX), until the hover or the
            // keys bring one back.
            highlight: if c.selected >= c.scroll && c.selected < end {
                c.selected - c.scroll
            } else {
                usize::MAX
            },
            more_above: c.scroll > 0,
            more_below: end < count,
            footer,
            footer_warns,
            depth: self.depth(),
            page: c.page,
            scroll: c.scroll,
            rail,
            categories,
            entry,
            entry_rename,
            preview: self
                .selected()
                .map(|i| i.id)
                .filter(|id| crate::previews::has(id)),
        }
    }
}

/// The right side of an item's row.
fn right(item: &Item, value: Value) -> Right {
    match (&item.kind, value) {
        (Kind::Submenu(_), _) => Right::Submenu,
        (Kind::Toggle, Value::Bool(on)) => Right::Toggle(on),
        (Kind::Toggle, _) => Right::Toggle(false),
        (
            Kind::Number {
                decimals, suffix, ..
            },
            Value::Number(v),
        ) => Right::Value(format!("{v:.prec$}{suffix}", prec = usize::from(*decimals))),
        (Kind::Choice(options), Value::Index(i)) => {
            Right::Value(crate::lang::tr(options.get(i).copied().unwrap_or("?")).to_owned())
        }
        // A value the backend does not have (a feature not there).
        (Kind::Number { .. }, _) => Right::Value("--".into()),
        (Kind::Choice(options), _) => {
            Right::Value(crate::lang::tr(options.first().copied().unwrap_or("--")).to_owned())
        }
        _ => Right::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Values in a map; ids starting with `x` are not available.
    #[derive(Default)]
    struct Fake {
        values: HashMap<Id, Value>,
        done: Vec<(Id, Value)>,
        confirm: std::collections::HashSet<Id>,
    }

    impl Backend for Fake {
        fn value(&self, id: Id) -> Value {
            self.values.get(id).copied().unwrap_or(match id {
                "n" => Value::Number(1.0),
                "c" => Value::Index(0),
                "t" => Value::Bool(false),
                _ => Value::None,
            })
        }
        fn confirm(&self, id: Id) -> bool {
            self.confirm.contains(id)
        }
        fn set(&mut self, id: Id, value: Value) -> Result<Option<String>, String> {
            self.done.push((id, value));
            self.values.insert(id, value);
            Ok(if id == "a" { Some("done".into()) } else { None })
        }
        fn available(&self, id: Id) -> Result<(), String> {
            if id.starts_with('x') {
                Err("not yet".into())
            } else {
                Ok(())
            }
        }
    }

    const NUMBER: Kind = Kind::Number {
        min: 0.0,
        max: 2.0,
        step: 0.5,
        decimals: 1,
        suffix: "x",
    };

    fn menu() -> Menu {
        let main = Page {
            title: "Main",
            items: vec![
                Item::new("sub", "Sub", "opens", Kind::Submenu(1)),
                Item::new("t", "Toggle", "flips", Kind::Toggle),
                Item::new("n", "Number", "moves", NUMBER),
                Item::new(
                    "c",
                    "Choice",
                    "cycles",
                    Kind::Choice(&["one", "two", "three"]),
                ),
                Item::new("a", "Action", "acts", Kind::Action),
                Item::new("xa", "Missing", "absent", Kind::Action),
            ],
        };
        let sub = Page {
            title: "Sub",
            items: (0..12)
                .map(|_| Item::new("s", "Row", "", Kind::Action))
                .collect(),
        };
        let mut m = Menu::new(vec![main, sub], 5);
        m.handle(Input::Toggle, &mut Fake::default());
        m
    }

    #[test]
    fn toggle_opens_and_closes_and_keys_do_nothing_while_closed() {
        let mut b = Fake::default();
        let mut m = Menu::new(
            vec![Page {
                title: "P",
                items: vec![Item::new("t", "T", "", Kind::Toggle)],
            }],
            3,
        );
        assert!(!m.is_open());
        assert!(!m.handle(Input::Select, &mut b));
        assert!(b.done.is_empty());
        assert!(m.handle(Input::Toggle, &mut b));
        assert!(m.is_open());
        assert!(m.handle(Input::Toggle, &mut b));
        assert!(!m.is_open());
    }

    #[test]
    fn close_only_closes_an_open_menu_once() {
        let mut b = Fake::default();
        let mut m = Menu::new(
            vec![Page {
                title: "P",
                items: vec![Item::new("t", "T", "", Kind::Toggle)],
            }],
            3,
        );
        assert!(!m.close());
        m.handle(Input::Toggle, &mut b);
        assert!(m.close());
        assert!(!m.is_open());
        assert!(!m.close());
    }

    #[test]
    fn the_mouse_hovers_clicks_drags_and_pages() {
        let (mut m, mut b) = (menu(), Fake::default());
        // Hover moves the selection; the same row again changes nothing.
        assert!(m.mouse_hover(1));
        assert_eq!(m.selected().unwrap().id, "t");
        assert!(!m.mouse_hover(1));
        // A click on the toggle flips it, on the choice cycles it.
        assert!(m.mouse_click(1, &mut b));
        assert_eq!(b.values["t"], Value::Bool(true));
        m.mouse_click(3, &mut b);
        assert_eq!(b.values["c"], Value::Index(1));
        // The slider lands on the step grid, clamped; a confirmed
        // number only keeps a draft.
        assert!(m.mouse_slider(2, 0.8, &mut b));
        assert_eq!(b.values["n"], Value::Number(1.5));
        assert!(!m.mouse_slider(2, 0.76, &mut b), "same grid value");
        // A drag only shows its number; the release sends it once.
        assert!(m.mouse_slider_preview(2, 0.2));
        assert_eq!(b.values["n"], Value::Number(1.5));
        assert_eq!(m.view(&b).rows[2].slider.map(|s| s.value), Some(0.5));
        assert!(!m.mouse_slider_preview(2, 0.2), "same pick");
        assert!(m.mouse_slider(2, 0.2, &mut b));
        assert_eq!(b.values["n"], Value::Number(0.5));
        m.mouse_slider_preview(2, 0.9);
        assert!(m.cancel_preview());
        assert_eq!(m.view(&b).rows[2].slider.map(|s| s.value), Some(0.5));
        m.mouse_slider(2, 7.0, &mut b);
        assert_eq!(b.values["n"], Value::Number(2.0));
        b.confirm.insert("n");
        m.mouse_slider(2, 0.0, &mut b);
        assert_eq!(b.values["n"], Value::Number(2.0));
        assert_eq!(m.view(&b).rows[2].slider.map(|s| s.value), Some(0.0));
        // The category opens from anywhere; the sub page pages by
        // screenfuls without wrapping.
        assert!(m.mouse_category(1, &mut b));
        assert_eq!((m.depth(), m.page().title), (1, "Sub"));
        assert!(!m.mouse_category(0, &mut b), "already there");
        assert!(m.mouse_page(true));
        assert_eq!(m.view(&b).counter, "5 / 12");
        m.mouse_page(true);
        m.mouse_page(true);
        assert_eq!(m.view(&b).counter, "12 / 12");
        assert!(!m.mouse_page(true));
        assert!(m.view(&b).categories[0].active);
    }

    #[test]
    fn the_wheel_scrolls_the_page_not_the_selection() {
        let (mut m, mut b) = (menu(), Fake::default());
        m.mouse_category(1, &mut b);
        // The picked line is the sub page's first; scrolling leaves it
        // picked while the rows move under it.
        let picked = m.selected().unwrap().id.to_owned();
        assert!(m.mouse_wheel(true));
        let (scroll, selected) = {
            let c = *m.cursor();
            (c.scroll, c.selected)
        };
        assert_eq!(scroll, 3);
        assert_eq!(m.selected().unwrap().id, picked);
        let _ = selected;
        // Far enough down, the picked line leaves the sight: no row
        // wears the band.
        while m.mouse_wheel(true) {}
        let v = m.view(&b);
        assert_eq!(v.highlight, usize::MAX);
        assert!(!m.mouse_wheel(true), "the end does not wrap");
        // Back up, the band is on the picked line again once it shows.
        while m.mouse_wheel(false) {}
        let v = m.view(&b);
        assert_eq!(v.scroll, 0);
        assert_eq!(v.highlight, 0);
        assert!(!m.mouse_wheel(false), "the top does not wrap");
        // The hover picks what the scroll brought under the mouse.
        assert!(m.mouse_hover(2));
        let v = m.view(&b);
        assert_eq!(v.highlight, 2);
    }

    #[test]
    fn up_and_down_wrap_around() {
        let (mut m, mut b) = (menu(), Fake::default());
        m.handle(Input::Up, &mut b);
        assert_eq!(m.selected().unwrap().id, "xa");
        m.handle(Input::Down, &mut b);
        assert_eq!(m.selected().unwrap().id, "sub");
        m.handle(Input::Down, &mut b);
        assert_eq!(m.selected().unwrap().id, "t");
        assert_eq!(m.view(&b).counter, "2 / 6");
    }

    #[test]
    fn submenus_push_and_back_pops_then_closes() {
        let (mut m, mut b) = (menu(), Fake::default());
        m.handle(Input::Down, &mut b);
        m.handle(Input::Up, &mut b);
        m.handle(Input::Select, &mut b);
        assert_eq!(m.page().title, "Sub");
        assert_eq!(m.depth(), 1);
        m.handle(Input::Down, &mut b);
        m.handle(Input::Back, &mut b);
        // The first page's cursor is where it was.
        assert_eq!((m.page().title, m.selected().unwrap().id), ("Main", "sub"));
        assert!(m.is_open());
        m.handle(Input::Back, &mut b);
        assert!(!m.is_open());
        // Opened again, where it was left.
        m.handle(Input::Toggle, &mut b);
        assert_eq!(m.page().title, "Main");
    }

    #[test]
    fn scrolling_keeps_the_selection_in_view() {
        let (mut m, mut b) = (menu(), Fake::default());
        m.handle(Input::Select, &mut b);
        let v = m.view(&b);
        assert_eq!(
            (v.rows.len(), v.highlight, v.more_above, v.more_below),
            (5, 0, false, true)
        );
        for _ in 0..6 {
            m.handle(Input::Down, &mut b);
        }
        let v = m.view(&b);
        assert_eq!(
            (v.scroll, v.highlight, v.more_above, v.more_below),
            (2, 4, true, true)
        );
        assert_eq!(v.counter, "7 / 12");
        // Up from the top wraps to the last row, scrolled to the end.
        for _ in 0..6 {
            m.handle(Input::Up, &mut b);
        }
        m.handle(Input::Up, &mut b);
        let v = m.view(&b);
        assert_eq!(
            (v.scroll, v.highlight, v.more_below, v.counter.as_str()),
            (7, 4, false, "12 / 12")
        );
    }

    #[test]
    fn toggles_flip_and_show_their_state() {
        let (mut m, mut b) = (menu(), Fake::default());
        m.handle(Input::Down, &mut b);
        assert_eq!(m.view(&b).rows[1].right, Right::Toggle(false));
        // The arrows set it: Right on, Left off, no Select needed.
        m.handle(Input::Right, &mut b);
        assert_eq!(b.done, [("t", Value::Bool(true))]);
        assert_eq!(m.view(&b).rows[1].right, Right::Toggle(true));
        assert!(!m.handle(Input::Right, &mut b), "already on");
        m.handle(Input::Left, &mut b);
        assert_eq!(b.value("t"), Value::Bool(false));
        // Enter still flips it.
        m.handle(Input::Select, &mut b);
        assert_eq!(b.value("t"), Value::Bool(true));
    }

    #[test]
    fn numbers_step_and_apply_at_once() {
        let (mut m, mut b) = (menu(), Fake::default());
        m.handle(Input::Down, &mut b);
        m.handle(Input::Down, &mut b);
        assert_eq!(m.view(&b).rows[2].right, Right::Value("1.0x".into()));
        // Each arrow press is sent: no pick, no Enter.
        m.handle(Input::Right, &mut b);
        m.handle(Input::Right, &mut b);
        assert_eq!(
            b.done,
            [("n", Value::Number(1.5)), ("n", Value::Number(2.0))]
        );
        assert_eq!(b.value("n"), Value::Number(2.0));
        assert_eq!(m.view(&b).rows[2].right, Right::Value("2.0x".into()));
        // At the top the value cannot move and nothing is sent.
        assert!(!m.handle(Input::Right, &mut b));
        for _ in 0..10 {
            m.handle(Input::Left, &mut b);
        }
        assert_eq!(m.view(&b).rows[2].right, Right::Value("0.0x".into()));
        assert_eq!(b.value("n"), Value::Number(0.0));
        // Select has nothing left to apply on a number.
        let done = b.done.len();
        m.handle(Input::Select, &mut b);
        assert_eq!(b.done.len(), done);
    }

    #[test]
    fn confirmed_numbers_pick_with_the_arrows_and_apply_on_select() {
        let (mut m, mut b) = (menu(), Fake::default());
        b.confirm.insert("n");
        m.handle(Input::Down, &mut b);
        m.handle(Input::Down, &mut b);
        // The arrows only move the pick: nothing is sent, the row
        // shows it, and the next press steps from the pick.
        m.handle(Input::Right, &mut b);
        m.handle(Input::Right, &mut b);
        assert!(b.done.is_empty());
        assert_eq!(b.value("n"), Value::Number(1.0));
        assert_eq!(m.view(&b).rows[2].right, Right::Value("2.0x".into()));
        m.handle(Input::Select, &mut b);
        assert_eq!(b.done, [("n", Value::Number(2.0))]);
        assert_eq!(m.view(&b).rows[2].right, Right::Value("2.0x".into()));
    }

    #[test]
    fn right_opens_a_submenu_and_left_goes_back() {
        let (mut m, mut b) = (menu(), Fake::default());
        // On "Sub" (a submenu): Right enters it like Select.
        m.handle(Input::Right, &mut b);
        assert_eq!((m.depth(), m.page().title), (1, "Sub"));
        // Inside, rows are plain actions: Left pops back.
        m.handle(Input::Left, &mut b);
        assert_eq!((m.depth(), m.page().title), (0, "Main"));
        // On the main page Left closes the menu, like Back.
        m.handle(Input::Left, &mut b);
        assert!(!m.is_open());
        // Reopen, step to the toggle: Left still adjusts it (a
        // left-right pick), it does not go back.
        m.handle(Input::Toggle, &mut b);
        m.handle(Input::Down, &mut b);
        m.handle(Input::Left, &mut b);
        assert!(m.is_open());
        assert_eq!(m.view(&b).rows[1].right, Right::Toggle(false));
    }

    #[test]
    fn choices_cycle_round_and_apply_at_once() {
        let (mut m, mut b) = (menu(), Fake::default());
        for _ in 0..3 {
            m.handle(Input::Down, &mut b);
        }
        m.handle(Input::Left, &mut b);
        assert_eq!(b.done, [("c", Value::Index(2))]);
        assert_eq!(b.value("c"), Value::Index(2));
        assert_eq!(m.view(&b).rows[3].right, Right::Value("three".into()));
        m.handle(Input::Right, &mut b);
        m.handle(Input::Right, &mut b);
        assert_eq!(b.done.last(), Some(&("c", Value::Index(1))));
        assert_eq!(m.view(&b).rows[3].right, Right::Value("two".into()));
    }

    #[test]
    fn actions_answer_in_the_footer_until_the_cursor_moves() {
        let (mut m, mut b) = (menu(), Fake::default());
        for _ in 0..4 {
            m.handle(Input::Down, &mut b);
        }
        assert_eq!(m.view(&b).footer, "acts");
        m.handle(Input::Select, &mut b);
        assert_eq!(b.done, [("a", Value::None)]);
        assert_eq!(m.view(&b).footer, "done");
        m.handle(Input::Down, &mut b);
        let v = m.view(&b);
        // Not available: dimmed, and the footer says why.
        assert!(!v.rows[v.highlight].enabled);
        assert_eq!((v.footer.as_str(), v.footer_warns), ("not yet", true));
        m.handle(Input::Select, &mut b);
        assert_eq!(b.done.len(), 1, "an unavailable item is not run");
    }

    #[test]
    fn replaced_pages_pop_the_volatile_ones_and_keep_cursors_inside() {
        let (mut m, mut b) = (menu(), Fake::default());
        m.handle(Input::Select, &mut b);
        assert_eq!((m.depth(), m.page().title), (1, "Sub"));
        for _ in 0..9 {
            m.handle(Input::Down, &mut b);
        }
        // Page 1 is volatile and now shorter: back to the first page.
        let main = Page {
            title: "Main",
            items: vec![Item::new("sub", "Sub", "", Kind::Submenu(1))],
        };
        let sub = Page {
            title: "Sub",
            items: vec![Item::new("s", "Row", "", Kind::Action)],
        };
        m.replace_pages(vec![main.clone(), sub.clone()], 1);
        assert_eq!((m.depth(), m.page().title), (0, "Main"));
        assert_eq!(m.selected().unwrap().id, "sub");
        // A page that is not volatile stays, and the cursor is clamped.
        m.handle(Input::Select, &mut b);
        m.replace_pages(vec![main, sub], 5);
        assert_eq!((m.depth(), m.page().title), (1, "Sub"));
        // A page that is gone is popped whatever.
        let only = Page {
            title: "Only",
            items: vec![],
        };
        m.replace_pages(vec![only], 5);
        assert_eq!((m.depth(), m.page().title), (0, "Only"));
        assert!(m.selected().is_none());
        assert!(!m.handle(Input::Down, &mut b));
        assert_eq!(m.view(&b).counter, "0 / 0");
    }

    #[test]
    fn a_submenu_shows_a_chevron() {
        let (m, b) = (menu(), Fake::default());
        let v = m.view(&b);
        assert_eq!(v.rows[0].right, Right::Submenu);
        assert_eq!(v.caption, "MAIN");
        assert_eq!(v.rows[4].right, Right::Nothing);
    }

    #[test]
    fn pinning_a_toggle_marks_the_row_and_follows_its_value() {
        let _g = crate::pins::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::pins::clear();
        let (mut m, mut b) = (menu(), Fake::default());
        m.mouse_hover(1);
        assert_eq!(m.selected().unwrap().id, "t");
        assert!(m.toggle_pin(&b));
        assert!(crate::pins::is_pinned("t"));
        assert_eq!(crate::pins::get("t"), Some(Value::Bool(false)));
        // The flag glyph shows on the row.
        assert!(m.view(&b).rows[1].label.starts_with('\u{2690}'));
        // A change while pinned is written through.
        let item = Item::new("t", "Toggle", "flips", Kind::Toggle);
        m.apply(&item, Value::Bool(true), &mut b);
        assert_eq!(crate::pins::get("t"), Some(Value::Bool(true)));
        crate::pins::clear();
    }

    #[test]
    fn unpinning_removes_the_saved_value() {
        let _g = crate::pins::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::pins::clear();
        crate::pins::pin("t", Value::Bool(true));
        let (mut m, b) = (menu(), Fake::default());
        m.mouse_hover(1);
        assert!(m.toggle_pin(&b));
        assert!(!crate::pins::is_pinned("t"));
        assert_eq!(crate::pins::get("t"), None);
        crate::pins::clear();
    }

    #[test]
    fn choices_and_numbers_pin_their_own_value_kind() {
        let _g = crate::pins::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::pins::clear();
        let (mut m, b) = (menu(), Fake::default());
        m.mouse_hover(2);
        assert!(m.toggle_pin(&b));
        assert_eq!(crate::pins::get("n"), Some(Value::Number(1.0)));
        m.mouse_hover(3);
        assert!(m.toggle_pin(&b));
        assert_eq!(crate::pins::get("c"), Some(Value::Index(0)));
        crate::pins::clear();
    }

    #[test]
    fn parents_actions_and_denied_rows_refuse_the_pin() {
        let _g = crate::pins::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::pins::clear();
        let (mut m, b) = (menu(), Fake::default());
        // The selection starts on "sub" — a parent: refused, consumed.
        assert_eq!(m.selected().unwrap().id, "sub");
        assert!(m.toggle_pin(&b));
        assert!(!crate::pins::is_pinned("sub"));
        // The action — no state to keep.
        m.mouse_hover(4);
        assert!(m.toggle_pin(&b));
        assert!(!crate::pins::is_pinned("a"));
        // A pinnable kind under a denied id is refused all the same.
        let mut denied = Menu::new(
            vec![Page {
                title: "P",
                items: vec![Item::new("misc.record", "Record", "", Kind::Toggle)],
            }],
            3,
        );
        denied.handle(Input::Toggle, &mut Fake::default());
        assert!(denied.toggle_pin(&b));
        assert!(!crate::pins::is_pinned("misc.record"));
        crate::pins::clear();
    }
}
