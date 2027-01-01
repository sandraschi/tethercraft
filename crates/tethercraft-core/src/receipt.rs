//! Ed25519-signed, hash-chained session receipts (docs/CONSENT_RECEIPTS_PLAN.md).
//!
//! Every hosted session can emit a self-contained JSON receipt signed with the
//! host's Ed25519 device key. Each `ActionRecord` chains the SHA-256 hash of
//! the previous record so removing, reordering, or altering any action breaks
//! offline verification. Receipts store only metadata and hashes -- never
//! screen pixels or clipboard payloads.

use crate::consent::Grant;
use crate::TetherError;
use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Current signed receipt schema version.
pub const RECEIPT_VERSION: u32 = 1;

/// Genesis hash preceding the first `ActionRecord` in a session.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// One hash-chained action entry inside a session receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionRecord {
    pub at: DateTime<Utc>,
    pub verb: String,
    pub target: String,
    pub result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_label: Option<String>,
    pub prev_hash: String,
    pub hash: String,
}

impl ActionRecord {
    pub fn compute_hash(
        prev_hash: &str,
        at: DateTime<Utc>,
        verb: &str,
        target: &str,
        result: &str,
        grant_label: Option<&str>,
    ) -> String {
        let mut h = Sha256::new();
        h.update(prev_hash.as_bytes());
        h.update(b"|");
        h.update(at.to_rfc3339().as_bytes());
        h.update(b"|");
        h.update(verb.as_bytes());
        h.update(b"|");
        h.update(target.as_bytes());
        h.update(b"|");
        h.update(result.as_bytes());
        h.update(b"|");
        h.update(grant_label.unwrap_or("").as_bytes());
        hex::encode(h.finalize())
    }
}

/// Signable body of a session receipt (everything except `sig`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptBody {
    pub version: u32,
    pub host_id: String,
    pub host_pubkey_hex: String,
    pub controller_id: String,
    pub controller_pubkey_hex: String,
    pub tier: String,
    pub transport: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub ended_reason: String,
    pub grants: Vec<Grant>,
    pub actions: Vec<ActionRecord>,
    pub frames_sent: u64,
    pub bytes_sent: u64,
    pub inputs_applied: u64,
    pub denied: u64,
    pub transcript_hash: String,
}

/// Complete Ed25519-signed session receipt persisted as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    #[serde(flatten)]
    pub body: ReceiptBody,
    /// Hex-encoded 64-byte Ed25519 signature over canonical JSON of `body`.
    pub sig: String,
}

/// Incremental builder used by the host during a live session.
pub struct ReceiptBuilder {
    host_id: String,
    host_pubkey_hex: String,
    controller_id: String,
    controller_pubkey_hex: String,
    tier: String,
    transport: String,
    started_at: DateTime<Utc>,
    grants: Vec<Grant>,
    actions: Vec<ActionRecord>,
    last_hash: String,
}

impl ReceiptBuilder {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        host_id: impl Into<String>,
        host_pubkey_hex: impl Into<String>,
        controller_id: impl Into<String>,
        controller_pubkey_hex: impl Into<String>,
        tier: impl Into<String>,
        transport: impl Into<String>,
        started_at: DateTime<Utc>,
    ) -> Self {
        Self {
            host_id: host_id.into(),
            host_pubkey_hex: host_pubkey_hex.into(),
            controller_id: controller_id.into(),
            controller_pubkey_hex: controller_pubkey_hex.into(),
            tier: tier.into(),
            transport: transport.into(),
            started_at,
            grants: Vec::new(),
            actions: Vec::new(),
            last_hash: GENESIS_HASH.to_string(),
        }
    }

    pub fn set_grants(&mut self, grants: Vec<Grant>) {
        self.grants = grants;
    }

    /// Append one action to the SHA-256 hash chain.
    pub fn record_action(
        &mut self,
        at: DateTime<Utc>,
        verb: impl Into<String>,
        target: impl Into<String>,
        result: impl Into<String>,
        grant_label: Option<String>,
    ) {
        let verb = verb.into();
        let target = target.into();
        let result = result.into();
        let prev_hash = self.last_hash.clone();
        let hash = ActionRecord::compute_hash(
            &prev_hash,
            at,
            &verb,
            &target,
            &result,
            grant_label.as_deref(),
        );
        self.last_hash = hash.clone();
        self.actions.push(ActionRecord {
            at,
            verb,
            target,
            result,
            grant_label,
            prev_hash,
            hash,
        });
    }

    /// Seal the receipt and sign it with the host's Ed25519 signing key.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_and_sign(
        self,
        ended_at: DateTime<Utc>,
        ended_reason: impl Into<String>,
        frames_sent: u64,
        bytes_sent: u64,
        inputs_applied: u64,
        denied: u64,
        signing_key: &SigningKey,
    ) -> Result<Receipt, TetherError> {
        let body = ReceiptBody {
            version: RECEIPT_VERSION,
            host_id: self.host_id,
            host_pubkey_hex: self.host_pubkey_hex,
            controller_id: self.controller_id,
            controller_pubkey_hex: self.controller_pubkey_hex,
            tier: self.tier,
            transport: self.transport,
            started_at: self.started_at,
            ended_at,
            ended_reason: ended_reason.into(),
            grants: self.grants,
            actions: self.actions,
            frames_sent,
            bytes_sent,
            inputs_applied,
            denied,
            transcript_hash: self.last_hash,
        };
        let bytes = canonical_body_bytes(&body)?;
        let sig: Signature = signing_key.sign(&bytes);
        Ok(Receipt {
            body,
            sig: hex::encode(sig.to_bytes()),
        })
    }
}

fn canonical_body_bytes(body: &ReceiptBody) -> Result<Vec<u8>, TetherError> {
    let mut payload = b"tethercraft-receipt-v1\n".to_vec();
    let json = serde_json::to_vec(body)
        .map_err(|e| TetherError::Invalid(format!("serialize receipt body: {e}")))?;
    payload.extend_from_slice(&json);
    Ok(payload)
}

/// Offline verification: replays the SHA-256 action hash chain and checks the
/// Ed25519 signature against `receipt.body.host_pubkey_hex` (and `expected_host_key`
/// when provided).
pub fn verify_receipt(
    receipt: &Receipt,
    expected_host_key_hex: Option<&str>,
) -> Result<(), TetherError> {
    if receipt.body.version != RECEIPT_VERSION {
        return Err(TetherError::Invalid(format!(
            "unsupported receipt version {}",
            receipt.body.version
        )));
    }
    if let Some(expected) = expected_host_key_hex {
        if !expected
            .trim()
            .eq_ignore_ascii_case(receipt.body.host_pubkey_hex.trim())
        {
            return Err(TetherError::Denied(
                "receipt host key does not match expected host key".to_string(),
            ));
        }
    }

    // 1. Replay hash chain from genesis.
    let mut prev = GENESIS_HASH.to_string();
    for (idx, act) in receipt.body.actions.iter().enumerate() {
        if act.prev_hash != prev {
            return Err(TetherError::Denied(format!(
                "action chain broken at index {idx}: prev_hash mismatch"
            )));
        }
        let expected_hash = ActionRecord::compute_hash(
            &act.prev_hash,
            act.at,
            &act.verb,
            &act.target,
            &act.result,
            act.grant_label.as_deref(),
        );
        if act.hash != expected_hash {
            return Err(TetherError::Denied(format!(
                "action hash mismatch at index {idx}"
            )));
        }
        prev = act.hash.clone();
    }
    if receipt.body.transcript_hash != prev {
        return Err(TetherError::Denied(
            "transcript_hash does not match final action hash".to_string(),
        ));
    }

    // 2. Verify Ed25519 signature.
    let pk_bytes = hex::decode(receipt.body.host_pubkey_hex.trim())
        .map_err(|e| TetherError::Invalid(format!("host_pubkey_hex: {e}")))?;
    let pk_arr: [u8; 32] = pk_bytes
        .try_into()
        .map_err(|_| TetherError::Invalid("host_pubkey_hex must be 32 bytes".to_string()))?;
    let vk = VerifyingKey::from_bytes(&pk_arr)
        .map_err(|e| TetherError::Invalid(format!("invalid host Ed25519 key: {e}")))?;

    let sig_bytes = hex::decode(receipt.sig.trim())
        .map_err(|e| TetherError::Invalid(format!("sig hex: {e}")))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| TetherError::Invalid("sig must be 64 bytes".to_string()))?;
    let sig = Signature::from_bytes(&sig_arr);

    let msg = canonical_body_bytes(&receipt.body)?;
    vk.verify(&msg, &sig)
        .map_err(|_| TetherError::Denied("Ed25519 receipt signature invalid".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::consent::{Cap, GrantSet};
    use crate::PeerTier;

    fn test_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    #[test]
    fn signed_receipt_verifies_and_detects_tampering() {
        let sk = test_key(7);
        let host_pub = hex::encode(sk.verifying_key().to_bytes());
        let now = Utc::now();
        let gs = GrantSet::for_tier(PeerTier::TrustedHelper, &[Cap::View, Cap::FileRead], now);

        let mut b = ReceiptBuilder::new(
            "host-1",
            &host_pub,
            "ctrl-1",
            "aa".repeat(32),
            "trusted_helper",
            "quic",
            now,
        );
        b.set_grants(gs.snapshot());
        b.record_action(
            now,
            "file_list",
            "docs",
            "ok",
            Some("session-initial(trusted_helper)".to_string()),
        );
        b.record_action(
            now,
            "file_get",
            "docs/report.pdf",
            "ok",
            Some("session-initial(trusted_helper)".to_string()),
        );

        let signed = b.finish_and_sign(now, "eof", 120, 48_000, 14, 1, &sk);
        assert!(signed.is_ok());
        let Ok(receipt) = signed else {
            return;
        };

        assert!(verify_receipt(&receipt, Some(&host_pub)).is_ok());

        // Wrong expected host key fails.
        let other_pub = hex::encode(test_key(9).verifying_key().to_bytes());
        assert!(verify_receipt(&receipt, Some(&other_pub)).is_err());

        // Tampering with a counter breaks the signature.
        let mut bad_counter = receipt.clone();
        bad_counter.body.denied = 0;
        assert!(verify_receipt(&bad_counter, None).is_err());

        // Deleting an action breaks the hash chain.
        let mut deleted = receipt.clone();
        deleted.body.actions.remove(0);
        assert!(verify_receipt(&deleted, None).is_err());

        // Mutating an action target breaks the hash chain.
        let mut mutated = receipt.clone();
        mutated.body.actions[0].target = "secrets".to_string();
        assert!(verify_receipt(&mutated, None).is_err());
    }
}
