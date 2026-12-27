//! SQLite store: address book, settings, audit log.

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tethercraft_core::{AuditEvent, TetherError};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerRow {
    pub peer_id: String,
    pub alias: Option<String>,
    pub pubkey_hex: String,
    pub tier: String,
    pub addr: Option<String>,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub favorite: bool,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open_in_memory() -> Result<Self, TetherError> {
        let conn =
            Connection::open_in_memory().map_err(|e| TetherError::Storage(format!("open: {e}")))?;
        let s = Self { conn };
        s.init()?;
        Ok(s)
    }

    pub fn open_file(path: &str) -> Result<Self, TetherError> {
        let conn =
            Connection::open(path).map_err(|e| TetherError::Storage(format!("open: {e}")))?;
        let s = Self { conn };
        s.init()?;
        Ok(s)
    }

    fn init(&self) -> Result<(), TetherError> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS peers(
                    peer_id TEXT PRIMARY KEY,
                    alias TEXT,
                    pubkey_hex TEXT NOT NULL,
                    tier TEXT NOT NULL DEFAULT 'stranger'
                );
                CREATE TABLE IF NOT EXISTS audit(
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    ts TEXT NOT NULL,
                    peer_id TEXT NOT NULL,
                    action TEXT NOT NULL,
                    result TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS blocked(
                    peer_id TEXT PRIMARY KEY,
                    reason TEXT NOT NULL,
                    at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS promotion_pending(
                    peer_id TEXT PRIMARY KEY,
                    started_at TEXT NOT NULL
                );",
            )
            .map_err(|e| TetherError::Storage(format!("init: {e}")))?;
        // Best-effort migrations for stores created before addr/tags/favorite columns.
        let _ = self
            .conn
            .execute("ALTER TABLE peers ADD COLUMN addr TEXT", []);
        let _ = self.conn.execute(
            "ALTER TABLE peers ADD COLUMN tags TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = self.conn.execute(
            "ALTER TABLE peers ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0",
            [],
        );
        Ok(())
    }

    pub fn add_peer(
        &self,
        peer_id: &str,
        alias: Option<&str>,
        pubkey_hex: &str,
        addr: Option<&str>,
    ) -> Result<(), TetherError> {
        if peer_id.is_empty() {
            return Err(TetherError::Invalid("peer id required".to_string()));
        }
        // pubkey_hex may be empty: a keyless `book add` defers to TOFU on
        // first contact, which fills it in and warns loudly.
        // Security: if a peer_id already exists with a different non-empty key,
        // demote to 'stranger' and drop any pending R3 promotion so replacing a
        // key can never inherit an existing trusted tier.
        let existing_key: Option<String> = self
            .conn
            .query_row(
                "SELECT pubkey_hex FROM peers WHERE peer_id=?1",
                params![peer_id],
                |r| r.get(0),
            )
            .ok();
        let key_changed = matches!(
            existing_key.as_deref(),
            Some(old) if !old.is_empty() && !old.eq_ignore_ascii_case(pubkey_hex)
        );
        self.conn
            .execute(
                "INSERT INTO peers(peer_id, alias, pubkey_hex, tier, addr)
                 VALUES(?1, ?2, ?3, 'stranger', ?4)
                 ON CONFLICT(peer_id) DO UPDATE SET
                   alias=excluded.alias,
                   pubkey_hex=excluded.pubkey_hex,
                   addr=excluded.addr,
                   tier=CASE
                     WHEN peers.pubkey_hex != '' AND lower(peers.pubkey_hex) != lower(excluded.pubkey_hex)
                     THEN 'stranger'
                     ELSE peers.tier
                   END",
                params![peer_id, alias, pubkey_hex, addr],
            )
            .map_err(|e| TetherError::Storage(format!("add_peer: {e}")))?;
        if key_changed {
            let _ = self.clear_promotion(peer_id);
        }
        Ok(())
    }

    /// Record an unknown incoming peer on first contact without ever
    /// overwriting an existing peer row (key, alias, address, or trust tier).
    /// Returns `Ok(true)` if a new stranger row was inserted, `Ok(false)` if
    /// `peer_id` already existed (collision).
    pub fn record_first_contact(
        &self,
        peer_id: &str,
        pubkey_hex: &str,
    ) -> Result<bool, TetherError> {
        if peer_id.is_empty() {
            return Err(TetherError::Invalid("peer id required".to_string()));
        }
        let n = self
            .conn
            .execute(
                "INSERT OR IGNORE INTO peers(peer_id, alias, pubkey_hex, tier, addr)
                 VALUES(?1, NULL, ?2, 'stranger', NULL)",
                params![peer_id, pubkey_hex],
            )
            .map_err(|e| TetherError::Storage(format!("record_first_contact: {e}")))?;
        Ok(n > 0)
    }

    pub fn set_peer_favorite(&self, peer_id: &str, favorite: bool) -> Result<(), TetherError> {
        let changed = self
            .conn
            .execute(
                "UPDATE peers SET favorite=?1 WHERE peer_id=?2",
                params![i32::from(favorite), peer_id],
            )
            .map_err(|e| TetherError::Storage(format!("set_peer_favorite: {e}")))?;
        if changed == 0 {
            return Err(TetherError::Invalid(format!("peer not found: {peer_id}")));
        }
        Ok(())
    }

    pub fn set_peer_tags(&self, peer_id: &str, tags: &str) -> Result<(), TetherError> {
        let cleaned: String = tags
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let changed = self
            .conn
            .execute(
                "UPDATE peers SET tags=?1 WHERE peer_id=?2",
                params![cleaned, peer_id],
            )
            .map_err(|e| TetherError::Storage(format!("set_peer_tags: {e}")))?;
        if changed == 0 {
            return Err(TetherError::Invalid(format!("peer not found: {peer_id}")));
        }
        Ok(())
    }

    pub fn list_peers(&self) -> Result<Vec<PeerRow>, TetherError> {
        let mut stmt = self
            .conn
            .prepare("SELECT peer_id, alias, pubkey_hex, tier, addr, tags, favorite FROM peers ORDER BY favorite DESC, peer_id")
            .map_err(|e| TetherError::Storage(format!("list: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(PeerRow {
                    peer_id: r.get(0)?,
                    alias: r.get(1)?,
                    pubkey_hex: r.get(2)?,
                    tier: r.get(3)?,
                    addr: r.get(4)?,
                    tags: r.get::<_, String>(5).unwrap_or_default(),
                    favorite: r.get::<_, i32>(6).unwrap_or(0) != 0,
                })
            })
            .map_err(|e| TetherError::Storage(format!("list: {e}")))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| TetherError::Storage(format!("row: {e}")))?);
        }
        Ok(out)
    }

    /// Find a peer by its device key hex (TOFU lookup on session start).
    pub fn find_by_key(&self, key_hex: &str) -> Result<Option<PeerRow>, TetherError> {
        let mut stmt = self
            .conn
            .prepare("SELECT peer_id, alias, pubkey_hex, tier, addr, tags, favorite FROM peers WHERE pubkey_hex=?1")
            .map_err(|e| TetherError::Storage(format!("find: {e}")))?;
        let mut rows = stmt
            .query_map(params![key_hex], |r| {
                Ok(PeerRow {
                    peer_id: r.get(0)?,
                    alias: r.get(1)?,
                    pubkey_hex: r.get(2)?,
                    tier: r.get(3)?,
                    addr: r.get(4)?,
                    tags: r.get::<_, String>(5).unwrap_or_default(),
                    favorite: r.get::<_, i32>(6).unwrap_or(0) != 0,
                })
            })
            .map_err(|e| TetherError::Storage(format!("find: {e}")))?;
        match rows.next() {
            Some(r) => Ok(Some(
                r.map_err(|e| TetherError::Storage(format!("row: {e}")))?,
            )),
            None => Ok(None),
        }
    }

    /// Set (or rotate) the recorded host key. Used for first-contact TOFU
    /// and for explicit re-pinning after out-of-band verification.
    pub fn set_pubkey(&self, peer_id: &str, key_hex: &str) -> Result<(), TetherError> {
        if key_hex.trim().len() != 64 || !key_hex.trim().chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(TetherError::Invalid("key must be 64 hex chars".to_string()));
        }
        let n = self
            .conn
            .execute(
                "UPDATE peers SET pubkey_hex=?1 WHERE peer_id=?2",
                params![key_hex.trim(), peer_id],
            )
            .map_err(|e| TetherError::Storage(format!("key: {e}")))?;
        if n == 0 {
            return Err(TetherError::Invalid(format!("unknown peer {peer_id}")));
        }
        Ok(())
    }

    /// Remove a peer and forget its key. Trust removal is explicit and local.
    pub fn remove_peer(&self, peer_id: &str) -> Result<(), TetherError> {
        let n = self
            .conn
            .execute("DELETE FROM peers WHERE peer_id=?1", params![peer_id])
            .map_err(|e| TetherError::Storage(format!("remove: {e}")))?;
        if n == 0 {
            return Err(TetherError::Invalid(format!("unknown peer {peer_id}")));
        }
        Ok(())
    }

    /// Promote or demote a stored peer. Never called from inside a session;
    /// the CLI owns it, which is the local UI for this milestone.
    pub fn set_tier(&self, peer_id: &str, tier: &str) -> Result<(), TetherError> {
        match tier {
            "stranger" | "trusted_helper" | "managed" => {}
            _ => {
                return Err(TetherError::Invalid(
                    "tier must be stranger, trusted_helper or managed".to_string(),
                ))
            }
        }
        let n = self
            .conn
            .execute(
                "UPDATE peers SET tier=?1 WHERE peer_id=?2",
                params![tier, peer_id],
            )
            .map_err(|e| TetherError::Storage(format!("tier: {e}")))?;
        if n == 0 {
            return Err(TetherError::Invalid(format!("unknown peer {peer_id}")));
        }
        Ok(())
    }

    /// Start (or keep) the R3 cooling period for a stored peer. Returns the
    /// original start time when a promotion is already pending, so repeating
    /// the request can never restart or shorten the clock.
    pub fn begin_promotion(
        &self,
        peer_id: &str,
        now: DateTime<Utc>,
    ) -> Result<DateTime<Utc>, TetherError> {
        let known: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM peers WHERE peer_id=?1",
                params![peer_id],
                |r| r.get(0),
            )
            .map_err(|e| TetherError::Storage(format!("promotion: {e}")))?;
        if known == 0 {
            return Err(TetherError::Invalid(format!("unknown peer {peer_id}")));
        }
        self.conn
            .execute(
                "INSERT OR IGNORE INTO promotion_pending(peer_id, started_at) VALUES(?1, ?2)",
                params![peer_id, now.to_rfc3339()],
            )
            .map_err(|e| TetherError::Storage(format!("promotion: {e}")))?;
        self.promotion_started(peer_id)?
            .ok_or_else(|| TetherError::Storage("promotion row missing".to_string()))
    }

    pub fn promotion_started(&self, peer_id: &str) -> Result<Option<DateTime<Utc>>, TetherError> {
        let mut stmt = self
            .conn
            .prepare("SELECT started_at FROM promotion_pending WHERE peer_id=?1")
            .map_err(|e| TetherError::Storage(format!("promotion: {e}")))?;
        let mut rows = stmt
            .query_map(params![peer_id], |r| r.get::<_, String>(0))
            .map_err(|e| TetherError::Storage(format!("promotion: {e}")))?;
        match rows.next() {
            None => Ok(None),
            Some(row) => {
                let text = row.map_err(|e| TetherError::Storage(format!("promotion: {e}")))?;
                let at = text
                    .parse::<DateTime<Utc>>()
                    .map_err(|e| TetherError::Storage(format!("promotion time: {e}")))?;
                Ok(Some(at))
            }
        }
    }

    pub fn clear_promotion(&self, peer_id: &str) -> Result<(), TetherError> {
        self.conn
            .execute(
                "DELETE FROM promotion_pending WHERE peer_id=?1",
                params![peer_id],
            )
            .map_err(|e| TetherError::Storage(format!("promotion: {e}")))?;
        Ok(())
    }
    pub fn log(&self, ev: &AuditEvent) -> Result<(), TetherError> {
        self.conn
            .execute(
                "INSERT INTO audit(ts, peer_id, action, result) VALUES(?1, ?2, ?3, ?4)",
                params![ev.at.to_rfc3339(), ev.peer_id, ev.action, ev.result],
            )
            .map_err(|e| TetherError::Storage(format!("audit: {e}")))?;
        Ok(())
    }

    /// R6 "This was a scam": block the peer ID so it can never reconnect.
    pub fn block_peer(
        &self,
        peer_id: &str,
        reason: &str,
        now: DateTime<Utc>,
    ) -> Result<(), TetherError> {
        if peer_id.is_empty() {
            return Err(TetherError::Invalid("peer id required".to_string()));
        }
        self.conn
            .execute(
                "INSERT INTO blocked(peer_id, reason, at) VALUES(?1, ?2, ?3)
                 ON CONFLICT(peer_id) DO UPDATE SET reason=excluded.reason, at=excluded.at",
                params![peer_id, reason, now.to_rfc3339()],
            )
            .map_err(|e| TetherError::Storage(format!("block: {e}")))?;
        Ok(())
    }

    pub fn is_blocked(&self, peer_id: &str) -> bool {
        let mut stmt = match self.conn.prepare("SELECT 1 FROM blocked WHERE peer_id=?1") {
            Ok(s) => s,
            Err(_) => return false,
        };
        stmt.exists(params![peer_id]).unwrap_or(false)
    }

    pub fn list_audit(&self, limit: usize) -> Result<Vec<AuditEvent>, TetherError> {
        let mut stmt = self
            .conn
            .prepare("SELECT ts, peer_id, action, result FROM audit ORDER BY id DESC LIMIT ?1")
            .map_err(|e| TetherError::Storage(format!("audit list: {e}")))?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                let ts: String = r.get(0)?;
                Ok((
                    ts,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| TetherError::Storage(format!("audit list: {e}")))?;
        let mut out = Vec::new();
        for r in rows {
            let (ts, peer_id, action, result) =
                r.map_err(|e| TetherError::Storage(format!("row: {e}")))?;
            let at = ts
                .parse::<DateTime<Utc>>()
                .unwrap_or(DateTime::<Utc>::MIN_UTC);
            out.push(AuditEvent {
                at,
                peer_id,
                action,
                result,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peers_and_audit() {
        let opened = Store::open_in_memory();
        assert!(opened.is_ok());
        if let Ok(s) = opened {
            assert!(s
                .add_peer("p1", Some("Office PC"), "ab12", Some("127.0.0.1:21120"))
                .is_ok());
            assert!(s.add_peer("", None, "x", None).is_err());
            assert!(s.add_peer("keyless", None, "", Some("127.0.0.1:9")).is_ok());
            let peers = s.list_peers().unwrap_or_default();
            assert!(peers.len() == 2);
            assert!(peers.iter().all(|p| p.tier == "stranger"));
            let ev = AuditEvent::new(Utc::now(), "p1", "connect", "ok");
            assert!(s.log(&ev).is_ok());
            let log = s.list_audit(10).unwrap_or_default();
            assert!(log.len() == 1);
            // R6 blocklist.
            assert!(!s.is_blocked("x"));
            assert!(s.block_peer("", "scam", Utc::now()).is_err());
            assert!(s
                .block_peer("scammer-1", "tech-support scam", Utc::now())
                .is_ok());
            assert!(s.is_blocked("scammer-1"));
        }
    }

    #[test]
    fn key_lookup_and_trust_changes() {
        let opened = Store::open_in_memory();
        assert!(opened.is_ok());
        if let Ok(s) = opened {
            assert!(s.add_peer("p1", None, "aa", None).is_ok());
            assert!(s.find_by_key("aa").unwrap_or(None).is_some());
            assert!(s.find_by_key("bb").unwrap_or(None).is_none());
            // TOFU key update and tier moves.
            assert!(s.set_pubkey("p1", "bb").is_err());
            assert!(s
                .set_pubkey(
                    "p1",
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                )
                .is_ok());
            let row =
                s.find_by_key("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef");
            assert!(row.unwrap_or(None).is_some());
            assert!(s.set_tier("p1", "family").is_err());
            assert!(s.set_tier("ghost", "trusted_helper").is_err());
            assert!(s.set_tier("p1", "trusted_helper").is_ok());
            let peers = s.list_peers().unwrap_or_default();
            assert!(peers.len() == 1);
            assert!(peers[0].tier == "trusted_helper");
            assert!(s.set_tier("p1", "stranger").is_ok());
            assert!(s.remove_peer("ghost").is_err());
            assert!(s.remove_peer("p1").is_ok());
            assert!(s
                .find_by_key("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
                .unwrap_or(None)
                .is_none());
        }
    }

    #[test]
    fn favorites_and_tags_persist_and_sort_first() {
        let opened = Store::open_in_memory();
        assert!(opened.is_ok());
        if let Ok(s) = opened {
            assert!(s.add_peer("alpha", None, "aa", None).is_ok());
            assert!(s.add_peer("zulu", None, "bb", None).is_ok());
            assert!(s.set_peer_favorite("zulu", true).is_ok());
            assert!(s.set_peer_tags("zulu", " homelab , gpu , ").is_ok());
            let peers = s.list_peers().unwrap_or_default();
            assert_eq!(peers.len(), 2);
            assert_eq!(peers[0].peer_id, "zulu");
            assert!(peers[0].favorite);
            assert_eq!(peers[0].tags, "homelab, gpu");
            assert_eq!(peers[1].peer_id, "alpha");
            assert!(!peers[1].favorite);
        }
    }

    #[test]
    fn add_peer_key_change_drops_trust_and_first_contact_never_overwrites() {
        let opened = Store::open_in_memory();
        assert!(opened.is_ok());
        if let Ok(s) = opened {
            let alice_key = "11".repeat(32);
            let attacker_key = "22".repeat(32);
            assert!(s
                .add_peer("alice", Some("Alice"), &alice_key, Some("10.0.0.2:21120"))
                .is_ok());
            assert!(s.set_tier("alice", "trusted_helper").is_ok());

            // First-contact incoming stranger claiming peer_id "alice" must NOT
            // overwrite Alice's key or touch her trust tier.
            assert_eq!(
                s.record_first_contact("alice", &attacker_key).ok(),
                Some(false)
            );
            let row = s.find_by_key(&alice_key).ok().flatten();
            assert!(row.is_some());
            if let Some(r) = row {
                assert_eq!(r.peer_id, "alice");
                assert_eq!(r.tier, "trusted_helper");
                assert_eq!(r.alias.as_deref(), Some("Alice"));
            }
            assert!(s.find_by_key(&attacker_key).ok().flatten().is_none());

            // A brand-new stranger id is recorded as stranger.
            assert_eq!(
                s.record_first_contact("new-caller", &attacker_key).ok(),
                Some(true)
            );
            let new_row = s.find_by_key(&attacker_key).ok().flatten();
            assert!(new_row.is_some());
            if let Some(r) = new_row {
                assert_eq!(r.peer_id, "new-caller");
                assert_eq!(r.tier, "stranger");
            }

            // Updating alias/addr with the SAME key preserves trust tier.
            assert!(s
                .add_peer(
                    "alice",
                    Some("Alice Laptop"),
                    &alice_key,
                    Some("10.0.0.3:21120")
                )
                .is_ok());
            let same_key_row = s.find_by_key(&alice_key).ok().flatten();
            assert_eq!(
                same_key_row.as_ref().map(|r| r.tier.as_str()),
                Some("trusted_helper")
            );

            // Rotating to a DIFFERENT key via add_peer MUST demote to stranger
            // and clear any pending promotion.
            assert!(s.begin_promotion("alice", Utc::now()).is_ok());
            assert!(s
                .add_peer("alice", Some("Alice"), &attacker_key, None)
                .is_ok());
            let rotated = s.find_by_key(&attacker_key).ok().flatten();
            assert_eq!(rotated.as_ref().map(|r| r.tier.as_str()), Some("stranger"));
            assert!(s.promotion_started("alice").ok().flatten().is_none());
        }
    }
}
