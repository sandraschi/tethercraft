//! Device keys (Ed25519), fingerprint words, SPAKE2 PAKE, pinned-key transport config.

pub mod allowlist;
pub mod audio_codec;
pub mod lan;
#[cfg(feature = "quic")]
pub mod quic;
pub mod rpc;
pub mod sealed;
pub mod session;
pub mod totp;
pub mod update;

use ed25519_dalek::{SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tethercraft_core::TetherError;

/// Generate a fresh device signing key from OS randomness.
pub fn generate_device_key() -> Result<SigningKey, TetherError> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes)
        .map_err(|e| TetherError::Invalid(format!("rng failed: {e}")))?;
    Ok(SigningKey::from_bytes(&bytes))
}

pub fn public_key_bytes(signing: &SigningKey) -> [u8; 32] {
    signing.verifying_key().to_bytes()
}

pub fn parse_public_key(bytes: &[u8]) -> Result<VerifyingKey, TetherError> {
    if bytes.len() != 32 {
        return Err(TetherError::Invalid("pubkey must be 32 bytes".to_string()));
    }
    let mut arr = [0u8; 32];
    arr.copy_from_slice(bytes);
    VerifyingKey::from_bytes(&arr).map_err(|e| TetherError::Invalid(format!("bad pubkey: {e}")))
}

/// Fingerprint of a public key: hex of SHA-256 plus 8 words for read-out.
pub fn fingerprint_hex(pubkey: &[u8; 32]) -> String {
    let mut h = Sha256::new();
    h.update(pubkey);
    hex::encode(h.finalize())
}

const WORDS: &[&str] = &[
    "alder", "amber", "anchor", "antler", "apricot", "archer", "arctic", "ash", "aspen", "atlas",
    "autumn", "badger", "birch", "bison", "blade", "bluff", "otter", "owl", "oxide", "paddle",
    "panda", "paper", "parrot", "pebble", "cedar", "cherry", "cinder", "clover", "comet", "copper",
    "coral", "cougar", "crane", "creek", "crow", "crystal", "cypress", "dahlia", "dawn", "delta",
    "denim", "dune", "eagle", "ember", "engine", "falcon", "fern", "field", "finch", "fjord",
    "flint", "forest", "forge", "fox", "frost", "garnet", "glacier", "grove", "gull", "harbor",
    "hawk", "hazel", "heron", "hickory", "hollow", "honey", "horizon", "ibis", "igloo", "indigo",
    "inlet", "iris", "island", "ivory", "jaguar", "jasper", "juniper", "kelp", "kestrel", "lake",
    "larch", "laurel", "lichen", "lilac", "linen", "lotus", "lumen", "lynx", "magnet", "maple",
    "marble", "marsh", "meadow", "mercury", "mesa", "meteor", "mica", "moss", "mountain", "mouse",
    "nimbus", "north", "nova", "oak", "onyx", "opal", "orchid", "oriole", "osprey", "peach",
    "pearl", "pepper", "pine", "pioneer", "plaza", "poplar", "prairie", "quartz", "quill", "radar",
    "raven", "reef", "ridge", "river", "robin", "rocket", "rose", "sable", "salmon", "sand",
    "sapphire", "sedge", "sequoia", "shadow", "signal", "silver", "slate", "sparrow", "spirit",
    "spruce", "storm", "summit", "sunset", "swift", "sycamore", "tamarack", "tango", "teal",
    "thrush", "thunder", "topaz", "trail", "trout", "tundra", "turtle", "umber", "vault", "velvet",
    "violet", "viper", "Vista", "walnut", "willow", "wolf", "wren", "yarrow", "juniper2", "zebra",
    "zephyr", "acorn", "basalt", "beacon", "brook", "butte", "canyon", "cliff", "cobalt", "condor",
    "coyote", "dove", "elm", "garlic", "gin", "herb", "ice", "jasmine", "kiwi", "lemon", "mango",
    "nectar", "olive", "onion", "palm", "plum", "quince", "sage", "thyme", "tomato", "tulip",
    "vega", "wheat", "yam", "yonder", "zinc", "alpaca", "bamboo", "cactus", "dingo", "echidna",
    "fennel", "gecko", "hyena", "iguana", "jackal", "koala", "lemur", "manatee", "narwhal",
    "ocelot", "pangolin", "quokka", "raccoon", "saola", "tapir", "uakari", "vicuna", "wombat",
    "xerus", "yak", "zebu", "aloe", "brine", "chalk", "drift", "estuary", "flora", "granit",
    "heath", "invar", "jetty", "knoll", "lagoon", "mural", "notch", "oasis", "pinnac", "quarry",
    "runnel", "shoal", "terrace", "upland", "vale", "wharf", "basin", "cirque", "dell", "esker",
    "firth", "glen", "hamlet", "inlet2", "kettle", "loch", "moor", "nunatak", "outwash", "polder",
    "reef2", "skerry", "tarn", "vale2", "wold",
];

/// Eight words derived from the fingerprint hash. Same key always gives same words.
pub fn fingerprint_words(pubkey: &[u8; 32]) -> Vec<String> {
    let mut h = Sha256::new();
    h.update(pubkey);
    let digest = h.finalize();
    digest
        .iter()
        .take(8)
        .map(|b| WORDS[*b as usize % WORDS.len()].to_string())
        .collect()
}

/// Minimal SPAKE2 handshake wrapper (Ed25519 group via spake2 crate).
/// Returns the two messages and checks both sides agree iff passwords match.
pub struct PakeHandshake {
    password: Vec<u8>,
}

impl PakeHandshake {
    pub fn new(password: &[u8]) -> Result<Self, TetherError> {
        if password.is_empty() || password.len() > 256 {
            return Err(TetherError::Invalid(
                "password must be 1..=256 bytes".to_string(),
            ));
        }
        Ok(Self {
            password: password.to_vec(),
        })
    }

    /// Run both sides locally (used in tests and LAN pairing). Real network
    /// sends msg_a over `PakeA` and msg_b over `PakeB` envelopes.
    pub fn agree_same_password(&self, other_password: &[u8]) -> Result<bool, TetherError> {
        use spake2::{Ed25519Group, Identity, Password, Spake2};
        let pw_a = Password::new(&self.password);
        let pw_b = Password::new(other_password);
        let id_a = Identity::new(b"controller");
        let id_b = Identity::new(b"host");
        let (s1, m1) = Spake2::<Ed25519Group>::start_a(&pw_a, &id_a, &id_b);
        let (s2, m2) = Spake2::<Ed25519Group>::start_b(&pw_b, &id_a, &id_b);
        let k1 = s1
            .finish(&m2)
            .map_err(|e| TetherError::Invalid(format!("pake a finish: {e:?}")))?;
        let k2 = s2
            .finish(&m1)
            .map_err(|e| TetherError::Invalid(format!("pake b finish: {e:?}")))?;
        Ok(k1 == k2)
    }
}

/// Pinned-key QUIC transport intent. Live handshake lands in Tier 1 verification;
/// this struct already enforces the "exact key or nothing" rule.
#[derive(Debug, Clone)]
pub struct PinnedTransport {
    pub expected_peer_key: [u8; 32],
}

impl PinnedTransport {
    pub fn new(expected_peer_key: [u8; 32]) -> Self {
        Self { expected_peer_key }
    }

    pub fn verify_peer(&self, presented: &[u8; 32]) -> Result<(), TetherError> {
        if presented != &self.expected_peer_key {
            return Err(TetherError::Denied(
                "peer key does not match pinned key".to_string(),
            ));
        }
        Ok(())
    }

    /// QUIC endpoint wiring is live-transport work; until the two-machine run
    /// it returns NotImplemented instead of a fake connected socket.
    pub fn connect(&self) -> Result<(), TetherError> {
        Err(TetherError::NotImplemented(
            "quic connect needs live two-machine run (Tier 1 exit)".to_string(),
        ))
    }
}

/// Host-side login limiter, shared by every connection of one host process.
/// An attempt is counted before the password is checked and taken back when it
/// succeeds, so many guesses at the same moment cannot slip past the limit.
/// Addresses are compared without the port (IPv6 by /64 network), whichever
/// transport was used.
pub struct LoginRateLimiter {
    window: Duration,
    max_failures: usize,
    max_total: usize,
    attempts: Mutex<Vec<(Instant, String)>>,
}

impl Default for LoginRateLimiter {
    /// 5 wrong passwords per address and 30 overall within 10 minutes.
    fn default() -> Self {
        Self::new(5, 600)
    }
}

impl LoginRateLimiter {
    pub fn new(max_failures: u32, window_secs: u64) -> Self {
        let max_failures = max_failures as usize;
        Self {
            window: Duration::from_secs(window_secs),
            max_failures,
            max_total: max_failures.saturating_mul(6),
            attempts: Mutex::new(Vec::new()),
        }
    }

    /// Count one attempt for `peer`. False when the peer, or the host as a
    /// whole, has used up its attempts: the password must then not be checked.
    pub fn begin(&self, peer: &str) -> bool {
        self.begin_at(peer, Instant::now())
    }

    fn begin_at(&self, peer: &str, now: Instant) -> bool {
        let key = login_key(peer);
        let mut list = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        list.retain(|(t, _)| now.saturating_duration_since(*t) < self.window);
        let mine = list.iter().filter(|(_, k)| *k == key).count();
        if mine >= self.max_failures || list.len() >= self.max_total {
            return false;
        }
        list.push((now, key));
        true
    }

    /// The password (and second factor) was right: forget this peer's attempts.
    pub fn record_success(&self, peer: &str) {
        let key = login_key(peer);
        let mut list = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        list.retain(|(_, k)| *k != key);
    }
}

/// What a login attempt is counted under. A new port or a switch between TCP
/// and QUIC must not give a fresh set of attempts.
fn login_key(peer: &str) -> String {
    let addr = peer.strip_prefix("quic:").unwrap_or(peer);
    let ip = match addr.parse::<SocketAddr>() {
        Ok(a) => a.ip().to_canonical(),
        Err(_) => return peer.to_string(),
    };
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
    }
}

/// Load a saved device identity, or create and store one. The file holds 32
/// raw bytes; anyone who can read it can pose as this PC. A file that exists
/// but cannot be used is an error, never silently replaced: a new identity
/// would make every PC that trusts this one see a stranger.
pub fn load_or_create_identity(path: &Path) -> Result<(SigningKey, bool), TetherError> {
    match read_identity(path) {
        Ok(Some(key)) => return Ok((key, false)),
        Ok(None) => {}
        // Damaged, or another program is writing it at this moment.
        Err(_) => return wait_for_identity(path),
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| TetherError::Invalid(format!("identity dir: {e}")))?;
    }
    let signing = generate_device_key()?;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    match opts.open(path) {
        Ok(mut f) => {
            use std::io::Write;
            f.write_all(&signing.to_bytes())
                .map_err(|e| TetherError::Invalid(format!("identity save: {e}")))?;
            Ok((signing, true))
        }
        // Another TetherCraft program created it a moment ago: use that one.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => wait_for_identity(path),
        Err(e) => Err(TetherError::Invalid(format!("identity save: {e}"))),
    }
}

/// Read an identity file that exists, giving another program half a second to
/// finish writing it.
fn wait_for_identity(path: &Path) -> Result<(SigningKey, bool), TetherError> {
    let mut last = TetherError::Invalid("identity file vanished".to_string());
    for _ in 0..20 {
        match read_identity(path) {
            Ok(Some(key)) => return Ok((key, false)),
            Ok(None) => {}
            Err(e) => last = e,
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err(last)
}

fn read_identity(path: &Path) -> Result<Option<SigningKey>, TetherError> {
    match std::fs::read(path) {
        Ok(bytes) => match <[u8; 32]>::try_from(bytes.as_slice()) {
            Ok(arr) => Ok(Some(SigningKey::from_bytes(&arr))),
            Err(_) => Err(TetherError::Invalid(format!(
                "identity file {} is damaged ({} bytes instead of 32): restore it, or delete it to start with a new identity",
                path.display(),
                bytes.len()
            ))),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(TetherError::Invalid(format!(
            "identity file {}: {e}",
            path.display()
        ))),
    }
}

/// This PC's lasting identity, next to the address book. The window, the
/// command line, the MCP server and `host` all use this one key, so the other
/// side recognises this PC again.
pub fn device_identity() -> Result<SigningKey, TetherError> {
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("APPDATA"))
        .unwrap_or_else(|_| ".".to_string());
    let path = Path::new(&base)
        .join("tethercraft")
        .join("host_identity.key");
    Ok(load_or_create_identity(&path)?.0)
}

/// Name this PC introduces itself with: the computer name, plain characters
/// only. A label for people; trust always goes by the key.
pub fn device_name() -> String {
    let raw = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default();
    let name: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    if name.is_empty() {
        "tethercraft-pc".to_string()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keygen_and_fingerprint_stable() {
        let k = generate_device_key().unwrap_or_else(|_| SigningKey::from_bytes(&[9u8; 32]));
        let pk = public_key_bytes(&k);
        assert!(fingerprint_hex(&pk).len() == 64);
        let w1 = fingerprint_words(&pk);
        let w2 = fingerprint_words(&pk);
        assert!(w1 == w2);
        assert!(w1.len() == 8);
    }

    #[test]
    fn pubkey_parse_rejects_short() {
        assert!(parse_public_key(&[0u8; 16]).is_err());
        assert!(parse_public_key(&[0u8; 32]).is_ok());
    }

    #[test]
    fn pake_same_password_agrees() {
        let h = PakeHandshake::new(b"correct horse").unwrap_or_else(|_| {
            PakeHandshake::new(b"fallback").unwrap_or_else(|_| {
                // new() only fails on empty/too-long input; both literals are valid.
                // Return path never taken; keeps deny-lints clean without unwrap.
                PakeHandshake {
                    password: b"fallback".to_vec(),
                }
            })
        });
        assert!(h.agree_same_password(b"correct horse").unwrap_or(false));
        assert!(!h.agree_same_password(b"wrong").unwrap_or(true));
    }

    #[test]
    fn pinned_transport_rejects_unknown_key() {
        let t = PinnedTransport::new([1u8; 32]);
        assert!(t.verify_peer(&[1u8; 32]).is_ok());
        assert!(t.verify_peer(&[2u8; 32]).is_err());
        assert!(t.connect().is_err());
    }

    #[test]
    fn rate_limiter_counts_an_address_over_ports_and_transports() {
        let r = LoginRateLimiter::new(3, 60);
        assert!(r.begin("10.0.0.9:50001"));
        assert!(r.begin("10.0.0.9:50002"));
        assert!(r.begin("quic:10.0.0.9:50003"));
        assert!(!r.begin("10.0.0.9:50004"));
        assert!(!r.begin("quic:[::ffff:10.0.0.9]:50005"));
        // Somebody else is not affected, and a right password clears the count.
        assert!(r.begin("10.0.0.10:50001"));
        r.record_success("10.0.0.9:50006");
        assert!(r.begin("10.0.0.9:50007"));
    }

    #[test]
    fn rate_limiter_treats_an_ipv6_network_as_one_peer() {
        let r = LoginRateLimiter::new(2, 60);
        assert!(r.begin("[2001:db8:1:2::1]:1"));
        assert!(r.begin("[2001:db8:1:2::2]:1"));
        assert!(!r.begin("[2001:db8:1:2:ffff::3]:1"));
        assert!(r.begin("[2001:db8:1:3::1]:1"));
    }

    #[test]
    fn rate_limiter_has_an_overall_limit() {
        let r = LoginRateLimiter::new(2, 60);
        for i in 0..12 {
            assert!(r.begin(&format!("10.0.1.{i}:1")));
        }
        assert!(!r.begin("10.0.1.200:1"));
    }

    #[test]
    fn rate_limiter_opens_again_after_the_window() {
        let r = LoginRateLimiter::new(1, 60);
        let t0 = Instant::now();
        assert!(r.begin_at("10.0.0.9:1", t0));
        assert!(!r.begin_at("10.0.0.9:2", t0 + Duration::from_secs(59)));
        assert!(r.begin_at("10.0.0.9:3", t0 + Duration::from_secs(60)));
    }

    #[test]
    fn identity_file_is_reused_and_never_replaced_when_damaged() {
        let dir = std::env::temp_dir().join(format!("tether-devid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("host_identity.key");
        let first = load_or_create_identity(&path).map(|(k, fresh)| (k.to_bytes(), fresh));
        let again = load_or_create_identity(&path).map(|(k, fresh)| (k.to_bytes(), fresh));
        assert!(matches!((&first, &again), (Ok((a, true)), Ok((b, false))) if a == b));
        assert!(std::fs::write(&path, b"short").is_ok());
        assert!(load_or_create_identity(&path).is_err());
        assert!(std::fs::read(&path).is_ok_and(|b| b == b"short"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn programs_starting_together_agree_on_one_identity() {
        let dir = std::env::temp_dir().join(format!("tether-devrace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("host_identity.key");
        let all: Vec<_> = (0..8)
            .map(|_| {
                let p = path.clone();
                std::thread::spawn(move || load_or_create_identity(&p).map(|(k, _)| k.to_bytes()))
            })
            .collect();
        let keys: Vec<_> = all
            .into_iter()
            .filter_map(|t| t.join().ok().and_then(|r| r.ok()))
            .collect();
        assert_eq!(keys.len(), 8);
        assert!(keys.iter().all(|k| *k == keys[0]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
