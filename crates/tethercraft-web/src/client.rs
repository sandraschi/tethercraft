//! Browser client driver (WASM only).
//!
//! Owns the WebSocket and drives [`crate::WebHandshake`] through it. No
//! handwritten JavaScript app logic: the browser events are handled here with
//! `web-sys`, and `index.html` only boots the generated module.
//!
//! v1 flow: open WS -> send bridge JSON -> on ok send pairing hello -> drive
//! the handshake -> on `SessionStart` publish the TOFU words and switch to
//! sealed frames. Frames are counted and the last H.264 NAL is kept for the
//! WebCodecs path that lands next.

use std::cell::RefCell;
use std::rc::Rc;

use ed25519_dalek::SigningKey;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{BinaryType, MessageEvent, WebSocket};

use crate::{
    bridge_request_json, fingerprint_words, gateway_url, is_ok_reply, FrameWriter, SealedReader,
    WebAuth, WebHandshake, WireBuffer,
};
use tethercraft_proto::{Envelope, MessageKind};

enum Phase {
    AwaitOpen,
    AwaitBridgeOk,
    Handshake,
    Live,
    Failed,
}

struct Driver {
    ws: Option<WebSocket>,
    handshake: Option<WebHandshake>,
    wire: WireBuffer,
    sealed: Option<SealedReader>,
    writer: Option<FrameWriter>,
    phase: Phase,
    auth: Option<WebAuth>,
    frames: u32,
    last_nal: Vec<u8>,
    status: String,
    peer: String,
    password: Vec<u8>,
    expected_key: Option<[u8; 32]>,
}

impl Driver {
    fn new(peer: String, password: Vec<u8>, expected_key: Option<[u8; 32]>) -> Self {
        Self {
            ws: None,
            handshake: None,
            wire: WireBuffer::new(),
            sealed: None,
            writer: None,
            phase: Phase::AwaitOpen,
            auth: None,
            frames: 0,
            last_nal: Vec::new(),
            status: "connecting".to_string(),
            peer,
            password,
            expected_key,
        }
    }

    fn set_status(&mut self, s: &str) {
        self.status = s.to_string();
        publish("tc-status", s);
    }

    fn send_text(&self, text: &str) {
        if let Some(ws) = &self.ws {
            if ws.send_with_str(text).is_err() {
                publish("tc-status", "send failed");
            }
        }
    }

    fn send_binary(&self, bytes: &[u8]) {
        if let Some(ws) = &self.ws {
            if ws.send_with_u8_array(bytes).is_err() {
                publish("tc-status", "send failed");
            }
        }
    }

    fn on_open(&mut self) {
        let my_id = format!("web-{}", hex::encode(random4()));
        let req = match bridge_request_json(&my_id, &self.peer) {
            Ok(r) => r,
            Err(e) => {
                self.fail(&format!("bridge request: {e}"));
                return;
            }
        };
        self.send_text(&req);
        self.phase = Phase::AwaitBridgeOk;
        self.set_status("waiting for host");
    }

    fn on_text(&mut self, text: &str) {
        match self.phase {
            Phase::AwaitBridgeOk => {
                if !is_ok_reply(text) {
                    self.fail("gateway refused the bridge (host not waiting?)");
                    return;
                }
                let signing = match new_signing_key() {
                    Ok(k) => k,
                    Err(e) => {
                        self.fail(&format!("keygen: {e}"));
                        return;
                    }
                };
                let mut hs = match WebHandshake::new(
                    "tethercraft-web",
                    signing,
                    &self.password,
                    self.expected_key,
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        self.fail(&format!("handshake init: {e}"));
                        return;
                    }
                };
                let hello = match hs.hello() {
                    Ok(b) => b,
                    Err(e) => {
                        self.fail(&format!("hello: {e}"));
                        return;
                    }
                };
                self.handshake = Some(hs);
                self.send_binary(&hello);
                self.phase = Phase::Handshake;
                self.set_status("pairing");
            }
            _ => {
                self.set_status(text);
            }
        }
    }

    fn on_binary(&mut self, data: &[u8]) {
        match self.phase {
            Phase::Handshake | Phase::Live => self.pump(data),
            _ => {}
        }
    }

    /// Split frames first, then decode each with the stage that owns it. One
    /// chunk may carry the plain proof and the sealed SessionStart, so the
    /// stage switch must not drop the earlier frame.
    fn pump(&mut self, data: &[u8]) {
        self.wire.push(data);
        while let Some(step) = self.wire.next_body() {
            let body = match step {
                Ok(b) => b,
                Err(e) => {
                    self.fail(&format!("frame: {e}"));
                    return;
                }
            };
            let env = match self.sealed.as_mut() {
                Some(s) => match s.open(&body) {
                    Ok(e) => e,
                    Err(e) => {
                        self.fail(&format!("sealed frame: {e}"));
                        return;
                    }
                },
                None => match Envelope::decode(&body) {
                    Ok(e) => e,
                    Err(e) => {
                        self.fail(&format!("frame: {e}"));
                        return;
                    }
                },
            };
            if self.sealed.is_some() {
                if matches!(env.kind, MessageKind::SessionStart) {
                    if let Err(e) = self.finish_handshake(&env) {
                        self.fail(&e);
                        return;
                    }
                } else {
                    self.handle_live(&env);
                }
            } else {
                match self.drive_handshake(&env) {
                    Ok(Some(bytes)) => self.send_binary(&bytes),
                    Ok(None) => {}
                    Err(e) => {
                        self.fail(&format!("handshake: {e}"));
                        return;
                    }
                }
            }
        }
    }

    fn drive_handshake(&mut self, env: &Envelope) -> Result<Option<Vec<u8>>, String> {
        let hs = match self.handshake.as_mut() {
            Some(h) => h,
            None => return Err("handshake missing".to_string()),
        };
        let raw = env.encode().map_err(|e| e.to_string())?;
        match env.kind {
            MessageKind::PairingWelcome => {
                let out = hs.accept_welcome(&raw).map_err(|e| e.to_string())?;
                Ok(Some(out))
            }
            MessageKind::PakeB => {
                let out = hs.accept_pake(&raw).map_err(|e| e.to_string())?;
                Ok(Some(out))
            }
            MessageKind::OtpProof => {
                let keys = hs.accept_proof(&raw).map_err(|e| e.to_string())?;
                self.writer = Some(FrameWriter::new(keys.send));
                self.sealed = Some(SealedReader::new(keys.recv));
                Ok(None)
            }
            MessageKind::SessionEnd => {
                let why = String::from_utf8_lossy(&env.payload).to_string();
                Err(format!("host refused: {why}"))
            }
            other => Err(format!("unexpected {other:?} during handshake")),
        }
    }

    fn finish_handshake(&mut self, env: &Envelope) -> Result<(), String> {
        let hs = match self.handshake.as_mut() {
            Some(h) => h,
            None => return Err("handshake missing".to_string()),
        };
        let raw = env.encode().map_err(|e| e.to_string())?;
        let auth = hs.accept_start(&raw).map_err(|e| e.to_string())?;
        let words = fingerprint_words(&auth.host_key).join(" ");
        publish("tc-words", &words);
        let msg = if auth.first_contact {
            format!(
                "FIRST CONTACT with {}: verify these words out loud",
                auth.host_id
            )
        } else {
            format!("connected to {} (pinned key verified)", auth.host_id)
        };
        self.auth = Some(auth);
        self.phase = Phase::Live;
        self.set_status(&msg);
        Ok(())
    }

    fn handle_live(&mut self, env: &Envelope) {
        match env.kind {
            MessageKind::FrameH264 | MessageKind::Frame => {
                self.frames = self.frames.saturating_add(1);
                self.last_nal = env.payload.clone();
                if self.frames % 30 == 1 {
                    let s = format!("live: {} frames", self.frames);
                    self.set_status(&s);
                }
            }
            MessageKind::SessionEnd => {
                self.fail("host ended the session");
            }
            _ => {}
        }
    }

    fn fail(&mut self, why: &str) {
        self.phase = Phase::Failed;
        self.set_status(&format!("error: {why}"));
        if let Some(ws) = &self.ws {
            let _ = ws.close();
        }
    }
}

fn publish(id: &str, text: &str) {
    let Some(win) = web_sys::window() else {
        return;
    };
    let Some(doc) = win.document() else {
        return;
    };
    if let Some(el) = doc.get_element_by_id(id) {
        el.set_text_content(Some(text));
    }
}

fn random4() -> [u8; 4] {
    let mut b = [0u8; 4];
    let _ = getrandom::getrandom(&mut b);
    b
}

fn new_signing_key() -> Result<SigningKey, String> {
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed).map_err(|e| format!("rng: {e}"))?;
    Ok(SigningKey::from_bytes(&seed))
}

fn parse_hex_key(s: &str) -> Option<[u8; 32]> {
    let t = s.trim();
    if t.len() != 64 {
        return None;
    }
    let raw = hex::decode(t).ok()?;
    if raw.len() != 32 {
        return None;
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&raw);
    Some(out)
}

/// Connect the browser to `peer` through the gateway at `server`.
/// `expected_key_hex` is the pinned host key (64 hex chars) or empty for TOFU.
#[wasm_bindgen]
pub fn web_connect(
    server: &str,
    peer: &str,
    password: &str,
    expected_key_hex: &str,
) -> Result<(), JsValue> {
    let url = gateway_url(server).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let expected = parse_hex_key(expected_key_hex);
    let driver = Rc::new(RefCell::new(Driver::new(
        peer.to_string(),
        password.as_bytes().to_vec(),
        expected,
    )));

    let ws = WebSocket::new(&url).map_err(|_| JsValue::from_str("bad gateway url"))?;
    ws.set_binary_type(BinaryType::Arraybuffer);

    let d_open = driver.clone();
    let onopen = Closure::<dyn FnMut()>::new(move || {
        if let Ok(mut d) = d_open.try_borrow_mut() {
            d.on_open();
        }
    });
    ws.set_onopen(Some(onopen.as_ref().unchecked_ref()));

    let d_msg = driver.clone();
    let onmessage = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
        let Ok(mut d) = d_msg.try_borrow_mut() else {
            return;
        };
        if let Some(text) = ev.data().as_string() {
            d.on_text(&text);
        } else if let Ok(buf) = ev.data().dyn_into::<js_sys::ArrayBuffer>() {
            let arr = js_sys::Uint8Array::new(&buf);
            d.on_binary(&arr.to_vec());
        }
    });
    ws.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));

    let d_err = driver.clone();
    let onerror = Closure::<dyn FnMut()>::new(move || {
        if let Ok(mut d) = d_err.try_borrow_mut() {
            d.fail("websocket error");
        }
    });
    ws.set_onerror(Some(onerror.as_ref().unchecked_ref()));

    let d_close = driver.clone();
    let onclose = Closure::<dyn FnMut()>::new(move || {
        if let Ok(mut d) = d_close.try_borrow_mut() {
            if !matches!(d.phase, Phase::Failed) {
                d.set_status("closed");
            }
        }
    });
    ws.set_onclose(Some(onclose.as_ref().unchecked_ref()));

    // Closures must outlive this call: leak them onto the window for the page
    // lifetime. One client per page in v1.
    onopen.forget();
    onmessage.forget();
    onerror.forget();
    onclose.forget();

    if let Ok(mut d) = driver.try_borrow_mut() {
        d.ws = Some(ws);
    }
    Ok(())
}
