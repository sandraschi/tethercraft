# TetherCraft - PRD (Product Requirements Document)

> **DISCLAIMER - READ FIRST.** This project is **not** for piracy. It contains no and will accept
> no features, advice or examples for: obtaining copyrighted works from unauthorised sources
> (piracy sites, torrent or Usenet indexers, trackers, shadow libraries, release-group or "scene"
> sources), automating such downloads, breaking or removing DRM or other copy protection, or
> scraping metadata from grey or unauthorised sources. Metadata comes only from embedded data,
> the user's own files and scans, openly licensed dumps and official APIs under their terms.
> Pull requests, issues or agent output that add any of this are rejected.
> For TetherCraft additionally: not for unauthorised access, covert monitoring or remote-support
> scams; no stealth features, no bypass of the consent and scam-resistance rules in section 17.

This document has two parts (fleet PRD standard). Part 1 is for anyone; Part 2 is the
engineering and acceptance specification for developers and coding agents.

## Part 1: What TetherCraft is, in plain words

### The everyday story

Your brother calls on a Sunday afternoon: his laptop shows a strange warning and he
does not know whether to click it. Today that usually means a long phone call of "what do you
see now?", or installing one of the big remote-support programs, the same programs that phone
scammers love, because they let a stranger take over a computer in two minutes.

TetherCraft is a small program for exactly this, made to be safe for the people on both ends.
Your brother has it on his laptop, and the two of you set it up together once, in person, with the
laptop in the room. From then on you open TetherCraft, see his laptop as a card on
your screen, double-click it, and he gets a clear notice that you are connecting. You see
his screen, can move the mouse if he allows it, copy a file across, or chat with him in a
small side window. When you are done you end the session, and both computers keep a written
record of what happened.

The same works for your own computers: the big workstation in the study, the laptop in the
kitchen, a small server in the cupboard. You can reach them over the home network or over a
private network between her own devices, without any company's cloud in the middle.

### Why it is safer than the usual tools

Remote-support scams follow one script: someone calls and claims to be from a well-known
company or the bank, talks the victim into installing a remote tool, and then empties the bank
account while the victim watches. TetherCraft is built so that this script does not work:

- **The first start asks one plain question**, with a pause the caller cannot skip: "Did
  someone call, email, text or show a pop-up telling you to install this?" If the answer is yes
  or not sure, the computer refuses all incoming connections for a full day and says what to do
  (hang up, call the bank).
- **Strangers get to look, not touch.** Someone new can only watch, for at most half an hour,
  and the session is recorded on the person's own computer. Full trust takes either meeting in
  person or a one-day waiting period, started from the person's own computer and never from
  inside a session.
- **The person in front of the computer always wins.** There is always a big button to end the
  session.
- **Nothing hides.** No invisible installation, no hidden icon, no secret access.

Everything travels encrypted from one computer to the other ("end-to-end"), so even the
optional relay server that helps two computers find each other cannot read it.

### For people who like to automate

Every action in the window also exists as a typed command and as a tool for artificial
intelligence (AI) assistants, through the Model Context Protocol (MCP), a common way for AI
assistants to use programs. An assistant can take a screenshot of one of your own computers or
copy a file for you, but anything that changes something needs an explicit "yes, do it", and
every step is written to the record.

### Honest boundaries

- It runs on Windows today. Linux, Mac, phones and tablets are planned, not done.
- It cannot stop scammers from using other remote tools; it makes TetherCraft a poor tool for
  them and protects people who have it.
- It is open source: someone could copy it and remove the protections. Official builds and the
  documentation are the answer to that, not secrecy.
- It is not a company management system: it does not install software on other people's
  computers or enforce rules on them.
- It does not replace professional security advice, and it has not yet had the external
  security review planned before a wide public release.

---

## Part 2: Engineering and acceptance specification

### Status per area (2026-12-17, release 0.18.0)

Rows of section 6 carry their current grade in [FEATURES.md](FEATURES.md) (Implemented only with
a test or a measurement). The plan with dated ticks is [TIERED_PLAN.md](TIERED_PLAN.md).

- **Session, video, data (Tier 1-2):** view and control, tabs, screenshot, clipboard text and
  images, audio, chat with delivery receipts, terminal: Implemented. Multi-monitor, file
  manager (resume, queue), tunnels, recording: Partial.
- **Transport and crypto:** SPAKE2 plus ChaCha20-Poly1305 end to end over TCP and QUIC, pinned
  Ed25519 host keys, self-hosted relay that only sees ciphertext: Implemented. Hole punching
  (NAT traversal phase B): Planned. External security review: not done.
- **Scam resistance R1-R7:** R1 gate enforced by the window, the `host` verb and the service
  (0.16.1); R2-R6 Partial (see FEATURES.md); R7 holds (no quick-support build).
- **CLI and MCP (section 7):** 37 CLI verbs with `--json`; `tethercraft-mcp` speaks standard MCP
  (protocol 2025-06-18) since 0.17.0, 30 tools, confirm-gated and audited.
- **Window:** Board, Dashboard, Tailnet, Session, Logs, Tools, Settings; Help menu and Help
  Center to the craft menu standard; navigation as top bar or sidebar; six skins held to WCAG
  contrast; interface in seven languages for the menus, navigation, Board and Dashboard
  ([i18n.md](i18n.md)).
- **Platforms:** Windows x64. Linux and macOS, web client and mobile: Planned.

### Provenance of the sections below

Sections 1 to 17 were written in mcp-central-docs (`projects/remotecraft/PRD.md`, "RemoteCraft"
is the project's former name) between 2026-11-24 and 2026-12-07 and moved here unchanged on
2026-12-13, so the repository carries its own PRD. Only machine paths and links that pointed
into mcp-central-docs were rewritten. Their "Status" and "checkpoint" lines are history; the
status above is current.

> **Name change 2026-11-24:** "RemoteCraft" clashes with an existing same-domain project
> (github.com/nuttawut233/RemoteCraft, AnyDesk-style remote desktop, C#). Sandra's rule: no
> name clashes. New name **TetherCraft**, confirmed by Sandra 2026-11-24 (no product or repo found on
> GitHub or the web); repo `tethercraft`. This folder keeps its name for
> history. Decisions of 2026-11-24 are in section 16.

**Status:** active implementation in this repository (`v0.14.0` + `6dd4ee7`, 13-crate workspace: dual-stack TCP + QUIC/UDP, zero-copy WGC -> D3D11 -> NVENC/AMF/QSV MFT, WASAPI 4:1 IMA-ADPCM datagram audio, Multi-Session Tabs, Windows ConPTY Terminal, Mouse/Touch/Trackpad/Gaming + OSK, 256 MiB streaming File Manager, Board Scan LAN + Wake-on-LAN, bidirectional chat, PNG image clipboard, IP/CIDR allowlist, RFC 6238 TOTP CLI, `tethercraft-ffi` C-ABI)
**Date:** 2026-11-24 (updated 2026-12-07)
**Repo:** GitHub `sandraschi/tethercraft`
**Family:** ArtCraft-standard pure-Rust craft app (Storytold candidate)
**Project page:** mcp-central-docs `projects/tethercraft/README.md` | **Handover:** the `HANDOVER_*.md` files at the repository root
**Research:** mcp-central-docs `projects/remotecraft/RESEARCH.md` (feature inventory, CVE lessons, crates, sources)

> **Implementation checkpoint (2026-12-04, `v0.12.0`):**
> - **Landed:** 12-crate pure-Rust workspace (MIT OR Apache-2.0), Ed25519 identity + 8-word TOFU, SPAKE2 PAKE + ChaCha20-Poly1305 AEAD E2E encryption (ordered control nonces + disjoint `b"MEDI"` explicit media nonces), **dual-stack TCP + QUIC/UDP (`quinn` + `rustls` ring, Ed25519 cert pinning, 3-lane demux)** on port 21120, **zero-copy WGC -> D3D11 VideoProcessor -> Windows Media Foundation H.264 MFT (NVENC/AMF/QSV)** with automatic CPU WGC + vendored OpenH264 fallback, **WASAPI loopback + 4:1 IMA-ADPCM datagram audio**, multi-monitor enumeration/switching, bidirectional clipboard, structured `health` check, Tier 2 live bus (files, folder sync planner, exec, power, TCP tunnels, chat), Windows SCM host service, stateful confirm-gated MCP server, egui controller window (Board + Address Book CRUD, Session toolbar + live QUIC RTT badge, two-pane File Manager, Chat + local Ollama summarizer, 6 skins/backdrops, in-window dial modal with QUIC toggle + TOFU notice banner, R1 20 s onboarding gate, 9-topic Help).
> - **Next:** Two-machine LAN/Tailscale QUIC + NVENC glass-to-glass bench, Tier 5 gaming input (relative mouse, ViGEmBus gamepad), Linux/macOS host paths, iOS SwiftUI + Rust FFI controller.
> - **Competitive analysis & scam-mitigation narrative:** [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md).

## 1. One-liner

A pure-Rust remote desktop that reaches feature parity with RustDesk 1.5.x and adds what RustDesk
never had: a complete CLI and an MCP server over the same command bus as the GUI, so every action a
person can take in a session, a script or an agent can take too, behind visible consent.

## 2. Why

- RustDesk is the best open remote desktop, but it is GUI-first. Its CLI covers deployment flags
  only, and the request for a real CLI has been open since 2021. Sandra's `rustdesk++` fork and
  `rustdesk-mcp` prove the demand and the limits of bolting automation onto a GUI app.
- RustDesk's 2026 CVE batch (RESEARCH.md section 4) shows security decisions that a rebuild can
  get right from the first commit instead of patching later.
- It completes the fleet: agents already operate Goliath over winops and DevCraft; RemoteCraft
  gives them a safe, audited, consent-gated way to see and operate other machines.

## 3. Audience

Primary: self-hosters and home-lab users who reach their own machines (Tailscale or LAN), and
people who support family PCs. Secondary: small offices that run their own rendezvous server.
Tertiary: agent users who want an MCP surface for screenshots, file moves and sessions on their own
machines.

## 4. Clean-room and licence rule (non-negotiable)

- RustDesk (client and OSS server) is AGPL-3.0; Server Pro is proprietary; `sandraschi/rustdesk`
  is an AGPL fork. **No code, `.proto` files, assets, strings or UI layouts are copied or
  translated from any of them.** Agents building RemoteCraft do not open those source trees.
- Allowed inputs: public user documentation, release notes, the feature list in RESEARCH.md,
  black-box observation of RustDesk behaviour (ORACLE_LOOP.md method), and Sandra's own
  requirements (including the verb list of her fork, which is a spec, not code).
- RemoteCraft uses its own wire protocol, its own name, logo and trade dress. RemoteCraft is
  licensed MIT OR Apache-2.0 like the other crafts.
- RustDesk protocol interoperability is an open decision (section 15, D1), not a default.

## 5. Non-goals and abuse resistance

- No stealth: a host under remote control always shows a visible, non-dismissable indicator
  (tray state plus on-screen border), and the session list is always one click away. There is no
  "hidden" install mode, no option to hide from the task list or tray, no silent unattended
  install without a local administrator present.
- No mass deployment to machines the operator does not control: deployment features are for the
  operator's own devices (config strings, MSI) and require local consent on first enrolment.
- Not an RMM or MDM: no software inventory push, no policy enforcement on others' devices.
- No public relay service operated by the project; users self-host or connect directly.

## 6. Feature parity matrix

Parity target: RustDesk 1.5.1 client plus OSS server. Pro-only features are listed separately. Tier
numbers refer to section 12. "Parity" means the same user-visible capability, not the same
implementation.

| Area | Feature | Tier |
|---|---|---|
| Session | view and control, view-only, per-permission custom access | 1 |
| Session | multi-monitor switch and show-all, restore last monitor on reconnect | 2 |
| Session | scaling modes, quality presets, fps cap, remote resolution change, HiDPI/Retina | 1-2 |
| Session | remote cursor, show my cursor, relative mouse mode, stylus | 2-3 |
| Session | keyboard modes map / translate / legacy, international layouts, Wayland keyboard | 2-3 |
| Session | configurable session shortcuts | 2 |
| Session | Ctrl+Alt+Del / SAS, lock, restart remote, logon-screen access, UAC elevation on demand | 2 |
| Session | connect to a specific Windows session; terminal-server sessions | 3 |
| Session | tabs or separate windows | 1 |
| Session | screenshot | 1 |
| Session | recording (local and host-side storage, visible to host) | 4 |
| Video | software codecs VP9 and AV1, hardware H.264/H.265, zero-copy GPU path, 4:4:4 | 1 (one codec), 3 (all) |
| Video | virtual display for headless Windows, headless Linux | 4 |
| Video | privacy mode incl. multi-monitor; macOS privacy mode | 4 |
| Data | clipboard text and images | 1 |
| Data | clipboard files (copy on one side, paste on the other) | 2 |
| Data | file transfer manager: browse, upload, download, resume, folders | 2 |
| Data | audio from remote | 2 |
| Data | text chat, session notes | 2 |
| Data | voice call | 4 |
| Data | camera view of remote host | 4 |
| Data | remote printer (Windows to Windows first) | 4 |
| Data | TCP tunnel (port forwarding), RDP over tunnel | 2 |
| Data | terminal with PTY, persistent sessions, reconnection buffer | 2 |
| Access | one-time password (alphanumeric / numeric), permanent password, approve by click, both | 1 |
| Access | 2FA (TOTP), trusted devices | 2 |
| Access | per-connection and per-user permissions (keyboard, clipboard, file, audio, camera, terminal, printer, tunnel, restart, recording, privacy) | 1-2 |
| Access | IP allowlist, LAN discovery, direct IP access | 1 |
| Access | audit log with controller attribution | 1 |
| Net | direct LAN and Tailscale/WireGuard addresses | 1 |
| Net | rendezvous + relay server (self-hosted, single binary), UDP/TCP hole punching, IPv6, relay fallback, force relay | 3 |
| Net | WebSocket transport for proxies and web client; SOCKS5 and HTTP proxy | 3-4 |
| Manage | address book with tags, aliases, favourites, recent, discovered | 1 |
| Manage | Wake-on-LAN | 1 |
| Manage | deployment: config string import/export, silent install, MSI, set/get ID, set password | 2 |
| Manage | signed auto-update (metadata signature verified before download) | 4 |
| Platform | Windows x64 and ARM64 (controller and host) | 1 |
| Platform | Linux X11 and Wayland, macOS (controller and host) | 3 |
| Platform | web client (controller only) | 4 |
| Platform | Android (controller and host), iOS (controller) | 5 |
| Pro-class | web console, OIDC/LDAP, strategies, multiple relays, device groups, custom client generator | 6 (optional) |

## 7. Beyond parity: CLI and MCP

Every row in section 6 is a command on the bus, so it exists in egui, CLI and MCP at once. The CLI
covers at least the rustdesk++ verbs:

```
remotecraft status | id | peers [--online] | peer-info <peer>
remotecraft connect <peer> [--view-only] [--monitor N]      # opens a GUI session
remotecraft screenshot <peer> <out.png> [--monitor N]
remotecraft files ls|get|put|mv|rm|mkdir <peer> ...          # resumable, recursive
remotecraft exec <peer> -- <command>                          # via terminal channel, needs permission
remotecraft tunnel <peer> <local>:<remote>
remotecraft restart|shutdown|lock|wake <peer>
remotecraft broadcast-file <peers> <local> <remote>
remotecraft collect-files <peers> <remote_dir> <local_dir>
remotecraft batch <manifest.json>
remotecraft book list|add|tag|rm
remotecraft audit [--peer] [--since]
remotecraft server run [--relay] [--rendezvous]               # self-hosted rendezvous/relay
remotecraft config export|import|set|get
```

All verbs take `--json`. Exit codes are documented. Passwords never appear on the command line or
in history: they come from the OS keyring, a prompt, or a file descriptor.

**MCP surface** (stdio). Read tools by default: status, peers, sessions, audit, screenshot,
file listing, peer health. Mutating tools (file put/move/delete, input events, exec, restart,
tunnel) sit behind `confirm` and a per-peer policy. **Agent sessions** are a distinct session type:

- the host shows a distinct "agent connected" indicator and the agent's name
- default access is view-only; input requires the host's policy to allow agent input
- every agent action is written to the audit log with the tool call that caused it
- rate limits on input events and exec; a host-side kill switch ends all agent sessions
- computer-use style tools (`screenshot`, `click`, `type`, `key`, `scroll`) run through the same
  permission checks as a human session, so an agent can never do more than the policy allows

## 8. Security design (requirements)

Derived from RESEARCH.md section 4; each line is a test target.

1. Device identity: Ed25519 key per device, generated locally; peers pin each other on first
   pairing (fingerprint shown as words on both sides).
2. Password logins via PAKE (SPAKE2 or OPAQUE); no offline guessing from a captured exchange.
   Host-side rate limit and lockout.
3. Transport: QUIC with TLS 1.3 using pinned raw public keys (or Noise); no plaintext after the
   first packet, including heartbeats and rendezvous messages. No downgrade path.
4. The host enforces every permission on every message. The controller UI is never trusted.
5. Remote configuration (from a rendezvous server or a peer) is never applied unless signed by a
   key the host operator pinned, and can never lower local security settings.
6. URI handler and any IPC only pre-fill a connect dialog; they cannot change settings, import
   configs or start sessions without a local click.
7. Config exports: AEAD plus Argon2id passphrase; signed.
8. Updates: signed metadata and signed binaries, verified before download and before install.
9. Rendezvous and relay servers see only encrypted payloads; relay cannot read or inject frames.
10. Fuzzing of every parser (wire messages, clipboard formats, file paths) in CI; path traversal
    tests for file transfer; external security review before the first public release.

## 9. Architecture

Rust workspace per `RUST_ARTCRAFT_STANDARD.md` (deny unwrap/expect/panic/todo/unimplemented):

- `remotecraft-core` - command bus, sessions, permissions, policy, audit, address book
- `remotecraft-proto` - own wire messages (serde + postcard or protobuf from our own schema)
- `remotecraft-net` - QUIC transport, PAKE, pairing, NAT traversal client
- `remotecraft-capture` - per-OS capture (WGC/DXGI, PipeWire/X11, ScreenCaptureKit), audio loopback
- `remotecraft-codec` - encoder/decoder abstraction over OS hardware codecs and software fallbacks
- `remotecraft-input` - per-OS input injection, keyboard mapping
- `remotecraft-host` - host service (Windows service with secure-desktop helper, systemd, launchd)
- `remotecraft-server` - self-hosted rendezvous and relay (one binary)
- `remotecraft-store` - SQLite: address book, audit, settings
- `remotecraft-mcp` - stdio MCP server
- `remotecraft-app` - egui controller and host UI, plus CLI

Zero ports by default for the app itself. The host listens only when hosting is enabled; the
server binary is a separate, explicit deployment.

## 10. Hard problems (named, with plan)

| Problem | Plan |
|---|---|
| UAC and secure desktop on Windows | SYSTEM service that follows the input desktop (Winlogon) and runs a per-session helper; tested on Win10/11 and Server |
| Latency | capture-to-encode on GPU (zero-copy), frame pacing, adaptive bitrate from QUIC congestion signals; target under 50 ms glass-to-glass on LAN |
| Wayland | portal RemoteDesktop + ScreenCast, with the user consent prompt that implies |
| Codec licences and patents | prefer OS encoders/decoders; ship royalty-free VP9/AV1 software paths; legal check before bundling any H.264/H.265 software codec |
| Mobile | Android host needs MediaProjection + AccessibilityService; iOS cannot be controlled, controller only |
| Parity verification | ORACLE_LOOP: same scripted scenario on RustDesk and RemoteCraft, compare frames, transfer results and permissions; scenario list grows from section 6 |

## 11. Quality gates

- craft release gate: T1 >= 20 tests, T2 >= 50, CI green, README feature matrix honest
  (Implemented / Partial / Planned per row of section 6), no reachable `todo!()`
- per-tier latency and throughput benchmarks recorded in `docs/BENCH.md`
- fuzzing corpus in CI; security review sign-off required before any public release
- plain executables as release assets, no zip-only releases

## 12. Tiers (AI-assisted timelines)

| Tier | Scope | Estimate |
|---|---|---|
| 0 | Scaffold, AGENTS.md (LF, single trunk, clean-room rule), CI, proto schema, threat model doc | 1 day |
| 1 | Windows-to-Windows over LAN/Tailscale: pairing, PAKE, QUIC, one hardware codec + VP9 fallback, view/control, clipboard text/images, OTP and permanent password, permissions, audit, address book, WOL, screenshot; CLI and MCP read tools | 5 days |
| 2 | Host service with UAC/secure desktop, multi-monitor, file transfer manager, clipboard files, audio, chat, tunnel, terminal, 2FA, deployment config, shortcuts; MCP write tools and agent sessions | 5 days |
| 3 | Rendezvous + relay server, hole punching, IPv6, proxies; all codecs; Linux X11/Wayland and macOS host and controller | 7 days |
| 4 | Recording, privacy mode, virtual display, camera, printer, voice, web client, signed auto-update | 5 days |
| 5 | Android controller and host, iOS controller | 8 days |
| 6 | Optional Pro-class: web console, OIDC, strategies, device groups | 5 days |

Tiers 1-4 (about 23 days) give desktop parity; tier 5 gives full platform parity. External
security review before the first public release, regardless of tier.

## 13. Fleet fit

- Supersedes `rustdesk-mcp` (Python) once Tier 2 ships; the `rustdesk` fork stays as Sandra's
  daily driver until RemoteCraft passes a week of real use.
- Exposes peer health to DevCraft and fleetwatcher; HomeServeCraft can link to sessions.
- Name check: the Craft Bundler whitepaper uses "DeskCraft" for peripherals, but the `deskcraft`
  repo is a support-ticket app; RemoteCraft avoids both names.

## 14. Admission gate (CRAFT_CONSOLIDATION_PLAN section 7)

1. Not a mode of an existing craft: no craft does remote desktop; wincraft is local host admin.
2. Scope paragraph: Tier 1 in section 12 is the first release; mobile, web and Pro-class are not
   in it.
3. Day-one scaffold: Tier 0.
4. **Name approval and start go by Sandra in the session log: pending** (consolidation freeze
   still formally in force).

## 15. Open decisions

- **D1 RustDesk interop:** own protocol only (default), or a later interop module that speaks
  RustDesk's protocol to reach existing RustDesk peers and phones. Interop is lawful for
  interoperability in the EU, but must be written from documentation and observed wire traffic,
  never from RustDesk's AGPL sources or `.proto` files. Needs a legal check before starting.
- **D2 Transport:** QUIC + TLS 1.3 raw public keys (default) or Noise over UDP.
- **D3 PAKE:** SPAKE2 (simpler) or OPAQUE (stronger server-side story for a central console).
- **D4 Codecs shipped:** which software codecs are bundled per platform after the licence check.
- **D5 Mobile:** native Rust UI on Android/iOS via egui, or thin platform shells.
- **D6 Agent sessions:** default policy for agent input on Sandra's machines (view-only proposed).
- **D7 Fate of `rustdesk-mcp` and the fork** after RemoteCraft Tier 2.

## 16. Decisions 2026-11-24 (Sandra, in chat)

- **D1 = full RustDesk interoperability.** TetherCraft must connect to RustDesk peers as
  controller, accept RustDesk clients as host, and register with self-hosted hbbs/hbbr. Rules:
  - **Two-team clean room.** A spec team (opencode) writes a protocol specification in
    `projects/remotecraft/spec/` in its own words from public docs and observed wire traffic
    between Sandra's own machines. The implementation team (Cursor) builds only from that spec
    and never opens RustDesk or rustdesk++ sources. Whether the spec team may also read the
    upstream protocol definition files to describe message semantics is decided by a legal check
    (EU Software Directive interoperability exception); until then: docs and observed traffic
    only.
  - **Compat mode is separate and off by default.** The native TetherCraft protocol (section 8)
    stays the default. RustDesk compat mode inherits RustDesk's weaker security model (for
    example the password proof behind CVE-2026-30790), so it is labelled in the UI, enabled per
    peer, and logged in the audit trail.
  - **Public RustDesk servers:** using rustdesk.com's public rendezvous/relay from a third-party
    client depends on their terms; default is self-hosted hbbs/hbbr or direct IP.
  - New tier **3b RustDesk compat** (about 6 days) after tier 3, once the spec exists.
- **Folder sync (new requirement):** neither RustDesk nor rustdesk++ has it (rustdesk++ offers
  one-way `--send-dir`, `--collect-files`, `--broadcast-file`, `--batch`). Add
  `tethercraft files sync <peer> <local> <remote> [--dry-run] [--direction push|pull|both]
  [--conflict newer|keep-both|ask] [--delete]`: hash-based diff, plan shown first, resumable,
  deletes only with `--delete` and confirm. Tier 2.
- **Name:** no clashes allowed; proposed TetherCraft (see top).

## 17. Scam resistance (Sandra, 2026-11-24): "granny-proof by default"

Name confirmed by Sandra: **TetherCraft**.

### Threat

The dominant abuse is the tech-support scam: a cold call or fake pop-up ("Microsoft: your PC has
a virus"), the victim installs a legitimate remote tool, reads out the ID and password, and the
scammer takes control, often hiding the screen, then steers the victim into online banking.
AnyDesk, TeamViewer and RustDesk are all used this way; RustDesk already requires controller
login on its public servers because of scam and botnet abuse. The scammer can see the screen and
talk the victim past any warning that appears on it, so warnings shown to the remote side are
worthless. Urgency is the scam's engine, so delays are the strongest countermeasure.

### Principles

1. **Strangers get little; trust takes time and presence.** Coaching on the phone can make a
   victim click anything, but it cannot make 24 hours pass or put the scammer in the room.
2. **Warnings the scammer cannot see.** All safety overlays are excluded from capture
   (Windows `WDA_EXCLUDEFROMCAPTURE`, equivalents elsewhere) and never sent to the controller.
3. **The local person always wins.** One big "End session" button and a global hotkey, always
   visible; the controller can never block local input or hide the local screen from a stranger
   session.
4. **No hiding, ever** (section 5 stays): visible indicator, no hidden install, no task-list
   hiding, no renamed binaries in official builds.

### Requirements

**R1 Install-time onboarding (consumer builds, not skippable).** Full-screen, local language,
minimum 20 seconds before the continue button activates, optional siren sound (Sandra's idea; on
by default in the consumer build, can be switched off afterwards). One question, asked plainly:
"Did someone call, email, text or show a pop-up telling you to install this?" plus the facts
(Microsoft, Apple, banks, police never call you to install remote software). Answer "yes" or
"not sure": TetherCraft installs in **outgoing-only mode**, incoming connections are disabled for
24 hours, and the screen shows what to do (hang up, contact the bank, report to the police; in
Austria Watchlist Internet for advice). The answer is stored locally only.

**R2 Peer tiers, enforced on the host.**

| Tier | How a peer gets it | What it may do |
|---|---|---|
| Stranger (default for every new peer, and always for RustDesk compat peers until promoted) | first connection, accepted by click | view-only; no input unless the local person enables it per session; no file transfer, terminal, exec, tunnel, recording by controller, privacy mode, screen blanking, input blocking, unattended access, restart; session cap 30 minutes; local recording of the session on by default as evidence |
| Trusted helper | promoted locally, see R3 | full permissions the local person ticks, unattended access possible |
| Managed (organisation builds only) | org-signed policy installed by a local administrator | per policy |

**R3 Becoming a trusted helper** requires one of:
- **in-person pairing**: QR code shown on the host, scanned by the helper's device on the same
  LAN or Bluetooth proximity, or
- **remote promotion with a 24-hour cooling-off**: started only from the local UI while **no
  session is active**, confirmed again after 24 hours from the local UI, with a reminder text
  that names the scam pattern.
Promotion is impossible from inside a session and impossible from the controller side.
TeamViewer's allowlist for family members is the precedent; TetherCraft makes the safe setup the
only path to full control.

**R4 Scam shield during stranger sessions.** Banking, payment, crypto-wallet, password-manager
and government-ID windows and sites are blurred for the remote viewer and remote input into them
is blocked, matching the approach banks and security vendors already take (banking apps blurring
or blocking when screen sharing is detected; security suites hiding online banking from remote
tools). Detection: local allowlists of banking domains per country, browser URL from the
accessibility tree, known app identifiers. The local person cannot lift the shield while a
stranger is connected.

**R5 Risk signals and interruption.** Score per session: install younger than 1 hour; stranger
tier; controller opens a browser to a bank or payment site, a command shell, a download of an
executable, security or antivirus settings, the remote tool's own settings, or asks for screen
blanking. Above threshold: freeze remote input, show the local person a capture-excluded
interstitial ("Is someone on the phone telling you what to do? Hang up now."), require a local
answer before input resumes, and log the event.

**R6 Evidence and reporting.** One click "This was a scam": ends the session, blocks the peer ID,
keeps the local recording and audit log, produces an evidence bundle (times, peer ID, IP if
direct, actions) for a police report, and shows national reporting contacts (curated list,
Austria first). No automatic upload anywhere.

**R7 Distribution.** Consumer builds always run R1; there is no "quick support" single exe that
skips onboarding. Silent and unattended deployment exists only in managed builds with an
org-signed policy. Official binaries are code-signed and the app shows "official build" status;
the docs say plainly that unsigned forks may lack these protections.

**R8 RustDesk compat (section 16).** Incoming RustDesk-protocol connections are always stranger
tier and can be promoted only by in-person pairing, never by the 24-hour path, because the RustDesk
ecosystem is where scammers already operate.

**R9 Agent sessions** keep their section 7 rules and are stranger-tier unless the local person
promotes the agent's key via R3.

### Limits (stated honestly in README and docs)

- TetherCraft cannot stop scammers from using AnyDesk, TeamViewer or RustDesk; it can make sure
  TetherCraft is a poor tool for them and protects people who have it installed.
- It is open source: a fork can strip these protections; code signing, the official-build badge
  and the docs are the answer, not obfuscation.
- A determined victim under coaching can still answer R1 with "no"; R2 to R5 carry the weight.
- The defaults cost legitimate spontaneous help some friction; the fix is setting up trusted
  helpers in advance (R3), which the onboarding recommends for family support.

### Tiers

R1, R2, R7 in Tier 1 (they shape the permission model, so they must exist from the start).
R3, R5, R6 in Tier 2. R4 in Tier 2 for Windows browsers, Tier 3 for other platforms.
R8 with Tier 3b. Each requirement gets scenario tests (scripted "scammer" controller) before
its tier exits.
