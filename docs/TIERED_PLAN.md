# TetherCraft - Tiered plan

The tiers of [PRD.md](PRD.md) section 12 as a checklist. A box is ticked only with evidence
on `main`: a test, a measurement or a release, named on the line with its date. Grades per
feature row live in [FEATURES.md](FEATURES.md); where this file and FEATURES.md disagree,
FEATURES.md wins and this file is corrected. HELP.md "Planned Extensions" lists the open items
of the same plan in plain words.

Started 2026-12-13 (Claude, Opus 5.5) from FEATURES.md, CHANGELOG.md and the 2026-12-12/13
handovers. Ticks before that date were checked against those sources, not re-run.

## Tier 0 - Scaffold

- [x] Rust workspace, AGENTS.md (LF, single trunk, clean-room rule), CI on Ubuntu and Windows,
      threat model (0.1.0, 2026-11-24).
- [x] Own wire protocol in `tethercraft-proto` with parser bounds tests (2026-11-24).

## Tier 1 - Windows to Windows over LAN or Tailscale

- [x] Device identity (Ed25519) with eight fingerprint words and trust on first use (2026-11-24).
- [x] SPAKE2 password login and ChaCha20-Poly1305 end-to-end session encryption (2026-11-28).
- [x] QUIC transport beside TCP, pinned host key in TLS 1.3 (0.12.0, 2026-12-04).
- [x] Hardware H.264 (Media Foundation: NVENC, AMF, Quick Sync) with OpenH264 fallback;
      zero-copy GPU path (0.12.0, 2026-12-04, measured on Goliath).
- [x] View, control and view-only; tabs; screenshot (FEATURES.md: Implemented).
- [x] Clipboard text and images (2026-12-03 and 2026-12-04).
- [x] Per-permission access enforced on the host; audit log with controller attribution.
- [x] Address book with tags, aliases and favourites; Wake-on-LAN; LAN discovery (2026-12-04).
- [x] IP and CIDR allowlist checked before the handshake (2026-12-04).
- [x] Direct LAN measured Goliath to an Ubuntu VM (docs/BENCH.md).
- [ ] Direct connection measured between two physical PCs over Tailscale (open: needs a second
      PC; the VM run does not count).
- [ ] One-time and numeric passwords, approve by click (FEATURES.md: Partial).
- [x] R1 install gate in the window (2026-11-28) and enforced by the `host` verb and the
      service (0.16.1, 2026-12-13, tests start the real binary).
- [ ] R2 stranger tier complete on the host (Partial: view-only and caps enforced; forced local
      recording not wired into every host path).
- [x] R7 no quick-support build, no hidden mode (holds by construction; R1 cannot be skipped).

## Tier 2 - Host service, data channels, MCP write tools

- [x] Windows host service (SCM) with a config that grants nothing until edited.
- [x] Multi-monitor list and switch (2026-12-03). [ ] Show-all and restore last monitor.
- [x] Audio from the host (WASAPI, compressed for QUIC datagrams, 2026-12-04).
- [x] Chat both ways with delivery receipts (0.16.1, 2026-12-13).
- [x] Terminal with a real Windows pseudo-console (2026-12-04).
- [x] File manager: browse, upload, download, resume of downloads (2026-12-11),
      upload resume in the window, transfer queue and cancel (2026-12-27, unit tests in `files_ui.rs`).
- [ ] Clipboard files (Partial).
- [x] TCP tunnels (Partial in FEATURES.md: no RDP-over-tunnel recipe yet).
- [x] TOTP generation and checking on the CLI (2026-12-04). [ ] Trusted devices.
- [x] Folder sync with plan first, `--delete` only with confirm (section 16).
- [x] MCP write tools behind `confirm`, audited; standard MCP protocol (0.17.0, 2026-12-13,
      stdio test drives the real binary, checked with the MCP Inspector).
- [ ] Agent sessions as their own session type with an "agent connected" indicator (section 7).
- [ ] Configurable session shortcuts.
- [ ] Logon screen, UAC prompts and Ctrl+Alt+Del (needs a helper on the Windows logon desktop
      with its own threat model).
- [ ] R3 promotion only by in-person token or 24 h cooling from the local UI (Partial).
- [ ] R4 scam shield blurring banking and password windows for strangers (Partial).
- [ ] R5 risk scoring with input freeze (Partial).
- [ ] R6 evidence bundle and one-click block (Partial).

## Tier 3 - Relay, NAT traversal, other platforms

- [x] Self-hosted rendezvous and relay in one binary; relay sees only ciphertext.
- [x] NAT traversal phase A (docs/NAT_TRAVERSAL.md).
- [ ] Phase B: UDP hole punching for QUIC, relay as fallback, IPv6.
- [ ] VP9 and AV1 software codecs.
- [ ] Linux X11 and Wayland, macOS, controller and host.

## Tier 3b - RustDesk compatibility (section 16, D1)

- [ ] Clean-room protocol specification (spec team, from docs and observed traffic only).
- [ ] Compat mode, off by default, stranger tier only, labelled in the window.

## Tier 4 - Recording, privacy, web, update

- [ ] Recording visible to the host, stored on both sides (Partial).
- [ ] Privacy mode and virtual display (Partial; blanking needs a display driver, deliberately
      not taken).
- [ ] Web client: handshake, video and input work through the WebSocket gateway; audio and
      saving the pinned key in the browser are open (docs/WEB_CLIENT_PLAN.md).
- [ ] Signed auto-update: metadata check exists (`update-check`); signed binaries do not.
- [ ] Code-signed releases.

## Tier 5 - Mobile

- [x] C ABI library for iOS and iPadOS clients (`tethercraft-ffi`, 2026-12-04).
- [ ] iOS controller app, Android controller and host (docs/IOS_PLAN.md).
- [ ] Game streaming and gamepad passthrough (docs/GAME_STREAMING.md).

## Tier 6 - Optional pro-class

- [ ] Web console, OIDC or LDAP, device groups. Not chartered; against the self-hosted
      single-binary idea until someone decides otherwise.

## Craft workstation (fleet standards, across tiers)

- [x] Craft menu bar with the standard Help menu and Help Center (2026-12-13).
- [x] Navigation as top button bar or sidebar, Ctrl+B (2026-12-13).
- [x] Six skins held to WCAG contrast by tests (2026-12-13).
- [x] Every page and dialog survives window sizes from 40x40 to 3440x1440 (test, 2026-12-13).
- [x] Interface translations, StudioCraft model on craft-i18n: menus, navigation, Board,
      Dashboard, Help titles and dialog titles in seven languages (2026-12-13).
      [ ] The rest of the window (session toolbar, Settings, Logs, Tools, dialogs' bodies,
      host panel); [ ] review of each language by a person (docs/i18n.md).
- [x] llms.txt, llms-full.txt, glama.json (2026-12-13).
- [x] Release script with CLI and MCP `initialize` smoke, plain exes, installer, SHA256SUMS
      (2026-12-13).
- [ ] Fuzzing of every parser in CI.
- [ ] External security review before a wide public release.
