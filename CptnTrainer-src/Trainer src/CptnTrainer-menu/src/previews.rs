// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The preview pictures packed in `previews.bin`, found by id.
//!
//! ============================================================================
//! CptnTrainer
//! Created by CptnMath
//! ============================================================================
//! The spawn catalogue's thumbnails, shown next to the hovered row on the
//! New PC layout. Pictures: the SixStarMods wiki (sixstarmods.com/wiki),
//! packed at build time as one zlib stream of RGBA per picture, keyed by
//! the row's id and sorted. Only the hovered picture is ever inflated, and
//! the last one is kept: nothing runs while nothing is hovered.
//! ============================================================================

use std::sync::{Arc, Mutex, OnceLock};

use crate::model::Id;

static PACK: &[u8] = include_bytes!("previews.bin");

struct Entry {
    key: &'static str,
    w: u16,
    h: u16,
    data: &'static [u8],
}

/// One picture, inflated: `w`x`h` RGBA.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

fn index() -> &'static [Entry] {
    static INDEX: OnceLock<Vec<Entry>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut out = Vec::new();
        let b = PACK;
        if b.len() < 8 || &b[..4] != b"CPV1" {
            return out;
        }
        let count = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
        let mut at = 8;
        for _ in 0..count {
            let Some(&klen) = b.get(at) else { break };
            let k0 = at + 1;
            let k1 = k0 + klen as usize;
            let Some(head) = b.get(k1..k1 + 8) else { break };
            let (w, h) = (
                u16::from_le_bytes([head[0], head[1]]),
                u16::from_le_bytes([head[2], head[3]]),
            );
            let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            let (d0, d1) = (k1 + 8, k1 + 8 + len);
            let (Ok(key), Some(data)) = (std::str::from_utf8(&b[k0..k1]), b.get(d0..d1)) else {
                break;
            };
            out.push(Entry { key, w, h, data });
            at = d1;
        }
        out.sort_by(|a, b| a.key.cmp(b.key));
        out
    })
}

fn find(id: &str) -> Option<&'static Entry> {
    // The picture-size settings row previews a stock vehicle, so the
    // slider's answer shows the moment it moves.
    let id = if id == "menu.preview_size" {
        "spawn.model.akane"
    } else {
        id
    };
    let idx = index();
    if let Ok(i) = idx.binary_search_by(|e| e.key.cmp(id)) {
        return Some(&idx[i]);
    }
    // The Spawn NPC catalogue rows mirror the Play-as catalogue: same
    // model, same face — the pictures live under the model key.
    if let Some(hex) = id.strip_prefix("people.spawnped_") {
        let alias = format!("people.model_{hex}");
        if let Ok(i) = idx.binary_search_by(|e| e.key.cmp(alias.as_str())) {
            return Some(&idx[i]);
        }
    }
    None
}

/// Whether row `id` has a picture.
pub fn has(id: &str) -> bool {
    find(id).is_some()
}

/// Row `id`'s picture, inflated on first ask (the last one is kept).
pub fn get(id: Id) -> Option<Arc<Picture>> {
    static LAST: Mutex<Option<(&'static str, Arc<Picture>)>> = Mutex::new(None);
    let e = find(id)?;
    let mut last = LAST.lock().unwrap_or_else(|x| x.into_inner());
    if let Some((k, p)) = last.as_ref()
        && *k == e.key
    {
        return Some(p.clone());
    }
    let (w, h) = (e.w as usize, e.h as usize);
    let mut rgba = vec![0u8; w * h * 4];
    let (out, rc) = zlib_rs::decompress_slice(&mut rgba, e.data, zlib_rs::InflateConfig::default());
    if rc != zlib_rs::ReturnCode::Ok || out.len() != w * h * 4 {
        return None;
    }
    let p = Arc::new(Picture { w, h, rgba });
    *last = Some((e.key, p.clone()));
    Some(p)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_pack_reads_and_a_picture_inflates() {
        let idx = super::index();
        assert!(idx.len() > 200, "{}", idx.len());
        assert!(idx.windows(2).all(|w| w[0].key < w[1].key));
        let key = idx[0].key;
        let p = super::get(key).expect("inflates");
        assert_eq!(p.rgba.len(), p.w * p.h * 4);
        assert!(!super::has("spawn.model.nope"));
    }
}
