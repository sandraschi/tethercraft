//! Wake-on-LAN magic packets and zero-config LAN peer discovery (UDP).
//!
//! - `send_wol`: sends a standard 102-byte AMD Magic Packet (`6x 0xFF` + `16x MAC`)
//!   over UDP broadcast (default `255.255.255.255:9`).
//! - `spawn_lan_beacon` / `discover_lan`: lightweight UDP discovery on port `21121`.
//!   Beacons only advertise public identity metadata (`id`, `name`, `port`, `quic`),
//!   never passwords or private keys.

use std::collections::HashSet;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tethercraft_core::TetherError;

/// UDP port for TetherCraft LAN discovery beacons.
pub const DISCOVERY_PORT: u16 = 21121;
const DISCOVER_MAGIC: &[u8] = b"TETHERCRAFT_DISCOVER_V1";

/// Public LAN peer advertisement returned by `discover_lan`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LanPeer {
    pub id: String,
    pub name: String,
    pub port: u16,
    pub quic: bool,
    pub addr: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct BeaconReply {
    id: String,
    name: String,
    port: u16,
    quic: bool,
}

/// Parse a 6-byte MAC address (`AA:BB:CC:DD:EE:FF` or `AA-BB-CC-DD-EE-FF`).
pub fn parse_mac(s: &str) -> Result<[u8; 6], TetherError> {
    let cleaned = s.trim();
    let sep = if cleaned.contains(':') {
        ':'
    } else if cleaned.contains('-') {
        '-'
    } else {
        return Err(TetherError::Invalid(format!(
            "invalid MAC address '{s}' (expected AA:BB:CC:DD:EE:FF)"
        )));
    };
    let parts: Vec<&str> = cleaned.split(sep).collect();
    if parts.len() != 6 {
        return Err(TetherError::Invalid(format!(
            "invalid MAC address '{s}' (expected 6 octets)"
        )));
    }
    let mut mac = [0u8; 6];
    for (i, part) in parts.iter().enumerate() {
        mac[i] = u8::from_str_radix(part, 16)
            .map_err(|_| TetherError::Invalid(format!("bad MAC octet '{part}'")))?;
    }
    Ok(mac)
}

/// Build the 102-byte Wake-on-LAN Magic Packet for `mac`.
pub fn build_wol_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut pkt = [0u8; 102];
    pkt[..6].fill(0xFF);
    for i in 0..16 {
        let start = 6 + i * 6;
        pkt[start..start + 6].copy_from_slice(&mac);
    }
    pkt
}

/// Send a Wake-on-LAN Magic Packet to `broadcast_addr` (e.g. `"255.255.255.255:9"`).
pub fn send_wol(mac: [u8; 6], broadcast_addr: &str) -> Result<(), TetherError> {
    let sock =
        UdpSocket::bind("0.0.0.0:0").map_err(|e| TetherError::Invalid(format!("wol bind: {e}")))?;
    sock.set_broadcast(true)
        .map_err(|e| TetherError::Invalid(format!("wol broadcast: {e}")))?;
    let pkt = build_wol_packet(mac);
    sock.send_to(&pkt, broadcast_addr)
        .map_err(|e| TetherError::Invalid(format!("wol send {broadcast_addr}: {e}")))?;
    Ok(())
}

/// Start a background UDP LAN discovery responder on `0.0.0.0:bind_port`.
/// Returns `Ok(local_addr)` if bound, or `Err` if the port is already occupied.
pub fn spawn_lan_beacon(
    bind_port: u16,
    id: String,
    name: String,
    session_port: u16,
    quic: bool,
    stop: Arc<AtomicBool>,
) -> Result<SocketAddr, TetherError> {
    let sock = UdpSocket::bind(("0.0.0.0", bind_port))
        .map_err(|e| TetherError::Invalid(format!("lan beacon bind: {e}")))?;
    let local = sock
        .local_addr()
        .map_err(|e| TetherError::Invalid(format!("lan beacon addr: {e}")))?;
    let _ = sock.set_read_timeout(Some(Duration::from_millis(300)));
    let reply_bytes = serde_json::to_vec(&BeaconReply {
        id,
        name,
        port: session_port,
        quic,
    })
    .map_err(|e| TetherError::Invalid(format!("lan beacon json: {e}")))?;

    std::thread::spawn(move || {
        let mut buf = [0u8; 128];
        while !stop.load(Ordering::Relaxed) {
            if let Ok((n, from)) = sock.recv_from(&mut buf) {
                if &buf[..n] == DISCOVER_MAGIC {
                    let _ = sock.send_to(&reply_bytes, from);
                }
            }
        }
    });
    Ok(local)
}

/// Broadcast a LAN discovery probe to `target` (normally `"255.255.255.255:21121"`)
/// and collect unique responding TetherCraft hosts within `timeout`.
pub fn discover_lan_at(target: &str, timeout: Duration) -> Result<Vec<LanPeer>, TetherError> {
    let sock = UdpSocket::bind("0.0.0.0:0")
        .map_err(|e| TetherError::Invalid(format!("discover bind: {e}")))?;
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(100)));
    sock.send_to(DISCOVER_MAGIC, target)
        .map_err(|e| TetherError::Invalid(format!("discover send: {e}")))?;

    let deadline = Instant::now() + timeout;
    let mut seen = HashSet::new();
    let mut peers = Vec::new();
    let mut buf = [0u8; 1024];
    while Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, from)) => {
                if let Ok(r) = serde_json::from_slice::<BeaconReply>(&buf[..n]) {
                    let key = format!("{}@{}", r.id, from.ip());
                    if seen.insert(key) {
                        let addr = format!("{}:{}", from.ip(), r.port);
                        peers.push(LanPeer {
                            id: r.id,
                            name: r.name,
                            port: r.port,
                            quic: r.quic,
                            addr,
                        });
                    }
                }
            }
            Err(_) => continue,
        }
    }
    Ok(peers)
}

/// Broadcast on the default LAN discovery port (`255.255.255.255:21121`).
pub fn discover_lan(timeout: Duration) -> Result<Vec<LanPeer>, TetherError> {
    discover_lan_at(&format!("255.255.255.255:{DISCOVERY_PORT}"), timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wol_mac_parse_and_magic_packet() -> Result<(), TetherError> {
        let m1 = parse_mac("AA:BB:CC:DD:EE:FF")?;
        let m2 = parse_mac("aa-bb-cc-dd-ee-ff")?;
        assert_eq!(m1, m2);
        assert_eq!(m1, [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]);
        assert!(parse_mac("bad-mac").is_err());

        let pkt = build_wol_packet(m1);
        assert_eq!(pkt.len(), 102);
        assert_eq!(&pkt[..6], &[0xFF; 6]);
        assert_eq!(&pkt[6..12], &m1);
        assert_eq!(&pkt[96..102], &m1);
        Ok(())
    }

    #[test]
    fn lan_beacon_and_discover_roundtrip() -> Result<(), TetherError> {
        let stop = Arc::new(AtomicBool::new(false));
        let bound = spawn_lan_beacon(
            0,
            "host-abc123".to_string(),
            "Goliath".to_string(),
            21120,
            true,
            stop.clone(),
        )?;
        let target = format!("127.0.0.1:{}", bound.port());
        let found = discover_lan_at(&target, Duration::from_millis(500))?;
        stop.store(true, Ordering::Relaxed);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "host-abc123");
        assert_eq!(found[0].name, "Goliath");
        assert_eq!(found[0].port, 21120);
        assert!(found[0].quic);
        Ok(())
    }
}
