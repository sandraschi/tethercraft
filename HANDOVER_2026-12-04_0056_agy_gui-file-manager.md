# Handover: Two-pane GUI File Manager (Tier 3.5 complete) (2026-12-04 00:56 UTC+1)

## What was done
Completed the final piece of **Tier 3.5 (Daily-Driver GUI)**:
- Added `crates/tethercraft-app/src/files_ui.rs`: modular two-pane `FileManagerUi` window (Local machine on left, Remote share root on right) with `Up`/`Refresh`, `Upload ->` (chunked 60 KiB blocks, 8 MiB single-transfer cap), `<- Get` (reassembles incoming `FileBlock`s to local folder), `New dir` (`FileMkdir`), and `Del` (`FileRm`).
- Wired `LiveCmd` (`FileList`, `FileDownload`, `FileUpload`, `FileMkdir`, `FileDelete`) and `LiveEvent` (`FileListed`, `FileDone`) into `connect_live_pinned` in `crates/tethercraft-app/src/ui.rs`, triggered from the new `Files` button in the Session toolbar.
- All transfers run asynchronously over the ChaCha20-Poly1305 E2E session and are enforced by `Permission::File` and the host's `--share` jail.
- Added unit tests in `files_ui.rs` (`remote_path_helpers_stay_clean`, `formats_byte_sizes`).

## Gates
- `cargo fmt --all --check`: clean
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo test -p tethercraft-app`: 45 passed, 0 failed (5 GPU goldens ignored).

## Next tier (Tier 4 - Kaffeehaus WAN & Game Streaming Engine)
1. **QUIC / UDP media transport (`quinn`)** to eliminate TCP head-of-line blocking on Wi-Fi/WAN.
2. **Opus audio compression** (`encoding = 1` on `AudioFrame`, ~192 KB/s -> ~12 KB/s).
3. **Zero-copy D3D11 -> NVENC/MFT** + relative mouse + ViGEmBus gamepad (`docs/GAME_STREAMING.md`).
4. **View-only laser-pointer / annotation overlay** for family tech support.
