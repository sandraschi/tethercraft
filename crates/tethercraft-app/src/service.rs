//! Windows host service (SCM) plus the config-file host loop.
//!
//! Install, start, stop and uninstall need an elevated prompt; SCM itself is
//! the audit trail for those. `service-run` is hidden plumbing: it only reads
//! the JSON config at `%PROGRAMDATA%\TetherCraft\host.json` (or `--config`)
//! and hosts sessions exactly like `tethercraft host`. There is no
//! silent-install path: install is an explicit admin command and the default
//! config grants nothing until the admin edits it.

use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tethercraft_core::{Permission, TetherError};

#[cfg(windows)]
pub const SERVICE_NAME: &str = "TetherCraftHost";
#[cfg(windows)]
pub const SERVICE_DISPLAY: &str = "TetherCraft Host";

/// On-disk config. Only `password_file` is required; everything else falls
/// back to the same defaults as the `host` CLI verb.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FileConfig {
    pub port: Option<u16>,
    pub grants: Option<String>,
    pub fps: Option<u8>,
    pub fake_frames: Option<bool>,
    pub codec: Option<String>,
    pub pin_key: Option<String>,
    pub identity_file: Option<String>,
    pub share: Option<String>,
    pub password_file: String,
    pub via: Option<String>,
    /// `helper` (default): host in the logged-on user's session through a
    /// per-session helper. `direct`: host from session 0 (no screen capture,
    /// no prompt, promoted peers only); kept for headless machines.
    #[serde(default)]
    pub mode: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceMode {
    Helper,
    Direct,
}

pub struct ResolvedHost {
    pub port: u16,
    pub grants: Vec<Permission>,
    pub fps: u8,
    pub fake_frames: bool,
    pub codec: String,
    pub pin_key: Option<String>,
    pub identity_file: PathBuf,
    pub share: Option<PathBuf>,
    pub password: Vec<u8>,
    pub via: Option<String>,
    /// Grants exactly as written in the config, passed through to the helper.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub grants_spec: String,
    pub mode: ServiceMode,
}

pub fn default_config_path() -> Result<PathBuf, TetherError> {
    match std::env::var("PROGRAMDATA") {
        Ok(base) => Ok(PathBuf::from(base).join("TetherCraft").join("host.json")),
        Err(_) => Err(TetherError::Invalid(
            "PROGRAMDATA is not set; pass --config explicitly".to_string(),
        )),
    }
}

/// Parse `keyboard,touch,...` into host permissions. Shared with the CLI.
pub fn parse_grants(spec: &str) -> Result<Vec<Permission>, TetherError> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let p = match part.trim() {
            "" => continue,
            "keyboard" | "input" => Permission::Keyboard,
            "touch" => Permission::Touch,
            "clipboard" => Permission::Clipboard,
            "file" | "files" => Permission::File,
            "audio" => Permission::Audio,
            "terminal" => Permission::Terminal,
            "privacy" => Permission::Privacy,
            "camera" => Permission::Camera,
            "tunnel" => Permission::Tunnel,
            "restart" => Permission::Restart,
            other => {
                return Err(TetherError::Invalid(format!(
                    "unknown grant '{other}' (keyboard, touch, clipboard, file, audio, terminal, privacy, camera, tunnel, restart)"
                )))
            }
        };
        out.push(p);
    }
    Ok(out)
}

fn grant_names(grants: &[Permission]) -> Vec<String> {
    grants
        .iter()
        .map(|g| format!("{g:?}").to_lowercase())
        .collect()
}

fn store_path() -> String {
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("APPDATA"))
        .unwrap_or_else(|_| ".".to_string());
    format!("{base}/tethercraft/store.sqlite3")
}

fn load_password_file(path: &str) -> Result<Vec<u8>, TetherError> {
    if path.trim().is_empty() {
        return Err(TetherError::Invalid(
            "config password_file is empty: point it at a password file".to_string(),
        ));
    }
    let s = std::fs::read_to_string(path)
        .map_err(|e| TetherError::Invalid(format!("password file: {e}")))?;
    Ok(s.trim_end_matches(['\r', '\n']).as_bytes().to_vec())
}

pub fn load_file_config(path: &Path) -> Result<FileConfig, TetherError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| TetherError::Invalid(format!("config {}: {e}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|e| TetherError::Invalid(format!("config {}: {e}", path.display())))
}

pub fn resolve_from_file(path: &Path) -> Result<ResolvedHost, TetherError> {
    let cfg = load_file_config(path)?;
    let fps = cfg.fps.unwrap_or(10);
    if fps == 0 || fps > 60 {
        return Err(TetherError::Invalid("fps must be 1..=60".to_string()));
    }
    let codec = cfg.codec.unwrap_or_else(|| "h264".to_string());
    if codec != "raw" && codec != "h264" {
        return Err(TetherError::Invalid(
            "codec must be raw or h264".to_string(),
        ));
    }
    if let Some(pin) = &cfg.pin_key {
        let clean = pin.trim();
        if clean.len() != 64 || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(TetherError::Invalid(
                "pin key must be 64 hex chars".to_string(),
            ));
        }
    }
    let password = load_password_file(&cfg.password_file)?;
    if password.is_empty() {
        return Err(TetherError::Invalid("empty password".to_string()));
    }
    let grants_spec = cfg.grants.clone().unwrap_or_default();
    let grants = parse_grants(&grants_spec)?;
    let mode = match cfg.mode.as_deref().map(str::trim) {
        None | Some("") | Some("helper") => ServiceMode::Helper,
        Some("direct") => ServiceMode::Direct,
        Some(other) => {
            return Err(TetherError::Invalid(format!(
                "mode must be helper or direct, not {other}"
            )))
        }
    };
    let identity_file = match cfg.identity_file {
        Some(p) => PathBuf::from(p),
        None => Path::new(&store_path())
            .parent()
            .unwrap_or(Path::new("."))
            .join("host_identity.key"),
    };
    Ok(ResolvedHost {
        port: cfg.port.unwrap_or(21120),
        grants,
        fps,
        fake_frames: cfg.fake_frames.unwrap_or(false),
        codec,
        pin_key: cfg.pin_key,
        identity_file,
        share: cfg.share.map(PathBuf::from),
        password,
        via: cfg.via,
        grants_spec,
        mode,
    })
}

/// What the service hands a helper on stdin. Hex so any password bytes survive.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LaunchSecrets {
    pub password_hex: String,
    pub identity_hex: String,
    pub young_install: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn render_launch_secrets(password: &[u8], identity: &[u8; 32], young_install: bool) -> String {
    serde_json::to_string(&LaunchSecrets {
        password_hex: hex::encode(password),
        identity_hex: hex::encode(identity),
        young_install,
    })
    .unwrap_or_default()
}

/// (password, identity key, young_install) from `host --secrets-stdin`.
pub fn parse_launch_secrets(text: &str) -> Result<(Vec<u8>, [u8; 32], bool), TetherError> {
    let s: LaunchSecrets = serde_json::from_str(text.trim())
        .map_err(|e| TetherError::Invalid(format!("launch secrets: {e}")))?;
    let password = hex::decode(&s.password_hex)
        .map_err(|_| TetherError::Invalid("launch secrets: bad password".to_string()))?;
    if password.is_empty() {
        return Err(TetherError::Invalid("empty password".to_string()));
    }
    let key: [u8; 32] = hex::decode(&s.identity_hex)
        .ok()
        .and_then(|k| k.try_into().ok())
        .ok_or_else(|| TetherError::Invalid("launch secrets: bad identity key".to_string()))?;
    Ok((password, key, s.young_install))
}

/// Arguments for the per-session helper: the same host the config describes,
/// with secrets on stdin. `--via` is a global flag and goes first.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn helper_args(p: &ResolvedHost) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    if let Some(v) = &p.via {
        a.push("--via".to_string());
        a.push(v.clone());
    }
    for x in [
        "host".to_string(),
        "--port".to_string(),
        p.port.to_string(),
        "--fps".to_string(),
        p.fps.to_string(),
        "--codec".to_string(),
        p.codec.clone(),
        "--secrets-stdin".to_string(),
    ] {
        a.push(x);
    }
    if !p.grants_spec.trim().is_empty() {
        a.push("--grants".to_string());
        a.push(p.grants_spec.clone());
    }
    if p.fake_frames {
        a.push("--fake-frames".to_string());
    }
    if let Some(pin) = &p.pin_key {
        a.push("--pin-key".to_string());
        a.push(pin.clone());
    }
    if let Some(share) = &p.share {
        a.push("--share".to_string());
        a.push(share.display().to_string());
    }
    a
}

/// True when the identity file is younger than 48 h (R5 YoungInstall).
pub fn identity_is_young(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.created())
        .ok()
        .and_then(|c| c.elapsed().ok())
        .is_some_and(|age| age < std::time::Duration::from_secs(48 * 3600))
}

/// Keep a helper running in the active console session until `stop`.
#[cfg(windows)]
fn run_helper_supervisor(
    params: &ResolvedHost,
    identity: [u8; 32],
    young_install: bool,
    stop: Arc<AtomicBool>,
) -> Result<(), TetherError> {
    use crate::session_helper::{self as sh, HelperState, SupervisorStep};
    let exe = std::env::current_exe()
        .map_err(|e| TetherError::Invalid(format!("own exe path: {e}")))?
        .display()
        .to_string();
    let args = helper_args(params);
    let secrets = render_launch_secrets(&params.password, &identity, young_install);
    let mut current: Option<sh::Helper> = None;
    let mut closed_in: Option<u32> = None;
    let mut backoff = 0u32;
    while !stop.load(Ordering::Relaxed) {
        let console = sh::active_console_session();
        let cur = current.as_ref().map(|h| (h.session, h.state()));
        if let Some((s, HelperState::Closed)) = cur {
            if closed_in != Some(s) {
                eprintln!("helper closed by the user in session {s}; waiting for the next logon");
            }
            closed_in = Some(s);
        }
        if let Some((s, HelperState::Failed(code))) = cur {
            eprintln!("helper in session {s} exited with {code}; relaunching");
            backoff = (backoff + 1).min(5);
        }
        if closed_in.is_some() && console.is_some() && closed_in != console {
            closed_in = None;
        }
        match sh::decide(console, cur, closed_in) {
            SupervisorStep::Keep => {}
            SupervisorStep::Idle => {
                if let Some(h) = current.take() {
                    h.stop();
                }
            }
            SupervisorStep::Launch(s) => {
                if let Some(h) = current.take() {
                    h.stop();
                }
                match sh::launch_in_session(s, &exe, &args, secrets.as_bytes()) {
                    Ok(h) => {
                        println!("helper started in console session {s}");
                        current = Some(h);
                    }
                    Err(e) => {
                        eprintln!("helper launch in session {s} failed: {e}");
                        backoff = (backoff + 1).min(5);
                    }
                }
            }
        }
        // 2 s per tick, longer while things keep failing; stay responsive to stop.
        for _ in 0..(8 * (1 + backoff)) {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        if matches!(
            current.as_ref().map(|h| h.state()),
            Some(HelperState::Running)
        ) {
            backoff = 0;
        }
    }
    if let Some(h) = current.take() {
        h.stop();
    }
    Ok(())
}

fn report(json: bool, report: &tethercraft_host::serve::SessionReport) {
    if json {
        println!(
            "{}",
            serde_json::json!({
                "peer": report.peer_id,
                "frames": report.frames_sent,
                "bytes": report.bytes_sent,
                "inputs": report.inputs_applied,
                "denied": report.denied_inputs,
                "fallbacks": report.codec_fallbacks,
                "codec": report.codec,
                "ended": report.ended,
            })
        );
    } else {
        println!(
            "session with {p}: frames {f} ({b} bytes), inputs {i}, denied {d}, fallbacks {fb}, ended {e}",
            p = report.peer_id,
            f = report.frames_sent,
            b = report.bytes_sent,
            i = report.inputs_applied,
            d = report.denied_inputs,
            fb = report.codec_fallbacks,
            e = report.ended
        );
    }
}

/// Host sessions from a config file until `stop` is set. Direct listen by
/// default; when `via` holds a rendezvous address, await relay pairing
/// instead (same as `host` with a relay). `stop` is checked between
/// sessions; a blocked accept is woken by the stopper with a dummy connect.
pub fn run_host_service(
    config_path: &Path,
    json: bool,
    stop: Arc<AtomicBool>,
) -> Result<(), TetherError> {
    let params = resolve_from_file(config_path)?;
    let (signing, fresh) = tethercraft_net::load_or_create_identity(&params.identity_file)?;
    let pubkey = tethercraft_net::public_key_bytes(&signing);
    let id = hex::encode(pubkey);
    let words = tethercraft_net::fingerprint_words(&pubkey).join(" ");
    if fresh {
        eprintln!("new host identity generated: VERIFY these words out of band on first connect");
    }
    if params.mode == ServiceMode::Helper {
        println!("host id {id}, words: {words}; hosting through the per-session helper");
        let young = fresh || identity_is_young(&params.identity_file);
        #[cfg(windows)]
        {
            let _ = json;
            return run_helper_supervisor(&params, signing.to_bytes(), young, stop);
        }
        #[cfg(not(windows))]
        {
            let _ = (json, young, stop);
            return Err(TetherError::NotImplemented(
                "the per-session helper needs Windows".to_string(),
            ));
        }
    }
    let store = tethercraft_store::Store::open_file(&store_path())
        .map_err(|e| TetherError::Invalid(format!("store: {e}")))?;
    let cfg = tethercraft_host::serve::ServeConfig {
        port: params.port,
        password: params.password,
        grants: params.grants.clone(),
        fps: params.fps,
        fake_frames: params.fake_frames,
        outgoing_only: false,
        outgoing_gate: Some(crate::hosting_closed),
        stop: stop.clone(),
        codec: params.codec.clone(),
        pin_key: params.pin_key.clone(),
        share_root: params.share.clone(),
        // Session 0 has no desktop to show a prompt on. Until the user-session
        // helper (Phase A3) exists, the service admits only promoted peers.
        accept: tethercraft_host::serve::AcceptPolicy::KnownOnly,
        record_dir: Some(crate::recordings_dir()),
        // Session 0 has no foreground window to look at; strangers are refused anyway.
        sensor: None,
        young_install: false,
        events: None,
        totp_secret: None,
        logins: Default::default(),
    };
    if json {
        println!(
            "{}",
            serde_json::json!({
                "port": params.port,
                "id": id,
                "words": words,
                "grants": grant_names(&params.grants),
                "fake_frames": params.fake_frames,
                "codec": params.codec,
            })
        );
    } else if let Some(server) = params.via.as_deref() {
        println!("hosting via relay {server} as {id}");
        println!("id {id}");
        println!("words: {words}");
    } else {
        println!("hosting on 0.0.0.0:{port}", port = params.port);
        println!("id {id}");
        println!("words: {words}");
    }
    if let Some(server) = params.via.as_deref() {
        let direct = tethercraft_net::session::local_direct_addrs(params.port);
        match tethercraft_net::session::announce_host(server, &id, &id, &direct, stop.clone()) {
            Ok(()) => eprintln!("registered with rendezvous (direct: {})", direct.join(", ")),
            Err(e) => eprintln!("rendezvous register failed (relay still works): {e}"),
        }
        while !stop.load(Ordering::Relaxed) {
            match tethercraft_net::session::relay_await_cancel(server, &id, &stop) {
                Ok(stream) => {
                    match tethercraft_host::serve::serve_stream(
                        stream, "relay", &cfg, &signing, &store,
                    ) {
                        Ok(r) => report(json, &r),
                        Err(e) => eprintln!("session error: {e}"),
                    }
                }
                Err(e) => {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    eprintln!("relay wait failed (retrying in 5s): {e}");
                    std::thread::sleep(std::time::Duration::from_secs(5));
                }
            }
        }
        return Ok(());
    }
    let listener =
        tethercraft_net::session::listen(&format!("0.0.0.0:{port}", port = params.port))?;
    while !stop.load(Ordering::Relaxed) {
        match tethercraft_host::serve::serve_one(&listener, &cfg, &signing, &store) {
            Ok(r) => report(json, &r),
            Err(e) => eprintln!("session error: {e}"),
        }
    }
    Ok(())
}

#[cfg(windows)]
fn template_config() -> String {
    let example = FileConfig {
        port: Some(21120),
        grants: Some(String::new()),
        fps: Some(10),
        fake_frames: Some(false),
        codec: Some("h264".to_string()),
        pin_key: None,
        identity_file: None,
        share: None,
        password_file: String::new(),
        via: None,
        mode: Some("helper".to_string()),
    };
    serde_json::to_string_pretty(&example).unwrap_or_else(|_| String::from("{}"))
}

#[cfg(windows)]
mod imp {
    use super::{
        default_config_path, resolve_from_file, run_host_service, SERVICE_DISPLAY, SERVICE_NAME,
    };
    use std::ffi::OsString;
    use std::path::PathBuf;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    };
    use tethercraft_core::TetherError;
    use windows_service::{
        define_windows_service,
        service::{
            ServiceAccess, ServiceControl, ServiceControlAccept, ServiceErrorControl,
            ServiceExitCode, ServiceInfo, ServiceStartType, ServiceState, ServiceStatus,
            ServiceType,
        },
        service_control_handler::{self, ServiceControlHandlerResult},
        service_dispatcher,
        service_manager::{ServiceManager, ServiceManagerAccess},
    };

    fn svc<T>(r: windows_service::Result<T>, what: &str) -> Result<T, TetherError> {
        r.map_err(|e| TetherError::Invalid(format!("service {what}: {e}")))
    }

    fn exe() -> Result<PathBuf, TetherError> {
        std::env::current_exe().map_err(|e| TetherError::Invalid(format!("current exe: {e}")))
    }

    pub fn install(config: Option<&str>) -> Result<(), TetherError> {
        let path = match config {
            Some(p) => PathBuf::from(p),
            None => default_config_path()?,
        };
        if !path.exists() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| TetherError::Invalid(format!("config dir: {e}")))?;
            }
            std::fs::write(&path, super::template_config())
                .map_err(|e| TetherError::Invalid(format!("write template: {e}")))?;
            println!("wrote template config to {}", path.display());
            println!("edit password_file (and grants) in that file, then re-run service install");
        }
        resolve_from_file(&path)?;
        let manager = svc(
            ServiceManager::local_computer(
                None::<&str>,
                ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
            ),
            "open manager",
        )?;
        let info = ServiceInfo {
            name: OsString::from(SERVICE_NAME),
            display_name: OsString::from(SERVICE_DISPLAY),
            service_type: ServiceType::OWN_PROCESS,
            start_type: ServiceStartType::OnDemand,
            error_control: ServiceErrorControl::Normal,
            executable_path: exe()?,
            launch_arguments: vec![
                OsString::from("service-run"),
                OsString::from("--config"),
                OsString::from(path.as_os_str()),
            ],
            dependencies: vec![],
            account_name: None,
            account_password: None,
        };
        let service = svc(
            manager.create_service(&info, ServiceAccess::CHANGE_CONFIG),
            "create",
        )?;
        svc(
            service.set_description("TetherCraft remote host (explicit install only)"),
            "describe",
        )?;
        println!(
            "installed {SERVICE_NAME} (on demand; config: {})",
            path.display()
        );
        println!("start it with: tethercraft service start (needs elevation)");
        Ok(())
    }

    pub fn uninstall() -> Result<(), TetherError> {
        let manager = svc(
            ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT),
            "open manager",
        )?;
        let service = svc(
            manager.open_service(
                SERVICE_NAME,
                ServiceAccess::STOP | ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS,
            ),
            "open",
        )?;
        let _ = service.stop();
        svc(service.delete(), "delete")?;
        println!("uninstalled {SERVICE_NAME}");
        Ok(())
    }

    pub fn start_svc() -> Result<(), TetherError> {
        let manager = svc(
            ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT),
            "open manager",
        )?;
        let service = svc(
            manager.open_service(SERVICE_NAME, ServiceAccess::START),
            "open",
        )?;
        svc(service.start::<&str>(&[]), "start")?;
        println!("started {SERVICE_NAME}");
        Ok(())
    }

    pub fn stop_svc() -> Result<(), TetherError> {
        let manager = svc(
            ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT),
            "open manager",
        )?;
        let service = svc(
            manager.open_service(SERVICE_NAME, ServiceAccess::STOP),
            "open",
        )?;
        svc(service.stop(), "stop")?;
        println!("stopped {SERVICE_NAME}");
        Ok(())
    }

    pub fn run_dispatcher() -> Result<(), TetherError> {
        svc(
            service_dispatcher::start(SERVICE_NAME, ffi_service_main),
            "dispatch",
        )
    }

    define_windows_service!(ffi_service_main, service_main);

    fn service_main(_args: Vec<OsString>) {
        // Our launch arguments live on the process command line
        // (ImagePath), not in the service args: parse --config there.
        let mut config = default_config_path().unwrap_or_else(|_| PathBuf::from("host.json"));
        let mut it = std::env::args_os();
        while let Some(a) = it.next() {
            if a == "--config" {
                if let Some(v) = it.next() {
                    config = PathBuf::from(v);
                }
            }
        }
        if let Err(e) = run_service_with(config) {
            eprintln!("service error: {e}");
        }
    }

    fn run_service_with(config: PathBuf) -> windows_service::Result<()> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_handler = stop.clone();
        let (shutdown_tx, shutdown_rx) = mpsc::channel();
        let event_handler = move |control| -> ServiceControlHandlerResult {
            match control {
                ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
                ServiceControl::Stop | ServiceControl::Shutdown => {
                    stop_handler.store(true, Ordering::Relaxed);
                    let _ = shutdown_tx.send(());
                    ServiceControlHandlerResult::NoError
                }
                _ => ServiceControlHandlerResult::NotImplemented,
            }
        };
        let status_handle = service_control_handler::register(SERVICE_NAME, event_handler)?;
        status_handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: ServiceState::Running,
            controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: std::time::Duration::default(),
            process_id: None,
        })?;
        let worker_stop = stop.clone();
        let worker = std::thread::spawn(move || {
            let _ = run_host_service(&config, true, worker_stop);
        });
        let _ = shutdown_rx.recv();
        // Wake a blocked direct-mode accept so the worker sees the flag.
        // Relay mode aborts on the flag itself (relay_await_cancel).
        unblock_accept();
        let _ = worker.join();
        status_handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: ServiceState::Stopped,
            controls_accepted: ServiceControlAccept::empty(),
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: std::time::Duration::default(),
            process_id: None,
        })?;
        Ok(())
    }

    /// Best-effort wake for a worker blocked in direct-mode accept. The
    /// service config port is re-read; failures just mean the worker is in
    /// relay mode or already gone.
    fn unblock_accept() {
        let port = default_config_path()
            .ok()
            .and_then(|p| super::load_file_config(&p).ok())
            .and_then(|c| c.port)
            .unwrap_or(21120);
        let _ = std::net::TcpStream::connect(format!("127.0.0.1:{port}"));
    }
}

#[cfg(not(windows))]
mod imp {
    use tethercraft_core::TetherError;

    pub fn install(_config: Option<&str>) -> Result<(), TetherError> {
        Err(TetherError::NotImplemented(
            "windows service install needs Windows".to_string(),
        ))
    }

    pub fn uninstall() -> Result<(), TetherError> {
        Err(TetherError::NotImplemented(
            "windows service uninstall needs Windows".to_string(),
        ))
    }

    pub fn start_svc() -> Result<(), TetherError> {
        Err(TetherError::NotImplemented(
            "windows service start needs Windows".to_string(),
        ))
    }

    pub fn stop_svc() -> Result<(), TetherError> {
        Err(TetherError::NotImplemented(
            "windows service stop needs Windows".to_string(),
        ))
    }
}

#[cfg(windows)]
pub use imp::run_dispatcher;
pub use imp::{install, start_svc, stop_svc, uninstall};

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved() -> ResolvedHost {
        ResolvedHost {
            port: 21120,
            grants: Vec::new(),
            fps: 10,
            fake_frames: false,
            codec: "h264".to_string(),
            pin_key: None,
            identity_file: PathBuf::from("id.key"),
            share: Some(PathBuf::from("C:\\Shared Stuff")),
            password: b"pw".to_vec(),
            via: Some("relay.example:21126".to_string()),
            grants_spec: "keyboard,touch".to_string(),
            mode: ServiceMode::Helper,
        }
    }

    #[test]
    fn launch_secrets_roundtrip_and_reject_garbage() {
        let text = render_launch_secrets(b"p\x00w\"x", &[7u8; 32], true);
        assert!(!text.contains("p\u{0}w"), "password must not appear raw");
        let back = parse_launch_secrets(&text);
        assert!(matches!(&back, Ok((pw, key, true)) if pw == b"p\x00w\"x" && *key == [7u8; 32]));
        assert!(parse_launch_secrets("{}").is_err());
        assert!(parse_launch_secrets(&render_launch_secrets(b"", &[1u8; 32], false)).is_err());
        let short = r#"{"password_hex":"7077","identity_hex":"0102","young_install":false}"#;
        assert!(parse_launch_secrets(short).is_err());
    }

    #[test]
    fn helper_args_carry_the_config_but_never_the_secret() {
        let a = helper_args(&resolved());
        assert_eq!(
            &a[0..2],
            &["--via".to_string(), "relay.example:21126".to_string()]
        );
        assert_eq!(a[2], "host");
        assert!(a.contains(&"--secrets-stdin".to_string()));
        let joined = a.join(" ");
        assert!(joined.contains("--grants keyboard,touch"));
        assert!(joined.contains("--share C:\\Shared Stuff"));
        assert!(
            !a.iter().any(|x| x == "pw"),
            "password must never be an argument"
        );
        assert!(!a.iter().any(|x| x == "--password-file"));
    }
}
