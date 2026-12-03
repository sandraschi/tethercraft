# Handover: Live Windows WASAPI remote system audio (2026-12-04 00:33 UTC+1)

## What was done
Implemented end-to-end live Windows remote system audio over E2E `MessageKind::AudioFrame`:
- `crates/tethercraft-capture/src/audio.rs`:
  - `AudioCaptureStream`: WASAPI shared-mode loopback (`AUDCLNT_STREAMFLAGS_LOOPBACK`) on the default Windows render endpoint, converts float32/PCM16 mix format to 16-bit signed LE PCM (mono/stereo), bounded `sync_channel(8)` so latency never builds.
  - `AudioPlaybackStream`: WASAPI shared-mode render client using `AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY` so Windows resamples/mixes cleanly to any local audio device.
- `crates/tethercraft-net/src/session.rs` + `rpc.rs`:
  - Compact binary `encode_audio_frame` / `decode_audio_frame` (6-byte header: `rate: u32 LE`, `channels: u8`, `encoding: u8 = 0` PCM16 LE, reserving `1` for Opus later).
  - `rpc()` skips `MessageKind::AudioFrame` alongside video frames so live audio never interferes with RPC replies.
- `crates/tethercraft-host/src/serve.rs`: starts `AudioCaptureStream` on Windows when `!fake_frames` and `Permission::Audio` is authorized (denied for Strangers by R2), draining up to 4 chunks per turn over the ChaCha20-Poly1305 E2E session.
- `crates/tethercraft-app/src/ui.rs`: controller reader thread lazily starts `AudioPlaybackStream` on the first `AudioFrame` received and plays chunks to local speakers until `SessionEnd`.

## Gates
- `cargo fmt --all --check`: clean
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo test`: `capture` 6/6, `net` 19/19, `host` 47/47 (1 ignored), `app` 42/42 (5 GPU goldens ignored) - 0 failures.

## Next priorities
1. **QUIC / UDP media transport (`quinn`)** to eliminate TCP head-of-line blocking on Wi-Fi/WAN.
2. **Opus compression** for `AudioFrame` (`encoding = 1`) for low-bandwidth Kaffeehaus/WAN sessions.
3. **GUI Session toolbar**: monitor switcher dropdown + mute-audio toggle + clipboard shortcut.
4. **Zero-copy D3D11 -> NVENC/MFT** for Tier 4/5 Game Streaming.
