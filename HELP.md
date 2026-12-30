# TetherCraft Help & Operator Guide

Pure-Rust remote desktop with native wire protocol, SPAKE2 authentication, ChaCha20-Poly1305 E2E session encryption, persistent WGC 1080p H.264 capture, host-enforced scam resistance (R1-R7), unified CLI, egui controller window, and stdio MCP server.

This file is compiled into the program. Its first seven sections are the tabs of the Help Center (Help menu); the whole file is under Help > Project Files & Docs.

## Get Started

Two ends on one machine, so you can try everything before a second PC is involved.

1. **Install and open the window.** Run the `setup.exe` from the release page (per-user, no admin rights) or the one-line installer in [INSTALL.md](INSTALL.md), then start TetherCraft from the Start menu. The first time, the window asks: *"Did someone call, email, text or show a pop-up telling you to install this?"* Read it, wait out the 20 seconds, and answer. *No* opens hosting. *Yes* or *not sure* sounds a siren and keeps this PC outgoing-only for 24 hours, with a yellow banner. Until the question is answered, this PC does not host at all, from the window, the command line or the service.
2. **Host on this PC.** Put a password in a file, then run `tethercraft host --port 21120 --password-file pw.txt --grants keyboard --fake-frames` in a terminal. It prints `hosting on 0.0.0.0:21120 (TCP + QUIC/UDP)`, the host id, and eight fingerprint words. The first time, Windows asks whether TetherCraft may use the network: allow it. `--fake-frames` sends synthetic frames, so no GPU is needed; drop it on Windows for live Windows Graphics Capture (WGC) with hardware H.264 or OpenH264. A small always-on-top host panel opens: every incoming session needs a click there.
3. **Add the host to your address book.** In the window, press **+ Add** in the toolbar above the Board cards, or run `tethercraft book add goliath <host-id-hex> --addr 127.0.0.1:21120 --alias Goliath`. The card appears on the Board under **First contact**.
4. **Connect.** Double-click the card (or select it and press **Connect**). Type the password in the masked field and press Connect. Click **Allow** on the host panel. If the picture is plain grey, the scam protection covers it: with both ends on one PC, TetherCraft itself is in front, which counts as a risk. Click **I know this person, continue** on the host panel. The first time, a banner shows the host's eight words: compare them with the words the host printed. That comparison is the trust, not a certificate authority. The live session opens on the **Session** tab with a floating toolbar and an always-visible **End session** button.
5. **Look around and end the session.** Try the Dashboard (numbers for peers, sessions and hosting), the Logs page (what this window did) and the Tools page (every command and MCP tool). Press **End session** when you are done. For a run without a window: `tethercraft serve goliath --password-file pw.txt --frames 10 --out frame.ppm` saves captured frames, and `tethercraft connect goliath --headless out.ppm` saves one.

`start.bat` (or `.\start.ps1`) builds and launches the window from a source checkout. The full CLI and MCP reference is [docs/TOOLS.md](docs/TOOLS.md).

## Functions

What TetherCraft does, where it lives in the window, and the matching command. Every command takes `--json`.

- **Address book and trust.** The Board and its toolbar (+ Add, Edit, Remove, Promote, Demote, Scan LAN, Wake). `tethercraft book add|rm|promote|demote`, `peers`, `peer-info`, `config export|import`. Every new peer is a **stranger** (view-only, 30-minute cap, recorded). Promotion to trusted helper takes two steps 24 hours apart, from this PC only.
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

Connect to a PC you have added: on the **Board**, double-click its card. The Connect dialog opens with the address filled in. Type the password, tick **QUIC/UDP** for lower latency on a good network, tick **View only** if you only want to look, and press **Connect**. The person at the host clicks **Allow** on their panel. You land on the **Session** tab: the remote screen, and a toolbar with the transport and round-trip time (`QUIC 4 ms` or `TCP`), Quality, Files, Terminal, Clip and End session. Press **F11** for fullscreen; **Esc** leaves it.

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
- **Dry runs first.** `tethercraft route <peer>` shows the path without opening a session; `tethercraft sync ... --dry-run` shows what would be copied; deletes in `sync` need `--delete`, `--confirm` and one direction (`--direction push` or `pull`).
- **Resume, do not restart.** `tethercraft files get --resume` (and Resume in the Files panel) continues a partial download from where it stopped.
- **Keep background sessions cheap.** On the Dashboard, **Throttle background to Low** sends 15 fps and 1500 kbps to every open session; pick Low in the Quality menu on a slow link.
- **Find anything in the window's history.** The Logs tab filters this window's audit lines (every word must match) and saves them to a file. The Tools tab has a Copy button for every command.
- **Leave two-factor off for now.** `tethercraft totp generate` makes a secret and `--totp-secret-file` makes a host ask for the six-digit code, but no TetherCraft window or command can enter the code yet, so nobody could connect.
- **Change the look.** View > Skin switches between the six skins at once (one of them light); Settings (Ctrl+,) has backdrops, card styles and the UI scale.

## Common Pitfalls & Safety

- **Trusting a helper.** A PC that connects is a stranger and only watches. To give somebody you know files, commands or access without a click: let them connect once, compare the eight words of their PC (`tethercraft id` there), select them on the Board and click **Promote** (or `tethercraft book promote NAME`), then do it again a day later. They also only get what you `--grants` when you start hosting. **Demote** takes the trust back at once.
- **One identity per PC.** The window, the commands, hosting and the assistant server share one key, `host_identity.key` next to the address book. Anyone who can copy that file can pose as your PC, so keep it out of shared backups. If it is deleted, every PC that knew yours sees a stranger. The browser client has no lasting identity and is always a stranger.
- **Update both PCs.** From 0.20.0 on both sides have to prove their identity at login, so 0.19.0 and older cannot connect to or be reached from 0.20.0.
- **Choose a long password.** After five wrong passwords an address waits ten minutes, and after thirty from anywhere everybody waits. That slows guessing down; it does not make a short password safe. Host on your own network or over Tailscale only; never open the port to the internet.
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
- **Translations** of the rest of the window. The menus, navigation, Board, Dashboard and Help titles are in English, German, French and Spanish (plus Japanese, Korean and Chinese where a CJK font is installed) since 2026-12-13, machine-translated and not yet reviewed; pick one in the Language menu. The safety question at first start, Settings, the session controls and the Help pages come next ([docs/i18n.md](docs/i18n.md)).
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

## In Depth

Longer notes that used to be the separate Help page, kept here so the Help Center has them too (Project Files & Docs > HELP.md).

### Quick Start

TetherCraft is a pure-Rust remote desktop: native protocol over TCP or QUIC/UDP, SPAKE2 password login, ChaCha20-Poly1305 E2E encryption, pinned host keys, host-enforced permissions.

Your first 60 seconds:

1. Host a peer: tethercraft host --port 21120 --password-file pw.txt --grants keyboard,clipboard,file,audio (binds both TCP and QUIC/UDP on port 21120; add --fake-frames for synthetic frames, no GPU needed).

2. Trust it: tethercraft book add goliath <host-id-hex> --addr 127.0.0.1:21120 --alias Goliath (or + Add in the Board toolbar), then compare the fingerprint words the host prints with what you were told out of band.

3. Connect: pick the card on the Board and press Connect to open the in-window dial dialog (check QUIC/UDP for low latency), or run tethercraft serve goliath --password-file pw.txt --frames 10 --out frame.ppm for a headless capture.

Passwords never go on the command line: put them in a file and pass --password-file.

### Peer Board

The Board is the home view: one card per address-book peer, grouped into Ready to connect, First contact (verify words), and Needs an address. The toolbar above the cards has the address book tools (+ Add, Edit, Remove, Promote, Demote), saved straight to SQLite, and the filter box.

Board toolbar actions: Scan LAN broadcasts a UDP 21121 discovery probe and lists live TetherCraft hosts on your subnet for one-click add; Wake (WoL) sends a Wake-on-LAN magic packet to a peer's MAC address.

Green dot: the host key is pinned, dialing enforces it. Amber dot: first contact, compare the host words out of band before trusting. Cards show alias, id, address, and trust tier.

Click selects, double-click (or the Connect button) opens the in-window Connect modal with masked password, QUIC/UDP low-latency toggle, optional --via relay, and view-only toggle. Connecting to a second peer opens a new tab in the Multi-Session Tab bar without closing your active session. First contact shows a top TOFU banner with the 8 fingerprint words until dismissed. Copy ID puts the peer id on the clipboard; the search box filters by name, id, tier, or address.

### QUIC, GPU & Audio

QUIC/UDP multi-lane transport: tethercraft host listens on both TCP and QUIC/UDP on the same port (default 21120). Enable QUIC/UDP in the Connect modal or dial quic://host:21120 from the CLI. QUIC pins the host's exact Ed25519 key in TLS 1.3 and splits traffic into three lanes: a reliable bidirectional stream for input/files/clipboard/control, independent unidirectional streams for H.264 video frames, and unreliable QUIC datagrams (RFC 9221) for audio so packet loss never head-of-line blocks input. The live Session toolbar displays QUIC <ms> (smoothed RTT) or TCP.

Zero-copy GPU encoding (Windows): live H.264 sessions automatically use WGC ID3D11Texture2D -> D3D11 VideoProcessor (BGRA8 to NV12 in VRAM) -> Windows Media Foundation hardware H.264 MFT (NVENC, AMF, or Quick Sync) with zero CPU staging copies. Unsupported drivers or active R4/R5 privacy masking fall back automatically to CPU WGC + OpenH264. Use the Quality selector (Best, Balanced, Low) to adjust stream bitrate and framerate live.

Remote audio, pointer modes, ConPTY & Session toolbar: when Permission::Audio is granted, Windows WASAPI loopback captures host system audio, compresses 20 ms chunks 4:1 via pure-Rust IMA-ADPCM (967 bytes per stereo 48 kHz packet, fitting inside one QUIC datagram with zero drift on loss), and plays back locally. Use the Session toolbar to switch pointer mode (Mouse for direct desktop cursor, Touch for tap/hold/swipe, Trackpad for relative finger drag with a visible virtual cursor on tablets/iPad, Gaming for raw relative mouse deltas), toggle the On-Screen Keyboard (Keyboard: QWERTY, sticky Shift/Ctrl/Alt/Win, Fn row, Ctrl+C/V/Z, Alt+Tab, Win+D, arrows), open the interactive Windows ConPTY Terminal dock (Permission::Terminal), switch remote monitors, mute/unmute audio, sync text or PNG images (Auto Clip / Get Clip / Send Clip / Send Img), open the two-pane 256 MiB streaming File Manager (Files), take screenshots, or adjust zoom.

### Trust & Safety

Trust on first use: the first connect records the host key loudly; every later connect refuses a different key. Relay dials require a known key, never TOFU over the relay.

Network and 2FA hardening: pass --allow-ip <IP-or-CIDR> (repeatable) to tethercraft host to drop non-matching source addresses on TCP and QUIC accept before any handshake frame is parsed. Use tethercraft totp generate / verify for RFC 6238 6-digit TOTP codes.

R1 install gate: the first window run asks whether someone told you to install this; answering yes or not sure locks hosting into 24 h outgoing-only with a banner. R2 stranger tier: unknown peers get view-only plus denials on files, terminal, tunnel, blanking, and power, with a 30 min cap and local recording. Promotion to trusted_helper or managed cannot happen inside a live session.

If someone on the phone tells you what to click, hang up: Microsoft, Apple, banks, and the police never call you to install remote software.

### Use Cases

Supported: your own machines over LAN or Tailscale (TCP or QUIC/UDP), safe family IT support with R1-R7 guardrails, scripted CLI and confirm-gated MCP automation, self-hosted E2E relay (--via), zero-copy GPU H.264 + compressed WASAPI audio streaming, simultaneous Multi-Session Tabs, interactive Windows ConPTY terminal, two-pane 256 MiB streaming file transfer, Gaming relative mouse mode, tethercraft-ffi C-ABI staticlib for iPadOS/iOS, and planned Tier 5 gamepad passthrough.

Restricted or intentionally NOT supported:

- Onboarding-free QuickSupport for strangers: portable single-exe is supported, but R1 (20 s gate) and R2 (Stranger = view-only) are never skipped so phone scammers cannot grab instant control.

- Stealth / hidden tray / silent consumer install: forbidden (hard non-goal) to prevent stalkerware and signed-RMM malware abuse. Active desktop sessions always show an indicator and audit log.

- Screen blanking (Privacy Mode) for Strangers: blocked by R2 to stop bank-transfer scams; planned only for pre-enrolled Managed/TrustedHelper peers.

- Public SaaS cloud relay: self-host tethercraft server or use Tailscale/LAN directly.

### Why not RustDesk?

RustDesk is mature, Rust, FOSS and popular, so the honest comparison matters more than the marketing one. Checked against its current docs and repos on 2026-12-12: it has command-line flags (--get-id, --assign, --option) but no JSON automation contract, and an open issue reports --option doing a read-modify-write that can silently fall back to a local config snapshot. It has no upstream MCP (only a proposal plus third-party servers, including the fleet wrapper rustdesk-mcp), no AI, and no native Tailscale integration: you enable Security > Direct IP access and type the tailnet IP (TCP 21118 by default). Its licence is AGPL-3.0, and its relay model is a free public relay plus a proprietary Server Pro for management.

What TetherCraft does differently: every action is a CLI verb and an MCP tool with --json and confirm gates; the code stays MIT/Apache; the host enforces per-capability policy with audit attribution (signed receipts planned); a local model can assist without ever being given control; and tailnet is a first-class path (Tailscale peer listing, install probe, one-click connect as a stranger) instead of a manual checkbox.

What RustDesk still wins: codecs, mobile controllers, years of NAT and Wayland edge cases, and visual polish. TetherCraft has not proven a two-machine run yet. Choose it for policy, automation and tailnet-first operations, not because RustDesk cannot do something it has not chosen to do. Sources and the full table: docs/COMPETITIVE_ANALYSIS.md section 8.

### Relay (NAT)

Direct LAN or Tailscale is the default. When the host sits behind NAT, relay through a self-hosted rendezvous server: host with tethercraft host --via SERVER (or --via on any controller verb or in the Connect modal), after one direct connect so the key is pinned.

Pairing uses one-time tokens: the host awaits, the controller bridges, both claim. All post-handshake traffic is ChaCha20-Poly1305 E2E encrypted (keys derived from SPAKE2 plus both Ed25519 keys with monotonic nonces), so the relay only pipes opaque ciphertext and cannot read or inject frames.

### Service & CLI

Windows host service (needs elevation): tethercraft service install [--config PATH] writes a template config under %PROGRAMDATA%\TetherCraft, then start, stop, and uninstall manage the SCM entry. service-run is hidden plumbing that hosts from the config file. The default template grants nothing until you edit it.

CLI verbs mirror the GUI and MCP: discover (UDP 21121 LAN scan), wake <MAC> (Wake-on-LAN), totp generate|verify (RFC 6238), health [--json], monitors ls|select, clipboard get|set, files ls/get/put/mv/rm/mkdir, sync with --direction/--conflict plus --delete --confirm gates, exec, restart, shutdown, lock, tunnel local-port:remote-target, chat, screenshot, batch manifests, broadcast-file and collect-files across peers. Pass --allow-ip <IP/CIDR> on host to restrict source addresses; prefix peer addresses with quic:// for QUIC/UDP. Every verb supports --json; MCP tools need confirm=true and are audited.

### Skins & Chat

Skins live in View > Skin and in Settings, Appearance: six console themes (Tether Dark, Club Dark, Midnight Ops, Daylight Booth light, Synthwave Outrun, Baroque Velvet & Gold) plus six procedural backdrops (Solid, Brushed Metal, Carbon Weave, Starfield, Sparkle Club, Gold Damask), card styles (Clean Flat, Bold Drop Shadow, Neon Outer Glow, Baroque Double Frame, LCARS Bracket), intensity and card-opacity sliders, all persisted to ui.json next to the store. The top menu bar (Session, Edit, View, Command, Window, Help) mirrors the tabs, with the standard Help menu and Help Center; Ctrl+, opens Settings, Ctrl+B switches the section navigation between the top button bar and a left sidebar.

Bidirectional Chat lives in a right-side dock next to the live session (and on the Host panel): messages stream both ways over the encrypted session and are recorded in the host audit log. The Summarize button sends the audit tail plus your elicitation instructions to your local LLM and shows the answer; Test LLM checks the endpoint with a one-line ping.

LLM settings: endpoint defaults to a local Ollama server (http://127.0.0.1:11434), model is yours to pick, and the summary instructions are yours to word (nothing is bundled, nothing phones home). With no model set the buttons say so instead of failing silently.

### Troubleshooting

Wrong password: after five wrong passwords in ten minutes the host refuses your address, even with the right password; wait ten minutes and retry; check the password file for a trailing newline (trimmed automatically) and confirm the peer name.

Tampered key refused: the host reinstalled or a relay is feeding you a different key; verify the words and re-add with book add if the reinstall is legitimate.

QUIC connect fails: ensure UDP port 21120 is reachable on the host firewall (tethercraft host listens on both TCP and UDP 21120); uncheck QUIC/UDP or drop the quic:// prefix to fall back to TCP.

Relay wait never pairs: the host must be awaiting with the same server address, and the controller needs the pinned key (connect directly once first).

Service fails to start: install and start need elevation; the password_file path must be readable by LocalSystem; check the config JSON parses.

Empty board: add a peer with + Add in the Board toolbar or tethercraft book add <peer> <host-key-hex> --addr host:port.
