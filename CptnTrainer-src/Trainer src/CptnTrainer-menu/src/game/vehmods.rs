//! The vehicle mod shop's low layer — the port of Kerosene's
//! `vehmods.cpp` (0.11.x, validated in game on this build): the game's
//! own functions that resolve a vehicle, find its mod component, list
//! its slots and fit parts, because the fitting natives are unreliable
//! from a plugin.
//!
//! Every call goes through the vehguard — the vectored-exception
//! equivalent of their `__try/__except` — and every function's first
//! twenty bytes are checked against the reference build before it is
//! ever called: the same discipline as the bank deposit. A signature
//! that does not match means the game is not the build the research
//! belongs to, and the whole shop stays closed rather than guessing.
//!
//! Reads never need the guard: they go through ReadProcessMemory, which
//! fails cleanly on what is not there.

use super::mem;
use super::vehguard;

/// The reference build this research belongs to: PE timestamp and image
/// size, the same pair the bank deposit validates.
pub(crate) const GAME_BUILD: u32 = 1794606036;
const IMAGE_SIZE: u32 = 0x0B06_D000;

/// The internal functions, as offsets into the image. Same build only —
/// every one is byte-checked before use.
const ENTITY_RESOLVE_RVA: usize = 0x007B_A630;
const VEHICLE_RESOLVE_RVA: usize = 0x00D3_5050;
const MOD_COMP_RVA: usize = 0x04E6_81D0;
const MOD_COMP_C1E_RVA: usize = 0x04E6_8150;
const PART_GET_RVA: usize = 0x0124_4DC0;
const ADD_PART_RVA: usize = 0x03D1_E560;
const SLOT_LIST_RVA: usize = 0x0381_6DB0;
const SLOT_PARTS_RVA: usize = 0x0381_7190;
const LIST_FREE_RVA: usize = 0x04D9_C130;

/// The paint catalog's globals: the mod item catalog (+0x14 count,
/// +0x18 offsets into the item database) and the database itself.
const ITEM_DATABASE_BASE_RVA: usize = 0x0AB8_3EC0;
const MOD_ITEM_CATALOG_RVA: usize = 0x0AB8_3EB8;

/// The paint natives — called through the ordinary native layer, they
/// are ordinary script functions.
pub(crate) const MOD_ITEM_SLOT_NATIVE: u64 = 0xAC7E_989C_A030_3B7A;
pub(crate) const PAINT_RGB_NATIVE: u64 = 0xCC96_74C5_3671_0C5C;

/// The four paint slots: primary, secondary, third, and the secondary's
/// alternative some cars use.
pub(crate) const SLOT_PRIMARY: u32 = 0xFDB5_08CB;
pub(crate) const SLOT_SECONDARY: u32 = 0x9685_3611;
pub(crate) const SLOT_THIRD: u32 = 0x5A3D_8325;
pub(crate) const SLOT_SECONDARY_ALT: u32 = 0x32A8_7BF6;

/// Byte signatures from the reference build, twenty bytes each — the
/// deposit's discipline: exact bytes or the function is not what the
/// research says, and the shop stays closed.
const ENTITY_RESOLVE_SIG: [u8; 20] = [
    0x56, 0x48, 0x83, 0xEC, 0x20, 0xE8, 0x96, 0xCC, 0xC7, 0xFF, 0x48, 0x85, 0xC0, 0x74, 0x1E, 0x48,
    0x89, 0xC6, 0x48, 0x8B,
];
const VEHICLE_RESOLVE_SIG: [u8; 20] = [
    0x56, 0x48, 0x83, 0xEC, 0x20, 0xE8, 0x76, 0x22, 0x70, 0xFF, 0x48, 0x85, 0xC0, 0x74, 0x1E, 0x48,
    0x89, 0xC6, 0x48, 0x8B,
];
const MOD_COMP_SIG: [u8; 20] = [
    0xB8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8D, 0x15, 0xD4, 0x71, 0xD5, 0x05, 0xC4, 0xE2, 0x78, 0xF7,
    0xC1, 0x4C, 0x69, 0xC0,
];
const MOD_COMP_C1E_SIG: [u8; 20] = [
    0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x04, 0x00, 0x75, 0x3A, 0x81, 0xE1,
    0xFF, 0xFF, 0x01, 0x00,
];
const PART_GET_SIG: [u8; 20] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48,
    0x89, 0xCE, 0x89, 0xD1,
];
const ADD_PART_SIG: [u8; 20] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x58,
    0x04, 0x00, 0x00, 0x48,
];
const SLOT_LIST_SIG: [u8; 20] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38,
    0x48, 0x89, 0xD6, 0xE8,
];
const SLOT_PARTS_SIG: [u8; 20] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x48,
    0x4C, 0x89, 0xC6, 0x89,
];
const LIST_FREE_SIG: [u8; 20] = [
    0xE9, 0x1B, 0x00, 0x00, 0x00, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
    0x48, 0x89, 0xC8, 0x48,
];

/// The signatures against their RVAs, one table for the check.
const FUNCTIONS: [(usize, &[u8; 20], &str); 9] = [
    (ENTITY_RESOLVE_RVA, &ENTITY_RESOLVE_SIG, "entity resolve"),
    (VEHICLE_RESOLVE_RVA, &VEHICLE_RESOLVE_SIG, "vehicle resolve"),
    (MOD_COMP_RVA, &MOD_COMP_SIG, "mod component"),
    (MOD_COMP_C1E_RVA, &MOD_COMP_C1E_SIG, "mod component (ECS)"),
    (PART_GET_RVA, &PART_GET_SIG, "slot read"),
    (ADD_PART_RVA, &ADD_PART_SIG, "add part"),
    (SLOT_LIST_RVA, &SLOT_LIST_SIG, "slot list"),
    (SLOT_PARTS_RVA, &SLOT_PARTS_SIG, "slot parts"),
    (LIST_FREE_RVA, &LIST_FREE_SIG, "list free"),
];

/// What `inspect` learns about one vehicle: the object pointers the
/// resolvers return, the ECS handle at +0x9C, and the mod component
/// through both accessors (the C1E one is the accessor the game's own
/// apply-preset routine uses).
#[derive(Default, Clone, Copy)]
pub(crate) struct Info {
    pub entity: usize,
    pub vehicle: usize,
    pub ecs: u32,
    pub comp: usize,
    pub comp_c1e: usize,
}

/// One catalog entry: a mod item with its hash and the slot its meta
/// names.
#[derive(Clone, Copy)]
pub(crate) struct CatalogItem {
    pub hash: u32,
    pub def: usize,
    pub slot: u32,
}

/// The state of the build check: 0 not done, 1 usable, -1 not this
/// build. Checked once — a wrong build never reaches the calls.
use std::sync::atomic::{AtomicI32, Ordering};
static STATE: AtomicI32 = AtomicI32::new(0);

/// Reads the image's own PE header: timestamp and size, the pair the
/// research pins.
fn image_valid(base: usize) -> bool {
    let Some(pe) = mem::read_u32(base + 0x3C).map(|p| p as usize) else {
        return false;
    };
    if !(0x40..0x1000).contains(&pe) {
        return false;
    }
    let stamp = mem::read_u32(base + pe + 8);
    let size = mem::read_u32(base + pe + 0x18 + 0x38);
    stamp == Some(GAME_BUILD) && size == Some(IMAGE_SIZE)
}

/// Whether every function's first bytes are the reference build's.
/// Logged once either way.
fn check(base: usize) -> bool {
    match STATE.load(Ordering::Relaxed) {
        1 => return true,
        -1 => return false,
        _ => {}
    }
    let mut ok = image_valid(base);
    if ok {
        for (rva, sig, what) in FUNCTIONS {
            let mut got = [0u8; 20];
            let read = mem::read_vec(base + rva, 20).map(|v| {
                got.copy_from_slice(&v);
            });
            if read.is_none() || &got != sig {
                super::log(&format!(
                    "vmods: the {what} function is not the reference build's: the mod shop stays closed"
                ));
                ok = false;
                break;
            }
        }
    } else {
        super::log("vmods: not the reference build: the mod shop stays closed");
    }
    STATE.store(if ok { 1 } else { -1 }, Ordering::Relaxed);
    ok
}

/// Resolves the vehicle's objects and mod component. `guid` is the
/// entity's own two-cell reference as the pools report it. Everything
/// None or zero when the build is wrong or the entity is not a vehicle
/// the game will resolve.
///
/// # Safety
/// On the game's script thread, inside the native pump — the functions
/// are the game's own, and the vehguard catches what the signatures did
/// not promise.
pub(crate) unsafe fn inspect(base: usize, guid: [u64; 2]) -> Option<Info> {
    if !check(base) {
        return None;
    }
    let mut out = Info::default();
    let guidp = guid.as_ptr() as u64;
    // SAFETY: forwarded from this function's contract; the resolvers
    // take the guid by pointer, one argument.
    out.entity = unsafe { vehguard::guarded4(base + ENTITY_RESOLVE_RVA, guidp, 0, 0, 0) } as usize;
    out.vehicle = unsafe { vehguard::guarded4(base + VEHICLE_RESOLVE_RVA, guidp, 0, 0, 0) } as usize;
    let at = if out.vehicle != 0 { out.vehicle } else { out.entity };
    if at == 0 {
        return None;
    }
    out.ecs = mem::read_u32(at + 0x9C)?;
    if out.ecs == 0 {
        return Some(out);
    }
    // SAFETY: as above; the accessors take the ECS handle, one argument.
    out.comp = unsafe { vehguard::guarded4(base + MOD_COMP_RVA, u64::from(out.ecs), 0, 0, 0) } as usize;
    out.comp_c1e =
        unsafe { vehguard::guarded4(base + MOD_COMP_C1E_RVA, u64::from(out.ecs), 0, 0, 0) } as usize;
    Some(out)
}

/// The item in one slot, through the game's own reader: part_get writes
/// it into a caller buffer. 0 when the slot is empty or the read fails.
///
/// # Safety
/// As `inspect`.
pub(crate) unsafe fn slot(base: usize, info: &Info, slot_hash: u32) -> u32 {
    if !check(base) || info.ecs == 0 || info.comp == 0 {
        return 0;
    }
    let mut out = 0u32;
    // SAFETY: as above; the buffer outlives the call.
    unsafe {
        vehguard::guarded4(
            base + PART_GET_RVA,
            &mut out as *mut u32 as u64,
            u64::from(info.ecs),
            u64::from(slot_hash),
            0,
        );
    }
    out
}

/// The mod kit the car was made with (component +0x2E0). A police car's
/// parts belong to its kit — a copy needs the kit before the parts.
pub(crate) fn kit(info: &Info) -> u32 {
    let c = if info.comp_c1e != 0 { info.comp_c1e } else { info.comp };
    if c == 0 {
        return 0;
    }
    mem::read_u32(c + 0x2E0).unwrap_or(0)
}

/// The parts fitted now: component +0x304 count, +0x308 the array of
/// item definition pointers, each definition's hash at +0x20 — the
/// layout the game's own apply-preset routine walks. Reads only, and
/// every one through the memory helpers, so a torn frame ends the
/// list early instead of faulting.
pub(crate) fn parts(info: &Info) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    if info.comp_c1e == 0 {
        return out;
    }
    let (Some(n), Some(arr)) = (
        mem::read_u32(info.comp_c1e + 0x304),
        mem::read_u64(info.comp_c1e + 0x308),
    ) else {
        return out;
    };
    if n > 1024 || (n > 0 && !mem::plausible_ptr(arr as usize)) {
        return out;
    }
    for i in 0..n {
        let Some(d) = mem::read_u64(arr as usize + i as usize * 8) else {
            break;
        };
        if !mem::plausible_ptr(d as usize) {
            break;
        }
        let Some(h) = mem::read_u32(d as usize + 0x20) else {
            break;
        };
        out.push((d as usize, h));
    }
    out
}

/// Fits one item definition on the car — the game's own add-part
/// routine, the one its apply-preset calls for each part. There is no
/// kit check here, unlike the fit native; if the item is waiting to be
/// taken off, adding it keeps it.
///
/// # Safety
/// As `inspect`. `def` must be a real item definition from the game's
/// own catalog or the car's own parts — never a made-up pointer.
pub(crate) unsafe fn add_part(base: usize, info: &Info, def: usize) -> bool {
    if !check(base) || info.comp_c1e == 0 || def == 0 {
        return false;
    }
    // SAFETY: forwarded from this function's contract; flag 0, bool 1 —
    // the arguments the apply-preset passes.
    unsafe {
        vehguard::guarded4(base + ADD_PART_RVA, info.comp_c1e as u64, def as u64, 0, 1);
    }
    true
}

/// The game's list shape for the slot routines: capacity, count, data —
/// freed with the game's own free.
#[repr(C)]
struct GameList {
    capacity: u32,
    count: u32,
    data: u64,
    spare: [u64; 2],
}

/// The slots a car accepts, or the parts one slot accepts. The routine
/// writes the list into a caller struct; its data is freed with the
/// game's own free, as the game itself does.
///
/// # Safety
/// As `inspect`.
unsafe fn read_list(base: usize, info: &Info, slot_hash: u32, slots: bool) -> Vec<u32> {
    let mut out = Vec::new();
    if !check(base) || info.ecs == 0 {
        return out;
    }
    let mut list = GameList {
        capacity: 0,
        count: 0,
        data: 0,
        spare: [0; 2],
    };
    let rva = if slots { SLOT_LIST_RVA } else { SLOT_PARTS_RVA };
    // SAFETY: as above; the struct outlives the call.
    unsafe {
        if slots {
            vehguard::guarded4(base + rva, u64::from(info.ecs), &mut list as *mut GameList as u64, 0, 0);
        } else {
            vehguard::guarded4(
                base + rva,
                u64::from(info.ecs),
                u64::from(slot_hash),
                &mut list as *mut GameList as u64,
                0,
            );
        }
    }
    if list.count > 0 && mem::plausible_ptr(list.data as usize) {
        let n = (list.count as usize).min(512);
        for i in 0..n {
            if let Some(v) = mem::read_u32(list.data as usize + i * 4) {
                out.push(v);
            } else {
                break;
            }
        }
    }
    if list.data != 0 {
        // SAFETY: as above; freeing the game's own allocation with the
        // game's own free, as its callers do.
        unsafe {
            vehguard::guarded4(base + LIST_FREE_RVA, list.data, 0, 0, 0);
        }
    }
    out
}

/// The slots this car accepts.
///
/// # Safety
/// As `inspect`.
pub(crate) unsafe fn slot_list(base: usize, info: &Info) -> Vec<u32> {
    unsafe { read_list(base, info, 0, true) }
}

/// The parts one slot of this car accepts.
///
/// # Safety
/// As `inspect`.
pub(crate) unsafe fn slot_parts(base: usize, info: &Info, slot_hash: u32) -> Vec<u32> {
    unsafe { read_list(base, info, slot_hash, false) }
}

/// The whole mod item catalog: every entry whose +0x19 byte marks a mod
/// item, with its hash (+0x20) and the slot its meta names (+0x10 →
/// +0x0C). A memory walk, no calls — the reads fail cleanly.
pub(crate) fn catalog(base: usize) -> Vec<CatalogItem> {
    let mut out = Vec::new();
    if !check(base) {
        return out;
    }
    let Some(cat) = mem::read_u64(base + MOD_ITEM_CATALOG_RVA)
        .filter(|&p| mem::plausible_ptr(p as usize))
        .map(|p| p as usize)
    else {
        return out;
    };
    let Some(db) = mem::read_u64(base + ITEM_DATABASE_BASE_RVA)
        .filter(|&p| mem::plausible_ptr(p as usize))
        .map(|p| p as usize)
    else {
        return out;
    };
    let Some(count) = mem::read_u32(cat + 0x14).map(|c| c as usize) else {
        return out;
    };
    if count == 0 || count > 262144 {
        return out;
    }
    let Some(offsets_at) = mem::read_u64(cat + 0x18)
        .filter(|&p| mem::plausible_ptr(p as usize))
        .map(|p| p as usize)
    else {
        return out;
    };
    for i in 0..count.min(131072) {
        let Some(off) = mem::read_u32(offsets_at + i * 4) else {
            break;
        };
        if off == 0 {
            continue;
        }
        let e = db + off as usize;
        let Some(kind) = mem::read_vec(e + 0x19, 1) else {
            continue;
        };
        if kind[0] != 1 {
            continue;
        }
        let Some(hash) = mem::read_u32(e + 0x20) else {
            continue;
        };
        if hash == 0 {
            continue;
        }
        let slot = mem::read_u64(e + 0x10)
            .filter(|&p| mem::plausible_ptr(p as usize))
            .and_then(|meta| mem::read_u32(meta as usize + 0x0C))
            .unwrap_or(0);
        out.push(CatalogItem {
            hash,
            def: e,
            slot,
        });
    }
    out
}

/// Whether a slot hash is one of the four paint slots.
pub(crate) fn is_paint_slot(s: u32) -> bool {
    s == SLOT_PRIMARY || s == SLOT_SECONDARY || s == SLOT_THIRD || s == SLOT_SECONDARY_ALT
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The signatures are the reference binary's own bytes — the test
    /// opens the real executable the way the deposit's test does, so a
    /// mistyped byte is caught here, never in the game. Ignored unless
    /// the binary is where the development machine keeps it.
    #[test]
    #[ignore]
    fn the_mod_shop_signatures_match_the_real_build() {
        let path = r"E:\GTA 6\GTA6.Xbox.v1.0.2.1-CYBERLEEK\game_scarlett_master.exe";
        let data = std::fs::read(path).expect("the reference binary");
        // The PE section walk, minimal: enough to map rvs.
        let pe = u32::from_le_bytes(data[0x3C..0x40].try_into().unwrap()) as usize;
        let nsec = u16::from_le_bytes(data[pe + 6..pe + 8].try_into().unwrap()) as usize;
        let optsize = u16::from_le_bytes(data[pe + 20..pe + 22].try_into().unwrap()) as usize;
        let mut secs = Vec::new();
        for i in 0..nsec {
            let sh = pe + 24 + optsize + i * 0x28;
            let vsize = u32::from_le_bytes(data[sh + 8..sh + 12].try_into().unwrap());
            let vaddr = u32::from_le_bytes(data[sh + 12..sh + 16].try_into().unwrap());
            let rsize = u32::from_le_bytes(data[sh + 16..sh + 20].try_into().unwrap());
            let raddr = u32::from_le_bytes(data[sh + 20..sh + 24].try_into().unwrap());
            secs.push((vaddr as usize, (vsize.max(rsize)) as usize, raddr as usize));
        }
        let rva2off = |rva: usize| -> Option<usize> {
            secs.iter()
                .find(|(vaddr, span, _)| *vaddr <= rva && rva < vaddr + span)
                .map(|(vaddr, _, raddr)| raddr + (rva - vaddr))
        };
        // The header's own numbers first.
        let stamp = u32::from_le_bytes(data[pe + 8..pe + 12].try_into().unwrap());
        assert_eq!(stamp, GAME_BUILD, "the reference binary's timestamp");
        for (rva, sig, what) in FUNCTIONS {
            let off = rva2off(rva).unwrap_or_else(|| panic!("{what}: rva outside the sections"));
            let got = &data[off..off + 20];
            assert_eq!(got, sig, "{what}: the signature is not the binary's");
        }
    }

    /// The paint slots are the four the research names, no duplicates.
    #[test]
    fn the_paint_slots_are_the_research() {
        assert!(is_paint_slot(SLOT_PRIMARY));
        assert!(is_paint_slot(SLOT_SECONDARY));
        assert!(is_paint_slot(SLOT_THIRD));
        assert!(is_paint_slot(SLOT_SECONDARY_ALT));
        assert!(!is_paint_slot(0xCF23_7743));
    }
}
