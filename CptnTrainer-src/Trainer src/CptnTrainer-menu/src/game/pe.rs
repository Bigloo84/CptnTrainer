// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! A minimal PE32+ reader: the image's sections and size.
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

/// One section of the image.
#[derive(Clone, Debug)]
pub struct Section {
    pub name: String,
    pub rva: u32,
    pub virtual_size: u32,
    pub characteristics: u32,
}

/// What was read of the image's headers.
#[derive(Clone, Debug)]
pub struct Image {
    pub size_of_image: u32,
    pub sections: Vec<Section>,
}

fn u16_at(base: usize, at: usize) -> Option<u16> {
    let b = mem::read_vec(base + at, 2)?;
    Some(u16::from_le_bytes(b.try_into().unwrap()))
}

fn u32_at(base: usize, at: usize) -> Option<u32> {
    let b = mem::read_vec(base + at, 4)?;
    Some(u32::from_le_bytes(b.try_into().unwrap()))
}

/// The image mapped at `base`, or `None` when what is there is not a PE32+
/// image.
pub fn parse(base: usize) -> Option<Image> {
    let dos = mem::read_vec(base, 0x40)?;
    if dos[..2] != *b"MZ" {
        return None;
    }
    let pe = u32::from_le_bytes(dos[0x3c..0x40].try_into().unwrap()) as usize;
    let sig = mem::read_vec(base + pe, 4)?;
    if sig != *b"PE\0\0" {
        return None;
    }
    let coff = pe + 4;
    let machine = u16_at(base, coff)?;
    let sections_count = u16_at(base, coff + 2)? as usize;
    let optional_size = u16_at(base, coff + 16)? as usize;
    let optional = coff + 20;
    // PE32+ only: the magic 0x20b and 64-bit fields.
    if u16_at(base, optional)? != 0x20b {
        return None;
    }
    let _ = machine;
    let size_of_image = u32_at(base, optional + 56)?;
    let first = optional + optional_size;
    let mut sections = Vec::with_capacity(sections_count.min(96));
    for i in 0..sections_count.min(96) {
        let at = first + i * 40;
        let head = mem::read_vec(base + at, 40)?;
        let name_bytes = &head[..8];
        let end = name_bytes.iter().position(|&b| b == 0).unwrap_or(8);
        let name = String::from_utf8_lossy(&name_bytes[..end]).into_owned();
        sections.push(Section {
            name,
            virtual_size: u32::from_le_bytes(head[8..12].try_into().unwrap()),
            rva: u32::from_le_bytes(head[12..16].try_into().unwrap()),
            characteristics: u32::from_le_bytes(head[36..40].try_into().unwrap()),
        });
    }
    Some(Image {
        size_of_image,
        sections,
    })
}
