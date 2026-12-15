// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The Editor Mode's scenes on disk: any number of named scenes, saved,
//! exported to files, imported from a folder, copied to and pasted from
//! the clipboard. No game and no HUD in here: names, files, text.
//!
//! ```text
//! %LOCALAPPDATA%\victory\CptnTrainer\Scenes\
//!     <name>.scene          the scenes
//!     Backup\<name>.bak     what a save replaced
//!     Export\<name>.cptnscene
//!     Import\               drop files here, then Import
//!         Imported\         what was taken
//! ```
//!
//! A scene file is text, one object a line, so it can be shared as it is
//! (the clipboard carries the same text). Lines that do not read are
//! skipped, so the earlier builds' slot files still load.

use std::path::{Path, PathBuf};

/// The longest scene name.
pub const NAME_MAX: usize = 28;
/// The most objects a scene file is read for.
const ROWS_MAX: usize = 5000;
/// The biggest file or clipboard text taken in.
const TEXT_MAX: usize = 2_000_000;

const EXT: &str = "scene";
const EXPORT_EXT: &str = "cptnscene";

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
/// earliest builds wrote them, so their scenes still load.
pub fn scene_text(rows: &[SceneRow]) -> String {
    let mut text = format!("# CptnTrainer scene v1\n# objects {}\n", rows.len());
    for r in rows {
        text.push_str(&format!(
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
        ));
    }
    text
}

/// The rows of a scene text; a damaged or commented line is skipped.
pub fn parse_scene(text: &str) -> Vec<SceneRow> {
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
            if key == 0 {
                return None;
            }
            Some(SceneRow {
                key,
                pos: [*x, *y, *z],
                rot: [pitch, roll, *yaw],
                frozen: *frozen != 0.0,
                collision,
            })
        })
        .take(ROWS_MAX)
        .collect()
}

// ---- where ----

#[cfg(test)]
pub static TEST_ROOT: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
/// One test at a time owns the folder.
#[cfg(test)]
pub static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The folder of the trainer's files.
fn base() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(p) = TEST_ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Some(p);
    }
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("victory").join("CptnTrainer"))
}

pub fn dir() -> Option<PathBuf> {
    Some(base()?.join("Scenes"))
}
pub fn export_dir() -> Option<PathBuf> {
    Some(dir()?.join("Export"))
}
pub fn import_dir() -> Option<PathBuf> {
    Some(dir()?.join("Import"))
}
fn backup_dir() -> Option<PathBuf> {
    Some(dir()?.join("Backup"))
}

/// The file of a scene; an existing one is found whatever the case.
fn path_of(name: &str) -> Option<PathBuf> {
    let name = clean_name(name);
    if name.is_empty() {
        return None;
    }
    let dir = dir()?;
    let stem = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| {
            let p = e.path();
            (p.extension()?.to_str()? == EXT).then(|| p.file_stem()?.to_str().map(str::to_owned))?
        })
        .find(|s| same_name(s, &name))
        .unwrap_or(name);
    Some(dir.join(format!("{stem}.{EXT}")))
}

// ---- names ----

/// A name a file can carry: letters, digits, space, dash, underscore and
/// brackets, one space at a time, trimmed, at most [`NAME_MAX`] long.
pub fn clean_name(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        let c = if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '(' | ')') {
            c
        } else if c == ' ' || c == '.' {
            ' '
        } else {
            continue;
        };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        out.push(c);
        if out.chars().count() >= NAME_MAX {
            break;
        }
    }
    out.trim_end().to_owned()
}

fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// `base`, or `base (2)`, `base (3)`... when `taken` holds it already.
pub fn unique_name(base: &str, taken: &[String]) -> String {
    let base = clean_name(base);
    let base = if base.is_empty() { "Scene".to_owned() } else { base };
    let free = |n: &str| !taken.iter().any(|t| same_name(t, n));
    if free(&base) {
        return base;
    }
    for i in 2.. {
        let suffix = format!(" ({i})");
        let keep = NAME_MAX.saturating_sub(suffix.chars().count());
        let stem: String = base.chars().take(keep).collect();
        let name = format!("{}{suffix}", stem.trim_end());
        if free(&name) {
            return name;
        }
    }
    unreachable!()
}

/// `Scene 1`, `Scene 2`... the first one no file has.
pub fn next_default_name() -> String {
    let taken: Vec<String> = list().into_iter().map(|s| s.name).collect();
    for i in 1.. {
        let name = format!("Scene {i}");
        if !taken.iter().any(|t| same_name(t, &name)) {
            return name;
        }
    }
    unreachable!()
}

// ---- the files ----

/// One scene of the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneInfo {
    pub name: String,
    pub objects: usize,
}

/// Every scene of the folder, by name.
pub fn list() -> Vec<SceneInfo> {
    let Some(dir) = dir() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<SceneInfo> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let path = e.path();
            if path.extension()?.to_str()? != EXT || !path.is_file() {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_owned();
            let objects = read_text(&path).map_or(0, |t| parse_scene(&t).len());
            Some(SceneInfo { name, objects })
        })
        .collect();
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

fn read_text(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() as usize > TEXT_MAX {
        return None;
    }
    String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned().into()
}

pub fn exists(name: &str) -> bool {
    path_of(name).is_some_and(|p| p.is_file())
}

pub fn read(name: &str) -> std::io::Result<Vec<SceneRow>> {
    let path = path_of(name).ok_or(std::io::ErrorKind::NotFound)?;
    let text = read_text(&path).ok_or(std::io::ErrorKind::NotFound)?;
    Ok(parse_scene(&text))
}

/// Saves a scene; what it replaces is kept in `Backup`.
pub fn write(name: &str, rows: &[SceneRow]) -> std::io::Result<()> {
    let path = path_of(name).ok_or(std::io::ErrorKind::NotFound)?;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    if path.is_file()
        && let Some(backup) = backup_dir()
        && std::fs::create_dir_all(&backup).is_ok()
    {
        let _ = std::fs::copy(&path, backup.join(format!("{}.bak", clean_name(name))));
    }
    // Written beside, then put in place: a crash never leaves half a scene.
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, scene_text(rows))?;
    std::fs::rename(&temp, &path).or_else(|_| {
        let r = std::fs::copy(&temp, &path).map(|_| ());
        let _ = std::fs::remove_file(&temp);
        r
    })
}

pub fn delete(name: &str) -> std::io::Result<()> {
    let path = path_of(name).ok_or(std::io::ErrorKind::NotFound)?;
    // What is deleted stays one step away, in Backup.
    if let Some(backup) = backup_dir()
        && std::fs::create_dir_all(&backup).is_ok()
    {
        let _ = std::fs::copy(&path, backup.join(format!("{}.bak", clean_name(name))));
    }
    std::fs::remove_file(path)
}

/// Renames a scene; the name it got (never one already taken).
pub fn rename(old: &str, new: &str) -> std::io::Result<String> {
    let from = path_of(old).ok_or(std::io::ErrorKind::NotFound)?;
    let taken: Vec<String> = list().into_iter().map(|s| s.name).filter(|n| !same_name(n, old)).collect();
    let name = unique_name(new, &taken);
    let to = path_of(&name).ok_or(std::io::ErrorKind::InvalidInput)?;
    std::fs::rename(from, to)?;
    Ok(name)
}

/// A scene written as a file to share: the path.
pub fn export(name: &str) -> std::io::Result<PathBuf> {
    let rows = read(name)?;
    let dir = export_dir().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.{EXPORT_EXT}", clean_name(name)));
    std::fs::write(&path, scene_text(&rows))?;
    Ok(path)
}

/// Takes a scene in from its text, under a name of its own: the name.
pub fn import_text(text: &str, wanted: &str) -> Option<String> {
    if text.len() > TEXT_MAX {
        return None;
    }
    let rows = parse_scene(text);
    if rows.is_empty() {
        return None;
    }
    let taken: Vec<String> = list().into_iter().map(|s| s.name).collect();
    let name = unique_name(wanted, &taken);
    write(&name, &rows).ok()?;
    Some(name)
}

/// Every file of the `Import` folder becomes a scene, and moves to
/// `Imported`. The names taken, and the folder.
pub fn import_folder() -> (Vec<String>, Option<PathBuf>) {
    let Some(dir) = import_dir() else { return (Vec::new(), None) };
    let _ = std::fs::create_dir_all(&dir);
    let done = dir.join("Imported");
    let mut names = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else { return (names, Some(dir)) };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| ["cptnscene", "scene", "txt"].iter().any(|k| e.eq_ignore_ascii_case(k)))
        })
        .collect();
    files.sort();
    for file in files {
        let Some(text) = read_text(&file) else { continue };
        let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported");
        if let Some(name) = import_text(&text, stem) {
            names.push(name);
            if std::fs::create_dir_all(&done).is_ok() {
                let target = done.join(file.file_name().unwrap_or_default());
                let _ = std::fs::rename(&file, target);
            }
        }
    }
    (names, Some(dir))
}

/// Brings the earlier builds' five slot files in, once, as `Slot 1`...
pub fn migrate_legacy() {
    let (Some(base), Some(dir)) = (base(), dir()) else { return };
    if dir.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    for slot in 0..5usize {
        let file = match slot {
            0 => "CptnTrainer-SpoonerScene.txt".to_owned(),
            n => format!("CptnTrainer-SpoonerScene{}.txt", n + 1),
        };
        if let Some(text) = read_text(&base.join(file)) {
            let rows = parse_scene(&text);
            if !rows.is_empty() {
                let _ = write(&format!("Slot {}", slot + 1), &rows);
            }
        }
    }
}

/// The scene as text, for the clipboard.
pub fn text_of(name: &str) -> Option<String> {
    read(name).ok().map(|rows| scene_text(&rows))
}

/// Opens the folder in the file explorer.
pub fn open_folder() -> bool {
    let Some(dir) = dir() else { return false };
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(windows)]
    {
        std::process::Command::new("explorer").arg(dir).spawn().is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        false
    }
}

// ---- the clipboard ----

/// The clipboard's text.
#[cfg(windows)]
pub fn clipboard_get() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: the clipboard is opened and closed around the read; the
    // memory is locked while it is looked at, and never read past its size.
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 || OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut out = None;
        let handle = GetClipboardData(CF_UNICODETEXT);
        if !handle.is_null() {
            let size = GlobalSize(handle) / 2;
            let p = GlobalLock(handle).cast::<u16>();
            if !p.is_null() && size <= TEXT_MAX {
                let mut len = 0;
                while len < size && *p.add(len) != 0 {
                    len += 1;
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)));
            }
            if !p.is_null() {
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        out
    }
}

/// Puts text on the clipboard.
#[cfg(windows)]
pub fn clipboard_set(text: &str) -> bool {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: the block is sized for the text and its end mark; the
    // clipboard owns it once taken, and it is freed when it was not.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if block.is_null() {
            return false;
        }
        let p = GlobalLock(block).cast::<u16>();
        if p.is_null() {
            GlobalFree(block);
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        GlobalUnlock(block);
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            GlobalFree(block);
            return false;
        }
        EmptyClipboard();
        let ok = !SetClipboardData(CF_UNICODETEXT, block).is_null();
        if !ok {
            GlobalFree(block);
        }
        CloseClipboard();
        ok
    }
}

#[cfg(not(windows))]
pub fn clipboard_get() -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn clipboard_set(_text: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(tag: &str) -> (std::sync::MutexGuard<'static, ()>, PathBuf) {
        let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("cptn-scenes-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        *TEST_ROOT.lock().unwrap() = Some(root.clone());
        (guard, root)
    }

    fn rows(n: usize) -> Vec<SceneRow> {
        (0..n)
            .map(|i| SceneRow {
                key: 0xAB + i as u64,
                pos: [i as f32, -2.0, 30.25],
                rot: [0.25, -0.5, 0.5],
                frozen: i % 2 == 0,
                collision: i % 3 != 0,
            })
            .collect()
    }

    #[test]
    fn race_markers_keep_their_keys_in_a_scene() {
        // Keys above the signed range, with collision off as markers are.
        let rows: Vec<SceneRow> = [0xC0DE_5A70_0000_0001u64, 0xC0DE_5A70_0000_0002]
            .into_iter()
            .map(|key| SceneRow { key, pos: [1.5, -2.0, 30.25], rot: [0.0, 0.0, 1.57], frozen: true, collision: false })
            .collect();
        let back = parse_scene(&scene_text(&rows));
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].key, 0xC0DE_5A70_0000_0001);
        assert_eq!(back[1].key, 0xC0DE_5A70_0000_0002);
        assert!(!back[0].collision && back[0].frozen);
        assert_eq!(back[1].pos, [1.5, -2.0, 30.25]);
    }

    #[test]
    fn a_scene_comes_back_as_it_was_saved_and_old_files_still_load() {
        let r = rows(2);
        assert_eq!(parse_scene(&scene_text(&r)), r);
        let old = parse_scene("ab 1 2 3 0.5 1\n");
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].rot, [0.0, 0.0, 0.5]);
        assert!(old[0].collision);
        assert!(parse_scene("garbage\nab 1 2 NaN 0 0\nab 1 2\n0 1 2 3 4 5\n").is_empty());
    }

    #[test]
    fn names_are_clean_and_never_collide() {
        assert_eq!(clean_name("  My  scene: v2!? "), "My scene v2");
        assert_eq!(clean_name("../../evil"), "evil");
        assert_eq!(clean_name("a.b"), "a b");
        assert_eq!(clean_name(&"x".repeat(60)).chars().count(), NAME_MAX);
        assert_eq!(clean_name("???"), "");
        let taken = vec!["Base".to_owned(), "base (2)".to_owned()];
        assert_eq!(unique_name("Base", &taken), "Base (3)");
        assert_eq!(unique_name("Other", &taken), "Other");
        assert_eq!(unique_name("", &[]), "Scene");
        let long = "y".repeat(NAME_MAX);
        let n = unique_name(&long, std::slice::from_ref(&long));
        assert!(n.chars().count() <= NAME_MAX && n.ends_with("(2)"));
    }

    #[test]
    fn several_scenes_save_list_rename_delete_and_keep_a_backup() {
        let (_g, root) = fresh("files");
        assert!(list().is_empty());
        assert_eq!(next_default_name(), "Scene 1");
        write("Scene 1", &rows(3)).unwrap();
        write("Harbour", &rows(5)).unwrap();
        assert_eq!(next_default_name(), "Scene 2");
        let names: Vec<_> = list().into_iter().map(|s| (s.name, s.objects)).collect();
        assert_eq!(names, vec![("Harbour".to_owned(), 5), ("Scene 1".to_owned(), 3)]);
        assert_eq!(read("harbour").unwrap(), rows(5));
        // A second save keeps what it replaced.
        write("Harbour", &rows(1)).unwrap();
        let bak = std::fs::read_to_string(root.join("Scenes/Backup/Harbour.bak")).unwrap();
        assert_eq!(parse_scene(&bak).len(), 5);
        assert!(!root.join("Scenes/Harbour.tmp").exists());
        // Rename: onto a taken name it gets another.
        assert_eq!(rename("Harbour", "Scene 1").unwrap(), "Scene 1 (2)");
        assert!(exists("Scene 1 (2)") && !exists("Harbour"));
        delete("Scene 1 (2)").unwrap();
        assert_eq!(list().len(), 1);
        assert!(root.join("Scenes/Backup/Scene 1 (2).bak").exists());
        assert!(read("nothing here").is_err());
    }

    #[test]
    fn a_scene_exports_to_a_file_and_comes_back_through_the_import_folder() {
        let (_g, root) = fresh("share");
        write("Race track", &rows(4)).unwrap();
        let file = export("Race track").unwrap();
        assert!(file.ends_with("Export/Race track.cptnscene") || file.ends_with("Export\\Race track.cptnscene"));
        // Another player drops the file in the Import folder.
        let (none, _) = import_folder();
        assert!(none.is_empty());
        let import = root.join("Scenes/Import");
        std::fs::copy(&file, import.join("Race track.cptnscene")).unwrap();
        std::fs::write(import.join("notes.txt"), "not a scene").unwrap();
        let (names, folder) = import_folder();
        assert_eq!(names, vec!["Race track (2)".to_owned()]);
        assert!(folder.is_some());
        assert_eq!(read("Race track (2)").unwrap(), rows(4));
        // The taken file moved away: a second import finds nothing.
        assert!(import.join("Imported/Race track.cptnscene").exists());
        assert!(import_folder().0.is_empty());
        // The text of a scene, as the clipboard carries it.
        let text = text_of("Race track").unwrap();
        assert_eq!(import_text(&text, "Pasted").as_deref(), Some("Pasted"));
        assert_eq!(import_text("nothing useful", "Pasted"), None);
    }

    #[test]
    fn the_earlier_slot_files_become_scenes_once() {
        let (_g, root) = fresh("legacy");
        std::fs::write(root.join("CptnTrainer-SpoonerScene.txt"), "ab 1 2 3 0.5 1\n").unwrap();
        std::fs::write(root.join("CptnTrainer-SpoonerScene3.txt"), "cd 4 5 6 0 0 0 0 1\n").unwrap();
        migrate_legacy();
        let names: Vec<_> = list().into_iter().map(|s| s.name).collect();
        assert_eq!(names, vec!["Slot 1".to_owned(), "Slot 3".to_owned()]);
        // Not again: a deleted one stays deleted.
        delete("Slot 1").unwrap();
        migrate_legacy();
        assert_eq!(list().len(), 1);
    }
}
