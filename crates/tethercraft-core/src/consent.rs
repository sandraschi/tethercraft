//! Per-capability consent grants (docs/CONSENT_RECEIPTS_PLAN.md).
//!
//! Pure policy model: every session starts with the intersection of the host's
//! tier policy and requested capabilities (R2: strangers only ever get `View`).
//! Escalations add time-bounded or one-shot `Grant` records; missing or
//! expired capabilities fail closed naming the exact missing `Cap`.

use crate::{PeerTier, Permission};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Fine-grained session capability checked by the host policy gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cap {
    View,
    Input,
    Clipboard,
    FileRead,
    FileWrite,
    Exec,
    Power,
    Tunnel,
    Terminal,
}

impl Cap {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Input => "input",
            Self::Clipboard => "clipboard",
            Self::FileRead => "file_read",
            Self::FileWrite => "file_write",
            Self::Exec => "exec",
            Self::Power => "power",
            Self::Tunnel => "tunnel",
            Self::Terminal => "terminal",
        }
    }

    /// Map a coarse `Permission` to the capabilities it authorizes.
    pub fn from_permission(p: Permission) -> &'static [Cap] {
        match p {
            Permission::Keyboard | Permission::Touch => &[Cap::Input],
            Permission::Clipboard => &[Cap::Clipboard],
            Permission::File => &[Cap::FileRead, Cap::FileWrite],
            Permission::Terminal => &[Cap::Terminal, Cap::Exec],
            Permission::Tunnel => &[Cap::Tunnel],
            Permission::Restart => &[Cap::Power],
            _ => &[],
        }
    }
}

/// One time-bounded or one-shot consent grant issued by the host user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub caps: Vec<Cap>,
    pub granted_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
    pub one_shot: bool,
    pub label: String,
    #[serde(default)]
    pub consumed: bool,
}

impl Grant {
    pub fn is_active(&self, cap: Cap, now: DateTime<Utc>) -> bool {
        if self.consumed {
            return false;
        }
        if let Some(exp) = self.expires_at {
            if now >= exp {
                return false;
            }
        }
        self.caps.contains(&cap)
    }
}

/// Effective grants accumulated during one session.
#[derive(Debug, Clone, Default)]
pub struct GrantSet {
    grants: Vec<Grant>,
}

impl GrantSet {
    /// Initial session grants intersected with the peer's R2 trust tier.
    /// A `Stranger` always starts with `[Cap::View]` only, regardless of
    /// what the controller or host flags requested.
    pub fn for_tier(tier: PeerTier, requested: &[Cap], now: DateTime<Utc>) -> Self {
        let mut caps = vec![Cap::View];
        if tier != PeerTier::Stranger {
            for &c in requested {
                if !caps.contains(&c) {
                    caps.push(c);
                }
            }
        }
        let initial = Grant {
            caps,
            granted_at: now,
            expires_at: None,
            one_shot: false,
            label: format!("session-initial({})", tier.as_str()),
            consumed: false,
        };
        Self {
            grants: vec![initial],
        }
    }

    /// Build initial grants from the host's `Permission` slice.
    pub fn from_permissions(tier: PeerTier, perms: &[Permission], now: DateTime<Utc>) -> Self {
        let mut caps = Vec::new();
        for &p in perms {
            for &c in Cap::from_permission(p) {
                if !caps.contains(&c) {
                    caps.push(c);
                }
            }
        }
        Self::for_tier(tier, &caps, now)
    }

    /// Append a newly approved escalation grant.
    pub fn add(&mut self, grant: Grant) {
        self.grants.push(grant);
    }

    /// Check whether `cap` is currently granted; consumes the first matching
    /// `one_shot` grant if no persistent grant covers it. Returns the authorizing
    /// grant's label on success, or `Err(cap)` when `ConsentRequired`.
    pub fn check_and_consume(&mut self, cap: Cap, now: DateTime<Utc>) -> Result<String, Cap> {
        // Prefer an active persistent grant before consuming a one-shot grant.
        if let Some(g) = self
            .grants
            .iter()
            .find(|g| !g.one_shot && g.is_active(cap, now))
        {
            return Ok(g.label.clone());
        }
        if let Some(g) = self
            .grants
            .iter_mut()
            .find(|g| g.one_shot && g.is_active(cap, now))
        {
            g.consumed = true;
            return Ok(g.label.clone());
        }
        Err(cap)
    }

    /// Snapshot of all grants issued in this session (for signed receipts).
    pub fn snapshot(&self) -> Vec<Grant> {
        self.grants.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn stranger_tier_intersects_to_view_only() {
        let now = Utc::now();
        let mut gs = GrantSet::for_tier(
            PeerTier::Stranger,
            &[Cap::View, Cap::Input, Cap::FileWrite, Cap::Exec],
            now,
        );
        assert!(gs.check_and_consume(Cap::View, now).is_ok());
        assert_eq!(gs.check_and_consume(Cap::Input, now), Err(Cap::Input));
        assert_eq!(
            gs.check_and_consume(Cap::FileWrite, now),
            Err(Cap::FileWrite)
        );
        assert_eq!(gs.check_and_consume(Cap::Exec, now), Err(Cap::Exec));
    }

    #[test]
    fn expiry_and_one_shot_grants_enforce_strictly() {
        let now = Utc::now();
        let mut gs = GrantSet::for_tier(PeerTier::Stranger, &[], now);

        // Add a one-shot Exec grant expiring in 60 s.
        gs.add(Grant {
            caps: vec![Cap::Exec],
            granted_at: now,
            expires_at: Some(now + Duration::seconds(60)),
            one_shot: true,
            label: "fix printer".to_string(),
            consumed: false,
        });
        assert_eq!(
            gs.check_and_consume(Cap::Exec, now + Duration::seconds(10)),
            Ok("fix printer".to_string())
        );
        // Second use must fail: one-shot was consumed.
        assert_eq!(
            gs.check_and_consume(Cap::Exec, now + Duration::seconds(11)),
            Err(Cap::Exec)
        );

        // Add a time-bounded FileRead grant and verify expiry.
        gs.add(Grant {
            caps: vec![Cap::FileRead],
            granted_at: now,
            expires_at: Some(now + Duration::seconds(30)),
            one_shot: false,
            label: "inspect logs".to_string(),
            consumed: false,
        });
        assert!(gs
            .check_and_consume(Cap::FileRead, now + Duration::seconds(29))
            .is_ok());
        assert_eq!(
            gs.check_and_consume(Cap::FileRead, now + Duration::seconds(30)),
            Err(Cap::FileRead)
        );
    }
}
