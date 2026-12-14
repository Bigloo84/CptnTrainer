// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The screen recorder: an AVI of what is actually on the game's window —
//! the title's own frames, the frame generation's (both are physically on
//! screen, so the plainest capture sees them), and the trainer's overlay
//! surfaces — with the output mix's sound (WASAPI loopback: the game's
//! audio, never a microphone). Video goes as MJPEG, sound as PCM; both
//! are cheap enough that recording costs about a core.

use std::io::{Seek, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use cptn_trainer_menu::knobs;

/// The frames a second the video runs at (`CPTNTRAINER_REC_FPS` else 30).
fn fps() -> u32 {
    std::env::var("CPTNTRAINER_REC_FPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|n| (5..=120).contains(n))
        .unwrap_or(30)
}

/// The widest the video gets; wider windows are scaled down to it.
const MAX_WIDTH: u32 = 1920;
/// The JPEG quality, of 100 (`CPTNTRAINER_REC_QUALITY`).
fn quality() -> u8 {
    std::env::var("CPTNTRAINER_REC_QUALITY")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|n| (30..=95).contains(n))
        .unwrap_or(70)
}
/// Frames in flight between the capture and the encoder.
const QUEUE: usize = 6;
/// The encoder stops the recording past this file size: classic AVI's
/// 32-bit sizes end at 4 GB, and the index would overflow first.
const SIZE_CAP: u64 = 3_800_000_000;

/// The switch as the menu sees it.
static REC_ON: AtomicBool = AtomicBool::new(false);
/// The service itself is going away (uninject): every thread returns.
static STOPPING: AtomicBool = AtomicBool::new(false);
/// The manager thread, joined before the DLL unloads.
static MANAGER: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);

/// The recorder's side of the run: the `misc.record` switch gets an owner
/// and the manager thread starts.
pub fn start_service() {
    knobs::RECORD.provide(
        || REC_ON.load(Ordering::Relaxed),
        |on| {
            REC_ON.store(on, Ordering::Relaxed);
            Ok(())
        },
    );
    let handle = std::thread::Builder::new()
        .name("CptnTrainer-recorder".into())
        .spawn(manager);
    match handle {
        Ok(handle) => {
            *MANAGER.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
        }
        // A thread that will not spawn is no reason to panic the host:
        // the recorder simply stays off, everything else lives.
        Err(_) => crate::overlay::log("recorder: the thread would not spawn — recording stays off"),
    }
}

/// The service stops (uninject): a running session finalizes its file
/// first, so the video is never lost half-written.
pub fn stop() {
    STOPPING.store(true, Ordering::Relaxed);
    REC_ON.store(false, Ordering::Relaxed);
    if let Some(handle) = MANAGER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = handle.join();
    }
}

/// This thread yields to everything normal-priority (the game).
#[cfg(windows)]
fn below_normal() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
    };
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

#[cfg(not(windows))]
fn below_normal() {}

/// The manager: waits for the switch, runs a session per recording.
fn manager() {
    below_normal();
    while !STOPPING.load(Ordering::Relaxed) {
        if !REC_ON.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(80));
            continue;
        }
        match session() {
            Ok(line) => crate::overlay::log(&line),
            Err(why) => crate::overlay::log(&format!("recording failed: {why}")),
        }
        REC_ON.store(false, Ordering::Relaxed);
    }
}

/// A captured video frame, tagged with its tick so the encoder can pad
/// the ticks it missed with copies of the frame before — the video then
/// keeps real time even when the encoder falls behind.
struct Frame {
    seq: u64,
    rgb: Vec<u8>,
}

/// One recording, from the switch on to the switch off.
fn session() -> Result<String, String> {
    // The sound starts first: its format decides the AVI's streams.
    let audio = audio::start();
    std::thread::sleep(Duration::from_millis(250));
    let sound = audio.as_ref().and_then(audio::Audio::format);

    // Where, how big. The game window's rectangle while there is one,
    // the primary screen otherwise (so the feature can be tested bare).
    let rect = knobs::game_rect();
    let (x, y, sw, sh) = screen_area(rect);
    let (tw, th) = target_size(sw, sh);
    let fps = fps();
    let path = knobs::screenshot_folder().join(format!("CptnTrainer-{}.avi", stamp()));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }

    let (tx, rx) = sync_channel::<Frame>(QUEUE);
    let (recycle_tx, recycle_rx) = sync_channel::<Vec<u8>>(QUEUE);
    let written = std::sync::Arc::new(AtomicU64::new(0));
    let encoder = {
        let written = written.clone();
        let path = path.clone();
        std::thread::Builder::new()
            .name("CptnTrainer-encoder".into())
            .spawn(move || {
                below_normal();
                encode_run(rx, recycle_tx, audio, path, tw, th, fps, sound, written)
            })
            .map_err(|e| e.to_string())?
    };

    // The capture: one DIB, grabbed into every tick. BitBlt reads the
    // composed desktop — the game, the generated frames and the trainer's
    // own surfaces all alike, which is exactly the point.
    let capture_result = capture_run(tx, recycle_rx, x, y, sw, sh, tw, th, fps);

    let outcome = encoder
        .join()
        .unwrap_or_else(|_| Err("encoder panicked".into()));
    capture_result?;
    let (frames, dropped, bytes) = outcome?;
    Ok(format!(
        "recording saved to {} ({} frames, {} dropped, {:.1} MB)",
        path.display(),
        frames,
        dropped,
        bytes as f64 / 1_048_576.0
    ))
}

/// The screen rectangle recorded: the game's window, else the desktop.
fn screen_area(rect: Option<(i32, i32, i32, i32)>) -> (i32, i32, u32, u32) {
    if let Some((x0, y0, x1, y1)) = rect {
        let (w, h) = ((x1 - x0).max(2) as u32, (y1 - y0).max(2) as u32);
        return (x0, y0, w, h);
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN,
        };
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        if w > 2 && h > 2 {
            return (0, 0, w as u32, h as u32);
        }
    }
    (0, 0, 1280, 720)
}

/// The video's dimensions: the source's, capped at [`MAX_WIDTH`] wide
/// and rounded down to even (some players dislike odd sizes).
fn target_size(sw: u32, sh: u32) -> (u32, u32) {
    let (mut w, mut h) = (sw, sh);
    if w > MAX_WIDTH {
        h = (h as u64 * MAX_WIDTH as u64 / w as u64) as u32;
        w = MAX_WIDTH;
    }
    (w & !1, h & !1)
}

/// The capture loop: one frame per tick while the switch is on.
fn capture_run(
    tx: SyncSender<Frame>,
    recycle: Receiver<Vec<u8>>,
    x: i32,
    y: i32,
    sw: u32,
    sh: u32,
    tw: u32,
    th: u32,
    fps: u32,
) -> Result<(), String> {
    let mut dib = crate::overlay::Dib::new(tw as i32, th as i32).ok_or("no capture bitmap")?;
    let pace = Duration::from_secs_f64(1.0 / fps as f64);
    let clock = Instant::now();
    let mut misses = 0u32;
    while REC_ON.load(Ordering::Relaxed) && !STOPPING.load(Ordering::Relaxed) {
        let tick = Instant::now();
        // The tick number comes from the wall clock, not a counter: a tick
        // the machine was too slow for simply never happens, and the
        // encoder fills its hole with the frame before — real time kept.
        let seq = (clock.elapsed().as_secs_f64() * fps as f64) as u64 + 1;
        if grab(&dib, x, y, sw, sh, tw, th) {
            let len = (tw * th * 4) as usize;
            let bgra = unsafe { std::slice::from_raw_parts(dib.bits.cast::<u8>(), len) };
            // A recycled buffer when the encoder handed one back — the
            // allocation happens once per recording, not once per frame.
            let mut rgb = recycle.try_recv().unwrap_or_default();
            rgb.clear();
            rgb.extend_from_slice(bgra);
            if tx.try_send(Frame { seq, rgb }).is_err() {
                misses += 1;
            }
        }
        let spent = tick.elapsed();
        if spent < pace {
            std::thread::sleep(pace - spent);
        }
    }
    drop(tx);
    if misses > 0 {
        crate::overlay::log(&format!(
            "recording: {misses} capture ticks missed the encoder"
        ));
    }
    let _ = &mut dib;
    Ok(())
}

/// One grab of the screen rectangle into the DIB, scaled when the target
/// is smaller (the driver does the scaling in the same call).
#[cfg(windows)]
fn grab(dib: &crate::overlay::Dib, x: i32, y: i32, sw: u32, sh: u32, tw: u32, th: u32) -> bool {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return false;
        }
        let ok = if sw == tw && sh == th {
            BitBlt(dib.dc, 0, 0, tw as i32, th as i32, screen, x, y, SRCCOPY) != 0
        } else {
            SetStretchBltMode(dib.dc, HALFTONE);
            StretchBlt(
                dib.dc, 0, 0, tw as i32, th as i32, screen, x, y, sw as i32, sh as i32, SRCCOPY,
            ) != 0
        };
        ReleaseDC(std::ptr::null_mut(), screen);
        ok
    }
}

#[cfg(not(windows))]
fn grab(_: &crate::overlay::Dib, _: i32, _: i32, _: u32, _: u32, _: u32, _: u32) -> bool {
    false
}

/// A fast fingerprint of a frame's pixels (FNV over strided samples —
/// reading every pixel would cost what it saves).
fn hash_frame(rgb: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let step = (rgb.len() / 4096).max(4) & !3;
    for chunk in rgb.chunks(step) {
        for &b in chunk.iter().take(4) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h ^ rgb.len() as u64
}

/// The encoder's half of the recording: frames in order, padded over the
/// missed ticks with copies of the frame before, sound interleaved as it
/// arrives, everything into the AVI.
#[allow(clippy::too_many_arguments)]
fn encode_run(
    rx: Receiver<Frame>,
    recycle: SyncSender<Vec<u8>>,
    audio: Option<audio::Audio>,
    path: std::path::PathBuf,
    w: u32,
    h: u32,
    fps: u32,
    sound: Option<(u32, u16)>,
    written_bytes: std::sync::Arc<AtomicU64>,
) -> Result<(u32, u32, u64), String> {
    let mut avi = Avi::create(&path, w, h, fps, sound)?;
    let mut jpeg_buf: Vec<u8> = Vec::with_capacity((w * h / 2) as usize);
    let mut prev: Option<Vec<u8>> = None;
    let mut prev_hash: Option<u64> = None;
    let mut expect = 1u64;
    let mut frames = 0u32;
    let mut dropped = 0u32;
    for frame in rx {
        // Pads first: one copy of the frame before per missed tick, so a
        // slow encode costs fluency, never synchronisation.
        while expect < frame.seq {
            if let Some(p) = &prev {
                avi.write_video(p)?;
                avi.write_audio(audio.as_ref());
            }
            frames += 1;
            dropped += 1;
            expect += 1;
        }
        // A cheap hash of the pixels: an unmoving picture reuses the JPEG
        // already encoded instead of paying for the same frame again.
        let hash = hash_frame(&frame.rgb);
        if Some(hash) == prev_hash && prev.is_some() {
            avi.write_video(prev.as_ref().unwrap())?;
        } else {
            jpeg_buf.clear();
            jpeg_encoder::Encoder::new(&mut jpeg_buf, quality())
                .encode(
                    &frame.rgb,
                    w as u16,
                    h as u16,
                    jpeg_encoder::ColorType::Bgra,
                )
                .map_err(|e| format!("jpeg: {e}"))?;
            avi.write_video(&jpeg_buf)?;
            prev = Some(std::mem::take(&mut jpeg_buf));
            prev_hash = Some(hash);
        }
        avi.write_audio(audio.as_ref());
        frames += 1;
        expect = frame.seq + 1;
        // The buffer goes back to the capture for reuse.
        if frame.rgb.capacity() > 0 {
            let _ = recycle.try_send(frame.rgb);
        }
        if avi.bytes() > SIZE_CAP {
            crate::overlay::log("recording: file near the AVI size limit, stopping");
            REC_ON.store(false, Ordering::Relaxed);
        }
    }
    // The tail of the sound, then close.
    avi.write_audio(audio.as_ref());
    if let Some(a) = &audio {
        a.stop();
    }
    let bytes = avi.finish()?;
    written_bytes.store(bytes, Ordering::Relaxed);
    Ok((frames, dropped, bytes))
}

/// The date-time tag screenshots already use, so videos sort beside them.
fn stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = secs / 86400;
    let tod = secs % 86400;
    // Civil calendar from days since 1970-01-01 (Howard Hinnant's).
    let z = days as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{:04}-{:02}-{:02} {:02}-{:02}-{:02}",
        y,
        m,
        d,
        tod / 3600,
        tod / 60 % 60,
        tod % 60
    )
}

/// ---------------------------------------------------------------------
/// The AVI file: video stream 0 as MJPEG (`00dc` chunks), sound stream 1
/// as PCM (`01wb` chunks) when there is one, indexed, sizes patched at
/// the end. Classic AVI — no OpenDML — kept honest by [`SIZE_CAP`].
/// ---------------------------------------------------------------------
struct Avi {
    file: std::fs::File,
    frames: u32,
    audio_samples: u64,
    bytes: u64,
    idx: Vec<u8>,
    movi_size_at: u64,
    movi_start: u64,
    riff_size_at: u64,
    avih_frames_at: u64,
    vstrh_len_at: u64,
    astrh_len_at: u64,
    block_align: u32,
}

impl Avi {
    /// The file with both stream headers written; sizes patched at finish.
    fn create(
        path: &std::path::Path,
        w: u32,
        h: u32,
        fps: u32,
        sound: Option<(u32, u16)>,
    ) -> Result<Avi, String> {
        let mut file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let f = &mut file;
        let riff_size_at;
        let avih_frames_at;
        let vstrh_len_at;
        let mut astrh_len_at = 0u64;
        let mut block_align = 0u32;

        let streams = if sound.is_some() { 2u32 } else { 1u32 };
        // RIFF AVI header.
        f.write_all(b"RIFF\0\0\0\0AVI ")
            .map_err(|e| e.to_string())?;
        riff_size_at = 4;

        // ---- hdrl ----
        let hdrl_size_pos = pos(f)?;
        f.write_all(b"LIST\0\0\0\0hdrl")
            .map_err(|e| e.to_string())?;
        let hdrl_start = pos(f)? - 4;

        // avih — the main header, 56 bytes.
        f.write_all(b"avih").map_err(|e| e.to_string())?;
        f.write_all(&56u32.to_le_bytes())
            .map_err(|e| e.to_string())?;
        put(f, 1_000_000 / fps)?; // microseconds per frame
        put(f, 0u32)?; // max bytes per second: unknown
        put(f, 0u32)?; // padding granularity
        put(f, 0x10u32)?; // AVIF_HASINDEX
        avih_frames_at = pos(f)?;
        put(f, 0u32)?; // total frames — patched
        put(f, 0u32)?; // initial frames
        put(f, streams)?;
        put(f, 0u32)?; // suggested buffer
        put(f, w)?;
        put(f, h)?;
        put(f, 0u32)?;
        put(f, 0u32)?;
        put(f, 0u32)?;
        put(f, 0u32)?; // reserved

        // ---- strl: the video stream ----
        strl_open(f)?;
        vstrh_len_at = strh(f, b"vids", b"MJPG", 1, fps, w, h)?;
        // strf — BITMAPINFOHEADER.
        f.write_all(b"strf").map_err(|e| e.to_string())?;
        f.write_all(&40u32.to_le_bytes())
            .map_err(|e| e.to_string())?;
        put(f, 40u32)?;
        put(f, w)?;
        put(f, h)?;
        put16(f, 1u16)?; // planes
        put16(f, 24u16)?; // bits a pixel
        f.write_all(b"MJPG").map_err(|e| e.to_string())?;
        put(f, w * h * 3)?;
        put(f, 0u32)?;
        put(f, 0u32)?;
        put(f, 0u32)?;
        put(f, 0u32)?;
        strl_close(f)?;

        // ---- strl: the sound stream, when there is one ----
        if let Some((rate, channels)) = sound {
            let align = (channels * 2) as u32; // PCM s16
            block_align = align;
            strl_open(f)?;
            astrh_len_at = astrh(f, align, rate)?;
            f.write_all(b"strf").map_err(|e| e.to_string())?;
            f.write_all(&18u32.to_le_bytes())
                .map_err(|e| e.to_string())?;
            put16(f, 1u16)?; // WAVE_FORMAT_PCM
            put16(f, channels)?;
            put(f, rate)?;
            put(f, rate * align)?; // average bytes a second
            put16(f, align as u16)?;
            put16(f, 16u16)?; // bits a sample
            put16(f, 0u16)?; // cbSize
            strl_close(f)?;
        }

        // hdrl is fixed-size: patch it now.
        let hdrl_end = pos(f)?;
        let hdrl_size = (hdrl_end - hdrl_size_pos - 8) as u32;
        patch_at(f, hdrl_size_pos + 4, hdrl_size)?;
        seek_end(f, hdrl_end)?;
        let _ = hdrl_start;

        // ---- movi ----
        let movi_size_at = pos(f)? + 4;
        f.write_all(b"LIST\0\0\0\0movi")
            .map_err(|e| e.to_string())?;
        let movi_start = pos(f)?;
        Ok(Avi {
            file,
            frames: 0,
            audio_samples: 0,
            bytes: movi_start,
            idx: Vec::new(),
            movi_size_at,
            movi_start,
            riff_size_at,
            avih_frames_at,
            vstrh_len_at,
            astrh_len_at,
            block_align,
        })
    }

    /// One compressed video frame.
    fn write_video(&mut self, jpeg: &[u8]) -> Result<(), String> {
        self.frames += 1;
        self.chunk(b"00dc", jpeg, 0x10)
    }

    /// Every sound packet arrived so far, as one interleaved chunk.
    fn write_audio(&mut self, audio: Option<&audio::Audio>) {
        let Some(audio) = audio else { return };
        let data = audio.drain();
        if data.is_empty() {
            return;
        }
        // Whole samples only — a partial one would crackle.
        let align = self.block_align.max(2) as usize;
        let len = data.len() / align * align;
        if len == 0 {
            audio.keep(&data);
            return;
        }
        if len < data.len() {
            audio.keep(&data[len..]);
        }
        self.audio_samples += (len / align) as u64;
        let _ = self.chunk(b"01wb", &data[..len], 0);
    }

    /// `bytes` of stream `tag` as one padded chunk, indexed.
    fn chunk(&mut self, tag: &[u8; 4], bytes: &[u8], flags: u32) -> Result<(), String> {
        let f = &mut self.file;
        let at = pos(f)? - self.movi_start;
        f.write_all(tag).map_err(|e| e.to_string())?;
        put(f, bytes.len() as u32)?;
        f.write_all(bytes).map_err(|e| e.to_string())?;
        if bytes.len() % 2 == 1 {
            f.write_all(&[0]).map_err(|e| e.to_string())?;
        }
        self.idx.extend_from_slice(tag);
        self.idx.extend_from_slice(&flags.to_le_bytes());
        self.idx.extend_from_slice(&(at as u32).to_le_bytes());
        self.idx
            .extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        self.bytes = pos(f)?;
        Ok(())
    }

    /// The file's size so far (for the cap).
    fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The index, then every patched size: the file is finished.
    fn finish(mut self) -> Result<u64, String> {
        let f = &mut self.file;
        let movi_end = pos(f)?;
        patch_at(
            f,
            self.movi_size_at,
            (movi_end - self.movi_start + 4) as u32,
        )?;
        seek_end(f, movi_end)?;
        f.write_all(b"idx1").map_err(|e| e.to_string())?;
        put(f, self.idx.len() as u32)?;
        f.write_all(&self.idx).map_err(|e| e.to_string())?;
        let total = pos(f)?;
        patch_at(f, self.riff_size_at, (total - 8) as u32)?;
        patch_at(f, self.avih_frames_at, self.frames)?;
        patch_at(f, self.vstrh_len_at, self.frames)?;
        if self.astrh_len_at != 0 {
            patch_at(f, self.astrh_len_at, self.audio_samples as u32)?;
        }
        seek_end(f, total)?;
        Ok(total)
    }
}

fn pos(f: &mut std::fs::File) -> Result<u64, String> {
    f.stream_position().map_err(|e| e.to_string())
}

fn seek_end(f: &mut std::fs::File, at: u64) -> Result<(), String> {
    use std::io::SeekFrom;
    f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
    Ok(())
}

/// Writes `value` at byte offset `at`, then leaves the cursor to the caller.
fn patch_at(f: &mut std::fs::File, at: u64, value: u32) -> Result<(), String> {
    use std::io::SeekFrom;
    let here = f.stream_position().map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
    f.write_all(&value.to_le_bytes())
        .map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(here)).map_err(|e| e.to_string())?;
    Ok(())
}

fn put(f: &mut std::fs::File, value: u32) -> Result<(), String> {
    f.write_all(&value.to_le_bytes()).map_err(|e| e.to_string())
}

fn put16(f: &mut std::fs::File, value: u16) -> Result<(), String> {
    f.write_all(&value.to_le_bytes()).map_err(|e| e.to_string())
}

/// `LIST … strl` opens with a placeholder size patched at close.
fn strl_open(f: &mut std::fs::File) -> Result<(), String> {
    // strl sizes are fixed per stream; written in full at close by the
    // caller's structure, so a simple marker suffices: remember the
    // position on the seekable file by patching in `strl_close`.
    f.write_all(b"LIST\0\0\0\0strl")
        .map_err(|e| e.to_string())?;
    STRL_START.with(|s| s.set(pos(f).unwrap_or(0) - 4));
    Ok(())
}

thread_local! {
    static STRL_START: std::cell::Cell<u64> = std::cell::Cell::new(0);
}

fn strl_close(f: &mut std::fs::File) -> Result<(), String> {
    let end = pos(f)?;
    let start = STRL_START.with(|s| s.get());
    // start names the 'strl' fourcc; the size field sits 4 bytes ahead of
    // it and counts the fourcc plus everything after it.
    patch_at(f, start - 4, (end - start) as u32 + 4)?;
    seek_end(f, end)
}

/// The video stream header; answers where its length field sits.
fn strh(
    f: &mut std::fs::File,
    kind: &[u8; 4],
    codec: &[u8; 4],
    scale: u32,
    rate: u32,
    w: u32,
    h: u32,
) -> Result<u64, String> {
    f.write_all(b"strh").map_err(|e| e.to_string())?;
    put(f, 56)?;
    f.write_all(kind).map_err(|e| e.to_string())?;
    f.write_all(codec).map_err(|e| e.to_string())?;
    put(f, 0)?; // flags
    put16(f, 0)?; // priority
    put16(f, 0)?; // language
    put(f, 0)?; // initial frames
    put(f, scale)?;
    put(f, rate)?;
    put(f, 0)?; // start
    let len_at = pos(f)?;
    put(f, 0)?; // length — patched
    put(f, 0)?; // suggested buffer
    put(f, 0xFFFF_FFFF)?; // quality: default
    put(f, 0)?; // sample size
    put16(f, 0)?;
    put16(f, 0)?; // rcFrame left, top
    put16(f, w as u16)?;
    put16(f, h as u16)?;
    Ok(len_at)
}

/// The sound stream header; answers where its length field sits.
fn astrh(f: &mut std::fs::File, block_align: u32, rate: u32) -> Result<u64, String> {
    f.write_all(b"strh").map_err(|e| e.to_string())?;
    put(f, 56)?;
    f.write_all(b"auds").map_err(|e| e.to_string())?;
    put(f, 0)?; // no codec handler for PCM
    put(f, 0)?; // flags
    put16(f, 0)?;
    put16(f, 0)?; // priority, language
    put(f, 0)?; // initial frames
    put(f, block_align)?; // scale: bytes a sample frame
    put(f, rate * block_align)?; // rate: bytes a second
    put(f, 0)?; // start
    let len_at = pos(f)?;
    put(f, 0)?; // length in sample frames — patched
    put(f, 0)?; // suggested buffer
    put(f, 0xFFFF_FFFF)?;
    put(f, block_align)?; // sample size
    put16(f, 0)?;
    put16(f, 0)?;
    put16(f, 0)?;
    put16(f, 0)?; // rcFrame unused
    Ok(len_at)
}

/// ---------------------------------------------------------------------
/// The sound: WASAPI loopback on the default output — what the speakers
/// play, which while gaming is the game's mix; no input device is ever
/// opened, so no microphone can end up in the video. Captured as PCM
/// s16 at the device's own rate (no resampling cost).
/// ---------------------------------------------------------------------
pub mod audio {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// The shared queue the capture fills and the AVI drains.
    struct Shared {
        pcm: Mutex<VecDeque<u8>>,
        format: Mutex<Option<(u32, u16)>>,
        stop: AtomicBool,
    }

    /// A running loopback capture.
    pub struct Audio {
        shared: Arc<Shared>,
        thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    }

    /// Starts the capture thread; `None` when there is no audio at all.
    pub fn start() -> Option<Audio> {
        let shared = Arc::new(Shared {
            pcm: Mutex::new(VecDeque::new()),
            format: Mutex::new(None),
            stop: AtomicBool::new(false),
        });
        let feeding = shared.clone();
        let thread = std::thread::Builder::new()
            .name("CptnTrainer-audio".into())
            .spawn(move || run(feeding))
            .ok()?;
        Some(Audio {
            shared,
            thread: Mutex::new(Some(thread)),
        })
    }

    impl Audio {
        /// (rate, channels) once the device told its mix format.
        pub fn format(&self) -> Option<(u32, u16)> {
            *self.shared.format.lock().unwrap_or_else(|e| e.into_inner())
        }

        /// Every byte captured since the last drain.
        pub fn drain(&self) -> Vec<u8> {
            let mut q = self.shared.pcm.lock().unwrap_or_else(|e| e.into_inner());
            q.drain(..).collect()
        }

        /// Puts back bytes too few to fill a sample, ahead of the rest.
        pub fn keep(&self, bytes: &[u8]) {
            let mut q = self.shared.pcm.lock().unwrap_or_else(|e| e.into_inner());
            let mut front: VecDeque<u8> = bytes.iter().copied().collect();
            front.append(&mut q);
            *q = front;
        }

        /// Stops the capture thread and joins it.
        pub fn stop(&self) {
            self.shared.stop.store(true, Ordering::Relaxed);
            if let Some(t) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = t.join();
            }
        }
    }

    /// The capture itself; quiet on every failure — a recording without
    /// sound is still a recording.
    #[cfg(windows)]
    fn run(shared: Arc<Shared>) {
        unsafe { run_wasapi(shared) }
    }

    #[cfg(not(windows))]
    fn run(_: Arc<Shared>) {}

    #[cfg(windows)]
    unsafe fn run_wasapi(shared: Arc<Shared>) {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Media::Audio::*;
        use windows::Win32::System::Com::*;
        use windows::Win32::System::Threading::CreateEventW;

        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let result = (|| -> windows::core::Result<()> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let fmt = client.GetMixFormat()?;
            let (rate, channels, is_float, bits) = read_format(fmt);
            if rate == 0 || channels == 0 {
                return Ok(());
            }
            let event = CreateEventW(None, false, false, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                5_000_000, // half a second of buffer, in 100 ns
                0,
                fmt,
                None,
            )?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.SetEventHandle(event)?;
            client.Start()?;
            let out_channels = channels.min(2);
            *shared.format.lock().unwrap_or_else(|e| e.into_inner()) = Some((rate, out_channels));

            loop {
                if shared.stop.load(Ordering::Relaxed) {
                    break;
                }
                // 100 ms at most a wait: the stop flag is never far.
                windows::Win32::System::Threading::WaitForSingleObject(event, 100);
                loop {
                    let packet = capture.GetNextPacketSize()?;
                    if packet == 0 {
                        break;
                    }
                    let mut data: *mut u8 = std::ptr::null_mut();
                    let mut frames_n = 0u32;
                    let mut flags = 0u32;
                    capture.GetBuffer(&mut data, &mut frames_n, &mut flags, None, None)?;
                    let frame_bytes = (channels as usize) * (bits as usize / 8);
                    let len = frames_n as usize * frame_bytes;
                    if len > 0 && !data.is_null() {
                        let src = std::slice::from_raw_parts(data, len);
                        let mut out = Vec::with_capacity(frames_n as usize * channels as usize * 2);
                        let out_channels = channels.min(2) as usize;
                        if flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 {
                            out.resize(frames_n as usize * out_channels * 2, 0);
                        } else if is_float && bits == 32 {
                            // Float frames, whatever the channel count, come
                            // out stereo (or mono): the front pair leads,
                            // the centre and the surrounds fold in softly.
                            for frame in src.chunks_exact(channels as usize * 4) {
                                let at = |ch: usize| -> f32 {
                                    let o = ch * 4;
                                    f32::from_le_bytes([
                                        frame[o],
                                        frame[o + 1],
                                        frame[o + 2],
                                        frame[o + 3],
                                    ])
                                };
                                let (mut l, mut r) =
                                    (at(0), if channels > 1 { at(1) } else { at(0) });
                                if channels > 2 {
                                    let centre = at(2) * 0.5;
                                    l += centre;
                                    r += centre;
                                    for ch in 4..channels as usize {
                                        let v = at(ch) * 0.5;
                                        if ch % 2 == 0 { l += v } else { r += v }
                                    }
                                }
                                for v in [l, r].iter().take(out_channels) {
                                    let s16v = (v.clamp(-1.0, 1.0) * 32767.0) as i16;
                                    out.extend_from_slice(&s16v.to_le_bytes());
                                }
                            }
                        } else if !is_float && bits == 16 && channels <= 2 {
                            out.extend_from_slice(src);
                        } else {
                            // A format the conversion does not know: silence
                            // is better than noise.
                            out.resize(frames_n as usize * out_channels * 2, 0);
                        }
                        let mut q = shared.pcm.lock().unwrap_or_else(|e| e.into_inner());
                        // Four seconds of backlog at most — memory stays
                        // bounded even if the encoder stalls hard.
                        if q.len() < rate as usize * 2 * 2 * 4 {
                            q.extend(out);
                        }
                    }
                    capture.ReleaseBuffer(frames_n)?;
                }
            }
            let _ = client.Stop();
            let _ = CloseHandle(event);
            CoTaskMemFree(Some(fmt as *const _));
            Ok(())
        })();
        if let Err(e) = result {
            crate::overlay::log(&format!("recording: no sound ({e})"));
        }
    }

    /// The mix format's essentials: (rate, channels, is-float, bits).
    #[cfg(windows)]
    unsafe fn read_format(
        fmt: *const windows::Win32::Media::Audio::WAVEFORMATEX,
    ) -> (u32, u16, bool, u16) {
        if fmt.is_null() {
            return (0, 0, false, 0);
        }
        let f = &*fmt;
        let tag = f.wFormatTag;
        let mut is_float = tag == 3; // WAVE_FORMAT_IEEE_FLOAT
        if tag == 0xFFFE {
            // EXTENSIBLE: the subformat's first word is the real tag.
            let sub = (fmt as *const u8).add(24) as *const u32;
            is_float = *sub == 3;
        }
        (
            f.nSamplesPerSec,
            f.nChannels as u16,
            is_float,
            f.wBitsPerSample,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny AVI of two frames and some sound parses back correctly.
    #[test]
    fn avi_layout_is_sound() {
        let dir = std::env::temp_dir().join("cptn-avi-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("test.avi");
        {
            let mut avi = Avi::create(&path, 64, 32, 30, Some((48000, 2))).unwrap();
            avi.write_video(b"\xff\xd8fakejpegone\xff\xd9").unwrap();
            avi.write_video(b"\xff\xd8fakejpegtwo\xff\xd9").unwrap();
            let total = avi.finish().unwrap();
            assert!(total > 200);
        }
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        let riff_size = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff_size, bytes.len() - 8, "the RIFF size covers the file");
        assert_eq!(&bytes[8..12], b"AVI ");
        // The patched frame counts: 2 in both avih and the video strh.
        let total_frames = {
            let at = find(&bytes, b"avih").unwrap() + 8 + 16;
            u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
        };
        assert_eq!(total_frames, 2);
        // idx1 exists at the tail with entries for both chunks.
        let idx = find(&bytes, b"idx1").expect("index");
        let idx_len = u32::from_le_bytes(bytes[idx + 4..idx + 8].try_into().unwrap()) as usize;
        assert_eq!(idx_len, 2 * 16, "two video chunks indexed");
        assert!(find(&bytes, b"00dc").is_some());
        let _ = std::fs::remove_file(&path);
    }

    /// The JPEG encoder accepts the DIB's BGRA bytes directly — the
    /// zero-conversion path the capture loop relies on.
    #[test]
    fn jpeg_takes_bgra() {
        let (w, h) = (32usize, 16usize);
        let mut bgra = Vec::new();
        for i in 0..w * h {
            bgra.extend_from_slice(&[i as u8, 128, 255 - i as u8, 255]);
        }
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, 75)
            .encode(&bgra, w as u16, h as u16, jpeg_encoder::ColorType::Bgra)
            .unwrap();
        assert_eq!(out[0], 0xFF);
        assert_eq!(out[1], 0xD8, "a JPEG starts FFD8");
        assert_eq!(out[out.len() - 2], 0xFF);
        assert_eq!(out[out.len() - 1], 0xD9, "a JPEG ends FFD9");
    }

    /// The size cap's scaling arithmetic.
    #[test]
    fn sizes_cap_and_even() {
        assert_eq!(target_size(2560, 1440), (1920, 1080));
        assert_eq!(target_size(1600, 900), (1600, 900));
        assert_eq!(target_size(1919, 1079), (1918, 1078));
    }

    fn find(hay: &[u8], needle: &[u8; 4]) -> Option<usize> {
        hay.windows(4).position(|w| w == needle)
    }

    /// The real thing, against the desktop: three seconds through the
    /// whole pipeline — capture, encode, sound, file — then the AVI is
    /// read back and checked. Run with: cargo test -- --ignored
    #[test]
    #[ignore]
    fn records_the_desktop_for_real() {
        let dir = std::env::temp_dir().join("cptn-rec-test");
        let _ = std::fs::create_dir_all(&dir);
        unsafe { std::env::set_var("CPTNTRAINER_SCREENSHOTS", &dir) };

        REC_ON.store(true, Ordering::Relaxed);
        let session_thread = std::thread::spawn(session);
        let started = Instant::now();
        std::thread::sleep(Duration::from_secs(3));
        REC_ON.store(false, Ordering::Relaxed);
        let line = session_thread
            .join()
            .expect("session")
            .expect("session ran");
        let spent = started.elapsed();
        println!("{line} (the 3 s take {spent:.1?} with the stop beat)");
        assert!(spent < Duration::from_secs(6), "the session keeps up");

        // The one file in the folder is the video.
        let file = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .find(|e| e.file_name().to_string_lossy().ends_with(".avi"))
            .expect("an avi was written");
        let bytes = std::fs::read(file.path()).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize,
            bytes.len() - 8,
            "the RIFF size covers the file"
        );
        // Frames: avih's total, a real 3 s at 30 fps is 90 give or take.
        let at = find(&bytes, b"avih").unwrap() + 8 + 16;
        let total = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        println!("frames: {total}");
        assert!(
            (30..=120).contains(&total),
            "roughly 3 s of frames, got {total}"
        );
        // The sound stream is there when the desktop has an output.
        let has_audio = find(&bytes, b"auds").is_some();
        let audio_chunks = bytes.windows(4).filter(|w| *w == b"01wb").count();
        println!("sound stream: {has_audio}, interleaved chunks: {audio_chunks}");
        if has_audio {
            assert!(
                audio_chunks > total as usize / 2,
                "sound keeps up with video"
            );
        }
        println!("file size: {:.1} KB/s", bytes.len() as f64 / 3.0 / 1024.0);
    }
}
