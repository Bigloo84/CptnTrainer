// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Reads of the process's own memory that cannot fault.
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

use windows_sys::Win32::Foundation::HANDLE;

unsafe extern "system" {
    fn GetCurrentProcess() -> HANDLE;
    fn ReadProcessMemory(
        process: HANDLE,
        address: usize,
        buffer: *mut u8,
        size: usize,
        read: *mut usize,
    ) -> i32;
    fn WriteProcessMemory(
        process: HANDLE,
        address: usize,
        buffer: *const u8,
        size: usize,
        written: *mut usize,
    ) -> i32;
}

/// Fills `out` from `address`; false when any part is not readable.
pub fn read(address: usize, out: &mut [u8]) -> bool {
    let mut got = 0usize;
    // SAFETY: a read of the own process into a buffer of `out.len()` bytes.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            address,
            out.as_mut_ptr(),
            out.len(),
            &mut got,
        )
    };
    ok != 0 && got == out.len()
}

/// `len` bytes at `address`.
pub fn read_vec(address: usize, len: usize) -> Option<Vec<u8>> {
    let mut data = vec![0u8; len];
    read(address, &mut data).then_some(data)
}

/// The `u64` at `address`.
pub fn read_u64(address: usize) -> Option<u64> {
    let mut b = [0u8; 8];
    read(address, &mut b).then(|| u64::from_le_bytes(b))
}

/// The `u32` at `address`.
pub fn read_u32(address: usize) -> Option<u32> {
    let mut b = [0u8; 4];
    read(address, &mut b).then(|| u32::from_le_bytes(b))
}

/// Whether `p` can be a pointer to one of the title's heap objects:
/// inside the user-mode half of the address space, above the null
/// page's guard region, aligned as every game structure is. A filter,
/// never a proof — the reads behind it stay checked — but it turns
/// away what the loose `> 0x10000` waved through: small integers,
/// counters and flags mistaken for addresses.
pub fn plausible_ptr(p: usize) -> bool {
    p >= 0x1_0000 && p < 0x0000_8000_0000_0000 && p % 4 == 0
}

/// Writes `data` at `address`; false when any part is not writable.
pub fn write(address: usize, data: &[u8]) -> bool {
    let mut put = 0usize;
    // SAFETY: a write into the own process from a buffer of `data.len()` bytes.
    let ok = unsafe {
        WriteProcessMemory(
            GetCurrentProcess(),
            address,
            data.as_ptr(),
            data.len(),
            &mut put,
        )
    };
    ok != 0 && put == data.len()
}
