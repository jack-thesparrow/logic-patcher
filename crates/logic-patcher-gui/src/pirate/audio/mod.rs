//! Chiptune playback: singleton player streaming PCM into a native
//! OS audio device (ALSA on Linux, WinMM on Windows), loaded at
//! runtime via dlopen behind the default-on `pirate-audio` feature.
//! With the feature off everything here is a silent no-op.

// The only unsafe code in the GUI crate: dlopen'd OS audio FFI (ALSA on
// Linux, WinMM on Windows) with SAFETY notes at each block. Scoped to
// this module subtree and to the `pirate-audio` feature; the rest of
// the crate inherits the workspace `deny`.
#![allow(unsafe_code)]

mod alsa;
mod winmm;

#[cfg(feature = "pirate-audio")]
use std::sync::atomic::{AtomicBool, Ordering};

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
const INTRO_BYTES: &[u8] = include_bytes!("../../../assets/pirate-intro.wav");
#[cfg(feature = "pirate-audio")]
const THEME_BYTES: &[u8] = include_bytes!("../../../assets/pirate-theme.wav");

#[cfg(all(feature = "pirate-audio", any(target_os = "linux", windows)))]
use std::ffi::c_void;
#[cfg(feature = "pirate-audio")]
use std::sync::Arc;
#[cfg(feature = "pirate-audio")]
use std::sync::Mutex;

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

/// The native OS audio device (ALSA on Linux, WinMM on Windows), loaded
/// at runtime via dlopen. No external player binaries are ever spawned,
/// and platforms with neither API get silence. Called inside the writer
/// thread.
#[cfg(feature = "pirate-audio")]
fn open_device(rate: u32) -> Option<Box<dyn PcmDevice>> {
    #[cfg(target_os = "linux")]
    if let Some(dev) = alsa::AlsaDevice::open(rate) {
        return Some(Box::new(dev));
    } else if alsa::audio_debug_enabled() {
        eprintln!("alsa: no output device opened (libasound missing or device unavailable)");
    }
    #[cfg(windows)]
    if let Some(dev) = winmm::WaveOutDevice::open(rate) {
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
}
