//! Live TCP session transport (Tier 1 exit milestone).
//!
//! Length-prefixed native envelopes over TCP: pairing with fingerprint
//! words, SPAKE2 handshake with key confirmation, then frames one way and
//! input events the other. QUIC is the later upgrade; the framing and the
//! handshake move over unchanged. First-use trust comes from comparing the
//! fingerprint words shown on both ends.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{fingerprint_words, parse_public_key, public_key_bytes, LoginRateLimiter};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tethercraft_core::TetherError;
use tethercraft_proto::{Envelope, MessageKind};

pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
pub const FRAME_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

/// Default host port. Outside the RustDesk 21115-21119 range on purpose.
pub const DEFAULT_SESSION_PORT: u16 = 21120;
/// Seconds to wait for one relay line before retrying the poll.
pub const RELAY_LINE_TIMEOUT: Duration = Duration::from_secs(10);

fn send_json_line(stream: &mut TcpStream, v: &serde_json::Value) -> Result<(), TetherError> {
    use std::io::Write as _;
    let mut s =
        serde_json::to_string(v).map_err(|e| TetherError::Invalid(format!("relay encode: {e}")))?;
    s.push('\n');
    stream
        .write_all(s.as_bytes())
        .map_err(|e| TetherError::Invalid(format!("relay write: {e}")))?;
    stream
        .flush()
        .map_err(|e| TetherError::Invalid(format!("relay flush: {e}")))?;
    Ok(())
}

fn read_json_line(stream: &mut TcpStream) -> Result<serde_json::Value, TetherError> {
    let line = tethercraft_core::relay_line::read_line_unbuffered(stream)
        .map_err(|e| TetherError::Invalid(format!("relay read: {e}")))?;
    if line.trim().is_empty() {
        return Err(TetherError::Invalid("relay closed".to_string()));
    }
    serde_json::from_str(line.trim()).map_err(|e| TetherError::Invalid(format!("relay json: {e}")))
}

/// Controller side of a relayed session: ask the rendezvous server to bridge
/// us to `target`, then claim our half. Returns a raw socket ready for the
/// normal session handshake. The relay only ever sees opaque bytes.
pub fn relay_connect(
    server_addr: &str,
    my_id: &str,
    target_id: &str,
) -> Result<TcpStream, TetherError> {
    let mut ctl = dial(server_addr, HANDSHAKE_TIMEOUT)?;
    send_json_line(
        &mut ctl,
        &serde_json::json!({"op": "bridge", "id": my_id, "to": target_id}),
    )?;
    let resp = read_json_line(&mut ctl)?;
    let token = resp
        .get("token")
        .and_then(|v| v.as_str())
        .filter(|_| resp.get("ok").and_then(|v| v.as_bool()).unwrap_or(false))
        .ok_or_else(|| TetherError::Invalid("relay refused bridge".to_string()))?
        .to_string();
    drop(ctl);
    relay_claim(server_addr, &token, "a")
}

/// Host side of a relayed session: announce availability and wait for a
/// controller to ask for us, then claim. Blocks until paired (Ctrl+C aborts).
pub fn relay_await(server_addr: &str, my_id: &str) -> Result<TcpStream, TetherError> {
    let never = std::sync::atomic::AtomicBool::new(false);
    relay_await_cancel(server_addr, my_id, &never)
}

/// Stoppable variant: the check-poll loop aborts when `stop` is set, so a
/// Windows service stop does not hang forever waiting for a controller.
pub fn relay_await_cancel(
    server_addr: &str,
    my_id: &str,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<TcpStream, TetherError> {
    use std::sync::atomic::Ordering;
    let mut ctl = dial(server_addr, HANDSHAKE_TIMEOUT)?;
    send_json_line(
        &mut ctl,
        &serde_json::json!({"op": "await_bridge", "id": my_id}),
    )?;
    let _ = read_json_line(&mut ctl)?;
    let token = loop {
        if stop.load(Ordering::Relaxed) {
            return Err(TetherError::Invalid("stopped".to_string()));
        }
        send_json_line(&mut ctl, &serde_json::json!({"op": "check", "id": my_id}))
            .map_err(|_| TetherError::Invalid("relay check failed; server gone?".to_string()))?;
        if let Ok(resp) = read_json_line(&mut ctl) {
            if let Some(t) = resp.get("token").and_then(|v| v.as_str()) {
                if !t.is_empty() {
                    break t.to_string();
                }
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    drop(ctl);
    if stop.load(Ordering::Relaxed) {
        return Err(TetherError::Invalid("stopped".to_string()));
    }
    relay_claim(server_addr, &token, "b")
}

/// Claim one half of a bridged pairing. Role "a" is the controller side,
/// "b" the host side. Returns a raw socket ready for the session handshake.
fn relay_claim(server_addr: &str, token: &str, role: &str) -> Result<TcpStream, TetherError> {
    let mut claim = dial(server_addr, HANDSHAKE_TIMEOUT)?;
    send_json_line(
        &mut claim,
        &serde_json::json!({"op": "claim", "token": token, "role": role}),
    )?;
    let resp = read_json_line(&mut claim)?;
    if !resp.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Err(TetherError::Invalid(format!("relay claim failed: {resp}")));
    }
    Ok(claim)
}

struct DirCipher {
    cipher: ChaCha20Poly1305,
    nonce: u64,
    #[cfg(feature = "quic")]
    media_nonce: u64,
}

impl DirCipher {
    fn new(key: [u8; 32]) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new((&key).into()),
            nonce: 0,
            #[cfg(feature = "quic")]
            media_nonce: 0,
        }
    }

    fn next_nonce(&mut self) -> Result<[u8; 12], TetherError> {
        if self.nonce == u64::MAX {
            return Err(TetherError::Denied("session nonce exhausted".to_string()));
        }
        let n = self.nonce;
        self.nonce = self.nonce.wrapping_add(1);
        let mut out = [0u8; 12];
        out[4..12].copy_from_slice(&n.to_be_bytes());
        Ok(out)
    }

    #[cfg(feature = "quic")]
    fn next_media_seq(&mut self) -> Result<u64, TetherError> {
        if self.media_nonce == u64::MAX {
            return Err(TetherError::Denied("media nonce exhausted".to_string()));
        }
        let n = self.media_nonce;
        self.media_nonce = self.media_nonce.wrapping_add(1);
        Ok(n)
    }

    fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, TetherError> {
        let n = self.next_nonce()?;
        self.cipher
            .encrypt(Nonce::from_slice(&n), plaintext)
            .map_err(|_| TetherError::Denied("e2e encrypt failed".to_string()))
    }

    fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, TetherError> {
        let n = self.next_nonce()?;
        self.cipher
            .decrypt(Nonce::from_slice(&n), ciphertext)
            .map_err(|_| TetherError::Denied("e2e decrypt failed: possible tampering".to_string()))
    }

    /// Encrypt for unordered/independent QUIC media lanes (datagrams and uni-streams).
    /// Uses a domain-separated `"MEDI"` nonce prefix + explicit 8-byte sequence header
    /// so nonces never collide with the ordered control stream (`[0,0,0,0] || seq`).
    #[cfg(feature = "quic")]
    fn encrypt_explicit(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, TetherError> {
        let seq = self.next_media_seq()?;
        let mut nonce = [0u8; 12];
        nonce[0..4].copy_from_slice(b"MEDI");
        nonce[4..12].copy_from_slice(&seq.to_be_bytes());
        let ct = self
            .cipher
            .encrypt(Nonce::from_slice(&nonce), plaintext)
            .map_err(|_| TetherError::Denied("e2e media encrypt failed".to_string()))?;
        let mut out = Vec::with_capacity(8 + ct.len());
        out.extend_from_slice(&seq.to_be_bytes());
        out.extend_from_slice(&ct);
        Ok(out)
    }

    /// Decrypt an unordered QUIC media packet prefixed with its 8-byte sequence.
    #[cfg(feature = "quic")]
    fn decrypt_explicit(&self, packet: &[u8]) -> Result<Vec<u8>, TetherError> {
        if packet.len() < 8 {
            return Err(TetherError::Denied(
                "e2e media packet too short".to_string(),
            ));
        }
        let mut nonce = [0u8; 12];
        nonce[0..4].copy_from_slice(b"MEDI");
        nonce[4..12].copy_from_slice(&packet[0..8]);
        self.cipher
            .decrypt(Nonce::from_slice(&nonce), &packet[8..])
            .map_err(|_| {
                TetherError::Denied("e2e media decrypt failed: possible tampering".to_string())
            })
    }
}

/// Derive independent directional ChaCha20-Poly1305 keys bound to the SPAKE2
/// shared secret and both Ed25519 device public keys. Returns `(c2h, h2c)`.
fn derive_session_keys(
    pake_key: &[u8],
    ctrl_pub: &[u8; 32],
    host_pub: &[u8; 32],
) -> ([u8; 32], [u8; 32]) {
    let mut c2h = Sha256::new();
    c2h.update(b"tethercraft-e2e-v1-c2h:");
    c2h.update(pake_key);
    c2h.update(ctrl_pub);
    c2h.update(host_pub);
    let mut k_c2h = [0u8; 32];
    k_c2h.copy_from_slice(&c2h.finalize());

    let mut h2c = Sha256::new();
    h2c.update(b"tethercraft-e2e-v1-h2c:");
    h2c.update(pake_key);
    h2c.update(ctrl_pub);
    h2c.update(host_pub);
    let mut k_h2c = [0u8; 32];
    k_h2c.copy_from_slice(&h2c.finalize());

    (k_c2h, k_h2c)
}

enum Transport {
    Tcp(TcpStream),
    #[cfg(feature = "quic")]
    Quic(crate::quic::QuicStream),
}

pub struct SessionStream {
    transport: Transport,
    pub peer_key: Option<[u8; 32]>,
    send_cipher: Option<Arc<Mutex<DirCipher>>>,
    recv_cipher: Option<Arc<Mutex<DirCipher>>>,
}

impl SessionStream {
    pub fn new(stream: TcpStream) -> Result<Self, TetherError> {
        stream
            .set_read_timeout(Some(HANDSHAKE_TIMEOUT))
            .map_err(|e| TetherError::Invalid(format!("timeouts: {e}")))?;
        Ok(Self {
            transport: Transport::Tcp(stream),
            peer_key: None,
            send_cipher: None,
            recv_cipher: None,
        })
    }

    /// Wrap a live QUIC session (reliable control bi-stream + media uni-streams/datagrams).
    #[cfg(feature = "quic")]
    pub fn from_quic(stream: crate::quic::QuicStream) -> Result<Self, TetherError> {
        stream.set_read_timeout(HANDSHAKE_TIMEOUT)?;
        Ok(Self {
            transport: Transport::Quic(stream),
            peer_key: None,
            send_cipher: None,
            recv_cipher: None,
        })
    }

    pub fn is_quic(&self) -> bool {
        #[cfg(feature = "quic")]
        {
            matches!(self.transport, Transport::Quic(_))
        }
        #[cfg(not(feature = "quic"))]
        {
            false
        }
    }

    /// Smoothed round-trip time if running over QUIC; `None` over TCP.
    pub fn rtt(&self) -> Option<Duration> {
        #[cfg(feature = "quic")]
        {
            match &self.transport {
                Transport::Quic(q) => Some(q.rtt()),
                Transport::Tcp(_) => None,
            }
        }
        #[cfg(not(feature = "quic"))]
        {
            None
        }
    }

    pub fn enable_e2e(&mut self, send_key: [u8; 32], recv_key: [u8; 32]) {
        self.send_cipher = Some(Arc::new(Mutex::new(DirCipher::new(send_key))));
        self.recv_cipher = Some(Arc::new(Mutex::new(DirCipher::new(recv_key))));
    }

    pub fn is_encrypted(&self) -> bool {
        self.send_cipher.is_some() && self.recv_cipher.is_some()
    }

    pub fn set_frame_timeouts(&mut self) -> Result<(), TetherError> {
        match &mut self.transport {
            Transport::Tcp(stream) => stream
                .set_read_timeout(Some(FRAME_TIMEOUT))
                .map_err(|e| TetherError::Invalid(format!("timeouts: {e}")))?,
            #[cfg(feature = "quic")]
            Transport::Quic(q) => q.set_read_timeout(FRAME_TIMEOUT)?,
        }
        Ok(())
    }

    /// A second handle to the same TCP socket (one half reads, the other writes).
    /// Prefer `clone_session` after the handshake so E2E encryption state and
    /// QUIC handles are shared cleanly.
    pub fn clone_stream(&self) -> Result<TcpStream, TetherError> {
        match &self.transport {
            Transport::Tcp(stream) => stream
                .try_clone()
                .map_err(|e| TetherError::Invalid(format!("clone: {e}"))),
            #[cfg(feature = "quic")]
            Transport::Quic(_) => Err(TetherError::Invalid(
                "clone_stream is TCP-only; use clone_session".to_string(),
            )),
        }
    }

    /// Clone the session for full-duplex reader/writer threads while sharing
    /// the directional ChaCha20-Poly1305 AEAD state and monotonic nonces.
    pub fn clone_session(&self) -> Result<Self, TetherError> {
        let transport = match &self.transport {
            Transport::Tcp(stream) => Transport::Tcp(
                stream
                    .try_clone()
                    .map_err(|e| TetherError::Invalid(format!("clone: {e}")))?,
            ),
            #[cfg(feature = "quic")]
            Transport::Quic(q) => Transport::Quic(q.clone_handle()),
        };
        Ok(Self {
            transport,
            peer_key: self.peer_key,
            send_cipher: self.send_cipher.clone(),
            recv_cipher: self.recv_cipher.clone(),
        })
    }

    pub fn send_envelope(&mut self, env: &Envelope) -> Result<(), TetherError> {
        let plain = env.encode()?;
        match &mut self.transport {
            Transport::Tcp(stream) => {
                let wire = match &self.send_cipher {
                    Some(c) => {
                        let mut guard = c.lock().map_err(|_| {
                            TetherError::Invalid("e2e send lock poisoned".to_string())
                        })?;
                        guard.encrypt(&plain)?
                    }
                    None => plain,
                };
                if wire.len() > MAX_MESSAGE_BYTES {
                    return Err(TetherError::Invalid("message too large".to_string()));
                }
                let len = wire.len() as u32;
                stream
                    .write_all(&len.to_be_bytes())
                    .map_err(|e| TetherError::Invalid(format!("send: {e}")))?;
                stream
                    .write_all(&wire)
                    .map_err(|e| TetherError::Invalid(format!("send: {e}")))?;
                stream
                    .flush()
                    .map_err(|e| TetherError::Invalid(format!("send: {e}")))?;
                Ok(())
            }
            #[cfg(feature = "quic")]
            Transport::Quic(q) => {
                let is_media = matches!(env.kind, MessageKind::AudioFrame | MessageKind::FrameH264);
                if is_media {
                    let wire = match &self.send_cipher {
                        Some(c) => {
                            let mut guard = c.lock().map_err(|_| {
                                TetherError::Invalid("e2e send lock poisoned".to_string())
                            })?;
                            guard.encrypt_explicit(&plain)?
                        }
                        None => plain,
                    };
                    let prefer_datagram = env.kind == MessageKind::AudioFrame;
                    q.send_media(&wire, prefer_datagram)
                } else {
                    let wire = match &self.send_cipher {
                        Some(c) => {
                            let mut guard = c.lock().map_err(|_| {
                                TetherError::Invalid("e2e send lock poisoned".to_string())
                            })?;
                            guard.encrypt(&plain)?
                        }
                        None => plain,
                    };
                    q.send_control(&wire)
                }
            }
        }
    }

    pub fn recv_envelope(&mut self) -> Result<Envelope, TetherError> {
        match &mut self.transport {
            Transport::Tcp(stream) => {
                let mut prefix = [0u8; 4];
                stream
                    .read_exact(&mut prefix)
                    .map_err(|e| TetherError::Invalid(format!("recv: {e}")))?;
                let len = u32::from_be_bytes(prefix) as usize;
                if len == 0 || len > MAX_MESSAGE_BYTES {
                    return Err(TetherError::Invalid(format!(
                        "bad frame length {len} (prefix {prefix:?})"
                    )));
                }
                let mut buf = vec![0u8; len];
                stream
                    .read_exact(&mut buf)
                    .map_err(|e| TetherError::Invalid(format!("recv: {e}")))?;
                let plain = match &self.recv_cipher {
                    Some(c) => {
                        let mut guard = c.lock().map_err(|_| {
                            TetherError::Invalid("e2e recv lock poisoned".to_string())
                        })?;
                        guard.decrypt(&buf)?
                    }
                    None => buf,
                };
                Envelope::decode(&plain)
            }
            #[cfg(feature = "quic")]
            Transport::Quic(q) => {
                let pkt = q.recv_packet()?;
                self.decode_quic_packet(pkt)
            }
        }
    }

    #[cfg(feature = "quic")]
    fn decode_quic_packet(
        &self,
        pkt: crate::quic::IncomingPacket,
    ) -> Result<Envelope, TetherError> {
        let plain = match pkt {
            crate::quic::IncomingPacket::Control(buf) => match &self.recv_cipher {
                Some(c) => {
                    let mut guard = c
                        .lock()
                        .map_err(|_| TetherError::Invalid("e2e recv lock poisoned".to_string()))?;
                    guard.decrypt(&buf)?
                }
                None => buf,
            },
            crate::quic::IncomingPacket::Media(buf) => match &self.recv_cipher {
                Some(c) => {
                    let guard = c
                        .lock()
                        .map_err(|_| TetherError::Invalid("e2e recv lock poisoned".to_string()))?;
                    guard.decrypt_explicit(&buf)?
                }
                None => buf,
            },
        };
        Envelope::decode(&plain)
    }

    /// Receive with a bounded wait. `Ok(None)` means the wait expired with no
    /// complete message.
    ///
    /// WARNING (TCP): does not fix up a partially read length prefix, so a timeout
    /// mid-message desyncs the stream. Do not use this on a TCP session socket;
    /// read on a dedicated thread instead (see `serve_one`). Over QUIC, timeouts
    /// are message-atomic and safe.
    pub fn recv_envelope_wait(&mut self, wait: Duration) -> Result<Option<Envelope>, TetherError> {
        match &mut self.transport {
            Transport::Tcp(stream) => {
                stream
                    .set_read_timeout(Some(wait))
                    .map_err(|e| TetherError::Invalid(format!("timeouts: {e}")))?;
                let mut prefix = [0u8; 4];
                match stream.read_exact(&mut prefix) {
                    Ok(()) => {}
                    Err(e)
                        if e.kind() == std::io::ErrorKind::TimedOut
                            || e.kind() == std::io::ErrorKind::WouldBlock =>
                    {
                        return Ok(None);
                    }
                    Err(e) => return Err(TetherError::Invalid(format!("recv: {e}"))),
                }
                let len = u32::from_be_bytes(prefix) as usize;
                if len == 0 || len > MAX_MESSAGE_BYTES {
                    return Err(TetherError::Invalid(format!(
                        "bad frame length {len} (prefix {prefix:?})"
                    )));
                }
                let mut buf = vec![0u8; len];
                stream
                    .read_exact(&mut buf)
                    .map_err(|e| TetherError::Invalid(format!("recv: {e}")))?;
                let plain = match &self.recv_cipher {
                    Some(c) => {
                        let mut guard = c.lock().map_err(|_| {
                            TetherError::Invalid("e2e recv lock poisoned".to_string())
                        })?;
                        guard.decrypt(&buf)?
                    }
                    None => buf,
                };
                Ok(Some(Envelope::decode(&plain)?))
            }
            #[cfg(feature = "quic")]
            Transport::Quic(q) => match q.recv_packet_wait(wait)? {
                Some(pkt) => Ok(Some(self.decode_quic_packet(pkt)?)),
                None => Ok(None),
            },
        }
    }
}

pub fn listen(addr: &str) -> Result<TcpListener, TetherError> {
    TcpListener::bind(addr).map_err(|e| TetherError::Invalid(format!("bind: {e}")))
}

pub fn dial(addr: &str, timeout: Duration) -> Result<TcpStream, TetherError> {
    let mut addrs = addr
        .to_socket_addrs()
        .map_err(|e| TetherError::Invalid(format!("resolve: {e}")))?;
    let mut last = "no address".to_string();
    for a in &mut addrs {
        match TcpStream::connect_timeout(&a, timeout) {
            Ok(s) => return Ok(s),
            Err(e) => last = e.to_string(),
        }
    }
    Err(TetherError::Invalid(format!("dial failed: {last}")))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HelloPayload {
    pub id: String,
    pub key_hex: String,
    /// Login exchange version; absent (0) before TetherCraft 0.20.
    #[serde(default)]
    pub version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WelcomePayload {
    pub id: String,
    pub key_hex: String,
    pub words: Vec<String>,
    /// Login exchange version; absent (0) before TetherCraft 0.20.
    #[serde(default)]
    pub version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PakePayload {
    pub msg_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProofPayload {
    pub confirm_hex: String,
    /// Ed25519 signature over this exchange by the sender's device key.
    #[serde(default)]
    pub signature_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totp_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartPayload {
    pub grants: Vec<tethercraft_core::Permission>,
    pub fps: u8,
    /// Host keyboard layout tag, e.g. "de" or "en-us"; absent on old hosts.
    #[serde(default)]
    pub keyboard_layout: Option<String>,
}

pub fn json_bytes<T: Serialize>(v: &T) -> Result<Vec<u8>, TetherError> {
    serde_json::to_vec(v).map_err(|e| TetherError::Invalid(format!("encode: {e}")))
}

pub fn parse_json<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, TetherError> {
    serde_json::from_slice(bytes).map_err(|e| TetherError::Invalid(format!("decode: {e}")))
}

/// Login exchange version. 2 (TetherCraft 0.20) adds the device-key proof;
/// a peer without it is refused, because its identity would be a mere claim.
const HANDSHAKE_VERSION: u32 = 2;
const ROLE_CONTROLLER: &str = "controller";
const ROLE_HOST: &str = "host";

fn too_old(who: &str) -> TetherError {
    TetherError::Denied(format!(
        "the {who} runs a TetherCraft older than 0.20 and cannot prove its identity: update TetherCraft on both PCs"
    ))
}

/// Hash of everything both sides said, plus the shared password key. Each
/// field is length-prefixed so no two exchanges can hash alike.
fn handshake_transcript(
    ctrl: (&str, &[u8; 32]),
    host: (&str, &[u8; 32]),
    msg_a: &[u8],
    msg_b: &[u8],
    pake_key: &[u8],
) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"tethercraft-handshake-v2");
    for part in [
        ctrl.0.as_bytes(),
        ctrl.1.as_slice(),
        host.0.as_bytes(),
        host.1.as_slice(),
        msg_a,
        msg_b,
        pake_key,
    ] {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part);
    }
    h.finalize().into()
}

/// Password proof of one side. The role is part of it, so a proof cannot be
/// sent back to the side it came from.
fn confirm_of(role: &str, transcript: &[u8; 32]) -> String {
    let mut h = Sha256::new();
    h.update(b"tethercraft-session-confirm-v2:");
    h.update(role.as_bytes());
    h.update(transcript);
    hex::encode(h.finalize())
}

fn identity_message(role: &str, transcript: &[u8; 32]) -> Vec<u8> {
    let mut m = b"tethercraft-device-proof-v2:".to_vec();
    m.extend_from_slice(role.as_bytes());
    m.extend_from_slice(transcript);
    m
}

/// Device-key proof: only the holder of the private key can make this, and it
/// is valid for this one exchange only.
fn sign_identity(signing: &SigningKey, role: &str, transcript: &[u8; 32]) -> String {
    use ed25519_dalek::Signer;
    hex::encode(signing.sign(&identity_message(role, transcript)).to_bytes())
}

fn verify_identity(
    key: &ed25519_dalek::VerifyingKey,
    role: &str,
    transcript: &[u8; 32],
    signature_hex: &str,
) -> Result<(), TetherError> {
    let denied = || TetherError::Denied(format!("the {role} could not prove its identity"));
    let sig = hex::decode(signature_hex)
        .ok()
        .and_then(|b| ed25519_dalek::Signature::from_slice(&b).ok())
        .ok_or_else(denied)?;
    key.verify_strict(&identity_message(role, transcript), &sig)
        .map_err(|_| denied())
}

fn expect_kind(env: &Envelope, want: MessageKind, who: &str) -> Result<(), TetherError> {
    if env.kind == want {
        Ok(())
    } else {
        Err(TetherError::Invalid(format!(
            "{who}: expected {want:?}, got {:?}",
            env.kind
        )))
    }
}

/// After the PAKE messages a close means the host rejected us (bad password or
/// policy), not a broken network. Say so instead of leaking an IO error.
fn recv_or_refused(stream: &mut SessionStream) -> Result<Envelope, TetherError> {
    stream.recv_envelope().map_err(|_| {
        TetherError::Denied(
            "host closed the session: wrong password, or the host refused".to_string(),
        )
    })
}

pub struct ControllerAuth {
    pub host_id: String,
    pub host_words: Vec<String>,
    pub host_key: [u8; 32],
    pub grants: Vec<tethercraft_core::Permission>,
    pub fps: u8,
    /// Host keyboard layout tag, when the host reports one.
    pub keyboard_layout: Option<String>,
}

pub fn controller_handshake(
    stream: &mut SessionStream,
    my_id: &str,
    signing: &SigningKey,
    password: &[u8],
    expected_host_key: Option<[u8; 32]>,
) -> Result<ControllerAuth, TetherError> {
    controller_handshake_with_totp(stream, my_id, signing, password, expected_host_key, None)
}

pub fn controller_handshake_with_totp(
    stream: &mut SessionStream,
    my_id: &str,
    signing: &SigningKey,
    password: &[u8],
    expected_host_key: Option<[u8; 32]>,
    totp_code: Option<&str>,
) -> Result<ControllerAuth, TetherError> {
    if my_id.is_empty() {
        return Err(TetherError::Invalid("device id required".to_string()));
    }
    if password.is_empty() {
        return Err(TetherError::Invalid("password required".to_string()));
    }
    let my_pub = public_key_bytes(signing);
    // 1. Pairing hello.
    let hello = HelloPayload {
        id: my_id.to_string(),
        key_hex: hex::encode(my_pub),
        version: HANDSHAKE_VERSION,
    };
    stream.send_envelope(&Envelope::new(
        MessageKind::PairingHello,
        my_pub,
        json_bytes(&hello)?,
    ))?;
    // 2. Host welcome with fingerprint words. The human compares these.
    let back = stream.recv_envelope()?;
    expect_kind(&back, MessageKind::PairingWelcome, "controller")?;
    let welcome: WelcomePayload = parse_json(&back.payload)?;
    if welcome.id.is_empty() || welcome.words.is_empty() {
        return Err(TetherError::Invalid("bad welcome".to_string()));
    }
    if welcome.version < HANDSHAKE_VERSION {
        return Err(too_old(ROLE_HOST));
    }
    let host_key = parse_public_key(&hex::decode(&welcome.key_hex).unwrap_or_default())?;
    // Pinned-key enforcement: a known host must present the recorded key.
    // First contact (None) proceeds; the caller records the key (TOFU).
    if let Some(expected) = expected_host_key {
        if host_key.to_bytes() != expected {
            return Err(TetherError::Denied(
                "host key changed: possible interception, refusing".to_string(),
            ));
        }
    }
    stream.peer_key = Some(host_key.to_bytes());
    // 3. PAKE: we are side A.
    use spake2::{Ed25519Group, Identity, Password, Spake2};
    let pw = Password::new(password);
    let id_a = Identity::new(b"controller");
    let id_b = Identity::new(b"host");
    let (state_a, msg_a) = Spake2::<Ed25519Group>::start_a(&pw, &id_a, &id_b);
    stream.send_envelope(&Envelope::new(
        MessageKind::PakeA,
        my_pub,
        json_bytes(&PakePayload {
            msg_hex: hex::encode(&msg_a),
        })?,
    ))?;
    // 4. Host message, finish, confirm our key.
    let back = stream.recv_envelope()?;
    if back.kind == MessageKind::SessionEnd {
        // Fixed text: nothing the other side says is authenticated yet.
        return Err(TetherError::Denied(LOGIN_LOCKED.to_string()));
    }
    expect_kind(&back, MessageKind::PakeB, "controller")?;
    let pake_b: PakePayload = parse_json(&back.payload)?;
    let msg_b = hex::decode(&pake_b.msg_hex)
        .map_err(|_| TetherError::Invalid("bad pake message".to_string()))?;
    let key_a = state_a
        .finish(&msg_b)
        .map_err(|e| TetherError::Invalid(format!("pake finish: {e:?}")))?;
    let transcript = handshake_transcript(
        (my_id, &my_pub),
        (&welcome.id, &host_key.to_bytes()),
        &msg_a,
        &msg_b,
        &key_a,
    );
    stream.send_envelope(&Envelope::new(
        MessageKind::OtpProof,
        my_pub,
        json_bytes(&ProofPayload {
            confirm_hex: confirm_of(ROLE_CONTROLLER, &transcript),
            signature_hex: sign_identity(signing, ROLE_CONTROLLER, &transcript),
            totp_code: totp_code
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        })?,
    ))?;
    // 5. Host proof must match; then the session terms arrive.
    let back = recv_or_refused(stream)?;
    expect_kind(&back, MessageKind::OtpProof, "controller")?;
    let proof: ProofPayload = parse_json(&back.payload)?;
    if proof.confirm_hex != confirm_of(ROLE_HOST, &transcript) {
        return Err(TetherError::Denied(
            "session key mismatch (wrong password?)".to_string(),
        ));
    }
    // Same password is not enough: the host must hold the key it showed.
    verify_identity(&host_key, ROLE_HOST, &transcript, &proof.signature_hex)?;
    // Enable ChaCha20-Poly1305 E2E encryption before SessionStart so every
    // post-handshake envelope (including relayed traffic) is confidential
    // and authenticated.
    let (k_c2h, k_h2c) = derive_session_keys(&key_a, &my_pub, &host_key.to_bytes());
    stream.enable_e2e(k_c2h, k_h2c);
    let back = recv_or_refused(stream)?;
    if back.kind == MessageKind::SessionEnd {
        let why = String::from_utf8_lossy(&back.payload).to_string();
        return Err(TetherError::Denied(format!(
            "the host refused the session: {why}"
        )));
    }
    expect_kind(&back, MessageKind::SessionStart, "controller")?;
    let start: StartPayload = parse_json(&back.payload)?;
    Ok(ControllerAuth {
        host_id: welcome.id,
        host_words: welcome.words,
        host_key: host_key.to_bytes(),
        grants: start.grants,
        fps: start.fps,
        keyboard_layout: start.keyboard_layout,
    })
}

pub struct HostAuth {
    pub peer_id: String,
    pub peer_key: [u8; 32],
}

/// What a controller is told when the host is not checking passwords for it.
pub const LOGIN_LOCKED: &str =
    "too many wrong passwords: the host refuses logins for now, try again in 10 minutes";

/// Host-side admission gate: peer id and verified device key in, Ok to admit.
pub type ApproveFn<'a> = dyn Fn(&str, &[u8; 32]) -> Result<(), TetherError> + 'a;

/// Everything the host needs to run a handshake except the socket, key and limiter.
pub struct HostHandshake<'a> {
    pub my_id: &'a str,
    pub password: &'a [u8],
    pub peer_label: &'a str,
    pub fps: u8,
    pub grants: Vec<tethercraft_core::Permission>,
    /// Local gate run after the password proof and before `SessionStart`:
    /// peer id and verified device key in, Ok to admit. An Err is sent to the
    /// controller as `SessionEnd` (encrypted) and returned from the handshake.
    /// This is where the host's accept prompt, blocklist and pin checks live, so
    /// the controller is never admitted to frame mode before the local user says yes.
    pub approve: Option<&'a ApproveFn<'a>>,
    /// Host keyboard layout tag reported at session start (e.g. "de").
    pub keyboard_layout: Option<String>,
}

pub fn host_handshake(
    stream: &mut SessionStream,
    signing: &SigningKey,
    hs: HostHandshake<'_>,
    limiter: &LoginRateLimiter,
) -> Result<HostAuth, TetherError> {
    host_handshake_with_totp(stream, signing, hs, limiter, None)
}

pub fn host_handshake_with_totp(
    stream: &mut SessionStream,
    signing: &SigningKey,
    hs: HostHandshake<'_>,
    limiter: &LoginRateLimiter,
    totp_secret_b32: Option<&str>,
) -> Result<HostAuth, TetherError> {
    let HostHandshake {
        my_id,
        password,
        peer_label,
        fps,
        grants,
        approve,
        keyboard_layout,
    } = hs;
    let hs_layout = keyboard_layout.clone();
    if my_id.is_empty() {
        return Err(TetherError::Invalid("device id required".to_string()));
    }
    let my_pub = public_key_bytes(signing);
    // 1. Controller hello.
    let back = stream.recv_envelope()?;
    expect_kind(&back, MessageKind::PairingHello, "host")?;
    let hello: HelloPayload = parse_json(&back.payload)?;
    if hello.id.is_empty() {
        return Err(TetherError::Invalid("bad hello".to_string()));
    }
    if hello.version < HANDSHAKE_VERSION {
        return Err(too_old(ROLE_CONTROLLER));
    }
    let peer_key = parse_public_key(&hex::decode(&hello.key_hex).unwrap_or_default())?;
    stream.peer_key = Some(peer_key.to_bytes());
    // 2. Welcome with our fingerprint words (shown locally too).
    let words = fingerprint_words(&my_pub);
    let welcome = WelcomePayload {
        id: my_id.to_string(),
        key_hex: hex::encode(my_pub),
        words,
        version: HANDSHAKE_VERSION,
    };
    stream.send_envelope(&Envelope::new(
        MessageKind::PairingWelcome,
        my_pub,
        json_bytes(&welcome)?,
    ))?;
    // 3. PAKE side B.
    let back = stream.recv_envelope()?;
    expect_kind(&back, MessageKind::PakeA, "host")?;
    let pake_a: PakePayload = parse_json(&back.payload)?;
    let msg_a = hex::decode(&pake_a.msg_hex)
        .map_err(|_| TetherError::Invalid("bad pake message".to_string()))?;
    // Counted before the password is looked at; taken back on success.
    if !limiter.begin(peer_label) {
        let _ = stream.send_envelope(&Envelope::new(
            MessageKind::SessionEnd,
            my_pub,
            LOGIN_LOCKED.as_bytes().to_vec(),
        ));
        return Err(TetherError::Denied(
            "login locked: too many wrong passwords".to_string(),
        ));
    }
    use spake2::{Ed25519Group, Identity, Password, Spake2};
    let pw = Password::new(password);
    let id_a = Identity::new(b"controller");
    let id_b = Identity::new(b"host");
    let (state_b, msg_b) = Spake2::<Ed25519Group>::start_b(&pw, &id_a, &id_b);
    stream.send_envelope(&Envelope::new(
        MessageKind::PakeB,
        my_pub,
        json_bytes(&PakePayload {
            msg_hex: hex::encode(&msg_b),
        })?,
    ))?;
    // 4. Controller proof must match our key.
    let back = stream.recv_envelope()?;
    expect_kind(&back, MessageKind::OtpProof, "host")?;
    let proof: ProofPayload = parse_json(&back.payload)?;
    let key_b = state_b
        .finish(&msg_a)
        .map_err(|_| TetherError::Denied("password proof failed".to_string()))?;
    let transcript = handshake_transcript(
        (&hello.id, &peer_key.to_bytes()),
        (my_id, &my_pub),
        &msg_a,
        &msg_b,
        &key_b,
    );
    if proof.confirm_hex != confirm_of(ROLE_CONTROLLER, &transcript) {
        return Err(TetherError::Denied("password proof failed".to_string()));
    }
    // The key in the hello was only a claim until here. Tier, pin and
    // blocklist all go by it, so its owner has to sign this exchange.
    verify_identity(
        &peer_key,
        ROLE_CONTROLLER,
        &transcript,
        &proof.signature_hex,
    )?;
    if let Some(secret_b32) = totp_secret_b32 {
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let ok = proof
            .totp_code
            .as_deref()
            .and_then(|code| crate::totp::verify_totp(secret_b32, code, now_secs).ok())
            .unwrap_or(false);
        if !ok {
            return Err(TetherError::Denied(
                "2FA TOTP code required or invalid".to_string(),
            ));
        }
    }
    limiter.record_success(peer_label);
    // 5. Confirm and send session terms.
    stream.send_envelope(&Envelope::new(
        MessageKind::OtpProof,
        my_pub,
        json_bytes(&ProofPayload {
            confirm_hex: confirm_of(ROLE_HOST, &transcript),
            signature_hex: sign_identity(signing, ROLE_HOST, &transcript),
            totp_code: None,
        })?,
    ))?;
    // Enable ChaCha20-Poly1305 E2E encryption before SessionStart.
    let (k_c2h, k_h2c) = derive_session_keys(&key_b, &peer_key.to_bytes(), &my_pub);
    stream.enable_e2e(k_h2c, k_c2h);
    if let Some(gate) = approve {
        if let Err(e) = gate(&hello.id, &peer_key.to_bytes()) {
            let reason = match &e {
                TetherError::Denied(m) => m.trim_start_matches("gate: ").to_string(),
                other => other.to_string(),
            };
            let _ = stream.send_envelope(&Envelope::new(
                MessageKind::SessionEnd,
                my_pub,
                reason.into_bytes(),
            ));
            return Err(e);
        }
    }
    stream.send_envelope(&Envelope::new(
        MessageKind::SessionStart,
        my_pub,
        json_bytes(&StartPayload {
            grants,
            fps,
            keyboard_layout: hs_layout.clone(),
        })?,
    ))?;
    Ok(HostAuth {
        peer_id: hello.id,
        peer_key: peer_key.to_bytes(),
    })
}

/// Compact binary wire format for `MessageKind::AudioFrame`:
/// `rate: u32 LE`, `channels: u8`, `encoding: u8 (0 = PCM16 LE, 2 = IMA-ADPCM 4:1)`, then payload.
pub fn encode_audio_frame(
    sample_rate: u32,
    channels: u8,
    pcm16_le: &[u8],
) -> Result<Vec<u8>, TetherError> {
    if sample_rate == 0 || channels == 0 || channels > 2 {
        return Err(TetherError::Invalid("bad audio format".to_string()));
    }
    if pcm16_le.is_empty() || pcm16_le.len() > 192_000 {
        return Err(TetherError::Invalid("bad audio payload size".to_string()));
    }
    let mut out = Vec::with_capacity(6 + pcm16_le.len());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.push(channels);
    out.push(0u8); // encoding 0 = 16-bit signed LE PCM
    out.extend_from_slice(pcm16_le);
    Ok(out)
}

/// Encode 16-bit LE PCM using 4:1 IMA-ADPCM (`encoding = 2`) so each 20 ms
/// 48 kHz stereo packet fits inside a single QUIC UDP datagram (~973 bytes).
pub fn encode_audio_frame_compressed(
    sample_rate: u32,
    channels: u8,
    pcm16_le: &[u8],
) -> Result<Vec<u8>, TetherError> {
    if sample_rate == 0 || channels == 0 || channels > 2 {
        return Err(TetherError::Invalid("bad audio format".to_string()));
    }
    if pcm16_le.is_empty() || pcm16_le.len() > 192_000 {
        return Err(TetherError::Invalid("bad audio payload size".to_string()));
    }
    let adpcm = crate::audio_codec::encode_ima_adpcm(channels, pcm16_le)?;
    let mut out = Vec::with_capacity(6 + adpcm.len());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.push(channels);
    out.push(2u8); // encoding 2 = IMA-ADPCM 4:1
    out.extend_from_slice(&adpcm);
    Ok(out)
}

pub fn decode_audio_frame(bytes: &[u8]) -> Result<(u32, u8, &[u8]), TetherError> {
    if bytes.len() < 7 {
        return Err(TetherError::Invalid("audio frame too short".to_string()));
    }
    let rate = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let channels = bytes[4];
    let encoding = bytes[5];
    if rate == 0 || channels == 0 || channels > 2 || encoding != 0 {
        return Err(TetherError::Invalid(
            "unsupported audio frame header".to_string(),
        ));
    }
    Ok((rate, channels, &bytes[6..]))
}

/// Decode any supported `AudioFrame` (`encoding = 0` raw PCM16 LE or
/// `encoding = 2` IMA-ADPCM) back into interleaved 16-bit signed LE PCM.
pub fn decode_audio_frame_pcm(bytes: &[u8]) -> Result<(u32, u8, Vec<u8>), TetherError> {
    if bytes.len() < 7 {
        return Err(TetherError::Invalid("audio frame too short".to_string()));
    }
    let rate = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let channels = bytes[4];
    let encoding = bytes[5];
    if rate == 0 || channels == 0 || channels > 2 {
        return Err(TetherError::Invalid(
            "unsupported audio frame header".to_string(),
        ));
    }
    match encoding {
        0 => Ok((rate, channels, bytes[6..].to_vec())),
        2 => {
            let pcm = crate::audio_codec::decode_ima_adpcm(channels, &bytes[6..])?;
            Ok((rate, channels, pcm))
        }
        _ => Err(TetherError::Invalid(format!(
            "unsupported audio encoding {encoding}"
        ))),
    }
}

/// Raw RGBA frame wire format: width u32 LE, height u32 LE, then bytes.
pub fn encode_frame(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, TetherError> {
    if width == 0 || height == 0 || width > 7680 || height > 4320 {
        return Err(TetherError::Invalid("bad frame dimensions".to_string()));
    }
    if rgba.len() != width as usize * height as usize * 4 {
        return Err(TetherError::Invalid("frame size mismatch".to_string()));
    }
    let mut out = Vec::with_capacity(8 + rgba.len());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(rgba);
    Ok(out)
}

pub fn decode_frame(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), TetherError> {
    if bytes.len() < 8 {
        return Err(TetherError::Invalid("frame too short".to_string()));
    }
    let mut w = [0u8; 4];
    let mut h = [0u8; 4];
    w.copy_from_slice(&bytes[..4]);
    h.copy_from_slice(&bytes[4..8]);
    let (width, height) = (u32::from_le_bytes(w), u32::from_le_bytes(h));
    if width == 0 || height == 0 || width > 7680 || height > 4320 {
        return Err(TetherError::Invalid("bad frame dimensions".to_string()));
    }
    let need = width as usize * height as usize * 4;
    if bytes.len() - 8 != need {
        return Err(TetherError::Invalid("frame size mismatch".to_string()));
    }
    Ok((width, height, bytes[8..].to_vec()))
}

/// Minimal binary PPM writer: no encoder dependency, viewable everywhere.
pub fn write_ppm(path: &str, width: u32, height: u32, rgba: &[u8]) -> Result<(), TetherError> {
    use std::io::Write;
    let need = width as usize * height as usize * 4;
    if rgba.len() != need {
        return Err(TetherError::Invalid("frame size mismatch".to_string()));
    }
    let mut out = Vec::with_capacity(32 + need / 4 * 3);
    let header = format!("P6\n{width} {height}\n255\n");
    out.extend_from_slice(header.as_bytes());
    let mut i = 0;
    while i + 4 <= rgba.len() {
        out.push(rgba[i]);
        out.push(rgba[i + 1]);
        out.push(rgba[i + 2]);
        i += 4;
    }
    let mut f =
        std::fs::File::create(path).map_err(|e| TetherError::Invalid(format!("save: {e}")))?;
    f.write_all(&out)
        .map_err(|e| TetherError::Invalid(format!("save: {e}")))?;
    Ok(())
}

/// Connect, handshake, then read frames for a bounded window and save the
/// first one. Used for scripted milestone checks and CI-style runs.
pub fn run_headless_controller(
    addr: &str,
    password: &[u8],
    out_path: &str,
) -> Result<u32, TetherError> {
    Ok(run_headless_controller_count(addr, password, 1, Some(out_path), false, None, None)?.0)
}

/// Pinned variant: enforces the recorded host key and hands the presented key
/// back for TOFU recording. Reads a single frame. When `via_server` is set,
/// dials through the rendezvous relay; a known host key is required.
pub fn run_headless_controller_pinned(
    addr: &str,
    password: &[u8],
    out_path: &str,
    expected_host_key: Option<[u8; 32]>,
    via_server: Option<&str>,
) -> Result<[u8; 32], TetherError> {
    let via_target;
    let via = match (via_server, expected_host_key) {
        (Some(server), Some(key)) => {
            via_target = hex::encode(key);
            Some((server, via_target.as_str()))
        }
        (Some(_), None) => {
            return Err(TetherError::Invalid(
                "relay needs a known host key: connect directly first (or pin the key)".to_string(),
            ));
        }
        (None, _) => None,
    };
    let (_, key) = run_headless_controller_count(
        addr,
        password,
        1,
        Some(out_path),
        false,
        expected_host_key,
        via,
    )?;
    Ok(key)
}

/// Dial a `SessionStream` directly: `quic://host:port` uses QUIC over UDP
/// (reliable control bi-stream + video uni-streams + audio datagrams), while
/// bare `host:port` uses TCP.
pub fn dial_session(
    addr: &str,
    expected_host_key: Option<[u8; 32]>,
    timeout: Duration,
) -> Result<SessionStream, TetherError> {
    if let Some(target) = addr.strip_prefix("quic://") {
        #[cfg(feature = "quic")]
        {
            let qs = crate::quic::quic_dial(target, expected_host_key, timeout)?;
            return SessionStream::from_quic(qs);
        }
        #[cfg(not(feature = "quic"))]
        {
            let _ = (target, expected_host_key, timeout);
            return Err(TetherError::NotImplemented(
                "QUIC transport disabled in this build".to_string(),
            ));
        }
    }
    let _ = expected_host_key;
    SessionStream::new(dial(addr, timeout)?)
}

/// How an `auto_connect` session was reached. Reported for logging and audit:
/// direct means the relay was skipped, relay means direct was tried first.
pub struct AutoInfo {
    pub tried_direct: Vec<String>,
    pub used_relay: bool,
    pub direct_addr: Option<String>,
}

/// Fetch dialable direct candidates for `target_id` from the rendezvous
/// server. Never fails the session: any error yields an empty list meaning
/// relay-only. Only the explicit `direct` list is returned; the observed
/// TCP source addr is ephemeral and not dialable.
pub fn fetch_direct_candidates(server_addr: &str, target_id: &str) -> Vec<String> {
    if server_addr.trim().is_empty() || target_id.trim().is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    let conn = dial(server_addr, Duration::from_secs(5));
    let mut stream = match conn {
        Ok(s) => s,
        Err(_) => return out,
    };
    let req = serde_json::json!({"op": "lookup", "id": target_id});
    if send_json_line(&mut stream, &req).is_err() {
        return out;
    }
    let resp = match read_json_line(&mut stream) {
        Ok(v) => v,
        Err(_) => return out,
    };
    if resp.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        if let Some(arr) = resp
            .get("peer")
            .and_then(|p| p.get("direct"))
            .and_then(|d| d.as_array())
        {
            for v in arr {
                if let Some(s) = v.as_str() {
                    let t = s.trim();
                    if !t.is_empty() && t.len() <= 64 && !out.iter().any(|e| e == t) {
                        out.push(t.to_string());
                        if out.len() >= 8 {
                            break;
                        }
                    }
                }
            }
        }
    }
    out
}

/// Try each candidate in order with `timeout_each` per attempt. Returns the
/// first live session plus the winning addr. Candidates are hints only;
/// authentication still happens in the SPAKE2 handshake after dial.
pub fn dial_first(
    candidates: &[String],
    expected_host_key: Option<[u8; 32]>,
    timeout_each: Duration,
) -> Result<(SessionStream, String), TetherError> {
    let mut tried: u32 = 0;
    for raw in candidates {
        let addr = raw.trim();
        if addr.is_empty() || addr.len() > 128 {
            continue;
        }
        tried += 1;
        match dial_session(addr, expected_host_key, timeout_each) {
            Ok(sess) => return Ok((sess, addr.to_string())),
            Err(_) => continue,
        }
    }
    Err(TetherError::Invalid(format!(
        "no direct candidate answered (tried {tried})"
    )))
}

/// Direct-first connect: try `hint_addrs` plus server-fetched candidates,
/// then fall back to `relay_connect`. The returned `AutoInfo` tells the
/// caller which path won for logging and audit.
pub fn auto_connect(
    server_addr: &str,
    target_id: &str,
    hint_addrs: &[String],
    expected_host_key: Option<[u8; 32]>,
    timeout_each: Duration,
    relay_my_id: &str,
) -> Result<(SessionStream, AutoInfo), TetherError> {
    let mut combined: Vec<String> = Vec::new();
    for h in hint_addrs {
        let t = h.trim();
        if !t.is_empty() && t.len() <= 128 && !combined.iter().any(|e| e == t) {
            combined.push(t.to_string());
        }
    }
    for fetched in fetch_direct_candidates(server_addr, target_id) {
        if !combined.iter().any(|e| e == &fetched) {
            combined.push(fetched);
        }
    }
    let tried_direct = combined.clone();
    if !combined.is_empty() {
        if let Ok((sess, addr)) = dial_first(&combined, expected_host_key, timeout_each) {
            return Ok((
                sess,
                AutoInfo {
                    tried_direct,
                    used_relay: false,
                    direct_addr: Some(addr),
                },
            ));
        }
    }
    if relay_my_id.trim().is_empty() {
        return Err(TetherError::Invalid(
            "direct failed and no relay identity to fall back with".to_string(),
        ));
    }
    let raw = relay_connect(server_addr, relay_my_id, target_id)?;
    let sess = SessionStream::new(raw)?;
    Ok((
        sess,
        AutoInfo {
            tried_direct,
            used_relay: true,
            direct_addr: None,
        },
    ))
}

/// Dialable addrs for this host: loopback plus the LAN IP seen on the
/// default route, each with `port`. Used for rendezvous `register` so
/// controllers can try direct before relay. Never fails: worst case is
/// loopback only.
pub fn local_direct_addrs(port: u16) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let loopback = format!("127.0.0.1:{port}");
    out.push(loopback);
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(local) = sock.local_addr() {
                let ip = local.ip().to_string();
                if !ip.starts_with("0.") {
                    let cand = format!("{ip}:{port}");
                    if !out.iter().any(|e| e == &cand) {
                        out.push(cand);
                    }
                }
            }
        }
    }
    out
}

/// Register this host with the rendezvous server and keep a heartbeat
/// alive until `stop` is set. Failures are returned once for logging;
/// the relay await loop still runs, direct just will not be fetched.
pub fn announce_host(
    server_addr: &str,
    id: &str,
    key_hex: &str,
    direct: &[String],
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<(), TetherError> {
    if server_addr.trim().is_empty() || id.trim().is_empty() || key_hex.trim().is_empty() {
        return Err(TetherError::Invalid(
            "register needs server, id and key".to_string(),
        ));
    }
    let reg = serde_json::json!({
        "op": "register",
        "id": id,
        "key": key_hex,
        "direct": direct,
    });
    let mut stream = dial(server_addr, Duration::from_secs(5))?;
    send_json_line(&mut stream, &reg)?;
    let resp = read_json_line(&mut stream)?;
    if !resp.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Err(TetherError::Invalid(format!("register refused: {resp}")));
    }
    let server = server_addr.to_string();
    let own = id.to_string();
    std::thread::spawn(move || {
        use std::sync::atomic::Ordering;
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_secs(60));
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let mut hb = match dial(&server, Duration::from_secs(5)) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let req = serde_json::json!({"op": "heartbeat", "id": own});
            if send_json_line(&mut hb, &req).is_err() {
                continue;
            }
            let _ = read_json_line(&mut hb);
        }
    });
    Ok(())
}

pub fn run_headless_controller_count(
    addr: &str,
    password: &[u8],
    want_frames: u32,
    out_path: Option<&str>,
    input_probe: bool,
    expected_host_key: Option<[u8; 32]>,
    via: Option<(&str, &str)>,
) -> Result<(u32, [u8; 32]), TetherError> {
    let signing = crate::device_identity()?;
    let mut sess = match via {
        Some((server, target_id)) => {
            SessionStream::new(relay_connect(server, "tethercraft-cli", target_id)?)?
        }
        None => dial_session(addr, expected_host_key, Duration::from_secs(10))?,
    };
    let auth = controller_handshake(
        &mut sess,
        &crate::device_name(),
        &signing,
        password,
        expected_host_key,
    )?;
    sess.set_frame_timeouts()?;
    if input_probe {
        // Benign zero-delta scroll: exercises the whole input path (parse,
        // host permission check, injection call) without moving the pointer.
        let payload = json_bytes(&tethercraft_input::InputEvent::MouseScroll { dx: 0, dy: 0 })?;
        sess.send_envelope(&Envelope::new(MessageKind::InputEvent, [0u8; 32], payload))?;
    }
    let mut got = 0u32;
    let mut saved_first = false;
    let mut decoder = StreamDecoder::new()?;
    while got < want_frames {
        match sess.recv_envelope() {
            Ok(env) => match env.kind {
                MessageKind::Frame | MessageKind::FrameH264 => {
                    if let Some((w, h, rgba)) = decoder.decode(env.kind, &env.payload)? {
                        got = got.saturating_add(1);
                        if !saved_first {
                            if let Some(p) = out_path {
                                write_ppm(p, w, h, &rgba)?;
                            }
                            saved_first = true;
                        }
                    }
                }
                MessageKind::SessionEnd => break,
                _ => {}
            },
            Err(e) => {
                return Err(TetherError::Invalid(format!(
                    "recv failed after {got} frames: {e}"
                )))
            }
        }
    }
    let _ = sess.send_envelope(&Envelope::new(
        MessageKind::SessionEnd,
        [0u8; 32],
        Vec::new(),
    ));
    Ok((got, auth.host_key))
}

/// H.264 frame payload: width u32 LE, height u32 LE, then NAL units.
pub fn encode_frame_h264(width: u32, height: u32, nal: &[u8]) -> Result<Vec<u8>, TetherError> {
    if width == 0 || height == 0 || width > 7680 || height > 4320 {
        return Err(TetherError::Invalid("bad frame dimensions".to_string()));
    }
    if nal.is_empty() || nal.len() > MAX_MESSAGE_BYTES - 8 {
        return Err(TetherError::Invalid("bad h264 payload".to_string()));
    }
    let mut out = Vec::with_capacity(8 + nal.len());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(nal);
    Ok(out)
}

pub fn decode_frame_h264(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), TetherError> {
    if bytes.len() < 8 {
        return Err(TetherError::Invalid("h264 frame too short".to_string()));
    }
    let mut w = [0u8; 4];
    let mut h = [0u8; 4];
    w.copy_from_slice(&bytes[..4]);
    h.copy_from_slice(&bytes[4..8]);
    let (width, height) = (u32::from_le_bytes(w), u32::from_le_bytes(h));
    if width == 0 || height == 0 || width > 7680 || height > 4320 {
        return Err(TetherError::Invalid("bad frame dimensions".to_string()));
    }
    if bytes.len() == 8 {
        return Err(TetherError::Invalid("empty h264 payload".to_string()));
    }
    Ok((width, height, bytes[8..].to_vec()))
}

/// Stateful decoder for a live stream: raw frames pass through, H.264 NALs
/// go through a persistent decoder. `Ok(None)` means the decoder needs more
/// data; the caller skips the frame, it is not an error.
///
/// Without the `h264` feature (cross builds like the musl probe) the H.264
/// path reports NotImplemented and raw keeps working.
pub struct StreamDecoder {
    #[cfg(feature = "h264")]
    h264: tethercraft_codec::h264::H264Decoder,
}

impl StreamDecoder {
    pub fn new() -> Result<Self, TetherError> {
        #[cfg(feature = "h264")]
        {
            Ok(Self {
                h264: tethercraft_codec::h264::H264Decoder::new()?,
            })
        }
        #[cfg(not(feature = "h264"))]
        {
            Err(TetherError::NotImplemented(
                "h264 disabled in this build; raw frames only".to_string(),
            ))
        }
    }

    pub fn decode(
        &mut self,
        kind: MessageKind,
        payload: &[u8],
    ) -> Result<Option<(u32, u32, Vec<u8>)>, TetherError> {
        match kind {
            MessageKind::Frame => {
                let (w, h, px) = decode_frame(payload)?;
                Ok(Some((w, h, px)))
            }
            #[cfg(feature = "h264")]
            MessageKind::FrameH264 => {
                let (w, h, nal) = decode_frame_h264(payload)?;
                match self.h264.decode(&nal)? {
                    Some((dw, dh, px)) => {
                        if dw != w || dh != h {
                            return Err(TetherError::Invalid(
                                "h264 dimensions disagree with header".to_string(),
                            ));
                        }
                        Ok(Some((dw, dh, px)))
                    }
                    None => Ok(None),
                }
            }
            #[cfg(not(feature = "h264"))]
            MessageKind::FrameH264 => Err(TetherError::NotImplemented(
                "h264 disabled in this build; restart the host with --codec raw".to_string(),
            )),
            _ => Err(TetherError::Invalid("not a frame".to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// The claim reply and the peer's first frame in one segment: the reply
    /// parses and every session byte is still on the socket.
    #[test]
    fn relay_reply_leaves_session_bytes_on_the_socket() {
        use std::io::{Read as _, Write as _};
        let listener = listen("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(116));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener
                .accept()
                .unwrap_or_else(|_| std::process::exit(117));
            s.write_all(b"{\"ok\":true}\n\x00\x00\x00\x05hello").is_ok()
        });
        let mut c = dial(&format!("127.0.0.1:{port}"), Duration::from_secs(5))
            .unwrap_or_else(|_| std::process::exit(118));
        assert!(server.join().unwrap_or(false));
        let reply = read_json_line(&mut c).unwrap_or_default();
        assert!(reply["ok"] == true);
        let mut rest = [0u8; 9];
        assert!(c.read_exact(&mut rest).is_ok(), "session bytes were lost");
        assert!(&rest == b"\x00\x00\x00\x05hello");
    }

    fn test_key(byte: u8) -> SigningKey {
        SigningKey::from_bytes(&[byte; 32])
    }

    fn loopback_pair() -> (SessionStream, SessionStream) {
        let listener = listen("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(111));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (s, _) = listener
                .accept()
                .unwrap_or_else(|_| std::process::exit(112));
            tx.send(SessionStream::new(s).map_err(|e| e.to_string()))
                .unwrap_or(());
        });
        let c = dial(&format!("127.0.0.1:{port}"), Duration::from_secs(5))
            .unwrap_or_else(|_| std::process::exit(113));
        let host = rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or(Err("no host".to_string()));
        let host = host.unwrap_or_else(|_| std::process::exit(114));
        let controller = SessionStream::new(c).unwrap_or_else(|_| std::process::exit(115));
        (controller, host)
    }

    #[test]
    fn handshake_same_password() {
        let (mut c, mut h) = loopback_pair();
        let ck = test_key(1);
        let hk = test_key(2);
        let handle = std::thread::spawn(move || {
            let limiter = LoginRateLimiter::new(5, 60);
            host_handshake(
                &mut h,
                &hk,
                HostHandshake {
                    my_id: "host-1",
                    password: b"correct horse",
                    peer_label: "test-peer",
                    fps: 10,
                    grants: vec![tethercraft_core::Permission::Keyboard],
                    approve: None,
                    keyboard_layout: None,
                },
                &limiter,
            )
        });
        let auth = controller_handshake(&mut c, "ctrl-1", &ck, b"correct horse", None).unwrap_or(
            ControllerAuth {
                host_id: String::new(),
                host_words: Vec::new(),
                host_key: [0u8; 32],
                grants: Vec::new(),
                fps: 0,
                keyboard_layout: None,
            },
        );
        let host_auth = handle
            .join()
            .unwrap_or(Err(TetherError::Invalid("join".to_string())));
        assert!(host_auth.is_ok());
        assert!(auth.host_id == "host-1");
        assert!(auth.host_words.len() == 8);
        assert!(auth.grants == vec![tethercraft_core::Permission::Keyboard]);
        assert!(c.peer_key.is_some());
    }

    #[test]
    fn handshake_wrong_password_fails() {
        let (mut c, mut h) = loopback_pair();
        let ck = test_key(1);
        let hk = test_key(2);
        let handle = std::thread::spawn(move || {
            let limiter = LoginRateLimiter::new(5, 60);
            host_handshake(
                &mut h,
                &hk,
                HostHandshake {
                    my_id: "host-1",
                    password: b"right",
                    peer_label: "test-peer",
                    fps: 10,
                    grants: Vec::new(),
                    approve: None,
                    keyboard_layout: None,
                },
                &limiter,
            )
        });
        assert!(controller_handshake(&mut c, "ctrl-1", &ck, b"wrong", None).is_err());
        let host_auth = handle.join().unwrap_or(Ok(HostAuth {
            peer_id: String::new(),
            peer_key: [0u8; 32],
        }));
        assert!(host_auth.is_err());
    }

    #[test]
    fn handshake_wrong_pin_fails() {
        let (mut c, mut h) = loopback_pair();
        let ck = test_key(1);
        let hk = test_key(2);
        let handle = std::thread::spawn(move || {
            let limiter = LoginRateLimiter::new(5, 60);
            host_handshake(
                &mut h,
                &hk,
                HostHandshake {
                    my_id: "host-1",
                    password: b"right",
                    peer_label: "test-peer",
                    fps: 10,
                    grants: Vec::new(),
                    approve: None,
                    keyboard_layout: None,
                },
                &limiter,
            )
        });
        // Right password, wrong pinned key: must still refuse.
        assert!(controller_handshake(&mut c, "ctrl-1", &ck, b"right", Some([9u8; 32])).is_err());
        let _ = handle.join();
    }

    fn loopback_listener() -> (std::net::TcpListener, String) {
        let listener = listen("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(121));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let addr = format!("127.0.0.1:{port}");
        (listener, addr)
    }

    #[test]
    fn dial_first_hits_loopback_and_skips_bad() {
        let (listener, addr) = loopback_listener();
        std::thread::spawn(move || {
            let _ = listener.accept();
        });
        let cands = vec![String::new(), "127.0.0.1:1".to_string(), addr.clone()];
        let got = dial_first(&cands, None, Duration::from_millis(300));
        assert!(got.is_ok());
        if let Ok((_, won)) = got {
            assert!(won == addr);
        }
        assert!(dial_first(&[], None, Duration::from_millis(100)).is_err());
        assert!(dial_first(&[String::new()], None, Duration::from_millis(100)).is_err());
    }

    #[test]
    fn fetch_returns_empty_on_bad_inputs() {
        assert!(fetch_direct_candidates("", "x").is_empty());
        assert!(fetch_direct_candidates("127.0.0.1:1", "").is_empty());
        // Closed port: dial fails, must yield empty rather than error.
        assert!(fetch_direct_candidates("127.0.0.1:1", "ghost").is_empty());
    }

    #[test]
    fn auto_prefers_direct_loopback() {
        let (listener, addr) = loopback_listener();
        std::thread::spawn(move || {
            let _ = listener.accept();
        });
        let res = auto_connect(
            "127.0.0.1:1",
            "ghost-target",
            std::slice::from_ref(&addr),
            None,
            Duration::from_millis(300),
            "tethercraft-cli",
        );
        assert!(res.is_ok());
        if let Ok((_, info)) = res {
            assert!(!info.used_relay);
            assert!(info.direct_addr.as_deref() == Some(addr.as_str()));
            assert!(info.tried_direct.contains(&addr));
        }
        // No direct and no relay reachable: must error, never panic.
        assert!(auto_connect(
            "127.0.0.1:1",
            "ghost-target",
            &[],
            None,
            Duration::from_millis(100),
            "tethercraft-cli",
        )
        .is_err());
    }

    #[test]
    fn local_addrs_always_include_loopback() {
        let addrs = local_direct_addrs(21120);
        assert!(addrs.iter().any(|a| a == "127.0.0.1:21120"));
        assert!(addrs.len() <= 8);
        assert!(announce_host(
            "127.0.0.1:1",
            "id",
            "key",
            &addrs,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
        )
        .is_err());
        assert!(announce_host(
            "",
            "id",
            "key",
            &addrs,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
        )
        .is_err());
    }

    #[test]
    fn frame_codec_roundtrip() {
        let rgba = vec![9u8; 4 * 4 * 4];
        let bytes = encode_frame(4, 4, &rgba).unwrap_or_default();
        assert!(!bytes.is_empty());
        let (w, h, back) = decode_frame(&bytes).unwrap_or((0, 0, Vec::new()));
        assert!(w == 4 && h == 4);
        assert!(back == rgba);
        assert!(encode_frame(0, 4, &rgba).is_err());
        assert!(decode_frame(&bytes[..bytes.len() - 1]).is_err());
        assert!(decode_frame(b"junk").is_err());
    }

    #[test]
    fn frame_h264_payload_roundtrip() {
        let nal = vec![0u8, 0, 0, 1, 0x65, 1, 2, 3];
        let bytes = encode_frame_h264(320, 200, &nal).unwrap_or_default();
        assert!(!bytes.is_empty());
        let (w, h, back) = decode_frame_h264(&bytes).unwrap_or((0, 0, Vec::new()));
        assert!(w == 320 && h == 200);
        assert!(back == nal);
        assert!(encode_frame_h264(0, 200, &nal).is_err());
        assert!(encode_frame_h264(320, 200, &[]).is_err());
        assert!(decode_frame_h264(b"short").is_err());
    }

    #[test]
    fn stream_decoder_passes_raw_through() {
        let rgba = vec![7u8; 4 * 4 * 4];
        let bytes = encode_frame(4, 4, &rgba).unwrap_or_default();
        let mut dec = match StreamDecoder::new() {
            Ok(d) => d,
            Err(_) => {
                // No Cisco binary on this machine: construction must fail
                // consistently, and the live path reports it instead of running.
                assert!(StreamDecoder::new().is_err());
                return;
            }
        };
        let got = dec.decode(MessageKind::Frame, &bytes).unwrap_or(None);
        assert!(got == Some((4, 4, rgba)));
        assert!(dec.decode(MessageKind::Ping, &bytes).is_err());
    }

    #[test]
    fn audio_frame_roundtrip() {
        let pcm = vec![1u8, 2, 3, 4, 5, 6, 7, 8];
        let wire = encode_audio_frame(48_000, 2, &pcm).unwrap_or_default();
        assert!(wire.len() == 6 + pcm.len());
        let dec = decode_audio_frame(&wire);
        assert!(dec.is_ok());
        if let Ok((rate, ch, body)) = dec {
            assert!(rate == 48_000 && ch == 2 && body == pcm.as_slice());
        }
        assert!(encode_audio_frame(0, 2, &pcm).is_err());
        assert!(encode_audio_frame(48_000, 3, &pcm).is_err());
        assert!(decode_audio_frame(b"short").is_err());
    }

    #[test]
    fn e2e_session_encrypts_and_rejects_tampering() {
        // 1. After handshake, both halves are encrypted and exchange envelopes.
        let (mut c, mut h) = loopback_pair();
        let ck = test_key(11);
        let hk = test_key(12);
        let handle = std::thread::spawn(move || {
            let limiter = LoginRateLimiter::new(5, 60);
            let auth = host_handshake(
                &mut h,
                &hk,
                HostHandshake {
                    my_id: "host-e2e",
                    password: b"secret-pw",
                    peer_label: "test-peer",
                    fps: 10,
                    grants: Vec::new(),
                    approve: None,
                    keyboard_layout: None,
                },
                &limiter,
            )?;
            assert!(h.is_encrypted());
            let env = h.recv_envelope()?;
            Ok::<(HostAuth, Envelope), TetherError>((auth, env))
        });
        let ca = controller_handshake(&mut c, "ctrl-e2e", &ck, b"secret-pw", None);
        assert!(ca.is_ok());
        assert!(c.is_encrypted());
        let sent = Envelope::new(MessageKind::ChatMsg, [0u8; 32], b"top-secret-msg".to_vec());
        assert!(c.send_envelope(&sent).is_ok());
        let host_res = handle.join();
        assert!(host_res.is_ok());
        if let Ok(Ok((_, got))) = host_res {
            assert!(got.kind == MessageKind::ChatMsg);
            assert!(got.payload == b"top-secret-msg");
        }

        // 2. Ciphertext hides plaintext and flipping 1 bit fails AEAD auth.
        let (k_c2h, k_h2c) = derive_session_keys(b"shared", &[1u8; 32], &[2u8; 32]);
        assert!(k_c2h != k_h2c);
        let mut enc = DirCipher::new(k_c2h);
        let mut dec = DirCipher::new(k_c2h);
        let pt = b"sensitive desktop frame payload";
        let mut ct = enc.encrypt(pt).unwrap_or_default();
        assert!(!ct.is_empty());
        assert!(!ct.windows(pt.len()).any(|w| w == pt));
        // Flip one byte in transit (simulating a malicious relay operator).
        ct[0] ^= 0x01;
        assert!(matches!(dec.decrypt(&ct), Err(TetherError::Denied(_))));
    }

    #[cfg(feature = "quic")]
    #[test]
    fn quic_full_e2e_handshake_and_media_roundtrip() -> Result<(), TetherError> {
        let hk = test_key(31);
        let ck = test_key(32);
        let host_pub = public_key_bytes(&hk);

        let listener = crate::quic::QuicListener::bind("127.0.0.1:0", &hk)?;
        let addr = listener.local_addr().to_string();

        let srv = std::thread::spawn(move || -> Result<(), TetherError> {
            let qs = listener.accept()?;
            let mut h = SessionStream::from_quic(qs)?;
            assert!(h.is_quic());
            let limiter = LoginRateLimiter::new(5, 60);
            let _auth = host_handshake(
                &mut h,
                &hk,
                HostHandshake {
                    my_id: "host-quic",
                    password: b"quic-secret",
                    peer_label: "quic-peer",
                    fps: 30,
                    grants: Vec::new(),
                    approve: None,
                    keyboard_layout: None,
                },
                &limiter,
            )?;
            assert!(h.is_encrypted());
            // Send video (uni-stream), audio (datagram), and control (bi-stream).
            let h264 = encode_frame_h264(1920, 1080, &vec![0x65u8; 4096])?;
            h.send_envelope(&Envelope::new(MessageKind::FrameH264, [0u8; 32], h264))?;
            let pcm = encode_audio_frame(48_000, 2, &[0x11u8; 256])?;
            h.send_envelope(&Envelope::new(MessageKind::AudioFrame, [0u8; 32], pcm))?;
            h.send_envelope(&Envelope::new(
                MessageKind::ChatMsg,
                [0u8; 32],
                b"hello-over-quic".to_vec(),
            ))?;
            // Wait for controller's control reply.
            let reply = h.recv_envelope()?;
            assert!(reply.kind == MessageKind::ChatMsg);
            assert!(reply.payload == b"ack-quic");
            Ok(())
        });

        let qs = crate::quic::quic_dial(&addr, Some(host_pub), Duration::from_secs(5))?;
        let mut c = SessionStream::from_quic(qs)?;
        assert!(c.is_quic());
        let _ca = controller_handshake(&mut c, "ctrl-quic", &ck, b"quic-secret", Some(host_pub))?;
        assert!(c.is_encrypted());

        let mut got_h264 = false;
        let mut got_audio = false;
        let mut got_chat = false;
        for _ in 0..3 {
            let env = c.recv_envelope()?;
            match env.kind {
                MessageKind::FrameH264 => {
                    let (w, h, nal) = decode_frame_h264(&env.payload)?;
                    assert!(w == 1920 && h == 1080 && nal.len() == 4096);
                    got_h264 = true;
                }
                MessageKind::AudioFrame => {
                    let (rate, ch, body) = decode_audio_frame(&env.payload)?;
                    assert!(rate == 48_000 && ch == 2 && body.len() == 256);
                    got_audio = true;
                }
                MessageKind::ChatMsg => {
                    assert!(env.payload == b"hello-over-quic");
                    got_chat = true;
                }
                other => {
                    return Err(TetherError::Invalid(format!(
                        "unexpected envelope kind: {other:?}"
                    )));
                }
            }
        }
        assert!(got_h264 && got_audio && got_chat);
        c.send_envelope(&Envelope::new(
            MessageKind::ChatMsg,
            [0u8; 32],
            b"ack-quic".to_vec(),
        ))?;

        let srv_res = srv
            .join()
            .map_err(|_| TetherError::Invalid("quic server thread panicked".to_string()))?;
        srv_res?;
        Ok(())
    }

    #[test]
    fn handshake_totp_enforced_and_accepts_valid_code() -> Result<(), TetherError> {
        let secret = crate::totp::generate_totp_secret()?;
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let good_code = crate::totp::totp_code(&secret, now_secs)?;

        // 1. Missing TOTP code is rejected when host requires TOTP.
        let (mut a1, mut b1) = loopback_pair();
        let hk = crate::generate_device_key()?;
        let ck = crate::generate_device_key()?;
        let hk_clone = hk.clone();
        let sec1 = secret.clone();
        let t1 = std::thread::spawn(move || {
            let lim = LoginRateLimiter::new(5, 60);
            host_handshake_with_totp(
                &mut b1,
                &hk_clone,
                HostHandshake {
                    my_id: "host-2fa",
                    password: b"pw",
                    peer_label: "ctrl",
                    fps: 30,
                    grants: vec![],
                    approve: None,
                    keyboard_layout: None,
                },
                &lim,
                Some(&sec1),
            )
        });
        let c1 = controller_handshake_with_totp(&mut a1, "ctrl", &ck, b"pw", None, None);
        assert!(c1.is_err());
        let h1 = t1
            .join()
            .map_err(|_| TetherError::Invalid("t1 panicked".to_string()))?;
        assert!(h1.is_err());

        // 2. Valid 6-digit RFC 6238 TOTP code succeeds end-to-end.
        let (mut a2, mut b2) = loopback_pair();
        let hk_clone2 = hk.clone();
        let sec2 = secret.clone();
        let t2 = std::thread::spawn(move || {
            let lim = LoginRateLimiter::new(5, 60);
            host_handshake_with_totp(
                &mut b2,
                &hk_clone2,
                HostHandshake {
                    my_id: "host-2fa",
                    password: b"pw",
                    peer_label: "ctrl",
                    fps: 30,
                    grants: vec![],
                    approve: None,
                    keyboard_layout: None,
                },
                &lim,
                Some(&sec2),
            )
        });
        let c2 =
            controller_handshake_with_totp(&mut a2, "ctrl", &ck, b"pw", None, Some(&good_code))?;
        assert_eq!(c2.host_id, "host-2fa");
        let h2 = t2
            .join()
            .map_err(|_| TetherError::Invalid("t2 panicked".to_string()))??;
        assert_eq!(h2.peer_id, "ctrl");
        Ok(())
    }

    fn host_with(
        mut stream: SessionStream,
        key: SigningKey,
        logins: std::sync::Arc<LoginRateLimiter>,
        label: &'static str,
    ) -> std::thread::JoinHandle<Result<HostAuth, TetherError>> {
        std::thread::spawn(move || {
            host_handshake(
                &mut stream,
                &key,
                HostHandshake {
                    my_id: "host-1",
                    password: b"right",
                    peer_label: label,
                    fps: 10,
                    grants: Vec::new(),
                    approve: None,
                    keyboard_layout: None,
                },
                &logins,
            )
        })
    }

    /// A controller that knows the password, shows `claimed` as its key and
    /// signs with `signer`. Returns the host's answer to the proof.
    fn claiming_controller(
        c: &mut SessionStream,
        claimed: [u8; 32],
        signer: &SigningKey,
        version: u32,
    ) -> Result<Envelope, TetherError> {
        use spake2::{Ed25519Group, Identity, Password, Spake2};
        let send = |c: &mut SessionStream, kind, body: Vec<u8>| {
            c.send_envelope(&Envelope::new(kind, claimed, body))
        };
        let hello = HelloPayload {
            id: "ctrl".to_string(),
            key_hex: hex::encode(claimed),
            version,
        };
        send(c, MessageKind::PairingHello, json_bytes(&hello)?)?;
        let welcome: WelcomePayload = parse_json(&c.recv_envelope()?.payload)?;
        let (state, msg_a) = Spake2::<Ed25519Group>::start_a(
            &Password::new(b"right"),
            &Identity::new(b"controller"),
            &Identity::new(b"host"),
        );
        let pake = PakePayload {
            msg_hex: hex::encode(&msg_a),
        };
        send(c, MessageKind::PakeA, json_bytes(&pake)?)?;
        let reply: PakePayload = parse_json(&c.recv_envelope()?.payload)?;
        let msg_b = hex::decode(&reply.msg_hex).unwrap_or_default();
        let key = state
            .finish(&msg_b)
            .map_err(|e| TetherError::Invalid(format!("{e:?}")))?;
        let host_pub = parse_public_key(&hex::decode(&welcome.key_hex).unwrap_or_default())?;
        let t = handshake_transcript(
            ("ctrl", &claimed),
            (&welcome.id, &host_pub.to_bytes()),
            &msg_a,
            &msg_b,
            &key,
        );
        let proof = ProofPayload {
            confirm_hex: confirm_of(ROLE_CONTROLLER, &t),
            signature_hex: sign_identity(signer, ROLE_CONTROLLER, &t),
            totp_code: None,
        };
        send(c, MessageKind::OtpProof, json_bytes(&proof)?)?;
        c.recv_envelope()
    }

    fn denied_with<T>(r: Result<T, TetherError>, part: &str) -> bool {
        matches!(r, Err(TetherError::Denied(m)) if m.contains(part))
    }

    #[test]
    fn a_borrowed_public_key_is_refused_even_with_the_password() -> Result<(), TetherError> {
        let logins = std::sync::Arc::new(LoginRateLimiter::default());
        let victim = test_key(1);
        // The owner of the key gets in: the helper below speaks the protocol.
        let (mut c, h) = loopback_pair();
        let t = host_with(h, test_key(2), logins.clone(), "a");
        let reply = claiming_controller(
            &mut c,
            public_key_bytes(&victim),
            &victim,
            HANDSHAKE_VERSION,
        )?;
        assert_eq!(reply.kind, MessageKind::OtpProof);
        assert!(t.join().is_ok_and(|r| r.is_ok()));
        // Somebody else showing the same public key does not.
        let (mut c, h) = loopback_pair();
        let t = host_with(h, test_key(2), logins, "a");
        let thief = test_key(9);
        assert!(
            claiming_controller(&mut c, public_key_bytes(&victim), &thief, HANDSHAKE_VERSION)
                .is_err()
        );
        assert!(t
            .join()
            .is_ok_and(|r| denied_with(r, "could not prove its identity")));
        Ok(())
    }

    #[test]
    fn a_controller_without_identity_proof_is_told_to_update() {
        let (mut c, h) = loopback_pair();
        let t = host_with(h, test_key(2), Default::default(), "a");
        let k = test_key(1);
        assert!(claiming_controller(&mut c, public_key_bytes(&k), &k, 0).is_err());
        assert!(t.join().is_ok_and(|r| denied_with(r, "older than 0.20")));
    }

    /// A false host that knows the password and shows the real host's key.
    fn false_host(mut h: SessionStream, shown: [u8; 32], reflect: bool) {
        use spake2::{Ed25519Group, Identity, Password, Spake2};
        std::thread::spawn(move || -> Result<(), TetherError> {
            let hello: HelloPayload = parse_json(&h.recv_envelope()?.payload)?;
            let welcome = WelcomePayload {
                id: "host-1".to_string(),
                key_hex: hex::encode(shown),
                words: fingerprint_words(&shown),
                version: HANDSHAKE_VERSION,
            };
            h.send_envelope(&Envelope::new(
                MessageKind::PairingWelcome,
                shown,
                json_bytes(&welcome)?,
            ))?;
            let a: PakePayload = parse_json(&h.recv_envelope()?.payload)?;
            let msg_a = hex::decode(&a.msg_hex).unwrap_or_default();
            let (state, msg_b) = Spake2::<Ed25519Group>::start_b(
                &Password::new(b"right"),
                &Identity::new(b"controller"),
                &Identity::new(b"host"),
            );
            let pake = PakePayload {
                msg_hex: hex::encode(&msg_b),
            };
            h.send_envelope(&Envelope::new(
                MessageKind::PakeB,
                shown,
                json_bytes(&pake)?,
            ))?;
            let theirs = h.recv_envelope()?;
            let key = state
                .finish(&msg_a)
                .map_err(|e| TetherError::Invalid(format!("{e:?}")))?;
            let ctrl = parse_public_key(&hex::decode(&hello.key_hex).unwrap_or_default())?;
            let t = handshake_transcript(
                (&hello.id, &ctrl.to_bytes()),
                ("host-1", &shown),
                &msg_a,
                &msg_b,
                &key,
            );
            let body = if reflect {
                theirs.payload.clone()
            } else {
                json_bytes(&ProofPayload {
                    confirm_hex: confirm_of(ROLE_HOST, &t),
                    signature_hex: sign_identity(&test_key(9), ROLE_HOST, &t),
                    totp_code: None,
                })?
            };
            h.send_envelope(&Envelope::new(MessageKind::OtpProof, shown, body))
        });
    }

    #[test]
    fn a_false_host_showing_the_pinned_key_is_refused() {
        let real = public_key_bytes(&test_key(2));
        for (reflect, why) in [(false, "could not prove its identity"), (true, "mismatch")] {
            let (mut c, h) = loopback_pair();
            false_host(h, real, reflect);
            let r = controller_handshake(&mut c, "ctrl", &test_key(1), b"right", Some(real));
            assert!(denied_with(r, why), "reflect {reflect}");
        }
    }

    #[test]
    fn wrong_passwords_lock_the_address_over_new_connections() {
        let logins = std::sync::Arc::new(LoginRateLimiter::default());
        let ports = [
            "9.9.9.9:1",
            "9.9.9.9:2",
            "quic:9.9.9.9:3",
            "9.9.9.9:4",
            "9.9.9.9:5",
        ];
        for label in ports {
            let (mut c, h) = loopback_pair();
            let t = host_with(h, test_key(2), logins.clone(), label);
            let r = controller_handshake(&mut c, "ctrl", &test_key(1), b"wrong", None);
            assert!(denied_with(r, "wrong password"));
            assert!(t.join().is_ok_and(|r| r.is_err()));
        }
        // Now even the right password is not looked at, and the caller is told.
        let (mut c, h) = loopback_pair();
        let t = host_with(h, test_key(2), logins.clone(), "9.9.9.9:6");
        let r = controller_handshake(&mut c, "ctrl", &test_key(1), b"right", None);
        assert!(denied_with(r, "too many wrong passwords"));
        assert!(t.join().is_ok_and(|r| denied_with(r, "login locked")));
        // Another address still gets in.
        let (mut c, h) = loopback_pair();
        let t = host_with(h, test_key(2), logins, "8.8.8.8:1");
        assert!(controller_handshake(&mut c, "ctrl", &test_key(1), b"right", None).is_ok());
        assert!(t.join().is_ok_and(|r| r.is_ok()));
    }
}
