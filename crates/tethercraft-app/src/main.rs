//! tethercraft CLI: status, id, peers, peer-info, connect, screenshot, book, audit, wake.
//! Every verb supports --json. Passwords never go on the command line.

use clap::{Parser, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tethercraft_core::TetherError;
use tethercraft_net::{fingerprint_hex, fingerprint_words, public_key_bytes};

/// English-as-key translation: `tl!(loc, "Text")` is the locale's text, or
/// the English when no row exists. Defined before the `mod` lines because
/// macro_rules scope is textual. A key from a variable (a section title, a
/// table row) calls `i18n::t` directly.
macro_rules! tl {
    ($loc:expr, $key:literal) => {
        $crate::i18n::t($loc, $key)
    };
}

/// `tlf!(loc, "{n} of {total} shown", "n" => a, "total" => b)` fills
/// placeholders after translating, so word order can change per language.
macro_rules! tlf {
    ($loc:expr, $key:literal, $($name:literal => $val:expr),+ $(,)?) => {
        $crate::i18n::fmt(
            &$crate::i18n::t($loc, $key),
            &[$(($name, &$val.to_string())),+],
        )
    };
}

/// `tln!(loc, "{n} peer", "{n} peers", count)`: CLDR plural forms.
macro_rules! tln {
    ($loc:expr, $one:literal, $other:literal, $n:expr) => {
        $crate::i18n::trn($loc, $one, $other, $n as u64)
    };
}

mod annotate;
mod board;
mod files_ui;
mod gamepad_poll;
#[cfg(test)]
mod goldens;
mod help_center;
mod host_panel;
mod host_win;
mod i18n;
mod llm;
mod osk;
mod pages;
mod service;
mod session_helper;
mod siren;
mod skin;
mod tailnet;
mod ui;
mod welcome;

#[derive(Parser)]
#[command(name = "tethercraft", version)]
struct Cli {
    #[arg(long, global = true, default_value_t = false)]
    json: bool,
    /// Password file for session verbs (connect, serve, files, exec, ...).
    /// Never pass a password on the command line; it would land in history.
    #[arg(long, global = true)]
    password_file: Option<String>,
    /// Rendezvous server for relayed sessions (arbitrary targets behind NAT).
    /// When set, controller verbs dial through this server instead of direct.
    #[arg(long, global = true)]
    via: Option<String>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Daemon and onboarding state.
    Status,
    /// Health check (CPU, RAM, GPU, disks, watched apps), here or on a peer.
    Health {
        /// Optional remote peer to check over an E2E session (omit for local machine).
        peer: Option<String>,
        /// Comma-separated apps/services to watch (default: ollama,docker,opencode,antigravity,cursor).
        #[arg(long, value_delimiter = ',')]
        watch: Vec<String>,
    },
    /// Read or set a peer's clipboard text (permission-gated).
    Clipboard {
        #[command(subcommand)]
        op: ClipboardOp,
    },
    /// List monitors here or on a peer, or switch the captured monitor.
    Monitors {
        #[command(subcommand)]
        op: MonitorsOp,
    },
    /// This device id and its fingerprint words.
    Id,
    /// Address book rows (id, alias, address, tier, key state).
    Peers,
    /// One address book row.
    PeerInfo { peer: String },
    /// Open a session to a peer in the window, or capture one frame headless.
    Connect {
        peer: String,
        #[arg(long, default_value_t = false)]
        view_only: bool,
        #[arg(long)]
        headless: Option<String>,
    },
    /// Save one frame from a peer to a file.
    Screenshot { peer: String, out: String },
    /// Add, pin, forget, promote or demote an address book peer.
    Book {
        #[command(subcommand)]
        op: BookOp,
    },
    /// Export or import the portable address book (peers only, never secrets).
    Config {
        #[command(subcommand)]
        op: ConfigOp,
    },
    /// Audit log tail.
    Audit {
        #[arg(long)]
        peer: Option<String>,
    },
    /// Send a Wake-on-LAN magic packet.
    Wake {
        /// Target MAC address (AA:BB:CC:DD:EE:FF or AA-BB-CC-DD-EE-FF).
        peer: String,
        #[arg(long, default_value = "255.255.255.255:9")]
        broadcast: String,
    },
    /// Discover TetherCraft hosts on the local LAN via UDP broadcast (port 21121).
    Discover {
        #[arg(long, default_value_t = 1200)]
        timeout_ms: u64,
    },
    /// Show which route a session would take without opening one: stored addr
    /// plus rendezvous candidates when --via is set, then direct or relay.
    Route { peer: String },
    /// List Tailscale peers and whether the TetherCraft port answers on each.
    Tailnet {
        #[arg(long, default_value_t = 21120)]
        port: u16,
        #[arg(long, default_value_t = 400)]
        timeout_ms: u64,
    },
    /// Discover models installed on an Ollama-compatible endpoint (never a
    /// static list).
    LlmModels {
        #[arg(long, default_value = "http://127.0.0.1:11434")]
        endpoint: String,
    },
    /// Generate or verify RFC 6238 TOTP (2FA) secrets and 6-digit codes.
    Totp {
        #[command(subcommand)]
        op: TotpOp,
    },
    /// List, get, put, move or remove files, or make folders, in a peer's shared folder.
    Files {
        #[command(subcommand)]
        op: FilesOp,
    },
    /// Compare a local and a remote folder by content hash and copy the differences.
    Sync {
        peer: String,
        local: String,
        remote: String,
        #[arg(long, default_value_t = false)]
        dry_run: bool,
        #[arg(long, value_enum, default_value_t = SyncDirection::Both)]
        direction: SyncDirection,
        #[arg(long, value_enum, default_value_t = SyncConflict::Newer)]
        conflict: SyncConflict,
        #[arg(long, default_value_t = false)]
        delete: bool,
        #[arg(long, default_value_t = false)]
        confirm: bool,
    },
    /// Send one file to many peers.
    BroadcastFile {
        peers: String,
        local: String,
        remote: String,
    },
    /// Pull a remote folder from many peers, one local folder per peer.
    CollectFiles {
        peers: String,
        remote_dir: String,
        local_dir: String,
    },
    /// Run a JSON manifest of operations against a peer.
    Batch { manifest: String },
    /// Restart a peer (permission-gated).
    Restart { peer: String },
    /// Shut down a peer (permission-gated).
    Shutdown { peer: String },
    /// Lock a peer's workstation.
    Lock { peer: String },
    /// Run a command on a peer over the terminal channel (30 s limit).
    Exec {
        peer: String,
        #[arg(last = true)]
        command: Vec<String>,
    },
    /// Forward a local TCP port through the session.
    Tunnel { peer: String, mapping: String },
    /// Send one chat line to a peer.
    Chat { peer: String, text: String },
    /// List or inspect the session recordings kept on this PC.
    Recordings {
        #[command(subcommand)]
        op: RecordOp,
    },
    /// Check signed update metadata from a file against a pinned key.
    UpdateCheck {
        metadata: String,
        #[arg(long)]
        current: String,
        #[arg(long)]
        key: String,
    },
    /// Platform and build information.
    Platform,
    /// Open the controller window.
    Gui {
        /// Show the welcome screen even when it is turned off.
        #[arg(long)]
        welcome: bool,
    },
    /// Run the self-hosted rendezvous and relay server.
    Server {
        #[arg(long, default_value_t = 21126)]
        port: u16,
        #[arg(long, default_value_t = 21127)]
        ws_port: u16,
    },
    /// Let other PCs connect to this one. Needs the safety question answered in the window.
    Host {
        #[arg(long, default_value_t = 21120)]
        port: u16,
        #[arg(long)]
        grants: Option<String>,
        #[arg(long, default_value_t = 10)]
        fps: u8,
        #[arg(long, default_value_t = false)]
        fake_frames: bool,
        #[arg(long, default_value_t = "h264".to_string())]
        codec: String,
        /// Restrict incoming direct connections to these IPs or CIDRs (repeatable, e.g. 192.168.1.0/24 or 100.64.0.0/10).
        #[arg(long = "allow-ip")]
        allow_ip: Vec<String>,
        /// Optional file containing a Base32 RFC 6238 TOTP secret (enforces 2FA on every incoming handshake).
        #[arg(long)]
        totp_secret_file: Option<String>,
        #[arg(long)]
        pin_key: Option<String>,
        #[arg(long)]
        identity_file: Option<String>,
        #[arg(long)]
        share: Option<String>,
        /// No host panel: nobody can accept a prompt, so only peers already
        /// promoted to trusted_helper or managed are admitted.
        #[arg(long, default_value_t = false)]
        no_ui: bool,
        /// Read password and identity key as JSON from stdin. Used by the
        /// Windows service when it starts the per-session helper.
        #[arg(long, default_value_t = false)]
        secrets_stdin: bool,
    },
    /// Headless capture run against a peer.
    Serve {
        peer: String,
        #[arg(long, default_value_t = false)]
        view_only: bool,
        #[arg(long)]
        out: Option<String>,
        #[arg(long, default_value_t = 10)]
        frames: u32,
        #[arg(long, default_value_t = false)]
        input_probe: bool,
    },
    /// Install, start, stop or uninstall the Windows host service.
    Service {
        #[command(subcommand)]
        op: ServiceOp,
    },
    #[command(hide = true)]
    ServiceRun {
        #[arg(long)]
        config: Option<String>,
    },
}

#[derive(Subcommand)]
enum ServiceOp {
    Install {
        #[arg(long)]
        config: Option<String>,
    },
    Uninstall,
    Start,
    Stop,
}

#[derive(Subcommand)]
enum ClipboardOp {
    /// Read the remote host's clipboard text.
    Get { peer: String },
    /// Write UTF-8 text to the remote host's clipboard.
    Set { peer: String, text: String },
}

#[derive(Subcommand)]
enum MonitorsOp {
    /// List monitors locally (omit peer) or on a remote host.
    Ls { peer: Option<String> },
    /// Switch the remote host's active capture monitor by 0-based id.
    Select { peer: String, monitor_id: u32 },
}

#[derive(Subcommand)]
enum BookOp {
    List,
    Add {
        peer: String,
        #[arg(default_value = "")]
        key: String,
        #[arg(long)]
        alias: Option<String>,
        #[arg(long)]
        addr: Option<String>,
    },
    Rm {
        peer: String,
    },
    Promote {
        peer: String,
    },
    Demote {
        peer: String,
    },
}

#[derive(Subcommand)]
enum ConfigOp {
    /// Print the portable address book as JSON (peers only, never secrets).
    /// With --out, write it to a file instead of stdout.
    Export {
        #[arg(long)]
        out: Option<String>,
    },
    /// Import a portable address book printed by `config export`.
    /// Reads PATH, or stdin when omitted or `-`. Every imported peer lands
    /// as a stranger (R3): keys carry over so nothing needs re-verifying,
    /// trust never does.
    Import { path: Option<String> },
}

#[derive(Subcommand)]
enum TotpOp {
    /// Generate a fresh Base32 TOTP secret and otpauth:// URI.
    Generate {
        #[arg(long, default_value = "host")]
        account: String,
    },
    /// Verify a 6-digit TOTP code against a Base32 secret.
    Verify { secret: String, code: String },
}

#[derive(Subcommand)]
enum FilesOp {
    Ls {
        peer: String,
        path: String,
    },
    Get {
        peer: String,
        remote: String,
        local: String,
        /// Resume a partial local file from its current length.
        #[arg(long, default_value_t = false)]
        resume: bool,
    },
    Put {
        peer: String,
        local: String,
        remote: String,
    },
    Mv {
        peer: String,
        from: String,
        to: String,
    },
    Rm {
        peer: String,
        path: String,
    },
    Mkdir {
        peer: String,
        path: String,
    },
}

#[derive(Subcommand)]
enum RecordOp {
    List {
        #[arg(long)]
        dir: Option<String>,
    },
    /// Show who and what a .tetherrec file recorded, and check it reads back.
    Info { file: String },
}

/// settings.txt next to the store (`siren=off` and friends).
fn settings_path() -> std::path::PathBuf {
    let store = store_path();
    match std::path::Path::new(&store).parent() {
        Some(d) => d.join("settings.txt"),
        None => std::path::PathBuf::from("settings.txt"),
    }
}

/// Default local recordings directory next to the store.
fn recordings_dir() -> std::path::PathBuf {
    let store = store_path();
    match std::path::Path::new(&store).parent() {
        Some(d) => d.join("recordings"),
        None => std::path::PathBuf::from("recordings"),
    }
}

#[derive(Clone, Copy, Default, ValueEnum)]
enum SyncDirection {
    Push,
    Pull,
    #[default]
    Both,
}

#[derive(Clone, Copy, Default, ValueEnum)]
enum SyncConflict {
    #[default]
    Newer,
    KeepBoth,
    Ask,
}

/// Parse a `local-port:remote-target` tunnel mapping. Real validation, no network.
fn parse_mapping(s: &str) -> Result<(u16, String), TetherError> {
    let (left, right) = s.split_once(':').ok_or_else(|| {
        TetherError::Invalid("mapping must be local-port:remote-target".to_string())
    })?;
    let port: u16 = left
        .parse()
        .map_err(|_| TetherError::Invalid("local port must be 1..=65535".to_string()))?;
    if port == 0 || right.is_empty() {
        return Err(TetherError::Invalid("bad tunnel mapping".to_string()));
    }
    Ok((port, right.to_string()))
}

/// Sync preflight: deletes need `--delete` plus `--confirm`, like the host apply path.
/// Monotonic request ids, starting at 1 (zero means "unset" on the wire).
fn next_req(r: &mut u64) -> u64 {
    *r = r.wrapping_add(1);
    if *r == 0 {
        *r = 1;
    }
    *r
}

/// Path of `rel` below a remote folder, as the host expects it.
fn remote_path(remote_root: &str, rel: &str) -> String {
    match remote_root.trim_matches('/') {
        "" | "." => rel.to_string(),
        root => format!("{root}/{rel}"),
    }
}

/// Write a file from the other PC below `root`. The name comes from the host,
/// so it goes through the same folder check as a visitor's file.
fn write_below(root: &std::path::Path, rel: &str, data: &[u8]) -> Result<(), TetherError> {
    std::fs::create_dir_all(root).map_err(|e| TetherError::Invalid(format!("local dir: {e}")))?;
    tethercraft_host::files::FileManager::new(root)?.write_bytes(rel, data, false)?;
    Ok(())
}

/// Recursively list + hash a remote tree through one session. Directories
/// recurse; every file gets a SHA-256 so the sync planner diffs content,
/// not just names. Paths are relative to `remote_root`, like a local scan.
fn remote_tree(
    sess: &mut tethercraft_net::session::SessionStream,
    req: &mut u64,
    remote_root: &str,
) -> Result<Vec<tethercraft_host::sync::FileMeta>, TetherError> {
    let mut out = Vec::new();
    let mut dirs = vec![String::new()];
    while let Some(dir) = dirs.pop() {
        let listed = match remote_path(remote_root, &dir) {
            p if dir.is_empty() && p.trim_matches('/').is_empty() => ".".to_string(),
            p => p.trim_end_matches('/').to_string(),
        };
        let entries = tethercraft_net::rpc::file_list(sess, next_req(req), &listed)?;
        for e in entries {
            let rel = if dir.is_empty() {
                e.name.clone()
            } else {
                format!("{dir}/{}", e.name)
            };
            if e.is_dir {
                dirs.push(rel);
            } else {
                let full = remote_path(remote_root, &rel);
                let (hash, size, mtime) =
                    tethercraft_net::rpc::file_hash(sess, next_req(req), &full)?;
                out.push(tethercraft_host::sync::FileMeta {
                    rel,
                    size,
                    hash,
                    mtime: mtime as i64,
                });
            }
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

fn sync_direction(direction: SyncDirection) -> tethercraft_host::sync::Direction {
    match direction {
        SyncDirection::Push => tethercraft_host::sync::Direction::Push,
        SyncDirection::Pull => tethercraft_host::sync::Direction::Pull,
        SyncDirection::Both => tethercraft_host::sync::Direction::Both,
    }
}

fn sync_conflict(conflict: SyncConflict) -> tethercraft_host::sync::Conflict {
    match conflict {
        SyncConflict::Newer => tethercraft_host::sync::Conflict::Newer,
        SyncConflict::KeepBoth => tethercraft_host::sync::Conflict::KeepBoth,
        SyncConflict::Ask => tethercraft_host::sync::Conflict::Ask,
    }
}

fn sync_preflight(
    delete: bool,
    confirm: bool,
    direction: SyncDirection,
) -> Result<(), TetherError> {
    if delete && matches!(direction, SyncDirection::Both) {
        return Err(TetherError::Denied(
            "sync deletes need one direction: add --direction push or --direction pull".to_string(),
        ));
    }
    if delete && !confirm {
        return Err(TetherError::Denied(
            "sync deletes need --delete plus --confirm".to_string(),
        ));
    }
    Ok(())
}

fn load_password(path: Option<&str>) -> Result<Vec<u8>, TetherError> {
    match path {
        Some("-") => {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut s)
                .map_err(|e| TetherError::Invalid(format!("stdin: {e}")))?;
            Ok(s.trim_end_matches(['\r', '\n']).as_bytes().to_vec())
        }
        Some(p) => {
            let s = std::fs::read_to_string(p)
                .map_err(|e| TetherError::Invalid(format!("password file: {e}")))?;
            Ok(s.trim_end_matches(['\r', '\n']).as_bytes().to_vec())
        }
        None => Err(TetherError::Invalid(
            "a password is required: pass --password-file, or - to read stdin".to_string(),
        )),
    }
}

/// Parse `--grants keyboard,touch` into host permissions. Lives in the
/// service module so the config-file path shares it.
fn parse_grants(spec: &str) -> Result<Vec<tethercraft_core::Permission>, TetherError> {
    service::parse_grants(spec)
}

fn grant_names(grants: &[tethercraft_core::Permission]) -> Vec<String> {
    grants
        .iter()
        .map(|g| format!("{g:?}").to_lowercase())
        .collect()
}

/// Every command-line verb with its help line, straight from the clap
/// definition above, for the Tools page.
pub(crate) fn cli_tool_rows() -> Vec<pages::ToolRow> {
    pages::cli_rows(&<Cli as clap::CommandFactory>::command())
}

/// The window icon; the same picture as the program file.
pub(crate) fn app_icon() -> eframe::egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon.png"))
        .unwrap_or_default()
}

/// Open the controller GUI window. Returns after the window closes.
fn run_gui(
    peers: Vec<ui::PeerCard>,
    live: Option<ui::LiveSource>,
    tofu: Option<ui::TofuNotice>,
    welcome: bool,
) -> Result<(), TetherError> {
    let (outgoing, needs_answer, marker) = read_onboarding();
    let mut app = ui::ControllerUi::new(peers, outgoing, needs_answer, marker);
    app.pinned_keys = pinned_keys_map();
    if live.is_none() && (welcome || app.settings.show_welcome) {
        app.open_welcome();
    }
    app.on_tofu = Some(Box::new(|peer, key| {
        let _ = tofu_record(peer, key);
    }));
    app.on_book = Some(Box::new(|action| {
        let store = open_store().map_err(|e| e.to_string())?;
        match action {
            ui::BookAction::Upsert {
                id,
                alias,
                addr,
                key_hex,
            } => store
                .add_peer(&id, alias.as_deref(), &key_hex, addr.as_deref())
                .map_err(|e| e.to_string()),
            ui::BookAction::Remove(id) => store
                .remove_peer(&id)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            ui::BookAction::SetTier { id, tier } => store
                .clear_promotion(&id)
                .and_then(|()| store.set_tier(&id, &tier))
                .map_err(|e| e.to_string()),
            // Same two steps with a day in between as `book promote`.
            ui::BookAction::Promote(id) => {
                match promote_step(&store, &id, chrono::Utc::now()).map_err(|e| e.to_string())? {
                    PromoteOutcome::Promoted => Ok(()),
                    PromoteOutcome::Started(at) => Err(format!(
                        "{id}: promotion started. Click Promote again after {} to confirm.",
                        (at + chrono::Duration::seconds(tethercraft_core::PROMOTION_COOLDOWN_SECS))
                            .with_timezone(&chrono::Local)
                            .format("%Y-%m-%d %H:%M")
                    )),
                    PromoteOutcome::Waiting { secs_left } => Err(format!(
                        "{id}: the 24 hour wait is not over, about {} h left.",
                        secs_left / 3600 + 1
                    )),
                }
            }
        }
    }));
    app.tofu_notice = tofu;
    if let Some(l) = live {
        app.set_live(l);
    }
    // Parse the translation catalogs before the first frame.
    i18n::init();
    eframe::run_native(
        "TetherCraft",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                .with_inner_size([1100.0, 720.0])
                .with_icon(app_icon()),
            ..Default::default()
        },
        Box::new(|_cc| Ok(Box::new(app) as Box<dyn eframe::App>)),
    )
    .map_err(|e| TetherError::Invalid(format!("gui failed: {e}")))?;
    Ok(())
}

fn pinned_keys_map() -> std::collections::HashMap<String, [u8; 32]> {
    let mut out = std::collections::HashMap::new();
    if let Ok(rows) = open_store().and_then(|s| s.list_peers()) {
        for r in rows {
            if let Ok(bytes) = hex::decode(r.pubkey_hex.trim()) {
                if bytes.len() == 32 {
                    let mut k = [0u8; 32];
                    k.copy_from_slice(&bytes);
                    out.insert(r.peer_id, k);
                }
            }
        }
    }
    out
}

fn peer_list() -> Vec<ui::PeerCard> {
    match open_store().and_then(|s| s.list_peers()) {
        Ok(rows) => rows
            .into_iter()
            .map(|r| ui::PeerCard {
                id: r.peer_id,
                alias: r.alias.unwrap_or_default(),
                addr: r.addr,
                has_key: !r.pubkey_hex.trim().is_empty(),
                tier: r.tier,
                tags: r.tags,
                favorite: r.favorite,
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Resolve a peer name to (address, pinned key). The pinned key is the
/// book's recorded host key, if any; empty means first contact (TOFU).
fn peer_addr_key(peer: &str) -> Result<(String, Option<[u8; 32]>), TetherError> {
    let s = open_store()?;
    let peers = s.list_peers()?;
    match peers.iter().find(|r| r.peer_id == peer) {
        Some(r) => match &r.addr {
            Some(a) if !a.trim().is_empty() => {
                let key = match r.pubkey_hex.trim() {
                    "" => None,
                    hex_str => {
                        let raw = hex::decode(hex_str).map_err(|_| {
                            TetherError::Invalid(format!("peer {peer} has a bad recorded key"))
                        })?;
                        if raw.len() != 32 {
                            return Err(TetherError::Invalid(format!(
                                "peer {peer} has a bad recorded key"
                            )));
                        }
                        let mut arr = [0u8; 32];
                        arr.copy_from_slice(&raw);
                        Some(arr)
                    }
                };
                Ok((a.clone(), key))
            }
            _ => Err(TetherError::Invalid(format!(
                "peer {peer} has no address: re-add it with --addr host:port"
            ))),
        },
        None => Err(TetherError::Invalid(format!("unknown peer {peer}"))),
    }
}

/// Run one TCP tunnel: listen locally, bridge every inbound connection to
/// `target` through the live session on its own channel. Runs until Ctrl+C
/// or the session ends. Ctrl+C is the documented stop: closing the listener
/// drops every channel, and the host cleans up its ends.
fn tunnel_command(
    live: &mut LiveSession,
    local_port: u16,
    target: &str,
) -> Result<(), TetherError> {
    use std::sync::mpsc;
    let listener = std::net::TcpListener::bind(format!("127.0.0.1:{local_port}"))
        .map_err(|e| TetherError::Invalid(format!("tunnel listen: {e}")))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| TetherError::Invalid(format!("tunnel listen: {e}")))?;
    println!("tunnel up: 127.0.0.1:{local_port} -> {target} (Ctrl+C to stop)");
    // channel id -> writer to the local socket
    let mut channels: std::collections::HashMap<u32, mpsc::Sender<Vec<u8>>> =
        std::collections::HashMap::new();
    let mut next_channel: u32 = 1;
    // (channel, bytes) arriving from the host side.
    let (tun_tx, tun_rx) = mpsc::channel::<(u32, Vec<u8>)>();
    // reader threads, one per accepted connection
    let mut readers: Vec<std::thread::JoinHandle<()>> = Vec::new();
    loop {
        // 1. Accept new local connections (nonblocking).
        match listener.accept() {
            Ok((stream, _)) => {
                if channels.len() >= 16 {
                    drop(stream);
                    eprintln!("tunnel: too many channels (max 16), refused one");
                    continue;
                }
                let channel = next_channel;
                next_channel = next_channel.wrapping_add(1).max(1);
                if let Err(e) = tethercraft_net::rpc::tunnel_open(&mut live.sess, channel, target) {
                    eprintln!("tunnel: host refused channel {channel}: {e}");
                    continue;
                }
                let (to_local_tx, to_local_rx) = mpsc::channel::<Vec<u8>>();
                channels.insert(channel, to_local_tx);
                let tun_tx = tun_tx.clone();
                readers.push(std::thread::spawn(move || {
                    use std::io::Read;
                    let mut s = match stream.try_clone() {
                        Ok(s) => s,
                        Err(_) => {
                            let _ = tun_tx.send((channel, Vec::new()));
                            return;
                        }
                    };
                    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(60)));
                    let mut w = match stream.try_clone() {
                        Ok(s) => s,
                        Err(_) => {
                            let _ = tun_tx.send((channel, Vec::new()));
                            return;
                        }
                    };
                    let mut buf = vec![0u8; 60 * 1024];
                    // Writer half: controller -> host direction for this channel.
                    // (Detached on purpose: it ends when the socket or the
                    // channel closes.)
                    std::thread::spawn(move || {
                        use std::io::Write;
                        for chunk in to_local_rx {
                            if w.write_all(&chunk).is_err() || w.flush().is_err() {
                                break;
                            }
                        }
                    });
                    // Reader half: host -> controller.
                    loop {
                        match s.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                if tun_tx.send((channel, buf[..n].to_vec())).is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    let _ = tun_tx.send((channel, Vec::new()));
                }));
                println!("tunnel: channel {channel} open");
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(TetherError::Invalid(format!("tunnel accept: {e}"))),
        }
        // 2. Pump one session message (frames dropped, tunnel data forwarded).
        match live
            .sess
            .recv_envelope_wait(std::time::Duration::from_millis(50))
        {
            Err(_) => continue,
            Ok(None) => {}
            Ok(Some(env)) => match env.kind {
                tethercraft_proto::MessageKind::SessionEnd => {
                    println!("tunnel: host ended the session");
                    break;
                }
                tethercraft_proto::MessageKind::TunnelData => {
                    if let Ok(block) = tethercraft_net::session::parse_json::<
                        tethercraft_proto::TunnelBlock,
                    >(&env.payload)
                    {
                        let bytes = hex::decode(&block.data_hex).unwrap_or_default();
                        if let Some(tx) = channels.get(&block.channel) {
                            if tx.send(bytes).is_err() {
                                channels.remove(&block.channel);
                            }
                        }
                    }
                }
                tethercraft_proto::MessageKind::TunnelClose => {
                    if let Ok(c) = tethercraft_net::session::parse_json::<
                        tethercraft_proto::TunnelClose,
                    >(&env.payload)
                    {
                        channels.remove(&c.channel);
                        println!("tunnel: channel {} closed by host", c.channel);
                    }
                }
                _ => {}
            },
        }
        // 3. Forward host-bound bytes that arrived on reader threads.
        while let Ok((channel, bytes)) = tun_rx.try_recv() {
            if bytes.is_empty() {
                channels.remove(&channel);
                let _ = tethercraft_net::rpc::tunnel_close(&mut live.sess, channel);
                continue;
            }
            // Chunk already 60 KiB-bounded by the reader.
            if tethercraft_net::rpc::tunnel_send(&mut live.sess, channel, &bytes).is_err() {
                channels.remove(&channel);
            }
        }
    }
    Ok(())
}

/// Record the host key on first contact (TOFU). Prints the words loudly: the
/// human verifies them out of band, same as the SSH first-connect ritual.
fn tofu_record(peer: &str, key: &[u8; 32]) -> Result<(), TetherError> {
    let s = open_store()?;
    s.set_pubkey(peer, &hex::encode(key))?;
    Ok(())
}

/// An authenticated session plus TOFU bookkeeping. One session per command;
/// the controller never multiplexes unrelated verbs.
struct LiveSession {
    sess: tethercraft_net::session::SessionStream,
    req: u64,
}

impl LiveSession {
    fn next_req(&mut self) -> u64 {
        self.req = self.req.wrapping_add(1);
        if self.req == 0 {
            self.req = 1;
        }
        self.req
    }

    fn finish(mut self) -> Result<(), TetherError> {
        let end = tethercraft_proto::Envelope::new(
            tethercraft_proto::MessageKind::SessionEnd,
            [0u8; 32],
            Vec::new(),
        );
        let _ = self.sess.send_envelope(&end);
        Ok(())
    }
}

/// Dial, handshake, enforce the pinned key (or record it loudly on first
/// contact), and hand back a ready session. Every live verb goes through here.
/// Direct-first when `via` is set: try the stored addr plus any server
/// rendezvous candidates, then fall back to the relay. Relay still needs a
/// known host key: no TOFU over the relay.
fn live_session(
    peer: &str,
    password: &[u8],
    via: Option<&str>,
) -> Result<LiveSession, TetherError> {
    let (addr, expected) = peer_addr_key(peer)?;
    let had_pin = expected.is_some();
    let signing = tethercraft_net::device_identity()?;
    let mut sess = match via {
        Some(server) => {
            let exp = expected.ok_or_else(|| {
                TetherError::Invalid(format!(
                "relay needs a known host key for {peer}: connect directly first (or pin the key)"
            ))
            })?;
            let target = hex::encode(exp);
            let (s, info) = tethercraft_net::session::auto_connect(
                server,
                &target,
                std::slice::from_ref(&addr),
                Some(exp),
                std::time::Duration::from_secs(2),
                "tethercraft-cli",
            )?;
            if info.used_relay {
                eprintln!(
                    "route: direct failed (tried {}), relay via {server}",
                    info.tried_direct.len()
                );
            } else if let Some(won) = info.direct_addr {
                eprintln!("route: direct {won}");
            }
            s
        }
        None => tethercraft_net::session::dial_session(
            &addr,
            expected,
            std::time::Duration::from_secs(10),
        )?,
    };
    let auth = tethercraft_net::session::controller_handshake(
        &mut sess,
        &tethercraft_net::device_name(),
        &signing,
        password,
        expected,
    )
    .map_err(|e| TetherError::Invalid(format!("connect: {e}")))?;
    sess.set_frame_timeouts()?;
    if !had_pin {
        tofu_record(peer, &auth.host_key)?;
        eprintln!(
            "recorded new host key for {peer}: VERIFY the words out of band before trusting it"
        );
    }
    Ok(LiveSession { sess, req: 0 })
}

/// Tailscale CLI path: env override, then PATH, then the default install
/// location on Windows.
fn tailscale_bin() -> String {
    if let Ok(p) = std::env::var("TAILSCALE_BIN") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    let default = "C:\\Program Files\\Tailscale\\tailscale.exe";
    if std::path::Path::new(default).exists() {
        return default.to_string();
    }
    "tailscale".to_string()
}

fn store_path() -> String {
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("APPDATA"))
        .unwrap_or_else(|_| ".".to_string());
    format!("{base}/tethercraft/store.sqlite3")
}

fn print_out(as_json: bool, human: String, value: serde_json::Value) {
    if as_json {
        println!("{value}");
    } else {
        println!("{human}");
    }
}

/// One portable address-book row. Intentionally mirrors only the shareable
/// half of `PeerRow`: identity keys, tiers and blocked lists never cross
/// machines through this path (tiers are re-earned locally via R3).
#[derive(Serialize, Deserialize)]
struct BookExportPeer {
    peer_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alias: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    addr: Option<String>,
    #[serde(default)]
    pubkey_hex: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    favorite: bool,
}

#[derive(Serialize, Deserialize)]
struct BookExport {
    format: String,
    exported_at: String,
    peers: Vec<BookExportPeer>,
}

struct ImportReport {
    applied: usize,
    skipped: usize,
    errors: Vec<String>,
}

fn is_hex_key(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Dump the portable address book: peers only, never identity keys,
/// passwords, tiers, the blocked list, or the audit log.
fn config_export(store: &tethercraft_store::Store) -> Result<serde_json::Value, TetherError> {
    let peers = store.list_peers()?;
    let out: Vec<BookExportPeer> = peers
        .into_iter()
        .map(|r| BookExportPeer {
            peer_id: r.peer_id,
            alias: r.alias,
            addr: r.addr,
            pubkey_hex: r.pubkey_hex,
            tags: r.tags,
            favorite: r.favorite,
        })
        .collect();
    Ok(json!({
        "format": "tethercraft-book/v1",
        "exported_at": chrono::Utc::now().to_rfc3339(),
        "peers": out,
    }))
}

/// Import a portable address book. Rows with an empty id or a malformed key
/// are skipped and reported, never applied. Imported peers always land as
/// strangers (R3): keys carry over so nothing needs re-verifying, but trust
/// is re-earned locally and never imported.
fn config_import(
    store: &tethercraft_store::Store,
    text: &str,
) -> Result<ImportReport, TetherError> {
    let doc: BookExport = serde_json::from_str(text)
        .map_err(|e| TetherError::Invalid(format!("import parse: {e}")))?;
    if doc.format != "tethercraft-book/v1" {
        return Err(TetherError::Invalid(
            "not a tethercraft address book export (bad format tag)".to_string(),
        ));
    }
    let mut rep = ImportReport {
        applied: 0,
        skipped: 0,
        errors: Vec::new(),
    };
    for p in &doc.peers {
        if p.peer_id.trim().is_empty() {
            rep.skipped += 1;
            if rep.errors.len() < 8 {
                rep.errors.push("row skipped: empty peer id".to_string());
            }
            continue;
        }
        if !p.pubkey_hex.is_empty() && !is_hex_key(p.pubkey_hex.trim()) {
            rep.skipped += 1;
            if rep.errors.len() < 8 {
                rep.errors
                    .push(format!("row skipped: bad key for {}", p.peer_id));
            }
            continue;
        }
        let key = p.pubkey_hex.trim();
        let applied = (|| -> Result<(), TetherError> {
            store.add_peer(&p.peer_id, p.alias.as_deref(), key, p.addr.as_deref())?;
            store.set_peer_tags(&p.peer_id, &p.tags)?;
            store.set_peer_favorite(&p.peer_id, p.favorite)?;
            Ok(())
        })();
        match applied {
            Ok(()) => rep.applied += 1,
            Err(e) => {
                rep.skipped += 1;
                if rep.errors.len() < 8 {
                    rep.errors.push(format!("row skipped: {}: {e}", p.peer_id));
                }
            }
        }
    }
    Ok(rep)
}

fn run() -> Result<(), TetherError> {
    let cli = Cli::parse();
    // Bare run opens the controller window: that is what double-click,
    // start.bat, and desktop shortcuts execute.
    match cli.cmd.unwrap_or(Cmd::Gui { welcome: false }) {
        Cmd::Status => {
            print_out(
                cli.json,
                "tethercraft tier3 (native, windows, E2E ChaCha20-Poly1305, persistent WGC H.264)"
                    .to_string(),
                json!({"ok": true, "tier": 3, "transport": "native-session-e2e", "e2e_cipher": "chacha20-poly1305"}),
            );
            Ok(())
        }
        Cmd::Health { peer, watch } => {
            let rep = match peer {
                None => tethercraft_host::health::collect_health(0, &watch),
                Some(p) => {
                    let password = load_password(cli.password_file.as_deref())?;
                    let mut live = live_session(&p, &password, cli.via.as_deref())?;
                    let rep = tethercraft_net::rpc::health(&mut live.sess, 1, &watch)?;
                    let _ = live.sess.send_envelope(&tethercraft_proto::Envelope::new(
                        tethercraft_proto::MessageKind::SessionEnd,
                        [0u8; 32],
                        Vec::new(),
                    ));
                    rep
                }
            };
            let mut lines = Vec::new();
            lines.push(format!(
                "host {} ({}) - {}",
                rep.host,
                rep.os,
                if rep.status == "ok" {
                    "ALL IS WELL"
                } else {
                    "WARNINGS"
                }
            ));
            if let Some(cpu) = rep.cpu_load_pct {
                lines.push(format!("  cpu: {cpu}%"));
            }
            if let (Some(u), Some(t)) = (rep.ram_used_gb, rep.ram_total_gb) {
                lines.push(format!("  ram: {u:.1} / {t:.1} GB"));
            }
            if let Some(g) = &rep.gpu {
                lines.push(format!(
                    "  gpu: {} ({} C, {}% util, {}/{} MiB VRAM, {:.0} W)",
                    g.name, g.temp_c, g.util_pct, g.vram_used_mib, g.vram_total_mib, g.power_w
                ));
            }
            for d in &rep.disks {
                let flag = if d.warn { " [WARN]" } else { "" };
                lines.push(format!(
                    "  disk {}: {:.1}/{:.1} GB free ({}% used){flag}",
                    d.name, d.free_gb, d.total_gb, d.used_pct
                ));
            }
            for a in &rep.apps {
                let mark = if a.running { "ok" } else { "DOWN" };
                lines.push(format!("  app {}: {mark} ({})", a.name, a.detail));
            }
            if !rep.warnings.is_empty() {
                lines.push(format!("  warnings: {}", rep.warnings.join("; ")));
            }
            print_out(cli.json, lines.join("\n"), json!(rep));
            Ok(())
        }
        Cmd::Clipboard { op } => match op {
            ClipboardOp::Get { peer } => {
                let password = load_password(cli.password_file.as_deref())?;
                let mut live = live_session(&peer, &password, cli.via.as_deref())?;
                let text = tethercraft_net::rpc::clipboard_get(&mut live.sess, 1)?;
                let _ = live.sess.send_envelope(&tethercraft_proto::Envelope::new(
                    tethercraft_proto::MessageKind::SessionEnd,
                    [0u8; 32],
                    Vec::new(),
                ));
                print_out(cli.json, text.clone(), json!({"peer": peer, "text": text}));
                Ok(())
            }
            ClipboardOp::Set { peer, text } => {
                let password = load_password(cli.password_file.as_deref())?;
                let mut live = live_session(&peer, &password, cli.via.as_deref())?;
                tethercraft_net::rpc::clipboard_set(&mut live.sess, 1, &text)?;
                let _ = live.sess.send_envelope(&tethercraft_proto::Envelope::new(
                    tethercraft_proto::MessageKind::SessionEnd,
                    [0u8; 32],
                    Vec::new(),
                ));
                print_out(
                    cli.json,
                    format!("clipboard updated on {peer} ({} bytes)", text.len()),
                    json!({"peer": peer, "bytes": text.len()}),
                );
                Ok(())
            }
        },
        Cmd::Monitors { op } => match op {
            MonitorsOp::Ls { peer } => match peer {
                None => {
                    let mons = tethercraft_capture::list_monitors()?;
                    let text = mons
                        .iter()
                        .map(|m| {
                            format!(
                                "[{}] {} {}x{}{}",
                                m.id,
                                m.name,
                                m.width,
                                m.height,
                                if m.primary { " (primary)" } else { "" }
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    print_out(cli.json, text, json!({"monitors": mons}));
                    Ok(())
                }
                Some(p) => {
                    let password = load_password(cli.password_file.as_deref())?;
                    let mut live = live_session(&p, &password, cli.via.as_deref())?;
                    let resp = tethercraft_net::rpc::monitor_list(&mut live.sess, 1)?;
                    let _ = live.sess.send_envelope(&tethercraft_proto::Envelope::new(
                        tethercraft_proto::MessageKind::SessionEnd,
                        [0u8; 32],
                        Vec::new(),
                    ));
                    let text = resp
                        .monitors
                        .iter()
                        .map(|m| {
                            format!(
                                "[{}] {} {}x{}{}{}",
                                m.id,
                                m.name,
                                m.width,
                                m.height,
                                if m.primary { " (primary)" } else { "" },
                                if m.id == resp.active_id { " *" } else { "" }
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    print_out(cli.json, text, json!(resp));
                    Ok(())
                }
            },
            MonitorsOp::Select { peer, monitor_id } => {
                let password = load_password(cli.password_file.as_deref())?;
                let mut live = live_session(&peer, &password, cli.via.as_deref())?;
                let active = tethercraft_net::rpc::monitor_select(&mut live.sess, 1, monitor_id)?;
                let _ = live.sess.send_envelope(&tethercraft_proto::Envelope::new(
                    tethercraft_proto::MessageKind::SessionEnd,
                    [0u8; 32],
                    Vec::new(),
                ));
                print_out(
                    cli.json,
                    format!("switched {peer} to monitor {active}"),
                    json!({"peer": peer, "monitor_id": active}),
                );
                Ok(())
            }
        },
        Cmd::Id => {
            let key = tethercraft_net::device_identity()?;
            let pk = public_key_bytes(&key);
            let hexk = hex::encode(pk);
            let words = fingerprint_words(&pk).join(" ");
            let fp = fingerprint_hex(&pk);
            print_out(
                cli.json,
                format!("id {hexk}\nfingerprint {fp}\nwords: {words}"),
                json!({"id": hexk, "fingerprint": fp, "words": words}),
            );
            Ok(())
        }
        Cmd::Peers => {
            let s = open_store()?;
            let peers = s.list_peers()?;
            print_out(
                cli.json,
                format!("{} peers", peers.len()),
                json!({"peers": peers}),
            );
            Ok(())
        }
        Cmd::PeerInfo { peer } => {
            let s = open_store()?;
            let peers = s.list_peers()?;
            match peers.iter().find(|r| r.peer_id == peer) {
                Some(row) => {
                    print_out(cli.json, format!("peer {}", row.peer_id), json!(row));
                    Ok(())
                }
                None => Err(TetherError::Invalid(format!("unknown peer {peer}"))),
            }
        }
        Cmd::Connect {
            peer,
            view_only,
            headless,
        } => {
            let (addr, expected) = peer_addr_key(&peer)?;
            let had_pin = expected.is_some();
            // TOFU flow: dial with the recorded pin when there is one, then
            // record a new key loudly on first contact.
            let password = load_password(cli.password_file.as_deref())?;
            match headless {
                Some(out) => {
                    let got = tethercraft_net::session::run_headless_controller_pinned(
                        &addr,
                        &password,
                        &out,
                        expected,
                        cli.via.as_deref(),
                    )
                    .map_err(|e| TetherError::Invalid(format!("connect: {e}")))?;
                    if !had_pin {
                        tofu_record(&peer, &got)?;
                        eprintln!(
                            "recorded new host key for {peer}: VERIFY the words out of band before trusting it"
                        );
                    }
                    print_out(cli.json, format!("saved {out}"), json!({"saved": out}));
                    Ok(())
                }
                None => {
                    let (live, key, words) = ui::connect_live_pinned(
                        &addr,
                        &password,
                        view_only,
                        expected,
                        cli.via.as_deref(),
                    )?;
                    let tofu = if !had_pin {
                        tofu_record(&peer, &key)?;
                        eprintln!(
                            "recorded new host key for {peer}: VERIFY the words out of band before trusting it"
                        );
                        Some(ui::TofuNotice {
                            peer_id: peer.clone(),
                            words,
                            key_hex: hex::encode(key),
                        })
                    } else {
                        None
                    };
                    run_gui(peer_list(), Some(live), tofu, false)
                }
            }
        }
        Cmd::Screenshot { peer, out } => {
            let password = load_password(cli.password_file.as_deref())?;
            let mut live = live_session(&peer, &password, cli.via.as_deref())?;
            let mut dec = tethercraft_net::session::StreamDecoder::new()
                .map_err(|e| TetherError::Invalid(format!("decoder: {e}")))?;
            let (w, h, rgba) = tethercraft_net::rpc::screenshot(&mut live.sess, &mut dec)?;
            tethercraft_net::session::write_ppm(&out, w, h, &rgba)?;
            let r = live.finish();
            print_out(
                cli.json,
                format!("saved screenshot {out} ({w}x{h})"),
                json!({"saved": out, "width": w, "height": h}),
            );
            r
        }
        Cmd::Book { op } => match op {
            BookOp::List => {
                let s = open_store()?;
                let peers = s.list_peers()?;
                print_out(
                    cli.json,
                    format!("{} peers", peers.len()),
                    json!({"peers": peers}),
                );
                Ok(())
            }
            BookOp::Add {
                peer,
                key,
                alias,
                addr,
            } => {
                let s = open_store()?;
                s.add_peer(&peer, alias.as_deref(), &key, addr.as_deref())?;
                print_out(cli.json, format!("added {peer}"), json!({"added": peer}));
                Ok(())
            }
            BookOp::Rm { peer } => {
                let s = open_store()?;
                s.remove_peer(&peer)?;
                print_out(cli.json, format!("forgot {peer}"), json!({"removed": peer}));
                Ok(())
            }
            BookOp::Promote { peer } => {
                let s = open_store()?;
                match promote_step(&s, &peer, chrono::Utc::now())? {
                    PromoteOutcome::Started(at) => print_out(
                        cli.json,
                        format!(
                            "{peer}: promotion started (R3). Run this same command again after {} to confirm; nobody on a call can shorten that wait.",
                            (at + chrono::Duration::seconds(tethercraft_core::PROMOTION_COOLDOWN_SECS))
                                .format("%Y-%m-%d %H:%M UTC")
                        ),
                        json!({"promotion": "started", "peer": peer, "started_at": at.to_rfc3339()}),
                    ),
                    PromoteOutcome::Waiting { secs_left } => print_out(
                        cli.json,
                        format!("{peer}: cooling period not over, {secs_left} s left"),
                        json!({"promotion": "waiting", "peer": peer, "secs_left": secs_left}),
                    ),
                    PromoteOutcome::Promoted => print_out(
                        cli.json,
                        format!("{peer} is now a trusted helper"),
                        json!({"promoted": peer}),
                    ),
                }
                Ok(())
            }
            BookOp::Demote { peer } => {
                let s = open_store()?;
                s.clear_promotion(&peer)?;
                s.set_tier(&peer, "stranger")?;
                print_out(
                    cli.json,
                    format!("{peer} is a stranger again"),
                    json!({"demoted": peer}),
                );
                Ok(())
            }
        },
        Cmd::Config { op } => match op {
            ConfigOp::Export { out } => {
                let s = open_store()?;
                let value = config_export(&s)?;
                let text = serde_json::to_string_pretty(&value)
                    .map_err(|e| TetherError::Invalid(format!("export encode: {e}")))?;
                match out {
                    Some(p) if p != "-" => {
                        std::fs::write(&p, format!("{text}\n"))
                            .map_err(|e| TetherError::Invalid(format!("export write: {e}")))?;
                        let n = value
                            .get("peers")
                            .and_then(|v| v.as_array())
                            .map(|a| a.len())
                            .unwrap_or(0);
                        print_out(
                            cli.json,
                            format!("exported {n} peers to {p}"),
                            json!({"exported": n, "out": p}),
                        );
                    }
                    _ => println!("{text}"),
                }
                Ok(())
            }
            ConfigOp::Import { path } => {
                let text = match path.as_deref() {
                    None | Some("-") => {
                        let mut buf = String::new();
                        std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf)
                            .map_err(|e| TetherError::Invalid(format!("stdin: {e}")))?;
                        buf
                    }
                    Some(p) => std::fs::read_to_string(p)
                        .map_err(|e| TetherError::Invalid(format!("import read: {e}")))?,
                };
                let s = open_store()?;
                let rep = config_import(&s, &text)?;
                let summary = format!("imported {} peers, skipped {}", rep.applied, rep.skipped);
                if rep.errors.is_empty() {
                    print_out(
                        cli.json,
                        summary,
                        json!({"applied": rep.applied, "skipped": rep.skipped}),
                    );
                } else {
                    print_out(
                        cli.json,
                        format!("{summary} (first problems: {})", rep.errors.join("; ")),
                        json!({"applied": rep.applied, "skipped": rep.skipped, "errors": rep.errors}),
                    );
                }
                Ok(())
            }
        },
        Cmd::Audit { peer } => {
            let s = open_store()?;
            let log = s.list_audit(100)?;
            let filtered: Vec<_> = match peer {
                Some(p) => log.into_iter().filter(|e| e.peer_id == p).collect(),
                None => log,
            };
            print_out(
                cli.json,
                format!("{} events", filtered.len()),
                json!({"events": filtered}),
            );
            Ok(())
        }
        Cmd::Wake { peer, broadcast } => {
            let mac = tethercraft_net::lan::parse_mac(&peer)?;
            tethercraft_net::lan::send_wol(mac, &broadcast)?;
            print_out(
                cli.json,
                format!("sent Wake-on-LAN magic packet to {peer} via {broadcast}"),
                json!({"ok": true, "mac": peer, "broadcast": broadcast}),
            );
            Ok(())
        }
        Cmd::Discover { timeout_ms } => {
            let found = tethercraft_net::lan::discover_lan(std::time::Duration::from_millis(
                timeout_ms.clamp(200, 10_000),
            ))?;
            if cli.json {
                println!("{}", json!({"peers": found}));
            } else if found.is_empty() {
                println!("no TetherCraft hosts discovered on LAN");
            } else {
                for p in &found {
                    let tr = if p.quic { "TCP+QUIC" } else { "TCP" };
                    println!("{}  {}  {}  [{}]", p.name, p.addr, p.id, tr);
                }
            }
            Ok(())
        }
        Cmd::Route { peer } => {
            let (addr, expected) = peer_addr_key(&peer)?;
            let mut cands = vec![addr.clone()];
            let mut via_note = "direct-only (no --via)".to_string();
            if let Some(server) = cli.via.as_deref() {
                let target = expected.map(hex::encode).unwrap_or_default();
                if !target.is_empty() {
                    for f in tethercraft_net::session::fetch_direct_candidates(server, &target) {
                        if !cands.iter().any(|e| e == &f) {
                            cands.push(f);
                        }
                    }
                }
                via_note = format!("via {server} with relay fallback");
            }
            let plan = if cands.is_empty() {
                "relay".to_string()
            } else {
                format!("direct {}, else relay", cands.join(", "))
            };
            print_out(
                cli.json,
                format!("route for {peer}: {plan} ({via_note})"),
                json!({"peer": peer, "candidates": cands, "via": via_note}),
            );
            Ok(())
        }
        Cmd::Tailnet { port, timeout_ms } => {
            let out = tethercraft_host::console::quiet_command(tailscale_bin())
                .args(["status", "--json"])
                .output()
                .map_err(|e| {
                    TetherError::Invalid(format!(
                        "tailscale CLI not found ({e}); install Tailscale or put it on PATH"
                    ))
                })?;
            if !out.status.success() {
                return Err(TetherError::Invalid(format!(
                    "tailscale status failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                )));
            }
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            let mut peers = tailnet::parse_status(&text)?;
            let timeout = std::time::Duration::from_millis(timeout_ms.clamp(100, 5_000));
            tailnet::probe_peers(&mut peers, port, timeout);
            if cli.json {
                let rows: Vec<serde_json::Value> = peers
                    .iter()
                    .map(|p| {
                        json!({
                            "host": p.host,
                            "dns_name": p.dns_name,
                            "ip": p.ip,
                            "online": p.online,
                            "os": p.os,
                            "tethercraft": p.tethercraft,
                        })
                    })
                    .collect();
                println!("{}", json!({"port": port, "peers": rows}));
            } else if peers.is_empty() {
                println!("tailnet: no peers (logged in? try `tailscale up`)");
            } else {
                println!(
                    "{:<20} {:<16} {:<8} {:<10} os",
                    "host", "ip", "state", "port"
                );
                for p in &peers {
                    let state = if p.online { "online" } else { "offline" };
                    println!(
                        "{:<20} {:<16} {:<8} {:<10} {}",
                        p.host, p.ip, state, p.tethercraft, p.os
                    );
                }
            }
            Ok(())
        }
        Cmd::LlmModels { endpoint } => {
            let models = llm::list_models(&endpoint)?;
            if cli.json {
                println!("{}", json!({"endpoint": endpoint, "models": models}));
            } else if models.is_empty() {
                println!("endpoint reachable, no models pulled yet");
            } else {
                for m in &models {
                    println!("{m}");
                }
            }
            Ok(())
        }
        Cmd::Totp { op } => {
            let now_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            match op {
                TotpOp::Generate { account } => {
                    let secret = tethercraft_net::totp::generate_totp_secret()?;
                    let uri = tethercraft_net::totp::otpauth_uri("TetherCraft", &account, &secret);
                    let code = tethercraft_net::totp::totp_code(&secret, now_secs)?;
                    print_out(
                        cli.json,
                        format!("secret: {secret}\nuri: {uri}\ncurrent code: {code}"),
                        json!({"secret": secret, "uri": uri, "code": code}),
                    );
                    Ok(())
                }
                TotpOp::Verify { secret, code } => {
                    let valid = tethercraft_net::totp::verify_totp(&secret, &code, now_secs)?;
                    print_out(
                        cli.json,
                        if valid {
                            "valid".to_string()
                        } else {
                            "invalid".to_string()
                        },
                        json!({"valid": valid}),
                    );
                    if !valid {
                        return Err(TetherError::Denied("invalid TOTP code".to_string()));
                    }
                    Ok(())
                }
            }
        }
        Cmd::Files { op } => match op {
            FilesOp::Ls { peer, path } => {
                let password = load_password(cli.password_file.as_deref())?;
                let mut live = live_session(&peer, &password, cli.via.as_deref())?;
                let req = live.next_req();
                let entries = tethercraft_net::rpc::file_list(&mut live.sess, req, &path)?;
                let r = live.finish();
                if cli.json {
                    println!("{}", json!({"entries": entries}));
                } else {
                    for e in &entries {
                        let kind = if e.is_dir { "dir " } else { "file" };
                        println!("{kind} {:>10}  {}", e.size, e.name);
                    }
                }
                r
            }
            FilesOp::Get {
                peer,
                remote,
                local,
                resume,
            } => {
                if local.is_empty() {
                    return Err(TetherError::Invalid("local path required".to_string()));
                }
                let password = load_password(cli.password_file.as_deref())?;
                let mut live = live_session(&peer, &password, cli.via.as_deref())?;
                let req = live.next_req();
                let have = if resume {
                    std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0)
                } else {
                    0
                };
                let data = tethercraft_net::rpc::file_get_from(&mut live.sess, req, &remote, have)?;
                if let Some(parent) = std::path::Path::new(&local).parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent)
                            .map_err(|e| TetherError::Invalid(format!("local dir: {e}")))?;
                    }
                }
                if have > 0 {
                    use std::io::Write;
                    let mut f = std::fs::OpenOptions::new()
                        .append(true)
                        .open(&local)
                        .map_err(|e| TetherError::Invalid(format!("local open: {e}")))?;
                    f.write_all(&data)
                        .map_err(|e| TetherError::Invalid(format!("local append: {e}")))?;
                } else {
                    std::fs::write(&local, &data)
                        .map_err(|e| TetherError::Invalid(format!("local write: {e}")))?;
                }
                let r = live.finish();
                print_out(
                    cli.json,
                    format!("got {} ({} bytes, resumed at {have})", remote, data.len()),
                    json!({"saved": local, "bytes": data.len(), "resume_from": have}),
                );
                r
            }
            FilesOp::Put {
                peer,
                local,
                remote,
            } => {
                let data = std::fs::read(&local)
                    .map_err(|e| TetherError::Invalid(format!("local read: {e}")))?;
                let password = load_password(cli.password_file.as_deref())?;
                let mut live = live_session(&peer, &password, cli.via.as_deref())?;
                let req = live.next_req();
                tethercraft_net::rpc::file_put(&mut live.sess, req, &remote, &data)?;
                let r = live.finish();
                print_out(
                    cli.json,
                    format!("sent {} ({} bytes)", local, data.len()),
                    json!({"sent": remote, "bytes": data.len()}),
                );
                r
            }
            FilesOp::Mv { peer, from, to } => {
                let password = load_password(cli.password_file.as_deref())?;
                let mut live = live_session(&peer, &password, cli.via.as_deref())?;
                let req = live.next_req();
                tethercraft_net::rpc::file_rename(&mut live.sess, req, &from, &to)?;
                let r = live.finish();
                print_out(
                    cli.json,
                    format!("moved {from} to {to}"),
                    json!({"moved": true}),
                );
                r
            }
            FilesOp::Rm { peer, path } => {
                let password = load_password(cli.password_file.as_deref())?;
                let mut live = live_session(&peer, &password, cli.via.as_deref())?;
                let req = live.next_req();
                tethercraft_net::rpc::file_simple(
                    &mut live.sess,
                    req,
                    tethercraft_proto::MessageKind::FileRm,
                    &path,
                )?;
                let r = live.finish();
                print_out(
                    cli.json,
                    format!("removed {path}"),
                    json!({"removed": true}),
                );
                r
            }
            FilesOp::Mkdir { peer, path } => {
                let password = load_password(cli.password_file.as_deref())?;
                let mut live = live_session(&peer, &password, cli.via.as_deref())?;
                let req = live.next_req();
                tethercraft_net::rpc::file_simple(
                    &mut live.sess,
                    req,
                    tethercraft_proto::MessageKind::FileMkdir,
                    &path,
                )?;
                let r = live.finish();
                print_out(
                    cli.json,
                    format!("created {path}"),
                    json!({"created": true}),
                );
                r
            }
        },
        Cmd::Sync {
            peer,
            local,
            remote,
            dry_run,
            direction,
            conflict,
            delete,
            confirm,
        } => {
            sync_preflight(delete, confirm, direction)?;
            let password = load_password(cli.password_file.as_deref())?;
            let mut live = live_session(&peer, &password, cli.via.as_deref())?;
            let root = std::path::Path::new(&local);
            let scanned = tethercraft_host::sync::scan_local(root)?;
            let mut req_id = 0u64;
            let remote_files = match remote_tree(&mut live.sess, &mut req_id, &remote) {
                // A push may go to a folder that does not exist yet.
                Err(TetherError::Invalid(e))
                    if !matches!(direction, SyncDirection::Pull)
                        && e.starts_with(tethercraft_net::rpc::LIST_REFUSED) =>
                {
                    let made = remote_path(&remote, "");
                    let made = made.trim_end_matches('/');
                    if !dry_run {
                        tethercraft_net::rpc::file_simple(
                            &mut live.sess,
                            next_req(&mut req_id),
                            tethercraft_proto::MessageKind::FileMkdir,
                            made,
                        )?;
                    }
                    Vec::new()
                }
                other => other?,
            };
            let plan = tethercraft_host::sync::plan(
                &scanned,
                &remote_files,
                sync_direction(direction),
                sync_conflict(conflict),
                delete,
            );
            let summary = plan.summary();
            if dry_run || !plan.needs_answer.is_empty() {
                let r = live.finish();
                print_out(
                    cli.json,
                    format!("sync plan (dry run): {summary}"),
                    json!({"plan": summary, "dry_run": true, "needs_answer": plan.needs_answer.len()}),
                );
                if !plan.needs_answer.is_empty() {
                    return Err(TetherError::Denied(
                        "sync needs answers first: re-run with --conflict newer or keep-both"
                            .to_string(),
                    ));
                }
                return r;
            }
            let mut pushed = 0usize;
            for f in &plan.to_push {
                let path = root.join(&f.rel);
                let data = std::fs::read(&path)
                    .map_err(|e| TetherError::Invalid(format!("local read: {e}")))?;
                let to = remote_path(&remote, &f.rel);
                let req = next_req(&mut req_id);
                tethercraft_net::rpc::file_put(&mut live.sess, req, &to, &data)?;
                pushed += 1;
            }
            let mut pulled = 0usize;
            for f in &plan.to_pull {
                let req = next_req(&mut req_id);
                let from = remote_path(&remote, &f.rel);
                let data = tethercraft_net::rpc::file_get(&mut live.sess, req, &from)?;
                write_below(root, &f.rel, &data)?;
                pulled += 1;
            }
            if matches!(conflict, SyncConflict::KeepBoth) {
                // Neither side is overwritten: the other version is stored under
                // its own name, there for a push, here otherwise.
                for c in &plan.conflicts {
                    let push = matches!(direction, SyncDirection::Push);
                    let side = if push { &scanned } else { &remote_files };
                    let Some(f) = side.iter().find(|f| f.rel == c.rel) else {
                        continue;
                    };
                    let copy = tethercraft_host::sync::conflict_name(&f.rel, &f.hash);
                    let req = next_req(&mut req_id);
                    if push {
                        let data = std::fs::read(root.join(&f.rel))
                            .map_err(|e| TetherError::Invalid(format!("local read: {e}")))?;
                        let to = remote_path(&remote, &copy);
                        tethercraft_net::rpc::file_put(&mut live.sess, req, &to, &data)?;
                        pushed += 1;
                    } else {
                        let from = remote_path(&remote, &f.rel);
                        let data = tethercraft_net::rpc::file_get(&mut live.sess, req, &from)?;
                        write_below(root, &copy, &data)?;
                        pulled += 1;
                    }
                }
            }
            let mut deleted = 0usize;
            for rel in plan.delete_local.iter().chain(plan.delete_remote.iter()) {
                if plan.delete_local.contains(rel) {
                    let path = root.join(rel);
                    if path.is_file() {
                        std::fs::remove_file(&path)
                            .map_err(|e| TetherError::Invalid(format!("local delete: {e}")))?;
                        deleted += 1;
                    }
                } else {
                    tethercraft_net::rpc::file_simple(
                        &mut live.sess,
                        next_req(&mut req_id),
                        tethercraft_proto::MessageKind::FileRm,
                        &remote_path(&remote, rel),
                    )?;
                    deleted += 1;
                }
            }
            let r = live.finish();
            print_out(
                cli.json,
                format!("synced: pushed {pushed}, pulled {pulled}, deleted {deleted} ({summary})"),
                json!({"pushed": pushed, "pulled": pulled, "deleted": deleted, "plan": summary}),
            );
            r
        }
        Cmd::BroadcastFile {
            peers,
            local,
            remote,
        } => {
            let names: Vec<&str> = peers
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect();
            if names.is_empty() {
                return Err(TetherError::Invalid(
                    "peers must be comma-separated ids".to_string(),
                ));
            }
            let data = std::fs::read(&local)
                .map_err(|e| TetherError::Invalid(format!("local read: {e}")))?;
            let password = load_password(cli.password_file.as_deref())?;
            let mut done = 0usize;
            for name in &names {
                let mut live = live_session(name, &password, cli.via.as_deref())?;
                let req = live.next_req();
                tethercraft_net::rpc::file_put(&mut live.sess, req, &remote, &data)?;
                live.finish()?;
                done += 1;
            }
            print_out(
                cli.json,
                format!("broadcast {local} to {done} peers"),
                json!({"peers": done, "bytes": data.len()}),
            );
            Ok(())
        }
        Cmd::CollectFiles {
            peers,
            remote_dir,
            local_dir,
        } => {
            let names: Vec<&str> = peers
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect();
            if names.is_empty() {
                return Err(TetherError::Invalid(
                    "peers must be comma-separated ids".to_string(),
                ));
            }
            if local_dir.is_empty() {
                return Err(TetherError::Invalid("local dir required".to_string()));
            }
            let password = load_password(cli.password_file.as_deref())?;
            let mut files = 0usize;
            let mut bytes = 0u64;
            for name in &names {
                let mut live = live_session(name, &password, cli.via.as_deref())?;
                let mut req_id = 0u64;
                let tree = remote_tree(&mut live.sess, &mut req_id, &remote_dir)?;
                for f in &tree {
                    let data = tethercraft_net::rpc::file_get(
                        &mut live.sess,
                        next_req(&mut req_id),
                        &remote_path(&remote_dir, &f.rel),
                    )?;
                    let dest = std::path::Path::new(&local_dir).join(name);
                    write_below(&dest, &f.rel, &data)?;
                    bytes += data.len() as u64;
                    files += 1;
                }
                live.finish()?;
            }
            print_out(
                cli.json,
                format!(
                    "collected {files} files ({bytes} bytes) from {} peers",
                    names.len()
                ),
                json!({"files": files, "bytes": bytes}),
            );
            Ok(())
        }
        Cmd::Batch { manifest } => {
            let text = std::fs::read_to_string(&manifest)
                .map_err(|e| TetherError::Invalid(format!("manifest unreadable: {e}")))?;
            let value: serde_json::Value = serde_json::from_str(&text)
                .map_err(|e| TetherError::Invalid(format!("manifest not JSON: {e}")))?;
            let peer = value.get("peer").and_then(|v| v.as_str()).ok_or_else(|| {
                TetherError::Invalid("manifest needs a string field \"peer\"".to_string())
            })?;
            let ops = value
                .get("ops")
                .and_then(|v| v.as_array())
                .ok_or_else(|| TetherError::Invalid("manifest needs an ops array".to_string()))?;
            let password = load_password(cli.password_file.as_deref())?;
            let mut live = live_session(peer, &password, cli.via.as_deref())?;
            let mut ran = 0usize;
            let mut results: Vec<serde_json::Value> = Vec::new();
            for op in ops {
                let name = op.get("op").and_then(|v| v.as_str()).unwrap_or("");
                match name {
                    "exec" => {
                        let command = op.get("command").and_then(|v| v.as_str()).unwrap_or("");
                        if command.is_empty() {
                            return Err(TetherError::Invalid(
                                "batch exec needs a command".to_string(),
                            ));
                        }
                        let req = live.next_req();
                        let (code, out) = tethercraft_net::rpc::exec(&mut live.sess, req, command)?;
                        results.push(json!({"op": "exec", "exit": code, "output": out}));
                        ran += 1;
                    }
                    "put" => {
                        let local = op.get("local").and_then(|v| v.as_str()).unwrap_or("");
                        let remote = op.get("remote").and_then(|v| v.as_str()).unwrap_or("");
                        let data = std::fs::read(local)
                            .map_err(|e| TetherError::Invalid(format!("local read: {e}")))?;
                        let req = live.next_req();
                        tethercraft_net::rpc::file_put(&mut live.sess, req, remote, &data)?;
                        results.push(json!({"op": "put", "remote": remote, "bytes": data.len()}));
                        ran += 1;
                    }
                    "get" => {
                        let remote = op.get("remote").and_then(|v| v.as_str()).unwrap_or("");
                        let local = op.get("local").and_then(|v| v.as_str()).unwrap_or("");
                        if local.is_empty() {
                            return Err(TetherError::Invalid(
                                "batch get needs local + remote".to_string(),
                            ));
                        }
                        let req = live.next_req();
                        let data = tethercraft_net::rpc::file_get(&mut live.sess, req, remote)?;
                        if let Some(parent) = std::path::Path::new(local).parent() {
                            if !parent.as_os_str().is_empty() {
                                std::fs::create_dir_all(parent)
                                    .map_err(|e| TetherError::Invalid(format!("local dir: {e}")))?;
                            }
                        }
                        std::fs::write(local, &data)
                            .map_err(|e| TetherError::Invalid(format!("local write: {e}")))?;
                        results.push(json!({"op": "get", "remote": remote, "bytes": data.len()}));
                        ran += 1;
                    }
                    "chat" => {
                        let text = op.get("text").and_then(|v| v.as_str()).unwrap_or("");
                        tethercraft_net::rpc::chat_send(&mut live.sess, text)?;
                        results.push(json!({"op": "chat", "sent": true}));
                        ran += 1;
                    }
                    other => {
                        return Err(TetherError::Invalid(format!(
                            "unknown batch op: {other} (want exec, put, get, chat)"
                        )));
                    }
                }
            }
            let r = live.finish();
            print_out(
                cli.json,
                format!("batch ran {ran} ops on {peer}"),
                json!({"ops": ran, "results": results}),
            );
            r
        }
        Cmd::Restart { peer } => {
            let password = load_password(cli.password_file.as_deref())?;
            let mut live = live_session(&peer, &password, cli.via.as_deref())?;
            let req = live.next_req();
            tethercraft_net::rpc::power(
                &mut live.sess,
                req,
                tethercraft_proto::MessageKind::Restart,
                5,
            )?;
            let r = live.finish();
            print_out(
                cli.json,
                format!("{peer} restarting"),
                json!({"restart": true}),
            );
            r
        }
        Cmd::Shutdown { peer } => {
            let password = load_password(cli.password_file.as_deref())?;
            let mut live = live_session(&peer, &password, cli.via.as_deref())?;
            let req = live.next_req();
            tethercraft_net::rpc::power(
                &mut live.sess,
                req,
                tethercraft_proto::MessageKind::Shutdown,
                5,
            )?;
            let r = live.finish();
            print_out(
                cli.json,
                format!("{peer} shutting down"),
                json!({"shutdown": true}),
            );
            r
        }
        Cmd::Lock { peer } => {
            let password = load_password(cli.password_file.as_deref())?;
            let mut live = live_session(&peer, &password, cli.via.as_deref())?;
            let req = live.next_req();
            tethercraft_net::rpc::power(
                &mut live.sess,
                req,
                tethercraft_proto::MessageKind::Lock,
                0,
            )?;
            let r = live.finish();
            print_out(cli.json, format!("{peer} locked"), json!({"locked": true}));
            r
        }
        Cmd::Exec { peer, command } => {
            if command.is_empty() {
                return Err(TetherError::Invalid("exec needs a command".to_string()));
            }
            let password = load_password(cli.password_file.as_deref())?;
            let mut live = live_session(&peer, &password, cli.via.as_deref())?;
            let req = live.next_req();
            let cmdline = command.join(" ");
            let (code, output) = tethercraft_net::rpc::exec(&mut live.sess, req, &cmdline)?;
            let r = live.finish();
            if cli.json {
                println!("{}", json!({"exit": code, "output": output}));
            } else {
                println!("exit code: {code}");
                println!("{output}");
            }
            r
        }
        Cmd::Tunnel { peer, mapping } => {
            let (port, target) = parse_mapping(&mapping)?;
            let password = load_password(cli.password_file.as_deref())?;
            let mut live = live_session(&peer, &password, cli.via.as_deref())?;
            tunnel_command(&mut live, port, &target)
        }
        Cmd::Chat { peer, text } => {
            let password = load_password(cli.password_file.as_deref())?;
            let mut live = live_session(&peer, &password, cli.via.as_deref())?;
            tethercraft_net::rpc::chat_send(&mut live.sess, &text)?;
            let r = live.finish();
            print_out(cli.json, format!("sent to {peer}"), json!({"sent": true}));
            r
        }
        Cmd::Recordings { op } => match op {
            RecordOp::List { dir } => {
                let root = match dir {
                    Some(d) => std::path::PathBuf::from(d),
                    None => recordings_dir(),
                };
                let mut found: Vec<serde_json::Value> = Vec::new();
                if root.is_dir() {
                    let mut entries: Vec<_> = std::fs::read_dir(&root)
                        .map_err(|e| TetherError::Invalid(format!("recordings unreadable: {e}")))?
                        .filter_map(|e| e.ok())
                        .collect();
                    entries.sort_by_key(|e| e.file_name());
                    for entry in entries {
                        let path = entry.path();
                        if path.extension().and_then(|x| x.to_str()) != Some("tetherrec") {
                            continue;
                        }
                        let meta = entry
                            .metadata()
                            .map_err(|e| TetherError::Invalid(format!("stat: {e}")))?;
                        found.push(serde_json::json!({
                            "file": path.file_name(),
                            "bytes": meta.len(),
                        }));
                    }
                }
                print_out(
                    cli.json,
                    format!("{} recordings", found.len()),
                    json!({"recordings": found}),
                );
                Ok(())
            }
            RecordOp::Info { file } => {
                let bytes = std::fs::read(&file)
                    .map_err(|e| TetherError::Invalid(format!("recording unreadable: {e}")))?;
                let (header, _) = tethercraft_codec::rec::read_header(&bytes)?;
                let records = tethercraft_codec::rec::play_back(&bytes)?;
                let duration_ms = records.last().map(|r| r.timestamp_ms).unwrap_or(0);
                let (mut h264, mut raw) = (0u64, 0u64);
                for r in &records {
                    match r.payload.first() {
                        Some(&k) if k == tethercraft_codec::rec::REC_KIND_H264 => h264 += 1,
                        Some(&k) if k == tethercraft_codec::rec::REC_KIND_RAW => raw += 1,
                        _ => {}
                    }
                }
                let human = match &header {
                    Some(h) => format!(
                        "peer {p} ({t}), started {s}, codec {c}\n{n} records ({h264} h264, {raw} raw), {d:.1} s, {b} bytes",
                        p = h.peer_id,
                        t = h.tier,
                        s = h.started_utc,
                        c = h.codec,
                        n = records.len(),
                        d = duration_ms as f64 / 1000.0,
                        b = bytes.len()
                    ),
                    None => format!("version 1 recording, {} records", records.len()),
                };
                print_out(
                    cli.json,
                    human,
                    json!({
                        "header": header,
                        "records": records.len(),
                        "h264": h264,
                        "raw": raw,
                        "duration_ms": duration_ms,
                        "bytes": bytes.len(),
                    }),
                );
                Ok(())
            }
        },
        Cmd::UpdateCheck {
            metadata,
            current,
            key,
        } => {
            let text = std::fs::read_to_string(&metadata)
                .map_err(|e| TetherError::Invalid(format!("metadata unreadable: {e}")))?;
            let signed: tethercraft_net::update::SignedUpdate = serde_json::from_str(&text)
                .map_err(|e| TetherError::Invalid(format!("metadata not JSON: {e}")))?;
            let key_bytes = hex::decode(key.trim())
                .map_err(|_| TetherError::Invalid("operator key must be hex".to_string()))?;
            if key_bytes.len() != 32 {
                return Err(TetherError::Invalid(
                    "operator key must be 32 bytes".to_string(),
                ));
            }
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&key_bytes);
            let vk = tethercraft_net::parse_public_key(&arr)?;
            match tethercraft_net::update::verify_update(&signed, &current, &vk)? {
                tethercraft_net::update::UpdateDecision::UpToDate => {
                    print_out(
                        cli.json,
                        "up to date".to_string(),
                        json!({"update": "none"}),
                    );
                    Ok(())
                }
                tethercraft_net::update::UpdateDecision::Available { version, url } => {
                    print_out(
                        cli.json,
                        format!("update available: {version}"),
                        json!({"update": version, "url": url}),
                    );
                    Ok(())
                }
            }
        }
        Cmd::Platform => {
            let info = tethercraft_core::mobile::platform_info();
            print_out(
                cli.json,
                format!("platform {} {}", info.os, info.arch),
                json!({"platform": info}),
            );
            Ok(())
        }
        Cmd::Gui { welcome } => {
            tethercraft_host::console::detach_own_console();
            run_gui(peer_list(), None, None, welcome)
        }
        Cmd::Server { port, ws_port } => {
            let listener = std::net::TcpListener::bind(format!("0.0.0.0:{port}"))
                .map_err(|e| TetherError::Invalid(format!("bind: {e}")))?;
            let ws_listener = std::net::TcpListener::bind(format!("0.0.0.0:{ws_port}"))
                .map_err(|e| TetherError::Invalid(format!("ws bind: {e}")))?;
            print_out(
                cli.json,
                format!("rendezvous+relay on 0.0.0.0:{port}, ws gateway on 0.0.0.0:{ws_port}"),
                json!({"port": port, "ws_port": ws_port}),
            );
            let relay_addr = format!("127.0.0.1:{port}");
            std::thread::spawn(move || {
                let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let _ = tethercraft_server::ws::serve_ws(ws_listener, relay_addr, stop);
            });
            tethercraft_server::serve(
                listener,
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            )
        }
        Cmd::Host {
            port,
            grants,
            fps,
            fake_frames,
            codec,
            allow_ip,
            totp_secret_file,
            pin_key,
            identity_file,
            share,
            no_ui,
            secrets_stdin,
        } => {
            // R1 / R7: refuse before anything is bound. The service helper
            // (`--secrets-stdin`) is not refused here, so the service does not
            // restart-loop; its sessions are refused by the same gate in
            // `serve_session` until the question is answered.
            if !secrets_stdin {
                if let Some(block) = hosting_block() {
                    return Err(TetherError::Denied(block.message().to_string()));
                }
            }
            let allowlist = tethercraft_net::allowlist::IpAllowlist::parse(&allow_ip)?;
            let totp_secret = match totp_secret_file {
                Some(path) => {
                    let s = std::fs::read_to_string(&path)
                        .map_err(|e| TetherError::Invalid(format!("totp secret file: {e}")))?
                        .trim()
                        .to_string();
                    let _ = tethercraft_net::totp::totp_code(&s, 0)?;
                    Some(s)
                }
                None => None,
            };
            if fps == 0 || fps > 120 {
                return Err(TetherError::Invalid("fps must be 1..=120".to_string()));
            }
            if codec != "raw" && codec != "h264" {
                return Err(TetherError::Invalid(
                    "codec must be raw or h264".to_string(),
                ));
            }
            if let Some(pin) = &pin_key {
                let clean = pin.trim();
                if clean.len() != 64 || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err(TetherError::Invalid(
                        "pin key must be 64 hex chars".to_string(),
                    ));
                }
            }
            // The service helper gets password and machine identity over stdin.
            let injected = if secrets_stdin {
                if cli.password_file.is_some() {
                    return Err(TetherError::Invalid(
                        "use either --secrets-stdin or --password-file".to_string(),
                    ));
                }
                let mut text = String::new();
                std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
                    .map_err(|e| TetherError::Invalid(format!("stdin: {e}")))?;
                Some(service::parse_launch_secrets(&text)?)
            } else {
                None
            };
            let password = match &injected {
                Some((pw, _, _)) => pw.clone(),
                None => load_password(cli.password_file.as_deref())?,
            };
            if password.is_empty() {
                return Err(TetherError::Invalid("empty password".to_string()));
            }
            let grant_list = match grants {
                Some(g) => parse_grants(&g)?,
                None => Vec::new(),
            };
            let id_path = match identity_file {
                Some(p) => std::path::PathBuf::from(p),
                None => std::path::Path::new(&store_path())
                    .parent()
                    .unwrap_or(std::path::Path::new("."))
                    .join("host_identity.key"),
            };
            let (signing, fresh) = match &injected {
                Some((_, key, _)) => (ed25519_dalek::SigningKey::from_bytes(key), false),
                None => tethercraft_net::load_or_create_identity(&id_path)?,
            };
            let pubkey = tethercraft_net::public_key_bytes(&signing);
            let id = hex::encode(pubkey);
            // R5 signal: a host identity younger than 48 h means a fresh install,
            // the typical state when a caller just talked someone into installing.
            let young_install = injected.as_ref().is_some_and(|(_, _, y)| *y)
                || fresh
                || std::fs::metadata(&id_path)
                    .and_then(|m| m.created())
                    .ok()
                    .and_then(|c| c.elapsed().ok())
                    .is_some_and(|age| age < std::time::Duration::from_secs(48 * 3600));
            let words = tethercraft_net::fingerprint_words(&pubkey).join(" ");
            if fresh {
                eprintln!(
                    "new host identity generated: VERIFY these words out of band on first connect"
                );
            }
            let store = open_store()?;
            let listener = tethercraft_net::session::listen(&format!("0.0.0.0:{port}"))?;
            let quic_listener =
                tethercraft_net::quic::QuicListener::bind(&format!("0.0.0.0:{port}"), &signing)
                    .ok();
            let quic_active = quic_listener.is_some();
            let (prompt_tx, prompt_rx) = std::sync::mpsc::channel();
            let (event_tx, event_rx) = std::sync::mpsc::channel();
            // R2/R7: with the panel every session needs a local click; without it
            // (`--no-ui`) only already-promoted peers get in. Never accept-all.
            let accept = if no_ui {
                tethercraft_host::serve::AcceptPolicy::KnownOnly
            } else {
                tethercraft_host::serve::AcceptPolicy::Prompt(host_panel::prompt_via_panel(
                    prompt_tx,
                ))
            };
            let summary = format!(
                "port {port}   id {short}\nthis PC's words: {words}\ngrants: {g:?}",
                short = id.chars().take(16).collect::<String>(),
                g = grant_names(&grant_list)
            );
            let cfg = tethercraft_host::serve::ServeConfig {
                port,
                password,
                grants: grant_list.clone(),
                fps,
                fake_frames,
                outgoing_only: false,
                outgoing_gate: Some(hosting_closed),
                stop: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                codec: codec.clone(),
                pin_key: pin_key.clone(),
                share_root: share.map(std::path::PathBuf::from),
                accept,
                record_dir: Some(recordings_dir()),
                sensor: Some(tethercraft_host::sensor::foreground),
                young_install,
                events: (!no_ui).then_some(event_tx),
                totp_secret,
                logins: Default::default(),
            };
            print_out(
                cli.json,
                format!(
                    "hosting on 0.0.0.0:{port} ({tr})\nid {id}\nwords: {words}\ngrants: {g:?}\nframes: {f}\ncodec: {codec}",
                    tr = if quic_active { "TCP + QUIC/UDP" } else { "TCP" },
                    g = grant_names(&grant_list),
                    f = if fake_frames { "synthetic" } else { "live (WGC)" }
                ),
                json!({
                    "port": port,
                    "quic": quic_active,
                    "id": id,
                    "words": words,
                    "grants": grant_names(&grant_list),
                    "fake_frames": fake_frames,
                    "codec": codec,
                }),
            );
            let json_out = cli.json;
            let via = cli.via.clone();
            let stop = cfg.stop.clone();
            let host_name = std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                .unwrap_or_else(|_| "tethercraft-host".to_string());
            let _ = tethercraft_net::lan::spawn_lan_beacon(
                tethercraft_net::lan::DISCOVERY_PORT,
                id.clone(),
                host_name,
                port,
                quic_active,
                stop.clone(),
            );
            if let Some(server) = via.as_deref() {
                let direct = tethercraft_net::session::local_direct_addrs(port);
                match tethercraft_net::session::announce_host(
                    server,
                    &id,
                    &id,
                    &direct,
                    stop.clone(),
                ) {
                    Ok(()) => {
                        eprintln!("registered with rendezvous (direct: {})", direct.join(", "))
                    }
                    Err(e) => eprintln!("rendezvous register failed (relay still works): {e}"),
                }
            }
            let serve_all = move || {
                if let Some(server) = via.as_deref() {
                    eprintln!("awaiting controller via relay {server} as {id}");
                    loop {
                        match tethercraft_net::session::relay_await(server, &id) {
                            Ok(stream) => {
                                match tethercraft_host::serve::serve_stream(
                                    stream, "relay", &cfg, &signing, &store,
                                ) {
                                    Ok(report) => {
                                        print_out(
                                        json_out,
                                        format!(
                                            "session with {p}: frames {f} ({b} bytes), inputs {i}, denied {d}, fallbacks {fb}, ended {e}",
                                            p = report.peer_id,
                                            f = report.frames_sent,
                                            b = report.bytes_sent,
                                            i = report.inputs_applied,
                                            d = report.denied_inputs,
                                            fb = report.codec_fallbacks,
                                            e = report.ended
                                        ),
                                        json!({
                                            "peer": report.peer_id,
                                            "frames": report.frames_sent,
                                            "bytes": report.bytes_sent,
                                            "inputs": report.inputs_applied,
                                            "denied": report.denied_inputs,
                                            "fallbacks": report.codec_fallbacks,
                                            "codec": report.codec,
                                            "ended": report.ended,
                                        }),
                                    );
                                    }
                                    Err(e) => eprintln!("session error: {e}"),
                                }
                            }
                            Err(e) => {
                                eprintln!("relay wait failed (retrying in 5s): {e}");
                                std::thread::sleep(std::time::Duration::from_secs(5));
                            }
                        }
                    }
                }
                if let Some(ql) = quic_listener {
                    let q_cfg = cfg.clone();
                    let q_signing = signing.clone();
                    let q_stop = q_cfg.stop.clone();
                    let q_allow = allowlist.clone();
                    std::thread::spawn(move || {
                        let Ok(q_store) = open_store() else {
                            eprintln!("quic host store open failed");
                            return;
                        };
                        while !q_stop.load(std::sync::atomic::Ordering::Relaxed) {
                            match ql.accept_timeout(std::time::Duration::from_millis(500)) {
                                Ok(Some(qstream)) => {
                                    let remote = qstream.remote_addr();
                                    if !q_allow.allows_ip(remote.ip()) {
                                        eprintln!("quic refused {remote}: not in --allow-ip");
                                        continue;
                                    }
                                    let peer_label = format!("quic:{remote}");
                                    match tethercraft_net::session::SessionStream::from_quic(
                                        qstream,
                                    )
                                    .and_then(|sess| {
                                        tethercraft_host::serve::serve_session(
                                            sess,
                                            &peer_label,
                                            &q_cfg,
                                            &q_signing,
                                            &q_store,
                                        )
                                    }) {
                                        Ok(report) => {
                                            print_out(
                                                json_out,
                                                format!(
                                                    "quic session with {p}: frames {f} ({b} bytes), inputs {i}, denied {d}, fallbacks {fb}, ended {e}",
                                                    p = report.peer_id,
                                                    f = report.frames_sent,
                                                    b = report.bytes_sent,
                                                    i = report.inputs_applied,
                                                    d = report.denied_inputs,
                                                    fb = report.codec_fallbacks,
                                                    e = report.ended
                                                ),
                                                json!({
                                                    "transport": "quic",
                                                    "peer": report.peer_id,
                                                    "frames": report.frames_sent,
                                                    "bytes": report.bytes_sent,
                                                    "inputs": report.inputs_applied,
                                                    "denied": report.denied_inputs,
                                                    "fallbacks": report.codec_fallbacks,
                                                    "codec": report.codec,
                                                    "ended": report.ended,
                                                }),
                                            );
                                        }
                                        Err(e) => eprintln!("quic session error: {e}"),
                                    }
                                }
                                Ok(None) => {}
                                Err(e) => {
                                    eprintln!("quic accept error: {e}");
                                    break;
                                }
                            }
                        }
                    });
                }
                loop {
                    let (stream, remote_addr) = match listener.accept() {
                        Ok(pair) => pair,
                        Err(e) => {
                            eprintln!("accept error: {e}");
                            continue;
                        }
                    };
                    if !allowlist.allows_ip(remote_addr.ip()) {
                        eprintln!("tcp refused {remote_addr}: not in --allow-ip");
                        continue;
                    }
                    match tethercraft_host::serve::serve_stream(
                        stream,
                        &remote_addr.to_string(),
                        &cfg,
                        &signing,
                        &store,
                    ) {
                        Ok(report) => {
                            print_out(
                            json_out,
                            format!(
                                "session with {p}: frames {f} ({b} bytes), inputs {i}, denied {d}, fallbacks {fb}, ended {e}",
                                p = report.peer_id,
                                f = report.frames_sent,
                                b = report.bytes_sent,
                                i = report.inputs_applied,
                                d = report.denied_inputs,
                                fb = report.codec_fallbacks,
                                e = report.ended
                            ),
                            json!({
                                "peer": report.peer_id,
                                "frames": report.frames_sent,
                                "bytes": report.bytes_sent,
                                "inputs": report.inputs_applied,
                                "denied": report.denied_inputs,
                                "fallbacks": report.codec_fallbacks,
                                "codec": report.codec,
                                "ended": report.ended,
                            }),
                        );
                        }
                        Err(e) => eprintln!("session error: {e}"),
                    }
                }
            };
            if no_ui {
                serve_all();
                return Ok(());
            }
            std::thread::spawn(serve_all);
            host_panel::run(summary, stop, prompt_rx, event_rx)
        }
        Cmd::Serve {
            peer,
            view_only,
            out,
            frames,
            input_probe,
        } => {
            let (addr, expected) = peer_addr_key(&peer)?;
            let had_pin = expected.is_some();
            let password = load_password(cli.password_file.as_deref())?;
            let via_target;
            let via = match (cli.via.as_deref(), expected) {
                (Some(server), Some(key)) => {
                    via_target = hex::encode(key);
                    Some((server, via_target.as_str()))
                }
                (Some(_), None) => {
                    return Err(TetherError::Invalid(format!(
                        "relay needs a known host key for {peer}: connect directly first (or pin the key)"
                    )));
                }
                (None, _) => None,
            };
            let (saved, key) = tethercraft_net::session::run_headless_controller_count(
                &addr,
                &password,
                frames,
                out.as_deref(),
                input_probe,
                expected,
                via,
            )?;
            if !had_pin {
                tofu_record(&peer, &key)?;
                eprintln!(
                    "recorded new host key for {peer}: VERIFY the words out of band before trusting it"
                );
            }
            print_out(
                cli.json,
                format!("received {n} frames, saved {saved}", n = frames),
                json!({"frames": frames, "saved": saved, "view_only": view_only}),
            );
            Ok(())
        }
        Cmd::Service { op } => match op {
            ServiceOp::Install { config } => service::install(config.as_deref()),
            ServiceOp::Uninstall => service::uninstall(),
            ServiceOp::Start => service::start_svc(),
            ServiceOp::Stop => service::stop_svc(),
        },
        Cmd::ServiceRun { config } => {
            let path = match config {
                Some(p) => std::path::PathBuf::from(p),
                None => service::default_config_path()?,
            };
            #[cfg(windows)]
            {
                // Under SCM this blocks as the service until stop. In a
                // console the dispatch fails, so host directly instead.
                match service::run_dispatcher() {
                    Ok(()) => return Ok(()),
                    Err(e) => eprintln!("not under SCM ({e}); hosting in console instead"),
                }
            }
            // In a console Ctrl+C kills the process, same as the `host` verb.
            service::run_host_service(
                &path,
                cli.json,
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            )
        }
    }
}

fn onboarding_marker_path() -> std::path::PathBuf {
    let store = store_path();
    let dir = std::path::Path::new(&store);
    match dir.parent() {
        Some(d) => d.join("onboarding.txt"),
        None => std::path::PathBuf::from("onboarding.txt"),
    }
}

/// Read the persisted R1 answer. Returns (outgoing_only, needs_answer, marker_path).
fn read_onboarding() -> (bool, bool, Option<std::path::PathBuf>) {
    let path = onboarding_marker_path();
    let now = chrono::Utc::now();
    match std::fs::read_to_string(&path) {
        Ok(text) => match ui::parse_marker(&text) {
            Some(m) if m.answered => (m.active(now), false, Some(path)),
            _ => (false, true, Some(path)),
        },
        Err(_) => (false, true, Some(path)),
    }
}

/// Result of one `book promote` call (R3: promotion is a two-step, 24 h flow).
#[derive(Debug, PartialEq, Eq)]
enum PromoteOutcome {
    Started(chrono::DateTime<chrono::Utc>),
    Waiting { secs_left: i64 },
    Promoted,
}

/// R3 promotion through `core::trust`: the first call starts the cooling
/// period and persists its start; only a later call after the cooldown can
/// promote. A repeated request never restarts the clock. There is deliberately
/// no in-person shortcut on the CLI: a scammer can talk a victim into typing a
/// flag, so that path waits for the QR pairing flow.
fn promote_step(
    store: &tethercraft_store::Store,
    peer: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<PromoteOutcome, TetherError> {
    let row = store
        .list_peers()?
        .into_iter()
        .find(|p| p.peer_id == peer)
        .ok_or_else(|| TetherError::Invalid(format!("unknown peer {peer}")))?;
    if row.tier != "stranger" {
        return Err(TetherError::Invalid(format!(
            "{peer} is already {}; only strangers are promoted",
            row.tier
        )));
    }
    // Local operator on the CLI, no session is driven from here.
    let req = tethercraft_core::PeerPolicy::stranger(peer).request_promotion(false)?;
    match store.promotion_started(peer)? {
        None => Ok(PromoteOutcome::Started(store.begin_promotion(peer, now)?)),
        Some(started) => match req.confirm_cooling(started, now, true, false) {
            Ok(_) => {
                store.set_tier(peer, "trusted_helper")?;
                store.clear_promotion(peer)?;
                Ok(PromoteOutcome::Promoted)
            }
            Err(TetherError::Denied(msg)) if msg.starts_with("cooling period not over") => {
                let left = tethercraft_core::PROMOTION_COOLDOWN_SECS
                    - now.signed_duration_since(started).num_seconds();
                Ok(PromoteOutcome::Waiting {
                    secs_left: left.max(0),
                })
            }
            Err(e) => Err(e),
        },
    }
}
/// R1 / R7, the one hosting decision: why this PC may not host right now, from
/// the persisted onboarding answer. A missing or unreadable marker counts as
/// never answered. `tethercraft_core::Onboarding` decides; the window, the
/// `host` verb and the service all ask here.
fn hosting_block() -> Option<tethercraft_core::HostingBlock> {
    let text = std::fs::read_to_string(onboarding_marker_path()).ok();
    hosting_block_from_marker(text.as_deref(), chrono::Utc::now())
}

/// The decision behind [`hosting_block`], on the marker text alone.
fn hosting_block_from_marker(
    text: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<tethercraft_core::HostingBlock> {
    let marker = text.and_then(ui::parse_marker);
    let state = match marker {
        Some(m) => tethercraft_core::Onboarding {
            answered: m.answered,
            flagged: m.flagged,
            outgoing_only_until: m.until,
            build_is_consumer: true,
        },
        None => tethercraft_core::Onboarding::fresh_consumer(),
    };
    state.hosting_block(now)
}

/// Live gate for the host accept path: true while hosting is closed, either
/// because the onboarding question was never answered or because the 24 h
/// outgoing-only window is running. Re-read on every incoming session so a new
/// answer applies immediately.
fn hosting_closed() -> bool {
    hosting_block().is_some()
}

fn open_store() -> Result<tethercraft_store::Store, TetherError> {
    let path = store_path();
    if let Some(parent) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Fall back to in-memory when the file cannot be opened (CI without profile).
    match tethercraft_store::Store::open_file(&path) {
        Ok(s) => Ok(s),
        Err(_) => tethercraft_store::Store::open_in_memory(),
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Tools page and `--help` show one line per verb. A verb without one
    /// is a blank row there.
    #[test]
    fn every_cli_verb_has_a_help_line() {
        let rows = cli_tool_rows();
        assert!(rows.len() > 30, "verbs found: {}", rows.len());
        let blank: Vec<&str> = rows
            .iter()
            .filter(|r| r.about.trim().is_empty())
            .map(|r| r.name.as_str())
            .collect();
        assert!(blank.is_empty(), "verbs without a help line: {blank:?}");
        assert!(!rows.iter().any(|r| r.name == "service-run"));
    }

    /// llms-full.txt lists the verbs by hand; a new verb must be added there too.
    #[test]
    fn llms_full_names_every_cli_verb() {
        let doc = include_str!("../../../llms-full.txt");
        let missing: Vec<String> = cli_tool_rows()
            .into_iter()
            .map(|r| r.name)
            .filter(|n| !doc.contains(&format!("`{n}`")))
            .collect();
        assert!(
            missing.is_empty(),
            "verbs missing from llms-full.txt: {missing:?}"
        );
    }

    #[test]
    fn hosting_is_closed_without_a_valid_answer() {
        use tethercraft_core::HostingBlock;
        let now = chrono::Utc::now();
        let soon = (now + chrono::Duration::hours(23)).to_rfc3339();
        let past = (now - chrono::Duration::hours(1)).to_rfc3339();
        assert!(hosting_block_from_marker(None, now) == Some(HostingBlock::Unanswered));
        assert!(hosting_block_from_marker(Some("junk"), now) == Some(HostingBlock::Unanswered));
        assert!(
            hosting_block_from_marker(Some("answered=0\nflagged=0\nuntil=-\n"), now)
                == Some(HostingBlock::Unanswered)
        );
        assert!(
            hosting_block_from_marker(Some(&format!("answered=1\nflagged=1\nuntil={soon}\n")), now)
                == Some(HostingBlock::OutgoingOnly)
        );
        assert!(hosting_block_from_marker(
            Some(&format!("answered=1\nflagged=1\nuntil={past}\n")),
            now
        )
        .is_none());
        assert!(hosting_block_from_marker(Some("answered=1\nflagged=0\nuntil=-\n"), now).is_none());
    }

    #[test]
    fn mapping_parses() {
        assert!(parse_mapping("8080:10.0.0.5:3389").is_ok());
        assert!(parse_mapping("no-colon").is_err());
        assert!(parse_mapping("0:x").is_err());
        assert!(parse_mapping("99999:x").is_err());
        assert!(parse_mapping("8080:").is_err());
    }

    #[test]
    fn sync_preflight_gates_deletes() {
        assert!(sync_preflight(false, false, SyncDirection::Both).is_ok());
        assert!(sync_preflight(true, true, SyncDirection::Push).is_ok());
        assert!(sync_preflight(true, false, SyncDirection::Push).is_err());
        assert!(sync_preflight(true, true, SyncDirection::Both).is_err());
    }

    #[test]
    fn remote_names_stay_below_their_folder() {
        assert_eq!(remote_path(".", "a/b"), "a/b");
        assert_eq!(remote_path("/", "b"), "b");
        assert_eq!(remote_path("docs/", "a/b"), "docs/a/b");
        let root = std::env::temp_dir().join(format!("tether-below-{}", std::process::id()));
        assert!(write_below(&root, "sub/ok.txt", b"x").is_ok());
        assert!(root.join("sub").join("ok.txt").is_file());
        for bad in ["../out.txt", "a\\..\\..\\out.txt", "/out.txt"] {
            assert!(write_below(&root, bad, b"x").is_err(), "{bad}");
        }
        // Another place on Windows, an ordinary name elsewhere.
        for drive in ["C:/out.txt", "C:out.txt"] {
            assert_eq!(
                write_below(&root, drive, b"x").is_ok(),
                !cfg!(windows) && root.join(drive).is_file(),
                "{drive}"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bare_run_defaults_to_gui() {
        let cli = Cli::try_parse_from(["tethercraft"]).unwrap_or_else(|_| std::process::exit(1));
        assert!(cli.cmd.is_none());
        // The default the launcher relies on: no subcommand opens the window.
        assert!(matches!(
            cli.cmd.unwrap_or(Cmd::Gui { welcome: false }),
            Cmd::Gui { .. }
        ));
        let status = Cli::try_parse_from(["tethercraft", "status"])
            .unwrap_or_else(|_| std::process::exit(1));
        assert!(matches!(status.cmd, Some(Cmd::Status)));
    }

    #[test]
    fn cli_parses_new_verbs() {
        assert!(Cli::try_parse_from(["tethercraft", "files", "ls", "p", "docs"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "sync", "p", ".", "/r"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "exec", "p", "--", "whoami"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "tunnel", "p", "8080:x"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "recordings", "list"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "platform"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "book", "promote", "p"]).is_ok());
        assert!(Cli::try_parse_from([
            "tethercraft",
            "host",
            "--codec",
            "raw",
            "--pin-key",
            &"ab".repeat(32)
        ])
        .is_ok());
        assert!(Cli::try_parse_from([
            "tethercraft",
            "update-check",
            "m.json",
            "--current",
            "0.3.0",
            "--key",
            "ab"
        ])
        .is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "gui"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "server"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "server", "--port", "21126"]).is_ok());
    }
}

#[cfg(test)]
mod promote_tests {
    use super::*;
    use chrono::{Duration, TimeZone, Utc};

    #[allow(clippy::panic)]
    fn must<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
        match r {
            Ok(v) => v,
            Err(e) => panic!("test step failed: {e:?}"),
        }
    }

    fn store_with(peer: &str) -> tethercraft_store::Store {
        let s = must(tethercraft_store::Store::open_in_memory());
        must(s.add_peer(peer, None, "ab", None));
        s
    }

    fn start_time() -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 28, 12, 0, 0)
            .single()
            .unwrap_or_default()
    }

    #[test]
    fn promote_needs_the_24h_cooling_period() {
        let s = store_with("p");
        let t0 = start_time();
        assert!(matches!(
            promote_step(&s, "p", t0),
            Ok(PromoteOutcome::Started(_))
        ));
        // Asking again an hour later neither promotes nor restarts the clock.
        let t1 = t0 + Duration::hours(1);
        assert_eq!(
            must(promote_step(&s, "p", t1)),
            PromoteOutcome::Waiting {
                secs_left: 23 * 3600
            }
        );
        assert_eq!(must(s.list_peers())[0].tier, "stranger");
        let t2 = t0 + Duration::hours(24);
        assert_eq!(must(promote_step(&s, "p", t2)), PromoteOutcome::Promoted);
        assert_eq!(must(s.list_peers())[0].tier, "trusted_helper");
        assert!(must(s.promotion_started("p")).is_none());
    }

    #[test]
    fn promote_refuses_unknown_and_already_trusted_peers() {
        let s = store_with("p");
        let t0 = start_time();
        assert!(promote_step(&s, "ghost", t0).is_err());
        must(promote_step(&s, "p", t0));
        must(promote_step(&s, "p", t0 + Duration::hours(25)));
        assert!(promote_step(&s, "p", t0 + Duration::hours(26)).is_err());
    }
}

#[cfg(test)]
mod config_tests {
    use super::*;

    #[allow(clippy::panic)]
    fn must<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
        match r {
            Ok(v) => v,
            Err(e) => panic!("test step failed: {e:?}"),
        }
    }

    fn mem_store() -> tethercraft_store::Store {
        must(tethercraft_store::Store::open_in_memory())
    }

    #[test]
    fn config_verbs_parse() {
        assert!(Cli::try_parse_from(["tethercraft", "config", "export"]).is_ok());
        assert!(
            Cli::try_parse_from(["tethercraft", "config", "export", "--out", "b.json"]).is_ok()
        );
        assert!(Cli::try_parse_from(["tethercraft", "config", "import", "b.json"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "config", "import"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "route", "goliath"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "tailnet"]).is_ok());
        assert!(Cli::try_parse_from(["tethercraft", "llm-models"]).is_ok());
        assert!(Cli::try_parse_from([
            "tethercraft",
            "tailnet",
            "--port",
            "21120",
            "--timeout-ms",
            "300"
        ])
        .is_ok());
    }

    #[test]
    fn export_import_roundtrip_keeps_keys_not_tiers() {
        let src = mem_store();
        must(src.add_peer(
            "goliath",
            Some("Goliath"),
            &"ab".repeat(32),
            Some("127.0.0.1:21120"),
        ));
        must(src.set_peer_tags("goliath", "desk,lab"));
        must(src.set_peer_favorite("goliath", true));
        must(src.add_peer("newbie", None, "", None));
        let value = must(config_export(&src));
        let text = must(serde_json::to_string(&value));
        assert!(!text.contains("trusted_helper"));
        assert!(!text.contains("password"));
        assert!(text.contains("tethercraft-book/v1"));

        let dst = mem_store();
        let rep = must(config_import(&dst, &text));
        assert_eq!(rep.applied, 2);
        assert_eq!(rep.skipped, 0);
        let peers = must(dst.list_peers());
        assert_eq!(peers.len(), 2);
        let g = must(
            peers
                .iter()
                .find(|p| p.peer_id == "goliath")
                .ok_or("goliath missing after import"),
        );
        assert_eq!(g.alias.as_deref(), Some("Goliath"));
        assert_eq!(g.pubkey_hex, "ab".repeat(32));
        assert_eq!(g.tags, "desk, lab");
        assert!(g.favorite);
        assert_eq!(g.tier, "stranger");
    }

    #[test]
    fn import_neither_elevates_nor_demotes() {
        let dst = mem_store();
        must(dst.add_peer("old", None, &"cd".repeat(32), None));
        must(dst.set_tier("old", "trusted_helper"));
        let text = r#"{"format":"tethercraft-book/v1","exported_at":"2026-12-10T00:00:00Z","peers":[{"peer_id":"old","alias":"Desk","pubkey_hex":"cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"}]}"#;
        let rep = must(config_import(&dst, text));
        assert_eq!(rep.applied, 1);
        assert_eq!(rep.skipped, 0);
        let peers = must(dst.list_peers());
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].tier, "trusted_helper");
        assert_eq!(peers[0].alias.as_deref(), Some("Desk"));
    }

    #[test]
    fn import_skips_bad_rows_and_bad_envelopes() {
        let dst = mem_store();
        let text = r#"{"format":"tethercraft-book/v1","exported_at":"2026-12-10T00:00:00Z","peers":[{"peer_id":"","pubkey_hex":""},{"peer_id":"badkey","pubkey_hex":"xyz"},{"peer_id":"good","pubkey_hex":""}]}"#;
        let rep = must(config_import(&dst, text));
        assert_eq!(rep.applied, 1);
        assert_eq!(rep.skipped, 2);
        assert!(!rep.errors.is_empty());
        let peers = must(dst.list_peers());
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].peer_id, "good");
        assert!(config_import(&dst, r#"{"format":"nope","peers":[]}"#).is_err());
        assert!(config_import(&dst, "not json at all").is_err());
    }
}
