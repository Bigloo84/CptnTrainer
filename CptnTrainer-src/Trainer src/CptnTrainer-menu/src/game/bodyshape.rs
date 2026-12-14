// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Body fat and muscle through the ped's parameter store.
//!
//! The body is shaped by named float controls held in a parameter store
//! reached through the ped's ECS entity chain; the game's own setter
//! writes a control's value. The chain, the store layout, the control
//! table and the keep-and-yield discipline are ported from
//! ACDevkit/CptnMath `src/bodyshape.cpp` (GPL-3.0), which credits the
//! Modmee Character Editor (GPL-3.0, used with permission) for the
//! method, KLVS and Z-ROX for the underlying research — their notice
//! requires this credit in any derivative work — and SixNG/OpenVI
//! (GPL-3.0) for the control names. Everything targets the title's
//! 1.0.2.1 build, and so does this file.
//!
//! The important points are:
//!
//! - a control's value is written on top of the character's own, read
//!   once before anything is changed (the "base") and kept across
//!   sessions, so a slider set back to zero restores exactly what the
//!   character had;
//! - the game drives some controls itself every frame: a control it
//!   keeps resetting is yielded to it, or the body twitches;
//! - Jason and Lucia keep their shape per character; any other played
//!   body is shaped through a shared third slot, saved only while it
//!   is the saved body swap;
//! - the fat and muscle rows are macros over the per-part controls,
//!   exactly CptnMath's Body Fat / Body Muscle rows: every fat control
//!   moves together, every muscle control moves together, clamped.

use super::mem;

const IMAGE_SIZE: u32 = 0x0B06_D000;

/// The entity lookup and the parameter setter, build 1.0.2.1.
const ENTITY_FROM_ID_RVA: usize = 0x04D9_FA40; // entity* (u32 ecs id)
const SET_PARAM_RVA: usize = 0x04F9_5310; // void (store, u32 id, float value)

/// The three component type indices the chain reads as bytes in the
/// image: store type 3, object type 1, container type 2.
const TYPE3_RVA: usize = 0x0ABC_3B18;
const TYPE1_RVA: usize = 0x099A_9FE8;
const TYPE2_RVA: usize = 0x0A95_DF30;

/// The control entries' type in the store's list: the body controls.
const BODY_DOF: u32 = 0x2DEE_FADD;

/// The ped object's ECS id offset.
const ECS_OFF: usize = 0x9C;

/// A control's value is kept inside this range.
pub const CTL_MIN: f32 = -0.5;
pub const CTL_MAX: f32 = 1.5;

/// The first bytes of the two title routines used — a single mismatch
/// locks the feature, the same stance the outfit removal takes.
const SIGS: [(usize, [u8; 16]); 2] = [
    (
        ENTITY_FROM_ID_RVA,
        [
            0x48, 0x83, 0xEC, 0x28, 0xE8, 0x17, 0x00, 0x00, 0x00, 0x48, 0x85, 0xC0, 0x74, 0x09,
            0x48, 0x8B,
        ],
    ),
    (
        SET_PARAM_RVA,
        [
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xEC, 0x58,
        ],
    ),
];

/// One body control: the title's ids for values above (`more`) and below
/// (`less`) the character's own — `less` 0 means one input only — and
/// what the macros treat it as: 0 a shape control, 1 fat, 2 muscle.
pub struct Control {
    /// The control's name, SixNG/OpenVI's — the row ids and the
    /// settings keys are built on it.
    pub key: &'static str,
    /// The row's English label, CptnMath's — the translations key on it.
    pub label: &'static str,
    /// The body part page the row sits on: 0 chest, 1 belly and waist,
    /// 2 hips and butt, 3 legs, 4 arms and shoulders, 5 back and neck.
    pub group: u8,
    pub more: u32,
    pub less: u32,
    pub kind: u8,
}

/// The part pages' count (chest, belly and waist, hips and butt, legs,
/// arms and shoulders, back and neck).
pub const GROUPS: usize = 6;


/// The body controls, CptnMath's table with SixNG/OpenVI's names:
/// every one answers to its own menu row, the fat (1) and muscle (2)
/// kinds also move together with the two macro rows.
pub const CONTROLS: [Control; 36] = [
    Control { key: "chest_fat", label: "Chest Fat", group: 0, more: 0xFBC1_8785, less: 0x4716_4EB7, kind: 1 },
    Control { key: "chest_muscle", label: "Chest Muscle", group: 0, more: 0xF8CA_1901, less: 0, kind: 2 },
    Control { key: "breast_size", label: "Breast Size", group: 0, more: 0x377B_0101, less: 0x48F9_0678, kind: 0 },
    Control { key: "breast_height", label: "Breast Height", group: 0, more: 0xF9BC_636E, less: 0x12B6_DD5F, kind: 0 },
    Control { key: "breast_spacing", label: "Breast Spacing", group: 0, more: 0xB3E7_142F, less: 0x36C8_00C8, kind: 0 },
    Control { key: "breast_round", label: "Breast Roundness", group: 0, more: 0x8A7D_0C78, less: 0xB2EF_CB7F, kind: 0 },
    Control { key: "cleavage", label: "Cleavage", group: 0, more: 0xF9DC_7B4C, less: 0xC771_7EDF, kind: 0 },
    Control { key: "chest_height", label: "Chest Height", group: 0, more: 0xA064_C82B, less: 0x9B89_A2B0, kind: 0 },
    Control { key: "belly_fat", label: "Belly Fat", group: 1, more: 0xEFC8_58C0, less: 0x74A5_940E, kind: 1 },
    Control { key: "belly_muscle", label: "Belly Muscle", group: 1, more: 0x860A_629A, less: 0, kind: 2 },
    Control { key: "belly_round", label: "Belly Roundness", group: 1, more: 0xA1AE_DE2A, less: 0, kind: 0 },
    Control { key: "love_handles", label: "Love Handles", group: 1, more: 0xB0C8_1E7F, less: 0x9FFE_C641, kind: 1 },
    Control { key: "love_handles_muscle", label: "Love Handles Muscle", group: 1, more: 0x3F08_8CD7, less: 0, kind: 2 },
    Control { key: "hip_fat", label: "Hip Fat", group: 2, more: 0x0978_BF99, less: 0x596B_89F1, kind: 1 },
    Control { key: "hip_muscle", label: "Hip Muscle", group: 2, more: 0xFC1A_AED3, less: 0, kind: 2 },
    Control { key: "hip_width", label: "Hip Width", group: 2, more: 0x6C83_D62B, less: 0, kind: 0 },
    Control { key: "hip_height", label: "Hip Height", group: 2, more: 0xA64A_2B22, less: 0xEE16_A69C, kind: 0 },
    Control { key: "butt_fat", label: "Butt Fat", group: 2, more: 0xB65F_7951, less: 0x1D70_BFC2, kind: 1 },
    Control { key: "butt_muscle", label: "Butt Muscle", group: 2, more: 0x2267_FEEB, less: 0, kind: 2 },
    Control { key: "butt_size", label: "Butt Size", group: 2, more: 0x5A50_2AE2, less: 0, kind: 0 },
    Control { key: "thigh_fat", label: "Thigh Fat", group: 3, more: 0x525A_6395, less: 0x7636_CA63, kind: 1 },
    Control { key: "thigh_muscle", label: "Thigh Muscle", group: 3, more: 0x9E37_DC2E, less: 0, kind: 2 },
    Control { key: "calf_fat", label: "Calf Fat", group: 3, more: 0x4C92_B04A, less: 0xB392_5C52, kind: 1 },
    Control { key: "calf_muscle", label: "Calf Muscle", group: 3, more: 0x798A_A11F, less: 0, kind: 2 },
    Control { key: "shoulder_fat", label: "Shoulder Fat", group: 4, more: 0x6D82_64CA, less: 0xFB03_9566, kind: 1 },
    Control { key: "shoulder_muscle", label: "Shoulder Muscle", group: 4, more: 0xAB82_DA7B, less: 0, kind: 2 },
    Control { key: "upper_arm_fat", label: "Upper Arm Fat", group: 4, more: 0xC8A4_1369, less: 0x5A70_29E5, kind: 1 },
    Control { key: "upper_arm_muscle", label: "Upper Arm Muscle", group: 4, more: 0x3765_7A6B, less: 0, kind: 2 },
    Control { key: "biceps", label: "Biceps", group: 4, more: 0xC0FD_5915, less: 0, kind: 2 },
    Control { key: "triceps", label: "Triceps", group: 4, more: 0xA981_E727, less: 0, kind: 2 },
    Control { key: "forearm_fat", label: "Forearm Fat", group: 4, more: 0x7E5F_130B, less: 0x49C5_AC98, kind: 1 },
    Control { key: "forearm_muscle", label: "Forearm Muscle", group: 4, more: 0x33C4_E1EA, less: 0, kind: 2 },
    Control { key: "back_fat", label: "Back Fat", group: 5, more: 0x722B_3991, less: 0xE794_22CF, kind: 1 },
    Control { key: "back_muscle", label: "Back Muscle", group: 5, more: 0x083E_8443, less: 0, kind: 2 },
    Control { key: "neck_fat", label: "Neck Fat", group: 5, more: 0x3346_33C1, less: 0xEFC4_DBFF, kind: 1 },
    Control { key: "neck_muscle", label: "Neck Muscle", group: 5, more: 0x97D1_11CF, less: 0, kind: 2 },
];

#[allow(dead_code)]
type EntityFromIdFn = unsafe extern "win64" fn(u32) -> usize;
#[allow(dead_code)]
type SetParamFn = unsafe extern "win64" fn(usize, u32, f32);

/// One control entry of the store: its id, and its current value when
/// the value frame holds it.
#[derive(Clone, Copy)]
pub struct Dof {
    pub id: u32,
    pub value: f32,
    pub has: bool,
}

/// The checked image and the routines CptnMath's research gives for it.
pub struct BodyShape {
    base: usize,
}

impl BodyShape {
    /// The routines of build 1.0.2.1, checked by image size and first
    /// bytes — the same gate the outfit removal passes.
    pub fn checked(base: usize, size: u32) -> Result<Self, String> {
        if size != IMAGE_SIZE {
            return Err("Not in this executable: body shaping needs game build 1.0.2.1.".into());
        }
        for (rva, expected) in SIGS {
            let ok = mem::read_vec(base + rva, expected.len())
                .is_some_and(|bytes| bytes == expected);
            if !ok {
                return Err(
                    "Not in this executable: the title's body-shape routines were not found."
                        .into(),
                );
            }
        }
        Ok(Self { base })
    }

    /// The entity for an ECS id, through the title's own lookup.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn entity(&self, id: u32) -> usize {
        // SAFETY: forwarded from the caller's contract; a verified title
        // routine answering its own entity table, behind the vehguard.
        unsafe { super::vehguard::guarded4(self.base + ENTITY_FROM_ID_RVA, u64::from(id), 0, 0, 0) as usize }
    }

    /// Writes a control's value through the title's own setter.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call; `store` must be
    /// the live parameter store of a live ped.
    pub unsafe fn set_param(&self, store: usize, id: u32, value: f32) {
        // SAFETY: forwarded from this function's contract — behind the
        // vehguard, the float in xmm2 as the ABI puts it. The deep
        // half's writes are the title's own setter walking a store the
        // streaming may still rebuild: a faulted write is a no-op now,
        // never the crash it was.
        unsafe {
            super::vehguard::guarded4f3(
                self.base + SET_PARAM_RVA,
                store as u64,
                u64::from(id),
                value.to_bits(),
                0,
            )
        };
    }

    /// A component of an object by its type: six candidate slots at
    /// +0x18 + type * 6, 0x1E meaning none; the slot's pointer is at
    /// +0xA0 + slot * 8. Reads only.
    fn component(obj: usize, type_: usize) -> Option<usize> {
        for k in 0..6usize {
            let mut b = [0u8; 1];
            if !mem::read(obj + 0x18 + type_ * 6 + k, &mut b) {
                return None;
            }
            if b[0] != 0x1E {
                return mem::read_u64(obj + 0xA0 + usize::from(b[0]) * 8).map(|v| v as usize);
            }
        }
        None
    }

    /// The parameter store of a ped object, through the ECS entity
    /// chain. Reads only, except the one verified entity lookup.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    pub unsafe fn store_of(&self, ped: usize) -> Option<usize> {
        let ecs = mem::read_u32(ped + ECS_OFF)?;
        if ecs == 0 {
            return None;
        }
        // SAFETY: forwarded from this function's contract.
        let entity = unsafe { self.entity(ecs) };
        if entity == 0 {
            return None;
        }
        let byte = |rva: usize| -> Option<usize> {
            let mut b = [0u8; 1];
            mem::read(self.base + rva, &mut b).then(|| usize::from(b[0]))
        };
        let t3 = byte(TYPE3_RVA)?;
        let t1 = byte(TYPE1_RVA)?;
        let t2 = byte(TYPE2_RVA)?;
        let x = Self::component(entity, t3)?;
        let obj = mem::read_u64(x + 8)? as usize;
        if obj == 0 {
            return None;
        }
        let a = Self::component(obj, t1)?;
        let container = mem::read_u64(a + 0x18)? as usize;
        if container == 0 {
            return None;
        }
        let mut index = [0u8; 1];
        if !mem::read(container + 0xC0 + t2, &mut index) || index[0] == 0xFF {
            return None;
        }
        mem::read_u64(container + 0x10 + usize::from(index[0]) * 8).map(|v| v as usize)
    }

    /// The body control entries of a store: the list of 12-byte entries
    /// at +0x20, the count at +0x50, the float values indexed by slot in
    /// the frame at +0x68. Reads only.
    pub fn dofs_of(store: usize) -> Vec<Dof> {
        let mut out = Vec::new();
        let Some(list) = mem::read_u64(store + 0x20) else {
            return out;
        };
        let Some(count) = mem::read_u32(store + 0x50) else {
            return out;
        };
        if count == 0 || count > 50_000 {
            return out;
        }
        let frame = mem::read_u64(store + 0x68).unwrap_or(0) as usize;
        for k in 0..count as usize {
            let entry = list as usize + k * 12;
            let mut raw_slot = [0u8; 2];
            let (Some(id), Some(type_), true) = (
                mem::read_u32(entry),
                mem::read_u32(entry + 4),
                mem::read(entry + 0xA, &mut raw_slot),
            ) else {
                break;
            };
            let slot = u16::from_le_bytes(raw_slot);
            if type_ != BODY_DOF {
                continue;
            }
            let mut dof = Dof {
                id,
                value: 0.0,
                has: false,
            };
            if frame != 0 {
                let mut b = [0u8; 4];
                if mem::read(frame + usize::from(slot) * 4, &mut b) {
                    let value = f32::from_le_bytes(b);
                    if value.is_finite() {
                        dof.value = value;
                        dof.has = true;
                    }
                }
            }
            out.push(dof);
        }
        out
    }
}
