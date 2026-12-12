//! In-app operator guide: the Help window section. Topics are data
//! (`HelpTopic::ALL` plus `title` and `body`) so tests can check the guide
//! stays complete and ASCII-only; `render_help` draws it.

/// Help sub-tabs inside the Help window section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpTopic {
    QuickStart,
    PeerBoard,
    MediaAndQuic,
    TrustAndSafety,
    UseCases,
    WhyNotRustDesk,
    Relay,
    ServiceAndCli,
    SkinsAndChat,
    Troubleshooting,
}

impl HelpTopic {
    pub const ALL: [HelpTopic; 10] = [
        HelpTopic::QuickStart,
        HelpTopic::PeerBoard,
        HelpTopic::MediaAndQuic,
        HelpTopic::TrustAndSafety,
        HelpTopic::UseCases,
        HelpTopic::WhyNotRustDesk,
        HelpTopic::Relay,
        HelpTopic::ServiceAndCli,
        HelpTopic::SkinsAndChat,
        HelpTopic::Troubleshooting,
    ];

    pub fn title(self) -> &'static str {
        match self {
            HelpTopic::QuickStart => "Quick Start",
            HelpTopic::PeerBoard => "Peer Board",
            HelpTopic::MediaAndQuic => "QUIC, GPU & Audio",
            HelpTopic::TrustAndSafety => "Trust & Safety",
            HelpTopic::UseCases => "Use Cases",
            HelpTopic::WhyNotRustDesk => "Why not RustDesk?",
            HelpTopic::Relay => "Relay (NAT)",
            HelpTopic::ServiceAndCli => "Service & CLI",
            HelpTopic::SkinsAndChat => "Skins & Chat",
            HelpTopic::Troubleshooting => "Troubleshooting",
        }
    }

    pub fn body(self) -> &'static str {
        match self {
            HelpTopic::QuickStart => "TetherCraft is a pure-Rust remote desktop: native protocol over TCP or QUIC/UDP, SPAKE2 password login, ChaCha20-Poly1305 E2E encryption, pinned host keys, host-enforced permissions.\n\nYour first 60 seconds:\n\n1. Host a peer: tethercraft host --port 21120 --password-file pw.txt --grants keyboard,clipboard,file,audio (binds both TCP and QUIC/UDP on port 21120; add --fake-frames for synthetic frames, no GPU needed).\n\n2. Trust it: tethercraft book add goliath <host-id-hex> --addr 127.0.0.1:21120 --alias Goliath (or use + Add in the GUI sidebar), then compare the fingerprint words the host prints with what you were told out of band.\n\n3. Connect: pick the card on the Board and press Connect to open the in-window dial dialog (check QUIC/UDP for low latency), or run tethercraft serve goliath --password-file pw.txt --frames 10 --out frame.ppm for a headless capture.\n\nPasswords never go on the command line: put them in a file and pass --password-file.",
            HelpTopic::PeerBoard => "The Board is the home view: one card per address-book peer, grouped into Ready to connect, First contact (verify words), and Needs an address. The left sidebar includes full Address Book CRUD (+ Add, Edit, Remove, Promote, Demote) persisted directly to SQLite.\n\nBoard toolbar actions: Scan LAN broadcasts a UDP 21121 discovery probe and lists live TetherCraft hosts on your subnet for one-click add; Wake (WoL) sends a Wake-on-LAN magic packet to a peer's MAC address.\n\nGreen dot: the host key is pinned, dialing enforces it. Amber dot: first contact, compare the host words out of band before trusting. Cards show alias, id, address, and trust tier.\n\nClick selects, double-click (or the Connect button) opens the in-window Connect modal with masked password, QUIC/UDP low-latency toggle, optional --via relay, and view-only toggle. Connecting to a second peer opens a new tab in the Multi-Session Tab bar without closing your active session. First contact shows a top TOFU banner with the 8 fingerprint words until dismissed. Copy ID puts the peer id on the clipboard; the search box filters by name, id, tier, or address.",
            HelpTopic::MediaAndQuic => "QUIC/UDP multi-lane transport: tethercraft host listens on both TCP and QUIC/UDP on the same port (default 21120). Enable QUIC/UDP in the Connect modal or dial quic://host:21120 from the CLI. QUIC pins the host's exact Ed25519 key in TLS 1.3 and splits traffic into three lanes: a reliable bidirectional stream for input/files/clipboard/control, independent unidirectional streams for H.264 video frames, and unreliable QUIC datagrams (RFC 9221) for audio so packet loss never head-of-line blocks input. The live Session toolbar displays QUIC <ms> (smoothed RTT) or TCP.\n\nZero-copy GPU encoding (Windows): live H.264 sessions automatically use WGC ID3D11Texture2D -> D3D11 VideoProcessor (BGRA8 to NV12 in VRAM) -> Windows Media Foundation hardware H.264 MFT (NVENC, AMF, or Quick Sync) with zero CPU staging copies. Unsupported drivers or active R4/R5 privacy masking fall back automatically to CPU WGC + OpenH264. Use the Quality selector (Best, Balanced, Low) to adjust stream bitrate and framerate live.\n\nRemote audio, pointer modes, ConPTY & Session toolbar: when Permission::Audio is granted, Windows WASAPI loopback captures host system audio, compresses 20 ms chunks 4:1 via pure-Rust IMA-ADPCM (967 bytes per stereo 48 kHz packet, fitting inside one QUIC datagram with zero drift on loss), and plays back locally. Use the Session toolbar to switch pointer mode (Mouse for direct desktop cursor, Touch for tap/hold/swipe, Trackpad for relative finger drag with a visible virtual cursor on tablets/iPad, Gaming for raw relative mouse deltas), toggle the On-Screen Keyboard (Keyboard: QWERTY, sticky Shift/Ctrl/Alt/Win, Fn row, Ctrl+C/V/Z, Alt+Tab, Win+D, arrows), open the interactive Windows ConPTY Terminal dock (Permission::Terminal), switch remote monitors, mute/unmute audio, sync text or PNG images (Auto Clip / Get Clip / Send Clip / Send Img), open the two-pane 256 MiB streaming File Manager (Files), take screenshots, or adjust zoom.",
            HelpTopic::TrustAndSafety => "Trust on first use: the first connect records the host key loudly; every later connect refuses a different key. Relay dials require a known key, never TOFU over the relay.\n\nNetwork and 2FA hardening: pass --allow-ip <IP-or-CIDR> (repeatable) to tethercraft host to drop non-matching source addresses on TCP and QUIC accept before any handshake frame is parsed. Use tethercraft totp generate / verify for RFC 6238 6-digit TOTP codes.\n\nR1 install gate: the first window run asks whether someone told you to install this; answering yes or not sure locks hosting into 24 h outgoing-only with a banner. R2 stranger tier: unknown peers get view-only plus denials on files, terminal, tunnel, blanking, and power, with a 30 min cap and local recording. Promotion to trusted_helper or managed cannot happen inside a live session.\n\nIf someone on the phone tells you what to click, hang up: Microsoft, Apple, banks, and the police never call you to install remote software.",
            HelpTopic::UseCases => "Supported: your own machines over LAN or Tailscale (TCP or QUIC/UDP), safe family IT support with R1-R7 guardrails, scripted CLI and confirm-gated MCP automation, self-hosted E2E relay (--via), zero-copy GPU H.264 + compressed WASAPI audio streaming, simultaneous Multi-Session Tabs, interactive Windows ConPTY terminal, two-pane 256 MiB streaming file transfer, Gaming relative mouse mode, tethercraft-ffi C-ABI staticlib for iPadOS/iOS, and planned Tier 5 gamepad passthrough.\n\nRestricted or intentionally NOT supported:\n\n- Onboarding-free QuickSupport for strangers: portable single-exe is supported, but R1 (20 s gate) and R2 (Stranger = view-only) are never skipped so phone scammers cannot grab instant control.\n\n- Stealth / hidden tray / silent consumer install: forbidden (hard non-goal) to prevent stalkerware and signed-RMM malware abuse. Active desktop sessions always show an indicator and audit log.\n\n- Screen blanking (Privacy Mode) for Strangers: blocked by R2 to stop bank-transfer scams; planned only for pre-enrolled Managed/TrustedHelper peers.\n\n- Public SaaS cloud relay: self-host tethercraft server or use Tailscale/LAN directly.",
            HelpTopic::WhyNotRustDesk => "RustDesk is mature, Rust, FOSS and popular, so the honest comparison matters more than the marketing one. Checked against its current docs and repos on 2026-12-12: it has command-line flags (--get-id, --assign, --option) but no JSON automation contract, and an open issue reports --option doing a read-modify-write that can silently fall back to a local config snapshot. It has no upstream MCP (only a proposal plus third-party servers, including the fleet wrapper rustdesk-mcp), no AI, and no native Tailscale integration: you enable Security > Direct IP access and type the tailnet IP (TCP 21118 by default). Its licence is AGPL-3.0, and its relay model is a free public relay plus a proprietary Server Pro for management.\n\nWhat TetherCraft does differently: every action is a CLI verb and an MCP tool with --json and confirm gates; the code stays MIT/Apache; the host enforces per-capability policy with audit attribution (signed receipts planned); a local model can assist without ever being given control; and tailnet is a first-class path (Tailscale peer listing, install probe, one-click connect as a stranger) instead of a manual checkbox.\n\nWhat RustDesk still wins: codecs, mobile controllers, years of NAT and Wayland edge cases, and visual polish. TetherCraft has not proven a two-machine run yet. Choose it for policy, automation and tailnet-first operations, not because RustDesk cannot do something it has not chosen to do. Sources and the full table: docs/COMPETITIVE_ANALYSIS.md section 8.",
            HelpTopic::Relay => "Direct LAN or Tailscale is the default. When the host sits behind NAT, relay through a self-hosted rendezvous server: host with tethercraft host --via SERVER (or --via on any controller verb or in the Connect modal), after one direct connect so the key is pinned.\n\nPairing uses one-time tokens: the host awaits, the controller bridges, both claim. All post-handshake traffic is ChaCha20-Poly1305 E2E encrypted (keys derived from SPAKE2 plus both Ed25519 keys with monotonic nonces), so the relay only pipes opaque ciphertext and cannot read or inject frames.",            HelpTopic::ServiceAndCli => "Windows host service (needs elevation): tethercraft service install [--config PATH] writes a template config under %PROGRAMDATA%\\TetherCraft, then start, stop, and uninstall manage the SCM entry. service-run is hidden plumbing that hosts from the config file. The default template grants nothing until you edit it.\n\nCLI verbs mirror the GUI and MCP: discover (UDP 21121 LAN scan), wake <MAC> (Wake-on-LAN), totp generate|verify (RFC 6238), health [--json], monitors ls|select, clipboard get|set, files ls/get/put/mv/rm/mkdir, sync with --direction/--conflict plus --delete --confirm gates, exec, restart, shutdown, lock, tunnel local-port:remote-target, chat, screenshot, batch manifests, broadcast-file and collect-files across peers. Pass --allow-ip <IP/CIDR> on host to restrict source addresses; prefix peer addresses with quic:// for QUIC/UDP. Every verb supports --json; MCP tools need confirm=true and are audited.",
            HelpTopic::SkinsAndChat => "Skins live in Settings, Appearance: six console themes (Tether Dark, Club Dark, Midnight Ops, Daylight Booth light, Synthwave Outrun, Baroque Velvet & Gold) plus six procedural backdrops (Solid, Brushed Metal, Carbon Weave, Starfield, Sparkle Club, Gold Damask), card styles (Clean Flat, Bold Drop Shadow, Neon Outer Glow, Baroque Double Frame, LCARS Bracket), intensity and card-opacity sliders, all persisted to ui.json next to the store. The top menu bar (Session, Edit, View, Command, Window, Help) mirrors the tabs, with the standard five help dialogs; Ctrl+, opens Settings, Ctrl+B toggles the sidebar.\n\nBidirectional Chat lives in a right-side dock next to the live session (and on the Host panel): messages stream both ways over the encrypted session and are recorded in the host audit log. The Summarize button sends the audit tail plus your elicitation instructions to your local LLM and shows the answer; Test LLM checks the endpoint with a one-line ping.\n\nLLM settings: endpoint defaults to a local Ollama server (http://127.0.0.1:11434), model is yours to pick, and the summary instructions are yours to word (nothing is bundled, nothing phones home). With no model set the buttons say so instead of failing silently.",
            HelpTopic::Troubleshooting => "Wrong password: the host rate-limits logins, wait and retry; check the password file for a trailing newline (trimmed automatically) and confirm the peer name.\n\nTampered key refused: the host reinstalled or a relay is feeding you a different key; verify the words and re-add with book add if the reinstall is legitimate.\n\nQUIC connect fails: ensure UDP port 21120 is reachable on the host firewall (tethercraft host listens on both TCP and UDP 21120); uncheck QUIC/UDP or drop the quic:// prefix to fall back to TCP.\n\nRelay wait never pairs: the host must be awaiting with the same server address, and the controller needs the pinned key (connect directly once first).\n\nService fails to start: install and start need elevation; the password_file path must be readable by LocalSystem; check the config JSON parses.\n\nEmpty board: add a peer with + Add in the sidebar or tethercraft book add <peer> <host-key-hex> --addr host:port.",
        }
    }
}

/// Draw the Help section: topic tab row plus scrollable body text.
pub fn render_help(ui: &mut eframe::egui::Ui, active: &mut HelpTopic) {
    ui.heading("TetherCraft Operator Guide");
    ui.horizontal_wrapped(|ui| {
        for topic in HelpTopic::ALL {
            if ui
                .add(eframe::egui::Button::selectable(
                    *active == topic,
                    topic.title(),
                ))
                .clicked()
            {
                *active = topic;
            }
        }
    });
    ui.separator();
    eframe::egui::ScrollArea::vertical().show(ui, |ui| {
        ui.label(
            eframe::egui::RichText::new(active.title())
                .strong()
                .size(16.0),
        );
        ui.add_space(4.0);
        for para in active.body().split("\n\n") {
            ui.label(para);
            ui.add_space(6.0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_has_title_and_body() {
        assert!(HelpTopic::ALL.len() == 10);
        for topic in HelpTopic::ALL {
            assert!(!topic.title().is_empty());
            assert!(topic.body().len() > 100);
        }
    }

    #[test]
    fn help_stays_ascii() {
        for topic in HelpTopic::ALL {
            assert!(!topic.title().contains('—'), "em dash in {:?} title", topic);
            assert!(!topic.body().contains('—'), "em dash in {:?} body", topic);
            assert!(topic.body().is_ascii(), "non-ASCII in {:?} body", topic);
        }
    }

    #[test]
    fn help_covers_password_rule() {
        let bodies: Vec<&str> = HelpTopic::ALL.iter().map(|t| t.body()).collect();
        let all = bodies.join("\n");
        assert!(all.contains("--password-file"));
        assert!(all.contains("book add"));
    }
}
