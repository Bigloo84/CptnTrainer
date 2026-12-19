// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Emote Wheel (favourites only), Emotes Locker Browser and pack-download overlay module.
//!
//! Adapted from VI-Emotes (https://github.com/skicarver522/VI-Emotes, MIT)
//! and the original RDR2 Emote Wheel mod. The wheel's layout comes from
//! `wheelgfx`, after the inventory wheel of Grand Theft Auto VI, and the
//! Fortnite emote silhouette `icon.png` assets keyed strictly by `emote_id`,
//! rendered cleanly through CptnTrainer's CPU overlay painter alongside `.vian`
//! skeletal playback (`vipose.cpp`), walking emotes, NPC Party Mode sync,
//! full controller + mouse/keyboard navigation, persistent dynamic Favorites
//! Wheel pages, a full-screen Fortnite.gg-style Emotes Locker browser, and
//! intro -> loop WAV audio via Windows MCI (`mpegvideo` with `waveaudio` fallback).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use crate::overlay::{Cmd, SpriteData};
use crate::paint::Colour;
use crate::wheelgfx;

#[allow(dead_code)]
pub mod catalog {
    include!("emote_catalog.inc");
}

pub const PER_PAGE: usize = 8;
pub const LOCKER_COLS: usize = 6;
pub const LOCKER_ROWS: usize = 3;
pub const LOCKER_PER_PAGE: usize = LOCKER_COLS * LOCKER_ROWS;
pub const WALK_SPEED_DEFAULT: f32 = 1.4;

/// Packed original assets from VI-Emotes (all 115 `rdr/<emote_id>/icon.png`
/// silhouettes, and the older PNG wheel art, no longer drawn) in CptnTrainer's CPV1
/// zlib-compressed RGBA pack format.
static ASSET_PACK: &[u8] = include_bytes!("emote_assets.bin");

/// The three emotes (`.vian` poses + `.mp3` music) the trainer carries in
/// itself, compressed with zlib (`CEPK` container): they play at once. Every
/// other emote comes with the full pack (a zip, "Get Full Pack").
static CORE_EMOTES_PACK: &[u8] = include_bytes!("core_emotes.bin");

pub const FULL_PACK_URL: &str =
    "https://github.com/CptnMathh/CptnTrainer/releases/download/Release-v3.4.3/DONT-DOWNLOAD-ME.zip";
    // "https://github.com/SPIN0ZAi/VEmotesPack/releases/latest/download/vi-emotes-full-pack.zip";

struct PackEntry {
    key: &'static str,
    w: u16,
    h: u16,
    data: &'static [u8],
}

#[derive(Clone)]
struct CachedSprite {
    w: u32,
    h: u32,
    data: SpriteData,
}

static SPRITE_CACHE: OnceLock<Mutex<HashMap<&'static str, Option<CachedSprite>>>> = OnceLock::new();
static MISSING_LOGGED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn pack_index() -> &'static [PackEntry] {
    static INDEX: OnceLock<Vec<PackEntry>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut out = Vec::new();
        let b = ASSET_PACK;
        if b.len() < 8 || &b[..4] != b"CPV1" {
            return out;
        }
        let count = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
        let mut at = 8;
        for _ in 0..count {
            let Some(&klen) = b.get(at) else { break };
            let k0 = at + 1;
            let k1 = k0 + klen as usize;
            let Some(head) = b.get(k1..k1 + 8) else { break };
            let (w, h) = (
                u16::from_le_bytes([head[0], head[1]]),
                u16::from_le_bytes([head[2], head[3]]),
            );
            let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            let (d0, d1) = (k1 + 8, k1 + 8 + len);
            let (Ok(key), Some(data)) = (std::str::from_utf8(&b[k0..k1]), b.get(d0..d1)) else {
                break;
            };
            out.push(PackEntry { key, w, h, data });
            at = d1;
        }
        out.sort_by(|a, b| a.key.cmp(b.key));
        out
    })
}

fn log_missing_asset_once(id: &str, reason: &str) {
    let set = MISSING_LOGGED.get_or_init(|| Mutex::new(HashSet::new()));
    let mut guard = set.lock().unwrap_or_else(|e| e.into_inner());
    if guard.insert(id.to_owned()) {
        eprintln!("emotewheel: asset '{id}' unavailable ({reason})");
    }
}

struct ExtEntry {
    k0: usize,
    k1: usize,
    w: u16,
    h: u16,
    d0: usize,
    d1: usize,
}

struct ExtPack {
    bytes: Vec<u8>,
    entries: Vec<ExtEntry>,
}

fn parse_cpv1_ranges(b: &[u8]) -> Vec<ExtEntry> {
    let mut out = Vec::new();
    if b.len() < 8 || &b[..4] != b"CPV1" {
        return out;
    }
    let count = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
    let mut at = 8;
    for _ in 0..count {
        let Some(&klen) = b.get(at) else { break };
        let k0 = at + 1;
        let k1 = k0 + klen as usize;
        let Some(head) = b.get(k1..k1 + 8) else { break };
        let (w, h) = (
            u16::from_le_bytes([head[0], head[1]]),
            u16::from_le_bytes([head[2], head[3]]),
        );
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let (d0, d1) = (k1 + 8, k1 + 8 + len);
        if b.get(k0..k1).and_then(|s| std::str::from_utf8(s).ok()).is_none() || d1 > b.len() {
            break;
        }
        out.push(ExtEntry { k0, k1, w, h, d0, d1 });
        at = d1;
    }
    out.sort_by(|a, b_e| b[a.k0..a.k1].cmp(&b[b_e.k0..b_e.k1]));
    out
}

fn ext_pack() -> &'static ExtPack {
    let lock = EXT_PACK.get_or_init(|| RwLock::new(None));
    if let Ok(guard) = lock.read()
        && let Some(pack) = *guard
    {
        return pack;
    }
    reload_ext_pack()
}

static EXT_PACK: OnceLock<RwLock<Option<&'static ExtPack>>> = OnceLock::new();

fn reload_ext_pack() -> &'static ExtPack {
    let lock = EXT_PACK.get_or_init(|| RwLock::new(None));
    let mut bytes = Vec::new();
    if let Some(root) = emotes_root() {
        let p = root.join("emote_icons_fn.bin");
        if let Ok(data) = std::fs::read(&p) {
            bytes = data;
        }
    }
    let entries = parse_cpv1_ranges(&bytes);
    let leaked: &'static ExtPack = Box::leak(Box::new(ExtPack { bytes, entries }));
    if let Ok(mut guard) = lock.write() {
        *guard = Some(leaked);
    }
    if let Some(cache) = SPRITE_CACHE.get()
        && let Ok(mut guard) = cache.lock()
    {
        guard.clear();
    }
    leaked
}

fn find_packed_payload(key: &str) -> Option<(u16, u16, &'static [u8])> {
    let idx = pack_index();
    if let Ok(i) = idx.binary_search_by(|e| e.key.cmp(key)) {
        let e = &idx[i];
        return Some((e.w, e.h, e.data));
    }
    let ext = ext_pack();
    if !ext.entries.is_empty()
        && let Ok(i) = ext
            .entries
            .binary_search_by(|e| ext.bytes[e.k0..e.k1].cmp(key.as_bytes()))
    {
        let e = &ext.entries[i];
        return Some((e.w, e.h, &ext.bytes[e.d0..e.d1]));
    }
    None
}

fn get_packed_sprite(key: &'static str) -> Option<CachedSprite> {
    let cache = SPRITE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = guard.get(key) {
            return hit.clone();
        }
    }

    let (w_u16, h_u16, compressed) = match find_packed_payload(key) {
        Some(v) => v,
        None => {
            log_missing_asset_once(key, "missing from emote packs");
            let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
            if guard.len() > 256 {
                guard.retain(|k, _| k.starts_with("__wheel_"));
            }
            guard.insert(key, None);
            return None;
        }
    };

    let (w, h) = (w_u16 as usize, h_u16 as usize);
    let mut rgba = vec![0u8; w * h * 4];
    let (out, rc) =
        zlib_rs::decompress_slice(&mut rgba, compressed, zlib_rs::InflateConfig::default());
    let decoded = if rc == zlib_rs::ReturnCode::Ok && out.len() == w * h * 4 {
        Some(CachedSprite {
            w: u32::from(w_u16),
            h: u32::from(h_u16),
            data: SpriteData(Arc::new(rgba)),
        })
    } else {
        log_missing_asset_once(key, "zlib inflate failed");
        None
    };

    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() > 256 {
        guard.retain(|k, _| k.starts_with("__wheel_"));
    }
    guard.insert(key, decoded.clone());
    decoded
}

/// Rarity / Series metadata `(label, accent RGBA, muted dark card showcase RGBA)`.
fn rarity_meta(code: u8) -> (&'static str, Colour, Colour) {
    match code {
        1 => ("UNCOMMON", [86, 186, 98, 255], [22, 38, 28, 240]),
        2 => ("RARE", [58, 158, 246, 255], [20, 35, 56, 240]),
        3 => ("EPIC", [176, 92, 244, 255], [37, 23, 54, 240]),
        4 => ("LEGENDARY", [238, 158, 48, 255], [46, 32, 18, 240]),
        5 => ("ICON SERIES", [54, 210, 220, 255], [18, 39, 46, 240]),
        6 => ("GAMING LEGENDS", [118, 114, 242, 255], [26, 26, 52, 240]),
        7 => ("MARVEL", [220, 62, 70, 255], [46, 20, 24, 240]),
        8 => ("STAR WARS", [82, 138, 236, 255], [20, 30, 52, 240]),
        9 => ("DC", [66, 122, 212, 255], [19, 28, 48, 240]),
        10 => ("SPECIAL SERIES", [210, 118, 158, 255], [42, 24, 36, 240]),
        _ => ("COMMON", [134, 144, 162, 255], [26, 30, 42, 240]),
    }
}

/// Sort weight so Icon/Marvel/Gaming/StarWars/DC/Legendary/Epic/Rare/Uncommon/Common rank naturally.
fn rarity_sort_rank(code: u8) -> u8 {
    match code {
        5 => 100, // Icon Series
        7 => 95,  // Marvel
        6 => 90,  // Gaming Legends
        8 => 85,  // Star Wars
        9 => 80,  // DC
        10 => 75, // Special Series
        4 => 70,  // Legendary
        3 => 60,  // Epic
        2 => 50,  // Rare
        1 => 40,  // Uncommon
        _ => 10,  // Common
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmoteAction {
    Play { index: usize },
    SwitchWalk { index: usize, walking: bool },
    Stop { everyone: bool },
    ToggleParty,
}

struct AudioSchedule {
    emote_index: i32,
    loop_path: Option<PathBuf>,
    switch_at: Option<Instant>,
    stop_at: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LockerCategory {
    All,
    Favorites,
    WithSound,
    Traversal,
    Simple,
}

impl LockerCategory {
    const ALL: [Self; 5] = [
        Self::All,
        Self::Favorites,
        Self::WithSound,
        Self::Traversal,
        Self::Simple,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All Emotes",
            Self::Favorites => "★ Favorites",
            Self::WithSound => "With Audio",
            Self::Traversal => "Traversal",
            Self::Simple => "Simple",
        }
    }

    fn step(self, delta: isize) -> Self {
        let i = Self::ALL.iter().position(|&c| c == self).unwrap_or(0) as isize;
        let next = (i + delta).rem_euclid(Self::ALL.len() as isize) as usize;
        Self::ALL[next]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LockerRarityFilter {
    All,
    IconSeries,
    GamingLegends,
    Marvel,
    StarWars,
    Dc,
    Legendary,
    Epic,
    Rare,
    Uncommon,
    Common,
}

impl LockerRarityFilter {
    const ALL: [Self; 11] = [
        Self::All,
        Self::IconSeries,
        Self::GamingLegends,
        Self::Marvel,
        Self::StarWars,
        Self::Dc,
        Self::Legendary,
        Self::Epic,
        Self::Rare,
        Self::Uncommon,
        Self::Common,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "Rarity: All",
            Self::IconSeries => "Icon Series",
            Self::GamingLegends => "Gaming Legends",
            Self::Marvel => "Marvel",
            Self::StarWars => "Star Wars",
            Self::Dc => "DC",
            Self::Legendary => "Legendary",
            Self::Epic => "Epic",
            Self::Rare => "Rare",
            Self::Uncommon => "Uncommon",
            Self::Common => "Common",
        }
    }

    fn matches(self, rarity: u8) -> bool {
        match self {
            Self::All => true,
            Self::IconSeries => rarity == 5,
            Self::GamingLegends => rarity == 6,
            Self::Marvel => rarity == 7,
            Self::StarWars => rarity == 8,
            Self::Dc => rarity == 9,
            Self::Legendary => rarity == 4,
            Self::Epic => rarity == 3,
            Self::Rare => rarity == 2,
            Self::Uncommon => rarity == 1,
            Self::Common => rarity == 0,
        }
    }

    fn step(self, delta: isize) -> Self {
        let i = Self::ALL.iter().position(|&r| r == self).unwrap_or(0) as isize;
        let next = (i + delta).rem_euclid(Self::ALL.len() as isize) as usize;
        Self::ALL[next]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LockerSort {
    Featured,
    NameAsc,
    RarityDesc,
    FavoritesFirst,
}

impl LockerSort {
    const ALL: [Self; 4] = [
        Self::Featured,
        Self::NameAsc,
        Self::RarityDesc,
        Self::FavoritesFirst,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Featured => "Sort: Featured",
            Self::NameAsc => "Sort: A - Z",
            Self::RarityDesc => "Sort: Rarity",
            Self::FavoritesFirst => "Sort: ★ Favorites",
        }
    }

    fn step(self, delta: isize) -> Self {
        let i = Self::ALL.iter().position(|&s| s == self).unwrap_or(0) as isize;
        let next = (i + delta).rem_euclid(Self::ALL.len() as isize) as usize;
        Self::ALL[next]
    }
}

struct FavoritesStore {
    loaded: bool,
    order: Vec<usize>,
    set: HashSet<usize>,
}

impl Default for FavoritesStore {
    fn default() -> Self {
        Self {
            loaded: false,
            order: Vec::new(),
            set: HashSet::new(),
        }
    }
}

struct LockerState {
    category: LockerCategory,
    rarity: LockerRarityFilter,
    sort: LockerSort,
    search: String,
    search_focused: bool,
    page: usize,
    cursor: usize,
    hovered_card: Option<usize>,
    hovered_star: Option<usize>,
    hovered_ui: Option<LockerHit>,
    filtered: Vec<usize>,
    dirty: bool,
}

impl Default for LockerState {
    fn default() -> Self {
        Self {
            category: LockerCategory::All,
            rarity: LockerRarityFilter::All,
            sort: LockerSort::Featured,
            search: String::new(),
            search_focused: false,
            page: 0,
            cursor: 0,
            hovered_card: None,
            hovered_star: None,
            hovered_ui: None,
            filtered: Vec::new(),
            dirty: true,
        }
    }
}

static WHEEL_ENABLED: AtomicBool = AtomicBool::new(false);
static MUSIC_ENABLED: AtomicBool = AtomicBool::new(true);
static PARTY_ENABLED: AtomicBool = AtomicBool::new(false);
static PARTY_RADIUS: AtomicU32 = AtomicU32::new(150);
static PARTY_MAX: AtomicU32 = AtomicU32::new(128);

static WHEEL_OPEN: AtomicBool = AtomicBool::new(false);
static WHEEL_PINNED: AtomicBool = AtomicBool::new(false);
/// RB + B toggles the wheel the moment both are down: no delay, and the
/// buttons need not stay held (`LongPress` just gives one answer a press).
const OPEN_LONG: Duration = Duration::ZERO;
/// Favourites (true, the default) or the whole list (false); RB switches.
/// The Locker is opened from the trainer's menu only.
static WHEEL_FAV_MODE: AtomicBool = AtomicBool::new(true);
static LOCKER_OPEN: AtomicBool = AtomicBool::new(false);
static LOCKER_PRIME_PENDING: AtomicBool = AtomicBool::new(false);
static CLOSE_MENU_REQUEST: AtomicBool = AtomicBool::new(false);

static ACTIVE_EMOTE: AtomicI32 = AtomicI32::new(-1);
static LAST_EMOTE: AtomicI32 = AtomicI32::new(-1);
static CURRENT_WALKING: AtomicBool = AtomicBool::new(false);
static SELECTED_SLICE: AtomicI32 = AtomicI32::new(-1);
static CURRENT_PAGE: AtomicU32 = AtomicU32::new(0);
static INPUT_IS_PAD: AtomicBool = AtomicBool::new(false);
static PARTY_GUEST_COUNT: AtomicU32 = AtomicU32::new(0);
static CROSSHAIR_VX_X10: AtomicI32 = AtomicI32::new(9600);
static CROSSHAIR_VY_X10: AtomicI32 = AtomicI32::new(5400);
static HOVER_CENTER_STOP: AtomicBool = AtomicBool::new(false);

static SCENARIO_MAP: OnceLock<HashMap<String, u32>> = OnceLock::new();
static AUDIO_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static AUDIO_SCHED: OnceLock<Mutex<Option<AudioSchedule>>> = OnceLock::new();
static ACTION_QUEUE: OnceLock<Mutex<VecDeque<EmoteAction>>> = OnceLock::new();
static WHEEL_OPEN_AT: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
static FAVORITES: OnceLock<Mutex<FavoritesStore>> = OnceLock::new();
static LOCKER: OnceLock<Mutex<LockerState>> = OnceLock::new();

fn push_action(act: EmoteAction) {
    let q = ACTION_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()));
    q.lock().unwrap_or_else(|e| e.into_inner()).push_back(act);
}

pub fn take_pending_actions() -> Vec<EmoteAction> {
    let Some(q) = ACTION_QUEUE.get() else {
        return Vec::new();
    };
    let mut guard = q.lock().unwrap_or_else(|e| e.into_inner());
    guard.drain(..).collect()
}

pub fn has_pending_or_active() -> bool {
    ACTIVE_EMOTE.load(Ordering::Relaxed) >= 0
        || PARTY_ENABLED.load(Ordering::Relaxed)
        || ACTION_QUEUE
            .get()
            .and_then(|q| q.try_lock().ok())
            .is_some_and(|g| !g.is_empty())
}

pub fn wheel_enabled() -> bool {
    WHEEL_ENABLED.load(Ordering::Relaxed)
}

pub fn set_wheel_enabled(on: bool) {
    let prev = WHEEL_ENABLED.swap(on, Ordering::Relaxed);
    if !on {
        close_wheel();
        PARTY_ENABLED.store(false, Ordering::Relaxed);
        PARTY_GUEST_COUNT.store(0, Ordering::Relaxed);
        stop_emote_all(true);
    } else if !prev {
        SELECTED_SLICE.store(-1, Ordering::Relaxed);
        ensure_favorites_loaded();
        spawn_core_pack_extract();
    }
}

pub fn music_enabled() -> bool {
    MUSIC_ENABLED.load(Ordering::Relaxed)
}

pub fn set_music_enabled(on: bool) {
    MUSIC_ENABLED.store(on, Ordering::Relaxed);
    if !on {
        audio_stop();
    }
}

pub fn party_enabled() -> bool {
    PARTY_ENABLED.load(Ordering::Relaxed)
}

pub fn set_party_enabled(on: bool) {
    if !WHEEL_ENABLED.load(Ordering::Relaxed) && on {
        set_wheel_enabled(true);
    }
    let was = PARTY_ENABLED.swap(on, Ordering::Relaxed);
    if was != on {
        push_action(EmoteAction::ToggleParty);
    }
}

pub fn party_radius() -> u32 {
    PARTY_RADIUS.load(Ordering::Relaxed).clamp(10, 500)
}

pub fn set_party_radius(r: u32) {
    PARTY_RADIUS.store(r.clamp(10, 500), Ordering::Relaxed);
}

pub fn party_max() -> u32 {
    PARTY_MAX.load(Ordering::Relaxed).clamp(1, 500)
}

pub fn set_party_max(m: u32) {
    PARTY_MAX.store(m.clamp(1, 500), Ordering::Relaxed);
}

pub fn set_party_guest_count(count: u32) {
    PARTY_GUEST_COUNT.store(count, Ordering::Relaxed);
}

pub fn wheel_open() -> bool {
    WHEEL_OPEN.load(Ordering::Relaxed)
}

pub fn locker_open() -> bool {
    LOCKER_OPEN.load(Ordering::Relaxed)
}

pub fn open_locker() {
    ensure_favorites_loaded();
    spawn_core_pack_extract();
    close_wheel();
    WHEEL_ENABLED.store(true, Ordering::Relaxed);
    if let Some(m) = LOCKER.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        st.dirty = true;
        st.search_focused = false;
    }
    LOCKER_PRIME_PENDING.store(true, Ordering::Relaxed);
    LOCKER_OPEN.store(true, Ordering::Relaxed);
    CLOSE_MENU_REQUEST.store(true, Ordering::Relaxed);
}

pub fn close_locker() {
    LOCKER_OPEN.store(false, Ordering::Relaxed);
    if let Some(m) = LOCKER.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        st.search_focused = false;
        st.hovered_card = None;
        st.hovered_star = None;
        st.hovered_ui = None;
    }
}

pub fn take_close_menu_request() -> bool {
    CLOSE_MENU_REQUEST.swap(false, Ordering::Relaxed)
}

pub fn active_emote_index() -> Option<usize> {
    let idx = ACTIVE_EMOTE.load(Ordering::Relaxed);
    (idx >= 0).then_some(idx as usize)
}

pub fn last_emote_index() -> Option<usize> {
    let idx = LAST_EMOTE.load(Ordering::Relaxed);
    (idx >= 0).then_some(idx as usize)
}

pub fn clear_active_from_game() {
    ACTIVE_EMOTE.store(-1, Ordering::Relaxed);
    CURRENT_WALKING.store(false, Ordering::Relaxed);
    if !PARTY_ENABLED.load(Ordering::Relaxed) {
        audio_stop();
    }
}

pub fn any_overlay_active() -> bool {
    LOCKER_OPEN.load(Ordering::Relaxed)
        || pack_overlay_active()
        || MISSING_AT.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < MISSING_SHOWN)
        || (WHEEL_ENABLED.load(Ordering::Relaxed)
            && (WHEEL_OPEN.load(Ordering::Relaxed)
                || ACTIVE_EMOTE.load(Ordering::Relaxed) >= 0
                || PARTY_ENABLED.load(Ordering::Relaxed)))
}

fn close_wheel() {
    WHEEL_OPEN.store(false, Ordering::Relaxed);
    WHEEL_PINNED.store(false, Ordering::Relaxed);
    SELECTED_SLICE.store(-1, Ordering::Relaxed);
    HOVER_CENTER_STOP.store(false, Ordering::Relaxed);
}

pub fn stop_emote() {
    stop_emote_all(!PARTY_ENABLED.load(Ordering::Relaxed));
}

pub fn stop_emote_all(everyone: bool) {
    let was = ACTIVE_EMOTE.swap(-1, Ordering::Relaxed);
    CURRENT_WALKING.store(false, Ordering::Relaxed);
    if everyone || !PARTY_ENABLED.load(Ordering::Relaxed) {
        audio_stop();
    }
    if was >= 0 || everyone {
        push_action(EmoteAction::Stop { everyone });
    }
}

fn favorites_file_path() -> Option<PathBuf> {
    if let Some(root) = emotes_root() {
        return Some(root.join("favorites.txt"));
    }
    let dir = crate::settings::dir().join("emotes");
    Some(dir.join("favorites.txt"))
}

fn slug_index_map() -> &'static HashMap<&'static str, usize> {
    static MAP: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    MAP.get_or_init(|| {
        catalog::EMOTES
            .iter()
            .enumerate()
            .map(|(i, e)| (e.slug, i))
            .collect()
    })
}

fn ensure_favorites_loaded() {
    let lock = FAVORITES.get_or_init(|| Mutex::new(FavoritesStore::default()));
    let mut store = lock.lock().unwrap_or_else(|e| e.into_inner());
    if store.loaded {
        return;
    }
    store.loaded = true;
    let map = slug_index_map();
    if let Some(path) = favorites_file_path()
        && let Ok(raw) = std::fs::read_to_string(path)
    {
        for line in raw.lines() {
            let slug = line.trim();
            if slug.is_empty() || slug.starts_with('#') {
                continue;
            }
            if let Some(&idx) = map.get(slug)
                && store.set.insert(idx)
            {
                store.order.push(idx);
            }
        }
    }
}

fn save_favorites_locked(store: &FavoritesStore) {
    let Some(path) = favorites_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut body = String::from("# CptnTrainer Favorite Emotes (one slug per line)\n");
    for &idx in &store.order {
        if let Some(e) = catalog::EMOTES.get(idx) {
            body.push_str(e.slug);
            body.push('\n');
        }
    }
    let tmp = path.with_extension("txt.tmp");
    if std::fs::write(&tmp, body).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

pub fn favorites_count() -> usize {
    ensure_favorites_loaded();
    let lock = FAVORITES.get_or_init(|| Mutex::new(FavoritesStore::default()));
    lock.lock().unwrap_or_else(|e| e.into_inner()).order.len()
}

pub fn is_favorite_index(index: usize) -> bool {
    ensure_favorites_loaded();
    let lock = FAVORITES.get_or_init(|| Mutex::new(FavoritesStore::default()));
    lock.lock().unwrap_or_else(|e| e.into_inner()).set.contains(&index)
}

fn favorites_snapshot() -> (Vec<usize>, HashSet<usize>) {
    ensure_favorites_loaded();
    let lock = FAVORITES.get_or_init(|| Mutex::new(FavoritesStore::default()));
    let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    (guard.order.clone(), guard.set.clone())
}

pub fn toggle_favorite_index(index: usize) -> bool {
    if index >= catalog::EMOTES.len() {
        return false;
    }
    ensure_favorites_loaded();
    let lock = FAVORITES.get_or_init(|| Mutex::new(FavoritesStore::default()));
    let added = {
        let mut store = lock.lock().unwrap_or_else(|e| e.into_inner());
        let now_fav = if store.set.remove(&index) {
            store.order.retain(|&i| i != index);
            false
        } else {
            store.set.insert(index);
            store.order.push(index);
            true
        };
        save_favorites_locked(&store);
        now_fav
    };
    if let Some(m) = LOCKER.get() {
        m.lock().unwrap_or_else(|e| e.into_inner()).dirty = true;
    }
    let pages = wheel_page_count().max(1) as u32;
    let cur = CURRENT_PAGE.load(Ordering::Relaxed);
    if cur >= pages {
        CURRENT_PAGE.store(pages - 1, Ordering::Relaxed);
    }
    added
}

pub fn page_count() -> usize {
    wheel_page_count()
}

fn wheel_page_count_for(fav_mode: bool, fav_len: usize) -> usize {
    if fav_mode {
        fav_len.div_ceil(PER_PAGE).max(1)
    } else {
        catalog::EMOTES.len().div_ceil(PER_PAGE).max(1)
    }
}

pub fn wheel_page_count() -> usize {
    let fav_mode = WHEEL_FAV_MODE.load(Ordering::Relaxed);
    if fav_mode {
        wheel_page_count_for(true, favorites_count())
    } else {
        wheel_page_count_for(false, 0)
    }
}

/// Switches the wheel between the favourites and the whole list.
fn toggle_wheel_mode() {
    ensure_favorites_loaded();
    let next = !WHEEL_FAV_MODE.load(Ordering::Relaxed);
    WHEEL_FAV_MODE.store(next, Ordering::Relaxed);
    CURRENT_PAGE.store(0, Ordering::Relaxed);
    SELECTED_SLICE.store(-1, Ordering::Relaxed);
}

/// The wheel's one tab (its name and the key that switches it), shared by
/// the painter and the mouse's hit test. Centred over the tiles.
fn wheel_tab_rect(vw: f32, vh: f32) -> RectF {
    let s = wheelgfx::scale(vh);
    let w = 190.0 * s;
    RectF {
        x: vw * 0.5 - w * 0.5,
        y: (vh * 0.5 - 278.0 * s).max(14.0),
        w,
        h: 24.0 * s,
    }
}

fn wheel_item_index(fav_mode: bool, fav_order: &[usize], page: usize, slot: usize) -> Option<usize> {
    let pos = page.saturating_mul(PER_PAGE).saturating_add(slot);
    if fav_mode {
        fav_order.get(pos).copied()
    } else {
        (pos < catalog::EMOTES.len()).then_some(pos)
    }
}

pub fn emotes_root() -> Option<PathBuf> {
    if let Ok(env) = std::env::var("CPTNTRAINER_EMOTES_DIR") {
        let p = PathBuf::from(env);
        if p.is_dir() {
            return Some(p);
        }
    }
    let mut candidates = Vec::new();
    let push_dir = |out: &mut Vec<PathBuf>, d: &Path| {
        out.push(d.join("emotes"));
        out.push(d.join("scripts").join("lc_emotes"));
        out.push(d.join("scripts").join("vi_emotes"));
    };
    push_dir(&mut candidates, &crate::settings::dir());
    if let Some(p) = crate::settings::dir().parent() {
        push_dir(&mut candidates, p);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        push_dir(&mut candidates, dir);
    }
    if let Ok(cwd) = std::env::current_dir() {
        let mut cur = Some(cwd.as_path());
        for _ in 0..4 {
            let Some(d) = cur else { break };
            push_dir(&mut candidates, d);
            cur = d.parent();
        }
    }
    let mut man = Some(Path::new(env!("CARGO_MANIFEST_DIR")));
    for _ in 0..4 {
        let Some(d) = man else { break };
        push_dir(&mut candidates, d);
        man = d.parent();
    }
    candidates.into_iter().find(|p| p.is_dir())
}

static CORE_EXTRACT_LOCK: OnceLock<Mutex<bool>> = OnceLock::new();
static CORE_SPAWNED: AtomicBool = AtomicBool::new(false);

pub fn spawn_core_pack_extract() {
    if CORE_SPAWNED.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let _ = ensure_core_emotes_extracted();
    });
}

/// Ensures the few emotes carried in the trainer (`.vian` poses + `.mp3`
/// music) are extracted to the runtime `emotes` directory, returning that directory path.
pub fn ensure_core_emotes_extracted() -> Option<PathBuf> {
    let lock = CORE_EXTRACT_LOCK.get_or_init(|| Mutex::new(false));
    let mut done = lock.lock().unwrap_or_else(|e| e.into_inner());
    let target = emotes_root().unwrap_or_else(|| crate::settings::dir().join("emotes"));
    if *done && target.join("poses").is_dir() {
        return Some(target);
    }
    if target.join("poses").is_dir() && target.join("floss").is_dir() {
        *done = true;
        return Some(target);
    }
    if CORE_EMOTES_PACK.len() < 16 {
        return target.is_dir().then_some(target);
    }
    let raw_len = u64::from_le_bytes(CORE_EMOTES_PACK[0..8].try_into().ok()?) as usize;
    let mut raw = vec![0u8; raw_len];
    let (out, rc) = zlib_rs::decompress_slice(
        &mut raw,
        &CORE_EMOTES_PACK[8..],
        zlib_rs::InflateConfig::default(),
    );
    if rc != zlib_rs::ReturnCode::Ok || out.len() < 8 || &out[0..4] != b"CEPK" {
        return target.is_dir().then_some(target);
    }
    let count = u32::from_le_bytes(out[4..8].try_into().ok()?) as usize;
    let mut off = 8usize;
    let _ = std::fs::create_dir_all(&target);
    for _ in 0..count {
        if off + 2 > out.len() {
            break;
        }
        let plen = u16::from_le_bytes(out[off..off + 2].try_into().ok()?) as usize;
        off += 2;
        if off + plen + 4 > out.len() {
            break;
        }
        let Ok(rel) = std::str::from_utf8(&out[off..off + plen]) else {
            break;
        };
        off += plen;
        let dlen = u32::from_le_bytes(out[off..off + 4].try_into().ok()?) as usize;
        off += 4;
        if off + dlen > out.len() {
            break;
        }
        let dest = target.join(rel);
        if !dest.is_file() {
            if let Some(parent) = dest.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&dest, &out[off..off + dlen]);
        }
        off += dlen;
    }
    *done = true;
    Some(target)
}

const PACK_IDLE: u32 = 0;
const PACK_DOWNLOADING: u32 = 1;
const PACK_EXTRACTING: u32 = 2;
const PACK_INSTALLED: u32 = 3;
const PACK_FAILED: u32 = 4;

static FULL_PACK_STATE: AtomicU32 = AtomicU32::new(PACK_IDLE);
/// Bytes of the pack's archive received so far, and its size when the
/// server says it (else [`PACK_SIZE_GUESS`]).
/// Set once the full pack has been unpacked in this session (the file
/// `emote_icons_fn.bin` says it for the next ones).
static FULL_PACK_DONE: AtomicBool = AtomicBool::new(false);
/// When a pick had no files behind it: the hint shows a few seconds.
static MISSING_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// How long that hint stays on screen.
const MISSING_SHOWN: Duration = Duration::from_secs(5);
static PACK_BYTES: AtomicU64 = AtomicU64::new(0);
static PACK_TOTAL: AtomicU64 = AtomicU64::new(0);
/// When the last download ended (done or failed): its bar stays up a few
/// seconds so the result is read.
static PACK_ENDED_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// The pack's size when the server does not announce it (~630 MB).
const PACK_SIZE_GUESS: u64 = 630 * 1000 * 1000;
/// How long the finished bar stays on screen.
const PACK_RESULT_SHOWN: Duration = Duration::from_secs(5);

/// Whether the download's bar is on screen: while it runs, and a moment
/// after it ends. The trainer's menu need not be open.
pub fn pack_overlay_active() -> bool {
    match FULL_PACK_STATE.load(Ordering::Relaxed) {
        PACK_DOWNLOADING | PACK_EXTRACTING => true,
        PACK_INSTALLED | PACK_FAILED => PACK_ENDED_AT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some_and(|t| t.elapsed() < PACK_RESULT_SHOWN),
        _ => false,
    }
}

/// Whether this emote's pose file is in the emotes folder: the three the
/// trainer carries always (once unpacked), the others once the pack is in.
fn emote_ready(index: usize) -> bool {
    let Some(entry) = catalog::EMOTES.get(index) else {
        return false;
    };
    // The extended emotes keep the way they always had.
    index >= 115
        || emotes_root().is_some_and(|r| r.join("poses").join(format!("{}.vian", entry.slug)).is_file())
}

pub fn full_pack_installed() -> bool {
    if FULL_PACK_DONE.load(Ordering::Relaxed) {
        return true;
    }
    emotes_root().is_some_and(|r| r.join("emote_icons_fn.bin").is_file())
}

pub fn full_pack_button_label() -> &'static str {
    if full_pack_installed() {
        return "Full Pack Installed";
    }
    match FULL_PACK_STATE.load(Ordering::Relaxed) {
        PACK_DOWNLOADING => "Downloading Pack...",
        PACK_EXTRACTING => "Extracting Pack...",
        PACK_FAILED => "Retry Full Pack",
        _ => "Get Full Pack (+1,276)",
    }
}

pub fn start_full_pack_download() -> &'static str {
    if full_pack_installed() {
        FULL_PACK_DONE.store(true, Ordering::Relaxed);
        return "Full Emotes Pack (1,391 emotes) is already installed.";
    }
    if !start_pack_job() {
        return "Full Emotes Pack download is already in progress...";
    }
    "Downloading Full Emotes Pack (~569 MiB) in the background..."
}

/// Runs the pack's download and unpacking in a background job, the bar
/// following it. Returns `false` when a download is already going.
fn start_pack_job() -> bool {
    let cur = FULL_PACK_STATE.load(Ordering::Relaxed);
    if cur == PACK_DOWNLOADING || cur == PACK_EXTRACTING {
        return false;
    }
    PACK_BYTES.store(0, Ordering::Relaxed);
    PACK_TOTAL.store(0, Ordering::Relaxed);
    *PACK_ENDED_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    FULL_PACK_STATE.store(PACK_DOWNLOADING, Ordering::Relaxed);
    std::thread::spawn(|| {
        let ok = run_pack_download(FULL_PACK_URL, "cptntrainer_vi_emotes_full.zip", PACK_SIZE_GUESS);
        if ok {
            FULL_PACK_DONE.store(true, Ordering::Relaxed);
        }
        *PACK_ENDED_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        FULL_PACK_STATE.store(
            if ok { PACK_INSTALLED } else { PACK_FAILED },
            Ordering::Relaxed,
        );
    });
    true
}

#[cfg(windows)]
fn run_pack_download(url: &str, temp_name: &str, size_guess: u64) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let Some(target) = ensure_core_emotes_extracted() else {
        return false;
    };
    let _ = std::fs::create_dir_all(&target);
    let temp_zip = std::env::temp_dir().join(temp_name);
    let _ = std::fs::remove_file(&temp_zip);

    FULL_PACK_STATE.store(PACK_DOWNLOADING, Ordering::Relaxed);
    PACK_BYTES.store(0, Ordering::Relaxed);
    // The size first (a HEAD through the redirects), for the percentage.
    let head = std::process::Command::new("curl.exe")
        .args(["-sIL", url])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    PACK_TOTAL.store(
        head.as_deref()
            .and_then(content_length)
            .unwrap_or(size_guess),
        Ordering::Relaxed,
    );

    // The download runs as a child: its file grows, and the bar follows.
    let child = std::process::Command::new("curl.exe")
        .args(["-L", "-f", "-sS", "-o"])
        .arg(&temp_zip)
        .arg(url)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let dl_ok = match child {
        Ok(mut child) => loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) => {
                    let got = std::fs::metadata(&temp_zip).map_or(0, |m| m.len());
                    PACK_BYTES.store(got, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(_) => break false,
            }
        },
        Err(_) => false,
    };
    if !dl_ok || !temp_zip.is_file() {
        let _ = std::fs::remove_file(&temp_zip);
        return false;
    }

    FULL_PACK_STATE.store(PACK_EXTRACTING, Ordering::Relaxed);
    let ext = std::process::Command::new("tar.exe")
        .arg("-xf")
        .arg(&temp_zip)
        .arg("-C")
        .arg(&target)
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    let _ = std::fs::remove_file(&temp_zip);
    if !ext.is_ok_and(|s| s.success()) {
        return false;
    }

    let _ = reload_ext_pack();
    crate::game::reset_vipose_for_reload();
    if let Some(m) = LOCKER.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        st.dirty = true;
    }
    true
}

#[cfg(not(windows))]
fn run_pack_download(_url: &str, _temp_name: &str, _size_guess: u64) -> bool {
    false
}

/// The last `Content-Length` of a `curl -sIL` answer (the final hop's),
/// when it names a size.
fn content_length(head: &str) -> Option<u64> {
    head.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<u64>().ok())
                .flatten()
        })
        .filter(|&n| n > 1_000_000)
        .next_back()
}

/// The hint of an emote that is not installed, bottom centre: where the
/// pack is. Shown a few seconds after the pick.
fn draw_missing_hint(cmds: &mut Vec<Cmd>, vw: f32, vh: f32) {
    let s = wheelgfx::scale(vh);
    let msg = crate::lang::tr("Emote not installed - trainer menu: Fun > Emote Wheel > Get Full Pack");
    let sz = (13.0 * s).max(11.0);
    let tw = msg.chars().count() as f32 * sz * 0.56;
    let w = tw + 36.0 * s;
    let h = 32.0 * s;
    let x = vw * 0.5 - w * 0.5;
    let y = vh - 90.0 * s - h;
    cmds.push(Cmd::RoundRect {
        x,
        y,
        w,
        h,
        radius: 4.0 * s,
        colour: [16, 18, 24, 220],
    });
    cmds.push(Cmd::Rect {
        x,
        y: y + 6.0 * s,
        w: 3.0 * s,
        h: h - 12.0 * s,
        colour: [246, 200, 82, 255],
    });
    cmds.push(Cmd::Text {
        x: x + 18.0 * s,
        y: y + (h - sz) * 0.5 - 1.0,
        text: msg.to_owned(),
        size: sz,
        colour: [255, 255, 255, 255],
    });
}

/// The download's bar, bottom right: the pack's name and the share done
/// above a track (a sliding stretch while it unpacks), then the result.
fn draw_pack_progress(cmds: &mut Vec<Cmd>, vw: f32, vh: f32) {
    let state = FULL_PACK_STATE.load(Ordering::Relaxed);
    let s = wheelgfx::scale(vh);
    let w = 340.0 * s;
    let h = 62.0 * s;
    let x = vw - 28.0 * s - w;
    let y = vh - 28.0 * s - h;
    let lang = crate::lang::tr;
    let got = PACK_BYTES.load(Ordering::Relaxed);
    let total = PACK_TOTAL.load(Ordering::Relaxed).max(1);
    let (title, share, note, accent): (&str, f32, String, Colour) = match state {
        PACK_DOWNLOADING => {
            let share = (got as f32 / total as f32).clamp(0.0, 0.99);
            (
                lang("Downloading emotes pack"),
                share,
                format!("{} / {} MB", got >> 20, total >> 20),
                [255, 62, 150, 255],
            )
        }
        PACK_EXTRACTING => (lang("Extracting emotes pack"), -1.0, String::new(), [255, 150, 52, 255]),
        PACK_INSTALLED => (lang("Emotes pack installed"), 1.0, String::new(), [64, 224, 208, 255]),
        _ => (lang("Emotes pack download failed"), 0.0, String::new(), [255, 96, 96, 255]),
    };
    cmds.push(Cmd::RoundRect {
        x,
        y,
        w,
        h,
        radius: 4.0 * s,
        colour: [16, 18, 24, 218],
    });
    cmds.push(Cmd::Rect {
        x,
        y: y + 8.0 * s,
        w: 3.0 * s,
        h: h - 16.0 * s,
        colour: accent,
    });
    let tsz = (12.5 * s).max(11.0);
    cmds.push(Cmd::Text {
        x: x + 16.0 * s,
        y: y + 10.0 * s,
        text: title.to_uppercase(),
        size: tsz,
        colour: [255, 255, 255, 255],
    });
    let pct = if share >= 0.0 {
        format!("{}%", (share * 100.0).round() as u32)
    } else {
        String::new()
    };
    let pw = pct.chars().count() as f32 * tsz * 0.56;
    cmds.push(Cmd::Text {
        x: x + w - 14.0 * s - pw,
        y: y + 10.0 * s,
        text: pct,
        size: tsz,
        colour: [255, 244, 236, 255],
    });
    let tx = x + 16.0 * s;
    let tw = w - 30.0 * s;
    let ty = y + 34.0 * s;
    let th = 6.0 * s;
    cmds.push(Cmd::Rect {
        x: tx,
        y: ty,
        w: tw,
        h: th,
        colour: [255, 255, 255, 40],
    });
    if share >= 0.0 {
        if share > 0.0 {
            cmds.push(Cmd::Rect {
                x: tx,
                y: ty,
                w: tw * share,
                h: th,
                colour: accent,
            });
        }
    } else {
        // Unpacking has no count: a stretch slides along the track.
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let phase = (ms % 1400) as f32 / 1400.0;
        let seg = tw * 0.3;
        let at = (tw - seg) * (0.5 - 0.5 * (phase * std::f32::consts::TAU).cos());
        cmds.push(Cmd::Rect {
            x: tx + at,
            y: ty,
            w: seg,
            h: th,
            colour: accent,
        });
    }
    if !note.is_empty() {
        cmds.push(Cmd::Text {
            x: tx,
            y: y + 44.0 * s,
            text: note,
            size: (11.0 * s).max(10.0),
            colour: [200, 190, 220, 230],
        });
    }
}

pub fn scenario_for_slug(slug: &str) -> Option<u32> {
    let map = SCENARIO_MAP.get_or_init(|| {
        let mut m = HashMap::new();
        if let Some(root) = emotes_root() {
            let txt = root.join("scenarios.txt");
            if let Ok(raw) = std::fs::read_to_string(txt) {
                for line in raw.lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    if let Some((k, v)) = line.split_once('=') {
                        let hex = v.trim().trim_start_matches("0x").trim_start_matches("0X");
                        if let Ok(h) = u32::from_str_radix(hex, 16) {
                            m.insert(k.trim().to_owned(), h);
                        }
                    }
                }
            }
        }
        m
    });
    map.get(slug).copied()
}

fn find_audio_file(dir: &Path, stem: &str) -> Option<PathBuf> {
    let mp3 = dir.join(format!("{stem}.mp3"));
    if mp3.is_file() {
        return Some(mp3);
    }
    let wav = dir.join(format!("{stem}.wav"));
    if wav.is_file() {
        return Some(wav);
    }
    None
}

pub fn start_emote_music(index: usize) {
    let Some(entry) = catalog::EMOTES.get(index) else {
        return;
    };
    if !MUSIC_ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let Some(root) = ensure_core_emotes_extracted() else {
        return;
    };
    let dir = root.join(entry.slug);
    let intro_opt = find_audio_file(&dir, "intro");
    let loop_opt = find_audio_file(&dir, "loop");

    let sched_lock = AUDIO_SCHED.get_or_init(|| Mutex::new(None));
    let now = Instant::now();

    if let (Some(intro_p), Some(loop_p)) = (intro_opt.as_ref(), loop_opt.as_ref())
        && entry.intro_s > 0.05
    {
        audio_play(intro_p, false);
        *sched_lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(AudioSchedule {
            emote_index: index as i32,
            loop_path: Some(loop_p.clone()),
            switch_at: Some(now + Duration::from_secs_f32(entry.intro_s)),
            stop_at: (!entry.loops)
                .then(|| now + Duration::from_secs_f32(entry.intro_s + entry.loop_s.max(0.5))),
        });
    } else if let Some(loop_p) = loop_opt.as_ref() {
        audio_play(loop_p, entry.loops);
        *sched_lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(AudioSchedule {
            emote_index: index as i32,
            loop_path: None,
            switch_at: None,
            stop_at: (!entry.loops).then(|| now + Duration::from_secs_f32(entry.loop_s.max(1.0))),
        });
    } else if let Some(intro_p) = intro_opt.as_ref() {
        audio_play(intro_p, false);
        *sched_lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(AudioSchedule {
            emote_index: index as i32,
            loop_path: None,
            switch_at: None,
            stop_at: (!entry.loops).then(|| now + Duration::from_secs_f32(entry.intro_s.max(1.0))),
        });
    } else {
        audio_stop();
    }
}

pub fn trigger_emote(index: usize) {
    if index >= catalog::EMOTES.len() {
        return;
    }
    // An emote whose files are not here (the pack is not in yet) plays
    // nothing; a hint says where the pack is.
    if !emote_ready(index) {
        *MISSING_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        return;
    }
    ACTIVE_EMOTE.store(index as i32, Ordering::Relaxed);
    LAST_EMOTE.store(index as i32, Ordering::Relaxed);
    CURRENT_WALKING.store(false, Ordering::Relaxed);
    start_emote_music(index);
    push_action(EmoteAction::Play { index });
}

#[cfg(windows)]
fn mci(cmd: &str) -> u32 {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    type MciSendStringW = unsafe extern "system" fn(*const u16, *mut u16, u32, usize) -> u32;
    static FN: OnceLock<Option<MciSendStringW>> = OnceLock::new();
    let f = *FN.get_or_init(|| {
        // Load real system winmm.dll because CptnTrainer.dll itself can proxy winmm.dll.
        let mut sys = [0u16; 260];
        // SAFETY: valid fixed UTF-16 buffer for GetSystemDirectoryW.
        let n = unsafe { GetSystemDirectoryW(sys.as_mut_ptr(), sys.len() as u32) } as usize;
        let path_w: Vec<u16> = if n > 0 && n < sys.len() - 12 {
            let dir = String::from_utf16_lossy(&sys[..n]);
            OsStr::new(&format!("{dir}\\winmm.dll\0"))
                .encode_wide()
                .collect()
        } else {
            OsStr::new("C:\\Windows\\System32\\winmm.dll\0")
                .encode_wide()
                .collect()
        };
        // SAFETY: absolute System32 winmm.dll path.
        let h = unsafe { LoadLibraryW(path_w.as_ptr()) };
        if h.is_null() {
            return None;
        }
        // SAFETY: exact exported symbol name.
        let sym = unsafe { GetProcAddress(h, c"mciSendStringW".as_ptr().cast()) };
        // SAFETY: exact signature of winmm!mciSendStringW.
        sym.map(|p| unsafe { std::mem::transmute::<_, MciSendStringW>(p) })
    });
    if let Some(send) = f {
        let wide: Vec<u16> = OsStr::new(cmd).encode_wide().chain(Some(0)).collect();
        // SAFETY: valid NUL-terminated UTF-16 command string.
        unsafe { send(wide.as_ptr(), std::ptr::null_mut(), 0, 0) }
    } else {
        1
    }
}

#[cfg(not(windows))]
fn mci(_cmd: &str) -> u32 {
    0
}

pub fn audio_stop() {
    if let Some(sched) = AUDIO_SCHED.get() {
        *sched.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    let _g = AUDIO_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    mci("stop cptn_emote");
    mci("close cptn_emote");
}

fn audio_play(path: &Path, repeat: bool) {
    let _g = AUDIO_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    mci("stop cptn_emote");
    mci("close cptn_emote");
    let p = path.to_string_lossy();
    // `mpegvideo` handles `play ... repeat` cleanly on Windows PCM WAV files,
    // whereas `waveaudio` fails `play ... repeat` with MCI error 259.
    if mci(&format!("open \"{p}\" type mpegvideo alias cptn_emote")) == 0 {
        let cmd = if repeat {
            "play cptn_emote repeat"
        } else {
            "play cptn_emote"
        };
        if mci(cmd) == 0 {
            return;
        }
        mci("close cptn_emote");
    }
    if mci(&format!("open \"{p}\" type waveaudio alias cptn_emote")) == 0 {
        mci("play cptn_emote");
    }
}

fn audio_tick() {
    let Some(sched_lock) = AUDIO_SCHED.get() else {
        return;
    };
    let now = Instant::now();
    let mut next_loop: Option<PathBuf> = None;
    let mut stop_now = false;
    let mut leftover = false;
    {
        let mut guard = sched_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Some(sched) = guard.as_mut() else {
            return;
        };
        let active = ACTIVE_EMOTE.load(Ordering::Relaxed);
        let party = PARTY_ENABLED.load(Ordering::Relaxed);
        if active < 0 && !party {
            // Nobody dances and no party is on, yet a track is still
            // scheduled: a leftover. It is stopped, not only forgotten
            // (a looping track would otherwise play on for ever).
            *guard = None;
            leftover = true;
        } else if active >= 0 && active != sched.emote_index {
            // Another emote's schedule is being replaced: not this one's.
            return;
        } else if let Some(st) = sched.stop_at
            && now >= st
        {
            stop_now = true;
            *guard = None;
        } else if let Some(sw) = sched.switch_at
            && now >= sw
        {
            sched.switch_at = None;
            next_loop = sched.loop_path.take();
        }
    }
    if leftover {
        audio_stop();
    } else if stop_now {
        if ACTIVE_EMOTE.load(Ordering::Relaxed) >= 0 {
            stop_emote();
        } else {
            audio_stop();
        }
    } else if let Some(lp) = next_loop
        && MUSIC_ENABLED.load(Ordering::Relaxed)
    {
        audio_play(&lp, true);
    }
}

fn step_page(delta: i32) {
    let pages = wheel_page_count() as i32;
    if pages <= 1 {
        CURRENT_PAGE.store(0, Ordering::Relaxed);
        return;
    }
    let cur = CURRENT_PAGE.load(Ordering::Relaxed) as i32;
    let next = (cur + delta).rem_euclid(pages) as u32;
    CURRENT_PAGE.store(next, Ordering::Relaxed);
}

fn virtual_size() -> (f32, f32) {
    #[cfg(windows)]
    if let Some((w, h)) = crate::app::output_size() {
        let wide = 1080.0 * (w as f32 / h.max(1) as f32);
        return (wide, 1080.0);
    }
    (1920.0, 1080.0)
}

#[cfg(windows)]
fn client_screen_rect(screen_w: i32, screen_h: i32) -> (i32, i32, i32, i32) {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetForegroundWindow};

    // SAFETY: valid local RECT/POINT and foreground HWND query.
    let fg = unsafe { GetForegroundWindow() };
    if !fg.is_null() {
        let mut cr = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetClientRect(fg, &mut cr) } != 0 && cr.right > 0 && cr.bottom > 0 {
            let mut tl = POINT { x: 0, y: 0 };
            if unsafe { ClientToScreen(fg, &mut tl) } != 0 {
                return (tl.x, tl.y, tl.x + cr.right, tl.y + cr.bottom);
            }
        }
    }
    crate::knobs::game_rect().unwrap_or((0, 0, screen_w.max(1), screen_h.max(1)))
}

#[cfg(windows)]
fn unlock_and_center_cursor(screen_w: i32, screen_h: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ClipCursor, SetCursorPos};
    let (l, t, r, b) = client_screen_rect(screen_w, screen_h);
    let cx = (l + r) / 2;
    let cy = (t + b) / 2;
    // SAFETY: releases active cursor clip and centers physical cursor on overlay open.
    unsafe {
        ClipCursor(std::ptr::null());
        SetCursorPos(cx, cy);
    }
    let (vw, vh) = virtual_size();
    CROSSHAIR_VX_X10.store((vw * 5.0).round() as i32, Ordering::Relaxed);
    CROSSHAIR_VY_X10.store((vh * 5.0).round() as i32, Ordering::Relaxed);
}

#[cfg(windows)]
fn mouse_button_down(bit: u8, vk: u8) -> bool {
    crate::knobs::ll_button(bit).unwrap_or_else(|| crate::poll::down(vk))
}

#[cfg(windows)]
fn cursor_virtual_coords(screen_w: i32, screen_h: i32, vw: f32, vh: f32) -> Option<(f32, f32)> {
    let (mx, my) = crate::poll::cursor_pos()?;
    let (l, t, r, b) = client_screen_rect(screen_w, screen_h);
    let vx = (((mx - l) as f32 / (r - l).max(1) as f32).clamp(0.0, 1.0)) * vw;
    let vy = (((my - t) as f32 / (b - t).max(1) as f32).clamp(0.0, 1.0)) * vh;
    Some((vx, vy))
}

/// Shared Locker geometry used identically by hit-testing and drawing.
#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LockerHit {
    SearchBox,
    ClearSearch,
    SortBtn,
    RarityBtn,
    FullPackBtn,
    WheelModeBtn,
    CloseBtn,
    CategoryTab(LockerCategory),
    PrevPage,
    NextPage,
    CardStar(usize),
    Card(usize),
}

struct LockerLayout {
    panel: RectF,
    search: RectF,
    clear_search: RectF,
    sort_btn: RectF,
    rarity_btn: RectF,
    pack_btn: RectF,
    wheel_btn: RectF,
    close_btn: RectF,
    tabs: [(LockerCategory, RectF); 5],
    prev_btn: RectF,
    next_btn: RectF,
    cards: [RectF; LOCKER_PER_PAGE],
    stars: [RectF; LOCKER_PER_PAGE],
}

impl LockerLayout {
    fn compute(vw: f32, vh: f32) -> Self {
        let pw = (vw - 120.0).min(1680.0);
        let ph = (vh - 88.0).min(968.0);
        let px = (vw - pw) * 0.5;
        let py = (vh - ph) * 0.5;
        let pad = 26.0;
        let ix = px + pad;
        let iw = pw - pad * 2.0;

        let close_w = 96.0;
        let sort_w = 188.0;
        let rarity_w = 188.0;
        let wheel_w = 166.0;
        let gap = 10.0;

        let close_btn = RectF {
            x: ix + iw - close_w,
            y: py + 22.0,
            w: close_w,
            h: 40.0,
        };
        let sort_btn = RectF {
            x: close_btn.x - gap - sort_w,
            y: py + 22.0,
            w: sort_w,
            h: 40.0,
        };
        let rarity_btn = RectF {
            x: sort_btn.x - gap - rarity_w,
            y: py + 22.0,
            w: rarity_w,
            h: 40.0,
        };
        let search_w = (iw * 0.25).clamp(240.0, 360.0);
        let search = RectF {
            x: rarity_btn.x - gap - search_w,
            y: py + 22.0,
            w: search_w,
            h: 40.0,
        };
        let clear_search = RectF {
            x: search.x + search.w - 34.0,
            y: search.y,
            w: 34.0,
            h: search.h,
        };

        let tab_y = py + 82.0;
        let tab_h = 38.0;
        let mut tx = ix;
        let mut tabs = [(LockerCategory::All, RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }); 5];
        for (i, &cat) in LockerCategory::ALL.iter().enumerate() {
            let tw = match cat {
                LockerCategory::All => 138.0,
                LockerCategory::Favorites => 152.0,
                LockerCategory::WithSound => 152.0,
                LockerCategory::Traversal => 136.0,
                LockerCategory::Simple => 122.0,
            };
            tabs[i] = (
                cat,
                RectF {
                    x: tx,
                    y: tab_y,
                    w: tw,
                    h: tab_h,
                },
            );
            tx += tw + 10.0;
        }
        let wheel_btn = RectF {
            x: ix + iw - wheel_w,
            y: tab_y,
            w: wheel_w,
            h: tab_h,
        };
        let pack_w = 212.0;
        let pack_btn = RectF {
            x: wheel_btn.x - gap - pack_w,
            y: tab_y,
            w: pack_w,
            h: tab_h,
        };

        let grid_y = tab_y + tab_h + 16.0;
        let footer_h = 50.0;
        let grid_h = (py + ph - footer_h - 14.0 - grid_y).max(360.0);
        let col_gap = 14.0;
        let row_gap = 14.0;
        let card_w = (iw - col_gap * (LOCKER_COLS as f32 - 1.0)) / LOCKER_COLS as f32;
        let card_h = (grid_h - row_gap * (LOCKER_ROWS as f32 - 1.0)) / LOCKER_ROWS as f32;

        let mut cards = [RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }; LOCKER_PER_PAGE];
        let mut stars = [RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }; LOCKER_PER_PAGE];
        for slot in 0..LOCKER_PER_PAGE {
            let r = slot / LOCKER_COLS;
            let c = slot % LOCKER_COLS;
            let cx = ix + c as f32 * (card_w + col_gap);
            let cy = grid_y + r as f32 * (card_h + row_gap);
            cards[slot] = RectF {
                x: cx,
                y: cy,
                w: card_w,
                h: card_h,
            };
            stars[slot] = RectF {
                x: cx + card_w - 42.0,
                y: cy + 4.0,
                w: 38.0,
                h: 36.0,
            };
        }

        let foot_y = py + ph - footer_h;
        let pag_cx = px + pw * 0.5;
        let prev_btn = RectF {
            x: pag_cx - 118.0,
            y: foot_y + 8.0,
            w: 44.0,
            h: 32.0,
        };
        let next_btn = RectF {
            x: pag_cx + 74.0,
            y: foot_y + 8.0,
            w: 44.0,
            h: 32.0,
        };

        Self {
            panel: RectF {
                x: px,
                y: py,
                w: pw,
                h: ph,
            },
            search,
            clear_search,
            sort_btn,
            rarity_btn,
            pack_btn,
            wheel_btn,
            close_btn,
            tabs,
            prev_btn,
            next_btn,
            cards,
            stars,
        }
    }

    fn hit_test(&self, vx: f32, vy: f32, cards_on_page: usize, has_search: bool) -> Option<LockerHit> {
        if has_search && self.clear_search.contains(vx, vy) {
            return Some(LockerHit::ClearSearch);
        }
        if self.search.contains(vx, vy) {
            return Some(LockerHit::SearchBox);
        }
        if self.close_btn.contains(vx, vy) {
            return Some(LockerHit::CloseBtn);
        }
        if self.sort_btn.contains(vx, vy) {
            return Some(LockerHit::SortBtn);
        }
        if self.rarity_btn.contains(vx, vy) {
            return Some(LockerHit::RarityBtn);
        }
        if self.pack_btn.contains(vx, vy) {
            return Some(LockerHit::FullPackBtn);
        }
        if self.wheel_btn.contains(vx, vy) {
            return Some(LockerHit::WheelModeBtn);
        }
        for &(cat, rect) in &self.tabs {
            if rect.contains(vx, vy) {
                return Some(LockerHit::CategoryTab(cat));
            }
        }
        if self.prev_btn.contains(vx, vy) {
            return Some(LockerHit::PrevPage);
        }
        if self.next_btn.contains(vx, vy) {
            return Some(LockerHit::NextPage);
        }
        for i in 0..cards_on_page.min(LOCKER_PER_PAGE) {
            if self.stars[i].contains(vx, vy) {
                return Some(LockerHit::CardStar(i));
            }
            if self.cards[i].contains(vx, vy) {
                return Some(LockerHit::Card(i));
            }
        }
        None
    }
}

fn filter_and_sort_emotes(
    category: LockerCategory,
    rarity: LockerRarityFilter,
    sort: LockerSort,
    search: &str,
    fav_set: &HashSet<usize>,
) -> Vec<usize> {
    let q = search.trim().to_ascii_lowercase();
    let mut out: Vec<usize> = catalog::EMOTES
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            let cat_ok = match category {
                LockerCategory::All => true,
                LockerCategory::Favorites => fav_set.contains(i),
                LockerCategory::WithSound => e.has_audio,
                LockerCategory::Traversal => e.can_walk,
                LockerCategory::Simple => !e.can_walk,
            };
            if !cat_ok || !rarity.matches(e.rarity) {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            e.name.to_ascii_lowercase().contains(&q) || e.slug.contains(&q)
        })
        .map(|(i, _)| i)
        .collect();

    match sort {
        LockerSort::Featured => {}
        LockerSort::NameAsc => {
            out.sort_by(|&a, &b| {
                catalog::EMOTES[a]
                    .name
                    .to_ascii_lowercase()
                    .cmp(&catalog::EMOTES[b].name.to_ascii_lowercase())
            });
        }
        LockerSort::RarityDesc => {
            out.sort_by(|&a, &b| {
                rarity_sort_rank(catalog::EMOTES[b].rarity)
                    .cmp(&rarity_sort_rank(catalog::EMOTES[a].rarity))
                    .then_with(|| a.cmp(&b))
            });
        }
        LockerSort::FavoritesFirst => {
            out.sort_by(|&a, &b| {
                fav_set
                    .contains(&b)
                    .cmp(&fav_set.contains(&a))
                    .then_with(|| a.cmp(&b))
            });
        }
    }
    out
}

fn rebuild_locker_if_dirty(st: &mut LockerState, fav_set: &HashSet<usize>) {
    if !st.dirty {
        return;
    }
    st.dirty = false;
    st.filtered = filter_and_sort_emotes(st.category, st.rarity, st.sort, &st.search, fav_set);
    let pages = st.filtered.len().div_ceil(LOCKER_PER_PAGE).max(1);
    st.page = st.page.min(pages - 1);
    let on_page = st
        .filtered
        .len()
        .saturating_sub(st.page * LOCKER_PER_PAGE)
        .min(LOCKER_PER_PAGE);
    if on_page == 0 {
        st.cursor = 0;
    } else if st.cursor >= on_page {
        st.cursor = on_page - 1;
    }
}

fn locker_move_cursor(st: &mut LockerState, dcol: isize, drow: isize) {
    let total = st.filtered.len();
    if total == 0 {
        return;
    }
    let pages = total.div_ceil(LOCKER_PER_PAGE).max(1);
    let on_page = total
        .saturating_sub(st.page * LOCKER_PER_PAGE)
        .min(LOCKER_PER_PAGE);
    if on_page == 0 {
        return;
    }
    let cur = st.cursor.min(on_page - 1) as isize;
    let mut row = cur / LOCKER_COLS as isize + drow;
    let mut col = cur % LOCKER_COLS as isize + dcol;

    if col < 0 {
        if row > 0 {
            row -= 1;
            col = LOCKER_COLS as isize - 1;
        } else if st.page > 0 {
            st.page -= 1;
            let new_on = total
                .saturating_sub(st.page * LOCKER_PER_PAGE)
                .min(LOCKER_PER_PAGE);
            st.cursor = new_on.saturating_sub(1);
            return;
        } else {
            col = 0;
        }
    } else if col >= LOCKER_COLS as isize {
        if (row + 1) * LOCKER_COLS as isize <= (on_page as isize - 1) {
            row += 1;
            col = 0;
        } else if st.page + 1 < pages {
            st.page += 1;
            st.cursor = 0;
            return;
        } else {
            col = (on_page as isize - 1) % LOCKER_COLS as isize;
        }
    }

    if row < 0 {
        if st.page > 0 {
            st.page -= 1;
            let new_on = total
                .saturating_sub(st.page * LOCKER_PER_PAGE)
                .min(LOCKER_PER_PAGE);
            let target = (LOCKER_ROWS - 1) * LOCKER_COLS + col as usize;
            st.cursor = target.min(new_on.saturating_sub(1));
        } else {
            st.cursor = col as usize;
        }
        return;
    }

    let candidate = (row as usize) * LOCKER_COLS + (col as usize);
    if row as usize >= LOCKER_ROWS || (st.page * LOCKER_PER_PAGE + candidate >= total) {
        if st.page + 1 < pages {
            st.page += 1;
            let new_on = total
                .saturating_sub(st.page * LOCKER_PER_PAGE)
                .min(LOCKER_PER_PAGE);
            st.cursor = (col as usize).min(new_on.saturating_sub(1));
        } else {
            st.cursor = on_page.saturating_sub(1);
        }
        return;
    }

    st.cursor = candidate.min(on_page.saturating_sub(1));
}

#[cfg(windows)]
fn tick_locker_input(
    screen_w: i32,
    screen_h: i32,
    pad_buttons: u16,
    pad_sticks: Option<(f32, f32, f32, f32, f32, f32)>,
) {
    use crate::input::{
        PAD_A, PAD_B, PAD_BACK, PAD_DOWN, PAD_LB, PAD_LEFT, PAD_R3, PAD_RB, PAD_RIGHT, PAD_UP,
        PAD_X, PAD_Y,
    };

    static PREV_PAD: AtomicU32 = AtomicU32::new(0);
    static PREV_LT: AtomicBool = AtomicBool::new(false);
    static PREV_RT: AtomicBool = AtomicBool::new(false);
    static PREV_LMB: AtomicBool = AtomicBool::new(false);
    static PREV_RMB: AtomicBool = AtomicBool::new(false);
    static PREV_VKS: OnceLock<Mutex<[bool; 256]>> = OnceLock::new();
    static LAST_MOUSE: OnceLock<Mutex<(f32, f32)>> = OnceLock::new();
    static NAV_REPEAT: OnceLock<Mutex<Option<(i8, i8, Instant)>>> = OnceLock::new();
    static RS_PAGE_REPEAT: OnceLock<Mutex<Option<(i8, Instant)>>> = OnceLock::new();

    let vks_lock = PREV_VKS.get_or_init(|| Mutex::new([false; 256]));
    let mut vks = vks_lock.lock().unwrap_or_else(|e| e.into_inner());

    let lt_down = pad_sticks.is_some_and(|s| s.4 > 0.45);
    let rt_down = pad_sticks.is_some_and(|s| s.5 > 0.45);
    let lmb_down = mouse_button_down(0, 0x01);
    let rmb_down = mouse_button_down(1, 0x02);

    if LOCKER_PRIME_PENDING.swap(false, Ordering::Relaxed) {
        unlock_and_center_cursor(screen_w, screen_h);
        PREV_PAD.store(u32::from(pad_buttons), Ordering::Relaxed);
        PREV_LT.store(lt_down, Ordering::Relaxed);
        PREV_RT.store(rt_down, Ordering::Relaxed);
        PREV_LMB.store(lmb_down, Ordering::Relaxed);
        PREV_RMB.store(rmb_down, Ordering::Relaxed);
        for vk in 0..256usize {
            vks[vk] = crate::poll::down(vk as u8);
        }
        return;
    }

    let mut key_pressed = |vk: u8| -> bool {
        let now = crate::poll::down(vk);
        let prev = vks[vk as usize];
        vks[vk as usize] = now;
        now && !prev
    };

    let prev_pad = PREV_PAD.swap(u32::from(pad_buttons), Ordering::Relaxed) as u16;
    let pad_pressed = pad_buttons & !prev_pad;
    let lt_pressed = lt_down && !PREV_LT.swap(lt_down, Ordering::Relaxed);
    let rt_pressed = rt_down && !PREV_RT.swap(rt_down, Ordering::Relaxed);
    let lmb_clicked = lmb_down && !PREV_LMB.swap(lmb_down, Ordering::Relaxed);
    let rmb_clicked = rmb_down && !PREV_RMB.swap(rmb_down, Ordering::Relaxed);

    if pad_pressed != 0 || lt_pressed || rt_pressed {
        INPUT_IS_PAD.store(true, Ordering::Relaxed);
    }

    let (vw, vh) = virtual_size();
    let layout = LockerLayout::compute(vw, vh);
    let (_, fav_set) = favorites_snapshot();

    let locker_lock = LOCKER.get_or_init(|| Mutex::new(LockerState::default()));
    let mut close_now = false;
    let mut play_idx: Option<usize> = None;
    let mut fav_toggle_idx: Option<usize> = None;
    let mut open_wheel_after = false;

    {
        let mut st = locker_lock.lock().unwrap_or_else(|e| e.into_inner());
        rebuild_locker_if_dirty(&mut st, &fav_set);
        let total = st.filtered.len();
        let pages = total.div_ceil(LOCKER_PER_PAGE).max(1);
        let on_page = total
            .saturating_sub(st.page * LOCKER_PER_PAGE)
            .min(LOCKER_PER_PAGE);

        // Mouse hover tracking
        if let Some((vx, vy)) = cursor_virtual_coords(screen_w, screen_h, vw, vh) {
            CROSSHAIR_VX_X10.store((vx * 10.0).round() as i32, Ordering::Relaxed);
            CROSSHAIR_VY_X10.store((vy * 10.0).round() as i32, Ordering::Relaxed);
            let lm = LAST_MOUSE.get_or_init(|| Mutex::new((-1.0, -1.0)));
            let mut last = lm.lock().unwrap_or_else(|e| e.into_inner());
            let moved = (vx - last.0).abs() > 2.0 || (vy - last.1).abs() > 2.0;
            *last = (vx, vy);
            if moved || lmb_clicked || rmb_clicked {
                INPUT_IS_PAD.store(false, Ordering::Relaxed);
            }

            if !INPUT_IS_PAD.load(Ordering::Relaxed) {
                let hit = layout.hit_test(vx, vy, on_page, !st.search.is_empty());
                st.hovered_ui = hit;
                st.hovered_card = match hit {
                    Some(LockerHit::Card(i) | LockerHit::CardStar(i)) => Some(i),
                    _ => None,
                };
                st.hovered_star = match hit {
                    Some(LockerHit::CardStar(i)) => Some(i),
                    _ => None,
                };
                if moved && let Some(i) = st.hovered_card {
                    st.cursor = i;
                }
            } else {
                st.hovered_ui = None;
                st.hovered_card = None;
                st.hovered_star = None;
            }

            if lmb_clicked {
                let hit = layout.hit_test(vx, vy, on_page, !st.search.is_empty());
                match hit {
                    Some(LockerHit::SearchBox) => {
                        st.search_focused = true;
                    }
                    Some(LockerHit::ClearSearch) => {
                        st.search.clear();
                        st.search_focused = true;
                        st.page = 0;
                        st.dirty = true;
                    }
                    Some(LockerHit::CloseBtn) => {
                        close_now = true;
                    }
                    Some(LockerHit::SortBtn) => {
                        st.search_focused = false;
                        st.sort = st.sort.step(1);
                        st.page = 0;
                        st.dirty = true;
                    }
                    Some(LockerHit::RarityBtn) => {
                        st.search_focused = false;
                        st.rarity = st.rarity.step(1);
                        st.page = 0;
                        st.dirty = true;
                    }
                    Some(LockerHit::FullPackBtn) => {
                        st.search_focused = false;
                        let _ = start_full_pack_download();
                    }
                    Some(LockerHit::WheelModeBtn) => {
                        st.search_focused = false;
                        close_now = true;
                        open_wheel_after = true;
                    }
                    Some(LockerHit::CategoryTab(cat)) => {
                        st.search_focused = false;
                        st.category = cat;
                        st.page = 0;
                        st.cursor = 0;
                        st.dirty = true;
                    }
                    Some(LockerHit::PrevPage) => {
                        st.search_focused = false;
                        st.page = (st.page + pages - 1) % pages;
                        st.cursor = 0;
                    }
                    Some(LockerHit::NextPage) => {
                        st.search_focused = false;
                        st.page = (st.page + 1) % pages;
                        st.cursor = 0;
                    }
                    Some(LockerHit::CardStar(slot)) => {
                        st.search_focused = false;
                        if let Some(&idx) = st.filtered.get(st.page * LOCKER_PER_PAGE + slot) {
                            fav_toggle_idx = Some(idx);
                        }
                    }
                    Some(LockerHit::Card(slot)) => {
                        st.search_focused = false;
                        st.cursor = slot;
                        if let Some(&idx) = st.filtered.get(st.page * LOCKER_PER_PAGE + slot) {
                            play_idx = Some(idx);
                        }
                    }
                    None => {
                        st.search_focused = false;
                        if !layout.panel.contains(vx, vy) {
                            close_now = true;
                        }
                    }
                }
            } else if rmb_clicked {
                let hit = layout.hit_test(vx, vy, on_page, !st.search.is_empty());
                if let Some(LockerHit::Card(slot) | LockerHit::CardStar(slot)) = hit
                    && let Some(&idx) = st.filtered.get(st.page * LOCKER_PER_PAGE + slot)
                {
                    fav_toggle_idx = Some(idx);
                }
            }
        }

        // Scroll wheel paginates Locker
        let notches = crate::knobs::take_wheel();
        if notches != 0 {
            let mult = if crate::poll::down(0x10) { 5 } else { 1 };
            let next = (st.page as i32 - notches * mult).rem_euclid(pages as i32) as usize;
            st.page = next;
            st.cursor = 0;
        }

        // Controller & Keyboard controls
        let ctrl = crate::poll::down(0x11);
        let shift = crate::poll::down(0x10);
        if key_pressed(0x1B) {
            if st.search_focused {
                st.search_focused = false;
            } else {
                close_now = true;
            }
        } else if (pad_pressed & (PAD_B | PAD_BACK)) != 0 {
            close_now = true;
        } else if (ctrl && key_pressed(b'F')) || (!st.search_focused && key_pressed(0xBF)) {
            st.search_focused = true;
        } else if st.search_focused {
            if key_pressed(0x0D) || key_pressed(0x09) {
                st.search_focused = false;
            } else {
                if key_pressed(0x08) && !st.search.is_empty() {
                    st.search.pop();
                    st.page = 0;
                    st.dirty = true;
                }
                for vk in (b'0'..=b'9').chain(b'A'..=b'Z') {
                    if key_pressed(vk) && st.search.len() < 32 {
                        let ch = (vk as char).to_ascii_lowercase();
                        st.search.push(ch);
                        st.page = 0;
                        st.dirty = true;
                    }
                }
                if key_pressed(0x20) && st.search.len() < 32 {
                    st.search.push(' ');
                    st.page = 0;
                    st.dirty = true;
                }
                if key_pressed(0xBD) && st.search.len() < 32 {
                    st.search.push(if shift { '_' } else { '-' });
                    st.page = 0;
                    st.dirty = true;
                }
            }
        } else {
            // Grid directional input (Arrows / WASD / D-Pad / smooth Left Stick repeat)
            let dir: (i8, i8) = if key_pressed(0x25) || key_pressed(b'A') || (pad_pressed & PAD_LEFT) != 0 {
                (-1, 0)
            } else if key_pressed(0x27) || key_pressed(b'D') || (pad_pressed & PAD_RIGHT) != 0 {
                (1, 0)
            } else if key_pressed(0x26) || key_pressed(b'W') || (pad_pressed & PAD_UP) != 0 {
                (0, -1)
            } else if key_pressed(0x28) || key_pressed(b'S') || (pad_pressed & PAD_DOWN) != 0 {
                (0, 1)
            } else {
                let held_dir = if let Some((lx, ly, ..)) = pad_sticks {
                    if lx < -0.42 {
                        (-1, 0)
                    } else if lx > 0.42 {
                        (1, 0)
                    } else if ly > 0.42 {
                        (0, -1)
                    } else if ly < -0.42 {
                        (0, 1)
                    } else {
                        (0, 0)
                    }
                } else {
                    (0, 0)
                };
                if held_dir != (0, 0) {
                    INPUT_IS_PAD.store(true, Ordering::Relaxed);
                }
                let rep = NAV_REPEAT.get_or_init(|| Mutex::new(None));
                let mut rg = rep.lock().unwrap_or_else(|e| e.into_inner());
                if held_dir == (0, 0) {
                    *rg = None;
                    (0, 0)
                } else {
                    let now = Instant::now();
                    match *rg {
                        Some((px, py, at)) if px == held_dir.0 && py == held_dir.1 => {
                            if now >= at {
                                *rg = Some((held_dir.0, held_dir.1, now + Duration::from_millis(105)));
                                held_dir
                            } else {
                                (0, 0)
                            }
                        }
                        _ => {
                            *rg = Some((held_dir.0, held_dir.1, now + Duration::from_millis(220)));
                            held_dir
                        }
                    }
                }
            };

            if dir != (0, 0) {
                locker_move_cursor(&mut st, isize::from(dir.0), isize::from(dir.1));
            }

            if (pad_pressed & PAD_A) != 0 || key_pressed(0x0D) {
                if let Some(&idx) = st.filtered.get(st.page * LOCKER_PER_PAGE + st.cursor) {
                    play_idx = Some(idx);
                }
            }
            if (pad_pressed & PAD_X) != 0 || key_pressed(b'F') {
                if let Some(&idx) = st.filtered.get(st.page * LOCKER_PER_PAGE + st.cursor) {
                    fav_toggle_idx = Some(idx);
                }
            }
            if key_pressed(0x20) {
                stop_emote();
            }
            if key_pressed(b'L') {
                close_now = true;
            }
            // Category tabs: Tab / Q / E / LB / RB
            if (pad_pressed & PAD_LB) != 0 || key_pressed(b'Q') {
                st.category = st.category.step(-1);
                st.page = 0;
                st.cursor = 0;
                st.dirty = true;
            }
            if (pad_pressed & PAD_RB) != 0 || key_pressed(b'E') || key_pressed(0x09) {
                st.category = st.category.step(1);
                st.page = 0;
                st.cursor = 0;
                st.dirty = true;
            }
            // Sort: Y (pad or keyboard)
            if (pad_pressed & PAD_Y) != 0 || key_pressed(b'Y') {
                st.sort = st.sort.step(1);
                st.page = 0;
                st.dirty = true;
            }
            // Rarity filter: R or R3
            if key_pressed(b'R') || (pad_pressed & PAD_R3) != 0 {
                st.rarity = st.rarity.step(1);
                st.page = 0;
                st.cursor = 0;
                st.dirty = true;
            }
            // Right stick vertical page scroll
            let rs_page_delta: i32 = if let Some((_, _, _, ry, ..)) = pad_sticks {
                let d = if ry > 0.62 { -1i8 } else if ry < -0.62 { 1i8 } else { 0i8 };
                if d != 0 {
                    INPUT_IS_PAD.store(true, Ordering::Relaxed);
                }
                let rep = RS_PAGE_REPEAT.get_or_init(|| Mutex::new(None));
                let mut rg = rep.lock().unwrap_or_else(|e| e.into_inner());
                if d == 0 {
                    *rg = None;
                    0
                } else {
                    let now = Instant::now();
                    match *rg {
                        Some((pd, at)) if pd == d => {
                            if now >= at {
                                *rg = Some((d, now + Duration::from_millis(220)));
                                i32::from(d)
                            } else {
                                0
                            }
                        }
                        _ => {
                            *rg = Some((d, now + Duration::from_millis(250)));
                            i32::from(d)
                        }
                    }
                }
            } else {
                0
            };
            // Pagination: PgUp/PgDn / , / . / LT / RT / Right Stick
            if lt_pressed || key_pressed(0x21) || key_pressed(0xBC) || rs_page_delta < 0 {
                let mult = if shift { 5 } else { 1 };
                st.page = (st.page as i32 - mult).rem_euclid(pages as i32) as usize;
                st.cursor = 0;
            }
            if rt_pressed || key_pressed(0x22) || key_pressed(0xBE) || rs_page_delta > 0 {
                let mult = if shift { 5 } else { 1 };
                st.page = (st.page as i32 + mult).rem_euclid(pages as i32) as usize;
                st.cursor = 0;
            }
        }
    }

    if let Some(idx) = fav_toggle_idx {
        let _ = toggle_favorite_index(idx);
    }
    if let Some(idx) = play_idx {
        if ACTIVE_EMOTE.load(Ordering::Relaxed) == idx as i32 {
            stop_emote();
        } else {
            trigger_emote(idx);
        }
    }
    if close_now {
        close_locker();
        crate::input::pad_closed(pad_buttons);
        if open_wheel_after {
            WHEEL_ENABLED.store(true, Ordering::Relaxed);
            WHEEL_OPEN.store(true, Ordering::Relaxed);
            WHEEL_PINNED.store(true, Ordering::Relaxed);
            unlock_and_center_cursor(screen_w, screen_h);
        }
    }
}

/// Polls hold/tap `Z` or a quick press of the pad's `RB + B` (the wheel then
/// stays up until `RB + B`, `B`, `Esc` or a chosen emote closes it) to show the Emote Wheel,
/// routes to Locker when open, freezes game camera/pad while overlays own focus,
/// supports single-thumb LS/RS sticky aim + `A`/`R3`/`RT`/Click play, `X`/`F` favorite ★,
/// `Tab`/`Y` Favorites ↔ All, `L3`/`L` Locker, and walking emotes.
#[cfg(windows)]
pub fn tick_input(
    menu_open: bool,
    screen_w: i32,
    screen_h: i32,
    pad_buttons: u16,
    pad_sticks: Option<(f32, f32, f32, f32, f32, f32)>,
) {
    use crate::input::{
        PAD_A, PAD_B, PAD_LB, PAD_LEFT, PAD_R3, PAD_RB, PAD_RIGHT, PAD_X,
    };
    static PREV_Q: AtomicBool = AtomicBool::new(false);
    static PREV_E: AtomicBool = AtomicBool::new(false);
    static PREV_LT: AtomicBool = AtomicBool::new(false);
    static PREV_RT: AtomicBool = AtomicBool::new(false);
    static PREV_PAD_DL: AtomicBool = AtomicBool::new(false);
    static PREV_PAD_DR: AtomicBool = AtomicBool::new(false);
    static PREV_Y_KEY: AtomicBool = AtomicBool::new(false);
    static PREV_X_FAV: AtomicBool = AtomicBool::new(false);
    static PREV_Z: AtomicBool = AtomicBool::new(false);
    static OPEN_PRESS: Mutex<crate::holdkey::LongPress> =
        Mutex::new(crate::holdkey::LongPress::new());
    static PREV_PAD_CONFIRM: AtomicBool = AtomicBool::new(false);
    static PREV_PAD_B: AtomicBool = AtomicBool::new(false);
    static PREV_LMB: AtomicBool = AtomicBool::new(false);
    static PREV_RMB: AtomicBool = AtomicBool::new(false);
    static PREV_ESC: AtomicBool = AtomicBool::new(false);
    static PREV_NUM: [AtomicBool; 8] = [const { AtomicBool::new(false) }; 8];
    static LAST_WHEEL_MOUSE: OnceLock<Mutex<(f32, f32)>> = OnceLock::new();

    audio_tick();

    if !crate::poll::focused() {
        if WHEEL_OPEN.load(Ordering::Relaxed) {
            close_wheel();
        }
        if LOCKER_OPEN.load(Ordering::Relaxed) {
            close_locker();
        }
        PREV_Z.store(false, Ordering::Relaxed);
        OPEN_PRESS.lock().unwrap_or_else(|e| e.into_inner()).reset();
        PREV_LMB.store(false, Ordering::Relaxed);
        PREV_RMB.store(false, Ordering::Relaxed);
        return;
    }

    if LOCKER_OPEN.load(Ordering::Relaxed) {
        // A View held through the locker must not show the wheel the
        // moment the locker closes.
        OPEN_PRESS.lock().unwrap_or_else(|e| e.into_inner()).reset();
        if menu_open {
            close_locker();
            return;
        }
        tick_locker_input(screen_w, screen_h, pad_buttons, pad_sticks);
        return;
    }

    if !WHEEL_ENABLED.load(Ordering::Relaxed) || menu_open {
        close_wheel();
        PREV_Z.store(false, Ordering::Relaxed);
        OPEN_PRESS.lock().unwrap_or_else(|e| e.into_inner()).reset();
        return;
    }

    // Keyboard Y toggles NPC Party Mode sync.
    let y_key_down = crate::poll::down(0x59); // 'Y'
    if y_key_down && !PREV_Y_KEY.swap(true, Ordering::Relaxed) {
        let next = !PARTY_ENABLED.load(Ordering::Relaxed);
        PARTY_ENABLED.store(next, Ordering::Relaxed);
        push_action(EmoteAction::ToggleParty);
    } else if !y_key_down {
        PREV_Y_KEY.store(false, Ordering::Relaxed);
    }

    // Active emote movement handling while wheel is closed.
    let active_idx = ACTIVE_EMOTE.load(Ordering::Relaxed);
    if active_idx >= 0 && !WHEEL_OPEN.load(Ordering::Relaxed) {
        let entry = catalog::EMOTES.get(active_idx as usize);
        let can_walk = entry.is_some_and(|e| e.can_walk);
        let w_down = crate::poll::down(0x57); // W
        let cancel_keys = [0x41u8, 0x53, 0x44, 0x20] // A, S, D, Space
            .iter()
            .any(|&vk| crate::poll::down(vk));
        let (stick_fwd, stick_cancel) = match pad_sticks {
            Some((lx, ly, ..)) => (ly > 0.35 && lx.abs() < 0.65, lx.abs() > 0.45 || ly < -0.45),
            None => (false, false),
        };
        if can_walk {
            if cancel_keys || stick_cancel {
                stop_emote();
            } else {
                let fwd = w_down || stick_fwd;
                let was_walk = CURRENT_WALKING.load(Ordering::Relaxed);
                if fwd != was_walk {
                    CURRENT_WALKING.store(fwd, Ordering::Relaxed);
                    push_action(EmoteAction::SwitchWalk {
                        index: active_idx as usize,
                        walking: fwd,
                    });
                }
            }
        } else {
            let stick_moving = pad_sticks.is_some_and(|(lx, ly, ..)| lx.hypot(ly) > 0.45);
            if w_down || cancel_keys || stick_moving {
                stop_emote();
            }
        }
    }

    // Keyboard Z, or the pad's RB + B, shows the wheel.
    let z_down = crate::poll::down(0x5A);
    let z_pressed = z_down && !PREV_Z.swap(true, Ordering::Relaxed);
    let z_released = !z_down && PREV_Z.swap(false, Ordering::Relaxed);

    // One quick RB + B opens the wheel and stays up; the next RB + B, B, Esc
    // or picking an emote closes it.
    let open_now = (pad_buttons & (PAD_RB | PAD_B)) == (PAD_RB | PAD_B);
    let open_long = OPEN_PRESS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .step(open_now, Instant::now(), OPEN_LONG);

    let rt_down_now = pad_sticks.is_some_and(|s| s.5 > 0.45);
    let confirm_down_now = (pad_buttons & (PAD_A | PAD_R3)) != 0 || rt_down_now;

    if open_long {
        if WHEEL_OPEN.load(Ordering::Relaxed) {
            close_wheel();
            crate::input::pad_closed(pad_buttons);
            return;
        } else {
            ensure_favorites_loaded();
            unlock_and_center_cursor(screen_w, screen_h);
            INPUT_IS_PAD.store(true, Ordering::Relaxed);
            WHEEL_OPEN.store(true, Ordering::Relaxed);
            WHEEL_PINNED.store(true, Ordering::Relaxed);
            SELECTED_SLICE.store(-1, Ordering::Relaxed);
            HOVER_CENTER_STOP.store(false, Ordering::Relaxed);
            *WHEEL_OPEN_AT
                .get_or_init(|| Mutex::new(None))
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
            // Mask the buttons down on the open frame so opening never
            // turns a page or misfires a confirm.
            PREV_E.store((pad_buttons & PAD_RB) != 0, Ordering::Relaxed);
            PREV_Q.store((pad_buttons & PAD_LB) != 0, Ordering::Relaxed);
            PREV_PAD_DL.store((pad_buttons & PAD_LEFT) != 0, Ordering::Relaxed);
            PREV_PAD_DR.store((pad_buttons & PAD_RIGHT) != 0, Ordering::Relaxed);
            PREV_PAD_CONFIRM.store(confirm_down_now, Ordering::Relaxed);
            PREV_PAD_B.store((pad_buttons & PAD_B) != 0, Ordering::Relaxed);
            PREV_X_FAV.store((pad_buttons & PAD_X) != 0, Ordering::Relaxed);
            PREV_RT.store(rt_down_now, Ordering::Relaxed);
            PREV_LMB.store(mouse_button_down(0, 0x01), Ordering::Relaxed);
            PREV_RMB.store(mouse_button_down(1, 0x02), Ordering::Relaxed);
        }
    } else if z_pressed {
        if WHEEL_OPEN.load(Ordering::Relaxed) && WHEEL_PINNED.load(Ordering::Relaxed) {
            close_wheel();
            return;
        }
        ensure_favorites_loaded();
        unlock_and_center_cursor(screen_w, screen_h);
        INPUT_IS_PAD.store(false, Ordering::Relaxed);
        WHEEL_OPEN.store(true, Ordering::Relaxed);
        WHEEL_PINNED.store(false, Ordering::Relaxed);
        SELECTED_SLICE.store(-1, Ordering::Relaxed);
        HOVER_CENTER_STOP.store(false, Ordering::Relaxed);
        *WHEEL_OPEN_AT
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        PREV_LMB.store(mouse_button_down(0, 0x01), Ordering::Relaxed);
        PREV_RMB.store(mouse_button_down(1, 0x02), Ordering::Relaxed);
        PREV_PAD_CONFIRM.store(confirm_down_now, Ordering::Relaxed);
        PREV_PAD_B.store((pad_buttons & PAD_B) != 0, Ordering::Relaxed);
        PREV_X_FAV.store((pad_buttons & PAD_X) != 0, Ordering::Relaxed);
        PREV_RT.store(rt_down_now, Ordering::Relaxed);
    }

    if !WHEEL_OPEN.load(Ordering::Relaxed) {
        return;
    }

    // Close on Escape or Controller B.
    let esc_down = crate::poll::down(0x1B);
    let esc_pressed = esc_down && !PREV_ESC.swap(true, Ordering::Relaxed);
    if !esc_down {
        PREV_ESC.store(false, Ordering::Relaxed);
    }
    let pad_b_down = (pad_buttons & PAD_B) != 0;
    let pad_b_pressed = pad_b_down && !PREV_PAD_B.swap(true, Ordering::Relaxed);
    if !pad_b_down {
        PREV_PAD_B.store(false, Ordering::Relaxed);
    }
    if esc_pressed || pad_b_pressed {
        close_wheel();
        if pad_b_pressed {
            crate::input::pad_closed(pad_buttons);
        }
        return;
    }

    // Controller Y or Tab switches Favorites <-> All Emotes.
    static PREV_TAB: AtomicBool = AtomicBool::new(false);
    static PREV_Y_PAD: AtomicBool = AtomicBool::new(false);
    let tab_down = crate::poll::down(0x09);
    let tab_pressed = tab_down && !PREV_TAB.swap(true, Ordering::Relaxed);
    if !tab_down {
        PREV_TAB.store(false, Ordering::Relaxed);
    }
    let pad_y_down = (pad_buttons & crate::input::PAD_Y) != 0;
    let pad_y_pressed = pad_y_down && !PREV_Y_PAD.swap(true, Ordering::Relaxed);
    if !pad_y_down {
        PREV_Y_PAD.store(false, Ordering::Relaxed);
    }
    if tab_pressed || pad_y_pressed {
        if pad_y_pressed {
            INPUT_IS_PAD.store(true, Ordering::Relaxed);
        }
        toggle_wheel_mode();
        if INPUT_IS_PAD.load(Ordering::Relaxed) {
            SELECTED_SLICE.store(0, Ordering::Relaxed);
        }
    }

    // Right-click advances page.
    let rmb_down = mouse_button_down(1, 0x02);
    let rmb_clicked = rmb_down && !PREV_RMB.swap(true, Ordering::Relaxed);
    if !rmb_down {
        PREV_RMB.store(false, Ordering::Relaxed);
    }
    if rmb_clicked {
        step_page(1);
    }

    // Mouse Wheel / Q / E / , / . / PgUp / PgDn / LB / RB / D-Pad L-R (and LT jumps -10 pages).
    let step_mult: i32 = if crate::poll::down(0x10) { 10 } else { 1 };
    let notches = crate::knobs::take_wheel();
    if notches != 0 {
        step_page(-(notches * step_mult));
    }

    let lt_down = pad_sticks.is_some_and(|s| s.4 > 0.45);
    let lt_pressed = lt_down && !PREV_LT.swap(lt_down, Ordering::Relaxed);
    if lt_pressed {
        INPUT_IS_PAD.store(true, Ordering::Relaxed);
        step_page(-10);
    }

    let dl_allowed = (pad_buttons & PAD_LEFT) != 0;
    let dr_allowed = (pad_buttons & PAD_RIGHT) != 0;
    let dl_pressed = dl_allowed && !PREV_PAD_DL.swap(true, Ordering::Relaxed);
    if !dl_allowed {
        PREV_PAD_DL.store(false, Ordering::Relaxed);
    }
    let dr_pressed = dr_allowed && !PREV_PAD_DR.swap(true, Ordering::Relaxed);
    if !dr_allowed {
        PREV_PAD_DR.store(false, Ordering::Relaxed);
    }

    let lb_allowed = (pad_buttons & PAD_LB) != 0;
    let rb_allowed = (pad_buttons & PAD_RB) != 0;
    let prev_k = crate::poll::down(0x51)
        || crate::poll::down(0xBC) // ','
        || crate::poll::down(0x21) // PageUp
        || lb_allowed;
    let next_k = crate::poll::down(0x45)
        || crate::poll::down(0xBE) // '.'
        || crate::poll::down(0x22) // PageDown
        || rb_allowed;
    if (prev_k && !PREV_Q.swap(true, Ordering::Relaxed)) || dl_pressed {
        if lb_allowed || dl_pressed {
            INPUT_IS_PAD.store(true, Ordering::Relaxed);
        }
        step_page(-step_mult);
    } else if !prev_k {
        PREV_Q.store(false, Ordering::Relaxed);
    }
    if (next_k && !PREV_E.swap(true, Ordering::Relaxed)) || dr_pressed {
        if rb_allowed || dr_pressed {
            INPUT_IS_PAD.store(true, Ordering::Relaxed);
        }
        step_page(step_mult);
    } else if !next_k {
        PREV_E.store(false, Ordering::Relaxed);
    }

    let (fav_order, _) = favorites_snapshot();
    let fav_mode = WHEEL_FAV_MODE.load(Ordering::Relaxed);
    let total_pages = wheel_page_count_for(fav_mode, fav_order.len());
    let page = (CURRENT_PAGE.load(Ordering::Relaxed) as usize).min(total_pages - 1);

    // Number keys 1..8 quick access.
    for k in 0..8u8 {
        let down = crate::poll::down(0x31 + k);
        let pressed = down && !PREV_NUM[k as usize].swap(true, Ordering::Relaxed);
        if !down {
            PREV_NUM[k as usize].store(false, Ordering::Relaxed);
        }
        if pressed {
            if let Some(idx) = wheel_item_index(fav_mode, &fav_order, page, k as usize) {
                trigger_emote(idx);
                close_wheel();
                return;
            }
        }
    }

    // Aim selection via LS/RS (sticky tile highlight) or the mouse cursor.
    let (vw, vh) = virtual_size();
    let scale = wheelgfx::scale(vh);
    let wcx = vw * 0.5;
    let wcy = vh * 0.5;
    let hub_r = wheelgfx::HUB * scale;
    let mut slice = SELECTED_SLICE.load(Ordering::Relaxed);
    let mut over_center_stop = false;

    let stick_vec = pad_sticks.and_then(|(lx, ly, rx, ry, ..)| {
        let lm = lx.hypot(ly);
        let rm = rx.hypot(ry);
        if rm >= lm && rm > 0.32 {
            Some((rx, ry))
        } else if lm > 0.32 {
            Some((lx, ly))
        } else {
            None
        }
    });

    if let Some((sx, sy)) = stick_vec {
        INPUT_IS_PAD.store(true, Ordering::Relaxed);
        // The stick's y is up, the screen's down.
        let at = wheelgfx::slot_toward(sx, -sy);
        slice = at as i32;
        let (ox, oy) = wheelgfx::item_offset(at, scale);
        CROSSHAIR_VX_X10.store(((wcx + ox) * 10.0).round() as i32, Ordering::Relaxed);
        CROSSHAIR_VY_X10.store(((wcy + oy) * 10.0).round() as i32, Ordering::Relaxed);
    } else if let Some((vx, vy)) = cursor_virtual_coords(screen_w, screen_h, vw, vh) {
        let lm = LAST_WHEEL_MOUSE.get_or_init(|| Mutex::new((-1.0, -1.0)));
        let mut last = lm.lock().unwrap_or_else(|e| e.into_inner());
        let moved = (vx - last.0).abs() > 2.5 || (vy - last.1).abs() > 2.5;
        *last = (vx, vy);
        let lmb_raw = mouse_button_down(0, 0x01);
        if moved || lmb_raw {
            INPUT_IS_PAD.store(false, Ordering::Relaxed);
        }

        if !INPUT_IS_PAD.load(Ordering::Relaxed) {
            CROSSHAIR_VX_X10.store((vx * 10.0).round() as i32, Ordering::Relaxed);
            CROSSHAIR_VY_X10.store((vy * 10.0).round() as i32, Ordering::Relaxed);
            let dx = vx - wcx;
            let dy = vy - wcy;
            if dx.hypot(dy) > hub_r {
                slice = wheelgfx::slot_toward(dx, dy) as i32;
            } else {
                slice = -1;
                if ACTIVE_EMOTE.load(Ordering::Relaxed) >= 0 {
                    over_center_stop = true;
                }
            }
        } else if slice < 0 {
            slice = 0;
        }
    }
    SELECTED_SLICE.store(slice, Ordering::Relaxed);
    HOVER_CENTER_STOP.store(over_center_stop, Ordering::Relaxed);

    // X (Controller) or F (Keyboard): star/unstar currently hovered wheel slice.
    let fav_key_down = crate::poll::down(b'F') || (pad_buttons & PAD_X) != 0;
    let fav_key_pressed = fav_key_down && !PREV_X_FAV.swap(true, Ordering::Relaxed);
    if !fav_key_down {
        PREV_X_FAV.store(false, Ordering::Relaxed);
    }
    if fav_key_pressed && slice >= 0 {
        if let Some(idx) = wheel_item_index(fav_mode, &fav_order, page, slice as usize) {
            let _ = toggle_favorite_index(idx);
        }
    }

    // Left-click OR Controller A / R3 / RT confirms selection with zero claw grip.
    let lmb_down = mouse_button_down(0, 0x01);
    let lmb_clicked = lmb_down && !PREV_LMB.swap(true, Ordering::Relaxed);
    if !lmb_down {
        PREV_LMB.store(false, Ordering::Relaxed);
    }
    let _rt_unused = PREV_RT.swap(rt_down_now, Ordering::Relaxed);
    let pad_confirm_clicked = confirm_down_now && !PREV_PAD_CONFIRM.swap(true, Ordering::Relaxed);
    if !confirm_down_now {
        PREV_PAD_CONFIRM.store(false, Ordering::Relaxed);
    }

    let click_x = CROSSHAIR_VX_X10.load(Ordering::Relaxed) as f32 * 0.1;
    let click_y = CROSSHAIR_VY_X10.load(Ordering::Relaxed) as f32 * 0.1;
    if lmb_clicked
        && !INPUT_IS_PAD.load(Ordering::Relaxed)
        && wheel_tab_rect(vw, vh).contains(click_x, click_y)
    {
        toggle_wheel_mode();
        return;
    }
    if lmb_clicked || pad_confirm_clicked {
        if slice >= 0 {
            if let Some(idx) = wheel_item_index(fav_mode, &fav_order, page, slice as usize) {
                trigger_emote(idx);
                close_wheel();
                if pad_confirm_clicked {
                    crate::input::pad_closed(pad_buttons);
                }
                return;
            }
        } else if over_center_stop || (pad_confirm_clicked && ACTIVE_EMOTE.load(Ordering::Relaxed) >= 0) {
            stop_emote();
            close_wheel();
            if pad_confirm_clicked {
                crate::input::pad_closed(pad_buttons);
            }
            return;
        }
    }

    if z_released && !WHEEL_PINNED.load(Ordering::Relaxed) {
        let held_long = WHEEL_OPEN_AT
            .get()
            .and_then(|m| *m.lock().unwrap_or_else(|e| e.into_inner()))
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(260));
        if held_long && slice >= 0 {
            if let Some(idx) = wheel_item_index(fav_mode, &fav_order, page, slice as usize) {
                trigger_emote(idx);
            }
            close_wheel();
        } else {
            WHEEL_PINNED.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(not(windows))]
pub fn tick_input(
    _menu_open: bool,
    _screen_w: i32,
    _screen_h: i32,
    _pad_buttons: u16,
    _pad_sticks: Option<(f32, f32, f32, f32, f32, f32)>,
) {
    audio_tick();
}

/// Pushes the pack download's progress bar, the Emote Wheel or the Emotes
/// Locker draw commands into `cmds`.
pub fn draw_hud(cmds: &mut Vec<Cmd>) {
    let show_mouse = !INPUT_IS_PAD.load(Ordering::Relaxed);
    if pack_overlay_active() {
        let (vw, vh) = virtual_size();
        draw_pack_progress(cmds, vw, vh);
    }
    if MISSING_AT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some_and(|t| t.elapsed() < MISSING_SHOWN)
    {
        let (vw, vh) = virtual_size();
        draw_missing_hint(cmds, vw, vh);
    }
    if LOCKER_OPEN.load(Ordering::Relaxed) {
        let (vw, vh) = virtual_size();
        let (_, fav_set) = favorites_snapshot();
        let active_idx = ACTIVE_EMOTE.load(Ordering::Relaxed);
        let vx = CROSSHAIR_VX_X10.load(Ordering::Relaxed) as f32 * 0.1;
        let vy = CROSSHAIR_VY_X10.load(Ordering::Relaxed) as f32 * 0.1;
        let locker_lock = LOCKER.get_or_init(|| Mutex::new(LockerState::default()));
        let mut st = locker_lock.lock().unwrap_or_else(|e| e.into_inner());
        rebuild_locker_if_dirty(&mut st, &fav_set);
        build_locker_cmds(
            cmds,
            vw,
            vh,
            &st,
            &fav_set,
            active_idx,
            show_mouse.then_some((vx, vy)),
        );
        return;
    }

    if WHEEL_ENABLED.load(Ordering::Relaxed) && WHEEL_OPEN.load(Ordering::Relaxed) {
        let (vw, vh) = virtual_size();
        let (fav_order, fav_set) = favorites_snapshot();
        let fav_mode = WHEEL_FAV_MODE.load(Ordering::Relaxed);
        let total_pages = wheel_page_count_for(fav_mode, fav_order.len());
        let page = (CURRENT_PAGE.load(Ordering::Relaxed) as usize).min(total_pages - 1);
        let sel = SELECTED_SLICE.load(Ordering::Relaxed);
        let sel_opt = (sel >= 0).then_some(sel as usize);
        let over_stop = HOVER_CENTER_STOP.load(Ordering::Relaxed);
        let active_idx = ACTIVE_EMOTE.load(Ordering::Relaxed);
        let party = PARTY_ENABLED.load(Ordering::Relaxed);
        let vx = CROSSHAIR_VX_X10.load(Ordering::Relaxed) as f32 * 0.1;
        let vy = CROSSHAIR_VY_X10.load(Ordering::Relaxed) as f32 * 0.1;
        build_wheel_cmds_ex(
            cmds,
            vw,
            vh,
            page,
            sel_opt,
            over_stop,
            active_idx,
            party,
            fav_mode,
            &fav_order,
            &fav_set,
            show_mouse.then_some((vx, vy)),
        );
    }
}

#[allow(dead_code)]

fn wrap2(text: &str, max_chars: usize) -> Vec<String> {
    if text.chars().count() <= max_chars {
        return vec![text.to_owned()];
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() <= 1 {
        let mut truncated: String = text.chars().take(max_chars.saturating_sub(2)).collect();
        if text.chars().count() > max_chars {
            truncated.push_str("..");
        }
        return vec![truncated];
    }
    let mut line1 = String::new();
    let mut line2 = String::new();
    for w in words {
        if line2.is_empty() && (line1.is_empty() || line1.len() + 1 + w.len() <= max_chars) {
            if !line1.is_empty() {
                line1.push(' ');
            }
            line1.push_str(w);
        } else {
            if !line2.is_empty() {
                line2.push(' ');
            }
            line2.push_str(w);
        }
    }
    if line2.chars().count() > max_chars {
        let mut cut: String = line2.chars().take(max_chars.saturating_sub(2)).collect();
        cut.push_str("..");
        line2 = cut;
    }
    if line2.is_empty() {
        vec![line1]
    } else {
        vec![line1, line2]
    }
}

fn draw_crosshair(cmds: &mut Vec<Cmd>, vx: f32, vy: f32) {
    cmds.push(Cmd::Circle {
        x: vx,
        y: vy,
        radius: 10.0,
        width: 1.8,
        colour: [255, 255, 255, 225],
    });
    let gap = 4.0_f32;
    let arm = 9.0_f32;
    for (x1, y1, x2, y2) in [
        (vx - arm, vy, vx - gap, vy),
        (vx + gap, vy, vx + arm, vy),
        (vx, vy - arm, vx, vy - gap),
        (vx, vy + gap, vx, vy + arm),
    ] {
        cmds.push(Cmd::Line {
            x1,
            y1,
            x2,
            y2,
            width: 1.8,
            colour: [255, 255, 255, 240],
        });
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_owned()
    } else {
        let mut s: String = text.chars().take(max_chars.saturating_sub(2)).collect();
        s.push_str("..");
        s
    }
}

/// Full-screen Fortnite.gg-inspired Emotes Locker Browser rendered inside
/// CptnTrainer's calm dark-slate showroom palette (<= 220 commands/frame).
fn build_locker_cmds(
    cmds: &mut Vec<Cmd>,
    vw: f32,
    vh: f32,
    st: &LockerState,
    fav_set: &HashSet<usize>,
    active_idx: i32,
    crosshair: Option<(f32, f32)>,
) {
    let lo = LockerLayout::compute(vw, vh);

    // 1. Calm showroom backdrop + bordered window panel
    cmds.push(Cmd::Rect {
        x: 0.0,
        y: 0.0,
        w: vw,
        h: vh,
        colour: [7, 10, 16, 216],
    });
    cmds.push(Cmd::RoundRect {
        x: lo.panel.x - 1.5,
        y: lo.panel.y - 1.5,
        w: lo.panel.w + 3.0,
        h: lo.panel.h + 3.0,
        radius: 15.0,
        colour: [48, 56, 76, 245],
    });
    cmds.push(Cmd::RoundRect {
        x: lo.panel.x,
        y: lo.panel.y,
        w: lo.panel.w,
        h: lo.panel.h,
        radius: 14.0,
        colour: [13, 17, 25, 252],
    });

    // 2. Top Header: Title + Favorites Wheel Counter + Search + Filters + Close
    let total = st.filtered.len();
    let pages = total.div_ceil(LOCKER_PER_PAGE).max(1);
    let fav_n = fav_set.len();
    let fav_wheel_pages = fav_n.div_ceil(PER_PAGE).max(1);
    let ix = lo.panel.x + 26.0;

    cmds.push(Cmd::Text {
        x: ix,
        y: lo.panel.y + 18.0,
        text: "EMOTES LOCKER".to_owned(),
        size: 22.0,
        colour: [244, 246, 252, 255],
    });
    cmds.push(Cmd::Text {
        x: ix,
        y: lo.panel.y + 46.0,
        text: format!(
            "{total} shown  ·  {fav_n} Favorites ({fav_wheel_pages} wheel page{})",
            if fav_wheel_pages == 1 { "" } else { "s" }
        ),
        size: 13.0,
        colour: [148, 160, 184, 245],
    });

    // Search Box
    let search_hot = st.search_focused || st.hovered_ui == Some(LockerHit::SearchBox);
    if search_hot {
        cmds.push(Cmd::RoundRect {
            x: lo.search.x - 1.5,
            y: lo.search.y - 1.5,
            w: lo.search.w + 3.0,
            h: lo.search.h + 3.0,
            radius: 9.0,
            colour: if st.search_focused {
                [86, 178, 250, 235]
            } else {
                [74, 88, 118, 220]
            },
        });
    }
    cmds.push(Cmd::RoundRect {
        x: lo.search.x,
        y: lo.search.y,
        w: lo.search.w,
        h: lo.search.h,
        radius: 8.0,
        colour: [20, 25, 36, 255],
    });
    let search_txt = if st.search.is_empty() && !st.search_focused {
        "Search emotes  (Press / or Click)".to_owned()
    } else if st.search_focused {
        format!("Search: {}_", truncate_chars(&st.search, 22))
    } else {
        format!("Search: {}", truncate_chars(&st.search, 22))
    };
    cmds.push(Cmd::Text {
        x: lo.search.x + 12.0,
        y: lo.search.y + 12.0,
        text: search_txt,
        size: 13.5,
        colour: if st.search.is_empty() && !st.search_focused {
            [118, 130, 152, 235]
        } else {
            [236, 242, 252, 255]
        },
    });
    if !st.search.is_empty() {
        cmds.push(Cmd::Text {
            x: lo.clear_search.x + 11.0,
            y: lo.clear_search.y + 11.0,
            text: "x".to_owned(),
            size: 14.0,
            colour: if st.hovered_ui == Some(LockerHit::ClearSearch) {
                [255, 130, 130, 255]
            } else {
                [160, 170, 190, 220]
            },
        });
    }

    // Rarity, Sort, Close header buttons
    for (hit, rect, label, accent) in [
        (
            LockerHit::RarityBtn,
            lo.rarity_btn,
            st.rarity.label().to_owned(),
            [110, 176, 248, 255],
        ),
        (
            LockerHit::SortBtn,
            lo.sort_btn,
            st.sort.label().to_owned(),
            [238, 198, 92, 255],
        ),
        (
            LockerHit::CloseBtn,
            lo.close_btn,
            "ESC / B".to_owned(),
            [228, 108, 118, 255],
        ),
    ] {
        let hot = st.hovered_ui == Some(hit);
        cmds.push(Cmd::RoundRect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            radius: 8.0,
            colour: if hot {
                [34, 42, 60, 255]
            } else {
                [21, 26, 38, 255]
            },
        });
        let tw = label.chars().count() as f32 * 7.2;
        cmds.push(Cmd::Text {
            x: rect.x + (rect.w - tw).max(16.0) * 0.5,
            y: rect.y + 12.0,
            text: label,
            size: 13.5,
            colour: if hot {
                accent
            } else {
                [216, 224, 240, 245]
            },
        });
    }

    // 3. Category Tabs Strip + Open Wheel Button
    for &(cat, rect) in &lo.tabs {
        let selected = st.category == cat;
        let hot = st.hovered_ui == Some(LockerHit::CategoryTab(cat));
        cmds.push(Cmd::RoundRect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            radius: 7.0,
            colour: if selected {
                [30, 39, 56, 255]
            } else if hot {
                [25, 31, 45, 255]
            } else {
                [18, 22, 32, 255]
            },
        });
        if selected {
            cmds.push(Cmd::Rect {
                x: rect.x + 12.0,
                y: rect.y + rect.h - 3.0,
                w: rect.w - 24.0,
                h: 2.5,
                colour: if cat == LockerCategory::Favorites {
                    [246, 200, 82, 255]
                } else {
                    [82, 186, 252, 255]
                },
            });
        }
        let lbl = cat.label();
        let tw = lbl.chars().count() as f32 * 7.2;
        cmds.push(Cmd::Text {
            x: rect.x + (rect.w - tw).max(12.0) * 0.5,
            y: rect.y + 11.0,
            text: lbl.to_owned(),
            size: 13.5,
            colour: if selected {
                [248, 250, 255, 255]
            } else {
                [168, 178, 198, 235]
            },
        });
    }

    let pack_hot = st.hovered_ui == Some(LockerHit::FullPackBtn);
    let pack_done = full_pack_installed();
    let pack_lbl = full_pack_button_label();
    cmds.push(Cmd::RoundRect {
        x: lo.pack_btn.x,
        y: lo.pack_btn.y,
        w: lo.pack_btn.w,
        h: lo.pack_btn.h,
        radius: 7.0,
        colour: if pack_done {
            [20, 44, 34, 255]
        } else if pack_hot {
            [42, 62, 92, 255]
        } else {
            [26, 38, 56, 255]
        },
    });
    let ptw = pack_lbl.chars().count() as f32 * 7.1;
    cmds.push(Cmd::Text {
        x: lo.pack_btn.x + (lo.pack_btn.w - ptw).max(12.0) * 0.5,
        y: lo.pack_btn.y + 11.0,
        text: pack_lbl.to_owned(),
        size: 13.0,
        colour: if pack_done {
            [116, 232, 162, 255]
        } else {
            [246, 206, 98, 255]
        },
    });

    let wheel_hot = st.hovered_ui == Some(LockerHit::WheelModeBtn);
    cmds.push(Cmd::RoundRect {
        x: lo.wheel_btn.x,
        y: lo.wheel_btn.y,
        w: lo.wheel_btn.w,
        h: lo.wheel_btn.h,
        radius: 7.0,
        colour: if wheel_hot {
            [36, 52, 74, 255]
        } else {
            [24, 34, 48, 255]
        },
    });
    cmds.push(Cmd::Text {
        x: lo.wheel_btn.x + 22.0,
        y: lo.wheel_btn.y + 11.0,
        text: "Open Wheel  [Z]".to_owned(),
        size: 13.5,
        colour: [130, 206, 255, 255],
    });

    // 4. Card Grid (6x3, Fortnite.gg showcase card layout)
    let start = st.page * LOCKER_PER_PAGE;
    let end = (start + LOCKER_PER_PAGE).min(total);
    if start == end {
        let msg = if st.category == LockerCategory::Favorites && fav_n == 0 {
            "No Favorite emotes yet — switch to All Emotes and press F / X or click ★ on any emote."
        } else {
            "No emotes match the current search and filters."
        };
        let mw = msg.chars().count() as f32 * 7.6;
        cmds.push(Cmd::Text {
            x: lo.panel.x + (lo.panel.w - mw) * 0.5,
            y: lo.panel.y + lo.panel.h * 0.5,
            text: msg.to_owned(),
            size: 15.0,
            colour: [158, 170, 192, 235],
        });
    }

    for (slot, &idx) in st.filtered[start..end].iter().enumerate() {
        let entry = &catalog::EMOTES[idx];
        let rect = lo.cards[slot];
        let (rarity_lbl, rarity_acc, rarity_bg) = rarity_meta(entry.rarity);
        let is_fav = fav_set.contains(&idx);
        let is_cursor = slot == st.cursor || st.hovered_card == Some(slot);
        let is_playing = active_idx == idx as i32;

        if is_playing || is_cursor {
            cmds.push(Cmd::RoundRect {
                x: rect.x - 2.0,
                y: rect.y - 2.0,
                w: rect.w + 4.0,
                h: rect.h + 4.0,
                radius: 11.5,
                colour: if is_playing {
                    [92, 224, 146, 240]
                } else {
                    [216, 228, 248, 225]
                },
            });
        }

        // Card dark frame
        cmds.push(Cmd::RoundRect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            radius: 10.0,
            colour: [20, 24, 34, 255],
        });

        // Subtle Fortnite rarity-tinted showcase field
        let art_h = (rect.h - 62.0).max(110.0);
        cmds.push(Cmd::RoundRect {
            x: rect.x + 6.0,
            y: rect.y + 6.0,
            w: rect.w - 12.0,
            h: art_h,
            radius: 7.5,
            colour: rarity_bg,
        });

        // Clean Fortnite rarity accent bar at bottom edge of showcase art
        cmds.push(Cmd::Rect {
            x: rect.x + 6.0,
            y: rect.y + 6.0 + art_h - 3.0,
            w: rect.w - 12.0,
            h: 3.0,
            colour: rarity_acc,
        });

        // Original silhouette sprite centered with true aspect ratio & alpha
        if let Some(sp) = get_packed_sprite(entry.slug) {
            let max_s = (art_h - 24.0).min(rect.w - 34.0);
            let fit = (max_s / sp.w as f32).min(max_s / sp.h as f32);
            let dw = sp.w as f32 * fit;
            let dh = sp.h as f32 * fit;
            cmds.push(Cmd::Sprite {
                x: rect.x + (rect.w - dw) * 0.5,
                y: rect.y + 12.0 + (art_h - 14.0 - dh) * 0.5,
                w: dw,
                h: dh,
                src_w: sp.w,
                src_h: sp.h,
                alpha: 245,
                pixels: sp.data,
            });
        }

        // Star Favorite toggle indicator (top-right, using font-safe `★` glyph)
        let star_hot = st.hovered_star == Some(slot);
        cmds.push(Cmd::Text {
            x: rect.x + rect.w - 28.0,
            y: rect.y + 10.0,
            text: "★".to_owned(),
            size: if is_fav || star_hot { 17.0 } else { 15.0 },
            colour: if is_fav {
                [248, 202, 74, 255]
            } else if star_hot {
                [235, 240, 252, 240]
            } else {
                [88, 98, 120, 130]
            },
        });

        // Single-line nameplate + combined rarity & capability subline
        let title_str = truncate_chars(entry.name, 22);
        cmds.push(Cmd::Text {
            x: rect.x + 12.0,
            y: rect.y + art_h + 13.0,
            text: title_str,
            size: 14.5,
            colour: if is_playing {
                [142, 242, 182, 255]
            } else {
                [242, 245, 252, 255]
            },
        });

        let badges = match (entry.has_audio, entry.can_walk) {
            (true, true) => "  ·  AUDIO  ·  WALK",
            (true, false) => "  ·  AUDIO",
            (false, true) => "  ·  WALK",
            (false, false) => "",
        };
        cmds.push(Cmd::Text {
            x: rect.x + 12.0,
            y: rect.y + art_h + 34.0,
            text: format!("{rarity_lbl}{badges}"),
            size: 11.0,
            colour: rarity_acc,
        });
    }

    // 5. Footer: Active status + Pagination + Compact Key/Pad Legend
    let foot_y = lo.panel.y + lo.panel.h - 46.0;
    let status = if let Some(entry) = (active_idx >= 0)
        .then(|| catalog::EMOTES.get(active_idx as usize))
        .flatten()
    {
        format!("Playing: {}", truncate_chars(entry.name, 28))
    } else {
        "Click / A: Play   ·   F / X / ★: Star Favorite".to_owned()
    };
    cmds.push(Cmd::Text {
        x: ix,
        y: foot_y + 13.0,
        text: status,
        size: 13.0,
        colour: if active_idx >= 0 {
            [130, 232, 174, 255]
        } else {
            [168, 178, 198, 230]
        },
    });

    for (hit, btn, lbl) in [
        (LockerHit::PrevPage, lo.prev_btn, "<"),
        (LockerHit::NextPage, lo.next_btn, ">"),
    ] {
        let hot = st.hovered_ui == Some(hit);
        cmds.push(Cmd::RoundRect {
            x: btn.x,
            y: btn.y,
            w: btn.w,
            h: btn.h,
            radius: 6.0,
            colour: if hot {
                [38, 48, 68, 255]
            } else {
                [22, 27, 38, 255]
            },
        });
        cmds.push(Cmd::Text {
            x: btn.x + 17.0,
            y: btn.y + 8.0,
            text: lbl.to_owned(),
            size: 14.0,
            colour: [232, 238, 248, 255],
        });
    }

    let ptxt = format!("Page {} / {pages}", st.page + 1);
    let pw_est = ptxt.chars().count() as f32 * 7.2;
    cmds.push(Cmd::Text {
        x: lo.panel.x + (lo.panel.w - pw_est) * 0.5,
        y: foot_y + 13.0,
        text: ptxt,
        size: 13.5,
        colour: [228, 235, 248, 255],
    });

    let hint = "LB/RB: Tab   ·   LT/RT/Scroll: Page   ·   Y: Sort   ·   R: Rarity   ·   Esc/B: Close";
    let hw = hint.chars().count() as f32 * 6.45;
    cmds.push(Cmd::Text {
        x: (lo.panel.x + lo.panel.w - 26.0 - hw).max(lo.next_btn.x + lo.next_btn.w + 18.0),
        y: foot_y + 14.0,
        text: hint.to_owned(),
        size: 12.0,
        colour: [148, 158, 180, 225],
    });

    if let Some((vx, vy)) = crosshair {
        draw_crosshair(cmds, vx, vy);
    }
}

#[allow(clippy::too_many_arguments, dead_code)]
fn build_wheel_cmds(
    cmds: &mut Vec<Cmd>,
    vw: f32,
    vh: f32,
    page: usize,
    selected_slot: Option<usize>,
    over_stop: bool,
    active_idx: i32,
    party: bool,
    crosshair: Option<(f32, f32)>,
) {
    build_wheel_cmds_ex(
        cmds,
        vw,
        vh,
        page,
        selected_slot,
        over_stop,
        active_idx,
        party,
        false,
        &[],
        &HashSet::new(),
        crosshair,
    );
}

/// Faithful port of `draw_wheel()` from VI-Emotes/scripts/vi_emotes.luau
/// plus star badges, controller hints,
/// and Locker jump button.
#[allow(clippy::too_many_arguments)]
fn build_wheel_cmds_ex(
    cmds: &mut Vec<Cmd>,
    vw: f32,
    vh: f32,
    page: usize,
    selected_slot: Option<usize>,
    over_stop: bool,
    active_idx: i32,
    party: bool,
    fav_mode: bool,
    fav_order: &[usize],
    fav_set: &HashSet<usize>,
    crosshair: Option<(f32, f32)>,
) {
    /// The inventory wheel's accent: the aimed item's name and glow.
    const TEAL: Colour = [64, 224, 208, 255];
    let total_pages = wheel_page_count_for(fav_mode, fav_order.len());
    let page = page.min(total_pages - 1);
    let s = wheelgfx::scale(vh);
    let cx = vw * 0.5;
    let cy = vh * 0.5;

    // 1. The screen dims, the way the game blurs and dims the world.
    cmds.push(Cmd::Rect {
        x: 0.0,
        y: 0.0,
        w: vw,
        h: vh,
        colour: [0, 0, 0, 128],
    });

    // 2. The tab, as the inventory wheel names its list: white, dark ink,
    // with the key that switches it. Clicking it switches it too.
    let (tab_name, tab_count) = if fav_mode {
        ("FAVORITES", fav_order.len())
    } else {
        ("ALL EMOTES", catalog::EMOTES.len())
    };
    let tab = format!("{} {}", crate::lang::tr(tab_name), tab_count);
    let tr_ = wheel_tab_rect(vw, vh);
    let tab_sz = (12.5 * s).max(11.0);
    let hot = crosshair.is_some_and(|(mx, my)| tr_.contains(mx, my));
    cmds.push(Cmd::Rect {
        x: tr_.x,
        y: tr_.y,
        w: tr_.w,
        h: tr_.h,
        colour: if hot { [255, 255, 255, 255] } else { [255, 255, 255, 240] },
    });
    cmds.push(Cmd::Text {
        x: tr_.x + 12.0 * s,
        y: tr_.y + (tr_.h - tab_sz) * 0.5 - 1.0,
        text: tab,
        size: tab_sz,
        colour: [22, 24, 30, 255],
    });
    let chip = if INPUT_IS_PAD.load(Ordering::Relaxed) { "Y" } else { "Tab" };
    let csz = (11.0 * s).max(10.0);
    let cw = chip.chars().count() as f32 * csz * 0.6 + 12.0 * s;
    cmds.push(Cmd::Rect {
        x: tr_.x + tr_.w - cw - 5.0 * s,
        y: tr_.y + 4.0 * s,
        w: cw,
        h: tr_.h - 8.0 * s,
        colour: [22, 24, 30, 235],
    });
    cmds.push(Cmd::Text {
        x: tr_.x + tr_.w - cw - 5.0 * s + 6.0 * s,
        y: tr_.y + (tr_.h - csz) * 0.5 - 1.0,
        text: chip.to_owned(),
        size: csz,
        colour: [255, 255, 255, 255],
    });

    // 3. The eight tiles. The aimed one is outlined in white, a little
    // larger, with a dark band at its foot and a teal glow above the band.
    for i in 0..PER_PAGE {
        let (ox, oy) = wheelgfx::item_offset(i, s);
        let x = cx + ox;
        let y = cy + oy;
        let sel = selected_slot == Some(i);
        let grow = if sel { wheelgfx::GROW } else { 1.0 };
        let tw = wheelgfx::TILE_W * s * grow;
        let th = wheelgfx::TILE_H * s * grow;
        let tx = x - tw * 0.5;
        let ty = y - th * 0.5;
        let item = wheel_item_index(fav_mode, fav_order, page, i);
        let band = th * 0.27;

        if sel {
            cmds.push(Cmd::RoundRect {
                x: tx - 2.0 * s,
                y: ty - 2.0 * s,
                w: tw + 4.0 * s,
                h: th + 4.0 * s,
                radius: 2.0 * s,
                colour: [255, 255, 255, 255],
            });
            cmds.push(Cmd::RoundRect {
                x: tx,
                y: ty,
                w: tw,
                h: th,
                radius: 1.0,
                colour: [84, 87, 94, 244],
            });
        } else {
            cmds.push(Cmd::RoundRect {
                x: tx,
                y: ty,
                w: tw,
                h: th,
                radius: 1.0,
                colour: [206, 208, 214, if item.is_some() { 52 } else { 36 }],
            });
        }
        let Some(idx) = item else {
            continue;
        };
        let entry = &catalog::EMOTES[idx];
        let alpha: u8 = if sel { 255 } else { 205 };
        // The icon's room: the tile, less the band when it is shown.
        let room_h = if sel { th - band } else { th };
        let room_cy = ty + room_h * 0.5;

        if let Some(sp) = get_packed_sprite(entry.slug) {
            let fit = (tw * 0.62 / sp.w as f32).min(room_h * 0.88 / sp.h as f32);
            let dw = sp.w as f32 * fit;
            let dh = sp.h as f32 * fit;
            cmds.push(Cmd::Sprite {
                x: x - dw * 0.5,
                y: room_cy - dh * 0.5,
                w: dw,
                h: dh,
                src_w: sp.w,
                src_h: sp.h,
                alpha,
                pixels: sp.data,
            });
        } else {
            let lines = wrap2(&entry.name.to_uppercase(), 12);
            let sz = (12.5 * s).max(10.0);
            let lh = sz * 1.2;
            for (k, line) in lines.iter().enumerate() {
                let lw = line.chars().count() as f32 * sz * 0.54;
                let ly = room_cy + (k as f32 - (lines.len() as f32 - 1.0) * 0.5) * lh - sz * 0.5;
                cmds.push(Cmd::Text {
                    x: x - lw * 0.5,
                    y: ly,
                    text: line.clone(),
                    size: sz,
                    colour: [255, 255, 255, alpha],
                });
            }
        }

        if sel {
            // Teal glow over the band, then the band with the emote's name.
            for (k, a) in [70u8, 130, 220].into_iter().enumerate() {
                cmds.push(Cmd::Rect {
                    x: tx,
                    y: ty + th - band - (3 - k) as f32 * 1.6 * s,
                    w: tw,
                    h: 1.6 * s,
                    colour: [TEAL[0], TEAL[1], TEAL[2], a],
                });
            }
            cmds.push(Cmd::Rect {
                x: tx,
                y: ty + th - band,
                w: tw,
                h: band,
                colour: [34, 36, 42, 244],
            });
            let cap: String = entry.name.to_uppercase().chars().take(18).collect();
            let csz = (11.5 * s).max(9.5);
            let cw = cap.chars().count() as f32 * csz * 0.55;
            cmds.push(Cmd::Text {
                x: x - cw * 0.5,
                y: ty + th - band + (band - csz) * 0.5 - 1.0,
                text: cap,
                size: csz,
                colour: [255, 255, 255, 255],
            });
        }

        // The emote that plays now carries a pink bar on its top edge.
        if active_idx == idx as i32 {
            cmds.push(Cmd::Rect {
                x: tx + tw * 0.15,
                y: ty - 2.0 * s,
                w: tw * 0.7,
                h: 3.0 * s,
                colour: [255, 62, 150, 255],
            });
        }
        if fav_set.contains(&idx) {
            let fsz = (13.0 * s).max(11.0);
            cmds.push(Cmd::Text {
                x: tx + 4.0 * s,
                y: ty + 2.0 * s,
                text: "★".to_owned(),
                size: fsz,
                colour: [248, 202, 74, alpha],
            });
        }
        if entry.can_walk {
            let wsz = (13.0 * s).max(11.0);
            cmds.push(Cmd::Text {
                x: tx + tw - wsz - 3.0 * s,
                y: ty + 2.0 * s,
                text: "W".to_owned(),
                size: wsz,
                colour: [255, 217, 76, alpha],
            });
        }
    }

    // 4. The middle: the aimed emote's name in teal, its rarity under it.
    let hovered_entry = selected_slot
        .and_then(|sl| wheel_item_index(fav_mode, fav_order, page, sl))
        .and_then(|idx| catalog::EMOTES.get(idx).map(|e| (idx, e)));
    let (hub_label, hub_rarity): (Option<String>, Option<(&str, Colour)>) = if over_stop {
        (Some("STOP EMOTE".to_owned()), None)
    } else if fav_mode && fav_order.is_empty() {
        (
            Some(crate::lang::tr("NO FAVORITES YET").to_owned()),
            Some((crate::lang::tr("Y / TAB: ALL EMOTES  -  STAR THEM IN THE LOCKER"), [246, 200, 82, 240])),
        )
    } else if let Some((_, e)) = hovered_entry {
        let (rl, rc, _) = rarity_meta(e.rarity);
        (Some(e.name.to_uppercase()), Some((rl, rc)))
    } else if active_idx >= 0 {
        (
            catalog::EMOTES
                .get(active_idx as usize)
                .map(|e| e.name.to_uppercase()),
            None,
        )
    } else {
        (None, None)
    };
    if let Some(title) = hub_label {
        let lines = wrap2(&title, 14);
        let tsz = (17.0 * s).max(13.0);
        let lh = tsz * 1.2;
        let top = cy - 10.0 * s - lines.len() as f32 * lh * 0.5;
        for (k, line) in lines.iter().enumerate() {
            let lw = line.chars().count() as f32 * tsz * 0.56;
            cmds.push(Cmd::Text {
                x: cx - lw * 0.5,
                y: top + k as f32 * lh,
                text: line.clone(),
                size: tsz,
                colour: if over_stop {
                    [255, 110, 110, 255]
                } else {
                    TEAL
                },
            });
        }
        if let Some((rl, rc)) = hub_rarity {
            let rsz = (11.5 * s).max(10.0);
            let rw = rl.chars().count() as f32 * rsz * 0.56;
            cmds.push(Cmd::Text {
                x: cx - rw * 0.5,
                y: top + lines.len() as f32 * lh + 4.0 * s,
                text: rl.to_owned(),
                size: rsz,
                colour: rc,
            });
        }
    }

    // Top right, where the inventory wheel keeps its cash: the tab and page.
    let sub = format!("{}  {}/{}", crate::lang::tr(if fav_mode { "FAVORITES" } else { "ALL EMOTES" }), page + 1, total_pages);
    let ssz = (14.0 * s).max(11.0);
    let sw = sub.chars().count() as f32 * ssz * 0.56;
    cmds.push(Cmd::Text {
        x: vw - 44.0 * s - sw,
        y: 22.0 * s,
        text: sub,
        size: ssz,
        colour: [255, 255, 255, 240],
    });

    // Bottom left, where it keeps the carried items: what plays now.
    if active_idx >= 0
        && let Some(e) = catalog::EMOTES.get(active_idx as usize)
    {
        let text = format!("NOW  {}", e.name.to_uppercase());
        let w = text.chars().count() as f32 * 7.6 * s.max(1.0) + 28.0;
        let y = vh - 96.0 * s.max(0.8);
        cmds.push(Cmd::RoundRect {
            x: 48.0,
            y,
            w,
            h: 32.0,
            radius: 3.0,
            colour: [16, 18, 24, 196],
        });
        cmds.push(Cmd::Rect {
            x: 48.0,
            y: y + 6.0,
            w: 3.0,
            h: 20.0,
            colour: [255, 62, 150, 255],
        });
        cmds.push(Cmd::Text {
            x: 62.0,
            y: y + 9.0,
            text,
            size: 13.0,
            colour: [255, 255, 255, 255],
        });
    }

    // 5. The controls: one row of key chips and their words under the wheel,
    // for the device in use (pad or keyboard + mouse).
    let pad = crosshair.is_none();
    let keys: Vec<(&str, String)> = if pad {
        vec![
            ("LS", crate::lang::tr("Aim").to_owned()),
            ("A", crate::lang::tr("Play").to_owned()),
            ("X", crate::lang::tr("Favorite").to_owned()),
            ("Y", crate::lang::tr(if fav_mode { "All emotes" } else { "Favorites" }).to_owned()),
            ("LB RB", crate::lang::tr("Page").to_owned()),
            ("RB+B", crate::lang::tr("Close").to_owned()),
        ]
    } else {
        vec![
            ("Mouse", crate::lang::tr("Aim").to_owned()),
            ("Click", crate::lang::tr("Play").to_owned()),
            ("F", crate::lang::tr("Favorite").to_owned()),
            ("Tab", crate::lang::tr(if fav_mode { "All emotes" } else { "Favorites" }).to_owned()),
            ("Q E", crate::lang::tr("Page").to_owned()),
            ("Y", crate::lang::tr(if party { "Party on" } else { "Party" }).to_owned()),
            ("Esc", crate::lang::tr("Close").to_owned()),
        ]
    };
    let hsz = (12.0 * s).max(11.0);
    let cw = hsz * 0.58; // one glyph's advance
    let chip_pad = 7.0 * s;
    let gap_in = 6.0 * s; // chip -> its word
    let gap_out = 20.0 * s; // between two keys
    let item_w = |k: &str, w: &str| {
        (k.chars().count() as f32 * cw + chip_pad * 2.0) + gap_in + w.chars().count() as f32 * cw
    };
    let total: f32 = keys.iter().map(|(k, w)| item_w(k, w)).sum::<f32>()
        + gap_out * (keys.len() as f32 - 1.0);
    let bar_h = 30.0 * s;
    let bar_w = total + 32.0 * s;
    let bar_x = cx - bar_w * 0.5;
    let bar_y = (cy + 163.0 * s + wheelgfx::TILE_H * s * 0.5 + 18.0 * s).min(vh - bar_h - 14.0);
    cmds.push(Cmd::RoundRect {
        x: bar_x,
        y: bar_y,
        w: bar_w,
        h: bar_h,
        radius: 4.0 * s,
        colour: [16, 18, 24, 190],
    });
    let mut x = bar_x + 16.0 * s;
    let ty = bar_y + (bar_h - hsz) * 0.5 - 1.0;
    for (k, w) in &keys {
        let kw = k.chars().count() as f32 * cw + chip_pad * 2.0;
        cmds.push(Cmd::RoundRect {
            x,
            y: bar_y + 5.0 * s,
            w: kw,
            h: bar_h - 10.0 * s,
            radius: 3.0 * s,
            colour: [255, 255, 255, 235],
        });
        cmds.push(Cmd::Text {
            x: x + chip_pad,
            y: ty,
            text: (*k).to_owned(),
            size: hsz,
            colour: [22, 24, 30, 255],
        });
        x += kw + gap_in;
        cmds.push(Cmd::Text {
            x,
            y: ty,
            text: w.clone(),
            size: hsz,
            colour: [226, 232, 244, 255],
        });
        x += w.chars().count() as f32 * cw + gap_out;
    }

    if let Some((vx, vy)) = crosshair {
        draw_crosshair(cmds, vx, vy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_icons_decode_and_match_emote_ids() {
        assert!(catalog::EMOTES.len() >= 115, "expected at least 115 bundled emotes");
        for entry in catalog::EMOTES.iter().take(115) {
            let sp = get_packed_sprite(entry.slug)
                .unwrap_or_else(|| panic!("missing or corrupt icon for emote_id '{}'", entry.slug));
            assert!(sp.w >= 256 && sp.h >= 256 && sp.w == sp.h, "{}", entry.slug);
            assert_eq!(sp.data.0.len(), (sp.w * sp.h * 4) as usize);
            assert!(
                sp.data.0.chunks_exact(4).any(|px| px[3] > 200),
                "empty alpha in {}",
                entry.slug
            );
        }
        // Validate extended Fortnite icons when external emote_icons_fn.bin is present locally.
        if !ext_pack().entries.is_empty() {
            for entry in catalog::EMOTES.iter().skip(115) {
                let sp = get_packed_sprite(entry.slug)
                    .unwrap_or_else(|| panic!("missing external icon for emote_id '{}'", entry.slug));
                assert_eq!((sp.w, sp.h), (256, 256), "{}", entry.slug);
            }
        }

        // Spot checks requested: Floss, Default Dance, Orange Justice, Take The L, The Robot
        for (id, name) in [
            ("floss", "Floss"),
            ("defaultdance", "Default Dance"),
            ("orangejustice", "Orange Justice"),
            ("takethel", "Take The L"),
            ("therobot", "The Robot"),
        ] {
            let e = catalog::EMOTES
                .iter()
                .find(|e| e.slug == id)
                .unwrap_or_else(|| panic!("missing catalog entry {id}"));
            assert_eq!(e.name, name);
            assert!(get_packed_sprite(e.slug).is_some());
        }
    }

    #[test]
    fn favorites_wheel_scales_pages_dynamically_and_filters_work() {
        assert_eq!(wheel_page_count_for(true, 0), 1);
        assert_eq!(wheel_page_count_for(true, 1), 1);
        assert_eq!(wheel_page_count_for(true, 8), 1);
        assert_eq!(wheel_page_count_for(true, 9), 2);
        assert_eq!(wheel_page_count_for(true, 17), 3);

        let favs = HashSet::from([0usize, 5, 16]);
        let audio = filter_and_sort_emotes(
            LockerCategory::WithSound,
            LockerRarityFilter::All,
            LockerSort::Featured,
            "",
            &favs,
        );
        assert!(!audio.is_empty());
        assert!(audio.iter().all(|&i| catalog::EMOTES[i].has_audio));

        let walk = filter_and_sort_emotes(
            LockerCategory::Traversal,
            LockerRarityFilter::All,
            LockerSort::Featured,
            "",
            &favs,
        );
        assert!(!walk.is_empty());
        assert!(walk.iter().all(|&i| catalog::EMOTES[i].can_walk));

        let fav_only = filter_and_sort_emotes(
            LockerCategory::Favorites,
            LockerRarityFilter::All,
            LockerSort::Featured,
            "",
            &favs,
        );
        assert_eq!(fav_only, vec![0, 5, 16]);

        let floss_search = filter_and_sort_emotes(
            LockerCategory::All,
            LockerRarityFilter::All,
            LockerSort::NameAsc,
            "floss",
            &favs,
        );
        assert!(floss_search.iter().any(|&i| catalog::EMOTES[i].slug == "floss"));
    }

    #[test]
    fn render_wheel_pages_and_locker_browser_via_overlay_painter() {
        let mut painter = crate::overlay::Painter::new(crate::app::system_fonts());
        let out_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("wheel_shots");
        let _ = std::fs::create_dir_all(&out_dir);

        let cases: [(usize, Option<usize>, &str); 4] = [
            (0, Some(5), "page1_floss_sel5.rgba"),
            (2, Some(0), "page3_orangejustice_sel0.rgba"),
            (3, Some(0), "page4_takethel_sel0.rgba"),
            (13, Some(4), "page14_therobot_sel4.rgba"),
        ];
        for (page, sel, fname) in cases {
            let mut cmds = Vec::new();
            cmds.push(Cmd::Rect {
                x: 0.0,
                y: 0.0,
                w: 1920.0,
                h: 1080.0,
                colour: [26, 30, 42, 255],
            });
            build_wheel_cmds(
                &mut cmds,
                1920.0,
                1080.0,
                page,
                sel,
                false,
                -1,
                false,
                sel.map(|s| {
                    let (ox, oy) = wheelgfx::item_offset(s, wheelgfx::scale(1080.0));
                    (960.0 + ox, 540.0 + oy)
                }),
            );
            assert!(cmds.len() < crate::overlay::MAX_COMMANDS);
            let painted = painter.paint(&cmds, 1.0).expect("wheel must paint");
            assert_eq!(painted.layers.width, 1920);
            assert_eq!(painted.layers.height, 1080);
            std::fs::write(out_dir.join(fname), &*painted.layers.normal).unwrap();
        }

        // Render Favorites Wheel (10 starred emotes -> 2 pages)
        let fav_indices: Vec<usize> = ["floss", "orangejustice", "takethel", "therobot", "billybounce", "defaultdance", "electroshuffle", "fresh", "bestmates", "reanimated"]
            .iter()
            .filter_map(|slug| catalog::EMOTES.iter().position(|e| e.slug == *slug))
            .collect();
        let fav_set: HashSet<usize> = fav_indices.iter().copied().collect();
        let mut wheel_fav_cmds = Vec::new();
        wheel_fav_cmds.push(Cmd::Rect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0,
            colour: [22, 26, 36, 255],
        });
        build_wheel_cmds_ex(
            &mut wheel_fav_cmds,
            1920.0,
            1080.0,
            0,
            Some(1),
            false,
            fav_indices[1] as i32,
            false,
            true,
            &fav_indices,
            &fav_set,
            Some((1092.0, 390.0)),
        );
        assert!(wheel_fav_cmds.len() < crate::overlay::MAX_COMMANDS);
        let painted_wf = painter.paint(&wheel_fav_cmds, 1.0).expect("fav wheel must paint");
        std::fs::write(out_dir.join("wheel_favorites.rgba"), &*painted_wf.layers.normal).unwrap();

        // Render Emotes Locker Browser (include a mix of starred + unstarred Icon Series cards)
        let mut locker_favs = fav_set.clone();
        for slug in ["fiestaflame", "getgriddy", "dootdoot"] {
            if let Some(i) = catalog::EMOTES.iter().position(|e| e.slug == slug) {
                locker_favs.insert(i);
            }
        }
        let mut st = LockerState::default();
        st.sort = LockerSort::RarityDesc;
        st.cursor = 2;
        rebuild_locker_if_dirty(&mut st, &locker_favs);
        let mut locker_cmds = Vec::new();
        build_locker_cmds(
            &mut locker_cmds,
            1920.0,
            1080.0,
            &st,
            &locker_favs,
            fav_indices[0] as i32,
            Some((840.0, 420.0)),
        );
        assert!(
            locker_cmds.len() < crate::overlay::MAX_COMMANDS,
            "locker command count {} exceeded MAX_COMMANDS",
            locker_cmds.len()
        );
        let painted_locker = painter.paint(&locker_cmds, 1.0).expect("locker must paint");
        assert_eq!(painted_locker.layers.width, 1920);
        assert_eq!(painted_locker.layers.height, 1080);
        std::fs::write(out_dir.join("locker_preview.rgba"), &*painted_locker.layers.normal).unwrap();
    }
}
