//! QUIC media & control transport (`quinn` + `rustls` over UDP).
//!
//! Uses a single QUIC connection per remote-desktop session with three lanes:
//! - One reliable bidirectional stream for the SPAKE2 handshake, input events,
//!   clipboard, monitor selection, files, exec, chat, tunnels, and health checks.
//! - Independent unidirectional streams for `FrameH264` video frames (and
//!   oversized audio frames) so a dropped video packet never head-of-line blocks
//!   keyboard/mouse input or audio.
//! - Unreliable QUIC datagrams (RFC 9221) for low-latency `AudioFrame` packets
//!   that fit within the path MTU, avoiding retransmit jitter on lossy Wi-Fi/4G.
//!
//! TLS 1.3 binds directly to the host's Ed25519 device key via a pure-Rust
//! self-signed X.509 v3 DER certificate (no external `rcgen` dependency).

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use ed25519_dalek::{Signer, SigningKey};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, Error as TlsError, SignatureScheme};
use tethercraft_core::TetherError;
use tokio::sync::{mpsc, Mutex as AsyncMutex};

use crate::public_key_bytes;

/// ALPN protocol identifier for TetherCraft QUIC sessions.
pub const ALPN_TETHERCRAFT: &[u8] = b"tethercraft/1";
const MAX_QUIC_MESSAGE_BYTES: usize = 32 * 1024 * 1024;
const DEMUX_CHANNEL_CAPACITY: usize = 128;

/// Shared lightweight Tokio runtime so the rest of `tethercraft` stays synchronous.
static QUIC_RT: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();

fn runtime() -> Result<&'static tokio::runtime::Runtime, TetherError> {
    let res = QUIC_RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("tethercraft-quic")
            .enable_all()
            .build()
            .map_err(|e| format!("quic tokio runtime: {e}"))
    });
    match res {
        Ok(rt) => Ok(rt),
        Err(e) => Err(TetherError::Invalid(e.clone())),
    }
}

/// Demultiplexed incoming packet from either the reliable control stream or the
/// media lanes (datagrams + unidirectional streams).
#[derive(Debug)]
pub enum IncomingPacket {
    Control(Vec<u8>),
    Media(Vec<u8>),
}

/// Live QUIC session handle, cloneable for full-duplex reader/writer threads.
pub struct QuicStream {
    conn: quinn::Connection,
    send_bi: Arc<AsyncMutex<quinn::SendStream>>,
    rx: Arc<AsyncMutex<mpsc::Receiver<IncomingPacket>>>,
    read_timeout: Arc<Mutex<Duration>>,
    /// Keeps the client endpoint alive for the lifetime of the stream.
    _endpoint: Option<Arc<quinn::Endpoint>>,
}

impl QuicStream {
    fn from_parts(
        conn: quinn::Connection,
        send_bi: quinn::SendStream,
        mut recv_bi: quinn::RecvStream,
        endpoint: Option<Arc<quinn::Endpoint>>,
        default_timeout: Duration,
    ) -> Result<Self, TetherError> {
        let rt = runtime()?;
        let (tx, rx) = mpsc::channel(DEMUX_CHANNEL_CAPACITY);

        // Task 1: reliable bidirectional control stream reader.
        let tx_ctl = tx.clone();
        rt.spawn(async move {
            loop {
                let mut prefix = [0u8; 4];
                if recv_bi.read_exact(&mut prefix).await.is_err() {
                    break;
                }
                let len = u32::from_be_bytes(prefix) as usize;
                if len == 0 || len > MAX_QUIC_MESSAGE_BYTES {
                    break;
                }
                let mut buf = vec![0u8; len];
                if recv_bi.read_exact(&mut buf).await.is_err() {
                    break;
                }
                if tx_ctl.send(IncomingPacket::Control(buf)).await.is_err() {
                    break;
                }
            }
        });

        // Task 2: unidirectional media streams (H.264 frames & large audio).
        let conn_uni = conn.clone();
        let tx_uni = tx.clone();
        rt.spawn(async move {
            while let Ok(mut uni) = conn_uni.accept_uni().await {
                let tx_item = tx_uni.clone();
                tokio::spawn(async move {
                    if let Ok(bytes) = uni.read_to_end(MAX_QUIC_MESSAGE_BYTES).await {
                        if !bytes.is_empty() {
                            let _ = tx_item.send(IncomingPacket::Media(bytes)).await;
                        }
                    }
                });
            }
        });

        // Task 3: unreliable QUIC datagrams (low-latency audio frames).
        let conn_dg = conn.clone();
        let tx_dg = tx;
        rt.spawn(async move {
            while let Ok(dg) = conn_dg.read_datagram().await {
                if !dg.is_empty() {
                    // Drop oldest/backpressured datagrams gracefully rather than blocking.
                    let _ = tx_dg.try_send(IncomingPacket::Media(dg.to_vec()));
                }
            }
        });

        Ok(Self {
            conn,
            send_bi: Arc::new(AsyncMutex::new(send_bi)),
            rx: Arc::new(AsyncMutex::new(rx)),
            read_timeout: Arc::new(Mutex::new(default_timeout)),
            _endpoint: endpoint,
        })
    }

    pub fn clone_handle(&self) -> Self {
        Self {
            conn: self.conn.clone(),
            send_bi: Arc::clone(&self.send_bi),
            rx: Arc::clone(&self.rx),
            read_timeout: Arc::clone(&self.read_timeout),
            _endpoint: self._endpoint.clone(),
        }
    }

    pub fn set_read_timeout(&self, timeout: Duration) -> Result<(), TetherError> {
        let mut g = self
            .read_timeout
            .lock()
            .map_err(|_| TetherError::Invalid("quic timeout lock poisoned".to_string()))?;
        *g = timeout;
        Ok(())
    }

    fn current_read_timeout(&self) -> Duration {
        self.read_timeout
            .lock()
            .map(|g| *g)
            .unwrap_or(Duration::from_secs(30))
    }

    /// Maximum single-datagram payload size negotiated with the peer, if any.
    pub fn max_datagram_size(&self) -> Option<usize> {
        self.conn.max_datagram_size()
    }

    /// Remote UDP socket address of the peer.
    pub fn remote_addr(&self) -> SocketAddr {
        self.conn.remote_address()
    }

    /// Smoothed round-trip time measured by QUIC.
    pub fn rtt(&self) -> Duration {
        self.conn.rtt()
    }

    /// Send a length-prefixed packet on the reliable bidirectional control stream.
    pub fn send_control(&self, wire: &[u8]) -> Result<(), TetherError> {
        if wire.len() > MAX_QUIC_MESSAGE_BYTES {
            return Err(TetherError::Invalid("message too large".to_string()));
        }
        let rt = runtime()?;
        let send_bi = Arc::clone(&self.send_bi);
        let len_prefix = (wire.len() as u32).to_be_bytes();
        let data = wire.to_vec();
        rt.block_on(async move {
            let mut guard = send_bi.lock().await;
            guard
                .write_all(&len_prefix)
                .await
                .map_err(|e| TetherError::Invalid(format!("quic send len: {e}")))?;
            guard
                .write_all(&data)
                .await
                .map_err(|e| TetherError::Invalid(format!("quic send body: {e}")))?;
            Ok(())
        })
    }

    /// Send a media packet (video or audio). Uses an unreliable QUIC datagram
    /// when `prefer_datagram` is true and the payload fits within the peer's
    /// negotiated datagram MTU; otherwise opens an independent unidirectional
    /// QUIC stream so packet loss never head-of-line blocks control traffic.
    pub fn send_media(&self, wire: &[u8], prefer_datagram: bool) -> Result<(), TetherError> {
        if wire.len() > MAX_QUIC_MESSAGE_BYTES {
            return Err(TetherError::Invalid("media message too large".to_string()));
        }
        if prefer_datagram
            && self
                .conn
                .max_datagram_size()
                .is_some_and(|max| wire.len() <= max)
            && self
                .conn
                .send_datagram(Bytes::copy_from_slice(wire))
                .is_ok()
        {
            return Ok(());
        }
        let rt = runtime()?;
        let conn = self.conn.clone();
        let data = wire.to_vec();
        rt.block_on(async move {
            let mut uni = conn
                .open_uni()
                .await
                .map_err(|e| TetherError::Invalid(format!("quic open_uni: {e}")))?;
            uni.write_all(&data)
                .await
                .map_err(|e| TetherError::Invalid(format!("quic uni write: {e}")))?;
            uni.finish()
                .map_err(|e| TetherError::Invalid(format!("quic uni finish: {e}")))?;
            Ok(())
        })
    }

    /// Receive the next packet from any lane, waiting up to the current read timeout.
    pub fn recv_packet(&self) -> Result<IncomingPacket, TetherError> {
        let timeout = self.current_read_timeout();
        match self.recv_packet_wait(timeout)? {
            Some(pkt) => Ok(pkt),
            None => Err(TetherError::Invalid("quic recv timed out".to_string())),
        }
    }

    /// Receive the next packet from any lane with a bounded wait.
    /// Returns `Ok(None)` on timeout and `Err(...)` when the connection closes.
    pub fn recv_packet_wait(&self, wait: Duration) -> Result<Option<IncomingPacket>, TetherError> {
        let rt = runtime()?;
        let rx = Arc::clone(&self.rx);
        rt.block_on(async move {
            let mut guard = rx.lock().await;
            match tokio::time::timeout(wait, guard.recv()).await {
                Ok(Some(pkt)) => Ok(Some(pkt)),
                Ok(None) => Err(TetherError::Invalid("quic connection closed".to_string())),
                Err(_) => Ok(None),
            }
        })
    }
}

/// Host-side QUIC UDP listener bound to the host's Ed25519 device key.
pub struct QuicListener {
    endpoint: Arc<quinn::Endpoint>,
    local_addr: SocketAddr,
}

impl QuicListener {
    pub fn bind(addr: &str, host_key: &SigningKey) -> Result<Self, TetherError> {
        let rt = runtime()?;
        let sock_addr = resolve_first(addr)?;
        let server_cfg = build_server_config(host_key)?;
        let endpoint = rt.block_on(async move {
            quinn::Endpoint::server(server_cfg, sock_addr)
                .map_err(|e| TetherError::Invalid(format!("quic bind {sock_addr}: {e}")))
        })?;
        let local_addr = endpoint
            .local_addr()
            .map_err(|e| TetherError::Invalid(format!("quic local_addr: {e}")))?;
        Ok(Self {
            endpoint: Arc::new(endpoint),
            local_addr,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Accept the next incoming QUIC session (blocking).
    pub fn accept(&self) -> Result<QuicStream, TetherError> {
        loop {
            if let Some(stream) = self.accept_timeout(Duration::from_secs(3600))? {
                return Ok(stream);
            }
        }
    }

    /// Accept an incoming QUIC session with a bounded wait. Returns `Ok(None)`
    /// if no peer connected within `wait`.
    pub fn accept_timeout(&self, wait: Duration) -> Result<Option<QuicStream>, TetherError> {
        let rt = runtime()?;
        let ep = Arc::clone(&self.endpoint);
        let accepted = rt.block_on(async move {
            let incoming = match tokio::time::timeout(wait, ep.accept()).await {
                Ok(Some(inc)) => inc,
                Ok(None) => {
                    return Err(TetherError::Invalid("quic endpoint closed".to_string()));
                }
                Err(_) => return Ok(None),
            };
            let conn = incoming
                .await
                .map_err(|e| TetherError::Invalid(format!("quic handshake: {e}")))?;
            let (send_bi, recv_bi) = conn
                .accept_bi()
                .await
                .map_err(|e| TetherError::Invalid(format!("quic accept control stream: {e}")))?;
            Ok(Some((conn, send_bi, recv_bi)))
        })?;
        match accepted {
            Some((conn, send_bi, recv_bi)) => Ok(Some(QuicStream::from_parts(
                conn,
                send_bi,
                recv_bi,
                None,
                Duration::from_secs(30),
            )?)),
            None => Ok(None),
        }
    }
}

/// Controller-side QUIC dialer. If `expected_host_key` is `Some`, the TLS 1.3
/// handshake itself rejects any server whose certificate does not carry that
/// exact 32-byte Ed25519 public key.
pub fn quic_dial(
    addr: &str,
    expected_host_key: Option<[u8; 32]>,
    timeout: Duration,
) -> Result<QuicStream, TetherError> {
    let rt = runtime()?;
    let target = resolve_first(addr)?;
    let client_cfg = build_client_config(expected_host_key)?;
    let bind_addr: SocketAddr = if target.is_ipv6() {
        SocketAddr::from(([0u16; 8], 0))
    } else {
        SocketAddr::from(([0u8; 4], 0))
    };

    let (ep, conn, send_bi, recv_bi) = rt.block_on(async move {
        let mut endpoint = quinn::Endpoint::client(bind_addr)
            .map_err(|e| TetherError::Invalid(format!("quic client bind: {e}")))?;
        endpoint.set_default_client_config(client_cfg);
        let connecting = endpoint
            .connect(target, "tethercraft.local")
            .map_err(|e| TetherError::Invalid(format!("quic connect init: {e}")))?;
        let conn = tokio::time::timeout(timeout, connecting)
            .await
            .map_err(|_| TetherError::Invalid(format!("quic connect {target} timed out")))?
            .map_err(|e| TetherError::Denied(format!("quic connect {target}: {e}")))?;
        let (send_bi, recv_bi) = tokio::time::timeout(timeout, conn.open_bi())
            .await
            .map_err(|_| TetherError::Invalid("quic open control stream timed out".to_string()))?
            .map_err(|e| TetherError::Invalid(format!("quic open control stream: {e}")))?;
        Ok::<_, TetherError>((Arc::new(endpoint), conn, send_bi, recv_bi))
    })?;

    QuicStream::from_parts(conn, send_bi, recv_bi, Some(ep), Duration::from_secs(30))
}

fn resolve_first(addr: &str) -> Result<SocketAddr, TetherError> {
    addr.to_socket_addrs()
        .map_err(|e| TetherError::Invalid(format!("resolve {addr}: {e}")))?
        .next()
        .ok_or_else(|| TetherError::Invalid(format!("no address for {addr}")))
}

fn build_transport_config() -> Arc<quinn::TransportConfig> {
    let mut cfg = quinn::TransportConfig::default();
    if let Ok(idle) = quinn::IdleTimeout::try_from(Duration::from_secs(30)) {
        cfg.max_idle_timeout(Some(idle));
    }
    cfg.keep_alive_interval(Some(Duration::from_secs(5)));
    cfg.datagram_receive_buffer_size(Some(256 * 1024));
    cfg.datagram_send_buffer_size(256 * 1024);
    Arc::new(cfg)
}

fn ring_provider() -> Arc<rustls::crypto::CryptoProvider> {
    // Use `ring` so Windows builds need neither CMake nor NASM (naked-PC friendly).
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    Arc::new(provider)
}

fn build_server_config(host_key: &SigningKey) -> Result<quinn::ServerConfig, TetherError> {
    let cert_der = CertificateDer::from(build_self_signed_ed25519_cert(host_key));
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(build_pkcs8_ed25519_key(host_key)));
    let provider = ring_provider();
    let mut tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| TetherError::Invalid(format!("tls13 server builder: {e}")))?
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)
        .map_err(|e| TetherError::Invalid(format!("tls server cert: {e}")))?;
    tls.alpn_protocols = vec![ALPN_TETHERCRAFT.to_vec()];
    let quic_tls = QuicServerConfig::try_from(Arc::new(tls))
        .map_err(|e| TetherError::Invalid(format!("quic server tls: {e}")))?;
    let mut server_cfg = quinn::ServerConfig::with_crypto(Arc::new(quic_tls));
    server_cfg.transport_config(build_transport_config());
    Ok(server_cfg)
}

fn build_client_config(
    expected_host_key: Option<[u8; 32]>,
) -> Result<quinn::ClientConfig, TetherError> {
    let provider = ring_provider();
    let verifier = Arc::new(TetherCertVerifier {
        expected_host_key,
        algs: provider.signature_verification_algorithms,
    });
    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| TetherError::Invalid(format!("tls13 client builder: {e}")))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN_TETHERCRAFT.to_vec()];
    let quic_tls = QuicClientConfig::try_from(Arc::new(tls))
        .map_err(|e| TetherError::Invalid(format!("quic client tls: {e}")))?;
    let mut client_cfg = quinn::ClientConfig::new(Arc::new(quic_tls));
    client_cfg.transport_config(build_transport_config());
    Ok(client_cfg)
}

#[derive(Debug)]
struct TetherCertVerifier {
    expected_host_key: Option<[u8; 32]>,
    algs: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for TetherCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let Some(pubkey) = extract_ed25519_pubkey(end_entity.as_ref()) else {
            return Err(TlsError::InvalidCertificate(CertificateError::BadEncoding));
        };
        if let Some(expected) = self.expected_host_key {
            if pubkey != expected {
                return Err(TlsError::InvalidCertificate(CertificateError::BadSignature));
            }
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls12_signature(message, cert, dss, &self.algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

// ---------------------------------------------------------------------------
// Minimal pure-Rust ASN.1 DER encoder for Ed25519 PKCS#8 + self-signed X.509
// ---------------------------------------------------------------------------

/// Fixed DER header of an Ed25519 SubjectPublicKeyInfo (44 bytes total = 12 + 32).
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, // SEQUENCE (42 bytes)
    0x30, 0x05, // SEQUENCE (5 bytes) AlgorithmIdentifier
    0x06, 0x03, 0x2b, 0x65, 0x70, // OID 1.3.101.112 (id-Ed25519)
    0x03, 0x21, 0x00, // BIT STRING (33 bytes, 0 unused bits)
];

const ED25519_ALG_ID: [u8; 7] = [0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70];

fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + body.len());
    out.push(tag);
    let len = body.len();
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xff {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xff) as u8);
    }
    out.extend_from_slice(body);
    out
}

fn der_seq(items: &[&[u8]]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x30, &body)
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(1 + bytes.len());
    body.push(0x00);
    body.extend_from_slice(bytes);
    der_tlv(0x03, &body)
}

/// Build a DER-encoded PKCS#8 v1 private key for an Ed25519 `SigningKey`.
pub fn build_pkcs8_ed25519_key(signing_key: &SigningKey) -> Vec<u8> {
    let version = [0x02u8, 0x01, 0x00];
    let inner_seed = der_tlv(0x04, &signing_key.to_bytes());
    let priv_octet = der_tlv(0x04, &inner_seed);
    der_seq(&[&version, &ED25519_ALG_ID, &priv_octet])
}

/// Build a DER-encoded self-signed X.509 v3 certificate for an Ed25519 `SigningKey`.
pub fn build_self_signed_ed25519_cert(signing_key: &SigningKey) -> Vec<u8> {
    let pubkey = public_key_bytes(signing_key);

    // [0] EXPLICIT INTEGER 2 (X.509 v3)
    let version = [0xa0u8, 0x03, 0x02, 0x01, 0x02];

    // Positive 8-byte serial number derived from the public key.
    let mut serial_bytes = [0u8; 8];
    serial_bytes.copy_from_slice(&pubkey[..8]);
    serial_bytes[0] = (serial_bytes[0] & 0x7f) | 0x01;
    let serial = der_tlv(0x02, &serial_bytes);

    // CN=tethercraft
    let oid_cn = [0x06u8, 0x03, 0x55, 0x04, 0x03];
    let cn_val = der_tlv(0x0c, b"tethercraft");
    let atv = der_seq(&[&oid_cn, &cn_val]);
    let rdn = der_tlv(0x31, &atv);
    let name = der_seq(&[&rdn]);

    // Validity: 2024-01-01 .. 2099-12-31
    let not_before = der_tlv(0x17, b"240101000000Z");
    let not_after = der_tlv(0x18, b"20991231235959Z");
    let validity = der_seq(&[&not_before, &not_after]);

    // SubjectPublicKeyInfo
    let pub_bits = der_bit_string(&pubkey);
    let spki = der_seq(&[&ED25519_ALG_ID, &pub_bits]);

    let tbs = der_seq(&[
        &version,
        &serial,
        &ED25519_ALG_ID,
        &name,
        &validity,
        &name,
        &spki,
    ]);
    let sig = signing_key.sign(&tbs).to_bytes();
    let sig_bits = der_bit_string(&sig);

    der_seq(&[&tbs, &ED25519_ALG_ID, &sig_bits])
}

/// Extract the 32-byte Ed25519 public key from a DER-encoded X.509 certificate.
pub fn extract_ed25519_pubkey(cert_der: &[u8]) -> Option<[u8; 32]> {
    let prefix_len = ED25519_SPKI_PREFIX.len();
    for (idx, window) in cert_der.windows(prefix_len).enumerate() {
        if window == ED25519_SPKI_PREFIX {
            let start = idx + prefix_len;
            let end = start + 32;
            if end <= cert_der.len() {
                let mut out = [0u8; 32];
                out.copy_from_slice(&cert_der[start..end]);
                return Some(out);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate_device_key;

    #[test]
    fn ed25519_cert_roundtrip_extracts_exact_pubkey() {
        let key = generate_device_key().unwrap_or_else(|_| SigningKey::from_bytes(&[7u8; 32]));
        let der = build_self_signed_ed25519_cert(&key);
        let extracted = extract_ed25519_pubkey(&der);
        assert_eq!(extracted, Some(public_key_bytes(&key)));
        assert_eq!(build_pkcs8_ed25519_key(&key).len(), 48);
    }

    #[test]
    fn quic_loopback_control_uni_and_datagram_roundtrip() -> Result<(), TetherError> {
        let host_key = SigningKey::from_bytes(&[11u8; 32]);
        let host_pub = public_key_bytes(&host_key);

        let listener = QuicListener::bind("127.0.0.1:0", &host_key)?;
        let addr = listener.local_addr().to_string();

        let srv = std::thread::spawn(move || -> Result<(), TetherError> {
            let s = listener.accept()?;
            match s.recv_packet()? {
                IncomingPacket::Control(b) if b == b"hello-control" => {}
                _ => {
                    return Err(TetherError::Invalid("expected control packet".to_string()));
                }
            }
            s.send_control(b"ack-control")?;
            s.send_media(b"audio-dgram", true)?;
            s.send_media(&vec![0x5a; 8192], false)?;
            Ok(())
        });

        let client = quic_dial(&addr, Some(host_pub), Duration::from_secs(5))?;
        client.send_control(b"hello-control")?;

        let mut got_ctl = false;
        let mut got_small_media = false;
        let mut got_large_media = false;
        for _ in 0..3 {
            match client.recv_packet()? {
                IncomingPacket::Control(b) if b == b"ack-control" => got_ctl = true,
                IncomingPacket::Media(b) if b == b"audio-dgram" => got_small_media = true,
                IncomingPacket::Media(b) if b.len() == 8192 => got_large_media = true,
                other => {
                    return Err(TetherError::Invalid(format!(
                        "unexpected packet: {other:?}"
                    )));
                }
            }
        }
        assert!(got_ctl && got_small_media && got_large_media);
        let srv_res = srv
            .join()
            .map_err(|_| TetherError::Invalid("server thread panicked".to_string()))?;
        srv_res?;
        Ok(())
    }

    #[test]
    fn quic_rejects_mismatched_pinned_host_key() -> Result<(), TetherError> {
        let host_key = SigningKey::from_bytes(&[22u8; 32]);
        let listener = QuicListener::bind("127.0.0.1:0", &host_key)?;
        let addr = listener.local_addr().to_string();
        let _srv = std::thread::spawn(move || {
            let _ = listener.accept_timeout(Duration::from_secs(2));
        });

        let wrong_key = [0xffu8; 32];
        let res = quic_dial(&addr, Some(wrong_key), Duration::from_secs(3));
        assert!(res.is_err());
        Ok(())
    }
}
