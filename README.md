# TetherCraft

![Tether the robot mascot: a teal cartoon robot holding a glowing tether cable plugged into a monitor](docs/assets/mascot.webp)

> **Owner's Manual (Read on iPhone / Tablet / Desktop)**: Download the [**EPUB 3 e-book**](https://github.com/sandraschi/tethercraft/releases/download/v0.19.0/tethercraft-manual-v0.19.0.epub) (Apple Books, Kindle, Kobo, Calibre) or the [**Print-Ready A5 PDF**](https://github.com/sandraschi/tethercraft/releases/download/v0.19.0/tethercraft-manual-v0.19.0.pdf) ([source files](docs/booklet/)).

> Tell Claude, Cursor, Antigravity, or OpenCode: **install tethercraft from github sandraschi.**

Pure-Rust remote desktop: one `tethercraft.exe` for GUI, CLI, host, and relay server, plus a confirm-gated MCP bridge for agents. Native protocol, SPAKE2 login, pinned host keys, E2E-encrypted sessions, host-enforced permissions, no driver, no cloud account.

- **See the other PC** in a RustDesk-style peer kanban (Ready / First contact / Needs an address) with Board `Scan LAN` + `Wake (WoL)`, full Address Book CRUD, simultaneous **Multi-Session Tabs**, live Session toolbar (transport/RTT badge, monitor switcher, `Quality: Best | Balanced | Low`, audio mute, `Auto Clip` + PNG image clipboard, two-pane 256 MiB streaming File Manager, interactive Windows ConPTY `Terminal` dock, zoom), and skins/backdrops.
- **Stream fast** over dual-stack TCP or **QUIC/UDP** (`quic://`) with zero-copy WGC -> D3D11 VideoProcessor -> hardware H.264 MFT (NVENC/AMF/QSV, automatic OpenH264 fallback) and live WASAPI system audio compressed 4:1 via IMA-ADPCM into single QUIC datagrams.
- **Control it** with keyboard, On-Screen Keyboard, switchable `Mouse | Touch | Trackpad | Gaming` (relative mouse) pointer modes, bidirectional text + PNG image clipboard, streaming files, ConPTY terminal, tunnels, power, health probe, and bidirectional chat - every action permission-gated, IP/CIDR-allowlistable (`--allow-ip`), and audited.
- **Reach it anywhere** over LAN, Tailscale, or the self-hosted E2E relay (`--via`).

## Install (one command, no checkout, no toolchain)

Needs nothing but Windows PowerShell (no `gh`, no login, no toolchain):

```powershell
$script = "$env:TEMP\tethercraft-install.ps1"
Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/sandraschi/tethercraft/main/scripts/install-from-release.ps1 -OutFile $script
powershell -NoProfile -ExecutionPolicy Bypass -File $script
```

Verifies SHA256, installs per-user (PATH + Start Menu), and prints the host quickstart. Details, source build, and uninstall: [INSTALL.md](INSTALL.md).

## 60-second tour (two ends on one machine)

First start `tethercraft` once with no arguments and answer the safety question in the window. A PC
that has not answered it does not host, from the window, the command line or the service.

```powershell
# terminal 1: host with synthetic frames (no GPU needed)
tethercraft host --port 21120 --password-file pw.txt --grants keyboard --fake-frames

# terminal 2: trust the host, then capture a frame
tethercraft book add goliath <host-id-hex> --addr 127.0.0.1:21120 --alias Goliath
tethercraft serve goliath --password-file pw.txt --frames 10 --out frame.ppm
```

Compare the fingerprint words both ends print: that comparison *is* the trust. Drop `--fake-frames` for live capture, or run `tethercraft` with no args to open the window.

## Status in one paragraph

Live today (`v0.18.0`): 13-crate workspace with dual-stack TCP + QUIC/UDP E2E-encrypted sessions, zero-copy WGC -> D3D11 -> NVENC/AMF/QSV hardware H.264 (with vendored OpenH264 fallback, 32.5 fps 1080p loopback measured), live WASAPI system audio (4:1 IMA-ADPCM in QUIC datagrams), multi-monitor switching, live `Quality: Best | Balanced | Low` presets, simultaneous Multi-Session Tabs, interactive Windows ConPTY remote terminal, switchable `Mouse | Touch | Trackpad | Gaming` (relative mouse) pointer modes + On-Screen Keyboard, bidirectional text (`Auto Clip`) and PNG image clipboard (`Send Img`), two-pane 256 MiB streaming File Manager, Board `Scan LAN` (UDP 21121) + Wake-on-LAN, bidirectional Host <-> Controller chat, pre-handshake `--allow-ip` IP/CIDR allowlist, RFC 6238 TOTP CLI (`tethercraft totp`), `tethercraft-ffi` C-ABI staticlib for iPadOS/iOS, Windows host service, relay with one-time-token pairing, and stateful MCP. UI translated (en, de, fr, es, ja, ko, zh) with a Language menu, top button bar or sidebar navigation, Dashboard hero and KPIs, Logs and Tools pages, a Tailnet page, and a floating session HUD. Honest gaps: two-machine LAN glass-to-glass bench, logon-screen/UAC flows (need a Winlogon helper - see [docs/FEATURES.md](docs/FEATURES.md)), and Tier 5 gamepad passthrough. Measured numbers: [docs/BENCH.md](docs/BENCH.md).

## Why not just RustDesk?

RustDesk is mature, Rust, FOSS and popular. Checked against its current docs and
repos (2026-12-12): it has command-line flags but no JSON automation contract
(and an open issue about `--option` silently rewriting config), **no upstream
MCP** (a proposal plus third-party servers, including
`sandraschi/rustdesk-mcp`), no AI, Tailscale only via the manual Security >
Direct IP setting, and an AGPL-3.0 licence. Its relay model is a free public
relay plus a proprietary Server Pro for management.

TetherCraft is different where it matters: every action is a CLI verb and an
MCP tool with `--json` and confirm gates, it stays MIT/Apache, it has
per-capability policy and audit attribution (signed receipts planned), it can
run a local model for assistance without ever giving that model control, and
tailnet is a first-class path (`tethercraft tailnet`, one-click connect, install
probe) instead of a checkbox.

It is not more mature. RustDesk wins on codecs, mobile, NAT and polish today.
Choose TetherCraft for policy, automation and tailnet-first operations, not
because RustDesk "cannot" do something it has not chosen to do. Full comparison
with sources: [docs/COMPETITIVE_ANALYSIS.md](docs/COMPETITIVE_ANALYSIS.md) section 8.

## Where to read next

| Doc | What |
|---|---|
| [INSTALL.md](INSTALL.md) | Install, host setup, service, MCP, uninstall |
| [docs/GUI.md](docs/GUI.md) | Window, menu bar, peer kanban, chat, skins/backdrops, settings, LLM |
| [docs/TOOLS.md](docs/TOOLS.md) | Every CLI verb with flags and permissions |
| [docs/CONFIGURATION.md](docs/CONFIGURATION.md) | Passwords, identity, store, ports, service config |
| [docs/FEATURES.md](docs/FEATURES.md) | Feature matrix vs PRD, what closed, closing plan, real blockers |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Crate map, E2E flow, capture pipeline |
| [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) | Build, gates, commit discipline |
| [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) | Failure modes and fixes |
| [HELP.md](HELP.md) | Full operator guide (also inside the app: Help tab) |
| [skills/tethercraft-remote/SKILL.md](skills/tethercraft-remote/SKILL.md) | Agent skill for driving TetherCraft over MCP |
| [docs/COMPETITIVE_ANALYSIS.md](docs/COMPETITIVE_ANALYSIS.md) | Why TetherCraft exists, RustDesk story, scam mitigation |
| [docs/USE_CASES.md](docs/USE_CASES.md) | Supported vs restricted use cases |
| [docs/GAME_STREAMING.md](docs/GAME_STREAMING.md) | Tier 4/5 game streaming plan (in development) |
| [docs/BENCH.md](docs/BENCH.md) | Measured numbers, loopback and cross-OS |

Scam resistance is the point, not a footnote: R1 install gate, R2 stranger defaults, no silent install, no hidden tray - see [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md).

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```
