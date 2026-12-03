# Handover: GUI Session Toolbar and Address Book UI/UX (2026-12-04 00:43 UTC+1)

## What was done
Completed Tier 3.5 daily-driver GUI controls in `crates/tethercraft-app/src/ui.rs` and `main.rs`:
1. **GUI Session Toolbar** (`render_session_toolbar`, `poll_live_events`, `LiveCmd` / `LiveEvent` on `LiveSource`):
   - **Monitor switcher dropdown** populated automatically on connect via `MonitorList` -> `MonitorListResp`; selecting any monitor sends `MonitorSelect` over the E2E session and switches live without reconnecting. Includes a `Refresh` button.
   - **Audio Mute / Unmute toggle** backed by `audio_muted: Arc<AtomicBool>` checked in the reader thread before pushing `AudioFrame` chunks to WASAPI playback.
   - **Bidirectional Clipboard buttons:** `Get Clip` pulls remote host clipboard (`ClipboardGet`) into local OS clipboard; `Send Clip` pushes local OS clipboard (`ClipboardText`) to remote host (host `Permission::Clipboard` enforced).
   - **Screenshot** (`screenshot_to_file`) and **Zoom** (`-`, `100%`, `+`, `Fit` to panel width).
2. **Address Book UI/UX** (`PeerModal`, `BookAction`, `on_book` wired to SQLite in `main.rs`):
   - Peers sidebar now has `+ Add`, `Edit`, `Remove`, `Promote`, and `Demote` buttons.
   - Centered `Add Peer` / `Edit peer` modal validates non-empty ID and optional 64-hex host key, persists via `Store::add_peer` / `remove_peer` / `set_tier`, and updates board cards + `pinned_keys` immediately.
   - Added unit test `peer_modal_adds_edits_promotes_and_removes_cards`.

## Gates
- `cargo fmt --all --check`: clean
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo test -p tethercraft-app`: 43 passed, 0 failed (5 GPU goldens ignored).

## Next priorities
1. **GUI File Manager & Sync panel** (two-pane local/remote browser over existing E2E `FileList`/`FileGet`/`FilePut`/`Sync` RPCs).
2. **QUIC media transport (`quinn`)** + **Opus audio compression** (`encoding = 1`).
3. **Zero-copy D3D11 -> NVENC/MFT** for Tier 4/5 Game Streaming (`docs/GAME_STREAMING.md`).
