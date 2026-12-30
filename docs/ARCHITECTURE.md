# TetherCraft Architecture

TetherCraft is a pure-Rust workspace (MIT OR Apache-2.0) built around a single
policy-enforced command bus shared by the GUI, CLI, Windows host service, and
MCP server.

## Workspace layout (13 crates)

| Crate | Layer | Responsibility |
|---|---|---|
| `tethercraft-core` | L1 | Permissions, peer tiers (R2), onboarding state (R1), scam shield (R4), risk scoring (R5), evidence bundle (R6), audit events, IP/CIDR allowlist (`allowlist.rs`), RFC 6238 TOTP 2FA (`totp.rs`) |
| `tethercraft-proto` | L1 | Native versioned wire envelope (`serde` + `postcard`), Tier 1-4 message kinds (video, audio, input, quality, clipboard text/PNG, streaming files, ConPTY terminal, chat), strict parser bounds |
| `tethercraft-net` | L1 | Ed25519 identity + 8-word fingerprints, SPAKE2 PAKE handshake, ChaCha20-Poly1305 E2E session cipher (control + explicit-nonce media lanes), QUIC/UDP (`quinn` + `rustls` ring, Ed25519 cert pinning), 4:1 IMA-ADPCM audio codec, UDP 21121 LAN discovery + Wake-on-LAN (`lan.rs`), relay client, RPC helpers |
| `tethercraft-capture` | L1 | Persistent Windows Graphics Capture (`WgcStream`), zero-copy GPU texture callback (`WgcGpuStream`), multi-monitor enumeration, WASAPI loopback capture & speaker playback (`audio.rs`) |
| `tethercraft-codec` | L1 | Windows Media Foundation hardware H.264 MFT (`mft.rs`, NVENC/AMF/QSV), zero-copy D3D11 VideoProcessor -> MFT (`mft_d3d11.rs`), vendored Cisco OpenH264 software fallback (`h264.rs`), `.tetherrec` recording |
| `tethercraft-input` | L1 | Input event types (keyboard, mouse, touch, relative `MouseDelta` for `Gaming` mode) and bounds validation |
| `tethercraft-host` | L1 | Host session loop (TCP + QUIC with pre-handshake `--allow-ip` CIDR filtering), `ZeroCopyPump` (WGC -> D3D11 -> NVENC with CPU/mask fallback and live `QualitySet`), 20 ms IMA-ADPCM audio pump, interactive Windows ConPTY pseudo-console (`conpty.rs`), per-message policy enforcement, enigo injection, text + PNG image clipboard, jailed 256 MiB streaming file manager, exec, power, TCP tunnels, bidirectional chat, health probe |
| `tethercraft-server` | L1 | Self-hosted rendezvous + relay server (`await_bridge`, `bridge`, `check`, `claim` opaque byte pipe) |
| `tethercraft-store` | L1 | SQLite address book (pinned keys, tiers, aliases), settings, audit log |
| `tethercraft-mcp` | L2 | Stateful stdio MCP server over live sessions (confirm-gated mutating tools, audited) |
| `tethercraft-ffi` | L2 | C-ABI static library + `include/tethercraft_ffi.h` exposing `tethercraft-net` sessions to native iPadOS/iOS SwiftUI + `VideoToolbox` clients |
| `tethercraft-app` | L2/L3 | Main binary: CLI verbs (incl. `discover`, `wake`, `totp`), headless controller, dual-stack TCP+QUIC host, server/service runners, and egui controller window (Board + `Scan LAN` + `Wake` + Address Book CRUD, Multi-Session Tabs, Session toolbar + RTT badge + `Quality` + `Mouse|Touch|Trackpad|Gaming` + OSK + `Auto Clip`/`Send Img`, ConPTY `Terminal` dock, two-pane File Manager, bidirectional Chat, Help) |
| `tethercraft-probe` | L2 | Lean musl-compatible headless controller for cross-OS Linux -> Windows testing (no GUI/codec/capture/QUIC deps) |
| `tethercraft-web` | L2 | Rust-only WASM browser controller v1: handshake state machine (SPAKE2 + Ed25519 pin + ChaCha20-Poly1305), frame reader/writer for the `21127` WebSocket gateway, TOFU words |

## Session crypto and transport flow

1. **Identity + TOFU**: Each PC holds one persistent Ed25519 keypair (8-word fingerprint), used by the window, the CLI, the MCP server and the host. Known peers pin the key; mismatches fail closed (`Denied`). First contact records the key with an out-of-band verification warning (CLI stderr + GUI `TofuNotice` banner).
2. **Dual-stack TCP + QUIC/UDP**: `tethercraft host` binds both TCP and QUIC/UDP on the same port (default `21120`). Controllers dial TCP with `host:21120` or QUIC/UDP with `quic://host:21120` (or the GUI Connect modal checkbox). Over QUIC, TLS 1.3 carries a pure-Rust self-signed Ed25519 X.509 certificate pinned directly to the host's device key.
3. **SPAKE2 PAKE**: Controller and host authenticate the password via SPAKE2 over Ed25519 with explicit `OtpProof` confirmation (different per direction) and a host-side login limit shared by all connections. The same `OtpProof` carries an Ed25519 signature over the whole exchange, so each side proves it holds the key it showed (exchange version 2, since 0.20.0; older peers are refused). No password hash or guessable challenge crosses the wire.
4. **End-to-end ChaCha20-Poly1305 AEAD**: Immediately after `OtpProof` and before `SessionStart`, both sides derive independent directional 256-bit keys via SHA-256 bound to the SPAKE2 shared secret and both Ed25519 device public keys (`k_c2h`, `k_h2c`). Ordered control frames use sequential nonces (`[0,0,0,0] || seq`); unordered QUIC media lanes (datagrams and uni-streams) use mathematically disjoint explicit nonces (`b"MEDI" || seq`).
5. **QUIC multi-lane demux**: Reliable bidirectional stream for handshake/input/files/clipboard/control; independent unidirectional streams for `FrameH264` video (zero head-of-line blocking against input/audio); unreliable QUIC datagrams (RFC 9221) for 4:1 IMA-ADPCM `AudioFrame` packets (`967 B <= MTU`).
6. **Full-duplex split**: `SessionStream::clone_session()` shares directional `Arc<Mutex<DirCipher>>` state across the reader and writer threads on both host and controller so nonce reuse is structurally impossible.
7. **NAT relay (`--via`)**: When direct dial is unavailable, host and controller pair via `tethercraft-server` using one-time claim tokens. Because E2E encryption runs inside `SessionStream`, the relay only pipes opaque ciphertext and cannot read or tamper with frames, input, files, or exec. Controllers try direct candidates first (stored addr plus rendezvous-advertised listener addrs, 2 s each) and fall back to the relay; `route <peer>` shows the plan without opening a session.
8. **WebSocket gateway (`21127`)**: Browsers cannot open raw TCP or QUIC. `tethercraft server --ws-port 21127` accepts a plain WebSocket, translates the browser to a normal controller over the local TCP relay, and pipes opaque bytes both ways after the bridge handshake. TLS is terminated by the operator's reverse proxy in v1. `tethercraft-web` (Rust/WASM) runs the same SPAKE2 + pin + ChaCha20-Poly1305 handshake and the same 4-byte length-prefixed frames.

## File transfer

Whole files move as length-prefixed chunks. v1 of the compact path uses
`FileBlockBin`/`FileChunkBin`: postcard-encoded `{req_id, offset, eof, data}`
with raw bytes, which is less than half the wire size of the hex-JSON
`FileBlock`. The controller sends or receives all chunks in one burst and waits
for `FileDone`, so the wire is pipelined rather than acknowledged per chunk.
`FileReq.offset` resumes a download at an absolute byte offset; the host sends
suffix blocks whose offsets match the file, and the receiver appends. Uploads
stream chunk by chunk straight to the destination file and keep the existing
prefix when `FilePutReq.offset` is set, so a dropped upload resumes instead of
restarting; the host refuses a resume offset larger than the bytes it has.
`files get --resume` exposes download resume from the CLI.

## Video capture, zero-copy GPU encode, and audio pipeline
```
Zero-copy GPU fast path (Windows live H.264 + hardware MFT):
  WGC (OS compositor, ID3D11Texture2D BGRA8 in VRAM)
    -> WgcGpuStream (zero staging texture, zero CPU DMA)
    -> D3D11 VideoProcessorBlt (BGRA8 -> NV12 directly in VRAM)
    -> MFCreateDXGISurfaceBuffer + IMFDXGIDeviceManager
    -> Windows Media Foundation H.264 MFT (NVENC / AMF / Quick Sync)
    -> bounded mpsc::sync_channel(2) -> SessionStream (QUIC uni-stream / TCP)
    -> Controller StreamDecoder (OpenH264 -> RGBA) -> egui texture

CPU fallback path (non-HW GPU, synthetic frames, or R4/R5 privacy mask):
  WgcStream (BGRA8) -> H264Encoder (MFT or vendored OpenH264) -> SessionStream

Remote system audio (Windows WASAPI, Permission::Audio):
  WASAPI Loopback -> 20 ms chunks -> 4:1 IMA-ADPCM (967 B stereo 48 kHz)
    -> SessionStream (QUIC unreliable datagram / TCP)
    -> Controller decode_audio_frame_pcm -> WASAPI AUTOCONVERTPCM speaker
```

Measured on Goliath (real 1920x1080 desktop, release build, loopback): 32.5 fps end-to-end (incl. handshake and WGC startup), ~485 B/frame average on desktop content, 0 codec fallbacks. See [BENCH.md](BENCH.md).

## Security and scam-resistance boundaries

- **Pre-handshake IP/CIDR allowlist (`--allow-ip`)**: When configured on `tethercraft host`, non-matching source IPs/CIDRs are dropped immediately on TCP and QUIC accept before any handshake or protocol frame is parsed.
- **Host is the sole enforcement point**: Every `InputEvent`, file op, ConPTY terminal, exec, tunnel, and power message is checked against the peer's tier (`Stranger`, `TrustedHelper`, `Managed`) and explicit session grants on the host.
- **R1-R7 in code**: See [THREAT_MODEL.md](THREAT_MODEL.md) and [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md).
