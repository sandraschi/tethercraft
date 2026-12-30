//! Browser controller v1 (Rust-only, WASM).
//!
//! The browser cannot open raw TCP or QUIC, so it speaks the TCP wire format
//! through the `21127` WebSocket gateway: 4-byte big-endian length prefix,
//! then ChaCha20-Poly1305 sealed `Envelope` bytes. This crate holds the
//! controller handshake as a state machine (no sockets, WASM-safe) plus the
//! frame reader/writer that keep the same nonce ordering as `SessionStream`.
//!
//! Security is identical to the native controller: Ed25519 device key,
//! SPAKE2 PAKE with key confirmation, pinned host key enforced before PAKE,
//! directional ChaCha20-Poly1305 keys derived from the PAKE secret and both
//! device keys, enabled before `SessionStart`.

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use ed25519_dalek::SigningKey;
use sha2::{Digest, Sha256};
use tethercraft_core::TetherError;
use tethercraft_proto::{Envelope, MessageKind};

/// Maximum accepted frame length (8 MiB payload cap plus AEAD tag slack).
const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024 + 1024;

/// Build the gateway URL: `ws(s)://server/ws`. Accepts `host:port`,
/// `ws://host:port`, or `wss://host:port`; defaults to `ws://`.
pub fn gateway_url(server: &str) -> Result<String, TetherError> {
    let s = server.trim();
    if s.is_empty() {
        return Err(TetherError::Invalid("server required".to_string()));
    }
    if s.len() > 128 {
        return Err(TetherError::Invalid("server too long".to_string()));
    }
    if s.starts_with("ws://") || s.starts_with("wss://") {
        return Ok(format!("{s}/ws"));
    }
    Ok(format!("ws://{s}/ws"))
}

/// Bridge request the browser sends as the first WebSocket text message.
pub fn bridge_request_json(id: &str, to: &str) -> Result<String, TetherError> {
    if id.trim().is_empty() || to.trim().is_empty() {
        return Err(TetherError::Invalid("bridge needs id and to".to_string()));
    }
    serde_json::to_string(&serde_json::json!({"op": "bridge", "id": id, "to": to}))
        .map_err(|e| TetherError::Invalid(format!("bridge encode: {e}")))
}

/// True when a gateway text reply is `{"ok":true}`.
pub fn is_ok_reply(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text)
        .map(|v| v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false))
        .unwrap_or(false)
}

fn fp_words(pubkey: &[u8; 32]) -> Vec<String> {
    // Mirrors tethercraft-net::fingerprint_words without pulling the net crate
    // (which is not WASM-safe).
    let mut h = Sha256::new();
    h.update(pubkey);
    let digest = h.finalize();
    let words: &[&str] = tethercraft_net_words::WORDS;
    digest
        .iter()
        .take(8)
        .map(|b| words[*b as usize % words.len()].to_string())
        .collect()
}

/// Shared word list, copied here because `tethercraft-net` is not WASM-safe.
mod tethercraft_net_words {
    pub const WORDS: &[&str] = &[
        "alder", "amber", "anchor", "antler", "apricot", "archer", "arctic", "ash", "aspen",
        "atlas", "autumn", "badger", "birch", "bison", "blade", "bluff", "otter", "owl", "oxide",
        "paddle", "panda", "paper", "parrot", "pebble", "cedar", "cherry", "cinder", "clover",
        "comet", "copper", "coral", "cougar", "crane", "creek", "crow", "crystal", "cypress",
        "dahlia", "dawn", "delta", "denim", "dune", "eagle", "ember", "engine", "falcon", "fern",
        "field", "finch", "fjord", "flint", "forest", "forge", "fox", "frost", "garnet", "glacier",
        "grove", "gull", "harbor", "hawk", "hazel", "heron", "hickory", "hollow", "honey",
        "horizon", "ibis", "igloo", "indigo", "inlet", "iris", "island", "ivory", "jaguar",
        "jasper", "juniper", "kelp", "kestrel", "lake", "larch", "laurel", "lichen", "lilac",
        "linen", "lotus", "lumen", "lynx", "magnet", "maple", "marble", "marsh", "meadow",
        "mercury", "mesa", "meteor", "mica", "moss", "mountain", "mouse", "nimbus", "north",
        "nova", "oak", "onyx", "opal", "orchid", "oriole", "osprey", "peach", "pearl", "pepper",
        "pine", "pioneer", "plaza", "poplar", "prairie", "quartz", "quill", "radar", "raven",
        "reef", "ridge", "river", "robin", "rocket", "rose", "sable", "salmon", "sand", "sapphire",
        "sedge", "sequoia", "shadow", "signal", "silver", "slate", "sparrow", "spirit", "spruce",
        "storm", "summit", "sunset", "swift", "sycamore", "tamarack", "tango", "teal", "thrush",
        "thunder", "topaz", "trail", "trout", "tundra", "turtle", "umber", "vault", "velvet",
        "violet", "viper", "Vista", "walnut", "willow", "wolf", "wren", "yarrow", "juniper2",
        "zebra", "zephyr", "acorn", "basalt", "beacon", "brook", "butte", "canyon", "cliff",
        "cobalt", "condor", "coyote", "dove", "elm", "garlic", "gin", "herb", "ice", "jasmine",
        "kiwi", "lemon", "mango", "nectar", "olive", "onion", "palm", "plum", "quince", "sage",
        "thyme", "tomato", "tulip", "vega", "wheat", "yam", "yonder", "zinc", "alpaca", "bamboo",
        "cactus", "dingo", "echidna", "fennel", "gecko", "hyena", "iguana", "jackal", "koala",
        "lemur", "manatee", "narwhal", "ocelot", "pangolin", "quokka", "raccoon", "saola", "tapir",
        "uakari", "vicuna", "wombat", "xerus", "yak", "zebu", "aloe", "brine", "chalk", "drift",
        "estuary", "flora", "granit", "heath", "invar", "jetty", "knoll", "lagoon", "mural",
        "notch", "oasis", "pinnac", "quarry", "runnel", "shoal", "terrace", "upland", "vale",
        "wharf", "basin", "cirque", "dell", "esker", "firth", "glen", "hamlet", "inlet2", "kettle",
        "loch", "moor", "nunatak", "outwash", "polder", "reef2", "skerry", "tarn", "vale2", "wold",
    ];
}

/// Public 8-word fingerprint for a device key (same words the native UI shows).
pub fn fingerprint_words(pubkey: &[u8; 32]) -> Vec<String> {
    fp_words(pubkey)
}

// Mirrors tethercraft-net::session (not WASM-safe); the interop tests below keep
// the two in step.

/// Login exchange version. 2 (TetherCraft 0.20) adds the device-key proof;
/// a peer without it is refused, because its identity would be a mere claim.
const HANDSHAKE_VERSION: u32 = 2;
const ROLE_CONTROLLER: &str = "controller";
const ROLE_HOST: &str = "host";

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

fn derive_keys(pake_key: &[u8], ctrl_pub: &[u8; 32], host_pub: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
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

fn json_bytes<T: serde::Serialize>(v: &T) -> Result<Vec<u8>, TetherError> {
    serde_json::to_vec(v).map_err(|e| TetherError::Invalid(format!("encode: {e}")))
}

fn parse_json<'a, T: serde::Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, TetherError> {
    serde_json::from_slice(bytes).map_err(|e| TetherError::Invalid(format!("decode: {e}")))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Hello {
    id: String,
    key_hex: String,
    #[serde(default)]
    version: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Welcome {
    id: String,
    key_hex: String,
    words: Vec<String>,
    #[serde(default)]
    version: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PakeMsg {
    msg_hex: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Proof {
    confirm_hex: String,
    #[serde(default)]
    signature_hex: String,
    #[serde(default)]
    totp_code: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Start {
    grants: Vec<tethercraft_core::Permission>,
    fps: u8,
}

/// What the controller learned from a successful handshake.
pub struct WebAuth {
    pub host_id: String,
    pub host_words: Vec<String>,
    pub host_key: [u8; 32],
    pub grants: Vec<tethercraft_core::Permission>,
    pub fps: u8,
    pub first_contact: bool,
}

enum Stage {
    SendHello,
    AwaitWelcome,
    AwaitPake,
    AwaitProof,
    AwaitStart,
    Done,
    Failed,
}

/// Controller handshake state machine. Each step consumes the host reply and
/// yields the next frame bytes; framing (length prefix + seal) is applied by
/// [`FrameWriter`] and [`FrameReader`] once the handshake reaches `Done`.
pub struct WebHandshake {
    signing: SigningKey,
    my_id: String,
    my_pub: [u8; 32],
    password: Vec<u8>,
    expected_host_key: Option<[u8; 32]>,
    stage: Stage,
    pake: Option<spake2::Spake2<spake2::Ed25519Group>>,
    pake_msg: Vec<u8>,
    pake_key: Vec<u8>,
    transcript: [u8; 32],
    host_key: Option<[u8; 32]>,
    host_id: String,
    host_words: Vec<String>,
    grants: Vec<tethercraft_core::Permission>,
    fps: u8,
}

impl WebHandshake {
    pub fn new(
        my_id: &str,
        signing: SigningKey,
        password: &[u8],
        expected_host_key: Option<[u8; 32]>,
    ) -> Result<Self, TetherError> {
        if my_id.trim().is_empty() {
            return Err(TetherError::Invalid("device id required".to_string()));
        }
        if password.is_empty() || password.len() > 256 {
            return Err(TetherError::Invalid(
                "password must be 1..=256 bytes".to_string(),
            ));
        }
        let my_pub = signing.verifying_key().to_bytes();
        Ok(Self {
            signing,
            my_id: my_id.to_string(),
            my_pub,
            password: password.to_vec(),
            expected_host_key,
            stage: Stage::SendHello,
            pake: None,
            pake_msg: Vec::new(),
            pake_key: Vec::new(),
            transcript: [0u8; 32],
            host_key: None,
            host_id: String::new(),
            host_words: Vec::new(),
            grants: Vec::new(),
            fps: 0,
        })
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.my_pub
    }

    /// First envelope: pairing hello with this device's public key.
    pub fn hello(&mut self) -> Result<Vec<u8>, TetherError> {
        if !matches!(self.stage, Stage::SendHello) {
            return Err(TetherError::Invalid("handshake out of order".to_string()));
        }
        let hello = Hello {
            id: self.my_id.clone(),
            key_hex: hex::encode(self.my_pub),
            version: HANDSHAKE_VERSION,
        };
        let env = Envelope::new(MessageKind::PairingHello, self.my_pub, json_bytes(&hello)?);
        self.stage = Stage::AwaitWelcome;
        env.encode()
    }

    /// Host welcome: learn its key and words, enforce the pin, start SPAKE2.
    pub fn accept_welcome(&mut self, env_bytes: &[u8]) -> Result<Vec<u8>, TetherError> {
        if !matches!(self.stage, Stage::AwaitWelcome) {
            return Err(TetherError::Invalid("handshake out of order".to_string()));
        }
        let env = Envelope::decode(env_bytes)?;
        if env.kind != MessageKind::PairingWelcome {
            return Err(TetherError::Invalid(format!(
                "expected welcome, got {:?}",
                env.kind
            )));
        }
        let welcome: Welcome = parse_json(&env.payload)?;
        if welcome.id.is_empty() || welcome.words.is_empty() {
            return Err(TetherError::Invalid("bad welcome".to_string()));
        }
        if welcome.version < HANDSHAKE_VERSION {
            return Err(TetherError::Denied(
                "the host runs a TetherCraft older than 0.20: update it".to_string(),
            ));
        }
        let raw = hex::decode(&welcome.key_hex)
            .map_err(|_| TetherError::Invalid("bad host key hex".to_string()))?;
        if raw.len() != 32 {
            return Err(TetherError::Invalid("bad host key length".to_string()));
        }
        let mut host_key = [0u8; 32];
        host_key.copy_from_slice(&raw);
        if let Some(expected) = self.expected_host_key {
            if host_key != expected {
                self.stage = Stage::Failed;
                return Err(TetherError::Denied(
                    "host key changed: possible interception, refusing".to_string(),
                ));
            }
        }
        self.host_key = Some(host_key);
        self.host_id = welcome.id;
        self.host_words = welcome.words;

        use spake2::{Ed25519Group, Identity, Password, Spake2};
        let pw = Password::new(&self.password);
        let id_a = Identity::new(b"controller");
        let id_b = Identity::new(b"host");
        let (state, msg) = Spake2::<Ed25519Group>::start_a(&pw, &id_a, &id_b);
        self.pake = Some(state);
        self.pake_msg = msg;
        let env = Envelope::new(
            MessageKind::PakeA,
            self.my_pub,
            json_bytes(&PakeMsg {
                msg_hex: hex::encode(&self.pake_msg),
            })?,
        );
        self.stage = Stage::AwaitPake;
        env.encode()
    }

    /// Host PAKE message: finish locally, send key confirmation.
    pub fn accept_pake(&mut self, env_bytes: &[u8]) -> Result<Vec<u8>, TetherError> {
        if !matches!(self.stage, Stage::AwaitPake) {
            return Err(TetherError::Invalid("handshake out of order".to_string()));
        }
        let env = Envelope::decode(env_bytes)?;
        if env.kind != MessageKind::PakeB {
            return Err(TetherError::Invalid(format!(
                "expected pake, got {:?}",
                env.kind
            )));
        }
        let msg: PakeMsg = parse_json(&env.payload)?;
        let peer_msg = hex::decode(&msg.msg_hex)
            .map_err(|_| TetherError::Invalid("bad pake hex".to_string()))?;
        let state = self
            .pake
            .take()
            .ok_or_else(|| TetherError::Invalid("pake state missing".to_string()))?;
        let key = state
            .finish(&peer_msg)
            .map_err(|e| TetherError::Invalid(format!("pake finish: {e:?}")))?;
        self.pake_key = key;
        let host_key = self
            .host_key
            .ok_or_else(|| TetherError::Invalid("host key missing".to_string()))?;
        self.transcript = handshake_transcript(
            (&self.my_id, &self.my_pub),
            (&self.host_id, &host_key),
            &self.pake_msg,
            &peer_msg,
            &self.pake_key,
        );
        let env = Envelope::new(
            MessageKind::OtpProof,
            self.my_pub,
            json_bytes(&Proof {
                confirm_hex: confirm_of(ROLE_CONTROLLER, &self.transcript),
                signature_hex: sign_identity(&self.signing, ROLE_CONTROLLER, &self.transcript),
                totp_code: None,
            })?,
        );
        self.stage = Stage::AwaitProof;
        env.encode()
    }

    /// Host confirmation: verify, derive E2E keys, expect `SessionStart`.
    pub fn accept_proof(&mut self, env_bytes: &[u8]) -> Result<WebKeys, TetherError> {
        if !matches!(self.stage, Stage::AwaitProof) {
            return Err(TetherError::Invalid("handshake out of order".to_string()));
        }
        let env = Envelope::decode(env_bytes)?;
        if env.kind != MessageKind::OtpProof {
            return Err(TetherError::Invalid(format!(
                "expected proof, got {:?}",
                env.kind
            )));
        }
        let proof: Proof = parse_json(&env.payload)?;
        if proof.confirm_hex != confirm_of(ROLE_HOST, &self.transcript) {
            self.stage = Stage::Failed;
            return Err(TetherError::Denied(
                "session key mismatch (wrong password?)".to_string(),
            ));
        }
        let host_key = self
            .host_key
            .ok_or_else(|| TetherError::Invalid("host key missing".to_string()))?;
        let owner = ed25519_dalek::VerifyingKey::from_bytes(&host_key)
            .map_err(|_| TetherError::Invalid("bad host key".to_string()))?;
        if let Err(e) = verify_identity(&owner, ROLE_HOST, &self.transcript, &proof.signature_hex) {
            self.stage = Stage::Failed;
            return Err(e);
        }
        let (c2h, h2c) = derive_keys(&self.pake_key, &self.my_pub, &host_key);
        self.stage = Stage::AwaitStart;
        Ok(WebKeys {
            send: c2h,
            recv: h2c,
        })
    }

    /// Final `SessionStart`: returns what the controller may do.
    pub fn accept_start(&mut self, env_bytes: &[u8]) -> Result<WebAuth, TetherError> {
        if !matches!(self.stage, Stage::AwaitStart) {
            return Err(TetherError::Invalid("handshake out of order".to_string()));
        }
        let env = Envelope::decode(env_bytes)?;
        if env.kind == MessageKind::SessionEnd {
            let why = String::from_utf8_lossy(&env.payload).to_string();
            self.stage = Stage::Failed;
            return Err(TetherError::Denied(format!(
                "the host refused the session: {why}"
            )));
        }
        if env.kind != MessageKind::SessionStart {
            return Err(TetherError::Invalid(format!(
                "expected session start, got {:?}",
                env.kind
            )));
        }
        let start: Start = parse_json(&env.payload)?;
        self.grants = start.grants.clone();
        self.fps = start.fps;
        self.stage = Stage::Done;
        let host_key = self
            .host_key
            .ok_or_else(|| TetherError::Invalid("host key missing".to_string()))?;
        Ok(WebAuth {
            host_id: self.host_id.clone(),
            host_words: self.host_words.clone(),
            host_key,
            grants: start.grants,
            fps: start.fps,
            first_contact: self.expected_host_key.is_none(),
        })
    }

    /// True once `accept_start` succeeded.
    pub fn is_done(&self) -> bool {
        matches!(self.stage, Stage::Done)
    }

    /// The signing key, for callers that persist or audit the device identity.
    pub fn signing_key(&self) -> &SigningKey {
        &self.signing
    }
}

/// Directional E2E keys handed out after key confirmation.
pub struct WebKeys {
    pub send: [u8; 32],
    pub recv: [u8; 32],
}

fn seal(cipher: &ChaCha20Poly1305, nonce: u64, plain: &[u8]) -> Result<Vec<u8>, TetherError> {
    let mut n = [0u8; 12];
    n[4..12].copy_from_slice(&nonce.to_be_bytes());
    cipher
        .encrypt(Nonce::from_slice(&n), plain)
        .map_err(|_| TetherError::Denied("e2e encrypt failed".to_string()))
}

fn open(cipher: &ChaCha20Poly1305, nonce: u64, wire: &[u8]) -> Result<Vec<u8>, TetherError> {
    let mut n = [0u8; 12];
    n[4..12].copy_from_slice(&nonce.to_be_bytes());
    cipher
        .decrypt(Nonce::from_slice(&n), wire)
        .map_err(|_| TetherError::Denied("e2e decrypt failed: possible tampering".to_string()))
}

/// Sealed frame writer: 4-byte big-endian length prefix, then ciphertext.
pub struct FrameWriter {
    cipher: ChaCha20Poly1305,
    nonce: u64,
}

impl FrameWriter {
    pub fn new(key: [u8; 32]) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new((&key).into()),
            nonce: 0,
        }
    }

    /// Seal one envelope into a wire frame ready for a WebSocket binary send.
    pub fn frame(&mut self, env: &Envelope) -> Result<Vec<u8>, TetherError> {
        let plain = env.encode()?;
        let n = self.nonce;
        self.nonce = self.nonce.wrapping_add(1);
        let ct = seal(&self.cipher, n, &plain)?;
        if ct.len() > MAX_FRAME_BYTES {
            return Err(TetherError::Invalid("frame too large".to_string()));
        }
        let mut out = Vec::with_capacity(4 + ct.len());
        out.extend_from_slice(&(ct.len() as u32).to_be_bytes());
        out.extend_from_slice(&ct);
        Ok(out)
    }
}

/// Incremental sealed frame reader for WebSocket binary chunks, which do not
/// respect frame boundaries. Complete envelopes come out in order.
pub struct FrameReader {
    wire: WireBuffer,
    sealed: SealedReader,
}

impl FrameReader {
    pub fn new(key: [u8; 32]) -> Self {
        Self {
            wire: WireBuffer::new(),
            sealed: SealedReader::new(key),
        }
    }

    /// Push one WebSocket binary chunk; returns every envelope completed by it.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Envelope>, TetherError> {
        self.wire.push(chunk);
        let mut out = Vec::new();
        while let Some(step) = self.wire.next_body() {
            match step {
                Ok(body) => match self.sealed.open(&body) {
                    Ok(env) => out.push(env),
                    Err(e) => {
                        if out.is_empty() {
                            return Err(e);
                        }
                        // Keep what already decoded; the caller will see the
                        // session fail on the next call.
                        return Ok(out);
                    }
                },
                Err(e) => {
                    if out.is_empty() {
                        return Err(e);
                    }
                    return Ok(out);
                }
            }
        }
        Ok(out)
    }

    /// Bytes buffered but not yet forming a complete frame.
    pub fn pending(&self) -> usize {
        self.wire.pending()
    }
}

/// Splits length-prefixed frames out of arbitrary WebSocket chunks without
/// interpreting them. Framing and decryption are separate so the driver can
/// switch from plain (handshake) to sealed (live) mid-chunk.
pub struct WireBuffer {
    buf: Vec<u8>,
}

impl Default for WireBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl WireBuffer {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn push(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
    }

    /// Next complete frame body, `None` when more bytes are needed, or an
    /// error for a length prefix outside the accepted bounds.
    pub fn next_body(&mut self) -> Option<Result<Vec<u8>, TetherError>> {
        if self.buf.len() < 4 {
            return None;
        }
        let mut len_bytes = [0u8; 4];
        len_bytes.copy_from_slice(&self.buf[..4]);
        let len = u32::from_be_bytes(len_bytes) as usize;
        if len == 0 || len > MAX_FRAME_BYTES {
            let bad = len;
            self.buf.clear();
            return Some(Err(TetherError::Invalid(format!("bad frame length {bad}"))));
        }
        if self.buf.len() < 4 + len {
            return None;
        }
        let body = self.buf[4..4 + len].to_vec();
        self.buf.drain(..4 + len);
        Some(Ok(body))
    }

    pub fn pending(&self) -> usize {
        self.buf.len()
    }
}

/// Sealed frame opener: same nonce order as the native `SessionStream`.
pub struct SealedReader {
    cipher: ChaCha20Poly1305,
    nonce: u64,
}

impl SealedReader {
    pub fn new(key: [u8; 32]) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new((&key).into()),
            nonce: 0,
        }
    }

    pub fn open(&mut self, body: &[u8]) -> Result<Envelope, TetherError> {
        let n = self.nonce;
        self.nonce = self.nonce.wrapping_add(1);
        let plain = open(&self.cipher, n, body)?;
        Envelope::decode(&plain)
    }
}

/// Incremental plain (pre-E2E) frame reader. Kept for the handshake tests;
/// live drivers use [`WireBuffer`] so a coalesced sealed frame is not decoded
/// with the wrong stage.
pub struct PlainReader {
    wire: WireBuffer,
}

impl Default for PlainReader {
    fn default() -> Self {
        Self::new()
    }
}

impl PlainReader {
    pub fn new() -> Self {
        Self {
            wire: WireBuffer::new(),
        }
    }

    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Envelope>, TetherError> {
        self.wire.push(chunk);
        let mut out = Vec::new();
        while let Some(step) = self.wire.next_body() {
            out.push(Envelope::decode(&step?)?);
        }
        Ok(out)
    }

    pub fn pending(&self) -> usize {
        self.wire.pending()
    }
}

/// Live input as the same envelope the native controller sends.
pub fn input_envelope(event: &tethercraft_input::InputEvent) -> Result<Envelope, TetherError> {
    Ok(Envelope::new(
        MessageKind::InputEvent,
        [0u8; 32],
        json_bytes(event)?,
    ))
}

/// Windows virtual-key code for a browser `KeyboardEvent.code` value.
/// Unmapped keys return `None` so the browser never guesses.
pub fn vk_from_code(code: &str) -> Option<u32> {
    let vk = match code {
        "KeyA" => 0x41,
        "KeyB" => 0x42,
        "KeyC" => 0x43,
        "KeyD" => 0x44,
        "KeyE" => 0x45,
        "KeyF" => 0x46,
        "KeyG" => 0x47,
        "KeyH" => 0x48,
        "KeyI" => 0x49,
        "KeyJ" => 0x4A,
        "KeyK" => 0x4B,
        "KeyL" => 0x4C,
        "KeyM" => 0x4D,
        "KeyN" => 0x4E,
        "KeyO" => 0x4F,
        "KeyP" => 0x50,
        "KeyQ" => 0x51,
        "KeyR" => 0x52,
        "KeyS" => 0x53,
        "KeyT" => 0x54,
        "KeyU" => 0x55,
        "KeyV" => 0x56,
        "KeyW" => 0x57,
        "KeyX" => 0x58,
        "KeyY" => 0x59,
        "KeyZ" => 0x5A,
        "Digit0" => 0x30,
        "Digit1" => 0x31,
        "Digit2" => 0x32,
        "Digit3" => 0x33,
        "Digit4" => 0x34,
        "Digit5" => 0x35,
        "Digit6" => 0x36,
        "Digit7" => 0x37,
        "Digit8" => 0x38,
        "Digit9" => 0x39,
        "F1" => 0x70,
        "F2" => 0x71,
        "F3" => 0x72,
        "F4" => 0x73,
        "F5" => 0x74,
        "F6" => 0x75,
        "F7" => 0x76,
        "F8" => 0x77,
        "F9" => 0x78,
        "F10" => 0x79,
        "F11" => 0x7A,
        "F12" => 0x7B,
        "Enter" | "NumpadEnter" => 0x0D,
        "Escape" => 0x1B,
        "Tab" => 0x09,
        "Backspace" => 0x08,
        "Space" => 0x20,
        "ArrowLeft" => 0x25,
        "ArrowUp" => 0x26,
        "ArrowRight" => 0x27,
        "ArrowDown" => 0x28,
        "Home" => 0x24,
        "End" => 0x23,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "Insert" => 0x2D,
        "Delete" => 0x2E,
        "ShiftLeft" => 0xA0,
        "ShiftRight" => 0xA1,
        "ControlLeft" => 0xA2,
        "ControlRight" => 0xA3,
        "AltLeft" => 0xA4,
        "AltRight" => 0xA5,
        "MetaLeft" => 0x5B,
        "MetaRight" => 0x5C,
        "CapsLock" => 0x14,
        "PrintScreen" => 0x2C,
        "ScrollLock" => 0x91,
        "Pause" => 0x13,
        "Minus" => 0xBD,
        "Equal" => 0xBB,
        "BracketLeft" => 0xDB,
        "BracketRight" => 0xDD,
        "Backslash" => 0xDC,
        "Semicolon" => 0xBA,
        "Quote" => 0xDE,
        "Backquote" => 0xC0,
        "Comma" => 0xBC,
        "Period" => 0xBE,
        "Slash" => 0xBF,
        _ => return None,
    };
    Some(vk)
}

/// Browser mouse button index to the host's 0 left / 1 right / 2 middle.
pub fn host_button(browser_button: i16) -> Option<u8> {
    match browser_button {
        0 => Some(0),
        1 => Some(2),
        2 => Some(1),
        _ => None,
    }
}

pub fn chat_envelope(text: &str) -> Result<Envelope, TetherError> {
    if text.trim().is_empty() {
        return Err(TetherError::Invalid("empty chat".to_string()));
    }
    if text.len() > 4096 {
        return Err(TetherError::Invalid("chat too long".to_string()));
    }
    Ok(Envelope::new(
        MessageKind::ChatMsg,
        [0u8; 32],
        text.as_bytes().to_vec(),
    ))
}

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn web_gateway_url(server: &str) -> String {
    gateway_url(server).unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
pub mod client;

#[cfg(test)]
mod tests {
    use super::*;

    fn key(b: u8) -> SigningKey {
        SigningKey::from_bytes(&[b; 32])
    }

    #[test]
    fn gateway_url_shapes() {
        assert!(gateway_url("127.0.0.1:21127").unwrap_or_default() == "ws://127.0.0.1:21127/ws");
        assert!(
            gateway_url("wss://example.com:443").unwrap_or_default() == "wss://example.com:443/ws"
        );
        assert!(gateway_url("").is_err());
    }

    #[test]
    fn bridge_request_roundtrip() {
        let s = bridge_request_json("browser-1", "host-1").unwrap_or_default();
        assert!(s.contains("browser-1") && s.contains("host-1"));
        assert!(bridge_request_json("", "host-1").is_err());
        assert!(is_ok_reply(r#"{"ok":true}"#));
        assert!(!is_ok_reply(r#"{"ok":false}"#));
        assert!(!is_ok_reply("junk"));
    }

    #[test]
    fn fingerprint_words_are_stable_and_eight() {
        let w1 = fingerprint_words(&[7u8; 32]);
        let w2 = fingerprint_words(&[7u8; 32]);
        assert!(w1 == w2);
        assert_eq!(w1.len(), 8);
    }

    #[test]
    fn handshake_rejects_pin_mismatch() {
        let mut hs =
            WebHandshake::new("web-1", key(1), b"pw", Some([9u8; 32])).unwrap_or_else(|_| {
                // same inputs; only fails on empty id/password, which are not used here
                WebHandshake::new("x", key(1), b"pw", None)
                    .unwrap_or_else(|_| std::process::exit(141))
            });
        let hello = hs.hello().unwrap_or_default();
        assert!(!hello.is_empty());
        let welcome = Envelope::new(
            MessageKind::PairingWelcome,
            [2u8; 32],
            json_bytes(&Welcome {
                id: "host-1".to_string(),
                key_hex: hex::encode([2u8; 32]),
                version: HANDSHAKE_VERSION,
                words: vec!["a".to_string(); 8],
            })
            .unwrap_or_default(),
        )
        .encode()
        .unwrap_or_default();
        let err = hs.accept_welcome(&welcome);
        assert!(err.is_err());
    }

    #[test]
    fn vk_mapping_covers_common_keys() {
        assert_eq!(vk_from_code("KeyA"), Some(0x41));
        assert_eq!(vk_from_code("Digit7"), Some(0x37));
        assert_eq!(vk_from_code("Enter"), Some(0x0D));
        assert_eq!(vk_from_code("ArrowLeft"), Some(0x25));
        assert_eq!(vk_from_code("ShiftLeft"), Some(0xA0));
        assert_eq!(vk_from_code("UnknownKey"), None);
        assert_eq!(host_button(0), Some(0));
        assert_eq!(host_button(1), Some(2));
        assert_eq!(host_button(2), Some(1));
        assert_eq!(host_button(9), None);
    }

    #[test]
    fn frame_reader_reassembles_split_frames() {
        let mut w = FrameWriter::new([5u8; 32]);
        let mut r = FrameReader::new([5u8; 32]);
        let env = Envelope::new(MessageKind::Ping, [0u8; 32], b"hello".to_vec());
        let frame = w.frame(&env).unwrap_or_default();
        let mid = frame.len() / 2;
        let first = r.push(&frame[..mid]).unwrap_or_default();
        assert!(first.is_empty());
        assert!(r.pending() > 0);
        let rest = r.push(&frame[mid..]).unwrap_or_default();
        assert_eq!(rest.len(), 1);
        if let Some(got) = rest.first() {
            assert!(got.kind == MessageKind::Ping);
            assert!(got.payload == b"hello");
        }
    }

    fn plain_write(s: &mut std::net::TcpStream, env: &Envelope) -> Result<(), TetherError> {
        use std::io::Write;
        let bytes = env.encode()?;
        s.write_all(&(bytes.len() as u32).to_be_bytes())
            .map_err(|e| TetherError::Invalid(format!("write: {e}")))?;
        s.write_all(&bytes)
            .map_err(|e| TetherError::Invalid(format!("write: {e}")))?;
        s.flush()
            .map_err(|e| TetherError::Invalid(format!("flush: {e}")))?;
        Ok(())
    }

    fn plain_read(s: &mut std::net::TcpStream) -> Result<Envelope, TetherError> {
        use std::io::Read;
        let mut len_bytes = [0u8; 4];
        s.read_exact(&mut len_bytes)
            .map_err(|e| TetherError::Invalid(format!("read: {e}")))?;
        let len = u32::from_be_bytes(len_bytes) as usize;
        let mut buf = vec![0u8; len];
        s.read_exact(&mut buf)
            .map_err(|e| TetherError::Invalid(format!("read: {e}")))?;
        Envelope::decode(&buf)
    }

    /// The browser state machine must complete a real handshake against the
    /// native host code, including pin check, PAKE, and E2E `SessionStart`.
    #[test]
    fn web_handshake_interops_with_native_host() {
        use std::net::TcpListener;
        use std::time::Duration;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(151));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let host_key = SigningKey::from_bytes(&[42u8; 32]);
        let host_pub = host_key.verifying_key().to_bytes();
        let host_thread = std::thread::spawn(move || {
            let (sock, _) = listener
                .accept()
                .unwrap_or_else(|_| std::process::exit(152));
            let mut stream = tethercraft_net::session::SessionStream::new(sock)
                .unwrap_or_else(|_| std::process::exit(153));
            let limiter = tethercraft_net::LoginRateLimiter::new(5, 60);
            tethercraft_net::session::host_handshake(
                &mut stream,
                &host_key,
                tethercraft_net::session::HostHandshake {
                    my_id: "host-web",
                    password: b"pw-web",
                    peer_label: "browser",
                    fps: 12,
                    grants: vec![tethercraft_core::Permission::Keyboard],
                    approve: None,
                    keyboard_layout: None,
                },
                &limiter,
            )
        });

        let mut sock = std::net::TcpStream::connect(format!("127.0.0.1:{port}"))
            .unwrap_or_else(|_| std::process::exit(154));
        let _ = sock.set_read_timeout(Some(Duration::from_secs(10)));

        let mut hs = WebHandshake::new(
            "browser-1",
            SigningKey::from_bytes(&[7u8; 32]),
            b"pw-web",
            Some(host_pub),
        )
        .unwrap_or_else(|_| std::process::exit(155));

        let hello = hs.hello().unwrap_or_default();
        let hello_env = Envelope::decode(&hello).unwrap_or_else(|_| std::process::exit(156));
        plain_write(&mut sock, &hello_env).unwrap_or_else(|_| std::process::exit(157));

        let welcome = plain_read(&mut sock).unwrap_or_else(|_| std::process::exit(158));
        let pake_a = hs
            .accept_welcome(&welcome.encode().unwrap_or_default())
            .unwrap_or_else(|_| std::process::exit(159));
        let pake_env = Envelope::decode(&pake_a).unwrap_or_else(|_| std::process::exit(160));
        plain_write(&mut sock, &pake_env).unwrap_or_else(|_| std::process::exit(161));

        let pake_b = plain_read(&mut sock).unwrap_or_else(|_| std::process::exit(162));
        let proof = hs
            .accept_pake(&pake_b.encode().unwrap_or_default())
            .unwrap_or_else(|_| std::process::exit(163));
        let proof_env = Envelope::decode(&proof).unwrap_or_else(|_| std::process::exit(164));
        plain_write(&mut sock, &proof_env).unwrap_or_else(|_| std::process::exit(165));

        let host_proof = plain_read(&mut sock).unwrap_or_else(|_| std::process::exit(166));
        let keys = hs
            .accept_proof(&host_proof.encode().unwrap_or_default())
            .unwrap_or_else(|_| std::process::exit(167));

        // SessionStart is sent after the host enables E2E, so read it sealed.
        let mut reader = FrameReader::new(keys.recv);
        let mut start_env = None;
        for _ in 0..3 {
            let mut len_bytes = [0u8; 4];
            use std::io::Read;
            if sock.read_exact(&mut len_bytes).is_err() {
                break;
            }
            let len = u32::from_be_bytes(len_bytes) as usize;
            let mut ct = vec![0u8; len];
            if sock.read_exact(&mut ct).is_err() {
                break;
            }
            let mut framed = Vec::new();
            framed.extend_from_slice(&len_bytes);
            framed.extend_from_slice(&ct);
            if let Ok(mut envs) = reader.push(&framed) {
                if let Some(e) = envs.pop() {
                    start_env = Some(e);
                    break;
                }
            }
        }
        let start = start_env.unwrap_or_else(|| std::process::exit(168));
        let auth = hs
            .accept_start(&start.encode().unwrap_or_default())
            .unwrap_or_else(|_| std::process::exit(169));
        assert!(auth.host_id == "host-web");
        assert!(hs.is_done());
        assert!(auth.fps == 12);
        assert!(auth.grants == vec![tethercraft_core::Permission::Keyboard]);
        assert!(auth.host_key == host_pub);
        assert!(!auth.first_contact);
        let _ = host_thread.join();
    }
}
