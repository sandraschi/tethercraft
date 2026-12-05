//! Pure-Rust host IP / CIDR allowlist (IPv4 and IPv6).
//!
//! Enforced on the host before `SessionStart` when `--allow-ip` rules are
//! configured. Supports exact IPs (`127.0.0.1`, `::1`) and CIDR blocks
//! (`192.168.1.0/24`, `100.64.0.0/10` for Tailscale, `fd00::/8`).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use tethercraft_core::TetherError;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Rule {
    V4 { net: u32, mask: u32 },
    V6 { net: u128, mask: u128 },
}

impl Rule {
    fn parse(spec: &str) -> Result<Self, TetherError> {
        let s = spec.trim();
        if let Some((ip_str, prefix_str)) = s.split_once('/') {
            let ip: IpAddr = ip_str
                .parse()
                .map_err(|_| TetherError::Invalid(format!("invalid allowlist IP '{ip_str}'")))?;
            let prefix: u32 = prefix_str
                .parse()
                .map_err(|_| TetherError::Invalid(format!("invalid CIDR prefix '{prefix_str}'")))?;
            match ip {
                IpAddr::V4(v4) => {
                    if prefix > 32 {
                        return Err(TetherError::Invalid(format!(
                            "IPv4 CIDR prefix /{prefix} > 32"
                        )));
                    }
                    let mask = if prefix == 0 {
                        0
                    } else {
                        u32::MAX.checked_shl(32 - prefix).unwrap_or(0)
                    };
                    Ok(Rule::V4 {
                        net: u32::from(v4) & mask,
                        mask,
                    })
                }
                IpAddr::V6(v6) => {
                    if prefix > 128 {
                        return Err(TetherError::Invalid(format!(
                            "IPv6 CIDR prefix /{prefix} > 128"
                        )));
                    }
                    let mask = if prefix == 0 {
                        0
                    } else {
                        u128::MAX.checked_shl(128 - prefix).unwrap_or(0)
                    };
                    Ok(Rule::V6 {
                        net: u128::from(v6) & mask,
                        mask,
                    })
                }
            }
        } else {
            let ip: IpAddr = s
                .parse()
                .map_err(|_| TetherError::Invalid(format!("invalid allowlist IP '{s}'")))?;
            match ip {
                IpAddr::V4(v4) => Ok(Rule::V4 {
                    net: u32::from(v4),
                    mask: u32::MAX,
                }),
                IpAddr::V6(v6) => Ok(Rule::V6 {
                    net: u128::from(v6),
                    mask: u128::MAX,
                }),
            }
        }
    }

    fn matches(&self, ip: IpAddr) -> bool {
        match (self, ip) {
            (Rule::V4 { net, mask }, IpAddr::V4(v4)) => (u32::from(v4) & *mask) == *net,
            (Rule::V6 { net, mask }, IpAddr::V6(v6)) => (u128::from(v6) & *mask) == *net,
            // Also match IPv4-mapped IPv6 addresses (`::ffff:192.168.1.5`) against IPv4 rules.
            (Rule::V4 { net, mask }, IpAddr::V6(v6)) => v6
                .to_ipv4_mapped()
                .is_some_and(|v4| (u32::from(v4) & *mask) == *net),
            _ => false,
        }
    }
}

/// Parsed IP/CIDR allowlist. An empty allowlist allows all peers.
#[derive(Debug, Clone, Default)]
pub struct IpAllowlist {
    rules: Vec<Rule>,
}

impl IpAllowlist {
    pub fn parse(specs: &[String]) -> Result<Self, TetherError> {
        let mut rules = Vec::with_capacity(specs.len());
        for s in specs {
            if !s.trim().is_empty() {
                rules.push(Rule::parse(s)?);
            }
        }
        Ok(Self { rules })
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn allows_ip(&self, ip: IpAddr) -> bool {
        if self.rules.is_empty() {
            return true;
        }
        self.rules.iter().any(|r| r.matches(ip))
    }

    /// Check a host `peer_label` (`"127.0.0.1:54321"`, `"quic:100.64.0.5:51234"`,
    /// `"[::1]:21120"`, or bare IP). Returns `false` if allowlist is non-empty
    /// and the label cannot be parsed as an allowed IP.
    pub fn allows_peer_label(&self, label: &str) -> bool {
        if self.rules.is_empty() {
            return true;
        }
        let cleaned = label.strip_prefix("quic:").unwrap_or(label).trim();
        if let Ok(sa) = cleaned.parse::<SocketAddr>() {
            return self.allows_ip(sa.ip());
        }
        if let Ok(ip) = cleaned.parse::<IpAddr>() {
            return self.allows_ip(ip);
        }
        false
    }

    pub fn is_loopback_v4(ip: IpAddr) -> bool {
        ip == IpAddr::V4(Ipv4Addr::LOCALHOST) || ip == IpAddr::V6(Ipv6Addr::LOCALHOST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cidr_and_exact_ip_matching() -> Result<(), TetherError> {
        let list = IpAllowlist::parse(&[
            "127.0.0.1".to_string(),
            "192.168.1.0/24".to_string(),
            "100.64.0.0/10".to_string(),
            "fd00::/8".to_string(),
        ])?;
        assert!(list.allows_peer_label("127.0.0.1:54321"));
        assert!(list.allows_peer_label("quic:192.168.1.42:55123"));
        assert!(list.allows_peer_label("100.100.50.1:12345"));
        assert!(list.allows_peer_label("[fd12::1]:21120"));
        assert!(!list.allows_peer_label("192.168.2.1:55123"));
        assert!(!list.allows_peer_label("8.8.8.8:21120"));
        assert!(!list.allows_peer_label("relay"));

        // Empty allowlist permits everything.
        let open = IpAllowlist::parse(&[])?;
        assert!(open.allows_peer_label("8.8.8.8:21120"));
        assert!(IpAllowlist::parse(&["192.168.1.0/33".to_string()]).is_err());
        Ok(())
    }
}
