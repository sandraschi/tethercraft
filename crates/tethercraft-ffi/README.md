# `tethercraft-ffi` (L2 C-ABI Static Library for iPadOS / iOS)

Lean pure-Rust static library (`libtethercraft_ffi.a`) exporting a C-ABI
([include/tethercraft_ffi.h](include/tethercraft_ffi.h)) for thin SwiftUI /
Apple `VideoToolbox` iPad & iPhone controllers.

## Design

- **Zero OpenH264 / GUI / SQLite bloat**: depends on `tethercraft-net` with
  `default-features = false, features = ["quic"]`.
- **Hardware decode on iPadOS**: `tether_next_frame` delivers raw Annex-B H.264
  NAL units (`TETHER_FRAME_H264`) directly to Apple's `VTDecompressionSession`
  and decoded 16-bit LE PCM audio (`TETHER_FRAME_AUDIO_PCM16`, decompressed
  from 4:1 IMA-ADPCM QUIC datagrams) to `AVAudioEngine`.
- **Full security**: TLS 1.3 Ed25519 key pinning over QUIC/UDP (`quic://`) plus
  SPAKE2 + ChaCha20-Poly1305 E2E session encryption.

## Cross-compile on macOS for iPadOS

```bash
rustup target add aarch64-apple-ios
cargo build -p tethercraft-ffi --target aarch64-apple-ios --release
# Link target/aarch64-apple-ios/release/libtethercraft_ffi.a in Xcode with
# Bridging-Header importing crates/tethercraft-ffi/include/tethercraft_ffi.h
```
