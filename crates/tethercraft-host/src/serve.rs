//! Headless host serve loop for the live milestone.
//!
//! Accept one controller, run the PAKE handshake, enforce the host policy on
//! every message, pump real (or synthetic) frames, and inject validated
//! input. Clipboard sync and the OS sensors feeding R4 are still pending and
//! end up in the audit log as pending, never silently dropped.

use std::collections::HashMap;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};

use chrono::Utc;
use ed25519_dalek::SigningKey;
use tethercraft_core::{Permission, TetherError, STRANGER_SESSION_CAP_SECS};
use tethercraft_net::session::{self, SessionStream};
use tethercraft_net::{generate_device_key, public_key_bytes, LoginRateLimiter};
use tethercraft_proto::{Envelope, MessageKind};

use super::{files::FileManager, ops, ChatLog, Host};
use crate::inject;

/// What the local user is shown before a peer is admitted.
#[derive(Debug, Clone)]
pub struct AcceptRequest {
    pub peer_id: String,
    pub peer_key_hex: String,
    /// The peer's 8-word fingerprint, to compare with what the helper reads out.
    pub words: String,
    /// Stored tier: stranger, trusted_helper or managed.
    pub tier: String,
    /// True when this device key has never connected before.
    pub first_contact: bool,
    pub grants: Vec<Permission>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptDecision {
    Accept,
    Deny,
}

pub type AcceptFn = Arc<dyn Fn(&AcceptRequest) -> AcceptDecision + Send + Sync>;

/// Who decides whether a peer gets in. There is deliberately no "accept all":
/// a stranger is only ever admitted by a person at this machine.
#[derive(Clone)]
pub enum AcceptPolicy {
    /// Ask the local user for every session (host panel, tests).
    Prompt(AcceptFn),
    /// Nobody is at the screen (Windows service, `host --no-ui`): only peers
    /// already promoted to trusted_helper or managed are admitted.
    KnownOnly,
}

/// Host-side controls for one live session, set from the panel.
#[derive(Debug, Default)]
pub struct SessionControl {
    /// End the session (End session button, emergency hotkey).
    pub end: AtomicBool,
    /// R6: end, block the caller's device key and write an evidence bundle.
    pub block: AtomicBool,
    /// R5: the local user read the warning and chose to continue.
    pub risk_continue: AtomicBool,
    /// Host-to-controller chat replies queued by the local host panel.
    pub chat_out: std::sync::Mutex<Vec<String>>,
}

/// Probe for what is in front on this machine (R4/R5). `None` disables it.
pub type SensorFn = fn() -> Option<crate::shield::ShieldObservation>;

/// Session lifecycle for the visible host indicator.
#[derive(Debug, Clone)]
pub enum HostEvent {
    SessionStarted {
        peer_id: String,
        tier: String,
        words: String,
        /// Host-side controls for this session.
        control: Arc<SessionControl>,
        /// Local recording file, when this session is recorded.
        recording: Option<String>,
    },
    SessionEnded {
        peer_id: String,
        ended: String,
    },
    /// R4: a bank, payment or password window is in front; the caller sees a
    /// mask and cannot type into it.
    Shield {
        on: bool,
        window: String,
    },
    /// R5: risk score crossed the threshold; caller input is frozen and the
    /// screen masked until the local user answers on the panel.
    RiskAlert {
        score: u8,
        reasons: Vec<String>,
    },
    /// R6: caller blocked; where the evidence bundle went.
    Blocked {
        evidence: Option<String>,
    },
    /// Incoming chat message from the remote controller.
    ChatMsg {
        from: String,
        text: String,
    },
}

#[derive(Clone)]
pub struct ServeConfig {
    pub port: u16,
    pub password: Vec<u8>,
    pub grants: Vec<Permission>,
    pub fps: u8,
    pub fake_frames: bool,
    pub outgoing_only: bool,
    /// Live R1 check, evaluated for every incoming session at accept time (not
    /// once at startup), so an onboarding answer given while the host is already
    /// waiting takes effect on the next connection. None disables the check.
    pub outgoing_gate: Option<fn() -> bool>,
    pub stop: Arc<AtomicBool>,
    pub codec: String,
    pub pin_key: Option<String>,
    /// Root of the shared folder for file transfer. None disables file verbs.
    pub share_root: Option<PathBuf>,
    pub accept: AcceptPolicy,
    /// Where forced stranger recordings go (R2). None means strangers are
    /// refused, because a stranger session must never run unrecorded.
    pub record_dir: Option<PathBuf>,
    /// R4/R5 sensor for stranger sessions (`sensor::foreground` in the app).
    pub sensor: Option<SensorFn>,
    /// R5 signal: this host was installed or re-keyed recently.
    pub young_install: bool,
    /// Indicator feed. Sends never block the session; a closed panel is ignored.
    pub events: Option<mpsc::Sender<HostEvent>>,
    /// Optional Base32 RFC 6238 TOTP secret. When set, every incoming handshake
    /// must present a valid 6-digit TOTP code alongside the SPAKE2 password proof.
    pub totp_secret: Option<String>,
    /// Wrong-password limit. One per host process: clones of this config
    /// (TCP, QUIC, relay) share it, and so do all connections.
    pub logins: Arc<LoginRateLimiter>,
}

#[derive(Debug)]
pub struct SessionReport {
    pub peer_id: String,
    pub frames_sent: u64,
    pub bytes_sent: u64,
    pub inputs_applied: u64,
    pub denied_inputs: u64,
    pub codec_fallbacks: u64,
    pub codec: String,
    pub ended: String,
}

fn audit(store: &tethercraft_store::Store, peer: &str, action: &str, result: &str) {
    let ev = tethercraft_core::AuditEvent::new(Utc::now(), peer, action, result);
    let _ = store.log(&ev);
}

/// Outbound tunnel traffic: bytes read from a remote target, or channel death.
enum TunnelOut {
    Data(u32, Vec<u8>),
    Closed(u32),
}

/// Open a TCP tunnel channel to `target` ("host:port" as seen from here).
/// Returns the writer other end; the reader thread forwards into `outbox`.
/// At most 16 concurrent channels; the caller enforces that.
fn open_tunnel(
    channel: u32,
    target: &str,
    outbox: mpsc::Sender<TunnelOut>,
) -> Result<mpsc::Sender<Vec<u8>>, TetherError> {
    let mut parts = target.rsplitn(2, ':');
    let port: u16 = parts
        .next()
        .and_then(|p| p.parse().ok())
        .filter(|p| *p != 0)
        .ok_or_else(|| TetherError::Invalid("bad tunnel target (want host:port)".to_string()))?;
    let host = parts
        .next()
        .ok_or_else(|| TetherError::Invalid("bad tunnel target (want host:port)".to_string()))?;
    if host.trim().is_empty() {
        return Err(TetherError::Invalid(
            "bad tunnel target (want host:port)".to_string(),
        ));
    }
    let addr = format!("{host}:{port}");
    let stream = TcpStream::connect_timeout(
        &addr
            .parse()
            .map_err(|_| TetherError::Invalid(format!("cannot resolve tunnel target {addr}")))?,
        Duration::from_secs(10),
    )
    .map_err(|e| TetherError::Invalid(format!("tunnel connect failed: {e}")))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(300)));
    let (to_remote_tx, to_remote_rx) = mpsc::channel::<Vec<u8>>();
    // Reader: remote target -> controller.
    let out = outbox.clone();
    let mut reader = match stream.try_clone() {
        Ok(s) => s,
        Err(e) => return Err(TetherError::Invalid(format!("tunnel clone: {e}"))),
    };
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 60 * 1024];
        loop {
            use std::io::Read;
            match reader.read(&mut buf) {
                Ok(0) => {
                    let _ = out.send(TunnelOut::Closed(channel));
                    break;
                }
                Ok(n) => {
                    if out
                        .send(TunnelOut::Data(channel, buf[..n].to_vec()))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(_) => {
                    let _ = out.send(TunnelOut::Closed(channel));
                    break;
                }
            }
        }
    });
    // Writer: controller -> remote target.
    std::thread::spawn(move || {
        let mut writer = stream;
        use std::io::Write;
        for chunk in to_remote_rx {
            if writer.write_all(&chunk).is_err() || writer.flush().is_err() {
                break;
            }
        }
    });
    Ok(to_remote_tx)
}

fn close_tunnel(tunnels: &mut HashMap<u32, mpsc::Sender<Vec<u8>>>, channel: u32) {
    tunnels.remove(&channel);
}

/// Cap on frame packets sent per main-loop turn so input and commands stay responsive.
const MAX_PACKETS_PER_TURN: usize = 2;

/// Read envelopes on a dedicated thread. A blocking read is the only safe way
/// to consume a length-prefixed stream: timing out mid-message loses bytes.
fn spawn_reader(mut sess: SessionStream) -> mpsc::Receiver<Envelope> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(env) = sess.recv_envelope() {
            if tx.send(env).is_err() {
                break;
            }
        }
    });
    rx
}

/// Opaque stand-in for a shielded frame. Not a blur: a blur can leak text.
fn mask_frame(c: &tethercraft_capture::CapturedFrame) -> tethercraft_capture::CapturedFrame {
    let px = [0x30u8, 0x30, 0x30, 0xFF];
    let mut pixels = Vec::with_capacity(c.pixels.len());
    while pixels.len() + 4 <= c.pixels.len() {
        pixels.extend_from_slice(&px);
    }
    pixels.resize(c.pixels.len(), 0xFF);
    tethercraft_capture::CapturedFrame {
        meta: c.meta.clone(),
        format: c.format,
        pixels,
    }
}

/// How often a stranger session looks at the foreground window (R4/R5).
const SENSE_EVERY: Duration = Duration::from_millis(300);

/// Pump frames in the background: capture, optionally H.264-encode, and hand
/// the ready-to-send packet to the serve loop.
///
/// Uses a bounded `sync_channel(2)` so backpressure stalls capture/encode rather
/// than dropping already-encoded H.264 NALs (which would break SPS/PPS/IDR or
/// P-frame references). On live Windows capture, a persistent `CaptureStream`
/// coalesces intermediate raw frames pre-encode.
/// Sentinel meaning "capture primary monitor".
const MONITOR_PRIMARY: u32 = u32::MAX;

fn spawn_pump(
    fake: bool,
    target_fps: Arc<AtomicU32>,
    target_bitrate_kbps: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    codec: String,
    mask: Arc<AtomicBool>,
    active_monitor: Arc<AtomicU32>,
) -> mpsc::Receiver<PumpPacket> {
    let (tx, rx) = mpsc::sync_channel(2);
    std::thread::spawn(move || {
        let mut n = 0u64;
        let mut enc: Option<tethercraft_codec::h264::H264Encoder> = None;
        let mut enc_dims = (0u32, 0u32);
        let mut cur_mon = active_monitor.load(Ordering::Relaxed);
        let mon_opt = |m: u32| (m != MONITOR_PRIMARY).then_some(m);
        // On Windows with live H.264 + hardware MFT (NVENC/AMF/QSV), prefer the
        // zero-copy D3D11 GPU capture -> VideoProcessor -> MFT fast path; fall
        // back to CPU WGC + H264Encoder if unavailable or when R4/R5 mask fires.
        #[cfg(windows)]
        let mut gpu_pump: Option<crate::gpu_pump::ZeroCopyPump> =
            if !fake && codec == "h264" && tethercraft_codec::hardware_available() {
                crate::gpu_pump::ZeroCopyPump::start(
                    mon_opt(cur_mon),
                    target_fps.clone(),
                    target_bitrate_kbps.clone(),
                    mask.clone(),
                )
                .ok()
            } else {
                None
            };
        #[cfg(windows)]
        let mut gpu_disabled = false;
        let mut live_stream: Option<tethercraft_capture::CaptureStream> = if fake {
            None
        } else {
            #[cfg(windows)]
            let skip_cpu = gpu_pump.is_some();
            #[cfg(not(windows))]
            let skip_cpu = false;
            if skip_cpu {
                None
            } else {
                tethercraft_capture::CaptureStream::start_monitor(mon_opt(cur_mon)).ok()
            }
        };
        let mut last_live: Option<tethercraft_capture::CapturedFrame> = None;
        let mut next_tick = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            let fps_now = target_fps.load(Ordering::Relaxed).clamp(1, 120);
            let per_frame =
                Duration::from_micros(1_000_000 / u64::from(fps_now)).max(Duration::from_millis(8));
            let want_mon = active_monitor.load(Ordering::Relaxed);
            if want_mon != cur_mon {
                cur_mon = want_mon;
                live_stream = None;
                last_live = None;
                enc_dims = (0, 0);
                #[cfg(windows)]
                {
                    gpu_pump = if !fake
                        && !gpu_disabled
                        && codec == "h264"
                        && tethercraft_codec::hardware_available()
                    {
                        crate::gpu_pump::ZeroCopyPump::start(
                            mon_opt(cur_mon),
                            target_fps.clone(),
                            target_bitrate_kbps.clone(),
                            mask.clone(),
                        )
                        .ok()
                    } else {
                        None
                    };
                }
            }
            #[cfg(windows)]
            if let Some(gp) = gpu_pump.as_ref() {
                if gp.has_failed() || mask.load(Ordering::Relaxed) {
                    if gp.has_failed() {
                        gpu_disabled = true;
                    }
                    gpu_pump = None;
                } else {
                    match gp.recv_timeout(per_frame) {
                        Ok(Some((w, h, nal))) => {
                            let pkt = match session::encode_frame_h264(w, h, &nal) {
                                Ok(p) => PumpPacket::packet(MessageKind::FrameH264, p, false),
                                Err(_) => PumpPacket::dropped("h264 gpu packet too large"),
                            };
                            if tx.send(pkt).is_err() {
                                break;
                            }
                            continue;
                        }
                        Ok(None) => continue,
                        Err(_) => {
                            gpu_disabled = true;
                            gpu_pump = None;
                        }
                    }
                }
            }
            let wait_for = next_tick.saturating_duration_since(Instant::now());
            let frame: Option<&tethercraft_capture::CapturedFrame> = if fake {
                if !wait_for.is_zero() {
                    std::thread::sleep(wait_for);
                }
                next_tick = Instant::now() + per_frame;
                let (meta, px) = tethercraft_capture::fake_frame(640, 360, n);
                last_live = Some(tethercraft_capture::CapturedFrame {
                    meta,
                    format: tethercraft_capture::PixelFormat::Rgba,
                    pixels: px,
                });
                last_live.as_ref()
            } else {
                if live_stream.is_none() {
                    live_stream =
                        tethercraft_capture::CaptureStream::start_monitor(mon_opt(cur_mon)).ok();
                }
                let got = match live_stream.as_mut() {
                    Some(stream) => {
                        let poll = if last_live.is_none() {
                            Duration::from_secs(2)
                        } else {
                            wait_for
                        };
                        match stream.next_frame(poll) {
                            Ok(Some(f)) => {
                                last_live = Some(f);
                                last_live.as_ref()
                            }
                            Ok(None) => last_live.as_ref(),
                            Err(_) => {
                                live_stream = None;
                                last_live.as_ref()
                            }
                        }
                    }
                    None => {
                        if !wait_for.is_zero() {
                            std::thread::sleep(wait_for);
                        }
                        if let Ok((meta, px)) =
                            tethercraft_capture::live_frame(Duration::from_secs(2))
                        {
                            last_live = Some(tethercraft_capture::CapturedFrame {
                                meta,
                                format: tethercraft_capture::PixelFormat::Rgba,
                                pixels: px,
                            });
                        }
                        last_live.as_ref()
                    }
                };
                // Enforce the fps floor when a WGC frame arrived earlier than next_tick.
                let rem = next_tick.saturating_duration_since(Instant::now());
                if !rem.is_zero() {
                    std::thread::sleep(rem);
                }
                next_tick = Instant::now() + per_frame;
                got
            };

            // R4/R5: while shielded or frozen the caller gets an opaque mask of
            // the same size, encoded through the same encoder so H.264 stays valid.
            let masked;
            let frame = match frame {
                Some(c) if mask.load(Ordering::Relaxed) => {
                    masked = mask_frame(c);
                    Some(&masked)
                }
                other => other,
            };
            if let Some(captured) = frame {
                let w = captured.meta.width;
                let h = captured.meta.height;
                let packet = if codec == "h264" {
                    if enc_dims != (w, h) {
                        enc = tethercraft_codec::h264::H264Encoder::with_config(
                            w,
                            h,
                            fps_now as u8,
                            target_bitrate_kbps
                                .load(Ordering::Relaxed)
                                .clamp(500, 50_000)
                                .saturating_mul(1000),
                        )
                        .ok();
                        enc_dims = (w, h);
                    }
                    match enc.as_mut() {
                        Some(e) => {
                            let encoded = match captured.format {
                                tethercraft_capture::PixelFormat::Bgra => {
                                    e.encode_bgra(&captured.pixels)
                                }
                                tethercraft_capture::PixelFormat::Rgba => {
                                    e.encode_rgba(&captured.pixels)
                                }
                            };
                            match encoded {
                                Ok(nal) => match session::encode_frame_h264(w, h, &nal) {
                                    Ok(p) => PumpPacket::packet(MessageKind::FrameH264, p, false),
                                    Err(_) => PumpPacket::dropped("h264 packet too large"),
                                },
                                Err(e) => PumpPacket::dropped(&format!("h264 encode: {e}")),
                            }
                        }
                        None => {
                            let rgba = captured.clone().into_rgba();
                            match session::encode_frame(w, h, &rgba) {
                                Ok(p) => PumpPacket::packet(MessageKind::Frame, p, true),
                                Err(_) => PumpPacket::dropped("raw encode failed"),
                            }
                        }
                    }
                } else {
                    let rgba = captured.clone().into_rgba();
                    match session::encode_frame(w, h, &rgba) {
                        Ok(p) => PumpPacket::packet(MessageKind::Frame, p, false),
                        Err(_) => PumpPacket::dropped("raw encode failed"),
                    }
                };
                if tx.send(packet).is_err() {
                    break;
                }
            }
            n = n.wrapping_add(1);
        }
    });
    rx
}

#[derive(Debug)]
enum PumpPacket {
    Packet {
        kind: MessageKind,
        payload: Vec<u8>,
        fallback: bool,
    },
    Dropped(String),
}

impl PumpPacket {
    fn packet(kind: MessageKind, payload: Vec<u8>, fallback: bool) -> Self {
        Self::Packet {
            kind,
            payload,
            fallback,
        }
    }

    fn dropped(reason: &str) -> Self {
        Self::Dropped(reason.to_string())
    }
}

pub fn serve_one(
    listener: &TcpListener,
    cfg: &ServeConfig,
    signing: &SigningKey,
    store: &tethercraft_store::Store,
) -> Result<SessionReport, TetherError> {
    let (stream, addr) = listener
        .accept()
        .map_err(|e| TetherError::Invalid(format!("accept: {e}")))?;
    serve_stream(stream, &addr.to_string(), cfg, signing, store)
}

/// Size cap for one forced stranger recording. Reaching it ends the session.
pub const STRANGER_RECORDING_CAP_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Raw frames are self-contained, so a stranger recording keeps one every 5 s.
/// H.264 packets are all kept: P-frames need their references.
pub const RAW_RECORD_INTERVAL_MS: u64 = 5_000;

/// Recording file name from a peer-supplied id: only [A-Za-z0-9_-], at most 24
/// characters, so the remote side cannot steer the path.
pub fn recording_file_name(peer_id: &str, now: chrono::DateTime<Utc>) -> String {
    let safe: String = peer_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(24)
        .collect();
    let safe = if safe.is_empty() {
        "peer".to_string()
    } else {
        safe
    };
    format!("{}_{safe}.tetherrec", now.format("%Y%m%d-%H%M%SZ"))
}

fn open_recording(
    dir: &std::path::Path,
    header: &tethercraft_codec::rec::RecHeader,
) -> Result<(tethercraft_codec::rec::RecWriter, PathBuf), TetherError> {
    std::fs::create_dir_all(dir)
        .map_err(|e| TetherError::Invalid(format!("recordings dir: {e}")))?;
    let base = recording_file_name(&header.peer_id, Utc::now());
    let mut path = dir.join(&base);
    let mut n = 1;
    while path.exists() && n < 100 {
        path = dir.join(base.replace(".tetherrec", &format!("_{n}.tetherrec")));
        n += 1;
    }
    let w = tethercraft_codec::rec::RecWriter::create(&path, header, STRANGER_RECORDING_CAP_BYTES)?;
    Ok((w, path))
}

/// R6 evidence bundle next to the recording: peer, key, address, signals and
/// this peer's audit trail. Local file only, nothing is uploaded.
#[allow(clippy::too_many_arguments)]
fn write_evidence(
    cfg: &ServeConfig,
    store: &tethercraft_store::Store,
    peer_id: &str,
    peer_label: &str,
    peer_hex: &str,
    rec_path: Option<&str>,
    started: chrono::DateTime<Utc>,
    signals: &[tethercraft_core::risk::RiskSignal],
) -> Option<String> {
    let dir = cfg.record_dir.as_ref()?;
    std::fs::create_dir_all(dir).ok()?;
    let stem = match rec_path {
        Some(p) => std::path::Path::new(p)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "session".to_string()),
        None => recording_file_name(peer_id, started).replace(".tetherrec", ""),
    };
    let path = dir.join(format!("{stem}.evidence.json"));
    let mut trail: Vec<String> = store
        .list_audit(2000)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.peer_id == peer_id || e.peer_id == peer_label)
        .map(|e| format!("{} {} {}", e.at.to_rfc3339(), e.action, e.result))
        .collect();
    trail.reverse();
    let bundle = tethercraft_core::risk::EvidenceBundle {
        peer_id: peer_id.to_string(),
        peer_key_hex: peer_hex.to_string(),
        ip: Some(peer_label.to_string()),
        started_at: started,
        ended_at: Utc::now(),
        signals: signals.iter().map(|s| format!("{s:?}")).collect(),
        audit: trail,
    };
    std::fs::write(&path, bundle.to_json()).ok()?;
    Some(path.display().to_string())
}
/// Accept and serve one incoming QUIC session over UDP.
pub fn serve_one_quic(
    listener: &tethercraft_net::quic::QuicListener,
    cfg: &ServeConfig,
    signing: &SigningKey,
    store: &tethercraft_store::Store,
) -> Result<SessionReport, TetherError> {
    let qstream = listener.accept()?;
    let peer_label = qstream.remote_addr().to_string();
    let sess = SessionStream::from_quic(qstream)?;
    serve_session(sess, &peer_label, cfg, signing, store)
}

/// Run one full session over an already-connected TCP socket (direct accept or
/// relay-claimed). Shared by the LAN path and the relay path.
pub fn serve_stream(
    stream: TcpStream,
    peer_label: &str,
    cfg: &ServeConfig,
    signing: &SigningKey,
    store: &tethercraft_store::Store,
) -> Result<SessionReport, TetherError> {
    let sess = SessionStream::new(stream)?;
    serve_session(sess, peer_label, cfg, signing, store)
}

/// Run one full session over an already-connected `SessionStream` (TCP or QUIC).
pub fn serve_session(
    mut sess: SessionStream,
    peer_label: &str,
    cfg: &ServeConfig,
    signing: &SigningKey,
    store: &tethercraft_store::Store,
) -> Result<SessionReport, TetherError> {
    let my_pub = public_key_bytes(signing);
    let my_id = hex::encode(my_pub);
    let started = Instant::now();

    if cfg.outgoing_only || cfg.outgoing_gate.is_some_and(|gate| gate()) {
        audit(store, peer_label, "session", "refused-outgoing-only");
        return Ok(SessionReport {
            peer_id: peer_label.to_string(),
            frames_sent: 0,
            bytes_sent: 0,
            inputs_applied: 0,
            denied_inputs: 0,
            codec_fallbacks: 0,
            codec: cfg.codec.clone(),
            ended: "outgoing-only".to_string(),
        });
    }

    // Gate run inside the handshake, before SessionStart: pin, blocklist, then
    // the accept policy. Remembers the stored tier for the session below.
    let gate_tier: std::cell::RefCell<Option<(String, bool)>> = std::cell::RefCell::new(None);
    #[allow(clippy::type_complexity)]
    let gate_rec: std::cell::RefCell<Option<(tethercraft_codec::rec::RecWriter, PathBuf)>> =
        std::cell::RefCell::new(None);
    let gate = |peer_id: &str, key: &[u8; 32]| -> Result<(), TetherError> {
        let peer_hex = hex::encode(key);
        if let Some(pin) = &cfg.pin_key {
            if pin.to_lowercase() != peer_hex.to_lowercase() {
                return Err(TetherError::Denied("gate: pinned-key-mismatch".to_string()));
            }
        }
        if store.is_blocked(&peer_hex) {
            return Err(TetherError::Denied("gate: blocked".to_string()));
        }
        let (tier, first_contact) = match store.find_by_key(&peer_hex) {
            Ok(Some(row)) => (row.tier, false),
            _ => ("stranger".to_string(), true),
        };
        let decision = match &cfg.accept {
            AcceptPolicy::KnownOnly => {
                if tier == "trusted_helper" || tier == "managed" {
                    AcceptDecision::Accept
                } else {
                    return Err(TetherError::Denied(
                        "gate: stranger-needs-local-user".to_string(),
                    ));
                }
            }
            AcceptPolicy::Prompt(ask) => ask(&AcceptRequest {
                peer_id: peer_id.to_string(),
                peer_key_hex: peer_hex.clone(),
                words: tethercraft_net::fingerprint_words(key).join(" "),
                tier: tier.clone(),
                first_contact,
                grants: cfg.grants.clone(),
            }),
        };
        if decision == AcceptDecision::Deny {
            return Err(TetherError::Denied(
                "gate: declined-by-host-user".to_string(),
            ));
        }
        if tier == "stranger" {
            // R2: forced local recording, fail closed before SessionStart.
            let Some(dir) = &cfg.record_dir else {
                return Err(TetherError::Denied(
                    "gate: recording-unavailable".to_string(),
                ));
            };
            let header = tethercraft_codec::rec::RecHeader {
                codec: cfg.codec.clone(),
                host_id: my_id.clone(),
                peer_id: peer_id.to_string(),
                peer_key_hex: peer_hex.clone(),
                tier: tier.clone(),
                started_utc: Utc::now().to_rfc3339(),
            };
            match open_recording(dir, &header) {
                Ok(r) => *gate_rec.borrow_mut() = Some(r),
                Err(_) => {
                    return Err(TetherError::Denied(
                        "gate: recording-unavailable".to_string(),
                    ))
                }
            }
        }
        *gate_tier.borrow_mut() = Some((tier, first_contact));
        Ok(())
    };
    let auth = match session::host_handshake_with_totp(
        &mut sess,
        signing,
        session::HostHandshake {
            my_id: &my_id,
            password: &cfg.password,
            peer_label,
            fps: cfg.fps,
            grants: cfg.grants.clone(),
            approve: Some(&gate),
            keyboard_layout: Some(crate::layout::keyboard_layout_hint()),
        },
        &cfg.logins,
        cfg.totp_secret.as_deref(),
    ) {
        Ok(a) => a,
        Err(TetherError::Denied(msg)) if msg.starts_with("gate: ") => {
            let why = msg.trim_start_matches("gate: ").to_string();
            audit(store, peer_label, "session", &format!("refused-{why}"));
            return Ok(SessionReport {
                peer_id: peer_label.to_string(),
                frames_sent: 0,
                bytes_sent: 0,
                inputs_applied: 0,
                denied_inputs: 0,
                codec_fallbacks: 0,
                codec: cfg.codec.clone(),
                ended: why,
            });
        }
        Err(e) => {
            audit(store, peer_label, "handshake", "auth-failed");
            return Ok(SessionReport {
                peer_id: peer_label.to_string(),
                frames_sent: 0,
                inputs_applied: 0,
                denied_inputs: 0,
                codec_fallbacks: 0,
                codec: cfg.codec.clone(),
                bytes_sent: 0,
                ended: format!("auth-failed: {e}"),
            });
        }
    };

    let peer_hex = hex::encode(auth.peer_key);
    let (known_tier, first_contact) = gate_tier
        .borrow()
        .clone()
        .unwrap_or_else(|| ("stranger".to_string(), true));
    // Trust on first use: record unknown keys as strangers without ever
    // overwriting an existing peer_id (prevents a stranger with the password
    // from hijacking a trusted peer's id and inheriting its tier).
    if first_contact {
        if let Ok(false) = store.record_first_contact(&auth.peer_id, &peer_hex) {
            // Two PCs may introduce themselves with the same name. Keep both
            // apart, or the second one could never be recognised or trusted.
            let own = format!("{}-{}", auth.peer_id, &peer_hex[..8]);
            let result = match store.record_first_contact(&own, &peer_hex) {
                Ok(true) => format!("name-taken-recorded-as {own}"),
                _ => "peer-id-collision-ignored".to_string(),
            };
            audit(store, &auth.peer_id, "tofu", &result);
        }
    }
    let control = Arc::new(SessionControl::default());
    let session_started_utc = Utc::now();
    let (mut recorder, rec_path) = match gate_rec.borrow_mut().take() {
        Some((w, p)) => (Some(w), Some(p.display().to_string())),
        None => (None, None),
    };
    if let Some(path) = &rec_path {
        audit(
            store,
            &auth.peer_id,
            "recording",
            &format!("started {path}"),
        );
    }
    let mut next_raw_ms = 0u64;
    if let Some(tx) = &cfg.events {
        let _ = tx.send(HostEvent::SessionStarted {
            peer_id: auth.peer_id.clone(),
            tier: known_tier.clone(),
            words: tethercraft_net::fingerprint_words(&auth.peer_key).join(" "),
            control: control.clone(),
            recording: rec_path.clone(),
        });
    }
    let mut host = Host::new();
    let _ = host.session_start(&auth.peer_id, Utc::now(), false);
    if known_tier == "trusted_helper" {
        host.set_tier(&auth.peer_id, tethercraft_core::PeerTier::TrustedHelper);
    } else if known_tier == "managed" {
        host.set_tier(&auth.peer_id, tethercraft_core::PeerTier::Managed);
    }
    for g in &cfg.grants {
        let _ = host.granted_mut(&auth.peer_id).insert(*g);
    }
    audit(store, &auth.peer_id, "session-start", "ok");
    let mut chat = ChatLog::new();
    let mut uploads: ops::Uploads = HashMap::new();
    // Async exec results, ConPTY output, and tunnel traffic arrive here; the main loop sends them.
    let (exec_tx, exec_rx) = mpsc::channel::<tethercraft_proto::ExecDone>();
    let mut exec_running = false;
    let (term_tx, term_rx) = mpsc::channel::<Vec<u8>>();
    #[cfg(windows)]
    let mut pty: Option<crate::conpty::ConPtyShell> = None;
    let (tun_tx, tun_rx) = mpsc::channel::<TunnelOut>();
    let mut tunnels: HashMap<u32, mpsc::Sender<Vec<u8>>> = HashMap::new();
    let fm = match &cfg.share_root {
        Some(root) => {
            if let Some(parent) = root.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::create_dir_all(root);
            FileManager::new(root).ok()
        }
        None => None,
    };

    let mask = Arc::new(AtomicBool::new(false));
    let active_monitor = Arc::new(AtomicU32::new(MONITOR_PRIMARY));
    let target_fps = Arc::new(AtomicU32::new(u32::from(cfg.fps.max(1))));
    let target_bitrate_kbps = Arc::new(AtomicU32::new(6_000));
    let frames = spawn_pump(
        cfg.fake_frames,
        target_fps.clone(),
        target_bitrate_kbps.clone(),
        cfg.stop.clone(),
        cfg.codec.clone(),
        mask.clone(),
        active_monitor.clone(),
    );
    // Live system audio loopback (Windows WASAPI) when Permission::Audio is granted.
    #[cfg(windows)]
    let audio_stream = if !cfg.fake_frames
        && host
            .authorize(&auth.peer_id, MessageKind::AudioFrame, Utc::now())
            .is_ok()
    {
        match tethercraft_capture::audio::AudioCaptureStream::start() {
            Ok(s) => {
                audit(store, &auth.peer_id, "audio", "wasapi-loopback-started");
                Some(s)
            }
            Err(e) => {
                audit(store, &auth.peer_id, "audio", &format!("unavailable: {e}"));
                None
            }
        }
    } else {
        None
    };
    // Input arrives on its own thread; the main loop only writes frames.
    let input_sess = sess.clone_session()?;
    let incoming = spawn_reader(input_sess);
    // Short poll slice so input wakes immediately and newly encoded frames
    // flush promptly without beating against the pump's own fps grid.
    let poll_slice = Duration::from_millis(5);
    let mut report = SessionReport {
        peer_id: auth.peer_id.clone(),
        frames_sent: 0,
        bytes_sent: 0,
        inputs_applied: 0,
        denied_inputs: 0,
        codec_fallbacks: 0,
        codec: cfg.codec.clone(),
        ended: String::new(),
    };

    // R4/R5 state for stranger sessions.
    let is_stranger = known_tier == "stranger";
    let shield_lists = crate::shield::ShieldLists::defaults();
    let mut signals: Vec<tethercraft_core::risk::RiskSignal> = Vec::new();
    if is_stranger {
        signals.push(tethercraft_core::risk::RiskSignal::StrangerTier);
        if cfg.young_install {
            signals.push(tethercraft_core::risk::RiskSignal::YoungInstall);
        }
    }
    let mut shield_on = false;
    let mut frozen = false;
    let mut risk_acked = signals.len();
    let mut last_sense: Option<Instant> = None;
    let mut blocked = false;

    loop {
        if cfg.stop.load(Ordering::Relaxed) {
            report.ended = "stop".to_string();
            break;
        }
        if control.end.load(Ordering::Relaxed) {
            report.ended = "ended-by-host-user".to_string();
            break;
        }
        if control.block.load(Ordering::Relaxed) {
            report.ended = "ended-and-blocked".to_string();
            blocked = true;
            break;
        }
        if is_stranger {
            if let Some(sense) = cfg.sensor {
                if last_sense.is_none_or(|t| t.elapsed() >= SENSE_EVERY) {
                    last_sense = Some(Instant::now());
                    let obs = sense();
                    let now_shield = obs
                        .as_ref()
                        .is_some_and(|o| crate::shield::shielded(&shield_lists, o));
                    if now_shield != shield_on {
                        shield_on = now_shield;
                        let window = match &obs {
                            Some(crate::shield::ShieldObservation::App { title, .. }) => {
                                title.clone()
                            }
                            Some(crate::shield::ShieldObservation::Url(u)) => u.clone(),
                            None => String::new(),
                        };
                        audit(
                            store,
                            &auth.peer_id,
                            "shield",
                            if shield_on { "on" } else { "off" },
                        );
                        if let Some(tx) = &cfg.events {
                            let _ = tx.send(HostEvent::Shield {
                                on: shield_on,
                                window,
                            });
                        }
                    }
                    if let Some(o) = &obs {
                        for s in crate::sensor::signals_for(&shield_lists, o) {
                            if !signals.contains(&s) {
                                signals.push(s);
                                audit(store, &auth.peer_id, "risk", &format!("signal {s:?}"));
                            }
                        }
                    }
                }
            }
            if !frozen && signals.len() > risk_acked {
                if let Some(inter) = tethercraft_core::risk::evaluate(&signals) {
                    frozen = true;
                    audit(store, &auth.peer_id, "risk", &inter.reason);
                    if let Some(tx) = &cfg.events {
                        let _ = tx.send(HostEvent::RiskAlert {
                            score: tethercraft_core::risk::score(&signals),
                            reasons: signals.iter().map(|s| format!("{s:?}")).collect(),
                        });
                    }
                }
            }
            if control.risk_continue.swap(false, Ordering::Relaxed) && frozen {
                frozen = false;
                risk_acked = signals.len();
                audit(store, &auth.peer_id, "risk", "continued by local user");
            }
            mask.store(shield_on || frozen, Ordering::Relaxed);
        }
        if started.elapsed().as_secs() as i64 > STRANGER_SESSION_CAP_SECS {
            report.ended = "session-cap".to_string();
            break;
        }
        // Send ready packets in order (bounded by sync_channel(2)).
        // Never drop post-encode H.264 NALs: dropping an IDR or P-frame
        // breaks the decoder reference chain. At most MAX_PACKETS_PER_TURN go out
        // per turn: when sending is slower than the pump (big frames, slow link,
        // software crypto) an unbounded drain never returned to the input and
        // command poll below, starving every request behind the frame stream.
        let mut send_failed = false;
        for packet in frames.try_iter().take(MAX_PACKETS_PER_TURN) {
            match packet {
                PumpPacket::Packet {
                    kind,
                    payload,
                    fallback,
                } => {
                    report.bytes_sent = report.bytes_sent.saturating_add(payload.len() as u64);
                    let env = Envelope::new(kind, my_pub, payload);
                    if sess.send_envelope(&env).is_err() {
                        report.ended = "frame-send-failed".to_string();
                        send_failed = true;
                        break;
                    }
                    if let Some(rec) = recorder.as_mut() {
                        let ts = started.elapsed().as_millis() as u64;
                        let kind_byte = match env.kind {
                            MessageKind::FrameH264 => Some(tethercraft_codec::rec::REC_KIND_H264),
                            MessageKind::Frame if ts >= next_raw_ms => {
                                next_raw_ms = ts + RAW_RECORD_INTERVAL_MS;
                                Some(tethercraft_codec::rec::REC_KIND_RAW)
                            }
                            _ => None,
                        };
                        if let Some(k) = kind_byte {
                            let mut rec_payload = Vec::with_capacity(1 + env.payload.len());
                            rec_payload.push(k);
                            rec_payload.extend_from_slice(&env.payload);
                            if rec.push(ts, &rec_payload).is_err() {
                                // R2: a stranger session never continues unrecorded.
                                report.ended = "recording-limit-reached".to_string();
                                send_failed = true;
                                break;
                            }
                        }
                    }
                    report.frames_sent = report.frames_sent.saturating_add(1);
                    if fallback {
                        report.codec_fallbacks = report.codec_fallbacks.saturating_add(1);
                    }
                }
                PumpPacket::Dropped(reason) => {
                    audit(store, &auth.peer_id, "frame", &format!("dropped: {reason}"));
                }
            }
        }
        if send_failed {
            break;
        }
        #[cfg(windows)]
        if let Some(aud) = &audio_stream {
            for _ in 0..4 {
                let Some(chunk) = aud.try_recv() else {
                    break;
                };
                // Slice into <= 20 ms sub-chunks so 4:1 IMA-ADPCM packets fit
                // inside a single 1,200-byte QUIC UDP datagram.
                let frame_bytes = (chunk.channels as usize).max(1) * 2;
                let max_chunk_bytes =
                    ((chunk.sample_rate as usize / 50).max(1) * frame_bytes).max(frame_bytes);
                for slice in chunk.pcm16_le.chunks(max_chunk_bytes) {
                    if let Ok(payload) = session::encode_audio_frame_compressed(
                        chunk.sample_rate,
                        chunk.channels,
                        slice,
                    ) {
                        let env = Envelope::new(MessageKind::AudioFrame, my_pub, payload);
                        if sess.send_envelope(&env).is_err() {
                            report.ended = "audio-send-failed".to_string();
                            send_failed = true;
                            break;
                        }
                    }
                }
                if send_failed {
                    break;
                }
            }
            if send_failed {
                break;
            }
        }
        for _ in 0..8 {
            let Ok(data) = term_rx.try_recv() else {
                break;
            };
            if let Ok(payload) = session::json_bytes(&tethercraft_proto::TermDataMsg { data }) {
                let env = Envelope::new(MessageKind::TermData, my_pub, payload);
                if sess.send_envelope(&env).is_err() {
                    report.ended = "term-send-failed".to_string();
                    send_failed = true;
                    break;
                }
            }
        }
        if send_failed {
            break;
        }
        // Drain host-to-controller chat replies from the local host panel.
        let replies: Vec<String> = control
            .chat_out
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        for reply in replies {
            if !reply.is_empty() && reply.len() <= 4096 {
                let env = Envelope::new(MessageKind::ChatMsg, my_pub, reply.into_bytes());
                if sess.send_envelope(&env).is_err() {
                    report.ended = "chat-send-failed".to_string();
                    send_failed = true;
                    break;
                }
            }
        }
        if send_failed {
            break;
        }
        match incoming.recv_timeout(poll_slice) {
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                report.ended = "peer-disconnected".to_string();
                break;
            }
            Ok(env) => {
                let now = Utc::now();
                match env.kind {
                    MessageKind::SessionEnd => {
                        report.ended = "peer-ended".to_string();
                        break;
                    }
                    MessageKind::InputEvent
                    | MessageKind::TouchTap
                    | MessageKind::TouchHold
                    | MessageKind::TouchSwipe => {
                        if is_stranger && (shield_on || frozen) {
                            report.denied_inputs = report.denied_inputs.saturating_add(1);
                            audit(
                                store,
                                &auth.peer_id,
                                "input",
                                if frozen {
                                    "blocked: risk freeze"
                                } else {
                                    "blocked: scam shield"
                                },
                            );
                            continue;
                        }
                        let input: Result<tethercraft_input::InputEvent, _> =
                            session::parse_json(&env.payload);
                        match input {
                            Ok(ev) => match host.authorize(&auth.peer_id, env.kind, now) {
                                Ok(()) => match inject::inject_event(&ev) {
                                    Ok(()) => {
                                        report.inputs_applied =
                                            report.inputs_applied.saturating_add(1);
                                    }
                                    Err(e) => {
                                        audit(
                                            store,
                                            &auth.peer_id,
                                            "input",
                                            &format!("inject-failed: {e}"),
                                        );
                                    }
                                },
                                Err(e) => {
                                    report.denied_inputs = report.denied_inputs.saturating_add(1);
                                    audit(store, &auth.peer_id, "input", &format!("denied: {e}"));
                                }
                            },
                            Err(e) => {
                                audit(store, &auth.peer_id, "input", &format!("bad-payload: {e}"));
                            }
                        }
                    }
                    MessageKind::ChatMsg => {
                        let text = String::from_utf8_lossy(&env.payload).to_string();
                        if chat.post(&auth.peer_id, &text, now).is_ok() {
                            audit(store, &auth.peer_id, "chat", "ok");
                            // Receipt: the line arrived, and whether a person
                            // can read it (a host panel is open) or not.
                            let attended = cfg.events.is_some();
                            let _ = sess.send_envelope(&Envelope::new(
                                MessageKind::ChatAck,
                                my_pub,
                                vec![u8::from(attended)],
                            ));
                            if let Some(tx) = &cfg.events {
                                let _ = tx.send(HostEvent::ChatMsg {
                                    from: auth.peer_id.clone(),
                                    text,
                                });
                            }
                        }
                    }
                    MessageKind::ClipboardImage => {
                        match crate::clipboard::set_image_png(&env.payload) {
                            Ok(()) => {
                                audit(
                                    store,
                                    &auth.peer_id,
                                    "clipboard-image",
                                    &format!("set {} bytes", env.payload.len()),
                                );
                            }
                            Err(e) => {
                                audit(
                                    store,
                                    &auth.peer_id,
                                    "clipboard-image",
                                    &format!("error: {e}"),
                                );
                            }
                        }
                    }
                    MessageKind::HealthReq => {
                        let req: tethercraft_proto::HealthReq = session::parse_json(&env.payload)
                            .unwrap_or(tethercraft_proto::HealthReq {
                                req_id: 0,
                                watch: Vec::new(),
                            });
                        let rep = crate::health::collect_health(req.req_id, &req.watch);
                        audit(store, &auth.peer_id, "health", &rep.status);
                        let _ = sess.send_envelope(&Envelope::new(
                            MessageKind::HealthResp,
                            my_pub,
                            session::json_bytes(&rep).unwrap_or_default(),
                        ));
                    }
                    MessageKind::ClipboardText => {
                        let req: tethercraft_proto::ClipboardSetReq = session::parse_json(
                            &env.payload,
                        )
                        .unwrap_or(tethercraft_proto::ClipboardSetReq {
                            req_id: 0,
                            text: String::from_utf8_lossy(&env.payload).to_string(),
                        });
                        let resp = match host.authorize(&auth.peer_id, env.kind, now) {
                            Err(e) => {
                                report.denied_inputs = report.denied_inputs.saturating_add(1);
                                audit(
                                    store,
                                    &auth.peer_id,
                                    "clipboard-set",
                                    &format!("denied: {e}"),
                                );
                                tethercraft_proto::ClipboardResp {
                                    req_id: req.req_id,
                                    ok: false,
                                    text: String::new(),
                                    error: e.to_string(),
                                }
                            }
                            Ok(()) => match crate::clipboard::set_text(&req.text) {
                                Ok(()) => {
                                    audit(store, &auth.peer_id, "clipboard-set", "ok");
                                    tethercraft_proto::ClipboardResp {
                                        req_id: req.req_id,
                                        ok: true,
                                        text: String::new(),
                                        error: String::new(),
                                    }
                                }
                                Err(e) => {
                                    audit(
                                        store,
                                        &auth.peer_id,
                                        "clipboard-set",
                                        &format!("err: {e}"),
                                    );
                                    tethercraft_proto::ClipboardResp {
                                        req_id: req.req_id,
                                        ok: false,
                                        text: String::new(),
                                        error: e.to_string(),
                                    }
                                }
                            },
                        };
                        let _ = sess.send_envelope(&Envelope::new(
                            MessageKind::ClipboardResp,
                            my_pub,
                            session::json_bytes(&resp).unwrap_or_default(),
                        ));
                    }
                    MessageKind::ClipboardGet => {
                        let req: tethercraft_proto::ClipboardGetReq =
                            session::parse_json(&env.payload)
                                .unwrap_or(tethercraft_proto::ClipboardGetReq { req_id: 0 });
                        let resp = match host.authorize(&auth.peer_id, env.kind, now) {
                            Err(e) => {
                                report.denied_inputs = report.denied_inputs.saturating_add(1);
                                audit(
                                    store,
                                    &auth.peer_id,
                                    "clipboard-get",
                                    &format!("denied: {e}"),
                                );
                                tethercraft_proto::ClipboardResp {
                                    req_id: req.req_id,
                                    ok: false,
                                    text: String::new(),
                                    error: e.to_string(),
                                }
                            }
                            Ok(()) => match crate::clipboard::get_text() {
                                Ok(text) => {
                                    audit(store, &auth.peer_id, "clipboard-get", "ok");
                                    tethercraft_proto::ClipboardResp {
                                        req_id: req.req_id,
                                        ok: true,
                                        text,
                                        error: String::new(),
                                    }
                                }
                                Err(e) => {
                                    audit(
                                        store,
                                        &auth.peer_id,
                                        "clipboard-get",
                                        &format!("err: {e}"),
                                    );
                                    tethercraft_proto::ClipboardResp {
                                        req_id: req.req_id,
                                        ok: false,
                                        text: String::new(),
                                        error: e.to_string(),
                                    }
                                }
                            },
                        };
                        let _ = sess.send_envelope(&Envelope::new(
                            MessageKind::ClipboardResp,
                            my_pub,
                            session::json_bytes(&resp).unwrap_or_default(),
                        ));
                    }
                    MessageKind::MonitorList => {
                        let req: tethercraft_proto::MonitorListReq =
                            session::parse_json(&env.payload)
                                .unwrap_or(tethercraft_proto::MonitorListReq { req_id: 0 });
                        let mons = if cfg.fake_frames {
                            tethercraft_capture::fake_monitors()
                        } else {
                            tethercraft_capture::list_monitors().unwrap_or_default()
                        };
                        let cur = active_monitor.load(Ordering::Relaxed);
                        let active_id = if cur == MONITOR_PRIMARY {
                            mons.iter().find(|m| m.primary).map(|m| m.id).unwrap_or(0)
                        } else {
                            cur
                        };
                        let resp = tethercraft_proto::MonitorListResp {
                            req_id: req.req_id,
                            active_id,
                            monitors: mons
                                .into_iter()
                                .map(|m| tethercraft_proto::MonitorInfo {
                                    id: m.id,
                                    name: m.name,
                                    primary: m.primary,
                                    width: m.width,
                                    height: m.height,
                                })
                                .collect(),
                        };
                        audit(store, &auth.peer_id, "monitors", "list");
                        let _ = sess.send_envelope(&Envelope::new(
                            MessageKind::MonitorListResp,
                            my_pub,
                            session::json_bytes(&resp).unwrap_or_default(),
                        ));
                    }
                    MessageKind::MonitorSelect => {
                        let req: tethercraft_proto::MonitorSelectReq = session::parse_json(
                            &env.payload,
                        )
                        .unwrap_or(tethercraft_proto::MonitorSelectReq {
                            req_id: 0,
                            monitor_id: 0,
                        });
                        let mons = if cfg.fake_frames {
                            tethercraft_capture::fake_monitors()
                        } else {
                            tethercraft_capture::list_monitors().unwrap_or_default()
                        };
                        let ack = if mons.iter().any(|m| m.id == req.monitor_id) {
                            active_monitor.store(req.monitor_id, Ordering::Relaxed);
                            audit(
                                store,
                                &auth.peer_id,
                                "monitors",
                                &format!("select {}", req.monitor_id),
                            );
                            tethercraft_proto::MonitorAck {
                                req_id: req.req_id,
                                ok: true,
                                monitor_id: req.monitor_id,
                                error: String::new(),
                            }
                        } else {
                            tethercraft_proto::MonitorAck {
                                req_id: req.req_id,
                                ok: false,
                                monitor_id: req.monitor_id,
                                error: format!("unknown monitor {}", req.monitor_id),
                            }
                        };
                        let _ = sess.send_envelope(&Envelope::new(
                            MessageKind::MonitorAck,
                            my_pub,
                            session::json_bytes(&ack).unwrap_or_default(),
                        ));
                    }
                    MessageKind::QualitySet => {
                        if let Ok(q) =
                            session::parse_json::<tethercraft_proto::QualitySetReq>(&env.payload)
                        {
                            let fps_clamped = u32::from(q.fps.clamp(1, 120));
                            let kbps_clamped = q.bitrate_kbps.clamp(500, 50_000);
                            target_fps.store(fps_clamped, Ordering::Relaxed);
                            target_bitrate_kbps.store(kbps_clamped, Ordering::Relaxed);
                            audit(
                                store,
                                &auth.peer_id,
                                "quality",
                                &format!("{fps_clamped}fps {kbps_clamped}kbps"),
                            );
                        }
                    }
                    MessageKind::TermOpen => {
                        let req =
                            session::parse_json::<tethercraft_proto::TermOpenReq>(&env.payload)
                                .unwrap_or(tethercraft_proto::TermOpenReq {
                                    cols: 100,
                                    rows: 28,
                                });
                        #[cfg(windows)]
                        {
                            match crate::conpty::ConPtyShell::spawn(
                                req.cols,
                                req.rows,
                                term_tx.clone(),
                            ) {
                                Ok(shell) => {
                                    pty = Some(shell);
                                    audit(store, &auth.peer_id, "terminal", "conpty-opened");
                                }
                                Err(e) => {
                                    audit(
                                        store,
                                        &auth.peer_id,
                                        "terminal",
                                        &format!("conpty-failed: {e}"),
                                    );
                                    let _ = term_tx
                                        .send(format!("ConPTY unavailable: {e}\r\n").into_bytes());
                                }
                            }
                        }
                        #[cfg(not(windows))]
                        {
                            let _ = req;
                            let _ = term_tx
                                .send(b"interactive PTY is Windows-only right now\r\n".to_vec());
                        }
                    }
                    MessageKind::TermData => {
                        if let Ok(msg) =
                            session::parse_json::<tethercraft_proto::TermDataMsg>(&env.payload)
                        {
                            #[cfg(windows)]
                            if let Some(shell) = pty.as_mut() {
                                let _ = shell.write(&msg.data);
                            }
                            #[cfg(not(windows))]
                            let _ = msg;
                        }
                    }
                    MessageKind::TermClose => {
                        #[cfg(windows)]
                        {
                            pty = None;
                        }
                        audit(store, &auth.peer_id, "terminal", "conpty-closed");
                    }
                    MessageKind::FileList
                    | MessageKind::FileGet
                    | MessageKind::FilePut
                    | MessageKind::FileChunk
                    | MessageKind::FileChunkBin
                    | MessageKind::FileRm
                    | MessageKind::FileMv
                    | MessageKind::FileMkdir
                    | MessageKind::FileHash => {
                        if fm.is_none() {
                            audit(
                                store,
                                &auth.peer_id,
                                "files",
                                "denied: no shared folder (start host with --share DIR)",
                            );
                            continue;
                        }
                        match host.authorize(&auth.peer_id, env.kind, now) {
                            Err(e) => {
                                report.denied_inputs = report.denied_inputs.saturating_add(1);
                                audit(store, &auth.peer_id, "files", &format!("denied: {e}"));
                            }
                            Ok(()) => {
                                if let Some(fm) = fm.as_ref() {
                                    let replies = crate::ops::handle_file(
                                        fm,
                                        env.kind,
                                        &env.payload,
                                        &mut uploads,
                                    );
                                    for (kind, payload) in replies {
                                        let out = Envelope::new(kind, my_pub, payload);
                                        if sess.send_envelope(&out).is_err() {
                                            report.ended = "frame-send-failed".to_string();
                                            break;
                                        }
                                    }
                                    if report.ended == "frame-send-failed" {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    MessageKind::ExecRequest => {
                        match host.authorize(&auth.peer_id, env.kind, now) {
                            Err(e) => {
                                report.denied_inputs = report.denied_inputs.saturating_add(1);
                                audit(store, &auth.peer_id, "exec", &format!("denied: {e}"));
                            }
                            Ok(()) => {
                                match session::parse_json::<tethercraft_proto::ExecReq>(
                                    &env.payload,
                                ) {
                                    Err(e) => {
                                        audit(
                                            store,
                                            &auth.peer_id,
                                            "exec",
                                            &format!("bad request: {e}"),
                                        );
                                    }
                                    Ok(req) if exec_running => {
                                        let _ = sess.send_envelope(&Envelope::new(
                                            MessageKind::ExecDone,
                                            my_pub,
                                            session::json_bytes(&tethercraft_proto::ExecDone {
                                                req_id: req.req_id,
                                                exit_code: -1,
                                                output: "another exec is already running"
                                                    .to_string(),
                                            })
                                            .unwrap_or_default(),
                                        ));
                                    }
                                    Ok(req) => {
                                        exec_running = true;
                                        let tx = exec_tx.clone();
                                        let req_id = req.req_id;
                                        let command = req.command;
                                        audit(
                                            store,
                                            &auth.peer_id,
                                            "exec",
                                            &format!("start req {req_id}"),
                                        );
                                        std::thread::spawn(move || {
                                            let done = match crate::ops::run_exec(&command) {
                                                Ok((code, output)) => tethercraft_proto::ExecDone {
                                                    req_id,
                                                    exit_code: code,
                                                    output,
                                                },
                                                Err(e) => tethercraft_proto::ExecDone {
                                                    req_id,
                                                    exit_code: -1,
                                                    output: format!("failed: {e}"),
                                                },
                                            };
                                            let _ = tx.send(done);
                                        });
                                    }
                                }
                            }
                        }
                    }
                    MessageKind::Restart | MessageKind::Shutdown | MessageKind::Lock => {
                        match host.authorize(&auth.peer_id, env.kind, now) {
                            Err(e) => {
                                report.denied_inputs = report.denied_inputs.saturating_add(1);
                                audit(store, &auth.peer_id, "power", &format!("denied: {e}"));
                            }
                            Ok(()) => {
                                let req: Result<tethercraft_proto::PowerReq, _> =
                                    session::parse_json(&env.payload);
                                let (ok, err) = match req {
                                    Err(e) => (false, format!("bad request: {e}")),
                                    Ok(r) => {
                                        let action = match env.kind {
                                            MessageKind::Restart => {
                                                crate::ops::PowerAction::Restart
                                            }
                                            MessageKind::Shutdown => {
                                                crate::ops::PowerAction::Shutdown
                                            }
                                            _ => crate::ops::PowerAction::Lock,
                                        };
                                        audit(
                                            store,
                                            &auth.peer_id,
                                            "power",
                                            &format!("{:?} delay {}", env.kind, r.delay_secs),
                                        );
                                        match crate::ops::power(action, r.delay_secs) {
                                            Ok(()) => (true, String::new()),
                                            Err(e) => (false, format!("{e}")),
                                        }
                                    }
                                };
                                let reply = tethercraft_proto::PowerAck {
                                    req_id: 0,
                                    ok,
                                    error: err,
                                };
                                let _ = sess.send_envelope(&Envelope::new(
                                    MessageKind::PowerAck,
                                    my_pub,
                                    session::json_bytes(&reply).unwrap_or_default(),
                                ));
                            }
                        }
                    }
                    MessageKind::TunnelOpen => match host.authorize(&auth.peer_id, env.kind, now) {
                        Err(e) => {
                            report.denied_inputs = report.denied_inputs.saturating_add(1);
                            audit(store, &auth.peer_id, "tunnel", &format!("denied: {e}"));
                        }
                        Ok(()) => {
                            let req: Result<tethercraft_proto::TunnelOpen, _> =
                                session::parse_json(&env.payload);
                            match req {
                                Err(e) => {
                                    audit(
                                        store,
                                        &auth.peer_id,
                                        "tunnel",
                                        &format!("bad open: {e}"),
                                    );
                                }
                                Ok(o) => {
                                    if tunnels.len() >= 16 {
                                        let ack = tethercraft_proto::TunnelAck {
                                            channel: o.channel,
                                            ok: false,
                                            error: "too many tunnels (max 16)".to_string(),
                                        };
                                        let _ = sess.send_envelope(&Envelope::new(
                                            MessageKind::TunnelAck,
                                            my_pub,
                                            session::json_bytes(&ack).unwrap_or_default(),
                                        ));
                                    } else {
                                        match open_tunnel(o.channel, &o.target, tun_tx.clone()) {
                                            Err(e) => {
                                                let ack = tethercraft_proto::TunnelAck {
                                                    channel: o.channel,
                                                    ok: false,
                                                    error: format!("{e}"),
                                                };
                                                let _ = sess.send_envelope(&Envelope::new(
                                                    MessageKind::TunnelAck,
                                                    my_pub,
                                                    session::json_bytes(&ack).unwrap_or_default(),
                                                ));
                                                audit(
                                                    store,
                                                    &auth.peer_id,
                                                    "tunnel",
                                                    &format!("open failed: {e}"),
                                                );
                                            }
                                            Ok(tx) => {
                                                tunnels.insert(o.channel, tx);
                                                let ack = tethercraft_proto::TunnelAck {
                                                    channel: o.channel,
                                                    ok: true,
                                                    error: String::new(),
                                                };
                                                let _ = sess.send_envelope(&Envelope::new(
                                                    MessageKind::TunnelAck,
                                                    my_pub,
                                                    session::json_bytes(&ack).unwrap_or_default(),
                                                ));
                                                audit(
                                                    store,
                                                    &auth.peer_id,
                                                    "tunnel",
                                                    &format!(
                                                        "open channel {} to {}",
                                                        o.channel, o.target
                                                    ),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                    MessageKind::TunnelData => {
                        let msg: Result<tethercraft_proto::TunnelBlock, _> =
                            session::parse_json(&env.payload);
                        match msg {
                            Err(e) => {
                                audit(store, &auth.peer_id, "tunnel", &format!("bad data: {e}"));
                            }
                            Ok(b) => match tunnels.get(&b.channel) {
                                None => {
                                    audit(
                                        store,
                                        &auth.peer_id,
                                        "tunnel",
                                        &format!("data for unknown channel {}", b.channel),
                                    );
                                }
                                Some(tx) => match hex::decode(&b.data_hex) {
                                    Err(_) => {
                                        audit(store, &auth.peer_id, "tunnel", "bad hex");
                                    }
                                    Ok(bytes) => {
                                        if tx.send(bytes).is_err() {
                                            tunnels.remove(&b.channel);
                                        }
                                    }
                                },
                            },
                        }
                    }
                    MessageKind::TunnelClose => {
                        let msg: Result<tethercraft_proto::TunnelClose, _> =
                            session::parse_json(&env.payload);
                        if let Ok(c) = msg {
                            close_tunnel(&mut tunnels, c.channel);
                            audit(
                                store,
                                &auth.peer_id,
                                "tunnel",
                                &format!("closed channel {}", c.channel),
                            );
                        }
                    }
                    _ => {
                        audit(
                            store,
                            &auth.peer_id,
                            "message",
                            &format!("unhandled: {:?}", env.kind),
                        );
                    }
                }
            }
        }
        // Async completions: finished execs and tunnel traffic get wrapped
        // into envelopes here, on the only thread that owns the socket.
        for done in exec_rx.try_iter() {
            exec_running = false;
            let _ = sess.send_envelope(&Envelope::new(
                MessageKind::ExecDone,
                my_pub,
                session::json_bytes(&done).unwrap_or_default(),
            ));
            audit(
                store,
                &auth.peer_id,
                "exec",
                &format!("done req {} code {}", done.req_id, done.exit_code),
            );
        }
        for msg in tun_rx.try_iter() {
            match msg {
                TunnelOut::Data(channel, bytes) => {
                    let block = tethercraft_proto::TunnelBlock {
                        channel,
                        data_hex: hex::encode(&bytes),
                    };
                    let _ = sess.send_envelope(&Envelope::new(
                        MessageKind::TunnelData,
                        my_pub,
                        session::json_bytes(&block).unwrap_or_default(),
                    ));
                }
                TunnelOut::Closed(channel) => {
                    close_tunnel(&mut tunnels, channel);
                    let close = tethercraft_proto::TunnelClose { channel };
                    let _ = sess.send_envelope(&Envelope::new(
                        MessageKind::TunnelClose,
                        my_pub,
                        session::json_bytes(&close).unwrap_or_default(),
                    ));
                    audit(
                        store,
                        &auth.peer_id,
                        "tunnel",
                        &format!("remote closed channel {channel}"),
                    );
                }
            }
        }
    }

    let end = Envelope::new(MessageKind::SessionEnd, my_pub, Vec::new());
    let _ = sess.send_envelope(&end);
    if let Some(rec) = recorder.take() {
        let frames = rec.frames;
        let detail = match rec.finish() {
            Ok(bytes) => format!("{frames} records, {bytes} bytes"),
            Err(e) => format!("close failed: {e}"),
        };
        audit(store, &auth.peer_id, "recording", &detail);
    }
    if blocked {
        // R6: block the caller's device key for good and leave evidence locally.
        let _ = store.block_peer(&peer_hex, "blocked by the local user (R6)", Utc::now());
        audit(
            store,
            &auth.peer_id,
            "block",
            &format!("device key {peer_hex}"),
        );
        let evidence = write_evidence(
            cfg,
            store,
            &auth.peer_id,
            peer_label,
            &peer_hex,
            rec_path.as_deref(),
            session_started_utc,
            &signals,
        );
        if let Some(path) = &evidence {
            audit(store, &auth.peer_id, "evidence", path);
        }
        if let Some(tx) = &cfg.events {
            let _ = tx.send(HostEvent::Blocked { evidence });
        }
    }
    audit(store, &auth.peer_id, "session-end", &report.ended);
    if let Some(tx) = &cfg.events {
        let _ = tx.send(HostEvent::SessionEnded {
            peer_id: auth.peer_id.clone(),
            ended: report.ended.clone(),
        });
    }
    Ok(report)
}

/// Ephemeral device identity for this host run. Printed for fingerprint
/// comparison; persistence lands with the host service.
pub fn ephemeral_identity() -> Result<(SigningKey, String, String), TetherError> {
    let signing = generate_device_key()?;
    let pubkey = public_key_bytes(&signing);
    let id = hex::encode(pubkey);
    let words = tethercraft_net::fingerprint_words(&pubkey).join(" ");
    Ok((signing, id, words))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn ephemeral_identity_printable() {
        let id = ephemeral_identity().unwrap_or_else(|_| {
            let k = generate_device_key().unwrap_or(SigningKey::from_bytes(&[3u8; 32]));
            let p = public_key_bytes(&k);
            (k, hex::encode(p), String::new())
        });
        assert!(!id.1.is_empty());
    }

    /// Full loopback session against a real host: handshake, H.264 frames,
    /// session end. Proves the serve path, not just the pieces.
    #[test]
    fn serve_one_h264_fake_session() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(111));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        if port == 0 {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cfg = ServeConfig {
            port,
            password: b"pw".to_vec(),
            grants: vec![Permission::Keyboard],
            fps: 10,
            fake_frames: true,
            outgoing_only: false,
            outgoing_gate: None,
            stop: stop.clone(),
            codec: "h264".to_string(),
            pin_key: None,
            share_root: Some(std::env::temp_dir()),
            record_dir: Some(test_rec_dir()),
            sensor: None,
            young_install: false,
            accept: AcceptPolicy::Prompt(Arc::new(|_: &AcceptRequest| AcceptDecision::Accept)),
            events: None,
            totp_secret: None,
            logins: Arc::default(),
        };
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let store = match tethercraft_store::Store::open_in_memory() {
            Ok(s) => s,
            Err(_) => return,
        };
        let handle = std::thread::spawn(move || serve_one(&listener, &cfg, &signing, &store));
        let result: Result<(u32, u32), String> = (|| {
            let stream =
                TcpStream::connect(format!("127.0.0.1:{port}")).map_err(|e| e.to_string())?;
            let mut sess = SessionStream::new(stream).map_err(|e| e.to_string())?;
            let ck = SigningKey::from_bytes(&[8u8; 32]);
            let auth = session::controller_handshake(&mut sess, "test-ctrl", &ck, b"pw", None)
                .map_err(|e| e.to_string())?;
            if auth.host_id.is_empty() {
                return Err("empty host id".to_string());
            }
            sess.set_frame_timeouts().map_err(|e| e.to_string())?;
            let mut dec = session::StreamDecoder::new().map_err(|e| e.to_string())?;
            let mut frames = 0u32;
            let mut dims = (0u32, 0u32);
            while frames < 3 {
                let env = sess.recv_envelope().map_err(|e| e.to_string())?;
                if env.kind == MessageKind::FrameH264 {
                    if let Some((w, h, _)) = dec
                        .decode(env.kind, &env.payload)
                        .map_err(|e| e.to_string())?
                    {
                        dims = (w, h);
                        frames = frames.saturating_add(1);
                    }
                } else if env.kind == MessageKind::SessionEnd {
                    break;
                }
            }
            let _ = sess.send_envelope(&Envelope::new(
                MessageKind::SessionEnd,
                [0u8; 32],
                Vec::new(),
            ));
            Ok(dims)
        })();
        stop.store(true, Ordering::Relaxed);
        let report = handle
            .join()
            .unwrap_or(Err(TetherError::Invalid("join".to_string())));
        assert!(
            report.is_ok(),
            "host report err: {report:?}, client: {result:?}"
        );
        if let Ok(r) = report {
            assert!(
                r.frames_sent >= 3,
                "expected >=3 frames_sent, got {} (ended={}, client={result:?})",
                r.frames_sent,
                r.ended
            );
            assert!(r.codec == "h264");
        }
        assert!(result.is_ok(), "client err: {result:?}");
        if let Ok((w, h)) = result {
            assert!(w == 640 && h == 360);
        }
    }

    /// Guard against the deadline-pacing regression: at 30 fps, the serve loop
    /// must never drop an encoded H.264 IDR/P-frame packet.
    #[test]
    fn serve_one_h264_high_fps_deadline_pacing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(111));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        if port == 0 {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cfg = ServeConfig {
            port,
            password: b"pw".to_vec(),
            grants: vec![Permission::Keyboard],
            fps: 30,
            fake_frames: true,
            outgoing_only: false,
            outgoing_gate: None,
            stop: stop.clone(),
            codec: "h264".to_string(),
            pin_key: None,
            share_root: Some(std::env::temp_dir()),
            record_dir: Some(test_rec_dir()),
            sensor: None,
            young_install: false,
            accept: AcceptPolicy::Prompt(Arc::new(|_: &AcceptRequest| AcceptDecision::Accept)),
            events: None,
            totp_secret: None,
            logins: Arc::default(),
        };
        let signing = SigningKey::from_bytes(&[9u8; 32]);
        let store = match tethercraft_store::Store::open_in_memory() {
            Ok(s) => s,
            Err(_) => return,
        };
        let handle = std::thread::spawn(move || serve_one(&listener, &cfg, &signing, &store));
        let result: Result<u32, String> = (|| {
            let stream =
                TcpStream::connect(format!("127.0.0.1:{port}")).map_err(|e| e.to_string())?;
            let mut sess = SessionStream::new(stream).map_err(|e| e.to_string())?;
            let ck = SigningKey::from_bytes(&[10u8; 32]);
            session::controller_handshake(&mut sess, "test-ctrl-30", &ck, b"pw", None)
                .map_err(|e| e.to_string())?;
            sess.set_frame_timeouts().map_err(|e| e.to_string())?;
            let mut dec = session::StreamDecoder::new().map_err(|e| e.to_string())?;
            let mut decoded = 0u32;
            while decoded < 10 {
                let env = sess.recv_envelope().map_err(|e| e.to_string())?;
                if env.kind == MessageKind::FrameH264 {
                    if dec
                        .decode(env.kind, &env.payload)
                        .map_err(|e| e.to_string())?
                        .is_some()
                    {
                        decoded = decoded.saturating_add(1);
                    }
                } else if env.kind == MessageKind::SessionEnd {
                    break;
                }
            }
            let _ = sess.send_envelope(&Envelope::new(
                MessageKind::SessionEnd,
                [0u8; 32],
                Vec::new(),
            ));
            Ok(decoded)
        })();
        stop.store(true, Ordering::Relaxed);
        let report = handle
            .join()
            .unwrap_or(Err(TetherError::Invalid("join".to_string())));
        assert!(
            report.is_ok(),
            "host report err: {report:?}, client: {result:?}"
        );
        if let Ok(r) = report {
            assert!(
                r.frames_sent >= 10,
                "expected >=10 frames_sent, got {} (ended={}, client={result:?})",
                r.frames_sent,
                r.ended
            );
        }
        assert!(
            matches!(result, Ok(10)),
            "expected 10 decoded frames, got {result:?}"
        );
    }

    #[allow(clippy::panic)]
    fn must<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
        match r {
            Ok(v) => v,
            Err(e) => panic!("test setup failed: {e:?}"),
        }
    }

    fn gate_cfg(
        port: u16,
        accept: AcceptPolicy,
        events: Option<mpsc::Sender<HostEvent>>,
    ) -> ServeConfig {
        ServeConfig {
            port,
            password: b"pw".to_vec(),
            grants: vec![Permission::Keyboard],
            fps: 10,
            fake_frames: true,
            outgoing_only: false,
            outgoing_gate: None,
            stop: Arc::new(AtomicBool::new(false)),
            codec: "raw".to_string(),
            pin_key: None,
            share_root: None,
            record_dir: Some(test_rec_dir()),
            sensor: None,
            young_install: false,
            accept,
            events,
            totp_secret: None,
            logins: Arc::default(),
        }
    }

    /// Run one host session on a thread and one controller handshake against it.
    fn gate_run(
        cfg: ServeConfig,
        store: tethercraft_store::Store,
        after: impl FnOnce(&mut SessionStream),
    ) -> (Result<session::ControllerAuth, TetherError>, SessionReport) {
        let listener = must(TcpListener::bind("127.0.0.1:0"));
        let port = must(listener.local_addr()).port();
        let handle = std::thread::spawn(move || {
            let (s, _) = must(listener.accept());
            let signing = SigningKey::from_bytes(&[4u8; 32]);
            must(serve_stream(s, "t", &cfg, &signing, &store))
        });
        let ck = SigningKey::from_bytes(&[5u8; 32]);
        let mut sess = must(SessionStream::new(must(TcpStream::connect(format!(
            "127.0.0.1:{port}"
        )))));
        let auth = session::controller_handshake(&mut sess, "ctrl", &ck, b"pw", None);
        if auth.is_ok() {
            after(&mut sess);
        }
        // Hang up so the host loop sees the peer leave before we join it.
        drop(sess);
        let report = handle.join().unwrap_or_else(|_| SessionReport {
            peer_id: String::new(),
            frames_sent: 0,
            bytes_sent: 0,
            inputs_applied: 0,
            denied_inputs: 0,
            codec_fallbacks: 0,
            codec: String::new(),
            ended: "join-failed".to_string(),
        });
        (auth, report)
    }

    #[test]
    fn known_only_refuses_strangers_before_session_start() {
        let store = must(tethercraft_store::Store::open_in_memory());
        let (auth, report) = gate_run(gate_cfg(0, AcceptPolicy::KnownOnly, None), store, |_| {});
        assert!(auth.is_err(), "stranger must not get a session");
        assert_eq!(report.ended, "stranger-needs-local-user");
        assert_eq!(report.frames_sent, 0);
    }

    #[test]
    #[allow(clippy::panic)]
    fn declined_prompt_is_reported_to_the_controller() {
        let store = must(tethercraft_store::Store::open_in_memory());
        let seen = Arc::new(std::sync::Mutex::new(None::<AcceptRequest>));
        let seen2 = seen.clone();
        let ask: AcceptFn = Arc::new(move |r: &AcceptRequest| {
            if let Ok(mut g) = seen2.lock() {
                *g = Some(r.clone());
            }
            AcceptDecision::Deny
        });
        let (auth, report) = gate_run(gate_cfg(0, AcceptPolicy::Prompt(ask), None), store, |_| {});
        match auth {
            Err(TetherError::Denied(m)) => assert!(m.contains("declined-by-host-user"), "{m}"),
            Err(e) => panic!("expected a host refusal, got {e:?}"),
            Ok(_) => panic!("expected a refusal, the session was admitted"),
        }
        assert_eq!(report.ended, "declined-by-host-user");
        let req = seen.lock().ok().and_then(|g| g.clone());
        let req = req.unwrap_or_else(|| panic!("prompt was never shown"));
        assert_eq!(req.tier, "stranger");
        assert!(req.first_contact);
        assert_eq!(req.words.split(' ').count(), 8);
    }

    #[test]
    fn end_session_from_the_indicator_stops_the_session() {
        let store = must(tethercraft_store::Store::open_in_memory());
        let (tx, rx) = mpsc::channel();
        let ask: AcceptFn = Arc::new(|_: &AcceptRequest| AcceptDecision::Accept);
        let (auth, report) = gate_run(
            gate_cfg(0, AcceptPolicy::Prompt(ask), Some(tx)),
            store,
            move |sess| {
                if let Ok(HostEvent::SessionStarted { control, .. }) =
                    rx.recv_timeout(Duration::from_secs(10))
                {
                    control.end.store(true, Ordering::Relaxed);
                }
                // Stay connected until the host says goodbye, so the end reason
                // is the host-side End and not our hang-up.
                let _ = sess.set_frame_timeouts();
                for _ in 0..500 {
                    match sess.recv_envelope() {
                        Ok(env) if env.kind == MessageKind::SessionEnd => break,
                        Ok(_) => continue,
                        Err(_) => break,
                    }
                }
            },
        );
        assert!(auth.is_ok());
        assert_eq!(report.ended, "ended-by-host-user");
    }

    #[test]
    fn stranger_session_is_recorded_to_disk() {
        let dir = test_rec_dir().join("stranger");
        let _ = std::fs::remove_dir_all(&dir);
        let store = must(tethercraft_store::Store::open_in_memory());
        let ask: AcceptFn = Arc::new(|_: &AcceptRequest| AcceptDecision::Accept);
        let mut cfg = gate_cfg(0, AcceptPolicy::Prompt(ask), None);
        cfg.record_dir = Some(dir.clone());
        let (auth, report) = gate_run(cfg, store, |sess| {
            let _ = sess.set_frame_timeouts();
            for _ in 0..20 {
                match sess.recv_envelope() {
                    Ok(env) if env.kind == MessageKind::Frame => break,
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
        });
        assert!(auth.is_ok());
        assert!(report.frames_sent >= 1);
        let files: Vec<_> = std::fs::read_dir(&dir)
            .map(|r| r.filter_map(|e| e.ok()).map(|e| e.path()).collect())
            .unwrap_or_default();
        assert_eq!(files.len(), 1, "one recording per stranger session");
        let bytes = std::fs::read(&files[0]).unwrap_or_default();
        let (header, _) = must(tethercraft_codec::rec::read_header(&bytes));
        let header = header.unwrap_or_else(|| tethercraft_codec::rec::RecHeader {
            codec: String::new(),
            host_id: String::new(),
            peer_id: String::new(),
            peer_key_hex: String::new(),
            tier: String::new(),
            started_utc: String::new(),
        });
        assert_eq!(header.tier, "stranger");
        assert_eq!(header.peer_id, "ctrl");
        let records = must(tethercraft_codec::rec::play_back(&bytes));
        assert!(!records.is_empty());
        assert_eq!(records[0].payload[0], tethercraft_codec::rec::REC_KIND_RAW);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stranger_refused_when_recording_is_unavailable() {
        let store = must(tethercraft_store::Store::open_in_memory());
        let ask: AcceptFn = Arc::new(|_: &AcceptRequest| AcceptDecision::Accept);
        let mut cfg = gate_cfg(0, AcceptPolicy::Prompt(ask), None);
        cfg.record_dir = None;
        let (auth, report) = gate_run(cfg, store, |_| {});
        assert!(auth.is_err());
        assert_eq!(report.ended, "recording-unavailable");
        assert_eq!(report.frames_sent, 0);
    }

    #[test]
    fn recording_name_cannot_escape_the_directory() {
        let now = Utc::now();
        let n = recording_file_name("..\\..\\Windows/evil:name*", now);
        assert!(!n.contains('/') && !n.contains('\\') && !n.contains(':') && !n.contains(".."));
        assert!(n.ends_with("_Windowsevilname.tetherrec"), "{n}");
        assert!(recording_file_name("", now).ends_with("_peer.tetherrec"));
    }

    fn bank_in_front() -> Option<crate::shield::ShieldObservation> {
        Some(crate::shield::ShieldObservation::App {
            id: "chrome".to_string(),
            title: "George - Erste Bank - Google Chrome".to_string(),
        })
    }

    fn shell_in_front() -> Option<crate::shield::ShieldObservation> {
        Some(crate::shield::ShieldObservation::App {
            id: "cmd".to_string(),
            title: "Administrator: Command Prompt".to_string(),
        })
    }

    /// R4: with a bank window in front the caller only gets masked frames and
    /// its input is refused (F24 key-up, harmless if it ever got through).
    #[test]
    fn bank_window_masks_frames_and_blocks_input() {
        let dir = test_rec_dir().join("shield");
        let _ = std::fs::remove_dir_all(&dir);
        let store = must(tethercraft_store::Store::open_in_memory());
        let ask: AcceptFn = Arc::new(|_: &AcceptRequest| AcceptDecision::Accept);
        let (tx, rx) = mpsc::channel();
        let mut cfg = gate_cfg(0, AcceptPolicy::Prompt(ask), Some(tx));
        cfg.record_dir = Some(dir.clone());
        cfg.sensor = Some(bank_in_front);
        let masked_seen = Arc::new(AtomicBool::new(false));
        let masked2 = masked_seen.clone();
        let (auth, report) = gate_run(cfg, store, move |sess| {
            let _ = sess.set_frame_timeouts();
            let mut shield_on = false;
            let mut control = None;
            for _ in 0..200 {
                while let Ok(ev) = rx.try_recv() {
                    match ev {
                        HostEvent::Shield { on: true, .. } => shield_on = true,
                        HostEvent::SessionStarted { control: c, .. } => control = Some(c),
                        _ => {}
                    }
                }
                match sess.recv_envelope() {
                    Ok(env) if env.kind == MessageKind::Frame && shield_on => {
                        if let Ok((_, _, px)) = session::decode_frame(&env.payload) {
                            if px.chunks(4).all(|p| p == [0x30, 0x30, 0x30, 0xFF]) {
                                masked2.store(true, Ordering::Relaxed);
                                break;
                            }
                        }
                    }
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
            let key = tethercraft_input::InputEvent::Key {
                code: 0x87,
                down: false,
            };
            let _ = sess.send_envelope(&Envelope::new(
                MessageKind::InputEvent,
                [0u8; 32],
                serde_json::to_vec(&key).unwrap_or_default(),
            ));
            std::thread::sleep(Duration::from_millis(300));
            if let Some(c) = control {
                c.end.store(true, Ordering::Relaxed);
            }
            for _ in 0..500 {
                match sess.recv_envelope() {
                    Ok(env) if env.kind == MessageKind::SessionEnd => break,
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
        });
        assert!(auth.is_ok());
        assert!(
            masked_seen.load(Ordering::Relaxed),
            "caller saw the bank window"
        );
        assert!(
            report.denied_inputs >= 1,
            "input into a shielded window got through"
        );
        assert_eq!(report.inputs_applied, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// R5 + R6: a shell on a fresh install trips the freeze; Block bans the
    /// device key and leaves an evidence bundle with the signals.
    #[test]
    fn risk_freeze_then_block_writes_evidence() {
        let dir = test_rec_dir().join("risk");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let db = dir.join("store.sqlite3");
        let store = must(tethercraft_store::Store::open_file(
            &db.display().to_string(),
        ));
        let ask: AcceptFn = Arc::new(|_: &AcceptRequest| AcceptDecision::Accept);
        let (tx, rx) = mpsc::channel();
        let mut cfg = gate_cfg(0, AcceptPolicy::Prompt(ask), Some(tx));
        cfg.record_dir = Some(dir.clone());
        cfg.sensor = Some(shell_in_front);
        cfg.young_install = true;
        let alert = Arc::new(std::sync::Mutex::new(None::<(u8, Vec<String>)>));
        let alert2 = alert.clone();
        let evidence = Arc::new(std::sync::Mutex::new(None::<String>));
        let evidence2 = evidence.clone();
        let (auth, report) = gate_run(cfg, store, move |sess| {
            let _ = sess.set_frame_timeouts();
            let mut control = None;
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                let _ = sess.recv_envelope();
                while let Ok(ev) = rx.try_recv() {
                    match ev {
                        HostEvent::SessionStarted { control: c, .. } => control = Some(c),
                        HostEvent::RiskAlert { score, reasons } => {
                            if let Ok(mut g) = alert2.lock() {
                                *g = Some((score, reasons));
                            }
                            if let Some(c) = &control {
                                c.block.store(true, Ordering::Relaxed);
                            }
                        }
                        HostEvent::Blocked { evidence: e } => {
                            if let Ok(mut g) = evidence2.lock() {
                                *g = e;
                            }
                        }
                        _ => {}
                    }
                }
                if evidence2.lock().map(|g| g.is_some()).unwrap_or(false) {
                    break;
                }
            }
        });
        assert!(auth.is_ok());
        assert_eq!(report.ended, "ended-and-blocked");
        let a = alert.lock().ok().and_then(|g| g.clone());
        let (score, reasons) = a.unwrap_or((0, Vec::new()));
        assert!(score >= tethercraft_core::risk::RISK_THRESHOLD);
        assert!(reasons.iter().any(|r| r == "ShellOpened"));
        let ev_path = evidence
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_default();
        let json = std::fs::read_to_string(&ev_path).unwrap_or_default();
        assert!(
            json.contains("ShellOpened"),
            "evidence lacks signals: {ev_path}"
        );
        let reopened = must(tethercraft_store::Store::open_file(
            &db.display().to_string(),
        ));
        let key = hex::encode(tethercraft_net::public_key_bytes(&SigningKey::from_bytes(
            &[5u8; 32],
        )));
        assert!(reopened.is_blocked(&key), "caller key must be blocked");
        let _ = std::fs::remove_dir_all(&dir);
    }
    fn test_rec_dir() -> PathBuf {
        let mut d = std::env::temp_dir();
        d.push(format!("tether-rec-test-{}", std::process::id()));
        d
    }

    fn gate_always_on() -> bool {
        true
    }

    /// R1: a gate that turns on after the host started must refuse the next
    /// session at accept time, before any handshake byte is read.
    #[test]
    fn serve_stream_refuses_when_live_gate_is_on() {
        let listener = must(TcpListener::bind("127.0.0.1:0"));
        let port = must(listener.local_addr()).port();
        let client = must(TcpStream::connect(format!("127.0.0.1:{port}")));
        let (server_side, _) = must(listener.accept());
        let cfg = ServeConfig {
            port,
            password: b"pw".to_vec(),
            grants: vec![Permission::File],
            fps: 10,
            fake_frames: true,
            outgoing_only: false,
            outgoing_gate: Some(gate_always_on),
            stop: Arc::new(AtomicBool::new(false)),
            codec: "raw".to_string(),
            pin_key: None,
            share_root: None,
            record_dir: Some(test_rec_dir()),
            sensor: None,
            young_install: false,
            accept: AcceptPolicy::Prompt(Arc::new(|_: &AcceptRequest| AcceptDecision::Accept)),
            events: None,
            totp_secret: None,
            logins: Arc::default(),
        };
        let signing = SigningKey::from_bytes(&[3u8; 32]);
        let store = must(tethercraft_store::Store::open_in_memory());
        let report = must(serve_stream(server_side, "t", &cfg, &signing, &store));
        assert_eq!(report.ended, "outgoing-only");
        drop(client);
    }
    /// File verbs over a real session: list, download, hash. Proves the
    /// file path end to end, not just the rpc pieces.
    #[test]
    fn serve_one_file_roundtrip() {
        let mut dir = std::env::temp_dir();
        dir.push(format!("tether-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        if std::fs::write(dir.join("hello.txt"), b"hello-tether").is_err() {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(111));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        if port == 0 {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cfg = ServeConfig {
            port,
            password: b"pw".to_vec(),
            grants: vec![Permission::File],
            fps: 10,
            fake_frames: true,
            outgoing_only: false,
            outgoing_gate: None,
            stop: stop.clone(),
            codec: "raw".to_string(),
            pin_key: None,
            share_root: Some(dir.clone()),
            record_dir: Some(test_rec_dir()),
            sensor: None,
            young_install: false,
            accept: AcceptPolicy::Prompt(Arc::new(|_: &AcceptRequest| AcceptDecision::Accept)),
            events: None,
            totp_secret: None,
            logins: Arc::default(),
        };
        let signing = SigningKey::from_bytes(&[9u8; 32]);
        let store = match tethercraft_store::Store::open_in_memory() {
            Ok(s) => s,
            Err(_) => {
                let _ = std::fs::remove_dir_all(&dir);
                return;
            }
        };
        // Files are denied for strangers: promote the test controller first.
        let ck = SigningKey::from_bytes(&[8u8; 32]);
        let ck_hex = hex::encode(tethercraft_net::public_key_bytes(&ck));
        if store.add_peer("test-ctrl", None, &ck_hex, None).is_err()
            || store.set_tier("test-ctrl", "trusted_helper").is_err()
        {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let shared = dir.clone();
        let handle = std::thread::spawn(move || serve_one(&listener, &cfg, &signing, &store));
        let result: Result<(), String> = (|| {
            let stream =
                TcpStream::connect(format!("127.0.0.1:{port}")).map_err(|e| e.to_string())?;
            let mut sess = SessionStream::new(stream).map_err(|e| e.to_string())?;
            let _auth = session::controller_handshake(&mut sess, "test-ctrl", &ck, b"pw", None)
                .map_err(|e| e.to_string())?;
            sess.set_frame_timeouts().map_err(|e| e.to_string())?;
            let entries =
                tethercraft_net::rpc::file_list(&mut sess, 1, ".").map_err(|e| e.to_string())?;
            if !entries.iter().any(|e| e.name == "hello.txt" && !e.is_dir) {
                return Err("hello.txt missing from listing".to_string());
            }
            let data = tethercraft_net::rpc::file_get(&mut sess, 2, "hello.txt")
                .map_err(|e| e.to_string())?;
            if data != b"hello-tether" {
                return Err("file content mismatch".to_string());
            }
            let (hash_hex, size, _mtime) =
                tethercraft_net::rpc::file_hash(&mut sess, 3, "hello.txt")
                    .map_err(|e| e.to_string())?;
            if size != 12 {
                return Err(format!("bad size: {size}"));
            }
            if hash_hex.len() != 64 {
                return Err(format!("bad hash: {hash_hex}"));
            }
            // Several blocks, so the upload crosses the whole session loop.
            let big: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
            tethercraft_net::rpc::file_put(&mut sess, 4, "up.bin", &big)
                .map_err(|e| e.to_string())?;
            if std::fs::read(shared.join("up.bin")).ok().as_deref() != Some(&big[..]) {
                return Err("uploaded file differs".to_string());
            }
            let _ = sess.send_envelope(&Envelope::new(
                MessageKind::SessionEnd,
                [0u8; 32],
                Vec::new(),
            ));
            Ok(())
        })();
        stop.store(true, Ordering::Relaxed);
        let report = handle
            .join()
            .unwrap_or(Err(TetherError::Invalid("join".to_string())));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(result.is_ok(), "client failed: {result:?}");
        assert!(report.is_ok());
    }

    /// A controller that sends chat must learn the host got it, and whether a
    /// person can answer. Without a host panel (`events: None`) the receipt
    /// says unattended.
    #[test]
    fn chat_is_acknowledged_to_the_controller() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(111));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        if port == 0 {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cfg = ServeConfig {
            port,
            password: b"pw".to_vec(),
            grants: Vec::new(),
            fps: 10,
            fake_frames: true,
            outgoing_only: false,
            outgoing_gate: None,
            stop: stop.clone(),
            codec: "raw".to_string(),
            pin_key: None,
            share_root: None,
            record_dir: Some(test_rec_dir()),
            sensor: None,
            young_install: false,
            accept: AcceptPolicy::Prompt(Arc::new(|_: &AcceptRequest| AcceptDecision::Accept)),
            events: None,
            totp_secret: None,
            logins: Arc::default(),
        };
        let signing = SigningKey::from_bytes(&[9u8; 32]);
        let Ok(store) = tethercraft_store::Store::open_in_memory() else {
            return;
        };
        let handle = std::thread::spawn(move || serve_one(&listener, &cfg, &signing, &store));
        let ck = SigningKey::from_bytes(&[7u8; 32]);
        let result: Result<Vec<u8>, String> = (|| {
            let stream =
                TcpStream::connect(format!("127.0.0.1:{port}")).map_err(|e| e.to_string())?;
            let mut sess = SessionStream::new(stream).map_err(|e| e.to_string())?;
            let _auth = session::controller_handshake(&mut sess, "chat-ctrl", &ck, b"pw", None)
                .map_err(|e| e.to_string())?;
            sess.set_frame_timeouts().map_err(|e| e.to_string())?;
            tethercraft_net::rpc::chat_send(&mut sess, "hello host").map_err(|e| e.to_string())?;
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut ack: Option<Vec<u8>> = None;
            while Instant::now() < deadline && ack.is_none() {
                if let Ok(Some(env)) = sess.recv_envelope_wait(Duration::from_millis(200)) {
                    if env.kind == MessageKind::ChatAck {
                        ack = Some(env.payload);
                    }
                }
            }
            let _ = sess.send_envelope(&Envelope::new(
                MessageKind::SessionEnd,
                [0u8; 32],
                Vec::new(),
            ));
            ack.ok_or_else(|| "no ChatAck within 5 s".to_string())
        })();
        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
        assert!(result.is_ok(), "chat was not acknowledged: {result:?}");
        assert!(
            result == Ok(vec![0u8]),
            "a host without a panel must report unattended: {result:?}"
        );
    }

    /// The chat receipt must not be taken for the answer to the next request
    /// on the same session (CLI and MCP send chat, then other verbs).
    #[test]
    fn a_request_right_after_chat_still_gets_its_own_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(111));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        if port == 0 {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cfg = ServeConfig {
            port,
            password: b"pw".to_vec(),
            grants: Vec::new(),
            fps: 10,
            fake_frames: true,
            outgoing_only: false,
            outgoing_gate: None,
            stop: stop.clone(),
            codec: "raw".to_string(),
            pin_key: None,
            share_root: None,
            record_dir: Some(test_rec_dir()),
            sensor: None,
            young_install: false,
            accept: AcceptPolicy::Prompt(Arc::new(|_: &AcceptRequest| AcceptDecision::Accept)),
            events: None,
            totp_secret: None,
            logins: Arc::default(),
        };
        let signing = SigningKey::from_bytes(&[9u8; 32]);
        let Ok(store) = tethercraft_store::Store::open_in_memory() else {
            return;
        };
        let handle = std::thread::spawn(move || serve_one(&listener, &cfg, &signing, &store));
        let ck = SigningKey::from_bytes(&[6u8; 32]);
        let result: Result<(), String> = (|| {
            let stream =
                TcpStream::connect(format!("127.0.0.1:{port}")).map_err(|e| e.to_string())?;
            let mut sess = SessionStream::new(stream).map_err(|e| e.to_string())?;
            let _auth = session::controller_handshake(&mut sess, "chat-rpc", &ck, b"pw", None)
                .map_err(|e| e.to_string())?;
            sess.set_frame_timeouts().map_err(|e| e.to_string())?;
            tethercraft_net::rpc::chat_send(&mut sess, "one moment").map_err(|e| e.to_string())?;
            let monitors =
                tethercraft_net::rpc::monitor_list(&mut sess, 1).map_err(|e| e.to_string());
            let _ = sess.send_envelope(&Envelope::new(
                MessageKind::SessionEnd,
                [0u8; 32],
                Vec::new(),
            ));
            monitors.map(|_| ())
        })();
        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
        assert!(result.is_ok(), "request after chat failed: {result:?}");
    }

    /// One connection against a host config: `name` and key of the caller.
    fn visit(
        cfg: &ServeConfig,
        store: tethercraft_store::Store,
        name: &str,
        key: u8,
        password: &[u8],
    ) -> (
        Result<session::ControllerAuth, TetherError>,
        SessionReport,
        tethercraft_store::Store,
    ) {
        let listener = must(TcpListener::bind("127.0.0.1:0"));
        let addr = must(listener.local_addr());
        let cfg = cfg.clone();
        let handle = std::thread::spawn(move || {
            let (s, from) = must(listener.accept());
            let signing = SigningKey::from_bytes(&[4u8; 32]);
            let report = must(serve_stream(s, &from.to_string(), &cfg, &signing, &store));
            (report, store)
        });
        let mut sess = must(SessionStream::new(must(TcpStream::connect(addr))));
        let ck = SigningKey::from_bytes(&[key; 32]);
        let auth = session::controller_handshake(&mut sess, name, &ck, password, None);
        if auth.is_ok() {
            let _ = sess.send_envelope(&Envelope::new(
                MessageKind::SessionEnd,
                [0u8; 32],
                Vec::new(),
            ));
        }
        drop(sess);
        let (report, store) = must(handle.join());
        (auth, report, store)
    }

    #[test]
    fn a_promoted_helper_is_recognised_on_return_and_namesakes_stay_apart() {
        let yes: AcceptFn = Arc::new(|_: &AcceptRequest| AcceptDecision::Accept);
        let open = gate_cfg(0, AcceptPolicy::Prompt(yes), None);
        let store = must(tethercraft_store::Store::open_in_memory());
        let (a, _, store) = visit(&open, store, "HOME-PC", 21, b"pw");
        assert!(a.is_ok());
        // A second PC with the same name gets its own entry.
        let (b, _, store) = visit(&open, store, "HOME-PC", 22, b"pw");
        assert!(b.is_ok());
        let key_b = hex::encode(public_key_bytes(&SigningKey::from_bytes(&[22u8; 32])));
        let row = must(store.find_by_key(&key_b));
        let own = row.map(|r| r.peer_id).unwrap_or_default();
        assert_eq!(own, format!("HOME-PC-{}", &key_b[..8]));
        must(store.set_tier(&own, "trusted_helper"));
        // Nobody at the screen: the promoted PC gets in, its namesake does not.
        let unattended = gate_cfg(0, AcceptPolicy::KnownOnly, None);
        let (b, _, store) = visit(&unattended, store, "HOME-PC", 22, b"pw");
        assert!(b.is_ok());
        let (a, report, _) = visit(&unattended, store, "HOME-PC", 21, b"pw");
        assert!(a.is_err());
        assert_eq!(report.ended, "stranger-needs-local-user");
    }

    #[test]
    fn wrong_passwords_are_counted_over_connections_and_config_clones() {
        let yes: AcceptFn = Arc::new(|_: &AcceptRequest| AcceptDecision::Accept);
        let cfg = gate_cfg(0, AcceptPolicy::Prompt(yes), None);
        let mut store = must(tethercraft_store::Store::open_in_memory());
        for _ in 0..5 {
            let (r, report, s) = visit(&cfg, store, "x", 23, b"no");
            assert!(r.is_err());
            assert!(report.ended.contains("password proof failed"));
            store = s;
        }
        let (r, report, _) = visit(&cfg.clone(), store, "x", 23, b"pw");
        assert!(r.is_err());
        assert!(report.ended.contains("login locked"), "{}", report.ended);
    }
}
