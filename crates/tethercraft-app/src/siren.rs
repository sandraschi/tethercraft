//! Siren (R1, R5): a loud two-tone wail when someone answers the onboarding
//! question with "Yes / not sure", or when a risk warning fires on the host.
//! Meant to break the spell of a scam call: the caller hears it too.
//!
//! On by default. Put `siren=off` in `settings.txt` next to the store to turn
//! it off. The sound is generated in memory (no asset file, no new crate) and
//! played asynchronously with the Win32 `PlaySound`; elsewhere it is silent.

use std::sync::OnceLock;

const RATE: u32 = 22_050;
const SECONDS: f32 = 3.0;

/// 16-bit mono PCM WAV: the tone sweeps 650 Hz to 1300 Hz and back, twice a second.
pub fn siren_wav() -> Vec<u8> {
    let n = (RATE as f32 * SECONDS) as usize;
    let mut pcm = Vec::with_capacity(n * 2);
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let sweep = 0.5 - 0.5 * (std::f32::consts::TAU * 1.0 * t).cos();
        let freq = 650.0 + 650.0 * sweep;
        phase += std::f32::consts::TAU * freq / RATE as f32;
        if phase > std::f32::consts::TAU {
            phase -= std::f32::consts::TAU;
        }
        // Square-ish wave: louder through laptop speakers than a pure sine.
        let s = (phase.sin() * 3.0).clamp(-1.0, 1.0) * 0.8;
        let v = (s * i16::MAX as f32) as i16;
        pcm.extend_from_slice(&v.to_le_bytes());
    }
    let data_len = pcm.len() as u32;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&pcm);
    wav
}

/// False only when settings.txt says `siren=off`.
pub fn enabled_in(settings: &str) -> bool {
    !settings.lines().any(|l| {
        let l = l.trim().to_lowercase().replace(' ', "");
        l == "siren=off" || l == "siren=0" || l == "siren=false"
    })
}

fn enabled() -> bool {
    let path = crate::settings_path();
    match std::fs::read_to_string(path) {
        Ok(text) => enabled_in(&text),
        Err(_) => true,
    }
}

/// Play the siren once, without blocking. Does nothing when switched off.
pub fn sound() {
    if !enabled() {
        return;
    }
    static WAV: OnceLock<Vec<u8>> = OnceLock::new();
    let wav = WAV.get_or_init(siren_wav);
    crate::host_win::play_wav_async(wav);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_and_length() {
        let w = siren_wav();
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(&w[36..40], b"data");
        let data = u32::from_le_bytes([w[40], w[41], w[42], w[43]]) as usize;
        assert_eq!(w.len(), 44 + data);
        assert_eq!(data, (RATE as f32 * SECONDS) as usize * 2);
    }

    #[test]
    fn settings_switch() {
        assert!(enabled_in(""));
        assert!(enabled_in("zoom=1.2\n"));
        assert!(!enabled_in("siren=off\n"));
        assert!(!enabled_in("  Siren = OFF  "));
    }
}
