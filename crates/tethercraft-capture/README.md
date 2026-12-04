# `tethercraft-capture` (L1 Screen & Audio Capture)

Windows desktop capture (CPU and zero-copy GPU) plus WASAPI system audio
loopback and playback. Returns explicit `NotImplemented` on unsupported platforms.

## Modules

- `wgc.rs` (Windows) - Windows Graphics Capture (WGC):
  - `enumerate_monitors()` - Lists attached displays with dimensions and primary
    flag (0-based ids matching `start_monitor`).
  - `WgcStream` - Persistent WGC capture session delivering BGRA8 frames with
    single-slot latest-frame coalescing (avoids per-frame session setup cost).
  - `WgcGpuStream` - Zero-copy WGC capture session that invokes a callback
    synchronously with `(width, height, raw_id3d11_texture2d_ptr)` directly from
    `frame.as_raw_texture()`, skipping `frame.buffer()` CPU staging allocation
    and GPU->CPU DMA readback entirely.
  - `grab_primary()` - One-shot RGBA frame capture.
- `audio.rs` (Windows) - WASAPI shared-mode audio:
  - `AudioCaptureStream` - System audio loopback (`AUDCLNT_STREAMFLAGS_LOOPBACK`),
    normalizing 32-bit float or 16-bit integer mixes into 16-bit signed LE PCM.
  - `AudioPlaybackStream` - Low-latency controller speaker playback using
    `AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM` so host sample rates play cleanly on
    any local output device.
- `lib.rs` - Cross-platform `CaptureStream` facade, `Monitor` metadata, and
  deterministic `fake_frame` generator for headless/CI testing.
