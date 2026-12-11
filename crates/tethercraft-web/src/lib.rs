//! Browser controller v1 scaffold (Rust-only, WASM).
//!
//! No handshake over the network yet. This crate holds the pure-logic glue
//! the web UI needs: gateway URL shape, bridge request encoding, gateway
//! reply parsing, and TOFU word formatting. Crypto (SPAKE2 + ChaCha20-Poly1305)
//! reuses `tethercraft-proto` envelope encode/decode so the browser speaks the
//! same opaque bytes as the native controller. WebCodecs rendering and WebAudio
//! playback land next; v1 scope is view + input + chat + screenshot.

use tethercraft_core::TetherError;

/// Build the gateway URL: `ws(s)://server/ws`. Accepts `host:port`,
/// `ws://host:port`, or `wss://host:port`; defaults to `ws://`.
pub fn gateway_url(server: &str) -> Result<String, TetherError> {
    let s = server.trim();
    if s.is_empty() {
        return Err(TetherError::Invalid("server required".to_string()));
    }
    if s.len() > 128 {
        return Err(TetherError::Invalid("server too long".to_string()));
    }
    if s.starts_with("ws://") || s.starts_with("wss://") {
        return Ok(format!("{s}/ws"));
    }
    Ok(format!("ws://{s}/ws"))
}

/// Bridge request the browser sends as the first WebSocket text message.
pub fn bridge_request_json(id: &str, to: &str) -> Result<String, TetherError> {
    if id.trim().is_empty() || to.trim().is_empty() {
        return Err(TetherError::Invalid("bridge needs id and to".to_string()));
    }
    serde_json::to_string(&serde_json::json!({"op": "bridge", "id": id, "to": to}))
        .map_err(|e| TetherError::Invalid(format!("bridge encode: {e}")))
}

/// True when a gateway text reply is `{"ok":true}`.
pub fn is_ok_reply(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text)
        .map(|v| v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false))
        .unwrap_or(false)
}

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn web_gateway_url(server: &str) -> String {
    gateway_url(server).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_url_shapes() {
        assert!(gateway_url("127.0.0.1:21127").unwrap_or_default() == "ws://127.0.0.1:21127/ws");
        assert!(
            gateway_url("wss://example.com:443").unwrap_or_default() == "wss://example.com:443/ws"
        );
        assert!(gateway_url("").is_err());
    }

    #[test]
    fn bridge_request_roundtrip() {
        let s = bridge_request_json("browser-1", "host-1").unwrap_or_default();
        assert!(s.contains("browser-1") && s.contains("host-1"));
        assert!(bridge_request_json("", "host-1").is_err());
        assert!(is_ok_reply(r#"{"ok":true}"#));
        assert!(!is_ok_reply(r#"{"ok":false}"#));
        assert!(!is_ok_reply("junk"));
    }
}
