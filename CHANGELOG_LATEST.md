# TetherCraft v0.13.0 - Multi-session tabs, ConPTY terminal, live quality, auto-clip, WoL & LAN discovery

Major feature release closing five core daily-driver gaps vs RustDesk while
staying 100% pure Rust (MIT OR Apache-2.0) on one unified GUI + CLI + MCP bus.

## What's new in v0.13.0

- **Simultaneous Multi-Session Tabs**: Stay connected to multiple hosts at once
  over TCP or QUIC/UDP, switch tabs in one click without reconnecting, drain
  background frames cleanly, and open more peers with `+ New Session`.
- **Interactive Windows ConPTY Remote Terminal**: Real Windows Pseudo Console
  shell (`TermOpen`/`TermData`/`TermClose`, gated by `Permission::Terminal`,
  audited) with a toggleable `Terminal` dock in the Session toolbar (`Ctrl+C`,
  `Clear`, ANSI-stripped monospace output).
- **Live Video Quality Presets**: Switch `Quality: Best (60fps/12Mbps) |
  Balanced (30fps/6Mbps) | Low (15fps/1.5Mbps)` live from the Session toolbar
  without reconnecting (reconfigures both zero-copy D3D11 NVENC and CPU H.264).
- **Auto-Clipboard Sync**: Toggle `Auto Clip` in the Session toolbar to sync
  local clipboard changes to the host automatically (loop-free hash check).
- **Streaming Large File Transfers (256 MiB + Progress Bar)**: Lifted the 8 MiB
  upload cap to 256 MiB with chunked disk streaming and a live progress bar in
  the two-pane File Manager.
- **Wake-on-LAN & LAN Discovery**: `tethercraft wake <MAC>` sends 102-byte UDP
  magic packets; `tethercraft host` answers UDP port 21121 LAN discovery probes
  and `tethercraft discover [--json]` lists LAN hosts.

## Install (any Windows PC, no checkout, no toolchain)

```powershell
$script = "$env:TEMP\tethercraft-install.ps1"
Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/sandraschi/tethercraft/main/scripts/install-from-release.ps1 -OutFile $script
powershell -NoProfile -ExecutionPolicy Bypass -File $script
```

SHA256-verified, per-user (PATH + Start Menu). Or download `tethercraft.exe` /
`tethercraft-0.13.0-setup.exe` directly from the assets below.
