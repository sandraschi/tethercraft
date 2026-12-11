# Web client plan - ASAP cut (spec for approval, no code yet)

Goal: browser control of a Windows host via your self-hosted server, with the
same trust as native: SPAKE2 + pinned keys + TOFU words + ChaCha20-Poly1305 E2E,
host permission checks, audit log. Host stays native Windows (WGC + MFT). No
printer in v1. Paused goals stay paused, they are not cut.

## Why WebSocket, not raw TCP/QUIC

Browsers cannot open raw TCP to `21120` or QUIC-UDP to `quic://host:port`.
Options considered:
- WebTransport: faster but uneven support, needs HTTP/3 + cert story, harder to self-host.
- WebRTC data channel: needs STUN/TURN + signaling anyway, more moving parts.
- WebSocket binary: universal, TLS via reverse proxy, trivial to self-host.

Choice: WebSocket binary gateway that pipes opaque bytes, same threat model as
the current TCP relay (item 9). E2E stays inside `SessionStream`, gateway never
parses session payloads.

## Transport design (v1)

- `tethercraft-server` gains `--ws-port` (proposed default `21127`, next free
  above relay `21126`). Native `21126` TCP relay stays unchanged.
- Browser connects `wss://server/ws` with `{op: "bridge", id, to}` JSON line,
  same one-time token flow as TCP: host `await_bridge` + `check`, controller
  `bridge`, both `claim`. The only difference is the socket kind.
- After `claim`, the gateway pipes WebSocket binary messages to the host TCP
  socket raw, both directions, same as `bridge_pair`. Message framing reuses
  the TCP wire: 4-byte BE length + ChaCha ciphertext. Gateway does not decode
  `Envelope`, same as today.
- Pre-upgrade gates on the gateway: `--allow-ip` CIDR check, login rate limit,
  TOFU/pin enforced later in `controller_handshake` (unchanged), no TOFU over
  relay rule stays (browser needs known key, same as CLI `--via`).
- TLS is terminated by the operator reverse proxy (Caddy/Nginx) in v1, not in
  the gateway. Plain `ws://` allowed only on loopback/LAN for testing.

## Controller design (v1, Rust-only per craft rule 11)

- New crate `tethercraft-web`: Rust + wasm-bindgen, no handwritten JS/TS except
  a 20-line `index.html` bootstrap. No Tauri, no Electron, no webview.
- Reuses `tethercraft-proto` envelope encode/decode and `tethercraft-net`
  handshake compiled to WASM (SPAKE2 + ChaCha + fingerprint words are pure Rust,
  no OS deps). QUIC media path disabled in WASM, TCP-over-WebSocket only.
- Render: H.264 NALs via WebCodecs `VideoDecoder` to `<canvas>`, fallback to
  raw frames if WebCodecs missing. Audio: IMA-ADPCM decode in Rust, PCM16 to
  WebAudio. Input: pointer/keyboard events to existing `InputEvent` types.
  Quality selector reuses `QualitySet`.
- v1 scope: view + input, screenshot, chat, quality. Deferred to v2: clipboard
  files, file manager, ConPTY terminal, tunnel, audio toggle polish.
- Keys: pinned host key in browser `localStorage` (origin-bound), TOFU words
  shown full-screen on first contact with explicit confirm, same wording as
  native `TofuNotice`. Password via prompt, never in URL or logs.

## File list (proposed, max 10 per commit)

1. `crates/tethercraft-server/src/lib.rs` - ws listener + `bridge_ws_pair`,
   same token table, `--allow-ip` check before upgrade.
2. `crates/tethercraft-server/src/ws.rs` (new) - upgrade, JSON handshake,
   binary pipe, tests with loopback ws client.
3. `crates/tethercraft-web/Cargo.toml` + `src/lib.rs` (new crate) - WASM
   handshake + envelope + WebCodecs glue.
4. `crates/tethercraft-web/index.html` - 20-line bootstrap, no app logic.
5. `docs/TOOLS.md` - `server --ws-port`, browser URL shape.
6. `docs/ARCHITECTURE.md` - gateway section + diagram.
7. `docs/THREAT_MODEL.md` - item 9 extended to ws gateway (opaque bytes).
8. `docs/BENCH.md` - LAN browser latency vs native.
9. New `HANDOVER_*.md` on completion.

Explicitly NOT in v1: direct browser-to-host (always via server), WebTransport,
mobile browser tuning, file/terminal/tunnel over ws, public SaaS relay.

## Security invariants (unchanged)

- Pinned key enforced before PAKE on both paths.
- E2E enabled before `SessionStart` on both paths.
- Host per-message permission checks + audit log, no trust in controller UI.
- Gateway operator sees metadata only (IPs, timing, byte counts), never plaintext.

## Status

Landed 2026-12-11: gateway (`crates/tethercraft-server/src/ws.rs`, `--ws-port`
default `21127`), `tethercraft-web` crate with the WASM-safe handshake state
machine (`WebHandshake`), `WireBuffer`/`SealedReader` framing, the Rust
WebSocket client driver (web-sys, no handwritten app JS), WebCodecs H.264
decode to a canvas, input (mouse, wheel, keyboard with VK mapping), and chat.
Build with `cargo run -p xtask -- web` (release wasm -> `crates/tethercraft-web/pkg`,
gitignored), then serve `crates/tethercraft-web` and open
`index.html?server=HOST:21127&peer=HOST_ID`.

Still to do: `localStorage` pin write-back after first contact, WebAudio,
browser-vs-native bench in `BENCH.md`, optional raw-RGBA rendering.

## Approval needed before code

- Default ws port `21127` ok?
- TLS via reverse proxy for v1 ok, or must the gateway do native TLS?
- v1 scope ok (view + input + chat + screenshot only)?
- `tethercraft-web` as new crate ok, or prefer inside `tethercraft-app` with
  feature flag?

No code touched until you approve these four points.
