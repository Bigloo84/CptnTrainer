// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Hardware facts for the details panel: CPU, GPU, memory, GPU load and video memory in use.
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

/// What the machine is, gathered once.
#[derive(Clone, Default)]
pub struct Components {
    /// The processor's marketing name ("AMD Ryzen 7 7800X3D").
    pub cpu_name: String,
    /// Logical processors.
    pub cpu_cores: u32,
    /// The first real display adapter's name.
    pub gpu_name: String,
    /// Its dedicated video memory, GB.
    pub gpu_vram_gb: f32,
    /// Installed RAM, GB.
    pub ram_gb: f32,
    /// "DDR4" / "DDR5" / "", of the fastest stick.
    pub ram_kind: String,
    /// The fastest stick's speed, MT/s (0: not reported).
    pub ram_mts: u32,
    /// RAM in use of installed, GB (used, total).
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
}

/// The components, once per run.
pub fn components() -> &'static Components {
    static ONCE: std::sync::OnceLock<Components> = std::sync::OnceLock::new();
    ONCE.get_or_init(gather)
}

#[cfg(windows)]
fn gather() -> Components {
    let mut c = Components::default();
    cpu(&mut c);
    gpu(&mut c);
    memory(&mut c);
    c
}

#[cfg(not(windows))]
fn gather() -> Components {
    Components::default()
}

/// The processor's name from the registry and its logical count.
#[cfg(windows)]
fn cpu(c: &mut Components) {
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemInfo;
    let mut info: windows_sys::Win32::System::SystemInformation::SYSTEM_INFO =
        unsafe { std::mem::zeroed() };
    // SAFETY: a valid out struct.
    unsafe { GetSystemInfo(&mut info) };
    c.cpu_cores = info.dwNumberOfProcessors;
    let path: Vec<u16> = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let name: Vec<u16> = "ProcessorNameString"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: plain registry queries; buffers sized before the call.
    unsafe {
        let mut key = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut key) == 0 {
            let mut buf = [0u16; 128];
            let mut len = (buf.len() * 2) as u32;
            if RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            ) == 0
            {
                let n = (len as usize / 2).min(buf.len());
                c.cpu_name = String::from_utf16_lossy(&buf[..n])
                    .trim_matches('\0')
                    .trim()
                    .to_owned();
            }
            RegCloseKey(key);
        }
    }
}

#[cfg(not(windows))]
fn cpu(_c: &mut Components) {}

/// The display adapter's name from the registry's display class keys
/// (`DriverDesc` of the first subkey that is not Microsoft's basic
/// driver). Its VRAM is the producer's (`video_memory`), not read here.
#[cfg(windows)]
fn gpu(c: &mut Components) {
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
    };
    let class: Vec<u16> =
        "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
    let value: Vec<u16> = "DriverDesc"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: plain registry queries.
    unsafe {
        let mut root = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, class.as_ptr(), 0, KEY_READ, &mut root) != 0 {
            return;
        }
        for i in 0..16u32 {
            let mut sub = [0u16; 16];
            let mut len = sub.len() as u32;
            if RegEnumKeyExW(
                root,
                i,
                sub.as_mut_ptr(),
                &mut len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) != 0
            {
                break;
            }
            let sub: Vec<u16> = sub[..len as usize]
                .iter()
                .copied()
                .chain(std::iter::once(0))
                .collect();
            let mut key = std::ptr::null_mut();
            if RegOpenKeyExW(root, sub.as_ptr(), 0, KEY_READ, &mut key) != 0 {
                continue;
            }
            let mut buf = [0u16; 128];
            let mut vlen = (buf.len() * 2) as u32;
            if RegQueryValueExW(
                key,
                value.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut vlen,
            ) == 0
            {
                let n = (vlen as usize / 2).min(buf.len());
                let desc = String::from_utf16_lossy(&buf[..n])
                    .trim_matches('\0')
                    .trim()
                    .to_owned();
                // Dedicated VRAM, when the driver reports it: the value
                // `HardwareInformation.qwMemorySize` (REG_QWORD) sits on
                // the adapter key itself, not in a subkey.
                let mut vram_gb = 0.0f32;
                let qw_name: Vec<u16> = "HardwareInformation.qwMemorySize"
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let mut q = 0u64;
                let mut qlen = 8u32;
                if RegQueryValueExW(
                    key,
                    qw_name.as_ptr(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    (&mut q as *mut u64).cast(),
                    &mut qlen,
                ) == 0
                    && qlen >= 8
                {
                    vram_gb = q as f32 / 1073741824.0;
                }
                RegCloseKey(key);
                if !desc.is_empty()
                    && !desc.to_ascii_lowercase().contains("microsoft")
                    && !desc.to_ascii_lowercase().contains("basic display")
                {
                    c.gpu_name = desc;
                    c.gpu_vram_gb = vram_gb;
                    break;
                }
                continue;
            }
            RegCloseKey(key);
        }
        RegCloseKey(root);
    }
}

#[cfg(not(windows))]
fn gpu(_c: &mut Components) {}

/// Installed and in-use RAM.
#[cfg(windows)]
fn memory(c: &mut Components) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a valid struct of its declared size.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 || m.ullTotalPhys == 0 {
        return;
    }
    let gb = |b: u64| b as f32 / (1u64 << 30) as f32;
    c.ram_total_gb = gb(m.ullTotalPhys);
    c.ram_used_gb = gb(m.ullTotalPhys - m.ullAvailPhys);
    c.ram_gb = c.ram_total_gb;
    smbios_memory(c);
}

#[cfg(not(windows))]
fn memory(_c: &mut Components) {}

/// The memory sticks' kind and speed from the SMBIOS table
/// (`GetSystemFirmwareTable` 'RSMB'): type 17 structures carry the device
/// type and the configured speed. The fastest stick's figures win.
#[cfg(windows)]
fn smbios_memory(c: &mut Components) {
    use windows_sys::Win32::System::SystemInformation::GetSystemFirmwareTable;
    // Provider 'RSMB' = 0x52534D42.
    // SAFETY: size query then a sized buffer.
    let size = unsafe { GetSystemFirmwareTable(0x5253_4D42, 0, std::ptr::null_mut(), 0) };
    if size == 0 {
        return;
    }
    let mut buf = vec![0u8; size as usize];
    if unsafe { GetSystemFirmwareTable(0x5253_4D42, 0, buf.as_mut_ptr().cast(), size) } == 0 {
        return;
    }
    // RawSMBIOSData: 8 bytes of header, then the structure stream.
    let Some(data) = buf.get(8..) else { return };
    let mut at = 0usize;
    let mut best_speed = 0u32;
    let mut best_kind = String::new();
    while at + 4 <= data.len() {
        let kind_of = data[at];
        let length = data[at + 1] as usize;
        if length < 4 || at + length > data.len() {
            break;
        }
        if kind_of == 17 && length >= 0x16 {
            // Memory Device: type at +0x12, max speed (MT/s) at +0x15,
            // configured speed at +0x20 (EXPO/XMP: what it really runs
            // at — the +0x15 field stays at the JEDEC figure).
            let device_type = data[at + 0x12];
            let speed = u16::from_le_bytes([data[at + 0x15], data[at + 0x16]]) as u32;
            let configured = if length >= 0x22 {
                u16::from_le_bytes([data[at + 0x20], data[at + 0x21]]) as u32
            } else {
                0
            };
            let speed = if (100..=65500).contains(&configured) {
                configured
            } else {
                speed
            };
            if speed > best_speed {
                best_speed = speed;
                best_kind = match device_type {
                    0x1A => "DDR4".into(),
                    0x22 => "DDR5".into(),
                    0x18 => "DDR3".into(),
                    0x0B => "DDR2".into(),
                    0x08 => "DDR".into(),
                    _ => String::new(),
                };
            }
        }
        // Strings follow the formatted section, ended by an empty string;
        // the next structure starts after them (double NUL).
        let mut p = at + length;
        loop {
            if p >= data.len() {
                break;
            }
            if data[p] == 0 {
                if p + 1 < data.len() && data[p + 1] == 0 {
                    p += 2;
                    break;
                }
                p += 1;
            } else {
                while p < data.len() && data[p] != 0 {
                    p += 1;
                }
            }
        }
        at = p;
    }
    if best_speed != 0 {
        c.ram_mts = best_speed;
        c.ram_kind = best_kind;
    }
}

/// The GPU's 3D engine utilization, percent: the PDH counter
/// `\GPU Engine(*)\Utilization Percentage` summed over the `engtype_3D`
/// instances. A rate needs two collects, so the query stays open — the
/// first call primes it and answers nothing.
#[cfg(windows)]
pub fn gpu3d_percent() -> Option<f32> {
    use std::sync::Mutex;
    use windows_sys::Win32::System::Performance::*;
    // The handles as usize: raw pointers are not Sync for a static.
    struct Query {
        query: usize,
        counter: usize,
        primed: bool,
    }
    static PDH: Mutex<Option<Query>> = Mutex::new(None);
    let mut slot = PDH.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: plain PDH calls; the items' names are read before the next
    // collect, while they are still valid.
    unsafe {
        if slot.is_none() {
            let mut q: PDH_HQUERY = std::ptr::null_mut();
            if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
                return None;
            }
            let path: Vec<u16> = "\\GPU Engine(*)\\Utilization Percentage"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut c: PDH_HCOUNTER = std::ptr::null_mut();
            if PdhAddEnglishCounterW(q, path.as_ptr(), 0, &mut c) != 0 {
                PdhCloseQuery(q);
                return None;
            }
            *slot = Some(Query {
                query: q as usize,
                counter: c as usize,
                primed: false,
            });
        }
        let q = slot.as_mut()?;
        let (query, counter) = (q.query as PDH_HQUERY, q.counter as PDH_HCOUNTER);
        if PdhCollectQueryData(query) != 0 {
            return None;
        }
        if !q.primed {
            q.primed = true;
            return None;
        }
        let mut size = 0u32;
        let mut count = 0u32;
        // The first call only reports the buffer's size in bytes and
        // the item count — the buffer is sized by the bytes, not by
        // `count` items (the stride can pad past it: a short buffer
        // here wrote past its end).
        let _ = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut size,
            &mut count,
            std::ptr::null_mut(),
        );
        if count == 0 || size == 0 {
            return None;
        }
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, items) != 0
        {
            return None;
        }
        let mut total = 0.0f64;
        for i in 0..count as usize {
            // `items` holds `count` entries in the `size`-byte buffer
            // PDH just filled.
            let item = &*items.add(i);
            // Instance names read "..._eng_0_engtype_3D".
            let mut name = String::new();
            let mut p = item.szName;
            while !p.is_null() && *p != 0 {
                name.push(char::from_u32(u32::from(*p)).unwrap_or('?'));
                p = p.add(1);
            }
            if name.contains("engtype_3D") {
                total += item.FmtValue.Anonymous.doubleValue;
            }
        }
        (total.is_finite() && total >= 0.0).then_some((total.min(100.0)) as f32)
    }
}

#[cfg(not(windows))]
pub fn gpu3d_percent() -> Option<f32> {
    None
}

/// The GPU's dedicated memory in use, GB — the PDH counter
/// `\GPU Adapter Memory(*)\Dedicated Usage` summed over the adapters.
/// Same kept-open query as [`gpu3d_percent`]: the first call primes it.
#[cfg(windows)]
pub fn gpu_vram_used_gb() -> Option<f32> {
    use std::sync::Mutex;
    use windows_sys::Win32::System::Performance::*;
    struct Query {
        query: usize,
        counter: usize,
        primed: bool,
    }
    static PDH: Mutex<Option<Query>> = Mutex::new(None);
    let mut slot = PDH.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: as [`gpu3d_percent`]; the buffer is `size` bytes.
    unsafe {
        if slot.is_none() {
            let mut q: PDH_HQUERY = std::ptr::null_mut();
            if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
                return None;
            }
            let path: Vec<u16> = "\\GPU Adapter Memory(*)\\Dedicated Usage"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut c: PDH_HCOUNTER = std::ptr::null_mut();
            if PdhAddEnglishCounterW(q, path.as_ptr(), 0, &mut c) != 0 {
                PdhCloseQuery(q);
                return None;
            }
            *slot = Some(Query {
                query: q as usize,
                counter: c as usize,
                primed: false,
            });
        }
        let q = slot.as_mut()?;
        let (query, counter) = (q.query as PDH_HQUERY, q.counter as PDH_HCOUNTER);
        if PdhCollectQueryData(query) != 0 {
            return None;
        }
        if !q.primed {
            q.primed = true;
            return None;
        }
        let mut size = 0u32;
        let mut count = 0u32;
        let _ = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut size,
            &mut count,
            std::ptr::null_mut(),
        );
        if count == 0 || size == 0 {
            return None;
        }
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, items) != 0
        {
            return None;
        }
        let mut total = 0.0f64;
        for i in 0..count as usize {
            let item = &*items.add(i);
            total += item.FmtValue.Anonymous.doubleValue;
        }
        (total.is_finite() && total >= 0.0).then_some((total / 1073741824.0) as f32)
    }
}

#[cfg(not(windows))]
pub fn gpu_vram_used_gb() -> Option<f32> {
    None
}
