# `tethercraft-host` (L1 Host Policy, Session Loop & Media Pump)

Host-side security enforcement and live session runtime for **TetherCraft**.
The host is the sole enforcement point: every incoming wire message is checked
against the peer's trust tier (`Stranger`, `TrustedHelper`, `Managed`), active
grants, and R1-R7 anti-scam rules before execution.

## Key Modules

- `serve.rs` - Unified `serve_session(SessionStream, ...)` serving both TCP and
  QUIC/UDP sessions identically (plus `serve_stream` for TCP/relay and
  `serve_one_quic` for QUIC). Runs the SPAKE2 handshake gate, R2 stranger
  recording, R4/R5 foreground-window shield, frame pump, 20 ms IMA-ADPCM audio
  loopback streaming (`Permission::Audio`), live monitor switching, bidirectional
  clipboard (`Permission::Clipboard`), jailed file transfer, exec, power, chat,
  and TCP tunnels.
- `gpu_pump.rs` (Windows) - `ZeroCopyPump` bridging `WgcGpuStream` directly into
  `MftD3d11Encoder` (WGC `ID3D11Texture2D` -> D3D11 VideoProcessor -> NVENC/MFT)
  with automatic fallback to CPU `WgcStream` + `H264Encoder` on unsupported GPU
  drivers or whenever the R4/R5 privacy shield masks the screen.
- `clipboard.rs` - Cross-platform clipboard read/write (1 MiB cap).
- `files.rs` & `sync.rs` - Root-jailed file operations and folder sync planner.
- `health.rs` - Structured "all is well" host health probe (CPU, RAM, NVIDIA GPU,
  fixed disks, Ollama, Docker, editor/agent processes).
- `inject.rs`, `shield.rs`, `sensor.rs`, `privacy.rs` - Validated input
  injection (`enigo`), bank/wallet/password-manager scam shield, and R4-R6 hooks.
