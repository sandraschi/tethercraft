//! Session recording (Tier 4): `.tetherrec` files anyone can read back.
//!
//! Container of our own design: magic + version, then timestamped payload
//! records (encoder output bytes, e.g. VP9). Both the local controller side
//! and the host side write the same format; the host shows recording state in
//! the session so nothing records silently. Playback validates everything.
//!
//! Version 1: magic, version byte, records (u64 LE ms, u32 LE length, bytes).
//! Version 2 adds a JSON `RecHeader` after the version byte (u32 LE length,
//! then UTF-8 JSON) so a file says which codec and session it holds, and is
//! written straight to disk by `RecWriter` instead of being held in memory.
//! Host session recordings prefix every v2 payload with one kind byte:
//! `REC_KIND_RAW` (encode_frame RGBA) or `REC_KIND_H264` (one access unit).

use tethercraft_core::TetherError;

const MAGIC: &[u8; 6] = b"TREC1\n";
const FORMAT_VERSION: u8 = 1;
const FORMAT_VERSION_V2: u8 = 2;
/// Kind byte for a self-contained raw frame in a host session recording.
pub const REC_KIND_RAW: u8 = 0;
/// Kind byte for one H.264 access unit (decode records in order).
pub const REC_KIND_H264: u8 = 1;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_RECORD_BYTES: usize = 64 * 1024 * 1024;
/// Refuse absurd files before allocating (512 MiB of payload).
const MAX_TOTAL_BYTES: usize = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub timestamp_ms: u64,
    pub payload: Vec<u8>,
}

pub struct Recorder {
    buf: Vec<u8>,
    pub frames: u64,
}

impl Recorder {
    pub fn new() -> Self {
        let mut buf = Vec::with_capacity(1024);
        buf.extend_from_slice(MAGIC);
        buf.push(FORMAT_VERSION);
        Self { buf, frames: 0 }
    }

    pub fn push(&mut self, timestamp_ms: u64, payload: &[u8]) -> Result<(), TetherError> {
        if payload.is_empty() || payload.len() > 64 * 1024 * 1024 {
            return Err(TetherError::Invalid(
                "frame must be 1 byte..=64 MiB".to_string(),
            ));
        }
        if self.buf.len().saturating_add(payload.len()) > MAX_TOTAL_BYTES {
            return Err(TetherError::Invalid("recording too large".to_string()));
        }
        self.buf.extend_from_slice(&timestamp_ms.to_le_bytes());
        let len = payload.len() as u32;
        self.buf.extend_from_slice(&len.to_le_bytes());
        self.buf.extend_from_slice(payload);
        self.frames = self.frames.saturating_add(1);
        Ok(())
    }

    pub fn finish(self) -> Vec<u8> {
        self.buf
    }
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

/// Session metadata at the head of a version 2 recording.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecHeader {
    /// "h264" (every packet, decode in order) or "raw" (self-contained frames).
    pub codec: String,
    pub host_id: String,
    pub peer_id: String,
    pub peer_key_hex: String,
    pub tier: String,
    pub started_utc: String,
}

/// Streaming writer for version 2 files. Writes go to disk as they arrive and
/// are flushed about once a second, so a crash loses at most the last second.
pub struct RecWriter {
    out: std::io::BufWriter<std::fs::File>,
    written: u64,
    cap: u64,
    last_ts: u64,
    last_flush_ts: u64,
    pub frames: u64,
}

impl RecWriter {
    /// Create a new file (never overwrites) and write the header.
    pub fn create(
        path: &std::path::Path,
        header: &RecHeader,
        cap_bytes: u64,
    ) -> Result<Self, TetherError> {
        use std::io::Write;
        let json = serde_json::to_vec(header)
            .map_err(|e| TetherError::Invalid(format!("recording header: {e}")))?;
        if json.len() > MAX_HEADER_BYTES {
            return Err(TetherError::Invalid(
                "recording header too large".to_string(),
            ));
        }
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| TetherError::Invalid(format!("recording file: {e}")))?;
        let mut out = std::io::BufWriter::new(file);
        let mut head = Vec::with_capacity(MAGIC.len() + 5 + json.len());
        head.extend_from_slice(MAGIC);
        head.push(FORMAT_VERSION_V2);
        head.extend_from_slice(&(json.len() as u32).to_le_bytes());
        head.extend_from_slice(&json);
        out.write_all(&head)
            .and_then(|_| out.flush())
            .map_err(|e| TetherError::Invalid(format!("recording write: {e}")))?;
        Ok(Self {
            out,
            written: head.len() as u64,
            cap: cap_bytes,
            last_ts: 0,
            last_flush_ts: 0,
            frames: 0,
        })
    }

    /// Append one record. Errors when the size cap would be passed: callers
    /// that must not run unrecorded end the session on that error.
    pub fn push(&mut self, timestamp_ms: u64, payload: &[u8]) -> Result<(), TetherError> {
        use std::io::Write;
        if payload.is_empty() || payload.len() > MAX_RECORD_BYTES {
            return Err(TetherError::Invalid(
                "frame must be 1 byte..=64 MiB".to_string(),
            ));
        }
        let need = 12 + payload.len() as u64;
        if self.written.saturating_add(need) > self.cap {
            return Err(TetherError::Invalid("recording limit reached".to_string()));
        }
        let ts = timestamp_ms.max(self.last_ts);
        self.out
            .write_all(&ts.to_le_bytes())
            .and_then(|_| self.out.write_all(&(payload.len() as u32).to_le_bytes()))
            .and_then(|_| self.out.write_all(payload))
            .map_err(|e| TetherError::Invalid(format!("recording write: {e}")))?;
        if ts.saturating_sub(self.last_flush_ts) >= 1000 {
            self.out
                .flush()
                .map_err(|e| TetherError::Invalid(format!("recording write: {e}")))?;
            self.last_flush_ts = ts;
        }
        self.written += need;
        self.last_ts = ts;
        self.frames = self.frames.saturating_add(1);
        Ok(())
    }

    pub fn bytes_written(&self) -> u64 {
        self.written
    }

    /// Flush and close. Returns total bytes on disk.
    pub fn finish(mut self) -> Result<u64, TetherError> {
        use std::io::Write;
        self.out
            .flush()
            .map_err(|e| TetherError::Invalid(format!("recording write: {e}")))?;
        Ok(self.written)
    }
}

/// Read the header (version 2) and the offset where records start.
/// Version 1 files have no header.
pub fn read_header(bytes: &[u8]) -> Result<(Option<RecHeader>, usize), TetherError> {
    if bytes.len() < MAGIC.len() + 1 {
        return Err(TetherError::Invalid(
            "too short for a recording".to_string(),
        ));
    }
    if &bytes[..MAGIC.len()] != MAGIC {
        return Err(TetherError::Invalid("bad recording magic".to_string()));
    }
    let pos = MAGIC.len() + 1;
    match bytes[MAGIC.len()] {
        FORMAT_VERSION => Ok((None, pos)),
        FORMAT_VERSION_V2 => {
            if bytes.len() < pos + 4 {
                return Err(TetherError::Invalid(
                    "truncated recording header".to_string(),
                ));
            }
            let mut ln = [0u8; 4];
            ln.copy_from_slice(&bytes[pos..pos + 4]);
            let len = u32::from_le_bytes(ln) as usize;
            if len > MAX_HEADER_BYTES || bytes.len() < pos + 4 + len {
                return Err(TetherError::Invalid(
                    "truncated recording header".to_string(),
                ));
            }
            let header: RecHeader = serde_json::from_slice(&bytes[pos + 4..pos + 4 + len])
                .map_err(|e| TetherError::Invalid(format!("bad recording header: {e}")))?;
            Ok((Some(header), pos + 4 + len))
        }
        _ => Err(TetherError::Invalid(
            "unsupported recording version".to_string(),
        )),
    }
}

/// Read a recording back (version 1 or 2). Timestamps must be non-decreasing;
/// anything else is corruption, not a quirk we smooth over.
pub fn play_back(bytes: &[u8]) -> Result<Vec<Record>, TetherError> {
    let (_, start) = read_header(bytes)?;
    if bytes.len() > MAX_TOTAL_BYTES.saturating_mul(8) {
        return Err(TetherError::Invalid("recording too large".to_string()));
    }
    let mut out = Vec::new();
    let mut pos = start;
    let mut last_ts = 0u64;
    let mut first = true;
    while pos < bytes.len() {
        if bytes.len() - pos < 12 {
            return Err(TetherError::Invalid("truncated record header".to_string()));
        }
        let mut ts = [0u8; 8];
        ts.copy_from_slice(&bytes[pos..pos + 8]);
        let ts = u64::from_le_bytes(ts);
        let mut ln = [0u8; 4];
        ln.copy_from_slice(&bytes[pos + 8..pos + 12]);
        let len = u32::from_le_bytes(ln) as usize;
        pos += 12;
        if len == 0 || len > MAX_RECORD_BYTES || bytes.len() - pos < len {
            return Err(TetherError::Invalid("truncated record payload".to_string()));
        }
        if !first && ts < last_ts {
            return Err(TetherError::Invalid("timestamps go backwards".to_string()));
        }
        first = false;
        last_ts = ts;
        out.push(Record {
            timestamp_ms: ts,
            payload: bytes[pos..pos + len].to_vec(),
        });
        pos += len;
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_ordered() {
        let mut r = Recorder::new();
        assert!(r.push(100, b"frame1").is_ok());
        assert!(r.push(140, b"frame2").is_ok());
        assert!(r.push(140, b"frame3").is_ok());
        let bytes = r.finish();
        let back = play_back(&bytes).unwrap_or_default();
        assert!(back.len() == 3);
        assert!(back[0].payload == b"frame1");
        assert!(back[2].timestamp_ms == 140);
        assert!(r_empty_rejected());
    }

    fn r_empty_rejected() -> bool {
        let mut r = Recorder::new();
        r.push(0, b"").is_err()
    }

    #[test]
    fn corruption_rejected() {
        assert!(play_back(b"").is_err());
        assert!(play_back(b"NOPE1234567890").is_err());
        let mut r = Recorder::new();
        let _ = r.push(5, b"x");
        let mut bytes = r.finish();
        // Bad magic.
        bytes[0] = b'X';
        assert!(play_back(&bytes).is_err());
    }

    #[test]
    fn truncation_and_reorder_rejected() {
        let mut r = Recorder::new();
        let _ = r.push(10, b"abcdef");
        let mut bytes = r.finish();
        bytes.truncate(bytes.len() - 2);
        assert!(play_back(&bytes).is_err());
        // Backwards timestamps.
        let mut r2 = Recorder::new();
        let _ = r2.push(50, b"a");
        let _ = r2.push(40, b"b");
        assert!(play_back(&r2.finish()).is_err());
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "tetherrec-test-{}-{name}.tetherrec",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&p);
        p
    }

    fn header() -> RecHeader {
        RecHeader {
            codec: "h264".to_string(),
            host_id: "h".to_string(),
            peer_id: "p".to_string(),
            peer_key_hex: "00".to_string(),
            tier: "stranger".to_string(),
            started_utc: "2026-11-29T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn v2_writer_roundtrip_with_header() {
        let path = temp_path("rt");
        let w = RecWriter::create(&path, &header(), 1 << 20);
        assert!(w.is_ok());
        if let Ok(mut w) = w {
            assert!(w.push(0, b"idr").is_ok());
            assert!(w.push(1500, b"p1").is_ok());
            assert!(w.finish().is_ok());
        }
        let bytes = std::fs::read(&path).unwrap_or_default();
        let (h, _) = read_header(&bytes).unwrap_or((None, 0));
        assert_eq!(h, Some(header()));
        let back = play_back(&bytes).unwrap_or_default();
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].payload, b"p1");
        assert_eq!(back[1].timestamp_ms, 1500);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v2_writer_enforces_cap_and_never_overwrites() {
        let path = temp_path("cap");
        let w = RecWriter::create(&path, &header(), 400);
        assert!(w.is_ok());
        if let Ok(mut w) = w {
            assert!(w.push(0, &[1u8; 100]).is_ok());
            assert!(w.push(1, &[1u8; 400]).is_err(), "cap must stop the write");
            assert_eq!(w.frames, 1);
        }
        assert!(RecWriter::create(&path, &header(), 400).is_err());
        let _ = std::fs::remove_file(&path);
    }
}
