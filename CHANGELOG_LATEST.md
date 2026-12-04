# TetherCraft v0.12.0 - QUIC/UDP, zero-copy D3D11 NVENC, compressed audio, GUI file manager

Pure-Rust remote desktop (`tethercraft.exe` for GUI, CLI, dual-stack host,
relay server, and Windows service; `tethercraft-mcp.exe` for confirm-gated MCP
automation).

## What's new in v0.12.0

- **QUIC/UDP multi-lane transport**: `tethercraft host` now listens dual-stack
  on TCP + QUIC/UDP (port 21120). Enable `QUIC/UDP (low latency)` in the GUI
  Connect modal or dial `quic://host:21120` from CLI. Pins the host's Ed25519
  key in TLS 1.3 and separates control (reliable bi-stream), H.264 video
  (independent uni-streams), and audio (unreliable QUIC datagrams) so packet
  loss never head-of-line blocks input.
- **Zero-copy WGC -> D3D11 -> NVENC/AMF/QSV H.264 (Windows)**: Keeps desktop
  frames in GPU VRAM through D3D11 VideoProcessor (BGRA8 -> NV12) into Windows
  Media Foundation hardware H.264 MFT, with automatic CPU WGC + vendored
  OpenH264 fallback.
- **Live remote system audio (Windows WASAPI + 4:1 IMA-ADPCM)**: Captures host
  system audio (`Permission::Audio`), compresses 20 ms 48 kHz stereo chunks to
  967 bytes so every packet fits in a single QUIC datagram, and plays back
  locally with a toolbar mute toggle.
- **GUI upgrades**: Live Session toolbar (`QUIC <ms>` / `TCP` RTT badge,
  monitor switcher, audio mute, Get/Send Clip, Screenshot, zoom presets),
  two-pane E2E File Manager (`Files`), full Address Book CRUD (`+ Add`, `Edit`,
  `Remove`, `Promote`, `Demote`), and a new `QUIC, GPU & Audio` in-app Help tab.
- **Multi-monitor, clipboard & health check**: `monitors ls|select`,
  `clipboard get|set`, and `tethercraft health [--json]` (plus matching MCP tools).

## Install (any Windows PC, no checkout, no toolchain)

```powershell
$script = "$env:TEMP\tethercraft-install.ps1"
Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/sandraschi/tethercraft/main/scripts/install-from-release.ps1 -OutFile $script
powershell -NoProfile -ExecutionPolicy Bypass -File $script
```

SHA256-verified, per-user (PATH + Start Menu). Or download `tethercraft.exe` /
`tethercraft-0.12.0-setup.exe` directly from the assets below.

## Quick host + QUIC connect

```powershell
tethercraft host --port 21120 --password-file .\pw.txt --grants keyboard,clipboard,file,audio
tethercraft book add goliath <host-id-hex> --addr quic://<HOST-IP>:21120 --alias Goliath
tethercraft   # opens the GUI window
```
