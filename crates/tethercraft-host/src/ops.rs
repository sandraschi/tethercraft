//! Host-side command execution: files, one-shot exec, power actions.
//!
//! Every function assumes the caller already checked the relevant permission
//! on the host (`host.authorize`). They validate inputs again anyway: defence
//! in depth, and the validation is unit-tested without a network.

use std::collections::HashMap;
#[cfg(windows)]
use std::time::{Duration, Instant};
use tethercraft_core::TetherError;
use tethercraft_proto as proto;

use super::files::FileManager;

/// One in-progress upload: the destination file is streamed to disk chunk by
/// chunk, so a 256 MiB transfer never sits in RAM and a dropped session leaves
/// a resumable partial file behind.
pub struct Upload {
    pub path: String,
    pub file: std::fs::File,
    pub written: u64,
    pub total: u64,
}

/// In-progress uploads from controllers, keyed by request id.
pub type Uploads = HashMap<u64, Upload>;

/// Result of feeding one chunk to an in-progress upload.
enum ChunkOutcome {
    Pending,
    Failed(String),
    Done,
}

/// Write one chunk at its absolute offset. Chunks must arrive in order; the
/// file is flushed and synced on `eof`, then the upload entry is removed.
fn apply_chunk(
    uploads: &mut Uploads,
    req_id: u64,
    offset: u64,
    data: &[u8],
    eof: bool,
) -> ChunkOutcome {
    use std::io::Write;
    let Some(u) = uploads.get_mut(&req_id) else {
        return ChunkOutcome::Failed("unknown upload".to_string());
    };
    if offset != u.written {
        return ChunkOutcome::Failed(format!(
            "out-of-order block: got {offset}, expected {}",
            u.written
        ));
    }
    if u.written.saturating_add(data.len() as u64) > proto::MAX_TRANSFER_BYTES {
        return ChunkOutcome::Failed("file too large for transfer".to_string());
    }
    if let Err(e) = u.file.write_all(data) {
        return ChunkOutcome::Failed(format!("write: {e}"));
    }
    u.written = u.written.saturating_add(data.len() as u64);
    if !eof {
        return ChunkOutcome::Pending;
    }
    if let Err(e) = u.file.flush() {
        return ChunkOutcome::Failed(format!("flush: {e}"));
    }
    if let Err(e) = u.file.sync_all() {
        return ChunkOutcome::Failed(format!("sync: {e}"));
    }
    uploads.remove(&req_id);
    ChunkOutcome::Done
}

fn chunk_replies(
    uploads: &mut Uploads,
    req_id: u64,
    offset: u64,
    data: &[u8],
    eof: bool,
) -> Vec<(proto::MessageKind, Vec<u8>)> {
    let mut out = Vec::new();
    match apply_chunk(uploads, req_id, offset, data, eof) {
        ChunkOutcome::Pending => {}
        ChunkOutcome::Failed(e) => {
            uploads.remove(&req_id);
            if let Some(m) = reply(proto::MessageKind::FileDone, &ack(req_id, false, e)) {
                out.push(m);
            }
        }
        ChunkOutcome::Done => {
            if let Some(m) = reply(
                proto::MessageKind::FileDone,
                &ack(req_id, true, String::new()),
            ) {
                out.push(m);
            }
        }
    }
    out
}

fn reply(
    kind: tethercraft_proto::MessageKind,
    v: &impl serde::Serialize,
) -> Option<(tethercraft_proto::MessageKind, Vec<u8>)> {
    tethercraft_net::session::json_bytes(v)
        .ok()
        .map(|p| (kind, p))
}

fn reply_raw(
    kind: tethercraft_proto::MessageKind,
    payload: Vec<u8>,
) -> Option<(tethercraft_proto::MessageKind, Vec<u8>)> {
    Some((kind, payload))
}

fn ack(req_id: u64, ok: bool, error: impl Into<String>) -> proto::FileDoneAck {
    proto::FileDoneAck {
        req_id,
        ok,
        error: error.into(),
    }
}

/// Handle one file-protocol message. Returns zero or more reply envelopes'
/// worth of (kind, payload) pairs; the serve loop sends them.
pub fn handle_file(
    fm: &FileManager,
    kind: proto::MessageKind,
    payload: &[u8],
    uploads: &mut Uploads,
) -> Vec<(proto::MessageKind, Vec<u8>)> {
    use proto::MessageKind as K;
    let mut out = Vec::new();
    match kind {
        K::FileList => {
            let req: Result<proto::FileReq, _> = tethercraft_net::session::parse_json(payload);
            match req {
                Err(_) => {}
                Ok(r) => match fm.list(&r.path) {
                    Ok(entries) => {
                        let entries = entries
                            .into_iter()
                            .map(|e| proto::DirEntry {
                                name: e.name,
                                is_dir: e.is_dir,
                                size: e.size,
                                mtime: e.mtime,
                            })
                            .collect();
                        if let Some(m) = reply(
                            K::FileListResp,
                            &proto::FileListResp {
                                req_id: r.req_id,
                                entries,
                            },
                        ) {
                            out.push(m);
                        }
                    }
                    Err(e) => {
                        if let Some(m) = reply(
                            K::FileDone,
                            &ack(r.req_id, false, format!("list failed: {e}")),
                        ) {
                            out.push(m);
                        }
                    }
                },
            }
        }
        K::FileGet => {
            let req: Result<proto::FileReq, _> = tethercraft_net::session::parse_json(payload);
            match req {
                Err(_) => {}
                Ok(r) => match fm.resolve(&r.path) {
                    Err(e) => {
                        if let Some(m) =
                            reply(K::FileDone, &ack(r.req_id, false, format!("bad path: {e}")))
                        {
                            out.push(m);
                        }
                    }
                    Ok(full) => match std::fs::read(&full) {
                        Err(e) => {
                            if let Some(m) =
                                reply(K::FileDone, &ack(r.req_id, false, format!("read: {e}")))
                            {
                                out.push(m);
                            }
                        }
                        Ok(data) => {
                            if data.len() as u64 > proto::MAX_TRANSFER_BYTES {
                                if let Some(m) = reply(
                                    K::FileDone,
                                    &ack(
                                        r.req_id,
                                        false,
                                        "file too large for transfer".to_string(),
                                    ),
                                ) {
                                    out.push(m);
                                }
                                return out;
                            }
                            let mut off = (r.offset as usize).min(data.len());
                            if off >= data.len() {
                                let b = proto::FileBlockBin {
                                    req_id: r.req_id,
                                    offset: off as u64,
                                    eof: true,
                                    data: Vec::new(),
                                };
                                if let Some(m) =
                                    b.encode().ok().and_then(|p| reply_raw(K::FileBlockBin, p))
                                {
                                    out.push(m);
                                }
                                return out;
                            }
                            while off < data.len() {
                                let end = (off + proto::FILE_BLOCK_BYTES).min(data.len());
                                let b = proto::FileBlockBin {
                                    req_id: r.req_id,
                                    offset: off as u64,
                                    eof: end == data.len(),
                                    data: data[off..end].to_vec(),
                                };
                                match b.encode().ok().and_then(|p| reply_raw(K::FileBlockBin, p)) {
                                    Some(m) => out.push(m),
                                    None => break,
                                }
                                off = end;
                            }
                        }
                    },
                },
            }
        }
        K::FilePut => {
            let req: Result<proto::FilePutReq, _> = tethercraft_net::session::parse_json(payload);
            match req {
                Err(_) => {}
                Ok(r) => {
                    if r.total > proto::MAX_TRANSFER_BYTES {
                        if let Some(m) = reply(
                            K::FileDone,
                            &ack(r.req_id, false, "file too large for transfer".to_string()),
                        ) {
                            out.push(m);
                        }
                        return out;
                    }
                    let full = match fm.resolve(&r.path) {
                        Ok(p) => p,
                        Err(_) => {
                            if let Some(m) =
                                reply(K::FileDone, &ack(r.req_id, false, "bad path".to_string()))
                            {
                                out.push(m);
                            }
                            return out;
                        }
                    };
                    // Resume: keep the prefix already on disk when it covers the
                    // requested offset, otherwise refuse instead of writing a
                    // file with a hole in it.
                    let existing = std::fs::metadata(&full).map(|m| m.len()).unwrap_or(0);
                    if r.offset > 0 && existing < r.offset {
                        let msg = format!(
                            "resume refused: host has {existing} bytes, request starts at {}",
                            r.offset
                        );
                        if let Some(m) = reply(K::FileDone, &ack(r.req_id, false, msg)) {
                            out.push(m);
                        }
                        return out;
                    }
                    if let Some(parent) = full.parent() {
                        // A failure shows up as the open error right below.
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let opened = std::fs::OpenOptions::new()
                        .create(true)
                        .truncate(false)
                        .write(true)
                        .read(true)
                        .open(&full)
                        .and_then(|f| {
                            f.set_len(r.offset)?;
                            let mut f = f;
                            std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(r.offset))?;
                            Ok(f)
                        });
                    match opened {
                        Ok(file) => {
                            uploads.insert(
                                r.req_id,
                                Upload {
                                    path: r.path,
                                    file,
                                    written: r.offset,
                                    total: r.total,
                                },
                            );
                        }
                        Err(e) => {
                            if let Some(m) =
                                reply(K::FileDone, &ack(r.req_id, false, format!("open: {e}")))
                            {
                                out.push(m);
                            }
                        }
                    }
                }
            }
        }
        K::FileChunk => {
            let b: Result<proto::FileBlock, _> = tethercraft_net::session::parse_json(payload);
            if let Ok(block) = b {
                if let Ok(bytes) = hex::decode(&block.data_hex) {
                    out.extend(chunk_replies(
                        uploads,
                        block.req_id,
                        block.offset,
                        &bytes,
                        block.eof,
                    ));
                } else {
                    uploads.remove(&block.req_id);
                    if let Some(m) = reply(
                        K::FileDone,
                        &ack(block.req_id, false, "bad block bytes".to_string()),
                    ) {
                        out.push(m);
                    }
                }
            }
        }
        K::FileChunkBin => {
            if let Ok(block) = proto::FileBlockBin::decode(payload) {
                out.extend(chunk_replies(
                    uploads,
                    block.req_id,
                    block.offset,
                    &block.data,
                    block.eof,
                ));
            }
        }
        K::FileHash => {
            let req: Result<proto::FileHashReq, _> = tethercraft_net::session::parse_json(payload);
            match req {
                Err(_) => {}
                Ok(r) => match fm.resolve(&r.path) {
                    Err(e) => {
                        if let Some(m) =
                            reply(K::FileDone, &ack(r.req_id, false, format!("bad path: {e}")))
                        {
                            out.push(m);
                        }
                    }
                    Ok(full) => {
                        let meta = std::fs::metadata(&full);
                        let data = std::fs::read(&full);
                        match (meta, data) {
                            (Ok(m), Ok(d))
                                if !m.is_dir() && d.len() as u64 <= proto::MAX_TRANSFER_BYTES =>
                            {
                                let mtime = m
                                    .modified()
                                    .ok()
                                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                    .map(|d| d.as_secs())
                                    .unwrap_or(0);
                                let resp = proto::FileHashResp {
                                    req_id: r.req_id,
                                    hash_hex: crate::sync::hash_bytes(&d),
                                    size: d.len() as u64,
                                    mtime,
                                };
                                if let Some(m) = reply(K::FileHashResp, &resp) {
                                    out.push(m);
                                }
                            }
                            _ => {
                                if let Some(m) = reply(
                                    K::FileDone,
                                    &ack(
                                        r.req_id,
                                        false,
                                        "cannot hash (dir or too large)".to_string(),
                                    ),
                                ) {
                                    out.push(m);
                                }
                            }
                        }
                    }
                },
            }
        }
        K::FileRm => {
            let req: Result<proto::FileReq, _> = tethercraft_net::session::parse_json(payload);
            match req {
                Err(_) => {}
                Ok(r) => {
                    let res = fm.remove(&r.path).map_err(|e| e.to_string());
                    let (ok, err) = match res {
                        Ok(()) => (true, String::new()),
                        Err(e) => (false, e),
                    };
                    if let Some(m) = reply(K::FileDone, &ack(r.req_id, ok, err)) {
                        out.push(m);
                    }
                }
            }
        }
        K::FileMv => {
            #[derive(serde::Deserialize)]
            struct Mv {
                req_id: u64,
                from: String,
                to: String,
            }
            let req: Result<Mv, _> = tethercraft_net::session::parse_json(payload);
            match req {
                Err(_) => {}
                Ok(r) => {
                    let res = fm
                        .resolve(&r.from)
                        .and_then(|_| fm.resolve(&r.to))
                        .and_then(|_| fm.rename(&r.from, &r.to));
                    let (ok, err) = match res {
                        Ok(_) => (true, String::new()),
                        Err(e) => (false, format!("{e}")),
                    };
                    if let Some(m) = reply(K::FileDone, &ack(r.req_id, ok, err)) {
                        out.push(m);
                    }
                }
            }
        }
        K::FileMkdir => {
            let req: Result<proto::FileReq, _> = tethercraft_net::session::parse_json(payload);
            match req {
                Err(_) => {}
                Ok(r) => {
                    let res = fm.mkdir_all(&r.path).map_err(|e| e.to_string());
                    let (ok, err) = match res {
                        Ok(()) => (true, String::new()),
                        Err(e) => (false, e),
                    };
                    if let Some(m) = reply(K::FileDone, &ack(r.req_id, ok, err)) {
                        out.push(m);
                    }
                }
            }
        }
        _ => {}
    }
    out
}

/// Run a command and wait, with a kill timeout and a capped tail of output.
pub fn run_exec(command: &str) -> Result<(i32, String), TetherError> {
    #[cfg(not(windows))]
    {
        let _ = command;
        Err(TetherError::NotImplemented(
            "remote exec is Windows-only in this tier".to_string(),
        ))
    }
    #[cfg(windows)]
    {
        run_exec_windows(command)
    }
}

#[cfg(windows)]
fn run_exec_windows(command: &str) -> Result<(i32, String), TetherError> {
    use crate::console::quiet_command;
    if command.trim().is_empty() {
        return Err(TetherError::Invalid("empty command".to_string()));
    }
    let mut child = quiet_command("cmd")
        .args(["/C", command])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .stdin(std::process::Stdio::null())
        .spawn()
        .map_err(|e| TetherError::Invalid(format!("spawn failed: {e}")))?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Err(e) => {
                let _ = child.kill();
                return Err(TetherError::Invalid(format!("wait failed: {e}")));
            }
            Ok(Some(status)) => {
                let code = status.code().unwrap_or(-1);
                let mut text = String::new();
                if let Some(mut o) = child.stdout.take() {
                    use std::io::Read;
                    let _ = o.read_to_string(&mut text);
                }
                if let Some(mut e) = child.stderr.take() {
                    use std::io::Read;
                    let mut err = String::new();
                    let _ = e.read_to_string(&mut err);
                    if !err.is_empty() {
                        text.push_str("\n[stderr]\n");
                        text.push_str(&err);
                    }
                }
                if text.len() > proto::MAX_EXEC_OUTPUT {
                    let cut = text.len() - proto::MAX_EXEC_OUTPUT;
                    text = format!(
                        "...[truncated {cut} bytes]\n{}",
                        &text[text.len() - proto::MAX_EXEC_OUTPUT..]
                    );
                }
                return Ok((code, text));
            }
            Ok(None) => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    return Err(TetherError::Invalid(
                        "command timed out after 30 s".to_string(),
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

pub enum PowerAction {
    Restart,
    Shutdown,
    Lock,
}

/// Power actions. Windows-only like the rest of the host; shutdown.exe and
/// rundll32 exist on every Windows install, no extra dependency.
pub fn power(action: PowerAction, delay_secs: u64) -> Result<(), TetherError> {
    if delay_secs > 600 {
        return Err(TetherError::Invalid(
            "delay must be 0..=600 seconds".to_string(),
        ));
    }
    #[cfg(not(windows))]
    {
        let _ = (&action, delay_secs);
        Err(TetherError::NotImplemented(
            "remote power actions are Windows-only in this tier".to_string(),
        ))
    }
    #[cfg(windows)]
    {
        use crate::console::quiet_command;
        let status = match action {
            PowerAction::Restart => quiet_command("shutdown")
                .args([
                    "/r",
                    "/t",
                    &delay_secs.to_string(),
                    "/c",
                    "TetherCraft remote restart",
                ])
                .status(),
            PowerAction::Shutdown => quiet_command("shutdown")
                .args([
                    "/s",
                    "/t",
                    &delay_secs.to_string(),
                    "/c",
                    "TetherCraft remote shutdown",
                ])
                .status(),
            PowerAction::Lock => quiet_command("rundll32.exe")
                .args(["user32.dll,LockWorkStation"])
                .status(),
        };
        match status {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(TetherError::Invalid(format!(
                "os refused the request (exit {})",
                s.code().unwrap_or(-1)
            ))),
            Err(e) => Err(TetherError::Invalid(format!("spawn failed: {e}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tc-ops-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    /// Compact blocks must survive the full host path: put two chunks, read the
    /// file back as binary blocks, and get the same bytes with half the wire
    /// size of the hex variant.
    #[test]
    fn binary_chunks_roundtrip_through_host() {
        let root = temp_root("binfile");
        let fm = match FileManager::new(&root) {
            Ok(f) => f,
            Err(_) => return,
        };
        let mut uploads = Uploads::new();
        let payload = b"hello compact world".to_vec();
        let put = proto::FilePutReq {
            req_id: 7,
            path: "a.bin".to_string(),
            total: payload.len() as u64,
            offset: 0,
        };
        let put_bytes = match tethercraft_net::session::json_bytes(&put) {
            Ok(b) => b,
            Err(_) => return,
        };
        assert!(handle_file(&fm, proto::MessageKind::FilePut, &put_bytes, &mut uploads).is_empty());

        let mid = payload.len() / 2;
        for (offset, chunk, eof) in [
            (0usize, &payload[..mid], false),
            (mid, &payload[mid..], true),
        ] {
            let block = proto::FileBlockBin {
                req_id: 7,
                offset: offset as u64,
                eof,
                data: chunk.to_vec(),
            };
            let bytes = match block.encode() {
                Ok(b) => b,
                Err(_) => return,
            };
            let replies = handle_file(&fm, proto::MessageKind::FileChunkBin, &bytes, &mut uploads);
            if eof {
                assert_eq!(replies.len(), 1);
                let ack: proto::FileDoneAck = tethercraft_net::session::parse_json(&replies[0].1)
                    .unwrap_or_else(|_| proto::FileDoneAck {
                        req_id: 0,
                        ok: false,
                        error: "bad ack".to_string(),
                    });
                assert!(ack.ok, "host refused: {}", ack.error);
            }
        }
        let on_disk = std::fs::read(root.join("a.bin")).unwrap_or_default();
        assert_eq!(on_disk, payload);

        // Read it back through FileGet and decode the binary blocks.
        let get = proto::FileReq {
            req_id: 8,
            path: "a.bin".to_string(),
            offset: 0,
        };
        let get_bytes = tethercraft_net::session::json_bytes(&get).unwrap_or_default();
        let replies = handle_file(&fm, proto::MessageKind::FileGet, &get_bytes, &mut uploads);
        assert!(!replies.is_empty());
        let mut rebuilt = Vec::new();
        for (kind, body) in replies {
            if kind == proto::MessageKind::FileBlockBin {
                let b =
                    proto::FileBlockBin::decode(&body).unwrap_or_else(|_| proto::FileBlockBin {
                        req_id: 0,
                        offset: 0,
                        eof: true,
                        data: Vec::new(),
                    });
                assert_eq!(b.req_id, 8);
                rebuilt.extend_from_slice(&b.data);
            }
        }
        assert_eq!(rebuilt, payload);

        // Resume: asking from offset 6 must return exactly the suffix, with
        // absolute offsets so the controller can append.
        let resume = proto::FileReq {
            req_id: 9,
            path: "a.bin".to_string(),
            offset: 6,
        };
        let resume_bytes = tethercraft_net::session::json_bytes(&resume).unwrap_or_default();
        let replies = handle_file(
            &fm,
            proto::MessageKind::FileGet,
            &resume_bytes,
            &mut uploads,
        );
        let mut tail = Vec::new();
        for (kind, body) in replies {
            if kind == proto::MessageKind::FileBlockBin {
                if let Ok(b) = proto::FileBlockBin::decode(&body) {
                    assert_eq!(b.req_id, 9);
                    tail.extend_from_slice(&b.data);
                }
            }
        }
        assert_eq!(tail, payload[6..].to_vec());

        // Upload resume: a second put at offset 20 with eof must keep the
        // existing prefix and append, not truncate the file.
        let extra = b" + appended".to_vec();
        let put2 = proto::FilePutReq {
            req_id: 10,
            path: "a.bin".to_string(),
            total: (payload.len() + extra.len()) as u64,
            offset: payload.len() as u64,
        };
        let put2_bytes = tethercraft_net::session::json_bytes(&put2).unwrap_or_default();
        assert!(
            handle_file(&fm, proto::MessageKind::FilePut, &put2_bytes, &mut uploads).is_empty()
        );
        let block = proto::FileBlockBin {
            req_id: 10,
            offset: payload.len() as u64,
            eof: true,
            data: extra.clone(),
        };
        let block_bytes = block.encode().unwrap_or_default();
        let replies = handle_file(
            &fm,
            proto::MessageKind::FileChunkBin,
            &block_bytes,
            &mut uploads,
        );
        assert_eq!(replies.len(), 1);
        let mut expect = payload.clone();
        expect.extend_from_slice(&extra);
        assert_eq!(
            std::fs::read(root.join("a.bin")).unwrap_or_default(),
            expect
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
