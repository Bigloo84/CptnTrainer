// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The places in the title's code the actions need, found by byte patterns; the boot's
//! `config: sites N/M found` line reports them.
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

use super::pattern::{self, Pattern};
use super::pe::Image;

/// The environment variable that turns the game actions off (`=0`).
pub const ENV: &str = "CPTNTRAINER_GAME_ACTIONS";

/// Whether this run asks for the game actions (on by default).
pub fn wanted() -> bool {
    !std::env::var_os(ENV).is_some_and(|v| v == "0")
}

/// What the actions need of the title, each an offset in its image (or a
/// number read from its code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Site {
    /// The `call` (its first byte) of the cheat input function, in the
    /// update step that wraps it.
    HookCall,
    /// The cheat input function: reads the pad, once a frame.
    CheatsUpdate,
    /// The title's deferred call: `(queue, closure)`; runs the closure now,
    /// or at the queue's next point of rest when the thread is inside a
    /// parallel update.
    Defer,
    /// Runs cheat `*index`: `(index: *const u32)`, through the table.
    CheatDispatch,
    /// The table of the sixteen cheat handlers (functions without
    /// arguments).
    CheatTable,
    /// The global that holds the player's ped.
    PlayerPed,
    /// Sets a ped's wanted level: `(ped, level, bool, bool, bool)`; level 0
    /// clears it.
    WantedSet,
    /// The wanted state of an entity: `(entity id) -> pointer or null`.
    WantedGet,
    /// Number: where the level is in the wanted state.
    WantedLevelAt,
    /// Sets the time of day: `(hour, minute, second)`.
    ClockSet,
    /// The clock's time: hour, minute, second, millisecond (four `i32`).
    ClockTime,
    /// The byte that stops the clock.
    ClockPaused,
    /// Forces a weather type now: `(type index, flags)`.
    WeatherForce,
    /// Lets the weather run again: `()`.
    WeatherClear,
    /// The weather state; its first `u32` is the number of types.
    Weather,
    /// The weather's previous, next and forced type index (`u32` each;
    /// forced is -1 when none).
    WeatherPrev,
    WeatherNext,
    WeatherForced,
    /// The global that points at the weather types
    /// ([`WEATHER_TYPE_STRIDE`] bytes each, the name's hash first).
    WeatherTypes,
    /// The global that holds the vehicle the player is in, null on foot.
    PlayerVehicle,
}

/// How many [`Site`]s there are.
pub const SITES: usize = Site::PlayerVehicle as usize + 1;

/// The queue the title's own cheats are deferred to (`mov ecx, 4` in the
/// pattern of [`Site::Defer`], whose stores are the closure's four words).
pub const CHEAT_QUEUE: u32 = 4;
/// The cheat table's entries: 0 to 15 (the dispatcher does not check).
pub const CHEATS: u32 = 16;
/// Where an entity keeps its id (`mov ebx, [rsi + 9Ch]` in the pattern of
/// [`Site::WantedSet`]).
pub const ENTITY_ID_AT: usize = 0x9c;
/// Where an entity keeps its position (`vmovaps xmm0, [rax + 70h]` in the
/// pattern of [`Site::PlayerPed`]): the fourth row of a 4x4 matrix at 40h,
/// whose second row (50h) is the forward axis the title's vehicle cheats
/// use.
pub const ENTITY_POSITION_AT: usize = 0x70;
pub const ENTITY_FORWARD_AT: usize = 0x50;
/// The size of a weather type and where its name's hash is (`imul rax,
/// rax, 38h; mov eax, [rcx + rax]` in the pattern of [`Site::WeatherTypes`]).
pub const WEATHER_TYPE_STRIDE: usize = 0x38;

/// What a place gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Take {
    /// The address this many bytes into the pattern.
    At(usize),
    /// The address this many bytes before the pattern: the start of the
    /// function the pattern lies in, which must be at a multiple of 16 as
    /// the title's functions are.
    Back(usize),
    /// What a 32-bit displacement at `at` points to, counted from `next`
    /// (offsets in the pattern).
    Rel { at: usize, next: usize },
    /// The 32-bit number at this offset in the pattern.
    Number(usize),
}

/// A place in the title's code and what is read there.
struct Place {
    what: &'static str,
    pattern: &'static str,
    takes: &'static [(Site, Take)],
}

/// The places. The comments read the patterns, which are no longer than
/// they must be to be in the code once and to hold what is taken.
const PLACES: &[Place] = &[
    Place {
        what: "the update step that reads the cheat buttons",
        // sub rsp, 28h; call +7 (the function right after); mov al, 1; add rsp, 28h; ret;
        // push rsi; push rdi; push rbx; sub rsp, 30h; mov esi, [...
        pattern: "48 83 EC 28 E8 07 00 00 00 B0 01 48 83 C4 28 C3 56 57 53 48 83 EC 30 8B 35",
        takes: &[
            (Site::HookCall, Take::At(4)),
            (Site::CheatsUpdate, Take::At(16)),
        ],
    },
    Place {
        what: "the deferred call of a typed cheat",
        // mov ecx, 4; lea r9, [copy]; mov byte [x], 1; mov [rdx], rax; mov [rdx + 8], r8; lea r8, [nothing];
        // mov [rdx + 10h], r9; mov dword [rax], 0; mov [rdx + 18h], r8; call defer
        pattern: "B9 04 00 00 00 4C 8D 0D ?? ?? ?? ?? C6 05 ?? ?? ?? ?? 01 48 89 02 4C 89 42 08 4C 8D 05 ?? ?? ?? ?? \
                  4C 89 4A 10 C7 00 00 00 00 00 4C 89 42 18 E8 ?? ?? ?? ??",
        takes: &[(Site::Defer, Take::Rel { at: 48, next: 52 })],
    },
    Place {
        what: "the cheat dispatcher",
        // mov eax, [rcx]; lea rcx, [rax - 10h]; cmp rcx, 3; jae +0Ch; lea rcx, [toggles]; xor byte [rax + rcx], 1;
        // ret; lea rcx, [table]; jmp [rcx + rax * 8]
        pattern: "8B 01 48 8D 48 F0 48 83 F9 03 73 0C 48 8D 0D ?? ?? ?? ?? 80 34 08 01 C3 48 8D 0D ?? ?? ?? ?? 48 FF 24 C1",
        takes: &[
            (Site::CheatDispatch, Take::At(0)),
            (Site::CheatTable, Take::Rel { at: 27, next: 31 }),
        ],
    },
    Place {
        what: "the function that gives the player's position",
        // sub rsp, 38h; mov rax, [player]; mov rdx, rcx; test rax, rax; je +1Bh; vmovaps xmm0, [rax + 70h]
        pattern: "48 83 EC 38 48 8B 05 ?? ?? ?? ?? 48 89 CA 48 85 C0 74 1B C5 F8 28 40 70",
        takes: &[(Site::PlayerPed, Take::Rel { at: 7, next: 11 })],
    },
    Place {
        what: "the function that sets a ped's wanted level",
        // 39 bytes into it: mov ebx, [rsi + 9Ch]; mov bpl, [rsp + n]; mov edi, edx; mov r15d, r8d; mov r13d, r9d;
        // mov ecx, ebx; call (wanted state); test rax, rax; je; mov r12d, [rax + level]
        pattern: "8B 9E 9C 00 00 00 40 8A AC 24 ?? ?? ?? ?? 89 D7 45 89 C7 45 89 CD 89 D9 E8 ?? ?? ?? ?? 48 85 C0 \
                  0F 84 ?? ?? ?? ?? 44 8B A0 ?? ?? 00 00",
        takes: &[
            (Site::WantedSet, Take::Back(39)),
            (Site::WantedGet, Take::Rel { at: 25, next: 29 }),
            (Site::WantedLevelAt, Take::Number(41)),
        ],
    },
    Place {
        what: "the function that sets the time of day",
        // push rsi, rdi, rbx; sub rsp, 50h; vmovups ymm0, [clock]; mov r9d, r8d; mov r8d, edx; mov edx, ecx;
        // lea rsi, [rsp + 30h]; lea rcx, [clock's time]; lea rdi, [...
        pattern: "56 57 53 48 83 EC 50 C5 FC 10 05 ?? ?? ?? ?? 45 89 C1 41 89 D0 89 CA 48 8D 74 24 30 48 8D 0D ?? ?? ?? ?? 48 8D 3D",
        takes: &[
            (Site::ClockSet, Take::At(0)),
            (Site::ClockTime, Take::Rel { at: 31, next: 35 }),
        ],
    },
    Place {
        what: "the function that gives the length of a game minute",
        // cmp byte [paused], 0; mov eax, [ms a minute]; jne; vmovss xmm0, [x]; vxorps xmm1, xmm1, xmm1;
        // xor ecx, ecx; vmulss
        pattern: "80 3D ?? ?? ?? ?? 00 8B 05 ?? ?? ?? ?? 75 ?? C5 FA 10 05 ?? ?? ?? ?? C5 F0 57 C9 31 C9 C5 FA 59",
        takes: &[(Site::ClockPaused, Take::Rel { at: 2, next: 7 })],
    },
    Place {
        what: "the function that forces a weather type",
        // push rsi, rdi; sub rsp, 28h; cmp [types], ecx; jbe; mov esi, edx; mov edi, ecx; call; mov edx, esi;
        // mov ecx, edi; mov dword [x], 0; and edx, 2; shr edx, 1; call; (12 bytes); mov [previous], edi;
        // mov [next], edi; mov [forced], edi
        pattern: "56 57 48 83 EC 28 39 0D ?? ?? ?? ?? 76 ?? 89 D6 89 CF E8 ?? ?? ?? ?? 89 F2 89 F9 C7 05 ?? ?? ?? ?? \
                  00 00 00 00 83 E2 02 D1 EA E8 ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? \
                  89 3D ?? ?? ?? ?? 89 3D ?? ?? ?? ?? 89 3D ?? ?? ?? ??",
        takes: &[
            (Site::WeatherForce, Take::At(0)),
            (Site::Weather, Take::Rel { at: 8, next: 12 }),
            (Site::WeatherPrev, Take::Rel { at: 61, next: 65 }),
            (Site::WeatherNext, Take::Rel { at: 67, next: 71 }),
            (Site::WeatherForced, Take::Rel { at: 73, next: 77 }),
        ],
    },
    Place {
        what: "the function that lets the weather run again",
        // sub rsp, 28h; vxorps xmm1, xmm1, xmm1; mov ecx, -1; mov r8b, 1; mov dword [forced], -1; call
        pattern: "48 83 EC 28 C5 F0 57 C9 B9 FF FF FF FF 41 B0 01 C7 05 ?? ?? ?? ?? FF FF FF FF E8",
        takes: &[(Site::WeatherClear, Take::At(0))],
    },
    Place {
        what: "a read of the current weather type's name",
        // mov rcx, [types]; lea rdx, [rsp + n]; mov r8w, 8000h; vucomiss xmm0, [half]; seta al; add rsi, imm;
        // mov eax, [rdi + rax * 4 + n]; imul rax, rax, 38h; mov eax, [rcx + rax]
        pattern: "48 8B 0D ?? ?? ?? ?? 48 8D 54 24 ?? 66 41 B8 00 80 C5 F8 2E 05 ?? ?? ?? ?? 0F 97 C0 48 81 C6 ?? ?? ?? ?? \
                  8B 84 87 ?? ?? 00 00 48 6B C0 38 8B 04 01",
        takes: &[(Site::WeatherTypes, Take::Rel { at: 3, next: 7 })],
    },
    Place {
        what: "the function that records the vehicle the player is in",
        // push rsi, rdi; sub rsp, 38h; mov rsi, rcx; lea rcx, [player's vehicle]; mov rdx, rsi; call (set the
        // reference); test rsi, rsi; je; mov rcx, rsi; call; test al, al; jne
        pattern: "56 57 48 83 EC 38 48 89 CE 48 8D 0D ?? ?? ?? ?? 48 89 F2 E8 ?? ?? ?? ?? 48 85 F6 0F 84 ?? ?? ?? ?? \
                  48 89 F1 E8 ?? ?? ?? ?? 84 C0 0F 85",
        takes: &[(Site::PlayerVehicle, Take::Rel { at: 12, next: 16 })],
    },
];

/// What was found: each [`Site`]'s offset in the image (or its number),
/// `None` for what this executable does not have.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sites {
    found: [Option<usize>; SITES],
    /// The places that were not found, or were found more than once, as
    /// text for the log.
    pub missing: Vec<String>,
}

impl Sites {
    /// The site's offset in the image, or its number.
    pub fn get(&self, site: Site) -> Option<usize> {
        self.found[site as usize]
    }

    /// How many of the [`SITES`] were found.
    pub fn count(&self) -> usize {
        self.found.iter().flatten().count()
    }

    /// Whether every one of `sites` was found.
    pub fn has(&self, sites: &[Site]) -> bool {
        sites.iter().all(|s| self.get(*s).is_some())
    }
}

/// Where the pattern is in `code` (offset in the image, bytes), if it is
/// there exactly once.
fn once(pattern: &Pattern, code: &[(usize, &[u8])]) -> Result<(usize, usize), &'static str> {
    let mut found = None;
    for (section, &(start, bytes)) in code.iter().enumerate() {
        for offset in pattern.find(bytes, 2) {
            if found.is_some() {
                return Err("is there more than once");
            }
            found = Some((section, start + offset));
        }
    }
    found.ok_or("is not there")
}

/// The sites of an image whose executable sections are `code` (offset in
/// the image, bytes) and whose size is `image_size`. A place that is
/// missing, there twice, or that points outside the image leaves its sites
/// `None` and a line in [`Sites::missing`].
pub fn resolve(code: &[(usize, &[u8])], image_size: usize) -> Sites {
    let mut sites = Sites::default();
    for place in PLACES {
        let Some(pattern) = Pattern::parse(place.pattern) else {
            sites
                .missing
                .push(format!("{}: its pattern does not read", place.what));
            continue;
        };
        let (section, at) = match once(&pattern, code) {
            Ok(found) => found,
            Err(why) => {
                sites
                    .missing
                    .push(format!("{}: its code {why} in this executable", place.what));
                continue;
            }
        };
        let (start, bytes) = code[section];
        let here = &bytes[at - start..];
        let u32_at = |offset: usize| -> Option<u32> {
            Some(u32::from_le_bytes(
                here.get(offset..offset + 4)?.try_into().ok()?,
            ))
        };
        let taken: Option<Vec<(Site, usize)>> = place
            .takes
            .iter()
            .map(|&(site, take)| {
                let value = match take {
                    Take::At(offset) => at + offset,
                    Take::Back(offset) => at
                        .checked_sub(offset)
                        .filter(|start| start.is_multiple_of(16))?,
                    Take::Rel { at: disp, next } => {
                        let target = (at + next) as i64 + i64::from(u32_at(disp)? as i32);
                        usize::try_from(target)
                            .ok()
                            .filter(|t| *t > 0 && *t < image_size)?
                    }
                    Take::Number(offset) => u32_at(offset)? as usize,
                };
                Some((site, value))
            })
            .collect();
        match taken {
            Some(taken) => taken
                .into_iter()
                .for_each(|(site, value)| sites.found[site as usize] = Some(value)),
            None => sites
                .missing
                .push(format!("{}: it does not lead where it should", place.what)),
        }
    }
    sites
}

/// The sites of the image mapped at `base`. Reads the image's code and
/// changes nothing.
///
/// # Safety
/// `base` is the mapped image `info` describes, and nothing writes its
/// code meanwhile.
pub unsafe fn find(base: usize, info: &Image) -> Sites {
    let code: Vec<(usize, &[u8])> = info
        .sections
        .iter()
        .filter(|s| s.characteristics & pattern::SCN_MEM_EXECUTE != 0)
        .filter(|s| u64::from(s.rva) + u64::from(s.virtual_size) <= u64::from(info.size_of_image))
        .map(|s| {
            let (start, len) = (s.rva as usize, s.virtual_size as usize);
            // SAFETY: a section of the mapped image, readable, which nothing writes now.
            (start, unsafe {
                std::slice::from_raw_parts((base + start) as *const u8, len)
            })
        })
        .collect();
    resolve(&code, info.size_of_image as usize)
}

/// `jmp [rip + 0]` and the address it jumps to: 14 bytes of code that
/// reach anywhere.
fn far_jump(to: usize) -> [u8; 14] {
    let mut code = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    code[6..].copy_from_slice(&(to as u64).to_le_bytes());
    code
}

/// The 32-bit distance of a `call` at `call` (its first byte) to `to`, if
/// it reaches.
fn call_distance(call: usize, to: usize) -> Option<[u8; 4]> {
    i32::try_from(to as i64 - (call as i64 + 5))
        .ok()
        .map(i32::to_le_bytes)
}

/// What [`install`] rewired, kept for [`uninstall`]: the injected build's
/// way out restores the title's call before it goes.
struct Installed {
    /// The image's base in this process.
    base: usize,
    /// The call site's rva ([`Site::HookCall`]).
    call: usize,
    /// The distance bytes `install` wrote over the call's rel32.
    distance: [u8; 4],
}

static INSTALLED: std::sync::Mutex<Option<Installed>> = std::sync::Mutex::new(None);

/// Memory for code within reach of a `jmp rel32`/`call rel32` at `at`.
fn near(at: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
    };
    let at = at & !0xffff;
    (0x10_0000..0x7000_0000)
        .step_by(0x10_0000)
        .flat_map(|d| [at.checked_sub(d), at.checked_add(d)])
        .flatten()
        .find_map(|place| {
            // SAFETY: reserves free memory at that address or fails.
            let got = unsafe {
                VirtualAlloc(
                    place as *const _,
                    64 << 10,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                )
            } as usize;
            (got != 0).then_some(got)
        })
}

/// Writes `new` over the `expect.len()` bytes at `base + rva`, with the
/// image's pages made writable for the write and restored after. False
/// when the bytes are not the expected ones or the write failed.
///
/// Deliberately silent: the callers run it with every other thread of
/// the process suspended, and anything in here that allocates or logs
/// could grab a lock a frozen thread holds — a deadlock of the whole
/// title. The callers report the failure once the threads run again.
///
/// # Safety
/// `base` is the mapped image and `rva` a place in its code.
pub unsafe fn patch(base: usize, rva: usize, expect: &[u8], new: &[u8]) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    unsafe extern "system" {
        fn GetCurrentProcess() -> windows_sys::Win32::Foundation::HANDLE;
    }
    let at = (base + rva) as *mut u8;
    // SAFETY: the place is inside the mapped image of this exact build.
    let now = unsafe { std::slice::from_raw_parts(at, expect.len()) };
    if now != expect || new.len() != expect.len() {
        return false;
    }
    let mut old = 0;
    // SAFETY: changing the protection of those bytes only, restored below.
    if unsafe { VirtualProtect(at as _, new.len(), PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
        return false;
    }
    // SAFETY: writable now; the bytes are the ones checked above.
    unsafe {
        std::ptr::copy_nonoverlapping(new.as_ptr(), at, new.len());
        VirtualProtect(at as _, new.len(), old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as _, new.len());
    }
    true
}

/// Finds the sites in the image mapped at `base` and makes the title's
/// call of its cheat input function a call of `hook` (the address of a
/// function without arguments in the title's calling convention, which
/// calls [`Site::CheatsUpdate`] itself). `Err` says why nothing was
/// changed; the sites are returned either way they were found.
///
/// # Safety
/// `base` is the mapped image `info` describes; `hook` stays valid for the
/// process.
#[cfg(windows)]
pub unsafe fn install(base: usize, info: &Image, hook: usize) -> (Sites, Result<(), String>) {
    // SAFETY: forwarded from this function's contract; the slices end with
    // the call, before anything is written.
    let sites = unsafe { find(base, info) };
    let (Some(call), Some(_), Some(_)) = (
        sites.get(Site::HookCall),
        sites.get(Site::CheatsUpdate),
        sites.get(Site::Defer),
    ) else {
        return (
            sites,
            Err("the title's cheat update or its deferred call was not found".into()),
        );
    };
    let Some(stub) = near(base + call) else {
        return (
            sites,
            Err("no free memory near the title's code for the hook".into()),
        );
    };
    let Some(distance) = call_distance(base + call, stub) else {
        return (
            sites,
            Err("the hook's code is out of reach of the call".into()),
        );
    };
    // SAFETY: `stub` is fresh writable memory of ours, 64 KiB of it.
    unsafe { std::ptr::copy_nonoverlapping(far_jump(hook).as_ptr(), stub as *mut u8, 14) };
    // The call's displacement is four bytes; every other thread is held
    // still for the write so none reads it half changed.
    let _held = crate::game::hold_threads();
    let done = unsafe {
        // The pattern's own bytes: the function right after (`call +7`).
        patch(base, call + 1, &[0x07, 0, 0, 0], &distance)
    };
    if done {
        *INSTALLED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Installed { base, call, distance });
        (sites, Ok(()))
    } else {
        (sites, Err("the call could not be rewritten".into()))
    }
}

/// Puts the title's call back the way it was — the original distance
/// (`call + 5 + 7`, the function right after) over the bytes `install`
/// wrote — with every other thread held for the write, as the install
/// did. Answers whether the title is clean: `true` when nothing was
/// hooked or the call was put back; `false` when the rewrite failed —
/// the stub then still jumps into this module and it must not unload.
///
/// The stub's memory is deliberately never freed — same discipline as
/// the trampoline and closure pages: 64 KiB of committed memory is a
/// negligible leak next to the certainty that no preempted thread can
/// ever resume into memory that was handed back. No delay can prove a
/// thread is not inside the stub; not freeing it can.
///
/// # Safety
/// `base` is the mapped image `install` worked on.
#[cfg(windows)]
pub unsafe fn uninstall() -> bool {
    let Some(installed) = INSTALLED.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return true;
    };
    let _held = crate::game::hold_threads();
    // SAFETY: as `patch`; the rel32 field takes the original bytes back.
    unsafe {
        patch(
            installed.base,
            installed.call + 1,
            &installed.distance,
            &[0x07, 0, 0, 0],
        )
    }
}
