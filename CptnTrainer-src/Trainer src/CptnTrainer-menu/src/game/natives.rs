// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Finds the title's natives by hash by scanning the handler table of its image.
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

use super::mem;
use super::pattern::SCN_MEM_EXECUTE;
use super::pe::Image;

/// `cmp dword [rcx + 10h], 0`: a handler's check of its argument count.
const COUNT_CHECK: [u8; 4] = [0x83, 0x79, 0x10, 0x00];

/// How far into its function a handler's count check may lie.
pub const MOST_BEFORE: u32 = 0x20;

/// The natives a scan found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Natives {
    /// (hash, offset of the handler in the image), sorted by hash.
    list: Vec<(u64, u32)>,
    /// Hashes found at more than one handler (left out).
    pub repeated: usize,
    /// Handler shapes no function of the unwind table holds near enough (left out).
    pub unplaced: usize,
}

impl Natives {
    /// The handler of the native with `hash`, as an offset in the image.
    pub fn find(&self, hash: u64) -> Option<u32> {
        self.list
            .binary_search_by_key(&hash, |e| e.0)
            .ok()
            .map(|i| self.list[i].1)
    }

    /// How many natives were found.
    pub fn len(&self) -> usize {
        self.list.len()
    }
}

/// The hash an error block at the start of `block` stores: `mov rax, [r]`
/// (r not rsp or rbp, no displacement), `mov r2, imm64`, `mov [rax], r2`.
fn error_hash(block: &[u8]) -> Option<u64> {
    let b = block.get(..16)?;
    let load = b[..2] == [0x48, 0x8B] && b[2] & 0xF8 == 0 && !matches!(b[2], 4 | 5);
    let movabs = b[3] == 0x48 && (0xB8..=0xBF).contains(&b[4]);
    let store = b[13..15] == [0x48, 0x89] && b[15] & 0xC7 == 0 && b[15] >> 3 == b[4] - 0xB8;
    (load && movabs && store).then(|| u64::from_le_bytes(b[5..13].try_into().unwrap()))
}

/// Where the `js` in the ten bytes after a count check at `at` (an offset
/// in `code`) jumps to, if one is there.
fn error_target(code: &[u8], at: usize) -> Option<usize> {
    let tail = code.get(at + 4..at + 14)?;
    for k in 0..tail.len() {
        if tail[k] == 0x78 {
            let rel = *tail.get(k + 1)? as i8;
            return (at + 4 + k + 2).checked_add_signed(rel as isize);
        }
        if tail[k] == 0x0F && tail.get(k + 1) == Some(&0x88) {
            let rel = i32::from_le_bytes(tail.get(k + 2..k + 6)?.try_into().ok()?);
            return (at + 4 + k + 6).checked_add_signed(rel as isize);
        }
    }
    None
}

/// The functions of an unwind table (`.pdata`: begin, end and unwind data,
/// 12 bytes each) as (begin, end) RVAs, sorted by begin; entries that are
/// not functions left out.
pub fn functions_of(pdata: &[u8]) -> Vec<(u32, u32)> {
    let mut functions: Vec<(u32, u32)> = pdata
        .chunks_exact(12)
        .map(|e| {
            (
                u32::from_le_bytes(e[..4].try_into().unwrap()),
                u32::from_le_bytes(e[4..8].try_into().unwrap()),
            )
        })
        .filter(|&(begin, end)| begin < end)
        .collect();
    functions.sort_unstable();
    functions
}

/// The start of the function of `functions` that holds `rva`.
fn function_start(functions: &[(u32, u32)], rva: u32) -> Option<u32> {
    let i = functions.partition_point(|f| f.0 <= rva).checked_sub(1)?;
    let (begin, end) = functions[i];
    (rva < end).then_some(begin)
}

/// The natives of an image whose executable sections are `code` (offset in
/// the image, bytes) and whose unwind table gives `functions`
/// ([`functions_of`]).
pub fn scan(code: &[(usize, &[u8])], functions: &[(u32, u32)]) -> Natives {
    let mut found: Vec<(u64, u32)> = Vec::new();
    let mut unplaced = 0;
    for &(start, bytes) in code {
        let mut from = 0;
        while let Some(k) = bytes
            .get(from..)
            .and_then(|rest| rest.windows(4).position(|w| w == COUNT_CHECK))
        {
            let at = from + k;
            from = at + 1;
            let Some(hash) = error_target(bytes, at)
                .and_then(|t| bytes.get(t..))
                .and_then(error_hash)
            else {
                continue;
            };
            let Ok(rva) = u32::try_from(start + at) else {
                continue;
            };
            match function_start(functions, rva).filter(|&begin| rva - begin <= MOST_BEFORE) {
                Some(begin) => found.push((hash, begin)),
                None => unplaced += 1,
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    let mut natives = Natives {
        unplaced,
        ..Natives::default()
    };
    for group in found.chunk_by(|a, b| a.0 == b.0) {
        match group {
            [one] => natives.list.push(*one),
            _ => natives.repeated += 1,
        }
    }
    natives
}

/// The natives of the image mapped at `base`, from its code and its
/// `.pdata` section. Reads the image and changes nothing.
///
/// # Safety
/// `base` is the mapped image `info` describes, and nothing writes its
/// code meanwhile.
pub unsafe fn find(base: usize, info: &Image) -> Natives {
    let fits = |s: &&super::pe::Section| {
        u64::from(s.rva) + u64::from(s.virtual_size) <= u64::from(info.size_of_image)
    };
    // SAFETY: sections of the mapped image, readable, which nothing writes now.
    let bytes = |s: &super::pe::Section| unsafe {
        std::slice::from_raw_parts(
            (base + s.rva as usize) as *const u8,
            s.virtual_size as usize,
        )
    };
    let code: Vec<(usize, &[u8])> = info
        .sections
        .iter()
        .filter(|s| s.characteristics & SCN_MEM_EXECUTE != 0)
        .filter(fits)
        .map(|s| (s.rva as usize, bytes(s)))
        .collect();
    let pdata = info
        .sections
        .iter()
        .filter(fits)
        .find(|s| s.name == ".pdata")
        .and_then(|s| mem::read_vec(base + s.rva as usize, s.virtual_size as usize));
    scan(
        &code,
        &pdata.as_deref().map(functions_of).unwrap_or_default(),
    )
}
