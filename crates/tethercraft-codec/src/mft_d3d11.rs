//! Zero-copy D3D11 -> Media Foundation Hardware H.264 encoder (NVENC / AMF / QSV).
//!
//! Keeps desktop frames entirely in GPU VRAM from Windows Graphics Capture
//! (`ID3D11Texture2D` BGRA8) through D3D11 VideoProcessor color conversion
//! (BGRA8 -> NV12) into the hardware H.264 MFT (`MFCreateDXGISurfaceBuffer` +
//! `IMFDXGIDeviceManager`). Zero CPU staging copies and zero CPU YUV conversion.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr;

use tethercraft_core::TetherError;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
    ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
    ID3D11VideoProcessorOutputView, D3D11_BIND_RENDER_TARGET, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFDXGIDeviceManager, IMFMediaEventGenerator, IMFTransform, METransformHaveOutput,
    METransformNeedInput, MFCreateDXGIDeviceManager, MFCreateDXGISurfaceBuffer, MFCreateMediaType,
    MFCreateMemoryBuffer, MFCreateSample, MFMediaType_Video, MFTEnumEx, MFVideoFormat_H264,
    MFVideoFormat_HEVC, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
    MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER,
    MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
    MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
    MFT_REGISTER_TYPE_INFO, MF_EVENT_FLAG_NONE, MF_E_TRANSFORM_NEED_MORE_INPUT, MF_LOW_LATENCY,
    MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
    MF_MT_MPEG2_PROFILE, MF_MT_SUBTYPE, MF_TRANSFORM_ASYNC_UNLOCK,
};
use windows::Win32::System::Com::CoTaskMemFree;

const H264_PROFILE_BASE: u32 = 66;
const HEVC_PROFILE_MAIN: u32 = 1;
const MAX_EVENTS_PER_FRAME: usize = 64;

/// Output video codec for the zero-copy D3D11 hardware MFT encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MftVideoCodec {
    #[default]
    H264,
    Hevc,
}

/// Probe whether a hardware HEVC (H.265) MFT encoder is installed on this GPU.
pub fn hardware_hevc_available() -> bool {
    let out_info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_HEVC,
    };
    let mut activates: *mut Option<IMFActivate> = ptr::null_mut();
    let mut count: u32 = 0;
    // SAFETY: Standard Media Foundation hardware encoder enumeration.
    let ok = unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&out_info),
            &mut activates,
            &mut count,
        )
        .is_ok()
    };
    if !activates.is_null() {
        unsafe {
            for i in 0..count as usize {
                ptr::drop_in_place(activates.add(i));
            }
            CoTaskMemFree(Some(activates.cast::<c_void>()));
        }
    }
    ok && count > 0
}

fn pack_u32_pair(hi: u32, lo: u32) -> u64 {
    (u64::from(hi) << 32) | u64::from(lo)
}

/// GPU-native D3D11 -> NVENC/AMF/QSV H.264 encoder.
pub struct MftD3d11Encoder {
    _device: ID3D11Device,
    _dxgi_mgr: IMFDXGIDeviceManager,
    video_dev: ID3D11VideoDevice,
    video_ctx: ID3D11VideoContext,
    vp_enum: ID3D11VideoProcessorEnumerator,
    vp: ID3D11VideoProcessor,
    nv12_tex: ID3D11Texture2D,
    nv12_out_view: ID3D11VideoProcessorOutputView,
    mft: IMFTransform,
    evgen: IMFMediaEventGenerator,
    frame_duration_100ns: i64,
    frame_idx: u64,
    provides_samples: bool,
    output_buf_size: u32,
}

// SAFETY: COM is initialized in multithreaded apartment mode (`COINIT_MULTITHREADED`),
// D3D11 multithread protection is enabled on the device, and `MftD3d11Encoder` is
// owned exclusively by one capture/encoder thread at a time.
unsafe impl Send for MftD3d11Encoder {}

impl MftD3d11Encoder {
    /// Create a zero-copy encoder sharing an existing `ID3D11Device` (e.g. from WGC).
    ///
    /// # Safety
    /// `device_ptr` must be a valid, non-null COM `ID3D11Device*` pointer.
    pub unsafe fn from_raw_device(
        device_ptr: *mut c_void,
        width: u32,
        height: u32,
        fps: u8,
        bitrate_bps: u32,
    ) -> Result<Self, TetherError> {
        if device_ptr.is_null() {
            return Err(TetherError::Invalid(
                "null ID3D11Device pointer".to_string(),
            ));
        }
        // SAFETY: Caller guarantees `device_ptr` is a valid COM `ID3D11Device*`.
        // `from_raw_borrowed` does not take ownership; `.clone()` calls `AddRef`.
        let device = unsafe { ID3D11Device::from_raw_borrowed(&device_ptr) }
            .ok_or_else(|| TetherError::Invalid("invalid ID3D11Device pointer".to_string()))?
            .clone();
        Self::from_device(device, width, height, fps, bitrate_bps)
    }

    /// Create a zero-copy encoder by querying the `ID3D11Device` directly from
    /// an existing WGC `ID3D11Texture2D*` pointer.
    ///
    /// # Safety
    /// `bgra_tex_ptr` must be a valid, non-null COM `ID3D11Texture2D*` pointer.
    pub unsafe fn from_raw_texture_device(
        bgra_tex_ptr: *mut c_void,
        width: u32,
        height: u32,
        fps: u8,
        bitrate_bps: u32,
    ) -> Result<Self, TetherError> {
        if bgra_tex_ptr.is_null() {
            return Err(TetherError::Invalid(
                "null ID3D11Texture2D pointer".to_string(),
            ));
        }
        // SAFETY: Caller guarantees `bgra_tex_ptr` is a valid COM `ID3D11Texture2D*`.
        let tex = unsafe { ID3D11Texture2D::from_raw_borrowed(&bgra_tex_ptr) }
            .ok_or_else(|| TetherError::Invalid("invalid ID3D11Texture2D pointer".to_string()))?;
        let device = unsafe { tex.GetDevice() }
            .map_err(|e| TetherError::Invalid(format!("ID3D11Texture2D::GetDevice: {e}")))?;
        Self::from_device(device, width, height, fps, bitrate_bps)
    }

    /// Create a standalone D3D11 device + zero-copy MFT encoder (H.264 default).
    pub fn new_standalone(
        width: u32,
        height: u32,
        fps: u8,
        bitrate_bps: u32,
    ) -> Result<Self, TetherError> {
        Self::new_standalone_with_codec(width, height, fps, bitrate_bps, MftVideoCodec::H264)
    }

    /// Create a standalone D3D11 device + zero-copy MFT encoder for H.264 or HEVC (H.265).
    pub fn new_standalone_with_codec(
        width: u32,
        height: u32,
        fps: u8,
        bitrate_bps: u32,
        codec: MftVideoCodec,
    ) -> Result<Self, TetherError> {
        let mut device: Option<ID3D11Device> = None;
        // SAFETY: Standard D3D11 hardware device creation with BGRA + Video support.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
        }
        .map_err(|e| TetherError::Invalid(format!("D3D11CreateDevice: {e}")))?;
        let device = device
            .ok_or_else(|| TetherError::Invalid("D3D11CreateDevice returned None".to_string()))?;
        Self::from_device_with_codec(device, width, height, fps, bitrate_bps, codec)
    }

    fn from_device(
        device: ID3D11Device,
        width: u32,
        height: u32,
        fps: u8,
        bitrate_bps: u32,
    ) -> Result<Self, TetherError> {
        Self::from_device_with_codec(device, width, height, fps, bitrate_bps, MftVideoCodec::H264)
    }

    fn from_device_with_codec(
        device: ID3D11Device,
        width: u32,
        height: u32,
        fps: u8,
        bitrate_bps: u32,
        codec: MftVideoCodec,
    ) -> Result<Self, TetherError> {
        if width < 64 || height < 64 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(TetherError::Invalid(
                "d3d11 mft needs even dimensions >= 64x64".to_string(),
            ));
        }
        if !crate::mft::ensure_mf_started() {
            return Err(TetherError::Invalid("MFStartup failed".to_string()));
        }
        let fps_u32 = u32::from(fps.max(1));

        // SAFETY: Setting up D3D11 multithread protection, DXGI Device Manager,
        // D3D11 VideoProcessor (BGRA8 -> NV12), NV12 render target texture, and
        // Media Foundation hardware H.264 MFT bound to the DXGI Device Manager.
        unsafe {
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }
            let ctx: ID3D11DeviceContext = device
                .GetImmediateContext()
                .map_err(|e| TetherError::Invalid(format!("GetImmediateContext: {e}")))?;
            let video_dev: ID3D11VideoDevice = device
                .cast()
                .map_err(|e| TetherError::Invalid(format!("ID3D11VideoDevice cast: {e}")))?;
            let video_ctx: ID3D11VideoContext = ctx
                .cast()
                .map_err(|e| TetherError::Invalid(format!("ID3D11VideoContext cast: {e}")))?;

            let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: DXGI_RATIONAL {
                    Numerator: fps_u32,
                    Denominator: 1,
                },
                InputWidth: width,
                InputHeight: height,
                OutputFrameRate: DXGI_RATIONAL {
                    Numerator: fps_u32,
                    Denominator: 1,
                },
                OutputWidth: width,
                OutputHeight: height,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            };
            let vp_enum = video_dev
                .CreateVideoProcessorEnumerator(&content_desc)
                .map_err(|e| {
                    TetherError::Invalid(format!("CreateVideoProcessorEnumerator: {e}"))
                })?;
            let vp = video_dev
                .CreateVideoProcessor(&vp_enum, 0)
                .map_err(|e| TetherError::Invalid(format!("CreateVideoProcessor: {e}")))?;

            let nv12_desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut nv12_tex: Option<ID3D11Texture2D> = None;
            device
                .CreateTexture2D(&nv12_desc, None, Some(&mut nv12_tex))
                .map_err(|e| TetherError::Invalid(format!("CreateTexture2D NV12: {e}")))?;
            let nv12_tex = nv12_tex
                .ok_or_else(|| TetherError::Invalid("CreateTexture2D returned None".to_string()))?;

            let out_view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            };
            let mut nv12_out_view: Option<ID3D11VideoProcessorOutputView> = None;
            video_dev
                .CreateVideoProcessorOutputView(
                    &nv12_tex,
                    &vp_enum,
                    &out_view_desc,
                    Some(&mut nv12_out_view),
                )
                .map_err(|e| {
                    TetherError::Invalid(format!("CreateVideoProcessorOutputView: {e}"))
                })?;
            let nv12_out_view = nv12_out_view.ok_or_else(|| {
                TetherError::Invalid("CreateVideoProcessorOutputView returned None".to_string())
            })?;

            // Create DXGI Device Manager bound to our D3D11 device.
            let mut reset_token: u32 = 0;
            let mut dxgi_mgr: Option<IMFDXGIDeviceManager> = None;
            MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_mgr)
                .map_err(|e| TetherError::Invalid(format!("MFCreateDXGIDeviceManager: {e}")))?;
            let dxgi_mgr = dxgi_mgr.ok_or_else(|| {
                TetherError::Invalid("MFCreateDXGIDeviceManager returned None".to_string())
            })?;
            dxgi_mgr
                .ResetDevice(&device, reset_token)
                .map_err(|e| TetherError::Invalid(format!("ResetDevice: {e}")))?;

            // Enumerate and activate hardware H.264 / HEVC MFT.
            let (out_subtype, profile) = match codec {
                MftVideoCodec::H264 => (MFVideoFormat_H264, H264_PROFILE_BASE),
                MftVideoCodec::Hevc => (MFVideoFormat_HEVC, HEVC_PROFILE_MAIN),
            };
            let out_info = MFT_REGISTER_TYPE_INFO {
                guidMajorType: MFMediaType_Video,
                guidSubtype: out_subtype,
            };
            let mut activates: *mut Option<IMFActivate> = ptr::null_mut();
            let mut count: u32 = 0;
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                None,
                Some(&out_info),
                &mut activates,
                &mut count,
            )
            .map_err(|e| TetherError::Invalid(format!("mft d3d11 enum: {e}")))?;
            if count == 0 || activates.is_null() {
                return Err(TetherError::Invalid(
                    "no hardware h264 mft found".to_string(),
                ));
            }
            let mut mft_opt: Option<IMFTransform> = None;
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
            let mft = mft_opt.ok_or_else(|| {
                TetherError::Invalid("failed to activate hardware h264 mft".to_string())
            })?;

            if let Ok(attrs) = mft.GetAttributes() {
                let _ = attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1);
                let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
            }

            // Attach D3D11 DXGI Device Manager to MFT for zero-copy VRAM encoding.
            mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, dxgi_mgr.as_raw() as usize)
                .map_err(|e| TetherError::Invalid(format!("MFT_MESSAGE_SET_D3D_MANAGER: {e}")))?;

            // Output type: H.264 Baseline progressive.
            let out_mt = MFCreateMediaType()
                .map_err(|e| TetherError::Invalid(format!("mft out type: {e}")))?;
            out_mt
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| TetherError::Invalid(format!("mft out major: {e}")))?;
            out_mt
                .SetGUID(&MF_MT_SUBTYPE, &out_subtype)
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
            let _ = out_mt.SetUINT32(&MF_MT_MPEG2_PROFILE, profile);
            mft.SetOutputType(0, &out_mt, 0)
                .map_err(|e| TetherError::Invalid(format!("mft SetOutputType: {e}")))?;

            // Input type: NV12 on GPU.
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
            let provides_samples =
                (stream_info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
            let output_buf_size = stream_info.cbSize.max(256 * 1024);

            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .map_err(|e| TetherError::Invalid(format!("mft begin streaming: {e}")))?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .map_err(|e| TetherError::Invalid(format!("mft start stream: {e}")))?;

            Ok(Self {
                _device: device,
                _dxgi_mgr: dxgi_mgr,
                video_dev,
                video_ctx,
                vp_enum,
                vp,
                nv12_tex,
                nv12_out_view,
                mft,
                evgen,
                frame_duration_100ns: 10_000_000 / i64::from(fps_u32),
                frame_idx: 0,
                provides_samples,
                output_buf_size,
            })
        }
    }

    /// Encode a GPU-resident BGRA8 `ID3D11Texture2D` directly from VRAM with
    /// zero CPU readback.
    ///
    /// # Safety
    /// `bgra_tex_ptr` must be a valid COM `ID3D11Texture2D*` on the same
    /// `ID3D11Device` passed to `from_raw_device`.
    pub unsafe fn encode_raw_bgra_texture(
        &mut self,
        bgra_tex_ptr: *mut c_void,
    ) -> Result<Vec<u8>, TetherError> {
        if bgra_tex_ptr.is_null() {
            return Err(TetherError::Invalid(
                "null ID3D11Texture2D pointer".to_string(),
            ));
        }
        // SAFETY: Caller guarantees valid `ID3D11Texture2D*` for the duration of this call.
        let bgra_tex = unsafe { ID3D11Texture2D::from_raw_borrowed(&bgra_tex_ptr) }
            .ok_or_else(|| TetherError::Invalid("invalid ID3D11Texture2D pointer".to_string()))?;
        self.encode_d3d11_texture(bgra_tex)
    }

    /// Encode a typed `ID3D11Texture2D` (BGRA8) directly on the GPU.
    pub fn encode_d3d11_texture(
        &mut self,
        bgra_tex: &ID3D11Texture2D,
    ) -> Result<Vec<u8>, TetherError> {
        let pts = (self.frame_idx as i64).saturating_mul(self.frame_duration_100ns);
        self.frame_idx = self.frame_idx.saturating_add(1);

        // SAFETY: Runs GPU VideoProcessorBlt (BGRA8 -> NV12) and feeds the VRAM
        // NV12 texture into the hardware H.264 MFT via `MFCreateDXGISurfaceBuffer`.
        unsafe {
            let in_view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV {
                        MipSlice: 0,
                        ArraySlice: 0,
                    },
                },
            };
            let mut in_view = None;
            self.video_dev
                .CreateVideoProcessorInputView(
                    bgra_tex,
                    &self.vp_enum,
                    &in_view_desc,
                    Some(&mut in_view),
                )
                .map_err(|e| TetherError::Invalid(format!("CreateVideoProcessorInputView: {e}")))?;

            let streams = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(in_view),
                ..Default::default()
            }];
            let blt_res =
                self.video_ctx
                    .VideoProcessorBlt(&self.vp, &self.nv12_out_view, 0, &streams);
            let [stream] = streams;
            let _ = std::mem::ManuallyDrop::into_inner(stream.pInputSurface);
            blt_res.map_err(|e| TetherError::Invalid(format!("VideoProcessorBlt: {e}")))?;

            let dxgi_buf =
                MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, &self.nv12_tex, 0, false)
                    .map_err(|e| TetherError::Invalid(format!("MFCreateDXGISurfaceBuffer: {e}")))?;
            let sample = MFCreateSample()
                .map_err(|e| TetherError::Invalid(format!("mft d3d11 sample: {e}")))?;
            sample
                .AddBuffer(&dxgi_buf)
                .map_err(|e| TetherError::Invalid(format!("mft d3d11 add buf: {e}")))?;
            let _ = sample.SetSampleTime(pts);
            let _ = sample.SetSampleDuration(self.frame_duration_100ns);

            let mut fed = false;
            for _ in 0..MAX_EVENTS_PER_FRAME {
                let ev = self
                    .evgen
                    .GetEvent(MF_EVENT_FLAG_NONE)
                    .map_err(|e| TetherError::Invalid(format!("mft d3d11 GetEvent: {e}")))?;
                let kind = ev
                    .GetType()
                    .map_err(|e| TetherError::Invalid(format!("mft d3d11 event type: {e}")))?;
                if kind == METransformNeedInput.0 as u32 {
                    if !fed {
                        self.mft.ProcessInput(0, &sample, 0).map_err(|e| {
                            TetherError::Invalid(format!("mft d3d11 ProcessInput: {e}"))
                        })?;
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
                        return Err(TetherError::Invalid(format!(
                            "mft d3d11 ProcessOutput: {e}"
                        )));
                    }
                    if let Some(s) = got_sample {
                        let contig = s
                            .ConvertToContiguousBuffer()
                            .map_err(|e| TetherError::Invalid(format!("mft contiguous: {e}")))?;
                        let mut ptr_out: *mut u8 = ptr::null_mut();
                        let mut cur_len: u32 = 0;
                        contig
                            .Lock(&mut ptr_out, None, Some(&mut cur_len))
                            .map_err(|e| TetherError::Invalid(format!("mft out lock: {e}")))?;
                        let out = if ptr_out.is_null() || cur_len == 0 {
                            Vec::new()
                        } else {
                            std::slice::from_raw_parts(ptr_out, cur_len as usize).to_vec()
                        };
                        let _ = contig.Unlock();
                        return Ok(out);
                    }
                }
            }
            Ok(Vec::new())
        }
    }
}

impl Drop for MftD3d11Encoder {
    fn drop(&mut self) {
        // SAFETY: Flushes and shuts down the Media Foundation hardware MFT cleanly.
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_SHADER_RESOURCE, D3D11_SUBRESOURCE_DATA,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

    #[test]
    fn d3d11_zero_copy_nvenc_roundtrip_on_gpu() -> Result<(), TetherError> {
        if !crate::mft::hardware_available() {
            return Ok(());
        }
        let w = 640u32;
        let h = 360u32;
        let mut enc = MftD3d11Encoder::new_standalone(w, h, 60, 4_000_000)?;

        // Create a GPU-resident BGRA8 texture (same format WGC produces).
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let o = ((y * w + x) * 4) as usize;
                pixels[o] = (x & 0xff) as u8;
                pixels[o + 1] = (y & 0xff) as u8;
                pixels[o + 2] = 0x80;
                pixels[o + 3] = 0xff;
            }
        }
        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init_data = D3D11_SUBRESOURCE_DATA {
            pSysMem: pixels.as_ptr().cast::<c_void>(),
            SysMemPitch: w * 4,
            SysMemSlicePitch: 0,
        };
        let mut bgra_tex: Option<ID3D11Texture2D> = None;
        // SAFETY: Creating a test BGRA8 texture on the encoder's own D3D11 device.
        unsafe {
            enc._device
                .CreateTexture2D(&tex_desc, Some(&init_data), Some(&mut bgra_tex))
                .map_err(|e| TetherError::Invalid(format!("test BGRA tex: {e}")))?;
        }
        let bgra_tex =
            bgra_tex.ok_or_else(|| TetherError::Invalid("test BGRA tex None".to_string()))?;

        // Feed 3 frames and accumulate SPS/PPS + IDR bitstream.
        let mut got_nal = Vec::new();
        for _ in 0..3 {
            let nal = enc.encode_d3d11_texture(&bgra_tex)?;
            got_nal.extend_from_slice(&nal);
        }
        assert!(!got_nal.is_empty(), "GPU zero-copy MFT produced empty NAL");

        #[cfg(feature = "h264")]
        {
            let mut dec = crate::h264::H264Decoder::new()?;
            let decoded = dec.decode(&got_nal)?;
            assert!(decoded.is_some());
            if let Some((dw, dh, rgba)) = decoded {
                assert_eq!((dw, dh), (w, h));
                assert_eq!(rgba.len(), (w * h * 4) as usize);
            }
        }
        Ok(())
    }

    #[test]
    fn d3d11_zero_copy_hevc_encodes_on_gpu() -> Result<(), TetherError> {
        if !hardware_hevc_available() {
            return Ok(());
        }
        let w = 640u32;
        let h = 360u32;
        let mut enc =
            MftD3d11Encoder::new_standalone_with_codec(w, h, 60, 6_000_000, MftVideoCodec::Hevc)?;
        let pixels = vec![0x7fu8; (w * h * 4) as usize];
        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init_data = D3D11_SUBRESOURCE_DATA {
            pSysMem: pixels.as_ptr().cast::<c_void>(),
            SysMemPitch: w * 4,
            SysMemSlicePitch: 0,
        };
        let mut bgra_tex: Option<ID3D11Texture2D> = None;
        unsafe {
            enc._device
                .CreateTexture2D(&tex_desc, Some(&init_data), Some(&mut bgra_tex))
                .map_err(|e| TetherError::Invalid(format!("test HEVC BGRA tex: {e}")))?;
        }
        let bgra_tex =
            bgra_tex.ok_or_else(|| TetherError::Invalid("test HEVC BGRA tex None".to_string()))?;
        let mut got_nal = Vec::new();
        for _ in 0..3 {
            let nal = enc.encode_d3d11_texture(&bgra_tex)?;
            got_nal.extend_from_slice(&nal);
        }
        assert!(
            !got_nal.is_empty(),
            "GPU zero-copy HEVC MFT produced empty NAL"
        );
        Ok(())
    }
}
