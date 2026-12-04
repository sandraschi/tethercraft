# TetherCraft v0.14.0 - iPad/iOS C-ABI library, Board Scan LAN + Wake, bidirectional chat & image clipboard

Pure-Rust remote desktop (`tethercraft.exe` + `tethercraft-mcp.exe` + new
`tethercraft-ffi` C-ABI static library for SwiftUI / Apple `VideoToolbox`
iPadOS & iOS controllers).

## What's new in v0.14.0

- **`tethercraft-ffi` C-ABI static library for iPadOS / iOS**: Lean Rust crate
  (`crates/tethercraft-ffi`, `include/tethercraft_ffi.h`, zero OpenH264/GUI/SQLite
  bloat) delivering QUIC/UDP + E2E sessions, raw H.264 Annex-B NALs for Apple
  `VTDecompressionSession`, decoded PCM16 audio for `AVAudioEngine`, and full
  touch/mouse/keyboard/quality input.
- **Board `Scan LAN` + `Wake (WoL)`**: Discover LAN TetherCraft hosts directly
  from the Board sidebar and add them in one click (`quic://<ip>:<port>`), plus
  send Wake-on-LAN magic packets from an inline MAC field.
- **Bidirectional Host <-> Controller Chat**: Host panel now shows incoming
  controller messages and lets the local host user reply straight back to the
  controller's Chat dock.
- **PNG Image Clipboard**: Push local clipboard images (`Send Img`) to the host
  clipboard over `MessageKind::ClipboardImage` (4 MiB PNG cap, gated by
  `Permission::Clipboard`).

## Install (any Windows PC, no checkout, no toolchain)

```powershell
$script = "$env:TEMP\tethercraft-install.ps1"
Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/sandraschi/tethercraft/main/scripts/install-from-release.ps1 -OutFile $script
powershell -NoProfile -ExecutionPolicy Bypass -File $script
```

SHA256-verified, per-user (PATH + Start Menu). Or download `tethercraft.exe` /
`tethercraft-0.14.0-setup.exe` directly from the assets below.
