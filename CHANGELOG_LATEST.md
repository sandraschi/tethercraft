# TetherCraft v0.16.0

Changes since v0.15.0:

- Session: host keyboard layout hint, OSK auto-select
- HUD auto-hide and OSK US/DE layouts
- Session: floating HUD, fullscreen mode, HUD full toggle
- File manager: binary block handling and resume button
- Transfer: stream uploads to disk, upload resume, CLI get --resume
- Transfer: compact binary blocks and download resume
- Dashboard: agent presence badges from health probe
- Fix UI zoom overlap, add UI scale and runtime LLM model picker
- Dashboard: six-tile overview with throttled thumbnails
- Tailnet GUI page: rescan, honest status, one-click connect
- Tailnet page slice: tailnet verb, dashboard and consent plans
- Web v1: xtask web build recipe and pkg ignore
- Web v1: WebCodecs video and input wiring
- Web v1: end-to-end gateway proof, stage-aware framing
- Web v1: Rust WebSocket client driver, no handwritten JS
- Web v1: interop test vs native host handshake
- Docs: web gateway, ws port, threat item 9, status
- Web v1: browser handshake state machine (WASM-safe)
- Web v1 gateway plus web crate scaffold
- Web client gateway spec for approval
- NAT Phase A4: host register plus heartbeat
- NAT Phase A3: app direct-first plus route verb
- NAT Phase A2: net direct-first helpers plus tests
- NAT Phase A1: plan doc plus server direct addrs
- Relay default port 21116 -> 21126 (RustDesk hbbs/hbbr collision)
- Docs: TOOLS *-real wake/discover/totp rows, host allow-ip and TOTP flags

## Install

Download the per-user `tethercraft-0.16.0-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual is attached as PDF
(print, A5) and EPUB (phone, tablet, e-reader). The exes are unsigned:
Windows SmartScreen may ask, choose "More info" then "Run anyway".

---

_Previous release notes, kept for reference (full history in CHANGELOG.md):_

# TetherCraft v0.15.0 - host 2FA, IP allowlist, gaming input, CI green again

Pure-Rust remote desktop with scam resistance (`tethercraft.exe` +
`tethercraft-mcp.exe`, per-user setup.exe, `tethercraft-ffi` C library for
iPad/iOS controllers).

## What's new in v0.15.0

- **Host TOTP two-factor login** (`--totp-secret-file`) plus `tethercraft totp`
  to create secrets, codes and an authenticator `otpauth://` URI.
- **IP allowlist** (`--allow-ip`, IP or CIDR, repeatable) checked before the
  handshake on TCP and QUIC.
- **Gaming**: relative mouse mode, Xbox controller passthrough (host needs the
  ViGEmBus driver), 60/120 fps presets, tighter frame pacing, HEVC encoder path.
- **Session extras**: address book tags and favourites, view-only laser pointer
  and whiteboard overlay, host cursor updates.
- **CI green again.** v0.12.0 to v0.14.0 shipped while CI was red; this release
  passes fmt, clippy and all workspace tests on Windows and Linux.

Not yet verified end to end: TOTP and 120 fps between two real machines,
controller passthrough with a physical pad.

## Install (any Windows PC, no checkout, no toolchain)

```powershell
$script = "$env:TEMP\tethercraft-install.ps1"
Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/sandraschi/tethercraft/main/scripts/install-from-release.ps1 -OutFile $script
powershell -NoProfile -ExecutionPolicy Bypass -File $script
```

SHA256-verified, per-user (PATH + Start Menu). Or download `tethercraft.exe` /
`tethercraft-0.15.0-setup.exe` directly from the assets below. The exes are
unsigned: Windows SmartScreen may ask, choose "More info" then "Run anyway".
