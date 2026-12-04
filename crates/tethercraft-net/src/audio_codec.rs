//! Pure-Rust IMA-ADPCM audio codec for low-latency remote desktop audio.
//!
//! Compresses 16-bit signed LE PCM 4:1 with zero algorithmic lookahead delay
//! and zero C/CMake dependencies. Each packet carries its own per-channel
//! `(predictor: i16, step_index: u8)` header so a dropped QUIC datagram never
//! causes drift on subsequent packets.
//!
//! A 20 ms 48 kHz stereo chunk (3,840 bytes raw PCM16) compresses to 967 bytes,
//! fitting cleanly inside a single 1,200-byte QUIC UDP datagram.

use tethercraft_core::TetherError;

const INDEX_TABLE: [i8; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

const STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

#[derive(Clone, Copy)]
struct ImaState {
    predictor: i32,
    index: usize,
}

impl ImaState {
    fn encode_sample(&mut self, sample: i16) -> u8 {
        let step = STEP_TABLE[self.index];
        let mut diff = i32::from(sample) - self.predictor;
        let mut nibble = 0u8;
        if diff < 0 {
            nibble = 8;
            diff = -diff;
        }
        let mut vpdiff = step >> 3;
        if diff >= step {
            nibble |= 4;
            diff -= step;
            vpdiff += step;
        }
        let step2 = step >> 1;
        if diff >= step2 {
            nibble |= 2;
            diff -= step2;
            vpdiff += step2;
        }
        let step4 = step >> 2;
        if diff >= step4 {
            nibble |= 1;
            vpdiff += step4;
        }
        if (nibble & 8) != 0 {
            self.predictor -= vpdiff;
        } else {
            self.predictor += vpdiff;
        }
        self.predictor = self.predictor.clamp(-32768, 32767);
        let next_idx = self.index as i32 + i32::from(INDEX_TABLE[nibble as usize]);
        self.index = next_idx.clamp(0, 88) as usize;
        nibble
    }

    fn decode_nibble(&mut self, nibble: u8) -> i16 {
        let step = STEP_TABLE[self.index];
        let mut vpdiff = step >> 3;
        if (nibble & 4) != 0 {
            vpdiff += step;
        }
        if (nibble & 2) != 0 {
            vpdiff += step >> 1;
        }
        if (nibble & 1) != 0 {
            vpdiff += step >> 2;
        }
        if (nibble & 8) != 0 {
            self.predictor -= vpdiff;
        } else {
            self.predictor += vpdiff;
        }
        self.predictor = self.predictor.clamp(-32768, 32767);
        let next_idx = self.index as i32 + i32::from(INDEX_TABLE[(nibble & 0x0f) as usize]);
        self.index = next_idx.clamp(0, 88) as usize;
        self.predictor as i16
    }
}

/// Encode interleaved 16-bit signed LE PCM (`channels` = 1 or 2) into a
/// self-contained IMA-ADPCM packet:
/// - `frames: u16 LE` (total sample frames per channel, >= 1)
/// - For each channel `0..channels`: `initial_sample: i16 LE`, `step_index: u8`
/// - Packed 4-bit nibbles (low nibble first, interleaved across channels) for
///   frames `1..frames`.
pub fn encode_ima_adpcm(channels: u8, pcm16_le: &[u8]) -> Result<Vec<u8>, TetherError> {
    if channels == 0 || channels > 2 {
        return Err(TetherError::Invalid("adpcm: bad channel count".to_string()));
    }
    let ch = channels as usize;
    let frame_bytes = ch * 2;
    if pcm16_le.is_empty() || !pcm16_le.len().is_multiple_of(frame_bytes) {
        return Err(TetherError::Invalid("adpcm: unaligned pcm16".to_string()));
    }
    let frames = pcm16_le.len() / frame_bytes;
    if frames > u16::MAX as usize {
        return Err(TetherError::Invalid("adpcm: packet too long".to_string()));
    }

    let rem_nibbles = (frames - 1) * ch;
    let nibble_bytes = rem_nibbles.div_ceil(2);
    let mut out = Vec::with_capacity(2 + ch * 3 + nibble_bytes);
    out.extend_from_slice(&(frames as u16).to_le_bytes());

    let mut states = [ImaState {
        predictor: 0,
        index: 0,
    }; 2];

    // Frame 0 is stored verbatim as the initial predictor for each channel;
    // seed `step_index` from |s1 - s0| so fast transients don't lag at packet start.
    for (c, state) in states.iter_mut().enumerate().take(ch) {
        let off0 = c * 2;
        let s0 = i16::from_le_bytes([pcm16_le[off0], pcm16_le[off0 + 1]]);
        let init_idx = if frames > 1 {
            let off1 = (ch + c) * 2;
            let s1 = i16::from_le_bytes([pcm16_le[off1], pcm16_le[off1 + 1]]);
            let delta = (i32::from(s1) - i32::from(s0)).abs();
            STEP_TABLE.iter().position(|&st| st >= delta).unwrap_or(88)
        } else {
            0
        };
        state.predictor = i32::from(s0);
        state.index = init_idx;
        out.extend_from_slice(&s0.to_le_bytes());
        out.push(init_idx as u8);
    }

    let mut pending_low: Option<u8> = None;
    for f in 1..frames {
        for (c, state) in states.iter_mut().enumerate().take(ch) {
            let off = (f * ch + c) * 2;
            let sample = i16::from_le_bytes([pcm16_le[off], pcm16_le[off + 1]]);
            let nib = state.encode_sample(sample) & 0x0f;
            if let Some(low) = pending_low.take() {
                out.push(low | (nib << 4));
            } else {
                pending_low = Some(nib);
            }
        }
    }
    if let Some(low) = pending_low {
        out.push(low);
    }

    Ok(out)
}

/// Decode a self-contained IMA-ADPCM packet back to interleaved 16-bit LE PCM.
pub fn decode_ima_adpcm(channels: u8, adpcm: &[u8]) -> Result<Vec<u8>, TetherError> {
    if channels == 0 || channels > 2 {
        return Err(TetherError::Invalid("adpcm: bad channel count".to_string()));
    }
    let ch = channels as usize;
    let hdr_len = 2 + ch * 3;
    if adpcm.len() < hdr_len {
        return Err(TetherError::Invalid("adpcm: packet too short".to_string()));
    }
    let frames = u16::from_le_bytes([adpcm[0], adpcm[1]]) as usize;
    if frames == 0 {
        return Err(TetherError::Invalid("adpcm: zero frames".to_string()));
    }
    let rem_nibbles = (frames - 1) * ch;
    let need_nibble_bytes = rem_nibbles.div_ceil(2);
    if adpcm.len() < hdr_len + need_nibble_bytes {
        return Err(TetherError::Invalid("adpcm: truncated payload".to_string()));
    }

    let mut states = [ImaState {
        predictor: 0,
        index: 0,
    }; 2];
    let mut pcm = Vec::with_capacity(frames * ch * 2);

    for (c, state) in states.iter_mut().enumerate().take(ch) {
        let off = 2 + c * 3;
        let s0 = i16::from_le_bytes([adpcm[off], adpcm[off + 1]]);
        let idx = (adpcm[off + 2] as usize).min(88);
        state.predictor = i32::from(s0);
        state.index = idx;
        pcm.extend_from_slice(&s0.to_le_bytes());
    }

    let nibbles = &adpcm[hdr_len..hdr_len + need_nibble_bytes];
    let mut nib_pos = 0usize;
    for _ in 1..frames {
        for state in states.iter_mut().take(ch) {
            let byte = nibbles[nib_pos / 2];
            let nib = if nib_pos.is_multiple_of(2) {
                byte & 0x0f
            } else {
                (byte >> 4) & 0x0f
            };
            nib_pos += 1;
            let sample = state.decode_nibble(nib);
            pcm.extend_from_slice(&sample.to_le_bytes());
        }
    }

    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_20ms_48khz_compresses_under_quic_datagram_mtu() -> Result<(), TetherError> {
        // 20 ms of 48 kHz stereo sine wave (960 frames = 3,840 bytes raw PCM16).
        let frames = 960usize;
        let mut pcm = Vec::with_capacity(frames * 4);
        for i in 0..frames {
            let t = i as f32 / 48_000.0;
            let l = ((t * 440.0 * std::f32::consts::TAU).sin() * 16_000.0) as i16;
            let r = ((t * 880.0 * std::f32::consts::TAU).sin() * 12_000.0) as i16;
            pcm.extend_from_slice(&l.to_le_bytes());
            pcm.extend_from_slice(&r.to_le_bytes());
        }
        let encoded = encode_ima_adpcm(2, &pcm)?;
        // Must fit comfortably inside a 1,200-byte QUIC UDP datagram.
        assert!(encoded.len() < 1000, "encoded len was {}", encoded.len());
        let decoded = decode_ima_adpcm(2, &encoded)?;
        assert_eq!(decoded.len(), pcm.len());

        // Check signal-to-noise ratio is well above 30 dB for a clean sine wave.
        let mut sig_pow = 0.0f64;
        let mut err_pow = 0.0f64;
        for (a, b) in pcm
            .as_chunks::<2>()
            .0
            .iter()
            .zip(decoded.as_chunks::<2>().0.iter())
        {
            let s1 = f64::from(i16::from_le_bytes([a[0], a[1]]));
            let s2 = f64::from(i16::from_le_bytes([b[0], b[1]]));
            sig_pow += s1 * s1;
            err_pow += (s1 - s2) * (s1 - s2);
        }
        let snr_db = 10.0 * (sig_pow / err_pow.max(1.0)).log10();
        assert!(snr_db > 30.0, "SNR too low: {snr_db:.1} dB");
        Ok(())
    }

    #[test]
    fn mono_and_error_cases() -> Result<(), TetherError> {
        let mut pcm = Vec::new();
        for i in 0..100i16 {
            pcm.extend_from_slice(&(i * 200).to_le_bytes());
        }
        let enc = encode_ima_adpcm(1, &pcm)?;
        let dec = decode_ima_adpcm(1, &enc)?;
        assert_eq!(dec.len(), pcm.len());
        assert!(encode_ima_adpcm(0, &pcm).is_err());
        assert!(encode_ima_adpcm(3, &pcm).is_err());
        assert!(decode_ima_adpcm(1, b"x").is_err());
        Ok(())
    }
}
