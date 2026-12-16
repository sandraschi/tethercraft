//! C-ABI static library for iPadOS / iOS (SwiftUI + Apple VideoToolbox) and
//! embedded TetherCraft controllers.
//!
//! Zero OpenH264 / GUI / SQLite dependencies: exposes QUIC/UDP + TCP dialing,
//! SPAKE2 + Ed25519 key pinning + ChaCha20-Poly1305 E2E encryption, raw H.264
//! Annex-B NAL delivery (for hardware `VTDecompressionSession`), decoded PCM16
//! audio (from 4:1 IMA-ADPCM QUIC datagrams), and touch/mouse/keyboard input.
#![allow(unsafe_code)]

use std::ffi::{c_char, CStr};
use std::ptr;
use std::time::Duration;

use tethercraft_input::InputEvent;
use tethercraft_net::session::{self, SessionStream};
use tethercraft_proto::{Envelope, MessageKind, QualitySetReq};

pub const TETHER_FRAME_RGBA: u8 = 0;
pub const TETHER_FRAME_H264: u8 = 1;
pub const TETHER_FRAME_AUDIO_PCM16: u8 = 2;

/// Opaque FFI handle owning a live E2E-encrypted `SessionStream`.
pub struct TetherSession {
    sess: SessionStream,
    my_pub: [u8; 32],
}

fn write_cstr(dst: *mut c_char, cap: usize, msg: &str) {
    if dst.is_null() || cap == 0 {
        return;
    }
    let bytes = msg.as_bytes();
    let n = bytes.len().min(cap - 1);
    // SAFETY: Caller provides a valid writable buffer of `cap` bytes.
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast::<u8>(), n);
        *dst.add(n) = 0;
    }
}

fn read_cstr<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees NUL-terminated UTF-8 C string.
    unsafe { CStr::from_ptr(p).to_str().ok() }
}

/// Dial a TetherCraft host (`host:21120` or `quic://host:21120`) and run the
/// SPAKE2 + ChaCha20-Poly1305 E2E handshake.
///
/// # Safety
/// Pointer parameters must be valid per `include/tethercraft_ffi.h`.
#[no_mangle]
pub unsafe extern "C" fn tether_connect(
    addr: *const c_char,
    password: *const c_char,
    expected_host_key_32: *const u8,
    out_words_buf: *mut c_char,
    out_words_len: usize,
    out_host_key_32: *mut u8,
    err_buf: *mut c_char,
    err_len: usize,
) -> *mut TetherSession {
    let Some(addr_s) = read_cstr(addr) else {
        write_cstr(err_buf, err_len, "null or non-UTF8 addr");
        return ptr::null_mut();
    };
    let Some(pw_s) = read_cstr(password) else {
        write_cstr(err_buf, err_len, "null or non-UTF8 password");
        return ptr::null_mut();
    };
    let expected = if expected_host_key_32.is_null() {
        None
    } else {
        let mut arr = [0u8; 32];
        // SAFETY: Caller guarantees 32 readable bytes when non-null.
        unsafe {
            ptr::copy_nonoverlapping(expected_host_key_32, arr.as_mut_ptr(), 32);
        }
        Some(arr)
    };

    let signing = match tethercraft_net::generate_device_key() {
        Ok(k) => k,
        Err(e) => {
            write_cstr(err_buf, err_len, &format!("keygen: {e}"));
            return ptr::null_mut();
        }
    };
    let my_pub = tethercraft_net::public_key_bytes(&signing);

    let mut sess = match session::dial_session(addr_s, expected, Duration::from_secs(10)) {
        Ok(s) => s,
        Err(e) => {
            write_cstr(err_buf, err_len, &format!("dial: {e}"));
            return ptr::null_mut();
        }
    };

    let auth = match session::controller_handshake(
        &mut sess,
        "tethercraft-ios",
        &signing,
        pw_s.as_bytes(),
        expected,
    ) {
        Ok(a) => a,
        Err(e) => {
            write_cstr(err_buf, err_len, &format!("handshake: {e}"));
            return ptr::null_mut();
        }
    };

    let _ = sess.set_frame_timeouts();
    let words = auth.host_words.join(" ");
    write_cstr(out_words_buf, out_words_len, &words);
    if !out_host_key_32.is_null() {
        // SAFETY: Caller guarantees 32 writable bytes when non-null.
        unsafe {
            ptr::copy_nonoverlapping(auth.host_key.as_ptr(), out_host_key_32, 32);
        }
    }

    Box::into_raw(Box::new(TetherSession { sess, my_pub }))
}

/// Receive the next video or audio frame within `timeout_ms`.
///
/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`; output pointers
/// must be non-null and `buf` must have at least `buf_cap` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn tether_next_frame(
    sess: *mut TetherSession,
    timeout_ms: u32,
    out_w: *mut u32,
    out_h: *mut u32,
    out_kind: *mut u8,
    buf: *mut u8,
    buf_cap: usize,
) -> i32 {
    if sess.is_null() || out_w.is_null() || out_h.is_null() || out_kind.is_null() || buf.is_null() {
        return -1;
    }
    // SAFETY: Caller guarantees exclusive access to live `TetherSession`.
    let st = unsafe { &mut *sess };
    let wait = Duration::from_millis(u64::from(timeout_ms.max(1)));
    let env = match st.sess.recv_envelope_wait(wait) {
        Ok(Some(e)) => e,
        Ok(None) => return 0,
        Err(_) => return -1,
    };

    let (kind, w, h, bytes): (u8, u32, u32, Vec<u8>) = match env.kind {
        MessageKind::FrameH264 => match session::decode_frame_h264(&env.payload) {
            Ok((w, h, nal)) => (TETHER_FRAME_H264, w, h, nal),
            Err(_) => return 0,
        },
        MessageKind::Frame => match session::decode_frame(&env.payload) {
            Ok((w, h, rgba)) => (TETHER_FRAME_RGBA, w, h, rgba),
            Err(_) => return 0,
        },
        MessageKind::AudioFrame => match session::decode_audio_frame_pcm(&env.payload) {
            Ok((rate, ch, pcm)) => (TETHER_FRAME_AUDIO_PCM16, rate, u32::from(ch), pcm),
            Err(_) => return 0,
        },
        MessageKind::SessionEnd => return -1,
        _ => return 0,
    };

    if bytes.len() > buf_cap {
        return -2;
    }
    // SAFETY: Caller guarantees valid output pointers and `buf_cap >= bytes.len()`.
    unsafe {
        *out_w = w;
        *out_h = h;
        *out_kind = kind;
        ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
    }
    bytes.len() as i32
}

fn send_input_event(sess: *mut TetherSession, kind: MessageKind, ev: &InputEvent) -> i32 {
    if sess.is_null() {
        return -1;
    }
    // SAFETY: Caller guarantees valid `TetherSession`.
    let st = unsafe { &mut *sess };
    let Ok(payload) = session::json_bytes(ev) else {
        return -1;
    };
    match st
        .sess
        .send_envelope(&Envelope::new(kind, st.my_pub, payload))
    {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_send_mouse_move(sess: *mut TetherSession, x: i32, y: i32) -> i32 {
    send_input_event(
        sess,
        MessageKind::InputEvent,
        &InputEvent::MouseMove { x, y },
    )
}

/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_send_mouse_delta(
    sess: *mut TetherSession,
    dx: i32,
    dy: i32,
) -> i32 {
    send_input_event(
        sess,
        MessageKind::InputEvent,
        &InputEvent::MouseDelta { dx, dy },
    )
}

/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_send_mouse_click(sess: *mut TetherSession, button: u8) -> i32 {
    send_input_event(
        sess,
        MessageKind::InputEvent,
        &InputEvent::MouseClick { button },
    )
}

/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_send_mouse_scroll(
    sess: *mut TetherSession,
    dx: i32,
    dy: i32,
) -> i32 {
    send_input_event(
        sess,
        MessageKind::InputEvent,
        &InputEvent::MouseScroll { dx, dy },
    )
}

/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_send_touch_tap(sess: *mut TetherSession, x: i32, y: i32) -> i32 {
    send_input_event(sess, MessageKind::TouchTap, &InputEvent::TouchTap { x, y })
}

/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_send_touch_hold(sess: *mut TetherSession, x: i32, y: i32) -> i32 {
    send_input_event(
        sess,
        MessageKind::TouchHold,
        &InputEvent::TouchHold { x, y },
    )
}

/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_send_touch_swipe(
    sess: *mut TetherSession,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) -> i32 {
    send_input_event(
        sess,
        MessageKind::TouchSwipe,
        &InputEvent::TouchSwipe { x0, y0, x1, y1 },
    )
}

/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_send_key(sess: *mut TetherSession, vk_code: u32, down: u8) -> i32 {
    send_input_event(
        sess,
        MessageKind::InputEvent,
        &InputEvent::Key {
            code: vk_code,
            down: down != 0,
        },
    )
}

/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_send_gamepad(
    sess: *mut TetherSession,
    index: u8,
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    thumb_lx: i16,
    thumb_ly: i16,
    thumb_rx: i16,
    thumb_ry: i16,
) -> i32 {
    send_input_event(
        sess,
        MessageKind::InputEvent,
        &InputEvent::Gamepad(tethercraft_input::GamepadState {
            index,
            buttons,
            left_trigger,
            right_trigger,
            thumb_lx,
            thumb_ly,
            thumb_rx,
            thumb_ry,
        }),
    )
}

/// # Safety
/// `sess` must be a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_send_quality(
    sess: *mut TetherSession,
    fps: u8,
    bitrate_kbps: u32,
) -> i32 {
    if sess.is_null() {
        return -1;
    }
    // SAFETY: Caller guarantees valid `TetherSession`.
    let st = unsafe { &mut *sess };
    let Ok(payload) = session::json_bytes(&QualitySetReq { fps, bitrate_kbps }) else {
        return -1;
    };
    match st
        .sess
        .send_envelope(&Envelope::new(MessageKind::QualitySet, st.my_pub, payload))
    {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

/// # Safety
/// `sess` must be NULL or a live pointer returned by `tether_connect`.
#[no_mangle]
pub unsafe extern "C" fn tether_rtt_us(sess: *const TetherSession) -> u32 {
    if sess.is_null() {
        return 0;
    }
    // SAFETY: Caller guarantees valid `TetherSession`.
    let st = unsafe { &*sess };
    st.sess
        .rtt()
        .map(|d| d.as_micros().min(u32::MAX as u128) as u32)
        .unwrap_or(0)
}

/// # Safety
/// `sess` must be NULL or a live pointer returned by `tether_connect` (called once).
#[no_mangle]
pub unsafe extern "C" fn tether_disconnect(sess: *mut TetherSession) {
    if sess.is_null() {
        return;
    }
    // SAFETY: Reclaims the `Box` allocated in `tether_connect`.
    let _ = unsafe { Box::from_raw(sess) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use tethercraft_core::TetherError;
    use tethercraft_net::{public_key_bytes, LoginRateLimiter};

    #[test]
    fn ffi_quic_connect_frame_touch_and_disconnect() -> Result<(), TetherError> {
        let host_key = tethercraft_net::generate_device_key()?;
        let host_pub = public_key_bytes(&host_key);
        let listener = tethercraft_net::quic::QuicListener::bind("127.0.0.1:0", &host_key)?;
        let addr_str = format!("quic://{}", listener.local_addr());

        let srv = std::thread::spawn(move || -> Result<(), TetherError> {
            let qs = listener.accept()?;
            let mut h = SessionStream::from_quic(qs)?;
            let mut limiter = LoginRateLimiter::new(5, 60);
            let _auth = session::host_handshake(
                &mut h,
                &host_key,
                session::HostHandshake {
                    my_id: "goliath-host",
                    password: b"ipad-pass",
                    peer_label: "ipad-test",
                    fps: 60,
                    grants: Vec::new(),
                    approve: None,
                    keyboard_layout: None,
                },
                &mut limiter,
            )?;
            let nal = session::encode_frame_h264(1920, 1080, &[0x00, 0x00, 0x00, 0x01, 0x65])?;
            h.send_envelope(&Envelope::new(MessageKind::FrameH264, [0u8; 32], nal))?;
            let env = h.recv_envelope()?;
            assert!(env.kind == MessageKind::TouchTap);
            Ok(())
        });

        let c_addr =
            CString::new(addr_str).map_err(|_| TetherError::Invalid("bad cstr".to_string()))?;
        let c_pw =
            CString::new("ipad-pass").map_err(|_| TetherError::Invalid("bad cstr".to_string()))?;
        let mut words_buf = [0 as c_char; 256];
        let mut got_key = [0u8; 32];
        let mut err_buf = [0 as c_char; 256];

        // SAFETY: All pointers are valid stack buffers owned by this test.
        let sess = unsafe {
            tether_connect(
                c_addr.as_ptr(),
                c_pw.as_ptr(),
                host_pub.as_ptr(),
                words_buf.as_mut_ptr(),
                words_buf.len(),
                got_key.as_mut_ptr(),
                err_buf.as_mut_ptr(),
                err_buf.len(),
            )
        };
        assert!(!sess.is_null(), "tether_connect returned null");
        assert_eq!(got_key, host_pub);

        let mut w = 0u32;
        let mut h = 0u32;
        let mut kind = 255u8;
        let mut buf = vec![0u8; 4096];
        // SAFETY: Valid live `sess` and stack/vec buffers.
        let n = unsafe {
            tether_next_frame(
                sess,
                10_000,
                &mut w,
                &mut h,
                &mut kind,
                buf.as_mut_ptr(),
                buf.len(),
            )
        };
        assert_eq!(n, 5);
        assert_eq!(kind, TETHER_FRAME_H264);
        assert_eq!((w, h), (1920, 1080));

        // SAFETY: Valid live `sess`.
        let rc = unsafe { tether_send_touch_tap(sess, 640, 360) };
        assert_eq!(rc, 0);
        // SAFETY: Valid live `sess`.
        let _rtt = unsafe { tether_rtt_us(sess) };
        // SAFETY: Release `sess` once.
        unsafe { tether_disconnect(sess) };

        let srv_res = srv
            .join()
            .map_err(|_| TetherError::Invalid("server thread panicked".to_string()))?;
        srv_res?;
        Ok(())
    }
}
