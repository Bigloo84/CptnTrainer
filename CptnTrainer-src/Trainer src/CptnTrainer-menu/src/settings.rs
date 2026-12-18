// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The settings file (TOML): where it and the log live, its schema version, and the atomic
//! write-through every setting goes by.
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

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use toml::Table;

/// `%LOCALAPPDATA%\CptnTrainer\` — the trainer's whole folder. Under
/// `cargo test` a scratch folder instead: a test never reads — and never
/// migrates — the player's real settings.
#[cfg(not(test))]
pub fn dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("victory").join("CptnTrainer"))
        .unwrap_or_else(|| std::env::temp_dir().join("CptnTrainer-actions"))
}

/// The tests' scratch folder — see [`dir`]. One per test thread: the
/// harness runs every test on its own thread and thread ids are never
/// reused, so parallel tests can never scratch each other's files —
/// the shared folder made neighbours' `scratch_clean` eat live writes.
#[cfg(test)]
pub fn dir() -> PathBuf {
    let id = std::thread::current().id();
    std::env::temp_dir().join(format!("CptnTrainer-test-settings-{id:?}"))
}

/// `CptnTrainer-Setting.toml` inside [`dir`] — the structured settings.
pub fn settings_file() -> PathBuf {
    dir().join("CptnTrainer-Setting.toml")
}

/// `CptnTrainer-Setting.txt` inside [`dir`] — the retired flat format,
/// read once for the migration and renamed `.bak`.
fn legacy_file() -> PathBuf {
    dir().join("CptnTrainer-Setting.txt")
}

/// `CptnTrainer.log` inside [`dir`].
pub fn log_file() -> PathBuf {
    dir().join("CptnTrainer.log")
}

/// Whether the trainer writes its log at all (the Logs toggle; on until
/// the settings file says otherwise).
static LOGS: AtomicBool = AtomicBool::new(true);

/// The Logs toggle's state.
pub fn logs_on() -> bool {
    LOGS.load(Ordering::Relaxed)
}

/// Sets the Logs toggle (the caller saves).
pub fn set_logs(on: bool) {
    LOGS.store(on, Ordering::Relaxed);
}

/// The settings document's schema version: 2 is the TOML layout, the
/// flat `key=value` file being the unwritten version 1. Bumped when the
/// layout changes — the migration ladder reads it.
pub const SCHEMA_VERSION: i64 = 2;

/// The settings document — a TOML tree. Reads navigate it by dotted
/// path (`menu.scale`, `bodyshape.jason.controls.chest_fat`); writes go
/// through the same paths, unknown content rides along untouched so a
/// newer build's keys survive an older build's save.
pub struct Settings {
    doc: Table,
}

/// Serializes competing writers: the menu thread and the game thread
/// both write through, and a load-mutate-save interleaved would lose
/// the loser's edit.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

impl Settings {
    /// An empty document — every read falls back to its default.
    pub fn empty() -> Settings {
        Settings { doc: Table::new() }
    }

    /// The settings file, migrated if needed. Three doors: the TOML is
    /// there, it parses — corrupt files step aside as `.corrupt.bak`
    /// instead of dying with everything in them. Only the legacy flat
    /// file is there, it converts once and steps aside as `.bak`.
    /// Nothing, an empty document.
    pub fn load() -> Settings {
        let path = settings_file();
        if let Ok(text) = std::fs::read_to_string(&path) {
            match text.parse::<Table>() {
                Ok(doc) => return Settings { doc },
                Err(_) => {
                    let aside = path.with_file_name("CptnTrainer-Setting.corrupt.bak");
                    let _ = std::fs::rename(&path, &aside);
                    return Settings::empty();
                }
            }
        }
        let legacy = legacy_file();
        if let Ok(text) = std::fs::read_to_string(&legacy) {
            let pairs: Vec<(String, String)> = text
                .lines()
                .filter(|line| !line.trim_start().starts_with('#'))
                .filter_map(|line| {
                    let (key, value) = line.split_once('=')?;
                    Some((key.trim().to_owned(), value.trim().to_owned()))
                })
                .collect();
            let doc = migrate_legacy(&pairs);
            let settings = Settings { doc };
            settings.save();
            let aside = legacy.with_file_name("CptnTrainer-Setting.txt.bak");
            let _ = std::fs::rename(&legacy, &aside);
            return settings;
        }
        Settings::empty()
    }

    /// The raw value at a dotted path, if present.
    pub fn get(&self, path: &str) -> Option<&toml::Value> {
        let mut node = self.doc.get(path.split('.').next()?)?;
        for part in path.split('.').skip(1) {
            node = node.as_table()?.get(part)?;
        }
        Some(node)
    }

    /// A boolean at the path — tolerant of hand-edits: real booleans,
    /// the integers 1/0 and the strings "1"/"true"/"on" all count.
    pub fn boolean(&self, path: &str) -> bool {
        match self.get(path) {
            Some(toml::Value::Boolean(b)) => *b,
            Some(toml::Value::Integer(i)) => *i != 0,
            Some(toml::Value::String(s)) => matches!(s.as_str(), "1" | "true" | "on"),
            _ => false,
        }
    }

    /// An integer at the path, if it parses as one.
    pub fn integer(&self, path: &str) -> Option<i64> {
        match self.get(path) {
            Some(toml::Value::Integer(i)) => Some(*i),
            Some(toml::Value::Float(f)) => Some(*f as i64),
            Some(toml::Value::String(s)) => s.trim().parse().ok(),
            _ => None,
        }
    }

    /// A numeric setting that used to be a boolean: the integer wins
    /// when present, the boolean migrates to index 1.
    pub fn index_or_flag(&self, path: &str) -> usize {
        self.integer(path)
            .map(|i| i.max(0) as usize)
            .unwrap_or_else(|| usize::from(self.boolean(path)))
    }

    /// A float at the path, if it parses as one.
    pub fn number(&self, path: &str) -> Option<f64> {
        match self.get(path) {
            Some(toml::Value::Float(f)) => Some(*f),
            Some(toml::Value::Integer(i)) => Some(*i as f64),
            Some(toml::Value::String(s)) => s.trim().parse().ok(),
            _ => None,
        }
    }

    /// A string at the path.
    pub fn text(&self, path: &str) -> Option<&str> {
        self.get(path)?.as_str()
    }

    /// An array of strings at the path — non-strings drop out.
    pub fn strings(&self, path: &str) -> Vec<String> {
        match self.get(path) {
            Some(toml::Value::Array(items)) => items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// An array of floats at the path (the teleport positions).
    pub fn numbers(&self, path: &str) -> Vec<f64> {
        match self.get(path) {
            Some(toml::Value::Array(items)) => items
                .iter()
                .filter_map(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The table at a path, for iterating entries whose keys are data
    /// (the body base values' hex ids).
    pub fn table(&self, path: &str) -> Option<&Table> {
        self.get(path)?.as_table()
    }

    /// The value set at a dotted path — intermediate tables appear as
    /// needed.
    pub fn set(&mut self, path: &str, value: toml::Value) {
        let parts: Vec<&str> = path.split('.').collect();
        let mut node = &mut self.doc;
        for part in &parts[..parts.len() - 1] {
            let entry = node
                .entry(part.to_string())
                .or_insert_with(|| toml::Value::Table(Table::new()));
            if !entry.is_table() {
                // A hand-edit put a scalar where the layout needs a
                // table — the layout wins, the scalar is replaced.
                *entry = toml::Value::Table(Table::new());
            }
            node = entry.as_table_mut().unwrap_or_else(|| unreachable!());
        }
        node.insert(parts[parts.len() - 1].to_string(), value);
    }

    /// The path removed — a subtree if it names a table. Missing paths
    /// are a no-op.
    pub fn remove(&mut self, path: &str) {
        let parts: Vec<&str> = path.split('.').collect();
        let mut node = &mut self.doc;
        for part in &parts[..parts.len() - 1] {
            let Some(next) = node.get_mut(*part).and_then(|v| v.as_table_mut()) else {
                return;
            };
            node = next;
        }
        node.remove(parts[parts.len() - 1]);
    }

    /// The table at `path` replaced wholesale: the write-through passes
    /// rewrite a character's controls without touching the sibling base.
    pub fn replace_table(&mut self, path: &str, entries: Table) {
        self.remove(path);
        if !entries.is_empty() {
            self.set(path, toml::Value::Table(entries));
        }
    }

    /// The document serialized — `version` first, the sections in their
    /// insertion order behind it.
    pub fn serialize(&self) -> String {
        let mut doc = Table::new();
        doc.insert("version".to_string(), toml::Value::Integer(SCHEMA_VERSION));
        for (key, value) in &self.doc {
            if key != "version" {
                doc.insert(key.clone(), value.clone());
            }
        }
        let mut text = String::from("# CptnTrainer settings — https://github.com/CptnMathh/CptnTrainer\n");
        text.push_str(&toml::to_string(&doc).unwrap_or_default());
        text
    }

    /// The settings file written atomically: a sibling `.tmp` first,
    /// then the rename — a crash mid-write can never truncate the real
    /// file.
    pub fn save(&self) {
        let path = settings_file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // A serialization that comes back empty would truncate the file
        // to its header — writing nothing at all is the only acceptable
        // failure mode.
        let text = self.serialize();
        if text.lines().count() < 2 {
            return;
        }
        let tmp = path.with_file_name("CptnTrainer-Setting.toml.tmp");
        if std::fs::write(&tmp, text).is_err() {
            return;
        }
        replace_file(&tmp, &path);
    }
}

/// `tmp` renamed over `path` — on Windows the plain rename refuses an
/// existing target, so it goes through MoveFileExW.
fn replace_file(tmp: &PathBuf, path: &PathBuf) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
        let wide = |p: &PathBuf| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
        unsafe {
            let _ = MoveFileExW(
                wide(tmp).as_ptr(),
                wide(path).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            );
        }
    }
    #[cfg(not(windows))]
    {
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        let _ = std::fs::rename(tmp, path);
    }
}

/// One mutation written through: the file loaded fresh, mutated,
/// atomically saved — serialized against every other writer.
pub fn write_through(f: impl FnOnce(&mut Settings)) {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut settings = Settings::load();
    f(&mut settings);
    settings.save();
}

/// A boolean value for the document.
pub fn boolean(b: bool) -> toml::Value {
    toml::Value::Boolean(b)
}

/// An integer value for the document.
pub fn integer(i: i64) -> toml::Value {
    toml::Value::Integer(i)
}

/// A float value for the document.
pub fn float(f: f64) -> toml::Value {
    toml::Value::Float(f)
}

/// A string value for the document.
pub fn text(s: impl Into<String>) -> toml::Value {
    toml::Value::String(s.into())
}

/// ============================================================================
/// The legacy migration — the flat `key=value` file, once, into the tree.
/// ============================================================================

/// The legacy file's pairs as a TOML document. Every known key finds
/// its structured home; the retired keys drop; anything unknown lands
/// in `[legacy]` as a string — nothing is ever silently lost.
pub fn migrate_legacy(pairs: &[(String, String)]) -> Table {
    let mut settings = Settings::empty();
    let mut legacy = Table::new();

    let int_keys: [(&str, &str); 20] = [
        ("menu_top", "menu.top"),
        ("menu_side", "menu.side"),
        ("ui_layout", "ui.layout"),
        ("ui_toggle", "ui.toggle"),
        ("ui_palette", "ui.palette"),
        ("ui_banner", "ui.banner"),
        ("ui_opacity", "ui.opacity"),
        ("ui_density", "ui.density"),
        ("ui_preview_size", "ui.preview_size"),
        ("pad_input", "input.pad"),
        ("rec_fps", "input.rec_fps"),
        ("fps_panel", "input.fps_panel"),
        ("speedo", "speedo.mode"),
        ("speedo_style", "speedo.style"),
        ("speedo_colour", "speedo.colour"),
        ("speedo_text_colour", "speedo.text_colour"),
        ("speedo_units", "speedo.units"),
        ("speedo_refresh", "speedo.refresh"),
        ("esp_mode", "esp.mode"),
        ("esp_range", "esp.range"),
    ];
    let bool_keys: [(&str, &str); 9] = [
        ("details_panel", "menu.details_panel"),
        ("logs", "input.logs"),
        ("no_bars", "kept.no_bars"),
        ("weapons_anywhere", "kept.weapons_anywhere"),
        ("infinite_ammo", "kept.infinite_ammo"),
        ("first_person", "kept.first_person"),
        ("no_vignette", "kept.no_vignette"),
        ("clock_sync", "kept.clock_sync"),
        ("save_bodyswap", "body.save_swap"),
    ];

    let get = |k: &str| pairs.iter().find(|(key, _)| key == k).map(|(_, v)| v.trim());
    let consumed = |k: &str| -> bool {
        int_keys.iter().any(|(old, _)| *old == k)
            || bool_keys.iter().any(|(old, _)| *old == k)
            || matches!(
                k,
                "menu_scale"
                    | "w_clear_radius"
                    | "language"
                    | "favourites"
                    | "player_body"
                    | "fast_run"
                    | "super_strength"
                    | "auto_skip"
                    | "skip_cutscenes"
                    | "hide_hud"
                    | "auto_repair"
                    | "always_clean"
                    | "fly_speed"
                    | "guards_count"
                    | "ui_pc_anims"
                    | "restore_switchedbodyNPC"
                    | "bodyfat_j"
                    | "bodyfat_l"
                    | "bodymuscle_j"
                    | "bodymuscle_l"
            )
            || matches!(k, "ui_visual" | "ui_colors" | "ui_banner")
            || k.starts_with("pos")
            || k.starts_with("ped")
            || k.starts_with("tp_save_")
            || k.starts_with("bodyctl_")
            || k.starts_with("bodybase_")
    };

    for (old, new) in int_keys {
        if let Some(v) = get(old).and_then(|v| v.parse::<i64>().ok()) {
            settings.set(new, integer(v));
        }
    }
    for (old, new) in bool_keys {
        if let Some(v) = get(old) {
            settings.set(new, boolean(matches!(v, "1" | "true" | "on")));
        }
    }
    if let Some(v) = get("menu_scale").and_then(|v| v.parse::<f64>().ok()) {
        settings.set("menu.scale", float(v));
    }
    if let Some(v) = get("w_clear_radius").and_then(|v| v.parse::<f64>().ok()) {
        settings.set("kept.clear_radius", float(v));
    }
    if let Some(v) = get("language") {
        settings.set("menu.language", text(v));
    }
    if let Some(v) = get("favourites") {
        let items: Vec<toml::Value> = v
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| toml::Value::String(s.to_owned()))
            .collect();
        settings.set("menu.favourites", toml::Value::Array(items));
    }
    if let Some(v) = get("player_body") {
        if !v.is_empty() {
            settings.set("body.saved", text(v));
        }
    }
    // The pre-layout era's keys, mapped the way the runtime mapped
    // them: ui_visual 0 meant the controller layout, ui_colors 0
    // followed the visual, an old banner "Image" is the classic one.
    if settings.integer("ui.layout").is_none() {
        if let Some(v) = get("ui_visual").and_then(|v| v.parse::<i64>().ok()) {
            settings.set("ui.layout", integer(i64::from(v == 0)));
        }
    }
    if settings.integer("ui.palette").is_none() {
        if let Some(v) = get("ui_colors").and_then(|v| v.parse::<i64>().ok()) {
            let mapped = match v {
                0 => 2,
                1 => 0,
                _ => 1,
            };
            settings.set("ui.palette", integer(mapped));
        }
    }
    if let Some(v) = get("ui_banner").and_then(|v| v.parse::<i64>().ok()) {
        settings.set("ui.banner", integer(if v == 1 { 0 } else { v }));
    }
    // The single saved teleport's triple.
    let tp: Vec<f64> = ["tp_save_x", "tp_save_y", "tp_save_z"]
        .iter()
        .filter_map(|k| get(k).and_then(|v| v.parse::<f64>().ok()))
        .collect();
    if tp.len() == 3 {
        let arr: Vec<toml::Value> = tp.into_iter().map(float).collect();
        settings.set("teleport.saved.pos", toml::Value::Array(arr));
    }

    // The teleport and ped slots: sparse indexed tables.
    for i in 1..=10 {
        if let Some(v) = get(&format!("pos{i}")) {
            let f: Vec<f64> = v.split(',').filter_map(|w| w.trim().parse().ok()).collect();
            if f.len() == 4 {
                let arr: Vec<toml::Value> = f.into_iter().map(float).collect();
                settings.set(&format!("teleport.{i}.pos"), toml::Value::Array(arr));
            }
        }
        if let Some(v) = get(&format!("pos{i}_name")) {
            if !v.is_empty() {
                settings.set(&format!("teleport.{i}.name"), text(v));
            }
        }
        if let Some(v) = get(&format!("ped{i}")) {
            if !v.is_empty() {
                settings.set(&format!("peds.{i}.model"), text(v));
            }
        }
        if let Some(v) = get(&format!("ped{i}_name")) {
            if !v.is_empty() {
                settings.set(&format!("peds.{i}.name"), text(v));
            }
        }
    }

    // The body shape: the retired macro keys expand into their kind's
    // controls first, then the per-control keys overwrite — the same
    // precedence the runtime migration had.
    use crate::game::bodyshape::CONTROLS;
    for (who, macro_fat, macro_muscle) in [
        ("jason", "bodyfat_j", "bodymuscle_j"),
        ("lucia", "bodyfat_l", "bodymuscle_l"),
    ] {
        for (mac, kind) in [(macro_fat, 1u8), (macro_muscle, 2u8)] {
            if let Some(v) = get(mac).and_then(|v| v.parse::<f64>().ok()) {
                let v = v.clamp(-100.0, 150.0);
                for c in CONTROLS.iter().filter(|c| c.kind == kind) {
                    settings.set(
                        &format!("bodyshape.{who}.controls.{}", c.key),
                        float(v),
                    );
                }
            }
        }
    }
    for (key, value) in pairs {
        if let Some(rest) = key.strip_prefix("bodyctl_j_") {
            if let Ok(v) = value.trim().parse::<f64>() {
                settings.set(&format!("bodyshape.jason.controls.{rest}"), float(v));
            }
        } else if let Some(rest) = key.strip_prefix("bodyctl_l_") {
            if let Ok(v) = value.trim().parse::<f64>() {
                settings.set(&format!("bodyshape.lucia.controls.{rest}"), float(v));
            }
        } else if let Some(rest) = key.strip_prefix("bodybase_j_") {
            if let Ok(v) = value.trim().parse::<f64>() {
                settings.set(&format!("bodyshape.jason.base.{rest}"), float(v));
            }
        } else if let Some(rest) = key.strip_prefix("bodybase_l_") {
            if let Ok(v) = value.trim().parse::<f64>() {
                settings.set(&format!("bodyshape.lucia.base.{rest}"), float(v));
            }
        }
    }

    // Anything left over — nothing the migration knows — rides in
    // [legacy] as the string it was.
    for (key, value) in pairs {
        if !consumed(key) {
            legacy.insert(key.clone(), toml::Value::String(value.clone()));
        }
    }
    if !legacy.is_empty() {
        settings.set("legacy", toml::Value::Table(legacy));
    }
    settings.doc
}

/// Writes the whole settings file from the live values: the menu's
/// position, the look, the toggles. Everything unmanaged rides along —
/// the document is loaded first, managed paths overwritten.
pub fn save_current() {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = Settings::load();
    let (top, side) = crate::knobs::menu_pos();
    s.set("menu.top", integer(top as i64));
    s.set("menu.side", integer(side as i64));
    s.set(
        "menu.details_panel",
        boolean(crate::knobs::DETAILS_HUD.get().unwrap_or(false)),
    );
    s.set(
        "menu.trainer_perf",
        boolean(crate::knobs::TRAINER_HUD.get().unwrap_or(false)),
    );
    s.set("input.logs", boolean(logs_on()));
    s.set("menu.discord", boolean(crate::discord::on()));
    #[cfg(windows)]
    {
        s.set("speedo.mode", integer(crate::game::speedo_mode() as i64));
        s.set("speedo.style", integer(crate::game::speedo_style() as i64));
        s.set("speedo.colour", integer(crate::game::speedo_colour() as i64));
        s.set(
            "speedo.text_colour",
            integer(crate::game::speedo_text_colour() as i64),
        );
        s.set("speedo.units", integer(crate::game::speedo_units() as i64));
        s.set("speedo.refresh", integer(crate::game::speedo_refresh() as i64));
        let (_esp_mode, esp_range) = crate::game::esp_state();
        // Session-only, by the owner's rule (2026-12-15): esp.mode is
        // never written, never restored — the file is cleaned of it.
        s.remove("esp.mode");
        s.set("esp.range", integer(esp_range as i64));
    }
    let look = crate::knobs::ui_look();
    for (path, i) in [
        ("ui.layout", 0),
        ("ui.toggle", 1),
        ("ui.palette", 2),
        ("ui.banner", 3),
        ("ui.opacity", 4),
        ("ui.density", 5),
    ] {
        s.set(path, integer(look[i] as i64));
    }
    s.set("input.pad", integer(crate::knobs::pad_backend() as i64));
    s.set(
        "ui.preview_size",
        integer((crate::knobs::preview_size() * 100.0) as i64),
    );
    s.set("menu.scale", float(crate::knobs::MENU_SCALE.get() as f64));
    #[cfg(windows)]
    {
        // Only the black bars off-switch persists: the other cheats
        // (fast run, super strength, the skips, hiding the hud) are
        // session-only — no surprises at the next start.
        s.set("kept.no_bars", boolean(crate::game::kept_toggles()[5]));
        crate::game::extra_saves(&mut s);
    }
    s.set("input.rec_fps", integer(crate::knobs::rec_fps() as i64));
    s.save();
}

/// The file-level tests share the scratch folder — and so do the pins'
/// round-trip ones: every test touching the settings file serialises here.
#[cfg(test)]
pub(crate) static FILE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::{migrate_legacy, Settings};

    #[test]
    fn numeric_settings_migrate_their_old_boolean_values() {
        let mut s = Settings::empty();
        s.set("speedo.mode", super::integer(2));
        assert_eq!(s.index_or_flag("speedo.mode"), 2);
        s.set("speedo.mode", super::boolean(true));
        assert_eq!(s.index_or_flag("speedo.mode"), 1);
        s.set("speedo.mode", super::boolean(false));
        assert_eq!(s.index_or_flag("speedo.mode"), 0);
        assert_eq!(s.index_or_flag("speedo.never_written"), 0);
    }

    #[test]
    fn dotted_paths_read_write_and_remove() {
        let mut s = Settings::empty();
        s.set("bodyshape.jason.controls.chest_fat", super::float(120.0));
        assert_eq!(s.number("bodyshape.jason.controls.chest_fat"), Some(120.0));
        assert_eq!(s.number("bodyshape.jason.controls.chest_muscle"), None);
        assert!(s.table("bodyshape.jason.controls").is_some());
        s.remove("bodyshape.jason.controls.chest_fat");
        assert_eq!(s.number("bodyshape.jason.controls.chest_fat"), None);
        s.remove("bodyshape.jason");
        assert!(s.table("bodyshape.jason").is_none());
    }

    #[test]
    fn the_round_trip_survives_every_type() {
        let mut s = Settings::empty();
        s.set("menu.top", super::integer(-24));
        s.set("menu.scale", super::float(0.8));
        s.set("menu.details_panel", super::boolean(true));
        s.set("menu.language", super::text("fr"));
        s.set(
            "menu.favourites",
            toml::Value::Array(vec![super::text("player.god"), super::text("player.cash")]),
        );
        s.set(
            "teleport.3.pos",
            toml::Value::Array(vec![super::float(1.5), super::float(2.5), super::float(3.5), super::float(90.0)]),
        );
        let text = s.serialize();
        let back = text.parse::<toml::Table>().expect("the serialized document parses");
        let s2 = Settings { doc: back };
        assert_eq!(s2.integer("menu.top"), Some(-24));
        assert_eq!(s2.number("menu.scale"), Some(0.8));
        assert!(s2.boolean("menu.details_panel"));
        assert_eq!(s2.text("menu.language"), Some("fr"));
        assert_eq!(s2.strings("menu.favourites"), vec!["player.god", "player.cash"]);
        assert_eq!(s2.numbers("teleport.3.pos").len(), 4);
    }

    #[test]
    fn hex_keys_of_the_base_survive_the_round_trip() {
        let mut s = Settings::empty();
        s.set("bodyshape.jason.base.083E8443", super::float(0.8));
        s.set("bodyshape.jason.base.F9DC7B4C", super::float(0.0));
        let text = s.serialize();
        let back = text.parse::<toml::Table>().expect("hex keys parse back");
        let s2 = Settings { doc: back };
        assert_eq!(s2.number("bodyshape.jason.base.083E8443"), Some(0.8));
        assert_eq!(s2.number("bodyshape.jason.base.F9DC7B4C"), Some(0.0));
    }

    #[test]
    fn legacy_migration_lands_everything_in_its_structured_home() {
        let pairs: Vec<(String, String)> = [
            ("menu_top", "-24"),
            ("menu_scale", "0.80"),
            ("details_panel", "1"),
            ("logs", "1"),
            ("speedo", "2"),
            ("no_bars", "1"),
            ("weapons_anywhere", "0"),
            ("w_clear_radius", "65"),
            ("language", "fr"),
            ("favourites", "player.god, player.cash"),
            ("player_body", "abc123"),
            ("pos3", "-1042.50,300.10,20.00,90.00"),
            ("pos3_name", "home"),
            ("ped2", "def456"),
            ("bodyfat_j", "120"),
            ("bodyctl_j_chest_fat", "-100"),
            ("bodybase_l_083E8443", "0.8"),
            ("fast_run", "1"),
            ("some_future_key", "future"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let doc = migrate_legacy(&pairs);
        let s = Settings { doc };
        assert_eq!(s.integer("menu.top"), Some(-24));
        assert_eq!(s.number("menu.scale"), Some(0.8));
        assert!(s.boolean("menu.details_panel"));
        assert!(s.boolean("input.logs"));
        assert_eq!(s.index_or_flag("speedo.mode"), 2);
        assert!(s.boolean("kept.no_bars"));
        assert!(!s.boolean("kept.weapons_anywhere"));
        assert_eq!(s.number("kept.clear_radius"), Some(65.0));
        assert_eq!(s.text("menu.language"), Some("fr"));
        assert_eq!(s.strings("menu.favourites").len(), 2);
        assert_eq!(s.text("body.saved"), Some("abc123"));
        let pos = s.numbers("teleport.3.pos");
        assert_eq!(pos.len(), 4);
        assert!((pos[0] - -1042.5).abs() < 0.01);
        assert_eq!(s.text("teleport.3.name"), Some("home"));
        assert_eq!(s.text("peds.2.model"), Some("def456"));
        // The macro expanded its whole kind; the individual key won over it.
        assert_eq!(s.number("bodyshape.jason.controls.chest_fat"), Some(-100.0));
        assert_eq!(s.number("bodyshape.jason.controls.belly_fat"), Some(120.0));
        assert_eq!(s.number("bodyshape.lucia.base.083E8443"), Some(0.8));
        // The retired key is gone; the unknown one is preserved.
        assert!(s.get("legacy.fast_run").is_none());
        assert_eq!(s.text("legacy.some_future_key"), Some("future"));
    }

    #[test]
    fn a_hand_edited_scalar_never_blocks_the_layout() {
        let mut s = Settings::empty();
        s.set("bodyshape.jason", super::integer(5));
        s.set("bodyshape.jason.controls.chest_fat", super::float(50.0));
        assert_eq!(s.number("bodyshape.jason.controls.chest_fat"), Some(50.0));
    }

    fn scratch_clean() {
        let _ = std::fs::remove_dir_all(super::dir());
    }

    #[test]
    fn a_corrupt_file_steps_aside_instead_of_dying() {
        let _guard = super::FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        scratch_clean();
        let path = super::settings_file();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "this is = not [ valid toml at all\n").unwrap();
        let s = super::Settings::load();
        assert!(s.get("menu.top").is_none());
        assert!(!path.exists(), "the corrupt file left its place");
        let aside = path.with_file_name("CptnTrainer-Setting.corrupt.bak");
        assert!(aside.exists(), "the corrupt file is kept as a backup");
        scratch_clean();
    }

    #[test]
    fn the_atomic_save_leaves_a_real_parseable_file() {
        let _guard = super::FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        scratch_clean();
        let mut s = super::Settings::empty();
        s.set("menu.top", super::integer(-24));
        s.set("bodyshape.jason.controls.chest_fat", super::float(120.0));
        s.save();
        let path = super::settings_file();
        let text = std::fs::read_to_string(&path).expect("the saved file reads");
        assert!(text.starts_with("# CptnTrainer settings"), "the header leads");
        assert!(text.contains("version = 2"), "the schema version is written");
        let back = super::Settings::load();
        assert_eq!(back.integer("menu.top"), Some(-24));
        assert_eq!(back.number("bodyshape.jason.controls.chest_fat"), Some(120.0));
        assert!(!path.with_file_name("CptnTrainer-Setting.toml.tmp").exists(), "no tmp left behind");
        scratch_clean();
    }

    #[test]
    fn the_legacy_file_migrates_once_and_steps_aside() {
        let _guard = super::FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        scratch_clean();
        let dir = super::dir();
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = dir.join("CptnTrainer-Setting.txt");
        std::fs::write(
            &legacy,
            "# comment\nmenu_top=-24\nbodyfat_j=50\npos1=1.0,2.0,3.0,90.0\n",
        )
        .unwrap();
        let s = super::Settings::load();
        assert_eq!(s.integer("menu.top"), Some(-24));
        // The macro expanded into its kind's controls.
        assert_eq!(s.number("bodyshape.jason.controls.chest_fat"), Some(50.0));
        assert_eq!(s.numbers("teleport.1.pos").len(), 4);
        assert!(!legacy.exists(), "the flat file left its place");
        assert!(dir.join("CptnTrainer-Setting.txt.bak").exists(), "kept as .bak");
        // A second load reads the TOML — the migration does not repeat.
        let s2 = super::Settings::load();
        assert_eq!(s2.integer("menu.top"), Some(-24));
        scratch_clean();
    }

    #[test]
    fn write_through_serializes_and_preserves_the_unknown() {
        let _guard = super::FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        scratch_clean();
        super::write_through(|doc| {
            doc.set("menu.top", super::integer(10));
            doc.set("future.unknown", super::text(" rides along"));
        });
        super::write_through(|doc| {
            doc.set("menu.side", super::integer(20));
        });
        let s = super::Settings::load();
        assert_eq!(s.integer("menu.top"), Some(10));
        assert_eq!(s.integer("menu.side"), Some(20));
        assert_eq!(s.text("future.unknown"), Some(" rides along"));
        scratch_clean();
    }

    #[test]
    fn tolerant_reads_accept_hand_edits() {
        let mut s = Settings::empty();
        s.set("kept.no_bars", super::integer(1));
        assert!(s.boolean("kept.no_bars"));
        s.set("kept.no_bars", super::text("on"));
        assert!(s.boolean("kept.no_bars"));
        s.set("menu.scale", super::text("0.9"));
        assert_eq!(s.number("menu.scale"), Some(0.9));
    }
}
