# `tethercraft-codec` (L1 Video Codec & Recording Layer)

Hardware-accelerated and software H.264 video encoding/decoding plus tamper-evident
session recording (`.tetherrec`).

## Modules

- `mft.rs` (Windows) - Windows Media Foundation hardware H.264 encoder
  (`MftH264Encoder`, `hardware_available()`). Vendor-agnostic OS API that
  automatically dispatches to **NVENC** (NVIDIA), **AMF** (AMD), or **Quick Sync**
  (Intel) with Baseline profile (`eAVEncH264VProfile_Base`) and `MF_LOW_LATENCY`.
- `mft_d3d11.rs` (Windows) - Zero-copy GPU-native H.264 encoder
  (`MftD3d11Encoder`):
  - Adopts WGC's `ID3D11Device` directly via `from_raw_texture_device` and binds
    it to the MFT via `IMFDXGIDeviceManager` (`MFT_MESSAGE_SET_D3D_MANAGER`).
  - Converts GPU-resident BGRA8 `ID3D11Texture2D` -> NV12 directly in VRAM using
    `ID3D11VideoContext::VideoProcessorBlt`.
  - Feeds the VRAM NV12 surface straight into the hardware MFT via
    `MFCreateDXGISurfaceBuffer` with zero CPU staging readback and zero CPU YUV
    conversion.
- `h264.rs` (feature `h264`, default) - `H264Encoder` and `H264Decoder`. Uses
  `MftH264Encoder` on Windows when hardware is available, falling back
  automatically to vendored Cisco OpenH264 (`ScreenContentRealTime`,
  `Complexity::Low`, reused `YUVBuffer`).
- `rec.rs` - Versioned `.tetherrec` local recording writer/reader for forced
  R2 Stranger session recordings.
