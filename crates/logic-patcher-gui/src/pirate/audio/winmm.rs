//! WinMM waveOut playback via runtime-dlopen'd winmm.dll (Windows).

#[cfg(all(feature = "pirate-audio", windows))]
use super::*;
#[cfg(all(feature = "pirate-audio", windows))]
use std::sync::atomic::Ordering;

#[cfg(all(feature = "pirate-audio", windows))]
fn scaled_bytes(samples: &[i16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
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
pub(super) struct WaveOutDevice {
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
    pub(super) fn open(rate: u32) -> Option<Self> {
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
