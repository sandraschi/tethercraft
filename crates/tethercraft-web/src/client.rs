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
use web_sys::{BinaryType, CanvasRenderingContext2d, HtmlCanvasElement, MessageEvent, WebSocket};

use crate::{
    bridge_request_json, chat_envelope, fingerprint_words, gateway_url, host_button,
    input_envelope, is_ok_reply, vk_from_code, FrameWriter, SealedReader, WebAuth, WebHandshake,
    WireBuffer,
};
use tethercraft_input::InputEvent;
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
    status: String,
    peer: String,
    password: Vec<u8>,
    expected_key: Option<[u8; 32]>,
    decoder: Option<JsValue>,
    canvas: Option<HtmlCanvasElement>,
    ctx: Option<CanvasRenderingContext2d>,
    ts: i64,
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
            status: "connecting".to_string(),
            peer,
            password,
            expected_key,
            decoder: None,
            canvas: None,
            ctx: None,
            ts: 0,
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
            MessageKind::FrameH264 => {
                self.frames = self.frames.saturating_add(1);
                self.decode_h264(&env.payload);
                if self.frames % 30 == 1 {
                    let s = format!("live: {} frames", self.frames);
                    self.set_status(&s);
                }
            }
            MessageKind::Frame => {
                // Raw RGBA fallback: width/height little-endian, then pixels.
                self.frames = self.frames.saturating_add(1);
                self.draw_rgba(&env.payload);
            }
            MessageKind::SessionEnd => {
                self.fail("host ended the session");
            }
            _ => {}
        }
    }

    fn ensure_decoder(&mut self) -> bool {
        if self.decoder.is_some() {
            return true;
        }
        let Some(canvas) = self.canvas.clone() else {
            return false;
        };
        let Some(ctx) = self.ctx.clone() else {
            return false;
        };
        let global = js_sys::global();
        let ctor = match js_sys::Reflect::get(&global, &JsValue::from_str("VideoDecoder"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        {
            Some(f) => f,
            None => return false,
        };
        let draw_canvas = canvas.clone();
        let draw_ctx = ctx.clone();
        let output = Closure::<dyn FnMut(JsValue)>::new(move |frame: JsValue| {
            let w = js_sys::Reflect::get(&frame, &JsValue::from_str("displayWidth"))
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as u32;
            let h = js_sys::Reflect::get(&frame, &JsValue::from_str("displayHeight"))
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as u32;
            if w > 0 && h > 0 && (draw_canvas.width() != w || draw_canvas.height() != h) {
                draw_canvas.set_width(w);
                draw_canvas.set_height(h);
            }
            let this: &JsValue = draw_ctx.as_ref();
            if let Ok(f) = js_sys::Reflect::get(this, &JsValue::from_str("drawImage"))
                .and_then(|v| v.dyn_into::<js_sys::Function>())
            {
                let _ = f.call3(this, &frame, &JsValue::from(0), &JsValue::from(0));
            }
            if let Ok(close) = js_sys::Reflect::get(&frame, &JsValue::from_str("close"))
                .and_then(|v| v.dyn_into::<js_sys::Function>())
            {
                let _ = close.call0(&frame);
            }
        });
        let err = Closure::<dyn FnMut(JsValue)>::new(move |e: JsValue| {
            publish("tc-status", &format!("decoder error: {e:?}"));
        });
        let init = js_sys::Object::new();
        if js_sys::Reflect::set(&init, &JsValue::from_str("output"), output.as_ref()).is_err() {
            return false;
        }
        if js_sys::Reflect::set(&init, &JsValue::from_str("error"), err.as_ref()).is_err() {
            return false;
        }
        let args = js_sys::Array::of1(&init);
        let decoder = match js_sys::Reflect::construct(&ctor, &args) {
            Ok(d) => d,
            Err(_) => return false,
        };
        let cfg = js_sys::Object::new();
        let _ = js_sys::Reflect::set(
            &cfg,
            &JsValue::from_str("codec"),
            &JsValue::from_str("avc1.42E01E"),
        );
        let _ = js_sys::Reflect::set(
            &cfg,
            &JsValue::from_str("optimizeForLatency"),
            &JsValue::TRUE,
        );
        let configure = match js_sys::Reflect::get(&decoder, &JsValue::from_str("configure"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        {
            Some(f) => f,
            None => return false,
        };
        if configure.call1(&decoder, &cfg).is_err() {
            return false;
        }
        output.forget();
        err.forget();
        self.decoder = Some(decoder);
        true
    }

    fn decode_h264(&mut self, payload: &[u8]) {
        if payload.is_empty() || !self.ensure_decoder() {
            return;
        }
        let global = js_sys::global();
        let ctor = match js_sys::Reflect::get(&global, &JsValue::from_str("EncodedVideoChunk"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        {
            Some(f) => f,
            None => return,
        };
        let init = js_sys::Object::new();
        let ty = if is_keyframe(payload) { "key" } else { "delta" };
        let _ = js_sys::Reflect::set(&init, &JsValue::from_str("type"), &JsValue::from_str(ty));
        self.ts = self.ts.wrapping_add(33_000);
        let _ = js_sys::Reflect::set(
            &init,
            &JsValue::from_str("timestamp"),
            &JsValue::from_f64(self.ts as f64),
        );
        let arr = js_sys::Uint8Array::from(payload);
        let _ = js_sys::Reflect::set(&init, &JsValue::from_str("data"), arr.as_ref());
        let args = js_sys::Array::of1(&init);
        let chunk = match js_sys::Reflect::construct(&ctor, &args) {
            Ok(c) => c,
            Err(_) => return,
        };
        let Some(decoder) = self.decoder.as_ref() else {
            return;
        };
        if let Ok(decode) = js_sys::Reflect::get(decoder, &JsValue::from_str("decode"))
            .and_then(|v| v.dyn_into::<js_sys::Function>())
        {
            let _ = decode.call1(decoder, &chunk);
        }
    }

    fn draw_rgba(&mut self, _payload: &[u8]) {
        // Raw RGBA frames are accepted by the protocol; v1 renders H.264 only.
    }

    fn send_input(&mut self, ev: InputEvent) {
        let env = match input_envelope(&ev) {
            Ok(e) => e,
            Err(_) => return,
        };
        let Some(w) = self.writer.as_mut() else {
            return;
        };
        if let Ok(frame) = w.frame(&env) {
            self.send_binary(&frame);
        }
    }

    fn send_chat(&mut self, text: &str) {
        let env = match chat_envelope(text) {
            Ok(e) => e,
            Err(_) => return,
        };
        let Some(w) = self.writer.as_mut() else {
            return;
        };
        if let Ok(frame) = w.frame(&env) {
            self.send_binary(&frame);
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

/// True when the first NAL in an Annex-B payload is an IDR slice. The host
/// sends one access unit per `FrameH264` message.
fn is_keyframe(payload: &[u8]) -> bool {
    let mut i = 0usize;
    while i + 3 < payload.len() {
        if payload[i] == 0 && payload[i + 1] == 0 {
            let header_at = if payload[i + 2] == 1 {
                i + 3
            } else if payload[i + 2] == 0 && payload[i + 3] == 1 {
                i + 4
            } else {
                i += 1;
                continue;
            };
            if header_at < payload.len() {
                return payload[header_at] & 0x1F == 5;
            }
        }
        i += 1;
    }
    false
}

/// for Rust memory.
/// for Rust memory.
/// for Rust memory.
/// for Rust memory.
/// for Rust memory.
/// for Rust memory.
/// for Rust memory.
/// for Rust memory.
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

/// Attach the canvas and input listeners. Returns false when the page has no
/// `tc-screen` canvas, in which case the session still runs headless.
fn attach_ui(driver: &Rc<RefCell<Driver>>) -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    let Some(doc) = win.document() else {
        return false;
    };
    let Some(el) = doc.get_element_by_id("tc-screen") else {
        return false;
    };
    let Ok(canvas) = el.dyn_into::<HtmlCanvasElement>() else {
        return false;
    };
    let Ok(Some(ctx_obj)) = canvas.get_context("2d") else {
        return false;
    };
    let Ok(ctx) = ctx_obj.dyn_into::<CanvasRenderingContext2d>() else {
        return false;
    };
    if let Ok(mut d) = driver.try_borrow_mut() {
        d.canvas = Some(canvas.clone());
        d.ctx = Some(ctx);
    }

    // Mouse move.
    let d_move = driver.clone();
    let c_move = canvas.clone();
    let on_move = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |ev: web_sys::MouseEvent| {
        if let Ok(mut d) = d_move.try_borrow_mut() {
            let (x, y) = map_coords(&c_move, &ev);
            d.send_input(InputEvent::MouseMove { x, y });
        }
    });
    let _ = canvas.add_event_listener_with_callback("mousemove", on_move.as_ref().unchecked_ref());
    on_move.forget();

    // Mouse button (down only: the host injects a full click).
    let d_btn = driver.clone();
    let on_down = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |ev: web_sys::MouseEvent| {
        let Some(button) = host_button(ev.button()) else {
            return;
        };
        if let Ok(mut d) = d_btn.try_borrow_mut() {
            d.send_input(InputEvent::MouseClick { button });
        }
    });
    let _ = canvas.add_event_listener_with_callback("mousedown", on_down.as_ref().unchecked_ref());
    on_down.forget();

    // Wheel.
    let d_wheel = driver.clone();
    let on_wheel =
        Closure::<dyn FnMut(web_sys::WheelEvent)>::new(move |ev: web_sys::WheelEvent| {
            ev.prevent_default();
            let dy = -((ev.delta_y() / 100.0) as i32);
            let dx = -((ev.delta_x() / 100.0) as i32);
            if let Ok(mut d) = d_wheel.try_borrow_mut() {
                d.send_input(InputEvent::MouseScroll { dx, dy });
            }
        });
    let _ = canvas.add_event_listener_with_callback("wheel", on_wheel.as_ref().unchecked_ref());
    on_wheel.forget();

    // Keyboard.
    let d_key = driver.clone();
    let on_key =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |ev: web_sys::KeyboardEvent| {
            let Some(code) = vk_from_code(&ev.code()) else {
                return;
            };
            ev.prevent_default();
            if let Ok(mut d) = d_key.try_borrow_mut() {
                d.send_input(InputEvent::Key { code, down: true });
            }
        });
    let _ = doc.add_event_listener_with_callback("keydown", on_key.as_ref().unchecked_ref());
    on_key.forget();

    let d_keyup = driver.clone();
    let on_keyup =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |ev: web_sys::KeyboardEvent| {
            let Some(code) = vk_from_code(&ev.code()) else {
                return;
            };
            ev.prevent_default();
            if let Ok(mut d) = d_keyup.try_borrow_mut() {
                d.send_input(InputEvent::Key { code, down: false });
            }
        });
    let _ = doc.add_event_listener_with_callback("keyup", on_keyup.as_ref().unchecked_ref());
    on_keyup.forget();

    // Optional chat box: Enter sends the text, then clears the field.
    if let Some(chat_el) = doc.get_element_by_id("tc-chat") {
        if let Ok(input) = chat_el.dyn_into::<web_sys::HtmlInputElement>() {
            let d_chat = driver.clone();
            let field = input.clone();
            let on_chat = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
                move |ev: web_sys::KeyboardEvent| {
                    if ev.key() != "Enter" {
                        return;
                    }
                    ev.prevent_default();
                    let text = field.value();
                    if text.trim().is_empty() {
                        return;
                    }
                    if let Ok(mut d) = d_chat.try_borrow_mut() {
                        d.send_chat(&text);
                    }
                    field.set_value("");
                },
            );
            let _ =
                input.add_event_listener_with_callback("keydown", on_chat.as_ref().unchecked_ref());
            on_chat.forget();
        }
    }
    true
}

/// Map a pointer event from CSS pixels to the streamed frame's pixel grid.
fn map_coords(canvas: &HtmlCanvasElement, ev: &web_sys::MouseEvent) -> (i32, i32) {
    let css_w = canvas.client_width().max(1) as f64;
    let css_h = canvas.client_height().max(1) as f64;
    let scale_x = canvas.width() as f64 / css_w;
    let scale_y = canvas.height() as f64 / css_h;
    let x = (ev.offset_x() as f64 * scale_x).round() as i32;
    let y = (ev.offset_y() as f64 * scale_y).round() as i32;
    (x, y)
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
    attach_ui(&driver);
    Ok(())
}
