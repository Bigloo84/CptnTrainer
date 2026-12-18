// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! A named shared-memory wire over which the trainer publishes live values to an outside reader;
//! it is only written while a reader asks for it.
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

use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};

/// The mapping's name inside it: the process's own id, so two runs never
/// share one.
#[cfg(windows)]
fn mapping_name() -> Vec<u16> {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    // SAFETY: plain query.
    let pid = unsafe { GetCurrentProcessId() };
    format!("Local\\CptnTrainerProbe-{pid}")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

/// Bytes mapped: the wire and room to grow without a new name.
#[cfg(windows)]
const MAPPED: usize = 1024;

/// What the producer writes and the consumer reads. Plain integers and
/// fixed strings only — the two sides are different modules of the same
/// process, so the layout must be exact (`repr(C)`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Wire {
    /// Seqlock: odd while the producer writes, even once done. A reader
    /// copies only between two equal even reads.
    pub seq: u32,
    /// The consumer's word: nonzero while a panel wants the slow fields.
    pub wanted: u32,
    /// "Xbox Series X" / "Xbox Series S", NUL-padded.
    pub console: [u8; 16],
    /// The upscaler's state ("DLSS quality", "FidelityFX", ""), NUL-padded.
    pub upscaler: [u8; 40],
    /// Frame generation's ("DLSS FG", "FSR 3 FG", "off", ""), NUL-padded.
    pub framegen: [u8; 24],
    /// Ray tracing: 0 not known, 1 off, 2 on.
    pub rt: u8,
    pub _pad: [u8; 3],
    /// The scene's render size and the output's, pixels; [0, 0] unseen.
    pub scene: [u32; 2],
    pub output: [u32; 2],
    /// Per-frame rates, ms (or draws a frame); negative: not known yet.
    pub gpu_busy_ms: f32,
    pub gpu_wait_ms: f32,
    pub submit_ms: f32,
    pub draws: f32,
    pub dropped: f32,
    /// VRAM used of the budget, GB; negative: not known.
    pub vram_used_gb: f32,
    pub vram_budget_gb: f32,
    /// Room for what comes next without moving the layout.
    pub spare: [u8; 400],
}

impl Wire {
    /// An empty wire: nothing known, nothing wanted.
    pub const EMPTY: Wire = Wire {
        seq: 0,
        wanted: 0,
        console: [0; 16],
        upscaler: [0; 40],
        framegen: [0; 24],
        rt: 0,
        _pad: [0; 3],
        scene: [0; 2],
        output: [0; 2],
        gpu_busy_ms: -1.0,
        gpu_wait_ms: -1.0,
        submit_ms: -1.0,
        draws: -1.0,
        dropped: -1.0,
        vram_used_gb: -1.0,
        vram_budget_gb: -1.0,
        spare: [0; 400],
    };

    /// A NUL-terminated field's text.
    fn text(field: &[u8]) -> Option<String> {
        let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
        let text = String::from_utf8_lossy(&field[..end]).trim().to_owned();
        (!text.is_empty()).then_some(text)
    }

    pub fn console(&self) -> Option<String> {
        Self::text(&self.console)
    }
    pub fn upscaler(&self) -> Option<String> {
        Self::text(&self.upscaler)
    }
    pub fn framegen(&self) -> Option<String> {
        Self::text(&self.framegen)
    }
    pub fn size(field: &[u32; 2]) -> Option<(u32, u32)> {
        (field[0] != 0 && field[1] != 0).then_some((field[0], field[1]))
    }
    pub fn scene(&self) -> Option<(u32, u32)> {
        Self::size(&self.scene)
    }
    pub fn output(&self) -> Option<(u32, u32)> {
        Self::size(&self.output)
    }
}

/// The mapped view both roles share (this process only).
#[cfg(windows)]
static VIEW: AtomicPtr<Wire> = AtomicPtr::new(std::ptr::null_mut());
/// The producer opened it for writing; until then the consumer retries.
#[cfg(windows)]
static PRODUCER: AtomicU32 = AtomicU32::new(0);

/// Opens the mapping for the producer (creates it) or finds it for the
/// consumer. Answers the view, `None` while the producer is not there.
#[cfg(windows)]
fn view(create: bool) -> Option<*mut Wire> {
    let at = VIEW.load(Ordering::Acquire);
    if !at.is_null() {
        return Some(at);
    }
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_ALL_ACCESS, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE,
    };
    let name = mapping_name();
    // SAFETY: a null security descriptor and a sized, named section.
    unsafe {
        let map = if create {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                std::ptr::null(),
                PAGE_READWRITE,
                0,
                MAPPED as u32,
                name.as_ptr(),
            )
        } else {
            // Read-write: the consumer raises `wanted` for the producer.
            OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, name.as_ptr())
        };
        if map.is_null() {
            return None;
        }
        // The consumer writes `wanted` too, so it maps read-write as well.
        let access = FILE_MAP_ALL_ACCESS;
        let view = MapViewOfFile(map, access, 0, 0, MAPPED);
        windows_sys::Win32::Foundation::CloseHandle(map);
        if view.Value.is_null() {
            return None;
        }
        let wire = view.Value.cast::<Wire>();
        if create {
            wire.write(Wire::EMPTY);
            PRODUCER.store(1, Ordering::Release);
        }
        VIEW.store(wire, Ordering::Release);
        Some(wire)
    }
}

#[cfg(not(windows))]
fn view(_create: bool) -> Option<*mut Wire> {
    None
}

/// Whether the panels want the producer's slow fields refreshed.
#[cfg(windows)]
pub fn wanted() -> bool {
    let Some(at) = view(false) else {
        return false;
    };
    // SAFETY: the mapped wire, read as the struct it is — volatile:
    // the other side is another process, and the compiler must never
    // cache or drop what it cannot see changing.
    unsafe { std::ptr::addr_of!((*at).wanted).read_volatile() != 0 }
}

#[cfg(not(windows))]
pub fn wanted() -> bool {
    false
}

/// The consumer's side, once per HUD tick: whether a panel is on, so the
/// producer knows to keep the slow fields fresh. Cheap once mapped; an
/// unmapped read is one failed `OpenFileMapping` a tick until the
/// renderer's first present.
pub fn want(on: bool) {
    #[cfg(windows)]
    {
        let Some(at) = view(false) else {
            return;
        };
        // SAFETY: the mapped wire's flag, volatile as `wanted`'s read.
        unsafe { std::ptr::addr_of_mut!((*at).wanted).write_volatile(u32::from(on)) };
    }
    #[cfg(not(windows))]
    let _ = on;
}

/// The newest wire, seq-checked: `None` before the producer's first
/// present (or without one at all).
pub fn snapshot() -> Option<Wire> {
    #[cfg(windows)]
    {
        let at = view(false)?;
        // SAFETY: the mapped wire; the copy is a plain struct of
        // integers. Every access volatile with fences at the seqlock's
        // edges: plain reads could be reordered, merged or torn by the
        // compiler against writes it cannot see — the other process's.
        unsafe {
            for _ in 0..4 {
                let s1 = std::ptr::addr_of!((*at).seq).read_volatile();
                if s1 & 1 == 1 {
                    std::hint::spin_loop();
                    continue;
                }
                std::sync::atomic::fence(Ordering::SeqCst);
                let copy = at.read_volatile();
                std::sync::atomic::fence(Ordering::SeqCst);
                let s2 = std::ptr::addr_of!((*at).seq).read_volatile();
                if s1 == s2 {
                    return Some(copy);
                }
            }
            None
        }
    }
    #[cfg(not(windows))]
    None
}

/// The producer's slow write under the seqlock. `fields` carries the values;
/// strings are truncated to their fields' widths.
#[cfg(windows)]
pub fn publish_slow(fields: &Slow) {
    let Some(at) = view(true) else {
        return;
    };
    let put = |field: &mut [u8], text: &str| {
        field.fill(0);
        let n = text.len().min(field.len() - 1);
        field[..n].copy_from_slice(&text.as_bytes()[..n]);
    };
    // SAFETY: the producer's own mapping; fields written between the
    // two seq stores. Volatile and fenced as the reader's side: the
    // seqlock's whole point is that neither seq store may drift across
    // the data writes it brackets.
    unsafe {
        let seq = std::ptr::addr_of_mut!((*at).seq);
        seq.write_volatile(seq.read_volatile().wrapping_add(1));
        std::sync::atomic::fence(Ordering::SeqCst);
        put(&mut (*at).console, &fields.console);
        put(&mut (*at).upscaler, &fields.upscaler);
        put(&mut (*at).framegen, &fields.framegen);
        std::ptr::addr_of_mut!((*at).rt).write_volatile(fields.rt);
        std::ptr::addr_of_mut!((*at).scene).write_volatile(fields.scene);
        std::ptr::addr_of_mut!((*at).output).write_volatile(fields.output);
        std::ptr::addr_of_mut!((*at).gpu_busy_ms).write_volatile(fields.gpu_busy_ms);
        std::ptr::addr_of_mut!((*at).gpu_wait_ms).write_volatile(fields.gpu_wait_ms);
        std::ptr::addr_of_mut!((*at).submit_ms).write_volatile(fields.submit_ms);
        std::ptr::addr_of_mut!((*at).draws).write_volatile(fields.draws);
        std::ptr::addr_of_mut!((*at).dropped).write_volatile(fields.dropped);
        std::ptr::addr_of_mut!((*at).vram_used_gb).write_volatile(fields.vram_used_gb);
        std::ptr::addr_of_mut!((*at).vram_budget_gb).write_volatile(fields.vram_budget_gb);
        std::sync::atomic::fence(Ordering::SeqCst);
        seq.write_volatile(seq.read_volatile().wrapping_add(1));
    }
}

#[cfg(not(windows))]
pub fn publish_slow(_fields: &Slow) {}

/// The slow fields' values, gathered by the producer at its own pace.
#[derive(Clone, Default)]
pub struct Slow {
    pub console: String,
    pub upscaler: String,
    pub framegen: String,
    /// 0 not known, 1 off, 2 on.
    pub rt: u8,
    pub scene: [u32; 2],
    pub output: [u32; 2],
    pub gpu_busy_ms: f32,
    pub gpu_wait_ms: f32,
    pub submit_ms: f32,
    pub draws: f32,
    pub dropped: f32,
    pub vram_used_gb: f32,
    pub vram_budget_gb: f32,
}

impl Slow {
    /// An empty slow set: nothing known.
    pub fn unknown() -> Slow {
        Slow {
            console: String::new(),
            upscaler: String::new(),
            framegen: String::new(),
            rt: 0,
            scene: [0; 2],
            output: [0; 2],
            gpu_busy_ms: -1.0,
            gpu_wait_ms: -1.0,
            submit_ms: -1.0,
            draws: -1.0,
            dropped: -1.0,
            vram_used_gb: -1.0,
            vram_budget_gb: -1.0,
        }
    }
}
