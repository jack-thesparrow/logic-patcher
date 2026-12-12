//! Hidden pirate easter egg: pixel-art maps, phrases, presentation-layer
//! status mapping, and the chiptune player. Entirely cosmetic — nothing
//! here touches patching, state, or the core engine. Pirate Mode shows
//! either in the About window where it was unlocked, or in its own
//! standalone window when opened via the hidden shortcut (see
//! `engage`); audio only ever starts from an explicit unlock action in
//! one of those windows.

// The only unsafe code in the GUI crate: dlopen'd OS audio FFI (ALSA on
// Linux, WinMM on Windows) with SAFETY notes at each block. Scoped to
// this module and to the default-on `pirate-audio` feature; the rest of
// the crate inherits the workspace `deny`. With the feature off this
// module is pure safe rendering code and the audio entry points are
// no-ops.
#![allow(unsafe_code)]

use crate::state::StatusKind;
use gpui::{Div, ParentElement, Rgba, Styled, div, px, rgb};
#[cfg(feature = "pirate-audio")]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

/// How many windows currently have Pirate Mode engaged. Playback is a
/// singleton, so the theme and the main window's pirate status text stay
/// on while *any* engaged window is open and only turn off when the last
/// one disengages — closing an unrelated window can never silence a
/// Pirate window that is still on screen (or vice versa).
static ENGAGED_VIEWS: AtomicUsize = AtomicUsize::new(0);

/// Mark one more window as showing Pirate Mode.
pub fn engage() {
    ENGAGED_VIEWS.fetch_add(1, Ordering::SeqCst);
    set_active(true);
}

/// Mark one engaged window as done. When the last one disengages, Pirate
/// Mode deactivates and the chiptune stops. Saturates at zero so a stray
/// extra call can neither underflow nor stop a fresh playback.
pub fn disengage() {
    loop {
        let current = ENGAGED_VIEWS.load(Ordering::SeqCst);
        if current == 0 {
            return;
        }
        if ENGAGED_VIEWS
            .compare_exchange_weak(current, current - 1, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            if current == 1 {
                set_active(false);
                stop_theme();
            }
            return;
        }
    }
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

pub fn version_treasure() -> String {
    format!(
        "TREASURE FOUND: VERSION {} — PRICELESS, LIKE ALL GOOD BUGS.",
        env!("CARGO_PKG_VERSION")
    )
}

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

/// Map a status to its Pirate Mode presentation variant by matching on
/// the typed `StatusKind` — never on the status wording, so rewording a
/// status string cannot silently change Pirate Mode behaviour.
/// `current` is passed through untouched for kinds with no pirate line.
pub fn status_message(kind: StatusKind, current: &str, running: bool) -> String {
    if running {
        return "Scrubbing the decks... patching the cargo...".into();
    }
    match kind {
        StatusKind::Cancelled => "Abandon ship! Operation aborted!".into(),
        StatusKind::InvalidInput => "The captain cannot sail without a map!".into(),
        StatusKind::InvalidFile => "This be no treasure map, matey!".into(),
        StatusKind::Error => "Blimey! The Kraken ate the input file!".into(),
        StatusKind::Done => "Arrr! The treasure has been patched!".into(),
        StatusKind::Verified => "Arrr! The treasure be genuine!".into(),
        StatusKind::Ready => "Ready to plunder, Captain!".into(),
        StatusKind::Running | StatusKind::Info => current.to_string(),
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
// Chiptune playback (feature `pirate-audio`, on by default). Original
// synthesized loop + intro flourish, generated offline (see
// scripts/gen_pirate_theme.py). PCM is streamed by a writer thread
// straight into the OS audio API loaded at runtime via dlopen (ALSA on
// Linux, WinMM waveOut on Windows) — no system packages, no dev headers,
// and no external player binaries: nothing is ever spawned. On platforms
// with neither native API the theme is silent. Volume is applied in
// software so it tracks slider drags smoothly. Playback is a singleton;
// stopping signals the writer thread, which tears its device down on the
// way out.
// ---------------------------------------------------------------------------

#[cfg(feature = "pirate-audio")]
const INTRO_BYTES: &[u8] = include_bytes!("../assets/pirate-intro.wav");
#[cfg(feature = "pirate-audio")]
const THEME_BYTES: &[u8] = include_bytes!("../assets/pirate-theme.wav");

#[cfg(all(feature = "pirate-audio", any(target_os = "linux", windows)))]
use std::ffi::c_void;
#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
use std::ffi::{CString, c_char, c_int, c_uint};
#[cfg(feature = "pirate-audio")]
use std::sync::Arc;

#[cfg(feature = "pirate-audio")]
static VOLUME_X255: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(204);

#[cfg(feature = "pirate-audio")]
struct Player {
    stop: Arc<AtomicBool>,
    writer: Option<std::thread::JoinHandle<()>>,
}

#[cfg(feature = "pirate-audio")]
static PLAYER: Mutex<Option<Player>> = Mutex::new(None);

#[cfg(feature = "pirate-audio")]
fn lock_player() -> std::sync::MutexGuard<'static, Option<Player>> {
    PLAYER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Extract (sample_rate, PCM data) from our canonical 44-byte-header WAVs by
/// walking chunks to the `data` chunk.
#[cfg(feature = "pirate-audio")]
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

/// A realtime-paced PCM sink. Implementations are created and used inside
/// the writer thread only. `write_pcm` blocks until `samples` are accepted
/// by the device (or the device errors / `stop` is raised).
#[cfg(feature = "pirate-audio")]
trait PcmDevice {
    fn write_pcm(&mut self, samples: &[i16], stop: &AtomicBool) -> bool;
}

/// Stream WAV PCM bytes to a device, software-scaling by the live volume.
#[cfg(feature = "pirate-audio")]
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

#[cfg(all(feature = "pirate-audio", windows))]
fn scaled_bytes(samples: &[i16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

// --- ALSA (Linux): dlopen libasound.so.2, no headers or -dev package needed.

#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
fn audio_debug_enabled() -> bool {
    static DEBUG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DEBUG.get_or_init(|| std::env::var_os("LOGIC_PATCHER_AUDIO_DEBUG").is_some())
}

#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
struct AlsaDevice {
    lib: libloading::Library,
    pcm: *mut c_void,
    writei: unsafe extern "C" fn(*mut c_void, *const c_void, u64) -> isize,
    recover: unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int,
    drop_fn: unsafe extern "C" fn(*mut c_void) -> c_int,
    close_fn: unsafe extern "C" fn(*mut c_void) -> c_int,
    // `snd_pcm_mmap_writei` (the library helper aplay's `--mmap` mode
    // uses). Optional symbol: devices/libraries without it use writei.
    mmap_writei: Option<unsafe extern "C" fn(*mut c_void, *const c_void, u64) -> isize>,
    use_mmap: bool,
    first_write_logged: bool,
}

#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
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
        let buf_near: unsafe extern "C" fn(Pcm, *mut c_void, *mut u64) -> c_int =
            sym!("snd_pcm_hw_params_set_buffer_size_near");
        let period_near: unsafe extern "C" fn(Pcm, *mut c_void, *mut u64, *mut c_int) -> c_int =
            sym!("snd_pcm_hw_params_set_period_size_near");
        let writei: unsafe extern "C" fn(Pcm, *const c_void, u64) -> isize = sym!("snd_pcm_writei");
        let recover: unsafe extern "C" fn(Pcm, c_int, c_int) -> c_int = sym!("snd_pcm_recover");
        let drop_fn: unsafe extern "C" fn(Pcm) -> c_int = sym!("snd_pcm_drop");
        let close_fn: unsafe extern "C" fn(Pcm) -> c_int = sym!("snd_pcm_close");
        // Optional mmap helper: when unavailable (or when it fails at
        // runtime on this device) playback falls back to snd_pcm_writei.
        // Only symbols the playback path actually needs are resolved
        // here — debug-only getters must never gate device opening.
        macro_rules! sym_opt {
            ($name:literal) => {
                unsafe {
                    lib.get::<_>(concat!($name, "\0").as_bytes())
                        .ok()
                        .map(|s| *s)
                }
            };
        }
        let mmap_writei: Option<unsafe extern "C" fn(Pcm, *const c_void, u64) -> isize> =
            sym_opt!("snd_pcm_mmap_writei");

        let mut pcm: Pcm = std::ptr::null_mut();
        // Device override for diagnosis (e.g. LOGIC_PATCHER_AUDIO_DEVICE=hw:CARD=PCH,DEV=0).
        let device_name =
            std::env::var("LOGIC_PATCHER_AUDIO_DEVICE").unwrap_or_else(|_| "default".to_string());
        let name = CString::new(device_name).ok()?;
        // SND_PCM_STREAM_PLAYBACK = 0, mode 0 = blocking.
        if unsafe { pcm_open(&mut pcm, name.as_ptr(), 0, 0) } < 0 || pcm.is_null() {
            return None;
        }
        let mut params: *mut c_void = std::ptr::null_mut();
        let dbg = audio_debug_enabled();
        let rc_malloc = unsafe { hw_malloc(&mut params) };
        let rc_any = if rc_malloc == 0 {
            unsafe { hw_any(pcm, params) }
        } else {
            rc_malloc
        };
        // SND_PCM_ACCESS_RW_INTERLEAVED = 0, SND_PCM_FORMAT_S16_LE = 2
        let rc_access = unsafe { hw_access(pcm, params, 0) };
        let rc_format = unsafe { hw_format(pcm, params, 2) };
        let rc_channels = unsafe { hw_channels(pcm, params, 1) };
        let rc_rate = unsafe { hw_rate(pcm, params, rate, &mut 0) };
        // Explicit buffer/period sizes: on some stacks (PipeWire plugin)
        // hw_params_any leaves these unset and snd_pcm_writei then fails
        // with EINVAL even though hw_params/prepare report success.
        // _near variants adjust to the closest supported values; treat
        // failures as non-fatal (the device may still accept defaults).
        let mut buffer_frames: u64 = 8192;
        let rc_buffer = unsafe { buf_near(pcm, params, &mut buffer_frames) };
        let mut period_frames: u64 = 1024;
        let mut period_dir: c_int = 0;
        let rc_period = unsafe { period_near(pcm, params, &mut period_frames, &mut period_dir) };
        let rc_params = unsafe { hw_params(pcm, params) };
        let rc_prepare = unsafe { prepare(pcm) };
        if dbg {
            eprintln!(
                "alsa open: malloc={rc_malloc} any={rc_any} access={rc_access} \
                 format={rc_format} channels={rc_channels} rate={rc_rate} \
                 buffer={rc_buffer}({buffer_frames}) period={rc_period}({period_frames}) \
                 params={rc_params} prepare={rc_prepare} rate_req={rate} \
                 mmap_writei={}",
                mmap_writei.is_some()
            );
        }
        // NOTE: snd_pcm_hw_params_any can return a positive value on some
        // stacks (e.g. the PipeWire ALSA plugin returns 1) while still
        // having filled in the params — treat any non-negative as success,
        // like the rate call below. Requiring == 0 here made device open
        // fail silently and the theme never play on such systems.
        let ok = rc_malloc == 0
            && rc_any >= 0
            && rc_access == 0
            && rc_format == 0
            && rc_channels == 0
            && rc_rate >= 0
            && rc_params == 0
            && rc_prepare == 0;
        if !params.is_null() {
            unsafe { hw_free(params) };
        }
        if !ok {
            unsafe { close_fn(pcm) };
            return None;
        }
        let use_mmap = mmap_writei.is_some();
        Some(Self {
            lib,
            pcm,
            writei,
            recover,
            drop_fn,
            close_fn,
            mmap_writei,
            use_mmap,
            first_write_logged: false,
        })
    }
}

#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
impl PcmDevice for AlsaDevice {
    /// Primary path is `snd_pcm_mmap_writei` — the alsa-lib helper that
    /// does begin/copy/commit internally (what `aplay --mmap` uses).
    /// Driving `snd_pcm_mmap_begin`/`commit` by hand is *not* equivalent
    /// on plugin devices: the PipeWire ALSA plugin reports a size of 0
    /// from a hand-driven `mmap_begin` forever (device stuck PREPARED),
    /// and its `snd_pcm_writei` returns -EINVAL — both verified against
    /// the running stack. `mmap_writei` paces in real time, starts the
    /// device, and works there; where a device has no mmap at all it
    /// fails and we fall back to `snd_pcm_writei` for good.
    fn write_pcm(&mut self, samples: &[i16], stop: &AtomicBool) -> bool {
        let mut done = 0usize;
        let mut zero_streak = 0u32;
        while done < samples.len() {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            let remaining = (samples.len() - done) as u64;
            let ptr = unsafe { samples.as_ptr().add(done) as *const c_void };
            if self.use_mmap {
                let Some(mmap_writei) = self.mmap_writei else {
                    self.use_mmap = false;
                    continue;
                };
                let written = unsafe { mmap_writei(self.pcm, ptr, remaining) };
                if written > 0 {
                    done += written as usize;
                    zero_streak = 0;
                    if !self.first_write_logged {
                        self.first_write_logged = true;
                        if audio_debug_enabled() {
                            eprintln!("alsa: snd_pcm_mmap_writei accepted {written} frames");
                        }
                    }
                    continue;
                }
                if written == 0 {
                    // Blocking mmap_writei should not return 0; don't spin.
                    zero_streak += 1;
                    if zero_streak >= 3 {
                        self.use_mmap = false;
                    }
                    continue;
                }
                // Negative: xrun (-EPIPE) & friends are recoverable and
                // mmap_writei is retried after re-preparing. Anything
                // recover cannot fix (e.g. -EINVAL on stacks without
                // mmap) switches this device to writei permanently.
                if unsafe { (self.recover)(self.pcm, written as c_int, 0) } == 0 {
                    continue;
                }
                if audio_debug_enabled() {
                    eprintln!(
                        "alsa: snd_pcm_mmap_writei -> {written}; falling back to snd_pcm_writei"
                    );
                }
                self.use_mmap = false;
                continue;
            }
            let written = unsafe { (self.writei)(self.pcm, ptr, remaining) };
            if written == remaining as isize {
                if !self.first_write_logged {
                    self.first_write_logged = true;
                    if audio_debug_enabled() {
                        eprintln!("alsa: snd_pcm_writei accepted {written} frames");
                    }
                }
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

#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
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

#[cfg(all(feature = "pirate-audio", windows))]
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

#[cfg(all(feature = "pirate-audio", windows))]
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

#[cfg(all(feature = "pirate-audio", windows))]
struct WaveOutBuffer {
    header: WaveHdr,
    data: Vec<u8>,
    prepared: bool,
    in_use: bool,
}

#[cfg(all(feature = "pirate-audio", windows))]
struct WaveOutDevice {
    lib: libloading::Library,
    hout: *mut c_void,
    buffers: Vec<WaveOutBuffer>,
    next: usize,
    prepare_hdr: unsafe extern "C" fn(*mut c_void, *mut WaveHdr, u32) -> u32,
    unprepare_hdr: unsafe extern "C" fn(*mut c_void, *mut WaveHdr, u32) -> u32,
    wave_write: unsafe extern "C" fn(*mut c_void, *mut WaveHdr, u32) -> u32,
    reset_fn: unsafe extern "C" fn(*mut c_void) -> u32,
    close_fn: unsafe extern "C" fn(*mut c_void) -> u32,
}

#[cfg(all(feature = "pirate-audio", windows))]
const WHDR_DONE: u32 = 0x0000_0001;
#[cfg(all(feature = "pirate-audio", windows))]
const WAVE_FORMAT_PCM: u16 = 0x0001;

#[cfg(all(feature = "pirate-audio", windows))]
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
            .map(|_| WaveOutBuffer {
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

#[cfg(all(feature = "pirate-audio", windows))]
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
                for (i, buf) in self.buffers.iter().enumerate() {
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

#[cfg(all(feature = "pirate-audio", windows))]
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

/// The native OS audio device (ALSA on Linux, WinMM on Windows), loaded
/// at runtime via dlopen. No external player binaries are ever spawned,
/// and platforms with neither API get silence. Called inside the writer
/// thread.
#[cfg(feature = "pirate-audio")]
fn open_device(rate: u32) -> Option<Box<dyn PcmDevice>> {
    #[cfg(target_os = "linux")]
    if let Some(dev) = AlsaDevice::open(rate) {
        return Some(Box::new(dev));
    } else if audio_debug_enabled() {
        eprintln!("alsa: no output device opened (libasound missing or device unavailable)");
    }
    #[cfg(windows)]
    if let Some(dev) = WaveOutDevice::open(rate) {
        return Some(Box::new(dev));
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = rate;
    None
}

/// Start the intro flourish into the looping theme at `volume` (0..=1).
/// No-op while already playing (or while the writer is still running);
/// silent no-op when no audio path is available at all, and a plain
/// no-op when the `pirate-audio` feature is disabled.
#[cfg(feature = "pirate-audio")]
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

#[cfg(feature = "pirate-audio")]
pub fn set_volume(volume: f32) {
    VOLUME_X255.store((volume.clamp(0.0, 1.0) * 255.0) as u32, Ordering::Relaxed);
}

/// Stop playback and join the writer thread (device teardown happens there).
#[cfg(feature = "pirate-audio")]
pub fn stop_theme() {
    let mut guard = lock_player();
    if let Some(mut player) = guard.take() {
        player.stop.store(true, Ordering::Relaxed);
        if let Some(writer) = player.writer.take() {
            let _ = writer.join();
        }
    }
}

/// Audio entry points with the `pirate-audio` feature disabled: Pirate
/// Mode still renders its pixel art and status text, just silently.
#[cfg(not(feature = "pirate-audio"))]
pub fn play_theme(_volume: f32) {}

#[cfg(not(feature = "pirate-audio"))]
pub fn set_volume(_volume: f32) {}

#[cfg(not(feature = "pirate-audio"))]
pub fn stop_theme() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping_covers_the_table() {
        assert_eq!(
            status_message(StatusKind::Running, "Processing…", true),
            "Scrubbing the decks... patching the cargo..."
        );
        assert_eq!(
            status_message(StatusKind::Done, "Done — 3 file(s) patched", false),
            "Arrr! The treasure has been patched!"
        );
        assert_eq!(
            status_message(
                StatusKind::InvalidInput,
                "Error: add at least one file",
                false
            ),
            "The captain cannot sail without a map!"
        );
        assert_eq!(
            status_message(
                StatusKind::InvalidFile,
                "Inspect failed: not a .logic file",
                false
            ),
            "This be no treasure map, matey!"
        );
        assert_eq!(
            status_message(StatusKind::Error, "Verify failed: something broke", false),
            "Blimey! The Kraken ate the input file!"
        );
        assert_eq!(
            status_message(StatusKind::Cancelled, "Cancelled by user", false),
            "Abandon ship! Operation aborted!"
        );
        assert_eq!(
            status_message(StatusKind::Verified, "Verified: a.logic", false),
            "Arrr! The treasure be genuine!"
        );
        assert_eq!(
            status_message(StatusKind::Ready, "Ready", false),
            "Ready to plunder, Captain!"
        );
        // Info text passes through untouched.
        assert_eq!(
            status_message(StatusKind::Info, "Inspected: whatever", false),
            "Inspected: whatever"
        );
    }

    #[test]
    fn audio_controls_do_not_panic() {
        // Exercises the writer-thread lifecycle when a native audio
        // device is available; a silent no-op otherwise (including with
        // the pirate-audio feature disabled). Must never panic or hang.
        play_theme(0.5);
        set_volume(0.3);
        std::thread::sleep(std::time::Duration::from_millis(150));
        stop_theme();
        set_volume(0.9);
        stop_theme();
    }

    #[test]
    fn engage_disengage_keeps_mode_until_last_view_leaves() {
        engage();
        engage();
        assert!(is_active());
        disengage();
        // One engaged view remains: mode (and playback) must stay on.
        assert!(is_active());
        disengage();
        assert!(!is_active());
        // Saturating: an extra disengage neither panics nor goes negative.
        disengage();
        assert!(!is_active());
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
