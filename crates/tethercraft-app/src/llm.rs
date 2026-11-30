//! Local LLM calls without new dependencies: plain HTTP/1.0 over TcpStream
//! to an Ollama-compatible `/api/chat` endpoint (`stream: false`).
//! Used by the in-window "Summarize session" button. Every failure is a
//! readable string, never silent: no model configured and no reachable
//! endpoint are normal states, not errors to hide.

use std::io::{Read, Write};
use std::time::Duration;
use tethercraft_core::TetherError;

/// Split `http://host:port` (port optional, default 11434). Only plain HTTP
/// loopback-style endpoints are supported; no TLS, no auth headers.
fn split_endpoint(endpoint: &str) -> Result<(String, u16), TetherError> {
    let rest = endpoint
        .trim()
        .strip_prefix("http://")
        .ok_or_else(|| TetherError::Invalid("LLM endpoint must start with http://".to_string()))?;
    let rest = rest.trim_end_matches('/');
    if rest.is_empty() || rest.contains(' ') {
        return Err(TetherError::Invalid("empty LLM host".to_string()));
    }
    // One optional :port suffix; anything else is not a host we dial.
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && !h.contains(':') && !p.is_empty() => {
            let port: u16 = p
                .parse()
                .map_err(|_| TetherError::Invalid(format!("bad LLM port in {endpoint}")))?;
            (h.to_string(), port)
        }
        _ if !rest.contains(':') => (rest.to_string(), 11434),
        _ => {
            return Err(TetherError::Invalid(
                "LLM endpoint must look like http://host:port".to_string(),
            ));
        }
    };
    Ok((host, port))
}

/// Build the HTTP/1.0 POST body and headers for one non-streaming chat call.
pub fn build_request(model: &str, prompt: &str) -> Result<String, TetherError> {
    if model.trim().is_empty() {
        return Err(TetherError::Invalid(
            "set an LLM model in Settings first".to_string(),
        ));
    }
    let body = serde_json::json!({
        "model": model.trim(),
        "messages": [{"role": "user", "content": prompt}],
        "stream": false,
    })
    .to_string();
    Ok(format!(
        "POST /api/chat HTTP/1.0\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    ))
}

/// Pull the assistant text out of an Ollama `/api/chat` reply, or an
/// OpenAI-style `choices[0].message.content` reply.
pub fn parse_response(body: &str) -> Result<String, TetherError> {
    let v: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| TetherError::Invalid(format!("LLM reply not JSON: {e}")))?;
    if let Some(text) = v
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
    {
        return Ok(text.to_string());
    }
    if let Some(text) = v
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
    {
        return Ok(text.to_string());
    }
    if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
        return Err(TetherError::Invalid(format!("LLM server says: {err}")));
    }
    Err(TetherError::Invalid(
        "LLM reply has no message content".to_string(),
    ))
}

/// POST one prompt, return the assistant text. Blocking: callers run this on
/// a worker thread so the window never freezes.
pub fn chat_once(endpoint: &str, model: &str, prompt: &str) -> Result<String, TetherError> {
    let (host, port) = split_endpoint(endpoint)?;
    let request = build_request(model, prompt)?;
    let addr = format!("{host}:{port}");
    let mut stream = std::net::TcpStream::connect_timeout(
        &addr
            .parse()
            .map_err(|_| TetherError::Invalid(format!("cannot resolve LLM host {addr}")))?,
        Duration::from_secs(10),
    )
    .map_err(|e| TetherError::Invalid(format!("LLM unreachable at {addr}: {e}")))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .map_err(|e| TetherError::Invalid(format!("LLM socket: {e}")))?;
    stream
        .write_all(request.as_bytes())
        .map_err(|e| TetherError::Invalid(format!("LLM send: {e}")))?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| TetherError::Invalid(format!("LLM read: {e}")))?;
    let text = String::from_utf8_lossy(&raw);
    let body = match text.split_once("\r\n\r\n") {
        Some((_, b)) => b,
        None => text.as_ref(),
    };
    parse_response(body)
}

/// Build the summarization prompt from caller instructions plus the audit
/// tail. Pure function, tested.
pub fn summarize_prompt(instructions: &str, audit: &[String]) -> String {
    let mut p = String::new();
    let instructions = instructions.trim();
    if instructions.is_empty() {
        p.push_str("Summarize in 3 short bullets: what the user did, anything denied or failed, anything security-relevant.\n");
    } else {
        p.push_str(instructions);
        p.push('\n');
    }
    p.push_str("Session audit log lines:\n");
    for line in audit.iter().rev().take(40).rev() {
        p.push_str("- ");
        p.push_str(line);
        p.push('\n');
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_splits() {
        assert!(
            split_endpoint("http://127.0.0.1:11434").ok() == Some(("127.0.0.1".to_string(), 11434))
        );
        assert!(split_endpoint("http://localhost").ok() == Some(("localhost".to_string(), 11434)));
        assert!(split_endpoint("https://x:1").is_err());
        assert!(split_endpoint("http://:1").is_err());
    }

    #[test]
    fn request_needs_model() {
        assert!(build_request("", "hi").is_err());
        let req = build_request("gemma3:4b", "hi").unwrap_or_default();
        assert!(req.contains("\"stream\":false"));
        assert!(req.contains("gemma3:4b"));
        assert!(req.starts_with("POST /api/chat HTTP/1.0\r\n"));
    }

    #[test]
    fn parses_both_reply_shapes() {
        let ollama = r#"{"message":{"content":"all quiet"}}"#;
        assert!(parse_response(ollama).unwrap_or_default() == "all quiet");
        let openai = r#"{"choices":[{"message":{"content":"loud"}}]}"#;
        assert!(parse_response(openai).unwrap_or_default() == "loud");
        assert!(parse_response(r#"{"error":"no model"}"#).is_err());
        assert!(parse_response("junk").is_err());
    }

    #[test]
    fn prompt_mentions_bullets() {
        let p = summarize_prompt("", &["a denied: x".to_string()]);
        assert!(p.contains("3 short bullets"));
        assert!(p.contains("a denied: x"));
        let q = summarize_prompt("Be terse.", &["a denied: x".to_string()]);
        assert!(q.contains("Be terse."));
        assert!(!q.contains("3 short bullets"));
    }
}
