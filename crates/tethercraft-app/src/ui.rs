//! L3 egui controller window.
//!
//! Window sections (Board, Session, Help) switch the central panel; the
//! Board is the RustDesk-style peer kanban, Session shows the live stream,
//! Help renders the operator guide. Includes the R1 install gate: a
//! non-skippable full question with a 20-second wait before the answer
//! buttons activate.

use chrono::{DateTime, Utc};
use eframe::egui;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};
use tethercraft_input::InputEvent;

pub use super::board::{BoardCol, BoardState, PeerCard};
use super::files_ui::{FileManagerUi, FileUiAction};
use super::skin::{apply_skin, paint_backdrop, Backdrop, CardStyle, UiSettings, SKINS};

/// How long the R1 screen waits before the answer buttons activate.
pub const ONBOARDING_WAIT_SECS: u64 = 20;
/// Outgoing-only window after a yes/not-sure answer (matches core R1).
pub const OUTGOING_ONLY_SECS: i64 = 24 * 60 * 60;

/// Window sections. The board is the RustDesk-style home; Session shows the
/// live stream; Help renders the operator guide inside the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppSection {
    Board,
    Dashboard,
    Tailnet,
    Session,
    /// This window's audit lines, with filter and export.
    Logs,
    /// Every command-line verb and MCP tool.
    Tools,
    Settings,
}

impl AppSection {
    /// Help is not a section: it is the Help menu and the Help Center
    /// (CRAFT_MENU_BAR_STANDARD 2.3 B); the navigation has a Help entry that
    /// opens it.
    pub const ALL: [AppSection; 7] = [
        AppSection::Board,
        AppSection::Dashboard,
        AppSection::Tailnet,
        AppSection::Session,
        AppSection::Logs,
        AppSection::Tools,
        AppSection::Settings,
    ];

    pub fn title(self) -> &'static str {
        match self {
            AppSection::Board => "Board",
            AppSection::Dashboard => "Dashboard",
            AppSection::Tailnet => "Tailnet",
            AppSection::Session => "Session",
            AppSection::Logs => "Logs",
            AppSection::Tools => "Tools",
            AppSection::Settings => "Settings",
        }
    }
}

/// Pending downloads: req_id -> (destination, bytes so far).
pub type PendingGets =
    std::sync::Arc<std::sync::Mutex<std::collections::HashMap<u64, (PathBuf, Vec<u8>)>>>;

/// Append one download block to its pending buffer and write the file on eof.
fn finish_block(
    pending: &PendingGets,
    ev_tx: &mpsc::Sender<LiveEvent>,
    req_id: u64,
    chunk: &[u8],
    eof: bool,
) {
    let finished = match pending.lock() {
        Ok(mut map) => {
            if let Some((_, buf)) = map.get_mut(&req_id) {
                if buf.len() as u64 + chunk.len() as u64 <= tethercraft_proto::MAX_TRANSFER_BYTES {
                    buf.extend_from_slice(chunk);
                }
            }
            if eof {
                map.remove(&req_id)
            } else {
                None
            }
        }
        Err(_) => None,
    };
    if let Some((dest, bytes)) = finished {
        let res = match std::fs::write(&dest, &bytes) {
            Ok(()) => LiveEvent::FileDone {
                ok: true,
                message: format!("downloaded {} ({} bytes)", dest.display(), bytes.len()),
            },
            Err(e) => LiveEvent::FileDone {
                ok: false,
                message: format!("save failed: {e}"),
            },
        };
        let _ = ev_tx.send(res);
    }
}

/// Badge text for a dashboard tile: the running watched apps, or "none".
pub fn agent_badges(running: &[String]) -> String {
    if running.is_empty() {
        "none".to_string()
    } else {
        running.join(", ")
    }
}

/// Stable peer id for a tailnet row: hostname lowercased with non-alphanumeric
/// runs collapsed to '-', falling back to the IP when the hostname is empty.
pub fn sanitize_peer_id(host: &str, ip: &str) -> String {
    let mut out = String::new();
    for ch in host.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if !trimmed.is_empty() {
        return trimmed;
    }
    let ip_id: String = ip
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let collapsed = ip_id
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    format!("tailnet-{collapsed}")
}

/// Tailnet page state: peers, background scan, and the one-click connect box.
pub struct TailnetState {
    pub peers: Vec<crate::tailnet::TailPeer>,
    pub scanning: bool,
    pub error: Option<String>,
    pub filter: String,
    pub port: u16,
    pub rx: Option<mpsc::Receiver<Result<Vec<crate::tailnet::TailPeer>, String>>>,
    pub scanned_once: bool,
}

impl Default for TailnetState {
    fn default() -> Self {
        Self {
            peers: Vec::new(),
            scanning: false,
            error: None,
            filter: String::new(),
            port: 21120,
            rx: None,
            scanned_once: false,
        }
    }
}

/// First-contact TOFU warning banner shown until the operator dismisses it.
#[derive(Debug, Clone)]
pub struct TofuNotice {
    pub peer_id: String,
    pub words: String,
    pub key_hex: String,
}

type DialResult = Result<(LiveSource, [u8; 32], String), String>;
pub type TofuCallback = Box<dyn Fn(&str, &[u8; 32])>;

struct DialLaunch {
    addr: String,
    password: String,
    view_only: bool,
    expected: Option<[u8; 32]>,
    via: Option<String>,
}

/// In-window connection dialog state (password prompt + background handshake).
pub struct DialPrompt {
    pub peer_id: String,
    pub display_name: String,
    pub addr: String,
    pub expected_key: Option<[u8; 32]>,
    pub password: String,
    pub view_only: bool,
    pub use_quic: bool,
    pub via: String,
    pub in_flight: Option<mpsc::Receiver<DialResult>>,
    pub error: Option<String>,
}

pub struct ControllerUi {
    pub board: BoardState,
    pub tailnet: TailnetState,
    pub selected: Option<String>,
    pub section: AppSection,
    pub zoom: f32,
    pub session_active: bool,
    pub recording: bool,
    pub outgoing_only: bool,
    pub onboarding_open: bool,
    pub onboarding_opened_at: Option<Instant>,
    pub marker_path: Option<PathBuf>,
    pub frame_no: u64,
    pub texture: Option<egui::TextureHandle>,
    pub decode_errors: u64,
    pub audit: Vec<String>,
    pub source: FrameSource,
    pub last_frame: Option<(u32, u32, Vec<u8>)>,
    pub last_rect: Option<egui::Rect>,
    pub last_remote: Option<(u32, u32)>,
    pub last_sent_pos: Option<(i32, i32)>,
    pub live_dead: bool,
    pub pinned_keys: HashMap<String, [u8; 32]>,
    pub dial_prompt: Option<DialPrompt>,
    pub tofu_notice: Option<TofuNotice>,
    pub on_tofu: Option<TofuCallback>,
    pub settings: UiSettings,
    pub show_chat: bool,
    pub show_audit: bool,
    /// Logs page: filter text and the last copy or save result.
    pub logs_filter: String,
    pub logs_notice: Option<String>,
    /// Tools page: filter text, the verbs (read once from the clap definition)
    /// and the MCP tools (asked once from the MCP server binary).
    pub tools_filter: String,
    pub tools_cli: Vec<crate::pages::ToolRow>,
    pub tools_mcp: Option<Result<Vec<crate::pages::ToolRow>, String>>,
    pub tools_mcp_rx: Option<mpsc::Receiver<Result<Vec<crate::pages::ToolRow>, String>>>,
    pub show_palette: bool,
    /// Command palette filter text.
    pub palette_query: String,
    /// Help Center window (Help menu items 3 to 10).
    pub help_center: crate::help_center::HelpCenter,
    /// Keyboard Shortcuts dialog filter text.
    pub shortcuts_query: String,
    pub show_shortcuts: bool,
    pub show_licenses: bool,
    pub show_about: bool,
    /// Welcome screen over the app; never before the safety question.
    pub welcome_open: bool,
    tailscale_installed: bool,
    pub shot_no: u64,
    pub chat_log: Vec<String>,
    pub chat_input: String,
    pub llm_endpoint: String,
    pub llm_model: String,
    pub llm_instructions: String,
    pub llm_result: Option<String>,
    pub llm_answer: Option<mpsc::Receiver<String>>,
    /// Models discovered from the endpoint at runtime (never a static list).
    pub llm_models: Vec<String>,
    llm_models_rx: Option<mpsc::Receiver<Result<Vec<String>, String>>>,
    pub remote_monitors: Vec<tethercraft_proto::MonitorInfo>,
    pub active_monitor: u32,
    pub session_status: Option<String>,
    pub peer_modal: Option<PeerModal>,
    pub on_book: Option<BookCallback>,
    pub show_file_transfer: bool,
    pub file_mgr: FileManagerUi,
    pub pointer_mode: crate::osk::PointerMode,
    pub gamepad: crate::gamepad_poll::GamepadPoller,
    pub annotate: crate::annotate::AnnotateState,
    pointer_state: crate::osk::PointerState,
    pub show_osk: bool,
    pub osk: crate::osk::OnScreenKeyboard,
    pub quality_preset: QualityPreset,
    pub auto_clip: bool,
    last_clip_hash: u64,
    last_clip_poll: Instant,
    pub show_terminal: bool,
    pub term_buf: String,
    pub term_input: String,
    pub active_session_label: String,
    pub parked_sessions: Vec<ParkedSession>,
    pub lan_peers: Vec<tethercraft_net::lan::LanPeer>,
    lan_scan_rx: Option<mpsc::Receiver<Vec<tethercraft_net::lan::LanPeer>>>,
    /// The last network search found nothing.
    lan_scan_empty: bool,
    pub wol_mac: String,
    /// Dashboard thumbnail timestamp for the foreground session.
    dash_active_tex_at: Option<Instant>,
    /// Watched apps running on the foreground host, and when we asked.
    pub health: Vec<String>,
    health_at: Option<Instant>,
    health_watch: Vec<String>,
    /// Session HUD expanded (false = small pill over the stream).
    pub hud_open: bool,
    /// Last pointer activity, for HUD auto-hide.
    hud_activity: Instant,
    /// Session fullscreen: no tabs, no side panels, HUD floating over the image.
    pub fullscreen: bool,
}

/// A live remote session parked in a background tab so multiple hosts stay
/// connected simultaneously and switch in one click without reconnecting.
pub struct ParkedSession {
    pub label: String,
    pub source: FrameSource,
    pub last_frame: Option<(u32, u32, Vec<u8>)>,
    pub last_remote: Option<(u32, u32)>,
    pub live_dead: bool,
    pub remote_monitors: Vec<tethercraft_proto::MonitorInfo>,
    pub active_monitor: u32,
    pub quality_preset: QualityPreset,
    pub auto_clip: bool,
    pub term_buf: String,
    pub show_terminal: bool,
    pub file_mgr: FileManagerUi,
    pub show_file_transfer: bool,
    pub session_status: Option<String>,
    /// Thumbnail texture for the six-tile dashboard, refreshed at a low rate.
    pub thumb: Option<egui::TextureHandle>,
    pub thumb_at: Option<Instant>,
    /// Watched apps currently running on that host (agy, opencode, ...).
    pub health: Vec<String>,
}

/// Live video quality presets sent to the host via `MessageKind::QualitySet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QualityPreset {
    Gaming120,
    Gaming60,
    Best,
    #[default]
    Balanced,
    Low,
}

impl QualityPreset {
    pub const ALL: [QualityPreset; 5] = [
        QualityPreset::Gaming120,
        QualityPreset::Gaming60,
        QualityPreset::Best,
        QualityPreset::Balanced,
        QualityPreset::Low,
    ];

    pub fn label(self) -> &'static str {
        match self {
            QualityPreset::Gaming120 => "120fps",
            QualityPreset::Gaming60 => "60fps",
            QualityPreset::Best => "Best",
            QualityPreset::Balanced => "Balanced",
            QualityPreset::Low => "Low",
        }
    }

    pub fn params(self) -> (u8, u32) {
        match self {
            QualityPreset::Gaming120 => (120, 40_000),
            QualityPreset::Gaming60 => (60, 25_000),
            QualityPreset::Best => (60, 12_000),
            QualityPreset::Balanced => (30, 6_000),
            QualityPreset::Low => (15, 1_500),
        }
    }
}

fn hash_text(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// Strip VT/ANSI CSI and OSC escape sequences so ConPTY output renders cleanly in egui.
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    let _ = chars.next();
                    for ch in chars.by_ref() {
                        if ('@'..='~').contains(&ch) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    let _ = chars.next();
                    while let Some(ch) = chars.next() {
                        if ch == '\x07' || (ch == '\x1b' && chars.peek() == Some(&'\\')) {
                            if ch == '\x1b' {
                                let _ = chars.next();
                            }
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// Address book mutation persisted by the host app (`main.rs`).
#[derive(Debug, Clone)]
pub enum BookAction {
    Upsert {
        id: String,
        alias: Option<String>,
        addr: Option<String>,
        key_hex: String,
    },
    Remove(String),
    SetTier {
        id: String,
        tier: String,
    },
    /// Stranger to trusted helper. Err carries what to tell the user while the
    /// 24 hour wait is running.
    Promote(String),
}

pub type BookCallback = Box<dyn Fn(BookAction) -> Result<(), String>>;

/// In-window Add / Edit Peer modal state.
#[derive(Debug, Clone)]
pub struct PeerModal {
    pub id: String,
    pub alias: String,
    pub addr: String,
    pub key_hex: String,
    pub editing: bool,
    pub error: Option<String>,
}

/// Control commands sent from the GUI Session toolbar to the live host.
#[derive(Debug, Clone)]
pub enum LiveCmd {
    ListMonitors,
    SelectMonitor(u32),
    SetQuality {
        fps: u8,
        bitrate_kbps: u32,
    },
    ClipboardGet,
    ClipboardSet(String),
    ClipboardSendImage(Vec<u8>),
    FileList(String),
    FileDownload {
        remote: String,
        local_dest: PathBuf,
    },
    /// Download only the suffix missing from an existing local file.
    FileDownloadResume {
        remote: String,
        local_dest: PathBuf,
    },
    FileUpload {
        local_src: PathBuf,
        remote: String,
    },
    /// Upload only the suffix missing from an existing partial remote file.
    FileUploadResume {
        local_src: PathBuf,
        remote: String,
        offset: u64,
    },
    /// Cancel any in-flight file upload or download.
    CancelTransfer,
    FileMkdir(String),
    FileDelete(String),
    TermOpen {
        cols: u16,
        rows: u16,
    },
    TermSend(Vec<u8>),
    TermClose,
    /// Ask the host which watched apps are running (agy, opencode, ...).
    Health {
        watch: Vec<String>,
    },
}

/// Whether this PC may host, as the Dashboard shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostingKpi {
    /// The safety question was answered and no window is running.
    Allowed,
    /// The safety question is still open in this window.
    QuestionOpen,
    /// Inside the 24 hour outgoing-only window.
    OutgoingOnly,
}

/// What the Dashboard hero shows. Plain data, so it is tested without a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DashboardKpis {
    /// Address book entries.
    pub peers: usize,
    /// Entries with an address and a pinned key: one click from a session.
    pub peers_ready: usize,
    /// Open sessions, the one in front plus parked tabs.
    pub sessions: usize,
    /// Watched apps the hosts reported running, over all open sessions.
    pub agents_running: usize,
    /// Tailnet peers whose TetherCraft port answered. `None` until a scan ran.
    pub tailnet_open: Option<usize>,
    pub hosting: HostingKpi,
}

/// How many Dashboard cards fit in one row of `avail` points. Never zero, never
/// more than there are cards.
/// Width one board column needs: a 170 px card, the card frame (the
/// Baroque double frame is the widest) and the column frame around it.
/// Width of the navigation sidebar (Ctrl+B switches to it from the top bar).
const NAV_SIDEBAR_WIDTH: f32 = 168.0;

const BOARD_COLUMN_MIN: f32 = 210.0;
// A column must hold the 170 px card inside the widest card style.
const _: () = assert!(BOARD_COLUMN_MIN >= 170.0 + 40.0);

/// How many board columns fit side by side: all three, or one with the
/// groups stacked. Squeezing three into less made cards overlap.
pub fn board_columns(avail: f32, spacing: f32) -> usize {
    if avail >= 3.0 * BOARD_COLUMN_MIN + 2.0 * spacing {
        3
    } else {
        1
    }
}

/// A filled status dot. The ● glyph is missing from the bundled font and
/// drew as an empty box, so it is painted instead.
fn status_dot(ui: &mut egui::Ui, color: egui::Color32) {
    let size = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size * 0.8, size), egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), size * 0.28, color);
}

pub fn dashboard_cards_per_row(avail: f32, card_w: f32, gap: f32, cards: usize) -> usize {
    let fit = ((avail + gap) / (card_w + gap)).floor();
    let fit = if fit.is_finite() && fit >= 1.0 {
        fit as usize
    } else {
        1
    };
    fit.clamp(1, cards.max(1))
}

/// Rows of the Licenses & Notices dialog: component, licence, note.
const LICENSE_ROWS: &[(&str, &str, &str)] = &[
    ("TetherCraft", "MIT OR Apache-2.0", "This program."),
    (
        "OpenH264",
        "BSD-2-Clause",
        "Statically compiled from vendored C++ source at build time; no binary is downloaded. Cisco covers MPEG-LA royalties only for its own binary distribution: a self-built codec binary is the builder's licensing responsibility; fine for lab use, review before public release.",
    ),
    ("egui, eframe", "MIT OR Apache-2.0", "The window."),
    ("egui_commonmark", "MIT OR Apache-2.0", "Renders the Help Center."),
    ("pulldown-cmark", "MIT", "Markdown parser behind the Help Center."),
    ("quinn, rustls", "MIT OR Apache-2.0 (rustls also ISC)", "QUIC transport and TLS 1.3."),
    ("ed25519-dalek, spake2, chacha20poly1305", "BSD-3-Clause / MIT OR Apache-2.0", "Device keys, password login, session encryption."),
    ("Everything else", "see ATTRIBUTION.md", "One row per dependency, checked by cargo-deny."),
];

/// The Help menu entry a key press asks for: F1 or Ctrl+/ for Keyboard
/// Shortcuts, Ctrl+Shift+P or Ctrl+K for the Command Palette. Ctrl+/ and
/// Ctrl+K are left to a text field that has the keyboard.
fn help_hotkey(i: &egui::InputState, typing: bool) -> Option<crate::help_center::HelpItem> {
    use crate::help_center::HelpItem;
    let ctrl = i.modifiers.command;
    if i.key_pressed(egui::Key::F1) {
        return Some(HelpItem::KeyboardShortcuts);
    }
    if ctrl && i.modifiers.shift && i.key_pressed(egui::Key::P) {
        return Some(HelpItem::CommandPalette);
    }
    if typing {
        return None;
    }
    if ctrl && i.key_pressed(egui::Key::Slash) {
        return Some(HelpItem::KeyboardShortcuts);
    }
    if ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::K) {
        return Some(HelpItem::CommandPalette);
    }
    None
}

/// One command palette entry's action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteAction {
    Section(AppSection),
    EndSession,
    Screenshot,
    Help(crate::help_center::HelpItem),
}

/// Entries whose label contains every word of `query`, any case.
pub fn filter_palette(
    entries: &[(String, PaletteAction)],
    query: &str,
) -> Vec<(String, PaletteAction)> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    entries
        .iter()
        .filter(|(label, _)| {
            let l = label.to_lowercase();
            words.iter().all(|w| l.contains(w.as_str()))
        })
        .cloned()
        .collect()
}

/// Label of the sidebar toggle wherever it appears (menu, top bar).
/// The one label for the navigation switch, in every menu and tooltip.
pub const NAV_TOGGLE_LABEL: &str = "Switch navigation: top bar or sidebar (Ctrl+B)";

/// Suffix on a chat line of ours once the host confirmed it.
const CHAT_DELIVERED: &str = "  [delivered]";
/// Shown once per window when the host answers without a panel.
const CHAT_UNATTENDED: &str =
    "host: no host panel is open there, so nobody can read or answer this chat";

/// Asynchronous control replies from the live host back to the GUI.
#[derive(Debug, Clone)]
pub enum LiveEvent {
    Monitors(tethercraft_proto::MonitorListResp),
    MonitorSelected(u32),
    /// Names of watched apps currently running on the host.
    Health(Vec<String>),
    Clipboard(String),
    FileListed {
        dir: String,
        entries: Vec<tethercraft_proto::DirEntry>,
    },
    FileProgress {
        label: String,
        done: u64,
        total: u64,
    },
    FileDone {
        ok: bool,
        message: String,
    },
    TermOutput(String),
    Chat(String),
    /// The host confirmed one chat line; `attended` says whether a host panel
    /// is open, so a person can read it.
    ChatAck {
        attended: bool,
    },
    Notice(String),
}

/// Where session frames come from. Synthetic keeps headless CI green; Live
/// carries the remote desktop once the handshake succeeds.
pub enum FrameSource {
    Synthetic,
    Live(LiveSource),
}

pub struct LiveSource {
    pub frames: mpsc::Receiver<(u32, u32, Vec<u8>)>,
    pub input: mpsc::Sender<InputEvent>,
    pub chat: mpsc::Sender<String>,
    pub cmd: mpsc::Sender<LiveCmd>,
    pub events: mpsc::Receiver<LiveEvent>,
    pub audio_muted: Arc<AtomicBool>,
    pub cancel_transfer: Arc<AtomicBool>,
    pub is_quic: bool,
    pub rtt_us: Arc<std::sync::atomic::AtomicU32>,
    pub view_only: bool,
    pub greeting: String,
    /// Host keyboard layout tag from `SessionStart`, if the host sent one.
    pub keyboard_layout: Option<String>,
}

pub fn clamp_zoom(z: f32) -> f32 {
    z.clamp(0.25, 4.0)
}

/// Dial the host, run the PAKE + E2E handshake, and hand the encrypted session
/// to two threads: one pumps frames in, one drains local input out.
pub fn connect_live_pinned(
    addr: &str,
    password: &[u8],
    view_only: bool,
    expected_host_key: Option<[u8; 32]>,
    via: Option<&str>,
) -> Result<(LiveSource, [u8; 32], String), tethercraft_core::TetherError> {
    use std::sync::mpsc;
    use tethercraft_net::session::{self, SessionStream};
    use tethercraft_proto::{Envelope, MessageKind};

    let signing = tethercraft_net::device_identity()?;
    let mut sess = match via {
        Some(server) => {
            let expected = expected_host_key.ok_or_else(|| {
                tethercraft_core::TetherError::Invalid(
                    "relay needs a known host key: connect directly first (or use --pin-key)"
                        .to_string(),
                )
            })?;
            SessionStream::new(session::relay_connect(
                server,
                "tethercraft-ctrl",
                &hex::encode(expected),
            )?)?
        }
        None => session::dial_session(addr, expected_host_key, std::time::Duration::from_secs(10))?,
    };
    let auth = session::controller_handshake(
        &mut sess,
        &tethercraft_net::device_name(),
        &signing,
        password,
        expected_host_key,
    )?;
    sess.set_frame_timeouts()?;
    let mut out_sess = sess.clone_session()?;
    let mut chat_sess = sess.clone_session()?;
    let mut cmd_sess = sess.clone_session()?;
    let my_pub = tethercraft_net::public_key_bytes(&signing);

    let (frame_tx, frame_rx) = mpsc::channel::<(u32, u32, Vec<u8>)>();
    let (input_tx, input_rx) = mpsc::channel::<InputEvent>();
    let (chat_tx, chat_rx) = mpsc::channel::<String>();
    let (cmd_tx, cmd_rx) = mpsc::channel::<LiveCmd>();
    let (ev_tx, ev_rx) = mpsc::channel::<LiveEvent>();
    let ev_tx_cmd = ev_tx.clone();
    let audio_muted = Arc::new(AtomicBool::new(false));
    let audio_muted_rx = audio_muted.clone();
    let cancel_transfer = Arc::new(AtomicBool::new(false));
    let cancel_transfer_cmd = cancel_transfer.clone();
    let is_quic = sess.is_quic();
    let rtt_us = Arc::new(std::sync::atomic::AtomicU32::new(
        sess.rtt()
            .map(|d| d.as_micros().min(u32::MAX as u128) as u32)
            .unwrap_or(0),
    ));
    let rtt_us_rx = rtt_us.clone();
    let pending_lists: Arc<std::sync::Mutex<HashMap<u64, String>>> =
        Arc::new(std::sync::Mutex::new(HashMap::new()));
    let pending_lists_rx = pending_lists.clone();
    type PendingGets = Arc<std::sync::Mutex<HashMap<u64, (PathBuf, Vec<u8>)>>>;
    let pending_gets: PendingGets = Arc::new(std::sync::Mutex::new(HashMap::new()));
    let pending_gets_rx = pending_gets.clone();
    let words = auth.host_words.join(" ");

    std::thread::spawn(move || {
        let mut decoder = match session::StreamDecoder::new() {
            Ok(d) => d,
            Err(_) => return,
        };
        #[cfg(windows)]
        let mut speaker: Option<tethercraft_capture::audio::AudioPlaybackStream> = None;
        while let Ok(env) = sess.recv_envelope() {
            if let Some(d) = sess.rtt() {
                rtt_us_rx.store(
                    d.as_micros().min(u32::MAX as u128) as u32,
                    Ordering::Relaxed,
                );
            }
            match env.kind {
                MessageKind::Frame | MessageKind::FrameH264 => {
                    if let Ok(Some((w, h, rgba))) = decoder.decode(env.kind, &env.payload) {
                        if frame_tx.send((w, h, rgba)).is_err() {
                            break;
                        }
                    }
                }
                MessageKind::AudioFrame => {
                    #[cfg(windows)]
                    if !audio_muted_rx.load(Ordering::Relaxed) {
                        if let Ok((rate, ch, pcm)) = session::decode_audio_frame_pcm(&env.payload) {
                            let spk = speaker.get_or_insert_with(
                                tethercraft_capture::audio::AudioPlaybackStream::start,
                            );
                            spk.push(tethercraft_capture::audio::AudioChunk {
                                sample_rate: rate,
                                channels: ch,
                                pcm16_le: pcm,
                            });
                        }
                    }
                    #[cfg(not(windows))]
                    let _ = &audio_muted_rx;
                }
                MessageKind::HealthResp => {
                    if let Ok(report) =
                        session::parse_json::<tethercraft_proto::HealthReport>(&env.payload)
                    {
                        let running = report
                            .apps
                            .iter()
                            .filter(|a| a.running)
                            .map(|a| a.name.clone())
                            .collect::<Vec<_>>();
                        let _ = ev_tx.send(LiveEvent::Health(running));
                    }
                }
                MessageKind::MonitorListResp => {
                    if let Ok(resp) =
                        session::parse_json::<tethercraft_proto::MonitorListResp>(&env.payload)
                    {
                        let _ = ev_tx.send(LiveEvent::Monitors(resp));
                    }
                }
                MessageKind::MonitorAck => {
                    if let Ok(ack) =
                        session::parse_json::<tethercraft_proto::MonitorAck>(&env.payload)
                    {
                        if ack.ok {
                            let _ = ev_tx.send(LiveEvent::MonitorSelected(ack.monitor_id));
                        } else {
                            let _ = ev_tx.send(LiveEvent::Notice(format!(
                                "monitor switch failed: {}",
                                ack.error
                            )));
                        }
                    }
                }
                MessageKind::ClipboardResp => {
                    if let Ok(resp) =
                        session::parse_json::<tethercraft_proto::ClipboardResp>(&env.payload)
                    {
                        if resp.ok {
                            if !resp.text.is_empty() {
                                let _ = ev_tx.send(LiveEvent::Clipboard(resp.text));
                            } else {
                                let _ = ev_tx.send(LiveEvent::Notice(
                                    "remote clipboard updated".to_string(),
                                ));
                            }
                        } else {
                            let _ =
                                ev_tx.send(LiveEvent::Notice(format!("clipboard: {}", resp.error)));
                        }
                    }
                }
                MessageKind::FileListResp => {
                    if let Ok(resp) =
                        session::parse_json::<tethercraft_proto::FileListResp>(&env.payload)
                    {
                        let dir = pending_lists_rx
                            .lock()
                            .ok()
                            .and_then(|mut m| m.remove(&resp.req_id))
                            .unwrap_or_default();
                        let _ = ev_tx.send(LiveEvent::FileListed {
                            dir,
                            entries: resp.entries,
                        });
                    }
                }
                MessageKind::FileBlock => {
                    if let Ok(blk) =
                        session::parse_json::<tethercraft_proto::FileBlock>(&env.payload)
                    {
                        if let Ok(chunk) = hex::decode(&blk.data_hex) {
                            finish_block(&pending_gets_rx, &ev_tx, blk.req_id, &chunk, blk.eof);
                        }
                    }
                }
                MessageKind::FileBlockBin => {
                    if let Ok(blk) = tethercraft_proto::FileBlockBin::decode(&env.payload) {
                        finish_block(&pending_gets_rx, &ev_tx, blk.req_id, &blk.data, blk.eof);
                    }
                }
                MessageKind::FileDone => {
                    if let Ok(ack) =
                        session::parse_json::<tethercraft_proto::FileDoneAck>(&env.payload)
                    {
                        let _ = ev_tx.send(LiveEvent::FileDone {
                            ok: ack.ok,
                            message: if ack.ok {
                                "file operation complete".to_string()
                            } else {
                                format!("file op failed: {}", ack.error)
                            },
                        });
                    }
                }
                MessageKind::ChatMsg => {
                    let text = String::from_utf8_lossy(&env.payload).to_string();
                    if !text.is_empty() {
                        let _ = ev_tx.send(LiveEvent::Chat(text));
                    }
                }
                MessageKind::ChatAck => {
                    let attended = env.payload.first().is_some_and(|b| *b == 1);
                    let _ = ev_tx.send(LiveEvent::ChatAck { attended });
                }
                MessageKind::TermData => {
                    if let Ok(msg) =
                        session::parse_json::<tethercraft_proto::TermDataMsg>(&env.payload)
                    {
                        let raw = String::from_utf8_lossy(&msg.data);
                        let clean = strip_ansi(&raw);
                        if !clean.is_empty() {
                            let _ = ev_tx.send(LiveEvent::TermOutput(clean));
                        }
                    }
                }
                MessageKind::SessionEnd => break,
                _ => {}
            }
        }
    });

    std::thread::spawn(move || {
        let mut seq = 0u64;
        while let Ok(ev) = input_rx.recv() {
            let payload = match session::json_bytes(&ev) {
                Ok(p) => p,
                Err(_) => continue,
            };
            seq = seq.wrapping_add(1);
            let kind = match ev {
                InputEvent::TouchTap { .. } => MessageKind::TouchTap,
                InputEvent::TouchHold { .. } => MessageKind::TouchHold,
                InputEvent::TouchSwipe { .. } => MessageKind::TouchSwipe,
                _ => MessageKind::InputEvent,
            };
            if out_sess
                .send_envelope(&Envelope::new(kind, my_pub, payload))
                .is_err()
            {
                break;
            }
        }
        let _ = seq;
    });

    // Chat runs on its own cloned session so typing never waits on input.
    std::thread::spawn(move || {
        while let Ok(text) = chat_rx.recv() {
            if text.is_empty() || text.len() > 4096 {
                continue;
            }
            let env = Envelope::new(MessageKind::ChatMsg, my_pub, text.into_bytes());
            if chat_sess.send_envelope(&env).is_err() {
                break;
            }
        }
    });

    // Control RPC writer for session toolbar (monitors, clipboard, files).
    std::thread::spawn(move || {
        let mut req_id = 0u64;
        while let Ok(cmd) = cmd_rx.recv() {
            req_id = req_id.wrapping_add(1);
            match cmd {
                LiveCmd::ListMonitors => {
                    if let Ok(p) =
                        session::json_bytes(&tethercraft_proto::MonitorListReq { req_id })
                    {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::MonitorList, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::SelectMonitor(monitor_id) => {
                    if let Ok(p) = session::json_bytes(&tethercraft_proto::MonitorSelectReq {
                        req_id,
                        monitor_id,
                    }) {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::MonitorSelect, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::ClipboardGet => {
                    if let Ok(p) =
                        session::json_bytes(&tethercraft_proto::ClipboardGetReq { req_id })
                    {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::ClipboardGet, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::ClipboardSet(text) => {
                    if let Ok(p) =
                        session::json_bytes(&tethercraft_proto::ClipboardSetReq { req_id, text })
                    {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::ClipboardText, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::ClipboardSendImage(png) => {
                    if cmd_sess
                        .send_envelope(&Envelope::new(MessageKind::ClipboardImage, my_pub, png))
                        .is_err()
                    {
                        break;
                    }
                }
                LiveCmd::SetQuality { fps, bitrate_kbps } => {
                    if let Ok(p) =
                        session::json_bytes(&tethercraft_proto::QualitySetReq { fps, bitrate_kbps })
                    {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::QualitySet, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::Health { watch } => {
                    let req = tethercraft_proto::HealthReq {
                        req_id,
                        watch: watch.clone(),
                    };
                    if let Ok(p) = session::json_bytes(&req) {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::HealthReq, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::TermOpen { cols, rows } => {
                    if let Ok(p) =
                        session::json_bytes(&tethercraft_proto::TermOpenReq { cols, rows })
                    {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::TermOpen, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::TermSend(data) => {
                    if let Ok(p) = session::json_bytes(&tethercraft_proto::TermDataMsg { data }) {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::TermData, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::TermClose => {
                    if cmd_sess
                        .send_envelope(&Envelope::new(MessageKind::TermClose, my_pub, Vec::new()))
                        .is_err()
                    {
                        break;
                    }
                }
                LiveCmd::FileList(dir) => {
                    if let Ok(mut map) = pending_lists.lock() {
                        map.insert(req_id, dir.clone());
                    }
                    let path = if dir.is_empty() { ".".to_string() } else { dir };
                    if let Ok(p) = session::json_bytes(&tethercraft_proto::FileReq {
                        req_id,
                        path,
                        offset: 0,
                    }) {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::FileList, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::FileDownload { remote, local_dest } => {
                    if let Ok(mut map) = pending_gets.lock() {
                        map.insert(req_id, (local_dest, Vec::new()));
                    }
                    if let Ok(p) = session::json_bytes(&tethercraft_proto::FileReq {
                        req_id,
                        path: remote,
                        offset: 0,
                    }) {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::FileGet, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::FileDownloadResume { remote, local_dest } => {
                    // Keep the bytes already on disk, ask only for the suffix.
                    let have = std::fs::read(&local_dest).unwrap_or_default();
                    let offset = have.len() as u64;
                    if let Ok(mut map) = pending_gets.lock() {
                        map.insert(req_id, (local_dest, have));
                    }
                    if let Ok(p) = session::json_bytes(&tethercraft_proto::FileReq {
                        req_id,
                        path: remote,
                        offset,
                    }) {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::FileGet, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::CancelTransfer => {
                    cancel_transfer_cmd.store(false, Ordering::Relaxed);
                    if let Ok(mut map) = pending_gets.lock() {
                        map.clear();
                    }
                }
                LiveCmd::FileUpload { .. } | LiveCmd::FileUploadResume { .. } => {
                    use std::io::{Read as _, Seek as _, SeekFrom};
                    let (local_src, remote, start_offset) = match cmd {
                        LiveCmd::FileUpload { local_src, remote } => (local_src, remote, 0u64),
                        LiveCmd::FileUploadResume {
                            local_src,
                            remote,
                            offset,
                        } => (local_src, remote, offset),
                        _ => unreachable!(),
                    };
                    cancel_transfer_cmd.store(false, Ordering::Relaxed);
                    match std::fs::File::open(&local_src)
                        .and_then(|f| f.metadata().map(|m| (f, m.len())))
                    {
                        Ok((mut file, total)) if total <= tethercraft_proto::MAX_TRANSFER_BYTES => {
                            let resume_off = start_offset.min(total);
                            if resume_off > 0 {
                                if let Err(e) = file.seek(SeekFrom::Start(resume_off)) {
                                    let _ = ev_tx_cmd.send(LiveEvent::FileDone {
                                        ok: false,
                                        message: format!("seek local file: {e}"),
                                    });
                                    continue;
                                }
                            }
                            let label = if resume_off > 0 {
                                format!("Resume upload {remote}")
                            } else {
                                format!("Upload {remote}")
                            };
                            let start = tethercraft_proto::FilePutReq {
                                req_id,
                                path: remote,
                                total,
                                offset: resume_off,
                            };
                            if let Ok(p) = session::json_bytes(&start) {
                                if cmd_sess
                                    .send_envelope(&Envelope::new(MessageKind::FilePut, my_pub, p))
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            let mut offset = resume_off;
                            let mut chunk_buf = vec![0u8; tethercraft_proto::FILE_BLOCK_BYTES];
                            let mut failed = false;
                            let mut cancelled = false;
                            if total == 0 || offset >= total {
                                let blk = tethercraft_proto::FileBlock {
                                    req_id,
                                    offset,
                                    data_hex: String::new(),
                                    eof: true,
                                };
                                if let Ok(p) = session::json_bytes(&blk) {
                                    let _ = cmd_sess.send_envelope(&Envelope::new(
                                        MessageKind::FileChunk,
                                        my_pub,
                                        p,
                                    ));
                                }
                            } else {
                                while offset < total {
                                    if cancel_transfer_cmd.swap(false, Ordering::Relaxed) {
                                        cancelled = true;
                                        break;
                                    }
                                    match file.read(&mut chunk_buf) {
                                        Ok(0) => break,
                                        Ok(n) => {
                                            let next_off = offset + n as u64;
                                            let blk = tethercraft_proto::FileBlock {
                                                req_id,
                                                offset,
                                                data_hex: hex::encode(&chunk_buf[..n]),
                                                eof: next_off >= total,
                                            };
                                            if let Ok(p) = session::json_bytes(&blk) {
                                                if cmd_sess
                                                    .send_envelope(&Envelope::new(
                                                        MessageKind::FileChunk,
                                                        my_pub,
                                                        p,
                                                    ))
                                                    .is_err()
                                                {
                                                    failed = true;
                                                    break;
                                                }
                                            }
                                            offset = next_off;
                                            let _ = ev_tx_cmd.send(LiveEvent::FileProgress {
                                                label: label.clone(),
                                                done: offset,
                                                total,
                                            });
                                        }
                                        Err(e) => {
                                            let _ = ev_tx_cmd.send(LiveEvent::FileDone {
                                                ok: false,
                                                message: format!("read local file: {e}"),
                                            });
                                            failed = true;
                                            break;
                                        }
                                    }
                                }
                            }
                            if cancelled {
                                let _ = ev_tx_cmd.send(LiveEvent::FileDone {
                                    ok: false,
                                    message: "upload cancelled".to_string(),
                                });
                            }
                            if failed {
                                break;
                            }
                        }
                        Ok(_) => {
                            let _ = ev_tx_cmd.send(LiveEvent::FileDone {
                                ok: false,
                                message: "file exceeds 256 MiB single-transfer cap".to_string(),
                            });
                        }
                        Err(e) => {
                            let _ = ev_tx_cmd.send(LiveEvent::FileDone {
                                ok: false,
                                message: format!("read local file: {e}"),
                            });
                        }
                    }
                }
                LiveCmd::FileMkdir(path) => {
                    if let Ok(p) = session::json_bytes(&tethercraft_proto::FileReq {
                        req_id,
                        path,
                        offset: 0,
                    }) {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::FileMkdir, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                LiveCmd::FileDelete(path) => {
                    if let Ok(p) = session::json_bytes(&tethercraft_proto::FileReq {
                        req_id,
                        path,
                        offset: 0,
                    }) {
                        if cmd_sess
                            .send_envelope(&Envelope::new(MessageKind::FileRm, my_pub, p))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        }
    });

    // Populate the monitor dropdown immediately once connected.
    let _ = cmd_tx.send(LiveCmd::ListMonitors);

    let live = LiveSource {
        frames: frame_rx,
        input: input_tx,
        chat: chat_tx,
        cmd: cmd_tx,
        events: ev_rx,
        audio_muted,
        cancel_transfer,
        is_quic,
        rtt_us,
        view_only,
        greeting: format!(
            "connected to {} ({}, E2E, words: {words})",
            auth.host_id,
            if is_quic { "QUIC" } else { "TCP" }
        ),
        keyboard_layout: auth.keyboard_layout.clone(),
    };
    let key = auth.host_key;
    Ok((live, key, words))
}

impl ControllerUi {
    pub fn new(
        peers: Vec<PeerCard>,
        outgoing_only: bool,
        needs_answer: bool,
        marker_path: Option<PathBuf>,
    ) -> Self {
        // Tests and goldens never read the machine's ui.json: a saved skin or
        // navigation choice would change what they see.
        #[cfg(test)]
        let settings = UiSettings {
            // English, not the machine's language: goldens must not change
            // with the Windows display language.
            locale: "en".to_string(),
            ..UiSettings::default()
        };
        #[cfg(not(test))]
        let settings = UiSettings::load();
        let llm_endpoint = settings.llm_endpoint.clone();
        let llm_model = settings.llm_model.clone();
        let llm_instructions = settings.llm_instructions.clone();
        Self {
            board: BoardState::new(peers),
            tailnet: TailnetState::default(),
            selected: None,
            section: AppSection::Board,
            zoom: 1.0,
            session_active: false,
            recording: false,
            outgoing_only,
            onboarding_open: needs_answer,
            onboarding_opened_at: needs_answer.then(Instant::now),
            marker_path,
            frame_no: 0,
            texture: None,
            decode_errors: 0,
            audit: Vec::new(),
            source: FrameSource::Synthetic,
            last_frame: None,
            last_rect: None,
            last_remote: None,
            last_sent_pos: None,
            live_dead: false,
            pinned_keys: HashMap::new(),
            dial_prompt: None,
            tofu_notice: None,
            on_tofu: None,
            settings,
            // Closed until there is something to read: with no session it only
            // took a quarter of the window. It opens when the host writes.
            show_chat: false,
            show_audit: true,
            logs_filter: String::new(),
            logs_notice: None,
            tools_filter: String::new(),
            tools_cli: Vec::new(),
            tools_mcp: None,
            tools_mcp_rx: None,
            show_palette: false,
            palette_query: String::new(),
            help_center: crate::help_center::HelpCenter::default(),
            shortcuts_query: String::new(),
            show_shortcuts: false,
            show_licenses: false,
            show_about: false,
            welcome_open: false,
            tailscale_installed: false,
            shot_no: 0,
            chat_log: Vec::new(),
            chat_input: String::new(),
            llm_endpoint,
            llm_model,
            llm_instructions,
            llm_result: None,
            llm_answer: None,
            llm_models: Vec::new(),
            llm_models_rx: None,
            remote_monitors: Vec::new(),
            active_monitor: 0,
            session_status: None,
            peer_modal: None,
            on_book: None,
            show_file_transfer: false,
            file_mgr: FileManagerUi::new(),
            pointer_mode: crate::osk::PointerMode::Mouse,
            gamepad: crate::gamepad_poll::GamepadPoller::new(),
            annotate: crate::annotate::AnnotateState::default(),
            pointer_state: crate::osk::PointerState::default(),
            show_osk: false,
            osk: crate::osk::OnScreenKeyboard::default(),
            quality_preset: QualityPreset::Balanced,
            auto_clip: false,
            last_clip_hash: 0,
            last_clip_poll: Instant::now(),
            show_terminal: false,
            term_buf: String::new(),
            term_input: String::new(),
            active_session_label: "Session".to_string(),
            parked_sessions: Vec::new(),
            lan_peers: Vec::new(),
            lan_scan_rx: None,
            lan_scan_empty: false,
            wol_mac: String::new(),
            dash_active_tex_at: None,
            health: Vec::new(),
            health_at: None,
            health_watch: vec![
                "agy".to_string(),
                "opencode".to_string(),
                "antigravity".to_string(),
                "cursor".to_string(),
                "ollama".to_string(),
            ],
            fullscreen: false,
            hud_open: true,
            hud_activity: Instant::now(),
        }
    }

    pub fn select(&mut self, id: &str) {
        self.selected = Some(id.to_string());
    }

    /// Open the in-window dial + password dialog for a peer that has an address.
    /// Respects the R1 onboarding gate and refuses peers without an address.
    pub fn request_connect(&mut self, peer_id: &str) {
        if self.onboarding_open {
            return;
        }
        self.select(peer_id);
        let card = self.board.cards.iter().find(|c| c.id == peer_id).cloned();
        match card {
            Some(c) => match c.addr.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
                Some(addr) => {
                    let expected_key = self.pinned_keys.get(&c.id).copied();
                    self.dial_prompt = Some(DialPrompt {
                        peer_id: c.id.clone(),
                        display_name: c.display_name(),
                        addr: addr.to_string(),
                        expected_key,
                        password: String::new(),
                        view_only: false,
                        use_quic: addr.starts_with("quic://"),
                        via: String::new(),
                        in_flight: None,
                        error: None,
                    });
                }
                None => {
                    self.push_audit(&format!(
                        "cannot dial {}: no address yet (run tethercraft book add {} --addr host:port)",
                        c.id, c.id
                    ));
                }
            },
            None => {
                self.push_audit(&format!("cannot dial unknown peer {peer_id}"));
            }
        }
    }

    /// Start a background tailnet scan (Tailscale CLI plus port probes).
    pub fn start_tailnet_scan(&mut self, ctx: &egui::Context) {
        if self.tailnet.scanning {
            return;
        }
        let port = self.tailnet.port;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = crate::tailnet::scan(port, std::time::Duration::from_millis(400))
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        self.tailnet.rx = Some(rx);
        self.tailnet.scanning = true;
        self.tailnet.error = None;
        ctx.request_repaint();
    }

    fn poll_tailnet(&mut self, ctx: &egui::Context) {
        let outcome = match self.tailnet.rx.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(res) => Some(res),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint();
                    None
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("tailnet scan thread died".to_string()))
                }
            },
            None => None,
        };
        if let Some(res) = outcome {
            self.tailnet.rx = None;
            self.tailnet.scanning = false;
            self.tailnet.scanned_once = true;
            match res {
                Ok(peers) => self.tailnet.peers = peers,
                Err(e) => self.tailnet.error = Some(e),
            }
        }
    }

    /// One click from the Tailnet page: add the machine as a stranger (no key,
    /// so first contact is TOFU) and open the normal dial prompt. The host
    /// still decides whether to accept; nothing connects silently.
    pub fn connect_tailnet(&mut self, host: &str, ip: &str, port: u16) {
        if self.onboarding_open || ip.trim().is_empty() {
            return;
        }
        let id = sanitize_peer_id(host, ip);
        let addr = format!("{}:{}", ip.trim(), port);
        let known = self.board.cards.iter().any(|c| c.id == id);
        if !known {
            if let Some(cb) = &self.on_book {
                let alias = if host.trim().is_empty() {
                    ip.to_string()
                } else {
                    host.to_string()
                };
                if let Err(e) = cb(BookAction::Upsert {
                    id: id.clone(),
                    alias: Some(alias),
                    addr: Some(addr.clone()),
                    key_hex: String::new(),
                }) {
                    self.push_audit(&format!("tailnet add {id} failed: {e}"));
                    return;
                }
            }
            self.board.cards.push(PeerCard {
                id: id.clone(),
                alias: host.to_string(),
                addr: Some(addr.clone()),
                has_key: false,
                tier: "stranger".to_string(),
                tags: String::new(),
                favorite: false,
            });
            self.push_audit(&format!(
                "tailnet added {id} at {addr} (stranger, TOFU on connect)"
            ));
        }
        self.request_connect(&id);
    }

    fn render_tailnet(&mut self, ui: &mut egui::Ui) {
        ui.heading("Tailnet");
        ui.label(
            "Machines in your Tailscale network. 'open' means something answers on the \
             TetherCraft port; only a session proves identity.",
        );
        let mut connect: Option<(String, String, u16)> = None;
        let mut refresh = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.tailnet.scanning, egui::Button::new("Rescan"))
                .clicked()
            {
                refresh = true;
            }
            ui.label(format!("port {}", self.tailnet.port));
            ui.text_edit_singleline(&mut self.tailnet.filter);
            if self.tailnet.scanning {
                ui.spinner();
                ui.label("scanning...");
            }
        });
        if let Some(e) = &self.tailnet.error {
            ui.colored_label(self.settings.skin().danger, e);
        }
        if self.tailnet.peers.is_empty() && !self.tailnet.scanning {
            ui.label(if self.tailnet.scanned_once {
                "no peers found"
            } else {
                "rescan to list this tailnet"
            });
        }
        let filter = self.tailnet.filter.to_lowercase();
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("tailnet_grid")
                .striped(true)
                .num_columns(5)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    ui.strong("host");
                    ui.strong("ip");
                    ui.strong("state");
                    ui.strong("tethercraft");
                    ui.strong("");
                    ui.end_row();
                    for p in &self.tailnet.peers {
                        let hay = format!("{} {} {}", p.host, p.ip, p.os).to_lowercase();
                        if !filter.is_empty() && !hay.contains(&filter) {
                            continue;
                        }
                        ui.label(&p.host);
                        ui.label(&p.ip);
                        ui.label(if p.online { "online" } else { "offline" });
                        let color = match p.tethercraft.as_str() {
                            "open" => self.settings.skin().ok,
                            "closed" | "timeout" => self.settings.skin().warn,
                            _ => self.settings.skin().muted,
                        };
                        ui.colored_label(color, &p.tethercraft);
                        if ui
                            .add_enabled(p.online, egui::Button::new("Connect").small())
                            .clicked()
                        {
                            connect = Some((p.host.clone(), p.ip.clone(), self.tailnet.port));
                        }
                        ui.end_row();
                    }
                });
        });
        if refresh {
            let ctx = ui.ctx().clone();
            self.start_tailnet_scan(&ctx);
        }
        if let Some((host, ip, port)) = connect {
            self.connect_tailnet(&host, &ip, port);
        }
    }

    /// Poll a background handshake spawned by the in-window dial modal.
    fn poll_dial_result(&mut self, ctx: &egui::Context) {
        let outcome = match self.dial_prompt.as_mut().and_then(|p| p.in_flight.as_ref()) {
            Some(rx) => match rx.try_recv() {
                Ok(res) => Some(res),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint();
                    None
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("dial thread exited unexpectedly".to_string()))
                }
            },
            None => None,
        };
        if let Some(res) = outcome {
            match res {
                Ok((live, key, words)) => {
                    if let Some(prompt) = self.dial_prompt.take() {
                        if prompt.expected_key.is_none() {
                            if let Some(cb) = &self.on_tofu {
                                cb(&prompt.peer_id, &key);
                            }
                            self.pinned_keys.insert(prompt.peer_id.clone(), key);
                            if let Some(card) =
                                self.board.cards.iter_mut().find(|c| c.id == prompt.peer_id)
                            {
                                card.has_key = true;
                            }
                            self.tofu_notice = Some(TofuNotice {
                                peer_id: prompt.peer_id.clone(),
                                words: words.clone(),
                                key_hex: hex::encode(key),
                            });
                            self.push_audit(&format!(
                                "TOFU recorded new host key for {} (verify words: {})",
                                prompt.peer_id, words
                            ));
                        }
                        self.open_live_tab(prompt.display_name.clone(), live);
                    }
                }
                Err(msg) => {
                    if let Some(prompt) = self.dial_prompt.as_mut() {
                        prompt.in_flight = None;
                        prompt.error = Some(msg.clone());
                    }
                    self.push_audit(&format!("dial failed: {msg}"));
                }
            }
        }
    }

    fn render_dial_modal(&mut self, ctx: &egui::Context) {
        let mut close_modal = false;
        let mut launch: Option<DialLaunch> = None;

        if let Some(prompt) = self.dial_prompt.as_mut() {
            let busy = prompt.in_flight.is_some();
            egui::Window::new(format!("Connect to {}", prompt.display_name))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label(format!("Address: {}", prompt.addr));
                    if prompt.expected_key.is_some() {
                        ui.colored_label(
                            self.settings.skin().ok,
                            "Host key pinned (mismatch will be refused).",
                        );
                    } else {
                        ui.colored_label(
                            egui::Color32::from_rgb(180, 120, 0),
                            "First contact (TOFU): compare the 8 words out of band after connect.",
                        );
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Password:");
                        let resp = ui.add_enabled(
                            !busy,
                            egui::TextEdit::singleline(&mut prompt.password).password(true),
                        );
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            let via = (!prompt.via.trim().is_empty())
                                .then(|| prompt.via.trim().to_string());
                            let raw_addr =
                                prompt.addr.strip_prefix("quic://").unwrap_or(&prompt.addr);
                            let dial_addr = if prompt.use_quic && via.is_none() {
                                format!("quic://{raw_addr}")
                            } else {
                                raw_addr.to_string()
                            };
                            launch = Some(DialLaunch {
                                addr: dial_addr,
                                password: std::mem::take(&mut prompt.password),
                                view_only: prompt.view_only,
                                expected: prompt.expected_key,
                                via,
                            });
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Relay (--via, optional):");
                        ui.add_enabled(!busy, egui::TextEdit::singleline(&mut prompt.via));
                    });
                    ui.horizontal(|ui| {
                        ui.add_enabled(
                            !busy,
                            egui::Checkbox::new(&mut prompt.view_only, "View-only"),
                        );
                        ui.add_enabled(
                            !busy && prompt.via.trim().is_empty(),
                            egui::Checkbox::new(&mut prompt.use_quic, "QUIC/UDP (low latency)"),
                        );
                    });
                    if let Some(err) = &prompt.error {
                        ui.colored_label(self.settings.skin().danger, err);
                    }
                    if busy {
                        ui.label("Connecting (SPAKE2 + E2E)...");
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!busy, egui::Button::new("Connect"))
                            .clicked()
                        {
                            let via = (!prompt.via.trim().is_empty())
                                .then(|| prompt.via.trim().to_string());
                            let raw_addr =
                                prompt.addr.strip_prefix("quic://").unwrap_or(&prompt.addr);
                            let dial_addr = if prompt.use_quic && via.is_none() {
                                format!("quic://{raw_addr}")
                            } else {
                                raw_addr.to_string()
                            };
                            launch = Some(DialLaunch {
                                addr: dial_addr,
                                password: std::mem::take(&mut prompt.password),
                                view_only: prompt.view_only,
                                expected: prompt.expected_key,
                                via,
                            });
                        }
                        if ui.button("Cancel").clicked() {
                            close_modal = true;
                        }
                    });
                });

            if let Some(req) = launch {
                if req.password.is_empty() {
                    prompt.error = Some("password required".to_string());
                } else {
                    prompt.error = None;
                    let (tx, rx) = mpsc::channel();
                    prompt.in_flight = Some(rx);
                    std::thread::spawn(move || {
                        let res = connect_live_pinned(
                            &req.addr,
                            req.password.as_bytes(),
                            req.view_only,
                            req.expected,
                            req.via.as_deref(),
                        )
                        .map_err(|e| e.to_string());
                        let _ = tx.send(res);
                    });
                    ctx.request_repaint();
                }
            }
        }
        if close_modal {
            self.dial_prompt = None;
        }
    }

    /// Drain control replies (monitor list, monitor ack, clipboard pull) from the live session.
    fn poll_live_events(&mut self, ctx: &egui::Context) {
        let mut drained = Vec::new();
        if let FrameSource::Live(live) = &mut self.source {
            while let Ok(ev) = live.events.try_recv() {
                drained.push(ev);
            }
        }
        for ev in drained {
            match ev {
                LiveEvent::Monitors(resp) => {
                    self.active_monitor = resp.active_id;
                    self.remote_monitors = resp.monitors;
                }
                LiveEvent::Health(names) => {
                    self.health = names;
                }
                LiveEvent::MonitorSelected(id) => {
                    self.active_monitor = id;
                    self.session_status = Some(format!("switched to monitor {id}"));
                    self.push_audit(&format!("monitor switched to {id}"));
                }
                LiveEvent::Clipboard(text) => {
                    self.last_clip_hash = hash_text(&text);
                    ctx.copy_text(text.clone());
                    let _ = tethercraft_host::clipboard::set_text(&text);
                    self.session_status =
                        Some(format!("pulled remote clipboard ({} bytes)", text.len()));
                    self.push_audit("clipboard pulled from host");
                }
                LiveEvent::FileListed { dir, entries } => {
                    self.file_mgr.set_remote_listing(dir, entries);
                }
                LiveEvent::FileProgress { label, done, total } => {
                    self.file_mgr.transfer_progress = Some((label, done, total));
                }
                LiveEvent::FileDone { ok, message } => {
                    self.file_mgr.transfer_progress = None;
                    self.file_mgr.status = Some(message.clone());
                    self.session_status = Some(message.clone());
                    self.push_audit(&message);
                    if ok {
                        self.file_mgr.refresh_local();
                        if let FrameSource::Live(live) = &self.source {
                            let _ = live
                                .cmd
                                .send(LiveCmd::FileList(self.file_mgr.remote_dir.clone()));
                        }
                    }
                    if let Some(next) = self.file_mgr.pop_next_transfer() {
                        if let FrameSource::Live(live) = &self.source {
                            let cmd = match next {
                                FileUiAction::Download { remote, local_dest } => {
                                    LiveCmd::FileDownload { remote, local_dest }
                                }
                                FileUiAction::ResumeDownload { remote, local_dest } => {
                                    LiveCmd::FileDownloadResume { remote, local_dest }
                                }
                                FileUiAction::Upload { local_src, remote } => {
                                    LiveCmd::FileUpload { local_src, remote }
                                }
                                FileUiAction::ResumeUpload {
                                    local_src,
                                    remote,
                                    offset,
                                } => LiveCmd::FileUploadResume {
                                    local_src,
                                    remote,
                                    offset,
                                },
                                FileUiAction::CancelTransfer => LiveCmd::CancelTransfer,
                                FileUiAction::ListRemote(d) => LiveCmd::FileList(d),
                                FileUiAction::Mkdir(p) => LiveCmd::FileMkdir(p),
                                FileUiAction::Delete(p) => LiveCmd::FileDelete(p),
                            };
                            let _ = live.cmd.send(cmd);
                        }
                    }
                }
                LiveEvent::TermOutput(chunk) => {
                    self.term_buf.push_str(&chunk);
                    const MAX_TERM_BYTES: usize = 64 * 1024;
                    if self.term_buf.len() > MAX_TERM_BYTES {
                        let cut = self.term_buf.len() - MAX_TERM_BYTES;
                        let trim_at = self.term_buf.ceil_char_boundary(cut);
                        self.term_buf.drain(..trim_at);
                    }
                }
                LiveEvent::Chat(text) => {
                    self.on_chat_received(&text);
                }
                LiveEvent::ChatAck { attended } => {
                    self.on_chat_ack(attended);
                }
                LiveEvent::Notice(msg) => {
                    self.session_status = Some(msg.clone());
                    self.push_audit(&msg);
                }
            }
        }
        // Auto-clipboard sync: poll local clipboard every 600 ms when enabled.
        if self.auto_clip && self.last_clip_poll.elapsed() >= Duration::from_millis(600) {
            self.last_clip_poll = Instant::now();
            if let Ok(text) = tethercraft_host::clipboard::get_text() {
                if !text.is_empty() {
                    let h = hash_text(&text);
                    if h != self.last_clip_hash {
                        self.last_clip_hash = h;
                        if let FrameSource::Live(live) = &self.source {
                            let _ = live.cmd.send(LiveCmd::ClipboardSet(text));
                        }
                    }
                }
            }
        }
    }

    /// Toolbar above the live remote canvas: monitor switcher, audio mute,
    /// clipboard pull/push, screenshot, and zoom presets.
    /// Floating session HUD: a draggable, collapsible toolbar over the remote
    /// image, RustDesk-style. Collapsed it shrinks to a pill so the stream is
    /// never permanently covered.
    fn render_hud(&mut self, ctx: &egui::Context) {
        // RustDesk-style behaviour: collapse after a few idle seconds, come
        // back when the pointer reaches the top edge or clicks.
        let now = Instant::now();
        let (moved, clicked, pos) = ctx.input(|i| {
            (
                i.pointer.delta().length() > 0.5,
                i.pointer.any_click(),
                i.pointer.interact_pos(),
            )
        });
        if moved || clicked {
            self.hud_activity = now;
        }
        let popup_open = egui::Popup::is_any_open(ctx);
        if self.hud_open
            && self.settings.hud_auto_hide
            && !popup_open
            && now.duration_since(self.hud_activity) > std::time::Duration::from_secs(3)
        {
            self.hud_open = false;
        }
        if !self.hud_open {
            if let Some(p) = pos {
                if p.y < 44.0 && moved {
                    self.hud_open = true;
                    self.hud_activity = now;
                }
            }
        }
        if !self.hud_open {
            egui::Window::new("hud_pill")
                .title_bar(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, [0.0, 6.0])
                .show(ctx, |ui| {
                    if ui
                        .small_button("HUD")
                        .on_hover_text("Show the session toolbar")
                        .clicked()
                    {
                        self.hud_open = true;
                    }
                });
            return;
        }
        egui::Window::new("session_hud")
            .title_bar(false)
            .resizable(false)
            .movable(true)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 6.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    self.render_session_toolbar(ui, ctx);
                    ui.separator();
                    if ui
                        .small_button("-")
                        .on_hover_text("Collapse the HUD")
                        .clicked()
                    {
                        self.hud_open = false;
                    }
                    let full_label = if self.fullscreen { "Exit full" } else { "Full" };
                    if ui
                        .small_button(full_label)
                        .on_hover_text("Distraction-free remote view (F11, Esc to leave)")
                        .clicked()
                    {
                        self.fullscreen = !self.fullscreen;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
                    }
                });
            });
    }

    fn render_session_toolbar(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        let mut send_cmd: Option<LiveCmd> = None;
        let mut do_shot = false;
        let mut do_fit = false;

        ui.horizontal_wrapped(|ui| {
            // Live transport & RTT badge.
            if let FrameSource::Live(live) = &self.source {
                if live.is_quic {
                    let us = live.rtt_us.load(Ordering::Relaxed);
                    let rtt_text = if us == 0 {
                        "QUIC".to_string()
                    } else if us < 1000 {
                        "QUIC <1 ms".to_string()
                    } else {
                        format!("QUIC {:.1} ms", us as f64 / 1000.0)
                    };
                    ui.colored_label(self.settings.skin().ok, rtt_text);
                } else {
                    ui.label("TCP");
                }
                ui.separator();
            }
            // Monitor switcher dropdown.
            let current_label = self
                .remote_monitors
                .iter()
                .find(|m| m.id == self.active_monitor)
                .map(|m| format!("[{}] {} ({}x{})", m.id, m.name, m.width, m.height))
                .unwrap_or_else(|| format!("Monitor {}", self.active_monitor));
            egui::ComboBox::from_id_salt("session_monitor")
                .selected_text(current_label)
                .show_ui(ui, |ui| {
                    for m in &self.remote_monitors {
                        let label = format!(
                            "[{}] {} ({}x{}){}",
                            m.id,
                            m.name,
                            m.width,
                            m.height,
                            if m.primary { " *" } else { "" }
                        );
                        if ui
                            .selectable_label(m.id == self.active_monitor, label)
                            .clicked()
                        {
                            send_cmd = Some(LiveCmd::SelectMonitor(m.id));
                        }
                    }
                });
            if ui.small_button("Refresh").clicked() {
                send_cmd = Some(LiveCmd::ListMonitors);
            }
            ui.separator();

            // Audio mute toggle.
            if let FrameSource::Live(live) = &self.source {
                let muted = live.audio_muted.load(Ordering::Relaxed);
                let label = if muted { "Audio: Muted" } else { "Audio: On" };
                if ui.small_button(label).clicked() {
                    live.audio_muted.store(!muted, Ordering::Relaxed);
                    self.session_status = Some(if !muted {
                        "remote audio muted".to_string()
                    } else {
                        "remote audio unmuted".to_string()
                    });
                }
            }
            ui.separator();

            // Bidirectional clipboard buttons + Auto Clip sync.
            if ui.small_button(tl!(self.loc(), "Get Clip")).clicked() {
                send_cmd = Some(LiveCmd::ClipboardGet);
            }
            if ui.small_button(tl!(self.loc(), "Send Clip")).clicked() {
                match tethercraft_host::clipboard::get_text() {
                    Ok(text) if !text.is_empty() => {
                        self.last_clip_hash = hash_text(&text);
                        send_cmd = Some(LiveCmd::ClipboardSet(text));
                    }
                    Ok(_) => {
                        self.session_status = Some("local clipboard is empty".to_string());
                    }
                    Err(e) => {
                        self.session_status = Some(format!("local clipboard read: {e}"));
                    }
                }
            }
            if ui
                .small_button(tl!(self.loc(), "Send Img"))
                .on_hover_text("Push local clipboard PNG image to host")
                .clicked()
            {
                match tethercraft_host::clipboard::get_image_png() {
                    Ok(png) => {
                        let kb = png.len().div_ceil(1024);
                        send_cmd = Some(LiveCmd::ClipboardSendImage(png));
                        self.session_status = Some(format!("sent clipboard image ({kb} KB PNG)"));
                    }
                    Err(e) => {
                        self.session_status = Some(format!("clipboard image: {e}"));
                    }
                }
            }
            if ui
                .selectable_label(self.auto_clip, tl!(self.loc(), "Auto Clip"))
                .on_hover_text("Automatically sync local clipboard changes to host")
                .clicked()
            {
                self.auto_clip = !self.auto_clip;
                if self.auto_clip {
                    if let Ok(text) = tethercraft_host::clipboard::get_text() {
                        self.last_clip_hash = hash_text(&text);
                    }
                }
            }
            ui.separator();

            // Live video quality preset selector.
            ui.label("Quality:");
            for preset in QualityPreset::ALL {
                if ui
                    .selectable_label(self.quality_preset == preset, preset.label())
                    .clicked()
                {
                    self.quality_preset = preset;
                    let (fps, bitrate_kbps) = preset.params();
                    send_cmd = Some(LiveCmd::SetQuality { fps, bitrate_kbps });
                    self.session_status = Some(format!(
                        "quality: {} ({fps} fps, {} Mbps)",
                        preset.label(),
                        bitrate_kbps / 1000
                    ));
                }
            }
            ui.separator();

            // Pointer mode switcher (Mouse / Touch / Trackpad) for desktop & tablet/iPad.
            ui.label("Input:");
            for mode in crate::osk::PointerMode::ALL {
                let btn = ui
                    .selectable_label(self.pointer_mode == mode, mode.label())
                    .on_hover_text(mode.hint());
                if btn.clicked() {
                    self.pointer_mode = mode;
                    self.session_status = Some(format!("input mode: {}", mode.hint()));
                }
            }
            if ui
                .selectable_label(self.show_osk, "Keyboard")
                .on_hover_text("Toggle On-Screen Keyboard for tablets")
                .clicked()
            {
                self.show_osk = !self.show_osk;
            }
            ui.label("Draw:");
            for am in crate::annotate::AnnotateMode::ALL {
                if ui
                    .selectable_label(self.annotate.mode == am, am.label())
                    .on_hover_text("View-only laser pointer or whiteboard pen overlay")
                    .clicked()
                {
                    self.annotate.mode = am;
                }
            }
            if (!self.annotate.strokes.is_empty() || !self.annotate.laser.is_empty())
                && ui.small_button("Clear").clicked()
            {
                self.annotate.clear();
            }
            let pads = self.gamepad.connected_count();
            if pads > 0 {
                ui.label(
                    egui::RichText::new(format!("Pad:{pads}"))
                        .small()
                        .strong()
                        .color(self.settings.skin().ok),
                )
                .on_hover_text("Local XInput gamepad(s) forwarding to host");
            }
            ui.separator();

            // Screenshot, Files, Terminal & zoom controls.
            if ui.small_button("Files").clicked() {
                self.show_file_transfer = !self.show_file_transfer;
                if self.show_file_transfer {
                    self.file_mgr.refresh_local();
                    send_cmd = Some(LiveCmd::FileList(self.file_mgr.remote_dir.clone()));
                }
            }
            if ui
                .selectable_label(self.show_terminal, "Terminal")
                .on_hover_text(
                    "Toggle interactive remote ConPTY shell (requires Permission::Terminal)",
                )
                .clicked()
            {
                self.show_terminal = !self.show_terminal;
                if self.show_terminal {
                    send_cmd = Some(LiveCmd::TermOpen {
                        cols: 100,
                        rows: 28,
                    });
                } else {
                    send_cmd = Some(LiveCmd::TermClose);
                }
            }
            if ui.small_button("Screenshot").clicked() {
                do_shot = true;
            }
            if ui.small_button("-").clicked() {
                self.zoom = clamp_zoom(self.zoom - 0.15);
            }
            if ui.small_button("100%").clicked() {
                self.zoom = 1.0;
            }
            if ui.small_button("+").clicked() {
                self.zoom = clamp_zoom(self.zoom + 0.15);
            }
            if ui.small_button("Fit").clicked() {
                do_fit = true;
            }
            if let Some(status) = &self.session_status {
                ui.separator();
                ui.small(status);
            }
        });

        if let Some(cmd) = send_cmd {
            if let FrameSource::Live(live) = &self.source {
                let _ = live.cmd.send(cmd);
            }
        }
        if do_shot {
            self.screenshot_to_file();
        }
        if do_fit {
            if let Some(tex) = &self.texture {
                let avail_w = ui.available_width().max(64.0);
                let tex_w = tex.size_vec2().x.max(1.0);
                self.zoom = clamp_zoom(avail_w / tex_w);
            }
        }
    }

    pub fn open_add_peer_modal(&mut self) {
        self.peer_modal = Some(PeerModal {
            id: String::new(),
            alias: String::new(),
            addr: String::new(),
            key_hex: String::new(),
            editing: false,
            error: None,
        });
    }

    pub fn open_edit_peer_modal(&mut self, peer_id: &str) {
        if let Some(card) = self.board.cards.iter().find(|c| c.id == peer_id) {
            let key_hex = self
                .pinned_keys
                .get(&card.id)
                .map(hex::encode)
                .unwrap_or_default();
            self.peer_modal = Some(PeerModal {
                id: card.id.clone(),
                alias: card.alias.clone(),
                addr: card.addr.clone().unwrap_or_default(),
                key_hex,
                editing: true,
                error: None,
            });
        }
    }

    pub fn save_peer_modal(&mut self) -> bool {
        let Some(modal) = self.peer_modal.clone() else {
            return false;
        };
        let id = modal.id.trim().to_string();
        if id.is_empty() {
            if let Some(m) = self.peer_modal.as_mut() {
                m.error = Some("peer id is required".to_string());
            }
            return false;
        }
        let key_hex = modal.key_hex.trim().to_string();
        let parsed_key = if key_hex.is_empty() {
            None
        } else {
            match hex::decode(&key_hex) {
                Ok(b) if b.len() == 32 => {
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&b);
                    Some(arr)
                }
                _ => {
                    if let Some(m) = self.peer_modal.as_mut() {
                        m.error = Some("host key must be empty or 64 hex chars".to_string());
                    }
                    return false;
                }
            }
        };
        let alias = (!modal.alias.trim().is_empty()).then(|| modal.alias.trim().to_string());
        let addr = (!modal.addr.trim().is_empty()).then(|| modal.addr.trim().to_string());

        if let Some(cb) = &self.on_book {
            if let Err(e) = cb(BookAction::Upsert {
                id: id.clone(),
                alias: alias.clone(),
                addr: addr.clone(),
                key_hex: key_hex.clone(),
            }) {
                if let Some(m) = self.peer_modal.as_mut() {
                    m.error = Some(e);
                }
                return false;
            }
        }

        if let Some(k) = parsed_key {
            self.pinned_keys.insert(id.clone(), k);
        } else {
            self.pinned_keys.remove(&id);
        }
        if let Some(card) = self.board.cards.iter_mut().find(|c| c.id == id) {
            card.alias = alias.unwrap_or_default();
            card.addr = addr;
            card.has_key = parsed_key.is_some();
        } else {
            self.board.cards.push(PeerCard {
                id: id.clone(),
                alias: alias.unwrap_or_default(),
                addr,
                has_key: parsed_key.is_some(),
                tier: "stranger".to_string(),
                tags: String::new(),
                favorite: false,
            });
        }
        self.selected = Some(id.clone());
        self.peer_modal = None;
        self.push_audit(&format!("address book saved peer {id}"));
        true
    }

    pub fn remove_peer_card(&mut self, peer_id: &str) {
        if let Some(cb) = &self.on_book {
            if let Err(e) = cb(BookAction::Remove(peer_id.to_string())) {
                self.push_audit(&format!("remove peer failed: {e}"));
                return;
            }
        }
        self.board.cards.retain(|c| c.id != peer_id);
        self.pinned_keys.remove(peer_id);
        if self.selected.as_deref() == Some(peer_id) {
            self.selected = None;
        }
        self.push_audit(&format!("removed peer {peer_id}"));
    }

    pub fn step_peer_tier(&mut self, peer_id: &str, promote: bool) {
        let Some(cur) = self
            .board
            .cards
            .iter()
            .find(|c| c.id == peer_id)
            .map(|c| c.tier.clone())
        else {
            return;
        };
        let next = match (cur.as_str(), promote) {
            ("stranger", true) => "trusted_helper",
            ("trusted_helper", true) => "managed",
            ("managed", false) => "trusted_helper",
            ("trusted_helper", false) => "stranger",
            _ => return,
        };
        if let Some(cb) = &self.on_book {
            let first_step = cur == "stranger";
            let action = if first_step {
                BookAction::Promote(peer_id.to_string())
            } else {
                BookAction::SetTier {
                    id: peer_id.to_string(),
                    tier: next.to_string(),
                }
            };
            if let Err(e) = cb(action) {
                if first_step {
                    self.push_audit(&e);
                } else {
                    self.push_audit(&format!("tier update failed: {e}"));
                }
                return;
            }
        }
        if let Some(card) = self.board.cards.iter_mut().find(|c| c.id == peer_id) {
            card.tier = next.to_string();
        }
        self.push_audit(&format!("peer {peer_id} tier -> {next}"));
    }

    fn render_peer_modal(&mut self, ctx: &egui::Context) {
        let mut save_now = false;
        let mut close_now = false;
        if let Some(modal) = self.peer_modal.as_mut() {
            let title = if modal.editing {
                format!("Edit peer: {}", modal.id)
            } else {
                "Add Peer".to_string()
            };
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Peer ID:");
                        ui.add_enabled(!modal.editing, egui::TextEdit::singleline(&mut modal.id));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Alias:");
                        ui.text_edit_singleline(&mut modal.alias);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Address (host:port):");
                        ui.text_edit_singleline(&mut modal.addr);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Host key (64 hex, optional):");
                        ui.text_edit_singleline(&mut modal.key_hex);
                    });
                    if let Some(err) = &modal.error {
                        ui.colored_label(self.settings.skin().danger, err);
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            save_now = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close_now = true;
                        }
                    });
                });
        }
        if save_now {
            let _ = self.save_peer_modal();
        } else if close_now {
            self.peer_modal = None;
        }
    }

    /// Controller sessions stay allowed in outgoing-only mode (outgoing-only
    /// blocks hosting/incoming, not the local person reaching out).
    #[cfg(test)]
    pub fn start_session(&mut self) {
        if self.selected.is_none() || self.onboarding_open {
            return;
        }
        self.session_active = true;
        self.recording = true;
        self.section = AppSection::Session;
        self.push_audit("session started (local recording on)");
    }

    /// Park the current foreground session into a background tab and open a
    /// new live session in the foreground.
    pub fn open_live_tab(&mut self, label: String, live: LiveSource) {
        if self.session_active {
            self.park_active_session();
        }
        self.active_session_label = label;
        self.set_live(live);
    }

    pub fn park_active_session(&mut self) {
        if !self.session_active {
            return;
        }
        let parked = ParkedSession {
            label: std::mem::replace(&mut self.active_session_label, "Session".to_string()),
            source: std::mem::replace(&mut self.source, FrameSource::Synthetic),
            last_frame: self.last_frame.take(),
            last_remote: self.last_remote.take(),
            live_dead: std::mem::take(&mut self.live_dead),
            remote_monitors: std::mem::take(&mut self.remote_monitors),
            active_monitor: std::mem::take(&mut self.active_monitor),
            quality_preset: std::mem::take(&mut self.quality_preset),
            auto_clip: std::mem::take(&mut self.auto_clip),
            term_buf: std::mem::take(&mut self.term_buf),
            show_terminal: std::mem::take(&mut self.show_terminal),
            file_mgr: std::mem::take(&mut self.file_mgr),
            show_file_transfer: std::mem::take(&mut self.show_file_transfer),
            session_status: self.session_status.take(),
            thumb: None,
            thumb_at: None,
            health: Vec::new(),
        };
        self.texture = None;
        self.last_rect = None;
        self.last_sent_pos = None;
        self.parked_sessions.push(parked);
    }

    /// Swap the foreground session with background tab `idx` in O(1).
    pub fn switch_to_parked(&mut self, idx: usize) {
        if idx >= self.parked_sessions.len() {
            return;
        }
        let target = self.parked_sessions.remove(idx);
        if self.session_active {
            self.park_active_session();
        }
        self.active_session_label = target.label;
        self.source = target.source;
        self.last_frame = target.last_frame;
        self.last_remote = target.last_remote;
        self.live_dead = target.live_dead;
        self.remote_monitors = target.remote_monitors;
        self.active_monitor = target.active_monitor;
        self.quality_preset = target.quality_preset;
        self.auto_clip = target.auto_clip;
        self.term_buf = target.term_buf;
        self.show_terminal = target.show_terminal;
        self.file_mgr = target.file_mgr;
        self.show_file_transfer = target.show_file_transfer;
        self.session_status = target.session_status;
        self.texture = None;
        self.last_rect = None;
        self.last_sent_pos = None;
        self.session_active = true;
        self.section = AppSection::Session;
    }

    pub fn close_parked(&mut self, idx: usize) {
        if idx < self.parked_sessions.len() {
            let dropped = self.parked_sessions.remove(idx);
            self.push_audit(&format!("closed background session {}", dropped.label));
        }
    }

    /// Build a thumbnail texture from a decoded RGBA frame, keeping it only when
    /// the buffer matches the declared dimensions.
    fn upload_thumb(
        ctx: &egui::Context,
        frame: &(u32, u32, Vec<u8>),
    ) -> Option<egui::TextureHandle> {
        let (w, h, px) = frame;
        let (wu, hu) = (*w as usize, *h as usize);
        if wu == 0 || hu == 0 {
            return None;
        }
        let need = wu.saturating_mul(hu).saturating_mul(4);
        if px.len() < need {
            return None;
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([wu, hu], &px[..need]);
        Some(ctx.load_texture("tc-dashboard-tile", img, egui::TextureOptions::LINEAR))
    }

    /// One dashboard tile: label, status line, agent badges, latest frame.
    fn draw_tile(
        ui: &mut egui::Ui,
        width: f32,
        label: &str,
        (status, skin): (&str, &crate::skin::Skin),
        badges: &str,
        tex: Option<&egui::TextureHandle>,
        active: bool,
    ) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                let color = match status {
                    "live" => skin.ok,
                    "disconnected" => skin.danger,
                    _ => skin.warn,
                };
                status_dot(ui, color);
                ui.strong(label);
                if active {
                    ui.weak("(focused)");
                }
            });
            ui.weak(status);
            ui.weak(format!("agents: {badges}"));
            let h = width * 9.0 / 16.0;
            if let Some(t) = tex {
                let size = t.size_vec2();
                let scale = (width / size.x).min(h / size.y);
                ui.image((t.id(), size * scale));
            } else {
                ui.allocate_space(egui::vec2(width, h));
                ui.weak("no frames yet");
            }
        });
    }

    /// Dashboard drains frames for every live session, including the
    /// foreground one, so tiles stay current without entering Session.
    fn drain_dashboard_frames(&mut self) {
        self.drain_parked_tabs();
        if self.session_active {
            if let FrameSource::Live(live) = &mut self.source {
                while let Ok(frame) = live.frames.try_recv() {
                    self.last_remote = Some((frame.0, frame.1));
                    self.last_frame = Some(frame);
                }
                while live.events.try_recv().is_ok() {}
            }
        }
    }

    /// Numbers for the Dashboard hero, from what this window knows right now.
    pub fn dashboard_kpis(&self) -> DashboardKpis {
        let cards = &self.board.cards;
        let hosting = if self.onboarding_open {
            HostingKpi::QuestionOpen
        } else if self.outgoing_only {
            HostingKpi::OutgoingOnly
        } else {
            HostingKpi::Allowed
        };
        DashboardKpis {
            peers: cards.len(),
            peers_ready: cards
                .iter()
                .filter(|c| c.addr.is_some() && c.has_key)
                .count(),
            sessions: usize::from(self.session_active) + self.parked_sessions.len(),
            agents_running: if self.session_active {
                self.health.len()
            } else {
                0
            } + self
                .parked_sessions
                .iter()
                .map(|p| p.health.len())
                .sum::<usize>(),
            tailnet_open: self.tailnet.scanned_once.then(|| {
                self.tailnet
                    .peers
                    .iter()
                    .filter(|p| p.tethercraft == "open")
                    .count()
            }),
            hosting,
        }
    }

    /// Dashboard hero: what this window is and five numbers that are true even
    /// with no session open. Returns the section the user asked to open.
    fn render_dashboard_hero(&self, ui: &mut egui::Ui) -> Option<AppSection> {
        let skin = self.settings.skin();
        let loc = self.loc();
        let k = self.dashboard_kpis();
        let mut go: Option<AppSection> = None;
        ui.label(
            egui::RichText::new("TetherCraft")
                .size(26.0)
                .strong()
                .color(skin.accent),
        );
        ui.label(
            egui::RichText::new(tl!(
                loc,
                "See and help your own PCs and the people you trust. Every session is end-to-end encrypted, permission-gated on the host, and written to the audit log."
            ))
            .color(skin.text),
        );
        ui.add_space(8.0);
        let (host_value, host_note, host_color) = match k.hosting {
            HostingKpi::Allowed => (
                tl!(loc, "Allowed"),
                tl!(loc, "safety question answered"),
                skin.ok,
            ),
            HostingKpi::QuestionOpen => (
                tl!(loc, "Closed"),
                tl!(loc, "answer the safety question"),
                skin.warn,
            ),
            HostingKpi::OutgoingOnly => (
                tl!(loc, "Closed"),
                tl!(loc, "outgoing-only for 24 hours"),
                skin.warn,
            ),
        };
        let tailnet_value = match k.tailnet_open {
            Some(n) => n.to_string(),
            None => "?".to_string(),
        };
        let tailnet_note = match k.tailnet_open {
            Some(_) => tl!(loc, "tailnet PCs answering"),
            None => tl!(loc, "not scanned yet"),
        };
        let cards: [(String, String, String, egui::Color32); 5] = [
            (
                tl!(loc, "Peers"),
                k.peers.to_string(),
                tln!(
                    loc,
                    "{n} ready to connect",
                    "{n} ready to connect",
                    k.peers_ready
                ),
                skin.text,
            ),
            (
                tl!(loc, "Sessions"),
                k.sessions.to_string(),
                if k.sessions == 0 {
                    tl!(loc, "none open")
                } else {
                    tl!(loc, "open now")
                },
                if k.sessions == 0 { skin.muted } else { skin.ok },
            ),
            (
                tl!(loc, "Agents"),
                k.agents_running.to_string(),
                tl!(loc, "watched apps on hosts"),
                skin.text,
            ),
            (tl!(loc, "Tailnet"), tailnet_value, tailnet_note, skin.text),
            (tl!(loc, "Hosting here"), host_value, host_note, host_color),
        ];
        // As many cards per row as fit; the rest go to the next row instead of
        // running off the edge behind the chat dock.
        const CARD_W: f32 = 176.0;
        const CARD_H: f32 = 84.0;
        const GAP: f32 = 8.0;
        let per_row = dashboard_cards_per_row(ui.available_width(), CARD_W, GAP, cards.len());
        for row in cards.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (title, value, note, color) in row {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(CARD_W - 16.0);
                        ui.set_min_height(CARD_H);
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(title.as_str()).color(skin.muted));
                            ui.label(
                                egui::RichText::new(value.as_str())
                                    .size(30.0)
                                    .strong()
                                    .color(*color),
                            );
                            ui.label(egui::RichText::new(note.as_str()).color(skin.text));
                        });
                    });
                }
            });
            ui.add_space(GAP);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(tl!(loc, "Open the Board")).clicked() {
                go = Some(AppSection::Board);
            }
            if ui.button(tl!(loc, "Scan the tailnet")).clicked() {
                go = Some(AppSection::Tailnet);
            }
        });
        ui.separator();
        go
    }

    /// Six-tile overview: foreground session plus parked tabs. Tiles refresh at
    /// most every 250 ms so six 1080p uploads per frame never happen.
    fn render_dashboard(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.drain_dashboard_frames();
        let now = Instant::now();
        let due = |at: Option<Instant>| {
            at.map(|t| now.duration_since(t) >= std::time::Duration::from_millis(250))
                .unwrap_or(true)
        };

        if due(self.dash_active_tex_at) {
            if let Some(frame) = &self.last_frame {
                if let Some(tex) = Self::upload_thumb(ctx, frame) {
                    self.texture = Some(tex);
                }
            }
            self.dash_active_tex_at = Some(now);
        }

        // Agent presence: ask every visible host at most every 20 s.
        let due_health = self
            .health_at
            .map(|t| now.duration_since(t) >= std::time::Duration::from_secs(20))
            .unwrap_or(true);
        if due_health {
            let watch = self.health_watch.clone();
            if let FrameSource::Live(live) = &self.source {
                let _ = live.cmd.send(LiveCmd::Health {
                    watch: watch.clone(),
                });
            }
            for p in &self.parked_sessions {
                if let FrameSource::Live(live) = &p.source {
                    let _ = live.cmd.send(LiveCmd::Health {
                        watch: watch.clone(),
                    });
                }
            }
            self.health_at = Some(now);
        }
        for parked in &mut self.parked_sessions {
            if due(parked.thumb_at) {
                if let Some(frame) = &parked.last_frame {
                    if let Some(tex) = Self::upload_thumb(ctx, frame) {
                        parked.thumb = Some(tex);
                    }
                }
                parked.thumb_at = Some(now);
            }
        }

        if let Some(section) = self.render_dashboard_hero(ui) {
            self.show_section(section);
            return;
        }
        let open_sessions = self.dashboard_kpis().sessions;
        if open_sessions == 0 {
            ui.label(tl!(
                self.loc(),
                "No session is open. Pick a PC on the Board, or scan the tailnet."
            ));
            return;
        }
        let mut throttle = false;
        ui.horizontal(|ui| {
            ui.label(format!(
                "{open_sessions} session(s); click a tile to focus it"
            ));
            if ui
                .button(tl!(self.loc(), "Throttle background to Low"))
                .on_hover_text("Send QualitySet 15 fps / 1500 kbps to every session")
                .clicked()
            {
                throttle = true;
            }
        });
        let mut focus: Option<Option<usize>> = None;
        let avail = ui.available_width();
        let cols = ((avail / 340.0).floor() as usize).clamp(1, 3);
        let tile_w = ((avail - 12.0 * (cols as f32 - 1.0)) / cols as f32).max(220.0);

        let skin = self.settings.skin();
        ui.horizontal_wrapped(|ui| {
            // Foreground tile.
            if self.session_active {
                let (label, status) = (
                    self.active_session_label.clone(),
                    if self.live_dead {
                        "disconnected".to_string()
                    } else {
                        "live".to_string()
                    },
                );
                let badges = agent_badges(&self.health);
                Self::draw_tile(
                    ui,
                    tile_w,
                    &label,
                    (&status, &skin),
                    &badges,
                    self.texture.as_ref(),
                    true,
                );
                if ui
                    .add_sized([tile_w, 20.0], egui::Button::new(format!("Focus {label}")))
                    .clicked()
                {
                    focus = Some(None);
                }
            }
            for (i, p) in self.parked_sessions.iter().enumerate() {
                let status = p.session_status.clone().unwrap_or_else(|| {
                    if p.live_dead { "disconnected" } else { "live" }.to_string()
                });
                let badges = agent_badges(&p.health);
                Self::draw_tile(
                    ui,
                    tile_w,
                    &p.label,
                    (&status, &skin),
                    &badges,
                    p.thumb.as_ref(),
                    false,
                );
                if ui
                    .add_sized(
                        [tile_w, 20.0],
                        egui::Button::new(format!("Focus {}", p.label)),
                    )
                    .clicked()
                {
                    focus = Some(Some(i));
                }
            }
        });

        if throttle {
            if let FrameSource::Live(live) = &self.source {
                let _ = live.cmd.send(LiveCmd::SetQuality {
                    fps: 15,
                    bitrate_kbps: 1_500,
                });
            }
            for p in &mut self.parked_sessions {
                p.quality_preset = QualityPreset::Low;
                if let FrameSource::Live(live) = &p.source {
                    let _ = live.cmd.send(LiveCmd::SetQuality {
                        fps: 15,
                        bitrate_kbps: 1_500,
                    });
                }
            }
            self.push_audit("dashboard throttled all sessions to Low");
        }

        match focus {
            Some(None) => self.section = AppSection::Session,
            Some(Some(i)) => {
                self.switch_to_parked(i);
                self.section = AppSection::Session;
            }
            None => {}
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }

    /// Drain incoming frames/events on background tabs so parked hosts never back up.
    fn drain_parked_tabs(&mut self) {
        for parked in &mut self.parked_sessions {
            if let FrameSource::Live(live) = &mut parked.source {
                while let Ok(frame) = live.frames.try_recv() {
                    parked.last_remote = Some((frame.0, frame.1));
                    parked.last_frame = Some(frame);
                }
                while let Ok(ev) = live.events.try_recv() {
                    if let LiveEvent::Health(names) = ev {
                        parked.health = names;
                    }
                }
            }
        }
    }

    /// Multi-session tab bar above the Session toolbar.
    fn render_session_tabs(&mut self, ui: &mut egui::Ui) {
        let mut switch_idx: Option<usize> = None;
        let mut close_idx: Option<usize> = None;
        let mut close_active = false;
        let mut add_new = false;

        ui.horizontal_wrapped(|ui| {
            // Active tab (highlighted).
            let active_lbl = format!("* {}", self.active_session_label);
            let _ = ui.selectable_label(true, active_lbl);
            if ui
                .small_button("x")
                .on_hover_text("End this session")
                .clicked()
            {
                close_active = true;
            }
            // Background tabs.
            for (i, parked) in self.parked_sessions.iter().enumerate() {
                ui.separator();
                if ui.selectable_label(false, &parked.label).clicked() {
                    switch_idx = Some(i);
                }
                if ui
                    .small_button("x")
                    .on_hover_text("Close background session")
                    .clicked()
                {
                    close_idx = Some(i);
                }
            }
            ui.separator();
            if ui
                .small_button(tl!(self.loc(), "+ New Session"))
                .on_hover_text("Open another peer in a new tab (keeps current session live)")
                .clicked()
            {
                add_new = true;
            }
        });

        if close_active {
            self.end_session();
        } else if let Some(i) = close_idx {
            self.close_parked(i);
        } else if let Some(i) = switch_idx {
            self.switch_to_parked(i);
        } else if add_new {
            self.section = AppSection::Board;
        }
    }

    pub fn end_session(&mut self) {
        self.session_active = false;
        self.recording = false;
        self.frame_no = 0;
        self.texture = None;
        self.last_rect = None;
        self.last_remote = None;
        self.last_sent_pos = None;
        self.live_dead = false;
        self.source = FrameSource::Synthetic;
        self.tofu_notice = None;
        self.remote_monitors.clear();
        self.active_monitor = 0;
        self.session_status = None;
        self.term_buf.clear();
        self.show_terminal = false;
        self.show_file_transfer = false;
        self.push_audit("session ended by local person");
        if !self.parked_sessions.is_empty() {
            self.switch_to_parked(0);
        } else {
            self.section = AppSection::Board;
        }
    }

    /// One audit line, stamped with the local clock time so the Logs page and
    /// an exported log can be read in order.
    pub fn push_audit(&mut self, line: &str) {
        self.audit.push(format!(
            "{} {line}",
            chrono::Local::now().format("%H:%M:%S")
        ));
        if self.audit.len() > 200 {
            let excess = self.audit.len() - 200;
            self.audit.drain(..excess);
        }
    }

    /// Answer the R1 question from the local UI. Persists the marker when a
    /// path was given. Returns the persisted marker for the caller to inspect.
    pub fn answer_onboarding(
        &mut self,
        yes_or_unsure: bool,
        now: DateTime<Utc>,
    ) -> OnboardingMarker {
        let marker = if yes_or_unsure {
            OnboardingMarker {
                answered: true,
                flagged: true,
                until: Some(now + chrono::Duration::seconds(OUTGOING_ONLY_SECS)),
            }
        } else {
            OnboardingMarker {
                answered: true,
                flagged: false,
                until: None,
            }
        };
        self.onboarding_open = false;
        self.outgoing_only = marker.active(now);
        if yes_or_unsure && !cfg!(test) {
            crate::siren::sound();
        }
        if let Some(path) = &self.marker_path {
            let _ = std::fs::write(path, render_marker(&marker));
        }
        self.push_audit(if yes_or_unsure {
            "R1 answered yes/not-sure: outgoing-only for 24 h"
        } else {
            "R1 answered no: full mode"
        });
        marker
    }

    pub fn set_live(&mut self, live: LiveSource) {
        self.push_audit(&live.greeting.clone());
        // Preselect the OSK layout the host reports; the user can still
        // override it, and an unknown tag leaves the current choice alone.
        match live.keyboard_layout.as_deref() {
            Some("de") | Some("de-at") | Some("de-ch") => {
                self.osk.layout = crate::osk::OskLayout::De;
            }
            Some("en-us") | Some("en-gb") => {
                self.osk.layout = crate::osk::OskLayout::Us;
            }
            _ => {}
        }
        self.source = FrameSource::Live(live);
        self.texture = None;
        self.live_dead = false;
        self.session_active = true;
        self.recording = true;
        self.section = AppSection::Session;
    }

    /// Switch window sections. Session needs a live session; Help and Board
    /// are always available.
    pub fn show_section(&mut self, section: AppSection) {
        if section == AppSection::Session && !self.session_active {
            return;
        }
        self.section = section;
    }

    /// Drop queued frames while the session runs in the background (the user
    /// is on the Board or Help tab). The channel is unbounded, so never
    /// letting it fill is what keeps background sessions cheap.
    fn drain_background_frames(&mut self) {
        if self.session_active
            && self.section != AppSection::Session
            && self.section != AppSection::Dashboard
        {
            if let FrameSource::Live(live) = &mut self.source {
                while live.frames.try_recv().is_ok() {}
            }
        }
    }

    /// Everything the command palette offers right now.
    pub fn palette_entries(&self) -> Vec<(String, PaletteAction)> {
        use crate::help_center::{help_item_label, help_menu, HelpItem};
        let mut out: Vec<(String, PaletteAction)> = AppSection::ALL
            .iter()
            .filter(|s| **s != AppSection::Session || self.session_active)
            .map(|s| (format!("Go to {}", s.title()), PaletteAction::Section(*s)))
            .collect();
        if self.session_active {
            out.push(("End session".to_string(), PaletteAction::EndSession));
            out.push(("Screenshot to file".to_string(), PaletteAction::Screenshot));
        }
        for item in help_menu() {
            if matches!(item, HelpItem::Separator | HelpItem::CommandPalette) {
                continue;
            }
            let label = help_item_label(item).trim_end_matches("...");
            out.push((format!("Help: {label}"), PaletteAction::Help(item)));
        }
        out
    }

    /// Run one palette entry.
    pub fn run_palette(&mut self, action: PaletteAction) {
        match action {
            PaletteAction::Section(s) => self.show_section(s),
            PaletteAction::EndSession => self.end_session(),
            PaletteAction::Screenshot => self.screenshot_to_file(),
            PaletteAction::Help(item) => self.run_help_item(item),
        }
    }

    /// Show the welcome screen; it closes the Help Center, which would lie on top.
    pub fn open_welcome(&mut self) {
        self.tailscale_installed = crate::welcome::tailscale_installed();
        self.help_center.open = false;
        self.welcome_open = true;
    }

    fn render_welcome(&mut self, ctx: &egui::Context) {
        use crate::welcome::WelcomeAction;
        if !self.welcome_open || self.onboarding_open {
            return;
        }
        let ready = crate::welcome::Readiness {
            hosting: self.dashboard_kpis().hosting,
            peers: self.board.cards.len(),
            tailscale: self.tailscale_installed,
        };
        let mut show = self.settings.show_welcome;
        let action =
            crate::welcome::draw(ctx, &self.settings.skin(), self.loc(), &ready, &mut show);
        if show != self.settings.show_welcome {
            self.settings.show_welcome = show;
            if !cfg!(test) && !self.settings.save() {
                self.push_audit("settings could not be saved");
            }
        }
        let Some(action) = action else { return };
        self.welcome_open = false;
        match action {
            WelcomeAction::FindPcs => {
                self.show_section(AppSection::Board);
                self.start_lan_scan(ctx);
            }
            WelcomeAction::AddPc => {
                self.show_section(AppSection::Board);
                self.open_add_peer_modal();
            }
            WelcomeAction::ShareGuide | WelcomeAction::Help => self
                .help_center
                .open_tab(crate::help_center::HelpTab::GetStarted),
            WelcomeAction::Close => {}
        }
    }

    /// Ask the local network for hosts (UDP 21121) in the background.
    fn start_lan_scan(&mut self, ctx: &egui::Context) {
        if self.lan_scan_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.lan_scan_rx = Some(rx);
        self.lan_scan_empty = false;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let peers =
                tethercraft_net::lan::discover_lan(Duration::from_millis(1200)).unwrap_or_default();
            let _ = tx.send(peers);
            // Without this the answer waits for the next mouse movement.
            ctx.request_repaint();
        });
    }

    /// Carry out one Help menu entry.
    pub fn run_help_item(&mut self, item: crate::help_center::HelpItem) {
        use crate::help_center::HelpItem;
        match item {
            HelpItem::CommandPalette => {
                self.palette_query.clear();
                self.show_palette = true;
            }
            HelpItem::KeyboardShortcuts => self.show_shortcuts = true,
            HelpItem::Separator => {}
            HelpItem::Tab(tab) => self.help_center.open_tab(tab),
            HelpItem::Licenses => self.show_licenses = true,
            HelpItem::About => self.show_about = true,
            HelpItem::Welcome => self.open_welcome(),
        }
    }

    /// Switch to the named skin. Unknown names change nothing. Returns true when
    /// the skin changed; the caller saves the settings.
    pub fn set_skin(&mut self, name: &str) -> bool {
        if self.settings.skin == name || !SKINS.iter().any(|s| s.name == name) {
            return false;
        }
        self.settings.skin = name.to_string();
        true
    }

    /// View > Skin: every skin, dark ones then light ones, a click applies it
    /// at once and keeps it for the next start.
    fn skin_menu(&mut self, ui: &mut egui::Ui) {
        let muted = self.settings.skin().muted;
        let (dark, light) = crate::skin::skins_dark_then_light();
        let mut pick: Option<&'static str> = None;
        for (title, group) in [("Dark", dark), ("Light", light)] {
            ui.label(egui::RichText::new(title).color(muted));
            for skin in group {
                if ui
                    .add(egui::Button::selectable(
                        self.settings.skin == skin.name,
                        skin.name,
                    ))
                    .clicked()
                {
                    pick = Some(skin.name);
                }
            }
            ui.separator();
        }
        if ui
            .add(egui::Button::new("Backdrops and card styles...").shortcut_text("Ctrl+,"))
            .clicked()
        {
            self.show_section(AppSection::Settings);
            ui.close();
        }
        if let Some(name) = pick {
            if self.set_skin(name) {
                if !self.settings.save() {
                    self.push_audit("settings save failed");
                }
                self.push_audit(&format!("skin set to {name}"));
            }
            ui.close();
        }
    }

    /// Logs page: this window's audit lines with a filter, copy and save.
    fn render_logs(&mut self, ui: &mut egui::Ui) {
        let skin = self.settings.skin();
        ui.heading("Logs");
        ui.label(
            egui::RichText::new(
                "What this window did since it started (the last 200 lines). Each host keeps \
                 its own audit log: run `tethercraft audit` on that PC.",
            )
            .color(skin.text),
        );
        ui.add_space(6.0);
        let shown: Vec<String> = crate::pages::filter_audit(&self.audit, &self.logs_filter)
            .into_iter()
            .cloned()
            .collect();
        let mut copy = false;
        let mut save = false;
        ui.horizontal_wrapped(|ui| {
            let caption = ui.label("Filter");
            ui.add(
                egui::TextEdit::singleline(&mut self.logs_filter)
                    .hint_text("chat, dial, a peer name")
                    .desired_width(260.0),
            )
            .labelled_by(caption.id);
            if ui.button("Clear").clicked() {
                self.logs_filter.clear();
            }
            ui.label(format!("{} of {} lines", shown.len(), self.audit.len()));
            if ui
                .add_enabled(!shown.is_empty(), egui::Button::new("Copy shown"))
                .clicked()
            {
                copy = true;
            }
            if ui
                .add_enabled(!shown.is_empty(), egui::Button::new("Save to file"))
                .clicked()
            {
                save = true;
            }
        });
        if copy || save {
            let refs: Vec<&String> = shown.iter().collect();
            let text = crate::pages::audit_export(&refs);
            if copy {
                ui.ctx().copy_text(text.clone());
                self.logs_notice = Some(format!("Copied {} lines.", shown.len()));
            }
            if save {
                self.logs_notice = Some(match crate::pages::save_audit(&text) {
                    Ok(path) => format!("Saved to {}", path.display()),
                    Err(e) => format!("Not saved: {e}"),
                });
            }
        }
        if let Some(notice) = &self.logs_notice {
            ui.label(egui::RichText::new(notice).color(skin.accent));
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("logs_page")
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if self.audit.is_empty() {
                    ui.label(
                        "Nothing yet. Connect to a PC, send a file or a chat line, and it \
                         shows up here.",
                    );
                } else if shown.is_empty() {
                    ui.label("No line matches the filter.");
                }
                for line in &shown {
                    ui.monospace(line);
                }
            });
    }

    /// Tools page: every command-line verb and every MCP tool, each with a
    /// copy button. Both lists come from the programs, not from a typed copy.
    fn render_tools(&mut self, ui: &mut egui::Ui) {
        let skin = self.settings.skin();
        if self.tools_cli.is_empty() {
            self.tools_cli = crate::cli_tool_rows();
        }
        if self.tools_mcp.is_none() && self.tools_mcp_rx.is_none() {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(crate::pages::query_mcp_tools());
            });
            self.tools_mcp_rx = Some(rx);
        }
        if let Some(rx) = &self.tools_mcp_rx {
            if let Ok(result) = rx.try_recv() {
                self.tools_mcp = Some(result);
                self.tools_mcp_rx = None;
            }
        }
        ui.heading("Tools");
        ui.label(
            egui::RichText::new(
                "Everything the window does is also a command and an MCP tool. Both lists \
                 below are read from the programs themselves.",
            )
            .color(skin.text),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let caption = ui.label("Filter");
            ui.add(
                egui::TextEdit::singleline(&mut self.tools_filter)
                    .hint_text("files, chat, tunnel")
                    .desired_width(260.0),
            )
            .labelled_by(caption.id);
            if ui.button("Clear").clicked() {
                self.tools_filter.clear();
            }
        });
        ui.separator();
        let mut copied: Option<String> = None;
        egui::ScrollArea::vertical()
            .id_salt("tools_page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let verbs = crate::pages::filter_rows(&self.tools_cli, &self.tools_filter);
                ui.label(
                    egui::RichText::new(format!(
                        "Command line: {} of {} verbs",
                        verbs.len(),
                        self.tools_cli.len()
                    ))
                    .size(18.0)
                    .strong()
                    .color(skin.accent),
                );
                ui.label("Copy puts the help command for that verb on the clipboard.");
                egui::Grid::new("tools_cli_grid")
                    .num_columns(3)
                    .striped(true)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        for row in verbs {
                            let line = format!("tethercraft {} --help", row.name);
                            if ui.button("Copy").on_hover_text(&line).clicked() {
                                copied = Some(line);
                            }
                            ui.monospace(format!("tethercraft {}", row.name));
                            ui.label(egui::RichText::new(&row.about).color(skin.text));
                            ui.end_row();
                        }
                    });
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new("MCP tools")
                        .size(18.0)
                        .strong()
                        .color(skin.accent),
                );
                match &self.tools_mcp {
                    None => {
                        ui.label(format!("Asking {} ...", crate::pages::mcp_binary_name()));
                    }
                    Some(Err(e)) => {
                        ui.label(egui::RichText::new(format!("Not available: {e}")).color(skin.warn));
                    }
                    Some(Ok(rows)) => {
                        let tools = crate::pages::filter_rows(rows, &self.tools_filter);
                        ui.label(format!(
                            "{} of {} tools, as {} reports them. Copy puts the tool name on the clipboard.",
                            tools.len(),
                            rows.len(),
                            crate::pages::mcp_binary_name()
                        ));
                        egui::Grid::new("tools_mcp_grid")
                            .num_columns(3)
                            .striped(true)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                for row in tools {
                                    if ui.button("Copy").clicked() {
                                        copied = Some(row.name.clone());
                                    }
                                    ui.monospace(&row.name);
                                    ui.label(egui::RichText::new(&row.about).color(skin.text));
                                    ui.end_row();
                                }
                            });
                    }
                }
            });
        if let Some(text) = copied {
            ui.ctx().copy_text(text);
            self.push_audit("copied a tool line to the clipboard");
        }
    }

    /// A chat line typed at the host panel arrived.
    pub fn on_chat_received(&mut self, text: &str) {
        self.push_chat(format!("remote: {text}"));
        self.show_chat = true;
        self.push_audit("chat received from host");
    }

    /// Record one line this side sent, waiting for the host's receipt.
    pub fn note_chat_sent(&mut self, text: &str) {
        self.push_chat(format!("you: {text}"));
    }

    /// The host confirmed one chat line. `attended` is false when the host
    /// runs without a panel, so nobody there can read or answer.
    pub fn on_chat_ack(&mut self, attended: bool) {
        let oldest_open = self
            .chat_log
            .iter_mut()
            .find(|l| l.starts_with("you: ") && !l.ends_with(CHAT_DELIVERED));
        let Some(line) = oldest_open else {
            return;
        };
        line.push_str(CHAT_DELIVERED);
        if !attended && !self.chat_log.iter().any(|l| l == CHAT_UNATTENDED) {
            self.push_chat(CHAT_UNATTENDED.to_string());
        }
    }

    /// The one place the peers sidebar is shown or hidden.
    /// The interface language: the saved choice, or the system's for
    /// "auto". A CJK choice on a machine without a CJK face shows English
    /// instead of boxes.
    pub fn loc(&self) -> crate::i18n::Lang {
        crate::i18n::resolve(&self.settings.locale)
    }

    /// Language menu choice: "auto" or a locale code. Saved at once.
    fn set_locale(&mut self, code: &str) {
        self.settings.locale = code.to_string();
        let _ = self.settings.save();
    }

    /// Switch the section navigation between the top button bar and the
    /// left sidebar. Does not save; `switch_nav` does.
    pub fn toggle_nav(&mut self) {
        self.settings.nav_sidebar = !self.settings.nav_sidebar;
    }

    /// Ctrl+B and the menus: switch and remember the choice.
    fn switch_nav(&mut self) {
        self.toggle_nav();
        let _ = self.settings.save();
    }

    /// The Help entry in the navigation opens the Help Center.
    pub fn open_help_from_nav(&mut self) {
        self.run_help_item(crate::help_center::HelpItem::Tab(
            crate::help_center::HelpTab::GetStarted,
        ));
    }

    fn push_chat(&mut self, line: String) {
        self.chat_log.push(line);
        if self.chat_log.len() > 200 {
            let excess = self.chat_log.len() - 200;
            self.chat_log.drain(..excess);
        }
    }

    /// Send one chat line over the live session. Local echo is recorded
    /// immediately; the host answers each line with a receipt (see
    /// `on_chat_ack`), and a person at the host panel can reply.
    pub fn send_chat(&mut self) {
        let text = self.chat_input.trim().to_string();
        if text.is_empty() {
            return;
        }
        let sent = match &mut self.source {
            FrameSource::Live(live) if !live.view_only => live.chat.send(text.clone()).is_ok(),
            _ => false,
        };
        self.chat_input.clear();
        if sent {
            self.note_chat_sent(&text);
            self.push_audit("chat sent");
        } else {
            self.push_chat("not sent: no live writable session".to_string());
        }
    }

    /// Ask the configured endpoint which models it actually has. Runs on a
    /// worker thread; the list is never hardcoded.
    fn discover_models(&mut self, ctx: &egui::Context) {
        if self.llm_models_rx.is_some() {
            return;
        }
        let endpoint = self.llm_endpoint.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = crate::llm::list_models(&endpoint).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        self.llm_models_rx = Some(rx);
        ctx.request_repaint();
    }

    fn poll_llm_models(&mut self, ctx: &egui::Context) {
        let done = match self.llm_models_rx.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint();
                    None
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("model discovery thread died".to_string()))
                }
            },
            None => None,
        };
        if let Some(res) = done {
            self.llm_models_rx = None;
            match res {
                Ok(models) => {
                    let n = models.len();
                    self.llm_models = models;
                    if n == 0 {
                        self.llm_result =
                            Some("endpoint reachable, no models pulled yet".to_string());
                    }
                }
                Err(e) => self.llm_result = Some(format!("model discovery failed: {e}")),
            }
        }
    }

    /// Collect a finished background LLM answer without blocking the window.
    fn poll_llm(&mut self, ctx: &egui::Context) {
        let done = match &self.llm_answer {
            Some(rx) => match rx.try_recv() {
                Ok(text) => Some(text),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint();
                    None
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some("LLM worker exited unexpectedly".to_string())
                }
            },
            None => None,
        };
        if let Some(text) = done {
            self.llm_answer = None;
            self.llm_result = Some(text);
        }
    }

    fn llm_busy(&self) -> bool {
        self.llm_answer.is_some()
    }

    /// Summarize the audit tail with the configured local model, on a worker
    /// thread. Result (or the exact failure) lands in `llm_result`.
    pub fn summarize_session(&mut self) {
        if self.llm_busy() {
            return;
        }
        let endpoint = self.llm_endpoint.clone();
        let model = self.llm_model.clone();
        let instructions = self.llm_instructions.clone();
        let prompt = super::llm::summarize_prompt(&instructions, &self.audit);
        let (tx, rx) = mpsc::channel::<String>();
        self.llm_answer = Some(rx);
        self.llm_result = None;
        std::thread::spawn(move || {
            let out = match super::llm::chat_once(&endpoint, &model, &prompt) {
                Ok(text) => text,
                Err(e) => format!(
                    "LLM unreachable ({e}). Start Ollama (or any OpenAI-style /api/chat server) or fix the endpoint in Settings."
                ),
            };
            let _ = tx.send(out);
        });
    }

    /// One-shot connectivity check with a fixed ping prompt.
    pub fn test_llm(&mut self) {
        if self.llm_busy() {
            return;
        }
        let endpoint = self.llm_endpoint.clone();
        let model = self.llm_model.clone();
        let (tx, rx) = mpsc::channel::<String>();
        self.llm_answer = Some(rx);
        self.llm_result = None;
        std::thread::spawn(move || {
            let out = match super::llm::chat_once(&endpoint, &model, "Reply with exactly: pong") {
                Ok(text) => format!("LLM ok, model answered: {text}"),
                Err(e) => format!("LLM test failed: {e}"),
            };
            let _ = tx.send(out);
        });
    }

    /// Session chat dock: history plus a send box. Our lines are marked
    /// delivered when the host confirms them; replies typed at the host
    /// panel appear as `remote:` lines.
    fn render_chat(&mut self, ui: &mut egui::Ui) {
        ui.heading(tl!(self.loc(), "Session chat"));
        ui.label("Lines are marked [delivered] when the host confirms them. Replies come from the person at the host panel.");
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("chat_log")
            .max_height(300.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if self.chat_log.is_empty() {
                    ui.label("No chat yet. Connect to a session, then say hello.");
                }
                for line in &self.chat_log {
                    ui.label(line);
                }
            });
        ui.separator();
        let resp = ui.text_edit_singleline(&mut self.chat_input);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            if ui.button("Send").clicked() || enter {
                self.send_chat();
            }
            if ui
                .add_enabled(
                    !self.llm_busy(),
                    egui::Button::new("Summarize session (LLM)"),
                )
                .clicked()
            {
                self.summarize_session();
            }
        });
        if self.llm_busy() {
            ui.small("LLM working...");
        }
        if let Some(result) = self.llm_result.clone() {
            ui.separator();
            ui.small("LLM summary:");
            egui::ScrollArea::vertical()
                .id_salt("llm_out")
                .max_height(160.0)
                .show(ui, |ui| {
                    ui.label(result);
                });
        }
    }

    /// Settings tab: appearance (skins, backdrops), chat LLM endpoint, and
    /// an about block. Everything persists to ui.json next to the store.
    fn render_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Settings");
        ui.separator();
        ui.strong("Appearance");
        let mut changed = false;
        egui::ComboBox::from_label("Skin")
            .selected_text(self.settings.skin.clone())
            .show_ui(ui, |ui| {
                for skin in SKINS {
                    if ui
                        .selectable_value(&mut self.settings.skin, skin.name.to_string(), skin.name)
                        .clicked()
                    {
                        changed = true;
                    }
                }
            });
        egui::ComboBox::from_label("Backdrop")
            .selected_text(self.settings.backdrop.clone())
            .show_ui(ui, |ui| {
                for backdrop in Backdrop::ALL {
                    let title = backdrop.title().to_string();
                    if ui
                        .selectable_value(&mut self.settings.backdrop, title.clone(), title)
                        .clicked()
                    {
                        changed = true;
                    }
                }
            });
        if ui
            .add(
                egui::Slider::new(&mut self.settings.backdrop_intensity, 0.2..=2.0)
                    .text("Backdrop intensity"),
            )
            .changed()
        {
            changed = true;
        }
        if ui
            .add(egui::Slider::new(&mut self.settings.card_opacity, 0.5..=1.0).text("Card opacity"))
            .changed()
        {
            changed = true;
        }
        egui::ComboBox::from_label(tl!(self.loc(), "Card style"))
            .selected_text(self.settings.card_style.clone())
            .show_ui(ui, |ui| {
                for style in CardStyle::ALL {
                    let title = style.title().to_string();
                    if ui
                        .selectable_value(&mut self.settings.card_style, title.clone(), title)
                        .clicked()
                    {
                        changed = true;
                    }
                }
            });
        if ui
            .add(
                egui::Slider::new(&mut self.settings.ui_scale, 0.75..=1.5)
                    .text("UI scale")
                    .fixed_decimals(2),
            )
            .on_hover_text(
                "Scales the whole app. The session image zoom is separate (Ctrl+wheel on Session).",
            )
            .changed()
        {
            changed = true;
        }
        if ui
            .add(egui::Checkbox::new(
                &mut self.settings.hud_auto_hide,
                "Auto-hide session HUD after 3 s idle",
            ))
            .changed()
        {
            changed = true;
        }
        if changed {
            self.settings.backdrop_intensity = self.settings.backdrop_intensity.clamp(0.2, 2.0);
            self.settings.card_opacity = self.settings.card_opacity.clamp(0.5, 1.0);
            if !self.settings.save() {
                self.push_audit("settings save failed");
            }
        }
        ui.separator();
        ui.strong("Chat and local LLM");
        ui.small("Ollama-compatible endpoint (OpenAI /api/chat, non-streaming).");
        ui.horizontal(|ui| {
            ui.label("Endpoint:");
            ui.text_edit_singleline(&mut self.llm_endpoint);
        });
        ui.horizontal(|ui| {
            ui.label("Model:");
            ui.text_edit_singleline(&mut self.llm_model);
            let busy = self.llm_models_rx.is_some();
            if ui
                .add_enabled(!busy, egui::Button::new("Discover models"))
                .on_hover_text(
                    "Ask the endpoint which models it has (GET /api/tags). No static list.",
                )
                .clicked()
            {
                let ctx = ui.ctx().clone();
                self.discover_models(&ctx);
            }
            if busy {
                ui.spinner();
            }
        });
        if !self.llm_models.is_empty() {
            let mut pick = self.llm_model.clone();
            egui::ComboBox::from_label("Installed")
                .selected_text(if pick.is_empty() {
                    "choose".to_string()
                } else {
                    pick.clone()
                })
                .show_ui(ui, |ui| {
                    for m in &self.llm_models {
                        ui.selectable_value(&mut pick, m.clone(), m);
                    }
                });
            if pick != self.llm_model {
                self.llm_model = pick;
            }
        }
        ui.label("Summary instructions (what to ask the model about this session):");
        ui.text_edit_multiline(&mut self.llm_instructions);
        let mut llm_changed = false;
        if ui.button(tl!(self.loc(), "Save LLM settings")).clicked() {
            llm_changed = true;
        }
        if ui
            .add_enabled(!self.llm_busy(), egui::Button::new("Test LLM"))
            .clicked()
        {
            self.test_llm();
        }
        if llm_changed {
            self.settings.llm_endpoint = self.llm_endpoint.trim().to_string();
            self.settings.llm_model = self.llm_model.trim().to_string();
            self.settings.llm_instructions = self.llm_instructions.trim().to_string();
            if self.settings.save() {
                self.push_audit("LLM settings saved");
            } else {
                self.push_audit("LLM settings save failed");
            }
        }
        if self.llm_busy() {
            ui.small("LLM working...");
        }
        ui.separator();
        ui.strong("About");
        ui.small(format!("TetherCraft {}", env!("CARGO_PKG_VERSION")));
        ui.small("Native sessions with E2E encryption; relay sees only ciphertext.");
        ui.monospace(format!("store: {}", super::store_path()));
    }

    /// File name for the next view screenshot. Pure function, tested.
    pub fn screenshot_name(n: u64) -> String {
        format!("tether-shot-{n}.ppm")
    }

    /// Save the currently displayed frame to a temp PPM file. Real pixels,
    /// real file, honestly named: nothing is captured that is not on screen.
    pub fn screenshot_to_file(&mut self) {
        let Some((w, h, px)) = self.last_frame.clone() else {
            self.push_audit("screenshot: no frame on screen yet");
            return;
        };
        self.shot_no = self.shot_no.wrapping_add(1);
        let path = std::env::temp_dir().join(Self::screenshot_name(self.shot_no));
        match tethercraft_net::session::write_ppm(
            path.to_str().unwrap_or("tether-shot.ppm"),
            w,
            h,
            &px,
        ) {
            Ok(()) => self.push_audit(&format!("screenshot saved: {}", path.display())),
            Err(e) => self.push_audit(&format!("screenshot failed: {e}")),
        }
    }

    /// Section buttons plus Help, for the top bar (a row) or the sidebar
    /// (a column of full-width buttons). One list for both, so they cannot
    /// drift apart.
    fn nav_entries(&mut self, ui: &mut egui::Ui, vertical: bool) {
        let loc = self.loc();
        let width = if vertical { ui.available_width() } else { 0.0 };
        let button = |ui: &mut egui::Ui, enabled: bool, selected: bool, text: &str| {
            let b = egui::Button::selectable(selected, text);
            if vertical {
                ui.add_enabled_ui(enabled, |ui| ui.add_sized([width, 28.0], b))
                    .inner
            } else {
                ui.add_enabled(enabled, b)
            }
        };
        for tab in AppSection::ALL {
            let enabled = tab != AppSection::Session || self.session_active;
            let title = crate::i18n::t(loc, tab.title());
            if button(ui, enabled, self.section == tab, &title).clicked() {
                self.show_section(tab);
            }
        }
        if button(ui, true, self.help_center.open, &tl!(loc, "Help"))
            .on_hover_text(tl!(loc, "Help Center. Keyboard shortcuts: F1"))
            .clicked()
        {
            self.open_help_from_nav();
        }
    }

    /// Chat toggle and session state, after the section buttons.
    fn nav_status(&mut self, ui: &mut egui::Ui, vertical: bool) {
        let loc = self.loc();
        let width = if vertical { ui.available_width() } else { 0.0 };
        let chat = egui::Button::selectable(self.show_chat, tl!(loc, "Chat"));
        let chat_clicked = if vertical {
            ui.add_sized([width, 24.0], chat).clicked()
        } else {
            ui.add(chat).clicked()
        };
        if chat_clicked {
            self.show_chat = !self.show_chat;
        }
        if self.session_active {
            let end = egui::Button::new(tl!(loc, "End session")).fill(egui::Color32::DARK_RED);
            let end_clicked = if vertical {
                ui.add_sized([width, 24.0], end).clicked()
            } else {
                ui.add(end).clicked()
            };
            if end_clicked {
                self.end_session();
            }
            let rec = if self.recording {
                tl!(loc, "REC on")
            } else {
                tl!(loc, "REC off")
            };
            ui.add(egui::Label::new(rec).extend());
        } else {
            ui.add(egui::Label::new(tl!(loc, "No active session")).extend());
        }
        // One piece: a wrapping row must not split "zoom" from its value.
        let zoom = tlf!(loc, "zoom {zoom}x (Ctrl+wheel)", "zoom" => format!("{:.2}", self.zoom));
        ui.add(egui::Label::new(zoom).extend());
    }

    /// Peer tools above the Board cards: filter, connect, address book
    /// edits, LAN scan and Wake-on-LAN. They used to fill a "Peers" side
    /// panel; they only matter on the Board.
    fn render_board_toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // LAN discovery (UDP port 21121) result, when a scan finishes.
        if let Some(rx) = &self.lan_scan_rx {
            if let Ok(found) = rx.try_recv() {
                self.lan_scan_empty = found.is_empty();
                self.lan_peers = found;
                self.lan_scan_rx = None;
            }
        }
        let has_sel = self.selected.is_some();
        let loc = self.loc();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.board.filter)
                    .hint_text(tl!(loc, "Filter: name, id, tier or address"))
                    .desired_width(230.0),
            );
            ui.label(tlf!(
                loc,
                "{shown} of {total} shown",
                "shown" => self.board.total_shown(),
                "total" => self.board.cards.len()
            ));
            ui.separator();
            if ui
                .add_enabled(has_sel, egui::Button::new(tl!(loc, "Connect")))
                .on_hover_text(tl!(
                    loc,
                    "Connect to the selected peer (or double-click its card)"
                ))
                .clicked()
            {
                if let Some(id) = self.selected.clone() {
                    self.request_connect(&id);
                }
            }
            if ui.button(tl!(loc, "+ Add")).clicked() {
                self.open_add_peer_modal();
            }
            if ui
                .add_enabled(has_sel, egui::Button::new(tl!(loc, "Edit")))
                .clicked()
            {
                if let Some(id) = self.selected.clone() {
                    self.open_edit_peer_modal(&id);
                }
            }
            if ui
                .add_enabled(has_sel, egui::Button::new(tl!(loc, "Remove")))
                .clicked()
            {
                if let Some(id) = self.selected.clone() {
                    self.remove_peer_card(&id);
                }
            }
            if ui
                .add_enabled(has_sel, egui::Button::new(tl!(loc, "Promote")))
                .clicked()
            {
                if let Some(id) = self.selected.clone() {
                    self.step_peer_tier(&id, true);
                }
            }
            if ui
                .add_enabled(has_sel, egui::Button::new(tl!(loc, "Demote")))
                .clicked()
            {
                if let Some(id) = self.selected.clone() {
                    self.step_peer_tier(&id, false);
                }
            }
            ui.separator();
            let scanning = self.lan_scan_rx.is_some();
            let scan_label = if scanning {
                tl!(loc, "Scanning...")
            } else {
                tl!(loc, "Scan LAN")
            };
            if ui
                .add_enabled(!scanning, egui::Button::new(scan_label))
                .on_hover_text(tl!(
                    loc,
                    "Find TetherCraft hosts on this network (UDP 21121)"
                ))
                .clicked()
            {
                self.start_lan_scan(ctx);
            }
            if !self.lan_peers.is_empty() {
                ui.label(tln!(loc, "{n} found", "{n} found", self.lan_peers.len()));
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.wol_mac)
                    .desired_width(130.0)
                    .hint_text("MAC AA:BB:CC:..."),
            );
            if ui
                .button(tl!(loc, "Wake"))
                .on_hover_text(tl!(loc, "Send a Wake-on-LAN packet to this MAC address"))
                .clicked()
            {
                match tethercraft_net::lan::parse_mac(&self.wol_mac)
                    .and_then(|mac| tethercraft_net::lan::send_wol(mac, "255.255.255.255:9"))
                {
                    Ok(()) => self.push_audit(&format!("sent WoL to {}", self.wol_mac)),
                    Err(e) => self.push_audit(&format!("WoL failed: {e}")),
                }
            }
        });
        if self.lan_scan_empty {
            ui.label(tl!(
                loc,
                "No PC on this network is sharing with TetherCraft right now. Start sharing on the other PC, or add it by address."
            ));
        }
        let mut add_lan: Option<tethercraft_net::lan::LanPeer> = None;
        if !self.lan_peers.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(tl!(loc, "On this network:"));
                for lp in &self.lan_peers {
                    if ui
                        .small_button(format!("+ {} ({})", lp.name, lp.addr))
                        .on_hover_text(tl!(loc, "Add this host to the address book"))
                        .clicked()
                    {
                        add_lan = Some(lp.clone());
                    }
                }
            });
        }
        if let Some(lp) = add_lan {
            let addr = if lp.quic {
                format!("quic://{}", lp.addr)
            } else {
                lp.addr
            };
            self.peer_modal = Some(PeerModal {
                id: lp.name.to_lowercase(),
                alias: lp.name,
                addr,
                key_hex: lp.id,
                editing: false,
                error: None,
            });
        }
        ui.small(tl!(
            loc,
            "Click a card to select it. Double-click a card, or select it and press Connect, to start."
        ));
        ui.add_space(4.0);
    }

    /// Standard craft menu bar: Session, Edit, View, Command, Window,
    /// Language, Help. Every item does something real; panels toggle,
    /// dialogs inform. Labels go through the catalogs (tl!).
    fn render_menu_bar(&mut self, ctx: &egui::Context) {
        let loc = self.loc();
        if loc.is_cjk() {
            crate::i18n::ensure_cjk_fonts(ctx);
        }
        let mut quit = false;
        let mut connect_selected = false;
        let mut copy_id = false;
        let mut screenshot = false;
        let mut summarize = false;
        egui::TopBottomPanel::top("menubar").show(ctx, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button(tl!(loc, "Session"), |ui| {
                    if ui.button(tl!(loc, "Connect selected...")).clicked() {
                        connect_selected = true;
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            self.session_active,
                            egui::Button::new(tl!(loc, "End session")),
                        )
                        .clicked()
                    {
                        self.end_session();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button(tl!(loc, "Quit")).clicked() {
                        quit = true;
                        ui.close();
                    }
                });
                ui.menu_button(tl!(loc, "Edit"), |ui| {
                    if ui
                        .add_enabled(
                            self.selected.is_some(),
                            egui::Button::new(tl!(loc, "Copy peer ID")),
                        )
                        .clicked()
                    {
                        copy_id = true;
                        ui.close();
                    }
                    if ui.button(tl!(loc, "Clear selection")).clicked() {
                        self.selected = None;
                        ui.close();
                    }
                });
                ui.menu_button(tl!(loc, "View"), |ui| {
                    for tab in AppSection::ALL {
                        let enabled = tab != AppSection::Session || self.session_active;
                        let title = crate::i18n::t(loc, tab.title());
                        if ui
                            .add_enabled(
                                enabled,
                                egui::Button::selectable(self.section == tab, title),
                            )
                            .clicked()
                        {
                            self.show_section(tab);
                            ui.close();
                        }
                    }
                    if ui
                        .add(
                            egui::Button::new(tl!(loc, "Help Center"))
                                .shortcut_text(tl!(loc, "F1: shortcuts")),
                        )
                        .clicked()
                    {
                        self.open_help_from_nav();
                        ui.close();
                    }
                    ui.separator();
                    ui.menu_button(tl!(loc, "Navigation"), |ui| {
                        let sidebar = self.settings.nav_sidebar;
                        if ui.radio(!sidebar, tl!(loc, "Top button bar")).clicked() && sidebar {
                            self.switch_nav();
                            ui.close();
                        }
                        if ui.radio(sidebar, tl!(loc, "Sidebar")).clicked() && !sidebar {
                            self.switch_nav();
                            ui.close();
                        }
                        ui.separator();
                        ui.weak(tl!(loc, "Ctrl+B switches between them"));
                    });
                    if ui
                        .selectable_label(self.show_audit, tl!(loc, "Audit log"))
                        .clicked()
                    {
                        self.show_audit = !self.show_audit;
                    }
                    ui.separator();
                    ui.menu_button(tl!(loc, "Skin"), |ui| self.skin_menu(ui));
                    ui.separator();
                    if ui.button(tl!(loc, "Zoom in")).clicked() {
                        self.zoom = clamp_zoom(self.zoom * 1.25);
                        ui.close();
                    }
                    if ui.button(tl!(loc, "Zoom out")).clicked() {
                        self.zoom = clamp_zoom(self.zoom / 1.25);
                        ui.close();
                    }
                    if ui.button(tl!(loc, "Reset zoom")).clicked() {
                        self.zoom = 1.0;
                        ui.close();
                    }
                });
                ui.menu_button(tl!(loc, "Command"), |ui| {
                    if ui
                        .add_enabled(
                            self.session_active,
                            egui::Button::new(tl!(loc, "Screenshot to file")),
                        )
                        .clicked()
                    {
                        screenshot = true;
                        ui.close();
                    }
                    if ui.button(tl!(loc, "Chat panel")).clicked() {
                        self.show_chat = true;
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            !self.llm_busy(),
                            egui::Button::new(tl!(loc, "Summarize session (LLM)")),
                        )
                        .clicked()
                    {
                        summarize = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button(tl!(loc, "Command palette...")).clicked() {
                        self.show_palette = true;
                        ui.close();
                    }
                });
                ui.menu_button(tl!(loc, "Window"), |ui| {
                    let nav_label = if self.settings.nav_sidebar {
                        tl!(loc, "Navigation: use top button bar")
                    } else {
                        tl!(loc, "Navigation: use sidebar")
                    };
                    if ui
                        .add(egui::Button::new(nav_label).shortcut_text("Ctrl+B"))
                        .on_hover_text(crate::i18n::t(loc, NAV_TOGGLE_LABEL))
                        .clicked()
                    {
                        self.switch_nav();
                        ui.close();
                    }
                    if ui
                        .selectable_label(self.show_chat, tl!(loc, "Chat dock"))
                        .clicked()
                    {
                        self.show_chat = !self.show_chat;
                    }
                    if ui
                        .selectable_label(self.show_audit, tl!(loc, "Audit log"))
                        .clicked()
                    {
                        self.show_audit = !self.show_audit;
                    }
                });
                ui.menu_button(tl!(loc, "Language"), |ui| {
                    let current = self.settings.locale.trim().to_ascii_lowercase();
                    let auto = current.is_empty() || current == "auto";
                    if ui.radio(auto, tl!(loc, "Auto (system)")).clicked() {
                        self.set_locale("auto");
                        ui.close();
                    }
                    ui.separator();
                    for lang in crate::i18n::offered_here() {
                        if ui
                            .radio(!auto && current == lang.code(), lang.display_name())
                            .clicked()
                        {
                            self.set_locale(lang.code());
                            ui.close();
                        }
                    }
                    if !crate::i18n::cjk_available() {
                        ui.separator();
                        ui.weak(tl!(
                            loc,
                            "Japanese, Korean and Chinese appear when a CJK font is installed."
                        ));
                    }
                });
                ui.menu_button(tl!(loc, "Help"), |ui| {
                    use crate::help_center::{
                        help_item_hotkey, help_item_label, help_menu, HelpItem,
                    };
                    for item in help_menu() {
                        if item == HelpItem::Separator {
                            ui.separator();
                            continue;
                        }
                        let label = crate::i18n::t(loc, help_item_label(item));
                        let mut button = egui::Button::new(label);
                        if let Some(keys) = help_item_hotkey(item) {
                            button = button.shortcut_text(keys);
                        }
                        if ui.add(button).clicked() {
                            self.run_help_item(item);
                            ui.close();
                        }
                    }
                });
            });
        });
        if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if connect_selected {
            if let Some(id) = self.selected.clone() {
                self.request_connect(&id);
            } else {
                self.show_section(AppSection::Board);
            }
        }
        if copy_id {
            if let Some(id) = self.selected.clone() {
                ctx.copy_text(id);
            }
        }
        if screenshot {
            self.screenshot_to_file();
        }
        if summarize {
            self.summarize_session();
        }
    }

    /// The standard five help dialogs. Each one states facts; none triggers
    /// actions except Close.
    fn render_help_dialogs(&mut self, ctx: &egui::Context) {
        let skin = self.settings.skin();
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if esc {
            self.show_palette = false;
            self.show_shortcuts = false;
            self.show_licenses = false;
            self.show_about = false;
        }
        let loc = self.loc();
        self.help_center.show(ctx, &skin, loc);
        if self.show_palette {
            let entries = self.palette_entries();
            let shown = filter_palette(&entries, &self.palette_query);
            let mut run: Option<PaletteAction> = None;
            let mut open = true;
            egui::Window::new(tl!(loc, "Command Palette"))
                .id(egui::Id::new("dialog_command_palette"))
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(520.0)
                .min_width(480.0)
                .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0])
                .show(ctx, |ui| {
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut self.palette_query)
                            .hint_text("Type to filter, Enter runs the first match")
                            .desired_width(f32::INFINITY),
                    );
                    field.request_focus();
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        run = shown.first().map(|(_, a)| *a);
                    }
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(420.0)
                        .show(ui, |ui| {
                            if shown.is_empty() {
                                ui.label("Nothing matches.");
                            }
                            for (label, action) in &shown {
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 26.0],
                                        egui::Button::new(label.as_str()),
                                    )
                                    .clicked()
                                {
                                    run = Some(*action);
                                }
                            }
                        });
                });
            if !open {
                self.show_palette = false;
            }
            if let Some(action) = run {
                self.show_palette = false;
                self.run_palette(action);
            }
        }
        if self.show_shortcuts {
            let mut open = true;
            egui::Window::new(tl!(loc, "Keyboard Shortcuts"))
                .id(egui::Id::new("dialog_keyboard_shortcuts"))
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_size([600.0, 480.0])
                .min_size([560.0, 440.0])
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let caption = ui.label("Filter");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.shortcuts_query)
                                .hint_text("zoom, help, session")
                                .desired_width(260.0),
                        )
                        .labelled_by(caption.id);
                    });
                    ui.separator();
                    let rows = crate::help_center::filter_shortcuts(&self.shortcuts_query);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if rows.is_empty() {
                                ui.label("No shortcut matches.");
                            }
                            let mut group = "";
                            for row in rows {
                                if row.group != group {
                                    group = row.group;
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new(group)
                                            .size(17.0)
                                            .strong()
                                            .color(skin.accent),
                                    );
                                }
                                ui.horizontal_top(|ui| {
                                    ui.add_sized(
                                        [170.0, 20.0],
                                        egui::Label::new(
                                            egui::RichText::new(row.keys)
                                                .monospace()
                                                .color(skin.text),
                                        ),
                                    );
                                    ui.add(egui::Label::new(row.action).wrap());
                                });
                            }
                        });
                });
            if !open {
                self.show_shortcuts = false;
            }
        }
        if self.show_licenses {
            let mut open = true;
            egui::Window::new(tl!(loc, "Licenses & Notices"))
                .id(egui::Id::new("dialog_licenses"))
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_size([720.0, 520.0])
                .min_size([640.0, 480.0])
                .show(ctx, |ui| {
                    ui.label(
                        "TetherCraft is MIT OR Apache-2.0 (LICENSE-MIT, LICENSE-APACHE). Every dependency's licence is listed in ATTRIBUTION.md; cargo-deny enforces the allowlist in deny.toml.",
                    );
                    ui.separator();
                    egui::Grid::new("licenses_head")
                        .num_columns(3)
                        .min_col_width(150.0)
                        .show(ui, |ui| {
                            ui.strong("Component");
                            ui.strong("Licence");
                            ui.strong("Note");
                            ui.end_row();
                        });
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Grid::new("licenses_rows")
                                .num_columns(3)
                                .min_col_width(150.0)
                                .striped(true)
                                .show(ui, |ui| {
                                    for (name, licence, note) in LICENSE_ROWS {
                                        ui.label(*name);
                                        ui.label(*licence);
                                        ui.add(egui::Label::new(*note).wrap());
                                        ui.end_row();
                                    }
                                });
                        });
                });
            if !open {
                self.show_licenses = false;
            }
        }
        if self.show_about {
            let mut open = true;
            egui::Window::new(tl!(loc, "About TetherCraft"))
                .id(egui::Id::new("dialog_about"))
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(560.0)
                .min_width(480.0)
                .show(ctx, |ui| {
                    ui.label(
                        egui::RichText::new(format!("TetherCraft {}", env!("CARGO_PKG_VERSION")))
                            .size(22.0)
                            .strong()
                            .color(skin.accent),
                    );
                    ui.label("Remote desktop for your own PCs and the people you trust, written in Rust: native protocol, SPAKE2 login, pinned host keys, end-to-end encrypted sessions, permissions enforced on the host.");
                    ui.add_space(8.0);
                    let rows = [
                        ("Version", env!("CARGO_PKG_VERSION").to_string()),
                        ("Platform", format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)),
                        ("Licence", "MIT OR Apache-2.0".to_string()),
                        ("Unsafe code", "Only at the Windows API and C boundary (capture, codec, input, FFI); every block has a SAFETY comment".to_string()),
                        ("Address book", super::store_path()),
                        ("Window settings", UiSettings::path().display().to_string()),
                        ("Service config", r"%PROGRAMDATA%\TetherCraft\host.json".to_string()),
                        ("Source", "github.com/sandraschi/tethercraft".to_string()),
                    ];
                    egui::Grid::new("about_facts")
                        .num_columns(2)
                        .spacing([16.0, 6.0])
                        .show(ui, |ui| {
                            for (k, v) in rows {
                                ui.label(egui::RichText::new(k).color(skin.muted));
                                ui.add(egui::Label::new(v).wrap());
                                ui.end_row();
                            }
                        });
                });
            if !open {
                self.show_about = false;
            }
        }
    }

    fn paint_frame(&mut self, ctx: &egui::Context) {
        match &mut self.source {
            FrameSource::Synthetic => {
                let (meta, px) = tethercraft_capture::fake_frame(320, 200, self.frame_no);
                self.frame_no = self.frame_no.wrapping_add(1);
                self.show_rgba(ctx, meta.width as usize, meta.height as usize, &px);
            }
            FrameSource::Live(live) => {
                let mut latest: Option<(u32, u32, Vec<u8>)> = None;
                let mut dead = false;
                loop {
                    match live.frames.try_recv() {
                        Ok(f) => latest = Some(f),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            dead = true;
                            break;
                        }
                    }
                }
                if dead {
                    self.live_dead = true;
                }
                if let Some((w, h, px)) = latest {
                    self.last_remote = Some((w, h));
                    self.last_frame = Some((w, h, px.clone()));
                    self.show_rgba(ctx, w as usize, h as usize, &px);
                }
            }
        }
    }

    fn show_rgba(&mut self, ctx: &egui::Context, width: usize, height: usize, px: &[u8]) {
        match tethercraft_codec::to_egui_image(width, height, px) {
            Ok(img) => match &mut self.texture {
                Some(h) => h.set(img, egui::TextureOptions::NEAREST),
                None => {
                    self.texture =
                        Some(ctx.load_texture("frame", img, egui::TextureOptions::NEAREST));
                }
            },
            Err(_) => {
                self.decode_errors = self.decode_errors.saturating_add(1);
            }
        }
    }

    /// Map an egui key to a Windows virtual-key code for the host.
    pub fn vk_for_key(key: egui::Key) -> Option<u16> {
        use egui::Key as K;
        let vk: u32 = match key {
            K::ArrowDown => 0x28,
            K::ArrowLeft => 0x25,
            K::ArrowRight => 0x27,
            K::ArrowUp => 0x26,
            K::Enter => 0x0D,
            K::Escape => 0x1B,
            K::Tab => 0x09,
            K::Backspace => 0x08,
            K::Space => 0x20,
            K::Delete => 0x2E,
            K::Insert => 0x2D,
            K::Home => 0x24,
            K::End => 0x23,
            K::PageUp => 0x21,
            K::PageDown => 0x22,
            K::F1 => 0x70,
            K::F2 => 0x71,
            K::F3 => 0x72,
            K::F4 => 0x73,
            K::F5 => 0x74,
            K::F6 => 0x75,
            K::F7 => 0x76,
            K::F8 => 0x77,
            K::F9 => 0x78,
            K::F10 => 0x79,
            K::F11 => 0x7A,
            K::F12 => 0x7B,
            K::A => 0x41,
            K::B => 0x42,
            K::C => 0x43,
            K::D => 0x44,
            K::E => 0x45,
            K::F => 0x46,
            K::G => 0x47,
            K::H => 0x48,
            K::I => 0x49,
            K::J => 0x4A,
            K::K => 0x4B,
            K::L => 0x4C,
            K::M => 0x4D,
            K::N => 0x4E,
            K::O => 0x4F,
            K::P => 0x50,
            K::Q => 0x51,
            K::R => 0x52,
            K::S => 0x53,
            K::T => 0x54,
            K::U => 0x55,
            K::V => 0x56,
            K::W => 0x57,
            K::X => 0x58,
            K::Y => 0x59,
            K::Z => 0x5A,
            K::Num0 => 0x30,
            K::Num1 => 0x31,
            K::Num2 => 0x32,
            K::Num3 => 0x33,
            K::Num4 => 0x34,
            K::Num5 => 0x35,
            K::Num6 => 0x36,
            K::Num7 => 0x37,
            K::Num8 => 0x38,
            K::Num9 => 0x39,
            _ => return None,
        };
        Some(vk as u16)
    }

    /// Forward local pointer and keyboard state to the host. Only while a
    /// live, non-view-only session owns the frame.
    fn forward_input(&mut self, ctx: &egui::Context) {
        if self.annotate.is_active() {
            return;
        }
        let tx = match &mut self.source {
            FrameSource::Live(live) if !live.view_only => &live.input,
            _ => return,
        };
        let (rect, remote) = match (self.last_rect, self.last_remote) {
            (Some(r), Some(d)) => (r, d),
            _ => return,
        };
        match self.pointer_mode {
            crate::osk::PointerMode::Mouse => {
                if let Some(pos) = ctx.pointer_hover_pos() {
                    if rect.contains(pos) && rect.size().x > 0.0 && rect.size().y > 0.0 {
                        let fx = (pos.x - rect.min.x) / rect.size().x;
                        let fy = (pos.y - rect.min.y) / rect.size().y;
                        let rx = (fx * remote.0 as f32).round() as i32;
                        let ry = (fy * remote.1 as f32).round() as i32;
                        if self.last_sent_pos != Some((rx, ry)) {
                            self.last_sent_pos = Some((rx, ry));
                            let _ = tx.send(InputEvent::MouseMove { x: rx, y: ry });
                        }
                        if ctx.input(|i| i.pointer.primary_clicked()) {
                            let _ = tx.send(InputEvent::MouseClick { button: 0 });
                        }
                        if ctx.input(|i| i.pointer.secondary_clicked()) {
                            let _ = tx.send(InputEvent::MouseClick { button: 1 });
                        }
                        let scroll: egui::Vec2 = ctx.input(|i| i.raw_scroll_delta);
                        if scroll.length() > 0.5 {
                            let _ = tx.send(InputEvent::MouseScroll {
                                dx: scroll.x.round() as i32,
                                dy: scroll.y.round() as i32,
                            });
                        }
                    }
                }
            }
            crate::osk::PointerMode::Touch
            | crate::osk::PointerMode::Trackpad
            | crate::osk::PointerMode::RelMouse => {
                let evs = self
                    .pointer_state
                    .poll_canvas(ctx, self.pointer_mode, rect, remote);
                for ev in evs {
                    let _ = tx.send(ev);
                }
            }
        }
        for g in self.gamepad.poll_changes() {
            let _ = tx.send(InputEvent::Gamepad(g));
        }
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            if let egui::Event::Key { key, pressed, .. } = ev {
                if let Some(vk) = Self::vk_for_key(key) {
                    let _ = tx.send(InputEvent::Key {
                        code: u32::from(vk),
                        down: pressed,
                    });
                }
            }
        }
    }
}

impl eframe::App for ControllerUi {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let skin = self.settings.skin();
        apply_skin(ctx, skin);
        let (dz, reset_zoom) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            (i.zoom_delta(), ctrl && i.key_pressed(egui::Key::Num0))
        });
        // Session image zoom only. Scaling the whole egui context here used to
        // make side panels and board cards overlap, so UI scale is a separate
        // setting applied below.
        if self.section == AppSection::Session {
            if dz != 1.0 {
                self.zoom = clamp_zoom(self.zoom * dz);
            }
            if reset_zoom {
                self.zoom = 1.0;
            }
        }
        ctx.set_zoom_factor(self.settings.ui_scale.clamp(0.75, 1.5));

        // F11 toggles the distraction-free remote view; Esc leaves it.
        let f11 = ctx.input(|i| i.key_pressed(egui::Key::F11));
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if f11 && self.session_active {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        } else if esc && self.fullscreen {
            self.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }

        // R1 gate: modal, cannot be dismissed except by answering.
        if self.onboarding_open {
            let loc = self.loc();
            let waited = self
                .onboarding_opened_at
                .map(|t| t.elapsed() >= Duration::from_secs(ONBOARDING_WAIT_SECS))
                .unwrap_or(false);
            egui::Window::new(tl!(loc, "Did someone tell you to install this?"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tl!(
                        loc,
                        "Did someone call, email, text, or show a pop-up telling you to install TetherCraft?"
                    ));
                    ui.label(tl!(
                        loc,
                        "Microsoft, Apple, banks, and the police never call you to install remote software."
                    ));
                    if !waited {
                        let left = ONBOARDING_WAIT_SECS.saturating_sub(
                            self.onboarding_opened_at
                                .map(|t| t.elapsed().as_secs())
                                .unwrap_or(0),
                        );
                        ui.label(tlf!(
                            loc,
                            "Read this first. Buttons activate in {secs} s.",
                            "secs" => &left.to_string()
                        ));
                    }
                    ui.horizontal(|ui| {
                        let now = Utc::now();
                        if ui
                            .add_enabled(waited, egui::Button::new(tl!(loc, "Yes / not sure")))
                            .clicked()
                        {
                            self.answer_onboarding(true, now);
                        }
                        if ui
                            .add_enabled(waited, egui::Button::new(tl!(loc, "No")))
                            .clicked()
                        {
                            self.answer_onboarding(false, now);
                        }
                    });
                });
        }

        if !self.fullscreen {
            self.render_menu_bar(ctx);
        }

        if !self.fullscreen {
            if self.settings.nav_sidebar {
                // Sidebar navigation: the same entries as the top bar, stacked.
                egui::SidePanel::left("nav")
                    .resizable(false)
                    .exact_width(NAV_SIDEBAR_WIDTH)
                    .show(ctx, |ui| {
                        ui.add_space(6.0);
                        self.nav_entries(ui, true);
                        ui.separator();
                        self.nav_status(ui, true);
                    });
            } else {
                egui::TopBottomPanel::top("top").show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        self.nav_entries(ui, false);
                        ui.separator();
                        self.nav_status(ui, false);
                    });
                });
            }

            self.poll_dial_result(ctx);
            self.poll_tailnet(ctx);
            self.poll_llm(ctx);
            self.poll_llm_models(ctx);
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Comma)) {
                self.show_section(AppSection::Settings);
            }
            // Not while a text field has the keyboard: Ctrl+B there belongs to
            // the person typing.
            if !ctx.wants_keyboard_input()
                && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::B))
            {
                self.switch_nav();
            }
            // Help keys. Not on the Session tab: there every key goes to the
            // remote PC, which may need F1 or Ctrl+K itself.
            if self.section != AppSection::Session {
                // Read before ctx.input: calling back into ctx inside its input
                // closure locks the context twice and deadlocks.
                let typing = ctx.wants_keyboard_input();
                if let Some(item) = ctx.input(|i| help_hotkey(i, typing)) {
                    self.run_help_item(item);
                }
            }

            if self.outgoing_only {
                egui::TopBottomPanel::top("outgoing").show(ctx, |ui| {
                    ui.colored_label(
                        self.settings.skin().warn,
                        "Outgoing-only mode: incoming connections are disabled for 24 h. \
                     If someone is on the phone telling you what to do, hang up now.",
                    );
                });
            }

            let mut dismiss_tofu = false;
            if let Some(notice) = &self.tofu_notice {
                egui::TopBottomPanel::top("tofu_notice").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let key_short = &notice.key_hex[..notice.key_hex.len().min(12)];
                    ui.colored_label(
                        self.settings.skin().warn,
                        format!(
                            "FIRST CONTACT (TOFU): new host key ({key_short}...) pinned for {}. Verify these words out of band: {}",
                            notice.peer_id, notice.words
                        ),
                    );
                    if ui.small_button(tl!(self.loc(), "I verified the words (dismiss)")).clicked() {
                        dismiss_tofu = true;
                    }
                });
            });
            }
            if dismiss_tofu {
                self.tofu_notice = None;
            }
        }

        if self.show_chat && !self.fullscreen {
            egui::SidePanel::right("chat")
                .resizable(true)
                .default_width(260.0)
                .width_range(180.0..=420.0)
                .show(ctx, |ui| {
                    self.render_chat(ui);
                });
        }

        // Background drain: the user can browse the Board or Help while a
        // session runs; queued frames are dropped so the channel stays empty.
        self.drain_background_frames();

        let mut pick: Option<String> = None;
        let mut go = false;
        egui::CentralPanel::default().show(ctx, |ui| {
            // Procedural backdrop behind Board, Help and Settings -
            // never over the live stream. The chat dock paints its own panel.
            if !matches!(self.section, AppSection::Session) {
                let backdrop_skin = self.settings.skin();
                let kind = self.settings.backdrop();
                let intensity = self.settings.backdrop_intensity;
                paint_backdrop(
                    &ui.painter().clone(),
                    ui.max_rect(),
                    backdrop_skin,
                    kind,
                    intensity,
                );
            }
            match self.section {
                AppSection::Dashboard => {
                    let ctx = ui.ctx().clone();
                    self.render_dashboard(ui, &ctx);
                }
                AppSection::Tailnet => {
                    self.render_tailnet(ui);
                }
                AppSection::Logs => {
                    self.render_logs(ui);
                }
                AppSection::Tools => {
                    self.render_tools(ui);
                }
                AppSection::Settings => {
                    self.render_settings(ui);
                }
                AppSection::Session if self.session_active => {
                    self.drain_parked_tabs();
                    self.poll_live_events(ctx);
                    if !self.fullscreen {
                        self.render_session_tabs(ui);
                    }
                    self.render_hud(ctx);
                    self.paint_frame(ctx);
                    if let Some(tex) = &self.texture {
                        let size = tex.size_vec2() * self.zoom;
                        let resp = ui.image((tex.id(), size));
                        self.last_rect = Some(resp.rect);
                        if self.pointer_mode == crate::osk::PointerMode::Trackpad {
                            if let Some(remote) = self.last_remote {
                                self.pointer_state
                                    .paint_virtual_cursor(ui, resp.rect, remote);
                            }
                        }
                        self.annotate.poll_canvas(ctx, resp.rect);
                        self.annotate.paint(ui.painter(), resp.rect);
                        if !self.annotate.laser.is_empty() {
                            ctx.request_repaint();
                        }
                    }
                    if self.show_osk {
                        ui.separator();
                        let osk_loc = self.loc();
                        let osk_evs = self.osk.render(ui, self.pointer_mode, osk_loc);
                        if !osk_evs.is_empty() {
                            if let FrameSource::Live(live) = &self.source {
                                if !live.view_only {
                                    for ev in osk_evs {
                                        let _ = live.input.send(ev);
                                    }
                                }
                            }
                        }
                    }
                    if self.show_terminal {
                        ui.separator();
                        let mut term_send: Option<Vec<u8>> = None;
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.strong("Remote Terminal (ConPTY)");
                                if ui.small_button("Ctrl+C").clicked() {
                                    term_send = Some(vec![0x03]);
                                }
                                if ui.small_button("Clear").clicked() {
                                    self.term_buf.clear();
                                }
                            });
                            egui::ScrollArea::vertical()
                                .id_salt("remote_conpty_scroll")
                                .max_height(180.0)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&self.term_buf).monospace(),
                                        )
                                        .selectable(true),
                                    );
                                });
                            ui.horizontal(|ui| {
                                let resp = ui.add_sized(
                                    [ui.available_width() - 60.0, 22.0],
                                    egui::TextEdit::singleline(&mut self.term_input)
                                        .font(egui::TextStyle::Monospace)
                                        .hint_text("Type command and press Enter..."),
                                );
                                let send_clicked = ui.small_button("Send").clicked();
                                if (resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                    || send_clicked
                                {
                                    let mut line = std::mem::take(&mut self.term_input);
                                    line.push_str("\r\n");
                                    term_send = Some(line.into_bytes());
                                    resp.request_focus();
                                }
                            });
                        });
                        if let Some(bytes) = term_send {
                            if let FrameSource::Live(live) = &self.source {
                                let _ = live.cmd.send(LiveCmd::TermSend(bytes));
                            }
                        }
                    }
                    if self.decode_errors > 0 {
                        ui.label(format!("decode errors: {}", self.decode_errors));
                    }
                    if self.live_dead {
                        ui.colored_label(
                            self.settings.skin().warn,
                            "Remote stream ended. Press End session, then Connect again.",
                        );
                    }
                    self.forward_input(ctx);
                }
                AppSection::Session => {
                    ui.label("No active session yet.");
                    ui.label("Pick a peer card and press Connect, or run:");
                    ui.monospace("tethercraft connect <peer> [--headless out.ppm]");
                }
                AppSection::Board => {
                    // Peer kanban: Ready / First contact / Needs address
                    // columns, cards sorted by name, peer tools on top.
                    let board_ctx = ui.ctx().clone();
                    self.render_board_toolbar(ui, &board_ctx);
                    let loc = self.loc();
                    let skin = self.settings.skin();
                    let card_style = self.settings.card_style();
                    let opacity = self.settings.card_opacity.clamp(0.5, 1.0);
                    let mut card_fill = skin.panel;
                    card_fill = egui::Color32::from_rgba_unmultiplied(
                        card_fill.r(),
                        card_fill.g(),
                        card_fill.b(),
                        (255.0 * opacity) as u8,
                    );
                    let mut connect_id: Option<String> = None;
                    let selected = self.selected.clone();
                    let empty_book = self.board.cards.is_empty();
                    // Three columns side by side when they fit, else the three
                    // groups stacked in one full-width column that scrolls.
                    // Squeezed columns let cards overlap; ui.columns also
                    // debug-asserts on a negative share, so one column keeps
                    // a floor width and clips below it.
                    let spacing = ui.spacing().item_spacing.x;
                    let stacked = board_columns(ui.available_width(), spacing) == 1;
                    let ncols = if stacked { 1 } else { BoardCol::ALL.len() };
                    let inner_max_h = if stacked { f32::INFINITY } else { 420.0 };
                    ui.set_min_width(BOARD_COLUMN_MIN);
                    let mut draw_board = |ui: &mut egui::Ui| {
                        ui.columns(ncols, |cols| {
                            for (i, col) in BoardCol::ALL.iter().enumerate() {
                                let slot = if stacked { 0 } else { i };
                                let cards = self.board.visible_in(*col);
                                let count = self.board.count_in(*col);
                                // Transparent container: the procedural backdrop
                                // behind the board must stay visible. Only the
                                // cards themselves get an opaque fill.
                                egui::Frame::group(cols[slot].style())
                                    .fill(egui::Color32::TRANSPARENT)
                                    .show(&mut cols[slot], |ui| {
                                        ui.set_width(ui.available_width().max(0.0));
                                        ui.horizontal(|ui| {
                                            ui.strong(crate::i18n::t(loc, col.title()));
                                            ui.small(format!("({count})"));
                                        });
                                        // Same height for every hint, one line or
                                        // two, so the cards line up across columns.
                                        let hint_h = 2.0
                                            * ui.text_style_height(&egui::TextStyle::Small)
                                            + ui.spacing().item_spacing.y;
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(ui.available_width().max(0.0), hint_h),
                                            egui::Layout::top_down(egui::Align::Min),
                                            |ui| {
                                                ui.set_min_height(hint_h);
                                                ui.small(crate::i18n::t(loc, col.hint()));
                                            },
                                        );
                                        ui.separator();
                                        egui::ScrollArea::vertical()
                                            .id_salt(format!("board_col_{i}"))
                                            .max_height(inner_max_h)
                                            .show(ui, |ui| {
                                                for peer in cards {
                                                    let is_sel = selected.as_deref()
                                                        == Some(peer.id.as_str());
                                                    let dot = if peer.has_key {
                                                        skin.ok
                                                    } else {
                                                        skin.warn
                                                    };
                                                    let base_stroke = if is_sel {
                                                        egui::Stroke::new(2.0_f32, skin.accent)
                                                    } else {
                                                        ui.style()
                                                            .visuals
                                                            .widgets
                                                            .noninteractive
                                                            .bg_stroke
                                                    };
                                                    let mut show_body = |ui: &mut egui::Ui| {
                                                        ui.set_min_size(egui::vec2(170.0, 132.0));
                                                        ui.horizontal(|ui| {
                                                            status_dot(ui, dot);
                                                            if peer.favorite {
                                                                ui.colored_label(
                                                                    skin.warn,
                                                                    egui::RichText::new("*")
                                                                        .strong(),
                                                                );
                                                            }
                                                            ui.strong(peer.display_name());
                                                        });
                                                        ui.monospace(&peer.id);
                                                        ui.small(peer.addr.clone().unwrap_or_else(
                                                            || tl!(loc, "no address yet"),
                                                        ));
                                                        // The tier value is the stored identifier
                                                        // (stranger, trusted_helper), not translated.
                                                        ui.small(tlf!(loc, "tier: {tier}", "tier" => peer.tier));
                                                        if !peer.tags.is_empty() {
                                                            ui.small(tlf!(
                                                                loc,
                                                                "tags: {tags}",
                                                                "tags" => peer.tags
                                                            ));
                                                        }
                                                        ui.small(if peer.has_key {
                                                            tl!(loc, "key pinned")
                                                        } else {
                                                            tl!(loc, "first contact: verify words")
                                                        });
                                                        ui.horizontal(|ui| {
                                                            if ui.small_button(tl!(loc, "Connect")).clicked()
                                                            {
                                                                pick = Some(peer.id.clone());
                                                                go = true;
                                                            }
                                                            if ui
                                                                .small_button(tl!(loc, "Copy ID"))
                                                                .clicked()
                                                            {
                                                                connect_id = Some(peer.id.clone());
                                                            }
                                                        });
                                                    };
                                                    let frame_resp = match card_style {
                                                    CardStyle::Shadow => {
                                                        egui::Frame::group(ui.style())
                                                            .fill(card_fill)
                                                            .stroke(base_stroke)
                                                            .shadow(egui::Shadow {
                                                                offset: [0, 6],
                                                                blur: 14,
                                                                spread: 0,
                                                                color:
                                                                    egui::Color32::from_black_alpha(
                                                                        150,
                                                                    ),
                                                            })
                                                            .show(ui, |ui| {
                                                                show_body(ui);
                                                            })
                                                    }
                                                    CardStyle::Glow => egui::Frame::group(
                                                        ui.style(),
                                                    )
                                                    .fill(card_fill)
                                                    .stroke(egui::Stroke::new(1.5_f32, skin.accent))
                                                    .shadow(egui::Shadow {
                                                        offset: [0, 0],
                                                        blur: 22,
                                                        spread: 2,
                                                        color:
                                                            egui::Color32::from_rgba_unmultiplied(
                                                                skin.accent.r(),
                                                                skin.accent.g(),
                                                                skin.accent.b(),
                                                                110,
                                                            ),
                                                    })
                                                    .show(ui, |ui| {
                                                        show_body(ui);
                                                    }),
                                                    CardStyle::DoubleFrame => {
                                                        let outer = egui::Frame::group(ui.style())
                                                            .fill(card_fill)
                                                            .stroke(egui::Stroke::new(
                                                                2.0_f32,
                                                                skin.accent,
                                                            ))
                                                            .inner_margin(4.0_f32)
                                                            .show(ui, |ui| {
                                                                egui::Frame::group(ui.style())
                                                                    .fill(card_fill)
                                                                    .stroke(egui::Stroke::new(
                                                                        1.0_f32, skin.muted,
                                                                    ))
                                                                    .show(ui, |ui| {
                                                                        show_body(ui);
                                                                    })
                                                            });
                                                        outer.inner
                                                    }
                                                    _ => egui::Frame::group(ui.style())
                                                        .fill(card_fill)
                                                        .stroke(base_stroke)
                                                        .show(ui, |ui| {
                                                            show_body(ui);
                                                        }),
                                                };
                                                    let mut resp = frame_resp
                                                        .response
                                                        .interact(egui::Sense::click());
                                                    if card_style == CardStyle::Bracket {
                                                        let r = resp.rect;
                                                        let bar_w = 5.0;
                                                        let elbow = 22.0;
                                                        let bar =
                                                            egui::Color32::from_rgba_unmultiplied(
                                                                skin.accent.r(),
                                                                skin.accent.g(),
                                                                skin.accent.b(),
                                                                230,
                                                            );
                                                        ui.painter().rect_filled(
                                                            egui::Rect::from_min_max(
                                                                egui::Pos2::new(r.min.x, r.min.y),
                                                                egui::Pos2::new(
                                                                    r.min.x + bar_w,
                                                                    r.max.y,
                                                                ),
                                                            ),
                                                            1.0_f32,
                                                            bar,
                                                        );
                                                        ui.painter().rect_filled(
                                                            egui::Rect::from_min_max(
                                                                egui::Pos2::new(r.min.x, r.min.y),
                                                                egui::Pos2::new(
                                                                    (r.min.x + elbow).min(r.max.x),
                                                                    r.min.y + bar_w,
                                                                ),
                                                            ),
                                                            1.0_f32,
                                                            bar,
                                                        );
                                                        resp = resp.interact(egui::Sense::click());
                                                    }
                                                    if resp.clicked() {
                                                        pick = Some(peer.id.clone());
                                                    }
                                                    if resp.double_clicked() {
                                                        pick = Some(peer.id.clone());
                                                        go = true;
                                                    }
                                                }
                                            });
                                    });
                            }
                        });
                    };
                    if stacked {
                        egui::ScrollArea::vertical()
                            .id_salt("board_stacked")
                            .auto_shrink([false, false])
                            .show(ui, |ui| draw_board(ui));
                    } else {
                        draw_board(ui);
                    }
                    if let Some(id) = connect_id {
                        ui.ctx().copy_text(id);
                    }
                    if empty_book {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(tl!(self.loc(), "No PCs here yet.")).size(16.0),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(tl!(self.loc(), "Search the network")).clicked() {
                                self.start_lan_scan(ctx);
                            }
                            if ui.button(tl!(self.loc(), "Add a PC")).clicked() {
                                self.open_add_peer_modal();
                            }
                        });
                    }
                }
            }
        });
        if let Some(id) = pick {
            self.select(&id);
        }
        if go {
            if let Some(id) = self.selected.clone() {
                self.request_connect(&id);
            }
        }
        self.render_welcome(ctx);
        self.render_help_dialogs(ctx);
        self.render_dial_modal(ctx);
        self.render_peer_modal(ctx);
        if self.show_file_transfer && self.session_active {
            let mut open = self.show_file_transfer;
            let files_loc = self.loc();
            let actions = self.file_mgr.render(ctx, &mut open, files_loc);
            self.show_file_transfer = open;
            if let FrameSource::Live(live) = &self.source {
                for act in actions {
                    let cmd = match act {
                        FileUiAction::ListRemote(d) => LiveCmd::FileList(d),
                        FileUiAction::Download { remote, local_dest } => {
                            LiveCmd::FileDownload { remote, local_dest }
                        }
                        FileUiAction::ResumeDownload { remote, local_dest } => {
                            LiveCmd::FileDownloadResume { remote, local_dest }
                        }
                        FileUiAction::Upload { local_src, remote } => {
                            LiveCmd::FileUpload { local_src, remote }
                        }
                        FileUiAction::ResumeUpload {
                            local_src,
                            remote,
                            offset,
                        } => LiveCmd::FileUploadResume {
                            local_src,
                            remote,
                            offset,
                        },
                        FileUiAction::CancelTransfer => {
                            live.cancel_transfer.store(true, Ordering::Relaxed);
                            LiveCmd::CancelTransfer
                        }
                        FileUiAction::Mkdir(p) => LiveCmd::FileMkdir(p),
                        FileUiAction::Delete(p) => LiveCmd::FileDelete(p),
                    };
                    let _ = live.cmd.send(cmd);
                }
            }
        }

        if self.show_audit {
            egui::TopBottomPanel::bottom("audit").show(ctx, |ui| {
                ui.collapsing("Audit", |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(120.0)
                        .show(ui, |ui| {
                            for line in &self.audit {
                                ui.monospace(line);
                            }
                        });
                });
            });
        }

        ctx.request_repaint();
    }
}

/// Persisted R1 answer. Tiny line format, no new dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnboardingMarker {
    pub answered: bool,
    pub flagged: bool,
    pub until: Option<DateTime<Utc>>,
}

impl OnboardingMarker {
    pub fn active(&self, now: DateTime<Utc>) -> bool {
        match self.until {
            Some(u) => now < u,
            None => false,
        }
    }
}

pub fn render_marker(m: &OnboardingMarker) -> String {
    let until = match m.until {
        Some(u) => u.to_rfc3339(),
        None => "-".to_string(),
    };
    format!(
        "answered={a}\nflagged={f}\nuntil={until}\n",
        a = if m.answered { 1 } else { 0 },
        f = if m.flagged { 1 } else { 0 },
    )
}

pub fn parse_marker(text: &str) -> Option<OnboardingMarker> {
    let mut answered = false;
    let mut flagged = false;
    let mut until: Option<DateTime<Utc>> = None;
    for line in text.lines() {
        let (k, v) = line.split_once('=')?;
        match k.trim() {
            "answered" => answered = v.trim() == "1",
            "flagged" => flagged = v.trim() == "1",
            "until" => {
                if v.trim() != "-" {
                    match v.trim().parse::<DateTime<Utc>>() {
                        Ok(u) => until = Some(u),
                        Err(_) => return None,
                    }
                }
            }
            _ => return None,
        }
    }
    Some(OnboardingMarker {
        answered,
        flagged,
        until,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_clamps() {
        assert!(clamp_zoom(0.1) == 0.25);
        assert!(clamp_zoom(1.0) == 1.0);
        assert!(clamp_zoom(9.0) == 4.0);
    }

    fn card(id: &str) -> PeerCard {
        PeerCard {
            id: id.to_string(),
            alias: String::new(),
            addr: None,
            has_key: false,
            tier: "stranger".to_string(),
            tags: String::new(),
            favorite: false,
        }
    }

    #[test]
    fn select_start_end() {
        let mut ui = ControllerUi::new(vec![card("p1")], false, false, None);
        ui.start_session();
        assert!(!ui.session_active);
        ui.select("p1");
        ui.start_session();
        assert!(ui.session_active);
        assert!(ui.recording);
        ui.end_session();
        assert!(!ui.session_active);
        assert!(!ui.recording);
    }

    #[test]
    fn onboarding_blocks_session_start() {
        let mut ui = ControllerUi::new(vec![card("p1")], false, true, None);
        assert!(ui.onboarding_open);
        ui.select("p1");
        ui.start_session();
        assert!(!ui.session_active);
        ui.answer_onboarding(false, Utc::now());
        assert!(!ui.onboarding_open);
        ui.start_session();
        assert!(ui.session_active);
    }

    #[test]
    fn agent_badges_render_none_or_names() {
        assert_eq!(agent_badges(&[]), "none");
        assert_eq!(
            agent_badges(&["agy".to_string(), "opencode".to_string()]),
            "agy, opencode"
        );
    }

    #[test]
    fn dashboard_thumb_validates_frame_size() {
        let ctx = egui::Context::default();
        assert!(ControllerUi::upload_thumb(&ctx, &(0, 0, Vec::new())).is_none());
        assert!(ControllerUi::upload_thumb(&ctx, &(2, 2, vec![0u8; 8])).is_none());
        assert!(ControllerUi::upload_thumb(&ctx, &(2, 2, vec![0u8; 16])).is_some());
    }

    #[test]
    fn tailnet_peer_ids_are_stable_and_safe() {
        assert_eq!(sanitize_peer_id("Win11-VM", "100.1.2.3"), "win11-vm");
        assert_eq!(sanitize_peer_id("  Desk Top  ", "100.1.2.3"), "desk-top");
        assert_eq!(sanitize_peer_id("", "100.1.2.3"), "tailnet-100-1-2-3");
        assert_eq!(sanitize_peer_id("   ", "fd7a::1"), "tailnet-fd7a-1");
    }

    #[test]
    fn marker_roundtrip_and_expiry() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap_or(DateTime::<Utc>::MIN_UTC);
        let m = OnboardingMarker {
            answered: true,
            flagged: true,
            until: Some(now + chrono::Duration::hours(1)),
        };
        let back = parse_marker(&render_marker(&m));
        assert!(back == Some(m.clone()));
        assert!(m.active(now));
        assert!(!m.active(now + chrono::Duration::hours(25)));
        let plain = OnboardingMarker {
            answered: true,
            flagged: false,
            until: None,
        };
        assert!(!plain.active(now));
        assert!(parse_marker("junk").is_none());
    }

    #[test]
    fn vk_mapping_is_stable() {
        assert!(ControllerUi::vk_for_key(egui::Key::A) == Some(0x41));
        assert!(ControllerUi::vk_for_key(egui::Key::Enter) == Some(0x0D));
        assert!(ControllerUi::vk_for_key(egui::Key::F5) == Some(0x74));
        assert!(ControllerUi::vk_for_key(egui::Key::Num9) == Some(0x39));
    }

    #[test]
    fn board_search_filters() {
        let mut wired = PeerCard {
            id: "goliath".to_string(),
            alias: "Goliath".to_string(),
            addr: Some("127.0.0.1:21120".to_string()),
            has_key: true,
            tier: "trusted_helper".to_string(),
            tags: "homelab, gpu".to_string(),
            favorite: true,
        };
        assert!(wired.matches(""));
        assert!(wired.matches("gol"));
        assert!(wired.matches("127.0.0"));
        assert!(wired.matches("trusted"));
        assert!(wired.matches("homelab"));
        assert!(!wired.matches("zebra"));
        wired.alias = String::new();
        assert!(wired.display_name() == "goliath");
    }

    #[test]
    fn sections_gate_session_tab() {
        let mut ui = ControllerUi::new(vec![card("p1")], false, false, None);
        assert!(ui.section == AppSection::Board);
        ui.show_section(AppSection::Session);
        assert!(ui.section == AppSection::Board);
        ui.show_section(AppSection::Settings);
        assert!(ui.section == AppSection::Settings);
        ui.select("p1");
        ui.start_session();
        assert!(ui.section == AppSection::Session);
        ui.end_session();
        assert!(ui.section == AppSection::Board);
    }

    #[test]
    fn dialog_defaults_and_screenshot_names() {
        let ui = ControllerUi::new(Vec::new(), false, false, None);
        assert!(!ui.show_palette);
        assert!(!ui.show_shortcuts);
        assert!(!ui.help_center.open);
        assert!(!ui.show_licenses);
        assert!(!ui.show_about);
        assert!(ui.show_audit);
        assert!(ControllerUi::screenshot_name(1) == "tether-shot-1.ppm");
        assert!(ControllerUi::screenshot_name(42) == "tether-shot-42.ppm");
    }

    #[test]
    fn chat_receipt_marks_the_oldest_unconfirmed_line() {
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        ui.note_chat_sent("first");
        ui.note_chat_sent("second");
        assert!(ui.chat_log == vec!["you: first".to_string(), "you: second".to_string()]);
        ui.on_chat_ack(true);
        assert!(ui.chat_log[0] == "you: first  [delivered]");
        assert!(ui.chat_log[1] == "you: second");
        ui.on_chat_ack(true);
        assert!(ui.chat_log[1] == "you: second  [delivered]");
        // A stray receipt changes nothing.
        ui.on_chat_ack(true);
        assert!(ui.chat_log.len() == 2);
    }

    #[test]
    fn chat_receipt_from_a_host_without_a_panel_says_so_once() {
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        ui.note_chat_sent("anyone there");
        ui.on_chat_ack(false);
        assert!(ui.chat_log[0] == "you: anyone there  [delivered]");
        assert!(ui.chat_log.len() == 2);
        assert!(ui.chat_log[1].contains("no host panel"));
        ui.note_chat_sent("hello");
        ui.on_chat_ack(false);
        let notices = ui
            .chat_log
            .iter()
            .filter(|l| l.contains("no host panel"))
            .count();
        assert!(notices == 1);
    }

    /// Sandra, 2026-12-13: no "Peers sidebar"; Ctrl+B switches the section
    /// navigation between a top button bar and a left sidebar.
    #[test]
    fn ctrl_b_switches_navigation_between_top_bar_and_sidebar() {
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        let start = ui.settings.nav_sidebar;
        ui.toggle_nav();
        assert_ne!(ui.settings.nav_sidebar, start, "one press switches");
        ui.toggle_nav();
        assert_eq!(
            ui.settings.nav_sidebar, start,
            "a second press switches back"
        );
        assert!(NAV_TOGGLE_LABEL.contains("Ctrl+B"), "{NAV_TOGGLE_LABEL}");
        assert!(!NAV_TOGGLE_LABEL.contains("Peers"), "{NAV_TOGGLE_LABEL}");
    }

    /// Help is the standard Help menu and Help Center, not a page of its own.
    #[test]
    fn help_is_the_help_center_not_a_page() {
        assert!(
            AppSection::ALL.iter().all(|s| s.title() != "Help"),
            "a Help section page is back"
        );
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        ui.open_help_from_nav();
        assert!(
            ui.help_center.open,
            "the navigation Help entry opens the Help Center"
        );
    }

    fn peer(id: &str, addr: Option<&str>, has_key: bool) -> PeerCard {
        PeerCard {
            id: id.to_string(),
            alias: String::new(),
            addr: addr.map(str::to_string),
            has_key,
            tier: "stranger".to_string(),
            tags: String::new(),
            favorite: false,
        }
    }

    #[test]
    fn dashboard_kpis_describe_an_idle_window_truthfully() {
        let ui = ControllerUi::new(
            vec![
                peer("desk", Some("10.0.0.5:21120"), true),
                peer("new", Some("10.0.0.6:21120"), false),
                peer("nowhere", None, false),
            ],
            false,
            false,
            None,
        );
        let k = ui.dashboard_kpis();
        assert!(k.peers == 3);
        assert!(k.peers_ready == 1);
        // No session is open: the old header claimed one.
        assert!(k.sessions == 0);
        assert!(k.agents_running == 0);
        // Tailnet was never scanned: unknown, not zero.
        assert!(k.tailnet_open.is_none());
        assert!(k.hosting == HostingKpi::Allowed);
    }

    #[test]
    fn dashboard_kpis_follow_tailnet_and_the_safety_gate() {
        let mut ui = ControllerUi::new(Vec::new(), true, false, None);
        ui.tailnet.scanned_once = true;
        for (host, state) in [("a", "open"), ("b", "closed"), ("c", "open")] {
            ui.tailnet.peers.push(crate::tailnet::TailPeer {
                host: host.to_string(),
                dns_name: String::new(),
                ip: String::new(),
                online: true,
                os: String::new(),
                tethercraft: state.to_string(),
            });
        }
        let k = ui.dashboard_kpis();
        assert!(k.tailnet_open == Some(2));
        assert!(k.hosting == HostingKpi::OutgoingOnly);
        let unanswered = ControllerUi::new(Vec::new(), false, true, None);
        assert!(unanswered.dashboard_kpis().hosting == HostingKpi::QuestionOpen);
    }

    #[test]
    fn dashboard_cards_wrap_instead_of_running_off_the_edge() {
        // 808 points is the Dashboard width at 1280 with sidebar and chat open:
        // five 176-point cards do not fit in one row there.
        assert!(dashboard_cards_per_row(808.0, 176.0, 8.0, 5) == 4);
        assert!(dashboard_cards_per_row(2000.0, 176.0, 8.0, 5) == 5);
        assert!(dashboard_cards_per_row(100.0, 176.0, 8.0, 5) == 1);
        assert!(dashboard_cards_per_row(f32::NAN, 176.0, 8.0, 5) == 1);
        assert!(dashboard_cards_per_row(808.0, 176.0, 8.0, 0) == 1);
    }

    #[test]
    fn board_stacks_its_columns_when_three_do_not_fit() {
        // Sandra's report: at 640 px the three columns got about 135 px each
        // and the 170 px cards spilled over the next column.
        let three = 3.0 * BOARD_COLUMN_MIN + 2.0 * 8.0;
        assert_eq!(board_columns(three, 8.0), 3);
        assert_eq!(board_columns(1600.0, 8.0), 3);
        assert_eq!(board_columns(three - 1.0, 8.0), 1);
        assert_eq!(board_columns(420.0, 8.0), 1, "640 px window with sidebar");
        assert_eq!(board_columns(0.0, 8.0), 1);
        assert_eq!(board_columns(f32::NAN, 8.0), 1);
    }

    #[test]
    fn logs_and_tools_are_sections_of_their_own() {
        assert!(AppSection::ALL.contains(&AppSection::Logs));
        assert!(AppSection::ALL.contains(&AppSection::Tools));
        assert!(AppSection::Logs.title() == "Logs");
        assert!(AppSection::Tools.title() == "Tools");
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        ui.show_section(AppSection::Logs);
        assert!(ui.section == AppSection::Logs);
        ui.show_section(AppSection::Tools);
        assert!(ui.section == AppSection::Tools);
    }

    #[test]
    fn chat_dock_starts_closed_and_opens_when_the_host_writes() {
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        assert!(!ui.show_chat);
        ui.on_chat_received("hello");
        assert!(ui.show_chat);
        assert!(ui.chat_log.last().is_some_and(|l| l == "remote: hello"));
    }

    #[test]
    fn audit_lines_carry_a_clock_time() {
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        ui.push_audit("chat sent");
        let line = ui.audit[0].clone();
        assert!(line.ends_with(" chat sent"), "got: {line}");
        let stamp: Vec<char> = line.chars().take(8).collect();
        assert!(
            stamp.len() == 8 && stamp[2] == ':' && stamp[5] == ':',
            "got: {line}"
        );
        assert!(stamp.iter().filter(|c| c.is_ascii_digit()).count() == 6);
    }

    #[test]
    fn help_menu_items_open_the_right_dialog_or_tab() {
        use crate::help_center::{HelpItem, HelpTab};
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        assert!(!ui.help_center.open);
        ui.run_help_item(HelpItem::Tab(HelpTab::Pitfalls));
        assert!(ui.help_center.open && ui.help_center.tab == HelpTab::Pitfalls);
        ui.run_help_item(HelpItem::Tab(HelpTab::Docs));
        assert!(ui.help_center.tab == HelpTab::Docs);
        ui.run_help_item(HelpItem::CommandPalette);
        assert!(ui.show_palette);
        ui.run_help_item(HelpItem::KeyboardShortcuts);
        assert!(ui.show_shortcuts);
        ui.run_help_item(HelpItem::Licenses);
        assert!(ui.show_licenses);
        ui.run_help_item(HelpItem::About);
        assert!(ui.show_about);
    }

    #[test]
    fn set_skin_switches_known_skins_only() {
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        ui.set_skin("Daylight Booth");
        assert!(ui.settings.skin == "Daylight Booth");
        ui.set_skin("No Such Skin");
        assert!(ui.settings.skin == "Daylight Booth");
    }

    #[test]
    fn audit_bounded() {
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        for _ in 0..250 {
            ui.push_audit("x");
        }
        assert!(ui.audit.len() == 200);
    }

    #[test]
    fn request_connect_opens_dial_prompt_and_guards_unaddressed() {
        let mut ui = ControllerUi::new(
            vec![
                PeerCard {
                    id: "desk".to_string(),
                    alias: "Desk".to_string(),
                    addr: Some("127.0.0.1:21120".to_string()),
                    has_key: true,
                    tier: "managed".to_string(),
                    tags: String::new(),
                    favorite: false,
                },
                card("no-addr"),
            ],
            false,
            false,
            None,
        );
        ui.pinned_keys.insert("desk".to_string(), [5u8; 32]);
        ui.request_connect("no-addr");
        assert!(ui.dial_prompt.is_none());
        ui.request_connect("desk");
        assert!(ui.dial_prompt.is_some());
        if let Some(p) = &ui.dial_prompt {
            assert!(p.addr == "127.0.0.1:21120");
            assert!(p.expected_key == Some([5u8; 32]));
        }
        // Ending a session clears any lingering TOFU notice.
        ui.tofu_notice = Some(TofuNotice {
            peer_id: "desk".to_string(),
            words: "alpha bravo".to_string(),
            key_hex: "00".to_string(),
        });
        ui.end_session();
        assert!(ui.tofu_notice.is_none());
    }

    #[test]
    fn peer_modal_adds_edits_promotes_and_removes_cards() {
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        ui.open_add_peer_modal();
        if let Some(m) = ui.peer_modal.as_mut() {
            m.id = "goliath".to_string();
            m.alias = "Goliath".to_string();
            m.addr = "10.0.0.5:21120".to_string();
            m.key_hex = "bad-key".to_string();
        }
        // Invalid key must fail validation and keep modal open.
        assert!(!ui.save_peer_modal());
        assert!(ui.peer_modal.is_some());
        if let Some(m) = ui.peer_modal.as_mut() {
            m.key_hex = "ab".repeat(32);
        }
        assert!(ui.save_peer_modal());
        assert!(ui.peer_modal.is_none());
        assert!(ui.board.cards.len() == 1);
        assert!(ui.board.cards[0].has_key);
        assert!(ui.board.cards[0].tier == "stranger");

        ui.step_peer_tier("goliath", true);
        assert!(ui.board.cards[0].tier == "trusted_helper");
        ui.step_peer_tier("goliath", true);
        assert!(ui.board.cards[0].tier == "managed");
        ui.step_peer_tier("goliath", false);
        assert!(ui.board.cards[0].tier == "trusted_helper");

        ui.open_edit_peer_modal("goliath");
        if let Some(m) = ui.peer_modal.as_mut() {
            m.alias = "Goliath-4090".to_string();
        }
        assert!(ui.save_peer_modal());
        assert!(ui.board.cards[0].alias == "Goliath-4090");

        ui.remove_peer_card("goliath");
        assert!(ui.board.cards.is_empty());
        assert!(ui.selected.is_none());
    }

    #[test]
    fn strip_ansi_removes_vt_codes() {
        let raw = "\x1b[1t\x1b[32mhello\x1b[0m\r\n\x1b]0;cmd.exe\x07world";
        assert_eq!(strip_ansi(raw), "hello\nworld");
    }

    #[test]
    fn multi_session_tabs_park_switch_and_close() {
        let mut ui = ControllerUi::new(Vec::new(), false, false, None);
        ui.session_active = true;
        ui.active_session_label = "Goliath".to_string();
        ui.term_buf = "goliath-term".to_string();
        ui.quality_preset = QualityPreset::Best;

        ui.park_active_session();
        assert_eq!(ui.parked_sessions.len(), 1);
        assert_eq!(ui.parked_sessions[0].label, "Goliath");

        ui.active_session_label = "Laptop".to_string();
        ui.term_buf = "laptop-term".to_string();
        ui.quality_preset = QualityPreset::Low;

        ui.switch_to_parked(0);
        assert_eq!(ui.active_session_label, "Goliath");
        assert_eq!(ui.term_buf, "goliath-term");
        assert_eq!(ui.quality_preset, QualityPreset::Best);
        assert_eq!(ui.parked_sessions.len(), 1);
        assert_eq!(ui.parked_sessions[0].label, "Laptop");

        // Ending active tab promotes Laptop instead of kicking back to Board.
        ui.end_session();
        assert!(ui.session_active);
        assert_eq!(ui.active_session_label, "Laptop");
        assert!(ui.parked_sessions.is_empty());

        // Ending the last tab returns to Board.
        ui.end_session();
        assert!(!ui.session_active);
        assert!(ui.section == AppSection::Board);
    }
}
