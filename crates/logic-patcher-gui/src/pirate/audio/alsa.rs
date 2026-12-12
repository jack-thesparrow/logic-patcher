//! ALSA playback via runtime-dlopen'd libasound (Linux).
//!
//! Primary path is `snd_pcm_mmap_writei` with `snd_pcm_writei`
//! fallback; see `write_pcm` for why hand-driven mmap_begin/commit
//! and bare writei fail on PipeWire-plugin devices.

#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
use super::*;
#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
use std::ffi::{CString, c_char, c_int, c_uint};
#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
use std::sync::atomic::Ordering;

#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
pub(super) fn audio_debug_enabled() -> bool {
    static DEBUG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DEBUG.get_or_init(|| std::env::var_os("LOGIC_PATCHER_AUDIO_DEBUG").is_some())
}

#[cfg(all(feature = "pirate-audio", target_os = "linux"))]
pub(super) struct AlsaDevice {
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
    pub(super) fn open(rate: u32) -> Option<Self> {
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
