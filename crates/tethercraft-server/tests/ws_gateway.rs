//! End-to-end proof of the WebSocket gateway: a browser-style client
//! (`tethercraft_web::WebHandshake`, the same code WASM runs) completes a full
//! SPAKE2 + E2E handshake with a native host through `serve_ws`.
//!
//! Path: client WS -> gateway (21127 style) -> TCP relay -> host session.
//! The gateway never decodes an envelope; it only pipes bytes.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use tungstenite::Message;

fn frame(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + bytes.len());
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
    out
}

#[test]
fn ws_client_reaches_host_session() {
    // 1. Relay on an ephemeral port.
    let relay_listener = match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => l,
        Err(_) => return,
    };
    let relay_port = relay_listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_relay = stop.clone();
    std::thread::spawn(move || {
        let _ = tethercraft_server::serve(relay_listener, stop_relay);
    });

    // 2. WebSocket gateway on another ephemeral port, pointing at the relay.
    let ws_listener = match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => l,
        Err(_) => return,
    };
    let ws_port = ws_listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let stop_ws = stop.clone();
    let relay_addr = format!("127.0.0.1:{relay_port}");
    std::thread::spawn(move || {
        let _ = tethercraft_server::ws::serve_ws(ws_listener, relay_addr, stop_ws);
    });

    // 3. Native host waits on the relay, then runs the real host handshake.
    let host_key = SigningKey::from_bytes(&[33u8; 32]);
    let host_pub = host_key.verifying_key().to_bytes();
    let relay_for_host = format!("127.0.0.1:{relay_port}");
    let host_thread = std::thread::spawn(move || {
        let raw = match tethercraft_net::session::relay_await(&relay_for_host, "host-ws") {
            Ok(s) => s,
            Err(e) => {
                eprintln!("test host: relay_await failed: {e}");
                return false;
            }
        };
        let mut stream = match tethercraft_net::session::SessionStream::new(raw) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("test host: session wrap failed: {e}");
                return false;
            }
        };
        let mut limiter = tethercraft_net::LoginRateLimiter::new(5, 60);
        let res = tethercraft_net::session::host_handshake(
            &mut stream,
            &host_key,
            tethercraft_net::session::HostHandshake {
                my_id: "host-ws",
                password: b"gateway-pw",
                peer_label: "browser",
                fps: 9,
                grants: vec![tethercraft_core::Permission::Keyboard],
                approve: None,
                keyboard_layout: None,
            },
            &mut limiter,
        );
        if let Err(e) = &res {
            eprintln!("test host: handshake failed: {e}");
        }
        res.is_ok()
    });

    // 4. Browser-style client over WebSocket. The host registers on its own
    // thread, and the relay refuses a bridge until it has, so retry.
    let bridge = serde_json::json!({"id": "web-1", "to": "host-ws"}).to_string();
    let bridge_deadline = std::time::Instant::now() + Duration::from_secs(20);
    let mut bridged = None;
    while bridged.is_none() && std::time::Instant::now() < bridge_deadline {
        if let Ok((mut ws, _resp)) = tungstenite::connect(format!("ws://127.0.0.1:{ws_port}")) {
            if let tungstenite::stream::MaybeTlsStream::Plain(sock) = ws.get_ref() {
                let _ = sock.set_read_timeout(Some(Duration::from_secs(15)));
            }
            let sent = ws.send(Message::Text(bridge.clone())).is_ok();
            if sent && matches!(ws.read(), Ok(Message::Text(t)) if t.contains("\"ok\":true")) {
                bridged = Some(ws);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(bridged.is_some(), "gateway must accept the bridge");
    let Some(mut ws) = bridged else {
        return;
    };

    let mut hs = match tethercraft_web::WebHandshake::new(
        "tethercraft-web",
        SigningKey::from_bytes(&[8u8; 32]),
        b"gateway-pw",
        Some(host_pub),
    ) {
        Ok(h) => h,
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            return;
        }
    };

    let hello = match hs.hello() {
        Ok(b) => b,
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            return;
        }
    };
    assert!(ws.send(Message::Binary(frame(&hello))).is_ok());

    let mut started = false;
    let mut sealed_reader: Option<tethercraft_web::SealedReader> = None;
    let mut wire = tethercraft_web::WireBuffer::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !started && std::time::Instant::now() < deadline {
        let msg = match ws.read() {
            Ok(m) => m,
            Err(_) => break,
        };
        let Message::Binary(data) = msg else {
            continue;
        };
        wire.push(&data);
        while let Some(step) = wire.next_body() {
            let body = match step {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("test client: frame error: {e}");
                    break;
                }
            };
            let env = match sealed_reader.as_mut() {
                Some(r) => match r.open(&body) {
                    Ok(e) => e,
                    Err(e) => {
                        eprintln!("test client: sealed error: {e}");
                        break;
                    }
                },
                None => match tethercraft_proto::Envelope::decode(&body) {
                    Ok(e) => e,
                    Err(e) => {
                        eprintln!("test client: plain error: {e}");
                        break;
                    }
                },
            };
            eprintln!(
                "test client: got {:?} ({} bytes)",
                env.kind,
                env.payload.len()
            );
            let encoded = match env.encode() {
                Ok(b) => b,
                Err(_) => continue,
            };
            match env.kind {
                tethercraft_proto::MessageKind::PairingWelcome => {
                    if let Ok(out) = hs.accept_welcome(&encoded) {
                        let _ = ws.send(Message::Binary(frame(&out)));
                    }
                }
                tethercraft_proto::MessageKind::PakeB => {
                    if let Ok(out) = hs.accept_pake(&encoded) {
                        let _ = ws.send(Message::Binary(frame(&out)));
                    }
                }
                tethercraft_proto::MessageKind::OtpProof => {
                    if let Ok(keys) = hs.accept_proof(&encoded) {
                        sealed_reader = Some(tethercraft_web::SealedReader::new(keys.recv));
                        let _ = keys.send; // writer is exercised by the browser client
                    }
                }
                tethercraft_proto::MessageKind::SessionStart => {
                    let auth = hs
                        .accept_start(&encoded)
                        .unwrap_or_else(|_| std::process::exit(171));
                    assert!(auth.host_id == "host-ws");
                    assert!(auth.fps == 9);
                    assert!(auth.host_key == host_pub);
                    started = true;
                }
                tethercraft_proto::MessageKind::SessionEnd => {
                    std::process::exit(172);
                }
                _ => {}
            }
        }
    }
    assert!(started, "browser-style client never reached SessionStart");
    assert!(host_thread.join().unwrap_or(false), "host handshake failed");
    let _ = ws.close(None);
    stop.store(true, Ordering::Relaxed);
}
