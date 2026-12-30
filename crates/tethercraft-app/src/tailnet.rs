//! Tailnet discovery: enumerate Tailscale peers and probe for a TetherCraft
//! listener. Read-only, no sessions, no handshakes.
//!
//! A port that answers is reported as "open", never as "TetherCraft verified":
//! only a real handshake proves identity. The probe exists so a dashboard can
//! show install status without creating audit noise on every machine.

use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use tethercraft_core::TetherError;

/// One row of the tailnet table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TailPeer {
    pub host: String,
    pub dns_name: String,
    pub ip: String,
    pub online: bool,
    pub os: String,
    /// `open`, `closed`, `offline`, or `unknown`.
    pub tethercraft: String,
}

/// Parse `tailscale status --json`. Tolerant on purpose: the CLI's JSON is not
/// a stable contract, so missing fields degrade instead of failing.
pub fn parse_status(json: &str) -> Result<Vec<TailPeer>, TetherError> {
    let v: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| TetherError::Invalid(format!("tailscale status json: {e}")))?;
    let mut out = Vec::new();
    let peers = v
        .get("Peers")
        .or_else(|| v.get("Peer"))
        .and_then(|p| p.as_object());
    if let Some(peers) = peers {
        for (_id, p) in peers {
            let host = p
                .get("HostName")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let dns_name = p
                .get("DNSName")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim_end_matches('.')
                .to_string();
            let ip = p
                .get("TailscaleIPs")
                .and_then(|x| x.as_array())
                .and_then(|a| a.first())
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if ip.is_empty() && host.is_empty() {
                continue;
            }
            // Tailscale's own funnel ingress nodes show up as peers on some
            // versions; they are infrastructure, not machines.
            if host.eq_ignore_ascii_case("funnel-ingress-node") {
                continue;
            }
            let online = p.get("Online").and_then(|x| x.as_bool()).unwrap_or(false);
            let os = p
                .get("OS")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            out.push(TailPeer {
                host,
                dns_name,
                ip,
                online,
                os,
                tethercraft: if online {
                    "unknown".to_string()
                } else {
                    "offline".to_string()
                },
            });
        }
    }
    out.sort_by(|a, b| a.host.cmp(&b.host));
    Ok(out)
}

/// True when something accepts a TCP connection at `addr` within `timeout`.
/// Deliberately does not handshake: no session, no audit entry, no identity
/// claim. `None` means timeout or unresolvable (state unknown, not proof).
pub fn probe_port(addr: &str, timeout: Duration) -> Option<bool> {
    let addrs = addr.to_socket_addrs().ok()?;
    for a in addrs {
        match TcpStream::connect_timeout(&a, timeout) {
            Ok(_) => return Some(true),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => continue,
            // Refused, unreachable, or reset: nothing is serving there.
            Err(_) => return Some(false),
        }
    }
    None
}

/// Fill `tethercraft` for every online peer: `open`, `closed`, or `timeout`.
/// Offline peers keep `offline`.
pub fn probe_peers(peers: &mut [TailPeer], port: u16, timeout: Duration) {
    for p in peers.iter_mut() {
        if !p.online {
            p.tethercraft = "offline".to_string();
            continue;
        }
        let addr = format!("{}:{}", p.ip, port);
        p.tethercraft = match probe_port(&addr, timeout) {
            Some(true) => "open".to_string(),
            Some(false) => "closed".to_string(),
            None => "timeout".to_string(),
        };
    }
}

/// Run `tailscale status --json`, parse, and probe. Blocking: call from a
/// background thread in the GUI. Returns the CLI's stderr text on failure.
pub fn scan(port: u16, timeout: Duration) -> Result<Vec<TailPeer>, TetherError> {
    let out = tethercraft_host::console::quiet_command(crate::tailscale_bin())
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
    let mut peers = parse_status(&String::from_utf8_lossy(&out.stdout))?;
    probe_peers(&mut peers, port, timeout);
    Ok(peers)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "Self": {"HostName": "goliath"},
      "Peers": {
        "n1": {"HostName": "win11-vm", "DNSName": "win11-vm.tail.ts.net.",
               "TailscaleIPs": ["100.101.102.103"], "Online": true, "OS": "windows"},
        "n2": {"HostName": "linux-probe", "DNSName": "linux-probe.tail.ts.net.",
               "TailscaleIPs": ["100.101.102.104"], "Online": false, "OS": "linux"},
        "n3": {"HostName": "no-ip"},
        "n4": {"HostName": "funnel-ingress-node", "TailscaleIPs": ["fd7a::1"], "Online": true}
      }
    }"#;

    #[test]
    fn parses_peers_and_sorts() {
        let peers = parse_status(SAMPLE).unwrap_or_default();
        assert_eq!(peers.len(), 3);
        assert_eq!(peers[0].host, "linux-probe");
        assert_eq!(peers[1].host, "no-ip");
        assert_eq!(peers[2].host, "win11-vm");
        assert_eq!(peers[2].ip, "100.101.102.103");
        assert_eq!(peers[2].tethercraft, "unknown");
        assert_eq!(peers[0].tethercraft, "offline");
        assert_eq!(peers[2].dns_name, "win11-vm.tail.ts.net");
    }

    #[test]
    fn parses_singular_peer_key_too() {
        // Older/CLI-version shape uses "Peer" instead of "Peers".
        let sample =
            r#"{"Peer": {"n1": {"HostName": "a", "TailscaleIPs": ["100.0.0.1"], "Online": true}}}"#;
        let peers = parse_status(sample).unwrap_or_default();
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].host, "a");
    }

    #[test]
    fn probe_distinguishes_open_and_closed() {
        let listener =
            std::net::TcpListener::bind("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(161));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let open = probe_port(&format!("127.0.0.1:{port}"), Duration::from_millis(500));
        assert_eq!(open, Some(true));
        // A port with nothing bound: Windows may report refused or a silent
        // timeout depending on the firewall; either way it is not "open".
        let _ = &listener;
        drop(listener);
        let closed = probe_port(&format!("127.0.0.1:{port}"), Duration::from_millis(300));
        assert_ne!(closed, Some(true));
    }

    #[test]
    fn probe_peers_skips_offline() {
        let mut peers = vec![TailPeer {
            host: "h".to_string(),
            dns_name: String::new(),
            ip: "127.0.0.1".to_string(),
            online: false,
            os: String::new(),
            tethercraft: "unknown".to_string(),
        }];
        probe_peers(&mut peers, 1, Duration::from_millis(50));
        assert_eq!(peers[0].tethercraft, "offline");
    }
}
