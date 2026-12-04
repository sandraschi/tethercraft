# TetherCraft Game Streaming (Tier 4 Core Landed, Tier 5 Input In Progress)

> **Status (2026-12-04, `v0.12.0`):** Tier 4 core media engine is **LIVE**
> (zero-copy WGC -> D3D11 VideoProcessor -> NVENC/AMF/QSV MFT, multi-lane
> QUIC/UDP transport with live RTT badge, and WASAPI loopback + 4:1 IMA-ADPCM
> datagram audio). Tier 5 gaming input (relative mouse mode, ViGEmBus gamepad
> passthrough, HEVC/AV1 HDR10) remains TODO below.

---

## Why add game streaming to TetherCraft?

RustDesk is great for office desktops, but it does **not** do low-latency game
streaming (Sunshine/Moonlight territory). Yet once a remote desktop has GPU
hardware encoding, QUIC/UDP transport, relative mouse input, and live system
audio, **~85% of a Sunshine/Moonlight-class game streamer is already built**.

Adding a dedicated **Performance / Gaming Mode** means one pure-Rust tool on
Goliath (RTX 4090) handles:
- Dev work from a Viennese Kaffeehaus (with full CLI + MCP automation)
- Safe family IT support (with R1-R7 anti-scam defaults)
- Low-latency 60-120 fps game streaming to a laptop, handheld, or iPad/iPhone

---

## Pipeline checklist

### 1. Zero-copy GPU capture and hardware encode (Tier 4)
- [x] **Windows Media Foundation H.264 MFT** in `tethercraft-codec/src/mft.rs` (vendor-agnostic OS API: routes to **NVENC** on NVIDIA, **AMF** on AMD, **Quick Sync** on Intel, with automatic OpenH264 fallback; verified on Goliath RTX 4090).
- [x] **Zero-copy D3D11 -> NVENC / MFT path:** `WgcGpuStream` (`tethercraft-capture/src/wgc.rs`) + `MftD3d11Encoder` (`tethercraft-codec/src/mft_d3d11.rs`) keep WGC's `ID3D11Texture2D` in VRAM through D3D11 `VideoProcessorBlt` (BGRA8 -> NV12) and `MFCreateDXGISurfaceBuffer` into hardware H.264 MFT.
- [ ] **Adaptive bitrate & quality presets:** Desktop preset (crisp text, low idle bandwidth) vs. Gaming preset (constant high fps, 15-50 Mbps target on LAN/Tailscale, low-latency VBV/CBR).
- [ ] Optional **HEVC 10-bit / HDR10** tone-mapping and **AV1** on RTX 40-series / modern GPUs.

### 2. Low-latency QUIC / UDP media transport (Tier 4)
- [x] Move video and audio frames off TCP onto **QUIC (`quinn` + `rustls`, `crates/tethercraft-net/src/quic.rs`)** using unreliable QUIC datagrams (RFC 9221) for audio and independent unidirectional streams for `FrameH264` video (eliminating head-of-line blocking).
- [x] Keep control, files, exec, and tunnels on a reliable bidirectional QUIC stream (`tethercraft host` listens dual-stack TCP + QUIC/UDP on port 21120; `quic://` dial + GUI toggle + live RTT badge).
- [x] Preserve full TLS 1.3 Ed25519 pinned-key + ChaCha20-Poly1305 E2E security (disjoint explicit nonces on unordered media lanes).

### 3. Live system audio (Tier 4)
- [x] **WASAPI loopback** capture on Windows host (`crates/tethercraft-capture/src/audio.rs`) -> **4:1 IMA-ADPCM** low-latency audio encoding (`crates/tethercraft-net/src/audio_codec.rs`, 20 ms frames = 967 B stereo 48 kHz fitting inside a single QUIC datagram, 0 ms lookahead) -> controller WASAPI `AUTOCONVERTPCM` playback.
- [ ] Optional **Opus** encoder (`encoding = 1`) for ultra-low-bitrate (<64 kbps) mobile links.

### 4. Gaming input (Tier 4/5)
- [ ] **Relative mouse mode** (`PointerLock` / raw mouse delta events) for 3D and FPS games.
- [ ] **Gamepad passthrough:** Virtual Xbox controller on Windows host (ViGEmBus) driven by local USB/Bluetooth controllers on desktop and `GCController` on iOS/iPadOS.
- [ ] **High-refresh pacing:** 60 / 90 / 120 fps target grid matching the client display.

### 5. Safety invariant stays intact
- Gaming Mode is available only for **pre-enrolled `Managed` or `TrustedHelper` peers** (never `Stranger` sessions). R1-R7 anti-scam rules and visible host session indicators remain non-negotiable.
