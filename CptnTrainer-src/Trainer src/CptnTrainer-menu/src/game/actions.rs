// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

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

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering,
};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use super::mem;
use super::natives::{self, Natives};
use super::pe::Image;
use super::scriptthread::{self, Want};
use super::sites::{self as places, Site, Sites};
use super::metaped::{self, MetaPed};
use super::bodyshape::{self, BodyShape};
use super::wallet::{BANK_CAP, CASH_CAP, Wallet};
use crate::model::Value;
/// Times `$e` into cost region `$r`: the details panel's per-feature
/// breakdown. Two clock reads a frame a site — tens of nanoseconds
/// against the natives they surround.
macro_rules! timed {
    ($r:expr, $e:expr) => {{
        let start = std::time::Instant::now();
        let out = $e;
        region_add($r, start.elapsed().as_nanos() as u64);
        out
    }};
}


/// The title's deferred call takes four words: what the function is given,
/// the function, how its argument is copied into the queue and how the copy
/// is dropped (the pattern of `Site::Defer` fills them in that order).
#[repr(C)]
struct Closure {
    data: *mut u32,
    call: unsafe extern "win64" fn(*mut u32),
    copy: unsafe extern "win64" fn(*mut u32, *const u32),
    drop: unsafe extern "win64" fn(*mut u32),
}

/// The closure's three words must stay callable after this module is
/// gone: the title's deferred queue can still hold an entry when the
/// trainer unloads (a paused title drains nothing, and the queue's own
/// bookkeeping may call `copy`/`drop` even later). They point into a
/// page of ours that is never freed — `call` jumps to [`deferred`] until
/// [`quiet_closures`] rewrites it to a bare `ret`, `copy` is the ticket
/// copy itself and `drop` a `ret`, all of it valid with no code of ours
/// left. Offsets into the page.
const CLOSURE_CALL: usize = 0x00;
const CLOSURE_COPY: usize = 0x10;
const CLOSURE_DROP: usize = 0x20;
/// The page [`closure_page`] made, 0 until then.
static CLOSURE_PAGE: AtomicUsize = AtomicUsize::new(0);

/// The page the closure's words point into, made once and never freed:
/// a queued entry calling it after the unload finds working code.
fn closure_page() -> usize {
    let page = CLOSURE_PAGE.load(Ordering::Relaxed);
    if page != 0 {
        return page;
    }
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
    };
    // SAFETY: reserves one committed page of ours, anywhere.
    let page = unsafe {
        VirtualAlloc(
            std::ptr::null(),
            0x1000,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_EXECUTE_READWRITE,
        )
    } as usize;
    if page == 0 {
        return 0;
    }
    let deferred_addr = deferred as *const () as usize;
    let mut code = vec![0u8; 0x1000];
    // call: jmp [rip+0] to `deferred` (the address right after).
    code[0..6].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
    code[6..14].copy_from_slice(&(deferred_addr as u64).to_le_bytes());
    // copy: the ticket's four bytes, null-checked, then ret — self-contained,
    // with no code of ours needed.
    code[CLOSURE_COPY..CLOSURE_COPY + 15].copy_from_slice(&[
        0x48, 0x85, 0xC9, 0x74, 0x09, 0x48, 0x85, 0xD2, 0x74, 0x04, 0x8B, 0x02, 0x89, 0x01, 0xC3,
    ]);
    // drop: nothing to drop.
    code[CLOSURE_DROP] = 0xC3;
    // SAFETY: the page is ours, committed and writable.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page as *mut u8, code.len()) };
    CLOSURE_PAGE.store(page, Ordering::Relaxed);
    page
}

/// Rewrites the closure page's `call` trampoline to a bare `ret`, every
/// thread held for the write: an entry the title's queue still holds
/// then does nothing instead of calling code this module is about to
/// lose. The page itself is never freed.
pub(super) fn quiet_closures() {
    let page = CLOSURE_PAGE.load(Ordering::Relaxed);
    if page == 0 {
        return;
    }
    let _held = crate::game::hold_threads();
    // SAFETY: the page is ours and writable.
    unsafe {
        (page as *mut u8).write_unaligned(0xC3);
        // The bytes are executed through a jump read before the write:
        // without the flush a stale instruction stream could survive on
        // another core long enough to enter the dying module.
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
            use windows_sys::Win32::System::Threading::GetCurrentProcess;
            FlushInstructionCache(GetCurrentProcess(), page as *const _, 1);
        }
    };
}

/// The threads of the title currently inside this module's hook entries
/// — `frame_hook` or a queued `deferred` running its work. The unload
/// must outwait the last one: restoring the call site stops new entries
/// but says nothing of a thread already in, and one resuming after the
/// module unmapped was the uninject crash.
static HOOK_ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// Counts one thread inside the module's hook code until the guard drops.
struct HookActivity;
impl HookActivity {
    fn enter() -> HookActivity {
        HOOK_ACTIVE.fetch_add(1, Ordering::SeqCst);
        HookActivity
    }
}
impl Drop for HookActivity {
    fn drop(&mut self) {
        HOOK_ACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Outwaits the threads inside the hook entries, in 5 ms slices so a
/// quit does not sleep whole seconds. `false` on timeout — the module
/// must then stay loaded rather than unmap under a live thread.
pub(crate) fn wait_hooks_settled(max_ms: u64) -> bool {
    let mut waited = 0;
    while HOOK_ACTIVE.load(Ordering::SeqCst) != 0 {
        if waited >= max_ms {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        waited += 5;
    }
    true
}

/// What the menu (or the test script) asks the title's thread to do.
#[derive(Clone, Debug, PartialEq)]
enum Request {
    /// One of the title's own cheats, by its number in the title's table.
    Cheat(u32),
    /// The player's wanted level; 0 clears it.
    Wanted(i32),
    /// The time of day.
    Time {
        hour: i32,
        minute: i32,
        second: i32,
    },
    /// The hour, the minute kept.
    Hour(i32),
    /// So many hours on (or back).
    Hours(i32),
    /// The clock stopped or running.
    ClockPaused(bool),
    /// The weather type with this index, kept until [`Request::WeatherFree`].
    Weather(u32),
    /// The weather forced to what it is now.
    WeatherFreeze,
    WeatherFree,
    /// The ped's position written for so many frames
    /// (`CPTNTRAINER_GAME_ACTIONS_WARP=1`). Relative: added to where the ped is
    /// when the request is taken.
    Warp {
        to: [f32; 3],
        relative: bool,
        frames: u32,
    },
    /// A vehicle of this model key ([`model_key`]) made by the title's
    /// vehicle spawn, as its vehicle cheats make theirs (ahead of the
    /// player; the vehicle the spawn made before goes, as with the cheats).
    Spawn(u64),
    /// The player's ped invincible or not: SET_ENTITY_INVINCIBLE on
    /// PLAYER_PED_ID's reference ([`natives`]).
    God(bool),
    /// The player's ped set at a place by the title's own teleport:
    /// SET_ENTITY_COORDS on PLAYER_PED_ID's reference.
    Teleport {
        to: [f32; 3],
    },
    /// CptnMath's multi-slot positions: save the player into slot `i`
    /// (0-9), or jump back to it.
    SaveSlot(usize),
    TeleportSlot(usize),
    /// The saved body spawned and taken (the script-thread spawn).
    PlaySaved,
    /// Save the model of the NPC the player currently controls to one
    /// named character slot, or play a model already stored there.
    SaveCharacterSlot(usize),
    PlayCharacterSlot(usize),
    /// Spawn a catalog model and switch the player into it once it lands.
    PlayModel(u64),
    /// Spawn the catalogued model nearby as a plain person (no switch).
    SpawnModel(u64),
    /// CptnMath's micro teleports: forward through walls (50 m) and
    /// straight up (20 m).
    NudgeForward,
    NudgeUp,
    /// CptnMath's bring-nearest: the closest vehicle moved to the
    /// player, on its wheels.
    BringNearestVehicle,
    /// The player set at the map's active waypoint
    /// (IS_WAYPOINT_ACTIVE, then GET_ACTIVE_WAYPOINT_COORDS, then
    /// [`Request::Teleport`]).
    Waypoint,
    /// CptnMath's doors control: one open door shuts them all,
    /// otherwise every door opens.
    VehicleDoors,
    /// The vehicle stunts: forward / side / up of the kick, the car's
    /// own flat facing the reference (chiev-vi's VehicleKick).
    VehicleKick(f32, f32, f32),
    /// CptnMath's autopilot: the car driven to the map's waypoint
    /// (true), the driving task cleared (false).
    Autopilot(bool),
    /// CptnMath's body-switching: become the nearest person within
    /// 10 m, or back to the player's own ped.
    PlayNearest,
    BackToMe,
    /// CptnMath's teleport to the mission objective: the mission GPS
    /// route's end; nuke: nine explosions at the waypoint.
    TeleportObjective,
    NukeWaypoint,
    /// CptnMath's bodyguards: the ped creation submitted to the
    /// script tasks; the poll finishes it. The usize is the count.
    SpawnGuards(usize),
    DismissGuards,
    /// CptnMath's ped spawner: the model, the count, what the ped
    /// becomes (2 plain, 3 enemy).
    SpawnPeds {
        model: u64,
        count: usize,
        kind: u8,
    },
    SpawnCopyNearest,
    /// CptnMath's skip checkpoint: the mission's own skip-stage event.
    SkipCheckpoint,
    /// CptnMath's personal vehicle: claim the current car, bring it
    /// to the player, drop the claim.
    MakeMine,
    BringMine,
    ForgetMine,
    /// CptnMath's tracker removal: the installed anti-theft mod stripped
    /// from the closest vehicle's component list.
    RemoveTracker,
    /// The player's ped set so many metres above (or below) its place in
    /// the world (GET_ENTITY_COORDS, then [`Request::Teleport`]).
    Lift(f32),
    /// 10 000 added to the wallet's cash (`bank` picks the bank
    /// balance): the HUD provider's plain-memory write.
    /// The stats attempt on every candidate money stat (`bank` picks
    /// the bank-flavoured names): IS_VALID, then increment/set; each
    /// answer is in the log.
    /// The decorator attempt on the player's ped for every candidate
    /// property name (`bank` picks the bank-flavoured names): exist,
    /// read, set, read again; each answer is in the log.
    /// The live vehicle's locks and wanted state cleared, with its map blip
    /// removed. This does not edit the anti-theft tracker in a garage record.
    VehicleClean,
    /// A native by its hash with these argument slots, its first four result
    /// slots into the log (for tests: the arguments are the caller's to get
    /// right).
    Native {
        hash: u64,
        args: Vec<u64>,
    },
    /// A native of the menu's flags ([`FLAGS`]) on the ped, the player's
    /// index, the player's vehicle or nothing, `args` after the target's
    /// own slots.
    Flag {
        id: &'static str,
    },
    /// A native by its hash on the ped, the player's index, the player's
    /// vehicle or nothing, `args` after the target's own slots (the menu's
    /// one-shot actions: repair, clean…).
    NativeOn {
        target: NativeTarget,
        hash: u64,
        args: Vec<u64>,
    },
    /// The animpostfx stacks' strengths zeroed once (the "no vignette"
    /// experiment); `work` repeats it while the toggle is on.
    Vignette,
    /// The map's fog of war revealed on a grid around the player.
    RevealMap,
    /// Cash granted through the title's inventory reward path, in
    /// batches until the balance catches up (the CptnTrainer approach).
    AddCash(i64),
    /// The wallet's cash synced to this total: the grant is the
    /// difference against the balance the title reports, so spending
    /// and asking again only tops up what is missing.
    AddCashTo(i64),
    /// The bank balance set to this total through the inventory's own
    SetBank(i64),
    /// Noclip on or off: the ped (or its vehicle) frozen, collision off,
    /// moved by the camera each update (the CptnTrainer approach).
    Noclip(bool),
    /// Four attribute ranks (0-100) for one character (CptnTrainer).
    Attributes {
        character: usize,
        ranks: [i32; 4],
    },
    /// One attribute rank (0-100) for one character (CptnTrainer; the
    /// menu's per-attribute numbers).
    Attribute {
        character: usize,
        attribute: usize,
        rank: i32,
    },
    /// Relationship points (0-100) (CptnTrainer).
    Relationship(i32),
    /// A criminal record level (0-3) for one character (CptnTrainer).
    Criminal {
        character: usize,
        level: i32,
    },
    /// The CE table's criminal status: mode 0 natural, 1-4 the records
    /// Psycho, Violent, Hardened, Professional — written on every
    /// protagonist hash through the temperament score.
    CriminalStatus(usize),
    /// MISC::CLEAR_AREA around the player at [`CLEAR_RADIUS`].
    ClearArea,
    /// MISC::SET_TIME_SCALE with this rate (1.0 restores).
    TimeScale(f32),
    /// A weapon's 32-bit hash granted through the title's inventory
    /// request path (CptnTrainer's `acquire_weapon`).
    AcquireWeapon(u32),
    /// Remove every safe clothing category from the body currently controlled,
    /// saving the exact pieces for [`Request::RestoreOutfit`].
    StripOutfit,
    /// Put back the pieces [`Request::StripOutfit`] saved, loading them again
    /// when the game has already unloaded them.
    RestoreOutfit,
    /// One button for both: strip when the body is dressed, restore when it
    /// is stripped ([`OUTFIT_STRIPPED`] picks the direction).
    ToggleOutfit,
    /// Put back what the drift tyres' slot held before the first fit.
    DriftRestore,
    /// What the runtime sees of the title, into the log.
    Info,
}

/// What a [`Request::NativeOn`] or a flag's call is made on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum NativeTarget {
    /// PLAYER_PED_ID's reference (two slots).
    Ped,
    /// PLAYER_ID's index (one slot).
    #[allow(dead_code)]
    Player,
    /// GET_PLAYERS_LAST_VEHICLE's reference (two slots).
    Vehicle,
    /// No target: the native takes only `args`.
    Global,
}

/// The title's functions, each at the address its pattern gave.
struct Game {
    base: usize,
    size: usize,
    sites: Sites,
    cheats_update: unsafe extern "win64" fn(),
    defer: unsafe extern "win64" fn(u32, *const Closure),
    /// The title's natives by hash ([`natives::scan`]).
    natives: Natives,
}

static GAME: OnceLock<Game> = OnceLock::new();
/// Set once the player ped is seen: the world was reached (in play, or
/// the loading's tail end that already wires the ped). Sticky on
/// purpose — the overlay's wake is a one-way door, and a ped briefly
/// unreadable (a death's respawn) must never flap it. The dormant
/// trainer keys on this alone: before it there is no window, no input
/// hook, no interface at all.
static WORLD_REACHED: AtomicBool = AtomicBool::new(false);
static QUEUE: Mutex<VecDeque<Request>> = Mutex::new(VecDeque::new());
/// Times the hook ran (the title's update steps), and times our deferred
/// work ran: inside the hook's own call, and later, at the queue's point of
/// rest.
static FRAMES: AtomicU64 = AtomicU64::new(0);
/// The frame the last vehicle spawn was asked on: the title's spawn
/// function is synchronous and can block when asks overlap.
static LAST_SPAWN_CALL: AtomicU64 = AtomicU64::new(0);
static RAN_AT_ONCE: AtomicU64 = AtomicU64::new(0);
static RAN_LATER: AtomicU64 = AtomicU64::new(0);
/// The trainer's own cost accounting, for the details panel's Trainer
/// row: the nanoseconds the measured regions (the deferred work, the
/// script jobs) spent on the title's threads, accumulated over a
/// window of frames with the largest single region, and the published
/// pair the window's end computed — the average cost of a frame and
/// the peak. The hook itself is not measured: it is under a
/// microsecond, and two clock reads a frame would cost about what
/// they measure.
static COST_ACCUM: AtomicU64 = AtomicU64::new(0);
static COST_PEAK: AtomicU64 = AtomicU64::new(0);
static COST_AVG: AtomicU64 = AtomicU64::new(0);
static COST_PEAK_SHOWN: AtomicU64 = AtomicU64::new(0);
static IN_HOOK: AtomicBool = AtomicBool::new(false);
/// The threads the hook and the work last ran on.
static HOOK_THREAD: AtomicU64 = AtomicU64::new(0);
static WORK_THREAD: AtomicU64 = AtomicU64::new(0);
/// A panic in our work: nothing more is done in the title.
static BROKEN: AtomicBool = AtomicBool::new(false);
/// The wanted level last seen (-1: not yet), and whether the menu wants it
/// read again.
static WANTED: AtomicI32 = AtomicI32::new(-1);
static SAMPLE: AtomicBool = AtomicBool::new(false);
static NEVER_WANTED: AtomicBool = AtomicBool::new(false);
/// The wanted ceiling the menu wants enforced: -1 the title's own, 0
/// while never wanted is on, 6 while the slider's sixth star is up.
/// CptnMath's tick re-asserts it — the title puts its own cap back when
/// the wanted state changes, so a one-shot write does not survive.
/// (CptnMath's values are 0-6: nothing above MAX_LEVEL is valid.)
static WANTED_CAP: AtomicI32 = AtomicI32::new(-1);
/// The ceiling last written through here: the transition back to the
/// title's own restores the default once rather than every tick.
static CAP_WAS: AtomicI32 = AtomicI32::new(-1);
/// God mode as last asked, and the update it was last given to the title
/// at: kept up (a ped made anew, after a death or a switch of character, is
/// not invincible).
static GOD: AtomicBool = AtomicBool::new(false);
static GOD_AT: AtomicU64 = AtomicU64::new(0);
/// The menu's native toggles that are on ([`FLAGS`]): kept up on the
/// title's thread while on, so a ped or vehicle made anew gets them again.
static FLAGS_ON: Mutex<std::collections::BTreeSet<&'static str>> =
    Mutex::new(std::collections::BTreeSet::new());
/// Whether any flag is on: lets [`work_waits`] skip the upkeep check.
static FLAGS_ANY: AtomicBool = AtomicBool::new(false);
static FLAGS_AT: AtomicU64 = AtomicU64::new(0);
/// No traffic: the title's "this frame" density natives are given a zero
/// multiplier on every update while on (they forget it otherwise).
static NO_TRAFFIC: AtomicBool = AtomicBool::new(false);
/// The density choices (Kerosene's seven levels, per-frame natives):
/// index into DENSITY_STEPS, 4 = the game's own. The binary No
/// traffic toggle is the same state at the None end, kept for the
/// row's wording.
static TRAFFIC_DENSITY: AtomicUsize = AtomicUsize::new(4);
static PED_DENSITY: AtomicUsize = AtomicUsize::new(4);
/// The world gravity choice, 0 the game's own.
static WORLD_GRAVITY: AtomicUsize = AtomicUsize::new(0);
/// Freeze traffic / freeze peds: the scans' frozen entities are
/// re-frozen once a second (newcomers joining the radius), and let go
/// in one pass when the toggle flips off.
static FREEZE_TRAFFIC: AtomicBool = AtomicBool::new(false);
static FREEZE_PEDS: AtomicBool = AtomicBool::new(false);
/// The latches armed when a freeze toggle flips off: the next scan
/// lifts everything instead of pinning it.
static FREEZE_LIFT_TRAFFIC: AtomicBool = AtomicBool::new(false);
static FREEZE_LIFT_PEDS: AtomicBool = AtomicBool::new(false);
/// The sea level's captured originals: the quad array's identity and
/// count with its untouched z values, then the height cells' two z
/// rows per manager identity.
static SEA_KEPT: Mutex<(usize, usize, Vec<f32>)> = Mutex::new((0, 0, Vec::new()));
static SEA_CELLZ: Mutex<(usize, Vec<f32>, Vec<f32>)> = Mutex::new((0, Vec::new(), Vec::new()));
/// The sea level choice (index into SEA_LEVELS) and the arm flag.
static SEA_LEVEL: AtomicUsize = AtomicUsize::new(0);
static SEA_ARMED: AtomicBool = AtomicBool::new(false);
/// A saved gravity level waiting for the script threads to open.
static GRAVITY_REARM: AtomicBool = AtomicBool::new(false);

// ---- The sandbox's state (Kerosene 0.12.0, ported to the pools'
// scan). Radii and strengths are the tuned defaults from the notes.

/// Shockwave/Force Field: the radius, strength, and whether the field
/// pulses.
static SBX_FIELD: AtomicBool = AtomicBool::new(false);
/// Earthquake: armed as a one-shot with a duration in frames.
static SBX_QUAKE_UNTIL: AtomicU64 = AtomicU64::new(0);
/// Gravity Inverter / Low-Gravity Cars.
static SBX_INVERTER: AtomicBool = AtomicBool::new(false);
static SBX_LOWGRAV: AtomicBool = AtomicBool::new(false);
/// The entities the inverter lifted: (handle, the height taken at) —
/// gravity handed back when the toggle or the entity goes.
static SBX_LIFTED: Mutex<Vec<(u64, u64, f32)>> = Mutex::new(Vec::new());
/// Meteor Shower / Chain Explosions.
static SBX_METEOR: AtomicBool = AtomicBool::new(false);
static SBX_CHAIN: AtomicBool = AtomicBool::new(false);
/// The gun mode: 0 off, 1 freeze, 2 gravity, 3 ragdoll, 4 delete, 5 money.
static SBX_GUN: AtomicUsize = AtomicUsize::new(0);
/// The money gun's drop points, bounded — each becomes a cash prop
/// through the object create machine.
static MONEY_QUEUE: Mutex<VecDeque<[f32; 3]>> = Mutex::new(VecDeque::new());
/// The cash in the world, oldest dropped past thirty (Kerosene's keep).
static MONEY_CASH: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
/// The cash props' model keys — the spooner-loot props that pay when
/// picked up (Kerosene's money gun, checked in game): the roll, the
/// clip, the envelope, the marked bills. MurmurHash3 low-64 keys of
/// the model names, the fourth read from memory.
const MONEY_KEYS: [u64; 4] = [
    0xC8EB_ED70_ABE6_C7A3,
    0x1C98_EAD6_BDF2_E1C0,
    0xE80F_A4F4_5C02_1B76,
    0xCD61_8C56_1719_50A2,
];
/// The ground slam's state: not-in-the-air frame, armed-until frame,
/// invincibility-restore frame — frame numbers, 0 is idle.
static SLAM_STARTED: AtomicU64 = AtomicU64::new(0);
static SLAM_ARMED: AtomicU64 = AtomicU64::new(0);
static SLAM_SAFE_UNTIL: AtomicU64 = AtomicU64::new(0);
static SLAM_SAFE_ON: AtomicBool = AtomicBool::new(false);
/// The rains (Kerosene's sandbox): on flags, the frame the next drop
/// may fall, what fell (kept to thirty each, the oldest deleted past
/// it), and the drops not yet fallen — woken and sent down every frame
/// until two metres lower, five seconds at most, because one made in
/// the air can hang where it was made.
static RAIN_CAR_ON: AtomicBool = AtomicBool::new(false);
static RAIN_PED_ON: AtomicBool = AtomicBool::new(false);
static RAIN_CAR_NEXT: AtomicU64 = AtomicU64::new(0);
static RAIN_PED_NEXT: AtomicU64 = AtomicU64::new(0);
static RAIN_CAR_MADE: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
static RAIN_PED_MADE: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
/// (entity, z it was made at, frame the waking ends).
static RAIN_FALLING: Mutex<Vec<([u64; 2], f32, u64)>> = Mutex::new(Vec::new());
/// The zombie mode: on, and every ped met once — turned or not — so
/// the split is made once each (Kerosene's way).
static SBX_ZOMBIE: AtomicBool = AtomicBool::new(false);
static ZOMBIE_CLEAR: AtomicBool = AtomicBool::new(false);
/// The vehicle gun's boosts: (vehicle, velocity, the frame the hold
/// ends) — the velocity set every frame for a third of a second so the
/// physics world keeps it (Kerosene's 0.3 s).
static GUN_BOOSTS: Mutex<Vec<([u64; 2], [f32; 3], u64)>> = Mutex::new(Vec::new());
/// What the gun fired, kept to twenty — the oldest deleted past it.
static GUN_FIRED: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
static ZOMBIE_SEEN: Mutex<Vec<([u64; 2], bool)>> = Mutex::new(Vec::new());
/// The ragdoll gun's downed peds: (handle, health before, get-up frame).
static SBX_DOWNED: Mutex<Vec<(u64, u64, u64, u64)>> = Mutex::new(Vec::new());
/// The gun's frozen targets (freeze gun): shooting again lets go.
static SBX_FROZEN_TARGETS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
/// Fire Trail / Ignition Touch.
static SBX_FIRETRAIL: AtomicBool = AtomicBool::new(false);
/// The trail's fires (position, frame born): thirty at most, eight
/// seconds each — Kerosene's discipline. Uncapped fires exhaust the
/// engine's fire pool; the oldest is put out past the cap, all of
/// them when the toggle goes off.
static FIRE_TRAIL: Mutex<Vec<([f32; 3], u64)>> = Mutex::new(Vec::new());
static SBX_IGNITION: AtomicBool = AtomicBool::new(false);
/// Tornado / Black Hole.
static SBX_TORNADO: AtomicBool = AtomicBool::new(false);
static SBX_HOLE: AtomicBool = AtomicBool::new(false);
/// The tornado's wander point and the black hole's anchor, world
/// coords packed as bits; the particle handles they run.
static SBX_TORNADO_AT: Mutex<(f32, f32, f32, u64)> = Mutex::new((0.0, 0.0, 0.0, 0));
static SBX_HOLE_AT: Mutex<(f32, f32, f32)> = Mutex::new((0.0, 0.0, 0.0));
/// Telekinesis: the held entity, 0 none.
static SBX_TK_HELD: Mutex<(u64, u64)> = Mutex::new((0, 0));
static SBX_TK_ARMED: AtomicUsize = AtomicUsize::new(0);
/// The shockwave one-shot.
static SBX_SHOCKWAVE_ARMED: AtomicBool = AtomicBool::new(false);
static SBX_QUAKE_ARMED: AtomicBool = AtomicBool::new(false);
/// The low-gravity cars' tracked vehicles and the gravity gun's
/// pending restores.
static SBX_LOWGRAV_SET: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
static SBX_GUN_RESTORE: Mutex<Vec<(u64, u64, u64)>> = Mutex::new(Vec::new());
/// The mod item catalog, walked once a session (the walk is seconds
/// of reads — never twice).
static VSHOP_CATALOG: Mutex<Option<Vec<crate::game::vehmods::CatalogItem>>> = Mutex::new(None);

/// The mod shop's pending fit checks: what should show in a slot a
/// moment after the fit (Kerosene's 0.4 s — twenty-four frames).
static VSHOP_PENDING: Mutex<Vec<([u64; 2], u32, u32, u64, bool)>> = Mutex::new(Vec::new());
/// The game's paint items and the colour of each, read a few at a time:
/// (slot, item) still to ask, then (slot, item, colour) as answered.
struct Paints {
    listed: bool,
    todo: std::collections::VecDeque<(u32, u32)>,
    found: Vec<(u32, u32, [u8; 3])>,
}
static PAINTS: Mutex<Paints> = Mutex::new(Paints {
    listed: false,
    todo: std::collections::VecDeque::new(),
    found: Vec::new(),
});
/// The colour asked for on the primary and on the secondary paint.
static PAINT_WANTED: Mutex<[Option<usize>; 2]> = Mutex::new([None, None]);
/// (item, int* r, int* g, int* b) -> bool: a paint item's colour
/// (Kerosene's `vmods::paints`).
const PAINT_COLOUR_OF: u64 = 0xCC96_74C5_3671_0C5C;
/// Thousands of shades a slot: an even sample this big is plenty.
const PAINTS_PER_SLOT: usize = 240;
/// The second slot a car's secondary paint may sit in.
const PAINT_SECONDARY_ALT: u32 = 0x32A8_7BF6;
/// What the shop changed on the current car, as it was before — the
/// Back to Stock memory (slot, item that was there, 0 for empty).
static VSHOP_STOCK: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
/// The car the stock memory belongs to.
static VSHOP_STOCK_CAR: Mutex<[u64; 2]> = Mutex::new([0, 0]);
/// The inspection's throttle: the slot lists are re-read at most once
/// a second, and never while a fit batch is mid-air.
static VSHOP_INSPECTED_AT: AtomicU64 = AtomicU64::new(0);
/// The dash/ejector one-shots.
static SBX_DASH_ARMED: AtomicBool = AtomicBool::new(false);
static SBX_EJECT_ARMED: AtomicBool = AtomicBool::new(false);
/// Clear area's continuous mode: the sweep runs again twice a second
/// while on, at the radius the slider holds.
static CLEAR_LOOP: AtomicBool = AtomicBool::new(false);
/// Infinite fuel and nitro: the tank's fraction, its floor and the nitro
/// level are set back to full on the title's thread while on (the
/// consumption scale alone did not hold).
static FUEL_KEEP: AtomicBool = AtomicBool::new(false);
/// No key needed: the lock state and the two immobilizer bits of the
/// player's vehicle are kept cleared while on, so no car ever asks for
/// the Key Cloner.
static NO_KEY: AtomicBool = AtomicBool::new(false);
/// Nitro: the mod part installed on the player's vehicle and the
/// nitro kept charged while on. The vehicle's two slots the mod was
/// last installed on: a new vehicle (spawned or entered) gets it again.
static NITRO: AtomicBool = AtomicBool::new(false);
static NITRO_VEH: Mutex<Option<[u64; 2]>> = Mutex::new(None);
/// Weapon damage multiplier (the CE table's): on, the f32 multiplier
/// (1-100) and the weapon hash it was last set on — a weapon change
/// restores the old one's modifier to 1.0 first. `WPN_HASH_OUT` is the
/// pointer slot GET_CURRENT_PED_WEAPON writes the weapon hash into.
static WPN_DMG_ON: AtomicBool = AtomicBool::new(false);
static WPN_DMG_MULT: AtomicU64 = AtomicU64::new(10.0f32.to_bits() as u64);
static WPN_DMG_LAST: AtomicU64 = AtomicU64::new(0);
static WPN_HASH_OUT: AtomicU64 = AtomicU64::new(0);
/// Slow motion through MISC::SET_TIME_SCALE: the f32 rate asked for
/// (1.0 is the title's own) and whether the toggle is on — `work`
/// re-asserts it while on and the drain gives 1.0 back.
static SLOWMO_ON: AtomicBool = AtomicBool::new(false);
/// Game paused (the time scale pinned at 0) — CptnTrainer's world.pause.
static PAUSE_ON: AtomicBool = AtomicBool::new(false);
/// The menu-open slow motion's mode: 0 off, 1 = 50%, 2 = 25%, 3 = pause
/// (chiev-vi's weapon-wheel feel). The engagement — the menu is open
/// right now and holding the rate — is separate from the setting.
static MENU_SLOWMO_MODE: AtomicUsize = AtomicUsize::new(0);
static MENU_SLOWMO_ENGAGED: AtomicBool = AtomicBool::new(false);
/// One-hit kills: the weapon damage machinery with a huge multiplier.
static WPN_ONE_HIT: AtomicBool = AtomicBool::new(false);
/// The undo teleport: where the player stood before the last teleport
/// (written inside the teleport itself, so an undo of the undo is a
/// jump back and forth).
static LAST_TP: Mutex<Option<[f32; 3]>> = Mutex::new(None);
/// The cash and bank locks: the amount pinned, -1 while off. Spending
/// drops the balance below it and the keeper pays the difference back
/// in — through the title's own reward and transaction paths, never a
/// hand write.
static LOCK_CASH: AtomicI64 = AtomicI64::new(-1);
static LOCK_BANK: AtomicI64 = AtomicI64::new(-1);
/// Spawn inside: seat the player in the vehicle the spawn just made.
/// The weather state: the last type the menu forced (its joaat hash,
/// 0 none yet), whether Keep This Weather re-forces it against mission
/// scripts, the rain/wind/snow choices (0 = the weather decides), the
/// hard freeze of the title's weather update, and the script timecycle
/// modifier the rain or snow is holding (hash, the index the game
/// answered, the frame to re-check at, how often it was put back).
static WEATHER_WANTED: AtomicU64 = AtomicU64::new(0);
static WEATHER_KEEP: AtomicBool = AtomicBool::new(false);
static WEATHER_RAIN: AtomicUsize = AtomicUsize::new(0);
static WEATHER_WIND: AtomicUsize = AtomicUsize::new(0);
static WEATHER_SNOW: AtomicUsize = AtomicUsize::new(0);
static WEATHER_HARD_FROZEN: AtomicBool = AtomicBool::new(false);
static TC_STATE: Mutex<(u32, i32, u64, u32)> = Mutex::new((0, -1, 0, 0));
/// The snow override's validation: 0 unchecked, 1 writable, -1 not
/// this build.
static SNOW_STATE: AtomicU64 = AtomicU64::new(0);
/// The one-frame weather jobs armed from the menu thread and run on
/// the game thread, where the natives answer synchronously: the back-
/// to-normal sequence, the timecycle modifier to apply (hash and
/// strength) or clear, and the snow change.
static WX_NORMAL_ARMED: AtomicBool = AtomicBool::new(false);
static TC_ARMED: Mutex<Option<(u32, f32)>> = Mutex::new(None);
static TC_CLEAR_ARMED: AtomicBool = AtomicBool::new(false);
static SNOW_APPLY_ARMED: AtomicBool = AtomicBool::new(false);
static SPAWN_INSIDE: AtomicBool = AtomicBool::new(true);
/// The steering bias and opacity last asked (display only — they apply
/// on change and the title keeps them until the vehicle changes).
static STEER_BIAS: AtomicU64 = AtomicU64::new(0);
static OPACITY_PCT: AtomicU64 = AtomicU64::new(100);

/// The brake power's per-frame memory: the timer and ground speed of
/// the last frame, and which vehicle they were read on.
struct BrakeTrack {
    ms: i64,
    speed: f32,
    veh: u64,
}
static BRAKE_TRACK: Mutex<BrakeTrack> = Mutex::new(BrakeTrack {
    ms: 0,
    speed: 0.0,
    veh: 0,
});

/// The super jump's flight, ported from Kerosene's Super Jump (0.11.0,
/// Gamen0ut's pull request #67, tuned in game on this build): the
/// game pulls a jumping ped down at about three times gravity and
/// ignores the velocity setter a moment in, so the flight is held by
/// a per-frame push — what's missing from the arc the height asked
/// for, with integral terms carrying the steady part. All of it is in
/// world directions, through APPLY_FORCE_TO_ENTITY.
struct SuperJump {
    ped: [u64; 2],
    active: bool,
    lifted: bool,
    in_air: f32,
    landed: f32,
    hx: f32,
    hy: f32,
    carry: bool,
    blocked: u32,
    last: [f32; 3],
    top_z: f32,
    up: f32,
    flight: f32,
    ix: f32,
    iy: f32,
    iz: f32,
    prev_v: [f32; 3],
    have_prev: bool,
    dx: f32,
    dy: f32,
    touched: bool,
    ready_again: bool,
    ms: i64,
    protected: bool,
}
impl SuperJump {
    const fn new() -> Self {
        Self {
            ped: [0; 2],
            active: false,
            lifted: false,
            in_air: 0.0,
            landed: 0.0,
            hx: 0.0,
            hy: 0.0,
            carry: false,
            blocked: 0,
            last: [0.0; 3],
            top_z: 0.0,
            up: 0.0,
            flight: 0.0,
            ix: 0.0,
            iy: 0.0,
            iz: 0.0,
            prev_v: [0.0; 3],
            have_prev: false,
            dx: 0.0,
            dy: 0.0,
            touched: false,
            ready_again: false,
            ms: 0,
            protected: false,
        }
    }
}
static SUPERJUMP: Mutex<SuperJump> = Mutex::new(SuperJump::new());
/// The ragdoll causes the super jump blocks while it's in the air:
/// everything but bit 12, as Kerosene's mask.
const RAGDOLL_BLOCK: u64 = 0x3FFFF & !(1 << 12);
/// The brake power choice (Kerosene's shape): 0 off, then x2, x3, x5,
/// instant — the multipliers of the car's own braking.
static BRAKE_POWER: AtomicUsize = AtomicUsize::new(0);
/// The super jump's height in metres while `player.super_jump` is on.
static SUPERJUMP_ON: AtomicBool = AtomicBool::new(false);
static SUPERJUMP_HEIGHT: AtomicU64 = AtomicU64::new(10.0f32.to_bits() as u64);
/// CptnMath's skip cutscenes: the toggle, the frame the playing cutscene
/// was first seen (0 = none), and whether this one was given up on.
static SKIP_CUTSCENES: AtomicBool = AtomicBool::new(false);
static SCENE_FIRST: AtomicU64 = AtomicU64::new(0);
static SCENE_GAVE_UP: AtomicBool = AtomicBool::new(false);
/// CptnMath's hide HUD: no interface on screen while on.
static HIDE_HUD: AtomicBool = AtomicBool::new(false);
/// CptnMath's no black bars: cinematics without the letterbox strips.
static NO_BARS: AtomicBool = AtomicBool::new(false);
/// CptnMath's fast run: the toggle, and the multiplier slot's place and
/// what the title had in it, for the restore.
static FAST_RUN: AtomicBool = AtomicBool::new(false);
static RUN_HELD: Mutex<Option<(usize, f32)>> = Mutex::new(None);
static SPEEDO_MODE: AtomicUsize = AtomicUsize::new(0);
static SPEEDO_SPEED: AtomicU32 = AtomicU32::new(0x7fc0_0000);
static SPEEDO_RPM: AtomicU32 = AtomicU32::new(0x7fc0_0000);
static SPEEDO_RPM_TOP: AtomicU32 = AtomicU32::new(0x7fc0_0000);
static SPEEDO_GEAR: AtomicI32 = AtomicI32::new(i32::MIN);
static SPEEDO_FP: AtomicBool = AtomicBool::new(false);
static SPEEDO_STYLE: AtomicUsize = AtomicUsize::new(1);
static SPEEDO_COLOUR: AtomicUsize = AtomicUsize::new(0);
static SPEEDO_TEXT_COLOUR: AtomicUsize = AtomicUsize::new(5);
/// Display unit: 0 kilometres per hour, 1 miles per hour.
static SPEEDO_UNITS: AtomicUsize = AtomicUsize::new(0);
/// HUD repaint cadence choice: 0..4 maps to 10, 20, 30, 45 and 60 Hz.
/// Index 2 (30 Hz) is the default.
static SPEEDO_REFRESH: AtomicUsize = AtomicUsize::new(2);
/// A fixed, predictable speed dial: the digits still show the real speed
/// above it, while the needle pins at the end of the scale.
pub(crate) const SPEEDO_FIXED_TOP_KMH: f32 = 300.0;
/// Gear sentinel for a single-ratio drive selector (EVs and simple automatics).
pub(crate) const SPEEDO_GEAR_DRIVE: i32 = 1000;

/// Convert the gearbox's engaged index to the speedometer's display value.
/// Index 0 is reverse and positive indices are already the driver's forward
/// gear numbers; negative selector states are neutral. The index count
/// includes reverse, so a gearbox with at most one positive index is the
/// single-ratio drive selector shown as D.
fn decode_engaged_gear(engaged: i32, count: i32, bike: bool) -> Option<i32> {
    if count <= 0 || count > 16 || engaged >= count {
        return None;
    }
    let decoded = if engaged < 0 {
        Some(-1)
    } else if engaged == 0 {
        Some(0)
    } else if count - 1 <= 1 {
        return Some(SPEEDO_GEAR_DRIVE);
    } else {
        Some(engaged)
    };
    // A bike's gearbox, read off a ride's transitions: at rest it
    // settles at index 0 — the first gear with the clutch open — and
    // index 1 is still that first gear's pull-away; the forward
    // gears then sit one above their car index, the second on 2,
    // the third on 3. The negative never occurs.
    decoded.map(|gear| {
        if !bike {
            return gear;
        }
        if gear <= 0 {
            1
        } else {
            gear + 1
        }
    })
}

/// The speedometer snapshot the HUD draws.
#[derive(Clone, Copy)]
pub(crate) struct Speedo {
    pub mode: usize,
    pub kmh: f32,
    pub top_kmh: f32,
    pub rpm: Option<f32>,
    /// The selected power source's model RPM ceiling.
    pub rpm_top: Option<f32>,
    /// The powertrain's engaged gear: 0 reverse, -1 neutral, 1..N forward,
    /// or [`SPEEDO_GEAR_DRIVE`] for a single-ratio drive selector.
    pub gear: Option<i32>,
    /// 0 digital only, 1 old-school analogue cluster, 2 sport curved bar.
    pub style: usize,
    /// Palette index chosen for the gauge, bars and interface accents.
    pub colour: usize,
    /// Palette index chosen for the digital numbers and text readouts.
    pub text_colour: usize,
    pub units: usize,
}



/// A drift-tyre install being verified. Mod installation is queued by the
/// game and depends on the vehicle's accepted slots, so an immediate read can
/// still answer false; the check is retried briefly instead.
#[derive(Clone)]
struct SavedOutfit {
    model: u64,
    pieces: Vec<metaped::Worn>,
}

static OUTFIT_SAVED: Mutex<Option<SavedOutfit>> = Mutex::new(None);

/// A strip being verified while the game rebuilds the ped over the next
/// seconds. CptnMath's in-game testing showed that a category can return after
/// the first removal; those categories are removed once more, then reported.
struct OutfitStrip {
    ped: [u64; 2],
    requested: Vec<u32>,
    due: u64,
    samples: u32,
    retried: bool,
    /// True once the first clean sample logged the verification: the
    /// watch then keeps re-removing the game's re-dressing without
    /// logging it again as a first success.
    watching: bool,
}

static OUTFIT_STRIP: Mutex<Option<OutfitStrip>> = Mutex::new(None);

/// Whether the current body is meant to be without its outfit: the Toggle
/// outfit button reads it to pick its direction. Set when a strip or a
/// restore is successfully started, whichever happened last.
static OUTFIT_STRIPPED: AtomicBool = AtomicBool::new(false);

/// One piece being put back: `requested` avoids flooding the streaming system
/// with the same asset request on every frame.
struct RestorePiece {
    piece: metaped::Worn,
    requested: bool,
}

/// An exact outfit restore in flight. The loader is asynchronous, so the job
/// is pumped from the game thread rather than blocking the deferred call.
struct OutfitRestore {
    ped: [u64; 2],
    pieces: Vec<RestorePiece>,
    due: u64,
    tries: u32,
}

static OUTFIT_RESTORE: Mutex<Option<OutfitRestore>> = Mutex::new(None);

struct DriftInstall {
    vehicle: [u64; 2],
    item: u64,
    slot: u64,
    due: u64,
    tries: u32,
}

static DRIFT_INSTALL: Mutex<Option<DriftInstall>> = Mutex::new(None);

/// The drift-tyre toggle: while on, the keeper fits the selected tier on
/// the vehicle the player uses and on every new one they take.
static DRIFT_ON: AtomicBool = AtomicBool::new(false);
/// The picked drift tyre tier, 0-based into [`DRIFT_PARTS`].
static DRIFT_TIER: AtomicUsize = AtomicUsize::new(0);
/// The (vehicle, tier) pair the keeper already fitted, nitro-style: a pair
/// is never installed twice — re-entry, a tier change or a toggle cycle
/// clears it first, so a refused vehicle is not flooded either.
static DRIFT_VEH: Mutex<Option<([u64; 2], usize)>> = Mutex::new(None);
/// What each vehicle had in the drift tyres' slot before the first fit
/// (capped: the last few vehicles), for the toggle-off restore. A zero
/// item means the slot was empty — nothing can be reinstalled then.
static DRIFT_ORIGINAL: Mutex<Vec<([u64; 2], u64)>> = Mutex::new(Vec::new());

/// One ESP rectangle in screen space (fractions of the frame), CptnMath's
/// frame and text as the hud thread's snapshot unit: the colour, the
/// distance line and the vehicle's name under it when known.
#[derive(Clone)]
pub struct EspMark {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub colour: [u8; 3],
    pub label: String,
    pub sub: String,
}

/// CptnMath's ESP: the mode (0 off, 1 people, 2 vehicles, 3 both), the
/// step into [`ESP_RANGES_M`], and the hud thread's snapshot.
static ESP_MODE: AtomicUsize = AtomicUsize::new(0);
static ESP_RANGE: AtomicUsize = AtomicUsize::new(1);
pub(crate) static ESP_MARKS: Mutex<Vec<EspMark>> = Mutex::new(Vec::new());
/// The range steps of CptnMath's ESP, metres.
pub(crate) const ESP_RANGES_M: [f32; 4] = [50.0, 100.0, 200.0, 400.0];
/// CptnMath's super strength: the toggle, and the melee target's last
/// health — a drop while it is the same entity is the hit.
static SUPER_STRENGTH: AtomicBool = AtomicBool::new(false);
static STRUCK: Mutex<([u64; 2], u32)> = Mutex::new(([0; 2], 0));
/// CptnMath's vehicle unit controls: the hazard lights and the lights
/// mode (0 as the game has them, then forced on, then forced off), and
/// the autopilot's state.
static AUTOPILOT: AtomicBool = AtomicBool::new(false);
/// CptnMath's body-switching: the player's own ped while borrowed.
static SWAP_ORIGINAL: Mutex<Option<[u64; 2]>> = Mutex::new(None);
/// CptnMath's auto-skip: the toggle, and the frame the player went
/// down (the high bit: the screen has faded since), CptnMath's thirty
/// seconds window.
static FAIL_SKIP: AtomicBool = AtomicBool::new(false);
static FAIL_ARMED: AtomicU64 = AtomicU64::new(0);
const FAIL_WINDOW_FRAMES: u64 = 1800;
const FAIL_FADED: u64 = 1 << 63;
/// CptnMath's riot: the toggle and the peds already turned (at most
/// 200, the oldest forgotten) so they calm down when it goes off.
static RIOT_ON: AtomicBool = AtomicBool::new(false);
static RIOTERS: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());

/// CptnMath's scriptspawn: a ped creation submitted to the title's
/// script tasks, polled across frames until the task reports done —
/// blocking the title's thread would stall the very scheduler that
/// completes it, so the machine sleeps between frames, not within.
struct PedSpawnJob {
    /// Where the spawn is: the submit or the polls, both run inside
    /// the title's script threads — the creation natives find their
    /// caller's script through the thread's TLS, they answer nothing
    /// on the main thread. The answers come back on channels.
    state: SpawnState,
    /// What the ped becomes when it lands: 1 bodyguard, 2 plain person
    /// (CptnMath's spawn — stands still, armed when a cop), 3 enemy.
    kind: u8,
    /// Kept so a successful body switch can persist the exact model.
    model: u64,
    /// True only for the one startup restore; failed attempts may retry.
    restore: bool,
    /// The frame the request was made on; 300 frames is the give-up.
    frame0: u64,
}

/// CptnMath's scriptspawn machine, spread across the script threads:
enum SpawnState {
    /// The creation was posted, the pin's holder and the owning
    /// thread's id come back on the channel.
    Submitting(std::sync::mpsc::Receiver<Result<([u64; 4], u32), String>>),
    /// The task is pinned; a poll at a time is in flight on the
    /// thread that owns it.
    Polling {
        /// The pin's hold on the task: the handle is the first slot.
        holder: [u64; 4],
        /// The script thread the task belongs to.
        thread: u32,
        /// The poll in flight, when one is.
        waiting: Option<std::sync::mpsc::Receiver<PollAnswer>>,
    },
}

/// What a poll of the task answers inside the script thread.
enum PollAnswer {
    /// Status 5: the pin is already released, the error slot and the
    /// entity's two slots are in.
    Done(u64, [u64; 2]),
    /// Not yet, or the task would not read.
    NotYet,
}


/// CptnMath's dress pipeline, the same task machine as the spawns: an
/// outfit request is submitted and polled in the script threads, then
/// applied on the owning thread. One restore at a time is plenty.
struct DressJob {
    state: SpawnState,
    /// The body being dressed.
    ped: [u64; 2],
    /// The outfit id the model's table gave.
    outfit: u32,
    frame0: u64,
}

static DRESS_JOBS: Mutex<Vec<DressJob>> = Mutex::new(Vec::new());

static SPAWN_JOBS: Mutex<Vec<PedSpawnJob>> = Mutex::new(Vec::new());

/// The spooner's creations: the same task machine as the peds', the
/// object task type over it.
struct ObjSpawnJob {
    state: SpawnState,
    frame0: u64,
    spec: ObjSpec,
    /// 0 the editor's, 1 the money gun's cash — the completion list
    /// differs, the machine is the same.
    kind: u8,
}

/// One object to make: model, place, pitch/roll/yaw in radians, how it
/// lands, and whether making it is a step to undo.
#[derive(Clone, Copy)]
struct ObjSpec {
    key: u64,
    pos: [f32; 3],
    rot: [f32; 3],
    frozen: bool,
    collision: bool,
    record: bool,
}

/// One change of the editor's, as the undo takes it back.
enum Undo {
    Placed([u64; 2]),
    Deleted(ObjSpec),
    Moved { obj: [u64; 2], pos: [f32; 3], rot: [f32; 3] },
    Cleared(Vec<ObjSpec>),
}

static UNDO: Mutex<Vec<(Undo, std::time::Instant)>> = Mutex::new(Vec::new());
const UNDO_MAX: usize = 80;

/// Notes a step; a held key's run of moves counts as one.
fn push_undo(step: Undo) {
    let mut list = UNDO.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    if let (Undo::Moved { obj, .. }, Some((Undo::Moved { obj: last, .. }, at))) =
        (&step, list.last_mut())
        && obj == last
        && now.duration_since(*at) < std::time::Duration::from_millis(600)
    {
        *at = now;
        return;
    }
    if list.len() >= UNDO_MAX {
        list.remove(0);
    }
    list.push((step, now));
}

/// A vehicle raindrop in flight: same machine as the objects', the
/// vehicle's own task type and cells.
struct VehSpawnJob {
    state: SpawnState,
    frame0: u64,
    /// 0 the rain's, 1 the vehicle gun's — the gun's keeps the aim the
    /// shot had, the boost flies it that way (Kerosene's launch).
    kind: u8,
    aim: [f32; 3],
    speed: f32,
    /// The model asked for — the broken-list's key when the create
    /// never finishes (Kerosene's lesson: some models never do).
    key: u64,
}
/// Models whose create task never finishes — Kerosene's broken list
/// (their in-game finding, 2026-12-12: some models hang the create
/// every time). A timeout puts the key here; the rain's and the gun's
/// rosters skip them for the rest of the session.
static BROKEN_VEHICLE_MODELS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn vehicle_model_broken(key: u64) -> bool {
    BROKEN_VEHICLE_MODELS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&key)
}

fn mark_vehicle_model_broken(key: u64) {
    let mut list = BROKEN_VEHICLE_MODELS.lock().unwrap_or_else(|e| e.into_inner());
    if !list.contains(&key) {
        list.push(key);
        log(&format!("create: vehicle model {key:#x} never finished — skipped from now on"));
    }
}
static OBJ_SPAWN_JOBS: Mutex<Vec<ObjSpawnJob>> = Mutex::new(Vec::new());
static VEH_SPAWN_JOBS: Mutex<Vec<VehSpawnJob>> = Mutex::new(Vec::new());
/// What the spooner placed and still stands: the entity handles and
/// the frozen flags. The last entry is the one the rows adjust.
static SPOONED_OBJECTS: Mutex<Vec<Placed>> = Mutex::new(Vec::new());

/// One object the spooner placed.
#[derive(Clone, Copy)]
struct Placed {
    obj: [u64; 2],
    frozen: bool,
    collision: bool,
    key: u64,
    /// Pitch, roll, yaw as last set, radians.
    rot: [f32; 3],
}

/// Objects waiting to be made: a scene being loaded, a clear undone.
static LOAD_QUEUE: Mutex<std::collections::VecDeque<ObjSpec>> =
    Mutex::new(std::collections::VecDeque::new());
/// The editor's object held on the aim point, and its height above it.
static GRABBED: Mutex<Option<([u64; 2], f32)>> = Mutex::new(None);
/// The editor's selected object.
static SELECTED: Mutex<Option<[u64; 2]>> = Mutex::new(None);
/// Keys held on the last editor tick, with the next repeat's instant.
static EDITOR_HELD: Mutex<Vec<(u8, std::time::Instant)>> = Mutex::new(Vec::new());
/// The freecam's state before the editor took it (0 off, 1 on).
static FREECAM_BEFORE: AtomicUsize = AtomicUsize::new(0);
/// Whether the editor's side effects are in place.
static EDITOR_ENGAGED: AtomicBool = AtomicBool::new(false);

/// The bodyguards in the world, for the dismissal and the count.
static GUARDS_LIST: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
/// How many guards one press asks for: CptnMath's sizes cycle.
static GUARD_COUNT: AtomicUsize = AtomicUsize::new(0);
const GUARD_SIZES: [usize; 4] = [1, 2, 3, 5];
/// CptnMath's personal vehicle: the claimed car's guid, this session
/// (a guid does not survive the title's reloads — the garage that
/// respawns a copy is the full system, this is the honest core).
static MY_CAR: Mutex<Option<[u64; 2]>> = Mutex::new(None);
/// The ten position slots (CptnMath's multi-slot saves): x, y, z and
/// the heading, written through to the settings file on every save.
static POS_SLOTS: [Mutex<Option<[f32; 4]>>; 10] = [const { Mutex::new(None) }; 10];
/// The slot the save action writes (the menu's picker, 0-9).
static SLOT_INDEX: AtomicUsize = AtomicUsize::new(0);
/// Ten named character models. Slots store one model key, never nearby
/// ped handles or multiple entities from the world.
static PED_SLOTS: [Mutex<Option<u64>>; 10] = [const { Mutex::new(None) }; 10];
static PED_SLOT_INDEX: AtomicUsize = AtomicUsize::new(0);
/// CptnMath's continuous car care toggles.
static CAR_FIX_ON: AtomicBool = AtomicBool::new(false);

/// The top speed row's multiplier as float bits: 1.0 is the game's own
/// cap (the row's Off). Anything above is kept applied on the vehicle
/// being driven — new vehicles included, like the toggle before it.
static TOP_SPEED_MULT: AtomicUsize = AtomicUsize::new(1.0f32.to_bits() as usize);
/// What the keeper last applied, same bits: the return to Off is the
/// one restoration pass, then silence.
static TOP_SPEED_KEPT: AtomicUsize = AtomicUsize::new(1.0f32.to_bits() as usize);

/// The engine power row's multiplier as float bits, same shape: 1.0 is
/// the game's own engine.
static BOOST_MULT: AtomicUsize = AtomicUsize::new(1.0f32.to_bits() as usize);
/// What the keeper last applied, same bits.
static BOOST_KEPT: AtomicUsize = AtomicUsize::new(1.0f32.to_bits() as usize);

/// The engine power row's multipliers, in the menu's order — the
/// labels in tree.rs follow it exactly. The ladder is the title's own
/// cheat scale's: x1 stock to x50.
const BOOST_VALUES: [f32; 8] = [1.0, 1.5, 2.0, 3.0, 5.0, 10.0, 25.0, 50.0];
static CAR_CLEAN_ON: AtomicBool = AtomicBool::new(false);
/// CptnMath's fly: the toggle, the speed (f32 bits, 12 m/s like their
/// Normal), and whether the gravity/ragdoll pin was planted.
static FLY_ON: AtomicBool = AtomicBool::new(false);
static FLY_SPEED: AtomicU64 = AtomicU64::new(12.0f32.to_bits() as u64);
static FLY_PINNED: AtomicBool = AtomicBool::new(false);
/// The Fly row's speeds after Off: CptnMath's Slow, Normal, Fast, Very fast.
const FLY_STEPS: [f32; 4] = [4.0, 12.0, 35.0, 90.0];
/// CptnMath's freecam is no-clip: the player is the flying camera —
/// the title's scripted cameras are not touched, their creation
/// native takes this build down the moment it is called. The toggle,
/// the flight's place and the borrowed body, and the last tick's
/// instant for the frame delta.
static FREECAM_ON: AtomicBool = AtomicBool::new(false);
/// The flight is engaged (the body borrowed) — the work loop's cheap
/// witness for the cleanup: reading the entity out of the state mutex
/// every frame would be the one lock the default state pays for a
/// feature never opened.
static FREECAM_ENGAGED: AtomicBool = AtomicBool::new(false);
/// One tick in the queue at a time: posting every frame otherwise
/// stacks copies of the same move job whenever the script threads are
/// busy — wasted work, and a longer race window at teardown.
static FREECAM_QUEUED: AtomicBool = AtomicBool::new(false);
/// One weapons-anywhere re-assert in the script-thread queue at a time —
/// CptnMath's ARMED runs every tick of theirs, not once a second: the
/// title re-holsters within the frame in restricted areas.
static WPN_ANY_QUEUED: AtomicBool = AtomicBool::new(false);
static FREECAM_AT: Mutex<([f32; 3], Option<[u64; 2]>)> = Mutex::new(([0.0; 3], None));
static FREECAM_LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// The player's place when the flight began: the exit puts them back
/// there, since their body was the camera.
static FREECAM_START: Mutex<[f32; 3]> = Mutex::new([0.0; 3]);
/// CptnMath's story-killable: the toggle and the characters already
/// turned (hashes — turned back when the toggle goes off).
static KILLABLE_ON: AtomicBool = AtomicBool::new(false);
static KILLABLE_LIST: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// The slots as the settings file left them, at startup: `pos1` to
/// `pos10`, "x,y,z,heading" — a bad line leaves its slot empty.
pub(crate) fn restore_pos_slots(saved: &crate::settings::Settings) {
    for i in 0..10 {
        let pos = saved.numbers(&format!("teleport.{}.pos", i + 1));
        if pos.len() == 4 && pos[..3].iter().all(|c| c.is_finite() && c.abs() < 1.0e6) {
            *POS_SLOTS[i].lock().unwrap_or_else(|e| e.into_inner()) =
                Some([pos[0] as f32, pos[1] as f32, pos[2] as f32, pos[3] as f32]);
        }
    }
}

/// One slot written through to the settings file.
fn write_pos_slot(i: usize, at: [f32; 4]) {
    crate::settings::write_through(|doc| {
        doc.set(
            &format!("teleport.{}.pos", i + 1),
            toml::Value::Array(at.iter().map(|v| crate::settings::float(*v as f64)).collect()),
        );
    });
}

/// The character's own body control values, written through to the
/// settings file in one batch: the base is read once per character,
/// and a reload must find it — or the shaped body would be mistaken
/// for the natural one. `bodybase_j_XXXXXXXX` / `bodybase_l_XXXXXXXX`.
/// Every control percent of one character into the settings file in
/// one pass: `bodyctl_<tag>_<key>` for each — nonzero or not, so a
/// slider back at zero takes its key out. `who` is the SHAPE_WHO
/// reading (0 Jason, 1 Lucia).
fn persist_shape_values(who: i64) {
    if !(0..3).contains(&who) {
        return;
    }
    let who = who as usize;
    // The swapped body's shape is only saved while the body worn is
    // the saved swap itself — and only once that swap has been stable
    // a while: testing bodies back to back never reaches the file.
    // The edit is marked, the menu loop's flush writes it.
    let name = match who {
        0 => "jason".to_owned(),
        1 => "lucia".to_owned(),
        _ => {
            NPC_SHAPE_DIRTY.store(shape_now_ms(), Ordering::Relaxed);
            return;
        }
    };
    let st = SHAPE.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = toml::Table::new();
    for (index, c) in bodyshape::CONTROLS.iter().enumerate() {
        let v = st.ctl[who][index];
        if v != 0.0 {
            entries.insert(c.key.to_owned(), crate::settings::float(v as f64));
        }
    }
    drop(st);
    crate::settings::write_through(|doc| {
        doc.replace_table(&format!("bodyshape.{name}.controls"), entries);
    });
}

/// One slot's controls and base read back from its settings tables —
/// the boot's restore for the leads, the swap taking for the third
/// slot. Existing base entries win: a live read is the body's truth.
fn load_shape_tables(saved: &crate::settings::Settings, st: &mut ShapeState, who: usize, name: &str) {
    if let Some(controls) = saved.table(&format!("bodyshape.{name}.controls")) {
        for (index, c) in bodyshape::CONTROLS.iter().enumerate() {
            if let Some(v) = controls
                .get(c.key)
                .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
            {
                st.ctl[who][index] = (v as f32).clamp(-100.0, 150.0);
            }
        }
    }
    if let Some(base) = saved.table(&format!("bodyshape.{name}.base")) {
        for (hex, value) in base {
            let (Ok(id), Some(v)) = (
                u32::from_str_radix(hex, 16),
                value.as_float().or_else(|| value.as_integer().map(|i| i as f64)),
            ) else {
                continue;
            };
            let v = v as f32;
            if v.is_finite() && !st.base[who].contains_key(&id) && st.base[who].len() < 4096 {
                st.base[who].insert(id, v.clamp(bodyshape::CTL_MIN, bodyshape::CTL_MAX));
            }
        }
    }
}

/// The swap body's shape save, written once the same saved swap has
/// been worn long enough: nothing owed, a body let go early, or swaps
/// not saved at all — no write. The menu loop's beat, the pins' own
/// flush beside it.
pub(crate) fn flush_npc_shape() {
    flush_npc_shape_inner(false)
}

/// The shutdown's write: the settle does not apply — the loop is
/// leaving, there is no later settle — the stability rule does.
pub(crate) fn flush_npc_shape_final() {
    flush_npc_shape_inner(true)
}

fn flush_npc_shape_inner(final_write: bool) {
    let dirty = NPC_SHAPE_DIRTY.load(Ordering::Relaxed);
    if dirty == 0 || (!final_write && shape_now_ms().saturating_sub(dirty) < NPC_SHAPE_SETTLE_MS) {
        return;
    }
    let worn = *CURRENT_BODY_KEY.lock().unwrap_or_else(|e| e.into_inner());
    let saved = *BODY_SAVED.lock().unwrap_or_else(|e| e.into_inner());
    let taken = SWAP_TAKEN_MS.load(Ordering::Relaxed);
    let stable = taken != 0 && shape_now_ms().saturating_sub(taken) >= NPC_SHAPE_STABLE_MS;
    let eligible = matches!((worn, saved), (Some(k), Some(sv)) if k == sv)
        && SAVE_BODY_SWAP.load(Ordering::Relaxed)
        && stable;
    if !eligible {
        return;
    }
    let k = worn.unwrap_or(0);
    let st = SHAPE.lock().unwrap_or_else(|e| e.into_inner());
    let mut values = toml::Table::new();
    for (index, c) in bodyshape::CONTROLS.iter().enumerate() {
        let v = st.ctl[2][index];
        if v != 0.0 {
            values.insert(c.key.to_owned(), crate::settings::float(v as f64));
        }
    }
    let mut base = toml::Table::new();
    for (&id, &v) in st.base[2].iter() {
        base.insert(format!("{id:08X}"), crate::settings::float(v as f64));
    }
    drop(st);
    crate::settings::write_through(|doc| {
        doc.replace_table(&format!("bodyshape.npc_{k:x}.controls"), values);
        doc.replace_table(&format!("bodyshape.npc_{k:x}.base"), base);
    });
    NPC_SHAPE_DIRTY.store(0, Ordering::Relaxed);
}

/// The npc shape tables of a body swap being dropped leave the file
/// with it: nothing of a body the player let go comes back later.
fn forget_swap_shape(key: u64) {
    crate::settings::write_through(|doc| {
        doc.remove(&format!("bodyshape.npc_{key:x}.controls"));
        doc.remove(&format!("bodyshape.npc_{key:x}.base"));
    });
}
fn persist_shape_bases(st: &ShapeState) {
    let mut jason = toml::Table::new();
    let mut lucia = toml::Table::new();
    for (who, entries) in [(0usize, &mut jason), (1usize, &mut lucia)] {
        for (&id, &v) in st.base[who].iter() {
            entries.insert(format!("{id:08X}"), crate::settings::float(v as f64));
        }
    }
    crate::settings::write_through(|doc| {
        doc.replace_table("bodyshape.jason.base", jason);
        doc.replace_table("bodyshape.lucia.base", lucia);
    });
}


/// The slots' names, typed by the player (`pos1_name`.. / `ped1_name`..).
static POS_NAMES: [Mutex<String>; 10] = [const { Mutex::new(String::new()) }; 10];
static PED_NAMES: [Mutex<String>; 10] = [const { Mutex::new(String::new()) }; 10];
/// The body last played as (its model key, `player_body`): none is the
/// protagonist's own — cleared by Back to yourself.
static BODY_SAVED: Mutex<Option<u64>> = Mutex::new(None);
/// The start's restore: the first frame it may run on (0: not armed).
static RESTORE_AT: AtomicU64 = AtomicU64::new(0);
static RESTORE_TRIES: AtomicUsize = AtomicUsize::new(0);
/// The pins' restore owes work this boot — the `work_waits` mirror; off
/// once the staged rows are drained (or there were none to stage).
static PINS_DUE: AtomicBool = AtomicBool::new(true);
/// The frame the player's ped was first seen — the settle grace counts
/// from there; 0 while the world is not there yet.
static PINS_PED_AT: AtomicU64 = AtomicU64::new(0);
/// The pin rows left to apply — staged on the first in-game frame.
static PINS_ROWS: Mutex<Option<PinsPending>> = Mutex::new(None);
/// Frames between the ped's first sight and the first pin applied —
/// the loading screens let go and the world settles a breath first.
const PINS_GRACE: u64 = 45;
/// A row whose apply was not ready yet (the weather types still
/// loading, a pool still empty) gets these many rounds at most, this
/// many frames apart — the boot's systems finish loading meanwhile.
const PINS_ROUNDS: u8 = 3;
const PINS_ROUND_GAP: u64 = 90;
/// The locked pins' rows being dripped this cycle.
static PINS_KEEP_ROWS: Mutex<Vec<(String, Value)>> = Mutex::new(Vec::new());
/// The frame the last lock cycle started — the next one is due
/// `PINS_KEEP_EVERY` later.
static PINS_KEEP_LAST: AtomicU64 = AtomicU64::new(0);
/// Frames between the locked pins' cycles — about thirty seconds at
/// sixty updates a second: the game drifts those values slowly, and
/// the background cost stays invisible.
const PINS_KEEP_EVERY: u64 = 1800;
/// Updates between two rows of the boot restore.
const PINS_ROW_GAP: u64 = 45;
/// The ped the presence's reads last saw — a different one re-arms
/// the settle grace (fresh spawns, respawns and body swaps are the
/// frames the title's own functions must not be asked about).
static PRESENCE_PED: AtomicUsize = AtomicUsize::new(0);
/// The frame that ped was first seen on.
static PRESENCE_PED_AT: AtomicU64 = AtomicU64::new(0);
/// Frames a ped must have stood before the presence asks the title's
/// functions about it — five seconds' worth; the spawn's wiring and
/// the boot's pinned-rows restore land inside the window before it.
const PRESENCE_GRACE: u64 = 300;

/// The restore's remaining work: the round in progress, the frame it
/// may go on, the rows left in it, and the failures owed a later round.
struct PinsPending {
    round: u8,
    next_at: u64,
    rows: Vec<(String, Value)>,
    retry: Vec<(String, Value)>,
}

/// A typed name made safe for the settings file: one line, no `=`,
/// at most 24 characters.
fn clean_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control() && *c != '=' && *c != '#')
        .take(24)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// The slot behind a position row or character row. The bool is true for
/// position slots; rename actions resolve to the currently picked slot.
fn slot_of(id: &str) -> Option<(bool, usize)> {
    match id {
        "teleport.slot_rename" | "teleport.slot_save" => {
            return Some((true, SLOT_INDEX.load(Ordering::Relaxed)));
        }
        "people.slot_rename" | "people.slot_save" => {
            return Some((false, PED_SLOT_INDEX.load(Ordering::Relaxed)));
        }
        _ => {}
    }
    let (position, n) = if let Some(n) = id.strip_prefix("teleport.slot") {
        (true, n)
    } else if let Some(n) = id.strip_prefix("people.slot") {
        (false, n)
    } else {
        return None;
    };
    n.parse::<usize>()
        .ok()
        .filter(|n| (1..=10).contains(n))
        .map(|n| (position, n - 1))
}

/// A catalog row id is a full 64-bit model key, accepted only for a bundled
/// ped or animal name.
fn catalog_model_key(id: &str) -> Option<u64> {
    let key = u64::from_str_radix(id.strip_prefix("people.model_")?, 16).ok()?;
    crate::peds::find(key).map(|_| key)
}

/// The spawn catalogue rows' model key (`people.spawnped_<hex>`), if the
/// row is one and the model is in the bundled list.
pub(crate) fn catalog_spawn_key(id: &str) -> Option<u64> {
    let key = u64::from_str_radix(id.strip_prefix("people.spawnped_")?, 16).ok()?;
    crate::peds::find(key).map(|_| key)
}

/// Whether row `id` takes a typed name.
pub(crate) fn renamable(id: &str) -> bool {
    slot_of(id).is_some()
}

/// Row `id`'s slot renamed (an empty name clears it).
pub(crate) fn rename_slot(id: &str, name: &str) -> Result<Option<String>, String> {
    let (position, i) = slot_of(id).ok_or("this row takes no name")?;
    let name = clean_name(name);
    if position {
        *POS_NAMES[i].lock().unwrap_or_else(|e| e.into_inner()) = name.clone();
        let path = format!("teleport.{}.name", i + 1);
        crate::settings::write_through(|doc| {
            if name.is_empty() {
                doc.remove(&path);
            } else {
                doc.set(&path, crate::settings::text(name.as_str()));
            }
        });
    } else {
        *PED_NAMES[i].lock().unwrap_or_else(|e| e.into_inner()) = name.clone();
        let path = format!("peds.{}.name", i + 1);
        crate::settings::write_through(|doc| {
            if name.is_empty() {
                doc.remove(&path);
            } else {
                doc.set(&path, crate::settings::text(name.as_str()));
            }
        });
    }
    Ok(Some(if name.is_empty() {
        format!("Slot {} name cleared.", i + 1)
    } else {
        format!("Slot {} is \"{name}\".", i + 1)
    }))
}

/// What a row shows after its label: a position slot's name, saved or
/// empty; Back to yourself, the body you are kept in across restarts.
pub(crate) fn slot_suffix(id: &str) -> Option<String> {
    // The save/rename rows carry the last-touched index for the entry
    // machinery, but they are not slots themselves — no suffix on them.
    if matches!(
        id,
        "teleport.slot_rename" | "teleport.slot_save" | "people.slot_rename" | "people.slot_save"
    ) {
        return None;
    }
    if id == "people.back_to_me" {
        // The saved body's key is the title's business, not the user's —
        // no hex on the row.
        return BODY_SAVED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map(|_| "  \u{2014} body saved".to_string());
    }
    let (position, i) = slot_of(id)?;
    if position {
        let at = *POS_SLOTS[i].lock().unwrap_or_else(|e| e.into_inner());
        let name = POS_NAMES[i]
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        Some(match at {
            None => "  \u{2014} empty".into(),
            Some(_) if !name.is_empty() => format!("  \u{2014} {name}"),
            Some(a) => format!("  \u{2014} saved ({:.0}, {:.0})", a[0], a[1]),
        })
    } else {
        let model = *PED_SLOTS[i].lock().unwrap_or_else(|e| e.into_inner());
        let name = PED_NAMES[i]
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        Some(match (model, name.is_empty()) {
            (None, _) => "  \u{2014} empty".into(),
            (Some(_), false) => format!("  \u{2014} {name}"),
            (Some(key), true) => format!("  \u{2014} saved {key:#x}"),
        })
    }
}

/// The small saves the settings file keeps beyond the toggles: the car
/// care, the fly speed, the guard count, the saved body.
pub(crate) fn extra_saves(s: &mut crate::settings::Settings) {
    use crate::settings::{boolean, float, integer, text};
    if let Some(k) = *BODY_SAVED.lock().unwrap_or_else(|e| e.into_inner()) {
        s.set("body.saved", text(format!("{k:x}")));
    } else {
        s.remove("body.saved");
    }
    // The flags the user keeps across sessions: weapons anywhere,
    // infinite ammo, first person, no vignette — and the clock sync
    // and clear-area radius below.
    let flags = FLAGS_ON.lock().unwrap_or_else(|e| e.into_inner());
    for (path, id) in [
        ("kept.weapons_anywhere", "weapons.anywhere"),
        ("kept.infinite_ammo", "weapons.infinite_ammo"),
        ("kept.first_person", "player.first_person"),
        ("kept.no_vignette", "display.no_vignette"),
    ] {
        s.set(path, boolean(flags.contains(id)));
    }
    drop(flags);
    s.set("kept.clock_sync", boolean(CLOCK_SYNC.load(Ordering::Relaxed)));
    s.set("body.save_swap", boolean(SAVE_BODY_SWAP.load(Ordering::Relaxed)));
    s.set(
        "kept.clear_radius",
        float(f32::from_bits(CLEAR_RADIUS.load(Ordering::Relaxed) as u32) as f64),
    );
    for (i, slot) in PED_SLOTS.iter().enumerate() {
        let path = format!("peds.{}.model", i + 1);
        match *slot.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(model) => s.set(&path, text(format!("{model:x}"))),
            None => s.remove(&path),
        }
    }
    // The body shape rides the file on its own write-throughs — every
    // slider move persists there directly, nothing to repeat here.
    // The wave-one knobs: restored at the boot, everything but the
    // pause — a game that loads frozen would look broken.
    s.set("kept.spawn_inside", boolean(SPAWN_INSIDE.load(Ordering::Relaxed)));
    s.set("kept.jump_height", float(f32::from_bits(SUPERJUMP_HEIGHT.load(Ordering::Relaxed) as u32) as f64));
    s.set("kept.menu_slowmo", integer(MENU_SLOWMO_MODE.load(Ordering::Relaxed) as i64));
    // Session-only, by the owner's rule (2026-12-15): never written,
    // never restored — pinned or not. The file is actively cleaned of
    // them, so an older session's save stops applying too.
    for key in [
        "kept.one_hit",
        "kept.super_jump",
        "kept.brake_power",
        "kept.weather_keep",
        "kept.weather_wind",
        "kept.traffic_density",
        "kept.ped_density",
        "kept.world_gravity",
        "kept.sea_level",
        "kept.sbx_gun",
    ] {
        s.remove(key);
    }
    s.set("kept.lock_cash", integer(LOCK_CASH.load(Ordering::Relaxed)));
    s.set("kept.lock_bank", integer(LOCK_BANK.load(Ordering::Relaxed)));
}


/// The kept switches the last session died right after stay off.
pub(crate) fn drop_quarantined() {
    let quarantined = crate::crashguard::quarantined;
    FLAGS_ON
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|id| !quarantined(id));
    if quarantined("sbx.gun") {
        SBX_GUN.store(0, Ordering::Relaxed);
    }
    if quarantined("player.super_jump") {
        SUPERJUMP_ON.store(false, Ordering::Relaxed);
    }
    if quarantined("world.gravity") {
        WORLD_GRAVITY.store(0, Ordering::Relaxed);
    }
    if quarantined("world.sea_level") {
        SEA_LEVEL.store(0, Ordering::Relaxed);
    }
}

/// The small saves as the settings file left them, at startup.
pub(crate) fn restore_extras(saved: &crate::settings::Settings) {
    // The switched body restores as it always did — a saved model comes
    // back on its own. The saving default stays on: only an explicit
    // false turns it off.
    SAVE_BODY_SWAP.store(
        saved.get("body.save_swap").map_or(true, |_| saved.boolean("body.save_swap")),
        Ordering::Relaxed,
    );
    let body = saved
        .text("body.saved")
        .and_then(|v| u64::from_str_radix(v, 16).ok())
        .filter(|&k| k != 0 && !is_protagonist_model(k))
        .filter(|_| SAVE_BODY_SWAP.load(Ordering::Relaxed));
    *BODY_SAVED.lock().unwrap_or_else(|e| e.into_inner()) = body;
    RESTORE_TRIES.store(0, Ordering::Relaxed);
    RESTORE_AT.store(if body.is_some() { 0 } else { u64::MAX }, Ordering::Relaxed);
    {
        let mut flags = FLAGS_ON.lock().unwrap_or_else(|e| e.into_inner());
        for (path, id) in [
            ("kept.weapons_anywhere", "weapons.anywhere"),
            ("kept.infinite_ammo", "weapons.infinite_ammo"),
            ("kept.first_person", "player.first_person"),
            ("kept.no_vignette", "display.no_vignette"),
        ] {
            if saved.boolean(path) {
                flags.insert(id);
            }
        }
        CLOCK_SYNC.store(saved.boolean("kept.clock_sync"), Ordering::Relaxed);
        // The wave-one knobs. Spawn inside defaults on when the file
        // never said; the pause is not restored — a game loading frozen
        // would look broken.
        SPAWN_INSIDE.store(
            saved.get("kept.spawn_inside").is_none_or(|_| saved.boolean("kept.spawn_inside")),
            Ordering::Relaxed,
        );
        MENU_SLOWMO_MODE.store(
            saved.integer("kept.menu_slowmo").unwrap_or(0).clamp(0, 3) as usize,
            Ordering::Relaxed,
        );
        LOCK_CASH.store(saved.integer("kept.lock_cash").unwrap_or(-1), Ordering::Relaxed);
        LOCK_BANK.store(saved.integer("kept.lock_bank").unwrap_or(-1), Ordering::Relaxed);
        if let Some(h) = saved.number("kept.jump_height") {
            SUPERJUMP_HEIGHT.store((h as f32).clamp(2.0, 50.0).to_bits() as u64, Ordering::Relaxed);
        }
        if let Some(r) = saved
            .number("kept.clear_radius")
            .map(|v| v as f32)
            .filter(|r| r.is_finite() && *r > 0.0)
        {
            CLEAR_RADIUS.store(r.clamp(5.0, 120.0).to_bits() as u64, Ordering::Relaxed);
        }
    }
    for i in 0..10 {
        if let Some(n) = saved.text(&format!("teleport.{}.name", i + 1)) {
            *POS_NAMES[i].lock().unwrap_or_else(|e| e.into_inner()) = clean_name(n);
        }
        if let Some(n) = saved.text(&format!("peds.{}.name", i + 1)) {
            *PED_NAMES[i].lock().unwrap_or_else(|e| e.into_inner()) = clean_name(n);
        }
        let model = saved
            .text(&format!("peds.{}.model", i + 1))
            .and_then(|v| u64::from_str_radix(v, 16).ok())
            .filter(|&key| key != 0);
        *PED_SLOTS[i].lock().unwrap_or_else(|e| e.into_inner()) = model;
    }
    // The body shape: the percents clamped to the rows' ranges, the
    // base values clamped to a control's own — a hand-edited file can
    // never push a control past what the game itself would write.
    {
        let mut st = SHAPE.lock().unwrap_or_else(|e| e.into_inner());
        // The leads' shapes restore at boot; the swap body's waits for
        // the swap itself — taken late or never (a player busy in a
        // vehicle keeps the restore pending), its shape is nothing
        // without the body.
        for (who, name) in [(0usize, "jason"), (1usize, "lucia")] {
            load_shape_tables(saved, &mut st, who, name);
        }
    }
}

/// The body taken: kept as the saved one (the settings file too).
/// The model key of the body currently worn (set by `save_body` before
/// its protagonist filter): how the swap knows a departed Lucia/Jason
/// body is a catalogue clone that must vanish, not the player's own.
static CURRENT_BODY_KEY: Mutex<Option<u64>> = Mutex::new(None);

fn save_body(model: Option<u64>) {
    // The body actually worn, protagonists included: the swap needs it
    // to know whether the body being left is a throwaway clone.
    *CURRENT_BODY_KEY.lock().unwrap_or_else(|e| e.into_inner()) = model;
    // Jason and Lucia are the title's own leads: being them is not a
    // swap, so nothing about it ever reaches the save.
    let model = model.filter(|&k| !is_protagonist_model(k));
    // The swap being dropped takes its body shape save with it.
    if model.is_none() {
        let before = BODY_SAVED.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(old) = before {
            forget_swap_shape(old);
        }
    }
    *BODY_SAVED.lock().unwrap_or_else(|e| e.into_inner()) = model;
    SWAP_TAKEN_MS.store(
        if model.is_some() { shape_now_ms() } else { 0 },
        Ordering::Relaxed,
    );
    // The previous body's unwritten edits die with it — never stable
    // long enough was the rule.
    NPC_SHAPE_DIRTY.store(0, Ordering::Relaxed);
    // The body taken brings its shape: the third slot becomes this
    // model's — values saved for it before, zeros for a body never
    // shaped. Only now is the shape anything: loaded when the swap
    // applies, never for a swap stuck pending.
    if let Some(k) = model {
        let name = format!("npc_{k:x}");
        let mut st = SHAPE.lock().unwrap_or_else(|e| e.into_inner());
        st.ctl[2] = [0.0; 36];
        // Another body's natural values are not this one's: the base
        // starts over too — the model's own saved entries, then the
        // live read fills the rest.
        st.base[2].clear();
        let saved = crate::settings::Settings::load();
        load_shape_tables(&saved, &mut st, 2, &name);
    }
    RESTORE_AT.store(u64::MAX, Ordering::Relaxed);
    if SAVE_BODY_SWAP.load(Ordering::Relaxed) || model.is_none() {
        crate::settings::write_through(|doc| {
            match model {
                Some(k) => doc.set("body.saved", crate::settings::text(format!("{k:x}"))),
                None => doc.remove("body.saved"),
            }
        });
    }
}

/// A failed startup body restore is retried a few times, then stops so
/// a broken game hook cannot keep queuing work indefinitely.
fn retry_saved_body(frame: u64) {
    let tries = RESTORE_TRIES.fetch_add(1, Ordering::Relaxed) + 1;
    if tries <= 3 {
        RESTORE_AT.store(frame + 120, Ordering::Relaxed);
    } else {
        RESTORE_AT.store(u64::MAX, Ordering::Relaxed);
        log(
            "restore body: stopped after three failed attempts; the saved model remains available in settings",
        );
    }
}

/// A ped's title model key. The entity's model pointer and the key are
/// read only from a known live entity; callers still validate the key
/// through the title before using it for a spawn.
fn ped_model_key(entity: usize) -> Option<u64> {
    let model = mem::read_u64(entity.checked_add(0x20)?)? as usize;
    if model <= 0x10000 {
        return None;
    }
    mem::read_u64(model.checked_add(0x60)?).filter(|&key| key != 0)
}

/// The played body's display name for the rich presence: the
/// the catalogue's proper names first, then the cleaned kit name —
/// unless it still carries digits, in which case it is a placeholder
/// ("Story000"), not a name, and the line does without. None when the
/// model is outside every list.
fn presence_who(key: u64) -> Option<String> {
    let model = crate::peds::find(key)?;
    if let Some(proper) = crate::peds::npc_display_name(model.name) {
        return Some(proper.to_string());
    }
    let label = crate::peds::npc_label(model.name, false);
    if label.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(label)
}

/// The CE table's `w_slowmo_scale`: the rate Slow motion runs at
/// (0.3 there; the table clamps its float 0.05..1.0).
static SLOWMO_SCALE: AtomicU64 = AtomicU64::new(0.3f32.to_bits() as u64);
/// The clear area's radius in metres (5-120, the CE table's range,
/// default 60 as `w_clear_radius`).
static CLEAR_RADIUS: AtomicU64 = AtomicU64::new(60.0f32.to_bits() as u64);
/// The criminal status mode last picked on the menu (0 natural,
/// 1-4 Psycho..Professional): the choice's shown value — the game's
/// own state is read by "Current criminal status".
static CRIM_STATUS: AtomicUsize = AtomicUsize::new(0);
/// Noclip as last asked, its speed in m/s (the f32's bits), and the last
/// update it moved on (milliseconds, for the frame delta).
static NOCLIP: AtomicBool = AtomicBool::new(false);

/// Whether noclip is on: the HUD thread reads it to keep the
/// navigation hints up while the menu is closed.
pub(crate) fn noclip_on() -> bool {
    NOCLIP.load(Ordering::Relaxed)
}

/// CptnMath's gauge: the speedometer snapshot while its mode is on, the
/// speed is real and the camera is not first person (the dashboard shows
/// it there).
pub(crate) fn speedo() -> Option<Speedo> {
    let mode = SPEEDO_MODE.load(Ordering::Relaxed);
    let s = f32::from_bits(SPEEDO_SPEED.load(Ordering::Relaxed));
    if mode == 0 || !s.is_finite() || SPEEDO_FP.load(Ordering::Relaxed) {
        return None;
    }
    let rpm = f32::from_bits(SPEEDO_RPM.load(Ordering::Relaxed));
    let rpm_top = f32::from_bits(SPEEDO_RPM_TOP.load(Ordering::Relaxed));
    let gear = SPEEDO_GEAR.load(Ordering::Relaxed);
    let has_rpm = mode == 2 && rpm.is_finite() && rpm >= 0.0;
    Some(Speedo {
        mode,
        kmh: s * 3.6,
        top_kmh: SPEEDO_FIXED_TOP_KMH,
        rpm: has_rpm.then_some(rpm),
        rpm_top: (has_rpm && rpm_top.is_finite() && rpm_top > 0.0).then_some(rpm_top),
        gear: (mode == 2 && gear != i32::MIN).then_some(gear),
        style: SPEEDO_STYLE.load(Ordering::Relaxed).min(2),
        colour: SPEEDO_COLOUR.load(Ordering::Relaxed).min(7),
        text_colour: SPEEDO_TEXT_COLOUR.load(Ordering::Relaxed).min(7),
        units: SPEEDO_UNITS.load(Ordering::Relaxed).min(1),
    })
}

/// The speedometer's mode, for the settings file: 0 none, 1 basic,
/// 2 complex.
pub(crate) fn speedo_mode() -> usize {
    SPEEDO_MODE.load(Ordering::Relaxed)
}

/// The speedometer as the settings file or menu left it, before the
/// work loop picks it up at its next update.
pub(crate) fn set_speedo_mode(mode: usize) {
    let mode = mode.min(2);
    SPEEDO_MODE.store(mode, Ordering::Relaxed);
    if mode == 0 {
        SPEEDO_SPEED.store(f32::NAN.to_bits(), Ordering::Relaxed);
        SPEEDO_RPM.store(f32::NAN.to_bits(), Ordering::Relaxed);
        SPEEDO_RPM_TOP.store(f32::NAN.to_bits(), Ordering::Relaxed);
        SPEEDO_GEAR.store(i32::MIN, Ordering::Relaxed);
    }
}

/// The speedometer display style (0 digital only, 1 old school, 2 sport).
pub(crate) fn speedo_style() -> usize {
    SPEEDO_STYLE.load(Ordering::Relaxed).min(2)
}

/// Set the speedometer display style.
pub(crate) fn set_speedo_style(style: usize) {
    SPEEDO_STYLE.store(style.min(2), Ordering::Relaxed);
}

/// The speedometer interface colour palette index.
pub(crate) fn speedo_colour() -> usize {
    SPEEDO_COLOUR.load(Ordering::Relaxed).min(7)
}

/// Set the speedometer interface colour palette index.
pub(crate) fn set_speedo_colour(colour: usize) {
    SPEEDO_COLOUR.store(colour.min(7), Ordering::Relaxed);
}

/// The speedometer text colour palette index.
pub(crate) fn speedo_text_colour() -> usize {
    SPEEDO_TEXT_COLOUR.load(Ordering::Relaxed).min(7)
}

/// Set the speedometer text colour palette index.
pub(crate) fn set_speedo_text_colour(colour: usize) {
    SPEEDO_TEXT_COLOUR.store(colour.min(7), Ordering::Relaxed);
}

pub(crate) fn speedo_units() -> usize {
    SPEEDO_UNITS.load(Ordering::Relaxed).min(1)
}

pub(crate) fn set_speedo_units(units: usize) {
    SPEEDO_UNITS.store(units.min(1), Ordering::Relaxed);
}

/// The speedometer HUD repaint cadence choice (0 10 Hz through 4 60 Hz).
pub(crate) fn speedo_refresh() -> usize {
    SPEEDO_REFRESH.load(Ordering::Relaxed).min(4)
}

/// Set the speedometer HUD repaint cadence choice.
pub(crate) fn set_speedo_refresh(index: usize) {
    SPEEDO_REFRESH.store(index.min(4), Ordering::Relaxed);
}


/// The ESP's mode and range step, for the settings file.
pub(crate) fn esp_state() -> (usize, usize) {
    (
        ESP_MODE.load(Ordering::Relaxed),
        ESP_RANGE.load(Ordering::Relaxed),
    )
}

/// The ESP as the settings file or the menu left it; off clears the
/// hud thread's snapshot at once.
pub(crate) fn set_esp(mode: usize, range: usize) {
    ESP_RANGE.store(range % ESP_RANGES_M.len(), Ordering::Relaxed);
    ESP_MODE.store(mode % 4, Ordering::Relaxed);
    if mode % 4 == 0 {
        ESP_MARKS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// The kept CptnMath toggles' states, for the settings file: the
/// benign ones persist across sessions (riot and the autopilot do
/// not — chaos and a driving car are no way to start a game).
pub(crate) fn kept_toggles() -> [bool; 6] {
    [
        FAST_RUN.load(Ordering::Relaxed),
        SUPER_STRENGTH.load(Ordering::Relaxed),
        FAIL_SKIP.load(Ordering::Relaxed),
        SKIP_CUTSCENES.load(Ordering::Relaxed),
        HIDE_HUD.load(Ordering::Relaxed),
        NO_BARS.load(Ordering::Relaxed),
    ]
}

/// The kept toggles as the settings file left them, before the menu
/// first asks (the work loop picks them up at its next update).
pub(crate) fn set_kept_toggles(on: [bool; 6]) {
    FAST_RUN.store(on[0], Ordering::Relaxed);
    SUPER_STRENGTH.store(on[1], Ordering::Relaxed);
    FAIL_SKIP.store(on[2], Ordering::Relaxed);
    SKIP_CUTSCENES.store(on[3], Ordering::Relaxed);
    HIDE_HUD.store(on[4], Ordering::Relaxed);
    NO_BARS.store(on[5], Ordering::Relaxed);
}

/// The hud thread's copy of the ESP snapshot.
pub(crate) fn esp_marks() -> Vec<EspMark> {
    ESP_MARKS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// CptnMath's script block scan: the thread-local slots hold the
/// script runtime's block — the one whose context chain lands in the
/// title's image. Cached: the block does not move within a session.
/// CptnMath's script program: the context's vtable entry 4 answers it.
fn script_program(block: usize) -> Option<usize> {
    let ctx = mem::read_u64(block + 0x1478).filter(|&c| c != 0)? as usize;
    let vt = mem::read_u64(ctx)? as usize;
    let f = mem::read_u64(vt + 0x20)? as usize;
    // Kerosene's gate before anything is called: the vtable entry must
    // point inside the title's image — a block that is not the script's
    // own fails here instead of jumping into nowhere.
    let base = super::module_base()?;
    let end = mem::read_u32(base + 0x3C)
        .and_then(|pe| mem::read_u32(base + pe as usize + 0x50))
        .map_or(base + 0x1000_0000, |size| base + size as usize);
    if f < base || f >= end {
        return None;
    }
    // The title's own accessor, read from the context's vtable, called
    // with the context — inside the vehguard: a block half-torn by the
    // title's own threading answers nothing instead of faulting.
    let p = unsafe { super::vehguard::guarded4(f, ctx as u64, 0, 0, 0) } as usize;
    (p != 0).then_some(p)
}

/// CptnMath's task token: the program's type ranges, each module's
/// records 136 bytes wide, the type hash at +0x10 — the token is the
/// registration's own index.
fn task_token(prog: usize, hash: u64) -> Option<u32> {
    let tab = mem::read_u64(prog + 0x148)? as usize;
    let count = mem::read_u32(prog + 0x144)?.min(64);
    for i in 0..count as usize {
        let (Some(m), Some(first), Some(end)) = (
            mem::read_u64(tab + i * 24).map(|v| v as usize),
            mem::read_u32(tab + i * 24 + 16),
            mem::read_u32(tab + i * 24 + 20),
        ) else {
            continue;
        };
        let Some(recs) = mem::read_u64(m + 0x30).map(|v| v as usize) else {
            continue;
        };
        for k in first..end {
            let rec = recs + (k - first) as usize * 136;
            if mem::read_u64(rec + 0x10) == Some(hash) {
                return Some(k);
            }
        }
    }
    None
}

/// CptnMath's type record: the same walk as the token's, but the
/// record's own address — the script events need it, not the token.
pub(super) fn type_record(prog: usize, hash: u64) -> Option<usize> {
    let tab = mem::read_u64(prog + 0x148)? as usize;
    let count = mem::read_u32(prog + 0x144)?.min(64);
    for i in 0..count as usize {
        let (Some(m), Some(first), Some(end)) = (
            mem::read_u64(tab + i * 24).map(|v| v as usize),
            mem::read_u32(tab + i * 24 + 16),
            mem::read_u32(tab + i * 24 + 20),
        ) else {
            continue;
        };
        let Some(recs) = mem::read_u64(m + 0x30).map(|v| v as usize) else {
            continue;
        };
        for k in first..end {
            let rec = recs + (k - first) as usize * 136;
            if mem::read_u64(rec + 0x10) == Some(hash) {
                return Some(rec);
            }
        }
    }
    None
}

/// CptnMath's handle resolution: the object table behind the script
/// context, the handle's high bits picked off.
fn resolve_task(block: usize, handle: u32) -> Option<usize> {
    let ctx = mem::read_u64(block + 0x1470).filter(|&c| c != 0)? as usize;
    let slots = mem::read_u64(ctx + 0x1610)? as usize;
    let stride = mem::read_u32(ctx + 0x161c)? as usize;
    if slots == 0 || stride == 0 {
        return None;
    }
    let at = mem::read_u64(slots + usize::try_from((handle >> 4) & 0xff_ffff).ok()? * stride)
        .unwrap_or(0);
    let at = (at & 0x00ff_ffff_ffff_ffff) as usize;
    (at != 0).then_some(at)
}

/// CptnMath's vector math, free-standing for the scan's closures.
fn f3(b: &[u8], at: usize) -> [f32; 3] {
    let f = |i: usize| f32::from_le_bytes(b[at + 4 * i..at + 4 * i + 4].try_into().unwrap());
    [f(0), f(1), f(2)]
}

/// The packed position of CptnMath's layouts: three floats plus the
/// x/y cell offsets of 32 m (the entity position's encoding).
fn unpack_pos(b: &[u8], at: usize) -> [f32; 3] {
    let [x, y, z] = f3(b, at);
    let c =
        |i: usize| f32::from(i16::from_le_bytes([b[at + 12 + 2 * i], b[at + 13 + 2 * i]])) * 32.0;
    [x + c(0), y + c(1), z]
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// The creation machines' guard: a position must be finite and inside
/// the world's own bounds. A NaN or an out-of-range coordinate in a
/// create task is what took the game down on the spooner's first
/// props — the camera's line can answer garbage while the rotation
/// units are still unlearned, and a create must never forward it.
fn valid_pos(p: [f32; 3]) -> bool {
    p.iter().all(|v| v.is_finite())
        && p[0].abs() < 30000.0
        && p[1].abs() < 30000.0
        && p[2].abs() < 5000.0
}

/// Kerosene's rotation-units state: 0 unknown (degrees assumed, GTA's
/// historic units), 1 degrees, 2 radians — settled by the camera's own
/// evidence, never guessed (their learnRotationUnits).
static ROT_UNITS: AtomicUsize = AtomicUsize::new(0);
static ROT_DEG_VOTES: AtomicUsize = AtomicUsize::new(0);
static ROT_RAD_VOTES: AtomicUsize = AtomicUsize::new(0);

/// Kerosene's exact dirFrom: the forward a camera rotation means,
/// degrees or radians as asked. Their sign convention is the one
/// proven on this build — mirrored x against GTA V's own notes.
fn dir_from(rot: [f32; 3], degrees: bool) -> [f32; 3] {
    let k = if degrees { std::f32::consts::PI / 180.0 } else { 1.0 };
    let (px, yz) = (rot[0] * k, rot[2] * k);
    [-yz.sin() * px.cos(), yz.cos() * px.cos(), px.sin()]
}

/// The forward of a camera rotation in the units the title really
/// uses — the learned ones, degrees while unknown.
fn rot_to_dir(rot: [f32; 3]) -> [f32; 3] {
    // This build's rotations are radians: degrees only once learned.
    dir_from(rot, ROT_UNITS.load(Ordering::Relaxed) == 1)
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
static NOCLIP_SPEED: AtomicU64 = AtomicU64::new(10.0f32.to_bits() as u64);
static NOCLIP_AT: AtomicU64 = AtomicU64::new(0);
/// The pad cache for noclip's sticks: an empty slot is not re-asked
/// every frame.
static NOCLIP_PAD: std::sync::OnceLock<Mutex<crate::poll::Pads>> = std::sync::OnceLock::new();
/// The entity noclip last froze: the target switches between the ped
/// and its vehicle — without restoring the old one it stays frozen
/// mid-air (or the ped keeps its gravity) forever.
static NOCLIP_TARGET: Mutex<Option<[u64; 2]>> = Mutex::new(None);
/// The fly spot noclip owns: a physics contact can still shove a
/// frozen ped, and the game falls back to gravity the moment nothing
/// drives the position — so the spot is kept here and re-asserted
/// every frame, idle included, instead of drifting.
static NOCLIP_POS: Mutex<Option<[f32; 3]>> = Mutex::new(None);
/// The menu numbers' shown values (CptnTrainer): the cash total granted
/// the eight attribute ranks last asked for (-1: never set, shown 0).
static GM_RELATIONSHIP: AtomicI64 = AtomicI64::new(-1);
static GM_ATTRS: [AtomicI64; 8] = [const { AtomicI64::new(-1) }; 8];
/// The money the title last reported for the player (-1: not read yet),
/// and whether the menu wants it read at the next update.
static MONEY: AtomicI64 = AtomicI64::new(-1);
static MONEY_SAMPLE: AtomicBool = AtomicBool::new(false);
/// The bank balance the title's stat engine last reported (-1: not
/// read yet) — shown by `player.bank` until the memory-scan wallet
/// has an answer of its own.
static BANK: AtomicI64 = AtomicI64::new(-1);
/// Whether the menu wants the bank read from the stat engine at the
/// next update (set when `player.bank`'s value is asked for).
static BANK_SAMPLE: AtomicBool = AtomicBool::new(false);
/// The cash on hand the title's stat engine last reported (-1: not
/// read yet) — shown by `player.cash` like the bank's.
static CASH_BAL: AtomicI64 = AtomicI64::new(-1);
/// Whether the menu wants the cash read from the stat engine at the
/// next update (set when `player.cash`'s value is asked for).
static CASH_SAMPLE: AtomicBool = AtomicBool::new(false);

/// The played body shaped per character: the fat and muscle percents
/// the menu rows hold, the character's own control values read before
/// anything was written (the base), what the keeper wrote, and the
/// anti-fight discipline — a control the game keeps resetting is
/// yielded to it, or the body twitches (CptnMath's discipline).
/// Slots 0 and 1 are Jason and Lucia; slot 2 is whatever other body is
/// played — shaped live like the leads, saved only while it is the
/// saved body swap.
struct ShapeState {
    /// Each control's own percent per character, by index in
    /// `bodyshape::CONTROLS` — the rows' values; the two macros only
    /// ever read or write them as a group, they are nothing themselves.
    ctl: [[f32; 36]; 3],
    base: [std::collections::BTreeMap<u32, f32>; 3],
    written: std::collections::BTreeMap<u32, f32>,
    fights: std::collections::BTreeMap<u32, (u32, std::time::Instant)>,
    letgo: std::collections::BTreeSet<u32>,
    ped: usize,
    ped_who: i32,
    base_read: bool,
    /// The update the current body was first seen on — the swap that
    /// brings a body is heavy already, its shape waits for it to settle.
    took_at: u64,
}

impl Default for ShapeState {
    fn default() -> Self {
        Self {
            ctl: [[0.0; 36]; 3],
            base: [
                std::collections::BTreeMap::new(),
                std::collections::BTreeMap::new(),
                std::collections::BTreeMap::new(),
            ],
            written: std::collections::BTreeMap::new(),
            fights: std::collections::BTreeMap::new(),
            letgo: std::collections::BTreeSet::new(),
            ped: 0,
            ped_who: -1,
            base_read: false,
            took_at: 0,
        }
    }
}

impl ShapeState {
    /// Anything to hold or restore for either character.
    fn active(&self) -> bool {
        self.ctl.iter().flatten().any(|&v| v != 0.0) || !self.written.is_empty()
    }

    /// The macro row's shown value: the average of its kind's controls,
    /// CptnMath's `avgOf`.
    fn average(&self, who: usize, kind: u8) -> f32 {
        let mut sum = 0.0;
        let mut n = 0;
        for (i, c) in bodyshape::CONTROLS.iter().enumerate() {
            if c.kind == kind {
                sum += self.ctl[who][i];
                n += 1;
            }
        }
        if n == 0 { 0.0 } else { sum / n as f32 }
    }

    /// The macro row's write: every control of its kind takes the
    /// value, CptnMath's `setAll`.
    fn set_all(&mut self, who: usize, kind: u8, v: f32) {
        for (i, c) in bodyshape::CONTROLS.iter().enumerate() {
            if c.kind == kind {
                self.ctl[who][i] = v;
            }
        }
    }
}

static SHAPE: Mutex<ShapeState> = Mutex::new(ShapeState {
    ctl: [[0.0; 36]; 3],
    base: [
        std::collections::BTreeMap::new(),
        std::collections::BTreeMap::new(),
        std::collections::BTreeMap::new(),
    ],
    written: std::collections::BTreeMap::new(),
    fights: std::collections::BTreeMap::new(),
    letgo: std::collections::BTreeSet::new(),
    ped: 0,
    ped_who: -1,
    base_read: false,
    took_at: 0,
});
/// The character the played body is (0 Jason, 1 Lucia, 2 anything
/// else), refreshed by the keeper — the menu rows read it.
static SHAPE_WHO: AtomicI64 = AtomicI64::new(-1);
/// The updates a freshly taken swapped body is left alone before its
/// shape is written: the swap itself — the model streaming, the body
/// switch, the settling — is the heavy moment; the shape's writes do
/// not pile on it. (~1.5 s at the title's pace.)
const SWAP_SHAPE_DELAY: u64 = 90;
/// The swap taken, unix-ms — the stability clock the shape save
/// answers to.
static SWAP_TAKEN_MS: AtomicU64 = AtomicU64::new(0);
/// The swap body's shape edited but not yet written, unix-ms of the
/// first waiting edit (0: nothing owed) — the pins' debounce pattern.
static NPC_SHAPE_DIRTY: AtomicU64 = AtomicU64::new(0);
/// How long the same saved swap must be worn before its shape save is
/// written: testing bodies back to back never reaches the file.
const NPC_SHAPE_STABLE_MS: u64 = 5 * 60 * 1000;
/// The editing settle before the write, the pins' own debounce: a held
/// slider streams edits, only the end of the gesture writes.
const NPC_SHAPE_SETTLE_MS: u64 = 300;

/// The shape tick's engagement gate. The tick's deeper half — the
/// title's own resolve/lookup routines called directly — is the same
/// crash class the vehicle spawn died to: those routines assume the
/// entity system finished forming, and during the world's first
/// seconds it has not. Nothing about that is knowable ahead of time —
/// but the persistent-character chain answering the same character
/// without a break is the system's own proof that the story entities
/// stand. So the deep half waits for the identity to hold still a
/// moment (wall-clock, a proof of stability — never a guess at how
/// long loading takes), and the gate re-arms whenever the played ped
/// itself changes.
static SHAPE_ID_SINCE: Mutex<Option<((u64, u64, i64), std::time::Instant, bool)>> =
    Mutex::new(None);
/// Whether the store chain has answered since the last engagement —
/// the crash marker.
static SHAPE_CONTACTED: AtomicBool = AtomicBool::new(false);
/// The stable identity the deep half asks, wall-clock ms.
const SHAPE_ENGAGE_MS: u128 = 2000;

fn shape_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
/// The body-shaping feature check: 0 unchecked yet, 1 usable, -1 the
/// title's routines are not there (locked for the session).
static SHAPE_OK: AtomicI64 = AtomicI64::new(0);
/// The last vehicle cheat number the menu asked for (the spawn picker's
/// shown value).
static SPAWN_CHEAT: AtomicI64 = AtomicI64::new(-1);
/// Whether the "no vignette" sweep runs on the title's thread.
static VIGNETTE_OFF: AtomicBool = AtomicBool::new(false);
/// "Everyone loves you" as the menu shows it; the pairs themselves are
/// set on the title's thread ([`Request::Love`]).
/// Flags that crashed the game on this build: greyed as WIP, not run.
const CRASHED: &[&str] = &["weapons.explosive"];
/// Body shaping calls the title's resolve/store routines directly. They
/// want a script thread behind them (where Kerosene calls them): from the
/// title's own update they took the game down, every logged crash stopping
/// right after "the deep half engages". So the shaping runs only while the
/// trainer's work is inside a script thread.
const BODY_SHAPING: bool = true;
const NO_BODY_SHAPING: &str = "Disabled: body shaping crashes this game build.";
/// Whether the natives that give the player's place in the world were
/// found; that place, and the update it was read at (on the title's thread,
/// every [`WORLD_EVERY`] updates: the menu's thread may not call a native).
static WORLD_ON: AtomicBool = AtomicBool::new(false);
static WORLD: Mutex<Option<[f32; 3]>> = Mutex::new(None);
static WORLD_AT: AtomicU64 = AtomicU64::new(0);
const WORLD_EVERY: u64 = 15;
static CLOCK_SYNC: AtomicBool = AtomicBool::new(false);
/// The Save Body Swap toggle: off keeps the .txt free of any swapped
/// body. The protagonists' keys — playing as Jason or Lucia is the
/// title's own cast, a false swap that must never be saved or restored.
static SAVE_BODY_SWAP: AtomicBool = AtomicBool::new(true);
const MODEL_PLAYER_JASON: u64 = 0xB743_1D4F_0C0A_634F;
const MODEL_PLAYER_LUCIA: u64 = 0xA6B9_10D6_4A40_0959;

fn is_protagonist_model(key: u64) -> bool {
    key == MODEL_PLAYER_JASON || key == MODEL_PLAYER_LUCIA
}
/// The clock held at a time of day while the pause is wanted: `work`
/// writes it back through the title's own setter on every pass, so the
/// time loops on that hour (PAUSE_CLOCK itself crashes this build).
static CLOCK_FREEZE: Mutex<Option<(i32, i32, i32)>> = Mutex::new(None);
/// Vehicles this trainer spawned, with where they were made and their
/// reach: a new spawn at the same spot retires the old one — the title
/// keeps every spawn otherwise and they stack inside each other.
static SPAWNED: Mutex<Vec<([u64; 2], [f32; 3], f32)>> = Mutex::new(Vec::new());
/// ENTITY::DELETE_ENTITY guesses (the scarlett hash is not confirmed):
/// each is tried only when the native scan finds it — a miss changes
/// nothing, the drop-below fallback still retires the vehicle.
const DELETE_ENTITY: [u64; 2] = [0x18DF_83E9_A16B_15F6, 0xEA38_6986_E177_01A1];
/// When the spawned vehicles' live-state clean-up is due, about three seconds
/// after creation; several can be pending at once.
static SPAWN_CLEAN: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// The settle of a spawned car, bike or moto: (the frame each try is
/// due on, the tries left, the vehicle handle to leave alone — the one
/// closest before the spawn — and the spawn call's own answer, tried
/// first as the fresh vehicle's handle; last, the pool snapshot taken
/// before the call, whose diff names the vehicle even when the closest
/// search cannot). The title's spawn drops its
/// vehicle without a place, so the settle puts it down in front of the
/// player as soon as it exists — polled from a few frames on, not once
/// the drop has visibly landed.
static SPAWN_SETTLE: Mutex<Vec<(u64, u8, u64, u64, u64, Option<SpawnSnap>)>> =
    Mutex::new(Vec::new());
/// The safe settle of a spawned aircraft or boat. Where the cars'
/// settle finds the fresh vehicle by asking the title's closest-vehicle
/// search — an enumeration the title itself cannot survive while the
/// fresh spawn is still being stood up, the crash big models die to —
/// this one never enumerates anything: the cheat system's own completion
/// global names the vehicle, the title's own handle validation proves
/// it stood up, and every proof is a plain memory read. No native
/// touches the fresh vehicle before memory itself says construction
/// finished — no frame count is ever guessed at, so any machine, fast
/// or slow, waits exactly as long as the build actually takes.
struct SafeSettle {
    /// The model's key: the completion global can only be trusted when
    /// the entity it names is of the model this spawn asked for.
    model: u64,
    /// The completion global's value before the spawn call: a change
    /// away from it is the fresh spawn's completion firing.
    cheat_before: u32,
    /// When the spawn was asked, wall-clock: the timeout is a safety
    /// net against a spawn that never completes, never a guess at how
    /// long construction should take — the proof decides, not the clock.
    started: std::time::Instant,
    /// Set once the memory proof first passes: the proof is deterministic,
    /// its lines are logged once even when the landing is retried.
    proven_logged: bool,
    /// The diagnostics of the analysis logging: how many frames the
    /// memory walk was polled on, what the reads cost in total (the
    /// proof is meant to be close to free — the numbers say whether
    /// that holds), and how long construction itself took.
    polls: u32,
    poll_cost: Duration,
    /// The wall-clock moment the completion global first moved, as an
    /// elapsed since `started` — the true construction time of the
    /// spawn on this machine, the number the frame-counting design
    /// used to guess at.
    completion_ms: Option<u128>,
    /// The step the id walk last stopped at, and the entity check's
    /// own last stop — logged when they move, so a stuck spawn says
    /// exactly where it is stuck.
    last_step: &'static str,
    last_check: &'static str,
    /// The heartbeat's pace: a waiting spawn breathes into the log
    /// every couple of seconds rather than holding its silence.
    last_beat: std::time::Instant,
    /// The pool's slots as they stood before the spawn call: the scan
    /// diffs them each frame — the slot that turns occupied with the
    /// asked model's key is the fresh vehicle, found by memory reads
    /// alone. None when the pool itself could not be resolved.
    snap: Option<SpawnSnap>,
    /// The entity the scan last proved of the asked model, if any —
    /// the find's full diagnostic dump is logged once per entity.
    found_entity: Option<usize>,
    /// The verification signature last read off the entity — the type
    /// byte, the archetype pointer, the entity id — and when it last
    /// changed. Construction is a memory write storm; the writes
    /// settling is itself evidence, machine-independent by nature.
    signature: Option<(u8, u64, u32)>,
    sig_changed_at: std::time::Instant,
    /// How many slots turned occupied since the spawn was asked, and
    /// whether the first one's shape was logged — a spawn that never
    /// appears in the pool at all is a different mystery from one that
    /// appears unrecognizable.
    new_slots_seen: u32,
    first_slot_logged: bool,
}

impl SafeSettle {
    /// A fresh safe settle as the spawn arms it: the clock starts now,
    /// the diagnostics at zero.
    fn armed(model: u64, cheat_before: u32, snap: Option<SpawnSnap>) -> Self {
        SafeSettle {
            model,
            cheat_before,
            started: std::time::Instant::now(),
            proven_logged: false,
            polls: 0,
            poll_cost: Duration::ZERO,
            completion_ms: None,
            last_step: "waiting for completion",
            last_check: "not started",
            last_beat: std::time::Instant::now(),
            snap,
            found_entity: None,
            signature: None,
            sig_changed_at: std::time::Instant::now(),
            new_slots_seen: 0,
            first_slot_logged: false,
        }
    }
}
/// The safe settles in flight: aircraft and boats only — the cars'
/// closest-search settle serves small models well and stays untouched.
static SAFE_SPAWN_SETTLE: Mutex<Vec<SafeSettle>> = Mutex::new(Vec::new());
/// The physics wakes of freshly settled vehicles: (the frame each is
/// due on, the vehicle's reference). A settled vehicle is teleported
/// frozen and only unfrozen ~15 frames later — the burst of physics
/// activation in the same frame as the drop, right while a dense area
/// is still streaming the model in, is what took the game down on
/// spawns in town.
static SPAWN_WAKE: Mutex<Vec<(u64, [u64; 2])>> = Mutex::new(Vec::new());
/// Spawn-inside retries (frame due, vehicle, attempts left): Kerosene
/// waits up to twenty frames for the seat to take — the warp is not
/// instant and a fresh vehicle can refuse it while it is still being
/// placed. One shot at spawn is not enough; these are the re-tries.
static SPAWN_SEAT: Mutex<Vec<(u64, [u64; 2], u32)>> = Mutex::new(Vec::new());
/// The vehicle creation request in flight (CptnTrainer's
/// `vehicle_spawn.cpp`): submitted to the title's creation worker —
/// the same worker the title's own spawn function uses, as its
/// disassembly shows — but observed on this build to answer vehicles
/// held up without live physics, which is why the cheat spawn plus
/// the trainer's own teleport-and-wake stays the primary path.
/// `work` advances it each frame.
static VEHICLE_SPAWN: Mutex<Option<SpawnJob>> = Mutex::new(None);

/// The vehicle creation request, as the title's worker reads it
/// (CptnTrainer's `Request`, 0xC0 bytes; `mods` points at `inline_mods`
/// even when `mod_count` is 0, patched in before the submit).
#[repr(C, align(16))]
struct SpawnRequest {
    model: u64,
    random_type: u32,
    reserved0: u32,
    variation: u64,
    variation_hash: u32,
    region: i32,
    position: [f32; 4],
    heading: f32,
    ground_offset: f32,
    flags: [u8; 0x18],
    tuning: f32,
    placement_radius: f32,
    reserved1: u64,
    mod_capacity: u32,
    mod_count: u32,
    mods: u64,
    inline_mods: [u32; 9],
    reserved2: [u32; 3],
    rotation: [f32; 4],
    script_hash: u32,
    source_index: i32,
    extra_tuning: f32,
    reserved3: u32,
}

const _: () = assert!(std::mem::size_of::<SpawnRequest>() == 0xC0);
const _: () = assert!(std::mem::offset_of!(SpawnRequest, position) == 0x20);
const _: () = assert!(std::mem::offset_of!(SpawnRequest, mods) == 0x68);
const _: () = assert!(std::mem::offset_of!(SpawnRequest, inline_mods) == 0x70);
const _: () = assert!(std::mem::offset_of!(SpawnRequest, extra_tuning) == 0xB8);

/// A creation request's state between frames.
struct SpawnJob {
    /// The player's ped reference the request was made for.
    ped: [u64; 2],
    /// The model's key.
    model: u64,
    /// Where the vehicle is asked for (the spot `work` polls for it).
    target: [f32; 3],
    /// The ped's heading at request time, for the request's orientation.
    heading: f32,
    /// The drop distance the spot was picked at (the request's
    /// placement radius scales with it).
    reach: f32,
    /// The frame the request was started on (the timeout counts from it).
    started: u64,
    /// The frame the request was submitted on; 0 while the model loads.
    submitted: u64,
    /// The next frame the state machine polls on.
    next_poll: u64,
    /// The pool's identity at submit, and the slot values before it:
    /// the diff finds the vehicle the request made.
    pool_storage: usize,
    pool_slots: usize,
    pool_capacity: u32,
    before: Vec<u32>,
}

/// The vehicle pool's slot values as they stood when a spawn was
/// asked: the settle's pool diff finds the vehicle the call made even
/// when the closest-vehicle search cannot — an identical model parked
/// nearer, or a drop farther than the search's radius.
#[derive(Clone)]
struct SpawnSnap {
    /// The pool's storage base and entry stride.
    storage: usize,
    stride: u32,
    /// The slot array's address, its capacity and the values before.
    slots_addr: usize,
    capacity: u32,
    before: Vec<u32>,
    /// The frame the spawn was asked on: a pool-diff find this fresh
    /// is an entity the title is still standing up.
    born: u64,
}

/// What [`Game::vehicle_spawn_step`] answers for one frame.
enum SpawnStep {
    /// Still on its way, with its state as it now stands.
    Active(SpawnJob),
    /// Finished — made, refused or timed out; logged already.
    Done,
}

/// One pass of the fog-of-war reveal: the whole grid dripped
/// under one candidate FoW layer.
struct RevealPass {
    /// The layer hash this pass reveals under — the "hash" the scripts
    /// pass is not documented for this build, so each plausible layer
    /// gets its own pass: a wrong one reveals a layer nobody sees.
    layer: u64,
    label: &'static str,
    points: std::collections::VecDeque<(u64, u64)>,
    total: usize,
    done: usize,
    failed: usize,
}
/// The fog-of-war reveal's queue of passes: the table drips 200
/// cells a tick, so the whole grid goes through `work` a batch a
/// frame instead of fired in one call.
struct Reveal {
    passes: std::collections::VecDeque<RevealPass>,
}
static REVEAL: Mutex<Reveal> = Mutex::new(Reveal {
    passes: std::collections::VecDeque::new(),
});
/// The position a warp holds, and for how many more frames.
static WARP: Mutex<Option<([f32; 3], u32)>> = Mutex::new(None);
/// The update at which a teleport to z = 0 is set back on the ground
/// (the spot files give no height; 0 means none pending), and how many
/// tries are left of it (the ground takes a moment to stream in).
static SNAP_AT: AtomicU64 = AtomicU64::new(0);
static SNAP_LEFT: AtomicU32 = AtomicU32::new(0);
/// The (x, y) a pending ground snap is for: the snap re-asks the ground
/// query there once the spot's collision has streamed in.
static SNAP_XY: Mutex<Option<(f32, f32)>> = Mutex::new(None);
/// A drop asked for whose model is still streaming in: the candidate
/// models' keys, its place (two slots), the frame it was asked on and
/// the stage (0 = the request is due, 1 = waiting for a model, done
/// after the object is made or the wait runs out).
/// The deferred call copies four bytes of this; what they are does not
/// matter.
static TICKET: AtomicU64 = AtomicU64::new(0);

/// Set by [`quit`]: the work in the title stops at its next deferred
/// call, the hook keeps only calling the title's own update — the
/// injected build's way out before it restores the call site.
static QUIT: AtomicBool = AtomicBool::new(false);

/// Set by [`quit`] before QUIT: the next `work` pass turns every kept-up
/// cheat off through the title — the flags' off calls, god mode, the
/// frozen clock — then sets FLAGS_DRAINED so `quit` can go on. A title
/// that never runs `work` again (paused on a menu) times out instead.
static FLAGS_DRAIN: AtomicBool = AtomicBool::new(false);
static FLAGS_DRAINED: AtomicBool = AtomicBool::new(false);
/// The restore's script job is still on its way.
static RESTORE_PENDING: AtomicBool = AtomicBool::new(false);

/// The game actions' thread of `CPTNTRAINER_GAME_ACTIONS_RUN`, kept so
/// [`quit`] can wait on it.
static SCRIPT_THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

/// Stops the game actions: the kept-up cheats are turned off through the
/// title first (a paused title times out and is left as it is), then no
/// queued request runs again, the script's thread (when there is one)
/// is waited on.
pub(super) fn quit() {
    FLAGS_DRAIN.store(true, Ordering::Relaxed);
    for _ in 0..200 {
        if FLAGS_DRAINED.load(Ordering::Relaxed) && !RESTORE_PENDING.load(Ordering::Relaxed) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if !FLAGS_DRAINED.load(Ordering::Relaxed) {
        log("the kept-up cheats could not be turned off before the shutdown");
    }
    QUIT.store(true, Ordering::Relaxed);
    crate::crashguard::disarm();
    // The detached money scan reads the title's memory in chunks: it
    // answers the quit flag inside one read, but it must be GONE, not
    // merely asked, before the module unmaps.
    if let Some(thread) = SCRIPT_THREAD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    {
        let _ = thread.join();
    }
}

/// Whether the shutdown was asked for.
pub(super) fn quit_requested() -> bool {
    QUIT.load(Ordering::Relaxed)
}

/// Whether the game actions are fully in — the module found, the frame
/// hook live, the natives scanned. `false` both while the boot search
/// runs and when it conclusively failed, so the dormancy reads the boot
/// status besides this.
pub(super) fn game_on() -> bool {
    GAME.get().is_some()
}

/// Whether the player ped was ever seen — the world reached (see
/// [`WORLD_REACHED`]). The dormant overlay wakes on it.
pub(super) fn world_reached() -> bool {
    WORLD_REACHED.load(Ordering::Relaxed)
}

/// Jenkins one-at-a-time of the lower-cased name: the title's hash of
/// names (its weather types').
pub fn joaat(name: &str) -> u32 {
    let mut h = 0u32;
    for c in name.to_ascii_lowercase().bytes() {
        h = h.wrapping_add(u32::from(c));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// A model's key in the title: the low 64 bits of MurmurHash3_x64_128
/// (seed 0) of its ASCII-lower-cased name. The title's vehicle cheats hand
/// their models' keys so (one of them is a model name's key of this hash,
/// checked against the 1.0.2.1 executable); the form is
/// kylepelham/El1xr's finding (`modmenu/names.rs`, GPL-3.0). The hash is
/// Austin Appleby's public-domain algorithm, written here from its
/// definition ([`murmur3_x64_128_low`]).
pub fn model_key(name: &str) -> u64 {
    crate::peds::model_key(name)
}

/// Natives by their hash in modpapi/scripthook-vi's native database (CC BY
/// 4.0, build 1.0.2.1). PLAYER_PED_ID takes nothing and gives the player's
/// ped as a script reference of two slots; SET_ENTITY_INVINCIBLE takes an
/// entity's reference (two slots) and on or off.
const PLAYER_PED_ID: u64 = 0x6471_F11F_F69D_8A77;
const SET_ENTITY_INVINCIBLE: u64 = 0x3BD9_0347_5A3C_78C9;
/// SET_ENTITY_COORDS: an entity's reference (two slots), a place as four
/// packed floats (two slots), three axis flags, a flag to clear the area,
/// and a float; the database has it go to the title's teleport.
/// CLEAR_PLAYER_WANTED_LEVEL: a ped's reference (two slots); it resets the
/// ped's wanted state.
const SET_ENTITY_COORDS: u64 = 0xF9F5_FD94_F97B_C258;
const CLEAR_PLAYER_WANTED_LEVEL: u64 = 0x6D73_8559_B1B4_6693;
/// GET_ENTITY_COORDS: an entity's reference (two slots) and a flag; its
/// place in the world as four floats (two slots). The title keeps an
/// entity's place at +0x70 relative to an origin of its own, which this
/// native turns into the world's coordinates SET_ENTITY_COORDS takes.
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;

/// Natives of the menu's extra items, by their hashes in modpapi/
/// scripthook-vi's native database (build 1.0.2.1, CC BY 4.0). Each was
/// checked against the database's parameter list; whether the title's own
/// behaviour matches the studio's name for it is what playing tells.
const GET_PLAYERS_LAST_VEHICLE: u64 = 0xF4F4_E615_D069_188D;
const SET_ENTITY_VISIBLE: u64 = 0x37B2_7ED0_E86B_4B03;
const SET_PED_CAN_RAGDOLL: u64 = 0xA95A_B1D5_4ED7_C88F;
const SET_STAMINA_DEPLETION_MULTIPLIER: u64 = 0x7A27_6DB4_10A5_C2DD;
const SET_PED_INFINITE_AMMO_ALL_WEAPONS: u64 = 0xB974_9640_0434_A90C;
const SET_PED_INFINITE_AMMO_CLIP: u64 = 0x4943_58BE_0455_E1F9;
const SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER: u64 = 0xEE48_4EF5_2885_1B79;
const SET_PED_ARMOUR: u64 = 0x3447_39AA_F8F2_9535;
const SET_PED_MONEY: u64 = 0x797B_3E4A_5637_69F1;
/// SET_PED_UNDERWATER_TIME_MULTIPLIER (CptnTrainer's `breath`): the ped's
/// breath limit, a float. 100000 is effectively endless.
const SET_PED_UNDERWATER_TIME_MULTIPLIER: u64 = 0xD726_1ADD_945B_D73A;
const SET_PED_DRUNKNESS: u64 = 0xA4FB_052C_BF93_30AA;
const SET_PLAYER_SPECIAL_ABILITY_METER: u64 = 0x74C5_D2DA_F356_C98E;
/// The traffic densities are "this frame" natives: they must be called
/// every update while No traffic is on (see [`NO_TRAFFIC`]).
const SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0x03D8_4ECC_9F9C_8B14;
const SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0x6F1E_15F3_E06E_2BBB;
const SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0xC729_E2B5_0120_5689;
const TURN_PLAYER_RADIO_OFF: u64 = 0xCCF4_C8D9_84F8_8D22;
const TURN_PLAYER_RADIO_ON: u64 = 0x5F75_7FE3_CEA9_DC72;
const SET_VEHICLE_FIXED: u64 = 0x562E_51A9_867E_ED7D;
const SET_VEHICLE_DIRT_LEVEL: u64 = 0x116E_A2F5_8A73_CB9F;
const PLACE_ENTITY_ON_GROUND_PROPERLY: u64 = 0x6188_D2D6_6A78_6EC4;
const SET_VEHICLE_DAMAGE_ENABLED: u64 = 0x09BC_1070_B32D_8BD9;
/// SET_VEHICLE_ENGINE_CAN_DEGRADE: the engine's life may fall or not.
const SET_VEHICLE_ENGINE_CAN_DEGRADE: u64 = 0x58E3_D977_B71B_3EC8;
/// _SET_VEHICLE_PARTS_DAMAGE_ENABLED: the vehicle's parts may be damaged
/// or not.
const SET_VEHICLE_PARTS_DAMAGE_ENABLED: u64 = 0x5F3B_5E8B_3A87_F93A;
/// SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE: the fuel tank's damage.
const SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE: u64 = 0x5DFF_E3EB_A86A_0418;
/// SET_VEHICLE_ENGINE_HEALTH: the engine's life, a float.
const SET_VEHICLE_ENGINE_HEALTH: u64 = 0x74B9_AB10_7423_A466;
/// SET_VEHICLE_BODY_HEALTH: the body's life, a float.
const SET_VEHICLE_BODY_HEALTH: u64 = 0x0D73_985F_AA33_551B;
/// SET_VEHICLE_PETROL_TANK_HEALTH: the tank's life, a float.
const SET_VEHICLE_PETROL_TANK_HEALTH: u64 = 0x1C41_36B3_954D_6E71;
/// VEHICLE::SET_VEHICLE_CHEAT_POWER_INCREASE: the engine's power
/// multiplier, a float — the title's own cheat scale. It does not
/// hold: the keep applies it every frame while the row sets one.
const SET_VEHICLE_CHEAT_POWER_INCREASE: u64 = 0xAD41_E5E7_3182_066B;
const GET_PED_MONEY: u64 = 0x4578_4518_C096_EBA4;
/// STATS::_STAT_ID_IS_VALID / _STAT_ID_SET_STAT_ID_IS_VALIDINT /
/// _STAT_ID_INCREMENT_INT (CptnTrainer): a stat-id buffer's pointer and a
/// value; the buffer is eight bytes — the stat's hash as int32 at 0,
/// 0 at 4.
//const STAT_ID_IS_VALID: u64 = 0xE368_BC00_3B70_1E68;
//const STAT_ID_SET_INT: u64 = 0x6A19_A111_5B22_0A20;
//const STAT_ID_INCREMENT_INT: u64 = 0xFB32_0DA1_95FE_7B16;
/// DECORATOR::DECOR_EXIST_ON / _GET_INT / _SET_INT / _REGISTER
/// (CptnTrainer): entity decorators — named int properties the title keeps
/// on objects; the money experiments try them on the player's ped.
//const DECOR_EXIST_ON: u64 = 0xCB9B_2320_262E_3240;
//const DECOR_GET_INT: u64 = 0x889D_0264_BB24_9D8D;
//const DECOR_SET_INT: u64 = 0xAD59_F6F0_1770_B280;
//const DECOR_REGISTER: u64 = 0xB1C3_C94C_F4DA_C29B;
/// The stat names the stats attempts try, hashed by [`joaat`].
const SET_WANTED_LEVEL_FOR_PED: u64 = 0x88C9_7E5E_37D8_2C5F;
const SET_MIN_FUEL_LEVEL: u64 = 0x6B5A_E56C_DDA2_D72A;
const SET_PETROL_LEVEL_FRACTION: u64 = 0x27AF_2B2C_B362_AC7B;
const SET_NITROUS_LEVEL: u64 = 0xF860_8BD9_6BB7_A1E7;
/// VEHICLE mod install/remove (CptnTrainer's `mod_add`/`mod_remove` in
/// `trainer_features`): the vehicle's reference (two slots) and the
/// 32-bit part hash. The nitro toggle installs NITRO_PART; off does
/// nothing, the vehicle keeps whatever it came with.
const VEHICLE_MOD_ADD: u64 = 0xF8D9_720A_B963_3C40;
/// `_GET_VEHICLE_MOD_ITEM_SLOT`: validates a mod item and tells which mod
/// slot it belongs to. The runtime answer matters because catalogue hashes
/// extracted from assets can name an item the loaded build does not expose.
const VEHICLE_MOD_ITEM_SLOT: u64 = 0xAC7E_989C_A030_3B7A;
/// `_PRELOAD_MOD_ITEM_ASSET`: streams a mod item's physical/rendering asset
/// before it is installed, as the in-game mod shop does.
const VEHICLE_MOD_PRELOAD: u64 = 0x813B_B26F_B979_59B2;
/// `_GET_CURRENT_MOD_ITEM_IN_SLOT_ON_VEHICLE`: after-the-fact proof that
/// the queued install really landed. HexM's cross-check shows the nearby
/// `0x2A3EF9B7C56C783A` is a modkit-compatibility query (it reads the fitted
/// kit at +0x2E0), not installation proof, so it is deliberately not used
/// for verification.
const VEHICLE_MOD_CURRENT_IN_SLOT: u64 = 0x5F92_5840_40AF_FA8B;
/// joaat("tyre_drift_001" .. "tyre_drift_005"): the game's five drift tyre
/// assets. What each tier changes exactly is not documented by the assets;
/// they are offered in their names' order. This is the same raw item-hash
/// form as NITROUS_BOOST_BASIC, not the vehiclemod_-prefixed save/inventory
/// row name.
const DRIFT_PARTS: [u64; 5] = [
    0xD368_8FD7,
    0x4046_E992,
    0x2DE5_C4D0,
    0x1C88_2215,
    0x1B52_1FA9,
];
/// joaat("vehiclemod_tyre_drift_001" .. "005"): the save/inventory-row
/// spellings. Runtime mod catalogs normally key parts by the unprefixed
/// physical item hash, but the row hash is tried as a validated fallback
/// rather than assumed.
const DRIFT_ROWS: [u64; 5] = [
    0xD998_464D,
    0xF54A_7DB1,
    0x8E22_2F62,
    0x5ACB_48B9,
    0xA0EA_D4F3,
];

const NITRO_PART: u64 = 0x587B_20F4;
/// CptnMath's outfit task system (their outfit.rs): the outfit request
/// is an async creation task exactly like the spawns — the type hash,
/// the request native, the apply and the release after it.
const OUTFIT_TASK: u64 = 0xFB5F_29C7_C0D2_C90F;
const REQUEST_OUTFIT_FROM_PED: u64 = 0x0D70_5C30_D6E4_6F42;
const APPLY_INVENTORY_ITEM_TO_PED: u64 = 0x33E8_0177_B03D_A5B6;
const RELEASE_OUTFIT: u64 = 0x73D9_CF64_D856_1193;
/// The title's own model-outfits accessor (CptnMath's MODEL_OUTFITS
/// rva): (model key, 0) answers a block whose count is at +4 and whose
/// outfit ids sit at the start of each 0x20-byte row of the array at +8.
const MODEL_OUTFITS_RVA: u64 = 0x00FB_4C70;

const SET_PED_GRAVITY: u64 = 0x4952_69F5_600B_B849;
const SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE: u64 = 0xE4B8_83B7_859A_CA96;
const REFILL_AMMO_IN_CURRENT_PED_WEAPON: u64 = 0x543F_AA0B_F5D5_4848;
const IS_WAYPOINT_ACTIVE: u64 = 0x3954_A11B_DFD4_E440;
const GET_ACTIVE_WAYPOINT_COORDS: u64 = 0x3C08_78C4_D64C_F2F8;
/// GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD: a place (two slots), a ground
/// Vector3 out and a normal Vector3 out; whether it answered. The spot
/// files give no height (z = 0): the ground under the spot is asked
/// for before the teleport.
const GET_GROUND_Z_AND_NORMAL: u64 = 0x9CE6_1954_D5D6_3565;
/// REQUEST_COLLISION_AT_COORD / LOAD_SCENE_START_SPHERE / LOAD_SCENE_STOP:
/// the spot's collision is asked for before the ground is, so the
/// ground query finds the terrain instead of the void under the map.
const REQUEST_COLLISION_AT_COORD: u64 = 0x9D5F_CC36_F5C8_DF0E;
const LOAD_SCENE_START_SPHERE: u64 = 0x40D0_E830_AEC0_755A;
const LOAD_SCENE_STOP: u64 = 0x63C1_863C_A574_FEE6;
/// SET_VEHICLE_IS_STOLEN: what marks a vehicle the title's systems
/// track; cleared, it reads as never stolen.
const SET_VEHICLE_IS_STOLEN: u64 = 0x200D_A365_93CD_037E;
/// SET_EVERYONE_IGNORE_PLAYER: the world stops reacting to the ped —
/// pedestrians cross the road, nobody flees or calls it in. The menu's
/// "Noiseless".
const SET_EVERYONE_IGNORE_PLAYER: u64 = 0x76DA_47AD_CB9C_F589;
/// _SET_DISABLE_PLAYER_WANTED_LEVEL: the wanted level cannot rise, so
/// the law never dispatches — "Noiseless"'s second call.
const SET_DISABLE_PLAYER_WANTED_LEVEL: u64 = 0xC6E0_04E4_798B_2EC7;
/// _SET_AMBIENT_PED_DENSITY_MULTIPLIER_THIS_FRAME: the wandering
/// pedestrians' spawn rate, per frame — 0 empties the streets.
const SET_PED_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0x20E1_0293_D13A_DD21;
const SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0x5E3F_C767_85AA_9EBC;
const SET_AMBIENT_PED_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0x1DF5_91DA_54F2_AAC0;
/// The world gravity levels (Kerosene's list): SET_GRAVITY_LEVEL 0 is
/// the game's own, 1 low, 2 very low, 3 none — one-shot per change.
const SET_GRAVITY_LEVEL: u64 = 0x469B_4D71_49A5_CD26;
/// The water manager (chiev-vi's Menyoo port): the quad array's z at
/// stride 0x2C + 0x18, the height cells at +0x138 twelve bytes apart,
/// the alive byte at +0x130, the invalidate byte at +0xC150. No native
/// touches the sea — the offsets are validated on every write.
const WATER_MANAGER_RVA: usize = 0x092D_B3B0;
const WATER_MAX_QUADS: usize = 0x1C40;
const WATER_CELLS: usize = 60 * 68;
/// Natives of the noclip experiment (CptnTrainer's `trainer_features`):
/// the vehicle the ped is in, the freeze/collision/velocity setters,
/// the heading and the camera rotation the movement follows.
const GET_VEHICLE_PED_IS_IN: u64 = 0xE5D1_5782_9F6B_52FE;
const FREEZE_ENTITY_POSITION: u64 = 0x294E_68AB_8261_0485;
/// IS_PED_IN_ANY_VEHICLE on a ped's reference: a riding ped is never
/// frozen (he would freeze mid-animation in a moving car).
const IS_PED_IN_ANY_VEHICLE: u64 = 0xE2DA_35F4_6685_4298;

// ---- The sandbox's natives (Kerosene 0.12.0, verified against this
// build's table). Every push is APPLY_FORCE_TO_ENTITY type 1: the
// impulse is scaled by the entity's own mass, so one strength number
// moves a ped and a truck alike.

/// The camera's own line: coords, rotation, and the expensive
/// synchronous line-of-sight probe with its unnamed result reader.
const GET_GAMEPLAY_CAM_COORD: u64 = 0xF467_A691_A6AC_DFDF;
/// CAM::IS_GAMEPLAY_CAM_RENDERING: the units lesson only counts while
/// the camera really looks somewhere.
const IS_GAMEPLAY_CAM_RENDERING: u64 = 0xB7CB_1BED_799F_158E;
const SET_ENTITY_COORDS_NO_OFFSET_SBX: u64 = 0x53E2_5C7A_DC65_CCAE;
const GET_ENTITY_COORDS_SBX: u64 = 0x6C66_0BB2_5792_A0F9;
/// The mod shop's natives: read a slot, fit an item, take one off
/// (Kerosene's vehshop.cpp — the fit takes the item in four cells, the
/// trailing zero their notes describe).
const VSHOP_GET_SLOT: u64 = 0x5F92_5840_40AF_FA8B;
const VSHOP_FIT: u64 = 0xF8D9_720A_B963_3C40;
/// VEHICLE::_APPLY_VEHICLE_PRESET_BY_HASH (letilav0/VISE's reading of
/// this build, the first two checked in game by Kerosene): the preset's
/// kit, parts and livery at once — how the game builds a police car
/// from the plain model.
const VSHOP_PRESET_APPLY: u64 = 0x6641_A3E9_5C5A_9BCF;
/// VEHICLE::_GET_POSSIBLE_PRESETS_FOR_VEHICLE — the presets of the
/// car's current kit.
#[allow(dead_code)]
const VSHOP_PRESET_POSSIBLE: u64 = 0xC16C_62D9_131B_10A7;
/// The item-goes-in-which-slot native, for the other versions' parts.
const VSHOP_ITEM_SLOT: u64 = 0xAC7E_989C_A030_3B7A;
/// The presets that leave the car without a body (Kerosene 0.10.0):
/// every preset of two police kits, and what each must keep — the
/// parts of the model's plain kit its police kit doesn't have at all.
const PRESET_BODYLESS: [(u32, &[u32]); 3] = [
    (
        0x526B_C3A0,
        &[
            0xD4F4_F125, 0x8820_1601, 0xF4E5_9FE4, 0x44FD_5428, 0x4115_8B4C, 0x720D_918D, 0xF53E_76AD,
            0xBE10_1AAD, 0xE2FF_D230, 0x004D_ED54, 0x7633_AF9D,
        ],
    ),
    (
        0x6459_677B,
        &[
            0xD4F4_F125, 0x8820_1601, 0xF4E5_9FE4, 0x44FD_5428, 0x4115_8B4C, 0x720D_918D, 0xF53E_76AD,
            0xBE10_1AAD, 0xE2FF_D230, 0x004D_ED54, 0x7633_AF9D,
        ],
    ),
    (0x691E_2C3B, &[0x5CB3_6189, 0xF459_4156]),
];

/// The preset being watched: the game swaps the parts over the frames
/// after the apply, and a bodyless one's body goes back on once the
/// swap is done — never a wait on this thread.
struct PresetJob {
    veh: [u64; 2],
    preset: u32,
    /// The parts before the apply (def, hash) — empty for the presets
    /// that keep their body themselves.
    before: Vec<(usize, u32)>,
    /// The frame the apply happened; the watch gives up after forty.
    at: u64,
}
static VSHOP_PRESET_JOB: Mutex<Option<PresetJob>> = Mutex::new(None);
const VSHOP_REMOVE: u64 = 0xBAF4_5734_DD93_7C4E;
const SHAPE_TEST_LOS: u64 = 0x5CE1_AA79_C886_F927;
const SHAPE_TEST_RESULT: u64 = 0xAEF7_04E2_1217_5383;
/// The shot test and the aimed-at entity.
const IS_PED_SHOOTING: u64 = 0x32F8_0E5E_CB9E_97D7;
/// Explosions, fires, the camera jolt.
const ADD_EXPLOSION: u64 = 0x6256_DACF_8290_A709;
const START_ENTITY_FIRE: u64 = 0x5BB2_97DD_3B23_8BE7;
const START_SCRIPT_FIRE: u64 = 0xFBAF_C777_947C_9E81;
const IS_ENTITY_ON_FIRE: u64 = 0x31DA_83C1_E428_3C8E;
/// FIRE::STOP_FIRE_IN_RANGE: the trail's put-out — a position and the
/// radius, three cells.
const STOP_FIRE_IN_RANGE: u64 = 0x42BD_E8F7_24C7_0DB8;
const SHAKE_GAMEPLAY_CAM: u64 = 0xAFAD_FAD6_264C_E4B9;
/// Ragdolls, health, gravity, deletion.
const TASK_KNOCKED_OUT: u64 = 0xF5B6_A5D7_06FB_D80F;
const CLEAR_PED_TASKS: u64 = 0xE950_0D32_1E10_C3ED;
const GET_ENTITY_HEALTH: u64 = 0x158C_3F08_7DC9_7878;
const SET_ENTITY_HEALTH: u64 = 0x7420_54EA_53D8_9812;
const GET_ENTITY_MAX_HEALTH: u64 = 0x92E8_F3C3_EA28_A89F;
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const SET_ENTITY_HAS_GRAVITY: u64 = 0x5EF7_C058_F312_48D7;
const IS_ENTITY_DEAD: u64 = 0x18AF_B445_82A4_E077;
const EXPLODE_VEHICLE: u64 = 0x13A8_9628_8A23_1261;
const DELETE_ENTITY_NATIVE: u64 = 0x42E6_5B68_B32C_7387;
const SET_ENTITY_AS_MISSION_ENTITY: u64 = 0xF7D1_A791_23E6_3D77;
const IS_ENTITY_A_PED: u64 = 0xD225_B15A_307E_896E;
const IS_ENTITY_A_VEHICLE: u64 = 0xA033_13B3_3C26_950B;
const IS_PED_A_PLAYER: u64 = 0x7393_4974_EDAC_B3CB;
const SET_PED_CAN_RAGDOLL_SBX: u64 = 0xA95A_B1D5_4ED7_C88F;
/// The particle effects (unnamed in the SDK, found and tested by
/// Kerosene): a looped effect at a point, moved every frame with the
/// offsets native — that is how the tornado's arms are drawn.
const SET_ENTITY_COLLISION: u64 = 0xF6BA_C473_0990_7DF6;
/// CptnMath's follow teleport: the no-offset variant, the hidden
/// original moved 25 m under the player once a second.
const SET_ENTITY_COORDS_NO_OFFSET: u64 = 0x53E2_5C7A_DC65_CCAE;
/// CptnMath visibility read: the game re-shows a hidden body on
/// some events, the follow re-hiding watches it.
const IS_ENTITY_VISIBLE: u64 = 0x805B_FB35_0036_9134;
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484;
/// SET_ENTITY_DYNAMIC: the entity given back to the physics world.
const SET_ENTITY_DYNAMIC: u64 = 0x0993_1CBB_0403_BB8C;
const GET_GAMEPLAY_CAM_ROT: u64 = 0xA7D6_A859_FDAD_2D4A;
/// ENTITY::MOVE_ENTITY: the per-frame noclip move (CptnTrainer's
/// `trainer_features`), instead of SET_ENTITY_COORDS.
const MOVE_ENTITY: u64 = 0xA3DF_0FC3_F6E7_1CA9;
/// Character progress natives (CptnTrainer's `player_progress`): attribute
/// ranks, statistics, relationship and criminal record.
const RANK_SET: u64 = 0xC944_1974_E6FA_0BD7;
const STAT_SET: u64 = 0x6A19_A111_5B22_0A20;
const RELATION_SET: u64 = 0xE511_D254_B392_363D;
const RELATION_GRADE: u64 = 0x3F29_BC09_7139_E9E0;
const RELATION_GET: u64 = 0x90E7_41FD_01D3_9097;
const CRIMINAL_SCORE: u64 = 0x4FA3_A918_D3A6_2600;
const CRIMINAL_LEVEL: u64 = 0x6FD0_83FF_CF8D_1155;
const CRIMINAL_STATE: u64 = 0x8E7E_5529_D775_CC9F;
const CRIMINAL_RESET: u64 = 0xB99B_A0E3_611E_FFBB;
const CRIMINAL_TRANSITION: u64 = 0x7085_16B9_C4A3_3070;
/// The two characters' ids, their scopes and the four attribute items
/// (CptnTrainer's `player_progress`).
const CHARACTERS: [u64; 2] = [0x2FE5_AF54, 0x257E_5BAC];
/// The four protagonist hashes the CE table's criminal status writes
/// (its two extra hashes answer "not this character" on CRIMINAL_LEVEL).
const PROTAGONISTS: [u64; 4] = [0x072B_3FF4, 0x257E_5BAC, 0xD058_819F, 0x2FE5_AF54];
/// GET_TEMPERAMENT_SCORE: the criminal record's float score, read back
/// as bits (the CE table's fn_get_ts).
const TEMPERAMENT_SCORE_GET: u64 = 0xDBC5_FD94_E329_B1B7;
/// WEAPON::GET_CURRENT_PED_WEAPON (Ped, Hash*, int slotIndex, BOOL
/// doDeadCheck): the weapon in hand's hash through a pointer slot.
const GET_CURRENT_PED_WEAPON: u64 = 0x465F_E2AB_C578_1BB4;
/// The CE table's per-weapon damage modifier (Ped, Hash, float): scales
/// the weapon in hand's damage; 1.0 is the title's own.
const SET_WEAPON_DAMAGE_MODIFIER: u64 = 0x8260_8733_2247_0EBB;
/// MISC::SET_TIME_SCALE (float): the CE table's slow motion — the clock
/// hook is not needed for it.
const SET_TIME_SCALE: u64 = 0xAF7A_B7A9_697D_509F;
/// The CE table's first-person camera toggle (BOOL).
const SET_FIRST_PERSON: u64 = 0xF800_DCFF_50A3_EC2B;
/// The FoW layer hash the CE table's map reveal passes
/// (SET_MINIMAP_FOW_REVEAL_COORDINATE's Hash argument).
const FOW_LAYER_CE: u64 = 0x3654_8962;
const SCOPES: [u32; 2] = [0xB363_4B85, 0x2535_0E5C];
const ATTRIBUTE_ITEMS: [u32; 4] = [0x9DCA_FF51, 0xBCE5_4899, 0x5370_CE85, 0x3FCF_821A];
/// Weapon natives (CptnTrainer's `game_features`): does the ped have
/// the weapon, is the weapon valid (DOES_ENTITY_EXIST is declared
/// above, with the other entity natives).
const HAS_PED_GOT_WEAPON: u64 = 0x770B_D743_7213_4FD0;
const IS_WEAPON_VALID: u64 = 0xA30C_CB4C_6C83_8EE9;
/// WEAPON::REMOVE_WEAPON_FROM_PED, the scarlett native table's
/// `Entity ped, Hash weapon, BOOL p2` handler: empties a weapon slot
/// before a grant — the title's slots hold one item each, so an owned
/// weapon makes the acquisition request refused.
const REMOVE_WEAPON_FROM_PED: u64 = 0x0C19_3C41_D7E5_3FD3;
/// WEAPON::_REMOVE_PED_WEAPONS_OF_TYPE `(ped, carry class)`: the
/// title's own remove transaction for the first carried weapon of a
/// carry class — removed, not dropped and not stored: nothing lands
/// on the ground and no copies pile up in the inventory. Only weapons
/// on the body are touched. The classes: 2 handguns, 3 long guns,
/// 1 the one-of-a-kind slot.
const REMOVE_PED_WEAPONS_OF_TYPE: u64 = 0xEA2B_B989_24C1_1E6C;
/// INVENTORY::SET_INVENTORY_ITEM_COUNT (`Entity ped, Any item, int
/// count`): "Any item" is probably an inventory item object, not a
/// weapon hash — passing the hash crashed the title, so the constant
/// stays unused until the item layout is verified.
#[allow(dead_code)]
const SET_INVENTORY_ITEM_COUNT: u64 = 0xEE18_9281_A02E_1E0F;
/// The unnamed native that submits a weapon through the title's own
/// equip flow (scarlett analysis `weapon-acquisition-scarlett.md`):
/// script args are the ped GUID, a 48-byte request (weapon key at
/// request +0x10, config key +0x14, quantity mode +0x18, quantity
/// +0x1C) and two async-result slots. Its async-result contract is not
/// fully known — calling it with zeroed slots crashed the title, so
/// the constant stays unused until the layout is verified.
#[allow(dead_code)]
const GIVE_WEAPON_NATIVE: u64 = 0xF6B9_0B9A_3B4F_8493;
/// LAW::SUPPRESS_CRIME_THIS_FRAME: crimes are not reported this frame —
/// per frame, it is what keeps the law from ever dispatching.
const SUPPRESS_CRIME_THIS_FRAME: u64 = 0x2A82_8C76_87AE_881B;
/// The [WIP] natives, every hash read off CptnTrainer's named tables.
const SET_ALL_RANDOM_PEDS_FLEE_THIS_FRAME: u64 = 0xD0E2_14F5_2A3E_6759;
const MODIFY_VEHICLE_TOP_SPEED: u64 = 0x8B35_3295_CA52_6C73;
const SET_VEHICLE_FORWARD_SPEED: u64 = 0x60ED_0918_0606_D50B;
const SET_VEHICLE_TYRES_CAN_BURST: u64 = 0xCAEF_901A_142F_5B16;
/// MAP::SET_MINIMAP_FOW_REVEAL_COORDINATE: the fog-of-war reveal —
/// "Reveal map" reveals a grid of them.
const SET_MINIMAP_FOW_REVEAL_COORDINATE: u64 = 0xA991_3491_8CCB_7BFD;
/// MAP::GET_MINIMAP_IS_FOW_REVEALED: is one fog cell open already —
/// the CE table asks it before every reveal and skips the open ones.
const GET_MINIMAP_IS_FOW_REVEALED: u64 = 0x7F9A_A903_4D23_A7FB;
/// MAP::_SET_MINIMAP_FOW_SHOULD_UPDATE: the fog's updates on or off,
/// with a style hash (0 for all).
const SET_MINIMAP_FOW_SHOULD_UPDATE: u64 = 0x0815_AC2C_9CD5_5EF4;
/// MAP::SET_MINIMAP_HIDE_FOW: the whole fog lifted at once — kept for
/// builds where the title registers it under a known hash (it is not
/// in this build's named table, so it is skipped there).
const SET_MINIMAP_HIDE_FOW: u64 = 0x1B95_E258_670B_3C14;
/// GET_CLOSEST_VEHICLE: a place (two slots), a radius, a model hash and
/// flags; the nearest vehicle's reference, whatever spawned it.
const GET_CLOSEST_VEHICLE: u64 = 0xC9BA_E7E4_AD0B_A2FC;
/// GET_PED_NEARBY_PEDS: the ped, a managed-array answer (eight cells of
/// buffer), -1 — Kerosene's enumeration, the title's own nearby list.
const GET_PED_NEARBY_PEDS: u64 = 0x8173_B594_DC07_0A03;
/// GET_PED_NEARBY_VEHICLES: the ped and the buffer — same answer shape.
const GET_PED_NEARBY_VEHICLES: u64 = 0x05DE_F27D_3007_9634;
/// GET_CLOSEST_PED: the ring sampling's fallback probe.
const GET_CLOSEST_PED: u64 = 0x5880_7E9B_3CC5_4789;
/// REQUEST_MODEL / HAS_MODEL_LOADED: the spawn machines' streaming.
const REQUEST_MODEL: u64 = 0x9DB9_03CF_05D7_01C5;
const HAS_MODEL_LOADED: u64 = 0x622A_2E49_ED7C_4747;
/// ENTITY::GET_ENTITY_MODEL (CptnTrainer's `entity_model`): the
/// candidate's model key — the settle's proof when the
/// closest-vehicle search is unfiltered. VEHICLE::IS_VEHICLE_MODEL is
/// not in this build's natives (the settle logged it missing on every
/// try), so the model is read and compared instead.
const ENTITY_MODEL: u64 = 0x6DEF_2C9A_2589_560C;
/// ENTITY::DOES_ENTITY_EXIST: an entity's reference (two slots); the
/// spawn settle tries the spawn call's answer as the fresh vehicle.
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
/// ENTITY::GET_ENTITY_FORWARD_VECTOR: the entity's way, a Vector3 —
/// where "in front of the player" is for the spawn settle.
const GET_ENTITY_FORWARD_VECTOR: u64 = 0xA44F_6468_DBED_263F;
/// GET_BLIP_FROM_ENTITY / REMOVE_BLIP / _REMOVE_COP_BLIP_FROM_PED: live map
/// marker cleanup for a vehicle and the player's cop marker.
const GET_BLIP_FROM_ENTITY: u64 = 0x4292_902F_92D3_BE57;
const REMOVE_BLIP: u64 = 0xB855_5AB5_0D3C_3625;
const REMOVE_COP_BLIP_FROM_PED: u64 = 0x908F_D97A_BB8E_CB62;
/// SET_VEHICLE_DOORS_LOCKED (status 1 is the studio's "unlocked"), its
/// all-players and per-ped forms, and the wanted-level influence switch:
/// what a stripped vehicle gets.
const SET_VEHICLE_DOORS_LOCKED: u64 = 0xF8A2_AA26_6908_7595;
const SET_VEHICLE_DOORS_LOCKED_FOR_ALL_PLAYERS: u64 = 0x56B7_0723_DC7E_6882;
const SET_VEHICLE_DOORS_LOCKED_FOR_PED: u64 = 0x88EA_2F09_E464_074E;
const SET_VEHICLE_INFLUENCES_WANTED_LEVEL: u64 = 0x02AF_E25D_3E7B_D0BF;
/// The animpostfx stacks by index and a postfx's strength: the "no
/// vignette" toggle zeroes every stack's strength it finds (an
/// experiment — whether the title's vignette is one of them is what
/// playing tells).
const ANIMPOSTFX_GET_STACKHASH: u64 = 0x6E00_3264_7BD3_336B;
const SET_ANIMPOSTFX_STRENGTH: u64 = 0xA4D4_8DB9_354B_22D2;
/// SET_ENTITY_ALPHA (CptnMath): the entity's opacity, 255 opaque; the
/// see-through toggle sits at 110.
const SET_ENTITY_ALPHA: u64 = 0xE261_8458_F208_96D4;
/// RESET_ENTITY_ALPHA (CptnMath): the title's own restore — its release
/// path is cleaner than forcing 255 back.
const RESET_ENTITY_ALPHA: u64 = 0xB886_2654_8BB4_610B;
/// SET_RAGDOLL_BLOCKING_FLAGS / CLEAR_RAGDOLL_BLOCKING_FLAGS (CptnMath's
/// unflinching): hits, bumps and blasts no longer stagger the ped.
const SET_RAGDOLL_BLOCKING_FLAGS: u64 = 0x988D_727B_D996_A138;
const CLEAR_RAGDOLL_BLOCKING_FLAGS: u64 = 0x302F_F5B4_2792_EFE0;
/// Every ragdoll block the title knows (CptnMath's ALL_RAGDOLL_BLOCKS).
const ALL_RAGDOLL_BLOCKS: u64 = 0x2_F7F7;
/// The ped's per-damage-type multiplier (Z-ROX's layout, as chiev-vi
/// uses it): (ped, type, factor), type 10 being the fall. The hash used
/// before it (0x904A2993EA9F3327) is the ped's emissive scale on this
/// build — no fall damage did nothing.
const SET_PED_DAMAGE_TYPE_MULTIPLIER: u64 = 0x3E81_CFC1_C023_3E07;
const DAMAGE_FALL: u64 = 10;
/// VI_CHARGE_SPECIAL_ABILITY (ped, ability type 0 or 1, amount, two
/// flags): fills the Focus meter with the first flag set (chiev-vi).
const VI_CHARGE_SPECIAL_ABILITY: u64 = 0x8C63_A232_9E25_363C;
/// SET_ENTITY_PROOFS (the ped's damage immunities): a bit set and whether
/// those bits go on or off — chiev-vi's call. Which bit is which is not
/// known, so every bit moves together. (A 0 in the last slot turned
/// nothing on.)
const SET_ENTITY_PROOFS: u64 = 0x9076_F447_0511_F663;
const ALL_PROOFS: u64 = 0x7FFF_FFFF;
/// RESET_ALL_VEHICLE_DIRT (CptnMath's always clean): every dirt layer —
/// dirt, mud, inside, wet — gone in one call, kept up while the toggle
/// is on (their CAR_CLEAN slow tick).
const RESET_ALL_VEHICLE_DIRT: u64 = 0x64F3_F111_0638_A77E;
/// ENABLE_WEAPON_SELECTION (CptnMath's weapons anywhere): the ped may
/// draw where the title holsters — the second half of theirs
/// (DISABLE_PLAYER_FIRING off) is the firing lock the title manages.
const ENABLE_WEAPON_SELECTION: u64 = 0xF3EC_1BE5_8156_9450;
/// CptnMath's weapons-anywhere check (worldsmith, GPL-3.0-or-later): the
/// selection is only re-enabled when the title disabled it.
const IS_WEAPON_SELECTION_DISABLED: u64 = 0x1DCC_2C16_FEAF_F6BF;
/// CptnMath's DISABLE_PLAYER_FIRING(false) — the firing lock's release.
const DISABLE_PLAYER_FIRING: u64 = 0x2A06_0376_D68F_6D60;
/// CptnMath's wanted-ceiling global: an i32 at base + this, written
/// directly when the native answer does not stick.
const MAX_WANTED_GLOBAL_RVA: usize = 0x0a02_06cc;
/// SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT (CptnMath's unflinching, second
/// half): other peds crashing into you no longer knock you over.
#[allow(dead_code)]
const SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT: u64 = 0x16F5_45DA_2066_C11A;
/// Skip cutscenes (CptnMath, worldsmith by worldsmithh GPL-3.0-or-later):
/// the playing check, the faded check (the game may load behind a black
/// screen — never inject then), the control-value injector and the skip
/// input's id.
const IS_CUTSCENE_PLAYING: u64 = 0x5729_0336_25ED_A6F2;
const IS_SCREEN_FADED_OUT: u64 = 0x20D0_07B8_0AB8_D37F;
const SET_CONTROL_VALUE_NEXT_FRAME: u64 = 0x045C_4FA1_175D_A798;
const INPUT_SKIP_CUTSCENE: u64 = 0xCDC4_E4E9;
/// GRAPHICS::PHOTO_MODE_THIS_FRAME (CptnMath's hide HUD): the HUD is not
/// drawn this frame — every frame while the toggle is on. Clean footage
/// for the recorder.
const PHOTO_MODE_THIS_FRAME: u64 = 0x21A3_A404_2A77_F3DC;
/// GET_VEHICLE_PED_IS_USING's reference: the vehicle the player is
/// driving or climbing into (CptnMath's speedometer source).
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
/// GET_ENTITY_SPEED's reference: the entity's speed in m/s.
const GET_ENTITY_SPEED: u64 = 0x5ACC_207E_0494_5AEF;
/// GET_VEHICLE_ESTIMATED_MAX_SPEED's reference: the model's top speed,
/// IS_FIRST_PERSON_CAMERA_ACTIVE's reference: the dashboard already
/// shows the speed there, so the gauge hides (CptnMath's check).
const IS_FIRST_PERSON_CAMERA_ACTIVE: u64 = 0xE391_F2AC_5DB3_E2CB;
/// CptnMath's ESP: the camera matrix's owner block and the render
/// size's, as image offsets (their build's offsets — this image).
const ESP_CAMERA_RVA: usize = 0x0A02_CF40;
const ESP_RENDER_SIZE_RVA: usize = 0x092D_7924;
/// The classification natives of CptnMath's ESP.
const IS_PED_A_COP: u64 = 0xCC53_2654_BF7A_E433;
const IS_PED_IN_COMBAT: u64 = 0x9959_D871_B7A6_0E03;
const GET_RELATIONSHIP_BETWEEN_PEDS: u64 = 0xF150_8EDE_145A_52C5;
const IS_LAW_ENFORCEMENT_VEHICLE: u64 = 0x1A22_2320_871F_DED3;
const IS_PED_IN_VEHICLE: u64 = 0xD864_4624_5C11_B5F8;
/// CptnMath's super strength: the melee target and the hit's proof.
const GET_MELEE_TARGET_FOR_PED: u64 = 0xED68_02C6_E75C_1611;
const HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY: u64 = 0xEEBC_5379_8491_8413;
const APPLY_FORCE_TO_ENTITY_CENTER_OF_MASS: u64 = 0xACCB_24C8_CE25_8313;
/// The sandbox and physics controls (Kerosene's and chiev-vi's shapes,
/// hashes from ScriptHook VI's native table of this build).
/// SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT's reference: knocked down by
/// another ped, on or off (the super jump's protection).
/// SET_RAGDOLL_BLOCKING_FLAGS / CLEAR_RAGDOLL_BLOCKING_FLAGS: the ragdoll
/// causes blocked, and cleared again (0x3FFFF less bit 12, Kerosene's mask).
/// CLEAR_PED_TASKS_IMMEDIATELY: the ped's tasks dropped at once — the
/// high-fall flailing after a super jump's touchdown.
const CLEAR_PED_TASKS_IMMEDIATELY: u64 = 0x834C_DF67_555C_B075;
/// GET_ENTITY_UPRIGHT_VALUE's reference: 1 upright, 0 flat.
/// SET_ENTITY_CAN_BE_DAMAGED: verified against the 1.0.2.1 native table.
const SET_ENTITY_CAN_BE_DAMAGED: u64 = 0x46F1_79E0_F2F9_2ADD;
const APPLY_FORCE_TO_ENTITY: u64 = 0xCCC0_F63B_0EA1_70A2;
const GET_ENTITY_SPEED_VECTOR: u64 = 0x95BE_623A_0D24_F67E;
const IS_ENTITY_IN_AIR: u64 = 0xB68D_FF49_7791_C813;
const IS_ENTITY_IN_WATER: u64 = 0x53BB_98DC_221A_3EDA;
const IS_PED_JUMPING: u64 = 0xFF5F_4068_3125_43A6;
const IS_PED_ON_FOOT: u64 = 0x4C80_A64D_FE01_1982;
const IS_PED_SWIMMING: u64 = 0xED6A_4B3D_621C_D89C;
const IS_PED_RAGDOLL: u64 = 0xA7E3_A4AA_B81B_1688;
const IS_PED_FALLING: u64 = 0x0E3B_205C_046D_5EFD;
const IS_PED_CLIMBING: u64 = 0xB740_19DC_AC17_34B0;
const SET_PED_INTO_VEHICLE: u64 = 0x61E3_F9C2_08A4_F29D;
const GET_PED_IN_VEHICLE_SEAT: u64 = 0x8F49_AC99_44BF_22DD;
const SET_VEHICLE_BURNOUT: u64 = 0x59D3_075D_3CDA_5945;
const SET_VEHICLE_DOOR_BROKEN: u64 = 0x5E39_287F_6999_30DF;
const SET_VEHICLE_STEER_BIAS: u64 = 0x1611_B03C_7B25_51EE;
const SET_VEHICLE_GRAVITY: u64 = 0x588A_DBCC_60B3_3179;
const GET_GAME_TIMER: u64 = 0x582C_0998_B098_1713;
/// The weather natives (Kerosene's weather rewrite, 0.9.2, verified
/// against this build's native table). SET_WEATHER_TYPE takes seven
/// cells — hash, now, persist, overTime, seconds, flags, p6; now and
/// persist together force the type and stop the cycle, flags bit 1
/// switches the clouds at once. Anything less is the cycle jump that
/// made picked weathers drift away.
const SET_WEATHER_TYPE: u64 = 0x01F6_A4A5_A6E8_B0E5;
const CLEAR_WEATHER_TYPE_PERSIST: u64 = 0xECE1_B516_27A2_01A3;
const SET_RANDOM_WEATHER_TYPE: u64 = 0x1354_C38D_91A5_8041;
const SET_WEATHER_TYPE_FROZEN: u64 = 0x247E_EB50_28B5_3208;
const GET_PREV_WEATHER_TYPE_HASH_NAME: u64 = 0x4358_CD16_B414_BD51;
const GET_NEXT_WEATHER_TYPE_HASH_NAME: u64 = 0x09D5_557C_AEFD_E2C9;
/// The rain and snow visuals come only from the timecycle: a weather's
/// precipitation module as the script modifier — SET_RAIN stores a
/// value nothing visible reads. One script modifier at a time.
const SET_TRANSITION_TIMECYCLE_MODIFIER: u64 = 0x0B7E_27F3_006D_85F6;
const SET_TIMECYCLE_MODIFIER_STRENGTH: u64 = 0x3AB3_C0C8_0248_B363;
const GET_TIMECYCLE_MODIFIER_INDEX: u64 = 0x6C1D_4C2C_58FA_C6BD;
const CLEAR_TIMECYCLE_MODIFIER: u64 = 0x29CB_6E04_F1C0_B50D;
const SET_WIND_SPEED: u64 = 0x23FB_5660_2FF3_D27D;
const FORCE_LIGHTNING_FLASH: u64 = 0xAEF0_5F7F_C962_4A4D;
const SET_RAIN: u64 = 0xD97C_F029_E6C2_03FA;
/// The snow level: worked out every frame as `override >= 0 ? override
/// : blend(prev.Snow, next.Snow)`, the override a float the game starts
/// at -0.01 and never changes. No native sets it — the one validated
/// memory write of the weather, the reader's prologue checked first
/// (Kerosene's shape, same build).
const SNOW_READER_RVA: usize = 0x01F6_D020;
const SNOW_OVERRIDE_RVA: usize = 0x0AB4_6408;
/// chiev-vi's time-mode flag (their VI_TIME_SCALE_MAX_MODE): the title
/// clamps the time scale at 1.0 unless this dword is 1 — the reason
/// Slow motion never went past normal speed. The reader's prologue is
/// validated byte for byte before the first write, the wallet's
/// discipline (cmp dword [rip+disp], 0 — the displacement resolves to
/// the flag itself, checked against the reference executable).
const TIME_MODE_RVA: usize = 0x0AB7_78B0;
const TIME_MODE_READER_RVA: usize = 0x03E9_57CA;
const TIME_MODE_READER_BYTES: [u8; 7] = [0x83, 0x3D, 0xDF, 0x20, 0xCE, 0x06, 0x00];
/// 0 unchecked, 1 the reader matched, 2 it did not.
static TIME_MODE_STATE: AtomicUsize = AtomicUsize::new(0);
/// Whether the last write engaged the flag (it is put back when the
/// rate comes down, never left claimed).
static TIME_MODE_ON: AtomicBool = AtomicBool::new(false);

const SNOW_READER_BYTES: [u8; 12] = [
    0x48, 0x83, 0xEC, 0x28, 0xC5, 0xFA, 0x10, 0x05, 0xDC, 0x93, 0xBD, 0x08,
];
/// CptnMath's vehicle unit controls and autopilot.
const SET_VEHICLE_DOOR_OPEN: u64 = 0x5B98_DBED_AAF3_1C6D;
const SET_VEHICLE_DOORS_SHUT: u64 = 0xA4EE_0DA5_5B00_329B;
const GET_VEHICLE_DOOR_ANGLE_RATIO: u64 = 0x098A_5D55_219F_EBD4;
const TASK_VEHICLE_DRIVE_TO_DESTINATION: u64 = 0xEBCA_BA7C_80DB_E5F2;
/// CptnMath's autopilot: 30 m/s, the careful driving style.
const AUTOPILOT_SPEED: f32 = 30.0;
const AUTOPILOT_STYLE: u64 = 0x0010_4017;
/// CptnMath's body-switching: become the nearest person and back.
const CHANGE_PLAYER_TO_PED: u64 = 0x0AB7_68C9_0340_657C;
const GET_PLAYER_INDEX: u64 = 0x26A8_372B_B81C_7A4F;
/// PLAYER::GET_ENTITY_PLAYER_IS_FREE_AIMING_AT: Kerosene's fallback
/// when the camera probe finds no entity — the thing the aim itself
/// is on (their shotEntity).
const GET_ENTITY_FREE_AIMING_AT: u64 = 0xF47C_F152_597E_83EE;
const IS_PLAYER_SWITCH_IN_PROGRESS: u64 = 0xAD68_86E2_12DF_34E0;
const CHARACTER_IS_SWITCHING: u64 = 0xDDDB_538E_4C47_4272;
const IS_PED_HUMAN: u64 = 0x566D_8862_467F_F9E2;
const GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS: u64 = 0x4F1E_D7B7_E766_0CD7;
const GET_PERSCHAR_INDEX_FROM_PED_INDEX: u64 = 0xC2AF_EF69_CD5E_1C47;
const GET_PERSCHAR_INFO_HASH: u64 = 0xE14D_40F7_F7B2_B95D;
/// PERSCHAR::_CREATE_PERSISTENT_CHARACTER and _GET_PERSCHAR_PED_INDEX
/// (the same native database): CptnMath's bodyshape fallback — the
/// persistent record knows which ped is its character even when the
/// hash natives answer nothing for the ped being played.
const CREATE_PERSISTENT_CHARACTER: u64 = 0x9A7C_26AE_B089_1C98;
const GET_PERSCHAR_PED_INDEX: u64 = 0x9351_E011_CE38_F58E;
/// The story characters body shaping is allowed on (CptnMath's
/// kJasonHash / kLuciaHash): anyone else — a swapped model above all —
/// is never shaped.
const PERSCHAR_JASON: u64 = 0x072B_3FF4;
const PERSCHAR_LUCIA: u64 = 0xD058_819F;
const HAS_ROUTE_IN_GPS_SLOT: u64 = 0xA622_71C0_366E_CBA9;
/// CptnMath's auto-skip: down or arrested, the fail screen's skip
/// option pressed for you (the game offers it from the third fail).
const IS_PLAYER_BEING_ARRESTED: u64 = 0x9C3A_7C8B_37E7_C516;
const INPUT_GAME_MENU_OPTION: u64 = 0xFBD7_B3E6;
/// CptnMath's riot.
const GIVE_WEAPON_COLLECTION: u64 = 0x338D_A2FB_7665_FB50;
const TASK_COMBAT_PED: u64 = 0xF845_3B7B_0E99_1B7B;
/// SET_CURRENT_PED_WEAPON / SET_BLOCKING_OF_NON_TEMPORARY_EVENTS /
/// SET_PED_COMBAT_ATTRIBUTES / the unarmed weapon hash — the zombie
/// mode's set (Kerosene's sandbox).
const SET_CURRENT_PED_WEAPON: u64 = 0xAB68_83F3_5209_6D4D;
const SET_BLOCKING_OF_NON_TEMPORARY_EVENTS: u64 = 0x9268_240B_6075_56B2;
const SET_PED_COMBAT_ATTRIBUTES: u64 = 0xF86A_1FE6_6088_6B8C;
const GET_DEFAULT_UNARMED_WEAPON: u64 = 0x12D1_91DE_F700_EF66;
const SET_PED_KEEP_TASK: u64 = 0xF043_FD10_68E2_C789;
/// CptnMath's people.rs set: blocking non-temporary events off and the
const IS_ENTITY_A_MISSION_ENTITY: u64 = 0xB24B_442E_EC7E_6F09;
/// CptnMath's teleport-to-objective and nuke: the mission route's end
/// query and the explosion.
const GET_ROUTE_END: u64 = 0x249A_764B_1F46_92DB;
/// CptnMath's scriptspawn: peds come into the world through the
/// title's own script task system — the task type and its create
/// command, the pin and unpin that hold a task while it completes.
const PED_TASK: u64 = 0x50C4_00F3_3D4A_0D55;
/// The object creation task type (Kerosene's spawn.cpp — Kyuhl's
/// object creation, their pull request #106), and VI_CREATE_OBJECT_ASYNC
/// itself. The ped machine's shape serves them unchanged.
const OBJECT_TASK: u64 = 0x5A67_CA80_1EB4_3EC7;
/// The vehicle creation task's type token and the async create native
/// (vicehook/docs/SPAWNING.md, as Kerosene's vspawn uses them): the
/// machine is the object one's shape, the cells the game's own.
const VEHICLE_TASK: u64 = 0xB160_382E_3F59_FF92;
const CREATE_VEHICLE: u64 = 0xE964_9529_58DE_F7B3;
const CREATE_OBJECT: u64 = 0xB5D9_3148_0F97_5EE7;
/// ENTITY::GET_ENTITY_ROTATION / SET_ENTITY_ROTATION — the spooner's
/// turn rows. On this build the entity rotations are radians
/// (Kerosene's spooner notes); the pages think in degrees.
const GET_ENTITY_ROTATION: u64 = 0x3CD3_4B70_1F63_5079;
const SET_ENTITY_ROTATION: u64 = 0x0121_BBE1_6337_CEB2;

// Kerosene's and chiev-vi's proven one — VI_CREATE_PED_ASYNC, the
// 14-cell create — not the 13-cell FROM_MODEL variant this constant
// first named (theirs never finished, the references' own notes).
const CREATE_PED: u64 = 0x84FA_C91E_D5FE_7B56;
const TASK_PIN_RVA: u64 = 0x0381_A110;
const TASK_UNPIN_RVA: u64 = 0x0205_D410;
/// The bodyguards' soldier model and the dismissal's delete.
const SOLDIER_MODEL: u64 = 0x3fdc_a8bf_d9f8_00ae;
const DELETE_PED: u64 = 0x066C_9A3A_33F1_0EBF;
/// CptnMath's dismissal sequence (worldsmith by worldsmithh,
/// GPL-3.0-or-later): out of the player's group, the guards' tasks
/// cleared with their scenario hash, the ped's own reset.
const GROUP_REMOVE: u64 = 0xF304_3095_112D_FF9F;
const GUARD_TASKS_CLEAR: u64 = 0x8D79_96B6_1B2A_921B;
const GUARD_RESET: u64 = 0xBF11_3FA5_B6CE_F325;
/// CptnMath's six stars: the wanted ceiling is a native away.
const SET_MAX_WANTED_LEVEL: u64 = 0x11DC_91E6_D75B_42D3;
/// PLAYER::_SET_MAX_WANTED_LEVEL_2: despite the name, the wanted
/// SCORE's ceiling, not a level. The title caps the score one point
/// under the sixth star's threshold (17011), so a raise to 6 stops at
/// 5 unless the score cap is lifted with the level cap — what the
/// title's own scripts do when it grants the sixth star itself.
const SET_MAX_WANTED_LEVEL_2: u64 = 0xEA51_341D_1592_1F32;
/// The score cap the sixth star needs: comfortably over its 17011
/// threshold, the same value the title's scripts pass.
const SIX_STAR_SCORE_CAP: u64 = 20000;
/// The powertrain's first immobilizer switch (bit 13 of the flags):
/// FALSE clears it, and the "Clone Key" demand with it — a modern car
/// not bought asks for the Key Cloner before its engine starts, and
/// the lock state (SET_VEHICLE_DOORS_LOCKED, declared with the vehicle
/// natives) plus these two bits are what stops it.
const IMMOBILIZER_A: u64 = 0xE0EF_4FFB_6A7C_23C7;
/// The powertrain's second immobilizer switch (bit 12): FALSE clears it.
const IMMOBILIZER_B: u64 = 0xEF71_85CF_3B34_C7C6;
/// CptnMath's continuous car care: auto-repair is the fix native, the
/// always-clean is the dirt reset, the decals and the four levels at 0.
const REMOVE_DECALS_FROM_VEHICLE: u64 = 0x28D1_EA2E_EAD3_4512;
const SET_VEHICLE_MUD_LEVEL: u64 = 0x9B34_CD75_B2EA_1B68;
const SET_INTERIOR_DIRT_LEVEL: u64 = 0x5575_CDEB_38C8_B5A0;
const SET_VEHICLE_WET_LEVEL: u64 = 0x9042_E078_A554_4F60;
/// CptnMath's fly/jetpack: gravity off and the camera-rot-directed
/// velocity — different from noclip in that physics and collisions
/// stay live, the ped really flies.
const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;
/// CptnMath's story-killable: the persistent-character chain — the
/// ped's perschar index, the character's hash, the protection flag.
const SET_PERSCHAR_CAN_BE_KILLED: u64 = 0x74F8_B4CE_E63F_4C87;
/// CptnMath's ped spawner: the copy-nearest model lookup and the
/// validity checks, the named story characters.
const IS_MODEL_VALID: u64 = 0xF848_F103_C6D3_7271;
const IS_MODEL_A_PED: u64 = 0x292E_8225_3C0F_6216;
const TASK_STAND_STILL: u64 = 0x126C_E6A6_6E64_1EC1;
const MANDY_MODEL: u64 = 0x9546_0bfd_b390_7738;
const VICKI_MODEL: u64 = 0x6307_3d1e_e4a0_783a;
/// CptnMath's skip checkpoint: the mission script event, submitted
/// through the event type's record.
const MISSION_EVENT_TYPE: u64 = 0xB73A_81DD_DB2C_9477;
const SKIP_STAGE: u64 = 4;
const SUBMIT_SCRIPT_EVENT: u64 = 0xE220_C232_4E22_7F3C;
const GET_ID_OF_THIS_THREAD: u64 = 0x9410_969F_AAAD_A3CB;
/// CptnMath's personal vehicle: the car put back on its wheels.
const SET_ON_GROUND_PROPERLY: u64 = 0xFE1F_80AD_8D9C_CCDA;
/// CptnMath's TASK_ENTER_VEHICLE (their escort's get-in): ped, vehicle,
/// timeout ms, seat (-1 driver), speed, flags (1 = warp in).
/// CptnMath's punch: away at 18 m/s, up at 7.
const PUSH: f32 = 18.0;
const LIFT: f32 = 7.0;
/// The classification bits of CptnMath's ESP tags.
const ESP_POLICE: u8 = 1;
const ESP_HOSTILE: u8 = 2;
const ESP_DEAD: u8 = 4;
/// CptnMath's no black bars: the letterbox kill switch is a byte of the
/// title's data, re-armed every frame. The RVAs are the larp build's —
/// the code at LETTERBOX_OFF (`mov byte [rip+x], 1; ret` aiming at the
/// switch) is verified before the first write; another build no-ops.
const LETTERBOX_OFF: usize = 0x0323_8F10;
const LETTERBOX_KILL: usize = 0x0801_2A29;
/// CptnMath's fast run: the ped component resolver of the larp build
/// (verified by its first eight bytes), the run multiplier's offset in
/// the component, and the x1.5 they hold it at.
const PED_COMPONENT_51: usize = 0x04DA_6540;
const PED_COMPONENT_51_CODE: [u8; 8] = [0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D];
/// CptnMath's tracker removal (worldsmith by worldsmithh, GPL-3.0-or-later):
/// the vehicle component resolver, the mod-list removal and the look
/// rebuild of the larp build, each verified by its first bytes — another
/// build no-ops. The slot lookup CptnMath calls between them is a
/// byte-verified identity on this build (`mov [rdx], ecx; ret`), so the
/// def's own key is the removal slot. The tracker's slot and the advanced
/// tracker's item hash are CptnMath's constants.
const VEH_COMP_OF: usize = 0x04E6_8150;
const VEH_COMP_OF_CODE: [u8; 8] = [0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D];
const VEH_MOD_REMOVE: usize = 0x0046_91A0;
const VEH_MOD_REMOVE_CODE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
const VEH_MOD_REBUILD: usize = 0x0082_C970;
const VEH_MOD_REBUILD_CODE: [u8; 8] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41];
const TRACKER_SLOT: u32 = 0x8C57_0222;
const ADVANCED_TRACKER: u32 = 0xBCD8_A25F;
const RUN_MULTIPLIER: usize = 0x1C0;
const FAST_RUN_MULT: f32 = 1.5;

/// The vehicle creation request's natives (CptnTrainer's
/// `vehicle_spawn.cpp`): MODEL_IS_VALID and MODEL_IS_VEHICLE gate the
/// key, MODEL_REQUEST asks the title to stream it, MODEL_LOADED says it
/// can be spawned, MODEL_RELEASE gives the request back, and
/// COLLISION_REQUEST prepares the drop spot. ENTITY_HEADING is the
/// ped's heading in radians, for the request's orientation.
const MODEL_IS_VALID: u64 = 0xF848_F103_C6D3_7271;
const MODEL_IS_VEHICLE: u64 = 0xD218_24F5_CAB0_9D98;
const MODEL_REQUEST: u64 = 0x9DB9_03CF_05D7_01C5;
const MODEL_LOADED: u64 = 0x622A_2E49_ED7C_4747;
const MODEL_RELEASE: u64 = 0xD742_B065_B526_9106;
const COLLISION_REQUEST: u64 = 0xAF2E_76B0_7C57_28E9;
const ENTITY_HEADING: u64 = 0x91D0_AAF8_3DCF_226A;
/// The creation request's two code addresses, as offsets in the image
/// (CptnTrainer's `vehicle_spawn.cpp`): the submit worker and the
/// entity's script GUID from its pool slot. The vehicle pool's owner
/// pointer is data at its own offset.
const VEHICLE_SPAWN_SUBMIT_RVA: usize = 0x04AB_E250;
const ENTITY_GUID_RVA: usize = 0x002A_6520;
/// The natives' own entity resolver: a script GUID pair in, the entity
/// pointer out. Used read-only for the speedometer's gearbox value.
const ENTITY_FROM_GUID_RVA: usize = 0x00D3_5050;
const ENTITY_FROM_GUID_CODE: [u8; 8] = [0x56, 0x48, 0x83, 0xEC, 0x20, 0xE8, 0x76, 0x22];
/// The cheat spawn system's own answer: the spawn completion callback
/// writes the fresh cheat vehicle's entity id into this global, and the
/// spawn function reads it to retire the previous cheat vehicle. The
/// spawn call itself is asynchronous — it submits a creation request
/// and returns before the vehicle exists — so this global's change is
/// the construction-completion signal the title itself publishes. All
/// of it is plain data: watched by memory read alone, no native ever
/// polls anything.
const CHEAT_SPAWNED_ID_RVA: usize = 0x06A9_3230;
/// The vehicle powertrain component resolver. Its component layout is
/// proven by the gearbox update itself and corroborated by Manual-6's
/// runtime instrumentation of the same build.
const POWERTRAIN_COMP_RVA: usize = 0x0505_6860;
const POWERTRAIN_COMP_CODE: [u8; 12] = [
    0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x04, 0x00,
];
/// Gearbox layout, proven by the decompiled gearbox update and range setter:
/// +0xD4 is the engaged index (0 reverse, negative neutral, positive forward)
/// and +0xE4 the number of gearbox indices including reverse. The embedded
/// gearbox object starts at +0x10: its setter treats +0xE4-1 as the maximum
/// index and clamps +0xD4/+0xDC into the selected range at +0xE8/+0xEC.
const POWERTRAIN_ENGAGED_GEAR: usize = 0xD4;
const POWERTRAIN_GEAR_COUNT: usize = 0xE4;
/// The vehicle engine component resolver. The dashboard calculation
/// proves the layout used below: +0xEC/+0xF0 are the power-source count
/// and array (stride 0x120), and entry +0x34 is angular velocity in
/// rad/s, converted to RPM by 9.549296.
const ENGINE_COMP_RVA: usize = 0x0505_72A0;
const ENGINE_COMP_CODE: [u8; 12] = POWERTRAIN_COMP_CODE;
const ENGINE_COUNT: usize = 0xEC;
const ENGINE_ENTRIES: usize = 0xF0;
const ENGINE_ENTRY_STRIDE: usize = 0x120;
const ENGINE_ENTRY_WEIGHT: usize = 0x98;
const ENGINE_ENTRY_TOP_RAD_S: usize = 0x70;
const ENGINE_ENTRY_RAD_S: usize = 0x34;
const RAD_S_TO_RPM: f32 = 9.549_296_5;

const VEHICLE_POOL_RVA: usize = 0x0ABB_E8C8;
/// The ped pool's owner block — the table's `addr_ped_pool`, same
/// layout as the vehicle pool's.
const PED_POOL_RVA: usize = 0x0ABB_6918;
/// The local ped's entity pointer — the table's `addr_local_ped`.
const LOCAL_PED_RVA: usize = 0x0AB5_6E38;
/// One of the menu's toggles, as the natives that turn it on and off. A
/// float argument is the f32's bits in the slot's low half, as the title's
/// handlers read their slots.
struct Flag {
    /// The menu item's id.
    id: &'static str,
    /// What the calls are made on.
    target: NativeTarget,
    /// The native and its arguments (after the target's slots) while on.
    on: (u64, &'static [u64]),
    /// The same while off (another hash when the on-call has no inverse,
    /// as the radio's).
    off: (u64, &'static [u64]),
    /// Whether `work` gives it to the title again while on: a ped or
    /// vehicle made anew loses what was set on the old one.
    keep: bool,
}

const F1: u64 = 1.0f32.to_bits() as u64;
const F0: u64 = 0.0f32.to_bits() as u64;
const F5: u64 = 5.0f32.to_bits() as u64;
const F30: u64 = 30.0f32.to_bits() as u64;
const F1000: u64 = 1000.0f32.to_bits() as u64;
const F100000: u64 = 100000.0f32.to_bits() as u64;

/// The menu's extra toggles. `player.fast_swim` and `player.fast_run` are
/// guesses at what the title's natives do with them: the move-rate
/// override for the swim, the scripted speed multiplier for the run.
static FLAGS: &[Flag] = &[
    Flag {
        id: "player.invisible",
        target: NativeTarget::Ped,
        on: (SET_ENTITY_VISIBLE, &[0]),
        off: (SET_ENTITY_VISIBLE, &[1]),
        keep: true,
    },
    Flag {
        id: "player.no_ragdoll",
        target: NativeTarget::Ped,
        on: (SET_PED_CAN_RAGDOLL, &[0]),
        off: (SET_PED_CAN_RAGDOLL, &[1]),
        keep: true,
    },
    Flag {
        id: "player.noiseless",
        target: NativeTarget::Ped,
        on: (SET_EVERYONE_IGNORE_PLAYER, &[1]),
        off: (SET_EVERYONE_IGNORE_PLAYER, &[0]),
        keep: true,
    },
    // CptnMath's six stars: the wanted ceiling itself, set once on
    // toggle (the title keeps it), back to the title's five when off.
    Flag {
        id: "player.stamina",
        target: NativeTarget::Ped,
        on: (SET_STAMINA_DEPLETION_MULTIPLIER, &[F0]),
        off: (SET_STAMINA_DEPLETION_MULTIPLIER, &[F1]),
        keep: true,
    },
    Flag {
        id: "player.long_breath",
        target: NativeTarget::Ped,
        on: (SET_PED_UNDERWATER_TIME_MULTIPLIER, &[F100000]),
        off: (SET_PED_UNDERWATER_TIME_MULTIPLIER, &[F30]),
        keep: true,
    },
    // Fast run and fast swim: the move blend ratio native blocked the
    // player's run and did not speed the swim up — greyed as WIP, not run.
    // Flag { id: "player.fast_run" / "player.fast_swim", ... } — disabled.
    Flag {
        id: "weapons.infinite_ammo",
        target: NativeTarget::Ped,
        on: (SET_PED_INFINITE_AMMO_ALL_WEAPONS, &[1]),
        off: (SET_PED_INFINITE_AMMO_ALL_WEAPONS, &[0]),
        keep: true,
    },
    Flag {
        id: "weapons.no_reload",
        target: NativeTarget::Ped,
        on: (SET_PED_INFINITE_AMMO_CLIP, &[1]),
        off: (SET_PED_INFINITE_AMMO_CLIP, &[0]),
        keep: true,
    },
    // The damage modifier native, not incendiary ammo: the menu's "fire"
    // hits harder while it is on.
    Flag {
        id: "weapons.fire",
        target: NativeTarget::Ped,
        on: (SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER, &[F5]),
        off: (SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER, &[F1]),
        keep: true,
    },
    // The CE table's first-person camera: a one-shot BOOL setter, not
    // kept up (the title manages the camera itself).
    Flag {
        id: "player.first_person",
        target: NativeTarget::Global,
        on: (SET_FIRST_PERSON, &[1]),
        off: (SET_FIRST_PERSON, &[0]),
        keep: false,
    },
    // The title's own explosive-ammo cheat crashes on this build: greyed
    // as WIP (see CRASHED), not run.
    // Flag { id: "weapons.explosive", ... } — disabled.
    // The focus meter is topped up on every keep-up: the concentration
    // never empties.
    Flag {
        id: "player.focus",
        target: NativeTarget::Ped,
        on: (SET_PLAYER_SPECIAL_ABILITY_METER, &[0, F1]),
        off: (SET_PLAYER_SPECIAL_ABILITY_METER, &[0, F1]),
        keep: true,
    },
    Flag {
        id: "vehicle.god",
        target: NativeTarget::Vehicle,
        on: (SET_VEHICLE_DAMAGE_ENABLED, &[0]),
        off: (SET_VEHICLE_DAMAGE_ENABLED, &[1]),
        keep: true,
    },
    // Fuel and nitro never burn: FUEL_KEEP tops the tank and the nitro up
    // on the title's thread (see `work`); the consumption scale alone did
    // not hold.
    Flag {
        id: "vehicle.seatbelt",
        target: NativeTarget::Ped,
        on: (SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE, &[0]),
        off: (SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE, &[1]),
        keep: true,
    },
    Flag {
        id: "world.moon_gravity",
        target: NativeTarget::Ped,
        on: (SET_PED_GRAVITY, &[0]),
        off: (SET_PED_GRAVITY, &[1]),
        keep: true,
    },
    // SUPPRESS_CRIME_THIS_FRAME's crime type: -1 asks the law to swallow
    // every report, so nothing ever dispatches. -2 matches nothing and
    // is the off call (suppression itself stops when the keep ends).
    Flag {
        id: "world.no_police",
        target: NativeTarget::Ped,
        on: (SUPPRESS_CRIME_THIS_FRAME, &[0xFFFF_FFFF, 0, 0, 0]),
        off: (SUPPRESS_CRIME_THIS_FRAME, &[0xFFFF_FFFE, 0, 0, 0]),
        keep: true,
    },
    Flag {
        id: "world.no_peds",
        target: NativeTarget::Global,
        on: (SET_PED_DENSITY_MULTIPLIER_THIS_FRAME, &[F0]),
        off: (SET_PED_DENSITY_MULTIPLIER_THIS_FRAME, &[F1]),
        keep: true,
    },
    // The bullet mods: no native of their own (the handler returns early,
    // `shot_rounds_tick` does the work).
    Flag {
        id: "weapons.explosive_ammo",
        target: NativeTarget::Ped,
        // Only for the menu's "is it there" check.
        on: (IS_PED_SHOOTING, &[]),
        off: (IS_PED_SHOOTING, &[]),
        keep: false,
    },
    Flag {
        id: "weapons.fire_ammo",
        target: NativeTarget::Ped,
        // Only for the menu's "is it there" check.
        on: (IS_PED_SHOOTING, &[]),
        off: (IS_PED_SHOOTING, &[]),
        keep: false,
    },
    // CptnMath's see-through me: the ped half transparent; 255 is opaque again.
    Flag {
        id: "player.see_through",
        target: NativeTarget::Ped,
        on: (SET_ENTITY_ALPHA, &[110, 0]),
        off: (SET_ENTITY_ALPHA, &[255, 0]),
        keep: true,
    },
    // CptnMath's unflinching: hits, bumps and blasts do not stagger the ped.
    Flag {
        id: "player.unflinching",
        target: NativeTarget::Ped,
        on: (SET_RAGDOLL_BLOCKING_FLAGS, &[ALL_RAGDOLL_BLOCKS]),
        off: (CLEAR_RAGDOLL_BLOCKING_FLAGS, &[ALL_RAGDOLL_BLOCKS]),
        keep: true,
    },
    // CptnMath's no fall damage: the scale alone, as their FALL toggle's
    // ped half (the defense-type modifier is the player half — one native
    // covers what playing meets).
    Flag {
        id: "player.no_fall_damage",
        target: NativeTarget::Ped,
        on: (SET_PED_DAMAGE_TYPE_MULTIPLIER, &[DAMAGE_FALL, F0]),
        off: (SET_PED_DAMAGE_TYPE_MULTIPLIER, &[DAMAGE_FALL, F1]),
        keep: true,
    },
    // CptnMath's damage proofs in one switch: bullets, fire and blasts
    // do not hurt. The granular per-type switches come with the
    // composed-mask work (see FEATURE-PORT.md).
    Flag {
        id: "player.damage_proofs",
        target: NativeTarget::Ped,
        on: (SET_ENTITY_PROOFS, &[ALL_PROOFS, 1]),
        off: (SET_ENTITY_PROOFS, &[ALL_PROOFS, 0]),
        keep: true,
    },
    // CptnMath's continuous vehicle care: the kept-up calls re-run every
    // minute of frames while on — the car you drive repairs itself and
    // stays spotless. Their off calls have no inverse (a repair is a
    // repair); switching off only stops the re-running.
    Flag {
        id: "vehicle.auto_repair",
        target: NativeTarget::Vehicle,
        on: (SET_VEHICLE_FIXED, &[]),
        off: (SET_VEHICLE_FIXED, &[]),
        keep: true,
    },
    Flag {
        id: "vehicle.always_clean",
        target: NativeTarget::Vehicle,
        on: (RESET_ALL_VEHICLE_DIRT, &[]),
        off: (RESET_ALL_VEHICLE_DIRT, &[]),
        keep: true,
    },
    // The physics unit toggles (chiev-vi's shapes on ScriptHook VI's
    // natives): the burnout state is re-run while on — the title drops
    // it when the car stops — and collision, visibility and gravity are
    // set once and held.
    Flag {
        id: "vehicle.burnout",
        target: NativeTarget::Vehicle,
        on: (SET_VEHICLE_BURNOUT, &[1]),
        off: (SET_VEHICLE_BURNOUT, &[0]),
        keep: true,
    },
    Flag {
        id: "vehicle.no_collision",
        target: NativeTarget::Vehicle,
        on: (SET_ENTITY_COLLISION, &[0, 0, 0]),
        off: (SET_ENTITY_COLLISION, &[1, 0, 0]),
        keep: true,
    },
    Flag {
        id: "vehicle.invisible",
        target: NativeTarget::Vehicle,
        on: (SET_ENTITY_VISIBLE, &[0]),
        off: (SET_ENTITY_VISIBLE, &[1]),
        keep: true,
    },
    Flag {
        id: "vehicle.gravity_off",
        target: NativeTarget::Vehicle,
        on: (SET_VEHICLE_GRAVITY, &[0]),
        off: (SET_VEHICLE_GRAVITY, &[1]),
        keep: true,
    },
    // CptnMath's weapons anywhere, the selection half: weapons stay out
    // where the title would holster them.
    Flag {
        id: "weapons.anywhere",
        target: NativeTarget::Ped,
        on: (ENABLE_WEAPON_SELECTION, &[0]),
        off: (ENABLE_WEAPON_SELECTION, &[1]),
        keep: true,
    },
    Flag {
        id: "misc.radio_off",
        target: NativeTarget::Global,
        on: (TURN_PLAYER_RADIO_OFF, &[]),
        off: (TURN_PLAYER_RADIO_ON, &[]),
        keep: false,
    },
    // The [WIP] toggles: natives verified on CptnTrainer, kept up while on.
    // SET_ALL_RANDOM_PEDS_FLEE_THIS_FRAME takes no arguments — each call
    // scatters the crowd once, so the keep makes it a panic switch.
    Flag {
        id: "player.wip_panic",
        target: NativeTarget::Ped,
        on: (SET_ALL_RANDOM_PEDS_FLEE_THIS_FRAME, &[]),
        off: (SET_ALL_RANDOM_PEDS_FLEE_THIS_FRAME, &[]),
        keep: true,
    },
    Flag {
        id: "player.regen",
        target: NativeTarget::Ped,
        // Only for the menu's "is it there" check: `regen_tick` does it.
        on: (GET_ENTITY_HEALTH, &[]),
        off: (GET_ENTITY_HEALTH, &[]),
        keep: false,
    },
    Flag {
        id: "vehicle.wip_tyres",
        target: NativeTarget::Vehicle,
        on: (SET_VEHICLE_TYRES_CAN_BURST, &[0]),
        off: (SET_VEHICLE_TYRES_CAN_BURST, &[1]),
        keep: true,
    },
];

/// The weapon catalog (CptnTrainer's `weapon_catalog.inc`): hash, name,
/// category. Names are the display names; the hash is the 32-bit key.
static WEAPONS: &[(u32, &str, u32)] = &[
    (0x63701876, "Duke 1922", 0),
    (0x29EB8AE0, "Fairview Kalinga .50", 0),
    (0xB46F4EFE, "Girardi ES18", 0),
    (0x362C337E, "Girardi ES9", 0),
    (0x5875B5DC, "Klose K17", 0),
    (0x58A6DAA2, "Klose K17 MCD", 0),
    (0x9FCAD864, "Schlamm DRX", 0),
    (0xA0F6D6A7, "Scorpio Nipper .38", 0),
    (0x63900E61, "Duke Mustang .357", 1),
    (0xB0942FB7, "Hawk & Little .38", 1),
    (0x796A1F2A, "Hawk & Little Morgan", 1),
    (0xA96D4140, "Scorpio Akulus", 1),
    (0x40C2BFB8, "Wortham WCR1", 1),
    (0x78F78BAD, "AdB PD-90", 2),
    (0x5EA6E528, "BZI Vatra", 2),
    (0x3B209582, "Deever Tech DSG", 2),
    (0x42A2194A, "Schlamm DW-9", 2),
    (0x9B877501, "Vom Feuer VF5", 2),
    (0xEDDA1BF8, "Vom Feuer VF5C", 2),
    (0x241C85A2, "Wortham W-10", 2),
    (0x817F229B, "Zhang Wu Type 9", 2),
    (0x73C0E6BD, "Fortune & Son Gorse 425", 3),
    (0xF238661C, "Fortune & Son Moreland 850", 3),
    (0x2E40179C, "Girardi AZ1200", 3),
    (0xA4C51AAE, "Girardi Super400", 3),
    (0x218CBD7D, "Girardi Verro", 3),
    (0x8A47693C, "Goodwin Comshot 12", 3),
    (0x62315124, "Kozlov KVGA-12", 3),
    (0x6EE185AC, "Mason & Keen Longshot", 3),
    (0xDD26FA33, "Mason & Keen Shortstraw", 3),
    (0x3A7F4DE1, "Shrewsbury Drifter", 3),
    (0xF6A49C8C, "Shrewsbury Hobo", 3),
    (0xD20C3144, "AdB FRA", 4),
    (0x298D4E30, "Duke 556", 4),
    (0x1CDD313E, "Hillinger Heathen", 4),
    (0x01B42DD9, "Kozlov Hind", 4),
    (0x5DD5E66D, "Kozlov KZ-59", 4),
    (0xB371B958, "Vom Feuer VF-G1", 4),
    (0xE685E32F, "Hawk & Little Mediator", 5),
    (0xACBF3E81, "Hillinger M306", 5),
    (0xCF339C0D, "Hillinger M306 TMR", 5),
    (0x77080F3E, "Wortham W-14", 5),
    (0x5694B416, "Wortham W-22", 5),
    (0xF6F083A9, "Fairview FF-50", 6),
    (0x2F824957, "Fairview FF-SR", 6),
    (0x13A8DC79, "Fortune & Son Laird 350", 6),
    (0x3DB03763, "Shrewsbury SM-69", 6),
    (0xC4E9D4ED, "Shrewsbury SMS-01", 6),
    (0xD1882243, "AdB M350", 7),
    (0xF2FB85F4, "Goodwin LMG 6", 7),
    (0x9C7767FE, "Arras Bullhead", 8),
    (0x7115D13A, "Deever Tech GLR40", 8),
    (0x1FEF3CBD, "Hauners H-AT", 8),
    (0x9A605B86, "Hillinger Boomer", 8),
    (0x82ACE2D4, "Flash Grenade", 9),
    (0xC24E18BF, "Frag Grenade", 9),
    (0x517AB3F0, "Molotov", 9),
    (0x25EAE03C, "Sticky Bomb", 9),
    (0xCECD88AB, "Arras Flasher", 10),
    (0xF591E1D5, "Coil Shocker", 10),
    (0xA856495A, "Aluminum Bat", 11),
    (0x29E48687, "Baseball Bat", 11),
    (0x304358ED, "Baton", 11),
    (0xE9578D10, "Brass Knuckles", 11),
    (0x8D6185FC, "Bushcraft Knife", 11),
    (0x98E79C22, "Chef's Knife", 11),
    (0xF59F9D17, "Claw Hammer", 11),
    (0xD5B28DE0, "Cleaver", 11),
    (0x92B24A47, "Club Hammer", 11),
    (0x4969611C, "Combat Knife", 11),
    (0xD39BACD9, "Crowbar", 11),
    (0xEC26DA4A, "Diving Knife", 11),
    (0xBB98E9A9, "EDC Knife", 11),
    (0x1F1A340C, "Fillet Knife", 11),
    (0x6B992EEE, "Hunting Knife", 11),
    (0xED6E6008, "Machete", 11),
    (0x72E7B75C, "Mallet", 11),
    (0x2EDAFB4B, "Pipe", 11),
    (0xDC972F17, "Pipe Wrench", 11),
    (0x25DCBACC, "Pool Cue", 11),
    (0xFB1F3128, "Shovel", 11),
    (0x027DF103, "Sledgehammer", 11),
    (0x44B3E022, "Spade", 11),
    (0xA17B7528, "Survival Knife", 11),
    (0x3DEF9F33, "Switchblade", 11),
    (0xC64CC482, "Torque Wrench", 11),
    (0x8A545EC9, "Vegetable Knife", 11),
    (0x6531E559, "Wrench", 11),
    (0x665A20B5, "Basketball", 12),
    (0x0208AC5F, "Driver", 12),
    (0xB77A8708, "Easter Egg", 12),
    (0x300AEA9F, "Football", 12),
    (0x2B14D923, "Iron", 12),
    (0x9BFBEA47, "Mini Football", 12),
    (0x74FBF8D2, "Mini Putter", 12),
    (0x1D1EABBB, "Putter", 12),
    (0x7B806ACE, "Tennis Racket", 12),
    (0xC35C9BF1, "Volleyball", 12),
    (0x6D3C24F6, "Wedge", 12),
    (0x48281305, "Wheee Disc", 12),
    (0x9B1C613C, "Binoculars", 13),
    (0xA6023444, "Camera", 13),
    (0xCCCA787D, "Fishing Rod", 13),
    (0xEBA4BBDE, "Flashlight", 13),
    (0xA2FB1CAE, "Gas Can", 13),
    (0xD17E2826, "Metal Detector", 13),
];

/// The weapon catalog for the menu's Weapons pages (`tree::weapon_pages`):
/// (key, display name, category 0-13, `weapon_catalog.inc` order).
pub(crate) fn weapon_catalog() -> &'static [(u32, &'static str, u32)] {
    WEAPONS
}

/// The weapon's loadout group and the title's slot cap for it: the
/// sidearm group (pistols and revolvers) holds two, the long-gun group
/// (SMGs through special) holds two on the shoulder, and the melee
/// group — blades, sports gear and equipment — holds one. `None` for
/// a hash outside the catalog.
fn weapon_loadout(weapon: u32) -> Option<(usize, usize)> {
    let category = WEAPONS.iter().find(|&&(h, _, _)| h == weapon)?.2;
    Some(match category {
        0 | 1 => (0, 2),
        2..=10 => (1, 2),
        11..=13 => (2, 1),
        _ => return None,
    })
}

/// The menu's one-shot native actions (not kept up): repair, clean, flip.
const ONESHOTS: &[&str] = &[
    "vehicle.repair",
    "vehicle.clean",
    "vehicle.flip",
    "player.armour",
    "player.drunk",
    "weapons.max_ammo",
    "vehicle.launch",
    "vehicle.engine_repair",
    "vehicle.stop_dead",
];

/// The natives an item needs, all found in this executable: a flag's on
/// and off calls plus its target's, or a one-shot's.
fn natives_found(game: &Game, id: &str) -> Result<(), String> {
    let (target, mut needed) = if let Some(f) = flag(id) {
        (f.target, vec![f.on.0, f.off.0])
    } else {
        let (t, hash, _) = oneshot(id).ok_or_else(|| format!("{id}: not a native item"))?;
        (t, vec![hash])
    };
    needed.extend(match target {
        NativeTarget::Ped => vec![PLAYER_PED_ID],
        NativeTarget::Player => vec![GET_PLAYER_INDEX],
        NativeTarget::Vehicle => vec![GET_PLAYERS_LAST_VEHICLE],
        NativeTarget::Global => vec![],
    });
    if matches!(target, NativeTarget::Player) && !scriptthread::open() {
        return Err("Not ready: the game's script threads are not hooked. Player-targeted native actions are disabled to avoid an unsafe call.".into());
    }
    needed
        .iter()
        .all(|&hash| game.natives.find(hash).is_some())
        .then_some(())
        .ok_or_else(|| {
            "Not in this executable: the title's natives for it were not found.".to_owned()
        })
}

/// A one-shot action's target, native and arguments (after the target's
/// slots).
fn oneshot(id: &str) -> Option<(NativeTarget, u64, &'static [u64])> {
    Some(match id {
        "vehicle.repair" => (NativeTarget::Vehicle, SET_VEHICLE_FIXED, &[]),
        "vehicle.clean" => (NativeTarget::Vehicle, SET_VEHICLE_DIRT_LEVEL, &[F0]),
        "vehicle.flip" => (NativeTarget::Vehicle, PLACE_ENTITY_ON_GROUND_PROPERLY, &[1]),
        "player.armour" => (NativeTarget::Ped, SET_PED_ARMOUR, &[100]),
        "player.drunk" => (NativeTarget::Ped, SET_PED_DRUNKNESS, &[1, F1]),
        "weapons.max_ammo" => (NativeTarget::Ped, REFILL_AMMO_IN_CURRENT_PED_WEAPON, &[]),
        "vehicle.launch" => (NativeTarget::Vehicle, SET_VEHICLE_FORWARD_SPEED, &[F30, 0]),
        "vehicle.engine_repair" => (NativeTarget::Vehicle, SET_VEHICLE_ENGINE_HEALTH, &[F1000]),
        "vehicle.stop_dead" => (NativeTarget::Vehicle, SET_VEHICLE_FORWARD_SPEED, &[F0, 0]),
        _ => return None,
    })
}

/// A flag by its menu id.
fn flag(id: &str) -> Option<&'static Flag> {
    FLAGS.iter().find(|f| f.id == id)
}

/// The most argument slots a native call passes.
const NATIVE_SLOTS: usize = 32;

/// A native's call context as its handler reads it ([`natives`]): the
/// argument slots, where the results go, and the argument count (a negative
/// one sends the handler down its error block); room after it for fields
/// some handlers may use. After kylepelham/El1xr's `modmenu/natives.rs`
/// (GPL-3.0).
#[repr(C)]
struct CallContext {
    args: *mut u64,
    ret: *mut u64,
    count: i32,
    // CptnMath's context has the return slots' count here, always 4 —
    // zeroed before, the natives that respect it answered nothing.
    retc: i32,
    rest: [u32; 22],
}

/// What a native writes through a pointer (a vector, a reference, a
/// probe's answer): 16-byte aligned, as Kerosene aligns its own — the
/// handler may store with aligned moves, and a plain array on the stack is
/// only 8-byte aligned, so it faulted or not by chance.
#[repr(C, align(16))]
struct Out<const N: usize>([u64; N]);

impl<const N: usize> std::ops::Deref for Out<N> {
    type Target = [u64; N];
    fn deref(&self) -> &[u64; N] {
        &self.0
    }
}

impl<const N: usize> std::ops::DerefMut for Out<N> {
    fn deref_mut(&mut self) -> &mut [u64; N] {
        &mut self.0
    }
}

/// Argument or result slots, 16-byte aligned: a vector is four packed
/// floats in two slots, which a handler may move with aligned loads and
/// stores.
#[repr(C, align(16))]
struct Slots([u64; NATIVE_SLOTS]);

/// Calls the native handler at `entry` with `args` (at most
/// [`NATIVE_SLOTS`]); its first four result slots.
///
/// # Safety
/// `entry` is a native handler of the title ([`natives::scan`]), called on
/// a title thread with the arguments that native takes.
pub(super) unsafe fn call_native(entry: usize, args: &[u64]) -> [u64; 4] {
    let mut slots = Slots([0; NATIVE_SLOTS]);
    let n = args.len().min(NATIVE_SLOTS);
    slots.0[..n].copy_from_slice(&args[..n]);
    let mut ret = Slots([0; NATIVE_SLOTS]);
    let mut context = CallContext {
        args: slots.0.as_mut_ptr(),
        ret: ret.0.as_mut_ptr(),
        count: n as i32,
        retc: 4,
        rest: [0; 22],
    };
    // NO vehguard here, ever: the port's runtime uses first-chance
    // access violations inside its own translated execution — its
    // handler is what they are for. A vectored guard of ours sitting
    // ahead of it answers those routine faults as if the native had
    // failed, tearing the call mid-flight and leaving the runtime
    // inconsistent — the world-entry crashes of the first 3.4.1 build.
    // Kerosene's SEH wrapping only ever covers their direct calls to
    // the title's internal functions (the wallet, the mod shop), never
    // the native invoker: natives are already the marshalled boundary.
    // SAFETY: the caller's contract: a handler, which takes one call context.
    let handler: unsafe extern "win64" fn(*mut CallContext) = unsafe { std::mem::transmute(entry) };
    // SAFETY: as above; the context and its slots live through the call.
    unsafe { handler(&mut context) };
    [ret.0[0], ret.0[1], ret.0[2], ret.0[3]]
}

/// The title's weapon inventory request, as its worker reads it
/// (CptnTrainer's `WeaponInventoryRequest`, 0x90 bytes).
#[repr(C, align(16))]
struct WeaponInventoryRequest {
    reserved: [u8; 0x28],
    inventory_slot_override: u64,
    context: [u8; 0x34],
    weapon: u32,
    source_context: u32,
    source_inventory: u32,
    reason: u32,
    ammo_quantity: u32,
    slot_key: u32,
    reserved_after_slot: u32,
    flags: [u8; 8],
}

/// The callback storage the weapon submit may write: three optional
/// callbacks, 16-byte aligned as the title expects.
#[repr(C, align(16))]
struct WeaponCallbacks {
    slots: [u64; 13],
}

/// The weapon grant in flight: the ped's reference, the weapon's hash,
/// when the wait runs out, and the inventory request's state. The
/// request goes out a few ticks after the slot clears — the title
/// frees a removed weapon's slot on its own update, not in the same
/// call. A refusal fails the grant on the spot: no room is no room,
/// and the user drops a weapon and asks again.
struct WeaponAcq {
    ped: [u64; 2],
    weapon: u32,
    deadline: u64,
    /// First frame the request may be submitted.
    submit_at: u64,
    /// Frame of the last submit (retry spacing for a swallowed
    /// request), 0 = none yet.
    last_try: u64,
    /// The inventory request was accepted; now waiting for the ped to
    /// own the weapon.
    submitted: bool,
    /// The weapon a superseded grant asked for: its title-side request
    /// may still land — removed if it does while this grant runs.
    stale: Option<u32>,
    /// Slots of the weapon's carry class force-cleared after refusals:
    /// two at most — the caps are two — then the grant truly is impossible.
    trims: u8,
}

/// The weapon grant in flight, if any.
static WEAPON_ACQ: Mutex<Option<WeaponAcq>> = Mutex::new(None);
/// The body-switch's weapon carry-over (menyoo's behaviour): the hashes
/// the player held when they left their last body, waiting to be handed
/// to the new one, one acquisition at a time.
static WEAPON_CARRY: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// A cash payment filed through the title, waiting for the cash getter
/// to rise.
struct PendingCash {
    before: i64,
    since: std::time::Instant,
}

/// The cash payment in flight, if any.
static CASH: Mutex<Option<PendingCash>> = Mutex::new(None);

/// A bank deposit filed through the title's transaction system,
/// waiting for the bank getter to rise. The commit is quick but the
/// booking lands on the title's own time, so the confirmation is
/// watched over the frames that follow — never a sleep on this thread.
struct PendingBank {
    wallet: Wallet,
    before: i64,
    since: std::time::Instant,
}

/// The bank deposit in flight, if any; one at a time, like the cash
/// grant.
static BANK_TX: Mutex<Option<PendingBank>> = Mutex::new(None);

/// A criminal record change in flight (CptnTrainer's `records`).
struct CriminalRecord {
    target: i32,
    steps: u32,
    fallback: bool,
    started: u64,
    due: u64,
}

/// The criminal record changes in flight, one per character.
static CRIMINAL_RECORDS: Mutex<[Option<CriminalRecord>; 2]> = Mutex::new([None, None]);

// The weather table itself, generated from the game's own names.
include!("weather_types.inc");

/// The weather groups' names, indexed by the table's group number.
pub(crate) const WEATHER_GROUPS: [&str; 7] = [
    "", "Classic", "Winter", "Spring", "Summer", "Autumn", "Mission Weather",
];

/// The rain choice's levels: the timecycle module each applies, None
/// hands the precipitation back to the weather (Kerosene's list).
pub(crate) const RAIN_MODS: [Option<&str>; 6] = [
    None,
    Some("w_mod_precip_0"),
    Some("w_mod_precip_100_drizzle"),
    Some("w_mod_precip_40_rain"),
    Some("w_mod_precip_100_rain"),
    Some("w_mod_precip_100_heavyrain"),
];

/// The wind choice's speeds in m/s; -1 hands it back to the weather.
pub(crate) const WIND_SPEEDS: [f32; 6] = [-1.0, 0.0, 3.0, 6.0, 9.0, 12.0];

/// The density choices' multipliers, None to x2 (Kerosene's list).
pub(crate) const DENSITY_STEPS: [f32; 7] = [0.0, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

/// The sea level choice's offsets in metres (chiev-vi's useful range,
/// clamped -50..+120 there).
pub(crate) const SEA_LEVELS: [f32; 9] = [0.0, 2.0, 5.0, 10.0, 20.0, 40.0, -2.0, -5.0, -10.0];

/// The snow choice's levels: the precipitating weather it sits on, the
/// hail module's strength, the snow level written to the game's own
/// override, and the wind that comes with it (-1 leaves the wind).
pub(crate) const SNOW_LEVELS: [(&str, f32, f32, f32); 5] = [
    ("am_drizzle", 0.6, 0.4, -1.0),
    ("am_drizzle", 1.0, 0.6, -1.0),
    ("am_rain", 1.0, 0.8, -1.0),
    ("am_heavyrain", 1.0, 1.0, -1.0),
    ("am_heavyrain", 1.0, 1.0, 12.0),
];

fn spawn_call_target(code: &[u8], at: usize) -> Option<usize> {
    let code = code.get(..19)?;
    if code[..6] != [0x48, 0x83, 0xEC, 0x28, 0x48, 0xB9] || code[14] != 0xE8 {
        return None;
    }
    let rel = i32::from_le_bytes(code[15..19].try_into().ok()?);
    (at + 19).checked_add_signed(rel as isize)
}

/// The names the menu's weather choices are looked up by in the title's
/// table of weather types (which holds the hashes of its types' names,
/// loaded from the title's data), in the order of the menu's list — all
/// 33 of the main list the title loads, each confirmed against its
/// weather data. The hash lower-cases, so the data's own casing of the
/// AM_ names makes no difference.
pub const WEATHER_NAMES: [&str; 33] = [
    "am_highpressure",
    "am_highpressure_cool",
    "am_clear",
    "am_clear_cool",
    "am_sunny",
    "am_scattered_clouds",
    "am_clouds",
    "am_mixed",
    "am_mixed_heavy",
    "am_overcast_light",
    "am_overcast_bright",
    "am_overcast",
    "am_haze",
    "am_haze_cool",
    "am_veryhaze",
    "am_misty",
    "am_patchymist",
    "am_fog",
    "am_veryfoggy",
    "am_seafog",
    "am_drizzle",
    "am_shower",
    "am_heavyshowera",
    "am_heavyshowerb",
    "am_rain",
    "am_heavyrain",
    "am_convection",
    "am_thunder",
    "am_thunder_lightning",
    "am_thunder_storm",
    "am_tropical_storm",
    "am_hurricane",
    "sandstorm",
];

/// The menu's weather labels, index-aligned with WEATHER_NAMES — the
/// presence's state line uses them too.
pub const WEATHER_LABELS: [&str; 33] = [
    "High Pressure",
    "High Pressure, Cool",
    "Clear",
    "Clear, Cool",
    "Sunny",
    "Scattered Clouds",
    "Cloudy",
    "Mixed Clouds",
    "Heavy Clouds",
    "Light Overcast",
    "Bright Overcast",
    "Overcast",
    "Haze",
    "Haze, Cool",
    "Heavy Haze",
    "Misty",
    "Patchy Mist",
    "Fog",
    "Thick Fog",
    "Sea Fog",
    "Drizzle",
    "Showers",
    "Heavy Showers",
    "Heavy Showers 2",
    "Rain",
    "Heavy Rain",
    "Storm Clouds Building",
    "Thunder",
    "Thunder and Lightning",
    "Thunderstorm",
    "Tropical Storm",
    "Hurricane",
    "Sandstorm",
];

/// The menu's vehicle items, in the order of the title's nine vehicle
/// cheats (7 to 15). Which vehicle each cheat holds is not known: the
/// labels are the menu's, the order is the table's.
const SPAWNS: [&str; 9] = [
    "spawn.sports",
    "spawn.super",
    "spawn.muscle",
    "spawn.suv",
    "spawn.offroad",
    "spawn.bike",
    "spawn.boat",
    "spawn.heli",
    "spawn.plane",
];
/// The title's cheat for health and armour, and the first of its vehicle
/// cheats.
const CHEAT_HEALTH: u32 = 2;
const CHEAT_VEHICLES: u32 = 7;
/// The cheat that spawns the Sanchez Cross motorcycle (found by trying
/// the table's numbers).
const CHEAT_SANCHES: u32 = 14;

/// Where an index is in a list of hashes.
fn index_of(hashes: &[u32], hash: u32) -> Option<usize> {
    hashes.iter().position(|h| *h == hash)
}

/// One command of `CPTNTRAINER_GAME_ACTIONS_RUN`. A weather name is given back
/// as text: only the running title has the table it is looked up in.
#[derive(Debug, PartialEq)]
enum Command {
    Do(Request),
    WeatherNamed(String),
}

fn parse_command(text: &str) -> Result<Command, String> {
    let mut words = text.split_whitespace();
    let name = words.next().ok_or("an empty command")?;
    let rest: Vec<&str> = words.collect();
    let int = |i: usize| -> Result<i32, String> {
        let word = rest
            .get(i)
            .ok_or_else(|| format!("{name}: a number is missing"))?;
        word.parse::<i32>()
            .map_err(|_| format!("{name}: {word} is not a number"))
    };
    let float = |i: usize| -> Result<f32, String> {
        let word = rest
            .get(i)
            .ok_or_else(|| format!("{name}: a number is missing"))?;
        word.parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("{name}: {word} is not a number"))
    };
    Ok(Command::Do(match name {
        "info" => Request::Info,
        // "moneydump" => Request::MoneyDump,
        "cheat" => Request::Cheat(u32::try_from(int(0)?).map_err(|_| "cheat: a number from 0 on")?),
        "wanted" => Request::Wanted(int(0)?),
        "time" => Request::Time {
            hour: int(0)?,
            minute: if rest.len() > 1 { int(1)? } else { 0 },
            second: if rest.len() > 2 { int(2)? } else { 0 },
        },
        "hours" => Request::Hours(int(0)?),
        "pause" => Request::ClockPaused(int(0)? != 0),
        "weather" => match rest.first().copied() {
            Some("free") => Request::WeatherFree,
            Some("freeze") => Request::WeatherFreeze,
            Some(word) => match word.parse::<u32>() {
                Ok(index) => Request::Weather(index),
                Err(_) => return Ok(Command::WeatherNamed(word.to_owned())),
            },
            None => return Err("weather: a type's number or name, or free".into()),
        },
        "nudge" => Request::Warp {
            to: [float(0)?, float(1)?, float(2)?],
            relative: true,
            frames: if rest.len() > 3 {
                int(3)?.clamp(1, 600) as u32
            } else {
                30
            },
        },
        "spawn" => {
            let word = rest.first().ok_or("spawn: a model's name or 0x key")?;
            Request::Spawn(match word.strip_prefix("0x") {
                Some(hex) => u64::from_str_radix(hex, 16)
                    .map_err(|_| format!("spawn: {word} is not a key"))?,
                None => model_key(word),
            })
        }
        "god" => Request::God(int(0)? != 0),
        "teleport" => Request::Teleport {
            to: [float(0)?, float(1)?, float(2)?],
        },
        "lift" => Request::Lift(float(0)?),
        "native" => {
            let slot = |word: &str| -> Result<u64, String> {
                match word.strip_prefix("0x") {
                    Some(hex) => u64::from_str_radix(hex, 16).ok(),
                    None => word.parse::<i64>().ok().map(|v| v as u64),
                }
                .ok_or_else(|| format!("native: {word} is not a number"))
            };
            let hash = rest
                .first()
                .ok_or("native: a hash (0x...) and its arguments")?;
            if !hash.starts_with("0x") {
                return Err(format!("native: {hash} is not a 0x hash"));
            }
            let args = rest[1..]
                .iter()
                .map(|w| slot(w))
                .collect::<Result<Vec<u64>, String>>()?;
            if args.len() > NATIVE_SLOTS {
                return Err(format!("native: at most {NATIVE_SLOTS} arguments"));
            }
            Request::Native {
                hash: slot(hash)?,
                args,
            }
        }
        "cash" => {
            let word = rest.first().ok_or("cash: an amount")?;
            let amount = word
                .parse::<i64>()
                .map_err(|_| format!("cash: {word} is not a number"))?;
            Request::AddCash(amount)
        }
        "noclip" => Request::Noclip(int(0)? != 0),
        "attributes" => {
            let character =
                usize::try_from(int(0)?).map_err(|_| "attributes: a character 0 or 1")?;
            if character > 1 {
                return Err("attributes: a character 0 or 1".into());
            }
            let mut ranks = [0i32; 4];
            for i in 0..4 {
                ranks[i] = int(1 + i)?.clamp(0, 100);
            }
            Request::Attributes { character, ranks }
        }
        "relationship" => Request::Relationship(int(0)?.clamp(0, 100)),
        "criminal" => {
            let character = usize::try_from(int(0)?).map_err(|_| "criminal: a character 0 or 1")?;
            if character > 1 {
                return Err("criminal: a character 0 or 1".into());
            }
            Request::Criminal {
                character,
                level: int(1)?.clamp(0, 3),
            }
        }
        "weapon" => {
            let word = rest.first().ok_or("weapon: a 0x hash or a name")?;
            if let Some(hex) = word.strip_prefix("0x") {
                let hash = u32::from_str_radix(hex, 16)
                    .map_err(|_| format!("weapon: {word} is not a hash"))?;
                Request::AcquireWeapon(hash)
            } else {
                let needle = word.to_lowercase();
                let found = WEAPONS
                    .iter()
                    .find(|(_, name, _)| name.to_lowercase().contains(&needle));
                match found {
                    Some((hash, _, _)) => Request::AcquireWeapon(*hash),
                    None => return Err(format!("weapon: no weapon matches {word}")),
                }
            }
        }
        _ => return Err(format!("{name}: not a command")),
    }))
}

/// `CPTNTRAINER_GAME_ACTIONS_RUN`: `<seconds>:<command>` parts between `;`, in
/// the order given.
fn parse_script(text: &str) -> Result<Vec<(f32, Command)>, String> {
    text.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (at, command) = part
                .split_once(':')
                .ok_or_else(|| format!("{part}: expected <seconds>:<command>"))?;
            let at = at
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|s| s.is_finite() && *s >= 0.0);
            Ok((
                at.ok_or_else(|| format!("{part}: the seconds do not read"))?,
                parse_command(command)?,
            ))
        })
        .collect()
}

fn valid_time(hour: i32, minute: i32, second: i32) -> bool {
    (0..24).contains(&hour) && (0..60).contains(&minute) && (0..60).contains(&second)
}

/// The trainer's folder: `%LOCALAPPDATA%\CptnTrainer\` — the
/// teleport spot files (`vp_*.txt`, `vice.txt`) live there.
fn out_dir() -> PathBuf {
    crate::settings::dir()
}

/// The trainer's log: `CptnTrainer.log` in its folder, where the DLL
/// reports too (the injector's own lines go to the same file).
fn log_file() -> PathBuf {
    crate::settings::log_file()
}

/// `HH:MM:SS.mmm` of the wall clock, for the log lines' timer.
fn stamp() -> String {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let s = t.as_secs();
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        s / 3600 % 24,
        s / 60 % 60,
        s % 60,
        t.subsec_millis()
    )
}

/// A line for the console and the log file. `CPTNTRAINER_LOG=off` (the
/// launcher's "no log at all") or the menu's Logs toggle off silences both.
pub(super) fn log(line: &str) {
    use std::io::Write as _;
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *OFF.get_or_init(|| {
        std::env::var("CPTNTRAINER_LOG").is_ok_and(|v| v.eq_ignore_ascii_case("off"))
    }) || !crate::settings::logs_on()
    {
        return;
    }
    eprintln!("CptnTrainer: game actions: {line}");
    let file = log_file();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
    {
        let _ = writeln!(file, "{} {}", stamp(), line);
    }
}

/// For the driver's own lines (sites, start): same file and console.
pub(super) fn log_pub(line: &str) {
    log(line);
}

/// A keep-up's outcome, told once per reason rather than every time:
/// a toggle that stays on while the player is on foot would otherwise
/// write the same "not in or near a vehicle" line twice a second for
/// as long as it lasts. The record clears when the keep-up applies
/// again, so a failure after a success is told anew.
pub(super) fn log_keep(frame: u64, id: &str, outcome: &Result<String, String>) {
    static LAST: std::sync::LazyLock<Mutex<std::collections::HashMap<String, String>>> =
        std::sync::LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match outcome {
        Ok(_) => {
            last.remove(id);
        }
        Err(why) => {
            if last.get(id).is_some_and(|prev| prev == why) {
                return;
            }
            last.insert(id.to_string(), why.clone());
            log(&format!("update {frame}: {id} kept up: {why}"));
        }
    }
}

fn thread_id() -> u64 {
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    // SAFETY: a call without arguments or conditions.
    u64::from(unsafe { GetCurrentThreadId() })
}

/// The PC's local hour, minute and second.
fn local_time() -> (i32, i32, i32) {
    unsafe extern "system" {
        fn GetLocalTime(time: *mut [u16; 8]);
    }
    let mut time = [0u16; 8];
    // SAFETY: fills the eight words of a SYSTEMTIME.
    unsafe { GetLocalTime(&mut time) };
    (i32::from(time[4]), i32::from(time[5]), i32::from(time[6]))
}

fn read_u32(address: usize) -> Option<u32> {
    mem::read_u32(address)
}

fn read_vector(address: usize) -> Option<[f32; 3]> {
    let b = mem::read_vec(address, 12)?;
    let v: [f32; 3] =
        std::array::from_fn(|i| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()));
    v.iter()
        .all(|c| c.is_finite() && c.abs() < 1.0e6)
        .then_some(v)
}

/// What the weather state holds.
struct Weather {
    hashes: Vec<u32>,
    prev: u32,
    next: u32,
    forced: u32,
}

const CHEAT_SITES: &[Site] = &[Site::CheatDispatch, Site::CheatTable, Site::PlayerPed];
const WANTED_SITES: &[Site] = &[
    Site::WantedSet,
    Site::WantedGet,
    Site::WantedLevelAt,
    Site::PlayerPed,
];
const CLOCK_SITES: &[Site] = &[Site::ClockSet, Site::ClockTime];
const PAUSE_SITES: &[Site] = &[Site::ClockPaused];
const WEATHER_SITES: &[Site] = &[
    Site::WeatherForce,
    Site::WeatherClear,
    Site::Weather,
    Site::WeatherPrev,
    Site::WeatherNext,
    Site::WeatherForced,
    Site::WeatherTypes,
];

impl Game {
    /// The site's address in this run.
    fn at(&self, site: Site) -> Option<usize> {
        self.sites.get(site).map(|rva| self.base + rva)
    }

    /// The player's ped, when there is one.
    fn ped(&self) -> Option<usize> {
        let ped = mem::read_u64(self.at(Site::PlayerPed)?)? as usize;
        mem::plausible_ptr(ped).then_some(ped)
    }

    fn position(&self) -> Option<[f32; 3]> {
        read_vector(self.ped()? + places::ENTITY_POSITION_AT)
    }

    fn forward(&self) -> Option<[f32; 3]> {
        read_vector(self.ped()? + places::ENTITY_FORWARD_AT)
    }

    /// Hour, minute, second.
    fn clock(&self) -> Option<(i32, i32, i32)> {
        let b = mem::read_vec(self.at(Site::ClockTime)?, 12)?;
        let n = |i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        valid_time(n(0), n(1), n(2)).then(|| (n(0), n(1), n(2)))
    }

    fn weather(&self) -> Option<Weather> {
        let count = read_u32(self.at(Site::Weather)?)? as usize;
        let types = mem::read_u64(self.at(Site::WeatherTypes)?)? as usize;
        // A table that is not loaded yet, or is not one.
        if count == 0 || count > 256 || types < 0x10000 {
            return None;
        }
        let hashes = (0..count)
            .map(|i| read_u32(types + i * places::WEATHER_TYPE_STRIDE))
            .collect::<Option<Vec<u32>>>()?;
        Some(Weather {
            hashes,
            prev: read_u32(self.at(Site::WeatherPrev)?)?,
            next: read_u32(self.at(Site::WeatherNext)?)?,
            forced: read_u32(self.at(Site::WeatherForced)?)?,
        })
    }

    /// Whether what `sites` name was found and the title's update runs.
    fn ready(&self, sites: &[Site], needs_player: bool) -> Result<(), String> {
        if BROKEN.load(Ordering::Relaxed) {
            return Err(
                "Stopped: the trainer's own work in the title failed once (see the log).".into(),
            );
        }
        if !self.sites.has(sites) {
            return Err(
                "Not in this executable: the title's code for it was not found (another build)."
                    .into(),
            );
        }
        if FRAMES.load(Ordering::Relaxed) == 0 {
            return Err("Not yet: the title's update has not run (still loading).".into());
        }
        if needs_player && self.ped().is_none() {
            return Err("Not yet: there is no player in the world.".into());
        }
        Ok(())
    }

    /// The wanted level of the ped at `ped`.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn wanted_level(&self, ped: usize) -> Option<i32> {
        let get_at = self.at(Site::WantedGet)?;
        let id = read_u32(ped + places::ENTITY_ID_AT)?;
        // SAFETY: the title's own lookup, called as the title's
        // wanted-level function calls it, behind the vehguard.
        let state = unsafe { super::vehguard::guarded4(get_at, u64::from(id), 0, 0, 0) } as usize;
        if state < 0x10000 {
            return None;
        }
        read_u32(state + self.sites.get(Site::WantedLevelAt)?).map(|level| level as i32)
    }

    /// Does one request.
    ///
    /// The fail-closed gate every hardcoded image offset passes before
    /// a write: `len` bytes at `rva` must land inside the title's
    /// image, aligned as the globals are. A build whose layout moved
    /// the offset out — or shrank the image under it — is not the
    /// build the offset was measured on: the feature sits out rather
    /// than write blind. Cheap insurance, not proof — the proof pattern
    /// is the byte verification the letterbox write already shows.
    fn image_write_ok(&self, rva: usize, len: usize) -> bool {
        rva % 4 == 0 && len <= self.size && rva <= self.size - len
    }

    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn perform(&self, request: &Request, frame: u64) -> Result<String, String> {
        let missing = "the title's code for it was not found";
        match *request {
            Request::Cheat(number) => {
                if number >= places::CHEATS {
                    return Err(format!(
                        "cheat {number}: the title's table has {} cheats",
                        places::CHEATS
                    ));
                }
                let (Some(dispatch), Some(table)) =
                    (self.at(Site::CheatDispatch), self.at(Site::CheatTable))
                else {
                    return Err(missing.into());
                };
                // The table's entry is a function of the title, or the table is not what it was taken for.
                let handler = mem::read_u64(table + number as usize * 8).unwrap_or(0) as usize;
                if !(self.base..self.base + self.size).contains(&handler) {
                    return Err(format!(
                        "cheat {number}: the table's entry is not code of the title"
                    ));
                }
                // SAFETY: what the title does with a typed cheat: the
                // dispatcher with the cheat's number — behind the vehguard.
                unsafe {
                    super::vehguard::guarded4(dispatch, std::ptr::addr_of!(number) as u64, 0, 0, 0)
                };
                // The class cheats' drops get the roster spawn's live-state
                // clean-up too: locks and wanted state are cleared.
                if (CHEAT_VEHICLES..CHEAT_VEHICLES + SPAWNS.len() as u32).contains(&number) {
                    SPAWN_CLEAN
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(frame + 90);
                }
                Ok(format!("cheat {number} run by the title"))
            }
            Request::Wanted(level) => {
                let level = level.clamp(0, 6);
                let ped = self.ped().ok_or("no player")?;
                let Some(set) = self.at(Site::WantedSet) else {
                    return Err(missing.into());
                };
                // The ceiling follows the slider: six stars needs the
                // cap raised first (CptnMath's SET_MAX_WANTED_LEVEL),
                // anything lower puts the game's own five back. The cap's
                // valid range is 0-6 — the old formula passed 10 for the
                // sixth star, which the title rejected and the star never
                // came up. The raise is then kept up in the work tick,
                // because the title restores its own cap on wanted-state
                // changes.
                let cap = if level >= 6 { 6 } else { 5 };
                let native_here = self.natives.find(SET_MAX_WANTED_LEVEL).is_some();
                if native_here {
                    // SAFETY: forwarded from this function's contract.
                    let _ = unsafe { self.native(SET_MAX_WANTED_LEVEL, &[cap]) };
                }
                // The sixth star's second lock: the wanted SCORE is
                // capped too, one point under the sixth star's
                // threshold — the level cap alone still stops at 5,
                // the score cap has to rise with it. What the title's
                // scripts do when it grants the star itself.
                if level >= 6 && self.natives.find(SET_MAX_WANTED_LEVEL_2).is_some() {
                    // SAFETY: as above; one integer cap.
                    let _ = unsafe { self.native(SET_MAX_WANTED_LEVEL_2, &[SIX_STAR_SCORE_CAP]) };
                }
                // The ceiling is also a plain global (CptnMath reads it
                // there): written directly, because the native's write
                // does not always land and the sixth star stayed locked.
                if self.image_write_ok(MAX_WANTED_GLOBAL_RVA, 4) {
                    let _ = mem::write(
                        self.base + MAX_WANTED_GLOBAL_RVA,
                        &(cap as i32).to_le_bytes(),
                    );
                }
                // The readback decides where a missing sixth star lives:
                // native missing or global not holding the write means
                // the addresses are wrong for this build, a held cap with
                // a falling level means the title itself clamps.
                if level >= 6 {
                    let back = mem::read_u32(self.base + MAX_WANTED_GLOBAL_RVA)
                        .map(|v| v as i32)
                        .unwrap_or(-1);
                    log(&format!(
                        "wanted cap: native found={native_here}, global wrote {cap}, reads back {back}"
                    ));
                }
                WANTED_CAP.store(if level >= 6 { 6 } else { -1 }, Ordering::Relaxed);
                // SAFETY: forwarded from this function's contract.
                let now =
                    unsafe { self.wanted_level(ped) }.ok_or("the player has no wanted state")?;
                if now == level {
                    return Ok(format!("wanted level already {level}"));
                }
                // The flags the title's own two cheats pass: (0, 1, 1) to raise, (1, 1, 1) to lower.
                // SAFETY: the title's function with the player's ped, as
                // its cheats call it — behind the vehguard, the fifth
                // argument the stack slot of guarded6.
                unsafe {
                    super::vehguard::guarded6(
                        set,
                        ped as u64,
                        level as u32 as u64,
                        u64::from(u32::from(level < now)),
                        1,
                        1,
                        0,
                    )
                };
                // And the title's own native for it, which the wanted
                // cheats of the earlier games call.
                if self.natives.find(SET_WANTED_LEVEL_FOR_PED).is_some() {
                    // SAFETY: forwarded from this function's contract.
                    let _ = unsafe {
                        self.native_on(NativeTarget::Ped, SET_WANTED_LEVEL_FOR_PED, &[level as u64])
                    };
                }
                // Cleared, the HUD kept its stars (run d179): the native that resets the ped's wanted state too.
                if level == 0 && self.natives.find(CLEAR_PLAYER_WANTED_LEVEL).is_some() {
                    // SAFETY: forwarded from this function's contract; PLAYER_PED_ID takes no arguments, and
                    // CLEAR_PLAYER_WANTED_LEVEL the reference's two slots.
                    if let Ok(me) = unsafe { self.native(PLAYER_PED_ID, &[]) }
                        && me[0] != 0
                    {
                        let _ = unsafe { self.native(CLEAR_PLAYER_WANTED_LEVEL, &[me[0], me[1]]) };
                    }
                }
                // SAFETY: forwarded from this function's contract.
                let after = unsafe { self.wanted_level(ped) }.unwrap_or(-1);
                WANTED.store(after, Ordering::Relaxed);
                Ok(format!("wanted level {now} -> {level} asked, now {after}"))
            }
            Request::Time {
                hour,
                minute,
                second,
            } => {
                if !valid_time(hour, minute, second) {
                    return Err(format!("{hour}:{minute}:{second} is not a time of day"));
                }
                let Some(set) = self.at(Site::ClockSet) else {
                    return Err(missing.into());
                };
                let before = self.clock();
                // SAFETY: the title's own setter of the time of day,
                // three numbers in range — behind the vehguard.
                unsafe {
                    super::vehguard::guarded4(
                        set,
                        hour as u32 as u64,
                        minute as u32 as u64,
                        second as u32 as u64,
                        0,
                    )
                };
                Ok(format!("time {before:?} -> {:?}", self.clock()))
            }
            Request::Hour(hour) => {
                let (_, minute, _) = self.clock().ok_or("the clock does not read")?;
                // SAFETY: forwarded from this function's contract.
                unsafe {
                    self.perform(
                        &Request::Time {
                            hour,
                            minute,
                            second: 0,
                        },
                        frame,
                    )
                }
            }
            Request::Hours(by) => {
                let (hour, minute, second) = self.clock().ok_or("the clock does not read")?;
                let hour = (hour + by).rem_euclid(24);
                // SAFETY: forwarded from this function's contract.
                unsafe {
                    self.perform(
                        &Request::Time {
                            hour,
                            minute,
                            second,
                        },
                        frame,
                    )
                }
            }
            Request::ClockPaused(paused) => {
                let at = self.at(Site::ClockPaused).ok_or(missing)?;
                let _ = at;
                // The pause is the time written back on every work pass:
                // the title's own clock setter holds it on the hour it
                // was paused at.
                if paused {
                    let (hour, minute, second) = self.clock().ok_or("the clock does not read")?;
                    *CLOCK_FREEZE.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some((hour, minute, second));
                } else {
                    *CLOCK_FREEZE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                }
                Ok(format!(
                    "clock {}",
                    if paused { "stopped" } else { "running" }
                ))
            }
            Request::Weather(index) => {
                let weather = self.weather().ok_or("the weather table does not read")?;
                if index as usize >= weather.hashes.len() {
                    return Err(format!(
                        "weather {index}: the title has {} types",
                        weather.hashes.len()
                    ));
                }
                let Some(force) = self.at(Site::WeatherForce) else {
                    return Err(missing.into());
                };
                // SAFETY: the title's own function, with a type index
                // below its count and no flag — behind the vehguard.
                unsafe { super::vehguard::guarded4(force, u64::from(index), 0, 0, 0) };
                let after = self.weather().map(|w| (w.prev, w.next, w.forced as i32));
                Ok(format!(
                    "weather type {index} forced (was {} -> {}), now {after:?}",
                    weather.prev, weather.next
                ))
            }
            Request::WeatherFreeze => {
                let weather = self.weather().ok_or("the weather table does not read")?;
                // SAFETY: forwarded from this function's contract.
                unsafe { self.perform(&Request::Weather(weather.next), frame) }
            }
            Request::WeatherFree => {
                let Some(clear) = self.at(Site::WeatherClear) else {
                    return Err(missing.into());
                };
                // SAFETY: the title's own function, which takes nothing —
                // behind the vehguard.
                unsafe { super::vehguard::guarded4(clear, 0, 0, 0, 0) };
                Ok("weather runs again".into())
            }
            Request::Warp {
                to,
                relative,
                frames,
            } => {
                if !warp_allowed() {
                    return Err("moving the ped is an experiment: CPTNTRAINER_GAME_ACTIONS_WARP=1 allows it".into());
                }
                let here = self.position().ok_or("no player")?;
                let to = if relative {
                    [here[0] + to[0], here[1] + to[1], here[2] + to[2]]
                } else {
                    to
                };
                *WARP.lock().unwrap_or_else(|e| e.into_inner()) = Some((to, frames.max(1)));
                Ok(format!(
                    "ped at {here:?}: its position is written as {to:?} for {frames} frames"
                ))
            }
            Request::Spawn(key) => {
                self.ped().ok_or("no player")?;
                // The spawn call below runs synchronously on the
                // title's own thread: asked too close together — the
                // same model twice in a second, a spam of picks — the
                // title's spawn function can block and freeze the
                // whole game. One ask per ~45 frames (~2 s at 24 fps)
                // keeps it a click, not a machine-gun.
                let last = LAST_SPAWN_CALL.swap(frame, Ordering::Relaxed);
                if last != 0 && frame > last && frame - last < 45 {
                    return Err("a spawn was just asked — wait a moment".into());
                }
                // The title's own spawn call first — synchronous, the
                // vehicle is made the same update and the settle below
                // puts it on a free spot at the class's own reach.
                // CptnTrainer's creation request stays the fallback for
                // a build whose cheat table yields no spawn function.
                let spawn = match self.spawn_function() {
                    Ok(spawn) => spawn,
                    Err(why) => {
                        if let Some(line) = unsafe { self.vehicle_spawn_begin(key, frame) }? {
                            return Ok(line);
                        }
                        return Err(why);
                    }
                };
                // Aircraft and boats settle the safe way — memory
                // proofs only, no enumeration of the world's vehicles
                // anywhere in the spawn: even the remember-the-closest
                // search below is skipped for them, since a previous
                // big spawn can still be standing up when the next is
                // asked, and the search is exactly what cannot survive
                // touching it.
                let safe = self.spawn_needs_safe_settle(key);
                // The vehicle already closest of the spawned model is
                // remembered first: the settle must never pick it (the
                // player's own car, a parked one) instead of the fresh
                // spawn.
                // SAFETY: forwarded from this function's contract; the
                // player's place, then the closest vehicle of the model.
                let ignore = (|| -> Option<u64> {
                    if safe {
                        return None;
                    }
                    let me = unsafe { self.native(PLAYER_PED_ID, &[]) }.ok()?;
                    if me[0] == 0 {
                        return None;
                    }
                    let here =
                        unsafe { self.native(GET_ENTITY_COORDS, &[me[0], me[1], 1]) }.ok()?;
                    let (x, y, z) = (
                        f32::from_bits(here[0] as u32),
                        f32::from_bits((here[0] >> 32) as u32),
                        f32::from_bits(here[1] as u32),
                    );
                    let [xb, yb, zb] = [x, y, z].map(f32::to_bits);
                    let pos = [u64::from(xb) | u64::from(yb) << 32, u64::from(zb)];
                    unsafe {
                        self.native(
                            GET_CLOSEST_VEHICLE,
                            &[pos[0], pos[1], 150.0f32.to_bits() as u64, key, 0],
                        )
                    }
                    .ok()
                    .map(|v| v[0])
                    .filter(|&h| h != 0)
                })();
                // The spawn goes through the vehguard: the title's own
                // spawner faults inside its natives when the world is
                // not ready for it, and that fault was the crashlog's
                // second family — a refused spawn is not a crash.
                let call_at = spawn;
                // The pool's slots as they stand before the call: the
                // settle's diff names the vehicle the spawn made even
                // when the closest search cannot (a same-model car
                // nearer, or a drop past its radius) — and the safe
                // settle's own scan proves its vehicle in the same
                // slots, by memory reads alone.
                let snap = self
                    .vehicle_pool()
                    .and_then(|(storage, stride, slots_addr, capacity)| {
                        self.pool_slots(capacity, slots_addr)
                            .map(|before| SpawnSnap {
                                storage,
                                stride,
                                slots_addr,
                                capacity,
                                before,
                                born: frame,
                            })
                    });
                // SAFETY: what the title's vehicle cheats do on this
                // thread: the spawn with a model's key, behind the vehguard.
                let answer = unsafe { super::vehguard::guarded4(call_at, key, 0, 0, 0) };
                // A few seconds on, the vehicle it made has its live locks
                // and wanted state cleared (see `work`), then the settle
                // finds it and puts it on a free spot at the class's
                // reach — 4 m ahead for cars, motos and bikes, further
                // for the bigger classes — retiring earlier spawns
                // nearby and waking its physics. Like the settles,
                // only the latest spawn keeps its clean-up: piled-up
                // cleans would strip whatever vehicle is closest —
                // the player's own car included.
                {
                    let mut cleans = SPAWN_CLEAN.lock().unwrap_or_else(|e| e.into_inner());
                    cleans.clear();
                    cleans.push(frame + 90);
                }
                // A newer spawn supersedes the pending settles: only
                // the latest pick is teleported in — stale settles
                // would fight over the same closest vehicle, none
                // would finish, and the pile-up is what crashes the
                // game at the end.
                {
                    let mut pending = SPAWN_SETTLE.lock().unwrap_or_else(|e| e.into_inner());
                    pending.clear();
                    let mut safe_pending = SAFE_SPAWN_SETTLE.lock().unwrap_or_else(|e| e.into_inner());
                    safe_pending.clear();
                    if !safe {
                        pending.push((frame + 8, 40, ignore.unwrap_or(0), answer, key, snap));
                    } else {
                        // The cheat system's completion global as it
                        // stood before the call — the safe settle
                        // watches it change.
                        let cheat_before =
                            mem::read_u32(self.base + CHEAT_SPAWNED_ID_RVA).unwrap_or(0);
                        log(&format!(
                            "safe settle: armed for {key:#018x} — the completion global stands at {cheat_before:#x}"
                        ));
                        safe_pending.push(SafeSettle::armed(key, cheat_before, snap));
                    }
                }
                Ok(format!(
                    "vehicle {key:#018x} asked of the title's spawn (+{:#x}), answered {answer:#x}",
                    spawn - self.base,
                ))
            }
            Request::God(on) => {
                GOD.store(on, Ordering::Relaxed);
                GOD_AT.store(frame, Ordering::Relaxed);
                // SAFETY: forwarded from this function's contract; PLAYER_PED_ID takes no arguments.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                // SAFETY: as above; SET_ENTITY_INVINCIBLE with the reference's two slots and on or off.
                unsafe { self.native(SET_ENTITY_INVINCIBLE, &[me[0], me[1], u64::from(on)]) }?;
                // Kerosene's second half: the invincibility alone lets
                // some damage through.
                // SAFETY: as above; the reference and a bool.
                let _ = unsafe { self.native(SET_ENTITY_CAN_BE_DAMAGED, &[me[0], me[1], u64::from(!on)]) };
                Ok(format!(
                    "god mode {} (the player's reference {:#x} {:#x})",
                    if on { "on" } else { "off" },
                    me[0],
                    me[1]
                ))
            }
            Request::Teleport { to } => {
                // The occupied vehicle when there is one, else the ped
                // (CptnTrainer's teleport choice).
                // SAFETY: forwarded from this function's contract.
                let target = unsafe { self.noclip_target() }.ok_or("no player reference")?;
                let mut to = to;
                // A spot file gives no height (z = 0): ask the title for
                // the ground under the spot and stand on it; when the
                // ground is not streamed yet the ped is put at least 20 m
                // up (never underground) and the deferred ground snap,
                // retried while the area loads, sets it down.
                let mut needs_snap = false;
                if to[2].abs() < 0.5 {
                    needs_snap = true;
                    SNAP_LEFT.store(16, Ordering::Relaxed);
                    SNAP_AT.store(frame + 45, Ordering::Relaxed);
                    // The spot's collision is asked for first: the
                    // ground query below — and the snap's retries —
                    // find the terrain only once it has streamed in,
                    // not the void under the map.
                    let [x0, y0, z0] = to.map(f32::to_bits);
                    let spot = [u64::from(x0) | u64::from(y0) << 32, u64::from(z0)];
                    // SAFETY: as above; both take the place's two slots.
                    let _ = unsafe { self.native(REQUEST_COLLISION_AT_COORD, &spot) };
                    // SAFETY: as above; the sphere's place, its radius
                    // and the control flags.
                    let _ = unsafe {
                        self.native(
                            LOAD_SCENE_START_SPHERE,
                            &[spot[0], spot[1], 500.0f32.to_bits() as u64, 0],
                        )
                    };
                    *SNAP_XY.lock().unwrap_or_else(|e| e.into_inner()) = Some((to[0], to[1]));
                    let [x, y, _] = to.map(f32::to_bits);
                    let mut ground = Out([0u64; 2]);
                    let mut normal = Out([0u64; 2]);
                    // The spot's z is a placeholder (0): the ground is
                    // asked for from high above, or the query looks under
                    // the map and finds nothing.
                    let args = [
                        u64::from(x) | u64::from(y) << 32,
                        3000.0f32.to_bits() as u64,
                        std::ptr::from_mut(&mut ground).cast::<u8>() as usize as u64,
                        std::ptr::from_mut(&mut normal).cast::<u8>() as usize as u64,
                    ];
                    // SAFETY: as above; the native writes two Vector3s
                    // through the two pointers, each buffer 16 bytes.
                    if let Ok(out) = unsafe { self.native(GET_GROUND_Z_AND_NORMAL, &args) }
                        && out[0] != 0
                    {
                        // z is the third float: the low half of the
                        // second slot, as the coords are packed. An
                        // exact 0.0 is the failed query's leftover, not
                        // a place — sea level is never exactly zero.
                        let gz = f32::from_bits(ground[1] as u32);
                        if gz.is_finite() && gz.abs() > 0.01 && gz.abs() < 1.0e5 {
                            to[2] = gz + 0.5;
                        }
                    }
                    if to[2].abs() < 0.5 {
                        // No ground answered (the area is not streamed):
                        // 20 m up, the snap retries set the ped down.
                        to[2] = 20.0;
                    }
                }
                // The undo's record: where the target stands, before it
                // moves. GET_ENTITY_COORDS packs the same way — x and y
                // in the first slot's halves, z in the second.
                if let Ok(here) = unsafe { self.native(GET_ENTITY_COORDS, &[target[0], target[1], 0]) }
                {
                    let hx = f32::from_bits(here[0] as u32);
                    let hy = f32::from_bits((here[0] >> 32) as u32);
                    let hz = f32::from_bits(here[1] as u32);
                    if hx.is_finite() && hy.is_finite() && hz.is_finite() {
                        *LAST_TP.lock().unwrap_or_else(|e| e.into_inner()) = Some([hx, hy, hz]);
                    }
                }
                let [x, y, z] = to.map(f32::to_bits);
                let place = [u64::from(x) | u64::from(y) << 32, u64::from(z)];
                // The three axis flags off and the area cleared, as the studio's earlier games' trainers call it
                // (what the flags do here is not checked); the last float 0.
                // SAFETY: as above; SET_ENTITY_COORDS with its nine slots.
                unsafe {
                    self.native(
                        SET_ENTITY_COORDS,
                        &[target[0], target[1], place[0], place[1], 0, 0, 0, 1, 0],
                    )
                }?;
                // A spot file gives no height (z = 0): once the ground has
                // had time to stream in, set the ped back on it (retried).
                if needs_snap {
                    SNAP_LEFT.store(8, Ordering::Relaxed);
                    SNAP_AT.store(frame + 45, Ordering::Relaxed);
                }
                // SAFETY: forwarded from this function's contract.
                let world = unsafe { self.world_position() };
                Ok(format!(
                    "the player set at ({:.1}, {:.1}, {:.1}); now at {world:?} in the world ({:?} as the ped keeps it)",
                    to[0],
                    to[1],
                    to[2],
                    self.position()
                ))
            }
            Request::Waypoint => {
                // SAFETY: forwarded from this function's contract; both take no arguments.
                let (active, coords) = unsafe {
                    (
                        self.native(IS_WAYPOINT_ACTIVE, &[]),
                        self.native(GET_ACTIVE_WAYPOINT_COORDS, &[]),
                    )
                };
                if active.is_ok_and(|out| out[0] == 0) {
                    return Err("no waypoint is set on the map".into());
                }
                let out =
                    coords.map_err(|why| format!("the waypoint's place does not read: {why}"))?;
                let to = [out[0] as u32, (out[0] >> 32) as u32, out[1] as u32].map(f32::from_bits);
                if !to.iter().all(|c| c.is_finite() && c.abs() < 1.0e6) {
                    return Err(format!("the waypoint's place does not read: {to:?}"));
                }
                // SAFETY: forwarded from this function's contract.
                unsafe { self.perform(&Request::Teleport { to }, frame) }
            }
            Request::Lift(by) => {
                // SAFETY: forwarded from this function's contract.
                let [x, y, z] = unsafe { self.world_position() }
                    .ok_or("the player's place in the world does not read")?;
                // SAFETY: as above.
                unsafe { self.perform(&Request::Teleport { to: [x, y, z + by] }, frame) }
            }
            Request::PlayNearest => {
                // CptnMath's play-as-nearest: the guards, the closest
                // valid ped within 10 m, the switch.
                // SAFETY: forwarded from this function's contract.
                unsafe { self.swap_guard()? };
                // SAFETY: as above.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                let Some(at) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                let Some((storage, stride, slots_addr, capacity)) = self.pool_at(PED_POOL_RVA)
                else {
                    return Err("the ped pool does not read".into());
                };
                let Some(slots) = self.pool_slots(capacity, slots_addr) else {
                    return Err("the ped pool does not read".into());
                };
                let mut near: Vec<(f32, usize)> = Vec::new();
                for (i, &slot) in slots.iter().enumerate() {
                    if (slot & 0x1FFFF) != 0x1FFFF {
                        continue;
                    }
                    let entity = storage + i * stride as usize;
                    if entity == ped_ptr {
                        continue;
                    }
                    let Some(pos) = self.entity_pos(entity) else {
                        continue;
                    };
                    let d = (pos[0] - at[0]).hypot(pos[1] - at[1]);
                    if d < 10.0 {
                        near.push((d, entity));
                    }
                }
                near.sort_by(|a, b| a.0.total_cmp(&b.0));
                let yes = |hash: u64, args: &[u64]| -> bool {
                    // SAFETY: as above.
                    unsafe { self.native(hash, args) }.is_ok_and(|r| r[0] & 0xff != 0)
                };
                // CptnMath's filter: exists, alive, human, not a story
                // character — nearest first.
                let mut picked = None;
                for (_, entity) in near {
                    let p = unsafe { self.entity_guid(entity) };
                    if p[0] == 0
                        || !yes(DOES_ENTITY_EXIST, &p)
                        || yes(IS_PED_DEAD_OR_DYING, &[p[0], p[1], 1])
                        || !yes(IS_PED_HUMAN, &p)
                    {
                        continue;
                    }
                    // SAFETY: as above; the persistent-character lookup.
                    let story =
                        unsafe { self.native(GET_PERSCHAR_INDEX_FROM_PED_INDEX, &[p[0], p[1]]) }
                            .ok()
                            .filter(|r| r[0] != 0)
                            .and_then(|i| {
                                unsafe { self.native(GET_PERSCHAR_INFO_HASH, &[i[0], i[1]]) }.ok()
                            })
                            .is_some_and(|r| r[0] as u32 != 0);
                    if !story {
                        picked = Some((p, entity));
                        break;
                    }
                }
                let Some((p, entity)) = picked else {
                    return Err("nobody within 10 m".into());
                };
                // Save only the model of the NPC being taken over. No
                // nearby ped handles or other world entities are stored.
                let model = ped_model_key(entity);
                if let Some(why) = unsafe { self.swap_busy([me[0], me[1]]) } {
                    return Err(why.into());
                }
                // SAFETY: as above.
                if unsafe { self.become_ped([me[0], me[1]], p) } {
                    if let Some(model) = model {
                        save_body(Some(model));
                    } else {
                        log(
                            "body switch: model key could not be read; auto-restore kept its previous model",
                        );
                    }
                    let mut orig = SWAP_ORIGINAL.lock().unwrap_or_else(|e| e.into_inner());
                    if orig.is_none() {
                        *orig = Some([me[0], me[1]]);
                    }
                    drop(orig);
                    Ok("You are them now (Back to yourself to return).".into())
                } else {
                    Err("the game did not switch".into())
                }
            }
            Request::BackToMe => {
                let own = (*SWAP_ORIGINAL.lock().unwrap_or_else(|e| e.into_inner()))
                    .ok_or("you are yourself")?;
                let yes = |hash: u64, args: &[u64]| -> bool {
                    // SAFETY: forwarded from this function's contract.
                    unsafe { self.native(hash, args) }.is_ok_and(|r| r[0] & 0xff != 0)
                };
                if !yes(DOES_ENTITY_EXIST, &own) {
                    *SWAP_ORIGINAL.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    return Err("your own ped is gone".into());
                }
                // SAFETY: as above.
                unsafe { self.swap_guard()? };
                // SAFETY: as above.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                if let Some(why) = unsafe { self.swap_busy([me[0], me[1]]) } {
                    return Err(why.into());
                }
                // SAFETY: as above.
                // CptnMath's restore order: unhide first, then take
                // control - the original was invisible, frozen and
                // collisionless since the swap out.
                // SAFETY: as above; the reference's two slots first.
                unsafe {
                    let _ = self.native(SET_ENTITY_INVINCIBLE, &[own[0], own[1], 0]);
                    let _ = self.native(FREEZE_ENTITY_POSITION, &[own[0], own[1], 0]);
                    let _ = self.native(SET_ENTITY_COLLISION, &[own[0], own[1], 1, 1, 0]);
                    let _ = self.native(SET_ENTITY_VISIBLE, &[own[0], own[1], 1]);
                }
                // SAFETY: as above.
                if unsafe { self.become_ped([me[0], me[1]], own) } {
                    *SWAP_ORIGINAL.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    save_body(None);
                    Ok("Back to yourself.".into())
                } else {
                    Err("the game did not switch".into())
                }
            }
            Request::TeleportObjective => {
                // CptnMath's route end: the first mission GPS slot with
                // a route, its end point — then the teleport's own way.
                let yes = |s: u64| {
                    // SAFETY: forwarded from this function's contract.
                    unsafe { self.native(HAS_ROUTE_IN_GPS_SLOT, &[s]) }
                        .is_ok_and(|r| r[0] & 0xff != 0)
                };
                let Some(slot) = [1u64, 2, 3].into_iter().find(|&s| yes(s)) else {
                    return Err("no mission route — start a mission first".into());
                };
                let mut dist = u64::from((-0.001f32).to_bits());
                let mut at = Out([0u64; 4]);
                let mut dir = Out([0u64; 4]);
                // SAFETY: as above; the native writes the distance, the
                // end point and the direction through the three pointers,
                // each buffer 16 bytes and more.
                let out = unsafe {
                    self.native(
                        GET_ROUTE_END,
                        &[
                            slot,
                            std::ptr::from_mut(&mut dist).cast::<u8>() as usize as u64,
                            std::ptr::from_mut(&mut at).cast::<u8>() as usize as u64,
                            std::ptr::from_mut(&mut dir).cast::<u8>() as usize as u64,
                            1,
                        ],
                    )
                }?;
                let _ = out;
                // CptnMath's unpacking: x, y and z as the Vector3 slots
                // hold them, low half first.
                let v = [
                    f32::from_bits(at[0] as u32),
                    f32::from_bits((at[0] >> 32) as u32),
                    f32::from_bits(at[1] as u32),
                ];
                if !v.iter().all(|c| c.is_finite()) || v == [0.0; 3] {
                    return Err("the mission route gave no end point".into());
                }
                // SAFETY: as above; the teleport's own handling from here.
                unsafe { self.perform(&Request::Teleport { to: v }, frame) }
            }
            Request::NukeWaypoint => {
                // CptnMath's nuke: never closer than 150 m, the centre
                // and eight around at 15 m, type 55 at scale 10.
                // SAFETY: forwarded from this function's contract.
                let active =
                    unsafe { self.native(IS_WAYPOINT_ACTIVE, &[]) }.is_ok_and(|r| r[0] & 0xff != 0);
                if !active {
                    return Err("no waypoint set on the map".into());
                }
                // SAFETY: as above.
                let wp = unsafe { self.native(GET_ACTIVE_WAYPOINT_COORDS, &[]) }?;
                let (x, y) = (
                    f32::from_bits(wp[0] as u32),
                    f32::from_bits((wp[0] >> 32) as u32),
                );
                if !x.is_finite() || !y.is_finite() {
                    return Err("the waypoint gave no position".into());
                }
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                let Some(p) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                let d = (x - p[0]).hypot(y - p[1]);
                if d < 150.0 {
                    return Err(format!(
                        "the waypoint is only {d:.0} m away (at least 150 m)"
                    ));
                }
                // The ground at the waypoint when it answers, else the
                // player's own height: the explosions are forgiving.
                let mut ground = Out([0u64; 2]);
                let mut normal = Out([0u64; 2]);
                let xy = u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32;
                // SAFETY: as above; the query writes two Vector3s
                // through the two pointers, each buffer 16 bytes.
                let hit = unsafe {
                    self.native(
                        GET_GROUND_Z_AND_NORMAL,
                        &[
                            xy,
                            u64::from(3000.0f32.to_bits()),
                            std::ptr::from_mut(&mut ground).cast::<u8>() as usize as u64,
                            normal.as_mut_ptr() as u64,
                        ],
                    )
                };
                let gz = f32::from_bits(ground[1] as u32);
                let z = if hit.is_ok() && gz.is_finite() && gz.abs() > 0.01 && gz.abs() < 1.0e5 {
                    gz
                } else {
                    p[2]
                };
                let mut boom = 0;
                for k in 0..9u32 {
                    let (sx, sy) = if k == 0 {
                        (x, y)
                    } else {
                        let (s, c) = ((k - 1) as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                        (x + 15.0 * c, y + 15.0 * s)
                    };
                    let at_xy = u64::from(sx.to_bits()) | u64::from(sy.to_bits()) << 32;
                    // SAFETY: as above; CptnMath's exact slot list.
                    if unsafe {
                        self.native(
                            ADD_EXPLOSION,
                            &[
                                at_xy,
                                u64::from(z.to_bits()),
                                55,
                                u64::from(10.0f32.to_bits()),
                                1,
                                0,
                                u64::from(1.0f32.to_bits()),
                            ],
                        )
                    }
                    .is_ok()
                    {
                        boom += 1;
                    }
                }
                Ok(format!(
                    "boom at the waypoint, {d:.0} m away ({boom} explosions)"
                ))
            }
            Request::NudgeForward | Request::NudgeUp => {
                // CptnMath's nudges: the camera's yaw for forward,
                // straight up for the other — the teleport path takes
                // the vehicle along.
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                let Some(p) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                let to = if matches!(*request, Request::NudgeUp) {
                    [p[0], p[1], p[2] + 20.0]
                } else {
                    // SAFETY: forwarded from this function's contract;
                    // the camera rotation is a vector.
                    let (ahead, _) = unsafe { self.camera_level() };
                    [p[0] + 50.0 * ahead[0], p[1] + 50.0 * ahead[1], p[2]]
                };
                // SAFETY: as above; the teleport's own path.
                unsafe { self.perform(&Request::Teleport { to }, frame) }
            }
            Request::BringNearestVehicle => {
                // CptnMath's bring-nearest: the closest vehicle within
                // 60 m put 3 m ahead of the player, on its wheels.
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                let Some(at) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                let Some((storage, stride, slots_addr, capacity)) = self.pool_at(VEHICLE_POOL_RVA)
                else {
                    return Err("the vehicle pool does not read".into());
                };
                let Some(slots) = self.pool_slots(capacity, slots_addr) else {
                    return Err("the vehicle pool does not read".into());
                };
                let mut best: Option<(f32, [u64; 2])> = None;
                for (i, &slot) in slots.iter().enumerate() {
                    if (slot & 0x1FFFF) != 0x1FFFF {
                        continue;
                    }
                    let entity = storage + i * stride as usize;
                    let Some(pos) = self.entity_pos(entity) else {
                        continue;
                    };
                    let d = (pos[0] - at[0]).hypot(pos[1] - at[1]);
                    if d >= 60.0 || best.is_some_and(|(bd, _)| d >= bd) {
                        continue;
                    }
                    // SAFETY: forwarded from this function's contract.
                    let h = unsafe { self.entity_guid(entity) };
                    if h[0] == 0 {
                        continue;
                    }
                    // Not the one the player sits in.
                    // SAFETY: as above.
                    let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
                        .ok()
                        .filter(|r| r[0] != 0);
                    if let Some(me) = me {
                        // SAFETY: as above.
                        if let Ok(own) =
                            unsafe { self.native(GET_VEHICLE_PED_IS_IN, &[me[0], me[1], 0]) }
                        {
                            if own[0] == h[0] && own[1] == h[1] {
                                continue;
                            }
                        }
                    }
                    best = Some((d, h));
                }
                let Some((d, h)) = best else {
                    return Err("no vehicle within 60 m".into());
                };
                // 3 m ahead, the camera's yaw — CptnMath's drop.
                // SAFETY: as above.
                let (ahead, _) = unsafe { self.camera_level() };
                let to = [
                    at[0] + 3.0 * ahead[0],
                    at[1] + 3.0 * ahead[1],
                    at[2] + 0.5,
                ];
                let xy = u64::from(to[0].to_bits()) | (u64::from(to[1].to_bits()) << 32);
                // SAFETY: as above; SET_ENTITY_COORDS takes the packed place.
                let _ = unsafe {
                    self.native(
                        SET_ENTITY_COORDS,
                        &[h[0], h[1], xy, u64::from(to[2].to_bits()), 0, 0, 0, 1, 0],
                    )
                };
                // SAFETY: as above; CptnMath puts it on its wheels.
                let _ = unsafe { self.native(SET_ON_GROUND_PROPERLY, &[h[0], h[1]]) };
                Ok(format!(
                    "The nearest vehicle ({d:.0} m away) is in front of you."
                ))
            }
            Request::PlaySaved => {
                let model = (*BODY_SAVED.lock().unwrap_or_else(|e| e.into_inner()))
                    .ok_or("no saved body: play as someone first")?;
                if !scriptthread::open() {
                    return Err("the title's script threads are not hooked: no spawning".into());
                }
                // SAFETY: forwarded from this function's contract.
                let valid = [IS_MODEL_VALID, IS_MODEL_A_PED].iter().all(|&id| {
                    unsafe { self.native(id, &[model]) }.is_ok_and(|r| r[0] & 0xff != 0)
                });
                if !valid {
                    return Err("the saved body's model is not valid here".into());
                }
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                // The switch tears the possession state when seated
                // (swap_busy's crash note): refused before the spawn is
                // even posted, in the weapon drop check's shape.
                // SAFETY: as above; the lookup reads the player's own state.
                if unsafe { self.driven_vehicle() }.is_ok_and(|v| v != [0, 0]) {
                    return Err("Get out of the vehicle first and try again.".into());
                }
                let Some(p) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                Self::post_ped_spawn(model, 0, p, frame, 4, true);
                Ok("The saved body is on the way; you take it when it lands.".into())
            }
            Request::SaveCharacterSlot(slot) => {
                let i = slot.min(9);
                if SWAP_ORIGINAL
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_none()
                {
                    return Err(
                        "Play as a person first; only the character you control can be saved here."
                            .into(),
                    );
                }
                let ped = self.ped().ok_or("no current player character")?;
                let model =
                    ped_model_key(ped).ok_or("could not read the current character model")?;
                let valid = [IS_MODEL_VALID, IS_MODEL_A_PED].iter().all(|&id| {
                    // SAFETY: both title natives accept one model key.
                    unsafe { self.native(id, &[model]) }.is_ok_and(|r| r[0] & 0xff != 0)
                });
                if !valid {
                    return Err(
                        "the current character model is not valid in this game build".into(),
                    );
                }
                *PED_SLOTS[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(model);
                crate::settings::write_through(|doc| {
                    doc.set(
                        &format!("peds.{}.model", i + 1),
                        crate::settings::text(format!("{model:x}")),
                    );
                });
                let name = PED_NAMES[i]
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                Ok(if name.is_empty() {
                    format!("Character slot {} saved.", i + 1)
                } else {
                    format!("Character slot {} ({name}) saved.", i + 1)
                })
            }
            Request::PlayCharacterSlot(slot) => {
                let i = slot.min(9);
                let model = (*PED_SLOTS[i].lock().unwrap_or_else(|e| e.into_inner()))
                    .ok_or_else(|| format!("character slot {} is empty", i + 1))?;
                if !scriptthread::open() {
                    return Err("the title's script threads are not hooked: no spawning".into());
                }
                let valid = [IS_MODEL_VALID, IS_MODEL_A_PED].iter().all(|&id| {
                    // SAFETY: both title natives accept one model key.
                    unsafe { self.native(id, &[model]) }.is_ok_and(|r| r[0] & 0xff != 0)
                });
                if !valid {
                    return Err("the saved character model is not valid in this game build".into());
                }
                let ped = self.ped().ok_or("no current player character")?;
                // The switch tears the possession state when seated
                // (swap_busy's crash note): refused before the spawn is
                // even posted, in the weapon drop check's shape.
                // SAFETY: as above; the lookup reads the player's own state.
                if unsafe { self.driven_vehicle() }.is_ok_and(|v| v != [0, 0]) {
                    return Err("Get out of the vehicle first and try again.".into());
                }
                let at = self
                    .entity_pos(ped)
                    .ok_or("the current character has no position")?;
                Self::post_ped_spawn(model, 0, at, frame, 4, false);
                Ok(format!(
                    "Character slot {} is loading; you take it when ready.",
                    i + 1
                ))
            }
            Request::SpawnModel(model) => {
                let entry = crate::peds::find(model).ok_or("unknown character model")?;
                if !scriptthread::open() {
                    return Err(
                        "the title's script threads are not hooked: no spawning".into(),
                    );
                }
                let valid = [IS_MODEL_VALID, IS_MODEL_A_PED].iter().all(|&id| {
                    // SAFETY: both title natives accept one full-width model key.
                    unsafe { self.native(id, &[model]) }.is_ok_and(|r| r[0] & 0xff != 0)
                });
                if !valid {
                    return Err("this model is not valid in this game build".into());
                }
                let ped = self.ped().ok_or("no current player character")?;
                let at = self
                    .entity_pos(ped)
                    .ok_or("the current character has no position")?;
                // Kind 0 lands in the plain-NPC arm: no bodyguard setup,
                // no switch — the spawn walks its own life.
                Self::post_ped_spawn(model, 0, at, frame, 0, false);
                Ok(format!("{} is spawning nearby.", entry.name))
            }
            Request::PlayModel(model) => {
                let entry = crate::peds::find(model).ok_or("unknown character model")?;
                if !scriptthread::open() {
                    return Err(
                        "the title's script threads are not hooked: no model switching".into(),
                    );
                }
                let valid = [IS_MODEL_VALID, IS_MODEL_A_PED].iter().all(|&id| {
                    // SAFETY: both title natives accept one full-width model key.
                    unsafe { self.native(id, &[model]) }.is_ok_and(|r| r[0] & 0xff != 0)
                });
                if !valid {
                    return Err(format!("the game rejected the model {}", entry.name));
                }
                let ped = self.ped().ok_or("no current player character")?;
                // The switch tears the possession state when seated
                // (swap_busy's crash note): refused before the spawn is
                // even posted, in the weapon drop check's shape.
                // SAFETY: as above; the lookup reads the player's own state.
                if unsafe { self.driven_vehicle() }.is_ok_and(|v| v != [0, 0]) {
                    return Err("Get out of the vehicle first and try again.".into());
                }
                let at = self
                    .entity_pos(ped)
                    .ok_or("the current character has no position")?;
                Self::post_ped_spawn(model, 0, at, frame, 4, false);
                Ok(format!(
                    "{} is loading; you take it when ready.",
                    entry.name
                ))
            }
            Request::SaveSlot(i) => {
                // CptnMath's multi-slot save: the player's place and
                // facing, written through to the settings file.
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                let Some(p) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                let heading = mem::read_vec(ped_ptr + 0x50, 8)
                    .map(|b| f32::from_le_bytes(b[4..8].try_into().unwrap_or([0; 4])))
                    .unwrap_or(0.0);
                let at = [p[0], p[1], p[2], heading];
                *POS_SLOTS[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
                write_pos_slot(i, at);
                Ok(format!(
                    "Slot {} saved — {:.0}, {:.0}, {:.0}.",
                    i + 1,
                    p[0],
                    p[1],
                    p[2]
                ))
            }
            Request::TeleportSlot(i) => {
                let at = *POS_SLOTS[i].lock().unwrap_or_else(|e| e.into_inner());
                let Some(at) = at else {
                    return Err(format!("slot {} is empty — save into it first", i + 1));
                };
                // The teleport's own path: the occupied vehicle comes
                // along, the ground snap covers the landing.
                // SAFETY: forwarded from this function's contract.
                unsafe {
                    self.perform(
                        &Request::Teleport {
                            to: [at[0], at[1], at[2]],
                        },
                        frame,
                    )
                }
            }
            Request::SkipCheckpoint => {
                // CptnMath's mission skip: the script event submitted
                // inside a thread whose program owns the event type —
                // the payload's first slot is the stage-skip code, the
                // player bitmask its target.
                if !scriptthread::open() {
                    return Err("the title's script threads are not hooked".into());
                }
                scriptthread::post(Want::OwnsType(MISSION_EVENT_TYPE), move |ctx| {
                    let result: Result<&str, &str> = (|| {
                        let block = ctx.script_block().ok_or("no script block in this thread")?;
                        let prog =
                            script_program(block).ok_or("the script program did not answer")?;
                        let rec = type_record(prog, MISSION_EVENT_TYPE)
                            .ok_or("no event type in this script program")?;
                        let mut payload = Out([0u64; 0x1b0 / 8]);
                        payload[0] = u64::from(SKIP_STAGE);
                        let tyo = Out([0u64, 0, rec as u64]);
                        let player = ctx.native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0]);
                        let mut bits = Out([1u64 << (player & 63)]);
                        ctx.native(
                            SUBMIT_SCRIPT_EVENT,
                            &[
                                payload.as_ptr() as u64,
                                tyo.as_ptr() as u64,
                                std::ptr::from_mut(&mut bits).cast::<u8>() as usize as u64,
                            ],
                        )
                        .ok_or("the submit command is not bound")?;
                        Ok("the stage skip is in")
                    })();
                    match result {
                        Ok(s) => log(&format!("mission: {s}")),
                        Err(e) => log(&format!("mission: skip failed: {e}")),
                    }
                });
                Ok("Asked the title to skip — the mission jumps when a script takes it.".into())
            }
            Request::SpawnGuards(count) => {
                // The bodyguards are the nearest real people, converted:
                // CptnMath spawns theirs through the script tasks, which
                // only answer on the game's own script threads — the
                // title's main thread, where the trainer's hook runs,
                // never sees the tasks complete. Conversion needs no
                // spawning at all: the crowd is already here.
                // SAFETY: forwarded from this function's contract.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                let Some(at) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                let Some((storage, stride, slots_addr, capacity)) = self.pool_at(PED_POOL_RVA)
                else {
                    return Err("the ped pool does not read".into());
                };
                let Some(slots) = self.pool_slots(capacity, slots_addr) else {
                    return Err("the ped pool does not read".into());
                };
                // Nearest first within 30 m: exists, alive, human, not a
                // player, not a mission entity — CptnMath's filter, and
                // not already one of ours.
                let mut near: Vec<(f32, [u64; 2])> = Vec::new();
                let ours: Vec<[u64; 2]> = GUARDS_LIST
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let yes = |hash: u64, args: &[u64]| -> bool {
                    // SAFETY: as above.
                    unsafe { self.native(hash, args) }.is_ok_and(|r| r[0] & 0xff != 0)
                };
                for (i, &slot) in slots.iter().enumerate() {
                    if (slot & 0x1FFFF) != 0x1FFFF {
                        continue;
                    }
                    let entity = storage + i * stride as usize;
                    if entity == ped_ptr {
                        continue;
                    }
                    let Some(pos) = self.entity_pos(entity) else {
                        continue;
                    };
                    let d = (pos[0] - at[0]).hypot(pos[1] - at[1]);
                    if d >= 30.0 {
                        continue;
                    }
                    let h = unsafe { self.entity_guid(entity) };
                    if h[0] == 0 || [h[0], h[1]] == [me[0], me[1]] || ours.contains(&[h[0], h[1]]) {
                        continue;
                    }
                    if !yes(DOES_ENTITY_EXIST, &[h[0], h[1]])
                        || yes(IS_PED_DEAD_OR_DYING, &[h[0], h[1], 1])
                        || !yes(IS_PED_HUMAN, &[h[0], h[1]])
                        || yes(IS_PED_A_PLAYER, &[h[0], h[1]])
                        || yes(IS_ENTITY_A_MISSION_ENTITY, &[h[0], h[1]])
                    {
                        continue;
                    }
                    near.push((d, [h[0], h[1]]));
                }
                near.sort_by(|a, b| a.0.total_cmp(&b.0));
                if near.is_empty() {
                    return Err("nobody near enough to recruit (30 m)".into());
                }
                // CptnMath's squad semantics: recruiting replaces — the
                // standing guards are dismissed first, so picking a new
                // count never stacks or blocks.
                let old_guards =
                    std::mem::take(&mut *GUARDS_LIST.lock().unwrap_or_else(|e| e.into_inner()));
                if !old_guards.is_empty() && scriptthread::open() {
                    scriptthread::post(Want::Any, move |ctx| {
                        let me = ctx
                            .native(PLAYER_PED_ID, &[])
                            .map_or([0, 0], |r| [r[0], r[1]]);
                        for ped in old_guards {
                            let exists = ctx
                                .native(DOES_ENTITY_EXIST, &[ped[0], ped[1]])
                                .is_some_and(|r| r[0] & 0xff != 0);
                            if !exists {
                                continue;
                            }
                            ctx.native(GROUP_REMOVE, &[me[0], me[1], ped[0], ped[1], 1, 1]);
                            ctx.native(GUARD_TASKS_CLEAR, &[ped[0], ped[1], 0xE0D2_835F]);
                            ctx.native(GUARD_RESET, &[ped[0], ped[1], 0]);
                            ctx.native(SET_ENTITY_AS_MISSION_ENTITY, &[ped[0], ped[1], 1, 1]);
                            let mut e = Out(ped);
                            ctx.native(
                                DELETE_PED,
                                &[std::ptr::from_mut(&mut e).cast::<u8>() as usize as u64],
                            );
                        }
                    });
                }
                let mut made = 0;
                for (_, h) in near.into_iter().take(count) {
                    // SAFETY: as above; CptnMath's exact configuration.
                    unsafe { self.setup_guard(h) };
                    GUARDS_LIST
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(h);
                    made += 1;
                }
                Ok(format!(
                    "{made} bodyguard(s) recruited — they follow you, into the car too."
                ))
            }
            Request::SpawnPeds { model, count, kind } => {
                // CptnMath's validity gate: a model that is a ped here.
                // SAFETY: forwarded from this function's contract.
                let valid = [IS_MODEL_VALID, IS_MODEL_A_PED].iter().all(|&id| {
                    unsafe { self.native(id, &[model]) }.is_ok_and(|r| r[0] & 0xff != 0)
                });
                if !valid {
                    return Err("not a valid person here".into());
                }
                if !scriptthread::open() {
                    return Err("the title's script threads are not hooked — no spawning".into());
                }
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                let Some(p) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                for i in 0..count {
                    Self::post_ped_spawn(model, i, p, frame, kind, false);
                }
                if kind == 3 {
                    Ok(format!(
                        "{count} enemy(ies) on the way — they come for you."
                    ))
                } else {
                    Ok(format!("{count} person(s) on the way."))
                }
            }
            Request::SpawnCopyNearest => {
                let Some(model) = self.nearest_ped_model() else {
                    return Err("nobody near enough to copy".into());
                };
                // CptnMath's validity gate, as the spawner's own.
                // SAFETY: forwarded from this function's contract.
                let valid = [IS_MODEL_VALID, IS_MODEL_A_PED].iter().all(|&id| {
                    unsafe { self.native(id, &[model]) }.is_ok_and(|r| r[0] & 0xff != 0)
                });
                if !valid {
                    return Err("the nearest one's model is not valid here".into());
                }
                if !scriptthread::open() {
                    return Err("the title's script threads are not hooked — no spawning".into());
                }
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                let Some(p) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                Self::post_ped_spawn(model, 0, p, frame, 2, false);
                Ok("A copy of the nearest person is on the way.".into())
            }
            Request::DismissGuards => {
                let list =
                    std::mem::take(&mut *GUARDS_LIST.lock().unwrap_or_else(|e| e.into_inner()));
                if list.is_empty() {
                    return Err("no bodyguards out".into());
                }
                // CptnMath's dismissal is a script-thread affair: the
                // ungroup, the task clear and the delete only bite from
                // the title's own scripts — the main-thread delete the
                // trainer first had left every guard standing.
                if !scriptthread::open() {
                    GUARDS_LIST
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .extend(list);
                    return Err(
                        "the title's script threads are not hooked — cannot dismiss".into()
                    );
                }
                let n = list.len();
                scriptthread::post(Want::Any, move |ctx| {
                    let me = ctx
                        .native(PLAYER_PED_ID, &[])
                        .map_or([0, 0], |r| [r[0], r[1]]);
                    let mut gone = 0usize;
                    for ped in list {
                        let exists = ctx
                            .native(DOES_ENTITY_EXIST, &[ped[0], ped[1]])
                            .is_some_and(|r| r[0] & 0xff != 0);
                        if !exists {
                            continue;
                        }
                        // CptnMath's exact sequence: out of the player's
                        // group, tasks cleared, reset, mission entity,
                        // delete by guid pointer.
                        ctx.native(GROUP_REMOVE, &[me[0], me[1], ped[0], ped[1], 1, 1]);
                        ctx.native(GUARD_TASKS_CLEAR, &[ped[0], ped[1], 0xE0D2_835F]);
                        ctx.native(GUARD_RESET, &[ped[0], ped[1], 0]);
                        ctx.native(SET_ENTITY_AS_MISSION_ENTITY, &[ped[0], ped[1], 1, 1]);
                        let mut e = Out(ped);
                        ctx.native(
                            DELETE_PED,
                            &[std::ptr::from_mut(&mut e).cast::<u8>() as usize as u64],
                        );
                        gone += 1;
                    }
                    log(&format!("guards: {gone} dismissed on the script thread"));
                });
                Ok(format!("{n} bodyguard(s) dismissed."))
            }
            Request::MakeMine => {
                // CptnMath's claim: the car the player is in, else the
                // closest one — the guid kept for the recall.
                // SAFETY: forwarded from this function's contract.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                // SAFETY: as above; the occupied car first, the closest
                // within 40 m else.
                let v = unsafe { self.player_vehicle(&me) }?;
                *MY_CAR.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
                Ok("This vehicle is yours now — Bring my vehicle recalls it.".into())
            }
            Request::BringMine => {
                let v = (*MY_CAR.lock().unwrap_or_else(|e| e.into_inner()))
                    .ok_or("no vehicle is yours yet — Make this vehicle mine first")?;
                // SAFETY: forwarded from this function's contract.
                let exists = unsafe { self.native(DOES_ENTITY_EXIST, &[v[0], v[1]]) }
                    .is_ok_and(|r| r[0] & 0xff != 0);
                if !exists {
                    *MY_CAR.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    return Err("your vehicle is gone — the title reclaimed it".into());
                }
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                let Some(p) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                // CptnMath's spot: five meters ahead, the facing read
                // from the ped's own memory at +0x50.
                let rot = mem::read_vec(ped_ptr + 0x50, 8)
                    .map(|b| {
                        let x = f32::from_le_bytes(b[0..4].try_into().unwrap_or([0; 4]));
                        let y = f32::from_le_bytes(b[4..8].try_into().unwrap_or([0; 4]));
                        // CptnMath normalizes the facing before scaling —
                        // the raw vector is not always unit length.
                        let len = x.hypot(y);
                        if len > 0.001 {
                            [x / len, y / len]
                        } else {
                            [0.0, 1.0]
                        }
                    })
                    .unwrap_or([0.0, 1.0]);
                let to = [p[0] + rot[0] * 5.0, p[1] + rot[1] * 5.0, p[2] + 0.5];
                // Already here? CptnMath refuses the pointless move —
                // the car's place straight from the title, one call.
                // SAFETY: as above; the coordinates native with its flag.
                if let Ok(q) = unsafe { self.native(GET_ENTITY_COORDS, &[v[0], v[1], 0]) } {
                    let (qx, qy) = (
                        f32::from_bits(q[0] as u32),
                        f32::from_bits((q[0] >> 32) as u32),
                    );
                    if qx.is_finite() && (qx - p[0]).hypot(qy - p[1]) < 8.0 {
                        return Err("your car is right here".into());
                    }
                }
                let [x, y, z] = to.map(f32::to_bits);
                let place = [u64::from(x) | u64::from(y) << 32, u64::from(z)];
                // SAFETY: as above; the same nine-slot form the teleports use.
                unsafe {
                    self.native(
                        SET_ENTITY_COORDS,
                        &[v[0], v[1], place[0], place[1], 0, 0, 0, 1, 0],
                    )
                }?;
                // SAFETY: as above; CptnMath's settling on the wheels.
                let _ = unsafe { self.native(SET_ON_GROUND_PROPERLY, &[v[0], v[1], 0, 0, 0]) };
                Ok("Your car is here.".into())
            }
            Request::ForgetMine => {
                if MY_CAR
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                    .is_some()
                {
                    Ok("The vehicle is no longer yours.".into())
                } else {
                    Err("no vehicle is yours yet".into())
                }
            }
            Request::RemoveTracker => {
                // CptnMath's tracker removal (worldsmith by worldsmithh,
                // GPL-3.0-or-later): the closest vehicle's component mod
                // list walked, every tracker def taken out by the title's
                // own removal, the look rebuilt so the change shows. The
                // resolvers are the larp build's, byte-verified — another
                // build no-ops with the reason in the log.
                static MODS_OK: OnceLock<bool> = OnceLock::new();
                let ok = *MODS_OK.get_or_init(|| {
                    let mut code = [0u8; 8];
                    mem::read(self.base + VEH_COMP_OF, &mut code)
                        && code == VEH_COMP_OF_CODE
                        && mem::read(self.base + VEH_MOD_REMOVE, &mut code)
                        && code == VEH_MOD_REMOVE_CODE
                        && mem::read(self.base + VEH_MOD_REBUILD, &mut code)
                        && code == VEH_MOD_REBUILD_CODE
                });
                if !ok {
                    return Err(
                        "not this build: the title's vehicle mod functions were not recognized"
                            .into(),
                    );
                }
                let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .ok_or("no local ped pointer")? as usize;
                let Some(at) = self.entity_pos(ped_ptr) else {
                    return Err("the local ped has no position".into());
                };
                let Some((storage, stride, slots_addr, capacity)) = self.pool_at(VEHICLE_POOL_RVA)
                else {
                    return Err("the vehicle pool does not read".into());
                };
                let Some(slots) = self.pool_slots(capacity, slots_addr) else {
                    return Err("the vehicle pool does not read".into());
                };
                // CptnMath's nearest-in-4m: the car the player sits in or
                // stands next to.
                let mut best: Option<(f32, usize)> = None;
                for (i, &slot) in slots.iter().enumerate() {
                    if (slot & 0x1FFFF) != 0x1FFFF {
                        continue;
                    }
                    let entity = storage + i * stride as usize;
                    let Some(pos) = self.entity_pos(entity) else {
                        continue;
                    };
                    let d = (pos[0] - at[0]).hypot(pos[1] - at[1]);
                    if d < 4.0 && best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, entity));
                    }
                }
                let Some((_, veh)) = best else {
                    return Err("get in or next to a car first".into());
                };
                let id = mem::read_u32(veh + 0x9C).ok_or("the vehicle has no id")?;
                // SAFETY: the byte-verified component resolver of the
                // title, called on its own thread with the entity id.
                let comp = unsafe { super::vehguard::guarded4(self.base + VEH_COMP_OF, u64::from(id), 0, 0, 0) }
                    as usize;
                if comp < 0x1_0000 {
                    return Err("the vehicle's component did not resolve".into());
                }
                let (n, list) = (
                    mem::read_u32(comp + 0x304).unwrap_or(0).min(512),
                    mem::read_u64(comp + 0x308).unwrap_or(0),
                );
                if list < 0x1_0000 {
                    return Err("the vehicle's mod list did not read".into());
                }
                // A def is the tracker's when its item is the advanced
                // tracker or its removal key is the tracker slot — the
                // slot lookup of the larp build is a verified identity,
                // so the def's key IS the slot.
                let mut removed = 0usize;
                for i in 0..u64::from(n) {
                    let Some(d) = mem::read_u64((list + 8 * i) as usize).filter(|&d| mem::plausible_ptr(d as usize))
                    else {
                        continue;
                    };
                    let item = mem::read_u32(d as usize + 0x20).unwrap_or(0);
                    let key = mem::read_u64(d as usize + 0x10)
                        .filter(|&k| mem::plausible_ptr(k as usize))
                        .and_then(|k| mem::read_u32(k as usize + 0xC))
                        .unwrap_or(0);
                    if key == 0 || (item != ADVANCED_TRACKER && key != TRACKER_SLOT) {
                        continue;
                    }
                    // SAFETY: the byte-verified removal of the title, with
                    // the def's own key as CptnMath resolves it.
                    unsafe {
                        super::vehguard::guarded4(self.base + VEH_MOD_REMOVE, comp as u64, u64::from(key), 0, 0)
                    };
                    removed += 1;
                }
                if removed == 0 {
                    return Err("this car has no tracker".into());
                }
                // SAFETY: the byte-verified rebuild, CptnMath's slots.
                unsafe {
                    super::vehguard::guarded4(
                        self.base + VEH_MOD_REBUILD,
                        (comp + 0x10) as u64,
                        veh as u64,
                        0xB,
                        (comp + 0x60) as u64,
                    )
                };
                log(&format!(
                    "remove tracker on {veh:#x}: {removed} removed, list now {}",
                    mem::read_u32(comp + 0x304).unwrap_or(0)
                ));
                Ok(if removed == 1 {
                    "Tracker removed — the car is yours to keep or sell.".into()
                } else {
                    format!("{removed} tracker mods removed.")
                })
            }
            Request::VehicleKick(forward, side, up) => unsafe {
                self.vehicle_kick(forward, side, up)
            },
            Request::VehicleDoors => {
                // CptnMath's doors: one open door shuts them all,
                // otherwise every door opens.
                // SAFETY: forwarded from this function's contract.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                // SAFETY: as above.
                let veh = unsafe { self.player_vehicle(&me)? };
                let open = (0..6).any(|d| {
                    // SAFETY: as above.
                    unsafe { self.native(GET_VEHICLE_DOOR_ANGLE_RATIO, &[veh[0], veh[1], d]) }
                        .is_ok_and(|r| f32::from_bits(r[0] as u32) > 0.1)
                });
                if open {
                    // SAFETY: as above.
                    let _ = unsafe { self.native(SET_VEHICLE_DOORS_SHUT, &[veh[0], veh[1], 0]) };
                    Ok("Doors shut.".into())
                } else {
                    for d in 0..6 {
                        // SAFETY: as above.
                        let _ = unsafe {
                            self.native(SET_VEHICLE_DOOR_OPEN, &[veh[0], veh[1], d, 0, 0])
                        };
                    }
                    Ok("Doors open.".into())
                }
            }
            Request::Autopilot(on) => {
                // SAFETY: forwarded from this function's contract.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                if !on {
                    // SAFETY: as above; CptnMath's task clear stops the driving.
                    let _ = unsafe { self.native(CLEAR_PED_TASKS, &[me[0], me[1], 1, 0]) };
                    AUTOPILOT.store(false, Ordering::Relaxed);
                    return Ok("Autopilot off.".into());
                }
                // CptnMath's autopilot: the waypoint's place, the car the
                // player is using, the driving task at 30 m/s careful.
                // SAFETY: as above; both take no arguments.
                let (active, coords) = unsafe {
                    (
                        self.native(IS_WAYPOINT_ACTIVE, &[]),
                        self.native(GET_ACTIVE_WAYPOINT_COORDS, &[]),
                    )
                };
                if active.is_ok_and(|out| out[0] == 0) {
                    return Err("no waypoint is set on the map".into());
                }
                let out =
                    coords.map_err(|why| format!("the waypoint's place does not read: {why}"))?;
                let to = [out[0] as u32, (out[0] >> 32) as u32, out[1] as u32].map(f32::from_bits);
                if !to.iter().all(|c| c.is_finite() && c.abs() < 1.0e6) {
                    return Err(format!("the waypoint's place does not read: {to:?}"));
                }
                // SAFETY: as above; GET_VEHICLE_PED_IS_USING takes the
                // ped's slots and a flag.
                let veh = unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]) }
                    .ok()
                    .filter(|r| r[0] != 0)
                    .ok_or("get in a car first")?;
                let xy = u64::from(to[0].to_bits()) | (u64::from(to[1].to_bits()) << 32);
                let z = u64::from(to[2].to_bits());
                let f = |x: f32| u64::from(x.to_bits());
                // SAFETY: as above; CptnMath's exact argument list.
                let _ = unsafe {
                    self.native(
                        TASK_VEHICLE_DRIVE_TO_DESTINATION,
                        &[
                            me[0],
                            me[1],
                            veh[0],
                            veh[1],
                            xy,
                            z,
                            f(AUTOPILOT_SPEED),
                            AUTOPILOT_STYLE,
                            1,
                            f(4.0),
                            f(5.0),
                            0,
                            0,
                        ],
                    )
                };
                AUTOPILOT.store(true, Ordering::Relaxed);
                Ok(format!(
                    "Driving you to the waypoint ({:.0}, {:.0}).",
                    to[0], to[1]
                ))
            }
            Request::VehicleClean => {
                // SAFETY: as above; the player's ped, then its vehicle
                // (the last one, else the closest within 40 m).
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                // SAFETY: as above; the vehicle calls take the ped's
                // and the vehicle's slots.
                let veh = unsafe { self.player_vehicle(&me)? };
                unsafe { self.strip_vehicle(veh, [me[0], me[1]]) }
            }
            Request::Native { hash, ref args } => {
                // SAFETY: forwarded from this function's contract; the arguments are the asker's.
                let out = unsafe { self.native(hash, args) }?;
                Ok(format!("native {hash:#018x} {args:x?}: {out:x?}"))
            }
            Request::Flag { id } => {
                let f = flag(id).ok_or_else(|| format!("{id}: not a flag"))?;
                let on = FLAGS_ON
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .contains(id);
                let (hash, args) = if on { f.on } else { f.off };
                // Explosive and incendiary rounds set nothing: `work`
                // watches the shots and acts where they land
                // (`shot_rounds_tick`). The unnamed setters used before
                // did nothing that could be relied on.
                if id == "weapons.explosive_ammo" || id == "weapons.fire_ammo" {
                    return Ok(format!("{id} {} (per shot)", if on { "on" } else { "off" }));
                }
                // The player-index natives (regen)
                // are CptnMath's: run inside a script thread with
                // GET_PLAYER_INDEX's index — called from the main thread
                // with another index they took the game down.
                if matches!(f.target, NativeTarget::Player) {
                    if !scriptthread::open() {
                        return Err("needs the game's script threads, not hooked yet".into());
                    }
                    scriptthread::post(Want::Any, move |ctx| {
                        if let Some(p) = ctx.native(GET_PLAYER_INDEX, &[]) {
                            let mut full = vec![p[0]];
                            full.extend_from_slice(args);
                            let _ = ctx.native(hash, &full);
                        }
                    });
                    return Ok(format!(
                        "{id} {} (script thread)",
                        if on { "on" } else { "off" }
                    ));
                }
                // CptnMath's see-through off is the title's own reset,
                // not a forced 255.
                if id == "player.see_through" && !on {
                    // SAFETY: forwarded from this function's contract.
                    return unsafe { self.native_on(f.target, RESET_ENTITY_ALPHA, &[]) }
                        .map(|_| format!("{id} off"));
                }
                // CptnMath's weapons anywhere runs on a script thread
                // like every native of theirs, and only re-enables the
                // selection when the title disabled it — the main-thread
                // call the trainer first made never bit.
                if id == "weapons.anywhere" && on {
                    if !scriptthread::open() {
                        return Err("needs the game's script threads, not hooked yet".into());
                    }
                    scriptthread::post(Want::Any, move |ctx| {
                        let Some(me) = ctx.native(PLAYER_PED_ID, &[]) else { return };
                        let disabled = ctx
                            .native(IS_WEAPON_SELECTION_DISABLED, &[me[0], me[1], 0])
                            .is_some_and(|r| r[0] & 0xff != 0);
                        if disabled {
                            let _ = ctx.native(ENABLE_WEAPON_SELECTION, &[me[0], me[1], 0]);
                        }
                        // CptnMath's ARMED half the trainer missed:
                        // selection alone leaves the trigger locked in
                        // restricted areas — firing is re-enabled too.
                        if let Some(p) = ctx.native(GET_PLAYER_INDEX, &[]) {
                            let _ = ctx.native(DISABLE_PLAYER_FIRING, &[p[0], 0]);
                        }
                    });
                    return Ok(format!("{id} on (script thread)"));
                }
                // SAFETY: forwarded from this function's contract.
                unsafe { self.native_on(f.target, hash, args) }?;
                // "Ignored by all" for invisible too — the wanted level
                // is frozen so the law never answers, and the stars
                // already up are cleared while it is on. Invisible is
                // the ghost mode: unseen, ignored, unwanted. Noiseless
                // is only its own flag — SET_EVERYONE_IGNORE_PLAYER —
                // nobody reacts, but the law still can.
                if id == "player.invisible" {
                    let on_u = u64::from(on);
                    // SAFETY: as above; it takes the ped's slots.
                    let _ =
                        unsafe { self.native_on(f.target, SET_EVERYONE_IGNORE_PLAYER, &[on_u]) };
                    // SAFETY: as above; it takes the ped's slots.
                    let _ = unsafe {
                        self.native_on(f.target, SET_DISABLE_PLAYER_WANTED_LEVEL, &[on_u])
                    };
                    if on {
                        // SAFETY: as above; CLEAR_PLAYER_WANTED_LEVEL takes
                        // only the ped's slots.
                        let _ = unsafe { self.native_on(f.target, CLEAR_PLAYER_WANTED_LEVEL, &[]) };
                    }
                }
                // Focus: chiev-vi's charge call beside the unnamed setter,
                // for both ability types, again at every keep.
                if id == "player.focus" && on {
                    for kind in [0, 1] {
                        // SAFETY: as above; (ped, type, amount, two bools).
                        let _ = unsafe {
                            self.native_on(f.target, VI_CHARGE_SPECIAL_ABILITY, &[kind, F1, 1, 0])
                        };
                    }
                }
                // No ragdoll: the one switch alone does not keep the ped
                // on its feet (Kerosene's finding), so the player impact
                // and every ragdoll cause are blocked with it.
                if id == "player.no_ragdoll" {
                    // SAFETY: as above; each takes the ped's slots then its own.
                    unsafe {
                        let _ = self.native_on(f.target, SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT, &[u64::from(!on)]);
                        let block = if on { SET_RAGDOLL_BLOCKING_FLAGS } else { CLEAR_RAGDOLL_BLOCKING_FLAGS };
                        let _ = self.native_on(f.target, block, &[ALL_RAGDOLL_BLOCKS]);
                    }
                }
                // vehicle.god marks the vehicle itself invincible and
                // keeps its engine and body health topped up: the damage
                // switch alone left the engine's life falling, and a
                // vehicle made after the toggle got neither.
                if id == "vehicle.god" {
                    let on_u = u64::from(on);
                    let no_u = u64::from(!on);
                    for (hash, args) in [
                        (SET_ENTITY_INVINCIBLE, vec![on_u]),
                        (SET_VEHICLE_ENGINE_CAN_DEGRADE, vec![no_u]),
                        (SET_VEHICLE_PARTS_DAMAGE_ENABLED, vec![no_u]),
                        (SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE, vec![on_u]),
                    ] {
                        // SAFETY: as above; each takes the vehicle's slots then its own.
                        let _ = unsafe { self.native_on(f.target, hash, &args) };
                    }
                    if on {
                        for (hash, hp) in [
                            (SET_VEHICLE_ENGINE_HEALTH, F1000),
                            (SET_VEHICLE_BODY_HEALTH, F1000),
                            (SET_VEHICLE_PETROL_TANK_HEALTH, F1000),
                        ] {
                            // SAFETY: as above; a float health.
                            let _ = unsafe { self.native_on(f.target, hash, &[hp]) };
                        }
                    }
                }
                Ok(format!(
                    "{id} {} ({hash:#018x} on {:?})",
                    if on { "on" } else { "off" },
                    f.target
                ))
            }
            Request::StripOutfit => {
                // SAFETY: forwarded from this function's contract.
                unsafe { self.outfit_strip(frame) }
            }
            Request::RestoreOutfit => {
                // SAFETY: forwarded from this function's contract.
                unsafe { self.outfit_restore_start(frame) }
            }
            Request::ToggleOutfit => {
                // SAFETY: forwarded from this function's contract.
                if OUTFIT_STRIPPED.load(Ordering::Relaxed) {
                    unsafe { self.outfit_restore_start(frame) }
                } else {
                    unsafe { self.outfit_strip(frame) }
                }
            }

            Request::DriftRestore => {
                // SAFETY: forwarded from this function's contract. The
                // keeper fits; only the toggle-off restore goes through
                // a request now.
                unsafe { self.drift_restore(frame) }
            }

            Request::NativeOn {
                target,
                hash,
                ref args,
            } => {
                // SAFETY: forwarded from this function's contract.
                let out = unsafe { self.native_on(target, hash, args) }?;
                Ok(format!(
                    "native {hash:#018x} on {target:?} {args:x?}: {out:x?}"
                ))
            }
            Request::Vignette => {
                // SAFETY: forwarded from this function's contract.
                unsafe { self.vignette_off() };
                Ok("zeroed the animpostfx stacks' strength".into())
            }
            Request::RevealMap => {
                // The whole fog at once first, for a build where the
                // title registers SET_MINIMAP_HIDE_FOW: one call and
                // the grid below is only the backup.
                let mut hid_all = false;
                if self.natives.find(SET_MINIMAP_HIDE_FOW).is_some() {
                    // SAFETY: forwarded from this function's contract;
                    // the toggle on.
                    hid_all = unsafe { self.native(SET_MINIMAP_HIDE_FOW, &[1]) }.is_ok();
                }
                // The CE table's fog reveal: the island's whole fog
                // grid at once — 305×305 cells of 128 m from
                // (-16384, -16384) on its single layer hash, at z = 0
                // exactly as the table writes it (the fog is flat).
                let mut grid = Vec::with_capacity(305 * 305);
                for gy in 0..305 {
                    for gx in 0..305 {
                        let (bx, by) = (
                            (-16384.0f32 + gx as f32 * 128.0).to_bits() as u64,
                            (-16384.0f32 + gy as f32 * 128.0).to_bits() as u64,
                        );
                        grid.push((bx | (by << 32), u64::from(0.0f32.to_bits())));
                    }
                }
                let total = grid.len();
                let passes = vec![RevealPass {
                    layer: FOW_LAYER_CE,
                    label: "ce",
                    points: grid.into(),
                    total,
                    done: 0,
                    failed: 0,
                }]
                .into();
                // The table's pace: 200 cells a tick, dripped 200 a
                // frame through `work`.
                *REVEAL.lock().unwrap_or_else(|e| e.into_inner()) = Reveal { passes };
                Ok(format!(
                    "map reveal{}: the grid's {} points on one layer, 200 a frame",
                    if hid_all { " (hide_fow called)" } else { "" },
                    305 * 305,
                ))
            }
            Request::AddCash(amount) => {
                self.ready(&[], true)?;
                if !(1..=CASH_CAP).contains(&amount) {
                    return Err(format!("cash: an amount from 1 to {CASH_CAP}"));
                }
                self.wallet_job("cash", move |game, wallet| {
                    // SAFETY: the job runs in a script thread.
                    unsafe { game.pay_now(wallet, amount) }
                })
            }
            Request::AddCashTo(total) => {
                self.ready(&[], true)?;
                if !(0..=CASH_CAP).contains(&total) {
                    return Err(format!("cash: a total from 0 to {CASH_CAP}"));
                }
                self.wallet_job("cash", move |game, wallet| {
                    // SAFETY: the job runs in a script thread.
                    let before = unsafe { wallet.cash_balance() };
                    if total <= before {
                        return Ok(format!("already at {before} (target {total})"));
                    }
                    // SAFETY: as above.
                    unsafe { game.pay_now(wallet, total - before) }
                })
            }
            Request::SetBank(total) => {
                self.ready(&[], true)?;
                self.wallet_job("bank", move |game, _| {
                    // SAFETY: the job runs in a script thread.
                    unsafe { game.set_bank_to(total, frame) }
                })
            }
            Request::Noclip(on) => {
                self.ready(&[], true)?;
                NOCLIP.store(on, Ordering::Relaxed);
                if on {
                    NOCLIP_AT.store(0, Ordering::Relaxed);
                    *NOCLIP_POS.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    Ok("noclip on".into())
                } else {
                    // SAFETY: forwarded from this function's contract.
                    unsafe { self.noclip_restore(frame) }?;
                    *NOCLIP_TARGET.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    *NOCLIP_POS.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    Ok("noclip off".into())
                }
            }
            Request::Attributes { character, ranks } => {
                self.ready(&[], true)?;
                unsafe { self.set_attributes(character, ranks, frame) }
            }
            Request::Attribute {
                character,
                attribute,
                rank,
            } => {
                self.ready(&[], true)?;
                // SAFETY: forwarded from this function's contract.
                unsafe { self.set_attribute(character, attribute, rank) }.map(|()| {
                    format!("attribute {attribute} set to {rank} for character {character}")
                })
            }
            Request::Relationship(points) => {
                self.ready(&[], true)?;
                unsafe { self.set_relationship(points, frame) }
            }
            Request::Criminal { character, level } => {
                self.ready(&[], true)?;
                unsafe { self.set_criminal(character, level, frame) }
            }
            Request::AcquireWeapon(hash) => {
                self.ready(&[], true)?;
                unsafe { self.start_weapon(hash, frame) }
            }
            Request::CriminalStatus(mode) => {
                self.ready(&[], true)?;
                // SAFETY: forwarded from this function's contract.
                unsafe { self.set_criminal_status(mode) }
            }
            Request::ClearArea => {
                self.ready(&[], true)?;
                // SAFETY: forwarded from this function's contract.
                unsafe { self.clear_area() }
            }
            Request::TimeScale(rate) => {
                self.ready(&[], true)?;
                // SAFETY: forwarded from this function's contract; the
                // rate as f32 bits in the float's slot.
                unsafe { self.native(SET_TIME_SCALE, &[rate.to_bits() as u64]) }?;
                Ok(format!("time scale set to {rate}"))
            }
            Request::Info => Ok(unsafe { self.info(frame) }),
        }
    }

    /// Posts a wallet operation to a real script thread, where the
    /// reference mod makes the same calls. `what` names it in the log.
    fn wallet_job(
        &self,
        what: &'static str,
        job: impl FnOnce(&Game, &Wallet) -> Result<String, String> + Send + 'static,
    ) -> Result<String, String> {
        // The signatures first: another build never gets a job at all.
        Wallet::checked(self.base, self.size as u32)?;
        if !scriptthread::open() {
            return Err(format!("{what}: the script thread is not available"));
        }
        scriptthread::post(scriptthread::Want::Script, move |_| {
            let Some(game) = GAME.get() else { return };
            let done = Wallet::checked(game.base, game.size as u32)
                .and_then(|wallet| job(game, &wallet));
            match done {
                Ok(line) => log(&format!("{what}: {line}")),
                Err(why) => log(&format!("{what} not done: {why}")),
            }
        });
        Ok(format!("{what} asked"))
    }

    /// Pays `amount` into the current character's wallet, inside a script
    /// thread, and leaves the confirmation to [`Game::cash_tick`].
    ///
    /// # Safety
    /// On a title script thread.
    unsafe fn pay_now(&self, wallet: &Wallet, amount: i64) -> Result<String, String> {
        let mut pending = CASH.lock().unwrap_or_else(|e| e.into_inner());
        if pending.is_some() {
            return Err("a cash payment is still being booked".into());
        }
        // SAFETY: forwarded from this function's contract.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
        if me[0] == 0 {
            return Err("no player reference".into());
        }
        // SAFETY: as above.
        let before = unsafe { wallet.cash_balance() };
        CASH_BAL.store(before, Ordering::Relaxed);
        let pay = amount.min(CASH_CAP - before);
        if pay < 1 {
            return Err(format!("the wallet is full (the game caps it at ${CASH_CAP})"));
        }
        // SAFETY: as above; the reference is this frame's.
        unsafe { wallet.pay_cash([me[0], me[1]], pay) }?;
        *pending = Some(PendingCash {
            before,
            since: std::time::Instant::now(),
        });
        Ok(format!("payment of {pay} filed (had {before})"))
    }

    /// Reads cash and bank for the menu's rows, inside a script thread.
    fn sample_wallet(&self) {
        static BUSY: AtomicBool = AtomicBool::new(false);
        if !scriptthread::open() || BUSY.swap(true, Ordering::Relaxed) {
            return;
        }
        scriptthread::post(scriptthread::Want::Script, |_| {
            if let Some(game) = GAME.get()
                && let Ok(wallet) = Wallet::checked(game.base, game.size as u32)
            {
                // SAFETY: in a script thread; the getters take nothing.
                let (cash, bank) = unsafe { (wallet.cash_balance(), wallet.bank_balance()) };
                CASH_BAL.store(cash, Ordering::Relaxed);
                BANK.store(bank, Ordering::Relaxed);
            }
            BUSY.store(false, Ordering::Relaxed);
        });
    }

    /// Sets the bank balance to `total` the only way that leaves the
    /// account working: paying the difference in through the title's
    /// own deposit transaction (Kerosene 0.12.0's finding — writing
    /// the number by hand only changes what the title shows, and while
    /// that and the real state differ the title refuses every bank
    /// transaction until a reload). The balance is never lowered:
    /// writing it down is exactly what corrupts the account, and the
    /// title lowers BuckMe through a spend or a transfer. The booking
    /// lands on the title's own time; [`Game::bank_tick`] confirms it
    /// over the frames that follow.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn set_bank_to(&self, total: i64, _frame: u64) -> Result<String, String> {
        if !(0..=BANK_CAP).contains(&total) {
            return Err(format!("bank: a total from 0 to {BANK_CAP}"));
        }
        let wallet = Wallet::checked(self.base, self.size as u32)?;
        // SAFETY: forwarded from this function's contract.
        let entity = unsafe { wallet.player_entity() }?;
        // SAFETY: as above.
        let before = unsafe { wallet.bank_balance() };
        if total == before {
            return Ok(format!("bank already at {before}"));
        }
        if total < before {
            return Err(concat!(
                "BuckMe only goes up: the game lowers it when you spend or transfer. ",
                "Writing the number down by hand is what makes the game refuse ",
                "bank transactions until a reload"
            )
            .into());
        }
        if BANK_TX.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            return Err("a bank deposit is still being booked".into());
        }
        let amount = total - before;
        // SAFETY: as above; the entity is the player's, the amount
        // positive and within the cap.
        let outcome = unsafe { wallet.deposit(entity, amount) }?;
        use super::wallet::Deposit;
        match outcome {
            Deposit::Taken(fits) => {
                log(&format!(
                    "bank deposit of {amount} filed ({before} -> {total} asked; the account takes {fits})"
                ));
                *BANK_TX.lock().unwrap_or_else(|e| e.into_inner()) = Some(PendingBank {
                    wallet,
                    before,
                    since: std::time::Instant::now(),
                });
                Ok(format!("bank deposit of {amount} filed"))
            }
            Deposit::NotReady => Err("Not yet: the inventory isn't ready.".into()),
            Deposit::Refused => Err("the game didn't take the deposit".into()),
            Deposit::Full => Err(
                "the account is full for now — its limit grows with the story".into(),
            ),
        }
    }

    /// Watches the deposit in flight: the bank getter rising is the
    /// booking confirmed. Three seconds without a rise and the deposit
    /// is given up — the title took the transaction but the balance
    /// did not follow in time.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn bank_tick(&self, frame: u64) {
        let mut guard = BANK_TX.lock().unwrap_or_else(|e| e.into_inner());
        let Some(pending) = guard.as_mut() else {
            return;
        };
        // SAFETY: forwarded from this function's contract.
        let now = unsafe { pending.wallet.bank_balance() };
        if now > pending.before {
            BANK.store(now, Ordering::Relaxed);
            log(&format!(
                "update {frame}: bank deposit booked: {} -> {now}",
                pending.before
            ));
            *guard = None;
        } else if pending.since.elapsed().as_secs() >= 3 {
            log(&format!(
                "update {frame}: bank deposit unconfirmed (the getter still reads {now})"
            ));
            *guard = None;
        }
    }

    /// Watches the cash payment in flight: the title books it on its own
    /// time, the getter rising is the confirmation.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn cash_tick(&self, frame: u64) {
        if !frame.is_multiple_of(10) {
            return;
        }
        let mut guard = CASH.lock().unwrap_or_else(|e| e.into_inner());
        let Some(pending) = guard.as_ref() else { return };
        let (before, late) = (pending.before, pending.since.elapsed().as_secs() >= 3);
        drop(guard.take_if(|_| late));
        if late {
            log(&format!("update {frame}: cash payment unconfirmed (had {before})"));
            return;
        }
        drop(guard);
        scriptthread::post(scriptthread::Want::Script, move |_| {
            let Some(game) = GAME.get() else { return };
            let Ok(wallet) = Wallet::checked(game.base, game.size as u32) else {
                return;
            };
            // SAFETY: in a script thread; the getter takes nothing.
            let now = unsafe { wallet.cash_balance() };
            CASH_BAL.store(now, Ordering::Relaxed);
            let mut guard = CASH.lock().unwrap_or_else(|e| e.into_inner());
            if now > before && guard.take().is_some() {
                log(&format!("cash payment booked: {before} -> {now}"));
            }
        });
    }

    /// The entity noclip moves: the player's vehicle when occupied, else
    /// the ped (CptnTrainer's `current_vehicle` choice).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn noclip_target(&self) -> Option<[u64; 2]> {
        // SAFETY: forwarded from this function's contract.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }.ok()?;
        if me[0] == 0 {
            return None;
        }
        let ped = [me[0], me[1]];
        // SAFETY: as above; GET_VEHICLE_PED_IS_IN takes the ped's reference and a flag.
        if let Ok(veh) = unsafe { self.native(GET_VEHICLE_PED_IS_IN, &[ped[0], ped[1], 0]) }
            && veh[0] != 0
        {
            return Some([veh[0], veh[1]]);
        }
        Some(ped)
    }

    /// Puts the noclip target back: unfrozen, collision on, no velocity.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn noclip_restore(&self, _frame: u64) -> Result<(), String> {
        let Some(target) = (unsafe { self.noclip_target() }) else {
            return Err("no player".into());
        };
        for (hash, args) in [
            (FREEZE_ENTITY_POSITION, &[target[0], target[1], 0][..]),
            (SET_ENTITY_COLLISION, &[target[0], target[1], 1, 1][..]),
            (SET_ENTITY_VELOCITY, &[target[0], target[1], F0, F0][..]),
        ] {
            // SAFETY: forwarded from this function's contract.
            let _ = unsafe { self.native(hash, args) };
        }
        Ok(())
    }

    /// One noclip update: freeze, no collision, zero velocity, then move
    /// by the camera where the keys say (CptnTrainer's `noclip_tick`).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn noclip_tick(&self, frame: u64) {
        if !NOCLIP.load(Ordering::Relaxed) {
            return;
        }
        let Some(target) = (unsafe { self.noclip_target() }) else {
            return;
        };
        // Entering or leaving a vehicle swaps the frozen entity: put
        // the previous one back first or it hangs frozen in the air.
        {
            let mut last = NOCLIP_TARGET.lock().unwrap_or_else(|e| e.into_inner());
            if *last != Some(target) {
                if let Some(old) = *last {
                    for (hash, args) in [
                        (FREEZE_ENTITY_POSITION, &[old[0], old[1], 0][..]),
                        (SET_ENTITY_COLLISION, &[old[0], old[1], 1, 1][..]),
                        (SET_ENTITY_VELOCITY, &[old[0], old[1], F0, F0][..]),
                    ] {
                        // SAFETY: forwarded from this function's contract.
                        let _ = unsafe { self.native(hash, args) };
                    }
                }
                *last = Some(target);
                // The new target has its own spot — the stored fly
                // position belongs to the old one.
                *NOCLIP_POS.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        for (hash, args) in [
            (FREEZE_ENTITY_POSITION, &[target[0], target[1], 1][..]),
            (SET_ENTITY_COLLISION, &[target[0], target[1], 0, 1][..]),
            (SET_ENTITY_VELOCITY, &[target[0], target[1], F0, F0][..]),
        ] {
            // SAFETY: forwarded from this function's contract.
            let _ = unsafe { self.native(hash, args) };
        }
        // SAFETY: a Win32 call with no safety requirements.
        let now = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
        let last = NOCLIP_AT.swap(now, Ordering::Relaxed);
        let elapsed = if last == 0 {
            0.0
        } else {
            ((now - last) as f32 / 1000.0).min(0.05)
        };
        if elapsed <= 0.0 {
            return;
        }
        let key = |vk: i32| -> f32 {
            // SAFETY: a Win32 call with no safety requirements.
            if unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk) }
                as u16
                & 0x8000
                != 0
            {
                1.0
            } else {
                0.0
            }
        };
        // The pad's left stick adds to the keys: pushed up it goes
        // forward (XInput reports stick-up as +Y, hence +ly), pushed
        // sideways it strafes. The right stick stays camera-only — it
        // is not read here at all. The triggers still climb and sink.
        let mut pad_guard = NOCLIP_PAD
            .get_or_init(|| Mutex::new(crate::poll::Pads::default()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // XInput buttons: A ×10, B ×20, X ×5 — the pad's boost keys,
        // read on the same poll as the sticks.
        let buttons = pad_guard.buttons();
        let pad = pad_guard.sticks();
        let (lx, ly, _rx, _ry, lt, rt) = pad.unwrap_or((0.0, 0.0, 0.0, 0.0, 0.0, 0.0));
        let [kf, kb, kl, kr] = crate::knobs::move_keys().map(i32::from);
        let forward = (key(kf) - key(kb) + ly).clamp(-1.0, 1.0); // W / Z - S, stick up
        let side = (key(kr) - key(kl) + lx).clamp(-1.0, 1.0); // D - A / Q, stick right
        let up = (key(0x20) - key(0x11) + rt - lt).clamp(-1.0, 1.0); // Space - Ctrl, RT - LT
        let length = (forward * forward + side * side + up * up).sqrt();
        // The fly spot is ours, not the game's: physics contact can
        // still shove a frozen ped and the game falls back to gravity
        // the moment nothing drives the position — so it is kept here
        // and re-asserted every frame, idle included.
        let mut pos_guard = NOCLIP_POS.lock().unwrap_or_else(|e| e.into_inner());
        let position = match *pos_guard {
            Some(p) => p,
            None => {
                // SAFETY: forwarded from this function's contract.
                let Ok(pos) =
                    (unsafe { self.native(GET_ENTITY_COORDS, &[target[0], target[1], 1]) })
                else {
                    return;
                };
                let p = [pos[0] as u32, (pos[0] >> 32) as u32, pos[1] as u32].map(f32::from_bits);
                if !p.iter().all(|c| c.is_finite()) {
                    return;
                }
                *pos_guard = Some(p);
                p
            }
        };
        let mut to = position;
        if length > 0.0 {
            // SAFETY: forwarded from this function's contract.
            let Ok(rot) = (unsafe { self.native(GET_GAMEPLAY_CAM_ROT, &[2]) }) else {
                return;
            };
            let rotation =
                [rot[0] as u32, (rot[0] >> 32) as u32, rot[1] as u32].map(f32::from_bits);
            if !rotation.iter().all(|c| c.is_finite()) {
                return;
            }
            let speed = f32::from_bits(NOCLIP_SPEED.load(Ordering::Relaxed) as u32);
            // Boost: pad B ×20, A ×10, X ×5 (XInput_GAMEPAD_B 0x2000,
            // _A 0x1000, _X 0x4000); Shift stays the keyboard's ×3.
            let boost = if buttons & 0x2000 != 0 {
                20.0
            } else if buttons & 0x1000 != 0 {
                10.0
            } else if buttons & 0x4000 != 0 {
                5.0
            } else if key(0x10) != 0.0 {
                3.0
            } else {
                1.0
            };
            let step = speed * elapsed * boost / length;
            let (f3, r3) = flight_axes(rotation);
            to[0] += (f3[0] * forward + r3[0] * side) * step;
            to[1] += (f3[1] * forward + r3[1] * side) * step;
            to[2] += (f3[2] * forward + up) * step;
        }
        let [x, y, z] = to.map(f32::to_bits);
        let place = [u64::from(x) | u64::from(y) << 32, u64::from(z)];
        // SAFETY: as above; MOVE_ENTITY with its eight slots: the entity,
        // the place, a zero rotation and its two flags (CptnTrainer).
        let _ = unsafe {
            self.native(
                MOVE_ENTITY,
                &[target[0], target[1], place[0], place[1], 0, 0, 1, 0],
            )
        };
        *pos_guard = Some(to);
        let _ = frame;
    }

    /// Sets the four attribute ranks of one character (CptnTrainer's
    /// `set_attributes`): the rank native twice (the second index is the
    /// paired statistic) and the stat native for both kinds.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn set_attributes(
        &self,
        character: usize,
        ranks: [i32; 4],
        _frame: u64,
    ) -> Result<String, String> {
        for attribute in 0..4 {
            // SAFETY: forwarded from this function's contract.
            unsafe { self.set_attribute(character, attribute, ranks[attribute]) }?;
        }
        Ok(format!("attributes set for character {character}"))
    }

    /// Sets one attribute rank of one character (CptnTrainer's
    /// `set_attributes`, one attribute): the rank native twice (the
    /// second index is the paired statistic) and the stat native for
    /// both kinds.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn set_attribute(
        &self,
        character: usize,
        attribute: usize,
        rank: i32,
    ) -> Result<(), String> {
        if attribute >= 4 {
            return Err(format!("attribute {attribute} out of range"));
        }
        let value = rank.clamp(0, 100) as u64;
        // SAFETY: forwarded from this function's contract.
        unsafe { self.native(RANK_SET, &[CHARACTERS[character], attribute as u64, value]) }?;
        // SAFETY: as above; the paired statistic's index is +30.
        unsafe {
            self.native(
                RANK_SET,
                &[CHARACTERS[character], (attribute + 30) as u64, value],
            )
        }?;
        for kind in [0xE118_B47Eu32, 0x87F4_1B44u32] {
            // StatId { kind, item, scope, index = -1 } as two slots.
            // 16-byte aligned, as every block a native reads through a
            // pointer (see `Out`).
            let id = Out([
                u64::from(kind) | u64::from(ATTRIBUTE_ITEMS[attribute]) << 32,
                u64::from(SCOPES[character]) | 0xFFFF_FFFF_0000_0000,
            ]);
            let ptr = std::ptr::from_ref(&id).cast::<u8>() as usize as u64;
            // SAFETY: as above; stat_set takes the id's pointer and the value.
            let out = unsafe { self.native(STAT_SET, &[ptr, value]) }?;
            if out[0] == 0 {
                return Err(format!("stat_set refused attribute {attribute}"));
            }
        }
        Ok(())
    }

    /// The relationship object the title's workers use (CptnTrainer's
    /// `relationship`): a pointer at a fixed offset of the image.
    fn relationship_object(&self) -> Option<usize> {
        // The offset is hardcoded to one build: the image gate first —
        // a build whose image ends before it is not that build, and
        // nothing is read or written there.
        const RELATIONSHIP_RVA: usize = 0x0A94_B7A8;
        if !self.image_write_ok(RELATIONSHIP_RVA, 8) {
            return None;
        }
        mem::read_u64(self.base + RELATIONSHIP_RVA)
            .map(|p| p as usize)
            .filter(|&p| mem::plausible_ptr(p))
    }

    /// Writes the relationship points into the object and calls the
    /// title's relation native, restoring the object's bounds after
    /// (CptnTrainer's `submit_relationship`).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn submit_relationship(&self, points: i32, object: usize) -> bool {
        let read_i32 = |at: usize| mem::read_u32(at).map(|v| v as i32);
        let (Some(high), Some(low), Some(blocked)) = (
            read_i32(object + 0x188),
            read_i32(object + 0x18C),
            mem::read_vec(object + 0x191, 1).map(|v| v[0]),
        ) else {
            return false;
        };
        // The fields must hold what a relationship object holds: the
        // high bound never under the low one, both inside the game's
        // relationship magnitudes, the block flag a byte's worth. A
        // wrong build's same-named bytes fail here rather than take
        // the writes.
        if high < low
            || !(-10_000..=10_000).contains(&high)
            || !(-10_000..=10_000).contains(&low)
            || blocked > 1
        {
            return false;
        }
        let write_i32 = |at: usize, v: i32| mem::write(at, &v.to_le_bytes());
        write_i32(object + 0x188, high.max(points));
        write_i32(object + 0x18C, low.min(points));
        mem::write(object + 0x191, &[0]);
        // SAFETY: forwarded from this function's contract.
        let _ = unsafe { self.native(RELATION_SET, &[points as u64, 0]) };
        write_i32(object + 0x188, high);
        write_i32(object + 0x18C, low);
        mem::write(object + 0x191, &[blocked]);
        true
    }

    /// Sets the relationship grade through the title's native
    /// (CptnTrainer's `submit_grade`).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn submit_grade(&self, grade: i32, object: usize) -> bool {
        let Some(blocked) = mem::read_vec(object + 0x191, 1).map(|v| v[0]) else {
            return false;
        };
        mem::write(object + 0x191, &[0]);
        // SAFETY: forwarded from this function's contract.
        let _ = unsafe { self.native(RELATION_GRADE, &[grade as u64]) };
        mem::write(object + 0x191, &[blocked]);
        true
    }

    /// Sets the relationship points and synchronizes the grade
    /// (CptnTrainer's `set_relationship`).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn set_relationship(&self, points: i32, _frame: u64) -> Result<String, String> {
        let points = points.clamp(0, 100);
        let object = self
            .relationship_object()
            .ok_or("the relationship object was not found")?;
        // Already there (the pin's keeper asks every half minute): the
        // object is left alone.
        // SAFETY: forwarded from this function's contract.
        if unsafe { self.native(RELATION_GET, &[]) }
            .is_ok_and(|out| (f32::from_bits(out[0] as u32) - points as f32).abs() < 0.5)
        {
            return Ok(format!("relationship already {points}"));
        }
        if !unsafe { self.submit_relationship(points, object) } {
            return Err("the relationship points were refused".into());
        }
        let grade = if points < 21 {
            0
        } else if points < 61 {
            1
        } else if points < 86 {
            2
        } else {
            3
        };
        if !unsafe { self.submit_grade(grade, object) } {
            return Err("the relationship grade was refused".into());
        }
        // SAFETY: forwarded from this function's contract.
        let actual = unsafe { self.native(RELATION_GET, &[]) }
            .map(|out| f32::from_bits(out[0] as u32))
            .unwrap_or(f32::NAN);
        if actual.is_finite() && (actual - points as f32).abs() < 0.5 {
            Ok(format!("relationship set to {points}"))
        } else {
            Err(format!("relationship readback {actual} != {points}"))
        }
    }

    /// Starts a criminal record change (CptnTrainer's `set_criminal_record`).
    /// The staged transitions run on the title's thread in
    /// [`Game::criminal_tick`].
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn set_criminal(
        &self,
        character: usize,
        level: i32,
        frame: u64,
    ) -> Result<String, String> {
        let mut records = CRIMINAL_RECORDS.lock().unwrap_or_else(|e| e.into_inner());
        if records[character].is_some() {
            return Err("a criminal record change is already running".into());
        }
        records[character] = Some(CriminalRecord {
            target: level,
            steps: 0,
            fallback: false,
            started: frame,
            due: frame,
        });
        Ok(format!(
            "criminal record {level} queued for character {character}"
        ))
    }

    /// Advances the criminal record changes in flight (CptnTrainer's
    /// `tick` for records).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn criminal_tick(&self, frame: u64) {
        let mut records = CRIMINAL_RECORDS.lock().unwrap_or_else(|e| e.into_inner());
        for character in 0..2 {
            let Some(record) = records[character].as_mut() else {
                continue;
            };
            if frame < record.due {
                continue;
            }
            // SAFETY: forwarded from this function's contract.
            let actual = unsafe { self.native(CRIMINAL_LEVEL, &[CHARACTERS[character]]) }
                .map(|out| out[0] as u32 as i32)
                .unwrap_or(-1);
            // The menu maps game values 2,4,5,7 to its four record levels.
            let mapped = match actual {
                2 => 0,
                4 => 1,
                5 => 2,
                7 => 3,
                _ => -1,
            };
            if mapped == record.target {
                records[character] = None;
                log(&format!(
                    "update {frame}: criminal record {character} applied"
                ));
            } else if mapped < 0 || record.fallback || frame - record.started > 1200 {
                records[character] = None;
                log(&format!(
                    "update {frame}: criminal record {character} unconfirmed (game enum {actual})"
                ));
            } else if record.steps >= 6 {
                let scores = [-85.0f32, -56.0, -26.0, 0.0];
                let bits = scores[record.target as usize].to_bits() as u64;
                // SAFETY: as above.
                let _ = unsafe { self.native(CRIMINAL_SCORE, &[CHARACTERS[character], bits]) };
                record.fallback = true;
                record.due = frame + 90;
            } else {
                // SAFETY: as above; the transition's action and an empty vector.
                if unsafe { self.native(CRIMINAL_STATE, &[CHARACTERS[character]]) }
                    .is_ok_and(|out| out[0] as u32 == 3)
                {
                    // SAFETY: as above.
                    let _ = unsafe { self.native(CRIMINAL_RESET, &[CHARACTERS[character], 0]) };
                }
                let action = if mapped < record.target {
                    0xA03E_7082u64
                } else if actual == 4 {
                    0x6D99_37B9u64
                } else {
                    0x5BF3_1C91u64
                };
                // SAFETY: as above; the vector's two slots are zero.
                let _ = unsafe {
                    self.native(CRIMINAL_TRANSITION, &[CHARACTERS[character], action, 0, 0])
                };
                record.steps += 1;
                record.due = frame + 90;
            }
        }
    }

    /// One protagonist's criminal status write (the CE table's
    /// `st_apply_crim_one`): tier 6 means the hash is not a
    /// protagonist. Modes 1 and 4 try the fixed scores first; modes
    /// 2 and 3 bisect twice — the score is a step function of the
    /// tier. A miss restores the score the character came in with.
    /// Returns whether the hash is a protagonist.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn crim_apply_one(&self, ch: u64, mode: usize) -> bool {
        // SAFETY: forwarded from the caller's contract.
        let Ok(out) = (unsafe { self.native(CRIMINAL_LEVEL, &[ch]) }) else {
            return false;
        };
        let tier = out[0] as u32 as i32;
        if tier == 6 {
            return false;
        }
        // The CE table's set_irredeemable (the same function hash as
        // CRIMINAL_RESET): the hold off before any score write.
        // SAFETY: as above; the character's hash and a zero flag.
        let _ = unsafe { self.native(CRIMINAL_RESET, &[ch, 0]) };
        let target = [2u32, 4, 5, 7][mode - 1];
        if tier as u32 == target {
            return true;
        }
        // SAFETY: as above; the score's f32 bits in the result slot.
        let orig = unsafe { self.native(TEMPERAMENT_SCORE_GET, &[ch]) }
            .map(|out| out[0])
            .unwrap_or(0);
        let set_score = |bits: u32| {
            // SAFETY: as above; the score as f32 bits.
            unsafe { self.native(CRIMINAL_SCORE, &[ch, u64::from(bits)]) }
        };
        let tier_now = || {
            // SAFETY: as above.
            unsafe { self.native(CRIMINAL_LEVEL, &[ch]) }
                .map(|out| out[0] as u32)
                .unwrap_or(u32::MAX)
        };
        let mut hit = false;
        match mode {
            // Psycho: -100 then -1000.
            1 => {
                for bits in [(-100.0f32).to_bits(), (-1000.0f32).to_bits()] {
                    let _ = set_score(bits);
                    if tier_now() == target {
                        hit = true;
                        break;
                    }
                }
            }
            // Professional: +100 then +1000.
            4 => {
                for bits in [(100.0f32).to_bits(), (1000.0f32).to_bits()] {
                    let _ = set_score(bits);
                    if tier_now() == target {
                        hit = true;
                        break;
                    }
                }
            }
            // Violent and Hardened: two bisect passes, as the CE
            // table's st_aco_mid — the first finds the bracket's
            // upper edge, the second refines inside it, then the
            // midpoint is tried once.
            _ => {
                let (mut lo, mut hi) = (-1000.0f32, 1000.0f32);
                for _ in 0..14 {
                    let mid = (lo + hi) * 0.5;
                    let _ = set_score(mid.to_bits());
                    if tier_now() >= target {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                let edge = hi;
                let (mut lo2, mut hi2) = (edge, 1000.0f32);
                for _ in 0..14 {
                    let mid = (lo2 + hi2) * 0.5;
                    let _ = set_score(mid.to_bits());
                    if tier_now() > target {
                        hi2 = mid;
                    } else {
                        lo2 = mid;
                    }
                }
                let mid = (edge + lo2) * 0.5;
                let _ = set_score(mid.to_bits());
                hit = tier_now() == target;
            }
        }
        if !hit {
            let _ = set_score(orig as u32);
        }
        true
    }

    /// The CE table's criminal status (`st_apply_crim_all`): the asked
    /// mode's record tier is reached on the protagonists; mode 0 is
    /// "natural" and writes nothing, as the table's does.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn set_criminal_status(&self, mode: usize) -> Result<String, String> {
        if mode == 0 {
            return Ok("criminal status natural: nothing written".into());
        }
        if mode > 4 {
            return Err(format!("criminal status mode {mode}: not 0-4"));
        }
        // The CE table's st_apply_crim_all: the hashes come in pairs —
        // the first protagonist of each pair takes the mode, the
        // second is tried only when the first is not a protagonist.
        let mut touched = 0usize;
        for pair in [[0usize, 1usize], [2usize, 3usize]] {
            for &i in &pair {
                let ch = PROTAGONISTS[i];
                // SAFETY: forwarded from this function's contract.
                if unsafe { self.crim_apply_one(ch, mode) } {
                    touched += 1;
                    break;
                }
            }
        }
        Ok(format!(
            "criminal status mode {mode} asked on {touched} protagonists"
        ))
    }

    /// The table's clear area, ported call for call: the local ped's

/// CptnMath's freecam frame, exact — inside a script thread of the
/// title, where the camera natives are safe: birth at the gameplay
/// camera, rotation following it, the fly keys moving it while they
/// are held, the world streamed around it. CptnMath by worldsmithh,
/// GPL-3.0-or-later.
fn freecam_job(ctx: &scriptthread::Ctx) {
    FREECAM_QUEUED.store(false, Ordering::Relaxed);
    // A queued tick outlives its welcome: the toggle off restored the
    // player already — running on would fly them again behind the
    // teardown's back.
    if !FREECAM_ON.load(Ordering::Relaxed) {
        return;
    }
    let nat = |hash: u64, args: &[u64]| ctx.native(hash, args);
    let Some(me) = nat(PLAYER_PED_ID, &[]).filter(|m| m[0] != 0) else {
        return;
    };
    let me = [me[0], me[1]];

    // The freecam is no-clip: the player is the flying camera. The
    // title's own scripted cameras are not touched at all — the
    // camera-creation native takes this build down the moment it is
    // called (verified: the job never came back from it), so no
    // camera type is tried, verified or rendered. What the reference
    // menus use only as a fallback is the whole feature here —
    // invisibility, no collision and a teleport every frame, the look
    // the gameplay camera already gives.
    let mut at = FREECAM_AT.lock().unwrap_or_else(|x| x.into_inner());
    if at.1.is_none() {
        // The flight's first tick: it begins where the player stands —
        // the place kept for the exit — and the body is taken out of
        // the world: invisible, collision-free, frozen against walking
        // between the teleports.
        let Some(here) = nat(GET_ENTITY_COORDS, &[me[0], me[1], 1])
            .map(|r| [r[0] as u32, (r[0] >> 32) as u32, r[1] as u32].map(f32::from_bits))
            .filter(|c| c.iter().all(|v| v.is_finite() && v.abs() < 1.0e7))
        else {
            return;
        };
        *FREECAM_START.lock().unwrap_or_else(|x| x.into_inner()) = here;
        nat(SET_ENTITY_VISIBLE, &[me[0], me[1], 0]);
        nat(SET_ENTITY_COLLISION, &[me[0], me[1], 0, 0, 0]);
        nat(FREEZE_ENTITY_POSITION, &[me[0], me[1], 1]);
        at.0 = here;
        at.1 = Some(me);
        FREECAM_ENGAGED.store(true, Ordering::Relaxed);
        log(&format!("freecam: no-clip flight begins at {here:?}"));
        return;
    }

    // A cutscene or a black screen pauses the flight: the teleports
    // stop (a body torn out of a cutscene is worse than a paused
    // camera), but the freeze stays or a collision-free body could
    // fall through the world meanwhile.
    let transitioning = nat(IS_CUTSCENE_PLAYING, &[]).is_some_and(|r| r[0] & 0xff != 0)
        || nat(IS_SCREEN_FADED_OUT, &[]).is_some_and(|r| r[0] & 0xff != 0);
    if transitioning {
        nat(FREEZE_ENTITY_POSITION, &[me[0], me[1], 1]);
        return;
    }

    // The flight itself: the look follows the gameplay camera, the fly
    // keys move. Same math as before — only where the place lands
    // changes: not a camera's slots, the player's own coordinates.
    let now = std::time::Instant::now();
    let dt = FREECAM_LAST
        .lock()
        .unwrap_or_else(|x| x.into_inner())
        .replace(now)
        .map_or(0.016, |t| (now - t).as_secs_f32())
        .min(0.1);
    let Some(rot) = nat(GET_GAMEPLAY_CAM_ROT, &[2]) else { return };
    let rotation = [rot[0] as u32, (rot[0] >> 32) as u32, rot[1] as u32].map(f32::from_bits);
    if !rotation.iter().all(|c| c.is_finite()) {
        return;
    }
    let menu_open = crate::is_open();
    let key = |vk: i32| -> f32 {
        if u8::try_from(vk).is_ok_and(key_is_down) {
            1.0
        } else {
            0.0
        }
    };
    let [kf, kb, kl, kr] = crate::knobs::move_keys().map(i32::from);
    let (fwd, right, up, pad_fast) = if menu_open {
        (0.0, 0.0, 0.0, false)
    } else {
        let (pf, ps, pu, fast) = pad_flight();
        (
            (key(kf) - key(kb) + pf).clamp(-1.0, 1.0),
            (key(kr) - key(kl) + ps).clamp(-1.0, 1.0),
            (key(0x20) - key(0x11) + pu).clamp(-1.0, 1.0),
            fast,
        )
    };
    let step = f32::from_bits(FLY_SPEED.load(Ordering::Relaxed) as u32)
        * 4.0
        * dt
        * if pad_fast || key(0x10) != 0.0 { 3.0 } else { 1.0 };
    let (f3, r3) = flight_axes(rotation);
    for i in 0..3 {
        at.0[i] += step * (f3[i] * fwd + r3[i] * right + if i == 2 { up } else { 0.0 });
    }
    if !at.0.iter().all(|c| c.is_finite() && c.abs() < 1.0e7) {
        // The fly math ran away — a non-finite place would put the
        // player outside the world. The flight is over rather than
        // the game.
        drop(at);
        FREECAM_ON.store(false, Ordering::Relaxed);
        log("freecam: non-finite place, turned off");
        return;
    }
    let xy = u64::from(at.0[0].to_bits()) | (u64::from(at.0[1].to_bits()) << 32);
    // The body's three states are re-asserted every frame: the title
    // restores its own on its events (respawn scripts, interiors), and
    // a visible colliding body left behind mid-flight is the bug the
    // first freecam had.
    nat(SET_ENTITY_VISIBLE, &[me[0], me[1], 0]);
    nat(SET_ENTITY_COLLISION, &[me[0], me[1], 0, 0, 0]);
    nat(FREEZE_ENTITY_POSITION, &[me[0], me[1], 1]);
    nat(
        SET_ENTITY_COORDS,
        &[me[0], me[1], xy, u64::from(at.0[2].to_bits()), 0, 0, 0, 0, 0],
    );
}

    /// CptnMath's freecam off: the scripted rendering and the camera
    /// destroyed, the focus cleared, the frozen entity released.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn freecam_off(&self) {
        // The witness drops at once, before the queued cleanup even
        // runs — the work loop's gate stops re-asking right away.
        FREECAM_ENGAGED.store(false, Ordering::Relaxed);
        // The body the flight borrowed comes back — on the title's
        // script thread, the one place the entity natives are safe.
        if scriptthread::open() {
            scriptthread::post(Want::Any, |ctx| {
                let was = FREECAM_AT
                    .lock()
                    .unwrap_or_else(|x| x.into_inner())
                    .1
                    .take();
                if was.is_some()
                    && let Some(me) = ctx.native(PLAYER_PED_ID, &[]).filter(|m| m[0] != 0)
                {
                    // The exit, as the reference menus' no-clip ends
                    // it: collision and visibility back, unfrozen, and
                    // the body put down where the flight began.
                    ctx.native(SET_ENTITY_COLLISION, &[me[0], me[1], 1, 1, 0]);
                    ctx.native(SET_ENTITY_VISIBLE, &[me[0], me[1], 1]);
                    ctx.native(FREEZE_ENTITY_POSITION, &[me[0], me[1], 0]);
                    let start = *FREECAM_START.lock().unwrap_or_else(|x| x.into_inner());
                    if start.iter().all(|c| c.is_finite() && c.abs() < 1.0e7) {
                        let xy = u64::from(start[0].to_bits()) | (u64::from(start[1].to_bits()) << 32);
                        ctx.native(
                            SET_ENTITY_COORDS,
                            &[me[0], me[1], xy, u64::from(start[2].to_bits()), 0, 0, 0, 0, 0],
                        );
                    }
                }
            });
        } else {
            FREECAM_AT.lock().unwrap_or_else(|x| x.into_inner()).1 = None;
        }
    }

    /// CptnMath's freecam, exact: a scripted camera born at the
    /// gameplay camera, following its rotation, moved with the fly
    /// keys while the menu is closed; the player (or his vehicle) is
    /// frozen for the flight.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn freecam_tick(&self) {
        if !FREECAM_ON.load(Ordering::Relaxed) {
            // A flight engaged is the cleanup's witness — the borrowed
            // body is the only thing there is to restore.
            if FREECAM_AT
                .lock()
                .unwrap_or_else(|x| x.into_inner())
                .1
                .is_some()
            {
                // SAFETY: as above.
                unsafe { self.freecam_off() };
            }
            return;
        }
        if !scriptthread::open() {
            FREECAM_ON.store(false, Ordering::Relaxed);
            crate::knobs::show_notice("Freecam needs the game's script threads — not hooked yet.");
            log("freecam: turned off, the script threads are not hooked");
            return;
        }
        // CptnMath's architecture: every camera native inside a script
        // thread. One job in the queue at a time — the moves are
        // absolute, a skipped tick is no loss.
        if !FREECAM_QUEUED.swap(true, Ordering::Relaxed) {
            scriptthread::post(Want::Any, |ctx| Self::freecam_job(ctx));
        } else {
            FREECAM_QUEUED.store(true, Ordering::Relaxed);
        }
    }


    /// CptnMath's story characters killable: the peds nearby that are
    /// persistent characters get their protection flag lifted — the
    /// toggle off puts it back for every character it turned. Their
    /// exact chain: ped -> perschar index -> character hash -> flag.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn killable_tick(&self) {
        if !KILLABLE_ON.load(Ordering::Relaxed) {
            // CptnMath's restore: every character turned is protected
            // again, once, when the toggle goes off.
            let back =
                std::mem::take(&mut *KILLABLE_LIST.lock().unwrap_or_else(|e| e.into_inner()));
            for h in back {
                // SAFETY: forwarded from this method's contract.
                let _ = unsafe { self.native(SET_PERSCHAR_CAN_BE_KILLED, &[h, 0]) };
            }
            return;
        }
        let Some((storage, stride, slots_addr, capacity)) = self.pool_at(PED_POOL_RVA) else {
            return;
        };
        let Some(slots) = self.pool_slots(capacity, slots_addr) else {
            return;
        };
        let mut made = KILLABLE_LIST
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        for (i, &slot) in slots.iter().enumerate() {
            if (slot & 0x1FFFF) != 0x1FFFF {
                continue;
            }
            let entity = storage + i * stride as usize;
            // SAFETY: forwarded from this method's contract; the guid
            // call on a live pool entity.
            let h = unsafe { self.entity_guid(entity) };
            if h[0] == 0 {
                continue;
            }
            // CptnMath's chain: the perschar index behind the ped,
            // then the character hash — zero means not a story ped.
            // SAFETY: as above.
            let story = unsafe { self.native(GET_PERSCHAR_INDEX_FROM_PED_INDEX, &[h[0], h[1]]) }
                .ok()
                .filter(|r| r[0] != 0)
                .and_then(|r| unsafe { self.native(GET_PERSCHAR_INFO_HASH, &[r[0], r[1]]) }.ok())
                .map_or(0, |r| r[0] & 0xffff_ffff);
            if story != 0 && !made.contains(&story) {
                // SAFETY: as above; CptnMath's flag lift.
                let _ = unsafe { self.native(SET_PERSCHAR_CAN_BE_KILLED, &[story, 1]) };
                made.push(story);
            }
        }
        *KILLABLE_LIST.lock().unwrap_or_else(|e| e.into_inner()) = made;
    }

    /// CptnMath's fly/jetpack, exact: gravity and ragdoll off while it
    /// is on, the camera rotation steers the velocity, W/S forward,
    /// D/A strafe, Space/Ctrl up and down, Shift a x3 boost — physics
    /// and collisions stay live, unlike noclip. In a car or with
    /// noclip on it stands down, as theirs does.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn fly_tick(&self, _frame: u64) {
        let on = FLY_ON.load(Ordering::Relaxed);
        // SAFETY: forwarded from this method's contract.
        let me = match unsafe { self.native(PLAYER_PED_ID, &[]) } {
            Ok(me) if me[0] != 0 => [me[0], me[1]],
            _ => {
                return;
            }
        };
        let restore = |pinned: bool| {
            if pinned {
                // SAFETY: as above; CptnMath's jet_off.
                let _ = unsafe { self.native(SET_PED_GRAVITY, &[me[0], me[1], 1]) };
                // SAFETY: as above.
                let _ = unsafe { self.native(SET_PED_CAN_RAGDOLL, &[me[0], me[1], 1]) };
            }
        };
        if !on {
            restore(FLY_PINNED.swap(false, Ordering::Relaxed));
            return;
        }
        // CptnMath's guard: not in a vehicle, not under noclip.
        // SAFETY: as above.
        let in_car = unsafe { self.native(GET_VEHICLE_PED_IS_IN, &[me[0], me[1], 0]) }
            .is_ok_and(|v| v[0] != 0);
        if in_car || NOCLIP.load(Ordering::Relaxed) {
            restore(FLY_PINNED.swap(false, Ordering::Relaxed));
            return;
        }
        if !FLY_PINNED.swap(true, Ordering::Relaxed) {
            // SAFETY: as above; the sticky pin, once per flight.
            let _ = unsafe { self.native(SET_PED_GRAVITY, &[me[0], me[1], 0]) };
            // SAFETY: as above.
            let _ = unsafe { self.native(SET_PED_CAN_RAGDOLL, &[me[0], me[1], 0]) };
        }
        // SAFETY: as above; the camera rotation is a vector.
        let Ok(rot) = (unsafe { self.native(GET_GAMEPLAY_CAM_ROT, &[2]) }) else {
            return;
        };
        let rotation = [rot[0] as u32, (rot[0] >> 32) as u32, rot[1] as u32].map(f32::from_bits);
        if !rotation.iter().all(|c| c.is_finite()) {
            return;
        }
        let key = |vk: i32| -> f32 {
            // SAFETY: a Win32 call with no safety requirements.
            if unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk) }
                as u16
                & 0x8000
                != 0
            {
                1.0
            } else {
                0.0
            }
        };
        let [kf, kb, kl, kr] = crate::knobs::move_keys().map(i32::from);
        let (pf, ps, pu, pfast) = pad_flight();
        let fwd = (key(kf) - key(kb) + pf).clamp(-1.0, 1.0);
        let right = (key(kr) - key(kl) + ps).clamp(-1.0, 1.0);
        let up = (key(0x20) - key(0x11) + pu).clamp(-1.0, 1.0);
        let speed = f32::from_bits(FLY_SPEED.load(Ordering::Relaxed) as u32)
            * if pfast || key(0x10) != 0.0 { 3.0 } else { 1.0 };
        let (f3, r3) = flight_axes(rotation);
        let v: [f32; 3] = std::array::from_fn(|i| {
            speed * (f3[i] * fwd + r3[i] * right + if i == 2 { up } else { 0.0 })
        });
        if fwd != 0.0 {
            // SAFETY: as above; CptnMath faces the flight.
            let _ = unsafe {
                self.native(
                    SET_ENTITY_HEADING,
                    &[me[0], me[1], u64::from(rotation[2].to_bits())],
                )
            };
        }
        // CptnMath's vector packing: x/y in the low slot, z in the high.
        let xy = u64::from(v[0].to_bits()) | (u64::from(v[1].to_bits()) << 32);
        // SAFETY: as above; the velocity is a vector.
        let _ = unsafe {
            self.native(
                SET_ENTITY_VELOCITY,
                &[me[0], me[1], xy, u64::from(v[2].to_bits())],
            )
        };
    }


    /// CptnMath's continuous car care: the fix on a slow cadence, the
    /// clean every frame — both on the car the player is using.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn car_care_tick(&self, frame: u64) {
        // SAFETY: forwarded from this method's contract.
        let me = match unsafe { self.native(PLAYER_PED_ID, &[]) } {
            Ok(me) if me[0] != 0 => me,
            _ => return,
        };
        // SAFETY: as above; the reference is two slots.
        let car = match unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1]]) } {
            Ok(v) if v[0] != 0 => v,
            _ => return,
        };
        // A contended try reads the god mode as absent for the tick:
        // never a blocking lock on the title's thread for a care pass
        // that runs again four frames later.
        let god = FLAGS_ON
            .try_lock()
            .is_ok_and(|on| on.contains("vehicle.god"));
        if (CAR_FIX_ON.load(Ordering::Relaxed) || god) && frame.is_multiple_of(60) {
            // SAFETY: as above; CptnMath's repair, once a second.
            let _ = unsafe { self.native(SET_VEHICLE_FIXED, &[car[0], car[1]]) };
        }
        if god && frame.is_multiple_of(60) {
            // Indestructible means showroom condition: the damage
            // switch alone left the engine's life falling and the body
            // denting, and a vehicle entered after the toggle never got
            // the invincible marks. Once a second, all of it back.
            for (hash, hp) in [
                (SET_VEHICLE_ENGINE_HEALTH, F1000),
                (SET_VEHICLE_BODY_HEALTH, F1000),
                (SET_VEHICLE_PETROL_TANK_HEALTH, F1000),
            ] {
                // SAFETY: as above; a float health.
                let _ = unsafe { self.native(hash, &[car[0], car[1], hp]) };
            }
            for (hash, arg) in [
                (SET_ENTITY_INVINCIBLE, 1u64),
                (SET_VEHICLE_ENGINE_CAN_DEGRADE, 0),
                (SET_VEHICLE_PARTS_DAMAGE_ENABLED, 0),
                (SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE, 1),
            ] {
                // SAFETY: as above; each takes the vehicle's slots then its own.
                let _ = unsafe { self.native(hash, &[car[0], car[1], arg]) };
            }
        }
        if CAR_CLEAN_ON.load(Ordering::Relaxed) || god {
            // SAFETY: as above; CptnMath's sticky clean.
            let _ = unsafe { self.native(RESET_ALL_VEHICLE_DIRT, &[car[0], car[1]]) };
            // SAFETY: as above.
            let _ = unsafe { self.native(REMOVE_DECALS_FROM_VEHICLE, &[car[0], car[1]]) };
            for id in [
                SET_VEHICLE_DIRT_LEVEL,
                SET_VEHICLE_MUD_LEVEL,
                SET_INTERIOR_DIRT_LEVEL,
                SET_VEHICLE_WET_LEVEL,
            ] {
                // SAFETY: as above; the level natives take the float bits.
                let _ = unsafe { self.native(id, &[car[0], car[1], F0]) };
            }
        }
    }

    /// CptnMath's scriptspawn machine, once a frame while jobs wait:
    /// the submits and the polls themselves run inside the title's
    /// script threads (posted with [`scriptthread::post`]) — this only
    /// collects their answers and configures the landed peds.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn spawn_poll(&self, frame: u64) {
        use std::sync::mpsc::TryRecvError;
        let mut jobs = SPAWN_JOBS.lock().unwrap_or_else(|e| e.into_inner());
        if jobs.is_empty() {
            return;
        }
        let mut keep = Vec::new();
        for job in std::mem::take(&mut *jobs) {
            let PedSpawnJob {
                state,
                kind,
                model,
                restore,
                frame0,
            } = job;
            if frame.wrapping_sub(frame0) > 300 {
                log("scriptspawn: a ped spawn timed out (300 frames)");
                if restore {
                    retry_saved_body(frame);
                }
                continue;
            }
            match state {
                SpawnState::Submitting(rx) => match rx.try_recv() {
                    Ok(Ok((holder, thread))) => {
                        keep.push(PedSpawnJob {
                            state: SpawnState::Polling {
                                holder,
                                thread,
                                waiting: None,
                            },
                            kind,
                            model,
                            restore,
                            frame0,
                        });
                    }
                    Ok(Err(e)) => {
                        log(&format!("scriptspawn: {e}"));
                        if restore {
                            retry_saved_body(frame);
                        }
                    }
                    Err(TryRecvError::Empty) => {
                        keep.push(PedSpawnJob {
                            state: SpawnState::Submitting(rx),
                            kind,
                            model,
                            restore,
                            frame0,
                        });
                    }
                    Err(TryRecvError::Disconnected) => {
                        log("scriptspawn: a submit never answered");
                        if restore {
                            retry_saved_body(frame);
                        }
                    }
                },
                SpawnState::Polling {
                    holder,
                    thread,
                    waiting,
                } => {
                    let mut waiting = waiting;
                    let mut landed = None;
                    let mut lost = false;
                    if let Some(rx) = &waiting {
                        match rx.try_recv() {
                            Ok(PollAnswer::Done(err, ped)) => landed = Some((err, ped)),
                            Ok(PollAnswer::NotYet) => waiting = None,
                            Err(TryRecvError::Empty) => {}
                            Err(TryRecvError::Disconnected) => {
                                waiting = None;
                                lost = true;
                            }
                        }
                    }
                    if let Some((err, ped)) = landed {
                        if err != 0 || ped[0] == 0 {
                            log(&format!(
                                "scriptspawn: the title refused the ped (error {err:#x})"
                            ));
                            if restore {
                                retry_saved_body(frame);
                            }
                        } else {
                            log(&format!("scriptspawn: ped {ped:x?} is in the world"));
                            match kind {
                                1 => {
                                    // SAFETY: forwarded from this method's contract.
                                    unsafe { self.setup_guard(ped) };
                                    GUARDS_LIST
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .push(ped);
                                }
                                3 => {
                                    // SAFETY: as above.
                                    unsafe { self.setup_enemy(ped) };
                                }
                                4 => {
                                    // The saved body: the player goes in, the
                                    // protagonist kept for Back to yourself.
                                    // SAFETY: as above.
                                    let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
                                        .ok()
                                        .filter(|m| m[0] != 0);
                                    // SAFETY: as above.
                                    if let Some(me) = me
                                        && unsafe { self.swap_guard() }.is_ok()
                                        && unsafe { self.become_ped([me[0], me[1]], ped) }
                                    {
                                        let mut orig =
                                            SWAP_ORIGINAL.lock().unwrap_or_else(|e| e.into_inner());
                                        if orig.is_none() {
                                            *orig = Some([me[0], me[1]]);
                                        }
                                        save_body(Some(model));
                                        log("scriptspawn: the saved body is taken");
                                    } else {
                                        // This ped was created only for the failed
                                        // character switch; retire it before retrying.
                                        let _ = unsafe {
                                            self.native(
                                                SET_ENTITY_AS_MISSION_ENTITY,
                                                &[ped[0], ped[1], 1, 1],
                                            )
                                        };
                                        let mut failed = Out(ped);
                                        let _ = unsafe {
                                            self.native(
                                                DELETE_PED,
                                                &[std::ptr::from_mut(&mut failed).cast::<u8>()
                                                    as usize
                                                    as u64],
                                            )
                                        };
                                        log(
                                            "scriptspawn: the saved body landed, the switch did not happen",
                                        );
                                        if restore {
                                            retry_saved_body(frame);
                                        }
                                    }
                                }
                                5 => {
                                    // The rain's: ragdoll allowed (they
                                    // land as bodies, Kerosene's own)
                                    // and the falling wake — one made
                                    // in the air can hang there.
                                    // SAFETY: as above.
                                    let _ = unsafe {
                                        self.native(SET_PED_CAN_RAGDOLL_SBX, &[ped[0], ped[1], 1])
                                    };
                                    RAIN_PED_MADE
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .push(ped);
                                    // The falling wake starts at the
                                    // height it actually is — the coords
                                    // read back, the machine does not
                                    // carry the drop point through.
                                    if let Ok(here) = unsafe {
                                        self.native(GET_ENTITY_COORDS, &[ped[0], ped[1], 0])
                                    } {
                                        let z = f32::from_bits(here[1] as u32);
                                        RAIN_FALLING
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .push((ped, z, frame + 300));
                                    }
                                }
                                _ => {
                                    // SAFETY: as above.
                                    unsafe { self.setup_plain(ped) };
                                }
                            }
                        }
                        continue;
                    }
                    if lost {
                        log("scriptspawn: a poll never answered");
                        if restore {
                            retry_saved_body(frame);
                        }
                        continue;
                    }
                    if waiting.is_none() {
                        // CptnMath's poll, posted to the owning thread:
                        // a done task (status 5) gives up its entity
                        // after the pin is released in there.
                        let (tx, rx) = std::sync::mpsc::channel();
                        scriptthread::post(Want::Thread(thread), move |ctx| {
                            let answer = (|| {
                                let block = ctx.script_block()?;
                                let at = resolve_task(block, holder[0] as u32)?;
                                let q = mem::read_vec(at, 0x40)?;
                                if q[0x12] != 5 {
                                    return Some(PollAnswer::NotYet);
                                }
                                let mut h = holder;
                                // SAFETY: the title's own unpin at its
                                // fixed place, CptnMath's exact use.
                                let _ = unsafe {
                                    super::vehguard::guarded4(
                                        ctx.base() + TASK_UNPIN_RVA as usize,
                                        h.as_mut_ptr() as usize as u64,
                                        0,
                                        0,
                                        0,
                                    )
                                };
                                let err =
                                    u64::from_le_bytes(q[0x20..0x28].try_into().unwrap_or([0; 8]));
                                let ped = [
                                    u64::from_le_bytes(q[0x28..0x30].try_into().unwrap_or([0; 8])),
                                    u64::from_le_bytes(q[0x30..0x38].try_into().unwrap_or([0; 8])),
                                ];
                                Some(PollAnswer::Done(err, ped))
                            })()
                            .unwrap_or(PollAnswer::NotYet);
                            let _ = tx.send(answer);
                        });
                        waiting = Some(rx);
                    }
                    keep.push(PedSpawnJob {
                        state: SpawnState::Polling {
                            holder,
                            thread,
                            waiting,
                        },
                        kind,
                        model,
                        restore,
                        frame0,
                    });
                }
            }
        }
        *jobs = keep;
    }


    /// CptnMath's dress_default (their outfit.rs): the model's first
    /// outfit is requested for the ped through the outfit task — the
    /// keyless restore, where no exact piece keys exist. The model's
    /// outfit table is read through the title's own accessor.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn dress_default_start(&self, ped: [u64; 2], model: u64, frame: u64) -> Result<String, String> {
        // CptnMath's MODEL_OUTFITS call: the title's own accessor, run
        // here as their gamethread call does — the table is the game's
        // data, the reads go through the crash-proof memory layer.
        // SAFETY: CptnMath's exact call shape, in production in their
        // dress_default, behind the vehguard; a wrong answer reads as an
        // empty table below, which is an error string rather than a crash.
        let table = unsafe { super::vehguard::guarded4(self.base + MODEL_OUTFITS_RVA as usize, model, 0, 0, 0) }
            as usize;
        if table == 0 {
            return Err("the model answers no outfit table".into());
        }
        let n = mem::read_u32(table + 4).unwrap_or(0).min(256);
        let at = mem::read_u64(table + 8).unwrap_or(0) as usize;
        if n == 0 || at == 0 {
            return Err("the model has no outfits to wear".into());
        }
        let Some(outfit) = (0..n as usize).find_map(|i| mem::read_u32(at + i * 0x20)) else {
            return Err("the model's outfit table does not read".into());
        };
        let (tx, rx) = std::sync::mpsc::channel();
        scriptthread::post(Want::OwnsType(OUTFIT_TASK), move |ctx| {
            let result = (|| {
                let block = ctx
                    .script_block()
                    .ok_or("no script block in the owning thread".to_string())?;
                let prog =
                    script_program(block).ok_or("the script program did not answer".to_string())?;
                let token = task_token(prog, OUTFIT_TASK)
                    .ok_or("the script program has no outfit task type".to_string())?;
                // CptnMath's request cells: the ped, the outfit id, a
                // zero, the token.
                let cells = [ped[0], ped[1], u64::from(outfit), 0, u64::from(token)];
                let ret = ctx
                    .native(REQUEST_OUTFIT_FROM_PED, &cells)
                    .ok_or("the outfit request is not bound here".to_string())?;
                let task = ret[0] as usize;
                if task == 0 || mem::read_u64(task).is_none() {
                    return Err("the outfit request gave no task".to_string());
                }
                let mut holder = [0u64; 4];
                // SAFETY: the title's own pin at its fixed place,
                // CptnMath's exact use; the holder outlives the call.
                // The title's own pin inside the vehguard — a task the
                // title reaped between the create and here is a failed
                // answer, never a crash (Kerosene's SEH contract).
                let _ = unsafe {
                    super::vehguard::guarded4(
                        ctx.base() + TASK_PIN_RVA as usize,
                        holder.as_mut_ptr() as usize as u64,
                        task as u64,
                        0,
                        0,
                    )
                };
                if holder[0] as u32 == 0 {
                    return Err("could not hold the outfit task".to_string());
                }
                let thread = ctx
                    .native(GET_ID_OF_THIS_THREAD, &[])
                    .map(|r| r[0] as u32)
                    .unwrap_or(0);
                Ok((holder, thread))
            })();
            let _ = tx.send(result);
        });
        DRESS_JOBS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(DressJob {
                state: SpawnState::Submitting(rx),
                ped,
                outfit,
                frame0: frame,
            });
        Ok(format!("dressing the body in its outfit {outfit}…"))
    }

    /// The dress machine's poll, driven next to the spawns': the same
    /// submit/poll shapes, then CptnMath's apply-and-release on the
    /// owning thread once the outfit object lands.
    ///
    /// # Safety
    /// On the title's thread, from the frame's update.
    unsafe fn dress_poll(&self, frame: u64) {
        let mut jobs = DRESS_JOBS.lock().unwrap_or_else(|e| e.into_inner());
        let mut keep = Vec::new();
        for job in jobs.drain(..) {
            let DressJob { state, ped, outfit, frame0 } = job;
            if frame.saturating_sub(frame0) > 300 {
                log("outfit dress: the request timed out");
                continue;
            }
            match state {
                SpawnState::Submitting(rx) => {
                    match rx.try_recv() {
                        Ok(Ok((holder, thread))) => {
                            keep.push(DressJob {
                                state: SpawnState::Polling { holder, thread, waiting: None },
                                ped,
                                outfit,
                                frame0,
                            });
                        }
                        Ok(Err(e)) => log(&format!("outfit dress: {e}")),
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            keep.push(DressJob {
                                state: SpawnState::Submitting(rx),
                                ped,
                                outfit,
                                frame0,
                            });
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            log("outfit dress: the submit never answered");
                        }
                    }
                }
                SpawnState::Polling { holder, thread, waiting } => {
                    let mut waiting = waiting;
                    let mut landed = None;
                    let mut lost = false;
                    if let Some(rx) = &waiting {
                        match rx.try_recv() {
                            Ok(PollAnswer::Done(err, o)) => landed = Some((err, o)),
                            Ok(PollAnswer::NotYet) => waiting = None,
                            Err(std::sync::mpsc::TryRecvError::Empty) => {}
                            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                waiting = None;
                                lost = true;
                            }
                        }
                    }
                    if let Some((err, o)) = landed {
                        if err != 0 || o[0] as u32 == 0 {
                            log("outfit dress: the game refused the outfit request");
                            continue;
                        }
                        // CptnMath's apply-and-release, on the thread
                        // that owns the task — the object is handed to
                        // the ped, then the object itself is let go.
                        scriptthread::post(scriptthread::Want::Thread(thread), move |ctx| {
                            let applied = ctx
                                .native(APPLY_INVENTORY_ITEM_TO_PED, &[ped[0], ped[1], o[0], o[1], 0])
                                .is_some_and(|r| r[0] & 0xff != 0);
                            let _ = ctx.native(RELEASE_OUTFIT, &[o[0], o[1]]);
                            super::actions::log(&format!(
                                "outfit dress: the outfit is {}",
                                if applied { "on" } else { "not applied" }
                            ));
                        });
                        continue;
                    }
                    if lost {
                        log("outfit dress: a poll never answered");
                        continue;
                    }
                    if waiting.is_none() {
                        let (tx, rx) = std::sync::mpsc::channel();
                        let want = if thread != 0 {
                            Want::Thread(thread)
                        } else {
                            Want::Any
                        };
                        scriptthread::post(want, move |ctx| {
                            let answer = (|| {
                                // The light block scan, as in the spawn
                                // polls — no f4 validation calls here.
                                let block = ctx.script_block()?;
                                let at = resolve_task(block, holder[0] as u32)?;
                                let q = mem::read_vec(at, 0x40)?;
                                if q[0x12] != 5 {
                                    return Some(PollAnswer::NotYet);
                                }
                                let mut h = holder;
                                // SAFETY: the title's own unpin at its
                                // fixed place, released only once the
                                // task is done.
                                let _ = unsafe {
                                    super::vehguard::guarded4(
                                        ctx.base() + TASK_UNPIN_RVA as usize,
                                        h.as_mut_ptr() as usize as u64,
                                        0,
                                        0,
                                        0,
                                    )
                                };
                                let err =
                                    u64::from_le_bytes(q[0x20..0x28].try_into().unwrap_or([0; 8]));
                                let o = [
                                    u64::from_le_bytes(q[0x28..0x30].try_into().unwrap_or([0; 8])),
                                    u64::from_le_bytes(q[0x30..0x38].try_into().unwrap_or([0; 8])),
                                ];
                                Some(PollAnswer::Done(err, o))
                            })()
                            .unwrap_or(PollAnswer::NotYet);
                            let _ = tx.send(answer);
                        });
                        waiting = Some(rx);
                    }
                    keep.push(DressJob {
                        state: SpawnState::Polling { holder, thread, waiting },
                        ped,
                        outfit,
                        frame0,
                    });
                }
            }
        }
        *jobs = keep;
    }

    /// CptnMath's ped creation, posted to a script thread whose
    /// program owns the ped task type: the token walk, the create
    /// command, the pin — nothing of it answers on the main thread,
    /// so nothing of it runs here. The job's channel lands in
    /// [`SPAWN_JOBS`] for the poll.
    fn post_ped_spawn(model: u64, i: usize, p: [f32; 3], frame: u64, kind: u8, restore: bool) {
        Self::post_ped_spawn_at(model, i, p, frame, kind, restore, false);
    }

    /// [`Self::post_ped_spawn`] with the exact-position variant the
    /// rain needs: `exact` drops the golden-angle ring and the ground
    /// snap — the ped is made at `p` itself, the rain's own heading.
    fn post_ped_spawn_at(model: u64, i: usize, p: [f32; 3], frame: u64, kind: u8, restore: bool, exact: bool) {
        if !valid_pos(p) {
            log("create: a ped spawn was dropped — the position is not finite or out of the world");
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        scriptthread::post(Want::OwnsType(PED_TASK), move |ctx| {
            let result = (|| {
                let block = ctx
                    .script_block()
                    .ok_or("no script block in the owning thread".to_string())?;
                let prog =
                    script_program(block).ok_or("the script program did not answer".to_string())?;
                let token = task_token(prog, PED_TASK)
                    .ok_or("no ped task type in this script program".to_string())?;
                // CptnMath's golden-angle ring around the player, the
                // ground probed at the spot so the ped does not land
                // under a slope or a not-yet-streamed floor.
                let (x, y, heading, z) = if exact {
                    (p[0], p[1], 0.0f32, p[2])
                } else {
                    let a = i as f32 * 2.399_963;
                    let r = 3.0 + (i as f32).sqrt();
                    let (x, y) = (p[0] + r * a.cos(), p[1] + r * a.sin());
                    // Rotations are radians on this build (the spooner's notes).
                    let heading = a + std::f32::consts::FRAC_PI_2;
                    let xy0 = u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32);
                    let mut ground = Out([0u64; 2]);
                    let mut normal = Out([0u64; 2]);
                    let hit = ctx.native(
                        GET_GROUND_Z_AND_NORMAL,
                        &[
                            xy0,
                            u64::from(3000.0f32.to_bits()),
                            std::ptr::from_mut(&mut ground).cast::<u8>() as usize as u64,
                            normal.as_mut_ptr() as u64,
                        ],
                    );
                    let gz = f32::from_bits(ground[1] as u32);
                    let z = if hit.is_some() && gz.is_finite() && gz.abs() > 0.01 && gz.abs() < 1.0e5 {
                        gz + 1.0
                    } else {
                        p[2] + 1.0
                    };
                    (x, y, heading, z)
                };
                let xy = u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32);
                // The game's own calls, as Kerosene's spawn.cpp and
                // chiev-vi's trainer both write them: model, position,
                // heading, true, false, true, (unread), the per-call
                // cell (0 works), the magic the title passes (its own
                // constant, -15793149 as u32), true, the empty entity
                // pair, the token last.
                let cells = [
                    model,
                    xy,
                    u64::from(z.to_bits()),
                    u64::from(heading.to_bits()),
                    1,
                    0,
                    1,
                    0,
                    0,
                    0xFF0F_0403,
                    1,
                    0,
                    0,
                    u64::from(token),
                ];
                let ret = ctx
                    .native(CREATE_PED, &cells)
                    .ok_or("the create command is not bound here".to_string())?;
                let task = ret[0] as usize;
                if task == 0 || mem::read_u64(task).is_none() {
                    return Err("the create command gave no task".to_string());
                }
                let mut holder = [0u64; 4];
                // SAFETY: the title's own pin at its fixed place,
                // CptnMath's exact use; the holder outlives the call.
                // The title's own pin inside the vehguard — a task the
                // title reaped between the create and here is a failed
                // answer, never a crash (Kerosene's SEH contract).
                let _ = unsafe {
                    super::vehguard::guarded4(
                        ctx.base() + TASK_PIN_RVA as usize,
                        holder.as_mut_ptr() as usize as u64,
                        task as u64,
                        0,
                        0,
                    )
                };
                if holder[0] as u32 == 0 {
                    return Err("could not hold the task".to_string());
                }
                let thread = ctx
                    .native(GET_ID_OF_THIS_THREAD, &[])
                    .map(|r| r[0] as u32)
                    .unwrap_or(0);
                Ok((holder, thread))
            })();
            let _ = tx.send(result);
        });
        SPAWN_JOBS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(PedSpawnJob {
                state: SpawnState::Submitting(rx),
                kind,
                model,
                restore,
                frame0: frame,
            });
    }

    /// CptnMath's copy-nearest: the closest ped's model key, read from
    /// its memory (the model is at the entity's +0x20, key at +0x60).
    fn nearest_ped_model(&self) -> Option<u64> {
        let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA).filter(|&p| mem::plausible_ptr(p as usize))? as usize;
        let at = self.entity_pos(ped_ptr)?;
        let (storage, stride, slots_addr, capacity) = self.pool_at(PED_POOL_RVA)?;
        let slots = self.pool_slots(capacity, slots_addr)?;
        let mut best: Option<(f32, u64)> = None;
        for (i, &slot) in slots.iter().enumerate() {
            if (slot & 0x1FFFF) != 0x1FFFF {
                continue;
            }
            let entity = storage + i * stride as usize;
            if entity == ped_ptr {
                continue;
            }
            let Some(pos) = self.entity_pos(entity) else {
                continue;
            };
            let d = (pos[0] - at[0]).hypot(pos[1] - at[1]);
            if d >= 60.0 || best.is_some_and(|(bd, _)| d >= bd) {
                continue;
            }
            // CptnMath's exact chain: the model pointer at +0x20, the
            // key at its +0x60.
            let Some(m) = mem::read_u64(entity + 0x20).filter(|&v| mem::plausible_ptr(v as usize)) else {
                continue;
            };
            let Some(key) = mem::read_u64(m as usize + 0x60).filter(|&k| k != 0) else {
                continue;
            };
            best = Some((d, key));
        }
        best.map(|(_, k)| k)
    }

    /// CptnMath's plain spawn: the ped stands its ground (kept on
    /// task), a cop is armed — then let go, the world's own.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn setup_plain(&self, ped: [u64; 2]) {
        // SAFETY: forwarded from this method's contract.
        let _ = unsafe { self.native(0x09FD_360B_8BF3_4B0C, &[ped[0], ped[1], 1]) };
        // SAFETY: as above.
        let _ = unsafe { self.native(TASK_STAND_STILL, &[ped[0], ped[1], 0xffff_ffff]) };
        // SAFETY: as above.
        let _ = unsafe { self.native(0xF043_FD10_68E2_C789, &[ped[0], ped[1], 1]) };
        let mut gone = Out(ped);
        // SAFETY: as above; the native takes the guid by pointer.
        let _ = unsafe {
            self.native(
                0xC9AB_631C_DA6A_22BD,
                &[std::ptr::from_mut(&mut gone).cast::<u8>() as usize as u64],
            )
        };
    }

    /// CptnMath's enemy: the assault loadout, then combat against the
    /// player — the arena improvised.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn setup_enemy(&self, ped: [u64; 2]) {
        let h = |s: &str| u64::from(joaat(s));
        // SAFETY: forwarded from this method's contract.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }.map_or([0, 0], |r| [r[0], r[1]]);
        // SAFETY: as above.
        let _ = unsafe { self.native(0x09FD_360B_8BF3_4B0C, &[ped[0], ped[1], 1]) };
        // SAFETY: as above.
        let _ = unsafe {
            self.native(
                GIVE_WEAPON_COLLECTION,
                &[
                    ped[0],
                    ped[1],
                    h("lo_mission_default_assault"),
                    h("loadout"),
                ],
            )
        };
        // CptnMath's keep-task so the fight survives the spawn.
        // SAFETY: as above.
        let _ = unsafe {
            self.native(
                TASK_COMBAT_PED,
                &[ped[0], ped[1], me[0], me[1], 0, 0, 0xffff_ffff, 0],
            )
        };
        // SAFETY: as above.
        let _ = unsafe { self.native(0xF043_FD10_68E2_C789, &[ped[0], ped[1], 1]) };
        let mut gone = Out(ped);
        // SAFETY: as above; the native takes the guid by pointer.
        let _ = unsafe {
            self.native(
                0xC9AB_631C_DA6A_22BD,
                &[std::ptr::from_mut(&mut gone).cast::<u8>() as usize as u64],
            )
        };
    }

    /// CptnMath's bodyguard configuration, exact: mission entity, the
    /// combat and accuracy strings, the player's own group joined —
    /// the group is what makes them follow, on foot and into cars —
    /// then armed with the assault loadout and let go.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn setup_guard(&self, ped: [u64; 2]) {
        // SAFETY: forwarded from this method's contract.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }.map_or([0, 0], |r| [r[0], r[1]]);
        let e = |id: u64, rest: &[u64]| {
            let mut c = vec![ped[0], ped[1]];
            c.extend_from_slice(rest);
            // SAFETY: as above.
            let _ = unsafe { self.native(id, &c) };
        };
        let h = |s: &str| u64::from(joaat(s));
        let f = |x: f32| u64::from(x.to_bits());
        // CptnMath's unfreeze first: no waiting on the collision.
        e(0x09FD_360B_8BF3_4B0C, &[1]);
        e(0xF7D1_A791_23E6_3D77, &[1, 1]);
        e(0x3AF3_ADE1_3DC2_D490, &[0]);
        e(0xF06F_2889_9500_4337, &[0]);
        e(0x9BA0_14F6_206A_6627, &[4]);
        e(0x9B68_CBAF_97FB_C591, &[h("militaryaccuracy")]);
        e(0x6590_6998_C42C_E8FF, &[h("aggressive")]);
        e(0xC94D_0257_389D_D3F2, &[2]);
        e(0x6DD4_FCE4_5896_28AC, &[0, 0]);
        e(0xEE48_4EF5_2885_1B79, &[f(2.0)]);
        e(0x7D62_226D_37F5_8B53, &[h("rel_player_ally")]);
        // CptnMath's combat attributes: can use cover, not defensive.
        e(0xF86A_1FE6_6088_6B8C, &[7, 1]);
        e(0xF86A_1FE6_6088_6B8C, &[8, 0]);
        e(0x9268_240B_6075_56B2, &[0]);
        e(0x7407_071E_2640_1238, &[0]);
        for seg in 0..4u64 {
            e(0xEA8C_9C6A_E5A5_C392, &[seg, 1]);
        }
        // SAFETY: as above; the see-through-walls link to the player.
        let _ =
            unsafe { self.native(0xC753_288C_9B02_4633, &[me[0], me[1], ped[0], ped[1], 1, 0]) };
        e(0x5002_B783_FE5F_3AED, &[0xE0D2_835F]);
        // SAFETY: as above; the player's group index.
        let group = unsafe { self.native(0x4B18_598A_0E9D_1ECC, &[me[0], me[1]]) }
            .map_or([0, 0], |r| [r[0], r[1]]);
        // SAFETY: as above.
        let _ = unsafe { self.native(0x4E6F_915D_5756_A313, &[group[0], group[1], 1]) };
        e(0x4C0D_B9B8_D1D0_BDBF, &[group[0], group[1], 1]);
        e(0xBF11_3FA5_B6CE_F325, &[1]);
        // CptnMath's relationships: the player's allies hate the
        // player's enemies, both ways.
        for enemy in ["rel_player_enemy", "hates_player"] {
            // SAFETY: as above.
            let _ =
                unsafe { self.native(0xC8A5_C852_40DA_1476, &[5, h("rel_player_ally"), h(enemy)]) };
            // SAFETY: as above.
            let _ =
                unsafe { self.native(0xC8A5_C852_40DA_1476, &[5, h(enemy), h("rel_player_ally")]) };
        }
        // The armament: the assault loadout, the best weapon drawn.
        // SAFETY: as above.
        let _ = unsafe {
            self.native(
                GIVE_WEAPON_COLLECTION,
                &[
                    ped[0],
                    ped[1],
                    h("lo_mission_default_assault"),
                    h("loadout"),
                ],
            )
        };
        // SAFETY: as above.
        if let Some(w) = unsafe { self.native(0x7477_751D_7B7C_1671, &[ped[0], ped[1], 0, 1]) }
            .ok()
            .map(|r| r[0] & 0xffff_ffff)
            .filter(|&w| w != 0)
        {
            // SAFETY: as above.
            let _ =
                unsafe { self.native(0xAB68_83F3_5209_6D4D, &[ped[0], ped[1], w, 1, 0, 0, 0, 4]) };
        }
        // CptnMath's let-go: the ped is the world's now, the title
        // cleans it up when it is far.
        let mut gone = Out(ped);
        // SAFETY: as above; the native takes the guid by pointer.
        let _ = unsafe {
            self.native(
                0xC9AB_631C_DA6A_22BD,
                &[std::ptr::from_mut(&mut gone).cast::<u8>() as usize as u64],
            )
        };
    }

    /// CptnMath's riot: every couple of seconds the people within 40 m
    /// — never the player, never a mission entity — are armed and set
    /// on each other, a dozen new rioters a pass; off, the turned ones
    /// are calmed. Chaos without a spawn: the crowd is the city's own.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn riot_tick(&self, frame: u64) {
        let on = RIOT_ON.load(Ordering::Relaxed);
        if !on {
            // The calm-down: CptnMath clears the combat task of every
            // ped it turned, once, when the toggle goes off.
            let calm = std::mem::take(&mut *RIOTERS.lock().unwrap_or_else(|e| e.into_inner()));
            for p in calm {
                // SAFETY: forwarded from this method's contract.
                if unsafe { self.native(DOES_ENTITY_EXIST, &[p[0], p[1]]) }
                    .is_ok_and(|r| r[0] & 0xff != 0)
                {
                    // SAFETY: as above.
                    let _ = unsafe { self.native(CLEAR_PED_TASKS, &[p[0], p[1], 1, 0]) };
                    // SAFETY: as above.
                    let _ = unsafe { self.native(SET_PED_KEEP_TASK, &[p[0], p[1], 0]) };
                }
            }
            return;
        }
        let Some(ped_ptr) = mem::read_u64(self.base + LOCAL_PED_RVA).filter(|&p| mem::plausible_ptr(p as usize))
        else {
            return;
        };
        let Some(at) = self.entity_pos(ped_ptr as usize) else {
            return;
        };
        let Some((storage, stride, slots_addr, capacity)) = self.pool_at(PED_POOL_RVA) else {
            return;
        };
        let Some(slots) = self.pool_slots(capacity, slots_addr) else {
            return;
        };
        // SAFETY: forwarded from this method's contract.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
            .ok()
            .filter(|r| r[0] != 0);
        let Some(me) = me else { return };
        let yes = |hash: u64, args: &[u64]| -> bool {
            // SAFETY: as above.
            unsafe { self.native(hash, args) }.is_ok_and(|r| r[0] & 0xff != 0)
        };
        // CptnMath's filter: exists, alive, human, not a player, within
        // 40 m, not a mission entity — the crowd.
        let mut crowd: Vec<[u64; 2]> = Vec::new();
        for (i, &slot) in slots.iter().enumerate() {
            if crowd.len() >= 64 {
                break;
            }
            if (slot & 0x1FFFF) != 0x1FFFF {
                continue;
            }
            let entity = storage + i * stride as usize;
            if entity == ped_ptr as usize {
                continue;
            }
            let Some(pos) = self.entity_pos(entity) else {
                continue;
            };
            if (pos[0] - at[0]).hypot(pos[1] - at[1]) >= 40.0 {
                continue;
            }
            let h = unsafe { self.entity_guid(entity) };
            if h[0] == 0 || [h[0], h[1]] == [me[0], me[1]] {
                continue;
            }
            if !yes(DOES_ENTITY_EXIST, &[h[0], h[1]])
                || yes(IS_PED_DEAD_OR_DYING, &[h[0], h[1], 1])
                || !yes(IS_PED_HUMAN, &[h[0], h[1]])
                || yes(IS_PED_A_PLAYER, &[h[0], h[1]])
                || yes(IS_ENTITY_A_MISSION_ENTITY, &[h[0], h[1]])
            {
                continue;
            }
            crowd.push(h);
        }
        if crowd.len() < 2 {
            return;
        }
        // CptnMath's pairing: each new rioter fights another of the
        // crowd, picked away from itself; a dozen new ones a pass.
        let old: Vec<[u64; 2]> = RIOTERS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let turn = frame as usize;
        let mut made = Vec::new();
        for (i, &h) in crowd
            .iter()
            .enumerate()
            .filter(|(_, h)| !old.contains(h))
            .take(12)
        {
            let t = crowd[(i + 1 + turn % (crowd.len() - 1)) % crowd.len()];
            let (lo, loadout) = (u64::from(joaat("lo_criminal")), u64::from(joaat("loadout")));
            // SAFETY: as above; CptnMath's exact armament and task.
            let _ = unsafe { self.native(GIVE_WEAPON_COLLECTION, &[h[0], h[1], lo, loadout]) };
            // SAFETY: as above.
            let _ = unsafe {
                self.native(
                    TASK_COMBAT_PED,
                    &[h[0], h[1], t[0], t[1], 0, 0, 0xffff_ffff, 0],
                )
            };
            // SAFETY: as above.
            let _ = unsafe { self.native(SET_PED_KEEP_TASK, &[h[0], h[1], 1]) };
            made.push(h);
        }
        if !made.is_empty() {
            let mut all = RIOTERS.lock().unwrap_or_else(|e| e.into_inner());
            all.extend(made);
            // CptnMath's cap: 200 tracked, the oldest forgotten.
            let extra = all.len().saturating_sub(200);
            all.drain(..extra);
        }
    }

    /// CptnMath's body-switch guards: no switch while one goes on, in
    /// a cutscene, on a mission's GPS route or in a car.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn swap_guard(&self) -> Result<(), String> {
        let yes = |hash: u64, args: &[u64]| -> bool {
            // SAFETY: forwarded from this function's contract.
            unsafe { self.native(hash, args) }.is_ok_and(|r| r[0] & 0xff != 0)
        };
        if yes(IS_PLAYER_SWITCH_IN_PROGRESS, &[]) || yes(CHARACTER_IS_SWITCHING, &[]) {
            return Err("a switch is already going on".into());
        }
        if yes(IS_CUTSCENE_PLAYING, &[]) || yes(IS_SCREEN_FADED_OUT, &[]) {
            return Err("not during a cutscene".into());
        }
        // CptnMath's mission slots: a route in one is a mission going on.
        if [1u64, 2, 3]
            .iter()
            .any(|&s| yes(HAS_ROUTE_IN_GPS_SLOT, &[s]))
        {
            return Err("not during a mission".into());
        }
        // SAFETY: as above.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
        if me[0] != 0 {
            // SAFETY: as above.
            if unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]) }
                .is_ok_and(|r| r[0] != 0)
            {
                return Err("get out of the car first".into());
            }
        }
        Ok(())
    }

    /// CptnMath's become: the target stepped aside of the player, then
    /// the title's own player-to-ped switch; true when the ped answers
    /// as the player afterwards.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    /// CptnMath's swap.rs busy(): every state in which a body change
    /// corrupts the title. In a vehicle is the crash the user hit —
    /// CHANGE_PLAYER_TO_PED while seated tears the possession state.
    unsafe fn swap_busy(&self, me: [u64; 2]) -> Option<&'static str> {
        let yes = |id: u64, args: &[u64]| {
            // SAFETY: forwarded from the caller's contract.
            unsafe { self.native(id, args) }.is_ok_and(|r| r[0] & 0xff != 0)
        };
        if yes(IS_PLAYER_SWITCH_IN_PROGRESS, &[]) || yes(CHARACTER_IS_SWITCHING, &[]) {
            return Some("a switch is already going on");
        }
        if yes(IS_CUTSCENE_PLAYING, &[]) || yes(IS_SCREEN_FADED_OUT, &[]) {
            return Some("not during a cutscene");
        }
        // SAFETY: as above; a nonzero first slot is a live vehicle.
        let in_car = unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]) }
            .is_ok_and(|r| r[0] != 0);
        if in_car {
            return Some("get out of the car first");
        }
        None
    }

    unsafe fn become_ped(&self, me: [u64; 2], p: [u64; 2]) -> bool {
        // SAFETY: same contract as the body below.
        if unsafe { self.swap_busy(me) }.is_some() {
            return false;
        }
        // CptnMath's side step: 1.5 m off the player's own position,
        // packed as the title's Vector3 slots are.
        let side_xy = u64::from(1.5f32.to_bits());
        // SAFETY: forwarded from this function's contract.
        if let Ok(w) = unsafe {
            self.native(
                GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS,
                &[me[0], me[1], side_xy, 0],
            )
        } {
            // SAFETY: as above; CptnMath's exact slot list.
            let _ = unsafe {
                self.native(
                    SET_ENTITY_COORDS,
                    &[
                        p[0],
                        p[1],
                        w[0],
                        w[1],
                        0,
                        1,
                        1,
                        0,
                        u64::from((-1.0f32).to_bits()),
                    ],
                )
            };
        }
        // menyoo's carry-over: the inventory leaves with the player.
        // Every catalogued weapon the departing body holds is queued
        // for the new one; the tick hands them over one by one.
        let owned: Vec<u32> = WEAPONS
            .iter()
            .filter(|&&(h, _, _)| unsafe { self.owns_weapon(me, h) })
            .map(|&(h, _, _)| h)
            .collect();
        *WEAPON_CARRY.lock().unwrap_or_else(|e| e.into_inner()) = owned;
        // SAFETY: as above; GET_PLAYER_INDEX takes no arguments.
        let player = unsafe { self.native(GET_PLAYER_INDEX, &[]) }.map_or(0, |r| r[0]);
        // SAFETY: as above.
        // CptnMath's tested parameter set (TRUE, FALSE, FALSE - worked
        // out in game, see their game.cpp): CptnMath's all-zero left the
        // departing body to the story system, which adopted it as the
        // partner character - the blue-blip ally that followed you.
        let _ = unsafe { self.native(CHANGE_PLAYER_TO_PED, &[player, p[0], p[1], 1, 0, 0]) };
        // SAFETY: as above.
        let ok = unsafe { self.native(PLAYER_PED_ID, &[]) }.is_ok_and(|r| [r[0], r[1]] == p);
        if ok {
            // CptnMath's hiding of the story character (worked out in
            // game): the original body is never deleted and never left
            // wandering - visible, the story system adopts it as the
            // partner character, blue-blipped on the map and following
            // like an ally. Invisible, frozen, no collision, invincible
            // instead; the once-a-second tick keeps it near so the
            // story system never parks it away, and Back to yourself
            // unhides it. A departed clone of the leads is deleted as
            // before; a plain-NPC body is simply left - with the true
            // first parameter the switch no longer hands it to the
            // partner system.
            let original = *SWAP_ORIGINAL.lock().unwrap_or_else(|e| e.into_inner());
            let protagonist = CURRENT_BODY_KEY
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some_and(|k| is_protagonist_model(k));
            // SAFETY: as above; each takes the ped's two slots first.
            unsafe {
                if original == Some(me) {
                    let _ = self.native(SET_ENTITY_VISIBLE, &[me[0], me[1], 0]);
                    let _ = self.native(SET_ENTITY_COLLISION, &[me[0], me[1], 0, 0, 0]);
                    let _ = self.native(FREEZE_ENTITY_POSITION, &[me[0], me[1], 1]);
                    let _ = self.native(SET_ENTITY_INVINCIBLE, &[me[0], me[1], 1]);
                } else if protagonist {
                    let _ = self.native(CLEAR_PED_TASKS, &[me[0], me[1], 1, 0]);
                    let _ = self.native(SET_ENTITY_AS_MISSION_ENTITY, &[me[0], me[1], 1, 1]);
                    let mut e = Out(me);
                    let _ = self.native(
                        DELETE_PED,
                        &[std::ptr::from_mut(&mut e).cast::<u8>() as usize as u64],
                    );
                }
            }
        }
        ok
    }

    /// CptnMath's super strength: the melee target whose health drops
    /// to the player's damage is ragdolled away at 18 m/s and up at 7.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn strength_tick(&self) {
        // SAFETY: forwarded from this method's contract.
        let Ok(me) = (unsafe { self.native(PLAYER_PED_ID, &[]) }) else {
            return;
        };
        if me[0] == 0 {
            return;
        }
        // SAFETY: as above; the ped's melee lock-on target.
        let Some(t) = unsafe { self.native(GET_MELEE_TARGET_FOR_PED, &[me[0], me[1]]) }
            .ok()
            .map(|r| [r[0], r[1]])
            .filter(|t| t[0] != 0)
        else {
            return;
        };
        // SAFETY: as above.
        let hp =
            unsafe { self.native(GET_ENTITY_HEALTH, &[t[0], t[1]]) }.map_or(0, |r| r[0] as u32);
        let hit = {
            let mut s = STRUCK.lock().unwrap_or_else(|e| e.into_inner());
            let hit = s.0 == t && hp < s.1;
            *s = (t, hp);
            hit
        };
        // SAFETY: as above.
        if !hit
            || !unsafe {
                self.native(
                    HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY,
                    &[t[0], t[1], me[0], me[1], 1, 1],
                )
            }
            .is_ok_and(|r| r[0] & 0xff != 0)
        {
            return;
        }
        // The push's direction: from the player to the target in the
        // plane, CptnMath's packing (x and y share a slot).
        // SAFETY: as above.
        let coords = |h: [u64; 2]| unsafe { self.native(GET_ENTITY_COORDS, &[h[0], h[1], 0]) }.ok();
        let (Some(a), Some(b)) = (coords([me[0], me[1]]), coords(t)) else {
            return;
        };
        let (dx, dy) = (
            f32::from_bits(b[0] as u32) - f32::from_bits(a[0] as u32),
            f32::from_bits((b[0] >> 32) as u32) - f32::from_bits((a[0] >> 32) as u32),
        );
        let n = dx.hypot(dy).max(0.01);
        let (vx, vy, vz) = (dx / n * PUSH, dy / n * PUSH, LIFT);
        let xy = u64::from(vx.to_bits()) | (u64::from(vy.to_bits()) << 32);
        let z = u64::from(vz.to_bits());
        for (hash, args) in [
            (SET_PED_CAN_RAGDOLL, &[t[0], t[1], 1][..]),
            (SET_ENTITY_VELOCITY, &[t[0], t[1], xy, z][..]),
            (
                APPLY_FORCE_TO_ENTITY_CENTER_OF_MASS,
                &[t[0], t[1], 1, xy, z, 0, 0, 1, 0][..],
            ),
        ] {
            // SAFETY: as above.
            let _ = unsafe { self.native(hash, args) };
        }
    }

    /// CptnMath's ESP scan: the pools' entities in range, projected by
    /// the camera matrix straight from the title's memory (their unpack
    /// and projection math), classified by the title's natives — police
    /// blue, hostile red, dead grey, vehicles amber, the rest white;
    /// the vehicle the player sits in is not drawn. At most 40 of each
    /// pool, nearest slots first.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn esp_scan(&self, mode: usize) -> Vec<EspMark> {
        let mut out: Vec<EspMark> = Vec::new();
        // The camera matrix and fov (CptnMath's layout: right, forward,
        // up, the packed position, the fov at +0x50), the aspect from
        // the render size.
        let Some(cb) = mem::read_vec(self.base + ESP_CAMERA_RVA, 0x54) else {
            return out;
        };
        let fov = f32::from_le_bytes(cb[0x50..0x54].try_into().unwrap());
        if !(1.0..170.0).contains(&fov) {
            return out;
        }
        let aspect = mem::read_vec(self.base + ESP_RENDER_SIZE_RVA, 8)
            .and_then(|b| {
                let w = i32::from_le_bytes(b[0..4].try_into().ok()?);
                let h = i32::from_le_bytes(b[4..8].try_into().ok()?);
                (w > 0 && h > 0).then(|| w as f32 / h as f32)
            })
            .unwrap_or(16.0 / 9.0);
        let (right, fwd, up) = (f3(&cb, 0), f3(&cb, 0x10), f3(&cb, 0x20));
        let cam_pos = unpack_pos(&cb, 0x30);
        let t = (fov.to_radians() / 2.0).tan();
        let project = |p: [f32; 3]| -> Option<(f32, f32)> {
            let d = sub3(p, cam_pos);
            let depth = dot3(d, fwd);
            (depth > 0.1).then(|| {
                (
                    0.5 + 0.5 * dot3(d, right) / (depth * t * aspect),
                    0.5 - 0.5 * dot3(d, up) / (depth * t),
                )
            })
        };
        // The local ped: its position centres the range; itself never drawn.
        let Some(ped_ptr) = mem::read_u64(self.base + LOCAL_PED_RVA).filter(|&p| mem::plausible_ptr(p as usize))
        else {
            return out;
        };
        let ped_ptr = ped_ptr as usize;
        let Some(at) = self.entity_pos(ped_ptr) else {
            return out;
        };
        // SAFETY: forwarded from this method's contract.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
            .ok()
            .filter(|r| r[0] != 0);
        let range = ESP_RANGES_M[ESP_RANGE.load(Ordering::Relaxed) % ESP_RANGES_M.len()];
        let r2 = range * range;
        for (rva, vehicle, bit) in [
            (PED_POOL_RVA, false, 1usize),
            (VEHICLE_POOL_RVA, true, 2usize),
        ] {
            if mode & bit == 0 {
                continue;
            }
            let Some((storage, stride, slots_addr, capacity)) = self.pool_at(rva) else {
                continue;
            };
            let Some(slots) = self.pool_slots(capacity, slots_addr) else {
                continue;
            };
            let mut taken = 0usize;
            for (i, &slot) in slots.iter().enumerate() {
                if taken >= 40 || out.len() >= 80 {
                    break;
                }
                if (slot & 0x1FFFF) != 0x1FFFF {
                    continue;
                }
                let entity = storage + i * stride as usize;
                if entity == ped_ptr {
                    continue;
                }
                let Some(pos) = self.entity_pos(entity) else {
                    continue;
                };
                let d = sub3(pos, at);
                let dist2 = dot3(d, d);
                if dist2 > r2 {
                    continue;
                }
                // The archetype and the rotation rows, one read covering
                // +0x20..+0x70; the bounding box is the archetype's.
                let Some(head) = mem::read_vec(entity + 0x20, 0x50) else {
                    continue;
                };
                let arch = u64::from_le_bytes(head[0..8].try_into().unwrap()) as usize;
                if arch < 0x10000 {
                    continue;
                }
                let rows = [f3(&head, 0x20), f3(&head, 0x30), f3(&head, 0x40)];
                let (mut lo, mut hi) = mem::read_vec(arch + 0x30, 0x1c)
                    .map_or(([-0.4, -0.4, -1.0], [0.4, 0.4, 1.0]), |bx| {
                        (f3(&bx, 0), f3(&bx, 0x10))
                    });
                if !(0..3).all(|i| {
                    lo[i].is_finite() && hi[i].is_finite() && lo[i] < hi[i] && hi[i] - lo[i] < 60.0
                }) {
                    (lo, hi) = ([-0.4, -0.4, -1.0], [0.4, 0.4, 1.0]);
                }
                if !vehicle {
                    (lo[0], hi[0], lo[1], hi[1]) = (-0.3, 0.3, -0.25, 0.25);
                }
                // CptnMath's screen box: the eight corners through the
                // entity's rotation, projected; one behind the camera
                // drops the entity.
                let (mut l, mut tt, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                let mut projected = true;
                for k in 0..8 {
                    let o = [
                        if k & 1 == 0 { lo[0] } else { hi[0] },
                        if k & 2 == 0 { lo[1] } else { hi[1] },
                        if k & 4 == 0 { lo[2] } else { hi[2] },
                    ];
                    let p: [f32; 3] = std::array::from_fn(|i| {
                        pos[i] + rows[0][i] * o[0] + rows[1][i] * o[1] + rows[2][i] * o[2]
                    });
                    let Some((x, y)) = project(p) else {
                        projected = false;
                        break;
                    };
                    l = l.min(x);
                    tt = tt.min(y);
                    r = r.max(x);
                    b = b.max(y);
                }
                if !projected || !(r > 0.0 && b > 0.0 && l < 1.0 && tt < 1.0 && r - l < 1.0) {
                    continue;
                }
                // The classification: the entity's guid for the natives,
                // CptnMath's tags — a vehicle's police and mine, a ped's
                // dead first, then hostile (in combat with the player or
                // hate-level relationship) and cop.
                let h = unsafe { self.entity_guid(entity) };
                let yes = |hash: u64, args: &[u64]| -> bool {
                    // SAFETY: forwarded from this method's contract; the
                    // natives take the entity references they read.
                    unsafe { self.native(hash, args) }.is_ok_and(|r| r[0] & 0xff != 0)
                };
                let mut tag = 0u8;
                let mut mine = false;
                if let Some(me) = me {
                    if vehicle {
                        if yes(IS_LAW_ENFORCEMENT_VEHICLE, &[h[0], h[1]]) {
                            tag |= ESP_POLICE;
                        }
                        mine = yes(IS_PED_IN_VEHICLE, &[me[0], me[1], h[0], h[1], 0, 0, 0]);
                    } else if yes(IS_PED_DEAD_OR_DYING, &[h[0], h[1], 1]) {
                        tag |= ESP_DEAD;
                    } else {
                        // SAFETY: as above.
                        let hostile = yes(IS_PED_IN_COMBAT, &[h[0], h[1], me[0], me[1]])
                            || unsafe {
                                self.native(
                                    GET_RELATIONSHIP_BETWEEN_PEDS,
                                    &[h[0], h[1], me[0], me[1]],
                                )
                            }
                            .is_ok_and(|r| r[0] as u32 == 5);
                        if hostile {
                            tag |= ESP_HOSTILE;
                        }
                        if yes(IS_PED_A_COP, &[h[0], h[1]]) {
                            tag |= ESP_POLICE;
                        }
                    }
                }
                if mine {
                    continue;
                }
                // CptnMath's colours: dead grey, police blue, hostile
                // red, vehicles amber, the rest white.
                let colour = if tag & ESP_DEAD != 0 {
                    [0x8a, 0x8a, 0x8a]
                } else if tag & ESP_POLICE != 0 {
                    [0x3c, 0x8c, 0xff]
                } else if tag & ESP_HOSTILE != 0 {
                    [0xff, 0x30, 0x30]
                } else if vehicle {
                    [0xff, 0xb0, 0x20]
                } else {
                    [0xff, 0xff, 0xff]
                };
                let mut label = format!("{:.0} m", dist2.sqrt());
                for (bit, name) in [
                    (ESP_POLICE, " police"),
                    (ESP_HOSTILE, " hostile"),
                    (ESP_DEAD, " dead"),
                ] {
                    if tag & bit != 0 {
                        label += name;
                    }
                }
                // The vehicle's name under the distance when the model
                // hash is the catalog's (CptnMath's second line).
                let mut sub = String::new();
                if vehicle {
                    static NAMES: OnceLock<std::collections::HashMap<u64, &'static str>> =
                        OnceLock::new();
                    let names = NAMES.get_or_init(|| {
                        crate::vehicles::VEHICLES
                            .iter()
                            .map(|v| (u64::from(joaat(v.model)), v.name))
                            .collect()
                    });
                    if let Some(hash) = mem::read_u64(arch + 0x60)
                        && let Some(name) = names.get(&hash)
                    {
                        sub = (*name).to_owned();
                    }
                }
                out.push(EspMark {
                    x: l,
                    y: tt,
                    w: r - l,
                    h: b - tt,
                    colour,
                    label,
                    sub,
                });
                taken += 1;
            }
        }
        out
    }

    /// Removes the people and vehicles around the player, with natives
    /// alone and inside a script thread (Kerosene's way). The sweep used
    /// the title's internal delete functions, which nothing guards on this
    /// runtime: one entity they did not take was a crash.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn clear_area(&self) -> Result<String, String> {
        if !scriptthread::open() {
            return Err("the game's scripts are not running yet".into());
        }
        static QUEUED: AtomicBool = AtomicBool::new(false);
        let radius = f32::from_bits(CLEAR_RADIUS.load(Ordering::Relaxed) as u32);
        if !QUEUED.swap(true, Ordering::Relaxed) {
            scriptthread::post(scriptthread::Want::Script, move |_| {
                QUEUED.store(false, Ordering::Relaxed);
                if let Some(game) = GAME.get() {
                    // SAFETY: inside a script thread, the natives' own place.
                    unsafe { game.clear_area_job(radius) };
                }
            });
        }
        Ok(format!("clearing the area within {radius:.0} m"))
    }

    /// The sweep itself: up to 20 vehicles, then up to 30 people a pass.
    /// Mission and script-owned entities stay (CptnMath's ambient filter),
    /// as do the player, their vehicle, the one they last drove, anyone
    /// riding in those, and the bodyguards.
    ///
    /// # Safety
    /// Inside a script thread.
    unsafe fn clear_area_job(&self, radius: f32) {
        if quit_requested() {
            return;
        }
        let Some(ped_ptr) = mem::read_u64(self.base + LOCAL_PED_RVA)
            .filter(|&p| mem::plausible_ptr(p as usize))
            .map(|p| p as usize)
        else {
            return;
        };
        let Some(at) = self.entity_pos(ped_ptr) else {
            return;
        };
        // SAFETY (every native below): forwarded from this function's
        // contract; references are the title's own.
        let Ok(me) = (unsafe { self.native(PLAYER_PED_ID, &[]) }) else {
            return;
        };
        let me = [me[0], me[1]];
        let vehicle_of = |ped: [u64; 2]| {
            unsafe { self.native(GET_VEHICLE_PED_IS_IN, &[ped[0], ped[1], 0]) }
                .ok()
                .filter(|v| v[0] != 0)
                .map(|v| [v[0], v[1]])
        };
        let mine = vehicle_of(me);
        let last = unsafe { self.native(GET_PLAYERS_LAST_VEHICLE, &[]) }
            .ok()
            .filter(|v| v[0] != 0)
            .map(|v| [v[0], v[1]]);
        let guards = GUARDS_LIST.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut removed = [0u32; 2];
        for (kind, rva, max) in [(0, VEHICLE_POOL_RVA, 20), (1, PED_POOL_RVA, 30)] {
            let Some((storage, stride, slots_addr, capacity)) = self.pool_at(rva) else {
                continue;
            };
            let Some(slots) = self.pool_slots(capacity, slots_addr) else {
                continue;
            };
            for (i, &slot) in slots.iter().enumerate() {
                if removed[kind] >= max {
                    break;
                }
                if (slot & 0x1FFFF) != 0x1FFFF {
                    continue;
                }
                let entity = storage + i * stride as usize;
                if entity == ped_ptr {
                    continue;
                }
                let ambient = mem::read_u32(entity + 0xE8)
                    .is_some_and(|flags| (1..=5).contains(&((flags >> 18) & 0xF)));
                if !ambient {
                    continue;
                }
                let Some(pos) = self.entity_pos(entity) else {
                    continue;
                };
                let d = sub3(pos, at);
                // The slot must still hold what it held: an entity gone
                // since the list was read is not looked up.
                if dot3(d, d) > radius * radius || mem::read_u32(slots_addr + i * 4) != Some(slot) {
                    continue;
                }
                let h = unsafe { self.entity_guid(entity) };
                if h[0] == 0 || h == me || guards.contains(&h) {
                    continue;
                }
                if Some(h) == mine || Some(h) == last {
                    continue;
                }
                if kind == 1 && vehicle_of(h).is_some_and(|v| Some(v) == mine || Some(v) == last) {
                    continue;
                }
                let _ = unsafe { self.native(SET_ENTITY_AS_MISSION_ENTITY, &[h[0], h[1], 1, 1]) };
                let mut gone = Out(h);
                if unsafe { self.native(DELETE_ENTITY_NATIVE, &[gone.as_mut_ptr() as u64, 0]) }.is_ok() {
                    removed[kind] += 1;
                }
            }
        }
        if removed != [0, 0] {
            log(&format!(
                "clear area: {} vehicles, {} peds removed within {radius:.0} m",
                removed[0], removed[1]
            ));
        }
    }

    /// The weapon damage multiplier's kept-up state (the CE table's):
    /// every 30 frames the weapon in hand is read; a change restores
    /// the previous weapon's modifier to 1.0 and sets the new one's to
    /// the asked multiplier. Off restores the last weapon once.
    ///
    /// # Safety
    /// On the title's thread, from `work`.
    /// The entity's velocity in world space (GET_ENTITY_SPEED_VECTOR's
    /// reading — the reference passes the entity and false), unpacked
    /// the way the title's Vector3 answers pack: x and y in the first
    /// slot's halves, z in the second.
    unsafe fn ent_velocity(&self, ent: [u64; 2]) -> Option<[f32; 3]> {
        let out = unsafe { self.native(GET_ENTITY_SPEED_VECTOR, &[ent[0], ent[1], 0]) }.ok()?;
        let v = [
            f32::from_bits(out[0] as u32),
            f32::from_bits((out[0] >> 32) as u32),
            f32::from_bits(out[1] as u32),
        ];
        v[0].is_finite().then_some(v)
    }

    /// Where the entity stands, unpacked the same way.
    unsafe fn ent_coords(&self, ent: [u64; 2]) -> Option<[f32; 3]> {
        let out = unsafe { self.native(GET_ENTITY_COORDS, &[ent[0], ent[1], 0]) }.ok()?;
        let v = [
            f32::from_bits(out[0] as u32),
            f32::from_bits((out[0] >> 32) as u32),
            f32::from_bits(out[1] as u32),
        ];
        v[0].is_finite().then_some(v)
    }

    /// SET_ENTITY_VELOCITY with the vector packed for the slots.
    unsafe fn set_velocity(&self, ent: [u64; 2], v: [f32; 3]) {
        let xy = u64::from(v[0].to_bits()) | (u64::from(v[1].to_bits()) << 32);
        // SAFETY: forwarded from the caller; entity reference, xy, z.
        let _ = unsafe { self.native(SET_ENTITY_VELOCITY, &[ent[0], ent[1], xy, u64::from(v[2].to_bits())]) };
    }

    /// The sandbox's scan (Kerosene's `around`): the pools' peds and
    /// vehicles within the radius, the player and his vehicle always
    /// left out. Handle, position, distance.
    unsafe fn sbx_scan(
        &self,
        at: [f32; 3],
        radius: f32,
        want_peds: bool,
        want_vehs: bool,
    ) -> Vec<([u64; 2], [f32; 3], f32)> {
        // Kerosene's enumeration (their game.cpp nearbyPeds /
        // nearbyVehicles), not the console build's pool layouts: the
        // title's own nearby lists through the natives, the managed
        // array read with the checked memory reads, the ring sampling
        // with GET_CLOSEST_* as the fallback when the managed answer
        // cannot be read at all. On the port the pool walk found
        // nothing — every scan-fed feature starved silently.
        let mut out: Vec<([u64; 2], [f32; 3], f32)> = Vec::new();
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
            .ok()
            .filter(|r| r[0] != 0);
        let Some(me) = me else { return out };
        let own_vehicle = unsafe { self.native(GET_VEHICLE_PED_IS_IN, &[me[0], me[1], 0]) }
            .ok()
            .filter(|r| r[0] != 0);
        let r2 = radius * radius;
        for (peds, want) in [(true, want_peds), (false, want_vehs)] {
            if !want {
                continue;
            }
            let cap = if peds { 48 } else { 32 };
            for e in unsafe { self.nearby_entities([me[0], me[1]], peds, radius, cap) } {
                if e[0] == 0 || (me[0] == e[0] && me[1] == e[1]) {
                    continue;
                }
                if own_vehicle.is_some_and(|own| own[0] == e[0] && own[1] == e[1]) {
                    continue;
                }
                let ok_type = if peds {
                    self.native(IS_ENTITY_A_PED, &[e[0], e[1]]).is_ok_and(|r| r[0] != 0)
                } else {
                    self.native(IS_ENTITY_A_VEHICLE, &[e[0], e[1]]).is_ok_and(|r| r[0] != 0)
                };
                if !ok_type {
                    continue;
                }
                let Ok(here) = self.native(GET_ENTITY_COORDS, &[e[0], e[1], 0]) else {
                    continue;
                };
                let pos = [
                    f32::from_bits(here[0] as u32),
                    f32::from_bits((here[0] >> 32) as u32),
                    f32::from_bits(here[1] as u32),
                ];
                let d = sub3(pos, at);
                let dist2 = dot3(d, d);
                if dist2 > r2 {
                    continue;
                }
                if out.iter().any(|(o, _, _)| *o == e) {
                    continue;
                }
                out.push((e, pos, dist2.sqrt()));
            }
        }
        out.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    /// The title's own nearby list (Kerosene's scanManaged): the
    /// native fills a managed array through the buffer; buf[0] is then
    /// the array's address, its count at +0x10 and the two-cell
    /// entities from +0x28. None when the native or the array cannot
    /// answer — the caller falls back to the ring sampling.
    unsafe fn nearby_managed(&self, me: [u64; 2], peds: bool) -> Option<Vec<[u64; 2]>> {
        let mut buf = [0u64; 8];
        let ptr = buf.as_mut_ptr() as u64;
        let cells = if peds {
            &[me[0], me[1], ptr, u64::MAX][..]
        } else {
            &[me[0], me[1], ptr][..]
        };
        let hash = if peds { GET_PED_NEARBY_PEDS } else { GET_PED_NEARBY_VEHICLES };
        unsafe { self.native(hash, cells) }.ok()?;
        let arr = buf[0] as usize;
        let count = mem::read_u64(arr + 0x10)?;
        if count > 512 {
            return None;
        }
        let mut out = Vec::new();
        for i in 0..count as usize {
            if let (Some(a), Some(b)) = (
                mem::read_u64(arr + 0x28 + i * 16),
                mem::read_u64(arr + 0x28 + i * 16 + 8),
            ) {
                if a != 0 {
                    out.push([a, b]);
                }
            }
        }
        Some(out)
    }

    /// The entities around, Kerosene's way: the managed list when it
    /// answers, the ring of GET_CLOSEST_* probes when it does not
    /// (their ring sampling — nine points, the closest to each).
    unsafe fn nearby_entities(&self, me: [u64; 2], peds: bool, radius: f32, cap: usize) -> Vec<[u64; 2]> {
        if let Some(list) = unsafe { self.nearby_managed(me, peds) } {
            return list;
        }
        let mut out: Vec<[u64; 2]> = Vec::new();
        let Ok(here) = (unsafe { self.native(GET_ENTITY_COORDS, &[me[0], me[1], 0]) }) else {
            return out;
        };
        let cx = f32::from_bits(here[0] as u32);
        let cy = f32::from_bits((here[0] >> 32) as u32);
        let cz = f32::from_bits(here[1] as u32);
        let r = radius * 0.6;
        for i in -1..8i32 {
            if out.len() >= cap {
                break;
            }
            let (px, py) = if i >= 0 {
                (cx + r * (i as f32 * 0.785398).cos(), cy + r * (i as f32 * 0.785398).sin())
            } else {
                (cx, cy)
            };
            let xy = u64::from(px.to_bits()) | (u64::from(py.to_bits()) << 32);
            let probe = radius * 0.5;
            if peds {
                let mut found = [0u64; 2];
                let cells = [
                    xy,
                    u64::from(cz.to_bits()),
                    u64::from(probe.to_bits()),
                    1,
                    1,
                    found.as_mut_ptr() as u64,
                    0,
                    0,
                    0,
                    0,
                ];
                if unsafe { self.native(GET_CLOSEST_PED, &cells) }.is_ok() && found[0] != 0 {
                    out.push(found);
                }
            } else if let Ok(v) = unsafe {
                self.native(
                    GET_CLOSEST_VEHICLE,
                    &[xy, u64::from(cz.to_bits()), u64::from(probe.to_bits()), 0, 70],
                )
            } {
                // The answer is the entity's two cells when one was
                // near enough — 70, the flags ViceMenu passes
                // (Kerosene's tested value).
                if v[0] != 0 {
                    out.push([v[0], v.get(1).copied().unwrap_or(0)]);
                }
            }
        }
        out
    }

    /// The sandbox's push (Kerosene's `push`): APPLY_FORCE_TO_ENTITY
    /// type 1, mass-scaled by the game itself — one strength number
    /// moves a ped and a truck alike.
    #[allow(unused_unsafe)]
    unsafe fn sbx_push(&self, h: [u64; 2], fx: f32, fy: f32, fz: f32) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives and the pools as the ticks above use them; the
        // per-call contracts are the comments inside.
        unsafe {
            let fxy = u64::from(fx.to_bits()) | (u64::from(fy.to_bits()) << 32);
            // SAFETY: forwarded from this function's contract; the slots as
            // the native takes them (the super jump's shape).
            let _ = unsafe {
                self.native(
                    APPLY_FORCE_TO_ENTITY,
                    &[h[0], h[1], 1, fxy, u64::from(fz.to_bits()), 0, 0, 0, 0, 1, 1, 0, 1],
                )
            };
    
        }
    }

    /// The push away from a centre (Kerosene's pushAway): horizontal,
    /// weaker toward the edge of the radius, a share of it up.
    #[allow(unused_unsafe)]
    unsafe fn sbx_push_away(&self, h: [u64; 2], pos: [f32; 3], c: [f32; 3], radius: f32, dist: f32, strength: f32, up_share: f32) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives and the pools as the ticks above use them; the
        // per-call contracts are the comments inside.
        unsafe {
            let (mut dx, mut dy) = (pos[0] - c[0], pos[1] - c[1]);
            let l = (dx * dx + dy * dy).sqrt();
            if l < 0.05 {
                dx = 0.0;
                dy = 1.0;
            } else {
                dx /= l;
                dy /= l;
            }
            let k = strength * (1.0 - 0.5 * (dist / radius.max(0.1)).min(1.0));
            // SAFETY: as above.
            unsafe { self.sbx_push(h, dx * k, dy * k, k * up_share) };
    
        }
    }

    /// Where the camera faces on the ground (a unit vector), and its
    /// right. North when the rotation cannot be read.
    ///
    /// # Safety
    /// On a title thread, as the natives ask.
    unsafe fn camera_level(&self) -> ([f32; 2], [f32; 2]) {
        // SAFETY: forwarded from this function's contract.
        let yaw = unsafe { self.native(GET_GAMEPLAY_CAM_ROT, &[2]) }
            .ok()
            .map(|r| f32::from_bits(r[1] as u32))
            .filter(|y| y.is_finite())
            .unwrap_or(0.0);
        let (_, right) = flight_axes([0.0, 0.0, yaw]);
        ([-right[1], right[0]], [right[0], right[1]])
    }

    /// The camera's position and look direction (rotation order as the
    /// title renders it).
    unsafe fn sbx_cam(&self) -> Option<([f32; 3], [f32; 3])> {
        // SAFETY: forwarded from this function's contract; the vectors
        // come back in the result cells.
        let pos = unsafe { self.native(GET_GAMEPLAY_CAM_COORD, &[]) }.ok()?;
        let rot = unsafe { self.native(GET_GAMEPLAY_CAM_ROT, &[2]) }.ok()?;
        // The vectors pack two floats to a cell — x low, y high in the
        // first, z low in the second — the freecam's proven layout.
        let rotation = [rot[0] as u32, (rot[0] >> 32) as u32, rot[1] as u32].map(f32::from_bits);
        // Kerosene's exact conversion (their dirFrom), the units learned
        // at runtime — the aim of every sandbox toy depends on it.
        let dir = rot_to_dir(rotation);
        Some((
            [
                f32::from_bits(pos[0] as u32),
                f32::from_bits((pos[0] >> 32) as u32),
                f32::from_bits(pos[1] as u32),
            ],
            dir,
        ))
    }

    /// Kerosene's rotation-units lesson, learned live: the camera's own
    /// rotation tells degrees from radians when the direction it gives
    /// is compared against the real one to the player. Twelve votes
    /// with a four-to-one majority settle it; until then degrees are
    /// assumed (GTA's historic units), as Kerosene does.
    unsafe fn learn_rot_units(&self) {
        if ROT_UNITS.load(Ordering::Relaxed) != 0 {
            return;
        }
        let rendering = unsafe { self.native(IS_GAMEPLAY_CAM_RENDERING, &[]) }
            .is_ok_and(|r| r[0] != 0);
        if !rendering {
            return;
        }
        let (Some(cam), Some(rot), Some((me, tgt0))) = (
            unsafe { self.native(GET_GAMEPLAY_CAM_COORD, &[]) }.ok(),
            unsafe { self.native(GET_GAMEPLAY_CAM_ROT, &[2]) }.ok(),
            unsafe { self.sbx_me() },
        ) else {
            return;
        };
        let _ = me;
        let c = [
            f32::from_bits(cam[0] as u32),
            f32::from_bits((cam[0] >> 32) as u32),
            f32::from_bits(cam[1] as u32),
        ];
        let rotation = [rot[0] as u32, (rot[0] >> 32) as u32, rot[1] as u32].map(f32::from_bits);
        if !rotation.iter().all(|v| v.is_finite()) {
            return;
        }
        let tgt = [tgt0[0], tgt0[1], tgt0[2] + 0.4];
        let d = {
            let v = [tgt[0] - c[0], tgt[1] - c[1], tgt[2] - c[2]];
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if l < 1.0e-5 {
                return;
            }
            [v[0] / l, v[1] / l, v[2] / l]
        };
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let dd = dot(dir_from(rotation, true), d);
        let dr = dot(dir_from(rotation, false), d);
        if (dd - dr).abs() < 0.4 {
            return;
        }
        if dd > 0.8 && dd > dr {
            ROT_DEG_VOTES.fetch_add(1, Ordering::Relaxed);
        }
        if dr > 0.8 && dr > dd {
            ROT_RAD_VOTES.fetch_add(1, Ordering::Relaxed);
        }
        let deg = ROT_DEG_VOTES.load(Ordering::Relaxed);
        let rad = ROT_RAD_VOTES.load(Ordering::Relaxed);
        if deg >= 12 && deg > rad * 4 {
            ROT_UNITS.store(1, Ordering::Relaxed);
            log("sandbox: the camera's rotations are degrees");
        }
        if rad >= 12 && rad > deg * 4 {
            ROT_UNITS.store(2, Ordering::Relaxed);
            log("sandbox: the camera's rotations are radians");
        }
    }

    /// The line-of-sight probe (Kerosene's probe): where the line first
    /// hits and what it hit, the player ignored. The result reader is
    /// the unnamed native the notes found; its outputs go through
    /// pointers, the buffers on this frame's stack.
    unsafe fn sbx_probe(&self, from: [f32; 3], to: [f32; 3]) -> Option<([f32; 3], [u64; 2])> {
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }.ok()?;
        let (fx, fy, fz) = (from[0].to_bits(), from[1].to_bits(), from[2].to_bits());
        let (tx, ty, tz) = (to[0].to_bits(), to[1].to_bits(), to[2].to_bits());
        // SAFETY: as above; the probe's slots: from, to, flags -1
        // (everything), the entity to ignore, 7.
        let probe = unsafe {
            self.native(
                SHAPE_TEST_LOS,
                &[
                    u64::from(fx) | (u64::from(fy) << 32),
                    u64::from(fz),
                    u64::from(tx) | (u64::from(ty) << 32),
                    u64::from(tz),
                    u64::MAX,
                    me[0],
                    me[1],
                    7,
                ],
            )
        }
        .ok()?;
        let h = probe[0] as u32;
        if h == 0 {
            return None;
        }
        // Four cells each, generously: the writes' exact cell count is
        // not proven, and a short buffer would be stack corruption.
        let mut hit = Out([0u64; 4]);
        let mut end = Out([0u64; 4]);
        let mut normal = Out([0u64; 4]);
        let mut ent = Out([0u64; 4]);
        // SAFETY: the four buffers live until the synchronous call
        // returns; the native writes them through the passed pointers.
        let st = unsafe {
            self.native(
                SHAPE_TEST_RESULT,
                &[
                    u64::from(h),
                    hit.as_mut_ptr() as u64,
                    end.as_mut_ptr() as u64,
                    normal.as_mut_ptr() as u64,
                    ent.as_mut_ptr() as u64,
                    0,
                ],
            )
        }
        .ok()?;
        if st[0] as u32 != 2 || hit[0] & 0xFF == 0 {
            return None;
        }
        Some((
            [
                f32::from_bits(end[0] as u32),
                f32::from_bits((end[0] >> 32) as u32),
                f32::from_bits(end[1] as u32),
            ],
            [ent[0], ent[1]],
        ))
    }

    /// Where the camera's line hits, and what it hit (Kerosene's
    /// cameraHit).
    unsafe fn sbx_camera_hit(&self, range: f32) -> Option<([f32; 3], [u64; 2])> {
        let (pos, dir) = unsafe { self.sbx_cam() }?;
        let to = [
            pos[0] + dir[0] * range,
            pos[1] + dir[1] * range,
            pos[2] + dir[2] * range,
        ];
        // SAFETY: as above.
        unsafe { self.sbx_probe(pos, to) }
    }

    /// The sandbox's per-frame dispatcher: every toy on its own pace,
    /// none of them every frame.
    #[allow(unused_unsafe)]
    unsafe fn sandbox_tick(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives and the pools as the ticks above use them; the
        // per-call contracts are the comments inside.
        unsafe {
            // The rotation-units lesson first: every aim below depends
            // on it, and it settles within the first seconds of play.
            unsafe { self.learn_rot_units() };
            // ---- one-shots ----
            if SBX_SHOCKWAVE_ARMED.swap(false, Ordering::Relaxed) {
                if let Some((h, at)) = self.sbx_me() {
                    let _ = h;
                    for (e, pos, dist) in unsafe { self.sbx_scan(at, 15.0, true, true) } {
                        // SAFETY: as above.
                        unsafe { self.sbx_push_away(e, pos, at, 15.0, dist, 40.0, 0.35) };
                    }
                    log("sandbox: shockwave");
                }
            }
            if SBX_DASH_ARMED.swap(false, Ordering::Relaxed) {
                unsafe { self.sbx_dash() };
            }
            if SBX_EJECT_ARMED.swap(false, Ordering::Relaxed) {
                unsafe { self.sbx_eject() };
            }
            // ---- Force Field: the same push as the shockwave, gentler,
            // every sixth frame ----
            if SBX_FIELD.load(Ordering::Relaxed) && frame.is_multiple_of(6) {
                if let Some((_, at)) = self.sbx_me() {
                    for (e, pos, dist) in unsafe { self.sbx_scan(at, 6.0, true, true) } {
                        // SAFETY: as above.
                        unsafe { self.sbx_push_away(e, pos, at, 6.0, dist, 12.0, 0.15) };
                    }
                }
            }
            // ---- Earthquake: while it lasts, a jolt twice a second and a
            // hop for the vehicles around ----
            if SBX_QUAKE_ARMED.swap(false, Ordering::Relaxed) {
                SBX_QUAKE_UNTIL.store(frame + 600, Ordering::Relaxed);
            }
            let quake_until = SBX_QUAKE_UNTIL.load(Ordering::Relaxed);
            if quake_until != 0 {
                if frame >= quake_until {
                    SBX_QUAKE_UNTIL.store(0, Ordering::Relaxed);
                } else {
                    if frame.is_multiple_of(30) {
                        // SAFETY: as above; joaat("JOLT_SHAKE"), the only
                        // shake name that moves the camera (the notes).
                        let _ = unsafe {
                            self.native(SHAKE_GAMEPLAY_CAM, &[u64::from(joaat("JOLT_SHAKE")), 2.0f32.to_bits() as u64])
                        };
                    }
                    if frame.is_multiple_of(12) {
                        if let Some((_, at)) = self.sbx_me() {
                            for (e, _, _) in unsafe { self.sbx_scan(at, 40.0, true, true) } {
                                let (rx, rz) = sbx_random01(frame, e[0]);
                                let (ry, _) = sbx_random01(frame, e[0] ^ 0x9E37);
                                // SAFETY: as above.
                                unsafe {
                                    self.sbx_push(e, (rx - 0.5) * 4.0, (ry - 0.5) * 4.0, 3.0 + rz * 3.0)
                                };
                            }
                        }
                    }
                }
            }
            // ---- Gravity Inverter / Low-Gravity Cars ----
            unsafe { self.sbx_gravity_tick(frame) };
            // ---- Meteor Shower ----
            if SBX_METEOR.load(Ordering::Relaxed) && frame.is_multiple_of(40) {
                if let Some((_, at)) = self.sbx_me() {
                    let (r1, r2) = sbx_random01(frame, 0x5EED);
                    let ang = r1 * std::f32::consts::TAU;
                    let dist = 12.0 + r2 * 48.0;
                    let (x, y) = (at[0] + ang.cos() * dist, at[1] + ang.sin() * dist);
                    let z = at[2];
                    // SAFETY: as above; a small explosion type, damage on,
                    // the sound audible.
                    let _ = unsafe {
                        self.native(
                            ADD_EXPLOSION,
                            &[
                                u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32),
                                u64::from(z.to_bits()),
                                2,
                                1.0f32.to_bits() as u64,
                                1,
                                1,
                                1.0f32.to_bits() as u64,
                            ],
                        )
                    };
                }
            }
            // ---- Chain Explosions: a wrecked vehicle sets off its
            // neighbours, once each ----
            if SBX_CHAIN.load(Ordering::Relaxed) && frame.is_multiple_of(30) {
                unsafe { self.sbx_chain_tick() };
            }
            // ---- the guns ----
            if SBX_GUN.load(Ordering::Relaxed) != 0 {
                unsafe { self.sbx_gun_tick(frame) };
            }
            // ---- Money Gun: the queued drops become cash, one spawn
            // a frame at most — the create machine is the bottleneck,
            // not the trigger ----
            {
                let front = {
                    let q = MONEY_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                    q.front().copied()
                };
                if let Some(at) = front {
                    let active = OBJ_SPAWN_JOBS.lock().unwrap_or_else(|e| e.into_inner()).len();
                    if active < 4 {
                        MONEY_QUEUE
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .pop_front();
                        // The kind rotates through the four props so a
                        // burst of shots drops a mix.
                        let key = MONEY_KEYS[(frame as usize / 7) % MONEY_KEYS.len()];
                        self.post_object_spawn(key, [at[0], at[1], at[2] + 0.4], frame, 1);
                    }
                }
            }
            // ---- Ground Slam ----
            unsafe { self.sbx_slam_tick(frame) };
            // ---- Car Rain / Ped Rain: a drop when the rate allows and
            // the machine has room — the create itself is the bottleneck,
            // never the trigger (Kerosene's own shape) ----
            unsafe { self.sbx_rain_tick(frame) };
            // ---- Zombie Mode ----
            if SBX_ZOMBIE.load(Ordering::Relaxed) || ZOMBIE_CLEAR.load(Ordering::Relaxed) {
                unsafe { self.sbx_zombie_tick(frame) };
            }
            // ---- the falling wake: drops sent down until they fall
            // two metres, five seconds at most ----
            {
                let mut falling = RAIN_FALLING.lock().unwrap_or_else(|e| e.into_inner());
                let mut keep = Vec::with_capacity(falling.len());
                for &(e, z0, until) in falling.iter() {
                    if frame > until {
                        continue;
                    }
                    let ok = unsafe { self.native(GET_ENTITY_COORDS, &[e[0], e[1], 0]) };
                    let z = ok.map(|h| f32::from_bits(h[1] as u32)).unwrap_or(z0 - 3.0);
                    if z < z0 - 2.0 {
                        continue;
                    }
                    // SAFETY: as above; woken and sent down — one made
                    // in the air can otherwise hang where it was made.
                    let _ = unsafe { self.native(FREEZE_ENTITY_POSITION, &[e[0], e[1], 0]) };
                    let _ = unsafe { self.native(SET_ENTITY_DYNAMIC, &[e[0], e[1], 1]) };
                    let vel_xy = u64::from(0.0f32.to_bits()) | (u64::from(0.0f32.to_bits()) << 32);
                    let _ = unsafe {
                        self.native(SET_ENTITY_VELOCITY, &[e[0], e[1], vel_xy, u64::from((-12.0f32).to_bits())])
                    };
                    keep.push((e, z0, until));
                }
                *falling = keep;
            }
            // ---- the vehicle gun's boosts: the velocity held for a
            // third of a second, every frame — a create just made is
            // not in the physics world yet ----
            {
                let mut boosts = GUN_BOOSTS.lock().unwrap_or_else(|e| e.into_inner());
                let mut keep = Vec::with_capacity(boosts.len());
                for &(v, vel, until) in boosts.iter() {
                    if frame > until {
                        continue;
                    }
                    let vxy = u64::from(vel[0].to_bits()) | (u64::from(vel[1].to_bits()) << 32);
                    let _ = unsafe { self.native(FREEZE_ENTITY_POSITION, &[v[0], v[1], 0]) };
                    let _ = unsafe {
                        self.native(SET_ENTITY_VELOCITY, &[v[0], v[1], vxy, u64::from(vel[2].to_bits())])
                    };
                    keep.push((v, vel, until));
                }
                *boosts = keep;
                // The fired are kept to twenty, the oldest removed.
                let mut fired = GUN_FIRED.lock().unwrap_or_else(|e| e.into_inner());
                while fired.len() > 20 {
                    let old = fired.remove(0);
                    unsafe { self.spooner_delete(old) };
                }
            }
            // ---- the rains' keep cap: thirty each, the oldest removed ----
            for made in [&RAIN_CAR_MADE, &RAIN_PED_MADE] {
                let mut list = made.lock().unwrap_or_else(|e| e.into_inner());
                while list.len() > 30 {
                    let old = list.remove(0);
                    unsafe { self.spooner_delete(old) };
                }
            }
            // ---- Fire Trail / Ignition Touch ----
            {
                // The trail's bookkeeping runs whether or not it is on:
                // the fires outlive the toggle and must be put out.
                let on = SBX_FIRETRAIL.load(Ordering::Relaxed);
                let mut fires = FIRE_TRAIL.lock().unwrap_or_else(|e| e.into_inner());
                // Eight seconds each (thirty frames a second here).
                let mut expired = Vec::new();
                fires.retain(|&(pos, born)| {
                    if frame.wrapping_sub(born) > 240 || !on {
                        expired.push(pos);
                        false
                    } else {
                        true
                    }
                });
                for pos in expired {
                    let xy = u64::from(pos[0].to_bits()) | (u64::from(pos[1].to_bits()) << 32);
                    let _ = unsafe {
                        self.native(STOP_FIRE_IN_RANGE, &[xy, u64::from(pos[2].to_bits()), u64::from(1.0f32.to_bits())])
                    };
                }
                if on && frame.is_multiple_of(8) {
                    if let Some((h, at)) = self.sbx_me() {
                        let _ = h;
                        // SAFETY: as above; a script fire behind, one child,
                        // not a gas fire.
                        // Kerosene's exact call (their fire trail): the
                        // position, the incendiary rounds' strength, the
                        // unused cell, the scale, not a gas fire — six
                        // cells, the native's own arity; the old four
                        // shifted every argument after the position.
                        let made = unsafe {
                            self.native(
                                START_SCRIPT_FIRE,
                                &[
                                    u64::from(at[0].to_bits()) | (u64::from(at[1].to_bits()) << 32),
                                    u64::from(at[2].to_bits()),
                                    u64::from(25.0f32.to_bits()),
                                    0,
                                    u64::from(1.0f32.to_bits()),
                                    0,
                                ],
                            )
                        };
                        if made.is_ok() && valid_pos(at) {
                            fires.push((at, frame));
                            while fires.len() > 30 {
                                let (pos, _) = fires.remove(0);
                                let xy = u64::from(pos[0].to_bits()) | (u64::from(pos[1].to_bits()) << 32);
                                let _ = unsafe {
                                    self.native(STOP_FIRE_IN_RANGE, &[xy, u64::from(pos[2].to_bits()), u64::from(1.0f32.to_bits())])
                                };
                            }
                        }
                    }
                }
            }
            if SBX_IGNITION.load(Ordering::Relaxed) && frame.is_multiple_of(10) {
                if let Some((_, at)) = self.sbx_me() {
                    for (e, pos, _) in unsafe { self.sbx_scan(at, 2.5, true, false) } {
                        let _ = pos;
                        // SAFETY: as above.
                        let lit = unsafe { self.native(IS_ENTITY_ON_FIRE, &[e[0], e[1]]) }
                            .is_ok_and(|r| r[0] != 0);
                        if !lit {
                            // Five cells — entity, scale, the two
                            // flags the native reads past them.
                            let _ = unsafe { self.native(START_ENTITY_FIRE, &[e[0], e[1], u64::from(1.0f32.to_bits()), 0, 0]) };
                        }
                    }
                }
            }
            // ---- Tornado / Black Hole ----
            if SBX_TORNADO.load(Ordering::Relaxed) {
                unsafe { self.sbx_tornado_tick(frame) };
            }
            if SBX_HOLE.load(Ordering::Relaxed) {
                unsafe { self.sbx_hole_tick(frame) };
            }
            // ---- Telekinesis ----
            if SBX_TK_ARMED.load(Ordering::Relaxed) != 0 {
                unsafe { self.sbx_tk_tick(frame) };
            }
    
        }
    }

    /// The catalog, walked once and kept: the fits' def lookups and
    /// the paint probing both read it.
    #[allow(unused_unsafe)]
    unsafe fn vshop_catalog(&self) -> Vec<crate::game::vehmods::CatalogItem> {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives and the pools as the ticks above use them; the
        // per-call contracts are the comments inside.
        unsafe {
            {
                let cached = VSHOP_CATALOG.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(c) = cached.as_ref() {
                    return c.clone();
                }
            }
            let cat = crate::game::vehmods::catalog(self.base);
            if !cat.is_empty() {
                *VSHOP_CATALOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(cat.clone());
            }
            cat
    
        }
    }

    /// The spooner's object creation, posted to the script thread
    /// whose program owns the object task type — the ped machine's
    /// exact shape, Kyuhl's cells over it: the key, the position
    /// packed as the vectors are, the one flag, the token.
    /// The vehicle rain's create — the object machine's shape exactly,
    /// the vehicle task's own cells (vicehook's block, as Kerosene's
    /// vspawn writes them): model, three zeros with -1 in the fourth's
    /// high half, the position across two cells, the heading, the
    /// 0x10100 flags, -1.0 high in the eleventh, the token last.
    fn post_vehicle_spawn(&self, key: u64, pos: [f32; 3], heading: f32, frame: u64, kind: u8, aim: [f32; 3], speed: f32) {
        if !valid_pos(pos) || !heading.is_finite() || !speed.is_finite() {
            log("create: a vehicle spawn was dropped — position, heading or speed not finite");
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        scriptthread::post(Want::OwnsType(VEHICLE_TASK), move |ctx| {
            let result = (|| {
                let block = ctx
                    .script_block()
                    .ok_or("no script block in the owning thread".to_string())?;
                let prog =
                    script_program(block).ok_or("the script program did not answer".to_string())?;
                let token = task_token(prog, VEHICLE_TASK)
                    .ok_or("no vehicle task type in this script program".to_string())?;
                let xy = u64::from(pos[0].to_bits()) | (u64::from(pos[1].to_bits()) << 32);
                let cells = [
                    key,
                    0,
                    0,
                    0xFFFF_FFFF_0000_0000,
                    xy,
                    u64::from(pos[2].to_bits()),
                    u64::from(heading.to_bits()),
                    0x10100,
                    0,
                    0,
                    0xBF80_0000_0000_0000,
                    0,
                    0,
                    u64::from(token),
                ];
                let ret = ctx
                    .native(CREATE_VEHICLE, &cells)
                    .ok_or("the vehicle create is not bound here".to_string())?;
                let task = ret[0] as usize;
                if task == 0 || mem::read_u64(task).is_none() {
                    return Err("the vehicle create gave no task".to_string());
                }
                let mut holder = [0u64; 4];
                // SAFETY: the title's own pin at its fixed place, the
                // same use as the other creations; the holder outlives it.
                // The title's own pin inside the vehguard — a task the
                // title reaped between the create and here is a failed
                // answer, never a crash (Kerosene's SEH contract).
                let _ = unsafe {
                    super::vehguard::guarded4(
                        ctx.base() + TASK_PIN_RVA as usize,
                        holder.as_mut_ptr() as usize as u64,
                        task as u64,
                        0,
                        0,
                    )
                };
                if holder[0] as u32 == 0 {
                    return Err("could not hold the vehicle task".to_string());
                }
                let thread = ctx
                    .native(GET_ID_OF_THIS_THREAD, &[])
                    .map(|r| r[0] as u32)
                    .unwrap_or(0);
                Ok((holder, thread))
            })();
            let _ = tx.send(result);
        });
        VEH_SPAWN_JOBS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(VehSpawnJob {
                state: SpawnState::Submitting(rx),
                frame0: frame,
                kind,
                aim,
                speed,
                key,
            });
    }

    /// The vehicle machine's poll — the object one's shape; a finished
    /// drop is made visible and a mission entity, joins the rain's
    /// kept list and the falling wake.
    ///
    /// # Safety
    /// On the title's thread, from the frame's update.
    unsafe fn veh_spawn_poll(&self, frame: u64) {
        use std::sync::mpsc::TryRecvError;
        let mut jobs = VEH_SPAWN_JOBS.lock().unwrap_or_else(|e| e.into_inner());
        if jobs.is_empty() {
            return;
        }
        let mut keep = Vec::new();
        for job in std::mem::take(&mut *jobs) {
            let VehSpawnJob {
                state,
                frame0,
                kind,
                aim,
                speed,
                key,
            } = job;
            if frame.wrapping_sub(frame0) > 300 {
                log("rain: a vehicle spawn timed out (300 frames)");
                mark_vehicle_model_broken(key);
                continue;
            }
            match state {
                SpawnState::Submitting(rx) => match rx.try_recv() {
                    Ok(Ok((holder, thread))) => {
                        keep.push(VehSpawnJob {
                            state: SpawnState::Polling {
                                holder,
                                thread,
                                waiting: None,
                            },
                            frame0,
                            kind,
                            aim,
                            speed,
                            key,
                        });
                    }
                    Ok(Err(e)) => log(&format!("rain: {e}")),
                    Err(TryRecvError::Empty) => {
                        keep.push(VehSpawnJob {
                            state: SpawnState::Submitting(rx),
                            frame0,
                            kind,
                            aim,
                            speed,
                            key,
                        });
                    }
                    Err(TryRecvError::Disconnected) => log("rain: a vehicle submit never answered"),
                },
                SpawnState::Polling {
                    holder,
                    thread,
                    waiting,
                } => {
                    let mut waiting = waiting;
                    let mut landed = None;
                    let mut lost = false;
                    if let Some(rx) = &waiting {
                        match rx.try_recv() {
                            Ok(PollAnswer::Done(err, veh)) => landed = Some((err, veh)),
                            Ok(PollAnswer::NotYet) => waiting = None,
                            Err(TryRecvError::Empty) => {}
                            Err(TryRecvError::Disconnected) => {
                                waiting = None;
                                lost = true;
                            }
                        }
                    }
                    if let Some((err, veh)) = landed {
                        if err != 0 || veh[0] == 0 {
                            log(&format!("rain: the title refused the vehicle (error {err:#x})"));
                        } else {
                            // SAFETY: forwarded from this method's contract;
                            // the spooner's own post-create pair.
                            let _ = unsafe { self.native(SET_ENTITY_VISIBLE, &[veh[0], veh[1], 1]) };
                            let _ = unsafe {
                                self.native(SET_ENTITY_AS_MISSION_ENTITY, &[veh[0], veh[1], 1, 1])
                            };
                            if kind == 1 {
                                // The vehicle gun's: turned the way the
                                // shot looked and thrown along it — the
                                // velocity held a third of a second in
                                // the boost list: a create just made is
                                // not in the physics world yet and one
                                // set is sometimes lost (their lesson).
                                // The rotations are radians on this
                                // build (the spooner's notes) — the
                                // nose the way the shot looked.
                                let flat = (aim[0] * aim[0] + aim[1] * aim[1]).sqrt().max(0.001);
                                let pitch = aim[2].atan2(flat);
                                let yaw = (-aim[0]).atan2(aim[1]);
                                let rxy = u64::from((-pitch).to_bits()) | (u64::from(0.0f32.to_bits()) << 32);
                                let _ = unsafe {
                                    self.native(
                                        SET_ENTITY_ROTATION,
                                        &[veh[0], veh[1], rxy, u64::from(yaw.to_bits()), 2, 1],
                                    )
                                };
                                GUN_BOOSTS
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .push((veh, [aim[0] * speed, aim[1] * speed, aim[2] * speed], frame + 18));
                                GUN_FIRED
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .push(veh);
                                log("sandbox: a vehicle is fired");
                            } else {
                                RAIN_CAR_MADE
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .push(veh);
                                if let Ok(here) = unsafe { self.native(GET_ENTITY_COORDS, &[veh[0], veh[1], 0]) } {
                                    let z = f32::from_bits(here[1] as u32);
                                    RAIN_FALLING
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .push((veh, z, frame + 300));
                                }
                                log("rain: a vehicle is falling");
                            }
                        }
                        continue;
                    }
                    if lost {
                        continue;
                    }
                    if waiting.is_none() {
                        let (tx, rx) = std::sync::mpsc::channel();
                        let want = if thread != 0 {
                            Want::Thread(thread)
                        } else {
                            Want::Any
                        };
                        scriptthread::post(want, move |ctx| {
                            let answer = (|| {
                                let block = ctx.script_block()?;
                                let at = resolve_task(block, holder[0] as u32)?;
                                let q = mem::read_vec(at, 0x40)?;
                                if q[0x12] != 5 {
                                    return Some(PollAnswer::NotYet);
                                }
                                let mut h = holder;
                                // SAFETY: the title's own unpin, released
                                // only once the task is done.
                                let _ = unsafe {
                                    super::vehguard::guarded4(
                                        ctx.base() + TASK_UNPIN_RVA as usize,
                                        h.as_mut_ptr() as usize as u64,
                                        0,
                                        0,
                                        0,
                                    )
                                };
                                let err =
                                    u64::from_le_bytes(q[0x20..0x28].try_into().unwrap_or([0; 8]));
                                let o = [
                                    u64::from_le_bytes(q[0x28..0x30].try_into().unwrap_or([0; 8])),
                                    u64::from_le_bytes(q[0x30..0x38].try_into().unwrap_or([0; 8])),
                                ];
                                Some(PollAnswer::Done(err, o))
                            })()
                            .unwrap_or(PollAnswer::NotYet);
                            let _ = tx.send(answer);
                        });
                        waiting = Some(rx);
                    }
                    keep.push(VehSpawnJob {
                        state: SpawnState::Polling {
                            holder,
                            thread,
                            waiting,
                        },
                        frame0,
                        kind,
                        aim,
                        speed,
                        key,
                    });
                }
            }
        }
        *jobs = keep;
    }

    fn post_object_spawn(&self, key: u64, pos: [f32; 3], frame: u64, kind: u8) {
        let spec =
            ObjSpec { key, pos, rot: [0.0; 3], frozen: false, collision: true, record: false };
        self.post_object_spawn_spec(spec, frame, kind);
    }

    fn post_object_spawn_spec(&self, spec: ObjSpec, frame: u64, kind: u8) {
        let ObjSpec { key, pos, .. } = spec;
        if !valid_pos(pos) {
            log(&format!(
                "create: an object spawn was dropped — the position is not finite or out of the world ({:.1}, {:.1}, {:.1})",
                pos[0], pos[1], pos[2]
            ));
            return;
        }
        log(&format!(
            "spooner: spawn {key:x} asked at ({:.1}, {:.1}, {:.1})",
            pos[0], pos[1], pos[2]
        ));
        let (tx, rx) = std::sync::mpsc::channel();
        scriptthread::post(Want::OwnsType(OBJECT_TASK), move |ctx| {
            let result = (|| {
                let block = ctx
                    .script_block()
                    .ok_or("no script block in the owning thread".to_string())?;
                let prog =
                    script_program(block).ok_or("the script program did not answer".to_string())?;
                let token = task_token(prog, OBJECT_TASK)
                    .ok_or("no object task type in this script program".to_string())?;
                let xy = u64::from(pos[0].to_bits()) | (u64::from(pos[1].to_bits()) << 32);
                // Kyuhl's exact cells: the key, the position across
                // two cells, a zero, the one flag, zeros, the token.
                let cells = [
                    key,
                    xy,
                    u64::from(pos[2].to_bits()),
                    0,
                    1,
                    0,
                    0,
                    0,
                    0,
                    0,
                    u64::from(token),
                ];
                log("spooner: calling the object create");
                let ret = ctx
                    .native(CREATE_OBJECT, &cells)
                    .ok_or("the object create is not bound here".to_string())?;
                log("spooner: the create returned, holding its task");
                let task = ret[0] as usize;
                if task == 0 || mem::read_u64(task).is_none() {
                    return Err("the object create gave no task".to_string());
                }
                let mut holder = [0u64; 4];
                // SAFETY: the title's own pin at its fixed place, the
                // same use as the ped spawns; the holder outlives it.
                // The title's own pin inside the vehguard — a task the
                // title reaped between the create and here is a failed
                // answer, never a crash (Kerosene's SEH contract).
                let _ = unsafe {
                    super::vehguard::guarded4(
                        ctx.base() + TASK_PIN_RVA as usize,
                        holder.as_mut_ptr() as usize as u64,
                        task as u64,
                        0,
                        0,
                    )
                };
                if holder[0] as u32 == 0 {
                    return Err("could not hold the object task".to_string());
                }
                log("spooner: task held, waiting for the object");
                let thread = ctx
                    .native(GET_ID_OF_THIS_THREAD, &[])
                    .map(|r| r[0] as u32)
                    .unwrap_or(0);
                Ok((holder, thread))
            })();
            let _ = tx.send(result);
        });
        OBJ_SPAWN_JOBS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(ObjSpawnJob {
                state: SpawnState::Submitting(rx),
                frame0: frame,
                spec,
                kind,
            });
    }

    /// The object machine's poll — the ped one's shape: the task is
    /// watched inside the script threads until it reports done, then
    /// the object is shown, made a mission entity so it stays, and
    /// joins the spooner's list.
    ///
    /// # Safety
    /// On the title's thread, from the frame's update.
    unsafe fn obj_spawn_poll(&self, frame: u64) {
        use std::sync::mpsc::TryRecvError;
        let mut jobs = OBJ_SPAWN_JOBS.lock().unwrap_or_else(|e| e.into_inner());
        if jobs.is_empty() {
            return;
        }
        let mut keep = Vec::new();
        for job in std::mem::take(&mut *jobs) {
            let ObjSpawnJob { state, frame0, spec, kind } = job;
            if frame.wrapping_sub(frame0) > 300 {
                log("spooner: an object spawn timed out (300 frames)");
                crate::spooner::status("Spawn timed out.");
                continue;
            }
            match state {
                SpawnState::Submitting(rx) => match rx.try_recv() {
                    Ok(Ok((holder, thread))) => {
                        keep.push(ObjSpawnJob {
                            spec,
                            state: SpawnState::Polling {
                                holder,
                                thread,
                                waiting: None,
                            },
                            frame0,
                            kind,
                        });
                    }
                    Ok(Err(e)) => {
                        log(&format!("spooner: {e}"));
                        crate::spooner::note(format!("{}: {e}", crate::lang::tr("Spawn failed")));
                    }
                    Err(TryRecvError::Empty) => {
                        keep.push(ObjSpawnJob {
                            spec,
                            state: SpawnState::Submitting(rx),
                            frame0,
                            kind,
                        });
                    }
                    Err(TryRecvError::Disconnected) => {
                        log("spooner: a submit never answered");
                    }
                },
                SpawnState::Polling {
                    holder,
                    thread,
                    waiting,
                } => {
                    let mut waiting = waiting;
                    let mut landed = None;
                    let mut lost = false;
                    if let Some(rx) = &waiting {
                        match rx.try_recv() {
                            Ok(PollAnswer::Done(err, obj)) => landed = Some((err, obj)),
                            Ok(PollAnswer::NotYet) => waiting = None,
                            Err(TryRecvError::Empty) => {}
                            Err(TryRecvError::Disconnected) => {
                                waiting = None;
                                lost = true;
                            }
                        }
                    }
                    if let Some((err, obj)) = landed {
                        if err != 0 || obj[0] == 0 {
                            log(&format!("spooner: the title refused the object (error {err:#x})"));
                            crate::spooner::status("The game refused this object.");
                        } else {
                            // The async create leaves it hidden until a
                            // script shows it; made a mission entity it
                            // does not despawn — Kerosene's exact two.
                            // SAFETY: forwarded from this method's contract.
                            let _ = unsafe { self.native(SET_ENTITY_VISIBLE, &[obj[0], obj[1], 1]) };
                            // SAFETY: as above.
                            let _ = unsafe {
                                self.native(SET_ENTITY_AS_MISSION_ENTITY, &[obj[0], obj[1], 1, 1])
                            };
                            if kind == 1 {
                                // The money gun's cash: kept to thirty,
                                // the oldest deleted past it.
                                let mut cash = MONEY_CASH.lock().unwrap_or_else(|e| e.into_inner());
                                cash.push(obj);
                                while cash.len() > 30 {
                                    let old = cash.remove(0);
                                    // SAFETY: the poll runs on the script
                                    // thread, the delete's own contract.
                                    unsafe { self.spooner_delete(old) };
                                }
                            } else {
                                // SAFETY: as above.
                                unsafe { self.editor_landed(obj, spec) };
                            }
                            log("spooner: the object is in the world");
                        }
                        continue;
                    }
                    if lost {
                        log("spooner: a poll never answered");
                        continue;
                    }
                    if waiting.is_none() {
                        let (tx, rx) = std::sync::mpsc::channel();
                        let want = if thread != 0 {
                            Want::Thread(thread)
                        } else {
                            Want::Any
                        };
                        scriptthread::post(want, move |ctx| {
                            let answer = (|| {
                                let block = ctx.script_block()?;
                                let at = resolve_task(block, holder[0] as u32)?;
                                let q = mem::read_vec(at, 0x40)?;
                                if q[0x12] != 5 {
                                    return Some(PollAnswer::NotYet);
                                }
                                let mut h = holder;
                                // SAFETY: the title's own unpin, released
                                // only once the task is done.
                                let _ = unsafe {
                                    super::vehguard::guarded4(
                                        ctx.base() + TASK_UNPIN_RVA as usize,
                                        h.as_mut_ptr() as usize as u64,
                                        0,
                                        0,
                                        0,
                                    )
                                };
                                let err =
                                    u64::from_le_bytes(q[0x20..0x28].try_into().unwrap_or([0; 8]));
                                let o = [
                                    u64::from_le_bytes(q[0x28..0x30].try_into().unwrap_or([0; 8])),
                                    u64::from_le_bytes(q[0x30..0x38].try_into().unwrap_or([0; 8])),
                                ];
                                Some(PollAnswer::Done(err, o))
                            })()
                            .unwrap_or(PollAnswer::NotYet);
                            let _ = tx.send(answer);
                        });
                        waiting = Some(rx);
                    }
                    keep.push(ObjSpawnJob {
                        spec,
                        state: SpawnState::Polling {
                            holder,
                            thread,
                            waiting,
                        },
                        frame0,
                        kind,
                    });
                }
            }
        }
        *jobs = keep;
    }

    /// A new object of the editor's: set as asked and listed.
    unsafe fn editor_landed(&self, obj: [u64; 2], spec: ObjSpec) {
        // SAFETY: forwarded from the poll's contract.
        unsafe {
            if spec.rot != [0.0; 3] {
                self.spooner_set_rot(obj, spec.rot);
            }
            if !spec.collision {
                let _ = self.native(SET_ENTITY_COLLISION, &[obj[0], obj[1], 0, 0, 0]);
            }
            if spec.frozen {
                let _ = self.native(FREEZE_ENTITY_POSITION, &[obj[0], obj[1], 1]);
            }
        }
        SPOONED_OBJECTS.lock().unwrap_or_else(|e| e.into_inner()).push(Placed {
            obj,
            frozen: spec.frozen,
            collision: spec.collision,
            key: spec.key,
            rot: spec.rot,
        });
        if spec.record {
            *SELECTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(obj);
            push_undo(Undo::Placed(obj));
            crate::spooner::remember(spec.key);
            crate::spooner::status("Object placed.");
        }
    }

    /// The spooner, game-thread side: the creates are polled, the
    /// menu's requests done inside the pump.
    ///
    /// # Safety
    /// On the title's thread, from the frame's update.
    #[allow(unused_unsafe)]
    unsafe fn spooner_tick(&self, frame: u64) {
        // SAFETY: the vehicle creates' own poll, on the title's thread.
        unsafe { self.veh_spawn_poll(frame) };
        // Everything of the spooner runs inside a script thread: the
        // camera's ray and the creates crash the title elsewhere.
        static QUEUED_AT: AtomicU64 = AtomicU64::new(0);
        let pending = crate::spooner::editor_on()
            || EDITOR_ENGAGED.load(Ordering::Relaxed)
            || !OBJ_SPAWN_JOBS.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
            || !LOAD_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
            || (frame.is_multiple_of(120)
                && !SPOONED_OBJECTS.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
        if !pending || !scriptthread::open() {
            return;
        }
        let since = QUEUED_AT.load(Ordering::Relaxed);
        // A job no thread took within ten seconds was dropped: ask again.
        if since != 0 && frame.wrapping_sub(since) < 900 {
            return;
        }
        QUEUED_AT.store(frame.max(1), Ordering::Relaxed);
        scriptthread::post(Want::Script, move |_| {
            QUEUED_AT.store(0, Ordering::Relaxed);
            if let Some(game) = GAME.get() {
                // SAFETY: inside a script thread, the natives' own place.
                unsafe { game.spooner_job(frame) };
            }
        });
    }

    /// The spooner's work, inside a script thread.
    ///
    /// # Safety
    /// From a job posted to a script thread.
    #[allow(unused_unsafe)]
    unsafe fn spooner_job(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives as the spawns use them; the per-call contracts
        // are the comments inside.
        unsafe {
            self.obj_spawn_poll(frame);
            self.editor_tick(frame);
            self.load_tick(frame);
            // What the world dropped on its own leaves the list, a few
            // times a second.
            if frame.is_multiple_of(120) {
                let mut list = SPOONED_OBJECTS.lock().unwrap_or_else(|e| e.into_inner());
                let before = list.len();
                list.retain(|p| {
                    let o = p.obj;
                    self.native(DOES_ENTITY_EXIST, &[o[0], o[1]])
                        .map(|r| r[0] != 0)
                        .unwrap_or(false)
                });
                if list.len() != before {
                    log("spooner: the world removed some placed objects");
                }
            }
        }
    }

        /// An object's place in the world.
    unsafe fn spooner_pos(&self, obj: [u64; 2]) -> Option<[f32; 3]> {
        // SAFETY: forwarded from the tick's contract.
        let p = unsafe { self.native(GET_ENTITY_COORDS, &[obj[0], obj[1], 0]) }.ok()?;
        let at = [p[0] as u32, (p[0] >> 32) as u32, p[1] as u32].map(f32::from_bits);
        at.iter().all(|c| c.is_finite() && c.abs() < 1.0e7).then_some(at)
    }

    unsafe fn spooner_move_to(&self, obj: [u64; 2], at: [f32; 3]) {
        if !valid_pos(at) {
            return;
        }
        let xy = u64::from(at[0].to_bits()) | (u64::from(at[1].to_bits()) << 32);
        // SAFETY: forwarded from the tick's contract.
        let _ = unsafe {
            self.native(
                SET_ENTITY_COORDS,
                &[obj[0], obj[1], xy, u64::from(at[2].to_bits()), 0, 0, 0, 1],
            )
        };
    }

    /// Where the crosshair points: the first thing the ray meets, else
    /// ten metres out.
    unsafe fn editor_aim(&self) -> Option<[f32; 3]> {
        // SAFETY: forwarded from the tick's contract.
        unsafe {
            if let Some((hit, _)) = self.sbx_camera_hit(60.0) {
                return Some(hit);
            }
            let (cam, dir) = self.sbx_cam()?;
            Some([cam[0] + dir[0] * 10.0, cam[1] + dir[1] * 10.0, cam[2] + dir[2] * 10.0])
        }
    }

    /// Lets the held object go: solid again, frozen as it was.
    unsafe fn editor_drop(&self) {
        let Some((obj, _)) = GRABBED.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        let (frozen, collision) = SPOONED_OBJECTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|p| p.obj == obj)
            .map_or((false, true), |p| (p.frozen, p.collision));
        // SAFETY: forwarded from the tick's contract.
        unsafe {
            let on = u64::from(collision);
            let _ = self.native(SET_ENTITY_COLLISION, &[obj[0], obj[1], on, on, 0]);
            let _ = self.native(FREEZE_ENTITY_POSITION, &[obj[0], obj[1], u64::from(frozen)]);
        }
    }

    /// Changes the record of `obj`.
    fn editor_edit(obj: [u64; 2], f: impl FnOnce(&mut Placed)) {
        let mut list = SPOONED_OBJECTS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = list.iter_mut().find(|p| p.obj == obj) {
            f(p);
        }
    }

    /// Brings a saved scene back, a few creations at a time.
    unsafe fn load_tick(&self, frame: u64) {
        if OBJ_SPAWN_JOBS.lock().unwrap_or_else(|e| e.into_inner()).len() >= 4 {
            return;
        }
        let next = LOAD_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
        if let Some(spec) = next {
            self.post_object_spawn_spec(spec, frame, 0);
        }
    }

    fn save_scene(&self) {
        let list = SPOONED_OBJECTS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let rows: Vec<crate::spooner::SceneRow> = list
            .iter()
            // SAFETY: called from the editor's tick, inside the script thread.
            .filter_map(|p| unsafe { self.spec_of(*p) })
            .map(|s| crate::spooner::SceneRow {
                key: s.key,
                pos: s.pos,
                rot: s.rot,
                frozen: s.frozen,
                collision: s.collision,
            })
            .collect();
        let slot = crate::spooner::slot();
        if rows.is_empty() {
            crate::spooner::status("Nothing to save: the slot is left as it is.");
            return;
        }
        match crate::spooner::write_scene(slot, &rows) {
            Ok(()) => crate::spooner::note(format!(
                "{} {}: {} {}",
                crate::lang::tr("Scene slot"),
                slot + 1,
                rows.len(),
                crate::lang::tr("objects saved")
            )),
            Err(e) => crate::spooner::note(format!("{}: {e}", crate::lang::tr("Scene not saved"))),
        }
    }

    /// The editor mode, game side: the freecam, the keys, the held
    /// object and what the HUD shows.
    ///
    /// # Safety
    /// From the spooner's job, inside a script thread.
    unsafe fn editor_tick(&self, frame: u64) {
        use crate::spooner as sp;
        let on = sp::editor_on();
        if on != EDITOR_ENGAGED.load(Ordering::Relaxed) {
            EDITOR_ENGAGED.store(on, Ordering::Relaxed);
            if on {
                let was = FREECAM_ON.swap(true, Ordering::Relaxed);
                FREECAM_BEFORE.store(usize::from(was), Ordering::Relaxed);
                sp::status("Editor on. H shows every control.");
            } else {
                // SAFETY: forwarded from this method's contract.
                unsafe { self.editor_drop() };
                FREECAM_ON.store(FREECAM_BEFORE.load(Ordering::Relaxed) != 0, Ordering::Relaxed);
                EDITOR_HELD.lock().unwrap_or_else(|e| e.into_inner()).clear();
                sp::publish_view(Self::placed_count(), None, false, None);
            }
        }
        if !on {
            return;
        }
        // The freecam turned itself off (no script threads): leave too.
        if !FREECAM_ON.load(Ordering::Relaxed) {
            sp::set_editor(false);
            return;
        }

        let mut pressed = editor_keys();
        let holding = GRABBED.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        pressed.extend(editor_pad_keys(holding));
        if pressed.contains(&b'M') {
            let free = !crate::knobs::editor_cursor();
            crate::knobs::set_editor_cursor(free);
        }
        editor_mouse(&mut pressed);
        let down = |vk: u8| pressed.contains(&vk);
        // SAFETY: every native below runs inside the script thread the
        // editor's job was posted to.
        unsafe {
            // ---- the library and the settings ----
            if down(0x26) { sp::step_object(-1); }
            if down(0x28) { sp::step_object(1); }
            if down(0x21) { sp::step_object(-10); }
            if down(0x22) { sp::step_object(10); }
            if down(0x25) { sp::step_category(-1); }
            if down(0x27) { sp::step_category(1); }
            if down(b'B') { sp::toggle_favourite(); }
            if down(0x24) { sp::show_favourites(); }
            if down(b'H') { sp::toggle_help(); }
            if down(b'P') { sp::cycle_step(); }
            if down(b'V') { sp::cycle_axis(); }
            if down(0x74) { sp::cycle_slot(); }

            let held = GRABBED.lock().unwrap_or_else(|e| e.into_inner()).is_some();
            let count = Self::placed_count();

            // ---- place / drop ----
            if down(0x0D) {
                if held {
                    self.editor_drop();
                    sp::status("Object put down.");
                } else if count + OBJ_SPAWN_JOBS.lock().unwrap_or_else(|e| e.into_inner()).len()
                    >= sp::MAX_OBJECTS
                {
                    sp::status("Too many objects: delete some first.");
                } else if let (Some(key), Some(pos), Some((_, dir))) =
                    (sp::current_key(), self.editor_aim(), self.sbx_cam())
                {
                    // Turned the way the camera looks: walls and
                    // barriers land facing the builder.
                    let yaw = (-dir[0]).atan2(dir[1]);
                    let spec = ObjSpec {
                        key,
                        pos,
                        rot: [0.0, 0.0, if yaw.is_finite() { yaw } else { 0.0 }],
                        frozen: true,
                        collision: true,
                        record: true,
                    };
                    self.post_object_spawn_spec(spec, frame, 0);
                    sp::status("Spawning...");
                }
            }
            // ---- select ----
            if down(0x09) && !held && count > 0 {
                let list = SPOONED_OBJECTS.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let selected = *SELECTED.lock().unwrap_or_else(|e| e.into_inner());
                let next = selected
                    .and_then(|s| list.iter().position(|p| p.obj == s))
                    .map_or(0, |i| (i + 1) % list.len());
                *SELECTED.lock().unwrap_or_else(|e| e.into_inner()) =
                    list.get(next).map(|p| p.obj);
            }
            if down(b'T') && !held {
                if let Some((cam, dir)) = self.sbx_cam() {
                    let list = SPOONED_OBJECTS.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let best = list
                        .iter()
                        .filter_map(|p| {
                            let at = self.spooner_pos(p.obj)?;
                            let v = [at[0] - cam[0], at[1] - cam[1], at[2] - cam[2]];
                            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(0.001);
                            let cos = (v[0] * dir[0] + v[1] * dir[1] + v[2] * dir[2]) / len;
                            (cos > 0.95).then_some((cos, p.obj))
                        })
                        .max_by(|a, b| a.0.total_cmp(&b.0));
                    match best {
                        Some((_, obj)) => {
                            *SELECTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(obj);
                        }
                        None => sp::status("Nothing of yours under the crosshair."),
                    }
                }
            }
            // ---- edit the selection ----
            if let Some(p) = Self::selected_record() {
                let obj = p.obj;
                let (metres, degrees) = sp::step();
                if down(b'G') {
                    if held {
                        self.editor_drop();
                    } else {
                        self.undo_moved(obj);
                        let _ = self.native(SET_ENTITY_COLLISION, &[obj[0], obj[1], 0, 0, 0]);
                        let _ = self.native(FREEZE_ENTITY_POSITION, &[obj[0], obj[1], 1]);
                        *GRABBED.lock().unwrap_or_else(|e| e.into_inner()) = Some((obj, 0.0));
                        sp::status("Holding: aim, then Enter to put down.");
                    }
                }
                let turn = f32::from(i8::from(down(b'Q')) - i8::from(down(b'E')));
                if turn != 0.0 {
                    if let Some(mut rot) = self.spooner_rot(obj) {
                        self.undo_moved(obj);
                        rot[sp::axis()] += degrees.to_radians() * turn;
                        self.spooner_set_rot(obj, rot);
                        Self::editor_edit(obj, |p| p.rot = rot);
                    }
                }
                let held_now = GRABBED.lock().unwrap_or_else(|e| e.into_inner()).is_some();
                let lift = f32::from(i8::from(down(b'R')) - i8::from(down(b'F'))) * metres;
                let ahead = f32::from(i8::from(down(b'I')) - i8::from(down(b'K'))) * metres;
                let side = f32::from(i8::from(down(b'L')) - i8::from(down(b'J'))) * metres;
                if held_now {
                    if let Some((_, height)) =
                        GRABBED.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
                    {
                        *height += lift;
                    }
                } else if lift != 0.0 || ahead != 0.0 || side != 0.0 {
                    if let (Some(mut at), Some((_, dir))) = (self.spooner_pos(obj), self.sbx_cam()) {
                        self.undo_moved(obj);
                        let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt().max(0.001);
                        let (fx, fy) = (dir[0] / len, dir[1] / len);
                        at[0] += fx * ahead + fy * side;
                        at[1] += fy * ahead - fx * side;
                        at[2] += lift;
                        self.spooner_move_to(obj, at);
                    }
                }
                if down(b'N') && !held_now {
                    match self.spooner_pos(obj).and_then(|at| Some((at, self.ground_under(at)?))) {
                        Some((at, z)) => {
                            self.undo_moved(obj);
                            self.spooner_move_to(obj, [at[0], at[1], z]);
                            sp::status("Set on the ground.");
                        }
                        None => sp::status("No ground found under it."),
                    }
                }
                if down(b'X') && !held_now {
                    let frozen = !p.frozen;
                    // Without collision a free object falls for ever.
                    if !frozen && !p.collision {
                        sp::status("Turn collision on (O) before unfreezing.");
                    } else {
                        let _ = self.native(
                            FREEZE_ENTITY_POSITION,
                            &[obj[0], obj[1], u64::from(frozen)],
                        );
                        Self::editor_edit(obj, |p| p.frozen = frozen);
                    }
                }
                if down(b'O') && !held_now {
                    let collision = !p.collision;
                    if !collision {
                        let _ = self.native(FREEZE_ENTITY_POSITION, &[obj[0], obj[1], 1]);
                        Self::editor_edit(obj, |p| p.frozen = true);
                    }
                    let on = u64::from(collision);
                    let _ = self.native(SET_ENTITY_COLLISION, &[obj[0], obj[1], on, on, 0]);
                    Self::editor_edit(obj, |p| p.collision = collision);
                }
                if down(b'C') && count < sp::MAX_OBJECTS {
                    if let Some(mut spec) = self.spec_of(p) {
                        spec.pos[0] += 0.5;
                        spec.pos[1] += 0.5;
                        self.post_object_spawn_spec(spec, frame, 0);
                        sp::status("Duplicating...");
                    }
                }
                if down(0x2E) && !key_is_down(0x10) {
                    if let Some(spec) = self.spec_of(p) {
                        push_undo(Undo::Deleted(spec));
                    }
                    GRABBED.lock().unwrap_or_else(|e| e.into_inner()).take();
                    self.editor_remove(obj);
                    sp::status("Deleted. U brings it back.");
                }
            }
            // ---- everything at once ----
            if down(0x2E) && key_is_down(0x10) && count > 0 {
                static ARMED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
                let mut armed = ARMED.lock().unwrap_or_else(|e| e.into_inner());
                if armed.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(3)) {
                    *armed = None;
                    GRABBED.lock().unwrap_or_else(|e| e.into_inner()).take();
                    let all = SPOONED_OBJECTS.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let specs: Vec<ObjSpec> = all.iter().filter_map(|p| self.spec_of(*p)).collect();
                    LOAD_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).clear();
                    for p in all {
                        self.editor_remove(p.obj);
                    }
                    push_undo(Undo::Cleared(specs));
                    sp::status("Everything deleted. U brings it back.");
                } else {
                    *armed = Some(std::time::Instant::now());
                    sp::status("Press Shift + Del again to delete everything.");
                }
            }
            if down(b'U') {
                self.editor_undo(frame);
            }
            // ---- scenes ----
            if down(0x75) {
                self.save_scene();
            }
            if down(0x76) {
                match sp::read_scene(sp::slot()) {
                    Ok(rows) => {
                        sp::note(format!("{} ({})...", crate::lang::tr("Loading"), rows.len()));
                        let room = sp::MAX_OBJECTS.saturating_sub(Self::placed_count());
                        let mut queue = LOAD_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                        queue.clear();
                        queue.extend(rows.into_iter().take(room).map(|r| ObjSpec {
                            key: r.key,
                            pos: r.pos,
                            rot: r.rot,
                            frozen: r.frozen,
                            collision: r.collision,
                            record: false,
                        }));
                    }
                    Err(_) => sp::status("Nothing saved in this slot."),
                }
            }
            // ---- the held object follows the crosshair ----
            let mut grabbed = *GRABBED.lock().unwrap_or_else(|e| e.into_inner());
            // Deleted or cleared by the world while held: let go without
            // touching the dead handle.
            if let Some((obj, _)) = grabbed {
                let listed = SPOONED_OBJECTS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .any(|p| p.obj == obj);
                let there = listed
                    && self
                        .native(DOES_ENTITY_EXIST, &[obj[0], obj[1]])
                        .is_ok_and(|r| r[0] != 0);
                if !there {
                    GRABBED.lock().unwrap_or_else(|e| e.into_inner()).take();
                    grabbed = None;
                }
            }
            if let Some((obj, height)) = grabbed {
                if let Some(mut at) = self.editor_aim() {
                    at[2] += height;
                    self.spooner_move_to(obj, at);
                }
            }
            if down(0x08) {
                sp::set_editor(false);
            }
            // ---- what the HUD shows ----
            let list = SPOONED_OBJECTS.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let selected = *SELECTED.lock().unwrap_or_else(|e| e.into_inner());
            let mut gizmo = None;
            let shown = selected
                .and_then(|s| list.iter().position(|p| p.obj == s))
                .and_then(|i| {
                    let p = list[i];
                    let pos = self.spooner_pos(p.obj)?;
                    let rot = self.spooner_rot(p.obj).unwrap_or(p.rot);
                    gizmo = self.gizmo_of(pos, rot);
                    Some(sp::Selected {
                        number: i + 1,
                        key: p.key,
                        pos,
                        rot: rot.map(|r| r.to_degrees().rem_euclid(360.0)),
                        frozen: p.frozen,
                        collision: p.collision,
                    })
                });
            let held = GRABBED.lock().unwrap_or_else(|e| e.into_inner()).is_some();
            sp::publish_view(list.len(), shown, held, gizmo);
        }
    }

    fn placed_count() -> usize {
        SPOONED_OBJECTS.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    fn selected_record() -> Option<Placed> {
        let selected = (*SELECTED.lock().unwrap_or_else(|e| e.into_inner()))?;
        SPOONED_OBJECTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|p| p.obj == selected)
            .copied()
    }

    /// An object's pitch, roll and yaw, radians.
    unsafe fn spooner_rot(&self, obj: [u64; 2]) -> Option<[f32; 3]> {
        // SAFETY: forwarded from the tick's contract.
        let r = unsafe { self.native(GET_ENTITY_ROTATION, &[obj[0], obj[1], 2]) }.ok()?;
        let rot = [r[0] as u32, (r[0] >> 32) as u32, r[1] as u32].map(f32::from_bits);
        rot.iter().all(|c| c.is_finite() && c.abs() < 1.0e4).then_some(rot)
    }

    unsafe fn spooner_set_rot(&self, obj: [u64; 2], rot: [f32; 3]) {
        if !rot.iter().all(|c| c.is_finite()) {
            return;
        }
        let xy = u64::from(rot[0].to_bits()) | (u64::from(rot[1].to_bits()) << 32);
        // SAFETY: forwarded from the tick's contract.
        let _ = unsafe {
            self.native(
                SET_ENTITY_ROTATION,
                &[obj[0], obj[1], xy, u64::from(rot[2].to_bits()), 2, 0],
            )
        };
    }

    /// The ground's height under `at`, when there is one close by.
    unsafe fn ground_under(&self, at: [f32; 3]) -> Option<f32> {
        let xy = u64::from(at[0].to_bits()) | (u64::from(at[1].to_bits()) << 32);
        let mut ground = Out([0u64; 2]);
        let mut normal = Out([0u64; 2]);
        // SAFETY: forwarded from the tick's contract; both out-params
        // are aligned and outlive the call.
        unsafe {
            self.native(
                GET_GROUND_Z_AND_NORMAL,
                &[
                    xy,
                    u64::from((at[2] + 2.0).to_bits()),
                    std::ptr::from_mut(&mut ground).cast::<u8>() as usize as u64,
                    std::ptr::from_mut(&mut normal).cast::<u8>() as usize as u64,
                ],
            )
        }
        .ok()?;
        let z = f32::from_bits(std::hint::black_box(&ground)[0] as u32);
        (z.is_finite() && z != 0.0 && (z - at[2]).abs() < 100.0).then_some(z)
    }

    /// The selection's axes as the picture shows them.
    fn gizmo_of(&self, at: [f32; 3], rot: [f32; 3]) -> Option<crate::spooner::Gizmo> {
        let cb = mem::read_vec(self.base + ESP_CAMERA_RVA, 0x54)?;
        let fov = f32::from_le_bytes(cb[0x50..0x54].try_into().ok()?);
        if !(1.0..170.0).contains(&fov) {
            return None;
        }
        let size = mem::read_vec(self.base + ESP_RENDER_SIZE_RVA, 8)?;
        let w = i32::from_le_bytes(size[0..4].try_into().ok()?);
        let h = i32::from_le_bytes(size[4..8].try_into().ok()?);
        let aspect = if w > 0 && h > 0 { w as f32 / h as f32 } else { 16.0 / 9.0 };
        let (right, fwd, up) = (f3(&cb, 0), f3(&cb, 0x10), f3(&cb, 0x20));
        let eye = unpack_pos(&cb, 0x30);
        let t = (fov.to_radians() / 2.0).tan();
        let project = |p: [f32; 3]| -> Option<[f32; 2]> {
            let d = sub3(p, eye);
            let depth = dot3(d, fwd);
            (depth > 0.1).then(|| {
                [
                    0.5 + 0.5 * dot3(d, right) / (depth * t * aspect),
                    0.5 - 0.5 * dot3(d, up) / (depth * t),
                ]
            })
        };
        // As long on screen near or far.
        let d = sub3(at, eye);
        let reach = (dot3(d, d).sqrt() * 0.1).clamp(0.25, 4.0);
        // The title's order: yaw, then pitch, then roll.
        let (sp, cp) = rot[0].sin_cos();
        let (sr, cr) = rot[1].sin_cos();
        let (sy, cy) = rot[2].sin_cos();
        let x = [cy * cr - sy * sp * sr, sy * cr + cy * sp * sr, -cp * sr];
        let y = [-sy * cp, cy * cp, sp];
        let z = [cy * sr + sy * sp * cr, sy * sr - cy * sp * cr, cp * cr];
        let end = |a: [f32; 3]| {
            project([at[0] + a[0] * reach, at[1] + a[1] * reach, at[2] + a[2] * reach])
        };
        Some([project(at)?, end(x)?, end(y)?, end(z)?])
    }

    /// Everything needed to make `p` again where it stands.
    unsafe fn spec_of(&self, p: Placed) -> Option<ObjSpec> {
        // SAFETY: forwarded from the tick's contract.
        unsafe {
            Some(ObjSpec {
                key: p.key,
                pos: self.spooner_pos(p.obj)?,
                rot: self.spooner_rot(p.obj).unwrap_or(p.rot),
                frozen: p.frozen,
                collision: p.collision,
                record: false,
            })
        }
    }

    /// Where `obj` stands now, noted for the undo before it changes.
    unsafe fn undo_moved(&self, obj: [u64; 2]) {
        // SAFETY: forwarded from the tick's contract.
        let at = unsafe { self.spooner_pos(obj) };
        // SAFETY: as above.
        let rot = unsafe { self.spooner_rot(obj) };
        if let (Some(pos), Some(rot)) = (at, rot) {
            push_undo(Undo::Moved { obj, pos, rot });
        }
    }

    /// Deletes a placed object and forgets it.
    unsafe fn editor_remove(&self, obj: [u64; 2]) {
        // SAFETY: forwarded from the tick's contract.
        unsafe { self.spooner_delete(obj) };
        SPOONED_OBJECTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|p| p.obj != obj);
    }

    /// Takes the last change back.
    unsafe fn editor_undo(&self, frame: u64) {
        use crate::spooner as sp;
        loop {
            let Some((step, _)) = UNDO.lock().unwrap_or_else(|e| e.into_inner()).pop() else {
                sp::status("Nothing to undo.");
                return;
            };
            let alive = |obj: [u64; 2]| {
                SPOONED_OBJECTS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .any(|p| p.obj == obj)
            };
            // SAFETY: forwarded from the tick's contract.
            unsafe {
                match step {
                    Undo::Placed(obj) if alive(obj) => {
                        GRABBED.lock().unwrap_or_else(|e| e.into_inner()).take();
                        self.editor_remove(obj);
                        sp::status("Undone: object removed.");
                    }
                    Undo::Moved { obj, pos, rot } if alive(obj) => {
                        self.editor_drop();
                        self.spooner_move_to(obj, pos);
                        self.spooner_set_rot(obj, rot);
                        Self::editor_edit(obj, |p| p.rot = rot);
                        sp::status("Undone.");
                    }
                    Undo::Deleted(spec) => {
                        self.post_object_spawn_spec(spec, frame, 0);
                        sp::status("Undone: bringing it back...");
                    }
                    Undo::Cleared(specs) => {
                        sp::note(format!("{} ({})", crate::lang::tr("Undone: bringing it back..."), specs.len()));
                        LOAD_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).extend(specs);
                    }
                    // Its object is gone: the step before it, then.
                    _ => continue,
                }
            }
            return;
        }
    }

    /// Deletes one spooned entity the title's own way: the deletion
    /// native takes the handle by pointer, as everywhere.
    #[allow(unused_unsafe)]
    unsafe fn spooner_delete(&self, obj: [u64; 2]) {
        // SAFETY: forwarded from the tick's contract.
        unsafe {
            // The world clears entities on its own — deleting a pair the
            // world already reaped is the native's worst input, so the
            // existence is asked first (Kerosene's discipline).
            let there = self
                .native(DOES_ENTITY_EXIST, &[obj[0], obj[1]])
                .is_ok_and(|r| r[0] != 0);
            if !there {
                return;
            }
            let mut gone = Out(obj);
            let _ = self.native(
                DELETE_ENTITY_NATIVE,
                &[std::ptr::from_mut(&mut gone).cast::<u8>() as usize as u64],
            );
        }
    }

    /// The mod shop, game-thread side: the menu's requests are done
    /// inside the pump, the fits checked a moment later, and what the
    /// pages show published through the shared state.
    #[allow(unused_unsafe)]
    unsafe fn vshop_tick(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread; the
        // natives and the internal calls are the mod shop's own, the
        // internal ones behind the vehguard.
        unsafe {
            // ---- the deferred fit checks (Kerosene's 0.4 s) ----
            {
                let mut pending = VSHOP_PENDING.lock().unwrap_or_else(|e| e.into_inner());
                let mut keep = Vec::with_capacity(pending.len());
                for &(veh, slot, item, at, added) in pending.iter() {
                    if frame < at {
                        keep.push((veh, slot, item, at, added));
                        continue;
                    }
                    let wearing = self.native(VSHOP_GET_SLOT, &[veh[0], veh[1], u64::from(slot)])
                        .map(|r| r[0] as u32)
                        .unwrap_or(0);
                    if wearing == item {
                        crate::vehshop::LAST_FIT.store(1, Ordering::Relaxed);
                        // The page's "wearing" follows at once, not at
                        // the next inspect.
                        let mut shared = crate::vehshop::SHARED.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(idx) = shared.slots.iter().position(|sl| *sl == slot) {
                            if idx < shared.fitted.len() {
                                shared.fitted[idx] = item;
                                crate::vehshop::DIRTY.store(true, Ordering::Relaxed);
                            }
                        }
                        drop(shared);
                    } else if !added {
                        // The native refused it — the game's own add
                        // routine, once (no kit check: parts of other
                        // kits fit that way).
                        if let Some(info) = self.vshop_info(veh) {
                            if let Some(def) = self.vshop_find_def(item) {
                                let ok = crate::game::vehmods::add_part(self.base, &info, def);
                                if ok {
                                    keep.push((veh, slot, item, frame + 24, true));
                                    continue;
                                }
                            }
                        }
                        crate::vehshop::LAST_FIT.store((-1i32) as u32, Ordering::Relaxed);
                        log("mod shop: the part did not take");
                    } else {
                        crate::vehshop::LAST_FIT.store((-1i32) as u32, Ordering::Relaxed);
                        log("mod shop: the part did not take even through the game's own add");
                    }
                }
                *pending = keep;
            }
            // ---- the preset watch: the parts swap over the frames
            // after an apply, and a bodyless preset's body goes back
            // on once the swap is done — never a wait here ----
            {
                let mut job = VSHOP_PRESET_JOB.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(j) = job.as_mut() {
                    if frame >= j.at + 40 {
                        *job = None;
                    } else if !j.before.is_empty() {
                        if let Some(info) = self.vshop_info(j.veh) {
                            let now = crate::game::vehmods::parts(&info);
                            let before_hashes: Vec<u32> = j.before.iter().map(|(_, h)| *h).collect();
                            let now_hashes: Vec<u32> = now.iter().map(|(_, h)| *h).collect();
                            let changed = before_hashes.iter().any(|h| !now_hashes.contains(h))
                                || now_hashes.iter().any(|h| !before_hashes.contains(h));
                            if changed {
                                // The swap is done: what the preset
                                // took off that it must keep goes back
                                // through the game's own add routine.
                                let keeps = PRESET_BODYLESS
                                    .iter()
                                    .find(|(p, _)| *p == j.preset)
                                    .map(|(_, k)| *k)
                                    .unwrap_or(&[]);
                                let mut back = 0;
                                for (def, hash) in j.before.iter() {
                                    if now_hashes.contains(hash) || !keeps.contains(hash) {
                                        continue;
                                    }
                                    if crate::game::vehmods::add_part(self.base, &info, *def) {
                                        back += 1;
                                    }
                                }
                                if back > 0 {
                                    log("mod shop: the preset kept the car's body");
                                }
                                j.before.clear();
                            }
                        }
                    } else {
                        *job = None;
                    }
                }
            }
            // ---- the car the player is in, while the shop shows ----
            if crate::vehshop::VIEWING.load(Ordering::Relaxed) && frame.is_multiple_of(30) {
                let veh = self.vshop_vehicle();
                let changed = {
                    let shared =
                        crate::vehshop::SHARED.lock().unwrap_or_else(|e| e.into_inner());
                    match veh {
                        Some(v) => v != shared.vehicle,
                        None => shared.vehicle != [0, 0],
                    }
                };
                if changed {
                    VSHOP_INSPECTED_AT.store(frame, Ordering::Relaxed);
                    self.vshop_inspect();
                }
            }
            // ---- the menu's requests ----
            for req in crate::vehshop::take_requests() {
                match req {
                    crate::vehshop::Request::Inspect => {
                        if frame >= VSHOP_INSPECTED_AT.load(Ordering::Relaxed) + 30 {
                            VSHOP_INSPECTED_AT.store(frame, Ordering::Relaxed);
                            self.vshop_inspect();
                        }
                    }
                    crate::vehshop::Request::Fit { slot, item } => {
                        self.vshop_fit(slot, item, frame);
                    }
                    crate::vehshop::Request::Remove { slot } => {
                        self.vshop_remove(slot, frame);
                    }
                    crate::vehshop::Request::FullUpgrade => {
                        self.vshop_full_upgrade(frame);
                    }
                    crate::vehshop::Request::BackToStock => {
                        self.vshop_back_to_stock(frame);
                    }
                    crate::vehshop::Request::ApplyPreset { preset } => {
                        self.vshop_apply_preset(preset, frame);
                    }
                    crate::vehshop::Request::RandomLook => {
                        self.vshop_random_look(frame);
                    }
                    crate::vehshop::Request::ApplyBuild { n } => {
                        for (slot, item) in crate::vehshop::read_build(n) {
                            self.vshop_fit(slot, item, frame);
                        }
                    }
                    crate::vehshop::Request::Paint { channel, colour } => {
                        PAINT_WANTED.lock().unwrap_or_else(|e| e.into_inner())[channel.min(1)] =
                            Some(colour);
                    }
                    crate::vehshop::Request::PaintRestore => {
                        *PAINT_WANTED.lock().unwrap_or_else(|e| e.into_inner()) = [None, None];
                        self.vshop_paint_restore(frame);
                    }
                }
            }
            self.vshop_paint_tick(frame);
        }
    }

    /// A colour asked for: the paints are read first (once a session, a
    /// few an update), then the nearest one goes on.
    ///
    /// # Safety
    /// On the title's thread, from `vshop_tick`.
    unsafe fn vshop_paint_tick(&self, frame: u64) {
        let wanted = *PAINT_WANTED.lock().unwrap_or_else(|e| e.into_inner());
        if wanted == [None, None] {
            return;
        }
        let slots = [
            crate::game::vehmods::SLOT_PRIMARY,
            crate::game::vehmods::SLOT_SECONDARY,
            PAINT_SECONDARY_ALT,
        ];
        let mut paints = PAINTS.lock().unwrap_or_else(|e| e.into_inner());
        if !paints.listed {
            // SAFETY: forwarded; a memory walk of the game's own catalog.
            let catalog = unsafe { self.vshop_catalog() };
            for slot in slots {
                let items: Vec<u32> = catalog.iter().filter(|c| c.slot == slot).map(|c| c.hash).collect();
                let step = items.len().div_ceil(PAINTS_PER_SLOT).max(1);
                paints.todo.extend(items.into_iter().step_by(step).map(|item| (slot, item)));
            }
            if paints.todo.is_empty() {
                *PAINT_WANTED.lock().unwrap_or_else(|e| e.into_inner()) = [None, None];
                log("mod shop: no paint item in the game's catalog: no colour to put on");
                return;
            }
            paints.listed = true;
        }
        if !paints.todo.is_empty() {
            drop(paints);
            // The colour reader is asked from a script thread, as
            // Kerosene does, and only a few paints at a time.
            static QUEUED_AT: AtomicU64 = AtomicU64::new(0);
            let since = QUEUED_AT.load(Ordering::Relaxed);
            if scriptthread::open() && (since == 0 || frame.wrapping_sub(since) >= 600) {
                QUEUED_AT.store(frame.max(1), Ordering::Relaxed);
                scriptthread::post(scriptthread::Want::Script, move |_| {
                    QUEUED_AT.store(0, Ordering::Relaxed);
                    if let Some(game) = GAME.get() {
                        // SAFETY: inside a script thread.
                        unsafe { game.vshop_paint_probe() };
                    }
                });
            }
            return;
        }
        let picks: Vec<(u32, u32)> = wanted
            .iter()
            .enumerate()
            .filter_map(|(channel, colour)| {
                let rgb = crate::vehshop::COLOURS.get((*colour)?)?.1;
                let distance = |other: [u8; 3]| -> i32 {
                    rgb.iter()
                        .zip(other)
                        .map(|(a, b)| (i32::from(*a) - i32::from(b)).pow(2))
                        .sum()
                };
                let in_slots: &[u32] = if channel == 0 { &slots[..1] } else { &slots[1..] };
                in_slots.iter().find_map(|&slot| {
                    paints
                        .found
                        .iter()
                        .filter(|p| p.0 == slot)
                        .min_by_key(|p| distance(p.2))
                        .map(|p| (slot, p.1))
                })
            })
            .collect();
        drop(paints);
        *PAINT_WANTED.lock().unwrap_or_else(|e| e.into_inner()) = [None, None];
        if picks.is_empty() {
            log("mod shop: the game answered no paint colour");
        }
        for (slot, item) in picks {
            // SAFETY: forwarded from this function's contract.
            unsafe { self.vshop_fit(slot, item, frame) };
        }
    }

    /// The next few paints' colours.
    ///
    /// # Safety
    /// Inside a script thread.
    unsafe fn vshop_paint_probe(&self) {
        if quit_requested() {
            return;
        }
        let batch: Vec<(u32, u32)> = {
            let mut paints = PAINTS.lock().unwrap_or_else(|e| e.into_inner());
            let n = paints.todo.len().min(4);
            paints.todo.drain(..n).collect()
        };
        for (slot, item) in batch {
            let mut rgb = [Out([0u64; 1]), Out([0u64; 1]), Out([0u64; 1])];
            let [r, g, b] = &mut rgb;
            // SAFETY: the three answers live until the call returns.
            let ok = unsafe {
                self.native(
                    PAINT_COLOUR_OF,
                    &[
                        u64::from(item),
                        r.as_mut_ptr() as u64,
                        g.as_mut_ptr() as u64,
                        b.as_mut_ptr() as u64,
                    ],
                )
            };
            if ok.is_ok_and(|o| o[0] & 0xFF != 0) {
                let colour = [&rgb[0], &rgb[1], &rgb[2]].map(|v| (v[0] as u32 as i32).clamp(0, 255) as u8);
                PAINTS.lock().unwrap_or_else(|e| e.into_inner()).found.push((slot, item, colour));
            }
        }
    }

    /// The paint slots back to what the car wore before the shop.
    ///
    /// # Safety
    /// On the title's thread, from `vshop_tick`.
    unsafe fn vshop_paint_restore(&self, frame: u64) {
        // SAFETY: forwarded from this function's contract.
        let Some(veh) = (unsafe { self.vshop_vehicle() }) else {
            return;
        };
        if *VSHOP_STOCK_CAR.lock().unwrap_or_else(|e| e.into_inner()) != veh {
            return;
        }
        let worn = VSHOP_STOCK.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for (slot, item) in worn {
            if ![
                crate::game::vehmods::SLOT_PRIMARY,
                crate::game::vehmods::SLOT_SECONDARY,
                PAINT_SECONDARY_ALT,
            ]
            .contains(&slot)
            {
                continue;
            }
            // SAFETY: as above.
            unsafe {
                if item == 0 {
                    self.vshop_remove(slot, frame);
                } else {
                    self.vshop_fit(slot, item, frame);
                }
            }
        }
    }

    /// The current vehicle's handle: the one the player sits in, zero
    /// on foot.
    #[allow(unused_unsafe)]
    unsafe fn vshop_vehicle(&self) -> Option<[u64; 2]> {
        // SAFETY: forwarded from the caller's contract.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }.ok().filter(|r| r[0] != 0)?;
        unsafe { self.native(GET_VEHICLE_PED_IS_IN, &[me[0], me[1], 0]) }
            .ok()
            .filter(|r| r[0] != 0)
            .map(|r| [r[0], r[1]])
    }

    /// The car's mod component info, through the vehguarded internals.
    unsafe fn vshop_info(&self, veh: [u64; 2]) -> Option<crate::game::vehmods::Info> {
        // SAFETY: forwarded from the caller's contract.
        unsafe { crate::game::vehmods::inspect(self.base, veh) }
    }

    /// The item definition of a hash in the game's catalog — the
    /// add-part path's argument.
    unsafe fn vshop_find_def(&self, item: u32) -> Option<usize> {
        unsafe { self.vshop_catalog() }
            .into_iter()
            .find(|c| c.hash == item)
            .map(|c| c.def)
    }

    /// Reads the car end to end and publishes it: the slots the game
    /// lists, the parts each accepts, what each wears.
    #[allow(unused_unsafe)]
    unsafe fn vshop_inspect(&self) {
        let nothing = |vehicle: [u64; 2], why: &'static str| {
            let mut shared = crate::vehshop::SHARED.lock().unwrap_or_else(|e| e.into_inner());
            let changed = shared.readable || shared.why != why;
            *shared = crate::vehshop::CarState { vehicle, why, ..Default::default() };
            if changed {
                crate::vehshop::DIRTY.store(true, Ordering::Relaxed);
                if !why.is_empty() {
                    log(&format!("mod shop: {why}"));
                }
            }
        };
        let Some(veh) = (unsafe { self.vshop_vehicle() }) else {
            nothing([0, 0], "");
            return;
        };
        let Some(info) = (unsafe { self.vshop_info(veh) }) else {
            nothing(veh, "This game build does not let the shop read vehicles.");
            return;
        };
        if info.ecs == 0 || info.comp_c1e == 0 {
            nothing(veh, "This vehicle has no parts to change.");
            return;
        }
        // SAFETY: as above.
        let slots = unsafe { crate::game::vehmods::slot_list(self.base, &info) };
        let mut parts = Vec::with_capacity(slots.len());
        let mut fitted = Vec::with_capacity(slots.len());
        for &slot in &slots {
            parts.push(unsafe { crate::game::vehmods::slot_parts(self.base, &info, slot) });
            // The slot's own reader first (the component's truth), the
            // native where it cannot say.
            let mut item = unsafe { crate::game::vehmods::slot(self.base, &info, slot) };
            if item == 0 {
                item = unsafe {
                    self.native(VSHOP_GET_SLOT, &[veh[0], veh[1], u64::from(slot)])
                }
                .map(|r| r[0] as u32)
                .unwrap_or(0);
                // The native keeps its argument when it cannot answer:
                // that is unknown, not an item.
                if item == slot {
                    item = 0;
                }
            }
            fitted.push(item);
        }
        // The model key, for the factory versions and the parts of
        // the model's other versions.
        let model = unsafe { self.native(ENTITY_MODEL, &[veh[0], veh[1]]) }
            .map(|r| r[0])
            .unwrap_or(0);
        // Parts for This Vehicle: what the model's other versions
        // carry (police bars, service liveries) — classified into the
        // car's slots by the game's own item-slot native, appended
        // after the parts the shop lists, each once. The fit of one
        // is the ordinary path: the native first, the game's own add
        // routine when it refuses — the same check Kerosene does.
        let extra = crate::vehshop::model_parts(model);
        if !extra.is_empty() {
            for &item in extra {
                let slot_of = unsafe { self.native(VSHOP_ITEM_SLOT, &[u64::from(item)]) }
                    .map(|r| r[0] as u32)
                    .unwrap_or(0);
                if slot_of == 0 || slot_of == item {
                    continue;
                }
                let Some(idx) = slots.iter().position(|sl| *sl == slot_of) else {
                    continue;
                };
                if let Some(list) = parts.get_mut(idx) {
                    if !list.contains(&item) {
                        list.push(item);
                    }
                }
            }
        }
        // Every part of the game's, slot by slot; the paint slots join
        // even where the car does not list them.
        let mut slots = slots;
        // SAFETY: forwarded from this method's contract.
        let catalog = unsafe { self.vshop_by_slot() };
        for paint in [
            crate::game::vehmods::SLOT_PRIMARY,
            crate::game::vehmods::SLOT_SECONDARY,
            crate::game::vehmods::SLOT_THIRD,
        ] {
            if !slots.contains(&paint) && catalog.contains_key(&paint) {
                slots.push(paint);
                parts.push(Vec::new());
                let item = unsafe { crate::game::vehmods::slot(self.base, &info, paint) };
                fitted.push(item);
            }
        }
        let every: Vec<Vec<u32>> = slots
            .iter()
            .map(|s| catalog.get(s).cloned().unwrap_or_default())
            .collect();
        log(&format!("mod shop: {} slots read", slots.len()));
        let mut shared = crate::vehshop::SHARED.lock().unwrap_or_else(|e| e.into_inner());
        shared.why = "";
        shared.every = every;
        shared.vehicle = veh;
        shared.readable = true;
        shared.kit = crate::game::vehmods::kit(&info);
        shared.model = model;
        shared.slots = slots;
        shared.parts = parts;
        shared.fitted = fitted;
        crate::vehshop::DIRTY.store(true, Ordering::Relaxed);
    }

    /// The catalog's named parts by slot, sorted by name; built once.
    unsafe fn vshop_by_slot(&self) -> std::sync::Arc<std::collections::HashMap<u32, Vec<u32>>> {
        static BY_SLOT: Mutex<Option<std::sync::Arc<std::collections::HashMap<u32, Vec<u32>>>>> = Mutex::new(None);
        let mut cached = BY_SLOT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = cached.as_ref() {
            return map.clone();
        }
        /// More than this and left/right is no way through a list.
        const MOST: usize = 600;
        let mut named =
            std::collections::HashMap::<u32, Vec<(&'static str, u32)>>::new();
        // SAFETY: forwarded; a memory walk of the game's own catalog.
        for c in unsafe { self.vshop_catalog() } {
            if c.slot != 0
                && let Some(name) = crate::vehshop::part_name(c.hash)
            {
                named.entry(c.slot).or_default().push((name, c.hash));
            }
        }
        let map: std::collections::HashMap<u32, Vec<u32>> = named
            .into_iter()
            .map(|(slot, mut list)| {
                list.sort_unstable();
                list.truncate(MOST);
                (slot, list.into_iter().map(|(_, h)| h).collect())
            })
            .collect();
        let map = std::sync::Arc::new(map);
        // An empty walk is tried again at the next car.
        if !map.is_empty() {
            *cached = Some(map.clone());
        }
        map
    }

    /// A random part in every looks slot the car lists.
    unsafe fn vshop_random_look(&self, frame: u64) {
        let picks: Vec<(u32, u32)> = {
            let shared = crate::vehshop::SHARED.lock().unwrap_or_else(|e| e.into_inner());
            let mut seed = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            shared
                .slots
                .iter()
                .zip(shared.parts.iter())
                .filter(|(slot, parts)| {
                    // Wheels, paint, body, lights: the looks groups.
                    crate::vehshop::slot_info(**slot).is_some_and(|(g, _)| (1..=4).contains(&g))
                        && !parts.is_empty()
                })
                .map(|(&slot, parts)| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    (slot, parts[(seed % parts.len() as u64) as usize])
                })
                .collect()
        };
        for (slot, item) in picks {
            // SAFETY: forwarded from this method's contract.
            unsafe { self.vshop_fit(slot, item, frame) };
        }
    }

    /// Remembers what a slot wears before the shop changes it — once a
    /// slot: the original is what Back to Stock means.
    fn vshop_remember(&self, veh: [u64; 2], slot: u32, item: u32) {
        let mut car = VSHOP_STOCK_CAR.lock().unwrap_or_else(|e| e.into_inner());
        if *car != veh {
            *car = veh;
            VSHOP_STOCK.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
        drop(car);
        let mut stock = VSHOP_STOCK.lock().unwrap_or_else(|e| e.into_inner());
        if !stock.iter().any(|(s, _)| *s == slot) {
            stock.push((slot, item));
        }
    }

    /// One fit, the mod shop's way: what's there off first, the new one
    /// on, the check queued.
    #[allow(unused_unsafe)]
    /// Turns the car into one of its factory versions: the preset's
    /// kit, parts and livery at once, the game's own routine — the
    /// way the game itself builds a police Lowline from the plain
    /// one. A bodyless preset is watched so the body goes back on.
    #[allow(unused_unsafe)]
    unsafe fn vshop_apply_preset(&self, preset: u32, frame: u64) {
        let Some(veh) = (unsafe { self.vshop_vehicle() }) else {
            return;
        };
        // SAFETY: as above.
        let bodyless = PRESET_BODYLESS.iter().any(|(p, _)| *p == preset);
        let mut before = Vec::new();
        if bodyless {
            if let Some(info) = unsafe { self.vshop_info(veh) } {
                before = crate::game::vehmods::parts(&info);
            }
        }
        // SAFETY: as above; the preset is one of the model's own.
        let _ = unsafe { self.native(VSHOP_PRESET_APPLY, &[veh[0], veh[1], u64::from(preset)]) };
        *VSHOP_PRESET_JOB.lock().unwrap_or_else(|e| e.into_inner()) = Some(PresetJob {
            veh,
            preset,
            before,
            at: frame,
        });
        // The kit and the parts change with the version: the car is
        // read again so the pages show the new truth.
        VSHOP_INSPECTED_AT.store(0, Ordering::Relaxed);
        crate::vehshop::ask(crate::vehshop::Request::Inspect);
    }

    unsafe fn vshop_fit(&self, slot: u32, item: u32, frame: u64) {
        let Some(veh) = (unsafe { self.vshop_vehicle() }) else {
            return;
        };
        let cur = unsafe {
            self.native(VSHOP_GET_SLOT, &[veh[0], veh[1], u64::from(slot)])
        }
        .map(|r| r[0] as u32)
        .unwrap_or(0);
        let cur = if cur == slot { 0 } else { cur };
        self.vshop_remember(veh, slot, cur);
        if cur == item {
            return;
        }
        if cur != 0 {
            // SAFETY: as above.
            let _ = unsafe { self.native(VSHOP_REMOVE, &[veh[0], veh[1], u64::from(cur)]) };
        }
        // SAFETY: as above; the fit's third cell is the zero their
        // notes describe.
        let _ = unsafe { self.native(VSHOP_FIT, &[veh[0], veh[1], u64::from(item), 0]) };
        VSHOP_PENDING.lock().unwrap_or_else(|e| e.into_inner()).push((veh, slot, item, frame + 24, false));
    }

    /// Takes off what a slot wears.
    #[allow(unused_unsafe)]
    unsafe fn vshop_remove(&self, slot: u32, frame: u64) {
        let Some(veh) = (unsafe { self.vshop_vehicle() }) else {
            return;
        };
        let cur = unsafe {
            self.native(VSHOP_GET_SLOT, &[veh[0], veh[1], u64::from(slot)])
        }
        .map(|r| r[0] as u32)
        .unwrap_or(0);
        if cur == 0 || cur == slot {
            return;
        }
        self.vshop_remember(veh, slot, cur);
        // SAFETY: as above.
        let _ = unsafe { self.native(VSHOP_REMOVE, &[veh[0], veh[1], u64::from(cur)]) };
        let _ = frame;
    }

    /// Full Upgrade: in every performance slot, the highest Stage or
    /// Level the parts' names say — the last listed only when the
    /// names don't. The looks are not touched (Kerosene's rule).
    #[allow(unused_unsafe)]
    unsafe fn vshop_full_upgrade(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives and the pools as the ticks above use them; the
        // per-call contracts are the comments inside.
        unsafe {
            // The performance slots by name: the generated table's group 0.
            let shared = crate::vehshop::SHARED.lock().unwrap_or_else(|e| e.into_inner());
            let mut jobs = Vec::new();
            for (idx, &slot) in shared.slots.iter().enumerate() {
                let is_perf = crate::vehshop::slot_info(slot)
                    .map(|(g, _)| g == 0)
                    .unwrap_or(false);
                if !is_perf {
                    continue;
                }
                let Some(parts) = shared.parts.get(idx) else {
                    continue;
                };
                if parts.is_empty() {
                    continue;
                }
                // The highest stage by name: "Stage 3" beats "Stage 2",
                // "Level 4" beats both lower ones; no number at all means
                // the list's own order speaks.
                let mut best: Option<(i64, usize)> = None;
                for (i, p) in parts.iter().enumerate() {
                    let name = crate::vehshop::part_name(*p).unwrap_or("");
                    let mut stage = -1i64;
                    for key in ["Stage ", "Level ", "stage ", "level "] {
                        if let Some(pos) = name.find(key) {
                            let digits: String = name[pos + key.len()..]
                                .chars()
                                .take_while(|c| c.is_ascii_digit())
                                .collect();
                            if let Ok(n) = digits.parse::<i64>() {
                                stage = n;
                            }
                        }
                    }
                    let score = if stage >= 0 { stage } else { i as i64 };
                    if best.map_or(true, |(b, _)| score > b) {
                        best = Some((score, i));
                    }
                }
                if let Some((_, i)) = best {
                    jobs.push((slot, parts[i]));
                }
            }
            let total = jobs.len();
            drop(shared);
            let mut done = 0;
            for (slot, item) in jobs {
                unsafe { self.vshop_fit(slot, item, frame) };
                done += 1;
            }
            log(&format!("mod shop: full upgrade — {done} of {total} performance slots fitting"));
    
        }
    }

    /// Back to Stock: everything the shop changed, back as it was.
    #[allow(unused_unsafe)]
    unsafe fn vshop_back_to_stock(&self, frame: u64) {
        let Some(veh) = (unsafe { self.vshop_vehicle() }) else {
            return;
        };
        let car = *VSHOP_STOCK_CAR.lock().unwrap_or_else(|e| e.into_inner());
        if car != veh {
            log("mod shop: nothing remembered for this car");
            return;
        }
        let stock = VSHOP_STOCK.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let n = stock.len();
        for (slot, item) in stock {
            if item != 0 {
                unsafe { self.vshop_fit(slot, item, frame) };
            } else {
                unsafe { self.vshop_remove(slot, frame) };
            }
        }
        // The memory is spent: a second press is not a time machine.
        VSHOP_STOCK.lock().unwrap_or_else(|e| e.into_inner()).clear();
        log(&format!("mod shop: back to stock — {n} slots restored"));
    }

    /// The player's own handle and position for the sandbox's scans.
    unsafe fn sbx_me(&self) -> Option<([u64; 2], [f32; 3])> {
        // SAFETY: forwarded from this function's contract.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
            .ok()
            .filter(|r| r[0] != 0)?;
        let ped_ptr = mem::read_u64(self.base + LOCAL_PED_RVA)
            .filter(|&p| mem::plausible_ptr(p as usize))? as usize;
        let at = self.entity_pos(ped_ptr)?;
        Some(([me[0], me[1]], at))
    }

    /// The dash (Kerosene's, simplified): the line ahead is probed —
    /// stopped 0.6 m before a wall — and the player (or his vehicle)
    /// is moved there in one step.
    unsafe fn sbx_dash(&self) {
        let Some((me, at)) = (unsafe { self.sbx_me() }) else {
            return;
        };
        let Some((_, dir)) = (unsafe { self.sbx_cam() }) else {
            return;
        };
        let range = 12.0f32;
        let to = [
            at[0] + dir[0] * range,
            at[1] + dir[1] * range,
            at[2] + dir[2] * range,
        ];
        // SAFETY: as above.
        let hit = unsafe { self.sbx_probe(at, to) };
        let dist = hit
            .map(|(end, _)| {
                let d = sub3(end, at);
                (dot3(d, d).sqrt() - 0.6).max(0.0)
            })
            .unwrap_or(range);
        let dest = [
            at[0] + dir[0] * dist,
            at[1] + dir[1] * dist,
            at[2] + dir[2] * dist + 0.3,
        ];
        // In a vehicle the vehicle moves and keeps its speed; on foot
        // the ped does.
        // SAFETY: as above; the coords' slots: position, no axis
        // offsets, alive flags off.
        let target = unsafe { self.native(GET_VEHICLE_PED_IS_IN, &[me[0], me[1], 0]) }
            .ok()
            .filter(|r| r[0] != 0)
            .map(|r| [r[0], r[1]])
            .unwrap_or(me);
        let (xb, yb) = (dest[0].to_bits(), dest[1].to_bits());
        let _ = unsafe {
            self.native(
                SET_ENTITY_COORDS_NO_OFFSET_SBX,
                &[
                    target[0],
                    target[1],
                    u64::from(xb) | (u64::from(yb) << 32),
                    u64::from(dest[2].to_bits()),
                    0,
                    0,
                    0,
                ],
            )
        };
        log("sandbox: dash");
    }

    /// The ejector seat: out of the vehicle and straight up. The
    /// vehicle keeps whatever it was doing.
    unsafe fn sbx_eject(&self) {
        let Some((me, at)) = (unsafe { self.sbx_me() }) else {
            return;
        };
        let Some(veh) = (unsafe { self.native(GET_VEHICLE_PED_IS_IN, &[me[0], me[1], 0]) })
            .ok()
            .filter(|r| r[0] != 0)
        else {
            return;
        };
        let _ = veh;
        // SAFETY: as above; up twelve metres, then the velocity carries
        // the arc.
        let up = [at[0], at[1], at[2] + 3.0];
        let _ = unsafe {
            self.native(
                SET_ENTITY_COORDS_NO_OFFSET_SBX,
                &[
                    me[0],
                    me[1],
                    u64::from(up[0].to_bits()) | (u64::from(up[1].to_bits()) << 32),
                    u64::from(up[2].to_bits()),
                    0,
                    0,
                    0,
                ],
            )
        };
        let _ = unsafe {
            self.native(
                SET_ENTITY_VELOCITY,
                &[me[0], me[1], 0, u64::from(18.0f32.to_bits())],
            )
        };
        log("sandbox: ejector seat");
    }

    /// Gravity Inverter and Low-Gravity Cars (Kerosene's, ported to the
    /// pools' scan): the inverter's entities lose their gravity and
    /// float up to a ceiling — the scan refreshes twice a second, the
    /// push is every frame's small lift. Off hands the gravity back in
    /// one pass. Low-gravity cars keep a share of gravity as a push
    /// down, so they float over bumps.
    #[allow(unused_unsafe)]
    unsafe fn sbx_gravity_tick(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives and the pools as the ticks above use them; the
        // per-call contracts are the comments inside.
        unsafe {
            let inverter = SBX_INVERTER.load(Ordering::Relaxed);
            if inverter {
                // The scan, twice a second.
                if frame.is_multiple_of(30) {
                    if let Some((_, at)) = self.sbx_me() {
                        let mut lifted = SBX_LIFTED.lock().unwrap_or_else(|e| e.into_inner());
                        for (e, pos, _) in unsafe { self.sbx_scan(at, 30.0, true, true) } {
                            if !lifted.iter().any(|(a, b, _)| *a == e[0] && *b == e[1]) {
                                // SAFETY: as above.
                                let _ = unsafe { self.native(SET_ENTITY_HAS_GRAVITY, &[e[0], e[1], 0]) };
                                lifted.push((e[0], e[1], pos[2]));
                            }
                        }
                    }
                }
                // The lift, every frame a small one: below the ceiling the
                // entity floats up, at the ceiling it stays.
                {
                    let lifted = SBX_LIFTED.lock().unwrap_or_else(|e| e.into_inner());
                    for &(a, b, taken) in lifted.iter() {
                        let _ = taken;
                        // SAFETY: as above.
                        unsafe { self.sbx_push([a, b], 0.0, 0.0, 2.2) };
                    }
                }
            } else if frame.is_multiple_of(30) {
                // Off: gravity back wherever it was taken, the list emptied
                // once restored.
                let mut lifted = SBX_LIFTED.lock().unwrap_or_else(|e| e.into_inner());
                if !lifted.is_empty() {
                    for &(a, b, _) in lifted.iter() {
                        let _ = unsafe { self.native(SET_ENTITY_HAS_GRAVITY, &[a, b, 1]) };
                    }
                    lifted.clear();
                }
            }
            // Low-Gravity Cars: the game's gravity off, a quarter of it
            // back as a push down — vehicles float over the bumps instead
            // of flying off.
            if SBX_LOWGRAV.load(Ordering::Relaxed) {
                if frame.is_multiple_of(30) {
                    if let Some((_, at)) = self.sbx_me() {
                        let mut low = SBX_LOWGRAV_SET.lock().unwrap_or_else(|e| e.into_inner());
                        for (e, _, _) in unsafe { self.sbx_scan(at, 40.0, false, true) } {
                            if !low.iter().any(|&(a, b)| a == e[0] && b == e[1]) {
                                // SAFETY: as above.
                                let _ = unsafe { self.native(SET_ENTITY_HAS_GRAVITY, &[e[0], e[1], 0]) };
                                low.push((e[0], e[1]));
                            }
                        }
                    }
                }
                // 9.8 x 0.25 x 3 frames' worth every third frame (the
                // notes' calibration: a frame's push of K is K m/s).
                if frame.is_multiple_of(3) {
                    let low = SBX_LOWGRAV_SET.lock().unwrap_or_else(|e| e.into_inner());
                    for &(a, b) in low.iter() {
                        // SAFETY: as above.
                        unsafe { self.sbx_push([a, b], 0.0, 0.0, -7.35) };
                    }
                }
            } else if frame.is_multiple_of(30) {
                let mut low = SBX_LOWGRAV_SET.lock().unwrap_or_else(|e| e.into_inner());
                if !low.is_empty() {
                    for &(a, b) in low.iter() {
                        let _ = unsafe { self.native(SET_ENTITY_HAS_GRAVITY, &[a, b, 1]) };
                    }
                    low.clear();
                }
            }
    
        }
    }

    /// Chain Explosions: twice a second, a burning wreck next to a
    /// sound vehicle sets the vehicle off — the dead are not re-lit.
    unsafe fn sbx_chain_tick(&self) {
        let Some((_, at)) = (unsafe { self.sbx_me() }) else {
            return;
        };
        let scanned = unsafe { self.sbx_scan(at, 60.0, false, true) };
        let dead: Vec<[f32; 3]> = scanned
            .iter()
            .filter(|(e, _, _)| {
                // SAFETY: as above.
                unsafe { self.native(IS_ENTITY_DEAD, &[e[0], e[1]]) }
                    .is_ok_and(|r| r[0] != 0)
            })
            .map(|(_, pos, _)| *pos)
            .collect();
        if dead.is_empty() {
            return;
        }
        for (e, pos, _) in scanned {
            // SAFETY: as above.
            if unsafe { self.native(IS_ENTITY_DEAD, &[e[0], e[1]]) }
                .is_ok_and(|r| r[0] != 0)
            {
                continue;
            }
            let near_wreck = dead.iter().any(|dpos| {
                let d = sub3(pos, *dpos);
                dot3(d, d) < 8.0 * 8.0
            });
            if near_wreck {
                // Six cells — vehicle, audible, invisible, the
                // instigator entity pair the native reads last.
                let _ = unsafe { self.native(EXPLODE_VEHICLE, &[e[0], e[1], 1, 0, 0, 0]) };
                log("sandbox: chain explosion");
            }
        }
    }

    /// Explosive / incendiary rounds (chiev-vi's way): while you shoot,
    /// an explosion or a fire where the camera's line hits, else on what
    /// you aim at. Nothing lands within four metres of you.
    unsafe fn shot_rounds_tick(&self, frame: u64, explosive: bool, fire: bool) {
        static LAST: AtomicU64 = AtomicU64::new(0);
        // SAFETY: forwarded from this function's contract.
        let Some((me, mine)) = (unsafe { self.sbx_me() }) else {
            return;
        };
        // SAFETY: as above; the ped's reference.
        let shooting = unsafe { self.native(IS_PED_SHOOTING, &[me[0], me[1]]) }
            .is_ok_and(|r| r[0] & 0xFF != 0);
        if !shooting || frame < LAST.load(Ordering::Relaxed) + 4 {
            return;
        }
        LAST.store(frame, Ordering::Relaxed);
        // SAFETY: as above.
        let at = match unsafe { self.sbx_camera_hit(300.0) } {
            Some((at, _)) => at,
            None => {
                let mut aimed = Out([0u64; 2]);
                // SAFETY: as above; the buffer lives through both calls.
                let found = unsafe {
                    self.native(GET_PLAYER_INDEX, &[]).is_ok_and(|p| {
                        self.native(GET_ENTITY_FREE_AIMING_AT, &[p[0], aimed.as_mut_ptr() as u64])
                            .is_ok_and(|r| r[0] & 0xFF != 0)
                    })
                };
                if !found || aimed[0] == 0 {
                    return;
                }
                // SAFETY: as above.
                let Ok(c) = (unsafe { self.native(GET_ENTITY_COORDS, &[aimed[0], aimed[1], 0]) }) else {
                    return;
                };
                [
                    f32::from_bits(c[0] as u32),
                    f32::from_bits((c[0] >> 32) as u32),
                    f32::from_bits(c[1] as u32),
                ]
            }
        };
        let d = sub3(at, mine);
        if !valid_pos(at) || dot3(d, d) < 4.0 * 4.0 {
            return;
        }
        let xy = u64::from(at[0].to_bits()) | (u64::from(at[1].to_bits()) << 32);
        let z = u64::from(at[2].to_bits());
        let one = u64::from(1.0f32.to_bits());
        if explosive {
            // SAFETY: as above; type 2, audible, visible, half a shake.
            let _ = unsafe {
                self.native(ADD_EXPLOSION, &[xy, z, 2, one, 1, 0, u64::from(0.5f32.to_bits())])
            };
        }
        if fire {
            // SAFETY: as above; the fire trail's call, the same six cells.
            let _ = unsafe {
                self.native(START_SCRIPT_FIRE, &[xy, z, u64::from(25.0f32.to_bits()), 0, one, 0])
            };
        }
    }

    /// The guns (Kerosene's gunTick): a shot while a mode is on hits
    /// what the camera's line hits — the entity version of wherever
    /// you point. Cooldown a quarter second.
    #[allow(unused_unsafe)]
    unsafe fn sbx_gun_tick(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives and the pools as the ticks above use them; the
        // per-call contracts are the comments inside.
        unsafe {
            // The ragdoll gun's downed peds: their health given back while
            // they are down, the tasks cleared when the time comes so they
            // stand up again.
            {
                let mut downed = SBX_DOWNED.lock().unwrap_or_else(|e| e.into_inner());
                let mut keep = Vec::with_capacity(downed.len());
                for &(a, b, hp, up) in downed.iter() {
                    // SAFETY: as above.
                    let alive = unsafe { self.native(IS_PED_DEAD_OR_DYING, &[a, b, 1]) }
                        .is_ok_and(|r| r[0] == 0);
                    if alive && frame < up {
                        let hp_now = unsafe { self.native(GET_ENTITY_HEALTH, &[a, b]) }
                            .map(|r| r[0])
                            .unwrap_or(0);
                        if hp_now < hp && hp_now <= 10 {
                            // Seven cells — entity, the health, the
                            // instigator entity (empty), two bools.
                            let _ = unsafe { self.native(SET_ENTITY_HEALTH, &[a, b, hp, 0, 0, 0, 0]) };
                        }
                        keep.push((a, b, hp, up));
                    } else if alive {
                        let _ = unsafe { self.native(CLEAR_PED_TASKS, &[a, b, 0, 0]) };
                    }
                }
                *downed = keep;
            }
            // Every frame: IS_PED_SHOOTING is only true on the shot's own
            // frame, and most shots fell between two looks.
            static LAST_SHOT_FRAME: AtomicU64 = AtomicU64::new(0);
            let mode = SBX_GUN.load(Ordering::Relaxed);
            let Some((me, _)) = self.sbx_me() else {
                return;
            };
            // SAFETY: as above.
            let shooting = unsafe { self.native(IS_PED_SHOOTING, &[me[0], me[1]]) }
                .is_ok_and(|r| r[0] != 0);
            if !shooting {
                return;
            }
            let last = LAST_SHOT_FRAME.load(Ordering::Relaxed);
            if frame < last + 15 {
                return;
            }
            LAST_SHOT_FRAME.store(frame, Ordering::Relaxed);
            // Kerosene's order: the camera's own line first — a probe
            // that found nothing is not a miss of the shot. Modes that
            // only need the way you look (money, vehicle) fire at the
            // sky too: the impact falls back forty metres out.
            let hit = unsafe { self.sbx_camera_hit(300.0) };
            let (at, probe_ent) = match hit {
                Some((at, ent)) => (at, ent),
                None => {
                    let Some((cam, fwd)) = (unsafe { self.sbx_cam() }) else {
                        return;
                    };
                    (
                        [
                            cam[0] + fwd[0] * 40.0,
                            cam[1] + fwd[1] * 40.0,
                            cam[2] + fwd[2] * 40.0,
                        ],
                        [0, 0],
                    )
                }
            };
            // Kerosene's shotEntity: the probe's miss falls back to
            // the entity the aim itself is on — a probe that found sky
            // or a wall behind the target is not a miss of the target.
            let mut ent = probe_ent;
            if ent[0] == 0 && mode != 5 && mode != 8 {
                let aimed = unsafe {
                    let player = self.native(GET_PLAYER_INDEX, &[]).ok();
                    let mut buf = Out([0u64; 2]);
                    let ok = player.is_some_and(|player| {
                        self.native(
                            GET_ENTITY_FREE_AIMING_AT,
                            &[player[0], buf.as_mut_ptr() as u64],
                        )
                        .is_ok_and(|r| r[0] != 0)
                    });
                    if ok && buf[0] != 0 { Some(buf.0) } else { None }
                };
                if let Some(found) = aimed {
                    ent = found;
                }
            }
            // The money gun only needs the spot — the other guns need
            // the thing the shot hit.
            if ent[0] == 0 && mode != 5 && mode != 8 {
                return;
            }
            match mode {
                1 => {
                    // Freeze gun: shoot again to let go.
                    let mut frozen = SBX_FROZEN_TARGETS.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(pos) = frozen.iter().position(|&(a, b)| a == ent[0] && b == ent[1]) {
                        frozen.remove(pos);
                        // SAFETY: as above.
                        let _ = unsafe { self.native(FREEZE_ENTITY_POSITION, &[ent[0], ent[1], 0]) };
                    } else {
                        frozen.push((ent[0], ent[1]));
                        let _ = unsafe { self.native(FREEZE_ENTITY_POSITION, &[ent[0], ent[1], 1]) };
                    }
                }
                2 => {
                    // Gravity gun: the target floats up for a while.
                    // SAFETY: as above.
                    let _ = unsafe { self.native(SET_ENTITY_HAS_GRAVITY, &[ent[0], ent[1], 0]) };
                    unsafe { self.sbx_push(ent, 0.0, 0.0, 8.0) };
                    SBX_GUN_RESTORE.lock().unwrap_or_else(|e| e.into_inner()).push((ent[0], ent[1], frame + 240));
                }
                3 => {
                    // Ragdoll gun: knocked out, the health the knockout
                    // takes given back while down.
                    // SAFETY: as above.
                    let is_ped = unsafe { self.native(IS_ENTITY_A_PED, &[ent[0], ent[1]]) }
                        .is_ok_and(|r| r[0] != 0);
                    if is_ped {
                        let hp = unsafe { self.native(GET_ENTITY_HEALTH, &[ent[0], ent[1]]) }
                            .map(|r| r[0])
                            .unwrap_or(100);
                        let _ = unsafe { self.native(SET_PED_CAN_RAGDOLL_SBX, &[ent[0], ent[1], 1]) };
                        let _ = unsafe { self.native(TASK_KNOCKED_OUT, &[ent[0], ent[1], 0, 0]) };
                        SBX_DOWNED.lock().unwrap_or_else(|e| e.into_inner()).push((ent[0], ent[1], hp, frame + 180));
                    }
                }
                8 => {
                    // Vehicle gun: a vehicle made ahead of the camera
                    // and thrown the way it looks. The spawn machine
                    // takes a few frames, so a shot is a launch order,
                    // not a projectile — the rate the machine can do.
                    let busy = VEH_SPAWN_JOBS.lock().unwrap_or_else(|e| e.into_inner()).len();
                    if busy < 2 {
                        if let Some((cam, fwd)) = unsafe { self.sbx_cam() } {
                            let keys: Vec<u64> = crate::vehicles::VEHICLES
                                .iter()
                                .filter(|v| v.kind != "Boats" && v.kind != "Trailers & Trains")
                                .map(|v| crate::peds::model_key(v.model))
                                .filter(|&k| !vehicle_model_broken(k))
                                .collect();
                            if !keys.is_empty() {
                                let (r1, _) = sbx_random01(frame, 0xBE61);
                                let key = keys[(r1 * keys.len() as f32) as usize % keys.len()];
                                // Nine metres ahead of the camera: clear
                                // of you and of your vehicle (their own
                                // distance).
                                let pos = [
                                    cam[0] + fwd[0] * 9.0,
                                    cam[1] + fwd[1] * 9.0,
                                    cam[2] + fwd[2] * 9.0,
                                ];
                                let heading = (-fwd[0]).atan2(fwd[1]);
                                self.post_vehicle_spawn(key, pos, heading, frame, 1, fwd, 55.0);
                            }
                        }
                    }
                }
                6 => {
                    // Slingshot gun (chiev-vi's numbers): the target is
                    // thrown along the camera's own direction, fifty-five
                    // metres a second, the up part clamped so a level aim
                    // still lifts it clear of the ground.
                    let Some((_, fwd)) = (unsafe { self.sbx_cam() }) else {
                        return;
                    };
                    let vz = (fwd[2] * 55.0 + 12.0).clamp(4.0, 48.0);
                    let vxy = u64::from((fwd[0] * 55.0).to_bits()) | (u64::from((fwd[1] * 55.0).to_bits()) << 32);
                    let _ = unsafe { self.native(SET_ENTITY_VELOCITY, &[ent[0], ent[1], vxy, u64::from(vz.to_bits())]) };
                }
                7 => {
                    // Teleport to what you shoot: once a second at most —
                    // a burst is many frames of shooting. The move goes
                    // through the warp machinery, never a direct write:
                    // the game's own job-pending hang is its lesson.
                    static LAST_TP: AtomicU64 = AtomicU64::new(0);
                    let last = LAST_TP.load(Ordering::Relaxed);
                    if frame > last + 60 {
                        LAST_TP.store(frame, Ordering::Relaxed);
                        if let Ok(here) = unsafe { self.native(GET_ENTITY_COORDS, &[ent[0], ent[1], 0]) } {
                            let x = f32::from_bits(here[0] as u32);
                            let y = f32::from_bits((here[0] >> 32) as u32);
                            let z = f32::from_bits(here[1] as u32);
                            ask(Request::Warp {
                                to: [x, y, z + 1.0],
                                relative: false,
                                frames: 1,
                            });
                        }
                    }
                }
                5 => {
                    // Money gun: cash where the shot lands, backed off
                    // the surface a little toward the camera (Kerosene's
                    // own distance math is the probe's already); the
                    // create machine does the rest over the next frames.
                    let mut q = MONEY_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                    if q.len() < 8 {
                        q.push_back(at);
                    }
                }
                _ => {
                    // Delete gun: the game's own delete, after the entity
                    // is made the script's so the call accepts it.
                    // SAFETY: as above.
                    let _ = unsafe { self.native(SET_ENTITY_AS_MISSION_ENTITY, &[ent[0], ent[1], 1, 1]) };
                    let mut e = Out(ent);
                    let _ = unsafe {
                        self.native(
                            DELETE_ENTITY_NATIVE,
                            &[e.as_mut_ptr() as u64, 0],
                        )
                    };
                    log("sandbox: deleted");
                }
            }
            // The gravity gun's restore passes.
            let mut restore = SBX_GUN_RESTORE.lock().unwrap_or_else(|e| e.into_inner());
            let mut keep = Vec::with_capacity(restore.len());
            for &(a, b, until) in restore.iter() {
                if frame >= until {
                    let _ = unsafe { self.native(SET_ENTITY_HAS_GRAVITY, &[a, b, 1]) };
                } else {
                    keep.push((a, b, until));
                }
            }
            *restore = keep;
    
        }
    }

    /// The zombie mode (Kerosene's sandbox): the peds around are split
    /// once each — half turn (fists only, always fights, every other
    /// event blocked) and go after the nearest ped that didn't, or you;
    /// the others are left to run. One pass a second, forty at most.
    #[allow(unused_unsafe)]
    unsafe fn sbx_zombie_tick(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives as the ticks above use them.
        unsafe {
            if ZOMBIE_CLEAR.swap(false, Ordering::Relaxed) {
                // Off: every turned ped is let go — the events unblocked,
                // the combat tasks cleared (Kerosene's stopZombies).
                let mut seen = ZOMBIE_SEEN.lock().unwrap_or_else(|e| e.into_inner());
                for &(p, z) in seen.iter() {
                    if z && self.native(IS_PED_DEAD_OR_DYING, &[p[0], p[1], 1]).is_ok_and(|r| r[0] == 0) {
                        let _ = self.native(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[p[0], p[1], 0]);
                        let _ = self.native(CLEAR_PED_TASKS, &[p[0], p[1], 0, 0]);
                    }
                }
                seen.clear();
                return;
            }
            if !frame.is_multiple_of(24) {
                return;
            }
            let Some((me, mine)) = self.sbx_me() else {
                return;
            };
            let mut seen = ZOMBIE_SEEN.lock().unwrap_or_else(|e| e.into_inner());
            // The split once each: new peds in range join, half turned.
            for (e, _, _) in self.sbx_scan(mine, 60.0, true, false) {
                if seen.len() >= 40 {
                    break;
                }
                if self.native(IS_PED_A_PLAYER, &[e[0], e[1]]).is_ok_and(|r| r[0] != 0) {
                    continue;
                }
                if self.native(IS_PED_DEAD_OR_DYING, &[e[0], e[1], 1]).is_ok_and(|r| r[0] != 0) {
                    continue;
                }
                if seen.iter().any(|&(p, _)| p == e) {
                    continue;
                }
                let (r1, _) = sbx_random01(frame, e[0]);
                let z = r1 < 0.5;
                if z {
                    let fists = self
                        .native(GET_DEFAULT_UNARMED_WEAPON, &[e[0], e[1]])
                        .map(|r| r[0])
                        .unwrap_or(0);
                    if fists != 0 {
                        let _ = self.native(SET_CURRENT_PED_WEAPON, &[e[0], e[1], fists, 1, 0, 0, 0, 0]);
                    }
                    let _ = self.native(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[e[0], e[1], 1]);
                    // 46 always fights, 5 fights armed peds with the
                    // fists — Kerosene's own pair.
                    let _ = self.native(SET_PED_COMBAT_ATTRIBUTES, &[e[0], e[1], 46, 1]);
                    let _ = self.native(SET_PED_COMBAT_ATTRIBUTES, &[e[0], e[1], 5, 1]);
                }
                seen.push((e, z));
            }
            // The hunt: every zombie after the nearest unturned — or
            // you, when you're the closest thing it has.
            let snapshot: Vec<([u64; 2], bool)> = seen.iter().copied().collect();
            for (z, is_z) in snapshot.iter().copied() {
                if !is_z {
                    continue;
                }
                if self.native(IS_PED_DEAD_OR_DYING, &[z[0], z[1], 1]).is_ok_and(|r| r[0] != 0) {
                    continue;
                }
                let Ok(here) = self.native(GET_ENTITY_COORDS, &[z[0], z[1], 0]) else {
                    continue;
                };
                let zx = f32::from_bits(here[0] as u32);
                let zy = f32::from_bits((here[0] >> 32) as u32);
                let zz = f32::from_bits(here[1] as u32);
                let mut best =
                    ((zx - mine[0]).powi(2) + (zy - mine[1]).powi(2) + (zz - mine[2]).powi(2)).sqrt();
                let mut target = me;
                for (t, tz) in snapshot.iter().copied() {
                    if tz {
                        continue;
                    }
                    if self.native(IS_PED_DEAD_OR_DYING, &[t[0], t[1], 1]).is_ok_and(|r| r[0] != 0) {
                        continue;
                    }
                    let Ok(th) = self.native(GET_ENTITY_COORDS, &[t[0], t[1], 0]) else {
                        continue;
                    };
                    let tx = f32::from_bits(th[0] as u32);
                    let ty = f32::from_bits((th[0] >> 32) as u32);
                    let tz2 = f32::from_bits(th[1] as u32);
                    let d = ((zx - tx).powi(2) + (zy - ty).powi(2) + (zz - tz2).powi(2)).sqrt();
                    if d < best {
                        best = d;
                        target = t;
                    }
                }
                let fighting = self
                    .native(IS_PED_IN_COMBAT, &[z[0], z[1], target[0], target[1]])
                    .is_ok_and(|r| r[0] != 0);
                if !fighting && target[0] != 0 {
                    let _ = self.native(TASK_COMBAT_PED, &[z[0], z[1], target[0], target[1], 0, 0, 0, 0]);
                }
            }
        }
    }

    /// The rains' driver (Kerosene's sandbox): while a rain is on and
    /// its moment has come, one drop — a random model of the roster,
    /// a random spot in the forty metres around you, forty metres up.
    /// The create machine is the bottleneck, so the rate is a most.
    #[allow(unused_unsafe)]
    unsafe fn sbx_rain_tick(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives as the ticks above use them.
        unsafe {
            let car = RAIN_CAR_ON.load(Ordering::Relaxed);
            let ped = RAIN_PED_ON.load(Ordering::Relaxed);
            if !car && !ped {
                return;
            }
            let Some((_, at)) = self.sbx_me() else {
                return;
            };
            let busy = VEH_SPAWN_JOBS.lock().unwrap_or_else(|e| e.into_inner()).len()
                + SPAWN_JOBS.lock().unwrap_or_else(|e| e.into_inner()).len();
            if car && frame >= RAIN_CAR_NEXT.load(Ordering::Relaxed) && busy < 3 {
                RAIN_CAR_NEXT.store(frame + 30, Ordering::Relaxed);
                // A roster vehicle — never the boats nor the trailers,
                // they fall wrong (Kerosene's own exclusion).
                let keys: Vec<u64> = crate::vehicles::VEHICLES
                    .iter()
                    .filter(|v| v.kind != "Boats" && v.kind != "Trailers & Trains")
                    .map(|v| crate::peds::model_key(v.model))
                    .filter(|&k| !vehicle_model_broken(k))
                    .collect();
                if !keys.is_empty() {
                    let (r1, r2) = sbx_random01(frame, 0xCA12);
                    let (r3, r4) = sbx_random01(frame, 0xCA13);
                    let key = keys[(r1 * keys.len() as f32) as usize % keys.len()];
                    let ang = r2 * std::f32::consts::TAU;
                    let dist = 40.0 * r3.sqrt();
                    let heading = r4 * std::f32::consts::TAU - std::f32::consts::PI;
                    let pos = [at[0] + ang.cos() * dist, at[1] + ang.sin() * dist, at[2] + 40.0];
                    self.post_vehicle_spawn(key, pos, heading, frame, 0, [0.0; 3], 0.0);
                }
            }
            if ped && frame >= RAIN_PED_NEXT.load(Ordering::Relaxed) && busy < 3 {
                RAIN_PED_NEXT.store(frame + 30, Ordering::Relaxed);
                // Ambient people — the rain's own kind (animals fall
                // as well in theirs; the people read funnier).
                let keys: Vec<u64> = crate::peds::all()
                    .iter()
                    .filter(|m| {
                        m.category == "Ambient Male"
                            || m.category == "Ambient Female"
                            || m.category == "Gangs"
                            || m.category == "Service & Workers"
                    })
                    .map(|m| m.key)
                    .collect();
                if !keys.is_empty() {
                    let (r1, r2) = sbx_random01(frame, 0x9ED1);
                    let (r3, _) = sbx_random01(frame, 0x9ED2);
                    let key = keys[(r1 * keys.len() as f32) as usize % keys.len()];
                    let ang = r2 * std::f32::consts::TAU;
                    let dist = 40.0 * r3.sqrt();
                    let pos = [at[0] + ang.cos() * dist, at[1] + ang.sin() * dist, at[2] + 40.0];
                    Self::post_ped_spawn_at(key, 0, pos, frame, 5, false, true);
                }
            }
        }
    }

    /// The ground slam (Kerosene's sandbox): pressed in the air on
    /// foot — or armed during the jump's take-off — you are moved
    /// straight down each frame (a ped's velocity barely holds in the
    /// air, so the position itself moves), and where you land everything
    /// around is thrown away from you. No damage from the fall:
    /// invincible until half a second after the landing.
    #[allow(unused_unsafe)]
    unsafe fn sbx_slam_tick(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives as the ticks above use them.
        unsafe {
            // Armed during the take-off: the jump leaves the ground
            // within sixty frames or the arming lapses.
            let mut armed = SLAM_ARMED.load(Ordering::Relaxed);
            if armed == u64::MAX {
                armed = frame + 60;
                SLAM_ARMED.store(armed, Ordering::Relaxed);
            }
            if armed != 0 {
                if frame > armed {
                    SLAM_ARMED.store(0, Ordering::Relaxed);
                } else if let Some((me, _)) = self.sbx_me() {
                    let in_air = self.native(IS_ENTITY_IN_AIR, &[me[0], me[1]]).is_ok_and(|r| r[0] != 0)
                        || self.native(IS_PED_FALLING, &[me[0], me[1]]).is_ok_and(|r| r[0] != 0);
                    if in_air {
                        SLAM_ARMED.store(0, Ordering::Relaxed);
                        SLAM_STARTED.store(frame, Ordering::Relaxed);
                        if !SLAM_SAFE_ON.load(Ordering::Relaxed) {
                            SLAM_SAFE_ON.store(true, Ordering::Relaxed);
                            let _ = self.native(SET_ENTITY_INVINCIBLE, &[me[0], me[1], 1]);
                        }
                    }
                }
            }
            let started = SLAM_STARTED.load(Ordering::Relaxed);
            if started == 0 {
                // The safe landing's end: the invincibility comes off
                // half a second after the landing — never if god mode
                // holds it for itself, the god flag is the truth there.
                if SLAM_SAFE_ON.load(Ordering::Relaxed)
                    && frame > SLAM_SAFE_UNTIL.load(Ordering::Relaxed)
                    && SLAM_SAFE_UNTIL.load(Ordering::Relaxed) != 0
                {
                    SLAM_SAFE_ON.store(false, Ordering::Relaxed);
                    if GOD.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Some((me, _)) = self.sbx_me() {
                        let _ = self.native(SET_ENTITY_INVINCIBLE, &[me[0], me[1], 0]);
                    }
                }
                return;
            }
            let Some((me, at)) = self.sbx_me() else {
                SLAM_STARTED.store(0, Ordering::Relaxed);
                return;
            };
            // The floor under you — the spawn snap's own query, asked
            // for from high above so the height never looks under the
            // map.
            let mut ground = Out([0u64; 2]);
            let mut normal = Out([0u64; 2]);
            let hit = self.native(
                GET_GROUND_Z_AND_NORMAL,
                &[
                    u64::from(at[0].to_bits()) | (u64::from(at[1].to_bits()) << 32),
                    3000.0f32.to_bits() as u64,
                    std::ptr::from_mut(&mut ground).cast::<u8>() as usize as u64,
                    std::ptr::from_mut(&mut normal).cast::<u8>() as usize as u64,
                ],
            );
            let gz = f32::from_bits(ground[1] as u32);
            let floor_near = hit.is_ok() && gz.is_finite() && gz.abs() > 0.01 && gz.abs() < 1.0e5;
            let landing = floor_near && at[2] - gz < 1.3;
            let in_air = self.native(IS_ENTITY_IN_AIR, &[me[0], me[1]]).is_ok_and(|r| r[0] != 0);
            let elapsed = frame.wrapping_sub(started);
            if landing || (elapsed > 18 && !in_air) || elapsed > 360 {
                SLAM_STARTED.store(0, Ordering::Relaxed);
                SLAM_SAFE_UNTIL.store(frame + 36, Ordering::Relaxed);
                // Everything around the landing is thrown away — the
                // slam's own strength and up-share (Kerosene: 50, 0.5
                // over 12 m). The scan already excludes you and your
                // vehicle.
                for (e, ent_at, d) in self.sbx_scan(at, 12.0, true, true) {
                    self.sbx_push_away(e, ent_at, at, 12.0, d, 50.0, 0.5);
                }
                // The look of it: the one shake that moves the camera.
                let _ = self.native(
                    SHAKE_GAMEPLAY_CAM,
                    &[u64::from(joaat("JOLT_SHAKE")), 1.5f32.to_bits() as u64],
                );
                log("sandbox: ground slam landed");
            } else {
                // Moved down each frame — a ped's velocity barely holds
                // in the air — never below a metre over the floor.
                let step = 40.0 / 60.0;
                let mut z = at[2] - step;
                if floor_near {
                    z = z.max(gz + 1.0);
                }
                let xym = u64::from(at[0].to_bits()) | (u64::from(at[1].to_bits()) << 32);
                let _ = self.native(
                    SET_ENTITY_COORDS_NO_OFFSET,
                    &[me[0], me[1], xym, u64::from(z.to_bits()), 0, 0, 0, u64::from((-1.0f32).to_bits())],
                );
                let vel_xy = u64::from(0.0f32.to_bits()) | (u64::from(0.0f32.to_bits()) << 32);
                let _ = self.native(
                    SET_ENTITY_VELOCITY,
                    &[me[0], me[1], vel_xy, u64::from((-40.0f32).to_bits())],
                );
            }
        }
    }

    /// The tornado (Kerosene's physics; the smoke spiral is the
    /// particle part): a wander point near the player, what it reaches
    /// is pulled in, spun around, lifted and thrown out at the top.
    #[allow(unused_unsafe)]
    unsafe fn sbx_tornado_tick(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives and the pools as the ticks above use them; the
        // per-call contracts are the comments inside.
        unsafe {
            let Some((_, at)) = self.sbx_me() else {
                return;
            };
            {
                let mut state = SBX_TORNADO_AT.lock().unwrap_or_else(|e| e.into_inner());
                if state.3 == 0 {
                    // Placed ahead of the player the first time.
                    state.0 = at[0] + 20.0;
                    state.1 = at[1];
                    state.2 = at[2];
                    state.3 = 1;
                }
                // The wander: a slow drift around the player.
                if frame.is_multiple_of(90) {
                    let (r1, r2) = sbx_random01(frame, 0x70E4);
                    state.0 = at[0] + (r1 - 0.5) * 60.0;
                    state.1 = at[1] + (r2 - 0.5) * 60.0;
                    state.2 = at[2];
                }
                let center = [state.0, state.1, state.2];
                for (e, pos, dist) in unsafe { self.sbx_scan(center, 14.0, true, true) } {
                    // In toward the middle, around it, and up — the funnel.
                    let inward = (14.0 - dist) / 14.0;
                    let (mut dx, mut dy) = (center[0] - pos[0], center[1] - pos[1]);
                    let l = (dx * dx + dy * dy).sqrt().max(0.1);
                    dx /= l;
                    dy /= l;
                    // SAFETY: as above.
                    unsafe {
                        self.sbx_push(
                            e,
                            dx * 6.0 * inward - dy * 10.0 * inward,
                            dy * 6.0 * inward + dx * 10.0 * inward,
                            4.0 * inward + 2.0,
                        )
                    };
                }
            }
    
        }
    }

    /// The black hole: a point ahead of the camera that pulls
    /// everything in; what reaches the core is swallowed.
    unsafe fn sbx_hole_tick(&self, frame: u64) {
        if frame.is_multiple_of(90) {
            // Re-anchored ahead of the camera now and then.
            if let Some((hit, _)) = unsafe { self.sbx_camera_hit(80.0) } {
                *SBX_HOLE_AT.lock().unwrap_or_else(|e| e.into_inner()) = (hit[0], hit[1], hit[2] + 1.0);
            }
        }
        let (hx, hy, hz) = *SBX_HOLE_AT.lock().unwrap_or_else(|e| e.into_inner());
        if hx == 0.0 && hy == 0.0 {
            return;
        }
        let center = [hx, hy, hz];
        for (e, pos, dist) in unsafe { self.sbx_scan(center, 25.0, true, true) } {
            if dist < 1.6 {
                // Swallowed: the core deletes what reaches it — never the
                // game's own story ones (Kerosene's rule): a mission's
                // ped or car, the other lead, stays at the core.
                // SAFETY: as above.
                if unsafe { self.native(IS_ENTITY_A_MISSION_ENTITY, &[e[0], e[1]]) }
                    .is_ok_and(|r| r[0] & 0xFF != 0)
                {
                    continue;
                }
                // SAFETY: as above.
                let _ = unsafe { self.native(SET_ENTITY_AS_MISSION_ENTITY, &[e[0], e[1], 1, 1]) };
                let mut ee = Out(e);
                let _ = unsafe { self.native(DELETE_ENTITY_NATIVE, &[ee.as_mut_ptr() as u64, 0]) };
                continue;
            }
            let (mut dx, mut dy, mut dz) = (center[0] - pos[0], center[1] - pos[1], center[2] - pos[2]);
            let l = (dx * dx + dy * dy + dz * dz).sqrt().max(0.1);
            dx /= l;
            dy /= l;
            dz /= l;
            let k = 30.0 / dist.max(2.0);
            // SAFETY: as above.
            unsafe { self.sbx_push(e, dx * k, dy * k, dz * k + 1.0) };
        }
    }

    /// Telekinesis: armed once — what the camera's line hits floats in
    /// front of you and follows your aim; shooting throws it.
    #[allow(unused_unsafe)]
    unsafe fn sbx_tk_tick(&self, frame: u64) {
        // SAFETY: the whole body runs on the game's script thread with
        // the natives and the pools as the ticks above use them; the
        // per-call contracts are the comments inside.
        unsafe {
            let mode = SBX_TK_ARMED.load(Ordering::Relaxed);
            if mode == 1 {
                SBX_TK_ARMED.store(0, Ordering::Relaxed);
                // The pick: the probe first, the aimed-at entity as the
                // fallback.
                if let Some((_, ent)) = unsafe { self.sbx_camera_hit(60.0) } {
                    if ent[0] != 0 {
                        *SBX_TK_HELD.lock().unwrap_or_else(|e| e.into_inner()) = (ent[0], ent[1]);
                        // SAFETY: as above; the held thing floats — gravity
                        // off while it is held.
                        let _ = unsafe { self.native(SET_ENTITY_HAS_GRAVITY, &[ent[0], ent[1], 0]) };
                        SBX_TK_ARMED.store(3, Ordering::Relaxed);
                        log("sandbox: telekinesis — held");
                    } else {
                        log("sandbox: telekinesis — nothing there");
                    }
                }
                return;
            }
            if mode == 2 {
                // The throw.
                SBX_TK_ARMED.store(0, Ordering::Relaxed);
                let (a, b) = *SBX_TK_HELD.lock().unwrap_or_else(|e| e.into_inner());
                if a != 0 {
                    if let Some((_, dir)) = unsafe { self.sbx_cam() } {
                        // SAFETY: as above.
                        unsafe { self.sbx_push([a, b], dir[0] * 30.0, dir[1] * 30.0, dir[2] * 30.0 + 4.0) };
                        let _ = unsafe { self.native(SET_ENTITY_HAS_GRAVITY, &[a, b, 1]) };
                    }
                    *SBX_TK_HELD.lock().unwrap_or_else(|e| e.into_inner()) = (0, 0);
                    log("sandbox: telekinesis — thrown");
                }
                return;
            }
            // mode 3: holding — the entity floats four metres ahead of the
            // camera, re-placed gently every frame.
            if mode != 3 {
                return;
            }
            let (a, b) = *SBX_TK_HELD.lock().unwrap_or_else(|e| e.into_inner());
            if a == 0 {
                SBX_TK_ARMED.store(0, Ordering::Relaxed);
                return;
            }
            if let Some((pos, dir)) = unsafe { self.sbx_cam() } {
                let target = [
                    pos[0] + dir[0] * 4.0,
                    pos[1] + dir[1] * 4.0,
                    pos[2] + dir[2] * 4.0 + 0.5,
                ];
                // The velocity toward the point, capped — the entity
                // follows the aim without being teleported.
                // SAFETY: as above; the coords come back in the result
                // cells.
                if let Ok(c) = unsafe { self.native(GET_ENTITY_COORDS_SBX, &[a, b, 1]) } {
                    let cur = [
                        f32::from_bits(c[0] as u32),
                        f32::from_bits((c[0] >> 32) as u32),
                        f32::from_bits(c[1] as u32),
                    ];
                    let d = sub3(target, cur);
                    let dist = dot3(d, d).sqrt();
                    if dist > 0.05 {
                        let v = (dist * 4.0).min(20.0);
                        let (vx, vy, vz) = (d[0] / dist * v, d[1] / dist * v, d[2] / dist * v);
                        let _ = unsafe {
                            self.native(
                                SET_ENTITY_VELOCITY,
                                &[
                                    a,
                                    b,
                                    u64::from(vx.to_bits()) | (u64::from(vy.to_bits()) << 32),
                                    u64::from(vz.to_bits()),
                                ],
                            )
                        };
                    }
                }
                let _ = frame;
            }
    
        }
    }

    /// Freeze traffic / freeze peds (Kerosene's Freeze Traffic & Peds,
    /// split in two): once a second the pools' entities within 80 m
    /// are pinned where they stand — never the player, never anyone in
    /// the player's vehicle. Switching the toggle off lets them all go
    /// in one pass. The freeze is the game's own flag: it survives on
    /// the entity until lifted, newcomers are caught by the rescan.
    unsafe fn freeze_tick(&self, frame: u64) {
        // The armed one-shots first: a saved gravity level waiting for
        // the script threads, then a sea level change — the write is
        // one shot, the originals captured against it.
        if GRAVITY_REARM.swap(false, Ordering::Relaxed) {
            let level = WORLD_GRAVITY.load(Ordering::Relaxed);
            let _ = unsafe { self.native(SET_GRAVITY_LEVEL, &[level as u64]) };
            log(&format!("world gravity: level {level} re-applied"));
        }
        if SEA_ARMED.swap(false, Ordering::Relaxed) {
            let offset = SEA_LEVELS[SEA_LEVEL.load(Ordering::Relaxed).min(SEA_LEVELS.len() - 1)];
            if unsafe { self.sea_write(offset) } {
                log(&format!("sea level: offset {offset:+.1} m written"));
            } else {
                log("sea level: the water manager does not read — nothing written");
            }
        }
        let traffic = FREEZE_TRAFFIC.load(Ordering::Relaxed);
        let peds = FREEZE_PEDS.load(Ordering::Relaxed);
        // The off-pass: one iteration lifting everything in range, then
        // the latch is quiet.
        let lift_traffic = !traffic && FREEZE_LIFT_TRAFFIC.swap(false, Ordering::Relaxed);
        let lift_peds = !peds && FREEZE_LIFT_PEDS.swap(false, Ordering::Relaxed);
        if !(traffic || peds || lift_traffic || lift_peds) {
            return;
        }
        if !frame.is_multiple_of(60) && !lift_traffic && !lift_peds {
            return;
        }
        let Some(ped_ptr) = mem::read_u64(self.base + LOCAL_PED_RVA)
            .filter(|&p| mem::plausible_ptr(p as usize))
            .map(|p| p as usize)
        else {
            return;
        };
        let Some(at) = self.entity_pos(ped_ptr) else {
            return;
        };
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
            .ok()
            .filter(|r| r[0] != 0);
        let own_vehicle = me.and_then(|me| {
            unsafe { self.native(GET_VEHICLE_PED_IS_IN, &[me[0], me[1], 0]) }
                .ok()
                .filter(|r| r[0] != 0)
        });
        for (rva, on, lift) in [
            (VEHICLE_POOL_RVA, traffic, lift_traffic),
            (PED_POOL_RVA, peds, lift_peds),
        ] {
            if !on && !lift {
                continue;
            }
            let Some((storage, stride, slots_addr, capacity)) = self.pool_at(rva) else {
                continue;
            };
            let Some(slots) = self.pool_slots(capacity, slots_addr) else {
                continue;
            };
            for (i, &slot) in slots.iter().enumerate() {
                if (slot & 0x1FFFF) != 0x1FFFF {
                    continue;
                }
                let entity = storage + i * stride as usize;
                if entity == ped_ptr {
                    continue;
                }
                let Some(pos) = self.entity_pos(entity) else {
                    continue;
                };
                let d = sub3(pos, at);
                if dot3(d, d) > 80.0 * 80.0 {
                    continue;
                }
                let h = unsafe { self.entity_guid(entity) };
                if h[0] == 0 {
                    continue;
                }
                if own_vehicle.is_some_and(|own| own[0] == h[0] && own[1] == h[1]) {
                    continue;
                }
                // A riding ped is left alone: frozen mid-animation in a
                // moving car is the ugly version, and the car's own
                // freeze stops him anyway.
                if rva == PED_POOL_RVA
                    && unsafe { self.native(IS_PED_IN_ANY_VEHICLE, &[h[0], h[1], 0]) }
                        .is_ok_and(|r| r[0] != 0)
                {
                    continue;
                }
                // SAFETY: forwarded from this function's contract; the
                // reference resolved by the title's own GUID function.
                let _ = unsafe { self.native(FREEZE_ENTITY_POSITION, &[h[0], h[1], u64::from(on && !lift)]) };
            }
        }
    }

    /// The sea level (chiev-vi's Menyoo port, the one memory write with
    /// no native at all): the water manager's quads and height cells
    /// shifted by the offset. The original heights are captured the
    /// first time — per quad-array identity — so Normal hands the exact
    /// bytes back. The manager is re-validated on every write.
    unsafe fn sea_write(&self, offset: f32) -> bool {
        
        let Some(wm) = mem::read_u64(self.base + WATER_MANAGER_RVA)
            .filter(|&p| mem::plausible_ptr(p as usize))
            .map(|p| p as usize)
        else {
            return false;
        };
        // The alive byte and the quad array's shape, validated first.
        let Some(alive) = mem::read_vec(wm + 0x130, 1) else {
            return false;
        };
        if alive[0] == 0 {
            return false;
        }
        let Some(count) = mem::read_vec(wm + 8, 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
        else {
            return false;
        };
        let Some(quads) = mem::read_u64(wm)
            .map(|q| (q as usize) & !7usize)
            .filter(|&q| mem::plausible_ptr(q))
        else {
            return false;
        };
        if count == 0 || count > WATER_MAX_QUADS {
            return false;
        }
        let mut kept = SEA_KEPT.lock().unwrap_or_else(|e| e.into_inner());
        // A different quad array (a reload, another island) drops the
        // captured originals: they are read again.
        if kept.0 != quads || kept.1 != count {
            if offset.abs() < 0.01 {
                return true;
            }
            // The originals are captured in one read of the whole
            // array — thousands of little reads held the script thread
            // for tens of milliseconds once, the freeze the game showed.
            let Some(block) = mem::read_vec(quads, count * 0x2C) else {
                return false;
            };
            let mut originals = vec![0f32; count];
            for i in 0..count {
                let at = i * 0x2C + 0x18;
                originals[i] = f32::from_le_bytes([
                    block[at],
                    block[at + 1],
                    block[at + 2],
                    block[at + 3],
                ]);
            }
            kept.0 = quads;
            kept.1 = count;
            kept.2 = originals;
        }
        if kept.2.len() != count {
            return false;
        }
        // The write-back is the same single block: the heights shifted
        // in a local copy, the array written in one pass.
        let Some(mut block) = mem::read_vec(quads, count * 0x2C) else {
            return false;
        };
        for i in 0..count {
            let z = kept.2[i];
            if !z.is_finite() {
                continue;
            }
            let at = i * 0x2C + 0x18;
            block[at..at + 4].copy_from_slice(&(z + offset).to_le_bytes());
        }
        if !mem::write(quads, &block) {
            return false;
        }
        // The height cells the waves and the floating read: same shift —
        // one block read, one block write, the freeze the thousands of
        // little accesses made is the lesson.
        let cells = wm + 0x138;
        let Some(cellblock) = mem::read_vec(cells, WATER_CELLS * 12) else {
            return false;
        };
        let mut out = cellblock.clone();
        for c in 0..WATER_CELLS {
            let base = c * 12;
            let flags = [cellblock[base + 8], cellblock[base + 9]];
            if i16::from_le_bytes(flags) <= 0 {
                continue;
            }
            let mut cellz = SEA_CELLZ.lock().unwrap_or_else(|e| e.into_inner());
            if cellz.0 != wm {
                // The cells' originals, once per manager, from the same
                // block the write below uses.
                let mut z0 = Vec::with_capacity(WATER_CELLS);
                let mut z1 = Vec::with_capacity(WATER_CELLS);
                for cc in 0..WATER_CELLS {
                    let b = cc * 12;
                    z0.push(f32::from_le_bytes([
                        cellblock[b],
                        cellblock[b + 1],
                        cellblock[b + 2],
                        cellblock[b + 3],
                    ]));
                    z1.push(f32::from_le_bytes([
                        cellblock[b + 4],
                        cellblock[b + 5],
                        cellblock[b + 6],
                        cellblock[b + 7],
                    ]));
                }
                *cellz = (wm, z0, z1);
            }
            if cellz.0 == wm && cellz.1.len() == WATER_CELLS {
                out[base..base + 4].copy_from_slice(&(cellz.1[c] + offset).to_le_bytes());
                out[base + 4..base + 8].copy_from_slice(&(cellz.2[c] + offset).to_le_bytes());
            }
            drop(cellz);
        }
        if out != cellblock && !mem::write(cells, &out) {
            return false;
        }
        // The water thread picks the new heights up.
        mem::write(wm + 0xC150, &[0u8]);
        if offset.abs() < 0.01 {
            kept.0 = 0;
            kept.1 = 0;
        }
        true
    }

    /// The snow level written to the game's own override — the one
    /// validated memory write of the weather (no native sets it). The
    /// reader's prologue is checked byte for byte first, the wallet's
    /// discipline; false when it doesn't match.
    unsafe fn snow_write(&self, level: f32) -> bool {
        match SNOW_STATE.load(Ordering::Relaxed) {
            1 => {}
            2 => return false,
            _ => {
                let ok = mem::read_vec(self.base + SNOW_READER_RVA, SNOW_READER_BYTES.len())
                    .is_some_and(|bytes| bytes == SNOW_READER_BYTES);
                SNOW_STATE.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
                if !ok {
                    log("weather: snow level off — the snow reader is not where 1.0.2.1 has it");
                    return false;
                }
            }
        }
        mem::write(self.base + SNOW_OVERRIDE_RVA, &level.to_le_bytes())
    }

    /// chiev-vi's time-mode flag, written when the time scale has to
    /// pass 1.0: the title clamps the scale at normal speed otherwise
    /// (their VI_TIME_SCALE_MAX_MODE, the reader validated byte for
    /// byte first). false when the write could not be made.
    unsafe fn time_mode_write(&self, on: bool) -> bool {
        // The state word carries the find: 0 unchecked, 2 hopeless,
        // otherwise 10 + 0x8000 + the reader's shift — the port moves
        // whole blocks while keeping the bytes, so the reference
        // reader is looked for in a window around 1.0.2.1's spot and
        // the flag moves with the same shift.
        let rva = match TIME_MODE_STATE.load(Ordering::Relaxed) {
            2 => return false,
            0 => {
                let at_spot = mem::read_vec(self.base + TIME_MODE_READER_RVA, TIME_MODE_READER_BYTES.len())
                    .is_some_and(|bytes| bytes == TIME_MODE_READER_BYTES);
                if at_spot {
                    TIME_MODE_STATE.store(10 + 0x8000, Ordering::Relaxed);
                    TIME_MODE_RVA
                } else {
                    let window = 0x1_0000usize;
                    let start = TIME_MODE_READER_RVA.saturating_sub(window / 2);
                    let hay = mem::read_vec(self.base + start, window);
                    let mut found: Option<usize> = None;
                    let mut unique = true;
                    if let Some(hay) = hay {
                        for (i, w) in hay.windows(TIME_MODE_READER_BYTES.len()).enumerate() {
                            if w == TIME_MODE_READER_BYTES {
                                if found.is_some() {
                                    unique = false;
                                    break;
                                }
                                found = Some(i);
                            }
                        }
                    }
                    match (found, unique) {
                        (Some(i), true) => {
                            let shift = (start + i) as i64 - TIME_MODE_READER_RVA as i64;
                            TIME_MODE_STATE.store((10 + 0x8000i64 + shift) as usize, Ordering::Relaxed);
                            log(&format!("world: the time-mode reader is shifted by {shift} — following it"));
                            (TIME_MODE_RVA as i64 + shift) as usize
                        }
                        _ => {
                            TIME_MODE_STATE.store(2, Ordering::Relaxed);
                            log("world: the time-mode flag is not where 1.0.2.1 has it — fast forward stays capped");
                            return false;
                        }
                    }
                }
            }
            st => {
                let shift = st as i64 - 10 - 0x8000;
                (TIME_MODE_RVA as i64 + shift) as usize
            }
        };
        if mem::write(self.base + rva, &(on as u32).to_le_bytes()) {
            TIME_MODE_ON.store(on, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    /// The weather jobs and keepers, once a frame on the game thread
    /// where the natives answer synchronously: the armed one-shots
    /// first, then the timecycle modifier's re-check (every two
    /// seconds, Kerosene's pace) and Keep This Weather (twice a
    /// second).
    unsafe fn weather_tick(&self, frame: u64) {
        // The back-to-normal sequence (Kerosene's backToNormal): hand
        // the persistence back to the cycle; if the forced type wasn't
        // in the cycle the persistence can stay set, so a random cycle
        // weather is picked and jumped to the cycle's way.
        if WX_NORMAL_ARMED.swap(false, Ordering::Relaxed) {
            WEATHER_WANTED.store(0, Ordering::Relaxed);
            WEATHER_KEEP.store(false, Ordering::Relaxed);
            WEATHER_RAIN.store(0, Ordering::Relaxed);
            WEATHER_WIND.store(0, Ordering::Relaxed);
            WEATHER_SNOW.store(0, Ordering::Relaxed);
            if WEATHER_HARD_FROZEN.swap(false, Ordering::Relaxed) {
                // SAFETY: the game thread; the frozen byte off.
                let _ = unsafe { self.native(SET_WEATHER_TYPE_FROZEN, &[0]) };
            }
            // SAFETY: as above; the persist cleared, rain and wind
            // handed back (negative is the weather's own).
            let _ = unsafe { self.native(CLEAR_WEATHER_TYPE_PERSIST, &[]) };
            let _ = unsafe { self.native(SET_RAIN, &[(-1.0f32).to_bits() as u64]) };
            let _ = unsafe { self.native(SET_WIND_SPEED, &[(-1.0f32).to_bits() as u64]) };
            let _ = unsafe { self.native(SET_RANDOM_WEATHER_TYPE, &[0, 0]) };
            if let Ok(next) = unsafe { self.native(GET_NEXT_WEATHER_TYPE_HASH_NAME, &[]) }
                && next[0] != 0
            {
                // The cycle's way: now but not persistent.
                let _ = unsafe { self.native(SET_WEATHER_TYPE, &[next[0], 1, 0, 0, 0, 0, 0]) };
            }
            unsafe { self.snow_write(-0.01) };
            *TC_STATE.lock().unwrap_or_else(|e| e.into_inner()) = (0, -1, 0, 0);
            let _ = unsafe { self.native(CLEAR_TIMECYCLE_MODIFIER, &[]) };
            log("weather: back to the game's own");
        }
        // An armed timecycle modifier: the rain or snow's precipitation
        // module. The transition fades it in over a second, the index
        // the game answers is remembered for the re-check.
        let armed = TC_ARMED.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((hash, strength)) = armed {
            // SAFETY: as above; the module's hash and the seconds.
            let _ = unsafe { self.native(SET_TRANSITION_TIMECYCLE_MODIFIER, &[hash as u64, F1]) };
            let _ = unsafe { self.native(SET_TIMECYCLE_MODIFIER_STRENGTH, &[strength.to_bits() as u64]) };
            let index = unsafe { self.native(GET_TIMECYCLE_MODIFIER_INDEX, &[]) }
                .map(|out| out[0] as u32 as i32)
                .unwrap_or(-1);
            let mut tc = TC_STATE.lock().unwrap_or_else(|e| e.into_inner());
            *tc = (hash, index, frame + 120, 0);
            log(&format!("weather: timecycle modifier {hash:#x} at {strength:.2}, index {index}"));
        }
        if TC_CLEAR_ARMED.swap(false, Ordering::Relaxed) {
            // Only ours: another script's modifier (a mission's) is
            // left alone.
            let tc = *TC_STATE.lock().unwrap_or_else(|e| e.into_inner());
            if tc.0 != 0 {
                let index = unsafe { self.native(GET_TIMECYCLE_MODIFIER_INDEX, &[]) }
                    .map(|out| out[0] as u32 as i32)
                    .unwrap_or(-1);
                if index == tc.1 {
                    let _ = unsafe { self.native(CLEAR_TIMECYCLE_MODIFIER, &[]) };
                }
                *TC_STATE.lock().unwrap_or_else(|e| e.into_inner()) = (0, -1, 0, 0);
            }
        }
        // An armed snow change: the precipitating weather it sits on
        // (forced if it isn't the current pick), the hail module, the
        // snow level written to the game's own override, the wind.
        if SNOW_APPLY_ARMED.swap(false, Ordering::Relaxed) {
            let level = WEATHER_SNOW.load(Ordering::Relaxed);
            if level == 0 {
                unsafe { self.snow_write(-0.01) };
                let tc = *TC_STATE.lock().unwrap_or_else(|e| e.into_inner());
                if tc.0 != 0 {
                    let index = unsafe { self.native(GET_TIMECYCLE_MODIFIER_INDEX, &[]) }
                        .map(|out| out[0] as u32 as i32)
                        .unwrap_or(-1);
                    if index == tc.1 {
                        let _ = unsafe { self.native(CLEAR_TIMECYCLE_MODIFIER, &[]) };
                    }
                    *TC_STATE.lock().unwrap_or_else(|e| e.into_inner()) = (0, -1, 0, 0);
                }
                log("weather: snow off");
            } else {
                let (weather, hail, depth, wind) = SNOW_LEVELS[(level - 1).min(SNOW_LEVELS.len() - 1)];
                // Rain is let go: the modifier is the snow's now.
                WEATHER_RAIN.store(0, Ordering::Relaxed);
                let whash = joaat(weather);
                if WEATHER_WANTED.load(Ordering::Relaxed) != whash as u64 {
                    WEATHER_WANTED.store(whash as u64, Ordering::Relaxed);
                    let _ = unsafe { self.native(SET_WEATHER_TYPE, &[whash as u64, 1, 1, 0, 0, 2, 0]) };
                }
                let mhash = joaat("w_mod_misc_hail");
                let _ = unsafe { self.native(SET_TRANSITION_TIMECYCLE_MODIFIER, &[mhash as u64, F1]) };
                let _ = unsafe { self.native(SET_TIMECYCLE_MODIFIER_STRENGTH, &[hail.to_bits() as u64]) };
                let index = unsafe { self.native(GET_TIMECYCLE_MODIFIER_INDEX, &[]) }
                    .map(|out| out[0] as u32 as i32)
                    .unwrap_or(-1);
                *TC_STATE.lock().unwrap_or_else(|e| e.into_inner()) = (mhash, index, frame + 120, 0);
                if !unsafe { self.snow_write(depth) } {
                    log("weather: snow without the level — the override was not validated on this build");
                }
                if wind >= 0.0 {
                    let _ = unsafe { self.native(SET_WIND_SPEED, &[wind.to_bits() as u64]) };
                }
                log(&format!("weather: snow level {depth:.2} on {weather}"));
            }
        }
        // The timecycle re-check: every two seconds, the modifier
        // dropped by a transition or a mission is put back.
        {
            let mut tc = TC_STATE.lock().unwrap_or_else(|e| e.into_inner());
            if tc.0 != 0 && frame >= tc.2 {
                tc.2 = frame + 120;
                let index = unsafe { self.native(GET_TIMECYCLE_MODIFIER_INDEX, &[]) }
                    .map(|out| out[0] as u32 as i32)
                    .unwrap_or(-1);
                if index != tc.1 {
                    let _ = unsafe { self.native(SET_TRANSITION_TIMECYCLE_MODIFIER, &[tc.0 as u64, 0.5f32.to_bits() as u64]) };
                    let strength = if WEATHER_SNOW.load(Ordering::Relaxed) != 0 {
                        SNOW_LEVELS[(WEATHER_SNOW.load(Ordering::Relaxed) - 1).min(SNOW_LEVELS.len() - 1)].1
                    } else {
                        1.0
                    };
                    let _ = unsafe { self.native(SET_TIMECYCLE_MODIFIER_STRENGTH, &[strength.to_bits() as u64]) };
                    let now = unsafe { self.native(GET_TIMECYCLE_MODIFIER_INDEX, &[]) }
                        .map(|out| out[0] as u32 as i32)
                        .unwrap_or(-1);
                    tc.1 = now;
                    tc.3 += 1;
                    if tc.3 <= 10 || tc.3 % 100 == 0 {
                        log(&format!("weather: timecycle modifier {:#x} put back (was index {index})", tc.0));
                    }
                }
            }
        }
        // The hand-picked wind, re-applied on the timecycle's pace: a
        // weather change or a mission would otherwise hand it back.
        if frame.is_multiple_of(120) {
            let wind = WEATHER_WIND.load(Ordering::Relaxed);
            if wind != 0 {
                let speed = WIND_SPEEDS[wind.min(WIND_SPEEDS.len() - 1)];
                if speed >= 0.0 {
                    let _ = unsafe { self.native(SET_WIND_SPEED, &[speed.to_bits() as u64]) };
                }
            }
        }
        // Keep This Weather: twice a second, a game that settled on a
        // different weather (a mission forced its own) is forced back.
        // While a transition is still blending the two hashes differ —
        // leave it alone, the pop is uglier than the wait.
        if WEATHER_KEEP.load(Ordering::Relaxed) && frame.is_multiple_of(30) {
            let wanted = WEATHER_WANTED.load(Ordering::Relaxed);
            if wanted != 0 {
                let prev = unsafe { self.native(GET_PREV_WEATHER_TYPE_HASH_NAME, &[]) }
                    .map(|out| out[0] as u32)
                    .unwrap_or(0);
                let next = unsafe { self.native(GET_NEXT_WEATHER_TYPE_HASH_NAME, &[]) }
                    .map(|out| out[0] as u32)
                    .unwrap_or(0);
                if prev != 0 && prev == next && prev as u64 != wanted {
                    let _ = unsafe { self.native(SET_WEATHER_TYPE, &[wanted, 1, 1, 0, 0, 2, 0]) };
                    log(&format!("weather: kept — the game had {prev:#x}, forced back to {wanted:#x}"));
                }
            }
        }
    }

    /// Brake power (Kerosene 0.11.1, adapted): the car's brakes bite
    /// harder. Their build reads the brake trigger off the pad; this
    /// port instead watches the speed itself — a drop steeper than
    /// coasting means the brakes are on, and the velocity is scaled
    /// down by what the multiplier adds. "Instant" leaves nothing.
    unsafe fn brake_tick(&self, _frame: u64) {
        let choice = BRAKE_POWER.load(Ordering::Relaxed);
        if choice == 0 || noclip_on() {
            BRAKE_TRACK.lock().unwrap_or_else(|e| e.into_inner()).veh = 0;
            return;
        }
        let Ok(me) = (unsafe { self.native(PLAYER_PED_ID, &[]) }) else {
            return;
        };
        if me[0] == 0 {
            return;
        }
        let Ok(veh) = (unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]) }) else {
            return;
        };
        if veh[0] == 0 {
            BRAKE_TRACK.lock().unwrap_or_else(|e| e.into_inner()).veh = 0;
            return;
        }
        // Only the driver's own vehicle, on the ground, dry.
        let driver = unsafe { self.native(GET_PED_IN_VEHICLE_SEAT, &[veh[0], veh[1], (-1i64) as u64]) }
            .map(|seat| seat[0] == me[0])
            .unwrap_or(false);
        let in_air = unsafe { self.native(IS_ENTITY_IN_AIR, &[veh[0], veh[1]]) }
            .map(|o| o[0] != 0)
            .unwrap_or(false);
        let in_water = unsafe { self.native(IS_ENTITY_IN_WATER, &[veh[0], veh[1]]) }
            .map(|o| o[0] != 0)
            .unwrap_or(false);
        if !driver || in_air || in_water {
            BRAKE_TRACK.lock().unwrap_or_else(|e| e.into_inner()).veh = 0;
            return;
        }
        let ms = unsafe { self.native(GET_GAME_TIMER, &[]) }
            .map(|o| o[0] as u32 as i32 as i64)
            .unwrap_or(0);
        let Some(v) = (unsafe { self.ent_velocity([veh[0], veh[1]]) }) else {
            return;
        };
        let fwd = unsafe { self.native(GET_ENTITY_FORWARD_VECTOR, &[veh[0], veh[1]]) };
        let ground = v[0].hypot(v[1]);
        let mut track = BRAKE_TRACK.lock().unwrap_or_else(|e| e.into_inner());
        let same = track.veh == veh[0] && track.ms > 0;
        let dt = (ms - track.ms) as f32 / 1000.0;
        let last_speed = track.speed;
        track.ms = ms;
        track.speed = ground;
        track.veh = veh[0];
        if !same || dt <= 0.0 || dt > 0.25 {
            return;
        }
        // Braking shows as the speed dropping faster than coasting ever
        // pulls (about 1.5 m/s squared; the stock brakes near 8). Below
        // the threshold the pedal isn't down and nothing is added.
        let decel = (last_speed - ground) / dt;
        if decel < 2.5 || ground < 1.0 {
            return;
        }
        let ahead = match fwd {
            Ok(f) => {
                let fx = f32::from_bits(f[0] as u32);
                let fy = f32::from_bits((f[0] >> 32) as u32);
                v[0] * fx + v[1] * fy
            }
            Err(_) => ground,
        };
        if ahead < 1.0 {
            return;
        }
        const BRAKE_MULT: [f32; 4] = [0.0, 2.0, 3.0, 5.0];
        let keep = if choice == 3 {
            0.0
        } else {
            let dv = (BRAKE_MULT[choice.min(3)] - 1.0).max(0.0) * 8.0 * dt.min(0.1);
            (ground - dv).max(0.0) / ground
        };
        unsafe { self.set_velocity([veh[0], veh[1]], [v[0] * keep, v[1] * keep, v[2]]) };
    }

    /// The super jump's protection: invincible, undamageable and held
    /// up — or handed back, leaving what God Mode and No Ragdoll want
    /// as they want it (Kerosene's jumpProtect, with our own toggles).
    unsafe fn jump_protect(&self, ped: [u64; 2], on: bool) {
        if on {
            // SAFETY: as above; the entity reference and a bool.
            let _ = unsafe { self.native(SET_ENTITY_INVINCIBLE, &[ped[0], ped[1], 1]) };
            let _ = unsafe { self.native(SET_ENTITY_CAN_BE_DAMAGED, &[ped[0], ped[1], 0]) };
            let _ = unsafe { self.native(SET_PED_CAN_RAGDOLL, &[ped[0], ped[1], 0]) };
            let _ = unsafe { self.native(SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT, &[ped[0], ped[1], 0]) };
            let _ = unsafe { self.native(SET_RAGDOLL_BLOCKING_FLAGS, &[ped[0], ped[1], RAGDOLL_BLOCK]) };
            return;
        }
        if !GOD.load(Ordering::Relaxed) {
            let _ = unsafe { self.native(SET_ENTITY_INVINCIBLE, &[ped[0], ped[1], 0]) };
            let _ = unsafe { self.native(SET_ENTITY_CAN_BE_DAMAGED, &[ped[0], ped[1], 1]) };
        }
        let _ = unsafe { self.native(SET_PED_CAN_RAGDOLL, &[ped[0], ped[1], 1]) };
        let _ = unsafe { self.native(SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT, &[ped[0], ped[1], 1]) };
        let _ = unsafe { self.native(CLEAR_RAGDOLL_BLOCKING_FLAGS, &[ped[0], ped[1], RAGDOLL_BLOCK]) };
    }

    /// The super jump's per-frame flight (Kerosene 0.11.0, ported).
    /// The vehicle stunts (chiev-vi's VehicleKick, Menyoo's own): a
    /// velocity along the car's flat facing, a share sideways of it,
    /// and the up part as given. One SET_ENTITY_VELOCITY a press.
    #[allow(unused_unsafe)]
    unsafe fn vehicle_kick(&self, forward: f32, side: f32, up: f32) -> Result<String, String> {
        // SAFETY: runs on the game's script thread inside perform; the
        // natives are the ones the frames above use.
        unsafe {
            let veh = self
                .native(GET_VEHICLE_PED_IS_IN, &[self.native(PLAYER_PED_ID, &[])?[0], self.native(PLAYER_PED_ID, &[])?[1], 0])
                .map_err(|e| e.to_string())?;
            if veh[0] == 0 {
                return Err("Get in a vehicle first.".to_string());
            }
            let fwd = self.native(GET_ENTITY_FORWARD_VECTOR, &[veh[0], veh[1]])?;
            let fx = f32::from_bits(fwd[0] as u32);
            let fy = f32::from_bits((fwd[0] >> 32) as u32);
            let l = fx.hypot(fy).max(0.001);
            let (fx, fy) = (fx / l, fy / l);
            // The right of the facing, flat: chiev-vi's (f.y, -f.x).
            let (rx, ry) = (fy, -fx);
            let vx = fx * forward + rx * side;
            let vy = fy * forward + ry * side;
            self.set_velocity([veh[0], veh[1]], [vx, vy, up]);
            Ok("Kicked.".to_string())
        }
    }

    unsafe fn superjump_tick(&self, _frame: u64) {
        const GRAVITY: f32 = 9.81;
        const LIFT_TIME: f32 = 0.12;
        const SAFE_FALL: f32 = 15.0;
        const LAND_SPEED: f32 = 12.0;
        const PUSH_P: f32 = 0.8;
        const PUSH_I: f32 = 2.0;
        const PUSH_I_GROUND: f32 = 4.0;
        const PUSH_MAX: f32 = 20.0;
        let on = SUPERJUMP_ON.load(Ordering::Relaxed);
        let Ok(me) = (unsafe { self.native(PLAYER_PED_ID, &[]) }) else {
            return;
        };
        if me[0] == 0 {
            return;
        }
        let ped = [me[0], me[1]];
        let mut j = SUPERJUMP.lock().unwrap_or_else(|e| e.into_inner());
        if !on {
            if j.active {
                if j.protected {
                    unsafe { self.jump_protect(ped, false) };
                }
                *j = SuperJump::new();
            }
            return;
        }
        if j.ped != ped {
            *j = SuperJump::new();
            j.ped = ped;
        }
        let ms = unsafe { self.native(GET_GAME_TIMER, &[]) }
            .map(|o| o[0] as u32 as i32 as i64)
            .unwrap_or(0);
        let dt = if j.ms > 0 {
            ((ms - j.ms) as f32 / 1000.0).clamp(0.0, 0.1)
        } else {
            0.0
        };
        j.ms = ms;
        // A native or two a frame until a jump starts.
        let jumping = unsafe { self.native(IS_PED_JUMPING, &ped) }
            .map(|o| o[0] != 0)
            .unwrap_or(false);
        let on_foot = unsafe { self.native(IS_PED_ON_FOOT, &ped) }
            .map(|o| o[0] != 0)
            .unwrap_or(false);
        if !j.active {
            if !jumping || !on_foot || noclip_on() {
                return;
            }
            let swimming = unsafe { self.native(IS_PED_SWIMMING, &ped) }
                .map(|o| o[0] != 0)
                .unwrap_or(false);
            let climbing = unsafe { self.native(IS_PED_CLIMBING, &ped) }
                .map(|o| o[0] != 0)
                .unwrap_or(false);
            let ragdoll = unsafe { self.native(IS_PED_RAGDOLL, &ped) }
                .map(|o| o[0] != 0)
                .unwrap_or(false);
            if swimming || climbing || ragdoll {
                return;
            }
            // The jump starts: the way the player is heading — moving,
            // or facing when standing still.
            let v0 = unsafe { self.ent_velocity(ped) }.unwrap_or([0.0; 3]);
            let h0 = v0[0].hypot(v0[1]);
            let fwd = unsafe { self.native(GET_ENTITY_FORWARD_VECTOR, &ped) };
            let (fx, fy) = match fwd {
                Ok(f) => (
                    f32::from_bits(f[0] as u32),
                    f32::from_bits((f[0] >> 32) as u32),
                ),
                Err(_) => (0.0, 1.0),
            };
            let hf = fx.hypot(fy).max(0.001);
            j.dx = if h0 > 1.0 { v0[0] / h0 } else { fx / hf };
            j.dy = if h0 > 1.0 { v0[1] / h0 } else { fy / hf };
            j.active = true;
            j.lifted = false;
            j.in_air = 0.0;
            j.landed = 0.0;
            j.carry = false;
            j.blocked = 0;
            j.touched = false;
            j.ready_again = false;
            j.last = unsafe { self.ent_coords(ped) }.unwrap_or([0.0; 3]);
            j.top_z = j.last[2];
            unsafe { self.jump_protect(ped, true) };
            j.protected = true;
        }
        // Something else has the ped: the jump ends at once.
        if !on_foot || noclip_on() {
            if j.protected {
                unsafe { self.jump_protect(ped, false) };
            }
            *j = SuperJump::new();
            j.ped = ped;
            return;
        }
        let in_air = unsafe { self.native(IS_ENTITY_IN_AIR, &ped) }
            .map(|o| o[0] != 0)
            .unwrap_or(false)
            || unsafe { self.native(IS_PED_FALLING, &ped) }
                .map(|o| o[0] != 0)
                .unwrap_or(false);
        let height = f32::from_bits(SUPERJUMP_HEIGHT.load(Ordering::Relaxed) as u32).clamp(2.0, 50.0);
        if !j.lifted {
            if !in_air {
                if !jumping {
                    // The jump never left the ground: cancelled.
                    if j.protected {
                        unsafe { self.jump_protect(ped, false) };
                    }
                    *j = SuperJump::new();
                    j.ped = ped;
                }
                return;
            }
            j.in_air += dt;
            let v = unsafe { self.ent_velocity(ped) }.unwrap_or([0.0; 3]);
            let up = (2.0 * GRAVITY * height.max(1.0)).sqrt();
            if v[2] < up {
                unsafe { self.set_velocity(ped, [v[0], v[1], up]) };
            }
            if v[0].hypot(v[1]) > j.hx.hypot(j.hy) {
                // The take-off's speed along the ground is what the
                // flight keeps.
                j.hx = v[0];
                j.hy = v[1];
            }
            if j.in_air >= LIFT_TIME {
                j.lifted = true;
                j.carry = j.hx.hypot(j.hy) > 0.5;
                j.up = up;
                j.flight = 0.0;
                j.ix = 0.0;
                j.iy = 0.0;
                j.iz = 0.0;
                j.have_prev = false;
            }
            return;
        }
        let at = unsafe { self.ent_coords(ped) }.unwrap_or(j.last);
        if in_air && !j.touched {
            j.landed = 0.0;
            j.top_z = j.top_z.max(at[2]);
            let v = unsafe { self.ent_velocity(ped) }.unwrap_or([0.0; 3]);
            j.flight += dt;
            if j.carry {
                let want = j.hx.hypot(j.hy) * dt;
                let moved = (at[0] - j.last[0]).hypot(at[1] - j.last[1]);
                j.blocked = if want > 0.02 && moved < want / 3.0 {
                    j.blocked + 1
                } else {
                    0
                };
                if j.blocked >= 6 {
                    // Against a wall: the push along the ground stops.
                    j.carry = false;
                }
            }
            // The push: what's missing from the wanted flight, the
            // integral terms carrying the game's extra gravity and
            // braking — capped, and in world directions.
            let m = if j.have_prev {
                [
                    0.5 * (v[0] + j.prev_v[0]),
                    0.5 * (v[1] + j.prev_v[1]),
                    0.5 * (v[2] + j.prev_v[2]),
                ]
            } else {
                v
            };
            j.prev_v = v;
            j.have_prev = true;
            let ex = if j.carry { j.hx - m[0] } else { 0.0 };
            let ey = if j.carry { j.hy - m[1] } else { 0.0 };
            let ez = if v[2] < -SAFE_FALL {
                0.0
            } else {
                (j.up - GRAVITY * j.flight) - m[2]
            };
            let clamp_push = |x: f32| x.clamp(-PUSH_MAX, PUSH_MAX);
            j.ix = if j.carry { clamp_push(j.ix + ex * dt) } else { 0.0 };
            j.iy = if j.carry { clamp_push(j.iy + ey * dt) } else { 0.0 };
            j.iz = clamp_push(j.iz + ez * dt);
            let fx = clamp_push(PUSH_P * ex + PUSH_I_GROUND * j.ix);
            let fy = clamp_push(PUSH_P * ey + PUSH_I_GROUND * j.iy);
            let fz = clamp_push(PUSH_P * ez + PUSH_I * j.iz);
            let fxy = u64::from(fx.to_bits()) | (u64::from(fy.to_bits()) << 32);
            // APPLY_FORCE_TO_ENTITY: flags 1, the push, a zero offset,
            // bone 0, world directions, force (Kerosene's call shape).
            // SAFETY: as above; the slots as the native takes them.
            let _ = unsafe {
                self.native(
                    APPLY_FORCE_TO_ENTITY,
                    &[ped[0], ped[1], 1, fxy, u64::from(fz.to_bits()), 0, 0, 0, 0, 1, 1, 0, 1],
                )
            };
            if v[2] < -SAFE_FALL {
                // Falling fast: the last few metres slow to the landing
                // speed — the ground's height from the title's own query.
                let [xb, yb, _] = at.map(f32::to_bits);
                let mut ground = Out([0u64; 2]);
                let mut normal = Out([0u64; 2]);
                let args = [
                    u64::from(xb) | u64::from(yb) << 32,
                    3000.0f32.to_bits() as u64,
                    std::ptr::from_mut(&mut ground).cast::<u8>() as usize as u64,
                    std::ptr::from_mut(&mut normal).cast::<u8>() as usize as u64,
                ];
                if let Ok(out) = unsafe { self.native(GET_GROUND_Z_AND_NORMAL, &args) }
                    && out[0] != 0
                {
                    let gz = f32::from_bits(ground[1] as u32);
                    if gz.is_finite() && at[2] - gz < (-v[2] * 0.25).max(4.0) && at[2] > gz - 1.0 {
                        unsafe { self.set_velocity(ped, [v[0], v[1], -LAND_SPEED]) };
                    }
                }
            }
            j.last = at;
            return;
        }
        j.last = at;
        if in_air {
            // A bounce after the touchdown: still protected, nothing pushed.
            return;
        }
        j.touched = true;
        if !jumping {
            j.ready_again = true;
        } else if j.ready_again {
            // Jumping again within the landing's second: a new super jump.
            j.active = false;
            return;
        }
        if j.landed == 0.0 && j.top_z - at[2] >= 3.5 {
            // Touchdown from high up: no high-fall flailing, no ragdoll.
            // SAFETY: as above; ped, the two flags off.
            let _ = unsafe { self.native(CLEAR_PED_TASKS_IMMEDIATELY, &[ped[0], ped[1], 0, 0]) };
            unsafe { self.set_velocity(ped, [0.0, 0.0, 0.0]) };
            j.top_z = at[2];
        }
        j.landed += dt;
        if j.landed >= 1.0 {
            // A second on the ground: the landing is over.
            if j.protected {
                unsafe { self.jump_protect(ped, false) };
            }
            *j = SuperJump::new();
            j.ped = ped;
        }
    }

    unsafe fn weapon_dmg_tick(&self, frame: u64) {
        let last = WPN_DMG_LAST.load(Ordering::Relaxed);
        if !WPN_DMG_ON.load(Ordering::Relaxed) && !WPN_ONE_HIT.load(Ordering::Relaxed) {
            if last == 0 {
                return;
            }
            WPN_DMG_LAST.store(0, Ordering::Relaxed);
            // SAFETY: forwarded from this function's contract; the
            // weapon's own modifier back to the title's 1.0.
            if let Ok(me) = (unsafe { self.native(PLAYER_PED_ID, &[]) })
                && me[0] != 0
            {
                let _ =
                    unsafe { self.native(SET_WEAPON_DAMAGE_MODIFIER, &[me[0], me[1], last, F1]) };
            }
            return;
        }
        if !frame.is_multiple_of(30) {
            return;
        }
        // SAFETY: as above; PLAYER_PED_ID's reference.
        let Ok(me) = (unsafe { self.native(PLAYER_PED_ID, &[]) }) else {
            return;
        };
        if me[0] == 0 {
            return;
        }
        // SAFETY: as above; the weapon hash lands in WPN_HASH_OUT
        // through the pointer slot, slot index 0, dead check on — the
        // CE table's own argument layout.
        let out = unsafe {
            self.native(
                GET_CURRENT_PED_WEAPON,
                &[
                    me[0],
                    me[1],
                    &WPN_HASH_OUT as *const AtomicU64 as usize as u64,
                    0,
                    1,
                ],
            )
        };
        let Ok(out) = out else { return };
        if out[0] == 0 {
            return;
        }
        let cur = WPN_HASH_OUT.load(Ordering::Relaxed) & 0xFFFF_FFFF;
        if cur == 0 || cur == last {
            return;
        }
        if last != 0 {
            // SAFETY: as above; the previous weapon back to 1.0.
            let _ = unsafe { self.native(SET_WEAPON_DAMAGE_MODIFIER, &[me[0], me[1], last, F1]) };
        }
        // One-hit kills override the configured multiplier with a huge
        // one; the machinery runs while either is on.
        let mult = if WPN_ONE_HIT.load(Ordering::Relaxed) {
            100000.0f32
        } else {
            f32::from_bits(WPN_DMG_MULT.load(Ordering::Relaxed) as u32)
        };
        // SAFETY: as above; the weapon in hand at the asked multiplier.
        let _ = unsafe {
            self.native(
                SET_WEAPON_DAMAGE_MODIFIER,
                &[me[0], me[1], cur, u64::from(mult.to_bits())],
            )
        };
        WPN_DMG_LAST.store(cur, Ordering::Relaxed);
    }

    /// Whether the ped has the weapon (CptnTrainer's `owns_weapon`).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn owns_weapon(&self, ped: [u64; 2], weapon: u32) -> bool {
        // SAFETY: forwarded from this function's contract.
        unsafe {
            self.native(
                HAS_PED_GOT_WEAPON,
                &[ped[0], ped[1], u64::from(weapon), 0, 0],
            )
        }
        .map(|out| out[0] as u8 != 0)
        .unwrap_or(false)
    }

    /// Force-removes one carried weapon of the given weapon's carry
    /// class through the title's own transaction
    /// (`_REMOVE_PED_WEAPONS_OF_TYPE`): removed, not dropped and not
    /// stored — nothing lands on the ground, no copies pile up in the
    /// inventory. Answers false when the native is not in this build
    /// or the call itself failed.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn force_trim_weapon_class(&self, ped: [u64; 2], weapon: u32) -> bool {
        let Some((group, _)) = weapon_loadout(weapon) else {
            return false;
        };
        // The menu's groups are the title's carry classes: 2 the
        // handguns, 3 the long guns, 1 the one-of-a-kind slot.
        let class = match group {
            0 => 2u64,
            1 => 3,
            _ => 1,
        };
        if self.natives.find(REMOVE_PED_WEAPONS_OF_TYPE).is_none() {
            return false;
        }
        // SAFETY: forwarded from this function's contract; the ped's
        // two slots and the carry class — one weapon goes per call.
        unsafe { self.native(REMOVE_PED_WEAPONS_OF_TYPE, &[ped[0], ped[1], class]) }
            .map(|out| {
                log(&format!(
                    "weapon force-trim: one of carry class {class} removed (answer {out:?})"
                ));
                true
            })
            .unwrap_or_else(|why| {
                log(&format!("weapon force-trim of class {class}: {why}"));
                false
            })
    }

    /// Submits the weapon inventory request (CptnTrainer's
    /// `submit_weapon_acquisition`).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn submit_weapon_acquisition(&self, ped: [u64; 2], weapon: u32, slot_id: u32) -> bool {
        let Some(invalid) = mem::read_u32(self.base + 0x0AB3_CD80) else {
            return false;
        };
        // SAFETY: the title's functions at verified offsets of this
        // build, behind the vehguard; the ped's reference is two slots.
        let entity = unsafe {
            super::vehguard::guarded4(self.base + 0x0526_E340, ped.as_ptr() as u64, 0, 0, 0)
        } as usize;
        if entity == 0 {
            return false;
        }
        let Some(entity_id) = mem::read_u32(entity + 0x9C) else {
            return false;
        };
        // SAFETY: as above.
        let inventory = unsafe {
            super::vehguard::guarded4(self.base + 0x004D_D470, u64::from(entity_id), 0, 0, 0)
        } as usize;
        if inventory == 0 {
            return false;
        }
        let mut request = WeaponInventoryRequest {
            reserved: [0; 0x28],
            // Flag byte at +0x28, slot id at +0x2c: the disassembly of
            // the submit reads the low byte as the override's on-switch
            // and the high dword as the slot the item is forced into —
            // what the PS5 menu calls rewriting the inventory id. A
            // slot id of 0 turns the override off: the title picks the
            // slot itself, a request form the forced slots cannot be.
            inventory_slot_override: if slot_id == 0 {
                0
            } else {
                (u64::from(slot_id) << 32) | 1
            },
            context: [0; 0x34],
            weapon,
            source_context: 0,
            source_inventory: 0,
            reason: 0xE519_1663,
            // A zero quantity handed the weapon over empty — the
            // body-switch carry-over in particular arrived with no
            // rounds at all. 9999 is the title-side clamp's problem,
            // not ours.
            ammo_quantity: 9999,
            slot_key: 0xA121_2100,
            reserved_after_slot: 0,
            flags: [0; 8],
        };
        let mut callback = WeaponCallbacks { slots: [0; 13] };
        let mut transaction = invalid;
        // SAFETY: as above, behind the vehguard; the request and
        // callback live through the call.
        unsafe {
            super::vehguard::guarded4(
                self.base + 0x02EE_4C60,
                (inventory + 0x190) as u64,
                std::ptr::from_mut::<u32>(&mut transaction) as u64,
                std::ptr::from_mut::<WeaponInventoryRequest>(&mut request) as u64,
                callback.slots.as_mut_ptr() as u64,
            )
        };
        transaction != invalid
    }

    /// Starts a weapon grant (CptnTrainer's `acquire_weapon`).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn start_weapon(&self, weapon: u32, frame: u64) -> Result<String, String> {
        // No queue: a new pick supersedes the grant still in flight —
        // the latest choice wins. Asking for the weapon already on its
        // way is a no-op: owns_weapon cannot see the pending request,
        // so a second grant would file a duplicate.
        let (superseded, stale) = {
            let slot = WEAPON_ACQ.lock().unwrap_or_else(|e| e.into_inner());
            match slot.as_ref() {
                Some(acq) if acq.weapon == weapon => {
                    return Ok(format!("weapon {weapon:#010x} already held"));
                }
                Some(acq) => (true, Some(acq.weapon)),
                None => (false, None),
            }
        };
        if superseded {
            log(&format!("update {frame}: previous weapon grant superseded"));
        }
        // SAFETY: forwarded from this function's contract.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
        if me[0] == 0 {
            return Err("no player reference".into());
        }
        let ped = [me[0], me[1]];
        // SAFETY: as above; IS_WEAPON_VALID takes the weapon's hash.
        if unsafe { self.native(IS_WEAPON_VALID, &[u64::from(weapon)]) }
            .map(|out| out[0] == 0)
            .unwrap_or(true)
        {
            return Err("not a valid weapon".into());
        }
        // SAFETY: as above; HAS_PED_GOT_WEAPON's ped, weapon hash and
        // three slots. Already holding it means no request at all —
        // the title would file a second copy in another slot.
        if unsafe { self.owns_weapon(ped, weapon) } {
            return Ok(format!("weapon {weapon:#010x} already held"));
        }
        // The title's weapon slots are per loadout group — two
        // handguns, two long guns, one of the one-of-a-kind kind — and
        // a full group makes the request refused. Nothing is trimmed
        // ahead: the refusal itself answers whether room was missing,
        // and the grant's retry then force-removes one weapon of the
        // class at a time through the title's own transaction (see the
        // tick) — a carried weapon is never thrown away over a
        // miscounted scan.
        *WEAPON_ACQ.lock().unwrap_or_else(|e| e.into_inner()) = Some(WeaponAcq {
            ped,
            weapon,
            deadline: frame + 120,
            // The title frees a removed weapon's slot on its own
            // update: give it a few ticks before the request goes out.
            submit_at: frame + 8,
            last_try: 0,
            submitted: false,
            stale,
            trims: 0,
        });
        Ok(format!("weapon {weapon:#010x} requested"))
    }

    /// Advances the weapon grant in flight (CptnTrainer's
    /// `tick_weapon_acquisition`).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn weapon_tick(&self, frame: u64) {
        let mut guard = WEAPON_ACQ.lock().unwrap_or_else(|e| e.into_inner());
        let Some(acq) = guard.as_mut() else { return };
        let ped = acq.ped;
        let weapon = acq.weapon;
        let deadline = acq.deadline;
        // SAFETY: forwarded from this function's contract.
        let same_ped = unsafe { self.native(PLAYER_PED_ID, &[]) }
            .map(|me| me[0] == ped[0] && me[1] == ped[1])
            .unwrap_or(false);
        // SAFETY: as above.
        let exists = unsafe { self.native(DOES_ENTITY_EXIST, &[ped[0], ped[1]]) }
            .map(|out| out[0] != 0)
            .unwrap_or(false);
        if !same_ped || !exists {
            *guard = None;
            log(&format!("update {frame}: weapon grant interrupted"));
            return;
        }
        if !acq.submitted {
            if frame < acq.submit_at {
                return;
            }
            if acq.last_try != 0 && frame < acq.last_try + 15 {
                return;
            }
            acq.last_try = frame;
            // SAFETY: as above; the inventory request's slots were all
            // answered when the grant started. Slot 1 is the override
            // the title's own equip flow passes.
            if unsafe { self.submit_weapon_acquisition(ped, weapon, 1) } {
                acq.submitted = true;
            } else if acq.trims < 2
                && weapon_loadout(weapon).is_some()
                && unsafe { self.force_trim_weapon_class(ped, weapon) }
            {
                // The title refused the request outright — no room in
                // the loadout. The blocking weapon is force-removed by
                // the title's own transaction and the request retried:
                // the user never drops anything by hand. The class's
                // cap is two, so two force-removals at most — then the
                // grant truly is impossible.
                acq.trims += 1;
                log(&format!(
                    "update {frame}: weapon {weapon:#010x} refused; a weapon of its class force-removed ({}), retrying",
                    acq.trims
                ));
                // A few frames for the title to free the slot on its
                // own update before the retry, and the deadline moved
                // out — the refuse-trim-retry cycle needs the time.
                acq.last_try = frame + 8;
                acq.deadline = frame + 150;
            } else {
                *guard = None;
                log(&format!("update {frame}: weapon {weapon:#010x} refused"));
                crate::knobs::show_notice("The weapon could not be given — its slots stay full.");
                return;
            }
        }
        // A superseded grant's request may still land: the weapon it
        // asked for is not wanted — take it back off if it appears.
        if let Some(stale) = acq.stale
            // SAFETY: as above; HAS_PED_GOT_WEAPON's slots.
            && unsafe { self.owns_weapon(ped, stale) }
        {
            // SAFETY: as above; REMOVE_WEAPON_FROM_PED's slots.
            let _ = unsafe {
                self.native(
                    REMOVE_WEAPON_FROM_PED,
                    &[ped[0], ped[1], u64::from(stale), 0],
                )
            };
            acq.stale = None;
            log(&format!(
                "update {frame}: superseded weapon {stale:#010x} removed"
            ));
        }
        if unsafe { self.owns_weapon(ped, weapon) } {
            *guard = None;
            log(&format!("update {frame}: weapon {weapon:#010x} acquired"));
        } else if frame >= deadline {
            *guard = None;
            log(&format!(
                "update {frame}: weapon {weapon:#010x} unconfirmed"
            ));
            crate::knobs::show_notice("Drop a Weapon first and try again.");
        } else if frame >= acq.last_try + 40 {
            // Accepted but never confirmed: the request may have been
            // swallowed — submit it again. The wait is generous: a
            // title-side queue slower than this would already have
            // landed the first request, and a second one files a
            // duplicate.
            acq.submitted = false;
            log(&format!(
                "update {frame}: weapon {weapon:#010x} unconfirmed, resubmitting"
            ));
        }
    }

    /// The player's place in the world ([`GET_ENTITY_COORDS`] on
    /// PLAYER_PED_ID's reference).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn world_position(&self) -> Option<[f32; 3]> {
        // SAFETY: forwarded from this function's contract; PLAYER_PED_ID takes no arguments.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }.ok()?;
        if me[0] == 0 {
            return None;
        }
        // SAFETY: as above; GET_ENTITY_COORDS with the reference's two slots and its flag.
        let out = unsafe { self.native(GET_ENTITY_COORDS, &[me[0], me[1], 1]) }.ok()?;
        let place = [out[0] as u32, (out[0] >> 32) as u32, out[1] as u32].map(f32::from_bits);
        place
            .iter()
            .all(|c| c.is_finite() && c.abs() < 1.0e6)
            .then_some(place)
    }

    /// Zeroes the strength of every animpostfx stack the title lists (the
    /// "no vignette" experiment): the stacks by index, each non-zero hash
    /// set to strength 0.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn vignette_off(&self) {
        for i in 0..128u64 {
            // SAFETY: forwarded from this function's contract.
            let Ok(out) = (unsafe { self.native(ANIMPOSTFX_GET_STACKHASH, &[i]) }) else {
                return;
            };
            if out[0] == 0 {
                continue;
            }
            // SAFETY: as above; the stack's hash and a strength of 0.
            let _ = unsafe { self.native(SET_ANIMPOSTFX_STRENGTH, &[out[0], F0]) };
        }
    }

    /// Calls the native `hash` on `target` with `args` after the target's
    /// own slots: the ped's or the vehicle's reference (two slots), the
    /// player's index (one), or nothing.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call, with the arguments
    /// that native takes.
    unsafe fn native_on(
        &self,
        target: NativeTarget,
        hash: u64,
        args: &[u64],
    ) -> Result<[u64; 4], String> {
        let mut full = Vec::with_capacity(args.len() + 2);
        match target {
            NativeTarget::Ped => {
                // SAFETY: forwarded from this function's contract; PLAYER_PED_ID takes no arguments.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                full.extend_from_slice(&[me[0], me[1]]);
            }
            NativeTarget::Player => {
                // SAFETY: as above; GET_PLAYER_INDEX — CptnMath's exact
                // native for these slots, the one every player-indexed
                // call there reads. (The PLAYER_ID hash once used here
                // is in none of the references; an index it misread
                // crashed the player-targeted setters.)
                let index = unsafe { self.native(GET_PLAYER_INDEX, &[]) }?;
                full.push(index[0]);
            }
            NativeTarget::Vehicle => {
                // SAFETY: as above; GET_PLAYERS_LAST_VEHICLE takes no arguments.
                let vehicle = unsafe { self.native(GET_PLAYERS_LAST_VEHICLE, &[]) }?;
                if vehicle[0] == 0 {
                    return Err("the player is not in or near a vehicle".into());
                }
                full.extend_from_slice(&[vehicle[0], vehicle[1]]);
            }
            NativeTarget::Global => {}
        }
        full.extend_from_slice(args);
        // SAFETY: forwarded from this function's contract.
        unsafe { self.native(hash, &full) }
    }

    /// Clear a live vehicle's locks, stolen/wanted state and map markers.
    /// The saved garage record's installed anti-theft tracker is separate.
    /// `veh` and `ped` are entity references (two slots each).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn strip_vehicle(&self, veh: [u64; 2], ped: [u64; 2]) -> Result<String, String> {
        for (hash, args) in [
            (SET_VEHICLE_DOORS_LOCKED, [veh[0], veh[1], 1].as_slice()),
            (
                SET_VEHICLE_DOORS_LOCKED_FOR_ALL_PLAYERS,
                [veh[0], veh[1], 0].as_slice(),
            ),
            (
                SET_VEHICLE_DOORS_LOCKED_FOR_PED,
                [veh[0], veh[1], ped[0], ped[1], 0].as_slice(),
            ),
            (
                SET_VEHICLE_INFLUENCES_WANTED_LEVEL,
                [veh[0], veh[1], 0].as_slice(),
            ),
            (SET_VEHICLE_IS_STOLEN, [veh[0], veh[1], 0].as_slice()),
        ] {
            // Logged before the call: these are guessed hashes, and a
            // wrong one can take the game down — the log's last line
            // names the culprit.
            log(&format!(
                "spawn strip: trying {hash:#018x} ({} args)",
                args.len()
            ));
            // SAFETY: forwarded from this function's contract; a failed
            // guess (a form the title does not know) is logged, not fatal.
            if let Err(why) = unsafe { self.native(hash, args) } {
                log(&format!("strip {hash:#018x}: {why}"));
            }
        }
        // The vehicle's own blip, when it has one.
        // SAFETY: as above; GET_BLIP_FROM_ENTITY with a zero hash asks
        // for whatever blip the entity carries.
        log("spawn strip: blip probes");
        if let Ok(blip) = unsafe { self.native(GET_BLIP_FROM_ENTITY, &[veh[0], veh[1], 0]) }
            && blip[0] != 0
        {
            log(&format!("spawn strip: blip {:#x} — removing", blip[0]));
            // SAFETY: as above; REMOVE_BLIP takes the blip's handle.
            let _ = unsafe { self.native(REMOVE_BLIP, &[blip[0]]) };
        }
        // SAFETY: as above; _REMOVE_COP_BLIP_FROM_PED takes the ped.
        let _ = unsafe { self.native(REMOVE_COP_BLIP_FROM_PED, &[ped[0], ped[1]]) };
        log("spawn strip: cop blip done");
        log("spawn strip: done");
        Ok(format!("live vehicle {:#x} {:#x} cleaned", veh[0], veh[1]))
    }

    /// The vehicle the player is in, else the one it last drove, else
    /// the closest within 40 m — the reference (two slots) the vehicle
    /// calls take. `me` is PLAYER_PED_ID's answer.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn player_vehicle(&self, me: &[u64; 4]) -> Result<[u64; 2], String> {
        // SAFETY: forwarded from this function's contract; the vehicle
        // the ped sits in answers first — "last vehicle" would keep
        // naming an earlier car while the player is inside another.
        if let Ok(in_it) = unsafe { self.native(GET_VEHICLE_PED_IS_IN, &[me[0], me[1], 0]) }
            && in_it[0] != 0
        {
            return Ok([in_it[0], in_it[1]]);
        }
        // SAFETY: as above; GET_ENTITY_COORDS takes the ped's slots and
        // a flag, answering a Vector3 in two result slots.
        let here = unsafe { self.native(GET_ENTITY_COORDS, &[me[0], me[1], 1]) }?;
        let (x, y) = (
            f32::from_bits(here[0] as u32),
            f32::from_bits((here[0] >> 32) as u32),
        );
        let z = f32::from_bits(here[1] as u32);
        let [xb, yb, zb] = [x, y, z].map(f32::to_bits);
        let pos = [u64::from(xb) | u64::from(yb) << 32, u64::from(zb)];
        // SAFETY: as above; GET_CLOSEST_VEHICLE takes the position's
        // two slots, a radius and two flags. The nearest car wins over
        // "last vehicle": the one under the player's eyes is the one
        // a dump or a strip means.
        let near = unsafe {
            self.native(
                GET_CLOSEST_VEHICLE,
                &[pos[0], pos[1], 40.0f32.to_bits() as u64, 0, 0],
            )
        }?;
        if near[0] != 0 {
            return Ok([near[0], near[1]]);
        }
        // SAFETY: as above; GET_PLAYERS_LAST_VEHICLE takes no slots.
        let last = unsafe { self.native(GET_PLAYERS_LAST_VEHICLE, &[])? };
        if last[0] != 0 {
            return Ok([last[0], last[1]]);
        }
        Err("no vehicle near the player".into())
    }

    /// Remembers a spawned vehicle's reference, place and reach: a
    /// later spawn at the same spot retires it
    /// ([`Self::retire_spawned`]).
    fn note_spawned(&self, veh: [u64; 2], at: [f32; 3], reach: f32) {
        let Ok(mut spawned) = SPAWNED.lock() else {
            return;
        };
        spawned.retain(|(g, _, _)| *g != veh);
        spawned.push((veh, at, reach));
        if spawned.len() > 32 {
            spawned.remove(0);
        }
    }

    /// Retires the tracked spawns sitting where `at` is, `keep` aside:
    /// the earlier spawn at the same spot disappears when a new one
    /// lands. Only a vehicle still within reach of the new spot is
    /// touched — one driven off, or a recycled reference, stays — and
    /// a spawn never retires one much bigger than itself: a car landing
    /// near a parked plane does not delete the plane.
    ///
    /// # Safety
    /// On the title's thread; each native called is one this image
    /// answered before.
    unsafe fn retire_spawned(&self, keep: [u64; 2], at: [f32; 3], reach: f32) {
        let mut victims = Vec::new();
        {
            let Ok(mut spawned) = SPAWNED.lock() else {
                return;
            };
            let mut i = 0;
            while i < spawned.len() {
                let (g, p, r) = spawned[i];
                let near = g != keep && r <= reach + 2.0 && {
                    let dx = p[0] - at[0];
                    let dy = p[1] - at[1];
                    let dz = p[2] - at[2];
                    // The fan of candidate spots spreads further
                    // than the drop distance: a spawn counts as
                    // "the same place" out to the fan's reach.
                    dx * dx + dy * dy + dz * dz < 400.0
                };
                if near {
                    victims.push(spawned.remove(i));
                } else {
                    i += 1;
                }
            }
        }
        for (veh, home, _) in victims {
            // Still there and still where it spawned — a driven-off or
            // recycled reference is not ours to retire.
            // SAFETY: as above; DOES_ENTITY_EXIST takes the two slots.
            let there = unsafe { self.native(DOES_ENTITY_EXIST, &[veh[0], veh[1]]) }
                .map(|out| out.first().copied().unwrap_or(0) != 0)
                .unwrap_or(false);
            if !there {
                log(&format!(
                    "spawn: earlier spawn {:#x} {:#x} already gone",
                    veh[0], veh[1]
                ));
                continue;
            }
            // SAFETY: as above; GET_ENTITY_COORDS takes the two slots
            // and a flag, answering the place as two packed floats.
            let near = unsafe { self.native(GET_ENTITY_COORDS, &[veh[0], veh[1], 1]) }
                .map(|c| {
                    let (cx, cy, cz) = (
                        f32::from_bits(c[0] as u32),
                        f32::from_bits((c[0] >> 32) as u32),
                        f32::from_bits(c[1] as u32),
                    );
                    // Still where it spawned — its own drop place, not
                    // the new spawn's: a vehicle parked at the fan's
                    // edge is still ours to retire, one driven off is
                    // not.
                    let dx = cx - home[0];
                    let dy = cy - home[1];
                    let dz = cz - home[2];
                    dx.is_finite()
                        && dy.is_finite()
                        && dz.is_finite()
                        && dx * dx + dy * dy + dz * dz < 225.0
                })
                .unwrap_or(false);
            if !near {
                log(&format!(
                    "spawn: earlier spawn {:#x} {:#x} drove off — kept",
                    veh[0], veh[1]
                ));
                continue;
            }
            let mut gone = false;
            for &hash in &DELETE_ENTITY {
                if self.natives.find(hash).is_none() {
                    continue;
                }
                log(&format!(
                    "spawn retire: {:#x} {:#x} trying delete {hash:#018x}",
                    veh[0], veh[1]
                ));
                // SAFETY: as above; a delete guess takes the two slots.
                if unsafe { self.native(hash, &[veh[0], veh[1]]) }.is_ok() {
                    gone = true;
                    break;
                }
            }
            if !gone {
                // SAFETY: as above; SET_ENTITY_COORDS takes the place as
                // two packed floats, like the settle's drops.
                let [xb, yb, zb] = [at[0], at[1], at[2] - 500.0].map(f32::to_bits);
                let place = [u64::from(xb) | (u64::from(yb) << 32), u64::from(zb)];
                let _ = unsafe {
                    self.native(
                        SET_ENTITY_COORDS,
                        &[veh[0], veh[1], place[0], place[1], 0, 0, 0, 1, 0],
                    )
                };
            }
            log(&format!(
                "spawn: retired the earlier spawn {:#x} {:#x} ({})",
                veh[0],
                veh[1],
                if gone {
                    "deleted"
                } else {
                    "dropped under the map"
                }
            ));
        }
    }

    /// Wakes a freshly placed vehicle's physics: collision on and a
    /// small downward velocity, so a spawned or settled vehicle drops
    /// onto the ground instead of hanging where it was put until the
    /// player bumps it.
    ///
    /// # Safety
    /// On the title's thread; both natives were answered before on
    /// this image.
    unsafe fn wake_vehicle(&self, veh: [u64; 2]) {
        // The creation worker can leave a fresh vehicle frozen or
        // asleep: unfreeze it, collision on, a small downward velocity
        // so it drops the last metre onto the ground. Each candidate
        // native that this image knows is tried; the ones it does not
        // have answer an error, ignored.
        let mut woke = Vec::new();
        for (hash, args) in [
            (FREEZE_ENTITY_POSITION, [veh[0], veh[1], 0].as_slice()),
            (SET_ENTITY_COLLISION, [veh[0], veh[1], 1, 1].as_slice()),
            (
                SET_ENTITY_VELOCITY,
                [veh[0], veh[1], 0, (-1.0f32).to_bits() as u64].as_slice(),
            ),
        ] {
            log(&format!(
                "spawn: waking {:#x} {:#x} trying {hash:#018x}",
                veh[0], veh[1]
            ));
            // SAFETY: forwarded from this function's contract; a form
            // the title does not know changes nothing.
            if unsafe { self.native(hash, args) }.is_ok() {
                woke.push(hash);
            }
        }
        if !woke.is_empty() {
            log(&format!(
                "spawn: woke vehicle {:#x} {:#x} ({woke:x?})",
                veh[0], veh[1]
            ));
        }
    }

    /// Freezes a freshly placed vehicle where it is and queues its
    /// physics wake ~15 frames on. The dense-area crash this prevents:
    /// the drop, the collision on and the physics activation all in the
    /// one frame the area is still streaming the fresh model in — the
    /// freeze keeps the vehicle inert while the title catches up, and
    /// the wake then drops it onto the ground once it has.
    ///
    /// # Safety
    /// On the title's thread; the freeze native was answered before on
    /// this image.
    unsafe fn defer_wake(&self, veh: [u64; 2], frame: u64) {
        // SAFETY: forwarded from this function's contract; the freeze
        // on the vehicle's reference.
        let _ = unsafe { self.native(FREEZE_ENTITY_POSITION, &[veh[0], veh[1], 1]) };
        let mut wakes = SPAWN_WAKE.lock().unwrap_or_else(|e| e.into_inner());
        // One wake per vehicle: a re-settled spawn does not pile them.
        wakes.retain(|(_, v)| *v != veh);
        wakes.push((frame + 15, veh));
    }

    /// Whether this executable has the vehicle creation request's
    /// pieces (CptnTrainer's `vehicle_spawn::available`): the natives it
    /// asks and the two code addresses it calls directly, each checked
    /// to be committed executable memory of the image.
    fn vehicle_spawn_ready(&self) -> bool {
        const NEEDED: &[u64] = &[
            PLAYER_PED_ID,
            GET_ENTITY_COORDS,
            DOES_ENTITY_EXIST,
            ENTITY_MODEL,
            MODEL_IS_VALID,
            MODEL_IS_VEHICLE,
            MODEL_REQUEST,
            MODEL_LOADED,
            MODEL_RELEASE,
            COLLISION_REQUEST,
        ];
        NEEDED.iter().all(|hash| self.natives.find(*hash).is_some())
            && self.executable_code(VEHICLE_SPAWN_SUBMIT_RVA)
            && self.executable_code(ENTITY_GUID_RVA)
    }

    /// Whether `rva` into the image is committed executable memory —
    /// CptnTrainer's `executable`: a fixed offset only counts when this
    /// build really has code there.
    fn executable_code(&self, rva: usize) -> bool {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ,
            PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_NOACCESS,
            VirtualQuery,
        };
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is a valid out-buffer of its own size; the
        // queried address need not be valid (the call answers 0 then).
        let got = unsafe {
            VirtualQuery(
                (self.base + rva) as *const _,
                &mut info,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        got != 0
            && info.State == MEM_COMMIT
            && info.AllocationBase == self.base as *mut _
            && info.Protect & (PAGE_GUARD | PAGE_NOACCESS) == 0
            && info.Protect
                & (PAGE_EXECUTE
                    | PAGE_EXECUTE_READ
                    | PAGE_EXECUTE_READWRITE
                    | PAGE_EXECUTE_WRITECOPY)
                != 0
    }

    /// Starts the creation request for the model `key` (CptnTrainer's
    /// `vehicle_spawn::spawn`): the model is asked for now, and
    /// [`Self::vehicle_spawn_tick`] submits the request once it is
    /// loaded and watches the pool for the vehicle it makes. `Ok(None)`
    /// when this executable lacks the request's pieces or the attempt
    /// fails — the caller falls back to the title's own spawn; `Err`
    /// only when a spawn is already on its way.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn vehicle_spawn_begin(&self, key: u64, frame: u64) -> Result<Option<String>, String> {
        if !self.vehicle_spawn_ready() {
            return Ok(None);
        }
        if VEHICLE_SPAWN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
        {
            return Err("a vehicle spawn is already on its way".into());
        }
        // SAFETY: as above; any failure inside falls back to the title's
        // own spawn, which reports its own errors.
        match unsafe { self.vehicle_spawn_begin_inner(key, frame) } {
            Ok(line) => Ok(Some(line)),
            Err(why) => {
                log(&format!(
                    "vehicle creation request not started: {why} — the title's spawn stands in"
                ));
                Ok(None)
            }
        }
    }

    /// [`Self::vehicle_spawn_begin`]'s attempt itself.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn vehicle_spawn_begin_inner(&self, key: u64, frame: u64) -> Result<String, String> {
        // SAFETY: forwarded from this function's contract.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
        if me[0] == 0 {
            return Err("no player reference".into());
        }
        let ped = [me[0], me[1]];
        // The key must name a vehicle model, or the request is refused
        // later anyway — the title's own spawn is the fallback.
        for hash in [MODEL_IS_VALID, MODEL_IS_VEHICLE] {
            // SAFETY: as above; the model gates take the key alone.
            let ok = unsafe { self.native(hash, &[key]) }?;
            if ok[0] == 0 {
                return Err(format!(
                    "the key is no vehicle model ({hash:#018x} answered 0)"
                ));
            }
        }
        // SAFETY: as above; the player's place and heading.
        let here = unsafe { self.native(GET_ENTITY_COORDS, &[ped[0], ped[1], 1]) }?;
        let (x, y, z) = (
            f32::from_bits(here[0] as u32),
            f32::from_bits((here[0] >> 32) as u32),
            f32::from_bits(here[1] as u32),
        );
        if !(x.is_finite() && y.is_finite() && z.is_finite()) {
            return Err("the player's place is not a place".into());
        }
        // SAFETY: as above; the ped's heading for the request.
        let heading = unsafe { self.entity_heading(ped) };
        // Straight ahead at the kind's reach, one metre up: the
        // creation worker settles it on the ground itself.
        let reach = self.spawn_reach(key);
        let target = [
            x - heading.sin() * reach,
            y + heading.cos() * reach,
            z + 1.0,
        ];
        // SAFETY: as above; MODEL_REQUEST takes the key alone.
        unsafe { self.native(MODEL_REQUEST, &[key]) }?;
        *VEHICLE_SPAWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(SpawnJob {
            ped,
            model: key,
            target,
            heading,
            reach,
            started: frame,
            submitted: 0,
            next_poll: frame,
            pool_storage: 0,
            pool_slots: 0,
            pool_capacity: 0,
            before: Vec::new(),
        });
        Ok(format!(
            "vehicle {key:#x}: creation requested at {target:?}, made a few frames on"
        ))
    }

    /// The ped's heading in radians for the request: the heading native
    /// when this build has it, else derived from the forward vector
    /// (`forward = (-sin h, cos h)`).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn entity_heading(&self, ped: [u64; 2]) -> f32 {
        // SAFETY: forwarded from this function's contract; a missing or
        // failing native only means the fallback below is used.
        if self.natives.find(ENTITY_HEADING).is_some()
            && let Ok(out) = unsafe { self.native(ENTITY_HEADING, &[ped[0], ped[1]]) }
        {
            let h = f32::from_bits(out[0] as u32);
            if h.is_finite() {
                // The request's heading is radians; a build answering
                // degrees is turned, a radians answer kept.
                return if h.abs() > std::f32::consts::TAU {
                    h.to_radians()
                } else {
                    h
                };
            }
        }
        // SAFETY: as above; the forward vector is a Vector3 in two slots.
        if let Ok(fwd) = unsafe { self.native(GET_ENTITY_FORWARD_VECTOR, &[ped[0], ped[1]]) } {
            let (fx, fy) = (
                f32::from_bits(fwd[0] as u32),
                f32::from_bits((fwd[0] >> 32) as u32),
            );
            if fx.is_finite() && fy.is_finite() && (fx != 0.0 || fy != 0.0) {
                return (-fx).atan2(fy);
            }
        }
        0.0
    }

    /// How far ahead of the player a spawn of this model drops, by the
    /// roster's kind: cars and bikes close, the bigger classes further
    /// — a truck or a plane 4 m out sits inside the player and inside
    /// the spawn before it.
    fn spawn_reach(&self, key: u64) -> f32 {
        let kind = crate::vehicles::VEHICLES
            .iter()
            .find(|v| model_key(v.model) == key)
            .map(|v| v.kind);
        match kind {
            Some("Cars" | "Motorcycles & bicycles") => 4.0,
            Some("Trucks, vans & utility" | "Army & Emergency") => 8.0,
            Some("Boats") => 12.0,
            _ => 15.0,
        }
    }

    /// Whether the model's spawn is settled the safe way — aircraft and
    /// boats: the big, slow-streaming classes whose half-built entities
    /// the closest-vehicle enumeration of the cars' settle cannot
    /// survive touching. Cars and the smaller classes keep the settle
    /// that serves them well.
    fn spawn_needs_safe_settle(&self, key: u64) -> bool {
        let kind = crate::vehicles::VEHICLES
            .iter()
            .find(|v| model_key(v.model) == key)
            .map(|v| v.kind);
        matches!(kind, Some("Aircraft" | "Boats"))
    }

    /// The creation request's state machine, one frame of it
    /// (CptnTrainer's `vehicle_spawn::tick`): waits for the model, submits
    /// the request once, then watches the pool for the vehicle it made —
    /// which is then stripped like every spawn.
    ///
    /// # Safety
    /// On the title's thread, from `work`.
    unsafe fn vehicle_spawn_tick(&self, frame: u64) {
        let mut slot = VEHICLE_SPAWN.lock().unwrap_or_else(|e| e.into_inner());
        let Some(job) = slot.take() else { return };
        match unsafe { self.vehicle_spawn_step(job, frame) } {
            SpawnStep::Active(next) => *slot = Some(next),
            SpawnStep::Done => {}
        }
    }

    /// One frame of [`Self::vehicle_spawn_tick`].
    ///
    /// # Safety
    /// On the title's thread, from `work`.
    unsafe fn vehicle_spawn_step(&self, mut job: SpawnJob, frame: u64) -> SpawnStep {
        /// CptnTrainer's limits: twenty seconds overall, a poll every
        /// ~100 ms of updates, a submit retry every ~250 ms. The poll
        /// is tighter than CptnTrainer's: the pool diff is one 64 KiB
        /// read, and halving the wait is what makes the spawn feel
        /// instant instead of a beat late.
        const TIMEOUT: u64 = 1200;
        const POLL: u64 = 3;
        const RETRY: u64 = 15;
        macro_rules! finish {
            ($why:expr) => {{
                // SAFETY: as above; MODEL_RELEASE takes the key alone.
                let _ = unsafe { self.native(MODEL_RELEASE, &[job.model]) };
                log(&format!("update {frame}: vehicle spawn: {}", $why));
                return SpawnStep::Done;
            }};
        }
        // The player the request was made for must still be there.
        // SAFETY: as above; PLAYER_PED_ID takes nothing.
        match unsafe { self.native(PLAYER_PED_ID, &[]) } {
            Ok(me) if me[0] != 0 && me[0] == job.ped[0] && me[1] == job.ped[1] => {}
            _ => finish!("the player is gone, request dropped"),
        }
        if frame >= job.started + TIMEOUT {
            // A submitted request may still have made its vehicle:
            // the clean-up covers it even though the watch ended.
            if job.submitted != 0 {
                SPAWN_CLEAN
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(frame + 30);
            }
            finish!("timed out");
        }
        if job.submitted == 0 {
            // SAFETY: as above; MODEL_LOADED takes the key alone. It is
            // checked every frame so the request goes out the frame the
            // model lands, not up to POLL frames later.
            let loaded = unsafe { self.native(MODEL_LOADED, &[job.model]) }
                .map(|out| out[0] != 0)
                .unwrap_or(false);
            if !loaded {
                // The spot's collision, asked for ahead of the drop on
                // the poll cadence while the model streams in.
                if frame >= job.next_poll {
                    job.next_poll = frame + POLL;
                    let [x, y, z] = job.target;
                    let xb = x.to_bits() as u64;
                    let yb = y.to_bits() as u64;
                    let zb = z.to_bits() as u64;
                    let pos = [xb | (yb << 32), zb];
                    // SAFETY: as above; COLLISION_REQUEST takes the place's two slots.
                    let _ = unsafe { self.native(COLLISION_REQUEST, &pos) };
                }
                return SpawnStep::Active(job);
            }
            // A refused submit cools down on next_poll.
            if frame < job.next_poll {
                return SpawnStep::Active(job);
            }
            job.next_poll = frame + POLL;
            {
                let [x, y, z] = job.target;
                let xb = x.to_bits() as u64;
                let yb = y.to_bits() as u64;
                let zb = z.to_bits() as u64;
                let pos = [xb | (yb << 32), zb];
                // SAFETY: as above; COLLISION_REQUEST takes the place's two slots.
                let _ = unsafe { self.native(COLLISION_REQUEST, &pos) };
            }
            let Some((storage, _stride, slots_addr, capacity)) = self.vehicle_pool() else {
                finish!("the vehicle pool was not found");
            };
            let Some(before) = self.pool_slots(capacity, slots_addr) else {
                finish!("the vehicle pool's slots were not readable");
            };
            job.pool_storage = storage;
            job.pool_slots = slots_addr;
            job.pool_capacity = capacity;
            job.before = before;
            // The request, as the title's worker reads it.
            let mut request = SpawnRequest {
                model: job.model,
                random_type: 0,
                reserved0: 0,
                variation: 0,
                variation_hash: 0,
                region: -1,
                position: [job.target[0], job.target[1], job.target[2], 0.0],
                heading: 0.0,
                ground_offset: 0.0,
                flags: [0; 0x18],
                tuning: 0.0,
                placement_radius: (job.reach * 0.75).clamp(3.0, 12.0),
                reserved1: 0,
                mod_capacity: 9,
                mod_count: 0,
                mods: 0,
                inline_mods: [0; 9],
                reserved2: [0; 3],
                rotation: [0.0; 4],
                script_hash: 0,
                source_index: -1,
                extra_tuning: 0.0,
                reserved3: 0,
            };
            // SAFETY: `request` is a live local; the pointer names its
            // own inline mods, as the worker expects even empty.
            request.mods = std::ptr::addr_of!(request.inline_mods) as u64;
            request.flags[0x3A - 0x38] = 1;
            request.flags[0x45 - 0x38] = 1;
            request.heading = job.heading;
            // The submit: (request, callbacks, status) -> request id.
            // SAFETY: `request` outlives the call; the callbacks are
            // optional and left zeroed, as CptnTrainer leaves them.
            #[repr(align(16))]
            struct Callbacks([usize; 12]);
            let callbacks = Callbacks([0; 12]);
            let mut status = 0i32;
            // The submit inside the vehguard: the request is a layout
            // the title's worker reads, and a worker-side shape that is
            // not what the port expects faults in the title's own code —
            // a refused spawn, never a crash (Kerosene's SEH contract).
            let submit_at = self.base + VEHICLE_SPAWN_SUBMIT_RVA as usize;
            let id = unsafe {
                super::vehguard::guarded4(
                    submit_at,
                    std::ptr::addr_of_mut!(request) as usize as u64,
                    callbacks.0.as_ptr() as usize as u64,
                    std::ptr::addr_of_mut!(status) as usize as u64,
                    0,
                ) as u32
            };
            if status == 1 && id == u32::MAX {
                job.next_poll = frame + RETRY;
                return SpawnStep::Active(job);
            }
            if status != 5 || id == u32::MAX {
                finish!(format!(
                    "the creation request was refused (status {status}, id {id})"
                ));
            }
            job.submitted = frame;
            log(&format!(
                "update {frame}: vehicle spawn: request {id} submitted for {:#x}",
                job.model
            ));
            return SpawnStep::Active(job);
        }
        // Submitted: the pool's diff names the vehicle it made, on the
        // poll cadence.
        if frame < job.next_poll {
            return SpawnStep::Active(job);
        }
        job.next_poll = frame + POLL;
        let (found, guid) = self.vehicle_spawn_find(&job);
        match found {
            // The request was accepted: whatever the watch concluded,
            // the vehicle it made still gets the clean-up.
            -1 | 2 => {
                SPAWN_CLEAN
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(frame + 30);
                finish!(match found {
                    -1 => "the vehicle pool changed under the request".to_string(),
                    _ => "more than one new matching vehicle: result ambiguous".to_string(),
                });
            }
            1 => {
                // The fresh vehicle, by its GUID: cleaned like every
                // spawn — doors unlocked, stolen/wanted flag cleared — and stood on
                // the ground properly.
                // SAFETY: as above; the strip's natives take the two slots.
                match unsafe { self.strip_vehicle(guid, job.ped) } {
                    Ok(line) => log(&format!("update {frame}: spawn clean-up: {line}")),
                    Err(why) => log(&format!("update {frame}: spawn clean-up: {why}")),
                }
                // SAFETY: as above; PLACE_ENTITY_ON_GROUND_PROPERLY takes
                // the reference's two slots and a flag.
                let _ =
                    unsafe { self.native(PLACE_ENTITY_ON_GROUND_PROPERLY, &[guid[0], guid[1], 1]) };
                self.note_spawned(guid, job.target, job.reach);
                // SAFETY: as above; every native it calls was answered
                // before on this image.
                unsafe { self.retire_spawned(guid, job.target, job.reach) };
                unsafe { self.defer_wake(guid, frame) };
                // Spawn inside (chiev-vi and Kerosene default it on):
                // the player takes the driver's seat once the vehicle
                // is down.
                if SPAWN_INSIDE.load(Ordering::Relaxed) {
                    // SAFETY: as above; ped, vehicle, seat -1 (driver).
                    let _ = unsafe {
                        self.native(
                            SET_PED_INTO_VEHICLE,
                            &[job.ped[0], job.ped[1], guid[0], guid[1], (-1i64) as u64],
                        )
                    };
                    // Kerosene's lesson: the warp does not always take
                    // on the first frame — the retries run with the
                    // wakes while the vehicle settles.
                    SPAWN_SEAT
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push((frame + 6, guid, 6));
                }
                // SAFETY: as above; MODEL_RELEASE takes the key alone.
                let _ = unsafe { self.native(MODEL_RELEASE, &[job.model]) };
                log(&format!(
                    "update {frame}: vehicle spawn: {:#x} made at {:?} (guid {:#x} {:#x})",
                    job.model, job.target, guid[0], guid[1]
                ));
                SpawnStep::Done
            }
            _ => SpawnStep::Active(job),
        }
    }

    /// The vehicle pool's (storage, stride, slots address, capacity),
    /// checked as CptnTrainer's `pool()` checks it.
    fn vehicle_pool(&self) -> Option<(usize, u32, usize, u32)> {
        self.pool_at(VEHICLE_POOL_RVA)
    }

    /// A pool owner's (storage, stride, slots address, capacity) at the
    /// table's offset — the vehicle and ped pools share the layout.
    fn pool_at(&self, rva: usize) -> Option<(usize, u32, usize, u32)> {
        let owner = mem::read_u64(self.base + rva)? as usize;
        if owner == 0 {
            return None;
        }
        let storage = mem::read_u64(owner)? as usize;
        let stride = mem::read_u32(owner + 0x08)?;
        let capacity = mem::read_u32(owner + 0x0C)?;
        let slots = mem::read_u64(owner + 0x28)? as usize;
        let mask = mem::read_u32(owner + 0x30)?;
        (storage != 0
            && slots != 0
            && stride == 0x100
            && capacity > 0
            && capacity <= 16384
            && mask == 0x1FFFF)
            .then_some((storage, stride, slots, capacity))
    }

    /// The pool's slot values, one `u32` each.
    fn pool_slots(&self, capacity: u32, slots: usize) -> Option<Vec<u32>> {
        let mut buf = vec![0u8; capacity as usize * 4];
        if !mem::read(slots, &mut buf) {
            return None;
        }
        Some(
            buf.chunks_exact(4)
                .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
                .collect(),
        )
    }


    /// Resolve the natives' two-slot vehicle reference to its entity and
    /// ECS id through the title's own resolver.
    ///
    /// # Safety
    /// On the title's thread; `vehicle` is the two-slot script reference
    /// returned by the vehicle natives in the same frame.
    unsafe fn vehicle_entity(&self, vehicle: [u64; 2]) -> Option<(usize, u32)> {
        static ENTITY_OK: OnceLock<bool> = OnceLock::new();
        let ok = *ENTITY_OK.get_or_init(|| {
            let mut entity_code = [0u8; 8];
            mem::read(self.base + ENTITY_FROM_GUID_RVA, &mut entity_code)
                && entity_code == ENTITY_FROM_GUID_CODE
        });
        if !ok {
            return None;
        }
        // SAFETY: byte-verified above, on this build, called on the
        // title's thread behind the vehguard; `vehicle` lives for the
        // call and is the natives' reference shape.
        let entity = unsafe {
            super::vehguard::guarded4(self.base + ENTITY_FROM_GUID_RVA, vehicle.as_ptr() as u64, 0, 0, 0)
        } as usize;
        if entity < 0x1_0000 {
            return None;
        }
        let entity_id = mem::read_u32(entity + 0x9C)?;
        Some((entity, entity_id))
    }

    /// The vehicle's powertrain/gearbox component, resolved through the
    /// title's own byte-verified resolver.
    ///
    /// # Safety
    /// On the title's thread; `vehicle` is the two-slot script reference
    /// returned by the vehicle natives in the same frame.
    unsafe fn vehicle_powertrain(&self, vehicle: [u64; 2]) -> Option<usize> {
        static POWERTRAIN_OK: OnceLock<bool> = OnceLock::new();
        let ok = *POWERTRAIN_OK.get_or_init(|| {
            let mut comp_code = [0u8; 12];
            mem::read(self.base + POWERTRAIN_COMP_RVA, &mut comp_code)
                && comp_code == POWERTRAIN_COMP_CODE
        });
        if !ok {
            return None;
        }
        // SAFETY: as above; same-frame vehicle reference.
        let (_, entity_id) = unsafe { self.vehicle_entity(vehicle) }?;
        // SAFETY: byte-verified above, on this build, with the entity id
        // it expects — behind the vehguard.
        let comp = unsafe {
            super::vehguard::guarded4(self.base + POWERTRAIN_COMP_RVA, u64::from(entity_id), 0, 0, 0)
        } as usize;
        (comp >= 0x1_0000).then_some(comp)
    }

    /// The vehicle powertrain's engaged gear as the driver counts it:
    /// 0 reverse, -1 neutral, 1..N forward. Gearbox index 0 is reverse and
    /// positive indices already match the forward gear number.
    ///
    /// # Safety
    /// On the title's thread; `vehicle` is the two-slot script reference
    /// returned by the vehicle natives in the same frame.
    unsafe fn vehicle_gear(&self, vehicle: [u64; 2]) -> Option<i32> {
        // SAFETY: forwarded from this function's contract.
        let comp = unsafe { self.vehicle_powertrain(vehicle) }?;
        let count = mem::read_u32(comp + POWERTRAIN_GEAR_COUNT)? as i32;
        let engaged = mem::read_u32(comp + POWERTRAIN_ENGAGED_GEAR)? as i32;
        // The bike reading happens here, on the speedometer's own
        // sampling: the model answers once per gear read, nothing
        // loops or caches it anywhere else. A model outside the
        // roster — or a failed read — is a car: that decode is the
        // proven one.
        let model = unsafe { self.native(ENTITY_MODEL, &[vehicle[0], vehicle[1]]) }
            .ok()
            .map(|r| r[0]);
        let bike = model.is_some_and(crate::vehicles::is_bike_key);
        decode_engaged_gear(engaged, count, bike)
    }

    /// The power-source angular velocity the title's dashboard itself
    /// uses, converted to RPM. This deliberately does not use the
    /// misnamed script native: static analysis shows that native returns
    /// a ratio, while the dashboard multiplies entry +0x34 by 9.549296.
    ///
    /// # Safety
    /// On the title's thread; `vehicle` is the two-slot script reference
    /// returned by the vehicle natives in the same frame.
    unsafe fn vehicle_rpm(&self, vehicle: [u64; 2]) -> Option<(f32, f32)> {
        static RPM_OK: OnceLock<bool> = OnceLock::new();
        let ok = *RPM_OK.get_or_init(|| {
            let mut comp_code = [0u8; 12];
            mem::read(self.base + ENGINE_COMP_RVA, &mut comp_code)
                && comp_code == ENGINE_COMP_CODE
        });
        if !ok {
            return None;
        }
        // SAFETY: as above; same-frame vehicle reference.
        let (_, entity_id) = unsafe { self.vehicle_entity(vehicle) }?;
        // SAFETY: byte-verified above, on this build, with the entity id
        // it expects — behind the vehguard.
        let comp = unsafe {
            super::vehguard::guarded4(self.base + ENGINE_COMP_RVA, u64::from(entity_id), 0, 0, 0)
        } as usize;
        if comp < 0x1_0000 {
            return None;
        }
        let count = mem::read_u32(comp + ENGINE_COUNT)? as usize;
        let entries = mem::read_u64(comp + ENGINE_ENTRIES)? as usize;
        if entries < 0x1_0000 || count == 0 {
            return None;
        }
        // Hybrids can expose more than one power source. The dashboard's
        // own selector favours the dominant source (entry +0x98); use the
        // same ordering instead of averaging an engine with a motor.
        let entry_count = count.min(8);
        let raw_entries = mem::read_vec(entries, entry_count * ENGINE_ENTRY_STRIDE)?;
        let mut best: Option<(f32, f32, f32)> = None;
        for i in 0..entry_count {
            let raw = &raw_entries[i * ENGINE_ENTRY_STRIDE..(i + 1) * ENGINE_ENTRY_STRIDE];
            let f32_at = |at: usize| f32::from_le_bytes(raw[at..at + 4].try_into().unwrap());
            let angular = f32_at(ENGINE_ENTRY_RAD_S);
            let max_angular = f32_at(ENGINE_ENTRY_TOP_RAD_S);
            let weight = f32_at(ENGINE_ENTRY_WEIGHT);
            if !angular.is_finite() || angular < 0.0 || !max_angular.is_finite() {
                continue;
            }
            let weight = if weight.is_finite() { weight } else { 0.0 };
            if best.is_none_or(|(bw, _, _)| weight >= bw) {
                best = Some((weight, angular, max_angular));
            }
        }
        let (_, angular, max_angular) = best?;
        let rpm = angular * RAD_S_TO_RPM;
        let rpm_top = max_angular * RAD_S_TO_RPM;
        (rpm.is_finite()
            && rpm >= 0.0
            && rpm < 30_000.0
            && rpm_top.is_finite()
            && rpm_top >= 500.0
            && rpm_top < 30_000.0)
            .then_some((rpm, rpm_top))
    }

    /// The entity's script GUID (Low, High) — the reference the natives
    /// take — from its pool address (CptnTrainer's `guid`, RVA
    /// [`ENTITY_GUID_RVA`]).
    ///
    /// # Safety
    /// On the title's thread; `entity` is a pool slot the caller just
    /// validated.
    unsafe fn entity_guid(&self, entity: usize) -> [u64; 2] {
        /// The GUID out-buffer, 16-byte aligned as the title's `scrGuid`.
        #[repr(align(16))]
        struct Out([u64; 2]);
        let mut out = Out([0; 2]);
        // SAFETY: checked executable by `vehicle_spawn_ready`; the
        // title's own function on a live pool entity, behind the vehguard.
        unsafe {
            super::vehguard::guarded4(self.base + ENTITY_GUID_RVA, entity as u64, out.0.as_mut_ptr() as u64, 2, 0)
        };
        out.0
    }


    /// The walk's stopping step, logged when it moves — a stuck spawn
    /// says exactly which table it is stuck in rather than holding its
    /// silence.
    fn safe_step_moved(&self, job: &mut SafeSettle, frame: u64, step: &'static str) {
        if job.last_step != step {
            job.last_step = step;
            log(&format!("update {frame}: safe settle: the id walk now stops at: {step}"));
        }
    }

    /// The entity check's stopping step, same accounting as the walk's.
    fn safe_check_moved(&self, job: &mut SafeSettle, frame: u64, check: &'static str) {
        if job.last_check != check {
            job.last_check = check;
            log(&format!(
                "update {frame}: safe settle: the entity checks now stop at: {check}"
            ));
        }
    }

    /// One frame of a safe settle's memory proof: the completion
    /// global's watch, the id's table walk, the entity's verification —
    /// every step a plain memory read, every transition into the log.
    /// Answers the proven entity and its id, only when memory itself
    /// vouches for all of it. The poll's cost is accounted on the job:
    /// the proof is meant to be close to free and the numbers say
    /// whether that holds.
    fn safe_settle_probe(&self, job: &mut SafeSettle, frame: u64) -> Option<(usize, u32)> {
        let t0 = std::time::Instant::now();
        job.polls += 1;
        let out = self.safe_settle_probe_inner(job, frame);
        job.poll_cost += t0.elapsed();
        // The heartbeat: a waiting spawn breathes into the log every
        // couple of seconds with where it stands and what it cost.
        if out.is_none() && job.last_beat.elapsed() > Duration::from_millis(2000) {
            job.last_beat = std::time::Instant::now();
            log(&format!(
                "update {frame}: safe settle: {} ms in — walk at [{}], checks at [{}], {} new slots occupied now, {} polls costing {:?} so far",
                job.started.elapsed().as_millis(),
                job.last_step,
                job.last_check,
                job.new_slots_seen,
                job.polls,
                job.poll_cost
            ));
        }
        out
    }

    /// The probe itself, without the accounting (see
    /// [`Self::safe_settle_probe`]). The scan is the pool diff's memory
    /// half: slots empty when the spawn was asked, occupied now — the
    /// one whose archetype answers the asked model's key is the fresh
    /// vehicle. The completion global is the title's own timing signal
    /// on top, and the proof is the writes settling: construction is a
    /// write storm, so a signature that stops moving is a finished
    /// entity — machine-independent by nature, no frames counted.
    fn safe_settle_probe_inner(&self, job: &mut SafeSettle, frame: u64) -> Option<(usize, u32)> {
        // The completion global watch: noisy (the cheat system rewrites
        // it around deletions and retries) but the first movement is
        // still the construction's own duration on this machine.
        if let Some(global) = mem::read_u32(self.base + CHEAT_SPAWNED_ID_RVA) {
            if global != 0 && global != job.cheat_before && job.completion_ms.is_none() {
                let ms = job.started.elapsed().as_millis();
                job.completion_ms = Some(ms);
                log(&format!(
                    "update {frame}: safe settle: completion fired after {ms} ms — id {global:#x} (construction time)"
                ));
            }
        }
        // The pool scan runs every third frame, not every one: the
        // full slot array is the proof's one expensive read, the proof
        // itself never needs a granularity finer than a few dozen
        // milliseconds — the cost divides by three for the same answer.
        if !frame.is_multiple_of(3) {
            return None;
        }
        // The pool scan: the slots empty at the call, occupied now.
        let Some(snap) = job.snap.as_ref() else {
            self.safe_step_moved(job, frame, "no pool snapshot");
            return None;
        };
        let Some((storage, stride, slots_addr, capacity)) = self.vehicle_pool() else {
            self.safe_step_moved(job, frame, "pool unresolved");
            return None;
        };
        if storage != snap.storage || slots_addr != snap.slots_addr || capacity != snap.capacity {
            self.safe_step_moved(job, frame, "pool moved under us");
            return None;
        }
        let Some(after) = self.pool_slots(capacity, slots_addr) else {
            self.safe_step_moved(job, frame, "slots unreadable");
            return None;
        };
        let mut hit: Option<(usize, u32, u8, u64, usize)> = None;
        let mut hits = 0usize;
        job.new_slots_seen = 0;
        for (i, &slot) in after.iter().enumerate() {
            if i >= snap.before.len() {
                break;
            }
            const MASK: u32 = 0x1FFFF;
            if slot == snap.before[i] || (slot & MASK) != MASK {
                continue;
            }
            job.new_slots_seen += 1;
            let entity = storage + i * stride as usize;
            let archetype = mem::read_u64(entity + 0x20).unwrap_or(0);
            let key = if archetype != 0 {
                mem::read_u64(archetype as usize + 0x60).unwrap_or(0)
            } else {
                0
            };
            let mut kind = [0u8; 1];
            mem::read(entity + 0x30, &mut kind);
            // Whatever the first new slot is — ours or passing traffic —
            // its shape is the scan's baseline truth, told once.
            if !job.first_slot_logged {
                job.first_slot_logged = true;
                log(&format!(
                    "update {frame}: safe settle: first new slot {i} — value {slot:#x}, type byte {}, archetype {archetype:#x}, key {key:#018x}",
                    kind[0]
                ));
            }
            if key == job.model {
                hits += 1;
                if hit.is_none() {
                    hit = Some((entity, slot, kind[0], archetype, i));
                }
            }
        }
        let Some((entity, slotval, typebyte, archetype, slotidx)) = hit else {
            self.safe_step_moved(job, frame, "scan: no new slot of our model");
            return None;
        };
        if hits > 1 {
            log(&format!(
                "update {frame}: safe settle: {hits} new slots answer the model — the first is kept"
            ));
        }
        self.safe_step_moved(job, frame, "scan: model slot found");
        let entity_id = mem::read_u32(entity + 0x9C).unwrap_or(0);
        let sig = (typebyte, archetype, entity_id);
        // The first sighting of the entity, dumped whole: the type byte
        // the pool really holds for this class, the id at +0x9C, the
        // completion global as it stands.
        if job.found_entity != Some(entity) {
            job.found_entity = Some(entity);
            job.signature = None;
            let global_now = mem::read_u32(self.base + CHEAT_SPAWNED_ID_RVA).unwrap_or(0);
            log(&format!(
                "update {frame}: safe settle: scan hit — entity {entity:#x} in slot {slotidx} (slot value {slotval:#x}), type byte {typebyte}, archetype {archetype:#x}, id {entity_id:#x}; completion global {global_now:#x}"
            ));
        }
        // The write storm's settling: the type byte, the archetype and
        // the id read identical for a stretch of real time.
        if job.signature != Some(sig) {
            let had = job.signature.is_some();
            job.signature = Some(sig);
            job.sig_changed_at = std::time::Instant::now();
            if had {
                log(&format!(
                    "update {frame}: safe settle: the writes moved — type byte {typebyte}, archetype {archetype:#x}, id {entity_id:#x}"
                ));
            }
        }
        let stable_ms = job.sig_changed_at.elapsed().as_millis();
        if entity_id == 0 {
            self.safe_check_moved(job, frame, "no entity id yet");
            return None;
        }
        if stable_ms < 100 {
            self.safe_check_moved(job, frame, "writes still settling");
            return None;
        }
        if job.completion_ms.is_none() {
            self.safe_check_moved(job, frame, "completion never fired");
            return None;
        }
        self.safe_check_moved(job, frame, "proven");
        Some((entity, entity_id))
    }

    /// The entity's world position the table's way (`veh_get_pos`):
    /// the sector cells at +0x7C/+0x7E scaled by 32 over the origins
    /// at +0x70/+0x74, the height at +0x78 — one 16-byte read, no
    /// native call.
    fn entity_pos(&self, entity: usize) -> Option<[f32; 3]> {
        let b = mem::read_vec(entity + 0x70, 16)?;
        let f = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let cell = |o: usize| i16::from_le_bytes(b[o..o + 2].try_into().unwrap()) as f32;
        Some([
            cell(0x0C) * 32.0 + f(0x00),
            cell(0x0E) * 32.0 + f(0x04),
            f(0x08),
        ])
    }

    /// The pool diff for the submitted request (CptnTrainer's
    /// `find_result`): -1 the pool changed under us, 0 still waiting, 1
    /// one new vehicle of the model near the spot (its GUID in the
    /// answer), 2 ambiguous.
    fn vehicle_spawn_find(&self, job: &SpawnJob) -> (i32, [u64; 2]) {
        let Some((storage, stride, slots_addr, capacity)) = self.vehicle_pool() else {
            return (-1, [0; 2]);
        };
        if storage != job.pool_storage
            || slots_addr != job.pool_slots
            || capacity != job.pool_capacity
        {
            return (-1, [0; 2]);
        }
        let Some(after) = self.pool_slots(capacity, slots_addr) else {
            return (-1, [0; 2]);
        };
        let mut found = 0;
        let mut result = [0u64; 2];
        for (i, &slot) in after.iter().enumerate() {
            const MASK: u32 = 0x1FFFF;
            if slot == job.before[i] || (slot & MASK) != MASK {
                continue;
            }
            let entity = storage + i * stride as usize;
            // A vehicle's pool entry: type 2 at +0x30, its archetype at
            // +0x20, the model's key at archetype +0x60.
            let mut kind = [0u8; 1];
            if !mem::read(entity + 0x30, &mut kind) || kind[0] != 2 {
                continue;
            }
            let Some(archetype) = mem::read_u64(entity + 0x20) else {
                continue;
            };
            if archetype == 0 {
                continue;
            }
            let model = mem::read_u64(archetype as usize + 0x60).unwrap_or(0);
            if model != job.model {
                continue;
            }
            // The slot must still hold the same value: the entity was
            // not recycled since the snapshot — checked before the guid
            // call, which dereferences the entity.
            if mem::read_u32(slots_addr + i * 4) != Some(slot) {
                continue;
            }
            // SAFETY: on the title's thread; the entity passed every
            // check above and its slot was just read stable.
            let guid = unsafe { self.entity_guid(entity) };
            if guid == [0, 0] {
                continue;
            }
            // SAFETY: as above; DOES_ENTITY_EXIST takes the two slots.
            let exists = unsafe { self.native(DOES_ENTITY_EXIST, &[guid[0], guid[1]]) }
                .map(|out| out[0] != 0)
                .unwrap_or(false);
            if !exists {
                continue;
            }
            // SAFETY: as above; GET_ENTITY_COORDS takes the two slots
            // and a flag, answering a Vector3 in two result slots.
            let Ok(at) = (unsafe { self.native(GET_ENTITY_COORDS, &[guid[0], guid[1], 1]) }) else {
                continue;
            };
            let (ex, ey, ez) = (
                f32::from_bits(at[0] as u32),
                f32::from_bits((at[0] >> 32) as u32),
                f32::from_bits(at[1] as u32),
            );
            if !(ex.is_finite() && ey.is_finite() && ez.is_finite()) {
                continue;
            }
            let (dx, dy, dz) = (ex - job.target[0], ey - job.target[1], ez - job.target[2]);
            if dx * dx + dy * dy + dz * dz > 20.0 * 20.0 {
                continue;
            }
            // And still the same slot after the native calls: the
            // entity was not recycled meanwhile (CptnTrainer's check).
            if mem::read_u32(slots_addr + i * 4) != Some(slot) {
                continue;
            }
            result = guid;
            found += 1;
            if found > 1 {
                return (2, result);
            }
        }
        (found, result)
    }

    /// The vehicle a title spawn call just made, found by the pool
    /// diff the creation worker uses ([`Self::vehicle_spawn_find`]):
    /// a slot that was free in `snap` and holds a vehicle of `model`
    /// now. The settle's last resort — it sees the spawn at any
    /// distance and past identical models the closest-vehicle search
    /// cannot tell apart. Of several new matches the one nearest the
    /// player is taken; `ignore` (the closest of the model remembered
    /// before the call) is never it.
    ///
    /// # Safety
    /// On the title's thread, from `work`.
    fn spawn_pool_find(
        &self,
        snap: &SpawnSnap,
        model: u64,
        ignore: u64,
        px: f32,
        py: f32,
        pz: f32,
    ) -> Option<(u64, u64)> {
        let (storage, stride, slots_addr, capacity) = self.vehicle_pool()?;
        if storage != snap.storage
            || stride != snap.stride
            || slots_addr != snap.slots_addr
            || capacity != snap.capacity
        {
            return None;
        }
        let after = self.pool_slots(capacity, slots_addr)?;
        let mut best: Option<(u64, u64, f32)> = None;
        for (i, &slot) in after.iter().enumerate() {
            if i >= snap.before.len() {
                break;
            }
            const MASK: u32 = 0x1FFFF;
            if slot == snap.before[i] || (slot & MASK) != MASK {
                continue;
            }
            let entity = storage + i * stride as usize;
            // A vehicle's pool entry: type 2 at +0x30, its archetype at
            // +0x20, the model's key at archetype +0x60.
            let mut kind = [0u8; 1];
            if !mem::read(entity + 0x30, &mut kind) || kind[0] != 2 {
                continue;
            }
            let Some(archetype) = mem::read_u64(entity + 0x20) else {
                continue;
            };
            if archetype == 0 || mem::read_u64(archetype as usize + 0x60).unwrap_or(0) != model {
                continue;
            }
            // The slot must still hold the same value before the guid
            // call dereferences the entity.
            if mem::read_u32(slots_addr + i * 4) != Some(slot) {
                continue;
            }
            // SAFETY: on the title's thread; the entity passed every
            // check above and its slot was just read stable.
            let guid = unsafe { self.entity_guid(entity) };
            if guid == [0, 0] || guid[0] == ignore {
                continue;
            }
            // SAFETY: as above; DOES_ENTITY_EXIST takes the two slots.
            let exists = unsafe { self.native(DOES_ENTITY_EXIST, &[guid[0], guid[1]]) }
                .map(|out| out[0] != 0)
                .unwrap_or(false);
            if !exists {
                continue;
            }
            // SAFETY: as above; GET_ENTITY_COORDS takes the two slots
            // and a flag, answering a Vector3 in two result slots.
            let Ok(at) = (unsafe { self.native(GET_ENTITY_COORDS, &[guid[0], guid[1], 1]) }) else {
                continue;
            };
            let (ex, ey, ez) = (
                f32::from_bits(at[0] as u32),
                f32::from_bits((at[0] >> 32) as u32),
                f32::from_bits(at[1] as u32),
            );
            if !(ex.is_finite() && ey.is_finite() && ez.is_finite()) {
                continue;
            }
            // And still the same slot after the native calls.
            if mem::read_u32(slots_addr + i * 4) != Some(slot) {
                continue;
            }
            let d2 = (ex - px).powi(2) + (ey - py).powi(2) + (ez - pz).powi(2);
            if best.is_none_or(|(_, _, bd)| d2 < bd) {
                best = Some((guid[0], guid[1], d2));
            }
        }
        best.map(|(v0, v1, _)| (v0, v1))
    }


    /// The validated mod-item hash and slot of a drift tyre tier, if the
    /// loaded build exposes it. Extracted asset names can exist without
    /// being valid mod items in the build currently loaded, so the runtime
    /// catalog is asked every time; invalid items come back as zero or the
    /// slot API's -1 sentinel. The physical part hash is the expected key;
    /// the vehiclemod_ save-row spelling is only a validated fallback.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn drift_item(&self, tier: usize) -> Result<Option<(u64, u32)>, String> {
        for candidate in [DRIFT_PARTS[tier], DRIFT_ROWS[tier]] {
            let answer = unsafe { self.native(VEHICLE_MOD_ITEM_SLOT, &[candidate]) }?;
            let slot = answer[0] as u32;
            if slot != 0 && slot != u32::MAX {
                return Ok(Some((candidate, slot)));
            }
        }
        Ok(None)
    }

    /// The vehicle the player is actually using right now (not the last one
    /// they happened to leave), or zeroed slots when there is none.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn driven_vehicle(&self) -> Result<[u64; 2], String> {
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
        if me[0] == 0 {
            return Ok([0, 0]);
        }
        // The two ped slots are followed by false.
        let vehicle = unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]) }?;
        let exists = vehicle[0] != 0
            && unsafe { self.native(DOES_ENTITY_EXIST, &[vehicle[0], vehicle[1]]) }
                .is_ok_and(|answer| answer[0] != 0);
        Ok(if exists {
            [vehicle[0], vehicle[1]]
        } else {
            [0, 0]
        })
    }

    /// Fits one drift tyre tier on `vehicle`, remembering what the slot
    /// held before the first fit so the toggle-off can put it back. Already
    /// wearing this tier is a quiet success. The game can still refuse the
    /// piece on a vehicle whose mod component or tyre slot does not accept
    /// it: the result is verified asynchronously.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn drift_fit(&self, frame: u64, vehicle: [u64; 2], tier: usize) -> Result<bool, String> {
        let Some((item, slot)) = (unsafe { self.drift_item(tier)? }) else {
            return Err(format!(
                "drift tyre tier {} is not a valid vehicle-mod item in this loaded build",
                tier + 1
            ));
        };
        // What the slot wears now. The original is captured only once per
        // vehicle — a later tier change already sees a drift tyre, which is
        // not the vehicle's own.
        let wearing = unsafe {
            self.native(
                VEHICLE_MOD_CURRENT_IN_SLOT,
                &[vehicle[0], vehicle[1], u64::from(slot)],
            )
        }
        .map(|answer| answer[0])
        .unwrap_or(0);
        if wearing == item {
            return Ok(false);
        }
        {
            let mut originals = DRIFT_ORIGINAL.lock().unwrap_or_else(|e| e.into_inner());
            if !originals.iter().any(|(veh, _)| *veh == vehicle) {
                if originals.len() >= 8 {
                    originals.remove(0);
                }
                originals.push((vehicle, wearing));
            }
        }
        // The physical tyre asset is streamed separately by the game. Missing
        // preload support is not fatal, but when present this mirrors the mod
        // shop instead of asking for the item cold.
        if self.natives.find(VEHICLE_MOD_PRELOAD).is_some() {
            let _ = unsafe { self.native(VEHICLE_MOD_PRELOAD, &[item]) };
        }
        // VISE's mod-item layout is the vehicle's two slots, the raw item
        // hash, then false.
        unsafe {
            self.native(VEHICLE_MOD_ADD, &[vehicle[0], vehicle[1], item, 0])
        }?;
        *DRIFT_INSTALL.lock().unwrap_or_else(|e| e.into_inner()) = Some(DriftInstall {
            vehicle,
            item,
            slot: u64::from(slot),
            due: frame + 8,
            tries: 0,
        });
        log(&format!(
            "drift mod: fit of tier {} ({item:#010x}) queued on {:x} {:x}, slot {slot:#010x}",
            tier + 1,
            vehicle[0],
            vehicle[1]
        ));
        Ok(true)
    }

    /// Puts back what the drift tyres' slot held before the first fit on
    /// the vehicle being driven. A slot that was empty then cannot be
    /// reinstalled — nothing was there — which is said honestly instead of
    /// silently keeping the drift tyres.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn drift_restore(&self, frame: u64) -> Result<String, String> {
        self.ready(&[], true)?;
        let vehicle = unsafe { self.driven_vehicle()? };
        if vehicle == [0, 0] {
            return Err("Not yet: get into a vehicle first.".into());
        }
        let saved = DRIFT_ORIGINAL
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(veh, _)| *veh == vehicle)
            .map(|(_, item)| *item);
        let Some(item) = saved else {
            return Ok("drift tyres off: this vehicle's were fitted elsewhere — nothing was saved for it".into());
        };
        if item == 0 || item == u64::from(u32::MAX) {
            return Ok(
                "drift tyres off: the slot was empty before them, so they stay — a tyre shop can change them"
                    .into(),
            );
        }
        let answer = unsafe { self.native(VEHICLE_MOD_ITEM_SLOT, &[item]) }?;
        let slot = answer[0] as u32;
        if slot == 0 || slot == u32::MAX {
            return Ok(
                "drift tyres off: the vehicle's own tyre item is not valid anymore, the drift tyres stay"
                    .into(),
            );
        }
        if self.natives.find(VEHICLE_MOD_PRELOAD).is_some() {
            let _ = unsafe { self.native(VEHICLE_MOD_PRELOAD, &[item]) };
        }
        unsafe {
            self.native(VEHICLE_MOD_ADD, &[vehicle[0], vehicle[1], item, 0])
        }?;
        *DRIFT_INSTALL.lock().unwrap_or_else(|e| e.into_inner()) = Some(DriftInstall {
            vehicle,
            item,
            slot: u64::from(slot),
            due: frame + 8,
            tries: 0,
        });
        log(&format!(
            "drift mod: restore of {item:#010x} queued on {:x} {:x}",
            vehicle[0], vehicle[1]
        ));
        Ok("drift tyres off: the vehicle's own tyres are being put back".into())
    }

    /// Verifies an asynchronous drift-tyre install and tells the player when
    /// the vehicle ultimately accepted or refused it.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn drift_tick(&self, frame: u64) {
        let mut job = {
            let mut locked = DRIFT_INSTALL.lock().unwrap_or_else(|e| e.into_inner());
            match locked.as_mut() {
                Some(job) if frame >= job.due => locked.take().unwrap_or_else(|| unreachable!()),
                _ => return,
            }
        };
        let installed = unsafe {
            self.native(
                VEHICLE_MOD_CURRENT_IN_SLOT,
                &[job.vehicle[0], job.vehicle[1], job.slot],
            )
        }
        .is_ok_and(|answer| answer[0] as u32 == job.item as u32);
        job.tries += 1;
        if installed {
            log(&format!(
                "drift mod: {:#010x} is installed after {} checks",
                job.item, job.tries
            ));
            return;
        }
        if job.tries >= 30 {
            log(&format!(
                "drift mod: vehicle refused {:#010x} (incompatible vehicle or unsupported tyre slot)",
                job.item
            ));
            return;
        }
        job.due = frame + 10;
        *DRIFT_INSTALL.lock().unwrap_or_else(|e| e.into_inner()) = Some(job);
    }


    /// The body shape keeper: the fat and muscle controls of the played
    /// character's parameter store, written on top of the character's own
    /// values and re-written whenever the title puts its own back. The
    /// discipline is CptnMath's: the character's own values are read once
    /// before anything is written (and kept in the settings file, so a
    /// reload does not mistake the shaped body for the natural one), a
    /// control the game itself keeps resetting is yielded to it after 45
    /// lost fights in three seconds — holding it would make the body
    /// twitch — and a slider back at zero restores the base once, then
    /// the control is the game's again.
    ///
    /// Whose story body is played: 0 Jason, 1 Lucia, -1 anyone else.
    /// CptnMath's `whoOf`, exact: the character hash natives answer
    /// nothing for the ped being played in most of the game, so the
    /// persistent records themselves are asked which ped is theirs.
    /// The answer is kept for the same ped two seconds — the natives
    /// are not cheap — and logged when it changes.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn bodyshape_who(&self, me: [u64; 2]) -> i32 {
        static CACHE: Mutex<Option<([u64; 2], i32, std::time::Instant)>> = Mutex::new(None);
        {
            let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((ped, who, at)) = *cache {
                if ped == me && at.elapsed().as_millis() < 2000 {
                    return who;
                }
            }
        }
        let hash_of = |hash: u64| -> i32 {
            if hash == PERSCHAR_JASON {
                0
            } else if hash == PERSCHAR_LUCIA {
                1
            } else {
                -1
            }
        };
        // CptnMath's first ask: the character hash of the ped itself
        // (their VI_GET_PERSCHAR_CHARACTER_HASH — the same native the
        // trainer knows as GET_PERSCHAR_INFO_HASH).
        // SAFETY: forwarded from this function's contract.
        let direct = unsafe { self.native(GET_PERSCHAR_INFO_HASH, &[me[0], me[1]]) }
            .map(|out| out[0] & 0xffff_ffff)
            .unwrap_or(0);
        let mut who = hash_of(direct);
        if who < 0 {
            // CptnMath's chain: the perschar index behind the ped, then
            // the character hash — zero means not a story ped.
            // SAFETY: as above.
            let chained = unsafe { self.native(GET_PERSCHAR_INDEX_FROM_PED_INDEX, &[me[0], me[1]]) }
                .ok()
                .filter(|r| r[0] != 0)
                .and_then(|r| unsafe { self.native(GET_PERSCHAR_INFO_HASH, &[r[0], r[1]]) }.ok())
                .map_or(0, |r| r[0] & 0xffff_ffff);
            who = hash_of(chained);
            if who < 0 {
                // The records themselves know which ped is theirs —
                // the answer even when both hash asks come back empty.
                // SAFETY: as above.
                for (hash, candidate) in [(PERSCHAR_JASON, 0i32), (PERSCHAR_LUCIA, 1i32)] {
                    let Ok(pc) = (unsafe { self.native(CREATE_PERSISTENT_CHARACTER, &[hash]) })
                    else {
                        continue;
                    };
                    if pc[0] == 0 {
                        continue;
                    }
                    // SAFETY: as above.
                    let Ok(their_ped) =
                        (unsafe { self.native(GET_PERSCHAR_PED_INDEX, &[pc[0], pc[1]]) })
                    else {
                        continue;
                    };
                    if their_ped[0] == me[0] && their_ped[1] == me[1] {
                        who = candidate;
                        break;
                    }
                    // A near miss — the same first slot, another second
                    // slot — means the references' generations read
                    // differently: worth one log line, it would make the
                    // exact comparison above too strict.
                    if their_ped[0] == me[0] && their_ped[1] != me[1] {
                        log(&format!(
                            "bodyshape: record {hash:#x} ped matches the first slot only ({:x}:{:x} vs {:x}:{:x})",
                            their_ped[0], their_ped[1], me[0], me[1]
                        ));
                    }
                }
            }
        }
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let before = cache.map(|(_, w, _)| w);
        if before != Some(who) {
            log(&format!(
                "bodyshape: the ped played is {} (hash ask {direct:#x})",
                match who {
                    0 => "Jason",
                    1 => "Lucia",
                    _ => "not Jason or Lucia",
                }
            ));
        }
        *cache = Some((me, who, std::time::Instant::now()));
        who
    }

    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn bodyshape_tick(&self, frame: u64) {
        if !BODY_SHAPING {
            return;
        }
        match SHAPE_OK.load(Ordering::Relaxed) {
            1 => {}
            0 => {
                let ok = BodyShape::checked(self.base, self.size as u32).is_ok()
                    && MetaPed::checked(self.base, self.size as u32).is_ok();
                SHAPE_OK.store(if ok { 1 } else { -1 }, Ordering::Relaxed);
                if !ok {
                    log(&format!(
                        "update {frame}: body shaping locked: the title's routines were not found"
                    ));
                    return;
                }
            }
            _ => return,
        }
        // Nothing set for either character and nothing of ours on the
        // game: the who refresh for the menu rows is all that runs, at
        // a low rate.
        let active = SHAPE.lock().unwrap_or_else(|e| e.into_inner()).active();
        if !active && !frame.is_multiple_of(30) {
            return;
        }
        // SAFETY: forwarded from this function's contract.
        let Ok(me) = (unsafe { self.native(PLAYER_PED_ID, &[]) }) else {
            return;
        };
        if me[0] == 0 {
            SHAPE_WHO.store(-1, Ordering::Relaxed);
            return;
        }
        // The persistent character record names the leads; anything
        // else — a swapped model, whoever the character is — shares
        // the third slot: shaped live like the leads, saved only while
        // it is the saved body swap.
        let who = unsafe { self.bodyshape_who([me[0], me[1]]) };
        let who = if who < 0 { 2 } else { who };
        // An animal's body has no shape store the controls know: never
        // shaped, and the rows stay locked on it.
        if who == 2 {
            // SAFETY: forwarded from this function's contract; the
            // played ped's own two slots.
            let human = unsafe { self.native(IS_PED_HUMAN, &[me[0], me[1]]) }
                .is_ok_and(|r| r[0] & 0xff != 0);
            if !human {
                SHAPE_WHO.store(-1, Ordering::Relaxed);
                return;
            }
        }
        SHAPE_WHO.store(i64::from(who), Ordering::Relaxed);
        if !active {
            return;
        }
        // The deep half's engagement gate: the identity — this ped as
        // this character — must hold still a moment before the title's
        // own resolve/lookup routines are called on it. While the
        // world is still forming the detection flaps, the clock keeps
        // resetting and the dangerous half never runs; once everything
        // stands, the gate opens in a couple of seconds and stays open.
        {
            let key = (me[0], me[1], i64::from(who));
            let mut since = SHAPE_ID_SINCE.lock().unwrap_or_else(|e| e.into_inner());
            match *since {
                Some((k, at, opened)) if k == key => {
                    if at.elapsed().as_millis() < SHAPE_ENGAGE_MS {
                        return;
                    }
                    if !opened {
                        log(&format!(
                            "update {frame}: bodyshape: identity stable — the deep half engages"
                        ));
                        *since = Some((key, at, true));
                    }
                }
                _ => {
                    *since = Some((key, std::time::Instant::now(), false));
                    SHAPE_CONTACTED.store(false, Ordering::Relaxed);
                    return;
                }
            }
        }
        let mp = match MetaPed::checked(self.base, self.size as u32) {
            Ok(mp) => mp,
            Err(_) => return,
        };
        // SAFETY: as above; the player's own two-slot reference.
        let ped = unsafe { mp.resolve([me[0], me[1]]) }.unwrap_or(0);
        if ped == 0 {
            return;
        }
        let bs = match BodyShape::checked(self.base, self.size as u32) {
            Ok(bs) => bs,
            Err(_) => return,
        };
        let mut st = SHAPE.lock().unwrap_or_else(|e| e.into_inner());
        if ped != st.ped || who != st.ped_who {
            // A new body: what was written on the one before goes back
            // to that character's own values first, once — the game
            // drives them again from there.
            if st.ped != 0 && st.ped_who >= 0 && !st.written.is_empty() {
                // SAFETY: as above; the old store is only written when
                // its chain still resolves.
                if let Some(old_store) = unsafe { bs.store_of(st.ped) } {
                    let old_who = st.ped_who as usize;
                    for (&id, _) in st.written.clone().iter() {
                        if let Some(&base) = st.base[old_who].get(&id) {
                            // SAFETY: as above.
                            unsafe { bs.set_param(old_store, id, base) };
                        }
                    }
                }
            }
            st.written.clear();
            st.fights.clear();
            st.letgo.clear();
            st.ped = ped;
            st.ped_who = who;
            st.base_read = false;
            st.took_at = frame;
        }
        // A swapped body is left to settle first: nothing is read or
        // written while the swap's own cost is still being paid.
        if who == 2 && frame < st.took_at + SWAP_SHAPE_DELAY {
            return;
        }
        // SAFETY: as above.
        let Some(store) = (unsafe { bs.store_of(ped) }) else {
            return;
        };
        let who = who as usize;
        let dofs = BodyShape::dofs_of(store);
        if dofs.is_empty() {
            return;
        }
        // The forensic marker — the direct title calls and the chain
        // answered: a crash past this line is in the writes, a crash
        // before it never saw this line.
        if !SHAPE_CONTACTED.swap(true, Ordering::Relaxed) {
            log(&format!(
                "update {frame}: bodyshape: the store chain answers ({} control entries)",
                dofs.len()
            ));
        }
        // The character's own control values, read once before anything
        // of ours is on them — never re-read afterwards: after a reload
        // the shaped values would otherwise become the base.
        if !st.base_read {
            let mut added = false;
            for dof in &dofs {
                if dof.has
                    && bodyshape::CONTROLS
                        .iter()
                        .any(|c| c.more == dof.id || (c.less != 0 && c.less == dof.id))
                    && !st.base[who].contains_key(&dof.id)
                {
                    st.base[who].insert(
                        dof.id,
                        dof.value.clamp(bodyshape::CTL_MIN, bodyshape::CTL_MAX),
                    );
                    added = true;
                }
            }
            st.base_read = true;
            if added {
                log(&format!(
                    "update {frame}: body base read for character {who} ({} controls)",
                    st.base[who].len()
                ));
                persist_shape_bases(&st);
            }
        }
        // The values each control should have: base + the slider, the
        // more input for a positive percent, the less input for a
        // negative one — one-input controls take the signed value.
        let mut want: std::collections::BTreeMap<u32, f32> = std::collections::BTreeMap::new();
        let present = |id: u32| dofs.iter().any(|d| d.id == id);
        for (index, c) in bodyshape::CONTROLS.iter().enumerate() {
            let percent = st.ctl[who][index];
            if percent == 0.0 || !present(c.more) {
                continue;
            }
            let share = percent / 100.0;
            let pair = c.less != 0 && present(c.less);
            let base_more = st.base[who].get(&c.more).copied().unwrap_or(0.0);
            let add_more = if pair { share.max(0.0) } else { share };
            want.insert(
                c.more,
                (base_more + add_more).clamp(bodyshape::CTL_MIN, bodyshape::CTL_MAX),
            );
            if pair {
                let base_less = st.base[who].get(&c.less).copied().unwrap_or(0.0);
                want.insert(
                    c.less,
                    (base_less + (-share).max(0.0)).clamp(bodyshape::CTL_MIN, bodyshape::CTL_MAX),
                );
            }
        }
        // A control we wrote that is wanted no more: the character's own
        // value goes back once, then it is the game's again.
        let written_ids: Vec<u32> = st.written.keys().copied().collect();
        for id in written_ids {
            if want.contains_key(&id) {
                continue;
            }
            if let Some(&base) = st.base[who].get(&id) {
                // SAFETY: forwarded from this function's contract.
                unsafe { bs.set_param(store, id, base) };
            }
            st.written.remove(&id);
        }
        let now = std::time::Instant::now();
        for (&id, &target) in want.iter() {
            if st.letgo.contains(&id) {
                continue;
            }
            let Some(dof) = dofs.iter().find(|d| d.id == id) else {
                continue;
            };
            if dof.has && (dof.value - target).abs() <= 1e-4 {
                continue;
            }
            // A control the game sets back again and again is one its
            // animation drives: holding it makes the body twitch.
            let fights = st.fights.entry(id).or_insert((0, now));
            if now.duration_since(fights.1).as_secs_f32() > 3.0 {
                *fights = (0, now);
            }
            fights.0 += 1;
            if fights.0 > 45 {
                st.letgo.insert(id);
                log(&format!(
                    "update {frame}: the game keeps setting control {id:08X} back: left to the game"
                ));
                continue;
            }
            // SAFETY: forwarded from this function's contract.
            unsafe { bs.set_param(store, id, target) };
            st.written.insert(id, target);
        }
    }

    /// Removes the current body's safe clothing categories through the
    /// game's live MetaPed removal routine, saving exact piece keys first.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn outfit_strip(&self, frame: u64) -> Result<String, String> {
        self.ready(&[], true)?;
        let mp = MetaPed::checked(self.base, self.size as u32)?;
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
        if me[0] == 0 {
            return Err("Not yet: there is no player in the world.".into());
        }
        let ped_ref = [me[0], me[1]];
        // CptnMath's Jason evidence (metaped.cpp, issue #13): the
        // protagonists' live component list shows neither basetops nor
        // basebottoms, so a body check trusted alone strips only their
        // accessories — nothing visible comes off. The strip only ever
        // targets the body the player controls, and that body is always
        // either a protagonist (whose body comes from the wardrobe) or
        // a swapped model (whose own base layers the list does show):
        // covering clothes always come off here. The model hash is still
        // kept for the saved outfit's ownership check.
        let model = unsafe { self.native(ENTITY_MODEL, &[me[0], me[1]]) }
            .map(|out| out[0])
            .unwrap_or(0);
        let object = unsafe { mp.resolve(ped_ref) }?;
        let meta = unsafe { mp.meta(object) }?;
        let worn = MetaPed::worn(meta)?;
        let categories: Vec<u32> = worn.iter().map(|piece| piece.category).collect();
        let remove = metaped::plan(&categories, true);
        if remove.is_empty() {
            *OUTFIT_SAVED.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return Err("this body has no removable outfit pieces".into());
        }
        let pieces: Vec<metaped::Worn> = worn
            .iter()
            .copied()
            .filter(|piece| remove.contains(&piece.category) && piece.restorable())
            .collect();
        let missing = remove.len().saturating_sub(pieces.len());
        unsafe { mp.remove(object, &remove) }?;
        *OUTFIT_STRIP.lock().unwrap_or_else(|e| e.into_inner()) = Some(OutfitStrip {
            ped: ped_ref,
            requested: remove.clone(),
            due: frame + 20,
            samples: 0,
            retried: false,
            watching: false,
        });
        *OUTFIT_SAVED.lock().unwrap_or_else(|e| e.into_inner()) = Some(SavedOutfit {
            model,
            pieces: pieces.clone(),
        });
        *OUTFIT_RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        OUTFIT_STRIPPED.store(true, Ordering::Relaxed);
        log(&format!(
            "outfit strip: {} categories off, {} pieces restorable, {missing} without keys",
            remove.len(),
            pieces.len()
        ));
        Ok(if missing == 0 {
            format!(
                "outfit removed: {} categories; {} pieces saved for Restore outfit",
                remove.len(),
                pieces.len()
            )
        } else {
            format!(
                "outfit removed: {} categories; {} pieces saved, {missing} pieces have no exact restore key",
                remove.len(),
                pieces.len()
            )
        })
    }

    /// Verifies a strip while the game rebuilds the ped. Categories that come
    /// back are removed once more, as in CptnMath's tested implementation.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn outfit_strip_tick(&self, frame: u64) {
        let mut job = {
            let mut locked = OUTFIT_STRIP.lock().unwrap_or_else(|e| e.into_inner());
            match locked.as_mut() {
                Some(job) if frame >= job.due => locked.take().unwrap_or_else(|| unreachable!()),
                _ => return,
            }
        };
        let retry = |mut job: OutfitStrip, frames: u64| {
            job.due = frame + frames;
            *OUTFIT_STRIP.lock().unwrap_or_else(|e| e.into_inner()) = Some(job);
        };
        let Ok(mp) = MetaPed::checked(self.base, self.size as u32) else {
            retry(job, 20);
            return;
        };
        let state = unsafe { mp.resolve(job.ped) }
            .and_then(|object| unsafe { mp.meta(object) }.map(|meta| (object, meta)))
            .and_then(|(object, meta)| MetaPed::worn(meta).map(|worn| (object, worn)));
        let Ok((object, worn)) = state else {
            // A ped can be rebuilt or briefly unavailable while its look is
            // changing. Keep sampling briefly rather than mistaking that for
            // either success or failure.
            if job.samples >= 4 {
                log("outfit strip: ped disappeared while the strip was being verified");
            } else {
                job.samples += 1;
                retry(job, 30);
            }
            return;
        };
        let now = worn.iter().map(|piece| piece.category).collect::<Vec<_>>();
        let back = job
            .requested
            .iter()
            .copied()
            .filter(|category| now.contains(category))
            .collect::<Vec<_>>();
        if !back.is_empty() {
            // The game re-dresses the body you control from its wardrobe —
            // CptnMath's issue #13 is exactly that. The strip is a kept
            // state here, as their Stay Undressed is: whatever the game
            // puts back comes off again, for as long as the toggle is on.
            log(&format!(
                "outfit strip: {} categories came back; removing them again",
                back.len()
            ));
            if unsafe { mp.remove(object, &back) }.is_ok() {
                job.retried = true;
            }
            retry(job, 15);
            return;
        }
        job.samples = 0;
        // Nothing came back this sample. The watch does not end while the
        // stripped state is on: the wardrobe re-dressing can land seconds
        // or minutes later, and the restore clears the job itself.
        if OUTFIT_STRIPPED.load(Ordering::Relaxed) {
            if !job.watching {
                job.watching = true;
                log("outfit strip verified — the watch re-removes whatever the game re-dresses");
            }
            retry(job, 45);
        }
    }

    /// Starts the asynchronous exact restore of the saved outfit.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn outfit_restore_start(&self, frame: u64) -> Result<String, String> {
        self.ready(&[], true)?;
        let saved = OUTFIT_SAVED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| "nothing to restore: use Remove outfit first".to_owned())?;
        if saved.pieces.is_empty() {
            // No exact piece keys were captured at the strip — a story
            // model's own pieces have none (CptnMath's keyless records).
            // CptnMath's restore instead of hoping the game re-dresses
            // on its own (it does not): the model's first outfit is
            // requested back through the outfit task, their dress_default.
            let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
            if me[0] == 0 {
                return Err("no player in the world".into());
            }
            *OUTFIT_STRIP.lock().unwrap_or_else(|e| e.into_inner()) = None;
            OUTFIT_STRIPPED.store(false, Ordering::Relaxed);
            return unsafe { self.dress_default_start([me[0], me[1]], saved.model, frame) };
        }
        let mp = MetaPed::checked(self.base, self.size as u32)?;
        mp.can_restore()?;
        if self.natives.find(metaped::WEAR_NATIVE).is_none() {
            return Err(
                "Not in this executable: the title's outfit wear native was not found.".into(),
            );
        }
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
        if me[0] == 0 {
            return Err("Not yet: there is no player in the world.".into());
        }
        let model = unsafe { self.native(ENTITY_MODEL, &[me[0], me[1]]) }
            .map(|out| out[0])
            .unwrap_or(0);
        if saved.model != 0 && model != 0 && model != saved.model {
            return Err("the saved outfit belongs to another body".into());
        }
        let ped = [me[0], me[1]];
        let pieces = saved
            .pieces
            .iter()
            .copied()
            .map(|piece| RestorePiece {
                piece,
                requested: false,
            })
            .collect::<Vec<_>>();
        let count = pieces.len();
        // A still-running strip verification must not remove the pieces this
        // restore is about to put back.
        *OUTFIT_STRIP.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *OUTFIT_RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = Some(OutfitRestore {
            ped,
            pieces,
            due: frame,
            tries: 0,
        });
        OUTFIT_STRIPPED.store(false, Ordering::Relaxed);
        Ok(format!(
            "restoring {count} outfit pieces; the game may take a few seconds to stream them"
        ))
    }

    /// Pumps the asynchronous outfit restore. Each piece is requested until
    /// resident, then put on through the game's script native.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn outfit_tick(&self, frame: u64) {
        let mut job = {
            let mut locked = OUTFIT_RESTORE.lock().unwrap_or_else(|e| e.into_inner());
            match locked.as_mut() {
                Some(job) if frame >= job.due => std::mem::replace(
                    job,
                    OutfitRestore {
                        ped: [0, 0],
                        pieces: Vec::new(),
                        due: u64::MAX,
                        tries: 0,
                    },
                ),
                _ => return,
            }
        };
        if job.ped == [0, 0] {
            return;
        }
        let retry = |job: OutfitRestore, frames: u64| {
            let mut job = job;
            job.due = frame + frames;
            *OUTFIT_RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = Some(job);
        };
        let Ok(mp) = MetaPed::checked(self.base, self.size as u32) else {
            retry(job, 20);
            return;
        };
        if mp.can_restore().is_err() {
            retry(job, 20);
            return;
        }
        // Resolve the ped again every pass: the game may rebuild or stream it
        // while the clothes load. If it is gone, keep the job briefly.
        if unsafe { mp.resolve(job.ped) }.is_err() {
            retry(job, 20);
            return;
        }
        let mut left = 0usize;
        for part in &mut job.pieces {
            if part.piece.item == 0 {
                continue;
            }
            let resident = unsafe { mp.resident(&part.piece) };
            if !resident {
                if !part.requested {
                    part.requested = unsafe { mp.request(&part.piece) };
                }
                left += 1;
                continue;
            }
            let out = unsafe {
                self.native(
                    metaped::WEAR_NATIVE,
                    &[
                        job.ped[0],
                        job.ped[1],
                        part.piece.key_lo,
                        u64::from(part.piece.key_hi),
                        1,
                    ],
                )
            };
            if out.is_ok_and(|answer| answer[0] != 0) {
                part.piece.item = 0;
            } else {
                left += 1;
            }
        }
        job.tries += 1;
        if left == 0 {
            log(&format!(
                "outfit restore: all pieces put back after {} passes",
                job.tries
            ));
            *OUTFIT_RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        } else if job.tries >= 40 {
            log(&format!(
                "outfit restore: gave up with {left} pieces still not wearable"
            ));
            *OUTFIT_RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        } else {
            retry(job, 10);
        }
    }

    /// Calls the native with `hash` ([`call_native`]); its first four
    /// result slots.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call, with the arguments
    /// that native takes.
    unsafe fn native(&self, hash: u64, args: &[u64]) -> Result<[u64; 4], String> {
        let rva = self
            .natives
            .find(hash)
            .ok_or_else(|| format!("native {hash:#018x}: not found in this executable"))?;
        if args.len() > NATIVE_SLOTS {
            return Err(format!(
                "native {hash:#018x}: at most {NATIVE_SLOTS} arguments"
            ));
        }
        // SAFETY: a handler the scan found in the image; the rest is the caller's contract.
        Ok(unsafe { call_native(self.base + rva as usize, args) })
    }

    /// The title's vehicle spawn: the function its vehicle cheats call with
    /// their model's key, read from their code through the cheat table
    /// ([`spawn_call_target`]). Every handler of that form must call the
    /// same function, inside the image, and there must be two or more of
    /// them, or the table is not what it was taken for.
    fn spawn_function(&self) -> Result<usize, String> {
        let table = self
            .at(Site::CheatTable)
            .ok_or("the title's cheat table was not found")?;
        let mut target = None;
        let mut seen = 0;
        for slot in 0..places::CHEATS as usize {
            let Some(handler) = mem::read_u64(table + slot * 8).map(|v| v as usize) else {
                continue;
            };
            if !(self.base..self.base + self.size).contains(&handler) {
                continue;
            }
            let Some(code) = mem::read_vec(handler, 19) else {
                continue;
            };
            let Some(to) = spawn_call_target(&code, handler) else {
                continue;
            };
            if target.is_some_and(|t| t != to) {
                return Err("the vehicle cheats call different functions".into());
            }
            target = Some(to);
            seen += 1;
        }
        match target {
            Some(to) if seen >= 2 && (self.base..self.base + self.size).contains(&to) => Ok(to),
            _ => Err(format!(
                "the title's vehicle spawn was not found ({seen} cheats of its form)"
            )),
        }
    }

    /// What the runtime sees of the title now.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn info(&self, frame: u64) -> String {
        use std::fmt::Write as _;
        let mut s = format!(
            "info at update {frame}: hook thread {}, work thread {}, work ran at once {} times and later {} times\n",
            HOOK_THREAD.load(Ordering::Relaxed),
            WORK_THREAD.load(Ordering::Relaxed),
            RAN_AT_ONCE.load(Ordering::Relaxed),
            RAN_LATER.load(Ordering::Relaxed),
        );
        let ped = self.ped();
        // SAFETY: forwarded from this function's contract.
        let world = unsafe { self.world_position() };
        let _ = writeln!(
            s,
            "  player ped {ped:x?}, in the world {world:?}, position as the ped keeps it {:?}, forward {:?}",
            self.position(),
            self.forward()
        );
        // The global the player hook reads: the vehicle the player is in, null on foot.
        let vehicle = self.at(Site::PlayerVehicle).and_then(mem::read_u64);
        let _ = writeln!(s, "  player's vehicle {vehicle:x?}");
        // SAFETY: forwarded from this function's contract.
        let wanted = ped.and_then(|ped| unsafe { self.wanted_level(ped) });
        let _ = writeln!(s, "  wanted level {wanted:?}, clock {:?}", self.clock());
        match self.weather() {
            Some(w) => {
                let names: Vec<String> = w
                    .hashes
                    .iter()
                    .map(|h| match WEATHER_NAMES.iter().find(|n| joaat(n) == *h) {
                        Some(name) => (*name).to_owned(),
                        None => format!("{h:08x}"),
                    })
                    .collect();
                let _ = writeln!(
                    s,
                    "  weather: {} types {names:?}, previous {}, next {}, forced {}",
                    w.hashes.len(),
                    w.prev,
                    w.next,
                    w.forced as i32
                );
            }
            None => s.push_str("  weather: the table does not read\n"),
        }
        if let Some(table) = self.at(Site::CheatTable) {
            let entries: Vec<String> = (0..places::CHEATS as usize)
                .map(|i| match mem::read_u64(table + i * 8) {
                    Some(v) if (self.base..self.base + self.size).contains(&(v as usize)) => {
                        format!("{:x}", v as usize - self.base)
                    }
                    Some(v) => format!("?{v:x}"),
                    None => "unreadable".into(),
                })
                .collect();
            let _ = writeln!(s, "  cheat handlers (offsets in the image): {entries:?}");
        }
        s.push_str(&format!("  not found: {:?}", self.sites.missing));
        s
    }

    /// One pins-restore step a frame: the rows the player pinned drip
    /// back through the ordinary [`apply`] once the world is there —
    /// never during the loading screens, where the writes would land
    /// on nothing. Two rows a frame; a forged or unknown row is logged
    /// and skipped, never run blind.
    ///
    /// # Safety
    /// Same contract as `work` — the title's update step calls it.
    unsafe fn pins_tick(&self, frame: u64) {
        let restore_due = PINS_DUE.load(Ordering::Relaxed);
        let keep_on = crate::pins::has_locked();
        if !restore_due && !keep_on {
            return;
        }
        // The ped seen? Until then nothing applies — the loading
        // screens would swallow every write.
        let since = match PINS_PED_AT.load(Ordering::Relaxed) {
            0 => {
                // SAFETY: forwarded; PLAYER_PED_ID takes no arguments.
                match unsafe { self.native(PLAYER_PED_ID, &[]) } {
                    Ok(m) if m[0] != 0 => {
                        PINS_PED_AT.store(frame, Ordering::Relaxed);
                        // The first lock cycle counts from the world
                        // being there — the boot restore covers the
                        // meanwhile.
                        PINS_KEEP_LAST.store(frame, Ordering::Relaxed);
                        frame
                    }
                    _ => return,
                }
            }
            seen => seen,
        };
        // A breath after the ped appears: the world is still settling.
        if frame < since + PINS_GRACE {
            return;
        }
        if restore_due {
            // SAFETY: forwarded from this function's contract.
            unsafe { self.pins_restore_step(frame) };
        }
        if keep_on {
            // SAFETY: forwarded from this function's contract.
            unsafe { self.pins_keep_step(frame) };
        }
    }

    /// The boot restore's step: the pinned rows drip back once, the
    /// not-yet failures retried a few rounds apart.
    ///
    /// # Safety
    /// Same contract as `work` — the title's update step calls it.
    unsafe fn pins_restore_step(&self, frame: u64) {
        let mut staged = PINS_ROWS.lock().unwrap_or_else(|e| e.into_inner());
        let pending = staged.get_or_insert_with(|| PinsPending {
            round: 0,
            next_at: frame,
            rows: crate::pins::all()
                .into_iter()
                .filter(|(id, _)| !crate::pins::restore_denied(id))
                .collect(),
            retry: Vec::new(),
        });
        // Between rounds the systems finish loading: nothing this frame.
        if frame < pending.next_at {
            return;
        }
        // One row at a time, spaced out: if one of them takes the game
        // down, the crash guard knows which.
        pending.next_at = frame + PINS_ROW_GAP;
        for (id, value) in pending.rows.drain(..pending.rows.len().min(1)) {
            if crate::crashguard::quarantined(&id) {
                log(&format!("pins: {id} left off — the game closed right after it last time"));
                continue;
            }
            match apply(&id, value) {
                Some(Ok(line)) => log(&format!(
                    "pins: {id} restored{}",
                    line.map(|l| format!(" ({l})")).unwrap_or_default()
                )),
                // A failure this early is usually a not-yet: the row
                // owes the next round a try.
                Some(Err(why)) => {
                    log(&format!("pins: {id} not restored yet: {why}"));
                    pending.retry.push((id, value));
                }
                // Unknown to this build — retrying will never help.
                None => log(&format!("pins: {id} unknown to this build, skipped")),
            }
        }
        if pending.rows.is_empty() {
            if pending.retry.is_empty() || pending.round + 1 >= PINS_ROUNDS {
                for (id, _) in &pending.retry {
                    log(&format!("pins: {id} never restored this session"));
                }
                *staged = None;
                PINS_DUE.store(false, Ordering::Relaxed);
                log(&format!("update {frame}: pins restored"));
            } else {
                pending.round += 1;
                pending.next_at = frame + PINS_ROUND_GAP;
                pending.rows = std::mem::take(&mut pending.retry);
                log(&format!(
                    "update {frame}: pins retry round {} for {} row(s)",
                    pending.round + 1,
                    pending.rows.len()
                ));
            }
        }
    }

    /// One lock-keeper step a frame: every `PINS_KEEP_EVERY` the pinned
    /// rows the game itself drifts — money, the relationship, the
    /// criminal record — drip back through the ordinary `apply`, two a
    /// frame. The list is re-read each cycle, so a pin, an unpin or a
    /// changed value is live at the next one.
    ///
    /// # Safety
    /// Same contract as `work` — the title's update step calls it.
    unsafe fn pins_keep_step(&self, frame: u64) {
        let mut rows = PINS_KEEP_ROWS.lock().unwrap_or_else(|e| e.into_inner());
        if rows.is_empty() {
            if frame < PINS_KEEP_LAST.load(Ordering::Relaxed) + PINS_KEEP_EVERY {
                return;
            }
            PINS_KEEP_LAST.store(frame, Ordering::Relaxed);
            let snapshot: Vec<(String, Value)> = crate::pins::all()
                .into_iter()
                .filter(|(id, _)| crate::pins::locked(id) && !crate::pins::restore_denied(id))
                .filter(|(id, _)| !crate::crashguard::quarantined(id))
                .collect();
            if snapshot.is_empty() {
                return;
            }
            *rows = snapshot;
        }
        let take = rows.len().min(2);
        for (id, value) in rows.drain(..take) {
            match apply(&id, value) {
                // Quiet on success — the lock is invisible machinery;
                // the failures are the abnormal worth the log line.
                Some(Ok(_)) => {}
                Some(Err(why)) => log(&format!("pins: lock on {id} failed: {why}")),
                None => log(&format!("pins: lock row {id} unknown to this build, dropped")),
            }
        }
    }

    /// The part of the work that needs a script behind its natives: the
    /// sandbox toys and guns, the explosive rounds, the body shape.
    ///
    /// # Safety
    /// From a job posted to a script thread.
    unsafe fn script_side(&self, frame: u64) {
        // SAFETY: forwarded from this function's contract.
        timed!(REGION_JOBS, unsafe { self.sandbox_tick(frame) });
        // Explosive and incendiary rounds: every frame, as a shot shows
        // on its own frame only.
        let rounds = FLAGS_ON
            .try_lock()
            .map(|on| (on.contains("weapons.explosive_ammo"), on.contains("weapons.fire_ammo")))
            .unwrap_or_default();
        if rounds.0 || rounds.1 {
            // SAFETY: as above.
            unsafe { self.shot_rounds_tick(frame, rounds.0, rounds.1) };
        }
        // SAFETY: as above.
        timed!(REGION_JOBS, unsafe { self.bodyshape_tick(frame) });
    }

    /// Fast health regeneration (Kerosene's): the game's own recharge
    /// multiplier does nothing, so the health is topped up by hand, twice
    /// a second, a second and a half after the last hit.
    ///
    /// # Safety
    /// On the title's thread, from `work`.
    unsafe fn regen_tick(&self, frame: u64) {
        static LAST_HEALTH: AtomicU32 = AtomicU32::new(0);
        static HOLD_UNTIL: AtomicU64 = AtomicU64::new(0);
        // SAFETY (the natives below): the player's own reference.
        let Ok(me) = (unsafe { self.native(PLAYER_PED_ID, &[]) }) else {
            return;
        };
        if me[0] == 0 {
            return;
        }
        let read = |hash: u64, args: &[u64]| {
            unsafe { self.native(hash, args) }.ok().map(|r| r[0] as u32 as i32)
        };
        let Some(health) = read(GET_ENTITY_HEALTH, &[me[0], me[1]]) else {
            return;
        };
        let Some(most) = read(GET_ENTITY_MAX_HEALTH, &[me[0], me[1], 0]) else {
            return;
        };
        let last = LAST_HEALTH.swap(health.max(0) as u32, Ordering::Relaxed) as i32;
        if health < last {
            HOLD_UNTIL.store(frame + 90, Ordering::Relaxed);
        }
        if health <= 0
            || most <= 0
            || health >= most
            || frame < HOLD_UNTIL.load(Ordering::Relaxed)
            || read(IS_PED_DEAD_OR_DYING, &[me[0], me[1], 1]).is_some_and(|d| d & 0xFF != 0)
        {
            return;
        }
        let next = most.min(health + (most / 25).max(1));
        // SET_ENTITY_HEALTH: the entity, the health, no killer, two flags.
        let _ = unsafe { self.native(SET_ENTITY_HEALTH, &[me[0], me[1], next as u64, 0, 0, 0, 0]) };
        LAST_HEALTH.store(next as u32, Ordering::Relaxed);
    }

    /// CptnMath's verification of the letterbox switch, once: the kill
    /// switch's write in the title's own letterbox-off routine proves both
    /// addresses.
    fn no_bars_ok(&self) -> bool {
        static OK: OnceLock<bool> = OnceLock::new();
        *OK.get_or_init(|| {
            let mut code = [0u8; 8];
            mem::read(self.base + LETTERBOX_OFF, &mut code)
                && code[..2] == [0xC6, 0x05]
                && code[6..] == [1, 0xC3]
                && (LETTERBOX_OFF + 7).wrapping_add_signed(i32::from_le_bytes([
                    code[2], code[3], code[4], code[5],
                ]) as isize)
                    == LETTERBOX_KILL
        })
    }

    /// The trainer is leaving: what the kept-up switches changed in the
    /// world is given back, as no keeper runs after this. The saved
    /// settings are not touched.
    ///
    /// # Safety
    /// On the title's thread, from the shutdown's drain.
    unsafe fn restore_kept(&self, frame: u64) {
        let one = 1.0f32.to_bits() as usize;
        if NOCLIP.swap(false, Ordering::Relaxed) {
            // SAFETY: forwarded from this function's contract.
            let _ = unsafe { self.noclip_restore(frame) };
        }
        FLY_ON.store(false, Ordering::Relaxed);
        if FLY_PINNED.load(Ordering::Relaxed) {
            // SAFETY: as above; off, it gives gravity and ragdoll back.
            unsafe { self.fly_tick(frame) };
        }
        FREECAM_ON.store(false, Ordering::Relaxed);
        // The editor, disengaging, must not turn the flight back on.
        FREECAM_BEFORE.store(0, Ordering::Relaxed);
        // SAFETY: as above; off, it gives the body back.
        unsafe { self.freecam_tick() };
        if WORLD_GRAVITY.swap(0, Ordering::Relaxed) != 0 {
            // SAFETY: as above; level 0 is the world's own.
            let _ = unsafe { self.native(SET_GRAVITY_LEVEL, &[0]) };
        }
        if SEA_LEVEL.swap(0, Ordering::Relaxed) != 0 {
            // SAFETY: as above; the captured heights go back.
            let _ = unsafe { self.sea_write(SEA_LEVELS[0]) };
        }
        if FREEZE_TRAFFIC.swap(false, Ordering::Relaxed) {
            FREEZE_LIFT_TRAFFIC.store(true, Ordering::Relaxed);
        }
        if FREEZE_PEDS.swap(false, Ordering::Relaxed) {
            FREEZE_LIFT_PEDS.store(true, Ordering::Relaxed);
        }
        if FREEZE_LIFT_TRAFFIC.load(Ordering::Relaxed) || FREEZE_LIFT_PEDS.load(Ordering::Relaxed) {
            // SAFETY: as above; one pass lifting everything in range.
            unsafe { self.freeze_tick(frame) };
        }
        FAST_RUN.store(false, Ordering::Relaxed);
        if let Some((at, old)) = RUN_HELD.lock().unwrap_or_else(|e| e.into_inner()).take() {
            // Only while it still holds what we wrote there.
            let mut now = [0u8; 4];
            if mem::read(at, &mut now) && f32::from_le_bytes(now) == FAST_RUN_MULT {
                mem::write(at, &old.clamp(0.0, 2.0).to_le_bytes());
            }
        }
        if NO_BARS.swap(false, Ordering::Relaxed) && self.no_bars_ok() {
            mem::write(self.base + LETTERBOX_KILL, &[0]);
        }
        HIDE_HUD.store(false, Ordering::Relaxed);
        if WEATHER_KEEP.swap(false, Ordering::Relaxed) {
            // SAFETY: as above; the weather moves again.
            let _ = unsafe { self.native(SET_WEATHER_TYPE_FROZEN, &[0]) };
        }
        CLEAR_LOOP.store(false, Ordering::Relaxed);
        RIOT_ON.store(false, Ordering::Relaxed);
        BRAKE_POWER.store(0, Ordering::Relaxed);
        let top = TOP_SPEED_KEPT.swap(one, Ordering::Relaxed) != one;
        let boost = BOOST_KEPT.swap(one, Ordering::Relaxed) != one;
        TOP_SPEED_MULT.store(one, Ordering::Relaxed);
        BOOST_MULT.store(one, Ordering::Relaxed);
        if top || boost {
            // SAFETY: as above; the references are two slots each.
            let car = unsafe { self.native(PLAYER_PED_ID, &[]) }
                .ok()
                .filter(|me| me[0] != 0)
                .and_then(|me| unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1]]) }.ok())
                .filter(|v| v[0] != 0);
            if let Some(car) = car {
                // SAFETY: as above; 1.0 is the game's own.
                unsafe {
                    if top {
                        let _ = self.native(MODIFY_VEHICLE_TOP_SPEED, &[car[0], car[1], one as u64]);
                    }
                    if boost {
                        let _ = self.native(SET_VEHICLE_CHEAT_POWER_INCREASE, &[car[0], car[1], one as u64]);
                    }
                }
            }
        }
        // A scene still loading stops where it is.
        LOAD_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).clear();
        crate::spooner::set_editor(false);
        if scriptthread::open() {
            RESTORE_PENDING.store(true, Ordering::Relaxed);
            scriptthread::post(scriptthread::Want::Script, move |_| {
                if let Some(game) = GAME.get() {
                    // SAFETY: inside a script thread.
                    unsafe { game.restore_script_side(frame) };
                }
                RESTORE_PENDING.store(false, Ordering::Relaxed);
            });
        }
    }

    /// The half of the restore the script threads own: the editor's camera
    /// and held object, and what the sandbox toys left floating or frozen.
    ///
    /// # Safety
    /// Inside a script thread.
    unsafe fn restore_script_side(&self, frame: u64) {
        // SAFETY: forwarded from this function's contract; with the editor
        // off its own tick disengages.
        unsafe { self.spooner_job(frame) };
        SBX_INVERTER.store(false, Ordering::Relaxed);
        SBX_LOWGRAV.store(false, Ordering::Relaxed);
        let mut floating: Vec<(u64, u64)> = Vec::new();
        floating.extend(
            SBX_LIFTED.lock().unwrap_or_else(|e| e.into_inner()).drain(..).map(|(a, b, _)| (a, b)),
        );
        floating.extend(SBX_LOWGRAV_SET.lock().unwrap_or_else(|e| e.into_inner()).drain(..));
        floating.extend(
            SBX_GUN_RESTORE.lock().unwrap_or_else(|e| e.into_inner()).drain(..).map(|(a, b, _)| (a, b)),
        );
        let held = std::mem::take(&mut *SBX_TK_HELD.lock().unwrap_or_else(|e| e.into_inner()));
        if held.0 != 0 {
            floating.push(held);
        }
        for (a, b) in floating {
            // SAFETY: as above; the reference and a bool.
            let _ = unsafe { self.native(SET_ENTITY_HAS_GRAVITY, &[a, b, 1]) };
        }
        let frozen: Vec<(u64, u64)> =
            SBX_FROZEN_TARGETS.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
        for (a, b) in frozen {
            // SAFETY: as above.
            let _ = unsafe { self.native(FREEZE_ENTITY_POSITION, &[a, b, 0]) };
        }
    }

    /// Our work on the title's thread: what was asked, then what is kept
    /// up.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn work(&self, frame: u64) {
        // The shutdown's drain, ahead of everything else — even of the
        // trainer's switch: `quit` asked for every kept-up cheat to be
        // turned off through the title before the hook comes down, so
        // god mode, invisibility and the rest do not stay on in a game
        // the trainer left. FLAGS_DRAINED lets `quit` go on once done.
        if FLAGS_DRAIN.swap(false, Ordering::Relaxed) {
            let on: Vec<&'static str> =
                std::mem::take(&mut *FLAGS_ON.lock().unwrap_or_else(|e| e.into_inner()))
                    .into_iter()
                    .collect();
            FLAGS_ANY.store(false, Ordering::Relaxed);
            for id in on {
                // SAFETY: forwarded from this function's contract; the id
                // is no longer in FLAGS_ON, so the flag's off calls run.
                match unsafe { self.perform(&Request::Flag { id }, frame) } {
                    Ok(_) => log(&format!("update {frame}: {id} turned off for the shutdown")),
                    Err(why) => log(&format!("update {frame}: {id} off for the shutdown: {why}")),
                }
            }
            // God mode and the kept-up switches the flags do not cover.
            if GOD.swap(false, Ordering::Relaxed)
                // SAFETY: as above; Request::God takes the off directly.
                && let Err(why) = unsafe { self.perform(&Request::God(false), frame) }
            {
                log(&format!(
                    "update {frame}: god mode off for the shutdown: {why}"
                ));
            }
            NO_TRAFFIC.store(false, Ordering::Relaxed);
            VIGNETTE_OFF.store(false, Ordering::Relaxed);
            FUEL_KEEP.store(false, Ordering::Relaxed);
            NEVER_WANTED.store(false, Ordering::Relaxed);
            // The kept-up states the flags do not cover: the weapon
            // damage multiplier's last weapon back to 1.0, the time
            // scale back to the title's own.
            WPN_DMG_ON.store(false, Ordering::Relaxed);
            SLOWMO_ON.store(false, Ordering::Relaxed);
            // SAFETY: as above; SET_TIME_SCALE's 1.0, then the weapon
            // tick's off path restores the modifier it set.
            let _ = unsafe { self.native(SET_TIME_SCALE, &[F1]) };
            if TIME_MODE_ON.load(Ordering::Relaxed) {
                unsafe { self.time_mode_write(false) };
            }
            // The fire trail's leftovers: the bookkeeping stops with
            // us, and unextinguished script fires are the engine's
            // problem for the rest of the session.
            {
                let mut fires = FIRE_TRAIL.lock().unwrap_or_else(|e| e.into_inner());
                for (pos, _) in fires.drain(..) {
                    let xy = u64::from(pos[0].to_bits()) | (u64::from(pos[1].to_bits()) << 32);
                    let _ = unsafe {
                        self.native(STOP_FIRE_IN_RANGE, &[xy, u64::from(pos[2].to_bits()), u64::from(4.0f32.to_bits())])
                    };
                }
            }
            unsafe { self.weapon_dmg_tick(frame) };
            // SAFETY: as above; what no flag covers is given back.
            unsafe { self.restore_kept(frame) };
            // Vehicle spawn cleanup is one-shot and only changes live state.
            *CLOCK_FREEZE.lock().unwrap_or_else(|e| e.into_inner()) = None;
            // A creation request still on its way gives its model back.
            if let Some(job) = VEHICLE_SPAWN
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            {
                // SAFETY: as above; MODEL_RELEASE takes the key alone.
                let _ = unsafe { self.native(MODEL_RELEASE, &[job.model]) };
                log(&format!(
                    "update {frame}: vehicle spawn dropped for the shutdown"
                ));
            }
            FLAGS_DRAINED.store(true, Ordering::Relaxed);
            log(&format!("update {frame}: shutdown drain done"));
        }
        // The trainer's switch off: drop what was queued and keep nothing
        // up (god mode, never wanted, the clock sync).
        if !crate::trainer_enabled() {
            QUEUE.lock().unwrap_or_else(|e| e.into_inner()).clear();
            return;
        }
        let asked: Vec<Request> = QUEUE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect();
        timed!(REGION_REQUESTS, for request in asked {
            // SAFETY: forwarded from this function's contract.
            match unsafe { self.perform(&request, frame) } {
                Ok(line) => log(&format!("update {frame}: {line}")),
                Err(why) => log(&format!("update {frame}: {request:?} not done: {why}")),
            }
        });
        // SAFETY: forwarded from this function's contract.
        timed!(REGION_MACHINES, unsafe { self.cash_tick(frame) });
        // SAFETY: as above.
        timed!(REGION_MACHINES, unsafe { self.bank_tick(frame) });
        // SAFETY: as above.
        timed!(REGION_MOVEMENT, unsafe { self.noclip_tick(frame) });
        // SAFETY: as above.
        timed!(REGION_MACHINES, unsafe { self.criminal_tick(frame) });
        // SAFETY: as above.
        timed!(REGION_MACHINES, unsafe { self.weapon_tick(frame) });
        // SAFETY: as above; the outfit strip's rebuild verification.
        timed!(REGION_MACHINES, unsafe { self.outfit_strip_tick(frame) });
        // SAFETY: as above; the outfit restore's streaming pump.
        timed!(REGION_MACHINES, unsafe { self.outfit_tick(frame) });
        // SAFETY: as above; drift tyres are installed asynchronously too.
        timed!(REGION_MACHINES, unsafe { self.drift_tick(frame) });
        // SAFETY: as above; the weather jobs and keepers.
        timed!(REGION_MACHINES, unsafe { self.weather_tick(frame) });
        // SAFETY: as above; the freeze scans and the sea level writes.
        timed!(REGION_MACHINES, unsafe { self.freeze_tick(frame) });
        // SAFETY: as above; the mod shop's requests and fit checks.
        if frame.is_multiple_of(30) && FLAGS_ON.try_lock().is_ok_and(|on| on.contains("player.regen")) {
            // SAFETY: forwarded from this function's contract.
            timed!(REGION_KEEPERS, unsafe { self.regen_tick(frame) });
        }
        timed!(REGION_MACHINES, unsafe { self.vshop_tick(frame) });
        timed!(REGION_MACHINES, unsafe { self.spooner_tick(frame) });
        // SAFETY: as above; the brake power's per-frame scaling.
        timed!(REGION_MACHINES, unsafe { self.brake_tick(frame) });
        // SAFETY: as above; the super jump's per-frame flight.
        timed!(REGION_MACHINES, unsafe { self.superjump_tick(frame) });
        // SAFETY: as above; the pinned rows' boot restore.
        timed!(REGION_PINS, unsafe { self.pins_tick(frame) });
        // The body-switch carry-over's pump: no grant in flight, a
        // queue waiting — start the next weapon on the current body.
        // One acquisition at a time, the machinery's own pacing.
        timed!(REGION_MACHINES, if WEAPON_ACQ
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none()
        {
            let next = {
                let mut carry = WEAPON_CARRY.lock().unwrap_or_else(|e| e.into_inner());
                if carry.is_empty() {
                    None
                } else {
                    Some(carry.remove(0))
                }
            };
            if let Some(weapon) = next {
                // SAFETY: forwarded from this function's contract.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
                    .ok()
                    .filter(|m| m[0] != 0)
                    .map(|m| [m[0], m[1]]);
                if let Some(ped) = me {
                    // Already holding it — a body the player returned
                    // to — costs nothing, just skip.
                    if unsafe { self.owns_weapon(ped, weapon) } {
                        log(&format!("carry-over: {weapon:#010x} already held, skipped"));
                    } else {
                        log(&format!("carry-over: handing {weapon:#010x} to the new body"));
                        *WEAPON_ACQ.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(WeaponAcq {
                                ped,
                                weapon,
                                deadline: frame + 120,
                                submit_at: frame + 8,
                                last_try: 0,
                                submitted: false,
                                stale: None,
                                trims: 0,
                            });
                    }
                } else {
                    // No player ped this frame: put the weapon back and
                    // wait for the next tick.
                    WEAPON_CARRY
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(0, weapon);
                }
            }
        });
        // SAFETY: as above; the weapon damage multiplier's kept-up
        // state (the CE table's), ahead of the creation machine.
        timed!(REGION_MACHINES, unsafe { self.weapon_dmg_tick(frame) });
        // SAFETY: as above; slow motion re-asserted while on — the
        // title's own scripts can reset the time scale.
        timed!(REGION_KEEPERS, if frame.is_multiple_of(60) {
            let rate = wanted_time_rate();
            if (rate - 1.0).abs() > 0.001 {
                // SAFETY: as above; SET_TIME_SCALE's float slot.
                let _ = unsafe { self.native(SET_TIME_SCALE, &[rate.to_bits() as u64]) };
            }
            // Past 1.0 the title clamps the scale unless its time-mode
            // flag is up (chiev-vi's max mode); back at or under normal
            // speed the flag is the title's again.
            if rate > 1.001 && !TIME_MODE_ON.load(Ordering::Relaxed) {
                unsafe { self.time_mode_write(true) };
            } else if rate <= 1.001 && TIME_MODE_ON.load(Ordering::Relaxed) {
                unsafe { self.time_mode_write(false) };
            }
        });
        // The cash and bank locks (Kerosene's Lock Cash / Lock BuckMe):
        // once a second, a balance that dropped below its pin is paid
        // back up — through the title's own reward and transaction
        // paths, one top-up at a time. Never while a grant is in
        // flight: it would double-pay.
        timed!(REGION_KEEPERS, if frame.is_multiple_of(60) {
            let lock_cash = LOCK_CASH.load(Ordering::Relaxed);
            let lock_bank = LOCK_BANK.load(Ordering::Relaxed);
            if lock_cash > 0 || lock_bank >= 0 {
                if lock_cash > 0
                    && CASH.lock().unwrap_or_else(|e| e.into_inner()).is_none()
                    && Wallet::checked(self.base, self.size as u32)
                        .ok()
                        // SAFETY: the getter takes nothing.
                        .is_some_and(|w| unsafe { w.cash_balance() } < lock_cash)
                {
                    // SAFETY: forwarded from this function's contract.
                    if let Err(why) = unsafe { self.perform(&Request::AddCashTo(lock_cash), frame) }
                    {
                        log(&format!("update {frame}: cash lock: {why}"));
                    }
                }
                if lock_bank >= 0
                    && BANK_TX.lock().unwrap_or_else(|e| e.into_inner()).is_none()
                {
                    let before = Wallet::checked(self.base, self.size as u32)
                        .ok()
                        .map(|w| unsafe { w.bank_balance() })
                        .unwrap_or(-1);
                    if before >= 0 && before < lock_bank {
                        // SAFETY: as above.
                        if let Err(why) = unsafe { self.perform(&Request::SetBank(lock_bank), frame) }
                        {
                            log(&format!("update {frame}: bank lock: {why}"));
                        }
                    }
                }
            }
        });
        timed!(REGION_KEEPERS, if FAST_RUN.load(Ordering::Relaxed) || RUN_HELD.try_lock().is_ok_and(|h| h.is_some()) {
            if frame.is_multiple_of(60) {
                // CptnMath's fast run: the component's multiplier slot
                // held at x1.5 once a second, the title's own value put
                // back when the toggle goes off. Another build no-ops.
                static RUN_OK: OnceLock<bool> = OnceLock::new();
                let ok = *RUN_OK.get_or_init(|| {
                    let mut code = [0u8; 8];
                    mem::read(self.base + PED_COMPONENT_51, &mut code)
                        && code == PED_COMPONENT_51_CODE
                });
                if ok {
                    let slot = self.ped().and_then(|ped| {
                        let mut idb = [0u8; 4];
                        mem::read(ped + 0x9C, &mut idb);
                        let id = u32::from_le_bytes(idb);
                        // SAFETY: the verified component resolver of the
                        // title, called on its own thread with the ped id,
                        // behind the vehguard.
                        let comp = unsafe {
                            super::vehguard::guarded4(self.base + PED_COMPONENT_51, u64::from(id), 0, 0, 0)
                        } as usize;
                        (comp >= 0x1_0000).then_some(comp + RUN_MULTIPLIER)
                    });
                    if FAST_RUN.load(Ordering::Relaxed) {
                        if let Some(at) = slot {
                            let mut cur = [0u8; 4];
                            if mem::read(at, &mut cur) {
                                let now = f32::from_le_bytes(cur);
                                let mut held = RUN_HELD.lock().unwrap_or_else(|e| e.into_inner());
                                if held.is_none_or(|(a, _)| a != at) {
                                    *held = Some((at, now));
                                }
                                if now != FAST_RUN_MULT {
                                    mem::write(at, &FAST_RUN_MULT.to_le_bytes());
                                }
                            }
                        }
                    } else {
                        let mut held = RUN_HELD.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some((at, old)) = *held {
                            if slot == Some(at) {
                                mem::write(at, &old.clamp(0.0, 2.0).to_le_bytes());
                            }
                            *held = None;
                        }
                    }
                }
            }
        });
        if SPAWN_JOBS.try_lock().is_ok_and(|j| !j.is_empty()) {
            // SAFETY: as above; the spawn tasks' completion poll.
            timed!(REGION_WORLD, unsafe { self.spawn_poll(frame) });
        }
        if DRESS_JOBS.try_lock().is_ok_and(|j| !j.is_empty()) {
            // SAFETY: as above; the outfit dress tasks' completion poll.
            timed!(REGION_WORLD, unsafe { self.dress_poll(frame) });
        }
        if (RIOT_ON.load(Ordering::Relaxed) || RIOTERS.try_lock().is_ok_and(|r| !r.is_empty()))
            && frame.is_multiple_of(120)
        {
            // SAFETY: as above; CptnMath's chaos pass, every two seconds.
            timed!(REGION_WORLD, unsafe { self.riot_tick(frame) });
        }
        // No blocking lock on the title's thread in a per-frame gate: a
        // contended try reads the god mode as absent for the frame —
        // the care runs every four, the skip is not seen.
        if (CAR_FIX_ON.load(Ordering::Relaxed)
            || CAR_CLEAN_ON.load(Ordering::Relaxed)
            || FLAGS_ON
                .try_lock()
                .is_ok_and(|on| on.contains("vehicle.god")))
            && frame.is_multiple_of(4)
        {
            // SAFETY: as above; CptnMath's continuous car care.
            timed!(REGION_KEEPERS, unsafe { self.car_care_tick(frame) });
        }
        // The top speed cap: kept applied twice a second while the row
        // sets one above the game's own, so a vehicle just entered gets
        // it too; the return to Off is one restoration pass, then
        // silence. Its own gate, not the car care's: the cap is no
        // repair's business — nested there it never ran unless a fix,
        // a clean or the god mode happened to be on. Off is two atomic
        // loads on the cadence frame, nothing otherwise.
        timed!(REGION_KEEPERS, if frame.is_multiple_of(30) {
            let mult = TOP_SPEED_MULT.load(Ordering::Relaxed);
            if mult != 1.0f32.to_bits() as usize
                || TOP_SPEED_KEPT.load(Ordering::Relaxed) != mult
            {
                // SAFETY: as above; the references are two slots each.
                let car = unsafe { self.native(PLAYER_PED_ID, &[]) }
                    .ok()
                    .filter(|me| me[0] != 0)
                    .and_then(|me| {
                        unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1]]) }.ok()
                    })
                    .filter(|v| v[0] != 0);
                if let Some(car) = car {
                    // SAFETY: as above; the multiplier as float bits.
                    let _ = unsafe {
                        self.native(MODIFY_VEHICLE_TOP_SPEED, &[car[0], car[1], mult as u64])
                    };
                }
                TOP_SPEED_KEPT.store(mult, Ordering::Relaxed);
            }
        });
        // The engine power: the title's cheat scale does not hold, it
        // is applied every frame while the row sets one — the same keep
        // the reference menus use, or the pull falls back within a
        // frame. Its own gate, not the car care's: a repair or god-mode
        // toggle has no say in it, and four-frame spacing is the
        // stutter the every-frame keep exists to avoid. Off is two
        // atomic loads a frame, not one native.
        let boost = BOOST_MULT.load(Ordering::Relaxed);
        timed!(REGION_KEEPERS, if boost != 1.0f32.to_bits() as usize
            || BOOST_KEPT.load(Ordering::Relaxed) != boost
        {
            // SAFETY: as above; the references are two slots each.
            let car = unsafe { self.native(PLAYER_PED_ID, &[]) }
                .ok()
                .filter(|me| me[0] != 0)
                .and_then(|me| {
                    unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1]]) }.ok()
                })
                .filter(|v| v[0] != 0);
            if let Some(car) = car {
                if boost != 1.0f32.to_bits() as usize {
                    // SAFETY: as above; the multiplier as float bits.
                    let _ = unsafe {
                        self.native(SET_VEHICLE_CHEAT_POWER_INCREASE, &[car[0], car[1], boost as u64])
                    };
                } else {
                    // The return to Off: one restoration write of x1,
                    // then silence.
                    // SAFETY: as above.
                    let _ = unsafe {
                        self.native(SET_VEHICLE_CHEAT_POWER_INCREASE, &[car[0], car[1], F1])
                    };
                }
            }
            BOOST_KEPT.store(boost, Ordering::Relaxed);
        });
        // The saved body at start: once, ~10 s after the work loop is up
        // and the script threads are hooked.
        timed!(REGION_WORLD, if frame.is_multiple_of(60)
            && RESTORE_AT.load(Ordering::Relaxed) != u64::MAX
            && BODY_SAVED.lock().is_ok_and(|b| b.is_some())
        {
            let at = RESTORE_AT.load(Ordering::Relaxed);
            if at == 0 {
                RESTORE_AT.store(frame + 600, Ordering::Relaxed);
            } else if at != u64::MAX && frame >= at && scriptthread::open() {
                // Readiness first: hooked script threads alone do not mean
                // the player is in the world — scripts start long before
                // the loading screens end, and spawning into a half-built
                // world takes the title down. Postpone (without spending a
                // retry) until every sign says in-game: a live ped with a
                // real position, no cutscene rolling, no fade-out black.
                let yes = |id: u64| {
                    // SAFETY: both are zero-argument title predicates.
                    unsafe { self.native(id, &[]) }.is_ok_and(|r| r[0] & 0xff != 0)
                };
                // In a car or mid-switch the possession change tears
                // the title down (the crash CptnMath's busy() exists
                // for) — that is a postponement, never a retry.
                let in_car_or_switching = unsafe { self.native(PLAYER_PED_ID, &[]) }
                    .ok()
                    .filter(|r| r[0] != 0)
                    .is_none_or(|r| {
                        unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[r[0], r[1], 0]) }
                            .is_ok_and(|v| v[0] != 0)
                            || yes(IS_PLAYER_SWITCH_IN_PROGRESS)
                            || yes(CHARACTER_IS_SWITCHING)
                    });
                let ready = mem::read_u64(self.base + LOCAL_PED_RVA)
                    .filter(|&p| mem::plausible_ptr(p as usize))
                    .and_then(|p| self.entity_pos(p as usize))
                    .is_some_and(|[x, y, z]| x * x + y * y + z * z > 1.0)
                    && !yes(IS_CUTSCENE_PLAYING)
                    && !yes(IS_SCREEN_FADED_OUT)
                    && !in_car_or_switching;
                if !ready {
                    RESTORE_AT.store(frame + 120, Ordering::Relaxed);
                } else {
                    RESTORE_AT.store(u64::MAX, Ordering::Relaxed);
                    // SAFETY: as above; the deferred call's own request.
                    match unsafe { self.perform(&Request::PlaySaved, frame) } {
                        Ok(line) => log(&format!("restore body: {line}")),
                        Err(why) => {
                            log(&format!("restore body: {why}"));
                            retry_saved_body(frame);
                        }
                    }
                }
            }
        });
        if (FLY_ON.load(Ordering::Relaxed) || FLY_PINNED.load(Ordering::Relaxed))
            && frame.is_multiple_of(2)
        {
            // SAFETY: as above; CptnMath's fly.
            timed!(REGION_MOVEMENT, unsafe { self.fly_tick(frame) });
        }
        if FREECAM_ON.load(Ordering::Relaxed) || FREECAM_ENGAGED.load(Ordering::Relaxed) {
            // SAFETY: as above; CptnMath's freecam.
            timed!(REGION_MOVEMENT, unsafe { self.freecam_tick() });
        }
        // CptnMath's weapons anywhere is not a sticky of theirs: ARMED
        // runs on every tick of their loop — once a second the title has
        // long re-holstered. Re-asserted here every update, one job in
        // the queue at a time.
        timed!(REGION_KEEPERS, if FLAGS_ON
            .try_lock()
            .is_ok_and(|on| on.contains("weapons.anywhere"))
            && !WPN_ANY_QUEUED.swap(true, Ordering::Relaxed)
            && scriptthread::open()
        {
            scriptthread::post(Want::Any, |ctx| {
                WPN_ANY_QUEUED.store(false, Ordering::Relaxed);
                let Some(me) = ctx.native(PLAYER_PED_ID, &[]) else { return };
                let disabled = ctx
                    .native(IS_WEAPON_SELECTION_DISABLED, &[me[0], me[1], 0])
                    .is_some_and(|r| r[0] & 0xff != 0);
                if disabled {
                    let _ = ctx.native(ENABLE_WEAPON_SELECTION, &[me[0], me[1], 0]);
                }
                if let Some(p) = ctx.native(GET_PLAYER_INDEX, &[]) {
                    let _ = ctx.native(DISABLE_PLAYER_FIRING, &[p[0], 0]);
                }
            });
        });
        timed!(REGION_KEEPERS, if (KILLABLE_ON.load(Ordering::Relaxed)
            || KILLABLE_LIST.try_lock().is_ok_and(|k| !k.is_empty()))
            && frame.is_multiple_of(120)
        {
            // SAFETY: as above; CptnMath's story-killable pass.
            timed!(REGION_KEEPERS, unsafe { self.killable_tick() });
        });
        timed!(REGION_KEEPERS, if FAIL_SKIP.load(Ordering::Relaxed) {
            // CptnMath's auto-skip: the player down or arrested arms
            // the window; once the fail fade is black, the menu-option
            // input is pulsed — the game's own skip (offered from the
            // third fail) takes it.
            // SAFETY: as above.
            let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
                .ok()
                .filter(|r| r[0] != 0);
            let mut f = FAIL_ARMED.load(Ordering::Relaxed);
            if f != 0 && frame.wrapping_sub(f & !FAIL_FADED) > FAIL_WINDOW_FRAMES {
                f = 0;
            }
            if let Some(me) = me {
                let dead = unsafe { self.native(IS_PED_DEAD_OR_DYING, &[me[0], me[1], 1]) }
                    .is_ok_and(|r| r[0] & 0xff != 0);
                let busted = unsafe { self.native(IS_PLAYER_BEING_ARRESTED, &[me[0], me[1], 1]) }
                    .is_ok_and(|r| r[0] & 0xff != 0);
                if f == 0 {
                    if dead || busted {
                        f = frame;
                    }
                } else if f & FAIL_FADED == 0 {
                    let faded = unsafe { self.native(IS_SCREEN_FADED_OUT, &[]) }
                        .is_ok_and(|r| r[0] & 0xff != 0);
                    if faded {
                        f |= FAIL_FADED;
                    }
                }
                if f & FAIL_FADED != 0 {
                    // CptnMath's pulse, at the frame rate: the option
                    // held 12 frames in 30, the slot alternating.
                    let t = frame.wrapping_sub(f & !FAIL_FADED) % 60;
                    if t % 30 < 12 {
                        let slot = if t < 30 { 0 } else { 2 };
                        let _ = unsafe {
                            self.native(
                                SET_CONTROL_VALUE_NEXT_FRAME,
                                &[slot, INPUT_GAME_MENU_OPTION, u64::from(1.0f32.to_bits())],
                            )
                        };
                    }
                }
            }
            FAIL_ARMED.store(f, Ordering::Relaxed);
        });
        if SUPER_STRENGTH.load(Ordering::Relaxed) {
            // SAFETY: as above; CptnMath's melee hit watch, every update.
            timed!(REGION_KEEPERS, unsafe { self.strength_tick() });
        }
        if ESP_MODE.load(Ordering::Relaxed) != 0 && frame.is_multiple_of(6) {
            // CptnMath's ESP: the scan's snapshot for the hud thread,
            // ten times a second.
            // SAFETY: as above.
            let marks = timed!(REGION_ESP, unsafe { self.esp_scan(ESP_MODE.load(Ordering::Relaxed)) });
            *ESP_MARKS.lock().unwrap_or_else(|e| e.into_inner()) = marks;
        }
        // Discord rich presence: the snapshot the presence thread
        // builds the status lines from. Once every five seconds while
        // the toggle is on, a handful of natives and memory reads — the
        // loop's wake for it is mirrored in work_waits. A status line
        // has no use for a faster cadence, and the title's functions
        // are asked all the more rarely.
        timed!(REGION_PRESENCE, if crate::discord::on() && frame.is_multiple_of(300) {
            let mut snap = crate::discord::Snapshot::default();
            // The reads the menu's rows already pay for, reused: nothing
            // here is collected for the presence alone.
            snap.flying = FLY_ON.load(Ordering::Relaxed) || NOCLIP.load(Ordering::Relaxed);
            snap.freecam = FREECAM_ON.load(Ordering::Relaxed) || FREECAM_ENGAGED.load(Ordering::Relaxed);
            if let Some(ped) = self.ped() {
                snap.in_game = true;
                // A ped that just appeared is still being wired — the
                // boot restore of the pinned rows lands in the same
                // seconds. The plain memory reads answer at once; the
                // title's own functions wait until this same ped has
                // stood its grace, so no question is ever put to an
                // entity half-built.
                if PRESENCE_PED.swap(ped, Ordering::Relaxed) != ped {
                    PRESENCE_PED_AT.store(frame, Ordering::Relaxed);
                }
                let settled = frame >= PRESENCE_PED_AT.load(Ordering::Relaxed) + PRESENCE_GRACE;
                // SAFETY: forwarded from this function's contract; the
                // ped's own id slots. The pins gate probes the same
                // native every frame — proven in the fresh frames too.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
                    .ok()
                    .filter(|m| m[0] != 0);
                // Who the body shape keeper's own watch already
                // decided — Jason and Lucia keep their names whatever
                // body the story dresses them in (the player_story
                // models read as placeholders otherwise). The atomic
                // only: the perschar chain behind it creates records,
                // which is the keeper's business, not a status line's.
                if me.is_some() {
                    snap.who = match SHAPE_WHO.load(Ordering::Relaxed) {
                        0 => Some("Jason Duval".to_string()),
                        1 => Some("Lucia Caminos".to_string()),
                        _ => None,
                    };
                }
                if snap.who.is_none() {
                    if let Some(key) = ped_model_key(ped) {
                        snap.who = presence_who(key);
                    }
                }
                if settled {
                    // SAFETY: forwarded from this function's contract —
                    // the title's wanted lookup, on a ped that has stood
                    // its grace (a fresh one's entity id may still lie).
                    snap.wanted = unsafe { self.wanted_level(ped) }.unwrap_or(0);
                    // SAFETY: as above; the cutscene predicate takes nothing.
                    snap.cutscene = unsafe { self.native(IS_CUTSCENE_PLAYING, &[]) }
                        .is_ok_and(|r| r[0] & 0xff != 0);
                    // SAFETY: as above; the vehicle chain takes the ped's
                    // own id slots.
                    if let Some(me) = me {
                        // me[0] != 0 already — the fetch above filtered it.
                        {

                            // SAFETY: as above.
                            let veh = unsafe {
                                self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0])
                            }
                            .ok()
                            .filter(|v| v[0] != 0);
                            if let Some(v) = veh {
                                // SAFETY: as above; the vehicle's slots.
                                if let Ok(m) = unsafe { self.native(ENTITY_MODEL, &[v[0], v[1]]) } {
                                    snap.vehicle = Some(
                                        crate::vehicles::find(m[0])
                                            .map(|veh| veh.name.to_string())
                                            .unwrap_or_default(),
                                    );
                                }
                                // SAFETY: as above; the speedometer's own
                                // native, once a cadence instead of a frame.
                                snap.speed_mps = unsafe {
                                    self.native(GET_ENTITY_SPEED, &[v[0], v[1]])
                                }
                                .ok()
                                .map(|r| f32::from_bits(r[0] as u32));
                            }
                        }
                    }
                }
            } else {
                // No ped — the next one's grace starts fresh.
                PRESENCE_PED.store(0, Ordering::Relaxed);
            }
            crate::discord::publish(snap);
        });
        let speedo_mode = SPEEDO_MODE.load(Ordering::Relaxed);
        timed!(REGION_SPEEDO, if speedo_mode != 0 {
            // CptnMath's speedometer: the entity-speed native on the
            // vehicle the player is using, every update; the dial's top
            // and the first-person check once a second. Complex also
            // reads the powertrain angular velocity the dashboard uses.
            // SAFETY: as above; the natives take the entity references
            // they read and nothing outlives the call.
            let me = unsafe { self.native(PLAYER_PED_ID, &[]) }
                .ok()
                .filter(|r| r[0] != 0);
            let veh = me.and_then(|me| {
                unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]) }
                    .ok()
                    .filter(|r| r[0] != 0)
            });
            let speed = veh
                .and_then(|veh| unsafe { self.native(GET_ENTITY_SPEED, &[veh[0], veh[1]]) }.ok())
                .map(|r| f32::from_bits(r[0] as u32));
            SPEEDO_SPEED.store(speed.unwrap_or(f32::NAN).to_bits(), Ordering::Relaxed);
            let rpm = if speedo_mode == 2 {
                // SAFETY: as above; the reference came from the vehicle
                // native on this same title-thread update.
                veh.and_then(|veh| unsafe { self.vehicle_rpm([veh[0], veh[1]]) })
            } else {
                None
            };
            SPEEDO_RPM.store(rpm.map_or(f32::NAN, |(rpm, _)| rpm).to_bits(), Ordering::Relaxed);
            SPEEDO_RPM_TOP.store(rpm.map_or(f32::NAN, |(_, top)| top).to_bits(), Ordering::Relaxed);
            if speedo_mode == 2 && veh.is_some() {
                if frame.is_multiple_of(3) {
                    // SAFETY: as above; the reference came from the vehicle
                    // native on this same title-thread update.
                    let gear = veh.and_then(|veh| unsafe { self.vehicle_gear([veh[0], veh[1]]) });
                    SPEEDO_GEAR.store(gear.unwrap_or(i32::MIN), Ordering::Relaxed);
                }
            } else {
                SPEEDO_GEAR.store(i32::MIN, Ordering::Relaxed);
            }
            if frame.is_multiple_of(60) {
                if let Ok(r) = unsafe { self.native(IS_FIRST_PERSON_CAMERA_ACTIVE, &[1, 0, 0]) } {
                    SPEEDO_FP.store(r[0] & 0xff != 0, Ordering::Relaxed);
                }
            }
        });

        timed!(REGION_KEEPERS, if NO_BARS.load(Ordering::Relaxed) {
            if self.no_bars_ok() {
                mem::write(self.base + LETTERBOX_KILL, &[1]);
            }
        });
        timed!(REGION_KEEPERS, if HIDE_HUD.load(Ordering::Relaxed) {
            // SAFETY: as above; a this-frame native, given every update.
            let _ = unsafe { self.native(PHOTO_MODE_THIS_FRAME, &[]) };
        });
        timed!(REGION_KEEPERS, if SKIP_CUTSCENES.load(Ordering::Relaxed) {
            // CptnMath's skip: hold the skip input while a cutscene plays,
            // 120 frames on and 30 off, never behind a black screen, and
            // give up on one that will not go after 600 frames.
            let playing =
                unsafe { self.native(IS_CUTSCENE_PLAYING, &[]) }.is_ok_and(|r| r[0] & 0xff != 0);
            if !playing {
                SCENE_FIRST.store(0, Ordering::Relaxed);
                SCENE_GAVE_UP.store(false, Ordering::Relaxed);
            } else {
                let first = match SCENE_FIRST.load(Ordering::Relaxed) {
                    0 => {
                        SCENE_FIRST.store(frame, Ordering::Relaxed);
                        frame
                    }
                    t => t,
                };
                let held = frame - first;
                let faded = unsafe { self.native(IS_SCREEN_FADED_OUT, &[]) }
                    .is_ok_and(|r| r[0] & 0xff != 0);
                let press = !faded && held < 600 && held % 150 < 120;
                if press {
                    let _ = unsafe {
                        self.native(SET_CONTROL_VALUE_NEXT_FRAME, &[0, INPUT_SKIP_CUTSCENE, F1])
                    };
                } else if held >= 600 && !SCENE_GAVE_UP.swap(true, Ordering::Relaxed) {
                    log(&format!(
                        "update {frame}: cutscene did not skip in 600 frames, leaving it alone"
                    ));
                }
            }
        });
        // SAFETY: as above; the creation request's state machine.
        timed!(REGION_MACHINES, unsafe { self.vehicle_spawn_tick(frame) });
        let never = NEVER_WANTED.load(Ordering::Relaxed);
        timed!(REGION_SAMPLES, if (SAMPLE.swap(false, Ordering::Relaxed) || never)
            && self.sites.has(WANTED_SITES)
            && let Some(ped) = self.ped()
        {
            // SAFETY: forwarded from this function's contract.
            let level = unsafe { self.wanted_level(ped) }.unwrap_or(-1);
            WANTED.store(level, Ordering::Relaxed);
            if never && level > 0 {
                // SAFETY: forwarded from this function's contract.
                if let Err(why) = unsafe { self.perform(&Request::Wanted(0), frame) } {
                    log(&format!("update {frame}: never wanted: {why}"));
                }
            }
        });
        // The wanted ceiling, kept up CptnMath-fashion: never wanted
        // pins it at 0, the slider's sixth star at 6, and the title's
        // own re-asserts are overwritten — the cap does not survive a
        // wanted-state change otherwise. Handed back once when the
        // enforcement ends.
        timed!(REGION_KEEPERS, if frame.is_multiple_of(30)
            && self.natives.find(SET_MAX_WANTED_LEVEL).is_some()
        {
            let want = if never {
                0
            } else {
                WANTED_CAP.load(Ordering::Relaxed)
            };
            let was = CAP_WAS.load(Ordering::Relaxed);
            if want >= 0 {
                // SAFETY: forwarded from this function's contract; one
                // global write twice a second, as CptnMath's tick does.
                let _ = unsafe { self.native(SET_MAX_WANTED_LEVEL, &[want as u64]) };
                if self.image_write_ok(MAX_WANTED_GLOBAL_RVA, 4) {
                    let _ = mem::write(
                        self.base + MAX_WANTED_GLOBAL_RVA,
                        &(want as i32).to_le_bytes(),
                    );
                }
                // The score cap rides with the level cap at six stars,
                // kept the same way: the title reasserts its own one
                // on wanted-state changes, and without it the level
                // falls back to five.
                if want >= 6 && self.natives.find(SET_MAX_WANTED_LEVEL_2).is_some() {
                    // SAFETY: as above.
                    let _ = unsafe { self.native(SET_MAX_WANTED_LEVEL_2, &[SIX_STAR_SCORE_CAP]) };
                }
                CAP_WAS.store(want, Ordering::Relaxed);
            } else if want < 0 && was == 0 {
                // Never wanted is off: hand the ceiling back at once
                // (CptnMath's own restore), or the level can never rise.
                // SAFETY: as above.
                let _ = unsafe { self.native(SET_MAX_WANTED_LEVEL, &[6]) };
                CAP_WAS.store(-1, Ordering::Relaxed);
            } else if want < 0 && was != -1 {
                CAP_WAS.store(-1, Ordering::Relaxed);
            }
        });
        timed!(REGION_SAMPLES, {
        if MONEY_SAMPLE.swap(false, Ordering::Relaxed)
            && let Ok(me) = unsafe { self.native(PLAYER_PED_ID, &[]) }
            && me[0] != 0
            && let Ok(out) = unsafe { self.native(GET_PED_MONEY, &[me[0], me[1]]) }
        {
            MONEY.store(i64::from(out[0] as u32 as i32), Ordering::Relaxed);
        }
        // Cash and bank, for `player.cash` and `player.bank`: asked for
        // by the menu, read by the title's own getters in a script thread.
        let bank_asked = BANK_SAMPLE.swap(false, Ordering::Relaxed);
        let cash_asked = CASH_SAMPLE.swap(false, Ordering::Relaxed);
        if (bank_asked || cash_asked) && frame.is_multiple_of(5) {
            self.sample_wallet();
        } else {
            // Not this frame: the ask stays for the next one.
            BANK_SAMPLE.fetch_or(bank_asked, Ordering::Relaxed);
            CASH_SAMPLE.fetch_or(cash_asked, Ordering::Relaxed);
        }
        });
        // Infinite fuel and nitro: the tank's fraction, its floor and the
        // nitro level are set back to full, so neither runs out.
        timed!(REGION_KEEPERS, {
        if FUEL_KEEP.load(Ordering::Relaxed) && frame.is_multiple_of(30) {
            for (hash, args) in [
                (SET_MIN_FUEL_LEVEL, &[F1][..]),
                (SET_PETROL_LEVEL_FRACTION, &[F1][..]),
                (SET_NITROUS_LEVEL, &[F1][..]),
            ] {
                // SAFETY: forwarded from this function's contract; on foot
                // the vehicle lookup fails and the call is skipped.
                let _ = unsafe { self.native_on(NativeTarget::Vehicle, hash, args) };
            }
        }
        // No key needed: a modern car not bought asks for the Key
        // Cloner before its engine starts. What stops it is the car
        // itself — its lock state and the two immobilizer bits — not an
        // item the player carries, so the unlock is the three writes,
        // kept up twice a second in case the title re-locks the car in
        // its first frames. Any vehicle entered while the row is on is
        // covered, stolen or spawned.
        if NO_KEY.load(Ordering::Relaxed) && frame.is_multiple_of(30) {
            for (hash, arg) in [
                (SET_VEHICLE_DOORS_LOCKED, 1u64),
                (IMMOBILIZER_A, 0),
                (IMMOBILIZER_B, 0),
            ] {
                // SAFETY: as above; on foot the lookup fails and the
                // call is skipped.
                let _ = unsafe { self.native_on(NativeTarget::Vehicle, hash, &[arg]) };
            }
        }
        // Nitro: the mod part goes on the vehicle the player is in —
        // again whenever the vehicle changes, so a freshly spawned or
        // entered one gets it — and the nitro is kept charged while the
        // toggle is on. Off does nothing: the vehicle keeps its own.
        if NITRO.load(Ordering::Relaxed)
            && let Ok(veh) = unsafe { self.native(GET_PLAYERS_LAST_VEHICLE, &[]) }
            && veh[0] != 0
        {
            let pair = [veh[0], veh[1]];
            if *NITRO_VEH.lock().unwrap_or_else(|e| e.into_inner()) != Some(pair) {
                // SAFETY: forwarded from this function's contract; the
                // mod part on the vehicle's two-slot reference.
                let _ = unsafe { self.native(VEHICLE_MOD_ADD, &[veh[0], veh[1], NITRO_PART]) };
                *NITRO_VEH.lock().unwrap_or_else(|e| e.into_inner()) = Some(pair);
                log(&format!("update {frame}: nitro mod installed"));
            }
            // SAFETY: as above; the nitro level on the same reference.
            let _ = unsafe { self.native(SET_NITROUS_LEVEL, &[veh[0], veh[1], F1]) };
        }
        // Drift tyres, same keeper shape as the nitro: the picked tier is
        // fitted on the vehicle the player uses, again whenever the pair
        // changes — a new vehicle, a new tier, a toggle cycle. A pair is
        // attempted once: a refused vehicle is not installed on every few
        // frames, the verification's notice says it once instead. Off fits
        // nothing; the toggle-off itself puts the saved tyres back.
        if DRIFT_ON.load(Ordering::Relaxed) && frame.is_multiple_of(15) {
            let tier = DRIFT_TIER.load(Ordering::Relaxed).min(4);
            // SAFETY: as above; the lookups and the fit are the title's
            // natives on its own thread, every failure only skips.
            if let Ok(vehicle) = unsafe { self.driven_vehicle() }
                && vehicle != [0, 0]
            {
                let pair = (vehicle, tier);
                if *DRIFT_VEH.lock().unwrap_or_else(|e| e.into_inner()) != Some(pair) {
                    match unsafe { self.drift_fit(frame, vehicle, tier) } {
                        Ok(fitting) => {
                            if fitting {
                                log(&format!("update {frame}: drift tier {} fitting", tier + 1));
                            }
                        }
                        Err(why) => log(&format!("drift mod: {why}")),
                    }
                    *DRIFT_VEH.lock().unwrap_or_else(|e| e.into_inner()) = Some(pair);
                }
            }
        }
        });

        // The player's place in the world is kept fresh only while the
        // menu is open: nothing runs for it before the trainer is used.
        timed!(REGION_WORLD, {
        if WORLD_ON.load(Ordering::Relaxed)
            && crate::is_open()
            && frame >= WORLD_AT.load(Ordering::Relaxed) + WORLD_EVERY
        {
            WORLD_AT.store(frame, Ordering::Relaxed);
            // SAFETY: forwarded from this function's contract.
            if let Some(place) = unsafe { self.world_position() } {
                *WORLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(place);
            }
        }
        // CptnMath's follow: the hidden original body is teleported to
        // the player once a second, so the story system never parks it
        // away and Back to yourself stays instant.
        if frame >= SWAP_FOLLOW_AT.load(Ordering::Relaxed) + GOD_EVERY {
            if (*SWAP_ORIGINAL.lock().unwrap_or_else(|e| e.into_inner())).is_some() {
                let own = (*SWAP_ORIGINAL.lock().unwrap_or_else(|e| e.into_inner())).unwrap();
                // SAFETY: forwarded from this function's contract.
                if let Some(at) = unsafe { self.world_position() } {
                    // CptnMath's exact follow: 25 m under the player,
                    // near enough that the story system never parks the
                    // body away, deep enough that a glitch never shows.
                    let xy = u64::from(at[0].to_bits()) | u64::from(at[1].to_bits()) << 32;
                    let z = u64::from((at[2] - 25.0).to_bits());
                    // SAFETY: as above; their argument order, the
                    // reference's two slots first.
                    let _ = unsafe {
                        self.native(
                            SET_ENTITY_COORDS_NO_OFFSET,
                            &[own[0], own[1], xy, z, 1, 1, 0, u64::from((-1.0f32).to_bits())],
                        )
                    };
                    // Their second re-assertion: the game shows the
                    // body again on some events - hidden it stays.
                    let shown = unsafe { self.native(IS_ENTITY_VISIBLE, &[own[0], own[1]]) }
                        .is_ok_and(|r| r[0] & 0xff != 0);
                    if shown {
                        unsafe {
                            let _ = self.native(SET_ENTITY_VISIBLE, &[own[0], own[1], 0]);
                            let _ = self.native(SET_ENTITY_COLLISION, &[own[0], own[1], 0, 0, 0]);
                            let _ = self.native(FREEZE_ENTITY_POSITION, &[own[0], own[1], 1]);
                            let _ = self.native(SET_ENTITY_INVINCIBLE, &[own[0], own[1], 1]);
                        }
                    }
                }
            }
            SWAP_FOLLOW_AT.store(frame, Ordering::Relaxed);
        }
        });
        timed!(REGION_KEEPERS, {
        if GOD.load(Ordering::Relaxed) && frame >= GOD_AT.load(Ordering::Relaxed) + GOD_EVERY {
            // SAFETY: forwarded from this function's contract.
            let outcome = unsafe { self.perform(&Request::God(true), frame) };
            log_keep(frame, "god mode", &outcome);
        }
        // The menu's flags that ask to be kept up: given to the title
        // again, so a ped or vehicle made anew gets them.
        if FLAGS_ANY.load(Ordering::Relaxed)
            && frame >= FLAGS_AT.load(Ordering::Relaxed) + GOD_EVERY
        {
            let on: Vec<&'static str> = FLAGS_ON
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .copied()
                .filter(|id| flag(id).is_some_and(|f| f.keep))
                .collect();
            for id in on {
                // SAFETY: forwarded from this function's contract.
                let outcome = unsafe { self.perform(&Request::Flag { id }, frame) };
                log_keep(frame, id, &outcome);
            }
            // Stored after the calls, as the world's own place is: until
            // then the condition above stays true and the calls would run
            // every update.
            FLAGS_AT.store(frame, Ordering::Relaxed);
        }
        // The kept-up flags whose native holds for one frame only: the
        // slow keep above let them lapse almost at once (no police and
        // no people did nothing).
        if FLAGS_ANY.load(Ordering::Relaxed) {
            let now: Vec<&'static str> = FLAGS_ON
                .try_lock()
                .map(|on| on.iter().copied().collect())
                .unwrap_or_default();
            for f in now.into_iter().filter_map(flag) {
                let (hash, args) = f.on;
                if hash == SUPPRESS_CRIME_THIS_FRAME {
                    // SAFETY: forwarded from this function's contract.
                    let _ = unsafe { self.native_on(f.target, hash, args) };
                } else if hash == SET_PED_DENSITY_MULTIPLIER_THIS_FRAME {
                    for hash in [
                        SET_PED_DENSITY_MULTIPLIER_THIS_FRAME,
                        SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME,
                        SET_AMBIENT_PED_DENSITY_MULTIPLIER_THIS_FRAME,
                    ] {
                        // SAFETY: as above; one float multiplier.
                        let _ = unsafe { self.native_on(f.target, hash, args) };
                    }
                }
            }
        }
        // Clear area's continuous mode: the sweep again twice a second.
        if CLEAR_LOOP.load(Ordering::Relaxed) && frame.is_multiple_of(30) {
            // SAFETY: forwarded from this function's contract.
            if let Err(why) = unsafe { self.perform(&Request::ClearArea, frame) } {
                log(&format!("update {frame}: clear area loop: {why}"));
            }
        }
        // No traffic: the "this frame" densities at zero, every update.
        // The density choices, per frame like every density native:
        // Normal writes nothing at all — the game's own density then
        // stays exactly the game's.
        let traffic = TRAFFIC_DENSITY.load(Ordering::Relaxed);
        if traffic != 4 {
            let mult = DENSITY_STEPS[traffic.min(6)].to_bits() as u64;
            for hash in [
                SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
                SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
                SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
            ] {
                // SAFETY: forwarded from this function's contract; a float multiplier.
                if let Err(why) = unsafe { self.native(hash, &[mult]) } {
                    log(&format!("update {frame}: traffic density: {why}"));
                }
            }
        }
        let peds = PED_DENSITY.load(Ordering::Relaxed);
        if peds != 4 {
            let mult = DENSITY_STEPS[peds.min(6)].to_bits() as u64;
            for hash in [
                SET_PED_DENSITY_MULTIPLIER_THIS_FRAME,
                SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME,
                SET_AMBIENT_PED_DENSITY_MULTIPLIER_THIS_FRAME,
            ] {
                // SAFETY: as above.
                if let Err(why) = unsafe { self.native(hash, &[mult]) } {
                    log(&format!("update {frame}: ped density: {why}"));
                }
            }
        }
        // No vignette: the stacks' strengths are zeroed again now and then,
        // as the title may play them back.
        if VIGNETTE_OFF.load(Ordering::Relaxed) && frame.is_multiple_of(240) {
            // SAFETY: forwarded from this function's contract.
            unsafe { self.vignette_off() };
        }
        // The clock pause: the frozen time of day written back through
        // the title's own setter, so the game clock loops on that hour.
        if let Some((hour, minute, second)) =
            *CLOCK_FREEZE.lock().unwrap_or_else(|e| e.into_inner())
            && let Some(set) = self.at(Site::ClockSet)
        {
            // SAFETY: the title's own setter of the time of day,
            // behind the vehguard.
            unsafe {
                super::vehguard::guarded4(
                    set,
                    hour as u32 as u64,
                    minute as u32 as u64,
                    second as u32 as u64,
                    0,
                )
            };
        }
        });
        // Spawns' live-state clean-up, a few seconds on each: the vehicle
        // the spawn made (the closest one) has its locks and wanted state cleared.
        timed!(REGION_WORLD, {
        let due: Vec<u64> = {
            let mut pending = SPAWN_CLEAN.lock().unwrap_or_else(|e| e.into_inner());
            let (ready, keep): (Vec<_>, Vec<_>) = pending.drain(..).partition(|at| frame >= *at);
            *pending = keep;
            ready
        };
        for _ in due {
            let cleaned = (|| -> Result<Option<String>, String> {
                // SAFETY: as above; the player's place, the closest
                // vehicle within 40 m of it, then the strip.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player".into());
                }
                let here = unsafe { self.native(GET_ENTITY_COORDS, &[me[0], me[1], 1]) }?;
                let (x, y) = (
                    f32::from_bits(here[0] as u32),
                    f32::from_bits((here[0] >> 32) as u32),
                );
                let z = f32::from_bits(here[1] as u32);
                let [xb, yb, zb] = [x, y, z].map(f32::to_bits);
                let pos = [u64::from(xb) | u64::from(yb) << 32, u64::from(zb)];
                let veh = unsafe {
                    self.native(
                        GET_CLOSEST_VEHICLE,
                        &[pos[0], pos[1], 40.0f32.to_bits() as u64, 0, 0],
                    )
                }?;
                if veh[0] == 0 {
                    return Ok(None);
                }
                // SAFETY: as above; the strip's natives take the two
                // references' slots.
                unsafe { self.strip_vehicle([veh[0], veh[1]], [me[0], me[1]]) }.map(Some)
            })();
            match cleaned {
                Ok(Some(line)) => log(&format!("update {frame}: spawn clean-up: {line}")),
                Ok(None) => {}
                Err(why) => log(&format!("update {frame}: spawn clean-up: {why}")),
            }
        }
        // A spawn's settle: the vehicle the title dropped is found again
        // and put down in front of the player, at the player's own
        // height + 0.1 m — the ground query kept answering the void's
        // z 0.0 and the car flew forever. The spawn call's own answer
        // is tried as the fresh vehicle's handle first; else the
        // closest vehicle within 150 m, never the one remembered before
        // the spawn.
        let settle: Vec<(u64, u8, u64, u64, u64, Option<SpawnSnap>)> = {
            let mut pending = SPAWN_SETTLE.lock().unwrap_or_else(|e| e.into_inner());
            let (ready, keep): (Vec<_>, Vec<_>) = pending
                .drain(..)
                .partition(|(at, _, _, _, _, _)| frame >= *at);
            *pending = keep;
            ready
        };
        for (_, tries, ignore, answer, model, snap) in settle {
            let snapped = (|| -> Result<Option<String>, String> {
                // SAFETY: as above; the player's place and way forward.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player".into());
                }
                let here = unsafe { self.native(GET_ENTITY_COORDS, &[me[0], me[1], 1]) }?;
                let (px, py, pz) = (
                    f32::from_bits(here[0] as u32),
                    f32::from_bits((here[0] >> 32) as u32),
                    f32::from_bits(here[1] as u32),
                );
                // No spot any more: the title's own spawn already puts
                // the vehicle on the ground a few metres off — the
                // settle's whole work is finding it, retiring earlier
                // spawns and waking its physics where it lies.
                let reach = self.spawn_reach(model);
                // The fresh vehicle: the spawn's answer when it names a
                // live entity near the player, else the closest within
                // 150 m that is not the one remembered before the spawn.
                let mut veh: Option<(u64, u64, &'static str)> = None;
                if answer != 0 {
                    log(&format!(
                        "update {frame}: spawn settle: trying the answer {answer:#x}"
                    ));
                    // SAFETY: as above; the answer tried as a reference.
                    if let Ok(exists) =
                        unsafe { self.native(DOES_ENTITY_EXIST, &[answer, 0]) }
                        && exists[0] != 0
                        // A stale or foreign answer can name anything:
                        // only a place near the player is taken, else
                        // the closest vehicle is tried instead.
                        && let Ok(at) =
                            unsafe { self.native(GET_ENTITY_COORDS, &[answer, 0, 1]) }
                    {
                        let (ax, ay, az) = (
                            f32::from_bits(at[0] as u32),
                            f32::from_bits((at[0] >> 32) as u32),
                            f32::from_bits(at[1] as u32),
                        );
                        let d2 = (ax - px).powi(2) + (ay - py).powi(2) + (az - pz).powi(2);
                        if ax.is_finite() && ay.is_finite() && az.is_finite() && d2 < 250.0 * 250.0
                        {
                            veh = Some((answer, 0, "the spawn's answer"));
                        }
                    }
                }
                if veh.is_none() {
                    let [xb, yb, zb] = [px, py, pz].map(f32::to_bits);
                    let pos = [u64::from(xb) | u64::from(yb) << 32, u64::from(zb)];
                    // SAFETY: as above; GET_CLOSEST_VEHICLE's place two
                    // slots, a radius, a model hash and flags. The model's
                    // key filters the search first (its Hash64 is the
                    // same murmur key the spawn cheats use); when that
                    // finds nothing — a hash-domain miss — the closest of
                    // any model is tried and proven by GET_ENTITY_MODEL,
                    // so traffic can still never be taken for the spawn.
                    for (filter, which) in
                        [(model, "the closest"), (0, "the closest, model proven")]
                    {
                        log(&format!(
                            "update {frame}: spawn settle: closest search ({which})"
                        ));
                        // SAFETY: as above.
                        let near = unsafe {
                            self.native(
                                GET_CLOSEST_VEHICLE,
                                &[pos[0], pos[1], 150.0f32.to_bits() as u64, filter, 0],
                            )
                        }?;
                        if near[0] == 0 || near[0] == ignore {
                            continue;
                        }
                        log(&format!(
                            "update {frame}: spawn settle: closest gave {:#x} {:#x}, proving model",
                            near[0], near[1]
                        ));
                        // SAFETY: as above; GET_ENTITY_MODEL's reference
                        // two slots, answering the model's key.
                        let proven = unsafe { self.native(ENTITY_MODEL, &[near[0], near[1]]) }?;
                        if proven[0] != model {
                            continue;
                        }
                        veh = Some((near[0], near[1], which));
                        break;
                    }
                    // The pool diff, last resort: the vehicle the call
                    // made is the slot that was free before it — found
                    // at any distance, past identical models the
                    // closest search cannot tell apart. It sees the
                    // slot the moment it fills — before the title has
                    // finished standing the entity up — so a fresh
                    // find waits a few frames: teleporting a
                    // half-made entity is what crashes the game.
                    if veh.is_none()
                        && let Some(s) = snap.as_ref()
                    {
                        log(&format!("update {frame}: spawn settle: pool diff search"));
                        if let Some((v0, v1)) = self.spawn_pool_find(s, model, ignore, px, py, pz) {
                            if frame < s.born + 16 {
                                return Err("the fresh spawn is still settling".into());
                            }
                            veh = Some((v0, v1, "the pool diff"));
                        }
                    }
                    if veh.is_none() {
                        return Err("no vehicle of the model near the player yet".into());
                    }
                }
                let (v0, v1, which) = veh.unwrap();
                log(&format!(
                    "update {frame}: spawn settle: vehicle {v0:#x} {v1:#x} ({which}) found"
                ));
                // The search proved the entity a moment ago, but the
                // title can retire it in between: touching a dead
                // reference is what takes the game down — check it is
                // still there first.
                let alive = unsafe { self.native(DOES_ENTITY_EXIST, &[v0, v1]) }
                    .map(|out| out[0] != 0)
                    .unwrap_or(false);
                if !alive {
                    return Err("the found vehicle was already gone".into());
                }
                let at = unsafe { self.native(GET_ENTITY_COORDS, &[v0, v1, 1]) }?;
                let (vx, vy, vz) = (
                    f32::from_bits(at[0] as u32),
                    f32::from_bits((at[0] >> 32) as u32),
                    f32::from_bits(at[1] as u32),
                );
                // No teleport: the vehicle stays where the title placed
                // it — earlier spawns near it are retired and its
                // physics wake is queued, nothing else.
                log(&format!(
                    "update {frame}: spawn settle: vehicle at {vx:.1} {vy:.1} {vz:.1} — left where the title placed it"
                ));
                // SAFETY: as above; every native they call was answered
                // before on this image.
                unsafe { self.retire_spawned([v0, v1], [vx, vy, vz], reach) };
                self.note_spawned([v0, v1], [vx, vy, vz], reach);
                unsafe { self.defer_wake([v0, v1], frame) };
                Ok(Some(format!(
                    "vehicle {v0:#x} {v1:#x} ({which}) physics queued"
                )))
            })();
            match snapped {
                Ok(Some(line)) => log(&format!("update {frame}: spawn settle: {line}")),
                Ok(None) => {}
                Err(why) => {
                    // No vehicle found yet: a few more tries, then the
                    // spawn is left as the title dropped it.
                    if tries > 1 {
                        SPAWN_SETTLE
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push((frame + 8, tries - 1, ignore, answer, model, snap));
                    } else {
                        log(&format!("update {frame}: spawn settle: {why}"));
                    }
                }
            }
        }
        // The safe settles of aircraft and boats: the cheat system's
        // completion global is polled — memory reads only — until the
        // title itself publishes the fresh vehicle's entity id there.
        // The id is validated and resolved through the title's own
        // tables, the entity's type, archetype and model key verified —
        // still memory only — and only then do the natives touch it.
        // Nothing enumerates the world's vehicles (the crash the big
        // models died to), nothing is timed by frames: the proof decides.
        {
            let jobs: Vec<SafeSettle> = {
                let mut pending = SAFE_SPAWN_SETTLE.lock().unwrap_or_else(|e| e.into_inner());
                pending.drain(..).collect()
            };
            let mut kept = Vec::with_capacity(jobs.len());
            for mut job in jobs {
                // The clock is a safety net against a spawn that never
                // completes, never a guess at construction time.
                if job.started.elapsed() > Duration::from_secs(10) {
                    log(&format!(
                        "update {frame}: safe settle: never proven in 10 s — walk stuck at [{}], checks at [{}], completion fired at {:?}, {} polls cost {:?} — the spawn is left as the title placed it",
                        job.last_step,
                        job.last_check,
                        job.completion_ms,
                        job.polls,
                        job.poll_cost
                    ));
                    continue;
                }
                let finished = (|| -> Result<bool, String> {
                    // The memory proof: the pool scan, the completion
                    // watch, the write storm's settling — all of it
                    // inside the probe, every transition already in
                    // the log.
                    let Some((entity, id)) = self.safe_settle_probe(&mut job, frame) else {
                        return Ok(false);
                    };
                    if !job.proven_logged {
                        job.proven_logged = true;
                        log(&format!(
                            "update {frame}: safe settle: entity {entity:#x} proven by memory (id {id:#x})"
                        ));
                    }
                    // SAFETY: as above; the entity passed the memory
                    // proof — right model, stable writes, the title's
                    // own completion fired — on this thread.
                    let guid = unsafe { self.entity_guid(entity) };
                    if guid == [0, 0] {
                        return Ok(false);
                    }
                    let (v0, v1) = (guid[0], guid[1]);
                    log(&format!(
                        "update {frame}: safe settle: vehicle {v0:#x} {v1:#x} (the title's completion) found"
                    ));
                    // The proof is fresh, but the title can retire the
                    // entity in between: checked before the first touch.
                    // SAFETY: as above; DOES_ENTITY_EXIST takes the slots.
                    let alive = unsafe { self.native(DOES_ENTITY_EXIST, &[v0, v1]) }
                        .map(|out| out[0] != 0)
                        .unwrap_or(false);
                    if !alive {
                        return Err("the proven vehicle was already gone".into());
                    }
                    // No teleport: the title's own spawn already places
                    // the vehicle on the ground a few metres off — the
                    // settle's whole remaining work is the retirement
                    // of earlier spawns and the physics. The position
                    // they work around is the vehicle's own.
                    // SAFETY: as above; GET_ENTITY_COORDS' two slots.
                    let at = unsafe { self.native(GET_ENTITY_COORDS, &[v0, v1, 1]) }?;
                    let (vx, vy, vz) = (
                        f32::from_bits(at[0] as u32),
                        f32::from_bits((at[0] >> 32) as u32),
                        f32::from_bits(at[1] as u32),
                    );
                    log(&format!(
                        "update {frame}: safe settle: vehicle at {vx:.1} {vy:.1} {vz:.1} — left where the title placed it"
                    ));
                    let reach = self.spawn_reach(job.model);
                    // SAFETY: as above; every native they call was
                    // answered before on this image.
                    unsafe { self.retire_spawned([v0, v1], [vx, vy, vz], reach) };
                    self.note_spawned([v0, v1], [vx, vy, vz], reach);
                    unsafe { self.defer_wake([v0, v1], frame) };
                    log(&format!(
                        "update {frame}: safe settle: vehicle {v0:#x} {v1:#x} physics queued"
                    ));
                    Ok(true)
                })();
                match finished {
                    Ok(true) => {
                        // The full picture of one safe settle: how long
                        // the spawn took end to end, how long the title
                        // itself took to build the vehicle, and what
                        // the watching cost — the proof that memory
                        // reads are close to free next to the natives
                        // the old settle spent per retry.
                        log(&format!(
                            "update {frame}: safe settle: done — {} ms end to end (construction {} ms), {} polls cost {:?} of memory reads",
                            job.started.elapsed().as_millis(),
                            job.completion_ms
                                .map(|ms| ms.to_string())
                                .unwrap_or_else(|| "?".into()),
                            job.polls,
                            job.poll_cost
                        ));
                    }
                    Ok(false) => kept.push(job),
                    Err(why) => {
                        log(&format!("update {frame}: safe settle: {why}"));
                        kept.push(job);
                    }
                }
            }
            // Drained at the top of this same-threaded pass: nothing
            // pushed in between, the survivors go back as they are.
            *SAFE_SPAWN_SETTLE.lock().unwrap_or_else(|e| e.into_inner()) = kept;
        }
        // The deferred physics wakes: a vehicle settled frozen some 15
        // frames ago is unfrozen now the area has streamed it in — a
        // dead reference (the title retired it in between) is dropped,
        // never woken.
        {
            let due: Vec<[u64; 2]> = {
                let mut wakes = SPAWN_WAKE.lock().unwrap_or_else(|e| e.into_inner());
                let (ready, keep): (Vec<_>, Vec<_>) =
                    wakes.drain(..).partition(|(at, _)| frame >= *at);
                *wakes = keep;
                ready.into_iter().map(|(_, veh)| veh).collect()
            };
            for veh in due {
                // SAFETY: as above; DOES_ENTITY_EXIST before the wake's
                // natives touch the reference.
                let alive = unsafe { self.native(DOES_ENTITY_EXIST, &[veh[0], veh[1]]) }
                    .map(|out| out[0] != 0)
                    .unwrap_or(false);
                if alive {
                    // SAFETY: as above; the wake's natives were answered
                    // before on this image.
                    unsafe { self.wake_vehicle(veh) };
                }
            }
        }
        // The spawn-inside retries: a fresh vehicle that refused the
        // warp is asked again for a handful of frames — Kerosene waits
        // up to twenty. A player already inside (or gone) ends the
        // watch; a dead vehicle drops with it.
        {
            let due: Vec<([u64; 2], u32)> = {
                let mut seats = SPAWN_SEAT.lock().unwrap_or_else(|e| e.into_inner());
                let (ready, keep): (Vec<_>, Vec<_>) =
                    seats.drain(..).partition(|(at, _, _)| frame >= *at);
                *seats = keep;
                ready.into_iter().map(|(_, veh, left)| (veh, left)).collect()
            };
            for (veh, left) in due {
                // SAFETY: as above; every native of the retry answered
                // before on this image.
                unsafe {
                let Some(me) = self.native(PLAYER_PED_ID, &[]).ok().filter(|r| r[0] != 0) else {
                    continue;
                };
                let in_this = self
                    .native(GET_VEHICLE_PED_IS_IN, &[me[0], me[1], 0])
                    .map(|out| out[0] == veh[0] && out[1] == veh[1])
                    .unwrap_or(false);
                if in_this {
                    continue;
                }
                let alive = self
                    .native(DOES_ENTITY_EXIST, &[veh[0], veh[1]])
                    .map(|out| out[0] != 0)
                    .unwrap_or(false);
                if !alive {
                    continue;
                }
                // SAFETY: as above; ped, vehicle, seat -1 (driver).
                let _ = self.native(
                    SET_PED_INTO_VEHICLE,
                    &[me[0], me[1], veh[0], veh[1], (-1i64) as u64],
                );
                if left > 1 {
                    SPAWN_SEAT
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push((frame + 4, veh, left - 1));
                }
                }
            }
        }
        // The fog reveal's drip: the table's 200 cells a tick, sent
        // as batches until the queued grid is all asked — one FoW
        // layer's pass at a time, the updates gate kept open for the
        // whole drip.
        {
            let mut reveal = REVEAL.lock().unwrap_or_else(|e| e.into_inner());
            let mut finished = None;
            if let Some(pass) = reveal.passes.front_mut() {
                // The updates gate opens once per pass, not every
                // frame: `done` is still 0 only before the first
                // batch lands.
                if pass.done == 0 {
                    // SAFETY: forwarded from this function's contract;
                    // the toggle and this pass's layer hash.
                    let _ = unsafe { self.native(SET_MINIMAP_FOW_SHOULD_UPDATE, &[1, pass.layer]) };
                }
                // The table's pace: 200 cells a tick — the drip goes
                // the same count a frame.
                let mut batch = Vec::with_capacity(200);
                for _ in 0..200 {
                    match pass.points.pop_front() {
                        Some(p) => batch.push(p),
                        None => break,
                    }
                }
                for (pos, z) in batch {
                    // The table's skip: a cell the fog already shows
                    // is not asked again — most of the grid is open
                    // on a repeat reveal, and the skip is what keeps
                    // those fast.
                    if self.natives.find(GET_MINIMAP_IS_FOW_REVEALED).is_some() {
                        // SAFETY: forwarded from this function's
                        // contract; same argument shape as the reveal.
                        let open = unsafe {
                            self.native(GET_MINIMAP_IS_FOW_REVEALED, &[pos, z, pass.layer])
                        }
                        .map(|out| out.first().copied().unwrap_or(0) != 0)
                        .unwrap_or(false);
                        if open {
                            pass.done += 1;
                            continue;
                        }
                    }
                    // SAFETY: forwarded from this function's contract;
                    // the reveal's pos two slots and the FoW layer hash.
                    match unsafe {
                        self.native(SET_MINIMAP_FOW_REVEAL_COORDINATE, &[pos, z, pass.layer])
                    } {
                        Ok(_) => pass.done += 1,
                        Err(_) => pass.failed += 1,
                    }
                }
                if pass.points.is_empty() {
                    finished = Some((pass.layer, pass.label, pass.done, pass.total, pass.failed));
                }
            }
            if let Some((layer, label, done, total, failed)) = finished {
                reveal.passes.pop_front();
                log(&format!(
                    "update {frame}: fog pass {label} (layer {layer:#x}): {done} of {total} points, {failed} failed"
                ));
                if reveal.passes.is_empty() {
                    log(&format!(
                        "update {frame}: map reveal done: every layer tried"
                    ));
                }
            }
        }
        });
        timed!(REGION_KEEPERS, if CLOCK_SYNC.load(Ordering::Relaxed) && self.sites.has(CLOCK_SITES) {
            let (hour, minute, second) = local_time();
            if self
                .clock()
                .is_some_and(|(h, m, _)| (h, m) != (hour, minute))
            {
                // SAFETY: forwarded from this function's contract.
                let _ = unsafe {
                    self.perform(
                        &Request::Time {
                            hour,
                            minute,
                            second,
                        },
                        frame,
                    )
                };
            }
        });
        // A teleport whose spot gave no height (z = 0): set the ped back
        // on the ground once the area has had time to stream in; the
        // ground takes a few tries when the spot is far off.
        timed!(REGION_MOVEMENT, {
        let snap = SNAP_AT.load(Ordering::Relaxed);
        if snap != 0 && frame >= snap {
            SNAP_AT.store(0, Ordering::Relaxed);
            let left = SNAP_LEFT.load(Ordering::Relaxed);
            if left > 1 {
                SNAP_LEFT.store(left - 1, Ordering::Relaxed);
                SNAP_AT.store(frame + 45, Ordering::Relaxed);
            }
            // The ground again: the spot's collision has had time to
            // stream in, so the query that failed at teleport time can
            // hit now and set the ped down exactly.
            let xy = *SNAP_XY.lock().unwrap_or_else(|e| e.into_inner());
            let mut landed = false;
            if let Some((x, y)) = xy {
                // The area keeps streaming in while the retries run:
                // the collision and a scene sphere are asked for again
                // at every attempt, not only once at teleport time.
                let [xb0, yb0, zb0] = [x, y, 0.0].map(f32::to_bits);
                let spot = [u64::from(xb0) | u64::from(yb0) << 32, u64::from(zb0)];
                // SAFETY: forwarded from this function's contract; both
                // take the place's two slots.
                let _ = unsafe { self.native(REQUEST_COLLISION_AT_COORD, &spot) };
                let _ = unsafe {
                    self.native(
                        LOAD_SCENE_START_SPHERE,
                        &[spot[0], spot[1], 500.0f32.to_bits() as u64, 0],
                    )
                };
                let [xb, yb, _] = [x, y, 0.0].map(f32::to_bits);
                let mut ground = Out([0u64; 2]);
                let mut normal = Out([0u64; 2]);
                let args = [
                    u64::from(xb) | u64::from(yb) << 32,
                    3000.0f32.to_bits() as u64,
                    std::ptr::from_mut(&mut ground).cast::<u8>() as usize as u64,
                    std::ptr::from_mut(&mut normal).cast::<u8>() as usize as u64,
                ];
                // SAFETY: forwarded from this function's contract; the
                // native writes two Vector3s through the two pointers.
                let gz = unsafe { self.native(GET_GROUND_Z_AND_NORMAL, &args) }
                    .ok()
                    .filter(|out| out[0] != 0)
                    .map(|_| f32::from_bits(ground[1] as u32))
                    // Exact 0.0 is the failed query's leftover, never a
                    // ground — the retry keeps going instead.
                    .filter(|g| g.is_finite() && g.abs() > 0.01 && g.abs() < 1.0e5);
                if let Some(gz) = gz {
                    // SAFETY: as above; the ped's two slots and the
                    // place's, as the teleport writes them.
                    if let Ok(me) = unsafe { self.native(PLAYER_PED_ID, &[]) }
                        && me[0] != 0
                    {
                        let [xa, ya, za] = [x, y, gz + 0.5].map(f32::to_bits);
                        let place = [u64::from(xa) | u64::from(ya) << 32, u64::from(za)];
                        // SAFETY: as above; SET_ENTITY_COORDS' nine slots.
                        let _ = unsafe {
                            self.native(
                                SET_ENTITY_COORDS,
                                &[me[0], me[1], place[0], place[1], 0, 0, 0, 1, 0],
                            )
                        };
                        landed = true;
                        log(&format!(
                            "update {frame}: ground snap set the ped at z {gz:.1}"
                        ));
                    }
                }
            }
            if !landed {
                // SAFETY: forwarded from this function's contract.
                if let Err(why) = unsafe {
                    self.perform(
                        &Request::NativeOn {
                            target: NativeTarget::Ped,
                            hash: PLACE_ENTITY_ON_GROUND_PROPERLY,
                            args: vec![1],
                        },
                        frame,
                    )
                } {
                    log(&format!("update {frame}: ground snap: {why}"));
                }
            }
            if left <= 1 {
                *SNAP_XY.lock().unwrap_or_else(|e| e.into_inner()) = None;
                // SAFETY: as above; the scene load is let go.
                let _ = unsafe { self.native(LOAD_SCENE_STOP, &[]) };
            }
        }
        let mut warp = WARP.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((to, left)) = *warp {
            let mut bytes = [0u8; 12];
            for (i, v) in to.iter().enumerate() {
                bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            let written = self
                .ped()
                .is_some_and(|ped| mem::write(ped + places::ENTITY_POSITION_AT, &bytes));
            if left <= 1 || !written {
                log(&format!(
                    "update {frame}: position write ended (written {written}); the ped is at {:?}",
                    self.position()
                ));
                *warp = None;
            } else {
                *warp = Some((to, left - 1));
            }
        }
        });
    }
}

fn warp_allowed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("CPTNTRAINER_GAME_ACTIONS_WARP").is_some_and(|v| v == "1"))
}

/// Whether the title's thread has something of ours to do this frame.
fn work_waits(frame: u64) -> bool {
    // The shutdown's drain outranks the trainer's switch: uninject turns
    // the switch off before it asks, and the kept-up cheats still owe the
    // title their off calls.
    if FLAGS_DRAIN.load(Ordering::Relaxed) {
        return true;
    }
    // The trainer's switch off: nothing is deferred, so the title pays
    // nothing for us.
    if !crate::trainer_enabled() {
        return false;
    }
    // Never waits for the menu's thread: a queue it holds now is looked at
    // next frame.
    let asked = QUEUE.try_lock().is_ok_and(|q| !q.is_empty());
    // Once the world is there, every frame: each toy watches its own
    // switch, and a gate that had to name them all left the ones it
    // forgot (the fun guns among them) asleep unless something else
    // happened to be on.
    asked
        || WORLD_REACHED.load(Ordering::Relaxed)
        // The shutdown's drain must run even with nothing else pending.
        || FLAGS_DRAIN.load(Ordering::Relaxed)
        || SAMPLE.load(Ordering::Relaxed)
        || WARP.try_lock().is_ok_and(|w| w.is_some())
        // What is kept up is looked at twice a second or so.
        || (frame.is_multiple_of(30) && (NEVER_WANTED.load(Ordering::Relaxed) || CLOCK_SYNC.load(Ordering::Relaxed) || WANTED_CAP.load(Ordering::Relaxed) >= 0 || CAP_WAS.load(Ordering::Relaxed) >= 0))
        || (GOD.load(Ordering::Relaxed) && frame >= GOD_AT.load(Ordering::Relaxed) + GOD_EVERY)
        || SNAP_AT.load(Ordering::Relaxed) != 0
        || (FLAGS_ANY.load(Ordering::Relaxed) && frame >= FLAGS_AT.load(Ordering::Relaxed) + GOD_EVERY)
        // The hidden body's follow: never a blocking lock on the
        // title's frame — a contended try only skips to the next one,
        // and the follow's own clock does not advance meanwhile.
        || (frame >= SWAP_FOLLOW_AT.load(Ordering::Relaxed) + GOD_EVERY
            && SWAP_ORIGINAL.try_lock().is_ok_and(|o| o.is_some()))
        // Weapons anywhere re-asserts every update while on (CptnMath's
        // ARMED is not sticky) — the wake cannot wait for the flags' minute.
        || FLAGS_ON
            .try_lock()
            .is_ok_and(|on| on.contains("weapons.anywhere"))
        // No traffic's densities are "this frame" natives: every update.
        || NO_TRAFFIC.load(Ordering::Relaxed)
        // Clear area's continuous sweep runs twice a second while on.
        || CLEAR_LOOP.load(Ordering::Relaxed)
        || (WORLD_ON.load(Ordering::Relaxed) && crate::is_open() && frame >= WORLD_AT.load(Ordering::Relaxed) + WORLD_EVERY)
        // The spooner: its requests, its creations in flight and its
        // editor each need the loop up on their own.
        || crate::spooner::editor_on()
        || EDITOR_ENGAGED.load(Ordering::Relaxed)
        || OBJ_SPAWN_JOBS.try_lock().is_ok_and(|j| !j.is_empty())
        || !LOAD_QUEUE.try_lock().is_ok_and(|q| q.is_empty())
        // A spawn's clean-up is due, or the clock is frozen on its hour.
        || SPAWN_CLEAN.try_lock().is_ok_and(|c| !c.is_empty())
        || SPAWN_SETTLE.try_lock().is_ok_and(|c| !c.is_empty())
        || SPAWN_WAKE.try_lock().is_ok_and(|c| !c.is_empty())
        || REVEAL.try_lock().is_ok_and(|r| !r.passes.is_empty())
        // The CE ports' kept-up states: the weapon damage multiplier
        // polls the weapon in hand, slow motion re-asserts the scale.
        || WPN_DMG_ON.load(Ordering::Relaxed)
        || WPN_DMG_LAST.load(Ordering::Relaxed) != 0
        || SLOWMO_ON.load(Ordering::Relaxed)
        || SKIP_CUTSCENES.load(Ordering::Relaxed)
        || HIDE_HUD.load(Ordering::Relaxed)
        || NO_BARS.load(Ordering::Relaxed)
        || FAST_RUN.load(Ordering::Relaxed)
        || RUN_HELD.try_lock().is_ok_and(|h| h.is_some())
        || SPEEDO_MODE.load(Ordering::Relaxed) != 0
        || ESP_MODE.load(Ordering::Relaxed) != 0
        || SUPER_STRENGTH.load(Ordering::Relaxed)
        || FAIL_SKIP.load(Ordering::Relaxed)
        || RIOT_ON.load(Ordering::Relaxed)
        || RIOTERS.try_lock().is_ok_and(|r| !r.is_empty())
        || SPAWN_JOBS.try_lock().is_ok_and(|j| !j.is_empty())
        || NITRO.load(Ordering::Relaxed)
        || CLOCK_FREEZE.try_lock().is_ok_and(|c| c.is_some())
        // The vehicle rows' keeps, each mirrored on its keeper's own
        // cadence: without them a standalone one of these toggles never
        // woke the loop at all, and only worked while something else
        // happened to keep it up. Engine power is every frame — the
        // title's cheat scale does not hold from one frame to the next;
        // the cap, the fuel and the key twice a second; the car care
        // every four frames; the drift fit every fifteen.
        || BOOST_MULT.load(Ordering::Relaxed) != 1.0f32.to_bits() as usize
        || BOOST_KEPT.load(Ordering::Relaxed) != BOOST_MULT.load(Ordering::Relaxed)
        || (frame.is_multiple_of(30)
            && (TOP_SPEED_MULT.load(Ordering::Relaxed) != 1.0f32.to_bits() as usize
                || TOP_SPEED_KEPT.load(Ordering::Relaxed) != TOP_SPEED_MULT.load(Ordering::Relaxed)))
        // The presence's snapshot, on its own slow cadence.
        || (crate::discord::on() && frame.is_multiple_of(300))
        || (frame.is_multiple_of(30) && FUEL_KEEP.load(Ordering::Relaxed))
        || (frame.is_multiple_of(30) && NO_KEY.load(Ordering::Relaxed))
        || (frame.is_multiple_of(4)
            && (CAR_FIX_ON.load(Ordering::Relaxed)
                || CAR_CLEAN_ON.load(Ordering::Relaxed)
                || FLAGS_ON
                    .try_lock()
                    .is_ok_and(|on| on.contains("vehicle.god"))))
        || (frame.is_multiple_of(15) && DRIFT_ON.load(Ordering::Relaxed))
        // The freecam's flight moves every frame while on, and a
        // teardown in flight owes the title its restoration writes.
        || FREECAM_ON.load(Ordering::Relaxed)
        || FREECAM_ENGAGED.load(Ordering::Relaxed)
        // The same mirrors for the older keeps: the fly, the
        // story-killable sweep, the no vignette.
        || ((FLY_ON.load(Ordering::Relaxed) || FLY_PINNED.load(Ordering::Relaxed))
            && frame.is_multiple_of(2))
        || ((KILLABLE_ON.load(Ordering::Relaxed)
            || KILLABLE_LIST.try_lock().is_ok_and(|k| !k.is_empty()))
            && frame.is_multiple_of(120))
        || (VIGNETTE_OFF.load(Ordering::Relaxed) && frame.is_multiple_of(240))
        // The CptnTrainer ports' asynchronous work: noclip moves every
        // update, and the cash/weapon/criminal grants advance per frame.
        || NOCLIP.load(Ordering::Relaxed)
        || CASH.try_lock().is_ok_and(|c| c.is_some())
        || VEHICLE_SPAWN.try_lock().is_ok_and(|s| s.is_some())
        || WEAPON_ACQ.try_lock().is_ok_and(|w| w.is_some())
        || CRIMINAL_RECORDS.try_lock().is_ok_and(|r| r.iter().any(|x| x.is_some()))
        // A saved body must wake the deferred worker after injection,
        // even when the player left every toggle off. Check once a second.
        || (frame.is_multiple_of(60)
            && RESTORE_AT.load(Ordering::Relaxed) != u64::MAX
            && BODY_SAVED.try_lock().is_ok_and(|body| body.is_some()))
        // The pins' boot restore: owed until it has drained — one cheap
        // ped probe a frame while the title still loads, never a block.
        || PINS_DUE.load(Ordering::Relaxed)
        // The locked pins' keeper on its slow cadence: a cycle is due,
        // or one is still dripping its rows.
        || (crate::pins::has_locked()
            && frame >= PINS_KEEP_LAST.load(Ordering::Relaxed) + PINS_KEEP_EVERY)
        || PINS_KEEP_ROWS.try_lock().is_ok_and(|r| !r.is_empty())
}

/// How many of the title's updates apart god mode is given to the player
/// again while it is on.
const GOD_EVERY: u64 = 60;
/// The frame the hidden original body last followed the player.
static SWAP_FOLLOW_AT: AtomicU64 = AtomicU64::new(0);

/// The title's update step calls this in place of its cheat input
/// function.
/// Adds one measured region's nanoseconds to the window: the deferred
/// work's, the script jobs'. Relaxed throughout — a torn sample moves
/// a display digit, nothing else.
pub(super) fn cost_add(nanos: u64) {
    COST_ACCUM.fetch_add(nanos, Ordering::Relaxed);
    COST_PEAK.fetch_max(nanos, Ordering::Relaxed);
}

/// The regions the details panel breaks the trainer's cost into, in
/// their row order. `Requests` is the queue's drain — the spawns,
/// teleports and applies, the headline acts (the pins' writes land
/// there too, going through the same ask). `Jobs` is the script
/// threads' queue, measured on their own thread. `Samples` is the
/// menu's probes — the money, bank and wanted reads shown on its
/// rows. `Presence` is the Discord rich-presence publish. What is
/// not inside any region — the loop's own gates and atomics — is
/// shown by the panel as the computed `Other` remainder row.
pub(crate) const REGION_NAMES: [&str; 11] = [
    "Requests", "Machines", "Keepers", "Pins", "Movement", "Speedo", "ESP", "World", "Jobs",
    "Samples", "Presence",
];
pub(crate) const REGION_COUNT: usize = 11;
const REGION_REQUESTS: usize = 0;
const REGION_MACHINES: usize = 1;
const REGION_KEEPERS: usize = 2;
const REGION_PINS: usize = 3;
const REGION_MOVEMENT: usize = 4;
const REGION_SPEEDO: usize = 5;
const REGION_ESP: usize = 6;
const REGION_WORLD: usize = 7;
pub(super) const REGION_JOBS: usize = 8;
const REGION_SAMPLES: usize = 9;
const REGION_PRESENCE: usize = 10;
static REGION_ACCUM: [AtomicU64; REGION_COUNT] = [const { AtomicU64::new(0) }; REGION_COUNT];
static REGION_PEAK: [AtomicU64; REGION_COUNT] = [const { AtomicU64::new(0) }; REGION_COUNT];
static REGION_AVG_OUT: [AtomicU64; REGION_COUNT] = [const { AtomicU64::new(0) }; REGION_COUNT];
static REGION_PEAK_OUT: [AtomicU64; REGION_COUNT] = [const { AtomicU64::new(0) }; REGION_COUNT];

/// One region's nanoseconds into the window — same window and publish
/// as the aggregate's.
pub(super) fn region_add(region: usize, nanos: u64) {
    REGION_ACCUM[region].fetch_add(nanos, Ordering::Relaxed);
    REGION_PEAK[region].fetch_max(nanos, Ordering::Relaxed);
}

/// The published per-region averages and peaks, nanoseconds — the
/// details panel's breakdown rows.
pub(crate) fn trainer_cost_regions() -> [(u64, u64); REGION_COUNT] {
    let mut out = [(0u64, 0u64); REGION_COUNT];
    for (i, row) in out.iter_mut().enumerate() {
        *row = (
            REGION_AVG_OUT[i].load(Ordering::Relaxed),
            REGION_PEAK_OUT[i].load(Ordering::Relaxed),
        );
    }
    out
}


/// The published pair the details panel shows: the trainer's average
/// cost of a frame over the last window, and the largest single
/// region in it, nanoseconds.
pub(crate) fn trainer_cost() -> (u64, u64) {
    (
        COST_AVG.load(Ordering::Relaxed),
        COST_PEAK_SHOWN.load(Ordering::Relaxed),
    )
}

/// Once a window — sixty frames — the accumulation becomes the
/// published pair and the window starts over. Runs in the hook itself,
/// so an idle trainer still publishes its zero.
fn cost_publish(frame: u64) {
    if frame.is_multiple_of(60) {
        let accum = COST_ACCUM.swap(0, Ordering::Relaxed);
        let peak = COST_PEAK.swap(0, Ordering::Relaxed);
        COST_AVG.store(accum / 60, Ordering::Relaxed);
        COST_PEAK_SHOWN.store(peak, Ordering::Relaxed);
        for i in 0..REGION_COUNT {
            let accum = REGION_ACCUM[i].swap(0, Ordering::Relaxed);
            let peak = REGION_PEAK[i].swap(0, Ordering::Relaxed);
            REGION_AVG_OUT[i].store(accum / 60, Ordering::Relaxed);
            REGION_PEAK_OUT[i].store(peak, Ordering::Relaxed);
        }
    }
}

pub(super) extern "win64" fn frame_hook() {
    // Counted from the first instruction: the unload outwaits every
    // thread inside before the module may unmap.
    let _activity = HookActivity::enter();
    let Some(game) = GAME.get() else { return };
    // SAFETY: the title's own function, called where the title called it,
    // with what it takes: nothing.
    unsafe { (game.cheats_update)() };
    let frame = FRAMES.fetch_add(1, Ordering::Relaxed) + 1;
    cost_publish(frame);
    crate::crashguard::tick();
    // The title's update step is its frame: the FPS panel counts it.
    if BROKEN.load(Ordering::Relaxed) || quit_requested() || !work_waits(frame) {
        return;
    }
    HOOK_THREAD.store(thread_id(), Ordering::Relaxed);
    // The closure's words must point into the never-freed page: the
    // title's queue may hold the entry past our unload, so module code
    // is never an acceptable fallback — without the page there is
    // simply no deferred work this frame (the allocation failing is a
    // once-in-a-process event, logged once).
    let page = closure_page();
    if page == 0 {
        static NO_PAGE_LOGGED: AtomicBool = AtomicBool::new(false);
        if !NO_PAGE_LOGGED.swap(true, Ordering::Relaxed) {
            log("frame: no closure page — the trainer's deferred work stays off");
        }
        return;
    }
    // SAFETY: the trampolines are executable code of ours, made for
    // exactly these signatures.
    let closure = unsafe {
        Closure {
            data: TICKET.as_ptr().cast(),
            call: std::mem::transmute::<usize, unsafe extern "win64" fn(*mut u32)>(
                page + CLOSURE_CALL,
            ),
            copy: std::mem::transmute::<usize, unsafe extern "win64" fn(*mut u32, *const u32)>(
                page + CLOSURE_COPY,
            ),
            drop: std::mem::transmute::<usize, unsafe extern "win64" fn(*mut u32)>(
                page + CLOSURE_DROP,
            ),
        }
    };
    IN_HOOK.store(true, Ordering::Relaxed);
    // SAFETY: the title's deferred call, as its cheat input function calls
    // it for a typed cheat: the cheats' queue and a closure of four words,
    // which it copies before it returns.
    unsafe { (game.defer)(places::CHEAT_QUEUE, &closure) };
    IN_HOOK.store(false, Ordering::Relaxed);
}

/// What the title's queue calls: at once when the thread is not inside a
/// parallel update, else at the queue's next point of rest.
unsafe extern "win64" fn deferred(_ticket: *mut u32) {
    // Counted like the frame hook: a queued entry already running when
    // the unload begins must leave before the module unmaps.
    let _activity = HookActivity::enter();
    if quit_requested() {
        return;
    }
    let Some(game) = GAME.get() else { return };
    if IN_HOOK.load(Ordering::Relaxed) {
        RAN_AT_ONCE.fetch_add(1, Ordering::Relaxed);
    } else {
        RAN_LATER.fetch_add(1, Ordering::Relaxed);
    }
    WORK_THREAD.store(thread_id(), Ordering::Relaxed);
    let frame = FRAMES.load(Ordering::Relaxed);
    // The trainer's work stays on the title's own thread, where it was
    // written: a script thread calling the title's cheat dispatcher took
    // the game down. Only what needs a script behind it goes to one
    // (`script_side` and the posted jobs).
    // Timed for the details panel's Trainer row: this and the script
    // jobs are the whole of what the trainer costs the title's threads.
    let start = std::time::Instant::now();
    run_work(game, frame);
    cost_add(start.elapsed().as_nanos() as u64);
    if !BROKEN.load(Ordering::Relaxed)
        && crate::trainer_enabled()
        && scriptthread::open()
        && !SCRIPT_SIDE_POSTED.swap(true, Ordering::Relaxed)
    {
        scriptthread::post(Want::Home, move |_| {
            SCRIPT_SIDE_POSTED.store(false, Ordering::Relaxed);
            let _activity = HookActivity::enter();
            if !quit_requested()
                && !BROKEN.load(Ordering::Relaxed)
                && let Some(game) = GAME.get()
                && let Err(panic) =
                    catch_unwind(AssertUnwindSafe(|| unsafe { game.script_side(frame) }))
            {
                BROKEN.store(true, Ordering::Relaxed);
                log(&format!("script side panicked: {}", panic_text(&*panic)));
            }
        });
    } else if frame.is_multiple_of(600) {
        // A job no thread took was dropped after ten seconds: ask again.
        SCRIPT_SIDE_POSTED.store(false, Ordering::Relaxed);
    }
}

/// One script-side job in the queue at a time.
static SCRIPT_SIDE_POSTED: AtomicBool = AtomicBool::new(false);

fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "non-string panic".into())
}

fn run_work(game: &Game, frame: u64) {
    // SAFETY: on the title's thread, from the deferred call.
    if let Err(panic) = catch_unwind(AssertUnwindSafe(|| unsafe { game.work(frame) })) {
        BROKEN.store(true, Ordering::Relaxed);
        log(&format!("work panicked: {}", panic_text(&*panic)));
        eprintln!(
            "CptnTrainer: game actions: the trainer's work in the title failed; nothing more is done there"
        );
    }
}

fn ask(request: Request) {
    if !crate::trainer_enabled() {
        return;
    }
    QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(request);
}

/// Where the player's ped is, when the game actions are on and there is
/// one: its place in the world when the natives for it were found (read on
/// the title's thread, the last one read; `None` until then), as the
/// teleport takes it; else the place as the ped keeps it (the title's own
/// global, which its own position function reads). Never one of them for
/// the other.
pub fn position() -> Option<[f32; 3]> {
    if !crate::trainer_enabled() {
        return None;
    }
    let game = GAME.get()?;
    if WORLD_ON.load(Ordering::Relaxed) {
        return *WORLD.lock().unwrap_or_else(|e| e.into_inner());
    }
    game.position()
}

/// The horizontal direction the ped faces, as a unit vector.
pub fn heading() -> Option<[f32; 2]> {
    if !crate::trainer_enabled() {
        return None;
    }
    let v = GAME.get()?.forward()?;
    let len = (v[0] * v[0] + v[1] * v[1]).sqrt();
    (len > 1.0e-3).then(|| [v[0] / len, v[1] / len])
}

/// A teleport through the game actions: the title's own (SET_ENTITY_COORDS)
/// when its natives were found, else the experiment of writing the ped's
/// position (`CPTNTRAINER_GAME_ACTIONS_WARP=1`); `None` when neither can be
/// done.
pub fn warp(to: [f32; 3], hold_ms: u32) -> Option<Result<String, String>> {
    if !crate::trainer_enabled() {
        return None;
    }
    let game = GAME.get()?;
    if [PLAYER_PED_ID, SET_ENTITY_COORDS]
        .iter()
        .all(|&hash| game.natives.find(hash).is_some())
    {
        return Some(game.ready(&[], true).map(|()| {
            ask(Request::Teleport { to });
            format!(
                "asked the title to set the player at ({:.1}, {:.1}, {:.1})",
                to[0], to[1], to[2]
            )
        }));
    }
    if !warp_allowed() {
        return None;
    }
    Some(game.ready(&[Site::PlayerPed], true).map(|()| {
        // About 30 updates a second.
        ask(Request::Warp { to, relative: false, frames: (hold_ms / 33).clamp(1, 600) });
        format!("asked the title's thread to write the ped's position ({:.1}, {:.1}, {:.1}); an experiment", to[0], to[1], to[2])
    }))
}

/// The reason every game item gives while the trainer's switch is off.
const TRAINER_OFF: &str =
    "The trainer is off: Settings > Trainer actions, or CPTNTRAINER_TRAINER=OFF.";

fn available(id: &str) -> Option<Result<(), String>> {
    if !crate::trainer_enabled() {
        return Some(Err(TRAINER_OFF.into()));
    }
    let game = GAME.get()?;
    let answer = match id {
        "player.heal" => game.ready(CHEAT_SITES, true),
        "player.god" => game.ready(&[], true).and_then(|()| {
            [PLAYER_PED_ID, SET_ENTITY_INVINCIBLE]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                .then_some(())
                .ok_or_else(|| {
                    "Not in this executable: the title's natives for it were not found.".to_owned()
                })
        }),
        id if SPAWNS.contains(&id) => game.ready(CHEAT_SITES, true),
        "player.wanted" | "player.clear_wanted" | "player.never_wanted" => {
            game.ready(WANTED_SITES, true)
        }
        id if CRASHED.contains(&id) => Err("Disabled: it crashes the game on this build.".into()),
        id if flag(id).is_some() || ONESHOTS.contains(&id) => {
            game.ready(&[], true).and_then(|()| natives_found(game, id))
        }
        // The money rows never scan on render: the item is always
        // pressable and the (heavy) memory search runs only when the
        // command is applied — see the apply arms below.
        "player.cash" | "player.bank" => Ok(()),
        // The body shape rows never gate on the feature check either:
        // the keeper's lock message answers the first actual use.
        "player.bodyfat" | "player.bodymuscle" | "player.bodyreset" if BODY_SHAPING => Ok(()),
        id if BODY_SHAPING && id.starts_with("player.bodyctl.") => Ok(()),
        "player.bodyfat" | "player.bodymuscle" | "player.bodyreset" => Err(NO_BODY_SHAPING.into()),
        id if id.starts_with("player.bodyctl.") => Err(NO_BODY_SHAPING.into()),
        // The Give Item money rows are technique probes: each reports
        // its own misses when pressed, so nothing greys out up front.
        id if id.starts_with("give.") => Ok(()),
        "player.money" => [SET_PED_MONEY, GET_PED_MONEY, PLAYER_PED_ID]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            }),
        // Same for the legacy live-vehicle cleanup id; it only needs the
        // player's side and does not edit a saved garage record.
        "vehicle.remove_tracer" => [PLAYER_PED_ID, GET_ENTITY_COORDS]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            }),
        "vehicle.fuel" => [
            SET_MIN_FUEL_LEVEL,
            SET_PETROL_LEVEL_FRACTION,
            SET_NITROUS_LEVEL,
            GET_PLAYERS_LAST_VEHICLE,
        ]
        .iter()
        .all(|&hash| game.natives.find(hash).is_some())
        .then_some(())
        .ok_or_else(|| {
            "Not in this executable: the title's natives for it were not found.".to_owned()
        }),
        "vehicle.nitro" => [VEHICLE_MOD_ADD, SET_NITROUS_LEVEL, GET_PLAYERS_LAST_VEHICLE]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            }),
        "vehicle.no_key" => [
            SET_VEHICLE_DOORS_LOCKED,
            IMMOBILIZER_A,
            IMMOBILIZER_B,
            GET_PLAYERS_LAST_VEHICLE,
        ]
        .iter()
        .all(|&hash| game.natives.find(hash).is_some())
        .then_some(())
        .ok_or_else(|| {
            "Not in this executable: the title's natives for it were not found.".to_owned()
        }),
        "teleport.waypoint" => [
            IS_WAYPOINT_ACTIVE,
            GET_ACTIVE_WAYPOINT_COORDS,
            PLAYER_PED_ID,
            SET_ENTITY_COORDS,
        ]
        .iter()
        .all(|&hash| game.natives.find(hash).is_some())
        .then_some(())
        .ok_or_else(|| {
            "Not in this executable: the title's natives for it were not found.".to_owned()
        }),
        "spawn.cheat" | "spawn.sanchez" => game.ready(CHEAT_SITES, true),
        id if id.starts_with("spawn.model.") => game.ready(CHEAT_SITES, true),
        "display.no_vignette" => [ANIMPOSTFX_GET_STACKHASH, SET_ANIMPOSTFX_STRENGTH]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            }),
        "world.no_traffic" => [
            SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
            SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
            SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
        ]
        .iter()
        .all(|&hash| game.natives.find(hash).is_some())
        .then_some(())
        .ok_or_else(|| {
            "Not in this executable: the title's natives for it were not found.".to_owned()
        }),
        "time.hour" | "time.forward" | "time.back" | "time.system" => {
            game.ready(CLOCK_SITES, false)
        }
        "time.paused" => game.ready(PAUSE_SITES, false),
        "weather.type" | "weather.freeze" | "weather.keep" | "weather.normal"
        | "weather.lightning" | "weather.rain" | "weather.wind" | "weather.snow" => {
            game.ready(WEATHER_SITES, false)
                .and_then(|()| {
                    game.weather()
                        .map(|_| ())
                        .ok_or_else(|| "Not yet: the title's weather types are not loaded.".to_owned())
                })
                .and_then(|()| {
                    [
                        SET_WEATHER_TYPE,
                        CLEAR_WEATHER_TYPE_PERSIST,
                        SET_WEATHER_TYPE_FROZEN,
                        SET_TRANSITION_TIMECYCLE_MODIFIER,
                        SET_TIMECYCLE_MODIFIER_STRENGTH,
                        GET_TIMECYCLE_MODIFIER_INDEX,
                        CLEAR_TIMECYCLE_MODIFIER,
                        SET_WIND_SPEED,
                        FORCE_LIGHTNING_FLASH,
                        GET_PREV_WEATHER_TYPE_HASH_NAME,
                        GET_NEXT_WEATHER_TYPE_HASH_NAME,
                    ]
                    .iter()
                    .all(|&hash| game.natives.find(hash).is_some())
                    .then_some(())
                    .ok_or_else(|| {
                        "Not in this executable: the title's weather natives were not found."
                            .to_owned()
                    })
                })
        }
        id if id.starts_with("weather.more.") => {
            let name = &id["weather.more.".len()..];
            if WEATHER_EXTRA.iter().any(|(tid, _, _)| *tid == name) {
                game.ready(WEATHER_SITES, false)
            } else {
                Err("No such weather type.".into())
            }
        }
        // The fog reveal needs the player's place for its height and
        // the fog-of-war natives themselves.
        "world.reveal_map" => [
            PLAYER_PED_ID,
            GET_ENTITY_COORDS,
            SET_MINIMAP_FOW_REVEAL_COORDINATE,
        ]
        .iter()
        .all(|&hash| game.natives.find(hash).is_some())
        .then_some(())
        .ok_or_else(|| {
            "Not in this executable: the title's natives for it were not found.".to_owned()
        }),
        // Toggles with no backend on this build: shown greyed, not
        // silently flipping.
        "weapons.explosive_melee" | "world.blackout" => {
            Err("Not wired on this build.".into())
        }

        // functions must sit inside this image.
        "gm.noclip" => [
            FREEZE_ENTITY_POSITION,
            SET_ENTITY_COLLISION,
            SET_ENTITY_VELOCITY,
            GET_GAMEPLAY_CAM_ROT,
            MOVE_ENTITY,
            GET_ENTITY_COORDS,
            PLAYER_PED_ID,
            GET_VEHICLE_PED_IS_IN,
        ]
        .iter()
        .all(|&hash| game.natives.find(hash).is_some())
        .then_some(())
        .ok_or_else(|| {
            "Not in this executable: the title's natives for it were not found.".to_owned()
        }),
        "gm.relationship" => [RELATION_SET, RELATION_GRADE, RELATION_GET]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            }),
        id if gm_attr(id).is_some() => [RANK_SET, STAT_SET]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            }),
        id if gm_weapon(id).is_some() => [DOES_ENTITY_EXIST, HAS_PED_GOT_WEAPON, IS_WEAPON_VALID]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            }),
        // The CE table's criminal status: the natives it calls are
        // unnamed and may not all be registered — the item stays
        // usable and a missing one answers with its own error instead
        // of greying the whole row out.
        "gm.crim_status" => game.ready(&[], true),
        "weapons.dmg_mult" | "weapons.dmg_mult_mult" => game.ready(&[], true).and_then(|()| {
            [
                PLAYER_PED_ID,
                GET_CURRENT_PED_WEAPON,
                SET_WEAPON_DAMAGE_MODIFIER,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "world.slow_motion" | "world.slowmo_scale" => game.ready(&[], true).and_then(|()| {
            game.natives
                .find(SET_TIME_SCALE)
                .is_some()
                .then_some(())
                .ok_or_else(|| {
                    "Not in this executable: the title's natives for it were not found.".to_owned()
                })
        }),
        "world.clear_area" | "world.clear_radius" | "world.clear_area_loop" => game.ready(&[], true).and_then(|()| {
            [PLAYER_PED_ID, SET_ENTITY_AS_MISSION_ENTITY, DELETE_ENTITY_NATIVE]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                .then_some(())
                .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        // The CptnMath ports' memory-driven toggles: the work loop's
        // own verification no-ops them on another build, so the cheat
        // thread alone decides.
        "player.fast_run" | "misc.no_black_bars" => game.ready(&[], true),
        // A pure settings toggle: no native, no hook — it must never be
        // greyed, or the saved body can neither be armed nor erased.
        "people.save_bodyswap" => Ok(()),
        "misc.hide_hud" => game.ready(&[], true).and_then(|()| {
            game.natives
                .find(PHOTO_MODE_THIS_FRAME)
                .is_some()
                .then_some(())
                .ok_or_else(|| {
                    "Not in this executable: the title's natives for it were not found.".to_owned()
                })
        }),
        "misc.skip_cutscenes" => game.ready(&[], true).and_then(|()| {
            [
                IS_CUTSCENE_PLAYING,
                IS_SCREEN_FADED_OUT,
                SET_CONTROL_VALUE_NEXT_FRAME,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "people.strip_outfit" => game.ready(&[], true).and_then(|()| {
            MetaPed::checked(game.base, game.size as u32)?;
            [PLAYER_PED_ID, ENTITY_MODEL]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                .then_some(())
                .ok_or_else(|| {
                    "Not in this executable: the title's outfit natives were not found.".to_owned()
                })
        }),
        "people.restore_outfit" => game.ready(&[], true).and_then(|()| {
            let mp = MetaPed::checked(game.base, game.size as u32)?;
            mp.can_restore()?;
            [PLAYER_PED_ID, ENTITY_MODEL, metaped::WEAR_NATIVE]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                .then_some(())
                .ok_or_else(|| {
                    "Not in this executable: the title's outfit natives were not found.".to_owned()
                })
        }),
        "people.toggle_outfit" => game.ready(&[], true).and_then(|()| {
            let mp = MetaPed::checked(game.base, game.size as u32)?;
            // The button's next direction decides what it needs: dressed
            // bodies strip (the strip natives), stripped bodies restore
            // (the saved pieces and the wear native too).
            let stripped = OUTFIT_STRIPPED.load(Ordering::Relaxed);
            if stripped {
                mp.can_restore()?;
            }
            let ok = [PLAYER_PED_ID, ENTITY_MODEL]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                && (!stripped || game.natives.find(metaped::WEAR_NATIVE).is_some());
            ok.then_some(()).ok_or_else(|| {
                "Not in this executable: the title's outfit natives were not found.".to_owned()
            })
        }),

        "vehicle.drift" | "vehicle.drift_tier" => [
            VEHICLE_MOD_ADD,
            VEHICLE_MOD_ITEM_SLOT,
            VEHICLE_MOD_CURRENT_IN_SLOT,
            PLAYER_PED_ID,
            GET_VEHICLE_PED_IS_USING,
            DOES_ENTITY_EXIST,
        ]
        .iter()
        .all(|&hash| game.natives.find(hash).is_some())
        .then_some(())
        .ok_or_else(|| {
            "Not in this executable: the title's vehicle-mod validation natives were not found.".to_owned()
        }),
        "vehicle.speedo" | "vehicle.speedo_style" | "vehicle.speedo_colour" | "vehicle.speedo_text_colour" | "vehicle.speedo_units" | "vehicle.speedo_refresh" => game.ready(&[], true).and_then(|()| {
            [PLAYER_PED_ID, GET_VEHICLE_PED_IS_USING, GET_ENTITY_SPEED]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                .then_some(())
                .ok_or_else(|| {
                    "Not in this executable: the title's natives for it were not found.".to_owned()
                })
        }),
        "display.esp" | "display.esp_range" => game.ready(&[], true).and_then(|()| {
            [
                PLAYER_PED_ID,
                IS_PED_DEAD_OR_DYING,
                IS_PED_A_COP,
                IS_PED_IN_COMBAT,
                IS_LAW_ENFORCEMENT_VEHICLE,
                IS_PED_IN_VEHICLE,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "player.super_strength" => game.ready(&[], true).and_then(|()| {
            [
                PLAYER_PED_ID,
                GET_MELEE_TARGET_FOR_PED,
                GET_ENTITY_HEALTH,
                HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY,
                GET_ENTITY_COORDS,
                SET_PED_CAN_RAGDOLL,
                SET_ENTITY_VELOCITY,
                APPLY_FORCE_TO_ENTITY_CENTER_OF_MASS,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "vehicle.autopilot" => game.ready(&[], true).and_then(|()| {
            [
                PLAYER_PED_ID,
                GET_VEHICLE_PED_IS_USING,
                IS_WAYPOINT_ACTIVE,
                GET_ACTIVE_WAYPOINT_COORDS,
                TASK_VEHICLE_DRIVE_TO_DESTINATION,
                CLEAR_PED_TASKS,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "vehicle.auto_repair" | "vehicle.always_clean" => game.ready(&[], true),
        "player.fly" | "player.fly_speed" => game.ready(&[], true),
        "people.story_killable" => game.ready(&[], true),
        "teleport.slot_rename" => game.ready(&[], true),
        "people.slot_save" => game.ready(&[], true).and_then(|()| {
            SWAP_ORIGINAL
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
                .then_some(())
                .ok_or_else(|| {
                    "Play as a person first; only the character you control can be saved here."
                        .to_owned()
                })
        }),
        "people.slot_rename" => game.ready(&[], true),
        id if id.starts_with("people.spawnped_") => {
            if catalog_spawn_key(id).is_none() {
                Err("This model is not in the built-in character catalog.".into())
            } else {
                game.ready(&[], true).and_then(|()| {
                    if !scriptthread::open() {
                        return Err(
                            "The title's script threads are not ready for spawning.".into(),
                        );
                    }
                    [IS_MODEL_VALID, IS_MODEL_A_PED]
                        .iter()
                        .all(|&hash| game.natives.find(hash).is_some())
                        .then_some(())
                        .ok_or_else(|| {
                            "Not in this executable: the title's model checks were not found."
                                .to_owned()
                        })
                })
            }
        }
        id if id.starts_with("people.model_") => {
            if catalog_model_key(id).is_none() {
                Err("This model is not in the built-in character catalog.".into())
            } else {
                game.ready(&[], true).and_then(|()| {
                    if !scriptthread::open() {
                        return Err(
                            "The title's script threads are not ready for model changes.".into(),
                        );
                    }
                    [IS_MODEL_VALID, IS_MODEL_A_PED]
                        .iter()
                        .all(|&hash| game.natives.find(hash).is_some())
                        .then_some(())
                        .ok_or_else(|| {
                            "Not in this executable: the title's model checks were not found."
                                .to_owned()
                        })
                })
            }
        }
        id if slot_of(id).is_some_and(|(position, _)| !position) => {
            let (_, i) = slot_of(id).expect("the character slot was matched");
            if PED_SLOTS[i]
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none()
            {
                Err("This character slot is empty. Save a character here first.".into())
            } else {
                game.ready(&[], true)
            }
        }
        "camera.freecam" => game.ready(&[], true),
        "preset.drive" | "preset.chaos" | "preset.calm" => game.ready(&[], true),
        "teleport.forward50" | "teleport.up20" | "vehicle.bring_nearest" => {
            game.ready(&[], true)
        }
        "vehicle.boost" => game.ready(&[], true).and_then(|()| {
            [
                PLAYER_PED_ID,
                GET_VEHICLE_PED_IS_USING,
                SET_VEHICLE_CHEAT_POWER_INCREASE,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "vehicle.top_speed" => game.ready(&[], true).and_then(|()| {
            [PLAYER_PED_ID, GET_VEHICLE_PED_IS_USING, MODIFY_VEHICLE_TOP_SPEED]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                .then_some(())
                .ok_or_else(|| {
                    "Not in this executable: the title's natives for it were not found.".to_owned()
                })
        }),
        "vehicle.doors" => {
            game.ready(&[], true).and_then(|()| {
                [
                    PLAYER_PED_ID,
                    GET_VEHICLE_PED_IS_IN,
                    SET_VEHICLE_DOOR_OPEN,
                    SET_VEHICLE_DOORS_SHUT,
                    GET_VEHICLE_DOOR_ANGLE_RATIO,
                ]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                .then_some(())
                .ok_or_else(|| {
                    "Not in this executable: the title's natives for it were not found.".to_owned()
                })
            })
        }
        "misc.auto_skip" => game.ready(&[], true).and_then(|()| {
            [
                PLAYER_PED_ID,
                IS_PED_DEAD_OR_DYING,
                IS_PLAYER_BEING_ARRESTED,
                IS_SCREEN_FADED_OUT,
                SET_CONTROL_VALUE_NEXT_FRAME,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "teleport.slot" | "teleport.slot_save" | "teleport.slot1" | "teleport.slot2"
        | "teleport.slot3" | "teleport.slot4" | "teleport.slot5" | "teleport.slot6"
        | "teleport.slot7" | "teleport.slot8" | "teleport.slot9" | "teleport.slot10" => {
            game.ready(&[], true)
        }
        "teleport.objective" => game.ready(&[], true).and_then(|()| {
            [
                HAS_ROUTE_IN_GPS_SLOT,
                GET_ROUTE_END,
                PLAYER_PED_ID,
                SET_ENTITY_COORDS,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "world.nuke" => game.ready(&[], true).and_then(|()| {
            [
                IS_WAYPOINT_ACTIVE,
                GET_ACTIVE_WAYPOINT_COORDS,
                ADD_EXPLOSION,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "vehicle.make_mine" | "vehicle.bring_mine" | "vehicle.forget_mine"
        | "vehicle.remove_tracker" => {
            game.ready(&[], true).and_then(|()| {
                [
                    PLAYER_PED_ID,
                    DOES_ENTITY_EXIST,
                    SET_ENTITY_COORDS,
                    SET_ON_GROUND_PROPERLY,
                    GET_VEHICLE_PED_IS_IN,
                ]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                .then_some(())
                .ok_or_else(|| {
                    "Not in this executable: the title's natives for it were not found.".to_owned()
                })
            })
        }
        "misc.skip_checkpoint" => game.ready(&[], true).and_then(|()| {
            [GET_PLAYER_INDEX, SUBMIT_SCRIPT_EVENT]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                .then_some(())
                .ok_or_else(|| {
                    "Not in this executable: the title's natives for it were not found.".to_owned()
                })
        }),
        "people.spawn_copy"
        | "people.spawn_mandy"
        | "people.spawn_vicki"
        | "people.spawn_enemy"
        | "people.guards"
        | "people.guards_count"
        | "people.guards_dismiss" => game.ready(&[], true).and_then(|()| {
            [
                PLAYER_PED_ID,
                CREATE_PED,
                DOES_ENTITY_EXIST,
                DELETE_PED,
                GIVE_WEAPON_COLLECTION,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "people.riot" => game.ready(&[], true).and_then(|()| {
            [
                PLAYER_PED_ID,
                DOES_ENTITY_EXIST,
                IS_PED_DEAD_OR_DYING,
                IS_PED_HUMAN,
                IS_PED_A_PLAYER,
                IS_ENTITY_A_MISSION_ENTITY,
                GIVE_WEAPON_COLLECTION,
                TASK_COMBAT_PED,
                SET_PED_KEEP_TASK,
                CLEAR_PED_TASKS,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        "people.play_nearest" | "people.back_to_me" => game.ready(&[], true).and_then(|()| {
            [
                PLAYER_PED_ID,
                GET_PLAYER_INDEX,
                CHANGE_PLAYER_TO_PED,
                IS_PLAYER_SWITCH_IN_PROGRESS,
                CHARACTER_IS_SWITCHING,
                IS_CUTSCENE_PLAYING,
                IS_SCREEN_FADED_OUT,
                HAS_ROUTE_IN_GPS_SLOT,
                GET_VEHICLE_PED_IS_USING,
                DOES_ENTITY_EXIST,
                IS_PED_DEAD_OR_DYING,
                IS_PED_HUMAN,
                GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS,
                GET_PERSCHAR_INDEX_FROM_PED_INDEX,
                GET_PERSCHAR_INFO_HASH,
            ]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some())
            .then_some(())
            .ok_or_else(|| {
                "Not in this executable: the title's natives for it were not found.".to_owned()
            })
        }),
        // The sandbox page, the world's sliders and freezes, the jump
        // and stunt rows and the rest of the trainer's own machinery:
        // these need the hook live and nothing more — what they call is
        // reported when the row is used, as the presets do.
        id if id.starts_with("sbx.") => game.ready(&[], true),
        id if id.starts_with("spooner.") || id.starts_with("vshop.") => game.ready(&[], true),
        "player.super_jump" | "player.jump_height" | "player.lock_cash" | "player.lock_bank"
        | "weapons.one_hit" | "spawn.inside" | "preset.empty_city" | "menu.slowmo" => {
            game.ready(&[], true)
        }
        "vehicle.brake_power" | "vehicle.break_doors" | "vehicle.opacity" | "vehicle.steer_bias"
        | "vehicle.bigjump" | "vehicle.sidejump" | "vehicle.dashfwd" => game.ready(&[], true),
        "world.freeze_peds" | "world.freeze_traffic" | "world.gravity" | "world.pause"
        | "world.ped_density" | "world.traffic_density" | "world.sea_level" | "world.speed" => {
            game.ready(&[], true)
        }
        _ => return None,
    };
    // Every game item needs the player's ped in the world: on the
    // loading screens and menus they all grey out, whatever their
    // own checks said.
    if answer.is_ok() && game.ped().is_none() {
        return Some(Err("Not yet: there is no player in the world.".into()));
    }
    Some(answer)
}

/// A deterministic pseudo-random pair in 0..1 from a frame and a
/// seed — the sandbox's scatter, stable within the frame.
fn sbx_random01(frame: u64, seed: u64) -> (f32, f32) {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(seed.wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    let a = (x & 0xFFFF) as f32 / 65536.0;
    let b = ((x >> 16) & 0xFFFF) as f32 / 65536.0;
    (a, b)
}

/// The time scale the trainer wants right now: the pause pins 0, the
/// menu-open slow motion holds its own rate while the menu is open,
/// the slow-motion switch its scale, and everything else the title's
/// 1.0. One writer for all of them: the last change asks for the
/// composite, and the keeper re-applies it — they can never fight.
fn wanted_time_rate() -> f32 {
    if PAUSE_ON.load(Ordering::Relaxed) {
        0.0
    } else if MENU_SLOWMO_ENGAGED.load(Ordering::Relaxed) {
        match MENU_SLOWMO_MODE.load(Ordering::Relaxed) {
            1 => 0.5,
            2 => 0.25,
            3 => 0.0,
            _ => 1.0,
        }
    } else if SLOWMO_ON.load(Ordering::Relaxed) {
        f32::from_bits(SLOWMO_SCALE.load(Ordering::Relaxed) as u32)
    } else {
        1.0
    }
}

/// The menu opened or closed: the menu-open slow motion engages or
/// lets go, and the composite rate is asked for. Called from the
/// menu's own thread — the write itself lands on the title's.
pub(crate) fn menu_visibility(open: bool) {
    let mode = MENU_SLOWMO_MODE.load(Ordering::Relaxed);
    if open && mode != 0 {
        MENU_SLOWMO_ENGAGED.store(true, Ordering::Relaxed);
    } else if !open && MENU_SLOWMO_ENGAGED.load(Ordering::Relaxed) {
        MENU_SLOWMO_ENGAGED.store(false, Ordering::Relaxed);
    } else {
        return;
    }
    let rate = wanted_time_rate();
    ask(Request::TimeScale(rate));
}

fn value(id: &str) -> Option<Value> {
    if !crate::trainer_enabled() {
        return Some(Value::None);
    }
    let game = GAME.get()?;
    Some(match id {
        "player.wanted" => {
            // Read on the title's thread at its next update; shown from then on.
            SAMPLE.store(true, Ordering::Relaxed);
            Value::Number(f64::from(WANTED.load(Ordering::Relaxed).max(0)))
        }
        "player.never_wanted" => Value::Bool(NEVER_WANTED.load(Ordering::Relaxed)),
        "player.god" => Value::Bool(GOD.load(Ordering::Relaxed)),
        // 0 until the wallet's scan has run (on the press): a Number
        // the Left/Right scroll can draft from — "--" would leave the
        // arrows dead before the first Enter.
        "player.cash" => {
            // Read on the title's thread at its next update; the
            // memory-scan wallet answers only when it has found the
            // object.
            CASH_SAMPLE.store(true, Ordering::Relaxed);
            let stat = CASH_BAL.load(Ordering::Relaxed);
            if stat >= 0 {
                Value::Number(stat as f64)
            } else {
                Value::Number(0.0)
            }
        }
        "player.bank" => {
            // Read on the title's thread at its next update; shown from
            // then on. The memory-scan wallet answers only when it has
            // found the object.
            BANK_SAMPLE.store(true, Ordering::Relaxed);
            let stat = BANK.load(Ordering::Relaxed);
            if stat >= 0 {
                Value::Number(stat as f64)
            } else {
                Value::Number(0.0)
            }
        }
        "player.bodyfat" | "player.bodymuscle" => {
            // The played character's macro: the average of its kind's
            // controls, CptnMath's avgOf; zero while no body is played.
            let who = SHAPE_WHO.load(Ordering::Relaxed);
            let st = SHAPE.lock().unwrap_or_else(|e| e.into_inner());
            let v = if (0..3).contains(&who) {
                st.average(who as usize, if id == "player.bodyfat" { 1 } else { 2 })
            } else {
                0.0
            };
            Value::Number(f64::from(v))
        }
        id if id.starts_with("player.bodyctl.") => {
            // The played character's own percent for this control; zero
            // while no body is played.
            let who = SHAPE_WHO.load(Ordering::Relaxed);
            let st = SHAPE.lock().unwrap_or_else(|e| e.into_inner());
            let key = &id["player.bodyctl.".len()..];
            let v = if (0..3).contains(&who) {
                bodyshape::CONTROLS
                    .iter()
                    .position(|c| c.key == key)
                    .map_or(0.0, |index| st.ctl[who as usize][index])
            } else {
                0.0
            };
            Value::Number(f64::from(v))
        }
        id if flag(id).is_some() => Value::Bool(
            FLAGS_ON
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(id),
        ),
        "player.money" => {
            // Read on the title's thread at its next update; shown from then on.
            MONEY_SAMPLE.store(true, Ordering::Relaxed);
            Value::Number(MONEY.load(Ordering::Relaxed).max(0) as f64)
        }
        "vehicle.fuel" => Value::Bool(FUEL_KEEP.load(Ordering::Relaxed)),
        "vehicle.nitro" => Value::Bool(NITRO.load(Ordering::Relaxed)),
        "vehicle.no_key" => Value::Bool(NO_KEY.load(Ordering::Relaxed)),
        "display.no_vignette" => Value::Bool(VIGNETTE_OFF.load(Ordering::Relaxed)),
        "spawn.cheat" => Value::Number(SPAWN_CHEAT.load(Ordering::Relaxed).max(0) as f64),
        "world.no_traffic" => Value::Bool(NO_TRAFFIC.load(Ordering::Relaxed)),
        "world.clear_area_loop" => Value::Bool(CLEAR_LOOP.load(Ordering::Relaxed)),
        "teleport.slot" => Value::Number(SLOT_INDEX.load(Ordering::Relaxed) as f64 + 1.0),
        "time.hour" => Value::Number(f64::from(game.clock().map_or(0, |(hour, _, _)| hour))),
        "time.paused" => Value::Bool(
            CLOCK_FREEZE
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some(),
        ),
        "time.system" => Value::Bool(CLOCK_SYNC.load(Ordering::Relaxed)),
        "people.save_bodyswap" => Value::Bool(SAVE_BODY_SWAP.load(Ordering::Relaxed)),
        "vehicle.top_speed" => {
            Value::Bool(TOP_SPEED_MULT.load(Ordering::Relaxed) != 1.0f32.to_bits() as usize)
        }
        "vehicle.boost" => Value::Index({
            let bits = BOOST_MULT.load(Ordering::Relaxed) as u32;
            BOOST_VALUES
                .iter()
                .position(|m| m.to_bits() == bits)
                .unwrap_or(0)
        }),
        // The outfit button's shown state is the real one: on means the
        // body is stripped right now, so the row follows the strip
        // watch, a body swap, whatever the game does.
        "people.toggle_outfit" => Value::Bool(OUTFIT_STRIPPED.load(Ordering::Relaxed)),
        "weather.type" => {
            let shown = game.weather().and_then(|w| {
                let hash = *w.hashes.get(w.next as usize)?;
                WEATHER_NAMES.iter().position(|name| joaat(name) == hash)
            });
            Value::Index(shown.unwrap_or(0))
        }
        "weather.freeze" => Value::Bool(WEATHER_HARD_FROZEN.load(Ordering::Relaxed)),
        "weather.keep" => Value::Bool(WEATHER_KEEP.load(Ordering::Relaxed)),
        "weather.rain" => Value::Index(WEATHER_RAIN.load(Ordering::Relaxed)),
        "weather.wind" => Value::Index(WEATHER_WIND.load(Ordering::Relaxed)),
        "weather.snow" => Value::Index(WEATHER_SNOW.load(Ordering::Relaxed)),
        "world.traffic_density" => Value::Index(TRAFFIC_DENSITY.load(Ordering::Relaxed)),
        "world.ped_density" => Value::Index(PED_DENSITY.load(Ordering::Relaxed)),
        "world.gravity" => Value::Index(WORLD_GRAVITY.load(Ordering::Relaxed)),
        "world.freeze_traffic" => Value::Bool(FREEZE_TRAFFIC.load(Ordering::Relaxed)),
        "world.freeze_peds" => Value::Bool(FREEZE_PEDS.load(Ordering::Relaxed)),
        "world.sea_level" => Value::Index(SEA_LEVEL.load(Ordering::Relaxed)),
        "sbx.forcefield" => Value::Bool(SBX_FIELD.load(Ordering::Relaxed)),
        "sbx.inverter" => Value::Bool(SBX_INVERTER.load(Ordering::Relaxed)),
        "sbx.lowgrav" => Value::Bool(SBX_LOWGRAV.load(Ordering::Relaxed)),
        "sbx.meteor" => Value::Bool(SBX_METEOR.load(Ordering::Relaxed)),
        "sbx.chain" => Value::Bool(SBX_CHAIN.load(Ordering::Relaxed)),
        "sbx.gun" => Value::Index(SBX_GUN.load(Ordering::Relaxed)),
        "sbx.firetrail" => Value::Bool(SBX_FIRETRAIL.load(Ordering::Relaxed)),
        "sbx.ignition" => Value::Bool(SBX_IGNITION.load(Ordering::Relaxed)),
        "sbx.tornado" => Value::Bool(SBX_TORNADO.load(Ordering::Relaxed)),
        "sbx.hole" => Value::Bool(SBX_HOLE.load(Ordering::Relaxed)),
        // CptnTrainer
        "gm.noclip" => Value::Bool(NOCLIP.load(Ordering::Relaxed)),
        "gm.relationship" => Value::Number(GM_RELATIONSHIP.load(Ordering::Relaxed).max(0) as f64),
        id if gm_attr(id).is_some() => {
            let idx = gm_attr_index(id).unwrap_or(0);
            Value::Number(GM_ATTRS[idx].load(Ordering::Relaxed).max(0) as f64)
        }
        "gm.crim_status" => Value::Index(CRIM_STATUS.load(Ordering::Relaxed)),
        // The one-button rows: the value shown is what Enter (or the
        // arrows, for the live ones) applies.
        "weapons.dmg_mult" => Value::Number(if WPN_DMG_ON.load(Ordering::Relaxed) {
            f64::from(f32::from_bits(WPN_DMG_MULT.load(Ordering::Relaxed) as u32))
        } else {
            1.0
        }),
        "people.guards" => Value::Index(GUARD_COUNT.load(Ordering::Relaxed) % GUARD_SIZES.len()),
        "teleport.slot_save" | "teleport.slot_rename" => {
            Value::Number(SLOT_INDEX.load(Ordering::Relaxed) as f64 + 1.0)
        }
        "people.slot_save" | "people.slot_rename" => {
            Value::Number(PED_SLOT_INDEX.load(Ordering::Relaxed) as f64 + 1.0)
        }
        "world.clear_area" => Value::Number(f64::from(f32::from_bits(
            CLEAR_RADIUS.load(Ordering::Relaxed) as u32,
        ))),
        "player.fly" => Value::Index(if FLY_ON.load(Ordering::Relaxed) {
            let v = f32::from_bits(FLY_SPEED.load(Ordering::Relaxed) as u32);
            FLY_STEPS
                .iter()
                .enumerate()
                .min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs()))
                .map_or(2, |(i, _)| i + 1)
        } else {
            0
        }),
        "weapons.dmg_mult_mult" => Value::Number(f64::from(f32::from_bits(
            WPN_DMG_MULT.load(Ordering::Relaxed) as u32,
        ))),
        "weapons.one_hit" => Value::Bool(WPN_ONE_HIT.load(Ordering::Relaxed)),
        "spawn.inside" => Value::Bool(SPAWN_INSIDE.load(Ordering::Relaxed)),
        "player.lock_cash" => Value::Bool(LOCK_CASH.load(Ordering::Relaxed) >= 0),
        "player.lock_bank" => Value::Bool(LOCK_BANK.load(Ordering::Relaxed) >= 0),
        "world.pause" => Value::Bool(PAUSE_ON.load(Ordering::Relaxed)),
        "menu.slowmo" => Value::Index(MENU_SLOWMO_MODE.load(Ordering::Relaxed).min(3)),
        "vehicle.steer_bias" => Value::Number(f64::from(f32::from_bits(
            STEER_BIAS.load(Ordering::Relaxed) as u32,
        ))),
        "vehicle.opacity" => Value::Number(OPACITY_PCT.load(Ordering::Relaxed) as f64),
        "vehicle.brake_power" => Value::Index(BRAKE_POWER.load(Ordering::Relaxed).min(3)),
        "player.jump_height" => Value::Number(f64::from(f32::from_bits(
            SUPERJUMP_HEIGHT.load(Ordering::Relaxed) as u32,
        ))),
        "player.super_jump" => Value::Bool(SUPERJUMP_ON.load(Ordering::Relaxed)),
        "player.fast_run" => Value::Bool(FAST_RUN.load(Ordering::Relaxed)),
        "vehicle.speedo" => Value::Index(SPEEDO_MODE.load(Ordering::Relaxed)),
        "vehicle.speedo_style" => Value::Index(SPEEDO_STYLE.load(Ordering::Relaxed).min(2)),
        "vehicle.speedo_colour" => Value::Index(SPEEDO_COLOUR.load(Ordering::Relaxed).min(7)),
        "vehicle.speedo_text_colour" => Value::Index(SPEEDO_TEXT_COLOUR.load(Ordering::Relaxed).min(7)),
        "vehicle.speedo_units" => Value::Index(SPEEDO_UNITS.load(Ordering::Relaxed).min(1)),
        "vehicle.speedo_refresh" => Value::Index(speedo_refresh()),
        "vehicle.drift" => Value::Bool(DRIFT_ON.load(Ordering::Relaxed)),
        "vehicle.drift_tier" => Value::Index(DRIFT_TIER.load(Ordering::Relaxed).min(4)),

        "player.super_strength" => Value::Bool(SUPER_STRENGTH.load(Ordering::Relaxed)),
        "misc.auto_skip" => Value::Bool(FAIL_SKIP.load(Ordering::Relaxed)),
        "people.riot" => Value::Bool(RIOT_ON.load(Ordering::Relaxed)),
        "vehicle.auto_repair" => Value::Bool(CAR_FIX_ON.load(Ordering::Relaxed)),
        "vehicle.always_clean" => Value::Bool(CAR_CLEAN_ON.load(Ordering::Relaxed)),
        "player.fly_speed" => {
            Value::Number(f32::from_bits(FLY_SPEED.load(Ordering::Relaxed) as u32) as f64)
        }
        "people.story_killable" => Value::Bool(KILLABLE_ON.load(Ordering::Relaxed)),
        "camera.freecam" => Value::Bool(FREECAM_ON.load(Ordering::Relaxed)),
        "people.guards_count" => Value::Index(GUARD_COUNT.load(Ordering::Relaxed)),
        "vehicle.autopilot" => Value::Bool(AUTOPILOT.load(Ordering::Relaxed)),
        "display.esp" => Value::Index(ESP_MODE.load(Ordering::Relaxed) % 4),
        "display.esp_range" => Value::Index(ESP_RANGE.load(Ordering::Relaxed) % ESP_RANGES_M.len()),
        "misc.no_black_bars" => Value::Bool(NO_BARS.load(Ordering::Relaxed)),
        "misc.hide_hud" => Value::Bool(HIDE_HUD.load(Ordering::Relaxed)),
        "misc.skip_cutscenes" => Value::Bool(SKIP_CUTSCENES.load(Ordering::Relaxed)),
        "world.slow_motion" => Value::Number(if SLOWMO_ON.load(Ordering::Relaxed) {
            f64::from(f32::from_bits(SLOWMO_SCALE.load(Ordering::Relaxed) as u32))
        } else {
            1.0
        }),
        "world.slowmo_scale" => Value::Number(f64::from(f32::from_bits(
            SLOWMO_SCALE.load(Ordering::Relaxed) as u32,
        ))),
        "world.clear_radius" => Value::Number(f64::from(f32::from_bits(
            CLEAR_RADIUS.load(Ordering::Relaxed) as u32,
        ))),
        _ => return None,
    })
}

// CptnTrainer: the menu ids' argument decoding. Weapon items carry the
// catalog key in their id (`gm.weapon_<key as 8 hex digits>`), built by
// `tree::weapon_pages`.
fn gm_weapon(id: &str) -> Option<u32> {
    u32::from_str_radix(id.strip_prefix("gm.weapon_")?, 16).ok()
}

fn gm_attr(id: &str) -> Option<(usize, usize)> {
    let rest = id.strip_prefix("gm.attr_")?;
    let (c, a) = rest.split_once('_')?;
    Some((c.parse().ok()?, a.parse().ok()?))
}

/// `gm.attr_<character>_<attribute>` as an index into [`GM_ATTRS`].
fn gm_attr_index(id: &str) -> Option<usize> {
    let (c, a) = gm_attr(id)?;
    (c < 2 && a < 4).then_some(c * 4 + a)
}

fn apply(id: &str, value: Value) -> Option<Result<Option<String>, String>> {
    if !crate::trainer_enabled() {
        return Some(Err(TRAINER_OFF.into()));
    }
    let _game = GAME.get()?;
    // Written down before anything is asked of the title, so a crash has a
    // name at the next start. A quarantined row only gets here when the
    // player asks for it: it gets its chance back.
    if !matches!(value, Value::Bool(false) | Value::Index(0)) {
        crate::crashguard::forgive(id);
        crate::crashguard::arm(id);
    }
    let asked = |request: Request, line: String| -> Result<Option<String>, String> {
        ask(request);
        Ok(Some(line))
    };
    // spawn.model.<name>: the title's own spawn with the name's key.
    if let Some(name) = id.strip_prefix("spawn.model.") {
        return Some(asked(
            Request::Spawn(model_key(name)),
            format!("Asked the title's spawn for the model \"{name}\"."),
        ));
    }
    Some(match (id, value) {
        ("player.heal", _) => asked(
            Request::Cheat(CHEAT_HEALTH),
            "Asked the title for its own health cheat.".into(),
        ),
        (id, _) if SPAWNS.contains(&id) => {
            let number = CHEAT_VEHICLES + SPAWNS.iter().position(|s| *s == id).unwrap_or(0) as u32;
            asked(
                Request::Cheat(number),
                format!(
                    "Asked the title for its vehicle cheat {number}. Which vehicle each of the nine holds is not known yet."
                ),
            )
        }
        ("player.wanted", Value::Number(level)) => {
            let level = level.round().clamp(0.0, 6.0) as i32;
            // Shown at once; the title's answer replaces it at its next update.
            WANTED.store(level, Ordering::Relaxed);
            asked(
                Request::Wanted(level),
                format!("Asked for wanted level {level}."),
            )
        }
        ("player.clear_wanted", _) => asked(
            Request::Wanted(0),
            "Asked for the wanted level to be cleared.".into(),
        ),
        ("player.cash", Value::Number(amount)) => {
            let amount = amount.round().clamp(0.0, 10_000_000.0) as i64;
            // A manual raise while the lock is on lifts the pin with it
            // (Kerosene's noteCashChanged): the lock never fights the
            // user's own ask.
            let pin = LOCK_CASH.load(Ordering::Relaxed);
            if pin >= 0 && amount > pin {
                LOCK_CASH.store(amount.max(1), Ordering::Relaxed);
            }
            // Top the wallet up to this total through the title's
            // reward path (the same sync "Current Cash" grants with,
            // but absolute: only the missing difference is granted).
            asked(
                Request::AddCashTo(amount),
                format!("Asked to sync the cash to {amount}."),
            )
        }
        ("player.bank", Value::Number(amount)) => {
            let amount = amount.round().clamp(0.0, 999_999_999.0) as i64;
            // Same for the bank lock: a manual raise lifts the pin.
            let pin = LOCK_BANK.load(Ordering::Relaxed);
            if pin >= 0 && amount > pin {
                LOCK_BANK.store(amount, Ordering::Relaxed);
            }
            // Paid in through the title's own deposit transaction.
            asked(
                Request::SetBank(amount),
                format!("Asked to set the bank to {amount}."),
            )
        }
        ("player.bodyfat", Value::Number(v)) | ("player.bodymuscle", Value::Number(v)) => {
            let who = SHAPE_WHO.load(Ordering::Relaxed);
            if !(0..3).contains(&who) {
                return Some(Err(
                    "Only while playing a human body — animals are not shaped.".into(),
                ));
            }
            let fat = id == "player.bodyfat";
            let (lo, hi) = if fat { (-100.0, 120.0) } else { (-40.0, 120.0) };
            let v = v.clamp(lo, hi) as f32;
            let kind = if fat { 1 } else { 2 };
            let mut st = SHAPE.lock().unwrap_or_else(|e| e.into_inner());
            st.set_all(who as usize, kind, v);
            // A slider moved: the controls the game took back are tried
            // again — the yield list was for the old position.
            st.letgo.clear();
            st.fights.clear();
            drop(st);
            // The macro is nothing itself: every control of its kind is
            // what gets saved.
            persist_shape_values(who);
            let name = if fat { "body fat" } else { "body muscle" };
            Ok(Some(format!("{name} {v:+.0}% — kept on the body every frame")))
        }
        (id, Value::Number(v)) if id.starts_with("player.bodyctl.") => {
            let who = SHAPE_WHO.load(Ordering::Relaxed);
            if !(0..3).contains(&who) {
                return Some(Err(
                    "Only while playing a human body — animals are not shaped.".into(),
                ));
            }
            let key = &id["player.bodyctl.".len()..];
            let Some(index) = bodyshape::CONTROLS.iter().position(|c| c.key == key) else {
                return Some(Err("no such body control".into()));
            };
            let v = v.clamp(-100.0, 150.0) as f32;
            let mut st = SHAPE.lock().unwrap_or_else(|e| e.into_inner());
            st.ctl[who as usize][index] = v;
            st.letgo.clear();
            st.fights.clear();
            drop(st);
            persist_shape_values(who);
            Ok(Some(format!(
                "{} {v:+.0}% — kept on the body every frame",
                bodyshape::CONTROLS[index].label
            )))
        }
        ("player.bodyreset", _) => {
            // Everything, both characters: the written controls go back
            // to their base once, then the title drives them again.
            {
                let mut st = SHAPE.lock().unwrap_or_else(|e| e.into_inner());
                st.ctl = [[0.0; 36]; 3];
                st.letgo.clear();
                st.fights.clear();
            }
            persist_shape_values(0);
            persist_shape_values(1);
            persist_shape_values(2);
            // The swap's saved shape resets even while the body is not
            // being worn: a deliberate action, written at once — and
            // nothing is owed afterwards.
            NPC_SHAPE_DIRTY.store(0, Ordering::Relaxed);
            if let Some(k) = *BODY_SAVED.lock().unwrap_or_else(|e| e.into_inner()) {
                crate::settings::write_through(|doc| {
                    doc.replace_table(&format!("bodyshape.npc_{k:x}.controls"), toml::Table::new());
                });
            }
            Ok(Some("every body slider back to zero".into()))
        }
        ("player.god", Value::Bool(on)) => {
            // Shown at once; kept up on the title's thread while on.
            GOD.store(on, Ordering::Relaxed);
            asked(
                Request::God(on),
                if on { "God mode on" } else { "God mode off." }.into(),
            )
        }
        (id, Value::Bool(on)) if flag(id).is_some() => {
            // Shown at once; `work` gives a kept flag to the title again.
            let fid = flag(id).map(|f| f.id).expect("a flag");
            let mut on_set = FLAGS_ON.lock().unwrap_or_else(|e| e.into_inner());
            if on {
                on_set.insert(fid);
            } else {
                on_set.remove(fid);
            }
            FLAGS_ANY.store(!on_set.is_empty(), Ordering::Relaxed);
            drop(on_set);
            asked(
                Request::Flag { id: fid },
                format!("{id} {}.", if on { "on" } else { "off" }),
            )
        }
        (id, _) if ONESHOTS.contains(&id) => {
            let Some((target, hash, args)) = oneshot(id) else {
                return Some(Err(format!("{id}: not a native item")));
            };
            asked(
                Request::NativeOn {
                    target,
                    hash,
                    args: args.to_vec(),
                },
                format!("Asked the title for {id}."),
            )
        }
        ("player.money", Value::Number(amount)) => {
            let amount = amount.round().clamp(0.0, i32::MAX as f64) as u64;
            asked(
                Request::NativeOn {
                    target: NativeTarget::Ped,
                    hash: SET_PED_MONEY,
                    args: vec![amount],
                },
                format!("Asked the title to set the money to {amount}."),
            )
        }
        // The Give Item money rows: one distinct technique each, every
        // attempt's answers going to the log. Tech 1 is the ped's own
        // purse through the verified PED natives.

        // REMOVED ALL MONEY FONCTION, THEY DONT WORK
        ("world.reveal_map", _) => asked(
            Request::RevealMap,
            "Asked to reveal the map's fog of war.".into(),
        ),
        ("gm.crim_status", Value::Index(mode)) => {
            let mode = (mode as usize).min(4);
            CRIM_STATUS.store(mode, Ordering::Relaxed);
            asked(
                Request::CriminalStatus(mode),
                format!("Asked for criminal status mode {mode}."),
            )
        }
        ("weapons.dmg_mult", Value::Number(v)) => {
            if v <= 1.0 {
                return apply("weapons.dmg_mult", Value::Bool(false));
            }
            let _ = apply("weapons.dmg_mult_mult", Value::Number(v));
            return apply("weapons.dmg_mult", Value::Bool(true));
        }
        ("world.slow_motion", Value::Number(v)) => {
            if v == 1.0 {
                return apply("world.slow_motion", Value::Bool(false));
            }
            let _ = apply("world.slowmo_scale", Value::Number(v));
            return apply("world.slow_motion", Value::Bool(true));
        }
        ("world.clear_area", Value::Number(v)) => {
            let _ = apply("world.clear_radius", Value::Number(v));
            return apply("world.clear_area", Value::None);
        }
        ("player.fly", Value::Index(i)) => {
            if i == 0 {
                return apply("player.fly", Value::Bool(false));
            }
            let speed = FLY_STEPS[(i - 1).min(FLY_STEPS.len() - 1)];
            let _ = apply("player.fly_speed", Value::Number(f64::from(speed)));
            return apply("player.fly", Value::Bool(true));
        }
        ("people.guards", Value::Index(i)) => {
            let _ = apply("people.guards_count", Value::Index(i % GUARD_SIZES.len()));
            return apply("people.guards", Value::None);
        }
        ("teleport.slot_save", Value::Number(n)) => {
            let _ = apply("teleport.slot", Value::Number(n));
            return apply("teleport.slot_save", Value::None);
        }
        ("people.slot_save", Value::Number(n)) => {
            PED_SLOT_INDEX.store((n as usize).clamp(1, 10) - 1, Ordering::Relaxed);
            return apply("people.slot_save", Value::None);
        }
        ("people.slot_rename", Value::Number(n)) => {
            PED_SLOT_INDEX.store((n as usize).clamp(1, 10) - 1, Ordering::Relaxed);
            Ok(None)
        }
        ("teleport.slot_rename", Value::Number(n)) => {
            let _ = apply("teleport.slot", Value::Number(n));
            Ok(None)
        }
        ("weapons.one_hit", Value::Bool(on)) => {
            WPN_ONE_HIT.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "One-hit kills on: whatever you shoot dies or wrecks in one hit.".into()
            } else {
                "One-hit kills off: the weapon's modifier is back to its own.".into()
            }))
        }
        ("weapons.dmg_mult", Value::Bool(on)) => {
            WPN_DMG_ON.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Weapon damage multiplier on: the weapon in hand hits at the asked multiple; a weapon change restores the old one.".into()
            } else {
                "Weapon damage multiplier off: the weapon's modifier is back to 1.0.".into()
            }))
        }
        ("weapons.dmg_mult_mult", Value::Number(v)) => {
            let m = (v.round().clamp(1.0, 100.0)) as u32;
            WPN_DMG_MULT.store((m as f32).to_bits() as u64, Ordering::Relaxed);
            Ok(Some(format!("Weapon damage multiplier set to {m}x.")))
        }
        ("player.fast_run", Value::Bool(on)) => {
            FAST_RUN.store(on, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "Fast run on: sprint up to half again as fast.".into()
            } else {
                "Fast run off.".into()
            }))
        }
        ("vehicle.speedo", Value::Index(i)) => {
            let mode = i.min(2);
            set_speedo_mode(mode);
            crate::settings::save_current();
            Ok(Some(match mode {
                1 => "Speedometer basic: the vehicle's real speed shows at the bottom of the screen.".into(),
                2 => "Speedometer complex: speed, engine RPM and gear show at the bottom of the screen.".into(),
                _ => "Speedometer off.".into(),
            }))
        }
        ("vehicle.speedo_style", Value::Index(i)) => {
            set_speedo_style(i);
            crate::settings::save_current();
            Ok(None)
        }
        ("vehicle.speedo_colour", Value::Index(i)) => {
            set_speedo_colour(i);
            crate::settings::save_current();
            Ok(None)
        }
        ("vehicle.speedo_text_colour", Value::Index(i)) => {
            set_speedo_text_colour(i);
            crate::settings::save_current();
            Ok(None)
        }
        ("vehicle.speedo_units", Value::Index(i)) => {
            set_speedo_units(i);
            crate::settings::save_current();
            Ok(None)
        }
        ("vehicle.speedo_refresh", Value::Index(i)) => {
            set_speedo_refresh(i);
            crate::settings::save_current();
            Ok(None)
        }
        ("people.strip_outfit", _) => asked(
            Request::StripOutfit,
            "Asked the game to remove the current body's outfit.".into(),
        ),
        ("people.toggle_outfit", _) => asked(
            Request::ToggleOutfit,
            "Asked the game to swap the current body's outfit state.".into(),
        ),
        ("people.restore_outfit", _) => asked(
            Request::RestoreOutfit,
            "Asked the game to restore the saved outfit.".into(),
        ),

        ("vehicle.drift", Value::Bool(on)) => {
            DRIFT_ON.store(on, Ordering::Relaxed);
            // A toggle cycle re-fits (or, off, stops fitting): the keeper
            // forgets the pair it already did.
            *DRIFT_VEH.lock().unwrap_or_else(|e| e.into_inner()) = None;
            if on {
                Ok(Some(
                    "Drift tyres: the picked tier is fitted on the vehicle you use and on every new one. Experimental — tuner-compatible vehicles accept it."
                        .into(),
                ))
            } else {
                asked(
                    Request::DriftRestore,
                    "Drift tyres off: the vehicle's own tyres are put back where they were saved.".into(),
                )
            }
        }
        ("vehicle.boost", Value::Index(i)) => {
            let i = i.min(BOOST_VALUES.len() - 1);
            let mult = BOOST_VALUES[i];
            BOOST_MULT.store(mult.to_bits() as usize, Ordering::Relaxed);
            Ok(Some(if i == 0 {
                "Engine power off: the vehicle's own engine.".into()
            } else {
                format!("Engine power x{mult} — held every frame, every vehicle you drive.")
            }))
        }
        ("vehicle.top_speed", Value::Bool(on)) => {
            let mult = if on { 10.0f32 } else { 1.0 };
            TOP_SPEED_MULT.store(mult.to_bits() as usize, Ordering::Relaxed);
            Ok(Some(if on {
                "Top speed cap x10 — effectively uncapped; kept applied, new vehicles included.".into()
            } else {
                "Top speed back to the game's own cap.".into()
            }))
        }
        ("vehicle.drift_tier", Value::Index(tier)) => {
            DRIFT_TIER.store(tier.min(4), Ordering::Relaxed);
            // A new tier is a new pair: the keeper fits it right away on
            // the vehicle being driven while the toggle is on.
            *DRIFT_VEH.lock().unwrap_or_else(|e| e.into_inner()) = None;
            Ok(Some(format!(
                "Drift tyre tier {} picked{}.",
                tier.min(4) + 1,
                if DRIFT_ON.load(Ordering::Relaxed) {
                    " — being fitted"
                } else {
                    "; it applies while Drift tyres is on"
                }
            )))
        }

        ("display.esp", Value::Index(i)) => {
            let (_, range) = esp_state();
            set_esp(i, range);
            crate::settings::save_current();
            Ok(Some(if i % 4 == 0 {
                "ESP off.".into()
            } else {
                "ESP on: entities show through walls — police blue, hostile red, dead grey, vehicles amber.".into()
            }))
        }
        ("display.esp_range", Value::Index(i)) => {
            let (mode, _) = esp_state();
            set_esp(mode, i);
            crate::settings::save_current();
            Ok(None)
        }
        ("player.super_strength", Value::Bool(on)) => {
            SUPER_STRENGTH.store(on, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "Super strength on: your punches launch people.".into()
            } else {
                "Super strength off.".into()
            }))
        }
        ("misc.auto_skip", Value::Bool(on)) => {
            FAIL_SKIP.store(on, Ordering::Relaxed);
            if !on {
                FAIL_ARMED.store(0, Ordering::Relaxed);
            }
            crate::settings::save_current();
            Ok(Some(if on {
                "Auto-skip on: when you go down, the fail screen's skip is pressed for you.".into()
            } else {
                "Auto-skip off.".into()
            }))
        }
        ("people.story_killable", Value::Bool(on)) => {
            KILLABLE_ON.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Story characters can now be killed — their protection is lifted around you.".into()
            } else {
                "Story characters protected again.".into()
            }))
        }
        ("player.fly", Value::Bool(on)) => {
            FLY_ON.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Fly on: W/S forward, A/D strafe, Space/Ctrl up and down, Shift x3 — collisions stay live.".into()
            } else {
                "Fly off.".into()
            }))
        }
        ("player.fly_speed", Value::Number(n)) => {
            FLY_SPEED.store(
                (n as f32).clamp(4.0, 90.0).to_bits() as u64,
                Ordering::Relaxed,
            );
            crate::settings::save_current();
            Ok(None)
        }
        ("vehicle.auto_repair", Value::Bool(on)) => {
            CAR_FIX_ON.store(on, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "Auto-repair on: the car is fixed every second.".into()
            } else {
                "Auto-repair off.".into()
            }))
        }
        ("vehicle.always_clean", Value::Bool(on)) => {
            CAR_CLEAN_ON.store(on, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "Always clean on: dirt, mud, wet and decals are held at zero.".into()
            } else {
                "Always clean off.".into()
            }))
        }
        ("people.riot", Value::Bool(on)) => {
            RIOT_ON.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Riot on: the people around you arm themselves and fight each other.".into()
            } else {
                "Riot off: the turned ones calm down.".into()
            }))
        }
        ("vehicle.doors", _) => asked(
            Request::VehicleDoors,
            "Asked the title for the doors.".into(),
        ),
        ("vehicle.dashfwd", _) => asked(
            Request::VehicleKick(36.0, 0.0, 1.5),
            "Asked for the dash.".into(),
        ),
        ("vehicle.bigjump", _) => asked(
            Request::VehicleKick(10.0, 0.0, 22.0),
            "Asked for the jump.".into(),
        ),
        ("vehicle.sidejump", _) => asked(
            Request::VehicleKick(10.0, 18.0, 12.0),
            "Asked for the hop sideways.".into(),
        ),
        ("vehicle.autopilot", Value::Bool(on)) => asked(
            Request::Autopilot(on),
            if on {
                "Asked the title to drive you to the waypoint.".into()
            } else {
                "Autopilot off.".into()
            },
        ),
        ("people.play_nearest", _) => asked(
            Request::PlayNearest,
            "Asked the title to make you the nearest person.".into(),
        ),
        ("people.back_to_me", _) => asked(
            Request::BackToMe,
            "Asked the title to make you yourself again.".into(),
        ),
        ("people.slot_save", _) => asked(
            Request::SaveCharacterSlot(PED_SLOT_INDEX.load(Ordering::Relaxed)),
            format!(
                "Saving the current character to slot {}.",
                PED_SLOT_INDEX.load(Ordering::Relaxed) + 1
            ),
        ),
        (
            id @ ("people.slot1" | "people.slot2" | "people.slot3" | "people.slot4"
            | "people.slot5" | "people.slot6" | "people.slot7" | "people.slot8"
            | "people.slot9" | "people.slot10"),
            _,
        ) => {
            let (_, i) = slot_of(id).expect("a character slot row has a slot index");
            asked(
                Request::PlayCharacterSlot(i),
                format!("Loading character slot {}.", i + 1),
            )
        }
        (id, _) if id.starts_with("people.spawnped_") => {
            let Some(model) = catalog_spawn_key(id) else {
                return Some(Err(
                    "This model is not in the built-in character catalog.".into()
                ));
            };
            let name = crate::peds::find(model).map_or("character", |entry| entry.name);
            asked(
                Request::SpawnModel(model),
                format!("Spawning {name} nearby."),
            )
        }
        (id, _) if id.starts_with("people.model_") => {
            let Some(model) = catalog_model_key(id) else {
                return Some(Err(
                    "This model is not in the built-in character catalog.".into()
                ));
            };
            let name = crate::peds::find(model).map_or("character", |entry| entry.name);
            asked(
                Request::PlayModel(model),
                format!("Loading {name}; you become it when ready."),
            )
        }
        ("people.guards", _) => {
            let count = GUARD_SIZES[GUARD_COUNT.load(Ordering::Relaxed) % GUARD_SIZES.len()];
            asked(
                Request::SpawnGuards(count),
                format!("Asked the title for {count} bodyguard(s)."),
            )
        }
        ("people.guards_count", Value::Index(i)) => {
            GUARD_COUNT.store(i, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(None)
        }
        ("people.guards_dismiss", _) => asked(
            Request::DismissGuards,
            "Asked the title to dismiss the bodyguards.".into(),
        ),
        ("people.spawn_copy", _) => asked(
            Request::SpawnCopyNearest,
            "Asked the title for a copy of the nearest person.".into(),
        ),
        ("people.spawn_mandy", _) => asked(
            Request::SpawnPeds {
                model: MANDY_MODEL,
                count: 1,
                kind: 2,
            },
            "Asked the title for Mandy.".into(),
        ),
        ("people.spawn_vicki", _) => asked(
            Request::SpawnPeds {
                model: VICKI_MODEL,
                count: 1,
                kind: 2,
            },
            "Asked the title for Vicki.".into(),
        ),
        ("people.spawn_enemy", _) => asked(
            Request::SpawnPeds {
                model: SOLDIER_MODEL,
                count: 1,
                kind: 3,
            },
            "Asked the title for an enemy.".into(),
        ),
        ("misc.skip_checkpoint", _) => asked(
            Request::SkipCheckpoint,
            "Asked the title to skip to the next checkpoint.".into(),
        ),
        ("vehicle.make_mine", _) => asked(
            Request::MakeMine,
            "Asked the title to make this vehicle yours.".into(),
        ),
        ("vehicle.bring_mine", _) => asked(
            Request::BringMine,
            "Asked the title to bring your vehicle.".into(),
        ),
        ("vehicle.remove_tracker", _) => asked(
            Request::RemoveTracker,
            "Asked the title to strip the tracker.".into(),
        ),
        ("vehicle.forget_mine", _) => asked(
            Request::ForgetMine,
            "Asked the title to forget your vehicle.".into(),
        ),
        ("teleport.objective", _) => asked(
            Request::TeleportObjective,
            "Asked the title to take you to the mission objective.".into(),
        ),
        ("preset.drive" | "preset.chaos" | "preset.calm", _) => {
            // CptnMath's presets, exact bundles: Drive keeps the car
            // whole and the police off, Chaos arms the riot, Calm
            // settles everything back. Each member is applied through
            // the menu's own path — no duplicated logic.
            let bundles: &[(&str, bool)] = match id {
                "preset.drive" => &[
                    ("vehicle.god", true),
                    ("vehicle.auto_repair", true),
                    ("player.never_wanted", true),
                ],
                "preset.chaos" => &[
                    ("people.riot", true),
                    ("weapons.explosive_ammo", true),
                    ("weapons.no_reload", true),
                ],
                _ => &[
                    ("vehicle.god", false),
                    ("vehicle.auto_repair", false),
                    ("player.never_wanted", false),
                    ("people.riot", false),
                    ("weapons.explosive_ammo", false),
                    ("weapons.no_reload", false),
                ],
            };
            let mut done = 0;
            let mut failed = Vec::new();
            for &(member, want) in bundles {
                if available(member).is_some_and(|answer| answer.is_err()) {
                    failed.push(member);
                    continue;
                }
                match apply(member, Value::Bool(want)) {
                    Some(Ok(_)) => done += 1,
                    _ => failed.push(member),
                }
            }
            let name = id.strip_prefix("preset.").unwrap_or(id);
            if failed.is_empty() {
                Ok(Some(format!("{name} preset applied ({done} settings).")))
            } else {
                Err(format!(
                    "{name} partly applied — failed: {}",
                    failed.join(", ")
                ))
            }
        }
        ("teleport.slot", Value::Number(n)) => {
            let i = (n as usize).clamp(1, 10) - 1;
            SLOT_INDEX.store(i, Ordering::Relaxed);
            Ok(None)
        }
        ("teleport.slot_save", _) => asked(
            Request::SaveSlot(SLOT_INDEX.load(Ordering::Relaxed)),
            format!(
                "Saving position to slot {}.",
                SLOT_INDEX.load(Ordering::Relaxed) + 1
            )
            .into(),
        ),
        ("camera.freecam", Value::Bool(on)) => {
            FREECAM_ON.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Freecam on: the player freezes, WASD + Space/Ctrl fly the camera, Shift x3 — the look follows your mouse.".into()
            } else {
                "Freecam off.".into()
            }))
        }
        ("teleport.forward50", _) => {
            asked(Request::NudgeForward, "Asked to jump 50 m forward.".into())
        }
        ("teleport.up20", _) => asked(Request::NudgeUp, "Asked to jump 20 m up.".into()),
        ("vehicle.bring_nearest", _) => asked(
            Request::BringNearestVehicle,
            "Asked the title to bring the nearest vehicle.".into(),
        ),
        ("teleport.slot1", _) => asked(Request::TeleportSlot(0), "Asked to jump to slot 1.".into()),
        ("teleport.slot2", _) => asked(Request::TeleportSlot(1), "Asked to jump to slot 2.".into()),
        ("teleport.slot3", _) => asked(Request::TeleportSlot(2), "Asked to jump to slot 3.".into()),
        ("teleport.slot4", _) => asked(Request::TeleportSlot(3), "Asked to jump to slot 4.".into()),
        ("teleport.slot5", _) => asked(Request::TeleportSlot(4), "Asked to jump to slot 5.".into()),
        ("teleport.slot6", _) => asked(Request::TeleportSlot(5), "Asked to jump to slot 6.".into()),
        ("teleport.slot7", _) => asked(Request::TeleportSlot(6), "Asked to jump to slot 7.".into()),
        ("teleport.slot8", _) => asked(Request::TeleportSlot(7), "Asked to jump to slot 8.".into()),
        ("teleport.slot9", _) => asked(Request::TeleportSlot(8), "Asked to jump to slot 9.".into()),
        ("teleport.slot10", _) => {
            asked(Request::TeleportSlot(9), "Asked to jump to slot 10.".into())
        }
        ("world.nuke", _) => asked(
            Request::NukeWaypoint,
            "Asked the title to flatten the waypoint.".into(),
        ),
        ("misc.no_black_bars", Value::Bool(on)) => {
            NO_BARS.store(on, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "No black bars on: cinematics play without the letterbox strips.".into()
            } else {
                "No black bars off.".into()
            }))
        }
        ("misc.hide_hud", Value::Bool(on)) => {
            HIDE_HUD.store(on, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "Hide HUD on: the game's interface is not drawn. The menu still is.".into()
            } else {
                "Hide HUD off.".into()
            }))
        }
        ("misc.skip_cutscenes", Value::Bool(on)) => {
            SKIP_CUTSCENES.store(on, Ordering::Relaxed);
            if !on {
                SCENE_FIRST.store(0, Ordering::Relaxed);
                SCENE_GAVE_UP.store(false, Ordering::Relaxed);
            }
            crate::settings::save_current();
            Ok(Some(if on {
                "Skip cutscenes on: the skip input is held for you while one plays.".into()
            } else {
                "Skip cutscenes off.".into()
            }))
        }
        ("world.pause", Value::Bool(on)) => {
            PAUSE_ON.store(on, Ordering::Relaxed);
            let rate = wanted_time_rate();
            asked(
                Request::TimeScale(rate),
                if on {
                    "Game paused: the time scale is pinned at zero — the world stops, the menu keeps working.".into()
                } else {
                    "Game unpaused.".into()
                },
            )
        }
        ("menu.slowmo", Value::Index(i)) => {
            MENU_SLOWMO_MODE.store(i.min(3), Ordering::Relaxed);
            // The choice can only be made with the menu open, so the
            // engagement follows it at once: a mode picked holds the
            // world now, off lets go.
            MENU_SLOWMO_ENGAGED.store(i.min(3) != 0, Ordering::Relaxed);
            ask(Request::TimeScale(wanted_time_rate()));
            crate::settings::save_current();
            Ok(Some(match i.min(3) {
                1 => "While the menu is open the world runs at half speed.".into(),
                2 => "While the menu is open the world runs at quarter speed.".into(),
                3 => "While the menu is open the world is paused.".into(),
                _ => "The world keeps its speed while the menu is open.".into(),
            }))
        }
        ("world.slow_motion", Value::Bool(on)) => {
            SLOWMO_ON.store(on, Ordering::Relaxed);
            let rate = wanted_time_rate();
            asked(
                Request::TimeScale(rate),
                if on {
                    format!(
                        "Slow motion on: the time scale runs at {:.2}.",
                        f32::from_bits(SLOWMO_SCALE.load(Ordering::Relaxed) as u32)
                    )
                } else {
                    "Slow motion off.".into()
                },
            )
        }
        ("world.slowmo_scale", Value::Number(v)) => {
            // 0.05..2.0: below 1.0 is the slow motion, above it the
            // world's fast forward — same native, same keeper.
            let scale = v.clamp(0.05, 2.0) as f32;
            SLOWMO_SCALE.store(scale.to_bits() as u64, Ordering::Relaxed);
            if SLOWMO_ON.load(Ordering::Relaxed) {
                ask(Request::TimeScale(wanted_time_rate()));
            }
            Ok(Some(format!("Time scale set to {scale:.2}.")))
        }
        ("world.clear_radius", Value::Number(v)) => {
            let r = (v.round().clamp(5.0, 120.0)) as u32;
            CLEAR_RADIUS.store((r as f32).to_bits() as u64, Ordering::Relaxed);
            Ok(Some(format!("Clear area radius set to {r} m.")))
        }
        ("world.clear_area", _) => asked(
            Request::ClearArea,
            "Asked to clear the area around the player.".into(),
        ),
        ("vehicle.remove_tracer", _) => asked(
            Request::VehicleClean,
            "Asked to clear the live vehicle's stolen/wanted state and remove its map markers."
                .into(),
        ),
        ("teleport.undo", _) => {
            let Some(back) = *LAST_TP.lock().unwrap_or_else(|e| e.into_inner()) else {
                return Some(Err("Nothing to undo yet — teleport somewhere first.".into()));
            };
            asked(
                Request::Teleport { to: back },
                format!(
                    "Asked to go back to ({:.1}, {:.1}, {:.1}).",
                    back[0], back[1], back[2]
                ),
            )
        }
        ("teleport.waypoint", _) => asked(Request::Waypoint, "Asked for the waypoint.".into()),
        ("vehicle.fuel", Value::Bool(on)) => {
            FUEL_KEEP.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Infinite fuel and nitro: the tank and the nitro are kept full.".into()
            } else {
                "Fuel and nitro run as the title has them.".into()
            }))
        }
        ("vehicle.nitro", Value::Bool(on)) => {
            NITRO.store(on, Ordering::Relaxed);
            if !on {
                // The vehicle keeps its mod: nothing is taken off, the
                // next vehicle simply does not get it either.
                *NITRO_VEH.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            Ok(Some(if on {
                "Nitro: the mod is installed on the vehicle and kept charged; each new vehicle gets it.".into()
            } else {
                "Nitro left as each vehicle came with it.".into()
            }))
        }
        ("spawn.inside", Value::Bool(on)) => {
            SPAWN_INSIDE.store(on, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "Spawn inside on: you take the driver's seat as soon as the vehicle lands.".into()
            } else {
                "Spawn inside off: the vehicle appears in front of you.".into()
            }))
        }
        ("player.lock_cash", Value::Bool(on)) => {
            if on {
                let now = CASH_BAL.load(Ordering::Relaxed).max(0);
                LOCK_CASH.store(now, Ordering::Relaxed);
                Ok(Some(format!("Cash locked at {now}: what you spend is paid back.")))
            } else {
                LOCK_CASH.store(-1, Ordering::Relaxed);
                Ok(Some("Cash lock off.".into()))
            }
        }
        ("player.lock_bank", Value::Bool(on)) => {
            if on {
                let now = BANK.load(Ordering::Relaxed).max(0);
                LOCK_BANK.store(now, Ordering::Relaxed);
                Ok(Some(format!("Bank locked at {now}: what you spend or transfer is deposited back.")))
            } else {
                LOCK_BANK.store(-1, Ordering::Relaxed);
                Ok(Some("Bank lock off.".into()))
            }
        }
        ("vehicle.brake_power", Value::Index(i)) => {
            BRAKE_POWER.store(i.min(3), Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(match i.min(3) {
                1 => "Brake power x2: the brakes bite twice as hard.".into(),
                2 => "Brake power x3.".into(),
                3 => "Brakes instant: the car stops dead the moment you brake.".into(),
                _ => "Brake power stock.".into(),
            }))
        }
        ("player.super_jump", Value::Bool(on)) => {
            SUPERJUMP_ON.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Super jump on: jumps climb to the height below and land on your feet.".into()
            } else {
                "Super jump off.".into()
            }))
        }
        ("player.jump_height", Value::Number(v)) => {
            let h = (v as f32).clamp(2.0, 50.0);
            SUPERJUMP_HEIGHT.store(h.to_bits() as u64, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(format!("Jump height set to {h:.0} m.")))
        }
        ("vehicle.break_doors", _) => {
            for door in 0..6u64 {
                ask(Request::NativeOn {
                    target: NativeTarget::Vehicle,
                    hash: SET_VEHICLE_DOOR_BROKEN,
                    args: vec![door, 0],
                });
            }
            Ok(Some("Asked to break the vehicle's doors off.".into()))
        }
        ("vehicle.steer_bias", Value::Number(v)) => {
            let bias = v.clamp(-1.0, 1.0) as f32;
            STEER_BIAS.store(bias.to_bits() as u64, Ordering::Relaxed);
            asked(
                Request::NativeOn {
                    target: NativeTarget::Vehicle,
                    hash: SET_VEHICLE_STEER_BIAS,
                    args: vec![bias.to_bits() as u64],
                },
                format!("Asked for a steering bias of {bias:+.1}."),
            )
        }
        ("vehicle.opacity", Value::Number(v)) => {
            let pct = v.round().clamp(0.0, 100.0) as u64;
            OPACITY_PCT.store(pct, Ordering::Relaxed);
            if pct >= 100 {
                asked(
                    Request::NativeOn {
                        target: NativeTarget::Vehicle,
                        hash: RESET_ENTITY_ALPHA,
                        args: vec![],
                    },
                    "Asked for the vehicle's own opacity back.".into(),
                )
            } else {
                let alpha = pct * 255 / 100;
                asked(
                    Request::NativeOn {
                        target: NativeTarget::Vehicle,
                        hash: SET_ENTITY_ALPHA,
                        args: vec![alpha, 0],
                    },
                    format!("Asked for {pct}% opacity."),
                )
            }
        }
        ("vehicle.no_key", Value::Bool(on)) => {
            NO_KEY.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "No key needed: the vehicle you're in never asks for the Key Cloner — stolen or spawned, its engine starts.".into()
            } else {
                "Keys as the title has them: a car not bought asks for the Key Cloner again.".into()
            }))
        }
        ("spawn.cheat", Value::Number(n)) => {
            let number = (n.round() as i64).clamp(0, 350) as u32;
            SPAWN_CHEAT.store(i64::from(number), Ordering::Relaxed);
            asked(
                Request::Cheat(number),
                format!(
                    "Asked the title for its cheat {number}. Which vehicle each holds is not known yet."
                ),
            )
        }
        ("spawn.sanchez", _) => asked(
            Request::Cheat(CHEAT_SANCHES),
            "Asked the title for its cheat 14 — the Sanchez Cross.".into(),
        ),
        ("display.no_vignette", Value::Bool(on)) => {
            VIGNETTE_OFF.store(on, Ordering::Relaxed);
            if on {
                asked(
                    Request::Vignette,
                    "No vignette: the animpostfx stacks' strength is zeroed.".into(),
                )
            } else {
                Ok(Some("Vignette effects run as the title has them.".into()))
            }
        }
        ("world.clear_area_loop", Value::Bool(on)) => {
            CLEAR_LOOP.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Clear area: the sweep runs twice a second at the slider's radius.".into()
            } else {
                "Clear area: continuous mode off.".into()
            }))
        }
        ("sbx.shockwave", _) => {
            SBX_SHOCKWAVE_ARMED.store(true, Ordering::Relaxed);
            Ok(Some("Asked for a shockwave around you.".into()))
        }
        ("sbx.forcefield", Value::Bool(on)) => {
            SBX_FIELD.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Force field on: whatever comes close is pushed away.".into()
            } else {
                "Force field off.".into()
            }))
        }
        ("sbx.earthquake", _) => {
            SBX_QUAKE_UNTIL.store(0, Ordering::Relaxed);
            // Armed inside the tick: ten seconds of jolts.
            SBX_QUAKE_ARMED.store(true, Ordering::Relaxed);
            Ok(Some("Asked for an earthquake — ten seconds of it.".into()))
        }
        ("sbx.inverter", Value::Bool(on)) => {
            SBX_INVERTER.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Gravity inverter on: everything around you floats up.".into()
            } else {
                "Gravity inverter off — gravity handed back.".into()
            }))
        }
        ("sbx.lowgrav", Value::Bool(on)) => {
            SBX_LOWGRAV.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Low-gravity cars on: vehicles float over the bumps.".into()
            } else {
                "Low-gravity cars off.".into()
            }))
        }
        ("sbx.meteor", Value::Bool(on)) => {
            SBX_METEOR.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Meteor shower on — never inside twelve metres of you.".into()
            } else {
                "Meteor shower off.".into()
            }))
        }
        ("sbx.chain", Value::Bool(on)) => {
            SBX_CHAIN.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Chain explosions on: a wreck sets off what is next to it.".into()
            } else {
                "Chain explosions off.".into()
            }))
        }
        ("sbx.gun", Value::Index(i)) => {
            let i = i.min(8);
            SBX_GUN.store(i, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(match i {
                1 => "Freeze gun: shoot something to pin it — shoot again to let it go.".into(),
                2 => "Gravity gun: what you shoot floats up for a few seconds.".into(),
                3 => "Ragdoll gun: people you shoot fall over, then get back up.".into(),
                4 => "Delete gun: what you shoot is gone — careful, no undo.".into(),
                5 => "Money gun: cash drops where your shots land — pick it up.".into(),
                6 => "Slingshot gun: what you shoot is thrown the way you look.".into(),
                7 => "Teleport gun: a shot takes you to what it hits, once a second.".into(),
                8 => "Vehicle gun: every shot fires a vehicle the way you look.".into(),
                _ => "The fun guns are off.".into(),
            }))
        }
        ("sbx.firetrail", Value::Bool(on)) => {
            SBX_FIRETRAIL.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Fire trail on: fires behind you as you move.".into()
            } else {
                "Fire trail off.".into()
            }))
        }
        ("sbx.ignition", Value::Bool(on)) => {
            SBX_IGNITION.store(on, Ordering::Relaxed);
            Ok(Some(if on {
                "Ignition touch on: people you brush against catch fire.".into()
            } else {
                "Ignition touch off.".into()
            }))
        }

        ("sbx.carrain", Value::Bool(on)) => {
            RAIN_CAR_ON.store(on, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "Car rain on: vehicles fall out of the sky around you.".into()
            } else {
                "Car rain off — what fell stays.".into()
            }))
        }
        ("sbx.pedrain", Value::Bool(on)) => {
            RAIN_PED_ON.store(on, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "Ped rain on: people fall out of the sky around you.".into()
            } else {
                "Ped rain off — what fell stays.".into()
            }))
        }

        ("sbx.zombie", Value::Bool(on)) => {
            SBX_ZOMBIE.store(on, Ordering::Relaxed);
            if !on {
                ZOMBIE_CLEAR.store(true, Ordering::Relaxed);
            }
            Ok(Some(if on {
                "Zombie mode on: half the people around turn — fists, and they're coming.".into()
            } else {
                "Zombie mode off: the turned are let go.".into()
            }))
        }
        ("sbx.tornado", Value::Bool(on)) => {
            SBX_TORNADO.store(on, Ordering::Relaxed);
            if !on {
                SBX_TORNADO_AT.lock().unwrap_or_else(|e| e.into_inner()).3 = 0;
            }
            Ok(Some(if on {
                "Tornado on: a funnel wanders around you and throws what it reaches.".into()
            } else {
                "Tornado off.".into()
            }))
        }
        ("sbx.hole", Value::Bool(on)) => {
            SBX_HOLE.store(on, Ordering::Relaxed);
            if !on {
                *SBX_HOLE_AT.lock().unwrap_or_else(|e| e.into_inner()) = (0.0, 0.0, 0.0);
            }
            Ok(Some(if on {
                "Black hole on: a point ahead of you pulls everything in — what reaches the core is gone.".into()
            } else {
                "Black hole off.".into()
            }))
        }
        ("sbx.tk_pick", _) => {
            SBX_TK_ARMED.store(1, Ordering::Relaxed);
            Ok(Some("Telekinesis: what you look at floats in front of you — Throw sends it.".into()))
        }
        ("sbx.tk_throw", _) => {
            SBX_TK_ARMED.store(2, Ordering::Relaxed);
            Ok(Some("Telekinesis: thrown the way you look.".into()))
        }
        ("sbx.dash", _) => {
            SBX_DASH_ARMED.store(true, Ordering::Relaxed);
            Ok(Some("Asked for a dash the way you look.".into()))
        }
        ("sbx.slam", _) => {
            // The take-off check itself happens in the tick — arming
            // covers both presses (already in the air, or mid-jump).
            // u64::MAX is "pending": the tick turns it into its own
            // frame count plus the arming window — apply has no frame.
            SLAM_ARMED.store(u64::MAX, Ordering::Relaxed);
            SLAM_STARTED.store(0, Ordering::Relaxed);
            Ok(Some("Ground slam armed — get some air.".into()))
        }
        ("sbx.eject", _) => {
            SBX_EJECT_ARMED.store(true, Ordering::Relaxed);
            Ok(Some("Asked for the ejector seat.".into()))
        }
        ("world.traffic_density", Value::Index(i)) => {
            let i = i.min(6);
            TRAFFIC_DENSITY.store(i, Ordering::Relaxed);
            NO_TRAFFIC.store(i == 0, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if i == 4 {
                "Traffic density back to the game's own.".into()
            } else {
                format!("Traffic density held at x{} every update.", DENSITY_STEPS[i])
            }))
        }
        ("world.ped_density", Value::Index(i)) => {
            let i = i.min(6);
            PED_DENSITY.store(i, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if i == 4 {
                "Pedestrian density back to the game's own.".into()
            } else {
                format!("Pedestrian density held at x{} every update.", DENSITY_STEPS[i])
            }))
        }
        ("world.gravity", Value::Index(i)) => {
            let i = i.min(3);
            WORLD_GRAVITY.store(i, Ordering::Relaxed);
            crate::settings::save_current();
            asked(
                Request::Native {
                    hash: SET_GRAVITY_LEVEL,
                    args: vec![i as u64],
                },
                if i == 0 {
                    "World gravity back to normal.".into()
                } else {
                    format!("Asked for world gravity level {i}.")
                },
            )
        }
        ("world.freeze_traffic", Value::Bool(on)) => {
            FREEZE_TRAFFIC.store(on, Ordering::Relaxed);
            if !on {
                FREEZE_LIFT_TRAFFIC.store(true, Ordering::Relaxed);
            }
            Ok(Some(if on {
                "Traffic frozen: the vehicles around you stop dead, newcomers pinned as they come.".into()
            } else {
                "Traffic let go.".into()
            }))
        }
        ("world.freeze_peds", Value::Bool(on)) => {
            FREEZE_PEDS.store(on, Ordering::Relaxed);
            if !on {
                FREEZE_LIFT_PEDS.store(true, Ordering::Relaxed);
            }
            Ok(Some(if on {
                "Pedestrians frozen: the people around you stop dead, newcomers pinned as they come.".into()
            } else {
                "Pedestrians let go.".into()
            }))
        }
        ("world.sea_level", Value::Index(i)) => {
            let i = i.min(SEA_LEVELS.len() - 1);
            SEA_LEVEL.store(i, Ordering::Relaxed);
            crate::settings::save_current();
            SEA_ARMED.store(true, Ordering::Relaxed);
            Ok(Some(if i == 0 {
                "Asked for the sea back at its own level.".into()
            } else {
                format!("Asked for the sea {:.0} m — the quads shift on the game thread.", SEA_LEVELS[i])
            }))
        }
        ("world.no_traffic", Value::Bool(on)) => {
            NO_TRAFFIC.store(on, Ordering::Relaxed);
            TRAFFIC_DENSITY.store(if on { 0 } else { 4 }, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "No traffic: the title's density is held at zero every update.".into()
            } else {
                "Traffic runs again.".into()
            }))
        }
        ("player.never_wanted", Value::Bool(on)) => {
            NEVER_WANTED.store(on, Ordering::Relaxed);
            Ok(Some(
                if on {
                    "The wanted level is cleared whenever it rises."
                } else {
                    "The wanted level is the title's again."
                }
                .into(),
            ))
        }
        ("time.hour", Value::Number(hour)) => {
            let hour = (hour.round() as i32).rem_euclid(24);
            asked(Request::Hour(hour), format!("Asked for {hour}:00."))
        }
        ("time.forward", _) => asked(Request::Hours(1), "Asked for an hour on.".into()),
        ("time.back", _) => asked(Request::Hours(-1), "Asked for an hour back.".into()),
        ("time.paused", Value::Bool(on)) => asked(
            Request::ClockPaused(on),
            if on {
                "Asked for the clock to stop."
            } else {
                "Asked for the clock to run."
            }
            .into(),
        ),
        ("people.save_bodyswap", Value::Bool(on)) => {
            SAVE_BODY_SWAP.store(on, Ordering::Relaxed);
            if !on {
                // No stale body may come back next session: the key
                // leaves the file the moment the saving stops — and
                // the swap's body shape save goes with it.
                let before = BODY_SAVED.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some(old) = before {
                    forget_swap_shape(old);
                }
                crate::settings::write_through(|doc| doc.remove("body.saved"));
            }
            Ok(Some(
                if on {
                    "Body swaps are saved and come back next session."
                } else {
                    "Body swaps are not saved anymore."
                }
                .into(),
            ))
        }
        ("time.system", Value::Bool(on)) => {
            CLOCK_SYNC.store(on, Ordering::Relaxed);
            Ok(Some(
                if on {
                    "The time of day follows the PC's clock."
                } else {
                    "The time of day is the title's again."
                }
                .into(),
            ))
        }
        ("weather.type", Value::Index(choice)) => {
            let Some(name) = WEATHER_NAMES.get(choice) else {
                return Some(Err("No such weather.".into()));
            };
            // Forced the way the title keeps it: now and persistent,
            // the clouds switched at once — the cycle stops instead of
            // carrying the pick away a minute later.
            let hash = joaat(name);
            WEATHER_WANTED.store(hash as u64, Ordering::Relaxed);
            asked(
                Request::Native {
                    hash: SET_WEATHER_TYPE,
                    args: vec![hash as u64, 1, 1, 0, 0, 2, 0],
                },
                format!("Asked for {name}, kept."),
            )
        }
        ("weather.rain", Value::Index(i)) => {
            let i = i.min(RAIN_MODS.len() - 1);
            // Rain and snow share the one script modifier: picking rain
            // lets the snow go first.
            if WEATHER_SNOW.load(Ordering::Relaxed) != 0 && i != 0 {
                WEATHER_SNOW.store(0, Ordering::Relaxed);
            }
            WEATHER_RAIN.store(i, Ordering::Relaxed);
            crate::settings::save_current();
            match RAIN_MODS[i] {
                None => {
                    TC_CLEAR_ARMED.store(true, Ordering::Relaxed);
                    Ok(Some("The weather decides the rain again.".into()))
                }
                Some(module) => {
                    TC_ARMED.lock().unwrap_or_else(|e| e.into_inner()).replace((joaat(module), 1.0));
                    Ok(Some(format!("Asked for {module} as the sky's precipitation.")))
                }
            }
        }
        ("weather.wind", Value::Index(i)) => {
            let i = i.min(WIND_SPEEDS.len() - 1);
            WEATHER_WIND.store(i, Ordering::Relaxed);
            crate::settings::save_current();
            let speed = WIND_SPEEDS[i];
            asked(
                Request::Native {
                    hash: SET_WIND_SPEED,
                    args: vec![speed.to_bits() as u64],
                },
                if speed < 0.0 {
                    "The weather decides the wind again.".into()
                } else {
                    format!("Asked for a wind of {speed:.0} m/s.")
                },
            )
        }
        ("weather.snow", Value::Index(i)) => {
            let i = i.min(SNOW_LEVELS.len());
            WEATHER_SNOW.store(i, Ordering::Relaxed);
            crate::settings::save_current();
            SNOW_APPLY_ARMED.store(true, Ordering::Relaxed);
            Ok(Some(if i == 0 {
                "Asked for the snow to melt — the weather decides again.".into()
            } else {
                "Asked for snow — the sky, the level and the wind follow on the game thread.".into()
            }))
        }
        (id, _) if id.starts_with("weather.more.") => {
            let name = &id["weather.more.".len()..];
            if !WEATHER_EXTRA.iter().any(|(id, _, _)| *id == name) {
                return Some(Err("No such weather type.".into()));
            }
            let hash = joaat(name);
            WEATHER_WANTED.store(hash as u64, Ordering::Relaxed);
            asked(
                Request::Native {
                    hash: SET_WEATHER_TYPE,
                    args: vec![hash as u64, 1, 1, 0, 0, 2, 0],
                },
                format!("Asked for {name}, kept."),
            )
        }
        ("weather.freeze", Value::Bool(on)) => {
            WEATHER_HARD_FROZEN.store(on, Ordering::Relaxed);
            asked(
                Request::Native {
                    hash: SET_WEATHER_TYPE_FROZEN,
                    args: vec![u64::from(on)],
                },
                if on {
                    "Asked for the weather update to stop — no cycle, no transitions.".into()
                } else {
                    "Asked for the weather update to run again.".into()
                },
            )
        }
        ("weather.keep", Value::Bool(on)) => {
            WEATHER_KEEP.store(on, Ordering::Relaxed);
            crate::settings::save_current();
            Ok(Some(if on {
                "Keep this weather on: if a mission or the cycle pushes it away, it is forced back.".into()
            } else {
                "Keep this weather off.".into()
            }))
        }
        ("weather.lightning", _) => asked(
            Request::Native {
                hash: FORCE_LIGHTNING_FLASH,
                args: vec![],
            },
            "Asked for a lightning strike.".into(),
        ),
        ("weather.normal", _) => {
            WX_NORMAL_ARMED.store(true, Ordering::Relaxed);
            Ok(Some("Asked for the game's own weather back — the cycle resumes.".into()))
        }
        // CptnTrainer
        ("gm.info", _) => asked(Request::Info, "Asked for the runtime info.".into()),
        ("gm.noclip", Value::Bool(on)) => {
            NOCLIP.store(on, Ordering::Relaxed);
            asked(
                Request::Noclip(on),
                if on { "Noclip on." } else { "Noclip off." }.into(),
            )
        }

        ("gm.relationship", Value::Number(points)) => {
            let points = points.round().clamp(0.0, 100.0) as i32;
            GM_RELATIONSHIP.store(i64::from(points), Ordering::Relaxed);
            asked(
                Request::Relationship(points),
                format!("Asked for relationship {points}."),
            )
        }
        (id, Value::Number(rank)) if gm_attr(id).is_some() => {
            let Some((character, attribute)) = gm_attr(id) else {
                return None;
            };
            let rank = rank.round().clamp(0.0, 100.0) as i32;
            if let Some(idx) = gm_attr_index(id) {
                GM_ATTRS[idx].store(i64::from(rank), Ordering::Relaxed);
            }
            asked(
                Request::Attribute {
                    character,
                    attribute,
                    rank,
                },
                format!("Asked for {id} = {rank}."),
            )
        }
        (id, _) if gm_weapon(id).is_some() => {
            let hash = gm_weapon(id).expect("checked above");
            asked(Request::AcquireWeapon(hash), format!("Asked for {id}."))
        }
        _ => return None,
    })
}

/// Runs `CPTNTRAINER_GAME_ACTIONS_RUN` on a thread of its own, which only
/// queues.
fn run_script(script: Vec<(f32, Command)>) {
    let spawned = std::thread::Builder::new()
        .name("CptnTrainer-game-actions".into())
        .spawn(move || {
            let start = std::time::Instant::now();
            for (at, command) in script {
                let wait = Duration::from_secs_f32(at).saturating_sub(start.elapsed());
                // In slices, so a shutdown does not wait out a long script.
                let mut left = wait;
                while !left.is_zero() && !quit_requested() {
                    let step = left.min(Duration::from_millis(50));
                    std::thread::sleep(step);
                    left -= step;
                }
                if quit_requested() {
                    return;
                }
                let request = match command {
                    Command::Do(request) => request,
                    Command::WeatherNamed(name) => {
                        let found = GAME
                            .get()
                            .and_then(Game::weather)
                            .and_then(|w| index_of(&w.hashes, joaat(&name)));
                        match found {
                            Some(index) => Request::Weather(index as u32),
                            None => {
                                log(&format!(
                                    "at {at} s: the title has no weather type named {name}"
                                ));
                                continue;
                            }
                        }
                    }
                };
                log(&format!(
                    "at {at} s: asking {request:?} (updates so far: {})",
                    FRAMES.load(Ordering::Relaxed)
                ));
                ask(request);
            }
        });
    match spawned {
        Ok(thread) => {
            *SCRIPT_THREAD.lock().unwrap_or_else(|e| e.into_inner()) = Some(thread);
        }
        Err(_) => log("the script's thread could not be started"),
    }
}

/// The rest of the install: the actions, when the hook is in. `base` and
/// `info` are the title's mapped image, `sites` what the patterns found,
/// `hooked` whether the call site was rewritten.
///
/// # Safety
/// `base` is the title's executable `info` describes, mapped, and its code
/// may run: only reads of it are done here, and the hook was already made.
pub(super) unsafe fn start(base: usize, info: &Image, sites: Sites, hooked: Result<(), String>) {
    super::crashtrap::install();
    super::crashtrap::note_title(base, info.size_of_image as usize);
    // The found config, first thing in the log every run: which port's
    // image, its build, and what the patterns and the natives scan gave.
    log(&format!(
        "config: module {} @ {base:#x} ({}), title build {}",
        super::module_name().unwrap_or_else(|| "?".into()),
        info.size_of_image,
        super::title_build().unwrap_or_else(|| "?".into()),
    ));
    log(&format!(
        "config: sites {}/{} found",
        sites.count(),
        places::SITES
    ));
    for line in &sites.missing {
        log(&format!("config:   not found: {line}"));
    }
    if let Err(why) = &hooked {
        log(&format!("config: hook off: {why}"));
    }
    if hooked.is_err() {
        return;
    }
    let (Some(update), Some(defer)) = (sites.get(Site::CheatsUpdate), sites.get(Site::Defer))
    else {
        return;
    };
    // SAFETY: the natives' scan reads the image's code and its unwind
    // table; none of it is written.
    let natives = unsafe { natives::find(base, info) };
    // CptnMath's script thread hook: the creation natives and the
    // script events find their caller's script through the thread's
    // TLS — they answer nothing on the main thread this loop runs on,
    // so the spawns and the checkpoint skip post their work there.
    // SAFETY: the image is mapped, nothing else is hooked yet.
    if unsafe { !scriptthread::install(base, natives.clone()) } {
        log("config: script thread hook off — the script spawns will not answer");
    }
    let game = Game {
        base,
        size: info.size_of_image as usize,
        // SAFETY: the addresses of the title's functions, found by their patterns.
        cheats_update: unsafe {
            std::mem::transmute::<usize, unsafe extern "win64" fn()>(base + update)
        },
        // SAFETY: as above.
        defer: unsafe {
            std::mem::transmute::<usize, unsafe extern "win64" fn(u32, *const Closure)>(
                base + defer,
            )
        },
        sites,
        natives,
    };
    log(&format!(
        "config: natives: {} found by their handlers ({} hashes at two handlers, {} shapes outside a function)",
        game.natives.len(),
        game.natives.repeated,
        game.natives.unplaced
    ));
    WORLD_ON.store(
        [PLAYER_PED_ID, GET_ENTITY_COORDS]
            .iter()
            .all(|&hash| game.natives.find(hash).is_some()),
        Ordering::Relaxed,
    );
    log(&format!(
        "config: on ({}=0 turns it off): the title's cheat update is hooked; {} of {} things found",
        places::ENV,
        game.sites.count(),
        places::SITES,
    ));
    if GAME.set(game).is_err() {
        return;
    }
    // The world watch: a bare memory read twice a second, nothing asked
    // of the title — the player ped's pointer exists in the image's own
    // memory long before any native may be called. First sighting flips
    // the sticky flag the dormant overlay wakes on, and the watch ends.
    // A scan that gave no player-ped place makes the watch blind for
    // good: better a degraded wake than a trainer that sleeps forever.
    let watched = std::thread::Builder::new()
        .name("CptnTrainer-world-watch".into())
        .spawn(|| {
            loop {
                if quit_requested() || WORLD_REACHED.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(game) = GAME.get() {
                    if game.at(Site::PlayerPed).is_none() {
                        log("world: no player-ped place found — the watch cannot answer, the trainer wakes blind");
                        WORLD_REACHED.store(true, Ordering::Relaxed);
                        return;
                    }
                    if game.ped().is_some() {
                        WORLD_REACHED.store(true, Ordering::Relaxed);
                        log("world: the player ped is there — the world is reached");
                        return;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
    if watched.is_err() {
        // No watch will ever answer: better the degraded wake than a
        // trainer asleep for good.
        log("world: the watch could not start — the trainer wakes blind");
        WORLD_REACHED.store(true, Ordering::Relaxed);
    }
    crate::knobs::provide_game(crate::knobs::GameHook {
        available,
        value,
        apply,
        // No money item scans memory any more.
        wake: |_| {},
    });
    provide_player();
    if let Ok(text) = std::env::var("CPTNTRAINER_GAME_ACTIONS_RUN") {
        match parse_script(&text) {
            Ok(script) => run_script(script),
            Err(why) => eprintln!(
                "CptnTrainer: game actions   CPTNTRAINER_GAME_ACTIONS_RUN not used: {why}"
            ),
        }
    }
}

/// The menu's Teleport page and `leonida.teleport`-style asks: the player's
/// position, heading and moves, through the game actions (the title's own
/// natives when they were found, the ped-position write experiment when
/// allowed). Set once the game actions are in.
fn provide_player() {
    crate::knobs::provide_player(crate::knobs::PlayerHook {
        ready: || {
            let game = GAME
                .get()
                .ok_or_else(|| crate::knobs::NO_PLAYER.to_string())?;
            game.ready(&[Site::PlayerPed], true)
        },
        position: || {
            GAME.get()
                .and_then(|_| position())
                .ok_or_else(|| "The player's position is not known yet.".to_string())
        },
        heading,
        teleport: |to, hold_ms| {
            warp(to, hold_ms).ok_or_else(|| {
                "Moving the player is not available: the title's natives for it were not found, and CPTNTRAINER_GAME_ACTIONS_WARP=1 allows the position write experiment.".to_string()
            })?
        },
        place: |name| {
            // The cities' places, measured in game (metres).
            const CITIES: &[(&str, [f32; 3])] = &[
                ("mount_kalaga", [-4023.0, 7205.6, 65.7]),
                ("grassrivers", [-4901.0, -2512.8, 2.8]),
                ("ambrosia", [-2878.4, 4182.5, 23.7]),
                ("leonida_key", [-2888.6, -6388.4, 4.8]),
                ("port_gellhorn", [-6348.0, 3608.4, 8.1]),
                ("vice_beach", [1711.3, 1502.9, 5.1]),
                ("vice_city", [-701.0, 1130.7, 3.2]),
                ("vice", [-701.0, 1130.7, 3.2]),
            ];
            if let Some((_, to)) = CITIES.iter().find(|(n, _)| *n == name) {
                return Some(*to);
            }
            // Any other name reads CPTNTRAINER_TP_<NAME> (upper-cased,
            // non-letters to _) or vp_<name>.txt in the actions folder,
            // "x y z" metres.
            let text = if name == "vice" {
                std::env::var("CPTNTRAINER_VICE_CITY")
                    .ok()
                    .or_else(|| std::fs::read_to_string(out_dir().join("vice.txt")).ok())
            } else {
                // The file's name part is scrubbed like the variable's:
                // a name is mod-controlled text, and a `/` or a `..` in
                // it would read outside the actions folder.
                let scrubbed = name
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect::<String>();
                let key = format!("CPTNTRAINER_TP_{}", scrubbed.to_uppercase());
                std::env::var(key).ok().or_else(|| {
                    std::fs::read_to_string(out_dir().join(format!("vp_{scrubbed}.txt"))).ok()
                })
            }?;
            coords3(&text)
        },
    });
}

/// The last three numbers of `text` as a place (x, y, z), when they are
/// finite: "x y z", "name x y z" and {"name":..,"x":..,"y":..,"z":..}
/// all give it (the coordinates are the line's last numbers).
fn coords3(text: &str) -> Option<[f32; 3]> {
    let mut n: Vec<f32> = Vec::new();
    for token in
        text.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
    {
        if let Ok(v) = token.parse::<f32>() {
            n.push(v);
        }
    }
    match n.len() {
        3.. => {
            let [x, y, z, ..] = &n[n.len() - 3..] else {
                return None;
            };
            [x, y, z]
                .iter()
                .all(|v| v.is_finite())
                .then_some([*x, *y, *z])
        }
        _ => None,
    }
}

#[cfg(test)]
mod character_slot_tests {
    use super::{clean_name, renamable, slot_of};

    #[test]
    fn named_character_slots_are_distinct_from_position_slots() {
        assert_eq!(slot_of("teleport.slot1"), Some((true, 0)));
        assert_eq!(slot_of("teleport.slot10"), Some((true, 9)));
        assert_eq!(slot_of("people.slot1"), Some((false, 0)));
        assert_eq!(slot_of("people.slot10"), Some((false, 9)));
        // The save rows name the slot they just wrote: renamable,
        // resolving to the picked index like the rename rows.
        assert_eq!(slot_of("people.slot_save"), Some((false, 0)));
        assert_eq!(slot_of("teleport.slot_save"), Some((true, 0)));
        assert!(renamable("people.slot1"));
        assert!(renamable("people.slot_rename"));
        assert!(renamable("people.slot_save"));
        assert!(renamable("teleport.slot_save"));
        assert!(!renamable("people.guards"));
    }

    #[test]
    fn slot_names_cannot_break_the_settings_file() {
        assert_eq!(clean_name("  Safe\nName=ignored#  "), "SafeNameignored");
        assert_eq!(clean_name("\r\n"), "");
    }
}

/// Whether `vk` is down, from the key state or the keyboard hook.
/// Forward and right (level) of a camera rotation, for the flights.
fn flight_axes(rotation: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let f = rot_to_dir(rotation);
    let level = (f[0] * f[0] + f[1] * f[1]).sqrt().max(1.0e-4);
    (f, [f[1] / level, -f[0] / level, 0.0])
}

fn pads() -> std::sync::MutexGuard<'static, crate::poll::Pads> {
    NOCLIP_PAD
        .get_or_init(|| Mutex::new(crate::poll::Pads::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// The pad's part of a flight: forward, side, up and fast (L3 held).
fn pad_flight() -> (f32, f32, f32, bool) {
    let mut pads = pads();
    let fast = pads.buttons() & crate::input::PAD_L3 != 0;
    let (lx, ly, _, _, lt, rt) = pads.sticks().unwrap_or((0.0, 0.0, 0.0, 0.0, 0.0, 0.0));
    (ly, lx, rt - lt, fast)
}

/// The pad as editor keys: what XInput button stands for which key.
/// Held: (the fresh or repeating presses, the Back modifier).
fn editor_pad_keys(held_object: bool) -> Vec<u8> {
    static LAST: Mutex<(u16, Option<std::time::Instant>)> = Mutex::new((0, None));
    let buttons = pads().buttons();
    let now = std::time::Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = buttons & !last.0;
    let repeat = last.1.is_some_and(|t| now >= t);
    if fresh != 0 {
        last.1 = Some(now + std::time::Duration::from_millis(320));
    } else if repeat {
        last.1 = Some(now + std::time::Duration::from_millis(90));
    }
    last.0 = buttons;
    // Under the menu nothing acts, and what is held there stays spent.
    if crate::is_open() {
        return Vec::new();
    }
    pad_editor_map(fresh, if repeat { buttons } else { 0 }, buttons, held_object)
}

fn pad_editor_map(fresh: u16, repeating: u16, down: u16, held_object: bool) -> Vec<u8> {
    const UP: u16 = 0x0001;
    const DOWN: u16 = 0x0002;
    const LEFT: u16 = 0x0004;
    const RIGHT: u16 = 0x0008;
    const START: u16 = 0x0010;
    const BACK: u16 = 0x0020;
    const L3: u16 = 0x0040;
    const R3: u16 = 0x0080;
    const LB: u16 = 0x0100;
    const RB: u16 = 0x0200;
    const A: u16 = 0x1000;
    const B: u16 = 0x2000;
    const X: u16 = 0x4000;
    const Y: u16 = 0x8000;
    let map: &[(u16, u8)] = if down & BACK != 0 {
        &[
            (A, 0x75),
            (Y, 0x76),
            (X, b'O'),
            (START, b'B'),
            (B, 0x08),
            (UP, 0x21),
            (DOWN, 0x22),
            (LEFT, b'U'),
            (RIGHT, b'P'),
            (LB, b'N'),
            (RB, 0x09),
            (R3, b'V'),
            (L3, b'H'),
        ]
    } else {
        &[
            (UP, 0x26),
            (DOWN, 0x28),
            (LEFT, 0x25),
            (RIGHT, 0x27),
            (A, 0x0D),
            (B, 0x2E),
            (X, b'T'),
            (Y, b'G'),
            (LB, b'Q'),
            (RB, b'E'),
            (R3, b'X'),
            (START, b'C'),
        ]
    };
    let again = UP | DOWN | LB | RB;
    map.iter()
        .filter(|&&(bit, _)| fresh & bit != 0 || repeating & again & bit != 0)
        // RB + A opens the menu: it places nothing.
        .filter(|&&(bit, _)| !(bit == A && down & RB != 0))
        .map(|&(bit, vk)| match (held_object, vk) {
            // A held object is raised and lowered by the D-pad.
            (true, 0x26) if bit == UP => b'R',
            (true, 0x28) if bit == DOWN => b'F',
            _ => vk,
        })
        .collect()
}

fn key_is_down(vk: u8) -> bool {
    // SAFETY: a Win32 call with no safety requirements.
    let state = unsafe {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(i32::from(vk))
    };
    state as u16 & 0x8000 != 0 || crate::knobs::ll_key(vk)
}

/// The free pointer: its clicks and wheel, added to the keys.
fn editor_mouse(pressed: &mut Vec<u8>) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    static HELD: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let button = |bit: u8, vk: u8| crate::knobs::ll_button(bit).unwrap_or_else(|| key_is_down(vk));
    let now = u8::from(button(0, 0x01)) | u8::from(button(1, 0x02)) << 1;
    let fresh = now & !HELD.swap(now, Ordering::Relaxed);
    if !crate::knobs::editor_cursor() {
        return;
    }
    let notches = crate::knobs::take_wheel();
    if notches != 0 {
        crate::spooner::step_object(-(notches as isize));
    }
    if fresh & 2 != 0 {
        crate::knobs::set_editor_cursor(false);
        return;
    }
    if fresh & 1 == 0 {
        return;
    }
    let mut p = POINT { x: 0, y: 0 };
    let Some((x0, y0, x1, y1)) = crate::knobs::game_rect() else {
        return;
    };
    // SAFETY: a plain query into the local point.
    if unsafe { GetCursorPos(&mut p) } == 0 || p.x < x0 || p.x >= x1 || p.y < y0 || p.y >= y1 {
        return;
    }
    let scale = 1080.0 / (y1 - y0).max(1) as f32;
    let (x, y) = ((p.x - x0) as f32 * scale, (p.y - y0) as f32 * scale);
    if crate::spooner::click(x, y, (x1 - x0) as f32 * scale) == crate::spooner::Click::World {
        pressed.push(0x0D);
    }
}

/// The editor keys that act this tick: a fresh press, then a repeat
/// while held. Nothing while the menu is open or the game is behind.
fn editor_keys() -> Vec<u8> {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut front = 0u32;
    // SAFETY: plain window queries; a null window leaves `front` at zero.
    let ours = unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut front);
        front == GetCurrentProcessId()
    };
    let mut held = EDITOR_HELD.lock().unwrap_or_else(|e| e.into_inner());
    let alt = key_is_down(0x12) || key_is_down(0xA4) || key_is_down(0xA5);
    if !ours || alt || crate::is_open() {
        held.clear();
        return Vec::new();
    }
    let now = std::time::Instant::now();
    let mut out = Vec::new();
    for &vk in crate::spooner::EDITOR_KEYS {
        let at = held.iter().position(|h| h.0 == vk);
        // On ZQSD, Q flies left: A takes its place to turn.
        let physical = if vk == b'Q' && crate::knobs::zqsd() { b'A' } else { vk };
        match (key_is_down(physical), at) {
            (true, None) => {
                out.push(vk);
                held.push((vk, now + std::time::Duration::from_millis(320)));
            }
            (true, Some(i)) if now >= held[i].1 && crate::spooner::repeats(vk) => {
                out.push(vk);
                held[i].1 = now + std::time::Duration::from_millis(70);
            }
            (false, Some(i)) => {
                held.swap_remove(i);
            }
            _ => {}
        }
    }
    out
}
