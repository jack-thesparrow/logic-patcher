//! Hidden pirate easter egg: pixel-art maps, phrases, presentation-layer
//! status mapping, and the chiptune player. Entirely cosmetic — nothing
//! here touches patching, state, or the core engine. Pirate Mode lives
//! only in the About window where it was unlocked (see `set_active`),
//! and audio only ever starts from an explicit unlock action there or
//! via the hidden shortcut.

// The only unsafe code in the GUI crate: dlopen'd OS audio FFI (ALSA on
// Linux, WinMM on Windows) with SAFETY notes at each block. Scoped to
// this module; the rest of the crate inherits the workspace `forbid`.
#![allow(unsafe_code)]

use gpui::{Div, ParentElement, Rgba, Styled, div, px, rgb};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Whether Pirate Mode is currently on screen (an About window is in
/// Pirate/Unlocking mode). The contextual pirate status messages in the
/// main window follow this, not the merely-ever-unlocked past.
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Relaxed);
}

pub const PARROT_PHRASES: [&str; 4] = [
    "Pieces of eight!",
    "Walk the plank!",
    "Arrr, patch that!",
    "Polly wants a binary!",
];

pub const CAPTAIN_LOGS: [&str; 5] = [
    "Another day, another binary plundered. No bugs were harmed. Probably.",
    "Day 42: The patcher lives. The bugs, unfortunately, do too.",
    "Day 43: Discovered an unpatched binary. A terrible omen.",
    "Day 44: The compiler be angry. We sail anyway.",
    "Day 45: The treasure was found. It was a missing semicolon.",
];

pub const CHEST_MESSAGE: &str =
    "Ye found the developer's buried treasure. Unfortunately, it's just more bugs.";

pub const FORBIDDEN_WARNING: &str =
    "WARNING: YE ARE ABOUT TO PATCH THE UNPATCHABLE. PROCEED, YE BRAVE SOUL?";

pub const FORBIDDEN_OUTCOME: &str =
    "BLESS YE. NOTHING WAS PATCHED. THE CURSE REMAINS. (IT WAS JUST MORE BUGS.)";

pub const VERSION_TREASURE: &str = "TREASURE FOUND: VERSION 2.0.0 — PRICELESS, LIKE ALL GOOD BUGS.";

/// Small time-seeded LCG picker; `nonce` is caller-owned mutable state so
/// repeated clicks vary even within the same nanosecond.
pub fn pick_index(len: usize, nonce: &mut u64) -> usize {
    if len == 0 {
        return 0;
    }
    *nonce = nonce
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    ((*nonce ^ t) % len as u64) as usize
}

/// Map an existing status string to its Pirate Mode presentation variant.
/// Pure presentation-layer string matching on text the app already
/// produces — no state or backend changes.
pub fn status_message(current: &str, running: bool) -> String {
    if running {
        return "Scrubbing the decks... patching the cargo...".into();
    }
    let lower = current.to_lowercase();
    if lower.contains("cancel") {
        "Abandon ship! Operation aborted!".into()
    } else if lower.contains("requires")
        || lower.contains("add at least")
        || lower.contains("no file")
        || lower.contains("select")
    {
        "The captain cannot sail without a map!".into()
    } else if lower.contains("not a .logic") || lower.contains("invalid") {
        "This be no treasure map, matey!".into()
    } else if lower.contains("error") || lower.contains("failed") {
        "Blimey! The Kraken ate the input file!".into()
    } else if lower.starts_with("done") || lower.contains("patched") {
        "Arrr! The treasure has been patched!".into()
    } else if lower.contains("verified") {
        "Arrr! The treasure be genuine!".into()
    } else if current == "Ready" {
        "Ready to plunder, Captain!".into()
    } else {
        current.to_string()
    }
}

// ---------------------------------------------------------------------------
// Pixel art. One shared palette; '.' is transparent.
// ---------------------------------------------------------------------------

fn char_color(c: char) -> Option<Rgba> {
    Some(match c {
        '.' => return None,
        'K' => rgb(0xe9e2ce), // bone
        'R' => rgb(0xb03a2e), // bandana red
        'E' => rgb(0x14181d), // near-black
        'S' => rgb(0xc7d2d9), // steel light
        's' => rgb(0x7e8f9b), // steel dark
        'G' => rgb(0xe3b341), // gold
        'g' => rgb(0xffd76a), // gold light
        'B' => rgb(0x8a5a33), // wood
        'b' => rgb(0x5b3a20), // wood dark
        'P' => rgb(0xe8d5a8), // parchment
        'T' => rgb(0x27a383), // parrot teal
        't' => rgb(0x5cc7a6), // parrot light
        'd' => rgb(0x176b57), // parrot wing dark
        'Y' => rgb(0xe8b73a), // beak
        _ => return None,
    })
}

/// Render a pixel-art map as nested flex rows of `px`-sized cells.
pub fn pixel_art(rows: &[&str], cell_px: f32) -> Div {
    let mut col = div().flex().flex_col();
    for row in rows {
        let mut line = div().flex();
        for c in row.chars() {
            let cell = div().w(px(cell_px)).h(px(cell_px));
            line = line.child(match char_color(c) {
                Some(color) => cell.bg(color),
                None => cell,
            });
        }
        col = col.child(line);
    }
    col
}

pub const SKULL: &[&str] = &[
    "..RRRRRRR..",
    ".RRRRRRRRR.",
    "KKKKKKKKKKK",
    "KKEEKKEEKKK",
    "KKEEKKEEKKK",
    "KKKKEEKKKKK",
    ".KKKKKKKKK.",
    ".K.K.K.K.K.",
    "..KKKKKKK..",
];

pub const SWORDS: &[&str] = &[
    "S.......S",
    ".S.....S.",
    "..S...S..",
    "...S.S...",
    "....S....",
    "...S.S...",
    "..S...S..",
    ".S.....S.",
    "S.......S",
];

pub const SHIP: &[&str] = &[
    ".......R......",
    ".......S......",
    ".......SPP....",
    ".......SPPP...",
    ".......SPPPP..",
    ".......SPPPPP.",
    "..BBBBBBBBBBBB",
    ".BBBBBBBBBBBB.",
    "..bbbbbbbbbb..",
];

pub const CHEST_LID: &[&str] = &[".BBBBBBBBBB.", "BbbbbbbbbbbB", "BsBBBBBBBBsB"];

pub const CHEST_COINS: &[&str] = &[".GgGgGGgGg..", "GgGgGgGgGgGg"];

pub const CHEST_BASE: &[&str] = &[
    "BBBBBGGGBBBB",
    "BBBBBGEGBBBB",
    "bbbbbbbbbbbb",
    "bBBBBBBBBBBb",
];

pub const PARROT_A: &[&str] = &[
    "..TTTT....",
    ".TTTTTTT..",
    ".TETTTYY..",
    ".TTTTYYY..",
    "..TTTT....",
    ".TTTTd....",
    ".TTddTT...",
    "..TTTTtt..",
    "..TT..TT..",
];

pub const PARROT_B: &[&str] = &[
    "..TTTT....",
    ".TTTTTTT..",
    ".TETTTYY..",
    ".TTTTYYY..",
    "..TTTT....",
    ".TTTdTT...",
    "TTTTdTT...",
    "..TTTTtt..",
    "..TT..TT..",
];

// ---------------------------------------------------------------------------
// Chiptune playback. Original synthesized loop + intro flourish, generated
// offline (see scripts/gen_pirate_theme.py). Plug-and-play: PCM is streamed
// by a writer thread straight into the OS audio API loaded at runtime via
// dlopen (ALSA on Linux, WinMM waveOut on Windows) — no system packages, no
// dev headers, no external player binaries required. If neither native API
// is available it falls back to piping raw PCM into an installed player
// (paplay / pw-play / aplay / ffplay). Volume is applied in software so it
// tracks slider drags smoothly. Playback is a singleton; stopping signals
// the writer thread, which tears its device down on the way out.
// ---------------------------------------------------------------------------

const INTRO_BYTES: &[u8] = include_bytes!("../assets/pirate-intro.wav");
const THEME_BYTES: &[u8] = include_bytes!("../assets/pirate-theme.wav");

use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::io::Write as _;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

static VOLUME_X255: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(204);

struct Player {
    stop: Arc<AtomicBool>,
    writer: Option<std::thread::JoinHandle<()>>,
}

static PLAYER: Mutex<Option<Player>> = Mutex::new(None);

fn lock_player() -> std::sync::MutexGuard<'static, Option<Player>> {
    PLAYER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Extract (sample_rate, PCM data) from our canonical 44-byte-header WAVs by
/// walking chunks to the `data` chunk.
fn wav_pcm(bytes: &[u8]) -> (u32, &[u8]) {
    let mut rate = 22050u32;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let body = pos + 8;
        if id == b"fmt " && body + 4 <= bytes.len() {
            rate = u32::from_le_bytes([
                bytes[body + 4],
                bytes[body + 5],
                bytes[body + 6],
                bytes[body + 7],
            ]);
        }
        if id == b"data" {
            let end = (body + size).min(bytes.len());
            return (rate, &bytes[body..end]);
        }
        pos = body + size + (size % 2);
    }
    (rate, &[])
}

fn exe_on_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        let p = dir.join(name);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            p.metadata()
                .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            p.is_file()
        }
    })
}

/// (program, template args with `{rate}` placeholder) for raw S16LE mono
/// PCM on stdin, in preference order.
fn find_player(rate: u32) -> Option<(String, Vec<String>)> {
    let r = rate.to_string();
    let candidates: [(&str, Vec<&str>); 4] = [
        (
            "paplay",
            vec!["--raw", "--channels=1", "--rate={rate}", "--format=s16le"],
        ),
        (
            "pw-play",
            vec!["--rate={rate}", "--channels=1", "--format=s16", "-"],
        ),
        (
            "aplay",
            vec!["-q", "-r", "{rate}", "-f", "S16_LE", "-c", "1", "-"],
        ),
        (
            "ffplay",
            vec![
                "-nodisp",
                "-autoexit",
                "-loglevel",
                "quiet",
                "-f",
                "s16le",
                "-ar",
                "{rate}",
                "-ac",
                "1",
                "-i",
                "-",
            ],
        ),
    ];
    for (prog, args) in candidates {
        if exe_on_path(prog) {
            return Some((
                prog.to_string(),
                args.iter().map(|a| a.replace("{rate}", &r)).collect(),
            ));
        }
    }
    None
}

/// A realtime-paced PCM sink. Implementations are created and used inside
/// the writer thread only. `write_pcm` blocks until `samples` are accepted
/// by the device (or the device errors / `stop` is raised).
trait PcmDevice {
    fn write_pcm(&mut self, samples: &[i16], stop: &AtomicBool) -> bool;
}

/// Stream WAV PCM bytes to a device, software-scaling by the live volume.
fn stream_scaled(dev: &mut dyn PcmDevice, pcm: &[u8], stop: &AtomicBool) -> bool {
    for chunk in pcm.chunks(8192) {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let gain = VOLUME_X255.load(Ordering::Relaxed) as f32 / 255.0;
        let scaled: Vec<i16> = chunk
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| {
                let v = i16::from_le_bytes([s[0], s[1]]) as f32 * gain;
                v.clamp(-32768.0, 32767.0) as i16
            })
            .collect();
        if !dev.write_pcm(&scaled, stop) {
            return false;
        }
    }
    true
}

fn scaled_bytes(samples: &[i16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

// --- ALSA (Linux): dlopen libasound.so.2, no headers or -dev package needed.

#[cfg(target_os = "linux")]
struct AlsaDevice {
    lib: libloading::Library,
    pcm: *mut c_void,
    writei: unsafe extern "C" fn(*mut c_void, *const c_void, u64) -> isize,
    recover: unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int,
    drop_fn: unsafe extern "C" fn(*mut c_void) -> c_int,
    close_fn: unsafe extern "C" fn(*mut c_void) -> c_int,
}

#[cfg(target_os = "linux")]
impl AlsaDevice {
    fn open(rate: u32) -> Option<Self> {
        type Pcm = *mut c_void;
        let lib = unsafe { libloading::Library::new("libasound.so.2") }.ok()?;
        macro_rules! sym {
            ($name:literal) => {
                unsafe {
                    lib.get::<_>(concat!($name, "\0").as_bytes())
                        .ok()
                        .map(|s| *s)?
                }
            };
        }
        let pcm_open: unsafe extern "C" fn(&mut Pcm, *const c_char, c_int, c_int) -> c_int =
            sym!("snd_pcm_open");
        let hw_malloc: unsafe extern "C" fn(&mut *mut c_void) -> c_int =
            sym!("snd_pcm_hw_params_malloc");
        let hw_any: unsafe extern "C" fn(Pcm, *mut c_void) -> c_int = sym!("snd_pcm_hw_params_any");
        let hw_access: unsafe extern "C" fn(Pcm, *mut c_void, c_int) -> c_int =
            sym!("snd_pcm_hw_params_set_access");
        let hw_format: unsafe extern "C" fn(Pcm, *mut c_void, c_int) -> c_int =
            sym!("snd_pcm_hw_params_set_format");
        let hw_channels: unsafe extern "C" fn(Pcm, *mut c_void, c_uint) -> c_int =
            sym!("snd_pcm_hw_params_set_channels");
        let hw_rate: unsafe extern "C" fn(Pcm, *mut c_void, c_uint, *mut c_int) -> c_int =
            sym!("snd_pcm_hw_params_set_rate");
        let hw_params: unsafe extern "C" fn(Pcm, *mut c_void) -> c_int = sym!("snd_pcm_hw_params");
        let hw_free: unsafe extern "C" fn(*mut c_void) -> c_int = sym!("snd_pcm_hw_params_free");
        let prepare: unsafe extern "C" fn(Pcm) -> c_int = sym!("snd_pcm_prepare");
        let writei: unsafe extern "C" fn(Pcm, *const c_void, u64) -> isize = sym!("snd_pcm_writei");
        let recover: unsafe extern "C" fn(Pcm, c_int, c_int) -> c_int = sym!("snd_pcm_recover");
        let drop_fn: unsafe extern "C" fn(Pcm) -> c_int = sym!("snd_pcm_drop");
        let close_fn: unsafe extern "C" fn(Pcm) -> c_int = sym!("snd_pcm_close");

        let mut pcm: Pcm = std::ptr::null_mut();
        let name = CString::new("default").ok()?;
        // SND_PCM_STREAM_PLAYBACK = 0, mode 0 = blocking.
        if unsafe { pcm_open(&mut pcm, name.as_ptr(), 0, 0) } < 0 || pcm.is_null() {
            return None;
        }
        let mut params: *mut c_void = std::ptr::null_mut();
        let ok = unsafe { hw_malloc(&mut params) } == 0
            && unsafe { hw_any(pcm, params) } == 0
            // SND_PCM_ACCESS_RW_INTERLEAVED = 0, SND_PCM_FORMAT_S16_LE = 2
            && unsafe { hw_access(pcm, params, 0) } == 0
            && unsafe { hw_format(pcm, params, 2) } == 0
            && unsafe { hw_channels(pcm, params, 1) } == 0
            && unsafe { hw_rate(pcm, params, rate, &mut 0) } >= 0
            && unsafe { hw_params(pcm, params) } == 0
            && unsafe { prepare(pcm) } == 0;
        if !params.is_null() {
            unsafe { hw_free(params) };
        }
        if !ok {
            unsafe { close_fn(pcm) };
            return None;
        }
        Some(Self {
            lib,
            pcm,
            writei,
            recover,
            drop_fn,
            close_fn,
        })
    }
}

#[cfg(target_os = "linux")]
impl PcmDevice for AlsaDevice {
    fn write_pcm(&mut self, samples: &[i16], stop: &AtomicBool) -> bool {
        let mut done = 0usize;
        while done < samples.len() {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            let remaining = (samples.len() - done) as u64;
            let ptr = unsafe { samples.as_ptr().add(done) as *const c_void };
            let written = unsafe { (self.writei)(self.pcm, ptr, remaining) };
            if written == remaining as isize {
                return true;
            }
            if written > 0 {
                done += written as usize;
            } else if written < 0 {
                // -EPIPE (underrun) & friends: snd_pcm_recover re-prepares.
                if unsafe { (self.recover)(self.pcm, written as c_int, 0) } < 0 {
                    return false;
                }
            }
        }
        true
    }
}

#[cfg(target_os = "linux")]
impl Drop for AlsaDevice {
    fn drop(&mut self) {
        unsafe {
            (self.drop_fn)(self.pcm);
            (self.close_fn)(self.pcm);
        }
        let _ = &self.lib;
    }
}

// --- WinMM waveOut (Windows): dlopen winmm.dll, still shipped since Win95.

#[cfg(windows)]
#[repr(C)]
struct WaveFormatEx {
    w_format_tag: u16,
    n_channels: u16,
    n_samples_per_sec: u32,
    n_avg_bytes_per_sec: u32,
    n_block_align: u16,
    w_bits_per_sample: u16,
    cb_size: u16,
}

#[cfg(windows)]
#[repr(C)]
struct WaveHdr {
    lp_data: *mut u8,
    dw_buffer_length: u32,
    dw_bytes_recorded: u32,
    dw_user: usize,
    dw_flags: u32,
    dw_loops: u32,
    lp_next: *mut WaveHdr,
    reserved: usize,
}

#[cfg(windows)]
struct WaveOutBuffer {
    header: WaveHdr,
    data: Vec<u8>,
    prepared: bool,
    in_use: bool,
}

#[cfg(windows)]
struct WaveOutDevice {
    lib: libloading::Library,
    hout: *mut c_void,
    buffers: Vec<Box<WaveOutBuffer>>,
    next: usize,
    prepare_hdr: unsafe extern "C" fn(*mut c_void, *mut WaveHdr, u32) -> u32,
    unprepare_hdr: unsafe extern "C" fn(*mut c_void, *mut WaveHdr, u32) -> u32,
    wave_write: unsafe extern "C" fn(*mut c_void, *mut WaveHdr, u32) -> u32,
    reset_fn: unsafe extern "C" fn(*mut c_void) -> u32,
    close_fn: unsafe extern "C" fn(*mut c_void) -> u32,
}

#[cfg(windows)]
const WHDR_DONE: u32 = 0x0000_0001;
#[cfg(windows)]
const WAVE_FORMAT_PCM: u16 = 0x0001;

#[cfg(windows)]
impl WaveOutDevice {
    fn open(rate: u32) -> Option<Self> {
        let lib = unsafe { libloading::Library::new("winmm.dll") }.ok()?;
        macro_rules! sym {
            ($name:literal) => {
                unsafe {
                    lib.get::<_>(concat!($name, "\0").as_bytes())
                        .ok()
                        .map(|s| *s)?
                }
            };
        }
        type Hwo = *mut c_void;
        let wave_out_open: unsafe extern "C" fn(
            &mut Hwo,
            u32,
            *const WaveFormatEx,
            usize,
            usize,
            u32,
            usize,
        ) -> u32 = sym!("waveOutOpen");
        let prepare_hdr: unsafe extern "C" fn(Hwo, *mut WaveHdr, u32) -> u32 =
            sym!("waveOutPrepareHeader");
        let unprepare_hdr: unsafe extern "C" fn(Hwo, *mut WaveHdr, u32) -> u32 =
            sym!("waveOutUnprepareHeader");
        let wave_write: unsafe extern "C" fn(Hwo, *mut WaveHdr, u32) -> u32 = sym!("waveOutWrite");
        let reset_fn: unsafe extern "C" fn(Hwo) -> u32 = sym!("waveOutReset");
        let close_fn: unsafe extern "C" fn(Hwo) -> u32 = sym!("waveOutClose");

        let fmt = WaveFormatEx {
            w_format_tag: WAVE_FORMAT_PCM,
            n_channels: 1,
            n_samples_per_sec: rate,
            n_avg_bytes_per_sec: rate * 2,
            n_block_align: 2,
            w_bits_per_sample: 16,
            cb_size: 0,
        };
        let mut hout: Hwo = std::ptr::null_mut();
        // WAVE_MAPPER = u32::MAX, CALLBACK_NULL = 0.
        let rc = unsafe { wave_out_open(&mut hout, u32::MAX, &fmt, 0, 0, 0, 0) };
        if rc != 0 || hout.is_null() {
            return None;
        }
        let buffers = (0..8)
            .map(|_| {
                Box::new(WaveOutBuffer {
                    header: WaveHdr {
                        lp_data: std::ptr::null_mut(),
                        dw_buffer_length: 0,
                        dw_bytes_recorded: 0,
                        dw_user: 0,
                        dw_flags: 0,
                        dw_loops: 0,
                        lp_next: std::ptr::null_mut(),
                        reserved: 0,
                    },
                    data: vec![0u8; 4096],
                    prepared: false,
                    in_use: false,
                })
            })
            .collect();
        Some(Self {
            lib,
            hout,
            buffers,
            next: 0,
            prepare_hdr,
            unprepare_hdr,
            wave_write,
            reset_fn,
            close_fn,
        })
    }
}

#[cfg(windows)]
impl PcmDevice for WaveOutDevice {
    fn write_pcm(&mut self, samples: &[i16], stop: &AtomicBool) -> bool {
        let bytes = scaled_bytes(samples);
        for chunk in bytes.chunks(4096) {
            // Find a drained buffer, polling so `stop` stays responsive.
            let idx = loop {
                if stop.load(Ordering::Relaxed) {
                    return false;
                }
                let mut found = None;
                for i in 0..self.buffers.len() {
                    let buf = &self.buffers[i];
                    if !buf.in_use || buf.header.dw_flags & WHDR_DONE != 0 {
                        found = Some(i);
                        break;
                    }
                }
                match found {
                    Some(i) => break i,
                    None => std::thread::sleep(std::time::Duration::from_millis(2)),
                }
            };
            let buf = &mut self.buffers[idx];
            if buf.prepared {
                unsafe {
                    (self.unprepare_hdr)(
                        self.hout,
                        &mut buf.header,
                        std::mem::size_of::<WaveHdr>() as u32,
                    )
                };
                buf.prepared = false;
            }
            buf.data[..chunk.len()].copy_from_slice(chunk);
            buf.header.lp_data = buf.data.as_mut_ptr();
            buf.header.dw_buffer_length = chunk.len() as u32;
            buf.header.dw_bytes_recorded = 0;
            buf.header.dw_flags = 0;
            if unsafe {
                (self.prepare_hdr)(
                    self.hout,
                    &mut buf.header,
                    std::mem::size_of::<WaveHdr>() as u32,
                )
            } != 0
            {
                return false;
            }
            buf.prepared = true;
            if unsafe {
                (self.wave_write)(
                    self.hout,
                    &mut buf.header,
                    std::mem::size_of::<WaveHdr>() as u32,
                )
            } != 0
            {
                return false;
            }
            buf.in_use = true;
            self.next = idx;
        }
        true
    }
}

#[cfg(windows)]
impl Drop for WaveOutDevice {
    fn drop(&mut self) {
        unsafe {
            (self.reset_fn)(self.hout);
            for buf in &mut self.buffers {
                if buf.prepared {
                    (self.unprepare_hdr)(
                        self.hout,
                        &mut buf.header,
                        std::mem::size_of::<WaveHdr>() as u32,
                    );
                }
            }
            (self.close_fn)(self.hout);
        }
        let _ = &self.lib;
    }
}

// --- Fallback: pipe raw PCM into an installed player binary, if any.

struct SubprocessDevice {
    child: Child,
    stdin: std::process::ChildStdin,
}

impl SubprocessDevice {
    fn open(rate: u32) -> Option<Self> {
        let (prog, args) = find_player(rate)?;
        let mut child = Command::new(&prog)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let stdin = child.stdin.take()?;
        Some(Self { child, stdin })
    }
}

impl PcmDevice for SubprocessDevice {
    fn write_pcm(&mut self, samples: &[i16], _stop: &AtomicBool) -> bool {
        self.stdin.write_all(&scaled_bytes(samples)).is_ok()
    }
}

impl Drop for SubprocessDevice {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Native OS audio first (plug-and-play on stock Windows/Linux), installed
/// player binaries as a last resort. Called inside the writer thread.
fn open_device(rate: u32) -> Option<Box<dyn PcmDevice>> {
    #[cfg(target_os = "linux")]
    if let Some(dev) = AlsaDevice::open(rate) {
        return Some(Box::new(dev));
    }
    #[cfg(windows)]
    if let Some(dev) = WaveOutDevice::open(rate) {
        return Some(Box::new(dev));
    }
    SubprocessDevice::open(rate).map(|dev| Box::new(dev) as Box<dyn PcmDevice>)
}

/// Start the intro flourish into the looping theme at `volume` (0..=1).
/// No-op while already playing (or while the writer is still running);
/// silent no-op when no audio path is available at all.
pub fn play_theme(volume: f32) {
    let mut guard = lock_player();
    if let Some(player) = guard.as_mut() {
        let finished = player
            .writer
            .as_ref()
            .map(|w| w.is_finished())
            .unwrap_or(true);
        if !finished {
            return;
        }
        let mut old = guard.take().unwrap();
        if let Some(w) = old.writer.take() {
            let _ = w.join();
        }
    }
    VOLUME_X255.store((volume.clamp(0.0, 1.0) * 255.0) as u32, Ordering::Relaxed);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let writer = std::thread::Builder::new()
        .name("pirate-theme".into())
        .spawn(move || {
            let (rate, intro) = wav_pcm(INTRO_BYTES);
            let (_, theme) = wav_pcm(THEME_BYTES);
            let Some(mut dev) = open_device(rate) else {
                return;
            };
            if !stream_scaled(&mut *dev, intro, &stop_thread) {
                return;
            }
            loop {
                if stop_thread.load(Ordering::Relaxed) {
                    return;
                }
                if !stream_scaled(&mut *dev, theme, &stop_thread) {
                    return;
                }
            }
        })
        .ok();
    *guard = Some(Player { stop, writer });
}

pub fn set_volume(volume: f32) {
    VOLUME_X255.store((volume.clamp(0.0, 1.0) * 255.0) as u32, Ordering::Relaxed);
}

/// Stop playback and join the writer thread (device teardown happens there).
pub fn stop_theme() {
    let mut guard = lock_player();
    if let Some(mut player) = guard.take() {
        player.stop.store(true, Ordering::Relaxed);
        if let Some(writer) = player.writer.take() {
            let _ = writer.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping_covers_the_table() {
        assert_eq!(
            status_message("Processing…", true),
            "Scrubbing the decks... patching the cargo..."
        );
        assert_eq!(
            status_message("Done — 3 file(s) patched", false),
            "Arrr! The treasure has been patched!"
        );
        assert_eq!(
            status_message("Error: add at least one file", false),
            "The captain cannot sail without a map!"
        );
        assert_eq!(
            status_message("Inspect failed: not a .logic file", false),
            "This be no treasure map, matey!"
        );
        assert_eq!(
            status_message("Verify failed: something broke", false),
            "Blimey! The Kraken ate the input file!"
        );
        assert_eq!(
            status_message("Cancelled by user", false),
            "Abandon ship! Operation aborted!"
        );
        assert_eq!(status_message("Ready", false), "Ready to plunder, Captain!");
        // Unrelated text passes through untouched.
        assert_eq!(
            status_message("Inspected: whatever", false),
            "Inspected: whatever"
        );
    }

    #[test]
    fn audio_controls_do_not_panic() {
        // Exercises the spawn/write/kill lifecycle when a player exists;
        // a silent no-op when none does. Must never panic or hang.
        play_theme(0.5);
        set_volume(0.3);
        std::thread::sleep(std::time::Duration::from_millis(150));
        stop_theme();
        set_volume(0.9);
        stop_theme();
    }

    #[test]
    fn pixel_maps_are_rectangular() {
        for (name, map) in [
            ("SKULL", SKULL),
            ("SWORDS", SWORDS),
            ("SHIP", SHIP),
            ("CHEST_LID", CHEST_LID),
            ("CHEST_COINS", CHEST_COINS),
            ("CHEST_BASE", CHEST_BASE),
            ("PARROT_A", PARROT_A),
            ("PARROT_B", PARROT_B),
        ] {
            let widths: Vec<usize> = map.iter().map(|r| r.chars().count()).collect();
            assert!(
                widths.windows(2).all(|w| w[0] == w[1]),
                "{name} rows differ in width: {widths:?}"
            );
        }
    }
}
