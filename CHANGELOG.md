# Changelog

## 0.20.1 - 2027-01-01

- change(app): the "LCARS Bracket" card style is now called "Pill Bracket". It looks the same.
- fix(net): when several TetherCraft programs start for the first time in the same moment, none of them reports the new
  identity file as damaged any more.
- fix(mcp): `tethercraft-mcp setup` could break a Codex `config.toml` in which the server was written with quotes or
  in an inline table. On Linux and macOS a private client file stays private and keeps its owner, and a linked one
  stays a link.
- test: the check of file names from the other PC no longer expects Windows drive letters on Linux and macOS.

## 0.20.0 - 2026-12-31

**Update both PCs.** The login exchange changed: 0.20.0 and 0.19.0 or older cannot connect to each other.

- fix(security): both sides now prove that they hold the identity key they show. Before, a visitor who knew the
  password could claim to be another PC. Look through your address book for trusted helpers you did not mean to trust.
- fix(security): wrong passwords are counted per address over all connections, five in ten minutes, and thirty for
  the whole host. Before, every new connection started from zero.
- fix(net): every PC has one lasting identity for window, commands, hosting and assistant server, so a trusted
  helper is recognised on return and can use files, commands and access without a click. `tethercraft id` shows it.
- fix(host): visitors introduce themselves with their computer name; two with the same name get separate entries.
- fix(app): Promote on the Board keeps the 24 hour wait, as `book promote` does. It took effect at once.
- fix(host): sending files to the other PC works. The host ignored the blocks, so every upload, folder sync and
  broadcast to it ended with an error after 30 seconds.
- fix(sync): `sync` compares the right files. With a remote folder other than `.` it took every file for missing
  on the other side, so `--direction pull --delete --confirm` could delete the whole local folder. It also makes a
  missing remote folder, and `--conflict keep-both` stores the second version as `NAME.conflict-HASH` instead of
  copying over one. `--delete` now needs `--direction push` or `pull`.
- fix(security): file names sent by the other PC cannot lead out of the folder a download, `sync` or
  `collect-files` writes to.
- fix(net): a damaged identity file is reported instead of being replaced silently.
- feat(app): a program icon, in the window, the taskbar, the Start menu and Explorer.
- feat(app): a welcome screen with three ways to begin and three checks of what is ready. It comes after the
  safety question; untick it to skip it, Help > Welcome Screen... or `tethercraft gui --welcome` shows it again.
- feat(app): an empty board offers "Search the network" and "Add a PC" instead of naming a command, and a
  search that finds nothing says so.
- fix(app): 8 MB of stack for the main thread, as on Linux; debug builds overflowed the 1 MB Windows gives.
- docs: README rewritten with what was really tried and what does not work yet; help corrected (two-factor login
  locks every visitor out for now, and a grey picture is the scam protection).
- fix(app): no "translation catalog" warning in the terminal at every start.
- fix(release): the programs start on a Windows without the Visual C++ runtime. Up to 0.19.0 they need
  `VCRUNTIME140.dll` and do not start on a fresh Windows.
- fix(app): no black console window beside the app, and none flash up when it runs a helper program. In a
  terminal the command line prints as before. Before Windows 11 24H2 a console may show for a moment at the start.
- fix(installer): brings `tethercraft-mcp.exe`, which the Tools page and `tethercraft-mcp setup` need, and
  asks to close a running TetherCraft first.
- fix(mcp): `tethercraft-mcp setup` hands the folder lock (`--allow-path`, `--require-allow-path`)
  and the other server options on to the client. Before, it registered the client without them, so
  the server ran unlocked. To correct an entry, run `setup --client NAME` again with your lock and
  `--force`, which also drops comments and your own additions to the entry.
- fix(mcp): `setup` fails when it left an entry as it was, or when a named folder cannot be used.

## 0.19.0 - 2026-12-24

Changes since v0.18.0 (commit subjects, newest first):

- fix(relay): do not swallow the peer's first bytes with the claim reply
- fix(scripts): make Get-FileHash resolve under Windows PowerShell 5.1
- docs: refresh version claims to 0.18.0 and list current UI
- tests: widen ConPTY and FFI frame timeouts for parallel runs

## 0.18.0 - 2026-12-13

Languages, one navigation, one Help, narrow windows, PRD in the repo. The onboarding
safety question is still English only.

Languages (StudioCraft i18n model, Sandra's choice 2026-12-13):

- **Language menu**: Auto (follows Windows), English, Deutsch, Français, Español, and 日本語,
  한국어, 中文 when a CJK font is installed. The choice is saved.
- Translated: menus, navigation, Board (toolbar, columns, cards), Dashboard, Help menu, Help
  Center tabs, dialog titles, session clipboard buttons, file manager transfer buttons and the
  host panel's headings and main buttons. Everything else is still English; the onboarding
  safety question is next. All translations are machine-made and unreviewed (docs/i18n.md).
- Engine: `craft-i18n` at the fleet pin, English text as the key, catalogs compiled in, CLDR
  plurals, real umlauts. Pseudo-locales `en-XA` and `ar-XB`. One master table
  (`i18n/master.txt`) and `scripts/gen_i18n_catalogs.py` write all nine catalogs.
- `craft-gates i18n` passes with 0 problems; new tests check catalogs, placeholders, plural
  forms, every looked-up text, fonts, and every page in every language. Goldens in German and
  Japanese.

Docs:

- **docs/PRD.md**: a plain-language Part 1 and a dated status section, followed by the
  engineering PRD moved unchanged from mcp-central-docs (projects/remotecraft).
- **docs/TIERED_PLAN.md**: the PRD tiers as a checklist, each tick dated with its evidence.
- **docs/i18n.md**: locale status table (all machine, unreviewed), coverage, gate.

Navigation and Help (Sandra's request, 2026-12-13):

- **Top button bar or sidebar.** The section navigation is either a row of buttons under the
  menu bar (default) or a column on the left. `Ctrl+B`, View > Navigation and Window switch
  between them; the choice is saved in `ui.json` (`nav=top|sidebar`). The "Peers sidebar"
  is gone.
- The peer tools from that panel (filter, Connect, + Add, Edit, Remove, Promote, Demote,
  Scan LAN with one-click add, Wake-on-LAN) are a toolbar above the Board cards.
- **One Help.** The separate Help page next to the standard Help menu is gone; Help in the
  navigation, View > Help Center and the Help menu all open the Help Center. Its ten topics
  (QUIC, GPU and audio, the RustDesk comparison, relay, service and CLI and the rest) moved
  into HELP.md under "In Depth", so the Help Center shows them; a test keeps them there.
- Tests and goldens no longer read the machine's `ui.json`.
- Goldens `board_nav_sidebar`, `board_nav_sidebar_narrow_640`; the rest re-rendered for the
  Board toolbar.

- `llms.txt` (35-line index for LLM agents) and `llms-full.txt` (every CLI verb and MCP
  tool, safety rules, ports, files, architecture, troubleshooting), as the fleet
  documentation standard requires. Tests fail when a verb or tool is added without being
  listed in `llms-full.txt`.
- `glama.json` with the `maintainers` field Glama's schema requires.
- docs/TROUBLESHOOTING.md no longer says the relay operator can read sessions: the
  handshake and cipher run end to end through the relay.
- **Board in a narrow window**: cards no longer overlap. Below the width three columns need
  (3 x 210 px), the Ready, First contact and Needs an address groups stack in one
  full-width column that scrolls. Before, each column got about 135 px at a 640 px window
  and the 170 px cards spilled into the next one. The 0.17.0 floor of 360 px only stopped
  the crash.
- Board column hints take the same height, so cards line up across the three columns.
- The status dot in front of each card name was an empty box (the font has no round dot
  glyph); it is painted now, green for a pinned key and amber for first contact. The
  session tiles get the same dot.
- Goldens `board_narrow_900`, `board_narrow_640`, `board_baroque_narrow_900`,
  `dashboard_narrow_900`, `dashboard_narrow_640`, and German at 640 px
  (`board_de_narrow_640`, `dashboard_de_narrow_640`): the longest labels in the narrowest window.
- Release smoke now checks the MCP server: `scripts/release.ps1` sends `initialize` to the
  built `tethercraft-mcp` and stops the release unless it answers with a protocol version
  (`McpInitSmoke = $true` in `scripts/craft.config.psd1`). The smoke was off because the
  server used to fail it; checked that it passes on 0.17.0 and fails on 0.16.1.
- `tethercraft-mcp` ignores a byte-order mark at the start of a line (some PowerShell pipes
  add one).

## 0.17.0 - 2026-12-13

MCP:

- `tethercraft-mcp` now speaks standard MCP, so Claude Desktop, Cursor, opencode and other
  MCP clients can use it directly. Before, it answered `initialize` with "unknown method",
  had no `tools/call`, and its replies had no `jsonrpc` or `id`.
- `initialize` negotiates protocol 2025-06-18 (2025-03-26 and 2024-11-05 also accepted) and
  sends usage instructions; `ping`; notifications get no reply.
- `tools/list` gives all 30 tools an input schema and read-only/destructive hints, so a
  client can show which calls change something on the remote PC.
- `tools/call` returns text content plus structured content. The confirm gate and tool
  failures come back as `isError` results the model can read; unknown tools and methods are
  JSON-RPC errors.
- Lines without `"jsonrpc"` keep the old format, so existing scripts keep working.
- Tests: 11 protocol tests, a stdio test that drives the real binary through a client
  handshake, and a manual check with the MCP Inspector CLI.

Fixed:

- Dragging the window down to a sliver killed a debug build with "Negative width makes no
  sense" (egui `ui.columns` on the Board and in Files got a negative share). Release builds
  did not crash but drew the columns wrongly. The Board now keeps 360 px and clips below
  that; Files keeps 320 px. A new test drives every page and Help dialog at nine window
  sizes (40x40 up to 3440x1440) in three looks, Sandra's Baroque one included.

Help:

- **Help Center**: one resizable window (opens at about three quarters of the screen) with
  side tabs for Get Started, Functions, Usage, Tips & Tricks, Pitfalls & Safety, Planned
  Extensions, Other Crafts, Bundled Skills and Project Files & Docs. Pages are rendered
  markdown (egui_commonmark) at 16 px in a 680 px reading column, with Copy. Esc closes.
- Help menu in the fleet standard order: Command Palette (Ctrl+Shift+P), Keyboard Shortcuts
  (F1), the help pages, Licenses & Notices, About.
- HELP.md rewritten around the seven standard sections; tests check each section exists
  and meets its minimum, and that the file has no em dash. The old safety, use-case and
  crate sections are kept below them.
- Command Palette is filterable (Enter runs the first match). Keyboard Shortcuts is
  resizable, grouped and filterable. Licenses is a table. About lists version, platform,
  licence and where settings, address book and service config live.

Skins:

- **View > Skin**: every skin, dark ones first, one click to switch (saved, and logged).
- Status colours (connected, warning, error, pinned key, round-trip time, board dots,
  favourite star, banners) come from the skin instead of fixed yellow/green/red, which
  were unreadable on Daylight Booth.
- Tests hold every skin to WCAG contrast: text 7:1, muted text and status colours 4.5:1.
  Daylight Booth accent, warning and ok, and Baroque danger were darkened or lightened to
  pass.
- Goldens added: Help Center (dark and light), Keyboard Shortcuts, About, Board in the
  light skin.

Dashboard:

- A hero block and five cards that are true with no session open: peers (and how many are one
  click from a session), open sessions, watched apps running on hosts, tailnet PCs answering
  ("?" until a scan ran), and whether this PC may host. Buttons to the Board and the Tailnet page.
- The header no longer says "1 session(s)" when none is open.
- Cards wrap to the next row when the window is narrow or the chat dock is open.
- Golden screenshot `dashboard_idle` (run with `--ignored` on a GPU machine).
- Chat dock hint uses normal text size.

Logs and Tools pages:

- **Logs**: this window's audit lines as a page of their own, with a filter (every word must
  match, any case), a count, Copy shown, and Save to file (a `logs` folder next to the window's
  settings). The bottom dock stays.
- Audit lines now start with the local clock time.
- **Tools**: every command-line verb with its help line and a Copy button, read from the clap
  definition, and every MCP tool, asked from `tethercraft-mcp` itself. Neither list is typed
  by hand, so neither can drift.
- All 37 verbs now have a help line; 32 had none, in the window and in `tethercraft --help`.

Window:

- The chat dock starts closed, so it no longer takes a quarter of an idle window. It opens by
  itself when the host writes.
- Sidebar hints and the empty chat line use normal text size.
- The Dashboard no longer shows a "Dashboard" heading above the "TetherCraft" title.
- Goldens `logs_page` and `tools_page`; the six existing goldens were re-rendered because the
  tab bar and the chat dock changed.
- docs/GUI.md (and so the owner's manual) covers the Dashboard, Logs, Tools, the Help Center
  and View > Skin.

## 0.16.1 - 2026-12-13

Security:

- The `host` verb no longer hosts on a PC where the onboarding safety question was never answered,
  or during the 24 hour outgoing-only window. Up to 0.16.0 only the window asked the question, so
  `tethercraft host ...` typed or pasted into a terminal started hosting without the warning.
  The window, the `host` verb and the service now share one decision
  (`core::Onboarding::hosting_block`); sessions are refused by the same gate. The question can
  only be answered in the window.
- Tests that start the real binary on an empty profile (`tethercraft-app/tests/onboarding_gate.rs`).
- Added `SECURITY.md` and the missing `LICENSE-APACHE` (the workspace was already declared
  `MIT OR Apache-2.0`).
- `docs/THREAT_MODEL.md`: item 10 now says fuzzing is not in place yet; items 11 and 13 name the
  shipped-path tests.

Chat:

- The host now answers every chat line with a receipt (new message kind `ChatAck`, appended
  last so existing kinds keep their wire index). The controller marks its own lines
  `[delivered]`, and says once when the host runs without a panel, so nobody there can read or
  answer. Before this the chat dock looked dead: lines went out and nothing came back.
- The chat dock no longer claims replies are not streamed back. They are: a line typed at the
  host panel appears as `remote:`. That path existed; only the text was wrong.
- A request sent right after a chat line (CLI and MCP do this) no longer mistakes the receipt,
  or a line typed at the host panel, for its own answer.
- A 0.16.0 controller does not know `ChatAck`. Update both ends together.

View:

- One sidebar toggle: `toggle_sidebar`, one label ("Peers sidebar (Ctrl+B)") in both menus, the
  top bar button shows the same text on hover, the menus close after the click, and Ctrl+B is
  left alone while a text field has the keyboard.

Also since v0.16.0 (commit subjects):

- OSK: long-press accents via Text input, session-local completion
- Docs: verified RustDesk comparison in README, analysis and Help tab

## 0.16.0 - 2026-12-12

Changes since v0.15.0 (commit subjects, newest first):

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

## 0.20.1 - 2027-01-01

- **Relay default port moved 21116 -> 21126**: the old default collides
  with self-hosted RustDesk `hbbs`/`hbbr` (TCP 21116/21117 on the same
  machine). Override per-run with `server --port` / `--via host:port as
  before; no other defaults changed (host stays 21120, outside the
  RustDesk 21115-21119 range).

## 0.15.0 - 2026-12-08

- **Host TOTP two-factor login**: `tethercraft host --totp-secret-file <file>`
  makes the host require a valid RFC 6238 code in the handshake, on top of
  the password. `tethercraft totp` generates secrets, codes and an
  `otpauth://` URI for authenticator apps (pure Rust, no new crates).
- **IP allowlist**: `--allow-ip <ip-or-cidr>` (repeatable) refuses TCP and
  QUIC connections from anywhere else before the handshake starts.
- **Gaming**: relative mouse mode (`Gaming` pointer mode), Xbox controller
  passthrough (controller-side XInput polling, host-side virtual Xbox 360
  pad through `ViGEmClient.dll`; needs the ViGEmBus driver on the host and
  is skipped cleanly without it), 60/120 fps presets (host accepts up to
  `--fps 120`), tighter GPU frame pacing and an HEVC Media Foundation
  encoder path. The iOS C library gains gamepad and relative-mouse calls.
- **Session extras**: address book tags and favourites, a view-only
  laser pointer and whiteboard overlay, and host cursor position updates.
- **CI is green again.** v0.12.0 to v0.14.0 were published while the Linux
  CI leg was failing on Windows-only code, which also cancelled the
  Windows leg, so those releases were never tested in CI. That is fixed:
  this is the first release since v0.11.0 with both legs green
  (Windows and Linux: fmt, clippy -D warnings, full workspace tests).
- Not yet verified end to end: TOTP and 120 fps over a real two-machine
  link, controller passthrough with a physical pad and ViGEmBus installed.
## 0.14.0 - 2026-12-04

- **iPadOS / iOS C-ABI Static Library (`crates/tethercraft-ffi`)**:
  New lean workspace crate (`staticlib` + `include/tethercraft_ffi.h`, zero
  OpenH264/GUI/SQLite dependencies) exposing `tether_connect` (QUIC/UDP or TCP
  with pinned Ed25519 keys + SPAKE2 + ChaCha20-Poly1305 E2E), `tether_next_frame`
  (raw Annex-B H.264 NALs for Apple `VideoToolbox` + decoded PCM16 audio for
  `AVAudioEngine`), touch/mouse/keyboard/quality FFI, `tether_rtt_us`, and
  `tether_disconnect`, verified end-to-end over QUIC.
- **Board `Scan LAN` + `Wake (WoL)` UI**:
  Board sidebar adds a `Scan LAN` button (background UDP 21121 discovery with
  1-click `+` prefill into the Add Peer modal) and an inline MAC `Wake` button
  sending 102-byte Wake-on-LAN magic packets.
- **Bidirectional Host <-> Controller Chat**:
  `HostPanel` displays incoming controller chat messages and provides an inline
  reply input (`SessionControl.chat_out`) streamed back to the controller's
  Chat dock.
- **PNG Image Clipboard**:
  Added `get_image_png`/`set_image_png` (4 MiB PNG cap, zero extra crates),
  `Send Img` button in Session toolbar, and `MessageKind::ClipboardImage` host
  enforcement (`Permission::Clipboard`).
- Gates green across all 13 crates (`fmt`, `clippy --all-features -- -D warnings`,
  full workspace tests including `tethercraft-ffi` QUIC C-ABI loopback).

## 0.13.0 - 2026-12-04

- **Simultaneous Multi-Session Tabs** (`crates/tethercraft-app/src/ui.rs`):
  Keep multiple live TCP/QUIC remote sessions open at once (`ParkedSession`),
  switch between tabs in one click without reconnecting, drain background
  frames so parked hosts never back up, open additional peers via
  `+ New Session`, and automatically promote the next tab when closing one.
- **Interactive Windows ConPTY Remote Terminal** (`crates/tethercraft-host/src/conpty.rs`):
  Native Windows Pseudo Console (`CreatePseudoConsole` + `STARTUPINFOEXW` +
  `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`) wired to `TermOpen`/`TermData`/`TermClose`
  (gated by `Permission::Terminal`, audited) plus a GUI `Terminal` dock with
  ANSI stripping, command input, `Ctrl+C`, and `Clear`.
- **Live Video Quality Presets & Auto-Clipboard Sync**:
  `Quality: Best (60fps/12Mbps) | Balanced (30fps/6Mbps) | Low (15fps/1.5Mbps)`
  in the Session toolbar dynamically reconfigures `ZeroCopyPump` and CPU H.264
  pumps live (`MessageKind::QualitySet`); `Auto Clip` polls local clipboard
  every 600 ms with loop-free hash checking.
- **Streaming Large File Transfers (256 MiB + Progress Bar)**:
  Raised `MAX_TRANSFER_BYTES` to 256 MiB and streamed `FileUpload` from disk in
  chunks with a live `egui::ProgressBar` in the two-pane File Manager.
- **Wake-on-LAN & Zero-Config LAN Discovery** (`crates/tethercraft-net/src/lan.rs`):
  102-byte UDP WoL magic packets (`tethercraft wake <MAC>`) and UDP port 21121
  LAN discovery (`tethercraft host` beacon + `tethercraft discover [--json]`).
- Gates green: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  and full workspace test suite (including live ConPTY, LAN discovery/WoL, and
  multi-session tab tests).

## 0.12.1 - 2026-12-04

- **Switchable Pointer Mode (`Input: Mouse | Touch | Trackpad`)** in the
  Session toolbar (`crates/tethercraft-app/src/osk.rs`):
  - **Mouse**: direct absolute desktop pointer.
  - **Touch**: direct touch-screen gestures (`TouchTap` on tap, `TouchHold`
    right-click on 450 ms hold, `TouchSwipe` on drag).
  - **Trackpad**: relative finger drag moves a painted high-contrast virtual
    cursor overlay across the remote screen without covering the target;
    short tap = left-click, long-press = right-click.
- **Touch-friendly On-Screen Keyboard (`Keyboard` toggle)** for keyboardless
  tablets and future iPad use: full QWERTY + number/symbol rows with live
  shifted labels, sticky `Shift`/`Ctrl`/`Alt`/`Win` modifiers that auto-release
  after the next key press, toggleable `Fn` (`F1`-`F12`) row, one-tap combos
  (`Ctrl+C`, `Ctrl+V`, `Ctrl+Z`, `Alt+Tab`, `Win+D`), navigation/arrow cluster,
  and Trackpad click/scroll buttons (`L-Click`, `R-Click`, `Scr Up`, `Scr Dn`).
- Updated in-app Help (`QUIC, GPU & Audio`) and `docs/FEATURES.md`.

## 0.12.0 - 2026-12-04

- **QUIC/UDP multi-lane transport** (`crates/tethercraft-net/src/quic.rs`):
  `quinn` 0.11 + `rustls` 0.23 (`ring` provider, zero CMake/NASM build deps)
  with pure-Rust self-signed Ed25519 X.509 cert pinning. `tethercraft host`
  now listens dual-stack on both TCP and QUIC/UDP on port 21120; dial with
  `quic://host:21120` in CLI or the new `QUIC/UDP (low latency)` toggle in the
  GUI Connect modal. Splits traffic across a reliable bidirectional control
  stream, independent unidirectional `FrameH264` video streams, and unreliable
  QUIC datagrams (RFC 9221) for audio, with domain-separated `b"MEDI"` explicit
  nonces for E2E ChaCha20-Poly1305 encryption.
- **Zero-copy GPU capture & hardware H.264 encode (Windows)**:
  `WgcGpuStream` (`crates/tethercraft-capture/src/wgc.rs`) passes live WGC
  `ID3D11Texture2D` frames straight into `MftD3d11Encoder`
  (`crates/tethercraft-codec/src/mft_d3d11.rs`) -> D3D11 `VideoProcessorBlt`
  (BGRA8 to NV12 in VRAM) -> `MFCreateDXGISurfaceBuffer` -> Windows Media
  Foundation hardware H.264 MFT (NVENC, AMF, or Quick Sync) via `ZeroCopyPump`
  (`crates/tethercraft-host/src/gpu_pump.rs`), with automatic fallback to CPU
  WGC + OpenH264 on unsupported drivers or R4/R5 privacy masking.
- **Live remote system audio + 4:1 IMA-ADPCM compression**:
  Windows WASAPI loopback capture -> pure-Rust 4:1 IMA-ADPCM
  (`crates/tethercraft-net/src/audio_codec.rs`, `encoding = 2`, seeded
  `step_index` per 20 ms packet = 967 B stereo 48 kHz, fitting inside one QUIC
  datagram with zero drift on loss) -> controller WASAPI `AUTOCONVERTPCM`
  speaker playback, gated by `Permission::Audio`.
- **GUI Session Toolbar, Address Book CRUD & Two-Pane File Manager**:
  Live Session toolbar with `QUIC <N.N> ms` / `TCP` RTT badge, remote monitor
  dropdown + refresh, `Audio: On/Muted`, `Get Clip` / `Send Clip`, `Files`
  two-pane E2E file browser (`crates/tethercraft-app/src/files_ui.rs`),
  `Screenshot`, and zoom presets. Sidebar Address Book CRUD (`+ Add`, `Edit`,
  `Remove`, `Promote`, `Demote`) persisted to SQLite.
- **Multi-monitor switching, bidirectional clipboard & health check**:
  Real WGC monitor enumeration and live switching (`monitors ls|select` + MCP),
  bidirectional clipboard sync (`clipboard get|set` + MCP), and structured
  `tethercraft health [--json]` probe.
- **Docs & Operator Guide**: Updated crate sub-READMEs, `ARCHITECTURE.md`,
  `GAME_STREAMING.md`, `FEATURES.md`, and in-app 9-topic `Help` (added
  `QUIC, GPU & Audio` tab).
- Gates green: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  and full workspace test suite including live RTX 4090 D3D11 zero-copy NVENC
  and QUIC E2E roundtrip tests.

## 0.11.0 - 2026-11-30

- One-command install: `scripts/install-from-release.ps1` downloads the
  release exes, verifies SHA256, and installs per-user (PATH + Start Menu).
  `tethercraft book rm` forgives unknown peers; bare run opens the GUI.
- Window dressing: standard menu bar (Session, Edit, View, Command,
  Window, Help) with the five-dialog help suite, six console skins
  (Tether Dark, Club Dark, Midnight Ops, Daylight Booth, Synthwave
  Outrun, Baroque Velvet & Gold), six procedural backdrops (Solid,
  Brushed Metal, Carbon Weave, Starfield, Sparkle Club, Gold Damask),
  and five card styles (Flat, Drop Shadow, Neon Glow, Baroque Double
  Frame, LCARS Bracket), all persisted to `ui.json`.
- Chat tab with session send and local-LLM summarize/test (Ollama-compatible,
  dependency-free HTTP, no bundled model, failures say why). In-app Help
  gains a Skins & Chat topic; `docs/GUI.md` covers the window.
- README split into a cartoon-adorned front page plus `docs/` guides
  (`FEATURES.md` matrix with closing plan and real blockers, `GUI.md`,
  `ARCHITECTURE.md`); new `skills/tethercraft-remote/SKILL.md` for agents.
- Docs honesty pass: v0.10.0 notes wrongly denied E2E (shipped in v0.10.0);
  corrected on the release too. VBox-over-RustDesk typing hazard recorded.
- Gates green: clippy with `-D warnings`, fmt check, whole workspace tests.

- Single-exe everything: `host`, `server` (rendezvous + relay), and the
  Windows service (`service install|start|stop|uninstall`, hidden
  `service-run`) are subcommands of one `tethercraft.exe`; the MCP stdio
  bridge stays a second small exe (`tethercraft-mcp.exe`). Bare run opens
  the GUI window (Board, Session, Help sections).
- Relay-first NAT: rendezvous `await_bridge`/`bridge`/`check`/`claim` with
  one-time tokens, `--via` on every controller verb and host relay-await
  mode, ChaCha20-Poly1305 end-to-end session encryption (directional keys,
  relay operators see only ciphertext).
- Live command bus over sessions, all permission-gated and audited: file
  transfer, folder sync with content diff, broadcast/collect/batch, exec,
  power, TCP tunnels, chat, screenshots. Stateful MCP with confirm gates.
- RustDesk-style peer kanban in the GUI with search, tier badges, pinned-key
  dots, double-click connect, and in-app Help. `start.ps1`/`start.bat`
  launcher with smoke check.
- Codec notes corrected: OpenH264 0.9 compiles vendored C++ statically at
  build time (no download, offline-safe). Measured: 14.5 KB H.264 vs
  8.3 MB raw per 1080p frame; loopback synthetic 21 fps; NAT raw 7-9 fps.
- Host pump uses deadline pacing; install via `scripts\install-craft.ps1`
  (per-user, no elevation) or the plain exe download.
- Gates green: clippy with `-D warnings`, fmt check, workspace tests.

- Trust on first use, enforced. `book add` takes an optional key; the first
  successful handshake records the host key and warns loudly to verify the
  fingerprint words out of band. Every later handshake compares against the
  recorded key and refuses on mismatch ("possible interception"). Known keys
  keep their stored tier instead of resetting to stranger. `--pin-key`
  restricts a host to one key. `--identity-file` gives the host a persistent
  identity (default next to the store). `book promote/demote/remove` manage
  trust from the local UI.
- Verified live: TOFU record plus warning, silent second connect, tampered key
  refused, identical host id across restarts with the same identity file.
- 106 tests green; clippy and fmt clean.

## 0.8.0 - 2026-11-25

- H.264 software codec over the wire: `tethercraft-codec::h264` on Cisco's
  OpenH264 prebuilt (BSD crate, royalty-covered binary, no self-build),
  `FrameH264` envelope kind, `--codec raw|h264` (default h264) with per-frame
  fallback accounting, decode on both live paths (GUI and headless).
- Measured loopback, real 1080p WGC: 145,503 bytes for 10 frames vs 82,944,080
  raw (570x). Decoded output verified as real pixels, not flat.
- 103 tests green; clippy and fmt clean.

## 0.7.0 - 2026-11-25

- Cross-OS session verified: static Linux controller (`tethercraft-probe`,
  x86_64-musl) in an Ubuntu 24.04 VirtualBox guest drove a Windows host
  through NAT. Dial 2 ms, handshake 4 ms, synthetic 640x360 at 9.1 fps,
  real 1920x1080 capture, input applied, wrong password refused both ends.
- `tethercraft-probe`: GUI-free controller for cross-OS checks.
- `docs/BENCH.md` records the numbers and why raw RGBA is the current limit.
- 98 tests green; clippy and fmt clean.

## 0.6.0 - 2026-11-24

- **Live sessions work on one machine.** Native TCP transport with length
  prefixed envelopes, SPAKE2 handshake with key confirmation, fingerprint words
  on both ends, host policy checked per message, audit written, graceful end.
- Real Graphics Capture (WGC) on Windows: primary monitor frame as RGBA, used by
  `tethercraft host` without `--fake-frames`.
- Real input injection via enigo: pointer, click, scroll, keys, touch gestures.
- CLI: `host`, `serve`, live `connect` (GUI or `--headless`), `book add --addr`.
- Fixed a real bug found by the live run: a timed-out read lost part of a length
  prefix and desynced the stream, which looked like a corrupt peer. Reads are now
  blocking on dedicated threads; the unsafe helper is documented as unusable.
- Measured numbers in `docs/BENCH.md` (loopback only so far).
- 98 tests green; clippy and fmt clean.

## 0.5.0 - 2026-11-24

- Tier 5 started: touch input kinds with host permission mapping and range
  validation, controller-only role enforcement (the iOS rule, on every
  platform), fixed gesture map, frame pacing and battery caps, Android host
  permission state machine, `tethercraft platform` verb. Same native protocol:
  a mobile controller already speaks the same envelopes.
- 92 tests green; clippy and fmt clean. Device builds need real hardware.

## 0.4.0 - 2026-11-24

- Tier 4 started: `.tetherrec` session recorder with validated playback,
  privacy mode state machine plus RGBA blanking, monitor pick and virtual
  display request types, camera session state with frame validation, voice
  call state machine with PCM bounds, print spool queue, signed update check
  (signature first, then shape, then no-downgrade), `recordings list` and
  `update-check` CLI verbs, PrivacyRequest/PrivacyEnd wire kinds.
- 87 tests green; clippy and fmt clean. OS backends (camera device, spooler,
  virtual display driver, audio duplex, update download) still pending.

## 0.3.0 - 2026-11-24

- Tier 3 started: rendezvous + relay server over loopback TCP (register,
  heartbeat, lookup, relay mailbox routing of opaque frames), NAT candidate
  ordering, `tethercraft server` verb, and the egui controller window
  (`tethercraft gui`: peer sidebar, session view, End session, Ctrl+wheel
  zoom, audit tail, R1 gate with 20-second wait and persisted answer).
- 73 tests green; clippy and fmt clean. Live WAN run and Linux/macOS still
  pending (no such machines this week).

## 0.2.0 - 2026-11-24

- Tier 2 domain logic: Tier 2 wire kinds, host file manager (root-jailed),
  terminal registry, host-side agent sessions (view-only default, rate limit,
  kill switch), R4 scam shield engine, folder sync planner with local apply,
  sealed deploy configs (Argon2id plus XChaCha20-Poly1305, ed25519-signed),
  R3 promotion tokens and cooling, R5 risk scorer, R6 evidence bundle and peer
  blocklist, chat log and notes, CLI files/sync/broadcast/collect/batch/
  restart/shutdown/lock/exec/tunnel verbs, MCP confirm-gated write tools.
- 64 tests green; clippy and fmt clean. Live host service run still pending.

## 0.1.0 - 2026-11-24

- Tier 0 scaffold: 11-crate workspace, deny lints, CI, threat model doc, native proto schema.
- Tier 1 start: keys, fingerprint words, SPAKE2 handshake state, host policy (R2), onboarding state (R1/R7), address book and audit store, CLI with --json, MCP read tools.
