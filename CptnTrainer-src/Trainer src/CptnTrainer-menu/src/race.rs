// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Race mode for the Editor Mode's scenes: a spawn / teleport point, a
//! start, checkpoints and a finish are objects of the editor like any
//! other (they are in the hierarchy, move, turn, undo and are saved with
//! the scene); this module turns them into a race. The player is put on
//! the start (else the spawn point), the checkpoints are taken in the
//! order they were placed, then the finish; a race may have several laps,
//! and at the finish the player goes back to the spawn point.
//!
//! No game in here: positions come in, a HUD list and events go out. The
//! game side reads the markers and teleports the player.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::lang::tr;
use crate::overlay::Cmd;

/// The kinds of marker. They are keys of their own (no game model has
/// them); the model that stands for each in the world is [`model_of`].
pub const SPAWN_KEY: u64 = 0xC0DE_5A70_0000_0001;
pub const CHECKPOINT_KEY: u64 = 0xC0DE_5A70_0000_0002;
pub const START_KEY: u64 = 0xC0DE_5A70_0000_0003;
pub const FINISH_KEY: u64 = 0xC0DE_5A70_0000_0004;
/// prop_am_marker_01a, prop_am_flagpole_race_tri_2m_01b,
/// prop_am_training_marker_01a and prop_am_balloon_display_arch_01a:
/// models the objects list of the game holds.
const SPAWN_MODEL: u64 = 0x2E47_C09B_5A2C_09E2;
const CHECKPOINT_MODEL: u64 = 0xCC1C_E18B_093A_54F6;
const START_MODEL: u64 = 0x5F9E_C541_1D3E_7353;
const FINISH_MODEL: u64 = 0x91C2_564F_1551_4785;

/// What a marker is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Where the player goes back to after the finish.
    Spawn,
    /// Where the race starts.
    Start,
    #[default]
    Checkpoint,
    Finish,
}

pub fn kind_of(key: u64) -> Option<Kind> {
    match key {
        SPAWN_KEY => Some(Kind::Spawn),
        START_KEY => Some(Kind::Start),
        CHECKPOINT_KEY => Some(Kind::Checkpoint),
        FINISH_KEY => Some(Kind::Finish),
        _ => None,
    }
}

/// What the library offers on its Race page, in order.
pub const MARKERS: [(u64, &str); 4] = [
    (SPAWN_KEY, "Spawn / TP point"),
    (START_KEY, "Start line"),
    (CHECKPOINT_KEY, "Checkpoint"),
    (FINISH_KEY, "Finish line"),
];

pub fn is_marker(key: u64) -> bool {
    kind_of(key).is_some()
}

/// The model that stands for `key` in the world: itself for a prop of the
/// game, the marker's prop for a marker.
pub fn model_of(key: u64) -> u64 {
    match key {
        SPAWN_KEY => SPAWN_MODEL,
        CHECKPOINT_KEY => CHECKPOINT_MODEL,
        START_KEY => START_MODEL,
        FINISH_KEY => FINISH_MODEL,
        other => other,
    }
}

pub fn marker_name(key: u64) -> Option<&'static str> {
    MARKERS.iter().find(|(k, _)| *k == key).map(|(_, n)| *n)
}

/// A marker of the scene, as the game side reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marker {
    pub uid: u32,
    pub key: u64,
    pub pos: [f32; 3],
    /// The way it faces, in degrees.
    pub yaw: f32,
}

/// Where the player is put, and the way they face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub pos: [f32; 3],
    pub yaw: f32,
}

/// The race the scene holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Course {
    /// Where the player goes back to after the finish.
    pub spawn: Option<Spot>,
    /// Where the race starts (else the spawn point does).
    pub start: Option<Spot>,
    /// The checkpoints, in the order they were placed.
    pub checkpoints: Vec<[f32; 3]>,
    /// The finish line; none: the last checkpoint is the finish.
    pub finish: Option<[f32; 3]>,
}

impl Course {
    const EMPTY: Course = Course { spawn: None, start: None, checkpoints: Vec::new(), finish: None };

    /// What the player has to go through, in order: the checkpoints, then
    /// the finish line.
    pub fn stops(&self) -> Vec<[f32; 3]> {
        self.checkpoints.iter().copied().chain(self.finish).collect()
    }

    /// Where the player is put when the race starts.
    pub fn begin_spot(&self) -> Option<Spot> {
        self.start.or(self.spawn)
    }

    /// Where the player goes at the finish: the spawn point, else where
    /// the race started.
    pub fn home_spot(&self) -> Option<Spot> {
        self.spawn.or(self.start)
    }

    /// The line of the route: the start (else the spawn point), then
    /// everything to go through.
    pub fn route(&self) -> Vec<[f32; 3]> {
        self.begin_spot().map(|s| s.pos).into_iter().chain(self.stops()).collect()
    }
}

/// The course of a scene's markers: the first spawn point, the first start
/// and the first finish placed, the checkpoints in the order they were
/// placed.
pub fn course_of(markers: &[Marker]) -> Course {
    let mut sorted: Vec<Marker> = markers.iter().copied().filter(|m| is_marker(m.key)).collect();
    sorted.sort_by_key(|m| m.uid);
    let first = |key: u64| sorted.iter().find(|m| m.key == key);
    Course {
        spawn: first(SPAWN_KEY).map(|m| Spot { pos: m.pos, yaw: m.yaw }),
        start: first(START_KEY).map(|m| Spot { pos: m.pos, yaw: m.yaw }),
        checkpoints: sorted.iter().filter(|m| m.key == CHECKPOINT_KEY).map(|m| m.pos).collect(),
        finish: first(FINISH_KEY).map(|m| m.pos),
    }
}

/// For each row `(uid, key)` of the hierarchy: its number among the
/// markers of its kind, in the order they were placed (0 for a prop that
/// is no marker). A spawn, start or finish numbered above 1 is not the one
/// used.
pub fn tags(rows: &[(u32, u64)]) -> Vec<u16> {
    rows.iter()
        .map(|&(uid, key)| {
            if !is_marker(key) {
                return 0;
            }
            let before = rows.iter().filter(|&&(u, k)| k == key && u < uid).count();
            u16::try_from(before + 1).unwrap_or(u16::MAX)
        })
        .collect()
}

// ---- the rules ----

/// Seconds between the start and the first checkpoint counting.
pub const COUNTDOWN: f64 = 3.0;
/// A step longer than this is a teleport, not a drive.
const JUMP: f32 = 150.0;

/// Whether a straight move from `a` to `b` went through the sphere (a
/// cylinder, a little taller than wide) of `radius` around `target`.
pub fn segment_hits(a: [f32; 3], b: [f32; 3], target: [f32; 3], radius: f32) -> bool {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let u = if len2 < 1.0e-6 {
        0.0
    } else {
        (((target[0] - a[0]) * ab[0] + (target[1] - a[1]) * ab[1]) / len2).clamp(0.0, 1.0)
    };
    let c = [a[0] + u * ab[0], a[1] + u * ab[1], a[2] + u * (b[2] - a[2])];
    let (dx, dy) = (c[0] - target[0], c[1] - target[1]);
    dx * dx + dy * dy <= radius * radius && (c[2] - target[2]).abs() <= radius * 0.75 + 2.0
}

/// What a step of the race brought.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    None,
    /// Checkpoint `n` of `of` taken, `at` seconds into the race.
    Checkpoint { n: usize, of: usize, lap: u32, at: f64 },
    /// A lap done in `time` seconds (not the last).
    Lap { lap: u32, time: f64 },
    /// The last checkpoint of the last lap, `total` seconds in.
    Finish { total: f64 },
}

/// A race being driven.
#[derive(Clone, Debug)]
pub struct Run {
    pub course: Course,
    /// What to go through, in order (the checkpoints, then the finish).
    pub stops: Vec<[f32; 3]>,
    pub radius: f32,
    pub laps: u32,
    pub lap: u32,
    pub next: usize,
    go_at: f64,
    lap_at: f64,
    prev: Option<[f32; 3]>,
    pub done: Option<f64>,
}

impl Run {
    /// A race that starts at `now` (seconds): the clock runs after the
    /// countdown.
    pub fn new(course: Course, laps: u32, radius: f32, now: f64) -> Self {
        Run {
            stops: course.stops(),
            course,
            radius,
            laps: laps.max(1),
            lap: 1,
            next: 0,
            go_at: now + COUNTDOWN,
            lap_at: now + COUNTDOWN,
            prev: None,
            done: None,
        }
    }

    /// Seconds before the go, while there are any.
    pub fn countdown(&self, now: f64) -> Option<f64> {
        (now < self.go_at).then(|| self.go_at - now)
    }

    /// Seconds of the race so far (frozen at the finish).
    pub fn elapsed(&self, now: f64) -> f64 {
        self.done.unwrap_or((now - self.go_at).max(0.0))
    }

    /// The checkpoint to reach, none once the race is done.
    pub fn target(&self) -> Option<[f32; 3]> {
        if self.done.is_some() {
            return None;
        }
        self.stops.get(self.next).copied()
    }

    /// The player was put somewhere by hand: the next step is no drive.
    pub fn forget_position(&mut self) {
        self.prev = None;
    }

    /// Where to put a player who asks to go back: the last stop taken
    /// this lap, else the start. It faces the next stop.
    pub fn back_spot(&self) -> Option<Spot> {
        let ahead = self.target();
        let face = |at: [f32; 3], to: Option<[f32; 3]>, fallback: f32| match to {
            Some(t) if (t[0] - at[0]).abs() + (t[1] - at[1]).abs() > 0.5 => {
                (-(t[0] - at[0])).atan2(t[1] - at[1]).to_degrees().rem_euclid(360.0)
            }
            _ => fallback,
        };
        if self.next > 0 {
            let at = *self.stops.get(self.next - 1)?;
            return Some(Spot { pos: at, yaw: face(at, ahead, 0.0) });
        }
        // Nothing taken this lap: the start, or the last stop of the lap before.
        let begin = self.course.begin_spot();
        if self.lap > 1 && let Some(&at) = self.stops.last() {
            return Some(Spot { pos: at, yaw: face(at, ahead, 0.0) });
        }
        begin
    }

    /// The player is at `pos` at `now` (seconds).
    pub fn step(&mut self, pos: [f32; 3], now: f64) -> Event {
        let prev = self.prev.replace(pos);
        if self.done.is_some() || now < self.go_at {
            return Event::None;
        }
        let Some(target) = self.target() else {
            return Event::None;
        };
        // A jump (a teleport) is not driven through anything.
        let from = prev
            .filter(|p| {
                let (dx, dy, dz) = (pos[0] - p[0], pos[1] - p[1], pos[2] - p[2]);
                (dx * dx + dy * dy + dz * dz).sqrt() < JUMP
            })
            .unwrap_or(pos);
        if !segment_hits(from, pos, target, self.radius) {
            return Event::None;
        }
        let of = self.stops.len();
        let at = now - self.go_at;
        self.next += 1;
        if self.next < of {
            return Event::Checkpoint { n: self.next, of, lap: self.lap, at };
        }
        let time = now - self.lap_at;
        if self.lap >= self.laps {
            self.done = Some(at);
            return Event::Finish { total: at };
        }
        let lap = self.lap;
        self.lap += 1;
        self.next = 0;
        self.lap_at = now;
        Event::Lap { lap, time }
    }
}

/// `83.456` as `01:23.45`.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0);
    let hundredths = (s * 100.0).round() as u64;
    format!("{:02}:{:02}.{:02}", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
}

/// The arrow's direction on the screen (x right, y down; up is ahead)
/// for a player facing `forward` and a target `to` metres away across
/// (`dx`, `dy`) of them.
pub fn arrow(forward: [f32; 2], dx: f32, dy: f32) -> [f32; 2] {
    let cross = forward[0] * dy - forward[1] * dx;
    let dot = forward[0] * dx + forward[1] * dy;
    let angle = cross.atan2(dot);
    // The world turns counter-clockwise for a target on the left.
    [-angle.sin(), -angle.cos()]
}

// ---- settings and the state the game side shares ----

static RADIUS: AtomicU32 = AtomicU32::new(10);
static LAPS: AtomicU32 = AtomicU32::new(1);

pub const RADIUS_RANGE: (u32, u32) = (4, 40);
pub const LAPS_MAX: u32 = 20;

pub fn radius() -> f32 {
    RADIUS.load(Ordering::Relaxed) as f32
}

pub fn laps() -> u32 {
    LAPS.load(Ordering::Relaxed)
}

/// Widens (`by` > 0) or narrows the checkpoints' radius, 2 m a step.
pub fn adjust_radius(by: i32) {
    let next = (RADIUS.load(Ordering::Relaxed) as i32 + by * 2).clamp(RADIUS_RANGE.0 as i32, RADIUS_RANGE.1 as i32);
    RADIUS.store(next as u32, Ordering::Relaxed);
}

pub fn adjust_laps(by: i32) {
    let next = (LAPS.load(Ordering::Relaxed) as i32 + by).clamp(1, LAPS_MAX as i32);
    LAPS.store(next as u32, Ordering::Relaxed);
}

static COURSE: Mutex<Course> = Mutex::new(Course::EMPTY);

/// The editor's tick tells what the scene's markers make.
pub fn publish(course: Course) {
    let mut held = COURSE.lock().unwrap_or_else(|e| e.into_inner());
    if *held != course {
        *held = course;
    }
}

pub fn course() -> Course {
    COURSE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

struct Live {
    run: Run,
    t0: Instant,
    pos: Option<[f32; 3]>,
    forward: Option<[f32; 2]>,
    flash: Option<(Instant, String)>,
    /// When the race ended (finished): the result stays up a while.
    ended: Option<Instant>,
    new_best: bool,
    /// Where the player goes back to after the finish, and when.
    home: Option<Spot>,
    home_at: Option<Instant>,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static BEST: Mutex<Option<f64>> = Mutex::new(None);

/// Where the next checkpoint is on the game's own picture, worked out by
/// the script thread (the props do not draw from far away, this does).
#[derive(Clone, Default)]
pub struct Beacon {
    /// The checkpoint's place on the picture (0..1 across and down).
    pub at: Option<[f32; 2]>,
    /// Its ground circle, as points on the picture (NaN: out of sight).
    pub ring: Vec<[f32; 2]>,
}

static BEACON: Mutex<Option<Beacon>> = Mutex::new(None);

/// The checkpoint the player is heading for: its place, its number and
/// how many there are. None when no race is driven.
pub fn next_stop() -> Option<([f32; 3], usize, usize)> {
    let l = live();
    let l = l.as_ref()?;
    if l.ended.is_some() {
        return None;
    }
    let at = l.run.target()?;
    Some((at, l.run.next + 1, l.run.stops.len()))
}

pub fn set_beacon(b: Option<Beacon>) {
    *BEACON.lock().unwrap_or_else(|e| e.into_inner()) = b;
}

/// Seconds between the finish and the way back to the spawn point.
const HOME_AFTER: Duration = Duration::from_millis(2500);

/// How long the result stays on the screen.
const RESULT_FOR: Duration = Duration::from_secs(12);

fn live() -> std::sync::MutexGuard<'static, Option<Live>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Starts a race on the published course: the spot to put the player at
/// (none: they race from where they stand).
pub fn start() -> Result<Option<Spot>, &'static str> {
    let course = course();
    if course.stops().is_empty() {
        return Err("Place a checkpoint or a finish line first.");
    }
    let spot = course.begin_spot();
    let home = course.home_spot();
    let run = Run::new(course, laps(), radius(), 0.0);
    *live() = Some(Live {
        run,
        t0: Instant::now(),
        pos: None,
        forward: None,
        flash: None,
        ended: None,
        new_best: false,
        home,
        home_at: None,
    });
    crate::spooner::DIRTY.store(true, Ordering::Relaxed);
    Ok(spot)
}

/// After the finish the player goes back to the spawn point: this is the
/// spot, once, when the moment has come.
pub fn take_return() -> Option<Spot> {
    let mut guard = live();
    let l = guard.as_mut()?;
    if l.home_at.is_some_and(|t| Instant::now() >= t) {
        l.home_at = None;
        return l.home;
    }
    None
}

/// The player asks to go back to the last checkpoint: the spot to put
/// them at. None when no race is driven.
pub fn respawn_spot() -> Option<Spot> {
    let mut guard = live();
    let l = guard.as_mut()?;
    if l.ended.is_some() {
        return None;
    }
    let spot = l.run.back_spot()?;
    l.run.forget_position();
    l.flash = Some((Instant::now(), tr("Back to the last checkpoint").to_owned()));
    Some(spot)
}

pub fn stop() {
    *BEACON.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if live().take().is_some() {
        // The menu's row says start again.
        crate::spooner::DIRTY.store(true, Ordering::Relaxed);
    }
}

/// A race is on (or its result is still up).
pub fn active() -> bool {
    live().is_some()
}

/// The race is driven, not over.
pub fn running() -> bool {
    live().as_ref().is_some_and(|l| l.ended.is_none())
}

pub fn best() -> Option<f64> {
    *BEST.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn reset_best() {
    *BEST.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// What the Race page says of the race on, one line.
pub fn state_line() -> Option<String> {
    let l = live();
    let l = l.as_ref()?;
    let now = l.t0.elapsed().as_secs_f64();
    Some(if l.run.done.is_some() {
        format!("{} {}", tr("Finished"), clock(l.run.elapsed(now)))
    } else if let Some(left) = l.run.countdown(now) {
        format!("{} {}", tr("Start in"), left.ceil() as i64)
    } else {
        format!(
            "{} {}/{} · {} {}/{} · {}",
            tr("Checkpoint"),
            l.run.next + 1,
            l.run.stops.len(),
            tr("Lap"),
            l.run.lap,
            l.run.laps,
            clock(l.run.elapsed(now))
        )
    })
}

/// One frame: the player's place and the way they face in, the HUD of the
/// race out. Nothing is drawn when no race is on.
pub fn frame(cmds: &mut Vec<Cmd>, wide: f32, pos: Option<[f32; 3]>, forward: Option<[f32; 2]>) {
    let mut guard = live();
    let Some(l) = guard.as_mut() else {
        return;
    };
    let now = l.t0.elapsed().as_secs_f64();
    if let Some(p) = pos {
        l.pos = Some(p);
        if l.ended.is_none() {
            let event = l.run.step(p, now);
            let said = match event {
                Event::None => None,
                Event::Checkpoint { n, of, at, .. } => Some(format!("{} {n}/{of}   {}", tr("Checkpoint"), clock(at))),
                Event::Lap { lap, time } => Some(format!("{} {lap}   {}", tr("Lap"), clock(time))),
                Event::Finish { total } => {
                    crate::spooner::DIRTY.store(true, Ordering::Relaxed);
                    let mut best = BEST.lock().unwrap_or_else(|e| e.into_inner());
                    l.new_best = best.is_none_or(|b| total < b);
                    if l.new_best {
                        *best = Some(total);
                    }
                    l.ended = Some(Instant::now());
                    if l.home.is_some() {
                        l.home_at = Some(Instant::now() + HOME_AFTER);
                    }
                    Some(format!("{}   {}", tr("FINISH"), clock(total)))
                }
            };
            if let Some(text) = said {
                l.flash = Some((Instant::now(), text));
            }
        }
    }
    if forward.is_some() {
        l.forward = forward;
    }
    if l.ended.is_some_and(|t| t.elapsed() > RESULT_FOR) {
        *guard = None;
        crate::spooner::DIRTY.store(true, Ordering::Relaxed);
        return;
    }
    draw(l, cmds, wide, now);
    if l.ended.is_none() {
        draw_beacon(l, cmds, wide);
    }
}

/// The next checkpoint in the world: its circle, a diamond over it, its
/// name and the way left. Only what is on the picture is drawn.
fn draw_beacon(l: &Live, cmds: &mut Vec<Cmd>, wide: f32) {
    let beacon = BEACON.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(b) = beacon else {
        return;
    };
    let px = |p: [f32; 2]| (p[0] * wide, p[1] * 1080.0);
    for pair in b.ring.windows(2) {
        if pair[0][0].is_nan() || pair[1][0].is_nan() {
            continue;
        }
        let (x1, y1) = px(pair[0]);
        let (x2, y2) = px(pair[1]);
        cmds.push(Cmd::Line { x1, y1, x2, y2, width: 3.0, colour: [64, 224, 208, 190] });
    }
    let Some(at) = b.at else {
        return;
    };
    let (x, y) = px(at);
    if !(0.0..=wide).contains(&x) || !(0.0..=1080.0).contains(&y) {
        return;
    }
    let r = 14.0;
    for (a, c) in [((0.0, -r), (r, 0.0)), ((r, 0.0), (0.0, r)), ((0.0, r), (-r, 0.0)), ((-r, 0.0), (0.0, -r))] {
        cmds.push(Cmd::Line { x1: x + a.0, y1: y + a.1, x2: x + c.0, y2: y + c.1, width: 4.0, colour: ORANGE });
    }
    let of = l.run.stops.len();
    let last = l.run.next + 1 == of && l.run.lap >= l.run.laps;
    let name = if last { tr("FINISH").to_owned() } else { format!("CP {}/{}", l.run.next + 1, of) };
    cmds.push(Cmd::Text { x: x - 6.0 * name.chars().count() as f32 / 1.4, y: y - r - 26.0, text: name, size: 17.0, colour: ORANGE });
    if let (Some(p), Some(t)) = (l.pos, l.run.target()) {
        let (dx, dy) = (t[0] - p[0], t[1] - p[1]);
        cmds.push(Cmd::Text { x: x - 20.0, y: y + r + 4.0, text: format!("{:.0} m", (dx * dx + dy * dy).sqrt()), size: 15.0, colour: WHITE });
    }
}

const GLASS: [u8; 4] = [14, 10, 30, 218];
const PINK: [u8; 4] = [255, 62, 150, 255];
const ORANGE: [u8; 4] = [255, 150, 82, 255];
const TEAL: [u8; 4] = [64, 224, 208, 255];
const WHITE: [u8; 4] = [248, 246, 255, 255];
const SOFT: [u8; 4] = [178, 166, 208, 255];

fn draw(l: &Live, cmds: &mut Vec<Cmd>, wide: f32, now: f64) {
    let (cx, top) = (wide / 2.0, 24.0);
    let (w, h) = (420.0, 118.0);
    let text = |cmds: &mut Vec<Cmd>, x: f32, y: f32, size: f32, colour: [u8; 4], t: String| {
        cmds.push(Cmd::Text { x, y, text: t, size, colour });
    };
    cmds.push(Cmd::RoundRect { x: cx - w / 2.0, y: top, w, h, radius: 12.0, colour: GLASS });
    cmds.push(Cmd::Rect { x: cx - w / 2.0 + 12.0, y: top, w: w - 24.0, h: 3.0, colour: PINK });
    let run = &l.run;
    let of = run.stops.len();
    if let Some(left) = run.countdown(now) {
        let n = left.ceil() as i64;
        text(cmds, cx - 26.0, top + 12.0, 64.0, ORANGE, n.to_string());
        text(cmds, cx - w / 2.0 + 20.0, top + 88.0, 15.0, SOFT, tr("Get ready: the clock starts at zero.").to_owned());
    } else if let Some(total) = run.done {
        text(cmds, cx - w / 2.0 + 20.0, top + 14.0, 20.0, TEAL, tr("FINISH").to_owned());
        text(cmds, cx - w / 2.0 + 20.0, top + 42.0, 40.0, WHITE, clock(total));
        let best = best().map(clock).unwrap_or_default();
        let line = if l.new_best {
            format!("{}  {best}", tr("New best time"))
        } else {
            format!("{}  {best}", tr("Best"))
        };
        text(cmds, cx - w / 2.0 + 20.0, top + 92.0, 16.0, if l.new_best { ORANGE } else { SOFT }, line);
    } else {
        text(
            cmds,
            cx - w / 2.0 + 20.0,
            top + 12.0,
            17.0,
            TEAL,
            format!("{} {}/{}   {} {}/{}", tr("CHECKPOINT"), run.next + 1, of, tr("LAP"), run.lap, run.laps),
        );
        text(cmds, cx - w / 2.0 + 20.0, top + 38.0, 40.0, WHITE, clock(run.elapsed(now)));
        text(cmds, cx - 30.0, top + 98.0, 13.0, SOFT, tr("F10: back to the last checkpoint").to_owned());
        if let (Some(p), Some(t)) = (l.pos, run.target()) {
            let (dx, dy) = (t[0] - p[0], t[1] - p[1]);
            let dist = (dx * dx + dy * dy).sqrt();
            text(cmds, cx - w / 2.0 + 20.0, top + 90.0, 16.0, SOFT, format!("{dist:.0} m"));
            if let Some(f) = l.forward {
                let a = arrow(f, dx, dy);
                let (ax, ay) = (cx + w / 2.0 - 70.0, top + 58.0);
                let len = 34.0;
                let (tx, ty) = (ax + a[0] * len, ay + a[1] * len);
                cmds.push(Cmd::Circle { x: ax, y: ay, radius: 44.0, width: 1.5, colour: SOFT });
                cmds.push(Cmd::Line { x1: ax - a[0] * len, y1: ay - a[1] * len, x2: tx, y2: ty, width: 4.0, colour: PINK });
                // The head: two short strokes back from the tip.
                for side in [-1.0f32, 1.0] {
                    let (c, s) = (0.5f32, 0.8660254f32 * side);
                    let back = [-(a[0] * c - a[1] * s), -(a[0] * s + a[1] * c)];
                    cmds.push(Cmd::Line {
                        x1: tx,
                        y1: ty,
                        x2: tx + back[0] * 14.0,
                        y2: ty + back[1] * 14.0,
                        width: 4.0,
                        colour: PINK,
                    });
                }
            }
        }
    }
    if let Some((at, said)) = &l.flash
        && at.elapsed() < Duration::from_secs(3)
    {
        cmds.push(Cmd::RoundRect { x: cx - 200.0, y: top + h + 10.0, w: 400.0, h: 44.0, radius: 10.0, colour: GLASS });
        text(cmds, cx - 180.0, top + h + 20.0, 20.0, ORANGE, said.clone());
    }
}

/// The race's state is shared: the tests that touch it go one at a time.
#[cfg(test)]
pub static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(uid: u32, key: u64, x: f32) -> Marker {
        Marker { uid, key, pos: [x, 0.0, 0.0], yaw: 90.0 }
    }

    #[test]
    fn markers_have_keys_of_their_own_and_stand_for_a_model() {
        assert!(is_marker(SPAWN_KEY) && is_marker(CHECKPOINT_KEY) && !is_marker(SPAWN_MODEL));
        assert!(is_marker(START_KEY) && is_marker(FINISH_KEY));
        assert_eq!(kind_of(START_KEY), Some(Kind::Start));
        assert_eq!(kind_of(FINISH_KEY), Some(Kind::Finish));
        let models = [SPAWN_KEY, START_KEY, CHECKPOINT_KEY, FINISH_KEY].map(model_of);
        for (i, a) in models.iter().enumerate() {
            assert!(!is_marker(*a));
            assert!(models.iter().skip(i + 1).all(|b| a != b), "each marker has its own prop");
        }
        assert_eq!(MARKERS.len(), 4);
        assert_ne!(model_of(SPAWN_KEY), SPAWN_KEY);
        assert_ne!(model_of(CHECKPOINT_KEY), CHECKPOINT_KEY);
        assert_eq!(model_of(0x1234), 0x1234);
        assert_eq!(marker_name(SPAWN_KEY), Some("Spawn / TP point"));
        assert_eq!(marker_name(7), None);
    }

    #[test]
    fn the_course_is_what_the_markers_were_placed_as() {
        let markers = [
            marker(9, CHECKPOINT_KEY, 300.0),
            marker(3, CHECKPOINT_KEY, 100.0),
            marker(5, SPAWN_KEY, -10.0),
            marker(4, 0x55, 7.0),
            marker(8, SPAWN_KEY, -99.0),
            marker(6, CHECKPOINT_KEY, 200.0),
        ];
        let course = course_of(&markers);
        assert_eq!(course.spawn, Some(Spot { pos: [-10.0, 0.0, 0.0], yaw: 90.0 }));
        let xs: Vec<f32> = course.checkpoints.iter().map(|c| c[0]).collect();
        assert_eq!(xs, [100.0, 200.0, 300.0], "by uid, not by the order of the list");
        assert_eq!(course_of(&[]), Course::default());
        // Their numbers in the hierarchy.
        let rows: Vec<(u32, u64)> = markers.iter().map(|m| (m.uid, m.key)).collect();
        assert_eq!(tags(&rows), [3, 1, 1, 0, 2, 2]);
    }

    #[test]
    fn a_move_through_a_checkpoint_counts_even_between_two_samples() {
        let target = [100.0, 0.0, 0.0];
        assert!(segment_hits([90.0, 0.0, 0.0], [95.0, 0.0, 0.0], target, 10.0));
        // Fast: 40 m a sample, the checkpoint is skipped by the samples.
        assert!(segment_hits([70.0, 1.0, 0.0], [130.0, 1.0, 0.0], target, 10.0));
        // Past it, off to the side, or far above it: no.
        assert!(!segment_hits([70.0, 30.0, 0.0], [130.0, 30.0, 0.0], target, 10.0));
        assert!(!segment_hits([70.0, 0.0, 40.0], [130.0, 0.0, 40.0], target, 10.0));
        assert!(!segment_hits([20.0, 0.0, 0.0], [60.0, 0.0, 0.0], target, 10.0));
        // Standing still inside it.
        assert!(segment_hits([103.0, 2.0, 1.0], [103.0, 2.0, 1.0], target, 10.0));
    }

    #[test]
    fn a_start_a_finish_and_the_way_home() {
        let markers = [
            marker(1, SPAWN_KEY, -50.0),
            marker(2, START_KEY, 0.0),
            marker(3, CHECKPOINT_KEY, 100.0),
            marker(4, FINISH_KEY, 200.0),
            marker(5, FINISH_KEY, 999.0),
            marker(6, CHECKPOINT_KEY, 150.0),
        ];
        let c = course_of(&markers);
        assert_eq!(c.begin_spot().map(|s| s.pos[0]), Some(0.0), "the race starts on the start line");
        assert_eq!(c.home_spot().map(|s| s.pos[0]), Some(-50.0), "and ends on the spawn point");
        let xs: Vec<f32> = c.stops().iter().map(|p| p[0]).collect();
        assert_eq!(xs, [100.0, 150.0, 200.0], "the checkpoints, then the first finish line");
        let route: Vec<f32> = c.route().iter().map(|p| p[0]).collect();
        assert_eq!(route, [0.0, 100.0, 150.0, 200.0]);
        // Without a start the spawn point starts the race; without a spawn
        // point the start is where the player goes back to.
        let only_spawn = course_of(&markers[..1]);
        assert_eq!(only_spawn.begin_spot(), only_spawn.spawn);
        let only_start = course_of(&markers[1..2]);
        assert_eq!(only_start.home_spot(), only_start.start);
        // No finish line: the last checkpoint is the finish.
        let no_finish = course_of(&[marker(1, CHECKPOINT_KEY, 10.0), marker(2, CHECKPOINT_KEY, 20.0)]);
        assert_eq!(no_finish.stops().len(), 2);
        // Tags: the second finish is not the one used.
        let rows: Vec<(u32, u64)> = markers.iter().map(|m| (m.uid, m.key)).collect();
        assert_eq!(tags(&rows), [1, 1, 1, 1, 2, 2]);
        // Driven through, the finish line ends the race.
        let mut run = Run::new(c, 1, 10.0, 0.0);
        let mut events = Vec::new();
        for (i, x) in [0.0f32, 50.0, 100.0, 150.0, 200.0].iter().enumerate() {
            events.push(run.step([*x, 0.0, 0.0], 3.0 + i as f64));
        }
        assert!(matches!(events[4], Event::Finish { .. }), "{events:?}");
    }

    #[test]
    fn the_player_goes_home_after_the_finish_and_back_to_the_last_checkpoint() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        stop();
        publish(Course {
            spawn: Some(Spot { pos: [-50.0, 0.0, 0.0], yaw: 10.0 }),
            start: Some(Spot { pos: [0.0, 0.0, 0.0], yaw: 20.0 }),
            checkpoints: vec![[100.0, 0.0, 0.0]],
            finish: Some([200.0, 0.0, 0.0]),
        });
        assert_eq!(start().unwrap().map(|s| s.pos[0]), Some(0.0));
        assert!(take_return().is_none(), "not before the finish");
        // Asking to go back before any checkpoint: the start line, facing the first one.
        let back = respawn_spot().expect("a race is on");
        assert_eq!(back.pos[0], 0.0);
        // The clock needs the countdown to pass: the lived race is driven by hand here.
        {
            let mut g = live();
            let l = g.as_mut().unwrap();
            l.run.next = 1;
        }
        let back = respawn_spot().unwrap();
        assert_eq!(back.pos, [100.0, 0.0, 0.0], "the checkpoint taken last");
        // Facing +x: heading is atan2(-dx, dy) = -90 degrees, i.e. 270.
        assert!((back.yaw - 270.0).abs() < 0.01, "{}", back.yaw);
        {
            let mut g = live();
            let l = g.as_mut().unwrap();
            l.ended = Some(Instant::now());
            l.home_at = Some(Instant::now());
        }
        assert!(respawn_spot().is_none(), "no way back once it is over");
        let home = take_return().expect("the finish sends the player home");
        assert_eq!(home.pos, [-50.0, 0.0, 0.0]);
        assert!(take_return().is_none(), "only once");
        stop();
        assert!(respawn_spot().is_none());
    }

    fn course3() -> Course {
        Course { checkpoints: vec![[100.0, 0.0, 0.0], [200.0, 0.0, 0.0], [300.0, 0.0, 0.0]], ..Course::default() }
    }

    fn drive(run: &mut Run, xs: &[f32], from: f64, dt: f64) -> Vec<Event> {
        xs.iter()
            .enumerate()
            .map(|(i, x)| run.step([*x, 0.0, 0.0], from + i as f64 * dt))
            .filter(|e| *e != Event::None)
            .collect()
    }

    #[test]
    fn the_checkpoints_are_taken_in_order_and_the_last_is_the_finish() {
        let mut run = Run::new(course3(), 1, 10.0, 0.0);
        assert_eq!(run.countdown(0.5).map(|s| s.ceil()), Some(3.0));
        // The countdown: nothing counts, even driving through the first.
        assert!(drive(&mut run, &[95.0, 100.0, 105.0], 0.0, 0.5).is_empty());
        assert_eq!(run.next, 0);
        // The third first: it is not the next one.
        let events = drive(&mut run, &[300.0, 301.0], 4.0, 0.1);
        assert!(events.is_empty());
        let events = drive(&mut run, &[100.0, 150.0, 200.0, 250.0, 300.0, 400.0], 5.0, 1.0);
        assert_eq!(events.len(), 3);
        assert!(matches!(events[0], Event::Checkpoint { n: 1, of: 3, lap: 1, .. }));
        assert!(matches!(events[1], Event::Checkpoint { n: 2, of: 3, .. }));
        let Event::Finish { total } = events[2] else { panic!("{events:?}") };
        assert!((total - 6.0).abs() < 1e-9, "the clock starts at the go (3 s): {total}");
        assert_eq!(run.done, Some(total));
        assert_eq!(run.target(), None);
        assert_eq!(run.elapsed(99.0), total, "frozen at the finish");
        assert!(drive(&mut run, &[100.0], 20.0, 1.0).is_empty(), "nothing after the finish");
    }

    #[test]
    fn laps_go_round_and_only_the_last_one_finishes() {
        let mut run = Run::new(course3(), 2, 10.0, 0.0);
        let first = drive(&mut run, &[100.0, 200.0, 300.0], 4.0, 1.0);
        assert!(matches!(first[2], Event::Lap { lap: 1, time } if (time - 3.0).abs() < 1e-9), "{first:?}");
        assert_eq!((run.lap, run.next), (2, 0));
        let second = drive(&mut run, &[100.0, 200.0, 300.0], 10.0, 1.0);
        assert!(matches!(second[2], Event::Finish { .. }));
        // One lap: the lap's last checkpoint is the finish.
        let mut one = Run::new(Course { checkpoints: vec![[0.0; 3]], ..Course::default() }, 1, 5.0, 0.0);
        assert!(matches!(one.step([0.0; 3], 3.5), Event::Finish { .. }));
        assert_eq!(Run::new(course3(), 0, 5.0, 0.0).laps, 1);
    }

    #[test]
    fn a_teleport_is_not_driven_through_a_checkpoint() {
        let mut run = Run::new(course3(), 1, 10.0, 0.0);
        run.step([-100.0, 0.0, 0.0], 4.0);
        // 400 m between two samples straight through the first one.
        assert_eq!(run.step([300.0, 0.0, 0.0], 5.0), Event::None);
        assert_eq!(run.next, 0);
        // Arriving in it is fine, though.
        assert!(matches!(run.step([102.0, 0.0, 0.0], 6.0), Event::Checkpoint { n: 1, .. }));
    }

    #[test]
    fn clock_arrow_and_settings() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(clock(0.0), "00:00.00");
        assert_eq!(clock(83.456), "01:23.46");
        assert_eq!(clock(-5.0), "00:00.00");
        assert_eq!(clock(3599.994), "59:59.99");
        // Facing +y: a target ahead points up, on the right (+x) points right.
        let up = arrow([0.0, 1.0], 0.0, 50.0);
        assert!(up[0].abs() < 1e-6 && (up[1] + 1.0).abs() < 1e-6, "{up:?}");
        let right = arrow([0.0, 1.0], 50.0, 0.0);
        assert!((right[0] - 1.0).abs() < 1e-6 && right[1].abs() < 1e-6, "{right:?}");
        let left = arrow([0.0, 1.0], -50.0, 0.0);
        assert!((left[0] + 1.0).abs() < 1e-6, "{left:?}");
        let behind = arrow([0.0, 1.0], 0.0, -50.0);
        assert!((behind[1] - 1.0).abs() < 1e-6, "{behind:?}");
        for _ in 0..40 {
            adjust_radius(1);
            adjust_laps(1);
        }
        assert_eq!((radius(), laps()), (RADIUS_RANGE.1 as f32, LAPS_MAX));
        for _ in 0..40 {
            adjust_radius(-1);
            adjust_laps(-1);
        }
        assert_eq!((radius(), laps()), (RADIUS_RANGE.0 as f32, 1));
        adjust_radius(3);
        adjust_radius(1);
        assert_eq!(radius(), 12.0);
        RADIUS.store(10, Ordering::Relaxed);
    }

    #[test]
    fn a_race_needs_a_checkpoint_and_draws_its_hud() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        stop();
        publish(Course::default());
        assert_eq!(start(), Err("Place a checkpoint or a finish line first."));
        assert!(!active());
        publish(Course {
            spawn: Some(Spot { pos: [1.0, 2.0, 3.0], yaw: 45.0 }),
            checkpoints: vec![[50.0, 0.0, 0.0]],
            ..Course::default()
        });
        assert_eq!(start(), Ok(Some(Spot { pos: [1.0, 2.0, 3.0], yaw: 45.0 })));
        assert!(active() && running());
        let mut cmds = Vec::new();
        frame(&mut cmds, 1920.0, Some([0.0, 0.0, 0.0]), Some([1.0, 0.0]));
        assert!(!cmds.is_empty(), "the countdown is drawn");
        assert!(state_line().unwrap().starts_with("Start in"));
        stop();
        let mut none = Vec::new();
        frame(&mut none, 1920.0, Some([0.0; 3]), None);
        assert!(none.is_empty() && !active());
    }

    #[test]
    fn the_next_checkpoint_is_shown_on_the_picture() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        stop();
        assert!(next_stop().is_none());
        publish(Course { checkpoints: vec![[50.0, 0.0, 0.0], [90.0, 0.0, 0.0]], ..Course::default() });
        assert_eq!(start(), Ok(None));
        assert_eq!(next_stop(), Some(([50.0, 0.0, 0.0], 1, 2)));
        set_beacon(Some(Beacon { at: Some([0.5, 0.5]), ring: vec![[0.4, 0.5], [0.6, 0.5]] }));
        let mut cmds = Vec::new();
        frame(&mut cmds, 1920.0, Some([0.0; 3]), Some([1.0, 0.0]));
        let lines = cmds.iter().filter(|c| matches!(c, Cmd::Line { .. })).count();
        assert!(lines >= 5, "the circle and the diamond are drawn ({lines})");
        // Out of the picture: no diamond, no label from the beacon.
        set_beacon(Some(Beacon { at: Some([3.0, 0.5]), ring: vec![] }));
        let mut off = Vec::new();
        frame(&mut off, 1920.0, Some([0.0; 3]), Some([1.0, 0.0]));
        assert!(off.len() < cmds.len());
        stop();
        assert!(next_stop().is_none());
        frame(&mut off, 1920.0, None, None);
        assert!(BEACON.lock().unwrap().is_none(), "stopping clears the beacon");
    }
}
