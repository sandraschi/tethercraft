/*
 * TetherCraft C-ABI header for iPadOS / iOS (SwiftUI + VideoToolbox) and
 * embedded controllers.
 *
 * All sessions run SPAKE2 PAKE + Ed25519 pinned-key verification +
 * ChaCha20-Poly1305 E2E encryption over QUIC/UDP (`quic://host:21120`) or TCP.
 *
 * Memory ownership:
 * - `tether_connect` returns a heap-allocated `TetherSession*` owned by the
 *   caller; release it with `tether_disconnect` when done.
 * - All buffers (`buf`, `out_words_buf`, `err_buf`) are caller-owned.
 */
#ifndef TETHERCRAFT_FFI_H
#define TETHERCRAFT_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct TetherSession TetherSession;

#define TETHER_FRAME_RGBA        0
#define TETHER_FRAME_H264        1
#define TETHER_FRAME_AUDIO_PCM16 2

/**
 * Connect to a TetherCraft host (`host:21120` for TCP or `quic://host:21120`
 * for QUIC/UDP) and complete the SPAKE2 + E2E handshake.
 *
 * - `expected_host_key_32`: optional pointer to 32-byte pinned Ed25519 key
 *   (pass NULL for first-contact TOFU).
 * - `out_words_buf`: optional buffer receiving the NUL-terminated 8-word host
 *   fingerprint for out-of-band verification.
 * - `out_host_key_32`: optional 32-byte buffer receiving the verified host key.
 * - `err_buf`: optional buffer receiving a NUL-terminated error message on NULL return.
 */
TetherSession* tether_connect(
    const char* addr,
    const char* password,
    const uint8_t* expected_host_key_32,
    char* out_words_buf,
    size_t out_words_len,
    uint8_t* out_host_key_32,
    char* err_buf,
    size_t err_len
);

/**
 * Wait up to `timeout_ms` for the next media frame:
 * - Returns > 0: payload byte length copied into `buf`.
 *   - `*out_kind == TETHER_FRAME_H264`: Annex-B H.264 NAL units (`*out_w x *out_h`)
 *     ready for Apple `VTDecompressionSessionDecodeFrame`.
 *   - `*out_kind == TETHER_FRAME_RGBA`: raw RGBA8 (`*out_w x *out_h`).
 *   - `*out_kind == TETHER_FRAME_AUDIO_PCM16`: decoded 16-bit LE PCM
 *     (`*out_w = sample_rate`, `*out_h = channels`) ready for `AVAudioEngine`.
 * - Returns 0: timeout expired (no frame yet).
 * - Returns -1: disconnected or invalid arguments.
 * - Returns -2: caller `buf` too small (reallocate and retry).
 */
int32_t tether_next_frame(
    TetherSession* sess,
    uint32_t timeout_ms,
    uint32_t* out_w,
    uint32_t* out_h,
    uint8_t* out_kind,
    uint8_t* buf,
    size_t buf_cap
);

int32_t tether_send_mouse_move(TetherSession* sess, int32_t x, int32_t y);
int32_t tether_send_mouse_delta(TetherSession* sess, int32_t dx, int32_t dy);
int32_t tether_send_mouse_click(TetherSession* sess, uint8_t button);
int32_t tether_send_mouse_scroll(TetherSession* sess, int32_t dx, int32_t dy);
int32_t tether_send_touch_tap(TetherSession* sess, int32_t x, int32_t y);
int32_t tether_send_touch_hold(TetherSession* sess, int32_t x, int32_t y);
int32_t tether_send_touch_swipe(TetherSession* sess, int32_t x0, int32_t y0, int32_t x1, int32_t y1);
int32_t tether_send_key(TetherSession* sess, uint32_t vk_code, uint8_t down);
int32_t tether_send_gamepad(
    TetherSession* sess,
    uint8_t index,
    uint16_t buttons,
    uint8_t left_trigger,
    uint8_t right_trigger,
    int16_t thumb_lx,
    int16_t thumb_ly,
    int16_t thumb_rx,
    int16_t thumb_ry
);
int32_t tether_send_quality(TetherSession* sess, uint8_t fps, uint32_t bitrate_kbps);

/** Smoothed QUIC RTT in microseconds (0 over TCP or if NULL). */
uint32_t tether_rtt_us(const TetherSession* sess);

/** Close the session and free all associated Rust resources. */
void tether_disconnect(TetherSession* sess);

#ifdef __cplusplus
}
#endif

#endif /* TETHERCRAFT_FFI_H */
