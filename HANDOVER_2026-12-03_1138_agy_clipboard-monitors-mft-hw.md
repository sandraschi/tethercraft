# Handover: Clipboard sync, WGC multi-monitor switching, and MFT hardware H.264 (2026-12-03 11:38 UTC+1)

## What was done

1. **Bidirectional clipboard sync + real WGC multi-monitor switching** (`a94f010`):
   - `tethercraft-capture`: implemented `wgc::enumerate_monitors()` (real Windows WGC monitor enumeration, 0-based ids matching primary) and `WgcStream::start_monitor(Option<u32>)` / `CaptureStream::start_monitor`.
   - `tethercraft-proto` + `tethercraft-net::rpc`: added `ClipboardGet`/`ClipboardResp`, `MonitorList`/`MonitorListResp`, `MonitorSelect`/`MonitorAck` envelopes and RPC helpers.
   - `tethercraft-host`: added `clipboard.rs` (safe stdin/stdout pipe, 1 MiB cap, `Permission::Clipboard` enforced), wired `ClipboardText`/`ClipboardGet` and `MonitorList`/`MonitorSelect` in `serve.rs`, and added live monitor switching in `spawn_pump` via `Arc<AtomicU32>` (restarts `CaptureStream` + resets H.264 encoder dims without dropping the session).
   - CLI (`tethercraft clipboard get|set`, `tethercraft monitors ls|select`) and MCP (`clipboard_get`, `clipboard_set`, `monitor_list`, `monitor_select`). Verified live on Goliath: `tethercraft monitors ls` -> `[0] LG PROJECTOR 1920x1080 (primary)`.
2. **Windows Media Foundation H.264 hardware encoder MFT** (NVENC / AMF / Quick Sync):
   - Added `crates/tethercraft-codec/src/mft.rs` using `windows 0.58` (`Win32_Media_MediaFoundation`, `Win32_System_Com`): enumerates hardware H.264 MFTs (`MFT_ENUM_FLAG_HARDWARE`), unlocks async MFT, configures H.264 Baseline output + NV12 input + low latency, converts BGRA/RGBA -> NV12 into a reused buffer, and drives `IMFMediaEventGenerator`.
   - Wired `H264Encoder::with_config` to prefer `MftH264Encoder` on Windows for `>= 320x240` with automatic fallback to vendored `openh264` software (`backend_name()` reports `"mft-hw-h264"` vs `"openh264-sw"`).
   - `tethercraft_codec::hardware_available()` now probes real MFT hardware on Windows (`true` on Goliath RTX 4090).
   - Verified `mft::tests::hardware_mft_roundtrip_when_gpu_present` (hardware NVENC MFT encode -> OpenH264 decode) passes on Goliath.

## Gates
- `cargo fmt --all --check`: clean
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo test`: `tethercraft-codec` 12/12 passed, `tethercraft-host` 47/47 passed (1 ignored), `tethercraft-capture` 4/4 passed, `tethercraft-net` 18/18 passed, `tethercraft-app` 42/42 passed (5 GPU goldens ignored), `tethercraft-mcp` 6/6 passed, `tethercraft-proto` 6/6 passed.

## Next priorities
1. **QUIC / UDP media transport (`quinn`)** to eliminate TCP head-of-line blocking on Wi-Fi/WAN.
2. **Live remote system audio (WASAPI loopback -> Opus)**.
3. **GUI monitor selector dropdown + clipboard sync shortcut** wired into the Session top bar.
4. **Zero-copy D3D11 -> NVENC/MFT** for Tier 4/5 Game Streaming (`docs/GAME_STREAMING.md`).
