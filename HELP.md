# TetherCraft Help & Operator Guide

Pure-Rust remote desktop with native wire protocol, SPAKE2 authentication, ChaCha20-Poly1305 E2E session encryption, persistent WGC 1080p H.264 capture, host-enforced scam resistance (R1-R7), unified CLI, egui controller window, and stdio MCP server.

This file is compiled into the program. Its first seven sections are the tabs of the Help Center (Help menu); the whole file is under Help > Project Files & Docs.

## Get Started

Two ends on one machine, so you can try everything before a second PC is involved.

1. **Install and open the window.** Run `tethercraft-0.16.1-setup.exe` (per-user, no admin rights) or the one-line installer in [INSTALL.md](INSTALL.md), then start TetherCraft from the Start menu. The first time, the window asks: *"Did someone call, email, text or show a pop-up telling you to install this?"* Read it, wait out the 20 seconds, and answer. *No* opens hosting. *Yes* or *not sure* sounds a siren and keeps this PC outgoing-only for 24 hours, with a yellow banner. Until the question is answered, this PC does not host at all, from the window, the command line or the service.
2. **Host on this PC.** Put a password in a file, then run `tethercraft host --port 21120 --password-file pw.txt --grants keyboard --fake-frames` in a terminal. It prints `hosting on 0.0.0.0:21120 (TCP + QUIC/UDP)`, the host id, and eight fingerprint words. `--fake-frames` sends synthetic frames, so no GPU is needed; drop it on Windows for live Windows Graphics Capture (WGC) with hardware H.264 or OpenH264. A small always-on-top host panel opens: every incoming session needs a click there.
3. **Add the host to your address book.** In the window, press **+ Add** in the Peers sidebar, or run `tethercraft book add goliath <host-id-hex> --addr 127.0.0.1:21120 --alias Goliath`. The card appears on the Board under **First contact**.
4. **Connect.** Double-click the card (or select it and press **Connect**). Type the password in the masked field and press Connect. Accept on the host panel. The first time, a banner shows the host's eight words: compare them with the words the host printed. That comparison is the trust, not a certificate authority. The live session opens on the **Session** tab with a floating toolbar and an always-visible **End session** button.
5. **Look around and end the session.** Try the Dashboard (numbers for peers, sessions and hosting), the Logs page (what this window did) and the Tools page (every command and MCP tool). Press **End session** when you are done. For a run without a window: `tethercraft serve goliath --password-file pw.txt --frames 10 --out frame.ppm` saves captured frames, and `tethercraft connect goliath --headless out.ppm` saves one.

`start.bat` (or `.\start.ps1`) builds and launches the window from a source checkout. The full CLI and MCP reference is [docs/TOOLS.md](docs/TOOLS.md).

## Functions

What TetherCraft does, where it lives in the window, and the matching command. Every command takes `--json`.

- **Address book and trust.** Board tab and Peers sidebar (+ Add, Edit, Remove). `tethercraft book add|rm|promote|demote`, `peers`, `peer-info`, `config export|import`. Every new peer is a **stranger** (view-only, 30-minute cap, recorded). Promotion to trusted helper takes two steps 24 hours apart, from this PC only.
- **Find PCs.** Board > Scan LAN (UDP 21121), Tailnet tab (Tailscale peers and whether TetherCraft answers), Wake for Wake-on-LAN. `discover`, `tailnet`, `wake`, `route` (which path a session would take, without opening one).
- **Live sessions.** Session tab: screen, keyboard, mouse, touch, trackpad and gaming pointer modes, on-screen keyboard, monitor switch, quality presets (Best, Balanced, Low), audio, clipboard text and images, fullscreen (F11). Several sessions at once as tabs; the Dashboard shows them as tiles. `connect`, `serve`, `screenshot`, `monitors`, `clipboard`.
- **Files and folders.** Session toolbar > Files (two panes, resume). `files ls|get|put|mv|rm|mkdir`, `sync` (content hashes, `--dry-run`), `broadcast-file`, `collect-files`, `batch`.
- **Remote shell and power.** Terminal dock (Windows ConPTY). `exec`, `tunnel`, `restart`, `shutdown`, `lock`. All need the matching host grant.
- **Chat.** Chat dock (opens when the host writes). Your lines are marked `[delivered]` when the host confirms them. `chat`.
- **Hosting.** `host`, the host panel, and the Windows service (`service install|start|stop|uninstall`). `server` runs your own relay.
- **Records.** Logs tab (this window), `audit` (this PC's audit log), `recordings` (stranger sessions are recorded on the host).
- **Help for agents.** `tethercraft-mcp` and the bundled skill (Help > Bundled Skills).

### Crates

- **Core & Policy (`tethercraft-core`, `tethercraft-host`)**: Command bus, per-message permission checks, peer tiers (`R2`), install-time onboarding gate (`R1`), mobile gesture/pacing groundwork, and audit log events.
- **Wire & Crypto (`tethercraft-proto`, `tethercraft-net`)**: Native `serde` + `postcard` versioned wire schema, Ed25519 device keys, 8-word fingerprints, SPAKE2 PAKE handshake, and ChaCha20-Poly1305 E2E session encryption over direct TCP, QUIC and relayed (`--via`) connections.
- **Capture, Codec & Input (`tethercraft-capture`, `tethercraft-codec`, `tethercraft-input`)**: Persistent Windows WGC capture (`WgcStream` BGRA8), hardware H.264 with vendored Cisco OpenH264 (`ScreenContentRealTime`) as fallback, and host-permission-gated input injection.
- **Storage, Server & Cross-OS Probe (`tethercraft-store`, `tethercraft-server`, `tethercraft-probe`)**: SQLite address book & audit store, self-hosted rendezvous/relay server (opaque E2E byte pipe), and headless Linux-musl cross-compilable controller probe.
- **CLI, GUI & MCP (`tethercraft-app`, `tethercraft-mcp`)**: Unified CLI with `--json`, egui controller window, and stateful stdio MCP server (read tools open, mutating tools need `confirm=true`).

## Usage (GUI, CLI & MCP)

### In the window

Connect to a PC you have added: on the **Board**, double-click its card. The Connect dialog opens with the address filled in. Type the password, tick **QUIC/UDP** for lower latency on a good network, tick **View only** if you only want to look, and press **Connect**. The person at the host clicks Accept on their panel. You land on the **Session** tab: the remote screen, and a toolbar with the transport and round-trip time (`QUIC 4 ms` or `TCP`), Quality, Files, Terminal, Clip and End session. Press **F11** for fullscreen; **Esc** leaves it.

### On the command line

Every verb prints plain text, or JSON with `--json`. Show this PC's identity:

```powershell
tethercraft --json id
```
```json
{"fingerprint":"44d4be84...","id":"bc6d971d...","words":"igloo iguana olive sequoia brine teal yak lemur"}
```

Add a host and see the path a session would take, without opening one:

```powershell
tethercraft book add goliath 472ed55f... --addr 192.168.1.20:21120 --alias Goliath
tethercraft route goliath
```
```text
added goliath
route for goliath: direct 192.168.1.20:21120, else relay (direct-only (no --via))
```

Passwords never go on the command line: put them in a file and pass `--password-file`. Prefix an address with `quic://` for QUIC/UDP.

### For agents (MCP)

`tethercraft-mcp` is a standard MCP server over standard input and output (protocol 2025-06-18; 2025-03-26 and 2024-11-05 also accepted). Add it to any MCP client. For Claude Desktop, in `claude_desktop_config.json`, with your own user name:

```json
{ "mcpServers": { "tethercraft": {
  "command": "C:\\Users\\you\\AppData\\Local\\Programs\\TetherCraft\\tethercraft-mcp.exe" } } }
```

The client then sees 30 tools, each with an input schema. Read-only tools (`status`, `peers`, `health`, `audit` and the others) answer at once. Tools that change something (`connect`, `file_put`, `exec`, `chat_send` and the others) answer with an error result until the call carries `"confirm": true`, so the agent has to come back to you first; every call lands in the audit log either way. Start with `peers`, then `connect` with a peer id and a `password_file`. A raw call looks like this:

```text
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"status","arguments":{}}}
```

Scripts written for the older line format (`{"method":"status"}` without `jsonrpc`) still get the old reply. The bundled skill (Help > Bundled Skills) describes the tools for an agent.

## Tips & Tricks

- **Check the eight words out loud.** On first contact, read the host's eight words to the person at the other end over the phone or in person. If they match, the key is pinned and every later connect refuses a different one.
- **Prefer Tailscale over a relay.** The Tailnet tab (or `tethercraft tailnet`) lists your Tailscale PCs and whether TetherCraft answers on each; one click connects. Restrict a host to the tailnet with `--allow-ip 100.64.0.0/10`.
- **Dry runs first.** `tethercraft route <peer>` shows the path without opening a session; `tethercraft sync ... --dry-run` shows what would be copied; deletes in `sync` need both `--delete` and `--confirm`.
- **Resume, do not restart.** `tethercraft files get --resume` (and Resume in the Files panel) continues a partial download from where it stopped.
- **Keep background sessions cheap.** On the Dashboard, **Throttle background to Low** sends 15 fps and 1500 kbps to every open session; pick Low in the Quality menu on a slow link.
- **Find anything in the window's history.** The Logs tab filters this window's audit lines (every word must match) and saves them to a file. The Tools tab has a Copy button for every command.
- **Two-factor for a host you leave running.** `tethercraft totp generate` makes a secret; host with `--totp-secret-file` and every incoming login also needs the six-digit code.
- **Change the look.** View > Skin switches between the six skins at once (one of them light); Settings (Ctrl+,) has backdrops, card styles and the UI scale.

## Common Pitfalls & Safety

- **A caller tells you to install or start this.** That is the scam this program is built against. Microsoft, Apple, banks and the police never call you to install remote software. Answer the safety question truthfully; *yes* or *not sure* blocks hosting for 24 hours. Hang up.
- **Granting more than viewing.** `file`, `terminal`, `tunnel` and `restart` grants let the other side read and delete your files, run programs as you, reach your network and reboot the PC. A stranger never gets files, terminal, tunnel, privacy, screen blanking, input blocking or unattended access, whatever you grant; give the rest only to people you know.
- **Recordings hold what was on screen.** Stranger sessions are recorded on the host (`tethercraft recordings` lists them), so a recording can contain passwords, mail or bank pages. They stay on that PC; delete them when you no longer need them.
- **A changed host key.** When a known PC suddenly shows a different key, the connect is refused. Do not just re-add it: the PC may have been reinstalled, or something sits in between. Compare the eight words again first.
- **Passwords in plain sight.** Never pass a password on the command line or paste it into chat; use `--password-file` and keep that file private.
- **Running your own relay.** The relay never sees screen or keys (everything is end-to-end encrypted), but its operator sees who connects to whom, when, and how much data flows.
- **Limits of the guard rails.** The safety answer is a plain file in your profile: it stops a caller who dictates commands, not software already running on the PC. Release programs are not code-signed yet; check them against `SHA256SUMS.txt`.

## Planned Extensions

Status as of 2026-12-13. Rows move to done only with a test or a measurement ([docs/FEATURES.md](docs/FEATURES.md)).

- **Linux and macOS**, controller and host. Planned; Windows is the only platform today.
- **Logon screen, UAC prompts and Ctrl+Alt+Del** on the host. Planned; needs a helper on the Windows logon desktop with its own threat model.
- **Session receipts and per-capability consent.** Designed in [docs/CONSENT_RECEIPTS_PLAN.md](docs/CONSENT_RECEIPTS_PLAN.md), not built.
- **NAT traversal phase B** (UDP hole punching for QUIC, relay as fallback). Phase A is done ([docs/NAT_TRAVERSAL.md](docs/NAT_TRAVERSAL.md)).
- **Web client.** Handshake, video and input work through the WebSocket gateway; audio and saving the pinned key in the browser are open ([docs/WEB_CLIENT_PLAN.md](docs/WEB_CLIENT_PLAN.md)).
- **Safety hardening:** sign the onboarding answer with the host key; fuzz every parser in CI; code-sign releases.
- **Translations** of the window. Planned.
- **Game streaming and gamepad passthrough** (Tier 4 and 5). In development ([docs/GAME_STREAMING.md](docs/GAME_STREAMING.md)); iOS and Android controllers are planned ([docs/IOS_PLAN.md](docs/IOS_PLAN.md)).

## Other Crafts

TetherCraft is a standalone craft app. It never changes upstream Storytold repositories, and no other craft depends on it to work.

| Craft | What flows in or out | How |
| :--- | :--- | :--- |
| DevCraft | Host health: CPU, RAM, GPU, disks, and whether watched agent apps (Ollama, Docker, OpenCode, Antigravity, Cursor) are running | `tethercraft health --json`, on this PC or on a peer over a session |
| Any craft or agent with an MCP client | Session control: connect, files, exec, chat, screenshots, with confirm gates | `tethercraft-mcp`, a standard MCP server over standard input and output |
| Storytold craft apps (PhotoCraft, WordCraft and the rest) | Nothing today | - |

## Scam Resistance & Safety Invariants (R1-R7)

- **R1 (Install Gate)**: First run asks *"Did someone call, email, text or show a pop-up telling you to install this?"* with a 20-second wait. Answering *yes* or *not sure* locks the host into 24-hour outgoing-only mode with a visible banner. Since 0.16.1 the `host` command and the service obey the same gate.
- **R2 (Stranger Defaults)**: Every unknown peer starts in the **Stranger** tier: view-only, no file transfer, no terminal, no privacy mode/blanking, no input blocking, no unattended access, 30-minute hard cap, and local recording enabled.
- **R3-R6**: Trusted-helper promotion requires an in-person token or 24-hour cooling period; Scam Shield blurs/blocks banking/password windows in Stranger sessions; risk scoring can freeze input and capture an evidence bundle with one-click block.
- **R7**: Consumer builds always enforce R1 - no onboarding-free QuickSupport executable and no stealth/hidden tray mode.

## Use Cases (Supported vs. Not Supported)

- **Supported:** Own machines over LAN/Tailscale, safe family IT support (with R1-R7 guardrails), scripted CLI and confirm-gated MCP agent automation, self-hosted E2E NAT relay (`tethercraft server`), planned Tier 5 iOS/Android mobile controllers ([docs/IOS_PLAN.md](docs/IOS_PLAN.md)), and planned Tier 4/5 low-latency **Game Streaming** (under development / TODO, [docs/GAME_STREAMING.md](docs/GAME_STREAMING.md)).
- **Restricted / Not Supported:** Onboarding-free full-control QuickSupport for strangers, covert/stealth monitoring or hidden tray, silent consumer install / RMM-MDM, screen blanking for Strangers, and public vendor-operated cloud relay. Full rationale and competitive comparison in [docs/USE_CASES.md](docs/USE_CASES.md) and [docs/COMPETITIVE_ANALYSIS.md](docs/COMPETITIVE_ANALYSIS.md).

## Crate Documentation

- [tethercraft-core](crates/tethercraft-core/README.md) | [tethercraft-proto](crates/tethercraft-proto/README.md) | [tethercraft-net](crates/tethercraft-net/README.md) | [tethercraft-capture](crates/tethercraft-capture/README.md) | [tethercraft-codec](crates/tethercraft-codec/README.md) | [tethercraft-input](crates/tethercraft-input/README.md)
- [tethercraft-host](crates/tethercraft-host/README.md) | [tethercraft-server](crates/tethercraft-server/README.md) | [tethercraft-store](crates/tethercraft-store/README.md) | [tethercraft-mcp](crates/tethercraft-mcp/README.md) | [tethercraft-app](crates/tethercraft-app/README.md) | [tethercraft-probe](crates/tethercraft-probe/README.md)
