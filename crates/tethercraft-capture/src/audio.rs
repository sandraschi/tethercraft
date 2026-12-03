//! Windows WASAPI live system audio: loopback capture (host) and speaker
//! playback (controller).
//!
//! Captures the default render endpoint in shared loopback mode, converts to
//! 16-bit signed LE PCM (mono or stereo), and delivers bounded chunks so audio
//! never builds unbounded latency. Playback uses `AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM`
//! so Windows handles sample-rate/format conversion to any local sound device.
#![allow(unsafe_code)]

use std::ptr;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::Duration;

use tethercraft_core::TetherError;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};

const WAVE_FORMAT_PCM_TAG: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;
const AUDCLNT_BUFFERFLAGS_SILENT_FLAG: u32 = 0x2;
const AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY_FLAG: u32 = 0x0800_0000;

/// One captured or playable audio chunk: 16-bit signed LE PCM.
#[derive(Debug, Clone)]
pub struct AudioChunk {
    pub sample_rate: u32,
    pub channels: u8,
    pub pcm16_le: Vec<u8>,
}

/// Persistent WASAPI loopback capture stream on the default Windows audio output.
pub struct AudioCaptureStream {
    rx: mpsc::Receiver<AudioChunk>,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl AudioCaptureStream {
    pub fn start() -> Result<Self, TetherError> {
        let (tx, rx) = mpsc::sync_channel::<AudioChunk>(8);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();

        let handle = std::thread::spawn(move || {
            run_capture_loop(tx, ready_tx, stop_bg);
        });

        match ready_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => Ok(Self {
                rx,
                stop,
                handle: Some(handle),
            }),
            Ok(Err(e)) => {
                stop.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(TetherError::Invalid(format!("wasapi capture: {e}")))
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(TetherError::Invalid(
                    "wasapi capture init timed out".to_string(),
                ))
            }
        }
    }

    /// Non-blocking drain of the next ready PCM16 chunk, if any.
    pub fn try_recv(&self) -> Option<AudioChunk> {
        self.rx.try_recv().ok()
    }
}

impl Drop for AudioCaptureStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn run_capture_loop(
    tx: mpsc::SyncSender<AudioChunk>,
    ready: mpsc::SyncSender<Result<(), String>>,
    stop: Arc<AtomicBool>,
) {
    // SAFETY: Initializing multithreaded COM and WASAPI loopback on this
    // dedicated capture thread; `mix_fmt` is freed with `CoTaskMemFree`.
    let init: Result<(IAudioClient, IAudioCaptureClient, u32, u16, u16, bool), String> = (|| {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| format!("enumerator: {e}"))?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| format!("default endpoint: {e}"))?;
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| format!("activate client: {e}"))?;
            let mix_ptr = client
                .GetMixFormat()
                .map_err(|e| format!("mix format: {e}"))?;
            let fmt = *mix_ptr;
            let sample_rate = fmt.nSamplesPerSec;
            let channels = fmt.nChannels;
            let bits = fmt.wBitsPerSample;
            let is_float = fmt.wFormatTag == WAVE_FORMAT_IEEE_FLOAT_TAG
                || (fmt.wFormatTag == WAVE_FORMAT_EXTENSIBLE_TAG && bits == 32);

            let init_res = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                400_000, // 40 ms buffer in 100-ns units
                0,
                mix_ptr,
                None,
            );
            CoTaskMemFree(Some(mix_ptr.cast()));
            init_res.map_err(|e| format!("initialize loopback: {e}"))?;

            let capture: IAudioCaptureClient = client
                .GetService()
                .map_err(|e| format!("capture service: {e}"))?;
            client.Start().map_err(|e| format!("start: {e}"))?;
            Ok((client, capture, sample_rate, channels, bits, is_float))
        }
    })();

    let (client, capture, sample_rate, in_channels, bits, is_float) = match init {
        Ok(v) => {
            let _ = ready.send(Ok(()));
            v
        }
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };

    let out_channels: u8 = if in_channels >= 2 { 2 } else { 1 };

    while !stop.load(Ordering::Relaxed) {
        // SAFETY: Polling WASAPI packet buffers on our thread-owned `IAudioCaptureClient`.
        let got_any = unsafe {
            let mut any = false;
            loop {
                let pkt_len = match capture.GetNextPacketSize() {
                    Ok(n) => n,
                    Err(_) => break,
                };
                if pkt_len == 0 {
                    break;
                }
                let mut data_ptr: *mut u8 = ptr::null_mut();
                let mut num_frames: u32 = 0;
                let mut flags: u32 = 0;
                if capture
                    .GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
                    .is_err()
                {
                    break;
                }
                any = true;
                if num_frames > 0 {
                    let pcm16 =
                        if (flags & AUDCLNT_BUFFERFLAGS_SILENT_FLAG) != 0 || data_ptr.is_null() {
                            vec![0u8; num_frames as usize * usize::from(out_channels) * 2]
                        } else {
                            let bytes_per_frame = usize::from(in_channels) * usize::from(bits / 8);
                            let raw_len = num_frames as usize * bytes_per_frame;
                            let slice = std::slice::from_raw_parts(data_ptr, raw_len);
                            convert_to_pcm16(slice, in_channels, bits, is_float, out_channels)
                        };
                    let _ = tx.try_send(AudioChunk {
                        sample_rate,
                        channels: out_channels,
                        pcm16_le: pcm16,
                    });
                }
                let _ = capture.ReleaseBuffer(num_frames);
            }
            any
        };
        if !got_any {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    // SAFETY: Stopping our owned `IAudioClient` before exiting thread.
    unsafe {
        let _ = client.Stop();
    }
}

/// Convert raw WASAPI float32 or PCM16 interleaved samples into 16-bit signed LE PCM
/// (1 or 2 channels).
pub fn convert_to_pcm16(
    raw: &[u8],
    in_channels: u16,
    bits: u16,
    is_float: bool,
    out_channels: u8,
) -> Vec<u8> {
    let in_ch = usize::from(in_channels.max(1));
    let out_ch = usize::from(out_channels.clamp(1, 2));
    if is_float && bits == 32 {
        let frame_bytes = in_ch * 4;
        let frames = raw.len() / frame_bytes;
        let mut out = Vec::with_capacity(frames * out_ch * 2);
        for f in 0..frames {
            let base = f * frame_bytes;
            for c in 0..out_ch {
                let src_c = c.min(in_ch - 1);
                let off = base + src_c * 4;
                let sample =
                    f32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
                let clamped = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                out.extend_from_slice(&clamped.to_le_bytes());
            }
        }
        out
    } else if bits == 16 {
        let frame_bytes = in_ch * 2;
        let frames = raw.len() / frame_bytes;
        let mut out = Vec::with_capacity(frames * out_ch * 2);
        for f in 0..frames {
            let base = f * frame_bytes;
            for c in 0..out_ch {
                let src_c = c.min(in_ch - 1);
                let off = base + src_c * 2;
                out.push(raw[off]);
                out.push(raw[off + 1]);
            }
        }
        out
    } else {
        Vec::new()
    }
}

/// Controller-side WASAPI speaker playback stream.
/// Lazily configures itself on the first `AudioChunk` received using
/// `AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM`.
pub struct AudioPlaybackStream {
    tx: mpsc::SyncSender<AudioChunk>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl AudioPlaybackStream {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::sync_channel::<AudioChunk>(16);
        let handle = std::thread::spawn(move || {
            run_playback_loop(rx);
        });
        Self {
            tx,
            handle: Some(handle),
        }
    }

    /// Enqueue a PCM16 chunk for playback (drops if speaker queue is full).
    pub fn push(&self, chunk: AudioChunk) {
        let _ = self.tx.try_send(chunk);
    }
}

impl Drop for AudioPlaybackStream {
    fn drop(&mut self) {
        // Closing `tx` ends the playback thread loop cleanly.
        let (dummy_tx, _) = mpsc::sync_channel(1);
        let old = std::mem::replace(&mut self.tx, dummy_tx);
        drop(old);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn run_playback_loop(rx: mpsc::Receiver<AudioChunk>) {
    let first = match rx.recv() {
        Ok(c) => c,
        Err(_) => return,
    };
    let rate = first.sample_rate;
    let channels = first.channels.clamp(1, 2);

    // SAFETY: Initializing multithreaded COM and shared-mode WASAPI render client
    // with `AUTOCONVERTPCM` on this dedicated playback thread.
    let init: Result<(IAudioClient, IAudioRenderClient, u32), String> = (|| {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| format!("enumerator: {e}"))?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| format!("endpoint: {e}"))?;
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| format!("activate: {e}"))?;
            let block_align = u16::from(channels) * 2;
            let fmt = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM_TAG,
                nChannels: u16::from(channels),
                nSamplesPerSec: rate,
                nAvgBytesPerSec: rate * u32::from(block_align),
                nBlockAlign: block_align,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY_FLAG,
                    1_000_000, // 100 ms buffer
                    0,
                    &fmt,
                    None,
                )
                .map_err(|e| format!("init render: {e}"))?;
            let buf_frames = client
                .GetBufferSize()
                .map_err(|e| format!("buf size: {e}"))?;
            let render: IAudioRenderClient = client
                .GetService()
                .map_err(|e| format!("render service: {e}"))?;
            client.Start().map_err(|e| format!("start: {e}"))?;
            Ok((client, render, buf_frames))
        }
    })();

    let (client, render, buf_frames) = match init {
        Ok(v) => v,
        Err(_) => return,
    };

    let frame_bytes = usize::from(channels) * 2;
    let write_chunk = |chunk: &AudioChunk| {
        if chunk.sample_rate != rate || chunk.channels != channels || frame_bytes == 0 {
            return;
        }
        let mut offset = 0usize;
        while offset + frame_bytes <= chunk.pcm16_le.len() {
            // SAFETY: Querying padding and writing PCM16 bytes into our thread-owned
            // `IAudioRenderClient` buffer within `avail_frames`.
            let written = unsafe {
                let padding = client.GetCurrentPadding().unwrap_or(buf_frames);
                let avail = buf_frames.saturating_sub(padding);
                let want = ((chunk.pcm16_le.len() - offset) / frame_bytes) as u32;
                let to_write = avail.min(want);
                if to_write == 0 {
                    0
                } else if let Ok(dst) = render.GetBuffer(to_write) {
                    let bytes = to_write as usize * frame_bytes;
                    ptr::copy_nonoverlapping(chunk.pcm16_le.as_ptr().add(offset), dst, bytes);
                    let _ = render.ReleaseBuffer(to_write, 0);
                    bytes
                } else {
                    0
                }
            };
            if written == 0 {
                std::thread::sleep(Duration::from_millis(5));
            } else {
                offset += written;
            }
        }
    };

    write_chunk(&first);
    while let Ok(chunk) = rx.recv() {
        write_chunk(&chunk);
    }

    // SAFETY: Stopping our owned `IAudioClient` before exiting thread.
    unsafe {
        let _ = client.Stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_float32_to_pcm16_stereo() {
        let mut raw = Vec::new();
        for s in [0.0f32, 1.0, -1.0, 0.5] {
            raw.extend_from_slice(&s.to_le_bytes());
        }
        let out = convert_to_pcm16(&raw, 2, 32, true, 2);
        assert!(out.len() == 8);
        let s0 = i16::from_le_bytes([out[0], out[1]]);
        let s1 = i16::from_le_bytes([out[2], out[3]]);
        let s2 = i16::from_le_bytes([out[4], out[5]]);
        assert!(s0 == 0);
        assert!(s1 == 32767);
        assert!(s2 == -32767);
    }

    #[test]
    fn wasapi_loopback_starts_cleanly_or_fails_honestly() {
        // On Goliath (has an audio endpoint) this initializes WASAPI loopback
        // cleanly and shuts down on drop; on a headless runner without audio
        // it returns an error without panicking.
        let _ = AudioCaptureStream::start();
    }
}
