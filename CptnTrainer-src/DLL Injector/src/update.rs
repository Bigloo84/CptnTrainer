// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The Update button: asks GitHub for the latest release, downloads the
//! injector (and the loose DLL when one sits beside it), checks each
//! file's SHA-256 against the digest GitHub publishes, then swaps itself.
//!
//! A release must carry `CptnTrainer-Injector.exe` as an asset and a tag
//! holding the version (`v3.5.0`, `Release-v3.5.0`). Without the asset or
//! its digest nothing is installed: the releases page is offered instead.

use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

const API: &str = "https://api.github.com/repos/CptnMathh/CptnTrainer/releases/latest";
pub const PAGE: &str = "https://github.com/CptnMathh/CptnTrainer/releases/latest";
const INJECTOR: &str = "CptnTrainer-Injector.exe";
const DLL: &str = "CptnTrainer.dll";
/// No release file comes near this; a longer answer is refused.
const SIZE_MAX: usize = 300 * 1024 * 1024;

#[derive(Clone)]
pub struct Asset {
    url: String,
    /// Lower-case hex SHA-256.
    digest: String,
}

pub struct Release {
    pub tag: String,
    injector: Option<Asset>,
    dll: Option<Asset>,
}

pub enum Found {
    UpToDate,
    /// Newer, and installable from here.
    Ready(Release),
    /// Newer, but without a verifiable injector: the page only.
    Manual(String),
}

/// The numbers of a tag or version, `Release-v3.4.3` -> [3, 4, 3].
fn version(text: &str) -> [u32; 3] {
    let start = text.find(|c: char| c.is_ascii_digit()).unwrap_or(text.len());
    let mut out = [0; 3];
    for (slot, part) in out.iter_mut().zip(text[start..].split('.')) {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        *slot = digits.parse().unwrap_or(0);
    }
    out
}

fn parse(json: &[u8]) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or("no release found")?.to_owned();
    let asset = |name: &str| {
        let a = v["assets"].as_array()?.iter().find(|a| a["name"].as_str() == Some(name))?;
        let url = a["browser_download_url"].as_str()?;
        let digest = a["digest"].as_str()?.strip_prefix("sha256:")?;
        (url.starts_with("https://github.com/") && digest.len() == 64).then(|| Asset {
            url: url.to_owned(),
            digest: digest.to_ascii_lowercase(),
        })
    };
    Ok(Release { injector: asset(INJECTOR), dll: asset(DLL), tag })
}

pub fn check() -> Result<Found, String> {
    let release = parse(&get(API)?)?;
    Ok(if version(&release.tag) <= version(env!("CARGO_PKG_VERSION")) {
        Found::UpToDate
    } else if release.injector.is_some() {
        Found::Ready(release)
    } else {
        Found::Manual(release.tag)
    })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Handle(*mut core::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a WinHTTP handle of ours, closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn handle(raw: *mut core::ffi::c_void, what: &str) -> Result<Handle, String> {
    if raw.is_null() {
        Err(format!("{what}: {}", std::io::Error::last_os_error()))
    } else {
        Ok(Handle(raw))
    }
}

/// An HTTPS GET; redirects are followed by WinHTTP, certificates checked.
fn get(url: &str) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("only https is accepted")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let fail = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
    // SAFETY: every string is NUL-ended and outlives its call; every
    // buffer is passed with its true length.
    unsafe {
        let session = handle(
            WinHttpOpen(
                wide("CptnTrainer-Injector").as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ),
            "open",
        )?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 30_000, 30_000);
        let connection = handle(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0), "connect")?;
        let request = handle(
            WinHttpOpenRequest(
                connection.0,
                wide("GET").as_ptr(),
                wide(&format!("/{path}")).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ),
            "request",
        )?;
        if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0 {
            return Err(fail("send"));
        }
        if WinHttpReceiveResponse(request.0, null_mut()) == 0 {
            return Err(fail("receive"));
        }
        let mut status = 0u32;
        let mut size = 4u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        ) == 0
            || status != 200
        {
            return Err(format!("GitHub answered {status}"));
        }
        let mut out = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut got = 0u32;
            if WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut got) == 0
            {
                return Err(fail("read"));
            }
            if got == 0 {
                return Ok(out);
            }
            out.extend_from_slice(&chunk[..got as usize]);
            if out.len() > SIZE_MAX {
                return Err("the file is too large".into());
            }
        }
    }
}

fn sha256(bytes: &[u8]) -> Option<String> {
    let mut out = [0u8; 32];
    // SAFETY: the input and output lengths are the buffers' own.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            bytes.as_ptr(),
            u32::try_from(bytes.len()).ok()?,
            out.as_mut_ptr(),
            32,
        )
    };
    (status == 0).then(|| out.iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads an asset and keeps it only when it is the published file.
fn fetch(asset: &Asset) -> Result<Vec<u8>, String> {
    let bytes = get(&asset.url)?;
    if !bytes.starts_with(b"MZ") || sha256(&bytes).as_deref() != Some(&asset.digest) {
        return Err("the download does not match the published SHA-256".into());
    }
    Ok(bytes)
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Puts `bytes` at `path`; what was there stays as `path.old`.
fn swap(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = beside(path, ".new");
    let old = beside(path, ".old");
    std::fs::write(&new, bytes)?;
    let _ = std::fs::remove_file(&old);
    // A running exe cannot be overwritten, but it can be renamed.
    std::fs::rename(path, &old)?;
    if let Err(e) = std::fs::rename(&new, path) {
        let _ = std::fs::rename(&old, path);
        return Err(e);
    }
    Ok(())
}

/// Installs the release over this exe and returns its path to start.
/// Everything is downloaded and verified before the first file changes.
pub fn install(release: &Release) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let injector = fetch(release.injector.as_ref().ok_or("no injector in the release")?)?;
    // A DLL beside the exe wins over the embedded one: left stale, the
    // update would change nothing.
    let loose = exe.with_file_name(DLL);
    let dll = match &release.dll {
        Some(asset) if loose.is_file() => Some(fetch(asset)?),
        _ => None,
    };
    if loose.is_file() {
        match dll {
            Some(bytes) => swap(&loose, &bytes),
            None => {
                let old = beside(&loose, ".old");
                let _ = std::fs::remove_file(&old);
                std::fs::rename(&loose, old)
            }
        }
        .map_err(|e| format!("{DLL}: {e}"))?;
    }
    swap(&exe, &injector).map_err(|e| format!("{INJECTOR}: {e}"))?;
    Ok(exe)
}

/// Removes the previous version's files, at startup.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(beside(&exe, ".old"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_compare_as_numbers() {
        assert_eq!(version("Release-v3.4.3"), [3, 4, 3]);
        assert!(version("v3.10.0") > version("3.9.9"));
    }

    #[test]
    fn an_asset_without_a_digest_is_not_installable() {
        let r = parse(br#"{"tag_name":"v9.0.0","assets":[{"name":"CptnTrainer-Injector.exe",
            "browser_download_url":"https://github.com/x/y.exe"}]}"#)
        .unwrap();
        assert!(r.injector.is_none());
    }
}
