# Competitive Analysis: Why TetherCraft Exists

![TetherCraft 4-panel Kaffeehaus story](assets/tethercraft-story.jpg)

Remote desktop software has two chronic, well-documented failures:

1. **Consecutive money-grabs** by commercial apps that win trust as free or cheap personal tools and then lock users out behind hostile pricing and telemetry.
2. **Tech-support scam abuse**, where legitimate, signed remote-control apps are weaponized to take over elderly relatives' PCs and drain their bank accounts.

TetherCraft is a clean-room, pure-Rust remote desktop (MIT OR Apache-2.0) built to address both problems from the first commit.

---

## 1. The sad story of consecutive remote-control money-grabs

Anyone who has supported family PCs or managed a small homelab over the last 15 years has watched the same bait-and-switch play out over and over:

- **LogMeIn (2014):** Built a huge user base on LogMeIn Free, then killed the free tier with **seven days' notice** and raised commercial subscription prices sharply year after year.
- **TeamViewer:** Won the world as the default free tool for helping parents and friends. Then came aggressive "commercial use suspected" heuristics that locked out genuine personal users (5-minute forced disconnects, cooldown timers, paperwork appeals), alongside high-priced auto-renewing business contracts with notoriously rigid cancellation windows. The closed-source, always-on C++ monolith also carries recurring high-severity exposure - most recently **CVE-2026-125690 (CVSS 10.0, bulletin TV-2026-1017, Dec 2026)**, a zero-click unauthenticated remote code execution chain across TeamViewer Remote, Tensor, and ONE (Windows, Linux, macOS, mobile; fixed in 15.84.7, requiring emergency server-side blocks on new inbound connections for unpatched clients).
- **AnyDesk:** Grew rapidly as the fast, lightweight, fairer alternative to TeamViewer. Once dominant, it followed the same trajectory: nag popups, artificial connection delays on free accounts, shrinking device limits, and enterprise-first upsells.
- **Splashtop, Chrome Remote Desktop, Parsec, and cloud RMMs:** Each solves one slice while trading away local ownership: mandatory vendor cloud accounts, Google ecosystem lock-in, non-commercial restrictions, or per-seat SaaS rent for basic features like an address book or unattended access.

**The structural cause:** When a vendor operates the mandatory rendezvous/relay cloud and controls a closed-source client, the user's machines are rented back to them. Eventually investors or acquirers pull the pricing lever.

---

## 2. The RustDesk story

**RustDesk** broke that cycle and deserves real credit:
- Open-source Rust client and self-hostable rendezvous/relay server (`hbbs` / `hbbr`).
- Fast, modern video codecs and broad platform reach.
- Proved that self-hosted, low-latency remote desktop does not require a commercial cloud middleman.

Why TetherCraft is built as a **clean-room MIT/Apache-2.0 sibling** rather than a fork of RustDesk:

1. **Licensing and Pro split:** RustDesk's client and OSS server are AGPL-3.0, while key management features (address book, audit log, web console, strategies, OIDC/LDAP) live in proprietary **RustDesk Server Pro**. TetherCraft is MIT OR Apache-2.0 with address book, audit log, and relay pairing in the open workspace.
2. **GUI-first vs. unified command bus:** RustDesk was built GUI-first; its CLI covers deployment flags only, and a full CLI has been an open request since 2021. TetherCraft puts the GUI, a complete scriptable CLI, and a confirm-gated MCP server on **one shared command bus** with one host policy engine.
3. **Security architecture from commit one:** Real-world remote-desktop CVE classes (memory-corruption RCE in legacy C++ network parsers such as TeamViewer CVE-2026-125690, replayable password auth, relay visibility, weak host-side authorization, unsigned config/update paths) are much easier to eliminate in a fresh design: pure-Rust memory safety (`deny(unwrap_used, expect_used, panic)`), strict postcard parser bounds, optional pre-handshake `--allow-ip` IP/CIDR filtering on TCP and QUIC accept, SPAKE2 PAKE, Ed25519 pinned device keys with 8-word TOFU verification, ChaCha20-Poly1305 E2E encryption over relays, and per-message host policy enforcement.
4. **Scam resistance as a core requirement:** RustDesk, like TeamViewer and AnyDesk, still optimizes for low-friction ad-hoc connection by strangers.

*(Clean-room rule: TetherCraft never reads, copies, or translates any RustDesk source code, `.proto` files, assets, or strings.)*

---

## 3. The remote-control scam problem ("granny's PC")

Every day, organized call-center scammers steal billions from older and non-technical people using a simple playbook:

1. A fake bank alert, pop-up warning, or phone call ("Microsoft Support", "Amazon Fraud Department", "your bank's security team") creates urgency and panic.
2. The scammer talks the victim into downloading a **legitimate, code-signed remote-control app** (TeamViewer QuickSupport, AnyDesk, UltraViewer, ConnectWise ScreenConnect, or RustDesk). Because the binary is legitimate, Windows Defender and antivirus tools do not block it.
3. The victim reads out a 9-digit ID and clicks "Accept".
4. Within seconds, the scammer has **full mouse/keyboard control, file transfer, screen blanking ("privacy mode"), and unattended persistence**. They open the victim's browser, watch them log into online banking, blank the screen while initiating wire transfers or crypto purchases, or edit page HTML to fake a "refund overpayment".

**Why mainstream remote-desktop tools fail to stop this:**
- Their enterprise customers demand **zero-friction ad-hoc support** ("QuickSupport" single-exe, instant full control on first click, screen blanking available to the first-time caller).
- A tiny warning dialog that the caller can talk the victim through clicking in 2 seconds ("just click Allow, that's normal") does not work under social engineering.

---

## 4. What TetherCraft tries to mitigate (R1-R7 in code)

TetherCraft cannot make social engineering impossible, but it refuses to be an easy weapon for a stranger on the phone. Our anti-scam rules (PRD section 17) are enforced in host code, not hidden in a settings checkbox:

| Rule | Threat it targets | Mitigation in TetherCraft |
|---|---|---|
| **R1: Non-skippable onboarding gate** | Victim pressured on the phone to install and immediately accept a stranger | First launch shows a full-screen question with a **20-second mandatory wait**: *"Did someone call, email, text or show a pop-up telling you to install this?"* Answering **Yes** or **Not sure** locks the PC into **24-hour outgoing-only mode** (all incoming connections refused, persistent banner telling the user to hang up). |
| **R2: Stranger tier by default** | First-time caller immediately taking over mouse, files, or screen | Every new peer starts as **Stranger**: view-only, no file transfer, no terminal, no screen blanking/privacy mode, no input blocking, no unattended access, hard 30-minute session cap, local recording forced on. Enforced per-message on the host. |
| **R3: No in-session trust promotion** | Scammer talking the victim into clicking "Grant full access" mid-call | Promoting a peer to `TrustedHelper` (for genuine family IT support) cannot be done from inside an active session. Requires an in-person token or a 24-hour local cooling-off started outside any session. |
| **R4: Scam Shield** | Scammer viewing or operating online banking / password managers | Banking, payment, and password-manager windows are shielded (blurred and input-blocked) during Stranger sessions. |
| **R5: Risk scoring + local interstitial** | Classic scammer script behaviors during a session | Suspicious sequences trigger an input freeze and a local capture-excluded warning that the remote caller cannot see or dismiss. |
| **R6: One-click evidence + block** | Victim realizing afterward they were scammed | One action exports an audit/evidence bundle and permanently blocks the caller's Ed25519 device key. |
| **R7: No QuickSupport, no stealth** | Disposable scammer-friendly executables and hidden persistence | Consumer builds always run R1. No onboarding-free QuickSupport exe, no silent install, no hidden tray, no stealth screen-hiding. |

---

## 5. Landscape comparison

| Capability | TeamViewer | AnyDesk | LogMeIn | RustDesk (OSS / Pro) | TetherCraft |
|---|---|---|---|---|---|
| License | Proprietary | Proprietary | Proprietary | AGPL-3.0 / Proprietary Pro | MIT OR Apache-2.0 |
| Self-hosted relay | No | Enterprise only | No | Yes (`hbbs`/`hbbr`) | Yes (`tethercraft server`) |
| Money-grab / lock-out risk | High (proven) | High (proven) | High (proven) | Low (OSS) / Pro paywall | None (local + open) |
| E2E encryption over relay | Vendor-controlled | Vendor-controlled | Vendor-controlled | Yes | Yes (SPAKE2 + ChaCha20-Poly1305) |
| Full CLI + MCP automation bus | No | Minimal CLI | No | Deployment CLI only | Yes (shared host policy bus) |
| Anti-scam defaults (R1-R7) | Weak (QuickSupport) | Weak | Weak | Weak (ad-hoc full control) | Built into core + host policy |
| Maturity (2026-12) | Mature | Mature | Mature | Mature | Active (`v0.18.0`, Windows Tier 1-4 + iOS FFI) |

---

## 6. QuickSupport, stealth, and privacy mode: legitimate uses vs. abuse

These features have real enterprise and power-user value, which is why commercial tools ship them. TetherCraft restricts or forbids them in consumer builds because **the exact same mechanics are what scammers, stalkerware, and ransomware operators exploit**:

| Feature | Legitimate use | Abuse vector | TetherCraft stance |
|---|---|---|---|
| **QuickSupport (single-exe ad-hoc)** | Customer runs one portable exe for a 10-minute vendor fix without installing a background service or needing admin rights. | Scammer talks a victim into running it and gets full mouse, keyboard, file, and blanking control in under 20 seconds. | `tethercraft.exe` is already a portable single exe, **but R1 (20 s gate) and R2 (Stranger = view-only) are never skipped**. Helpdesks can still view and guide verbally. |
| **Screen blanking (Privacy Mode)** | Working remotely on your own office PC in an open-plan office so passers-by cannot read your screen; kiosk maintenance. | **#1 banking-scam weapon:** Scammer blanks granny's screen ("Windows is updating") while wiring money from her open bank tab. | **Blocked for Strangers (R2).** Planned only for pre-enrolled `Managed`/`TrustedHelper` peers (Tier 4), with a local physical escape key. |
| **Silent / unattended install** | Corporate IT pushing an agent to 500 company laptops via Intune/GPO. | Signed RMM-as-malware (ransomware persistence) and stalkerware. | **No silent consumer install.** `tethercraft service install` requires local admin and explicit config editing; default grants nothing. |
| **Hidden tray / no indicator** | Locked-down kiosks where users should not close the daemon. | Covert surveillance (stalkerware). | **Hard non-goal (PRD sec 5).** Active desktop sessions always show a visible indicator and write a local audit log. |

See [USE_CASES.md](USE_CASES.md) for the full supported vs. unsupported use-case breakdown.

---

## 7. Feature gaps vs. competitors: what deserves a clean-room filch

What RustDesk, AnyDesk, TeamViewer, LogMeIn, Splashtop, and Parsec have that TetherCraft does **not** yet support, ranked by whether we should build a clean-room version:

### High-value features worth building (clean-room)

1. **Hardware H.264 / H.265 / AV1 via OS APIs (Windows Media Foundation MFT, Apple VideoToolbox):** Automatically routes to NVENC (NVIDIA), AMF (AMD), and Quick Sync (Intel) with software OpenH264 fallback, plus adaptive bitrate/resolution. *(Shipped v0.12.0/v0.13.0: zero-copy WGC -> D3D11 -> NVENC/AMF/QSV MFT + live `Quality: Best | Balanced | Low`; `tethercraft-ffi` ready for iOS VideoToolbox.)* *(RustDesk, AnyDesk, Parsec)*
2. **Multi-monitor switcher + "show all" + remember last monitor per peer:** Essential for multi-screen workstations. *(Multi-monitor switcher shipped v0.12.0; "show all" planned.)* *(RustDesk, AnyDesk, TeamViewer)*
3. **Virtual display driver for headless Windows/Linux hosts:** Lets headless homelab boxes stream at arbitrary resolution without an HDMI dummy plug. *(RustDesk, Parsec)*
4. **Windows Ctrl+Alt+Del (SAS) + logon-screen / UAC secure-desktop access via the Windows service:** Needed for real Windows admin sessions. *(TeamViewer, AnyDesk, RustDesk)*
5. **Live remote system audio (Opus / IMA-ADPCM):** Hearing alerts, media, or calls from the remote host. *(Shipped v0.12.0: WASAPI loopback + 4:1 IMA-ADPCM in QUIC datagrams.)* *(RustDesk, AnyDesk, Splashtop, Parsec)*
6. **Clipboard file copy/paste + drag-and-drop onto the session canvas:** Faster day-to-day file moves than opening a file browser. *(Auto-Clip text + PNG image clipboard + 256 MiB streaming File Manager shipped v0.13.0/v0.14.0; canvas drag-and-drop planned.)* *(AnyDesk, TeamViewer, RustDesk)*
7. **Session whiteboard / laser-pointer annotation overlay:** Huge win for **view-only family tech support** - point to the exact button on grandma's screen without taking over her mouse. *(AnyDesk, TeamViewer)*
8. **Remote cursor rendering + "show local cursor" + relative mouse mode:** Fixes cursor lag and enables 3D/CAD/phone-trackpad workflows. *(Switchable `Mouse | Touch | Trackpad | Gaming` relative mouse shipped v0.12.1 + `main`.)* *(AnyDesk, RustDesk, Parsec)*
9. **Session tabs / multiple simultaneous sessions in one window:** Operate two machines side by side. *(Shipped v0.13.0.)* *(AnyDesk, RustDesk)*
10. **UDP hole punching (direct P2P NAT traversal) + WebSocket/proxy fallback:** Cuts latency and relay bandwidth when both sides are behind NAT. *(RustDesk, AnyDesk)*
11. **LAN auto-discovery (mDNS / local broadcast):** Zero-config discovery of your own machines on the same Wi-Fi/LAN. *(Shipped v0.13.0/v0.14.0: UDP 21121 broadcast `tethercraft discover` + Board `Scan LAN` + Wake-on-LAN.)* *(RustDesk, AnyDesk)*
12. **Low-latency game streaming (Under Development / TODO, Tier 4/5):** Zero-copy D3D11 -> NVENC/MFT hardware encode + QUIC/UDP datagrams + WASAPI audio + relative mouse *(all shipped)* + virtual gamepad passthrough *(remaining)*. RustDesk cannot do this; adding it lets one tool replace both remote-desktop and Sunshine/Moonlight setups. See [GAME_STREAMING.md](GAME_STREAMING.md). *(Parsec, Sunshine/Moonlight)*

### Features we intentionally skip (anti-features / abuse vectors)
- Onboarding-free QuickSupport full-control executable (R7).
- Covert/stealth mode, hidden tray, silent consumer install (PRD sec 5).
- Built-in RMM/MDM software inventory and policy push (PRD sec 5).
- Mandatory vendor cloud account or SaaS licensing server.

## 8. RustDesk, verified 2026-12-12 (what it has, what it does not)

Checked against current RustDesk docs and repositories on 2026-12-12, not from
memory. The point is to separate real gaps from wishful thinking.

| Question | Current answer | Source |
|---|---|---|
| CLI | A GUI app with command-line flags (`--get-id`, `--assign`, `--option`). No `--json`, no stable automation contract. An open issue (#16728) reports `--option` doing a read-modify-write that can silently fall back to a local config snapshot. | RustDesk client docs, GitHub issues |
| MCP | Not upstream. A proposal exists (discussion #16246). Third-party servers do: `zsunny6658/rustdesk-mcp`, `YaoxinCS/RustdeskMCP` (fork with embedded MCP), `meumeu-dev/mcp-rustdesk`, and the fleet wrapper `sandraschi/rustdesk-mcp`. | GitHub |
| AI | No upstream AI. No local model, no summarization, no scam-phrase detection. Forks add agent control, which is control, not assistance. | RustDesk docs/blog |
| Tailscale | No native integration. Enable Security > Direct IP access and type the tailnet IP. Direct IP uses TCP port 21118 by default; UDP is an open request (#13966). | Tailscale solution guide, RustDesk discussions |
| Relay | Free public rendezvous/relay, self-hostable `hbbs`/`hbbr`, and a commercial proprietary Server Pro for management. The "payola SaaS" concern is really Pro and hosted management, not the free relay. | rustdesk.com, server docs |
| Licence | AGPL-3.0. Copying code into a MIT/Apache or proprietary product is contamination. | repository licence |
| Policy | No per-capability consent, no signed session receipts, no witness mode, no time/bandwidth budgets, no R1-R7 scam gates. | absence of features |

### Reasons to choose TetherCraft that survive scrutiny

1. Automation contract: every action is a CLI verb and an MCP tool with
   `--json` and confirm gates; RustDesk has flags, not a contract.
2. AGPL: TetherCraft stays MIT/Apache and can be embedded in the fleet.
3. Policy layer: per-capability consent, audit with attribution, and (planned)
   signed receipts are product decisions RustDesk has not made.
4. Local AI assistance on the host, never trusted with control.
5. Tailnet as a first-class path: peer enumeration, install probe, one-click
   connect; RustDesk requires a manual Direct IP setting.

### Reasons not to be smug

- Maturity: RustDesk ships 1.5.x with Wayland work, WebRTC paths, mobile
  controllers and years of codec and NAT edge cases, all proven on real
  machines. TetherCraft has none of that proven on two machines yet.
- Their relay network and hole punching work today; ours is Phase A.
- MCP already exists in their ecosystem, including our own wrapper. The gap is
  upstream policy and automation, not the letters MCP.
- Users compare polish, and today the TetherCraft GUI loses that comparison.

Choose TetherCraft for policy, receipts, agent automation and tailnet-first
operations. Do not claim RustDesk "cannot" do things it can bolt on; claim what
it has not chosen to do.

### The short answer, as it stood in the README until 0.19.0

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
because RustDesk "cannot" do something it has not chosen to do. The full comparison
with sources is above.
