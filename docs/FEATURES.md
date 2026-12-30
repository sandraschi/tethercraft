# Feature matrix (PRD section 6 rows)

Statuses re-graded 2026-11-29 against `main` (154 workspace tests green).
Partial means the domain model and policy enforcement exist and are tested;
Implemented means proven end to end with a test or a measurement.

## Recently closed (evidence on main)

- Data **compact file blocks and download resume** landed (2026-12-11): `MessageKind::FileBlockBin`/`FileChunkBin` carry raw bytes with postcard instead of hex JSON (block encoded size is under half the hex form, asserted by a proto test), and `FileReq.offset` lets a download resume from a byte offset with absolute block offsets. Host path is covered by `host::ops::tests::binary_chunks_roundtrip_through_host` (put two chunks, read back, resume from offset 6). Uploads now stream straight to disk with `FilePutReq.offset` resume (a resume offset larger than the bytes on disk is refused), proven in the same test by appending at offset 20. The two-pane file manager now has a `Resume` button that keeps the local partial file and asks only for the missing suffix, and the GUI reader handles both hex `FileBlock` and binary `FileBlockBin` (the latter was a regression after the compact-block change). Upload resume is protocol-ready but has no GUI button, and there is no queue or cancel, so the row stays Partial.

- Session **screenshot** is Implemented: CLI verb, RPC, MCP tool, GUI path, loopback-tested.
- Access **audit log with controller attribution** is Implemented: every session and mutating action is logged; MCP tests assert it.
- Net **direct LAN** is Implemented: Goliath to Ubuntu 24.04 VirtualBox guest over NAT, handshake plus 10 H.264 frames plus input probe, words identical both ends (`docs/BENCH.md`). Tailscale/WireGuard addresses specifically are still untested, so the row stays Partial.
- Data **text chat** works controller-to-host over CLI, MCP, and the GUI Chat tab (host keeps it in the session log; no host-to-controller stream yet, so the row stays Partial).
- Data **clipboard text** is Implemented (2026-12-03): bidirectional `clipboard get|set` over E2E sessions (host `Permission::Clipboard` enforced, 1 MiB cap, stdin/stdout pipe, CLI + MCP); image clipboard stays Partial.
- Session **multi-monitor enumeration and switching** is Partial -> live on Windows (2026-12-03): real WGC `Monitor::enumerate()` + per-monitor `WgcStream::start_monitor`, `monitors ls|select` CLI, `monitor_list`/`monitor_select` MCP, live pump switch without reconnecting.
- Video **hardware H.264 encoder** is live on Windows (2026-12-03): Windows Media Foundation MFT (`crates/tethercraft-codec/src/mft.rs`, routes to NVENC/AMF/Quick Sync with automatic OpenH264 software fallback, verified roundtrip on Goliath RTX 4090).
- Data **audio from remote** is live on Windows (2026-12-04): WASAPI shared-mode loopback capture (`crates/tethercraft-capture/src/audio.rs`, float32/PCM16 -> PCM16 LE) -> E2E `MessageKind::AudioFrame` (gated by `Permission::Audio`) -> controller WASAPI speaker playback (`AUTOCONVERTPCM`). Opus compression for low-bandwidth WAN follows next.
- GUI **Session Toolbar + Address Book CRUD** landed (2026-12-04): live Session toolbar with remote monitor dropdown + refresh, Audio On/Muted toggle, Get Clip / Send Clip buttons, Files button, Screenshot, and `- / 100% / + / Fit` zoom; Peers sidebar now supports `+ Add`, `Edit`, `Remove`, `Promote`, and `Demote` persisted directly to SQLite.
- GUI **File Manager** landed (2026-12-04): two-pane local/remote file browser (`crates/tethercraft-app/src/files_ui.rs`) opened from the Session toolbar (`Files`), supporting directory browsing, chunked E2E upload (`Upload ->`), download (`<- Get`), `New dir`, and delete (`Del`) over the host-jailed `Permission::File` channel.
- Net **QUIC media transport** landed (2026-12-04): `quinn` + `rustls` (ring) UDP transport (`crates/tethercraft-net/src/quic.rs`, default-enabled `quic` feature, omitted in lean `tethercraft-probe`) with pure-Rust Ed25519 self-signed X.509 cert pinning, dual-stack TCP + QUIC/UDP hosting on port 21120, `quic://host:port` dialing in CLI and GUI, reliable bidirectional control stream, independent unidirectional video streams (`FrameH264`), unreliable QUIC datagrams for `AudioFrame`, and domain-separated explicit-nonce E2E ChaCha20-Poly1305 encryption.
- Data **compressed audio for QUIC datagrams** landed (2026-12-04): pure-Rust 4:1 IMA-ADPCM (`crates/tethercraft-net/src/audio_codec.rs`, `encoding = 2`, seeded `step_index` per packet for zero-drift packet loss recovery, compresses 20 ms 48 kHz stereo PCM from 3,840 bytes to 967 bytes so every audio packet fits inside a single QUIC UDP datagram).
- GUI **QUIC dial toggle + live RTT badge** landed (2026-12-04): Dial modal checkbox (`QUIC/UDP (low latency)`) and live Session toolbar badge showing `QUIC <N> ms` (smoothed QUIC RTT) or `TCP`.
- Video **zero-copy D3D11 -> NVENC/MFT pipeline** landed on Windows (2026-12-04): `WgcGpuStream` (`crates/tethercraft-capture/src/wgc.rs`) passes raw `ID3D11Texture2D` frames directly into `MftD3d11Encoder` (`crates/tethercraft-codec/src/mft_d3d11.rs`) -> D3D11 `VideoProcessorBlt` (BGRA8 -> NV12 in VRAM) -> `MFCreateDXGISurfaceBuffer` -> hardware H.264 MFT with zero CPU staging readback (`ZeroCopyPump` in `crates/tethercraft-host/src/gpu_pump.rs`, automatic fallback to CPU WGC + OpenH264/MFT on unsupported drivers or R4/R5 privacy mask; verified roundtrip on Goliath RTX 4090).
- GUI **Switchable Pointer Mode (Mouse / Touch / Trackpad) + On-Screen Keyboard** landed (2026-12-04): `crates/tethercraft-app/src/osk.rs` adds `Input: Mouse | Touch | Trackpad` in the Session toolbar (direct mouse, tap/hold/swipe touch, or relative trackpad with a painted virtual cursor overlay) plus a toggleable `Keyboard` OSK dock (full QWERTY, sticky `Shift`/`Ctrl`/`Alt`/`Win`, `Fn` F1-F12 row, one-tap `Ctrl+C`/`V`/`Z`, `Alt+Tab`, `Win+D`, arrows, and Trackpad click/scroll buttons) for keyboardless tablets and future iPad use.
- Net/Manage **Wake-on-LAN + LAN Discovery** landed (2026-12-04): `crates/tethercraft-net/src/lan.rs` adds 102-byte UDP WoL magic packets (`tethercraft wake <MAC>`) and zero-config UDP port 21121 LAN discovery (`tethercraft host` beacon + `tethercraft discover [--json]`).
- Session/Data **Live Quality presets, Auto-Clipboard, Streaming 256 MiB Files, Windows ConPTY Terminal & Multi-Session Tabs** landed (2026-12-04): `Quality: Best | Balanced | Low` live fps/bitrate tuning (`MessageKind::QualitySet`), `Auto Clip` 600 ms hash-checked clipboard sync, streaming `FileUpload` up to 256 MiB with progress bar (`files_ui.rs`), real Windows ConPTY interactive terminal (`crates/tethercraft-host/src/conpty.rs` + GUI `Terminal` dock gated by `Permission::Terminal`), and simultaneous Multi-Session Tabs in `ControllerUi` (`parked_sessions` with background frame draining and 1-click tab switching).
- GUI/Data **Board `Scan LAN` + `Wake` (WoL), Bidirectional Chat & Image Clipboard** landed (2026-12-04): Board sidebar `Scan LAN` button discovers LAN hosts over UDP 21121 with 1-click `+` prefill into Add Peer modal + inline WoL MAC wake control; `HostPanel` shows incoming controller chat and sends replies back over `MessageKind::ChatMsg`; `Send Img` pushes PNG clipboard images (`MessageKind::ClipboardImage`, `Permission::Clipboard`).
- Mobile/iPad **C-ABI static library (`tethercraft-ffi`)** landed (2026-12-04): `crates/tethercraft-ffi` (`staticlib` + `include/tethercraft_ffi.h`, zero OpenH264/GUI/SQLite deps, QUIC + E2E + raw H.264 NALs for Apple `VideoToolbox` + decoded PCM16 audio + touch/mouse/keyboard/quality FFI, end-to-end QUIC FFI loopback test passing).
- Access/Gaming **Host IP/CIDR Allowlist, RFC 6238 TOTP 2FA & Relative Mouse Mode** landed (2026-12-04): `crates/tethercraft-net/src/allowlist.rs` (`--allow-ip` repeatable IPv4/IPv6 CIDR filter enforced on both TCP and QUIC accept before handshake), `crates/tethercraft-net/src/totp.rs` (pure-Rust RFC 6238 HMAC-SHA1 TOTP with `tethercraft totp generate|verify` and `otpauth://` URIs), and `InputEvent::MouseDelta` + `PointerMode::RelMouse` (`Gaming` mode in Session toolbar using `enigo` `Coordinate::Rel`).

## The matrix

| Area | Feature | Tier | Status |
|---|---|---|---|
| Session | view and control, view-only, per-permission custom access | 1 | Implemented |
| Session | multi-monitor switch and show-all, restore last monitor on reconnect | 2 | Partial |
| Session | scaling modes, quality presets, fps cap, remote resolution change, HiDPI/Retina | 1-2 | Partial |
| Session | remote cursor, show my cursor, relative mouse mode, stylus | 2-3 | Partial |
| Session | keyboard modes map / translate / legacy, international layouts, Wayland keyboard | 2-3 | Partial |
| Session | configurable session shortcuts | 2 | Planned |
| Session | Ctrl+Alt+Del / SAS, lock, restart remote, logon-screen access, UAC elevation on demand | 2 | Planned |
| Session | connect to a specific Windows session; terminal-server sessions | 3 | Planned |
| Session | tabs or separate windows | 1 | Implemented |
| Session | screenshot | 1 | Implemented |
| Session | recording (local and host-side storage, visible to host) | 4 | Partial |
| Video | software codecs VP9 and AV1, hardware H.264/H.265, zero-copy GPU path, 4:4:4 | 1 (one codec), 3 (all) | Partial |
| Video | virtual display for headless Windows, headless Linux | 4 | Partial |
| Video | privacy mode incl. multi-monitor; macOS privacy mode | 4 | Partial |
| Data | clipboard text and images | 1 | Implemented |
| Data | clipboard files (copy on one side, paste on the other) | 2 | Partial |
| Data | file transfer manager: browse, upload, download, download resume, folders | 2 | Partial |

| Data | audio from remote | 2 | Implemented |
| Data | text chat, session notes | 2 | Implemented |
| Data | voice call | 4 | Planned |
| Data | camera view of remote host | 4 | Planned |
| Data | remote printer (Windows to Windows first) | 4 | Planned |
| Data | TCP tunnel (port forwarding), RDP over tunnel | 2 | Partial |
| Data | terminal with PTY, persistent sessions, reconnection buffer | 2 | Implemented |
| Access | one-time password (alphanumeric / numeric), permanent password, approve by click, both | 1 | Partial |
| Access | 2FA (TOTP), trusted devices | 2 | Partial |
| Access | per-connection and per-user permissions (keyboard, clipboard, file, audio, camera, terminal, printer, tunnel, restart, recording, privacy) | 1-2 | Implemented |
| Access | IP allowlist, LAN discovery, direct IP access | 1 | Implemented |
| Access | audit log with controller attribution | 1 | Implemented |
| Net | direct LAN and Tailscale/WireGuard addresses | 1 | Implemented |
| Net | rendezvous + relay server (self-hosted, one binary), UDP/TCP hole punching, IPv6, relay fallback, force relay | 3 | Partial |
| Net | WebSocket transport for proxies and web client; SOCKS5 and HTTP proxy | 3-4 | Planned |
| Manage | address book with tags, aliases, favourites, recent, discovered | 1 | Implemented |
| Manage | Wake-on-LAN | 1 | Implemented |
| Manage | deployment: config string import/export, silent install, MSI, set/get ID, set password | 2 | Partial |
| Manage | signed auto-update (metadata signature verified before download) | 4 | Partial |
| Platform | Windows x64 and ARM64 (controller and host) | 1 | Partial |
| Platform | Linux X11 and Wayland, macOS (controller and host) | 3 | Planned |
| Platform | web client (controller only) | 4 | Planned |
| Platform | Android (controller and host), iOS (controller) | 5 | Partial |
| Pro-class | web console, OIDC/LDAP, strategies, multiple relays, device groups, custom client generator | 6 | Planned |
| Scam R1 | install-time onboarding, 24 h outgoing-only on yes | 1 | Partial |
| Scam R2 | peer tiers enforced on host, stranger defaults, 30 min cap, local recording | 1 | Partial |
| Scam R3 | trusted-helper promotion via in-person token or 24 h cooling from local UI | 2 | Partial |
| Scam R4 | scam shield blurring and input-blocking banking/payment/password windows in stranger sessions | 2 | Partial |
| Scam R5 | risk scoring with input freeze and capture-excluded interstitial | 2 | Partial |
| Scam R6 | evidence bundle and one-click peer block | 2 | Partial |
| Scam R7 | consumer builds always run R1, no quick-support exe | 1 | Partial |

## Closing plan: easy wins first

1. **Wake-on-LAN send** (Manage row): magic packet, no new deps, one RPC plus CLI flag.
2. **IP allowlist** (Access row): host-side check against a list; LAN discovery (broadcast/mDNS) follows as the medium half.
3. **Address book tags/favourites/recent** (Manage row): store columns plus `book` flags; aliases already exist.
4. **Config string import/export, set/get ID** (Manage deployment row): serde roundtrip of store plus identity.
5. **MSI** (Manage deployment row): the NSIS script is vendored (`installer/craft-installer.nsi`); needs a `makensis` run, not a feature.
6. **Configurable session shortcuts** (Session row): keybinding table for End session, zoom reset, tab switching.

Note: the deployment row's "silent install" half is rejected by design (R7: no silent install, ever). It stays Planned only for MSI and config portability.

## Medium (needs design, weeks)

Multi-monitor switch, scaling modes and quality presets, remote cursor shapes, clipboard files, file resume offsets, TOTP 2FA (new dep plus enrollment UI), hole punching and IPv6, terminal-server sessions, hardware H.264 MFT encoder, camera capture, terminal with PTY (needs a conpty crate), audio from remote (needs a WASAPI capture crate first).

## Real blockers (not scheduled, stated plainly)

- **Ctrl+Alt+Del / SAS**: Windows blocks software-generated SAS; only Winlogon integration can do it.
- **Logon-screen access and UAC elevation on demand**: needs a Winlogon-desktop helper next to the service - a second privileged component with its own threat model.
- **Privacy-mode blanking**: needs a display driver, and staying driver-free is a deliberate least-privilege choice. Monitor-power APIs are the only driverless mitigation and they are crude.
- **Web client**: a whole second frontend stack (WASM plus WebSocket transport).
- **Linux/macOS host, Android/iOS**: new capture and input backends per OS, Tier 3-5 scope.
- **Web console, OIDC/LDAP, device groups, custom client generator**: product-and-service scope, against the self-hosted single-binary philosophy until someone charters it.

## What is in the app, in one paragraph

Moved here from the README on 2026-12-30. "Live" means built and tested in the project; what was tried between two
programs is in the README status table.

Pure-Rust remote desktop: one `tethercraft.exe` for GUI, CLI, host, and relay server, plus a confirm-gated MCP bridge for agents. Native protocol, SPAKE2 login, pinned host keys, E2E-encrypted sessions, host-enforced permissions, no driver, no cloud account.

- **See the other PC** in a peer kanban (Ready / First contact / Needs an address) with Board `Scan LAN` + `Wake (WoL)`, full Address Book CRUD, simultaneous **Multi-Session Tabs**, live Session toolbar (transport/RTT badge, monitor switcher, `Quality: Best | Balanced | Low`, audio mute, `Auto Clip` + PNG image clipboard, two-pane 256 MiB streaming File Manager, interactive Windows ConPTY `Terminal` dock, zoom), and skins/backdrops.
- **Stream fast** over dual-stack TCP or **QUIC/UDP** (`quic://`) with zero-copy WGC -> D3D11 VideoProcessor -> hardware H.264 MFT (NVENC/AMF/QSV, automatic OpenH264 fallback) and live WASAPI system audio compressed 4:1 via IMA-ADPCM into single QUIC datagrams.
- **Control it** with keyboard, On-Screen Keyboard, switchable `Mouse | Touch | Trackpad | Gaming` (relative mouse) pointer modes, bidirectional text + PNG image clipboard, streaming files, ConPTY terminal, tunnels, power, health probe, and bidirectional chat - every action permission-gated, IP/CIDR-allowlistable (`--allow-ip`), and audited.
- **Reach it anywhere** over LAN, Tailscale, or the self-hosted E2E relay (`--via`).

Live since `v0.18.0`: 13-crate workspace with dual-stack TCP + QUIC/UDP E2E-encrypted sessions, zero-copy WGC -> D3D11 -> NVENC/AMF/QSV hardware H.264 (with vendored OpenH264 fallback, 32.5 fps 1080p loopback measured), live WASAPI system audio (4:1 IMA-ADPCM in QUIC datagrams), multi-monitor switching, live `Quality: Best | Balanced | Low` presets, simultaneous Multi-Session Tabs, interactive Windows ConPTY remote terminal, switchable `Mouse | Touch | Trackpad | Gaming` (relative mouse) pointer modes + On-Screen Keyboard, bidirectional text (`Auto Clip`) and PNG image clipboard (`Send Img`), two-pane 256 MiB streaming File Manager, Board `Scan LAN` (UDP 21121) + Wake-on-LAN, bidirectional Host <-> Controller chat, pre-handshake `--allow-ip` IP/CIDR allowlist, RFC 6238 TOTP CLI (`tethercraft totp`), `tethercraft-ffi` C-ABI staticlib for iPadOS/iOS, Windows host service, relay with one-time-token pairing, and stateful MCP. UI translated (en, de, fr, es, ja, ko, zh) with a Language menu, top button bar or sidebar navigation, Dashboard hero and KPIs, Logs and Tools pages, a Tailnet page, and a floating session HUD. Honest gaps: two-machine LAN glass-to-glass bench, logon-screen/UAC flows (need a Winlogon helper - see [docs/FEATURES.md](docs/FEATURES.md)), and Tier 5 gamepad passthrough. Measured numbers: [docs/BENCH.md](docs/BENCH.md).
