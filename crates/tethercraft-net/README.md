# `tethercraft-net` (L1 Crypto, Transport & Audio Codec)

Device identity, end-to-end session encryption, multi-lane QUIC/UDP and TCP
transports, relay pairing, and low-latency compressed audio framing.

## Modules

- `lib.rs` - Ed25519 device key generation, 8-word human-verifiable fingerprints,
  SPAKE2 password-authenticated key exchange (`PakeHandshake`), pinned-key
  enforcement (`PinnedTransport`), and host-side `LoginRateLimiter`.
- `session.rs` - `SessionStream` (unified TCP + QUIC transport), `host_handshake`
  and `controller_handshake`, ChaCha20-Poly1305 AEAD E2E session cipher
  (directional `k_c2h`/`k_h2c` keys bound to SPAKE2 + both Ed25519 keys),
  `dial_session` (`quic://host:port` for QUIC/UDP, bare `host:port` for TCP),
  relay `relay_connect`/`relay_await`, and `AudioFrame`/`FrameH264` codecs.
- `quic.rs` (feature `quic`, enabled by default) - `quinn` 0.11 + `rustls` 0.23
  (`ring` provider, no CMake/NASM needed on Windows) over UDP:
  - Pure-Rust self-signed Ed25519 X.509 v3 DER certificate and PKCS#8 v1 key
    encoder (no `rcgen` dependency).
  - Custom TLS 1.3 `ServerCertVerifier` pinning the host's exact 32-byte Ed25519
    public key at the QUIC handshake layer.
  - Three-lane session demuxer: reliable bidirectional stream for handshake and
    control/input/files/clipboard/exec/health, independent unidirectional streams
    for `FrameH264` video (zero head-of-line blocking of input/audio), and
    unreliable QUIC datagrams (RFC 9221) for `AudioFrame` packets `<= MTU`.
  - Domain-separated explicit-nonce E2E encryption (`b"MEDI" || seq`) for
    unordered media lanes so nonces never collide with the ordered control stream.
  - `QuicStream::rtt()` exposes smoothed QUIC round-trip time.
- `audio_codec.rs` - Pure-Rust 4:1 IMA-ADPCM (`encoding = 2`) with per-packet
  seeded `step_index` and self-contained `(predictor, step_index)` headers.
  Compresses 20 ms 48 kHz stereo PCM from 3,840 bytes to 967 bytes so every
  audio packet fits inside a single 1,200-byte QUIC UDP datagram with zero
  codec lookahead and instant recovery after a dropped datagram.
- `rpc.rs`, `sealed.rs`, `update.rs` - Request/response RPC helpers, sealed
  secret blobs, and signed update verification.

## Features

- `default = ["h264", "quic"]`
- `h264` - Enables `StreamDecoder` H.264 decoding via `tethercraft-codec/h264`.
- `quic` - Enables `quic.rs` (`quinn`, `rustls`, `tokio`, `bytes`). Disabled by
  `tethercraft-probe` (`default-features = false`) for lean cross-OS builds.
