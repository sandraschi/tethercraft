//! Pure-Rust RFC 6238 TOTP (2FA) with RFC 4226 HMAC-SHA1 and Base32 encoding.
//!
//! Zero external crates: compatible with Apple Passwords, 1Password, Bitwarden,
//! and Google Authenticator (6-digit codes, 30-second step, SHA-1).

use tethercraft_core::TetherError;

/// Standard TOTP time step in seconds (RFC 6238).
pub const TOTP_STEP_SECS: u64 = 30;

/// Generate a fresh 20-byte (160-bit) random TOTP secret encoded as Base32.
pub fn generate_totp_secret() -> Result<String, TetherError> {
    let mut raw = [0u8; 20];
    getrandom::getrandom(&mut raw)
        .map_err(|e| TetherError::Invalid(format!("totp rng failed: {e}")))?;
    Ok(base32_encode(&raw))
}

/// Build an `otpauth://totp/...` provisioning URI for authenticator apps.
pub fn otpauth_uri(issuer: &str, account: &str, secret_b32: &str) -> String {
    format!(
        "otpauth://totp/{issuer}:{account}?secret={secret_b32}&issuer={issuer}&algorithm=SHA1&digits=6&period={TOTP_STEP_SECS}"
    )
}

/// Compute the 6-digit TOTP code for `secret_raw` at `unix_secs`.
pub fn totp_code_raw(secret_raw: &[u8], unix_secs: u64) -> u32 {
    let counter = unix_secs / TOTP_STEP_SECS;
    hotp_sha1(secret_raw, counter) % 1_000_000
}

/// Compute the 6-digit zero-padded TOTP code for a Base32 secret at `unix_secs`.
pub fn totp_code(secret_b32: &str, unix_secs: u64) -> Result<String, TetherError> {
    let raw = base32_decode(secret_b32)?;
    Ok(format!("{:06}", totp_code_raw(&raw, unix_secs)))
}

/// Verify a 6-digit TOTP code against a Base32 secret with +/- 1 step (30 s) clock skew.
pub fn verify_totp(secret_b32: &str, code: &str, unix_secs: u64) -> Result<bool, TetherError> {
    let cleaned = code.trim();
    if cleaned.len() != 6 || !cleaned.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(false);
    }
    let want: u32 = cleaned
        .parse()
        .map_err(|_| TetherError::Invalid("bad totp code".to_string()))?;
    let raw = base32_decode(secret_b32)?;
    let step = unix_secs / TOTP_STEP_SECS;
    for delta in [-1i64, 0, 1] {
        let Some(c) = step.checked_add_signed(delta) else {
            continue;
        };
        if hotp_sha1(&raw, c) % 1_000_000 == want {
            return Ok(true);
        }
    }
    Ok(false)
}

fn hotp_sha1(secret: &[u8], counter: u64) -> u32 {
    let mac = hmac_sha1(secret, &counter.to_be_bytes());
    let offset = (mac[19] & 0x0f) as usize;
    ((u32::from(mac[offset] & 0x7f)) << 24)
        | ((u32::from(mac[offset + 1])) << 16)
        | ((u32::from(mac[offset + 2])) << 8)
        | u32::from(mac[offset + 3])
}

fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let h = sha1(key);
        k_block[..20].copy_from_slice(&h);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Vec::with_capacity(64 + msg.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(msg);
    let inner_hash = sha1(&inner);

    let mut outer = [0u8; 84];
    outer[..64].copy_from_slice(&opad);
    outer[64..84].copy_from_slice(&inner_hash);
    sha1(&outer)
}

/// Minimal RFC 3174 SHA-1 used exclusively for RFC 6238 HMAC-SHA1 TOTP.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC_u32),
                _ => (b ^ c ^ d, 0xCA62_C1D6_u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

pub fn base32_encode(data: &[u8]) -> String {
    const ALPHA: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::with_capacity(data.len().div_ceil(5) * 8);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for &b in data {
        buf = (buf << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHA[((buf >> bits) & 0x1f) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHA[((buf << (5 - bits)) & 0x1f) as usize] as char);
    }
    out
}

pub fn base32_decode(s: &str) -> Result<Vec<u8>, TetherError> {
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for ch in s.bytes() {
        if ch.is_ascii_whitespace() || ch == b'=' || ch == b'-' {
            continue;
        }
        let val = match ch.to_ascii_uppercase() {
            b'A'..=b'Z' => ch.to_ascii_uppercase() - b'A',
            b'2'..=b'7' => ch - b'2' + 26,
            _ => {
                return Err(TetherError::Invalid(format!(
                    "invalid Base32 character '{}'",
                    ch as char
                )));
            }
        };
        buf = (buf << 5) | u32::from(val);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    if out.is_empty() {
        return Err(TetherError::Invalid("empty TOTP secret".to_string()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6238_sha1_test_vectors() -> Result<(), TetherError> {
        // RFC 6238 Appendix B SHA-1 test secret: ASCII "12345678901234567890"
        let secret_b32 = base32_encode(b"12345678901234567890");
        assert_eq!(totp_code(&secret_b32, 59)?, "287082");
        assert_eq!(totp_code(&secret_b32, 1_111_111_109)?, "081804");
        assert_eq!(totp_code(&secret_b32, 1_234_567_890)?, "005924");
        assert!(verify_totp(&secret_b32, "287082", 59)?);
        // Adjacent 30s step accepted for clock skew; far step rejected.
        assert!(verify_totp(&secret_b32, "287082", 89)?);
        assert!(!verify_totp(&secret_b32, "000000", 59)?);
        Ok(())
    }

    #[test]
    fn generate_and_uri() -> Result<(), TetherError> {
        let sec = generate_totp_secret()?;
        let uri = otpauth_uri("TetherCraft", "goliath", &sec);
        assert!(uri.starts_with("otpauth://totp/TetherCraft:goliath?secret="));
        let code = totp_code(&sec, 1_700_000_000)?;
        assert_eq!(code.len(), 6);
        assert!(verify_totp(&sec, &code, 1_700_000_000)?);
        Ok(())
    }
}
