//! WebSocket gateway for browsers (v1).
//!
//! Browsers cannot open raw TCP to `21120` or QUIC-UDP, so this listener
//! accepts plain WebSocket on `--ws-port` (default `21127`, plain `ws://`
//! behind a reverse proxy that terminates TLS) and translates to the existing
//! TCP relay as a normal controller client. The gateway never parses session
//! payloads: after the bridge handshake it pipes opaque bytes both ways,
//! same threat model as `bridge_pair` (item 9). E2E stays inside
//! `SessionStream` on host and browser.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

use tethercraft_core::TetherError;
use tungstenite::{accept, Message};

/// Default WebSocket gateway port (next free above relay `21126`).
pub const DEFAULT_WS_PORT: u16 = 21127;

fn tcp_send_json(stream: &mut TcpStream, v: &serde_json::Value) -> Result<(), TetherError> {
    let mut s = serde_json::to_string(v)
        .map_err(|e| TetherError::Invalid(format!("ws relay encode: {e}")))?;
    s.push('\n');
    stream
        .write_all(s.as_bytes())
        .map_err(|e| TetherError::Invalid(format!("ws relay write: {e}")))?;
    stream
        .flush()
        .map_err(|e| TetherError::Invalid(format!("ws relay flush: {e}")))?;
    Ok(())
}

fn tcp_read_json(stream: &mut TcpStream) -> Result<serde_json::Value, TetherError> {
    let dup = stream
        .try_clone()
        .map_err(|e| TetherError::Invalid(format!("ws relay clone: {e}")))?;
    let mut reader = BufReader::new(dup);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| TetherError::Invalid(format!("ws relay read: {e}")))?;
    if line.trim().is_empty() {
        return Err(TetherError::Invalid("ws relay closed".to_string()));
    }
    serde_json::from_str(line.trim())
        .map_err(|e| TetherError::Invalid(format!("ws relay json: {e}")))
}

/// Accept `{"id","to"}` or `{"op":"bridge","id","to"}`. Returns `(id, to)`.
pub fn parse_bridge_request(text: &str) -> Result<(String, String), TetherError> {
    let v: serde_json::Value = serde_json::from_str(text)
        .map_err(|_| TetherError::Invalid("bad bridge json".to_string()))?;
    let id = v
        .get("id")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let to = v
        .get("to")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if id.is_empty() || to.is_empty() {
        return Err(TetherError::Invalid("bridge needs id and to".to_string()));
    }
    if id.len() > 128 || to.len() > 128 {
        return Err(TetherError::Invalid("bridge id too long".to_string()));
    }
    Ok((id, to))
}

fn ws_send_text(
    ws: &mut tungstenite::WebSocket<TcpStream>,
    v: &serde_json::Value,
) -> Result<(), TetherError> {
    let s =
        serde_json::to_string(v).map_err(|e| TetherError::Invalid(format!("ws encode: {e}")))?;
    ws.send(Message::Text(s))
        .map_err(|e| TetherError::Invalid(format!("ws send: {e}")))?;
    Ok(())
}

fn controller_claim_via_tcp(
    relay_addr: &str,
    id: &str,
    to: &str,
) -> Result<TcpStream, TetherError> {
    let mut ctl = TcpStream::connect(relay_addr)
        .map_err(|e| TetherError::Invalid(format!("ws relay dial: {e}")))?;
    let _ = ctl.set_read_timeout(Some(Duration::from_secs(10)));
    tcp_send_json(
        &mut ctl,
        &serde_json::json!({"op": "bridge", "id": id, "to": to}),
    )?;
    let resp = tcp_read_json(&mut ctl)?;
    let token = resp
        .get("token")
        .and_then(|v| v.as_str())
        .filter(|_| resp.get("ok").and_then(|v| v.as_bool()).unwrap_or(false))
        .ok_or_else(|| TetherError::Invalid("ws relay refused bridge".to_string()))?
        .to_string();
    drop(ctl);
    let mut claim = TcpStream::connect(relay_addr)
        .map_err(|e| TetherError::Invalid(format!("ws claim dial: {e}")))?;
    let _ = claim.set_read_timeout(Some(Duration::from_secs(10)));
    tcp_send_json(
        &mut claim,
        &serde_json::json!({"op": "claim", "token": token, "role": "a"}),
    )?;
    let back = tcp_read_json(&mut claim)?;
    if !back.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Err(TetherError::Invalid(format!("ws claim failed: {back}")));
    }
    let _ = claim.set_read_timeout(None);
    Ok(claim)
}

fn write_all_retry(s: &mut TcpStream, data: &[u8]) -> bool {
    let mut off = 0usize;
    let mut spins = 0u32;
    while off < data.len() {
        match s.write(&data[off..]) {
            Ok(0) => return false,
            Ok(n) => {
                off += n;
                spins = 0;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                spins += 1;
                if spins > 5_000 {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return false,
        }
    }
    true
}

fn ws_send_retry(ws: &mut tungstenite::WebSocket<TcpStream>, data: &[u8]) -> bool {
    let mut spins = 0u32;
    loop {
        match ws.send(Message::Binary(data.to_vec())) {
            Ok(()) => return true,
            Err(tungstenite::Error::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                spins += 1;
                if spins > 5_000 {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return false,
        }
    }
}

fn handle_ws(stream: TcpStream, relay_addr: String) {
    let mut ws = match accept(stream) {
        Ok(w) => w,
        Err(_) => return,
    };
    let first = match ws.read() {
        Ok(m) => m,
        Err(_) => return,
    };
    let text = match first {
        Message::Text(t) => t.to_string(),
        _ => {
            let _ = ws.send(Message::Text(
                r#"{"ok":false,"error":"bridge json first"}"#.to_string(),
            ));
            return;
        }
    };
    let (id, to) = match parse_bridge_request(&text) {
        Ok(p) => p,
        Err(e) => {
            let _ = ws.send(Message::Text(format!(r#"{{"ok":false,"error":"{e}"}}"#)));
            return;
        }
    };
    let mut relay = match controller_claim_via_tcp(&relay_addr, &id, &to) {
        Ok(s) => s,
        Err(e) => {
            let _ = ws.send(Message::Text(format!(r#"{{"ok":false,"error":"{e}"}}"#)));
            return;
        }
    };
    if ws_send_text(&mut ws, &serde_json::json!({"ok": true})).is_err() {
        return;
    }

    // Single-threaded nonblocking pump: the WebSocket cannot be shared across
    // threads without splitting its frame state, so both directions are
    // serviced from this loop. Bytes stay opaque; nothing is decoded.
    if ws.get_mut().set_nonblocking(true).is_err() {
        return;
    }
    if relay.set_nonblocking(true).is_err() {
        return;
    }
    let mut buf = vec![0u8; 32 * 1024];
    let mut idle = 0u32;
    loop {
        // WebSocket -> relay.
        match ws.read() {
            Ok(Message::Binary(data)) => {
                idle = 0;
                if !write_all_retry(&mut relay, &data) {
                    break;
                }
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                idle += 1;
            }
            Err(_) => break,
        }
        // Relay -> WebSocket.
        match relay.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                idle = 0;
                if !ws_send_retry(&mut ws, &buf[..n]) {
                    break;
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                idle += 1;
            }
            Err(_) => break,
        }
        if idle > 15_000 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let _ = ws.close(None);
}

/// Serve plain WebSocket gateway until `stop` is set. `ws_listener` is the
/// already-bound `--ws-port` socket, `relay_addr` is `127.0.0.1:<main port>`.
pub fn serve_ws(
    ws_listener: TcpListener,
    relay_addr: String,
    stop: Arc<AtomicBool>,
) -> Result<(), TetherError> {
    ws_listener
        .set_nonblocking(true)
        .map_err(|e| TetherError::Invalid(format!("ws nonblocking: {e}")))?;
    while !stop.load(Ordering::Relaxed) {
        match ws_listener.accept() {
            Ok((stream, _)) => {
                if stream.set_nonblocking(false).is_err() {
                    continue;
                }
                let relay = relay_addr.clone();
                std::thread::spawn(move || handle_ws(stream, relay));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                return Err(TetherError::Invalid(format!("ws accept: {e}")));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_request_parses_both_shapes() {
        let (id, to) = parse_bridge_request(r#"{"id":"a","to":"b"}"#).unwrap_or_default();
        assert!(id == "a" && to == "b");
        let (id2, to2) =
            parse_bridge_request(r#"{"op":"bridge","id":"x","to":"y"}"#).unwrap_or_default();
        assert!(id2 == "x" && to2 == "y");
        assert!(parse_bridge_request(r#"{"id":"","to":"b"}"#).is_err());
        assert!(parse_bridge_request("not json").is_err());
    }

    #[test]
    fn ws_serve_exits_when_stopped() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|_| std::process::exit(131));
        let stop = Arc::new(AtomicBool::new(true));
        assert!(serve_ws(listener, "127.0.0.1:1".to_string(), stop).is_ok());
    }
}
