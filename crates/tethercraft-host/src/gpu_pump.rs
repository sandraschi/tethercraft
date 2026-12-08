//! Zero-copy Windows GPU capture -> encode pump (`WgcGpuStream` -> `MftD3d11Encoder`).
//!
//! Keeps 1080p/4K desktop frames entirely in GPU VRAM from Windows Graphics
//! Capture through D3D11 VideoProcessor (BGRA8 -> NV12) into the hardware H.264
//! MFT (NVENC/AMF/QSV). Automatically signals fallback if the GPU driver rejects
//! zero-copy initialization or encoding.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use tethercraft_capture::wgc::WgcGpuStream;
use tethercraft_codec::mft_d3d11::MftD3d11Encoder;
use tethercraft_core::TetherError;

/// Active zero-copy GPU capture + hardware H.264 encode pipeline.
pub struct ZeroCopyPump {
    _stream: WgcGpuStream,
    rx: mpsc::Receiver<(u32, u32, Vec<u8>)>,
    failed: Arc<AtomicBool>,
}

impl ZeroCopyPump {
    pub fn start(
        monitor_id: Option<u32>,
        target_fps: Arc<AtomicU32>,
        target_bitrate_kbps: Arc<AtomicU32>,
        mask: Arc<AtomicBool>,
    ) -> Result<Self, TetherError> {
        let (tx, rx) = mpsc::sync_channel::<(u32, u32, Vec<u8>)>(2);
        let failed = Arc::new(AtomicBool::new(false));
        let failed_cb = failed.clone();
        let mut enc: Option<MftD3d11Encoder> = None;
        let mut enc_cfg = (0u32, 0u32, 0u32, 0u32); // (w, h, fps, bitrate_kbps)
        let mut last_sent = Instant::now() - Duration::from_secs(1);

        let stream = WgcGpuStream::start_monitor(
            monitor_id,
            Box::new(move |w, h, tex_ptr| {
                if failed_cb.load(Ordering::Relaxed) || mask.load(Ordering::Relaxed) {
                    return;
                }
                let fps_u32 = target_fps.load(Ordering::Relaxed).clamp(1, 120);
                let bitrate_kbps = target_bitrate_kbps
                    .load(Ordering::Relaxed)
                    .clamp(500, 50_000);
                let per_frame = Duration::from_micros(1_000_000 / u64::from(fps_u32))
                    .max(Duration::from_millis(4));
                if last_sent.elapsed() < per_frame {
                    return;
                }
                let want_cfg = (w, h, fps_u32, bitrate_kbps);
                if enc.is_none() || enc_cfg != want_cfg {
                    // SAFETY: `tex_ptr` is a live COM `ID3D11Texture2D*` provided
                    // synchronously by `WgcGpuStream::on_frame_arrived`.
                    match unsafe {
                        MftD3d11Encoder::from_raw_texture_device(
                            tex_ptr,
                            w,
                            h,
                            fps_u32 as u8,
                            bitrate_kbps.saturating_mul(1000),
                        )
                    } {
                        Ok(e) => {
                            enc = Some(e);
                            enc_cfg = want_cfg;
                        }
                        Err(_) => {
                            failed_cb.store(true, Ordering::Relaxed);
                            return;
                        }
                    }
                }
                if let Some(e) = enc.as_mut() {
                    // SAFETY: `tex_ptr` is valid on the same `ID3D11Device` for
                    // the duration of this WGC callback.
                    match unsafe { e.encode_raw_bgra_texture(tex_ptr) } {
                        Ok(nal) if !nal.is_empty() => {
                            last_sent = Instant::now();
                            let _ = tx.try_send((w, h, nal));
                        }
                        Ok(_) => {}
                        Err(_) => {
                            failed_cb.store(true, Ordering::Relaxed);
                        }
                    }
                }
            }),
        )?;

        Ok(Self {
            _stream: stream,
            rx,
            failed,
        })
    }

    pub fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    pub fn recv_timeout(
        &self,
        timeout: Duration,
    ) -> Result<Option<(u32, u32, Vec<u8>)>, TetherError> {
        match self.rx.recv_timeout(timeout) {
            Ok(pkt) => Ok(Some(pkt)),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(TetherError::Invalid("gpu pump channel closed".to_string()))
            }
        }
    }
}
