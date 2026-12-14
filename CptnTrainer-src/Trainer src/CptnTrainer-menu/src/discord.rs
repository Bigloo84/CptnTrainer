// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Discord Rich Presence over the client application's local IPC pipe —
//! the protocol the games themselves use. No SDK, no network of ours:
//! the Discord desktop client owns the pipe `\\?\pipe\discord-ipc-N`,
//! the frames are a little-endian opcode/length pair and a JSON body.
//!
//! The presence thread is dormant while the toggle is off or Discord is
//! not running — one cheap pipe-open attempt every few seconds at most,
//! and nothing at all when the feature was never switched on. All the
//! game-side data is collected on the title's thread and published here
//! as plain values; this module never touches the game's memory.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The Discord developer application's id the presence registers under.
/// Its name is what the status shows after "Playing" — the release uses
/// one named for the game itself. The id lives in `discord-app.id` next
/// to this crate's manifest, a file the gitignore keeps local: it is
/// not a secret — the shipped binary carries it either way, as every
/// game's does — but forks should register their own application rather
/// than ride on this one's name. Building without the file? Create it,
/// nineteen or so digits of your own application's id, nothing else.
const CLIENT_ID: &str = include_str!("../discord-app.id");
/// The art asset keys the developer application carries (Rich Presence
/// -> Art Assets). Missing assets are simply not drawn — the presence
/// works without them.
const LARGE_IMAGE: &str = "cover";
const SMALL_IMAGE: &str = "trainer";
/// The one button under the presence (only others see buttons, never
/// the owner — Discord's own rule).
const BUTTON_URL: &str = "https://github.com/CptnMathh/CptnTrainer";

/// Whether the player wants the presence on.
static ON: AtomicBool = AtomicBool::new(false);
/// Whether the presence thread runs (spawned once, first enable).
static THREAD_UP: AtomicBool = AtomicBool::new(false);
/// The module is unloading: the thread must leave it at its next wake —
/// a thread still inside when the module unmaps is the uninject crash.
static STOP: AtomicBool = AtomicBool::new(false);
/// The presence thread's join handle, taken once by the shutdown.
static THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
/// A handshake Discord answered but refused: the application id is
/// wrong for this build — retrying changes nothing. Cleared when the
/// toggle cycles, so a fixed id gets a fresh try.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// What the game thread last saw, for the presence lines. Written on
/// the title's thread (cheap reads, once a second at most), read by the
/// presence thread — never the other way round.
#[derive(Clone, Default)]
pub struct Snapshot {
    /// A player ped exists in the world.
    pub in_game: bool,
    /// The played body's display name ("Lucia", an NPC's proper name),
    /// when known.
    pub who: Option<String>,
    /// The vehicle the player is using, its catalog name when known —
    /// empty string when the model is outside the roster.
    pub vehicle: Option<String>,
    /// The vehicle's speed in m/s, while driving.
    pub speed_mps: Option<f32>,
    /// The wanted level, 0 clean.
    pub wanted: i32,
    /// A cutscene is playing.
    pub cutscene: bool,
    /// Fly or noclip is engaged.
    pub flying: bool,
    /// The free camera is out.
    pub freecam: bool,
    /// The world has had a player this session: without a ped now the
    /// line is a loading screen, not the joining one.
    pub been_in_game: bool,
}
static SNAPSHOT: Mutex<Snapshot> = Mutex::new(Snapshot {
    in_game: false,
    who: None,
    vehicle: None,
    speed_mps: None,
    wanted: 0,
    cutscene: false,
    flying: false,
    freecam: false,
    been_in_game: false,
});

/// The session's latch: once a player ped has been seen, the pedless
/// states are loading screens; before it, the game is still being
/// joined. Latched on the publish, read into every snapshot.
static BEEN_IN_GAME: AtomicBool = AtomicBool::new(false);

/// The unix time the session started — the presence's elapsed counter.
/// First init, which is the trainer's boot: the injection rides the
/// game's own start, so this is the play time within seconds.
fn session_start() -> u64 {
    static START: AtomicU64 = AtomicU64::new(0);
    let mut at = START.load(Ordering::Relaxed);
    if at == 0 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        // A lost race writes the same now within a second — harmless.
        START.store(now, Ordering::Relaxed);
        at = now;
    }
    at
}

/// The toggle's state.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The toggle, flipped by the menu. On the first enable the presence
/// thread spawns; disabling clears the status at once (the pipe's close
/// is Discord's signal to drop it).
pub fn set_on(on: bool) {
    // The session clock starts here: the boot's settings load calls
    // this either way, and the trainer rides the game's own start —
    // the elapsed line is the play time, not the first enable's.
    let _ = session_start();
    let was = ON.swap(on, Ordering::Relaxed);
    if on && !THREAD_UP.swap(true, Ordering::Relaxed) {
        let spawned = std::thread::Builder::new()
            .name("discord-presence".into())
            .spawn(presence_thread);
        match spawned {
            Ok(thread) => {
                *THREAD.lock().unwrap_or_else(|e| e.into_inner()) = Some(thread);
            }
            Err(_) => {
                THREAD_UP.store(false, Ordering::Relaxed);
                crate::game::log("discord: the presence thread did not spawn");
            }
        }
    }
    if on {
        REFUSED.store(false, Ordering::Relaxed);
    }
    if was != on {
        crate::game::log(&format!("discord: presence {}", if on { "on" } else { "off" }));
    }
}

/// The game thread's publish: what the presence should say. Cheap — a
/// lock and a few small strings, once a second while enabled.
pub fn publish(mut snapshot: Snapshot) {
    if snapshot.in_game {
        BEEN_IN_GAME.store(true, Ordering::Relaxed);
    }
    snapshot.been_in_game = BEEN_IN_GAME.load(Ordering::Relaxed);
    *SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner()) = snapshot;
}

/// The presence thread's read.
fn snapshot() -> Snapshot {
    SNAPSHOT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// JSON string escaping — quotes, backslashes and the control range.
fn json_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// One presence fragment in the menu's language. The presence follows
/// the trainer's tongue — a player reading their menu in French reads
/// their status in French. Discord draws its own text, so these lines
/// carry the real accents the menu's own font cannot show.
fn trd_in(
    lang: crate::lang::Lang,
    en: &'static str,
    fr: &'static str,
    es: &'static str,
    tr: &'static str,
    zh: &'static str,
    tw: &'static str,
) -> &'static str {
    match lang {
        crate::lang::Lang::Fr => fr,
        crate::lang::Lang::Es => es,
        crate::lang::Lang::Tr => tr,
        crate::lang::Lang::Zh => zh,
        crate::lang::Lang::ZhHant => tw,
        crate::lang::Lang::En => en,
    }
}

/// The speed the speedometer would show, in the player's own units —
/// the same m/s to km/h (or mph) the dial does.
fn speed_text(mps: f32) -> String {
    let kmh = mps * 3.6;
    if crate::game::speedo_units() == 1 {
        format!("{:.0} mph", kmh / 1.609_344)
    } else {
        format!("{kmh:.0} km/h")
    }
}

/// The activity JSON for the current snapshot, in the menu's language.
/// `details` is the first line under the application's name, `state` the
/// second. The language reads once a build: a half-translated line from
/// a mid-build switch would be the worse outcome.
fn activity_json(snap: &Snapshot) -> String {
    activity_json_in(snap, crate::lang::current())
}

/// The same, the language given — the pure form the tests exercise.
fn activity_json_in(snap: &Snapshot, lang: crate::lang::Lang) -> String {
    // The first line is the played character — the real name when the
    // roster has one, the cleaned kit name when it reads as one — said
    // as what it is ("Play as: Lucia Caminos"): a bare name read as a
    // place otherwise. The loading and joining lines live here too.
    let details = match &snap.who {
        Some(who) => format!(
            "{}{who}",
            trd_in(lang, "Play as: ", "Joue : ", "Juegas como: ", "Oynanan karakter: ", "扮演：", "扮演：")
        ),
        None if snap.in_game => {
            trd_in(lang, "In Leonida", "À Leonida", "En Leonida", "Leonida'da", "在 Leonida", "在 Leonida").to_string()
        }
        None if snap.been_in_game => {
            trd_in(lang, "Loading\u{2026}", "Chargement\u{2026}", "Cargando\u{2026}", "Yükleniyor\u{2026}", "加载中\u{2026}", "載入中\u{2026}")
                .to_string()
        }
        None => trd_in(lang,
            "Joining the game",
            "Connexion au jeu",
            "Conectando al juego",
            "Oyuna katılıyor",
            "正在加入游戏",
            "正在加入遊戲",
        )
        .to_string(),
    };
    // The second line, by priority — the first that applies wins:
    // a cutscene or the free camera (the player's hands are off), then
    // a real chase — three stars and up — told with the bare movement,
    // then the quiet activity, detailed. One or two stars are noise
    // and stay out. No clock: Discord already times the session itself.
    let mut state: Vec<String> = Vec::new();
    if snap.in_game {
        if snap.cutscene {
            state.push(
                trd_in(lang, "In a cutscene", "En cinématique", "En una cinemática", "Ara sahnede", "在过场动画中", "在過場動畫中")
                    .to_string(),
            );
        } else if snap.freecam {
            state.push(
                trd_in(lang, "In freecam", "En caméra libre", "En cámara libre", "Serbest kamerada", "自由镜头中", "自由鏡頭中")
                    .to_string(),
            );
        } else if snap.wanted >= 3 {
            let movement = if snap.vehicle.is_some() {
                trd_in(lang, "Driving", "En voiture", "Conduciendo", "Araçta", "驾车", "駕車")
            } else if snap.flying {
                trd_in(lang, "Flying", "En vol", "Volando", "Uçuşta", "飞行", "飛行")
            } else {
                trd_in(lang, "Running", "À pied", "Corriendo", "Yaya", "步行", "步行")
            };
            state.push(format!(
                "{} \u{d7}{} - {movement}",
                trd_in(lang, "Wanted", "Recherché", "Buscado", "Aranıyor", "通缉", "通緝"),
                snap.wanted
            ));
        } else {
            match &snap.vehicle {
                Some(_) => {
                    // The verb first, the vehicle's name as its own
                    // fragment — "d'un" and its like belong with the
                    // name in the tongues that inflect it — the speed
                    // last, in the player's own units.
                    let mut line = trd_in(lang, "Driving", "Au volant", "Conduciendo", "Sürüş", "驾驶", "駕駛")
                        .to_string();
                    if let Some(name) = &snap.vehicle {
                        if !name.is_empty() {
                            line.push_str(&format!(
                                "{}{name}",
                                trd_in(lang, " a ", " d'un ", " un ", ": ", " ", " ")
                            ));
                        }
                    }
                    if let Some(mps) = snap.speed_mps {
                        if mps > 1.0 {
                            line.push_str(&format!(
                                "{}{}",
                                trd_in(lang, " at ", " à ", " a ", ", ", "，时速 ", "，時速 "),
                                speed_text(mps)
                            ));
                        }
                    }
                    state.push(line);
                }
                None if snap.flying => state.push(
                    trd_in(lang, "Flying", "En vol", "Volando", "Uçuşta", "飞行中", "飛行中").to_string(),
                ),
                None => state.push(
                    trd_in(lang,
                        "Exploring Leonida",
                        "Exploration de Leonida",
                        "Explorando Leonida",
                        "Leonida'yı keşfediyor",
                        "探索 Leonida",
                        "探索 Leonida",
                    )
                    .to_string(),
                ),
            }
        }
    }
    let assets = format!(
        "{{\"large_image\":\"{LARGE_IMAGE}\",\"large_text\":\"GTA VI\",\
         \"small_image\":\"{SMALL_IMAGE}\",\"small_text\":\"CptnTrainer v{}\"}}",
        env!("CARGO_PKG_VERSION")
    );
    // Empty fields stay out of the payload rather than going as empty
    // strings — the client reads a missing line as no line, an empty
    // one is undefined territory. Only the joining and loading states
    // have no second line at all.
    let state = state.join(" — ");
    let state = if state.is_empty() {
        String::new()
    } else {
        format!("\"state\":\"{}\",", json_escape(&state))
    };
    format!(
        "{{\"details\":\"{}\",{state}\
         \"timestamps\":{{\"start\":{}}},\"assets\":{assets},\
         \"buttons\":[{{\"label\":\"{}\",\"url\":\"{BUTTON_URL}\"}}]}}",
        json_escape(&details),
        session_start(),
        json_escape(trd_in(lang,
            "Download CptnTrainer",
            "Télécharger CptnTrainer",
            "Descargar CptnTrainer",
            "CptnTrainer'ı indir",
            "下载 CptnTrainer",
            "下載 CptnTrainer",
        )),
    )
}

/// One frame on the pipe: opcode, then the length-prefixed JSON.
fn frame(opcode: u32, payload: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload.as_bytes());
    out
}

/// The pipe's raw IO — a blocking write and a blocking read of one
/// message each, the pipe being message-mode. Returns None when the
/// pipe breaks: the caller drops the connection and retries later.
#[cfg(windows)]
mod pipe {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, OPEN_EXISTING};
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    /// FILE_FLAG_OVERLAPPED: every operation on the pipe is cancellable
    /// — a Discord (or a squatter on its well-known pipe names) that
    /// accepts and never answers must never freeze the presence thread,
    /// because that thread must be able to leave before the unload.
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 0x102;

    /// What a read answered: a frame, nothing within the timeout (the
    /// pipe lives on), or a broken pipe (the connection is done).
    pub enum Read {
        Frame(u32, Vec<u8>),
        Timeout,
        Broken,
    }

    pub struct Pipe(HANDLE);

    impl Pipe {
        /// The first Discord IPC pipe that opens, scanning the ten the
        /// client application listens on.
        pub fn connect() -> Option<Pipe> {
            for n in 0..10u32 {
                let name: Vec<u16> = format!("\\\\?\\pipe\\discord-ipc-{n}\0")
                    .encode_utf16()
                    .collect();
                // SAFETY: the name is a valid wide string, the pipe is
                // opened read-write for frames both ways.
                let handle = unsafe {
                    CreateFileW(
                        name.as_ptr(),
                        0xC000_0000, // GENERIC_READ | GENERIC_WRITE
                        0,
                        std::ptr::null(),
                        OPEN_EXISTING,
                        FILE_FLAG_OVERLAPPED,
                        std::ptr::null_mut(),
                    )
                };
                if handle != INVALID_HANDLE_VALUE && !handle.is_null() {
                    return Some(Pipe(handle));
                }
            }
            None
        }

        /// One frame written whole — the pipe is message-mode, one
        /// write is one message. Overlapped with a timeout: a peer that
        /// never reads fills the pipe's buffer, and a blocking write
        /// there would freeze the thread as surely as a blocking read.
        pub fn write(&self, bytes: &[u8]) -> Option<()> {
            unsafe {
                let event = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
                if event.is_null() {
                    return None;
                }
                let mut overlapped: OVERLAPPED = std::mem::zeroed();
                overlapped.hEvent = event;
                let mut wrote = 0u32;
                // SAFETY: the handle is live; the overlapped and the
                // buffer outlive the operation — on the timeout path the
                // cancel is outwaited before either is dropped.
                let ok = WriteFile(
                    self.0,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    &mut wrote,
                    &mut overlapped,
                );
                let done = if ok != 0 {
                    true
                } else if GetLastError() == ERROR_IO_PENDING {
                    let wait = WaitForSingleObject(event, 2000);
                    if wait == WAIT_OBJECT_0 {
                        let mut transferred = 0u32;
                        GetOverlappedResult(self.0, &overlapped, &mut transferred, 0) != 0
                            && {
                                wrote = transferred;
                                true
                            }
                    } else {
                        CancelIoEx(self.0, &overlapped);
                        WaitForSingleObject(event, 0xFFFF_FFFF);
                        false
                    }
                } else {
                    false
                };
                CloseHandle(event);
                (done && wrote as usize == bytes.len()).then_some(())
            }
        }

        /// One message read, up to the buffer's size and within
        /// `timeout_ms`. Discord's frames are a few hundred bytes; 64 KiB
        /// is generous headroom. Overlapped and cancellable: `Timeout` is
        /// a quiet pipe, never a frozen thread.
        pub fn read(&self, timeout_ms: u32) -> Read {
            unsafe {
                let event = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
                if event.is_null() {
                    return Read::Broken;
                }
                let mut overlapped: OVERLAPPED = std::mem::zeroed();
                overlapped.hEvent = event;
                let mut buf = vec![0u8; 64 * 1024];
                let mut got = 0u32;
                // SAFETY: as `write`'s.
                let ok = ReadFile(
                    self.0,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut got,
                    &mut overlapped,
                );
                let outcome = if ok != 0 {
                    Some(got)
                } else if GetLastError() == ERROR_IO_PENDING {
                    let wait = WaitForSingleObject(event, timeout_ms);
                    if wait == WAIT_OBJECT_0 {
                        let mut transferred = 0u32;
                        if GetOverlappedResult(self.0, &overlapped, &mut transferred, 0) != 0 {
                            Some(transferred)
                        } else {
                            None
                        }
                    } else if wait == WAIT_TIMEOUT {
                        CancelIoEx(self.0, &overlapped);
                        // The overlapped and the buffer stay borrowed
                        // until the cancel completes — dropping either
                        // sooner would hand the kernel memory that is no
                        // longer there. A cancelled pipe read always
                        // completes.
                        WaitForSingleObject(event, 0xFFFF_FFFF);
                        CloseHandle(event);
                        return Read::Timeout;
                    } else {
                        None
                    }
                } else {
                    None
                };
                CloseHandle(event);
                let Some(got) = outcome else { return Read::Broken };
                if (got as usize) < 8 {
                    return Read::Broken;
                }
                let Some(opcode) = buf[0..4].try_into().ok().map(u32::from_le_bytes) else {
                    return Read::Broken;
                };
                let Some(len) = buf[4..8]
                    .try_into()
                    .ok()
                    .map(u32::from_le_bytes)
                    .map(|l| l as usize)
                else {
                    return Read::Broken;
                };
                let end = 8 + len.min(got as usize - 8);
                Read::Frame(opcode, buf[8..end].to_vec())
            }
        }
    }

    impl Drop for Pipe {
        fn drop(&mut self) {
            // SAFETY: the handle is ours, closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

}

/// The non-Windows build's stub: no pipe ever opens, the thread stays
/// dormant — the protocol is the Windows client application's.
#[cfg(not(windows))]
mod pipe {
    pub enum Read {
        Frame(u32, Vec<u8>),
        Timeout,
        Broken,
    }
    pub struct Pipe;
    impl Pipe {
        pub fn connect() -> Option<Pipe> {
            None
        }
        pub fn write(&self, _bytes: &[u8]) -> Option<()> {
            None
        }
        pub fn read(&self, _timeout_ms: u32) -> Read {
            Read::Broken
        }
    }
}

/// The shutdown's ask: the thread leaves the module before it unmaps.
/// True when it did; false keeps the module loaded inert — an unmapped
/// module under a live thread is the uninject crash, a dormant thread
/// in a still-mapped module is nothing at all.
pub fn stop() -> bool {
    STOP.store(true, Ordering::Relaxed);
    ON.store(false, Ordering::Relaxed);
    let thread = THREAD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    let Some(thread) = thread else { return true };
    // Every wait the thread can sit in is bounded now — the pipe's
    // reads and writes are overlapped and cancel — so two seconds is
    // generous. A thread that still is not finished keeps its handle
    // in the slot: dropped here it would be unjoinable forever, and a
    // later stop could never even try again.
    for _ in 0..200 {
        if thread.is_finished() {
            let _ = thread.join();
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if thread.is_finished() {
        let _ = thread.join();
        return true;
    }
    *THREAD.lock().unwrap_or_else(|e| e.into_inner()) = Some(thread);
    false
}

/// A sleep the shutdown cuts short, in slices small enough that the
/// stop's join never waits long. True when the stop was asked — the
/// thread returns rather than looping on.
fn sleep_or_stop(dur: std::time::Duration) -> bool {
    let slices = (dur.as_millis().div_ceil(50)).max(1) as u32;
    for _ in 0..slices {
        if STOP.load(Ordering::Relaxed) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    STOP.load(Ordering::Relaxed)
}

/// The presence thread: dormant while off, a slow reconnect while
/// Discord is away, and one activity refresh every twenty seconds while
/// live (Discord rate-limits at fifteen). A broken pipe or a toggle-off
/// ends the connection — closing it is what clears the status.
fn presence_thread() {
    use std::time::Duration;
    // The reconnect's patience: quick for the first minute — Discord
    // launched just after the game is the common case — then five
    // minutes between tries. A player who never runs Discord pays a
    // handful of failed file opens a few times an hour: nothing.
    const RETRY_FIRST: Duration = Duration::from_secs(10);
    const RETRY_SLOW: Duration = Duration::from_secs(300);
    const RETRY_FAST_TRIES: u32 = 6;
    let mut pipe: Option<pipe::Pipe> = None;
    // The change-driven publish: what was last sent and when — the
    // rate limit's floor backdated, so a fresh connection publishes
    // at once. Quiet periods send nothing at all; the lines moving
    // (a chase starting, the loading ending) publish as soon as the
    // limit allows.
    const RATE_LIMIT: Duration = Duration::from_secs(15);
    // The quiet heartbeat: a dead pipe is only ever noticed by writing
    // to it, and unchanged lines write nothing — without this a Discord
    // restart while the player stands still would never come back. One
    // tiny write a minute, far past the rate limit, heals it.
    const HEARTBEAT: Duration = Duration::from_secs(60);
    // Backdating the last send publishes a fresh connection at once;
    // the checked subtraction never panics, however young the uptime.
    let backdated = || {
        std::time::Instant::now()
            .checked_sub(RATE_LIMIT)
            .unwrap_or_else(std::time::Instant::now)
    };
    let mut last_sent = String::new();
    let mut last_send_at = backdated();
    let mut failures = 0u32;
    loop {
        if STOP.load(Ordering::Relaxed) {
            return;
        }
        if !on() {
            if pipe.take().is_some() {
                crate::game::log("discord: presence cleared");
            }
            if sleep_or_stop(Duration::from_secs(2)) {
                return;
            }
            continue;
        }
        if pipe.is_none() && REFUSED.load(Ordering::Relaxed) {
            if sleep_or_stop(Duration::from_secs(2)) {
                return;
            }
            continue;
        }
        if pipe.is_none() {
            pipe = pipe::Pipe::connect().and_then(|p| {
                // The handshake: version 1, the application's id. The
                // client answers one frame — READY or an error.
                let hello = frame(0, &format!("{{\"v\":1,\"client_id\":\"{CLIENT_ID}\"}}"));
                if p.write(&hello).is_none() {
                    return None;
                }
                // The answer is waited in slices: a peer that accepts
                // and never answers — a squatter on the well-known pipe
                // names — must not hold the thread. Five seconds of
                // silence is not Discord at all: the pipe drops and the
                // reconnect cycle goes on, it is not a refusal.
                let mut answer = None;
                for _ in 0..10 {
                    if STOP.load(Ordering::Relaxed) {
                        return None;
                    }
                    match p.read(500) {
                        pipe::Read::Frame(opcode, body) => {
                            answer = Some((opcode, body));
                            break;
                        }
                        pipe::Read::Timeout => continue,
                        pipe::Read::Broken => break,
                    }
                }
                match answer {
                    Some((1, body)) if body.windows(5).any(|w| w == b"READY") => {
                        crate::game::log("discord: presence connected");
                        // A fresh connection owes the lines whatever they
                        // are: Discord dropped the presence when the last
                        // pipe closed, so an unchanged status must publish
                        // again — the change detection starts over.
                        last_sent.clear();
                        last_send_at = backdated();
                        Some(p)
                    }
                    None => {
                        crate::game::log("discord: handshake unanswered — the pipe drops, retried later");
                        None
                    }
                    other => {
                        crate::game::log(&format!(
                            "discord: handshake refused{} — the application id is not Discord's, presence sleeps until the toggle cycles",
                            other
                                .map(|(_, b)| format!(": {}", String::from_utf8_lossy(&b)))
                                .unwrap_or_default()
                        ));
                        REFUSED.store(true, Ordering::Relaxed);
                        None
                    }
                }
            });
            if pipe.is_none() {
                failures += 1;
                let wait = if failures <= RETRY_FAST_TRIES {
                    RETRY_FIRST
                } else {
                    RETRY_SLOW
                };
                if sleep_or_stop(wait) {
                    return;
                }
                continue;
            }
            failures = 0;
        }
        // Live: publish when the lines change, never faster than the
        // rate limit — and nothing at all while they hold still. The
        // answer is read either way (it carries any error, and eating
        // it keeps the pipe drained).
        let json = activity_json(&snapshot());
        let quiet = last_send_at.elapsed();
        if pipe.is_some()
            && quiet >= RATE_LIMIT
            && (json != last_sent || quiet >= HEARTBEAT)
        {
            let pid = std::process::id();
            let cmd = format!(
                "{{\"cmd\":\"SET_ACTIVITY\",\"args\":{{\"pid\":{pid},\"activity\":{json}}},\"nonce\":\"{pid}\"}}"
            );
            let Some(p) = pipe.as_ref() else { continue };
            if p.write(&frame(1, &cmd)).is_none() {
                pipe = None;
                continue;
            }
            last_sent = json;
            last_send_at = std::time::Instant::now();
            // The response and anything riding with it; a ping is
            // answered, a broken read drops the connection. The reads
            // are bounded: a timeout only means the pipe has nothing
            // more — the drain ends, the connection lives.
            for _ in 0..4 {
                match p.read(750) {
                    pipe::Read::Frame(3, body) => {
                        // PING -> PONG, the payload echoed.
                        let mut pong = Vec::with_capacity(8 + body.len());
                        pong.extend_from_slice(&4u32.to_le_bytes());
                        pong.extend_from_slice(&(body.len() as u32).to_le_bytes());
                        pong.extend_from_slice(&body);
                        if p.write(&pong).is_none() {
                            break;
                        }
                    }
                    pipe::Read::Frame(1, body) if body.windows(7).any(|w| w == b"\"nonce\"") => break,
                    pipe::Read::Frame(_, _) => break,
                    pipe::Read::Timeout => break,
                    pipe::Read::Broken => {
                        pipe = None;
                        break;
                    }
                }
            }
        }
        if sleep_or_stop(Duration::from_millis(500)) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn json_escapes_quotes_and_controls() {
        assert_eq!(super::json_escape("a\"b\\c"), "a\\\"b\\\\c");
        assert_eq!(super::json_escape("plain"), "plain");
    }

    #[test]
    fn activity_lines_follow_the_snapshot() {
        // The first line is the character, the second what they are
        // doing. One or two stars is noise: the line keeps the activity.
        let snap = super::Snapshot {
            in_game: true,
            who: Some("Lucia Caminos".into()),
            vehicle: None,
            wanted: 2,
            ..Default::default()
        };
        let json = super::activity_json_in(&snap, crate::lang::Lang::En);
        assert!(json.contains("\"details\":\"Play as: Lucia Caminos\""), "{json}");
        assert!(json.contains("Exploring Leonida"), "{json}");
        assert!(!json.contains("Wanted"), "{json}");
        assert!(json.contains("\"start\":"), "{json}");
        // No in-game clock anywhere: Discord times the session itself.
        assert!(!json.contains("in-game"), "{json}");

        // Three stars and up: the chase takes the line, told with the
        // bare movement — never the detailed activity besides it.
        let chased = super::Snapshot {
            wanted: 3,
            ..snap.clone()
        };
        let json = super::activity_json_in(&chased, crate::lang::Lang::En);
        assert!(json.contains("Wanted \u{d7}3 - Running"), "{json}");
        assert!(!json.contains("Exploring Leonida"), "{json}");
        let maxed = super::Snapshot {
            wanted: 6,
            vehicle: Some("Vapid".into()),
            speed_mps: Some(36.7),
            ..snap.clone()
        };
        let json = super::activity_json_in(&maxed, crate::lang::Lang::En);
        assert!(json.contains("Wanted \u{d7}6 - Driving"), "{json}");
        assert!(!json.contains("Vapid"), "{json}");
        assert!(!json.contains("km/h"), "{json}");
        // A cutscene still outranks the chase.
        let cut_chase = super::Snapshot {
            wanted: 4,
            cutscene: true,
            ..snap.clone()
        };
        let json = super::activity_json_in(&cut_chase, crate::lang::Lang::En);
        assert!(json.contains("In a cutscene"), "{json}");
        assert!(!json.contains("Wanted"), "{json}");

        // Driving: the catalog name and the speed in the player's units.
        let riding = super::Snapshot {
            vehicle: Some("Vapid".into()),
            speed_mps: Some(36.7),
            wanted: 0,
            ..snap.clone()
        };
        let json = super::activity_json_in(&riding, crate::lang::Lang::En);
        assert!(json.contains("Driving a Vapid at 132 km/h"), "{json}");
        assert!(!json.contains("Wanted"), "{json}");

        // Parked: no speed noise under a walking pace.
        let parked = super::Snapshot {
            speed_mps: Some(0.4),
            ..riding.clone()
        };
        let json = super::activity_json_in(&parked, crate::lang::Lang::En);
        assert!(json.contains("Driving a Vapid"), "{json}");
        assert!(!json.contains(" km/h"), "{json}");
        assert!(!json.contains(" mph"), "{json}");

        // The states that replace the movement: cutscene first, then
        // freecam, then flying.
        let cut = super::Snapshot {
            cutscene: true,
            wanted: 0,
            ..snap.clone()
        };
        assert!(super::activity_json_in(&cut, crate::lang::Lang::En).contains("In a cutscene"));
        let cam = super::Snapshot {
            freecam: true,
            wanted: 0,
            ..snap.clone()
        };
        assert!(super::activity_json_in(&cam, crate::lang::Lang::En).contains("In freecam"));
        let fly = super::Snapshot {
            flying: true,
            wanted: 0,
            ..snap.clone()
        };
        let json = super::activity_json_in(&fly, crate::lang::Lang::En);
        assert!(json.contains("Flying"), "{json}");
        assert!(!json.contains("Exploring Leonida"), "{json}");

        // No ped yet, never had one: joining. After the world has been
        // seen, pedless is a loading screen instead.
        let joining = super::Snapshot::default();
        let json = super::activity_json_in(&joining, crate::lang::Lang::En);
        assert!(json.contains("Joining the game"), "{json}");
        assert!(!json.contains("Exploring Leonida"), "{json}");
        let loading = super::Snapshot {
            been_in_game: true,
            ..Default::default()
        };
        let json = super::activity_json_in(&loading, crate::lang::Lang::En);
        assert!(json.contains("Loading"), "{json}");
        assert!(!json.contains("Joining"), "{json}");
    }

    #[test]
    fn the_lines_follow_the_menus_language() {
        let snap = super::Snapshot {
            in_game: true,
            who: Some("Lucia Caminos".into()),
            vehicle: Some("Vapid".into()),
            speed_mps: Some(36.7),
            wanted: 0,
            ..Default::default()
        };
        use crate::lang::Lang::*;
        let json = super::activity_json_in(&snap, En);
        assert!(json.contains("Play as: Lucia Caminos"), "{json}");
        assert!(json.contains("Driving a Vapid at 132 km/h"), "{json}");
        assert!(json.contains("Download CptnTrainer"), "{json}");
        let json = super::activity_json_in(&snap, Fr);
        assert!(json.contains("Joue : Lucia Caminos"), "{json}");
        assert!(json.contains("Au volant d'un Vapid à 132 km/h"), "{json}");
        assert!(json.contains("Télécharger CptnTrainer"), "{json}");
        let json = super::activity_json_in(&snap, Es);
        assert!(json.contains("Juegas como: Lucia Caminos"), "{json}");
        assert!(json.contains("Conduciendo un Vapid a 132 km/h"), "{json}");
        assert!(json.contains("Descargar CptnTrainer"), "{json}");
        let json = super::activity_json_in(&snap, Tr);
        assert!(json.contains("Oynanan karakter: Lucia Caminos"), "{json}");
        assert!(json.contains("Sürüş: Vapid, 132 km/h"), "{json}");
        assert!(json.contains("CptnTrainer'ı indir"), "{json}");
        let json = super::activity_json_in(&snap, Zh);
        assert!(json.contains("扮演：Lucia Caminos"), "{json}");
        assert!(json.contains("驾驶 Vapid，时速 132 km/h"), "{json}");
        let json = super::activity_json_in(&snap, ZhHant);
        assert!(json.contains("扮演：Lucia Caminos"), "{json}");
        assert!(json.contains("駕駛 Vapid，時速 132 km/h"), "{json}");

        // The chase and the quiet states translate too.
        let chased = super::Snapshot {
            wanted: 4,
            in_game: true,
            ..Default::default()
        };
        let json = super::activity_json_in(&chased, En);
        assert!(json.contains("Wanted ×4 - Running"), "{json}");
        let json = super::activity_json_in(&chased, Fr);
        assert!(json.contains("Recherché ×4 - À pied"), "{json}");
        let json = super::activity_json_in(&chased, Tr);
        assert!(json.contains("Aranıyor ×4 - Yaya"), "{json}");
        let json = super::activity_json_in(&chased, Zh);
        assert!(json.contains("通缉 ×4 - 步行"), "{json}");

        // Joining and loading.
        let json = super::activity_json_in(&super::Snapshot::default(), Fr);
        assert!(json.contains("Connexion au jeu"), "{json}");
        let json = super::activity_json_in(&super::Snapshot::default(), Tr);
        assert!(json.contains("Oyuna katılıyor"), "{json}");
        let loading = super::Snapshot {
            been_in_game: true,
            ..Default::default()
        };
        let json = super::activity_json_in(&loading, Fr);
        assert!(json.contains("Chargement"), "{json}");
        let json = super::activity_json_in(&loading, Tr);
        assert!(json.contains("Yükleniyor"), "{json}");
    }


    #[test]
    fn frames_are_opcode_length_payload() {
        let f = super::frame(1, "{}");
        assert_eq!(&f[0..4], &1u32.to_le_bytes());
        assert_eq!(&f[4..8], &2u32.to_le_bytes());
        assert_eq!(&f[8..], b"{}");
    }
}
