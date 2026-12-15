// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! MetaPed outfit removal and exact piece restore.
//!
//! The layout, RVAs, signatures and category tables are ported from
//! ACDevkit/CptnMath `src/metaped.cpp` (MIT), whose research documents the
//! working path on GTA VI 1.0.2.1. CptnMath in turn credits arcalone and
//! nvianin's in-game findings. The important points are:
//!
//! - inventory "unworn" flags are not enough: the game dresses the ped again
//!   from its outfit about a second later;
//! - the live MetaPed component list must be changed through the game's own
//!   removal routine at RVA 0x027AB720;
//! - a piece's 12-byte key is kept when it is removed, so it can be requested
//!   and put back exactly through native 0x33E80177B03DA5B6.

use super::mem;

pub const WEAR_NATIVE: u64 = 0x33E8_0177_B03D_A5B6;

const IMAGE_SIZE: u32 = 0x0B06_D000;
const RESOLVE_RVA: usize = 0x0526_E340;
const META_RVA: usize = 0x00FE_83B0;
const REMOVE_RVA: usize = 0x027A_B720;
const RESIDENT_RVA: usize = 0x019E_4DD0;
const REQUEST_RVA: usize = 0x007A_0E80;

const RESOLVE_SIG: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0xE8];
const META_SIG: &[u8] = &[
    0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x06, 0x00,
];
const REMOVE_SIG: &[u8] = &[
    0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x85, 0xC9, 0x74, 0x48,
    0x83, 0x7A, 0x08, 0x00, 0x48, 0x89, 0xD7, 0x74, 0x3F, 0x8B, 0xA9, 0x9C, 0x00, 0x00, 0x00,
];
const RESIDENT_SIG: &[u8] = &[
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x48, 0x8D, 0x7C, 0x24, 0x20, 0x48,
    0x89, 0xF9, 0x48, 0x89, 0xF2, 0xE8,
];
const REQUEST_SIG: &[u8] = &[
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x78, 0x4C, 0x89, 0xC8, 0x4C, 0x8B, 0x8C, 0x24, 0xB8, 0x00,
    0x00, 0x00, 0x48, 0x89, 0xCF, 0x48, 0x8B, 0x8C, 0x24, 0xB0, 0x00, 0x00, 0x00,
];

const ECS_OFF: usize = 0x9C;
const COUNT_OFF: usize = 0x160;
const BLOCKS_OFF: usize = 0x168;
const ENTRY_SIZE: usize = 0x28;
const ITEM_OFF: usize = 0x50;
const CAT_OFF: usize = 0x54;
const RECORD_OFF: usize = 0x08;
const RECORD_SCAN: usize = 0x20;
const MAX_COMPONENTS: usize = 512;
const REMOVE_FLAGS: u8 = 0x1D;

pub const BASE_TOPS: u32 = 0x3459_6CE1;
pub const BASE_BOTTOMS: u32 = 0x4E34_7DC1;
pub const BODY_UPPERS: u32 = 0x3817_131D;
pub const BODY_LOWERS: u32 = 0x4492_5BFD;

// CptnMath's category table: underwear/swimwear and clothes that cover the body.
const COVERING: &[u32] = &[
    0x768BC00A, 0x3E3E663E, 0xC78A7E1B, 0xA997270C, 0x05028601, 0xF8B760F6, 0xB26E035D,
    0x156C4292, 0x8BE5B104, 0x1FA32872, 0x12E116B2, 0xDBF778A1, 0x1B3E549C, 0xD0C4E8D3,
    0xC4F25EB5, 0xB7174333, 0x2530336D, 0x1D36A415, 0x3F50F104, 0xCDC8E407, 0xC18815D6,
    0x690FFEE0, 0x2CAA4535, 0x332E92D8, 0x70D4BE6A, 0x0818A780, 0x7C3C43E7, 0xB82D0DBA,
    0xAD664D61, 0x53D302D9, 0xE06D30CE, 0xECE2D351, 0x9DEBFCC2, 0x485EE834, 0x52B16A2E,
    0x995B4F19, 0xAC641C9A, 0x69BE105F, 0x58FED40C, 0xE067789F, 0xF6DA9DB6, 0x98647411,
    0x596DBAB8, 0xF6D4976D, 0x1D4C528A, 0xC9A23663, 0xAED56539, 0x917311A8, 0x49C12CE0,
    0xF5D208E9, 0xA0E3AB7F, 0xDAB87ACE, 0xFC364CF7, 0xD7C6BADD, 0xC694E875, 0xF861E7CA,
    0x777EC6EF, 0x2393DFC8, 0xABDEF141, 0x7B420F92, 0x0F8C1911, 0x6034E61E, 0xEABE0032,
    0xBF41715D, 0x8947A41C, 0xF8BB65BE, 0xD61925EE, 0x67C09EC8, 0x23858DCE, 0xDF42DDF8,
    0x12805080, 0x8E88BCDE, 0xF31023B4, 0xD8814344,
];

// CptnMath's category table: accessories over the clothes, safe on any ped.
const ACCESSORIES: &[u32] = &[
    0x9925C067, 0x1D79B81C, 0xF9C3EB12, 0x119F1244, 0xFC12C26E, 0x6AA98185, 0x7505EF42,
    0xAD29236E, 0xD06BD5B2, 0xD49A5421, 0xBE054C73, 0x1C1DD8CE, 0x7A4CDFC3, 0xBD36AE49,
    0x3599A872, 0xBCC9A791, 0xC721C2AB, 0x29972BF5, 0xCDD4AEB5, 0x1B59D99E, 0x589AD0AE,
    0x83258230, 0x515C25F5, 0xD252B18F, 0xB8F8D0AE, 0x2406AF37, 0x5519B61A, 0x5FC29285,
    0xFE75E818, 0xE55253E8, 0x284F1925, 0xC9789984, 0x357638EA, 0x7939AA29, 0x804BC50D,
    0x7B434C9A, 0xE42FA6F7, 0x7FE84E9E, 0xFA35111F, 0x5B72184A, 0x1B2AE76C, 0x0F334493,
    0x4835F342, 0x3F7F3587, 0x35BC0933, 0x3ABFC3EE, 0xF833735A, 0xF463F569, 0x3620668E,
    0x5374A87E, 0x98C1C4CE, 0xAE0CADF3, 0x2BBA24D3, 0x71C2EC23, 0x041E206D, 0x877A2CF7,
    0x81332D8C, 0x507C807D, 0x76F0E272, 0x35C97FE3, 0x1D59E7C9, 0x9BD332FB, 0x2BEF17A5,
    0x3EFBF17A, 0xE193801E, 0xF6C29CF8, 0x423D8367, 0xECA1A362, 0x95C392B3, 0x813B3D06,
    0xA0D27180, 0x874E227F, 0x1C25FCFF, 0x8D150D40, 0xB699A081, 0x5FA93914, 0xB57E3AA1,
    0x9B20585A, 0x6A3525F3, 0xBC87A0F7, 0xF8F6EA7D, 0xB6AA477F, 0x36F78B53, 0x198C9A6E,
    0xBB96160D, 0x1ED4D745, 0x75060BED, 0x9899D996, 0xA478703E, 0x6D7004FE, 0x3E433B5F,
    0xEF9F3DC2, 0x46B0D46F, 0x25EDE02A, 0xBF718B3A, 0xD2F55047, 0x398A31B5,
];

fn covering(category: u32) -> bool {
    COVERING.contains(&category)
}

fn accessory(category: u32) -> bool {
    ACCESSORIES.contains(&category)
}

fn has_body(categories: &[u32]) -> bool {
    categories.contains(&BASE_TOPS) && categories.contains(&BASE_BOTTOMS)
        || categories.contains(&BODY_UPPERS) && categories.contains(&BODY_LOWERS)
}

/// What comes off: accessories always; covering clothes only when the body
/// is known to remain underneath. CptnMath's Jason/Lucia exception is the
/// `body_known` argument: their live component list can omit the base layers.
pub fn plan(categories: &[u32], body_known: bool) -> Vec<u32> {
    let strip = has_body(categories) || body_known;
    let mut out = Vec::new();
    for &category in categories {
        if (accessory(category) || strip && covering(category)) && !out.contains(&category) {
            out.push(category);
        }
    }
    out
}

/// One worn MetaPed component with the piece key when its record has one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Worn {
    pub category: u32,
    pub item: u32,
    pub key_lo: u64,
    pub key_hi: u32,
}

impl Worn {
    pub fn restorable(&self) -> bool {
        self.item != 0 && self.key_lo != 0
    }
}

#[repr(C)]
struct CategorySlice {
    categories: *const u32,
    count: u32,
    reserved: u32,
}

/// The game's asynchronous callback object. `RequestMetaPedAsset` reads both
/// delegates even when they are empty, so they must be real 32-byte cells —
/// not null pointers.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct Delegate {
    context: usize,
    invoke: usize,
    copy: usize,
    destroy: usize,
}

/// Twelve meaningful key bytes in the same 16-byte aligned cell CptnMath
/// passes to the loader routines.
#[repr(align(16))]
struct Key([u8; 16]);

#[allow(dead_code)]
type ResolveFn = unsafe extern "win64" fn(*const u64) -> usize;
#[allow(dead_code)]
type MetaFn = unsafe extern "win64" fn(u32) -> usize;
#[allow(dead_code)]
type RemoveFn = unsafe extern "win64" fn(usize, *const CategorySlice, usize, u8);
#[allow(dead_code)]
type ResidentFn = unsafe extern "win64" fn(*const u8) -> u8;
#[allow(dead_code)]
type RequestFn = unsafe extern "win64" fn(
    *mut u8,
    *const u8,
    u32,
    *const f32,
    *const Delegate,
    *const Delegate,
) -> usize;

/// The checked image and the routines CptnMath's research gives for it.
pub struct MetaPed {
    base: usize,
}

impl MetaPed {
    /// The routines of build 1.0.2.1, checked by image size and first bytes.
    pub fn checked(base: usize, size: u32) -> Result<Self, String> {
        if size != IMAGE_SIZE {
            return Err("Not in this executable: outfit removal needs game build 1.0.2.1.".into());
        }
        let sig = |rva: usize, expected: &[u8]| {
            mem::read_vec(base + rva, expected.len()).is_some_and(|bytes| bytes == expected)
        };
        if !sig(RESOLVE_RVA, RESOLVE_SIG)
            || !sig(META_RVA, META_SIG)
            || !sig(REMOVE_RVA, REMOVE_SIG)
        {
            return Err(
                "Not in this executable: the game's MetaPed removal routines were not found."
                    .into(),
            );
        }
        Ok(Self { base })
    }

    /// Restore needs the clothing loader as well as the removal routines.
    pub fn can_restore(&self) -> Result<(), String> {
        let sig = |rva: usize, expected: &[u8]| {
            mem::read_vec(self.base + rva, expected.len())
                .is_some_and(|bytes| bytes == expected)
        };
        if !sig(RESIDENT_RVA, RESIDENT_SIG) || !sig(REQUEST_RVA, REQUEST_SIG) {
            return Err(
                "Not in this executable: the game's clothing loader was not found.".into(),
            );
        }
        Ok(())
    }

    /// The ped object from its two-slot script reference.
    ///
    /// # Safety
    /// On the title's thread; the reference must be one the title gave.
    pub unsafe fn resolve(&self, reference: [u64; 2]) -> Result<usize, String> {
        #[repr(align(16))]
        struct Reference([u64; 2]);
        let reference = Reference(reference);
        // SAFETY: the title's resolver behind the vehguard — its walk
        // of a streaming ECS chain faulting was the deep half's crash.
        let ped = unsafe {
            super::vehguard::guarded4(self.base + RESOLVE_RVA, reference.0.as_ptr() as u64, 0, 0, 0)
        } as usize;
        // plausible_ptr, not a bare threshold: the port's ECS chain
        // answers counters and hashes where the console build answers
        // addresses — the crash reports read exactly those as pointers.
        super::mem::plausible_ptr(ped)
            .then_some(ped)
            .ok_or_else(|| "this body has no live ped object".into())
    }

    /// The ped's MetaPed object.
    ///
    /// # Safety
    /// On the title's thread; `ped` is the object [`Self::resolve`] returned.
    pub unsafe fn meta(&self, ped: usize) -> Result<usize, String> {
        let ecs = mem::read_u32(ped + ECS_OFF).ok_or("the ped's ECS handle is unreadable")?;
        if ecs == 0 {
            return Err("this body has no MetaPed look".into());
        }
        let meta = unsafe {
            super::vehguard::guarded4(self.base + META_RVA, u64::from(ecs), 0, 0, 0)
        } as usize;
        super::mem::plausible_ptr(meta)
            .then_some(meta)
            .ok_or_else(|| "this body has no MetaPed look".into())
    }

    /// Every component currently worn, with its exact piece key when present.
    pub fn worn(meta: usize) -> Result<Vec<Worn>, String> {
        let count = mem::read_u32(meta + COUNT_OFF)
            .ok_or("its component list is unreadable")? as usize;
        if count > MAX_COMPONENTS {
            return Err("its component list is not a MetaPed list".into());
        }
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let block_at = meta + BLOCKS_OFF + (i / 3) * 8;
            let block = mem::read_u64(block_at).ok_or("its component list is unreadable")? as usize;
            let entry = block + (i % 3) * ENTRY_SIZE;
            let def = mem::read_u64(entry).ok_or("its component list is unreadable")? as usize;
            let mut worn = Worn {
                item: mem::read_u32(def + ITEM_OFF).unwrap_or(0),
                category: mem::read_u32(def + CAT_OFF).unwrap_or(0),
                ..Worn::default()
            };
            if worn.item != 0
                && let Some(record) = mem::read_u64(entry + RECORD_OFF).map(|p| p as usize)
                && record > 0x10000
                && let Some(bytes) = mem::read_vec(record, RECORD_SCAN + 12)
            {
                for offset in (0..=RECORD_SCAN).step_by(4) {
                    let key = &bytes[offset..offset + 12];
                    if u32::from_le_bytes(key[..4].try_into().unwrap()) == worn.item && key[11] == 0xFF {
                        worn.key_lo = u64::from_le_bytes(key[..8].try_into().unwrap());
                        worn.key_hi = u32::from_le_bytes(key[8..12].try_into().unwrap());
                        break;
                    }
                }
            }
            out.push(worn);
        }
        Ok(out)
    }

    /// Removes every component in `categories` from the live ped.
    ///
    /// # Safety
    /// On the title's thread; `ped` is the object [`Self::resolve`] returned.
    pub unsafe fn remove(&self, ped: usize, categories: &[u32]) -> Result<(), String> {
        if categories.is_empty() {
            return Ok(());
        }
        let slice = CategorySlice {
            categories: categories.as_ptr(),
            count: categories.len() as u32,
            reserved: 0,
        };
        unsafe {
            super::vehguard::guarded4(
                self.base + REMOVE_RVA,
                ped as u64,
                std::ptr::addr_of!(slice) as u64,
                0,
                u64::from(REMOVE_FLAGS),
            )
        };
        Ok(())
    }

    fn key_bytes(piece: &Worn) -> Key {
        let mut key = Key([0u8; 16]);
        key.0[..8].copy_from_slice(&piece.key_lo.to_le_bytes());
        key.0[8..12].copy_from_slice(&piece.key_hi.to_le_bytes());
        key
    }

    /// Whether this exact piece is resident.
    ///
    /// # Safety
    /// On the title's thread.
    pub unsafe fn resident(&self, piece: &Worn) -> bool {
        let key = Self::key_bytes(piece);
        unsafe { super::vehguard::guarded4(self.base + RESIDENT_RVA, key.0.as_ptr() as u64, 0, 0, 0) != 0 }
    }

    /// Asks the game to load this exact piece. True when it took the request.
    ///
    /// # Safety
    /// On the title's thread.
    pub unsafe fn request(&self, piece: &Worn) -> bool {
        #[repr(align(16))]
        struct Out([u8; 16]);
        #[repr(align(16))]
        struct Pos([f32; 4]);
        let key = Self::key_bytes(piece);
        let mut out = Out([0; 16]);
        let pos = Pos([0.0; 4]);
        let delegates = [Delegate::default(); 2];
        unsafe {
            super::vehguard::guarded6(
                self.base + REQUEST_RVA,
                out.0.as_mut_ptr() as u64,
                key.0.as_ptr() as u64,
                0,
                pos.0.as_ptr() as u64,
                delegates.as_ptr() as u64,
                delegates.as_ptr().add(1) as u64,
            )
        };
        out.0[..12] == key.0[..12]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(non_snake_case)]
    fn game_call_layouts_match_CptnMath() {
        assert_eq!(std::mem::size_of::<CategorySlice>(), 16);
        assert_eq!(std::mem::size_of::<Delegate>(), 32);
        assert_eq!(std::mem::align_of::<Delegate>(), 16);
        assert_eq!(std::mem::align_of::<Key>(), 16);
    }

    #[test]
    fn strip_plan_keeps_clothes_on_without_a_body() {
        let shirt = COVERING[12];
        let hat = ACCESSORIES[0];
        assert_eq!(plan(&[shirt, hat], false), vec![hat]);
        assert!(plan(&[shirt, hat], true).contains(&shirt));
        assert!(plan(&[BASE_TOPS, BASE_BOTTOMS, shirt], false).contains(&shirt));
    }
}
