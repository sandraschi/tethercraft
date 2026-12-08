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