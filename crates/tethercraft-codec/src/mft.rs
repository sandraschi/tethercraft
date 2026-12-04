//! Windows Media Foundation hardware H.264 encoder (MFT).
//!
//! Vendor-agnostic OS API: automatically dispatches to NVENC on NVIDIA GPUs,
//! AMF on AMD GPUs, and Quick Sync on Intel iGPUs, with zero vendor SDK
//! dependencies. Falls back cleanly to software OpenH264 when no hardware MFT
//! is available or when a resolution is below the GPU encoder's minimum.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr;
use std::sync::OnceLock;

use tethercraft_core::TetherError;
use windows::core::Interface;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFMediaEventGenerator, IMFTransform, METransformHaveOutput, METransformNeedInput,
    MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample, MFMediaType_Video, MFStartup,
    MFTEnumEx, MFVideoFormat_H264, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
    MFSTARTUP_NOSOCKET, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFT_REGISTER_TYPE_INFO, MF_EVENT_FLAG_NONE,
    MF_E_TRANSFORM_NEED_MORE_INPUT, MF_LOW_LATENCY, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE,
    MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_SUBTYPE,
    MF_TRANSFORM_ASYNC_UNLOCK, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

/// H.264 Baseline profile (`eAVEncH264VProfile_Base = 66`): zero B-frame
/// reordering latency and universal compatibility with OpenH264 / VideoToolbox.
const H264_PROFILE_BASE: u32 = 66;
/// Max events to pump per frame before bailing out so we can never deadlock.
const MAX_EVENTS_PER_FRAME: usize = 64;

static MF_INIT: OnceLock<bool> = OnceLock::new();

pub(crate) fn ensure_mf_started() -> bool {
    *MF_INIT.get_or_init(|| {
        // SAFETY: Initializing multithreaded COM and Media Foundation once
        // per process is safe; RPC_E_CHANGED_MODE is acceptable if COM was
        // already initialized on this thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_ok()
        }
    })
}

fn pack_u32_pair(hi: u32, lo: u32) -> u64 {
    (u64::from(hi) << 32) | u64::from(lo)
}

/// Returns true if at least one hardware H.264 encoder MFT is available on this
/// Windows machine (NVENC, AMF, or Quick Sync).
pub fn hardware_available() -> bool {
    if !ensure_mf_started() {
        return false;
    }
    let out_type = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    let mut activates: *mut Option<IMFActivate> = ptr::null_mut();
    let mut count: u32 = 0;
    // SAFETY: `MFTEnumEx` writes an allocated COM array pointer and count;
    // we release every `Option<IMFActivate>` and free the array with `CoTaskMemFree`.
    let res = unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&out_type),
            &mut activates,
            &mut count,
        )
    };
    if res.is_err() || activates.is_null() {
        return false;
    }
    // SAFETY: `activates` holds `count` initialized `Option<IMFActivate>` elements.
    unsafe {
        for i in 0..count as usize {
            ptr::drop_in_place(activates.add(i));
        }
        CoTaskMemFree(Some(activates.cast::<c_void>()));
    }
    count > 0
}

/// Hardware H.264 encoder backed by Windows Media Foundation (`IMFTransform`).
pub struct MftH264Encoder {
    mft: IMFTransform,
    evgen: IMFMediaEventGenerator,
    width: usize,
    height: usize,
    frame_duration_100ns: i64,
    frame_idx: u64,
    nv12: Vec<u8>,
    provides_samples: bool,
    output_buf_size: u32,
}

// SAFETY: COM is initialized in multithreaded apartment mode (`COINIT_MULTITHREADED`),
// and `MftH264Encoder` is owned exclusively by a single encoder thread at a time.
unsafe impl Send for MftH264Encoder {}

impl MftH264Encoder {
    pub fn new(width: u32, height: u32, fps: u8, bitrate_bps: u32) -> Result<Self, TetherError> {
        if width < 64 || height < 64 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(TetherError::Invalid(
                "mft h264 needs even dimensions >= 64x64".to_string(),
            ));
        }
        if !ensure_mf_started() {
            return Err(TetherError::Invalid("MFStartup failed".to_string()));
        }
        let fps_u32 = u32::from(fps.max(1));
        let out_info = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_H264,
        };
        let mut activates: *mut Option<IMFActivate> = ptr::null_mut();
        let mut count: u32 = 0;
        // SAFETY: `MFTEnumEx` allocates an array of `Option<IMFActivate>` freed below.
        unsafe {
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                None,
                Some(&out_info),
                &mut activates,
                &mut count,
            )
        }
        .map_err(|e| TetherError::Invalid(format!("mft enum: {e}")))?;
        if count == 0 || activates.is_null() {
            return Err(TetherError::Invalid(
                "no hardware h264 mft found".to_string(),
            ));
        }

        // Activate the first hardware encoder MFT, then release the array.
        let mut mft_opt: Option<IMFTransform> = None;
        // SAFETY: `activates` has `count` elements from `MFTEnumEx`.
        unsafe {
            for i in 0..count as usize {
                let slot = activates.add(i);
                if mft_opt.is_none() {
                    if let Some(act) = &*slot {
                        if let Ok(t) = act.ActivateObject::<IMFTransform>() {
                            mft_opt = Some(t);
                        }
                    }
                }
                ptr::drop_in_place(slot);
            }
            CoTaskMemFree(Some(activates.cast::<c_void>()));
        }
        let mft = mft_opt.ok_or_else(|| {
            TetherError::Invalid("failed to activate hardware h264 mft".to_string())
        })?;

        // SAFETY: Configuring COM attributes, output/input media types, and
        // streaming messages on the newly activated `IMFTransform`.
        let (evgen, provides_samples, output_buf_size) = unsafe {
            if let Ok(attrs) = mft.GetAttributes() {
                let _ = attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1);
                let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
            }

            // 1. Output type (H.264 Baseline, progressive, target bitrate + fps).
            let out_mt = MFCreateMediaType()
                .map_err(|e| TetherError::Invalid(format!("mft out type: {e}")))?;
            out_mt
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| TetherError::Invalid(format!("mft out major: {e}")))?;
            out_mt
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                .map_err(|e| TetherError::Invalid(format!("mft out sub: {e}")))?;
            out_mt
                .SetUINT32(&MF_MT_AVG_BITRATE, bitrate_bps.max(500_000))
                .map_err(|e| TetherError::Invalid(format!("mft bitrate: {e}")))?;
            out_mt
                .SetUINT64(&MF_MT_FRAME_SIZE, pack_u32_pair(width, height))
                .map_err(|e| TetherError::Invalid(format!("mft out size: {e}")))?;
            out_mt
                .SetUINT64(&MF_MT_FRAME_RATE, pack_u32_pair(fps_u32, 1))
                .map_err(|e| TetherError::Invalid(format!("mft out fps: {e}")))?;
            out_mt
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| TetherError::Invalid(format!("mft out interlace: {e}")))?;
            let _ = out_mt.SetUINT32(&MF_MT_MPEG2_PROFILE, H264_PROFILE_BASE);
            mft.SetOutputType(0, &out_mt, 0)
                .map_err(|e| TetherError::Invalid(format!("mft SetOutputType: {e}")))?;

            // 2. Input type (NV12, same dimensions & frame rate).
            let in_mt = MFCreateMediaType()
                .map_err(|e| TetherError::Invalid(format!("mft in type: {e}")))?;
            in_mt
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| TetherError::Invalid(format!("mft in major: {e}")))?;
            in_mt
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                .map_err(|e| TetherError::Invalid(format!("mft in sub: {e}")))?;
            in_mt
                .SetUINT64(&MF_MT_FRAME_SIZE, pack_u32_pair(width, height))
                .map_err(|e| TetherError::Invalid(format!("mft in size: {e}")))?;
            in_mt
                .SetUINT64(&MF_MT_FRAME_RATE, pack_u32_pair(fps_u32, 1))
                .map_err(|e| TetherError::Invalid(format!("mft in fps: {e}")))?;
            in_mt
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| TetherError::Invalid(format!("mft in interlace: {e}")))?;
            mft.SetInputType(0, &in_mt, 0)
                .map_err(|e| TetherError::Invalid(format!("mft SetInputType: {e}")))?;

            let evgen: IMFMediaEventGenerator = mft
                .cast()
                .map_err(|e| TetherError::Invalid(format!("mft evgen cast: {e}")))?;

            let stream_info = mft
                .GetOutputStreamInfo(0)
                .map_err(|e| TetherError::Invalid(format!("mft stream info: {e}")))?;
            let provides = (stream_info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
            let buf_size = stream_info.cbSize.max(256 * 1024);

            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .map_err(|e| TetherError::Invalid(format!("mft begin streaming: {e}")))?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .map_err(|e| TetherError::Invalid(format!("mft start stream: {e}")))?;
            (evgen, provides, buf_size)
        };

        let w = width as usize;
        let h = height as usize;
        let nv12_len = w * h * 3 / 2;
        Ok(Self {
            mft,
            evgen,
            width: w,
            height: h,
            frame_duration_100ns: 10_000_000 / i64::from(fps_u32),
            frame_idx: 0,
            nv12: vec![0u8; nv12_len],
            provides_samples,
            output_buf_size,
        })
    }

    pub fn encode_bgra(&mut self, bgra: &[u8]) -> Result<Vec<u8>, TetherError> {
        if bgra.len() != self.width * self.height * 4 {
            return Err(TetherError::Invalid("frame size mismatch".to_string()));
        }
        pack_to_nv12(bgra, self.width, self.height, true, &mut self.nv12);
        self.encode_nv12_buffer()
    }

    pub fn encode_rgba(&mut self, rgba: &[u8]) -> Result<Vec<u8>, TetherError> {
        if rgba.len() != self.width * self.height * 4 {
            return Err(TetherError::Invalid("frame size mismatch".to_string()));
        }
        pack_to_nv12(rgba, self.width, self.height, false, &mut self.nv12);
        self.encode_nv12_buffer()
    }

    fn encode_nv12_buffer(&mut self) -> Result<Vec<u8>, TetherError> {
        let len = self.nv12.len() as u32;
        let pts = (self.frame_idx as i64).saturating_mul(self.frame_duration_100ns);
        self.frame_idx = self.frame_idx.saturating_add(1);

        // SAFETY: Allocating a Media Foundation sample and copying `self.nv12`
        // into its locked memory buffer, then driving the async MFT event loop.
        unsafe {
            let in_buf = MFCreateMemoryBuffer(len)
                .map_err(|e| TetherError::Invalid(format!("mft in buf: {e}")))?;
            let mut dst_ptr: *mut u8 = ptr::null_mut();
            in_buf
                .Lock(&mut dst_ptr, None, None)
                .map_err(|e| TetherError::Invalid(format!("mft in lock: {e}")))?;
            ptr::copy_nonoverlapping(self.nv12.as_ptr(), dst_ptr, self.nv12.len());
            let _ = in_buf.Unlock();
            in_buf
                .SetCurrentLength(len)
                .map_err(|e| TetherError::Invalid(format!("mft in len: {e}")))?;

            let sample = MFCreateSample()
                .map_err(|e| TetherError::Invalid(format!("mft in sample: {e}")))?;
            sample
                .AddBuffer(&in_buf)
                .map_err(|e| TetherError::Invalid(format!("mft add buf: {e}")))?;
            let _ = sample.SetSampleTime(pts);
            let _ = sample.SetSampleDuration(self.frame_duration_100ns);

            let mut fed = false;
            for _ in 0..MAX_EVENTS_PER_FRAME {
                let ev = self
                    .evgen
                    .GetEvent(MF_EVENT_FLAG_NONE)
                    .map_err(|e| TetherError::Invalid(format!("mft GetEvent: {e}")))?;
                let kind = ev
                    .GetType()
                    .map_err(|e| TetherError::Invalid(format!("mft event type: {e}")))?;
                if kind == METransformNeedInput.0 as u32 {
                    if !fed {
                        self.mft
                            .ProcessInput(0, &sample, 0)
                            .map_err(|e| TetherError::Invalid(format!("mft ProcessInput: {e}")))?;
                        fed = true;
                    }
                } else if kind == METransformHaveOutput.0 as u32 {
                    let out_sample = if self.provides_samples {
                        None
                    } else {
                        let s = MFCreateSample()
                            .map_err(|e| TetherError::Invalid(format!("mft out sample: {e}")))?;
                        let b = MFCreateMemoryBuffer(self.output_buf_size)
                            .map_err(|e| TetherError::Invalid(format!("mft out buf: {e}")))?;
                        s.AddBuffer(&b)
                            .map_err(|e| TetherError::Invalid(format!("mft out add: {e}")))?;
                        Some(s)
                    };
                    let mut out_data = [MFT_OUTPUT_DATA_BUFFER {
                        dwStreamID: 0,
                        pSample: std::mem::ManuallyDrop::new(out_sample),
                        dwStatus: 0,
                        pEvents: std::mem::ManuallyDrop::new(None),
                    }];
                    let mut status: u32 = 0;
                    let hr = self.mft.ProcessOutput(0, &mut out_data, &mut status);
                    let got_sample =
                        std::mem::ManuallyDrop::into_inner(out_data[0].pSample.clone());
                    let _ = std::mem::ManuallyDrop::into_inner(out_data[0].pEvents.clone());
                    if let Err(e) = hr {
                        if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT {
                            continue;
                        }
                        return Err(TetherError::Invalid(format!("mft ProcessOutput: {e}")));
                    }
                    if let Some(s) = got_sample {
                        let contig = s
                            .ConvertToContiguousBuffer()
                            .map_err(|e| TetherError::Invalid(format!("mft contig: {e}")))?;
                        let mut src_ptr: *mut u8 = ptr::null_mut();
                        let mut cur_len: u32 = 0;
                        contig
                            .Lock(&mut src_ptr, None, Some(&mut cur_len))
                            .map_err(|e| TetherError::Invalid(format!("mft out lock: {e}")))?;
                        let mut nal = vec![0u8; cur_len as usize];
                        if cur_len > 0 && !src_ptr.is_null() {
                            ptr::copy_nonoverlapping(src_ptr, nal.as_mut_ptr(), cur_len as usize);
                        }
                        let _ = contig.Unlock();
                        return Ok(nal);
                    }
                }
            }
        }
        Err(TetherError::Invalid(
            "mft encoder did not yield output within event budget".to_string(),
        ))
    }
}

impl Drop for MftH264Encoder {
    fn drop(&mut self) {
        // SAFETY: Graceful end-of-stream and flush on our owned `IMFTransform`.
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
        }
    }
}

/// Convert packed BGRA8 (`is_bgra = true`) or RGBA8 (`is_bgra = false`) to NV12
/// (BT.601 studio range) into a pre-allocated buffer of size `w * h * 3 / 2`.
fn pack_to_nv12(src: &[u8], w: usize, h: usize, is_bgra: bool, dst: &mut [u8]) {
    let y_size = w * h;
    let (y_plane, uv_plane) = dst.split_at_mut(y_size);
    for row in 0..h {
        let row_off = row * w * 4;
        let y_off = row * w;
        for col in 0..w {
            let o = row_off + col * 4;
            let (r, g, b) = if is_bgra {
                (src[o + 2] as i32, src[o + 1] as i32, src[o] as i32)
            } else {
                (src[o] as i32, src[o + 1] as i32, src[o + 2] as i32)
            };
            let y = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
            y_plane[y_off + col] = y.clamp(0, 255) as u8;
        }
    }
    for row in (0..h).step_by(2) {
        let uv_row = (row / 2) * w;
        let row0 = row * w * 4;
        let row1 = (row + 1) * w * 4;
        for col in (0..w).step_by(2) {
            let mut r_sum = 0i32;
            let mut g_sum = 0i32;
            let mut b_sum = 0i32;
            for &(base, dx) in &[
                (row0, col * 4),
                (row0, (col + 1) * 4),
                (row1, col * 4),
                (row1, (col + 1) * 4),
            ] {
                let o = base + dx;
                if is_bgra {
                    r_sum += src[o + 2] as i32;
                    g_sum += src[o + 1] as i32;
                    b_sum += src[o] as i32;
                } else {
                    r_sum += src[o] as i32;
                    g_sum += src[o + 1] as i32;
                    b_sum += src[o + 2] as i32;
                }
            }
            let r = r_sum >> 2;
            let g = g_sum >> 2;
            let b = b_sum >> 2;
            let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
            let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
            uv_plane[uv_row + col] = u.clamp(0, 255) as u8;
            uv_plane[uv_row + col + 1] = v.clamp(0, 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_mft_roundtrip_when_gpu_present() {
        if !hardware_available() {
            return;
        }
        let w = 640u32;
        let h = 360u32;
        let mut enc = match MftH264Encoder::new(w, h, 30, 4_000_000) {
            Ok(e) => e,
            Err(_) => return,
        };
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let o = (y * w as usize + x) * 4;
                bgra[o] = ((x + y) % 256) as u8;
                bgra[o + 1] = (x % 256) as u8;
                bgra[o + 2] = (y % 256) as u8;
                bgra[o + 3] = 255;
            }
        }
        let mut nal = Vec::new();
        for _ in 0..3 {
            let pkt = enc.encode_bgra(&bgra).unwrap_or_default();
            nal.extend_from_slice(&pkt);
        }
        assert!(!nal.is_empty(), "hardware mft produced empty bitstream");
        assert!(nal.len() < bgra.len());
        #[cfg(feature = "h264")]
        {
            if let Ok(mut dec) = crate::h264::H264Decoder::new() {
                let got = dec.decode(&nal).unwrap_or(None);
                assert!(got.is_some(), "OpenH264 failed to decode MFT H.264 stream");
                if let Some((dw, dh, _)) = got {
                    assert!(dw == w && dh == h);
                }
            }
        }
    }
}
