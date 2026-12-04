# `tethercraft-app` (L2/L3 CLI, Host/Relay Runner & egui Controller)

Unified single-binary app (`tethercraft.exe`) combining the human CLI, dual-stack
TCP + QUIC/UDP host, self-hosted rendezvous relay, Windows SCM service, and
native `egui` controller window.

## Highlights

- **Dual-stack host**: `tethercraft host` binds both TCP and QUIC/UDP on the
  same port (default `21120`). Controllers connect with bare `host:21120` (TCP)
  or `quic://host:21120` (QUIC/UDP multi-lane media transport).
- **GUI Controller Window** (`ui.rs`, `board.rs`, `files_ui.rs`, `help.rs`, `skin.rs`):
  - **Peers & Address Book CRUD**: Kanban board (Ready / First contact / Needs
    address) with `+ Add`, `Edit`, `Remove`, `Promote`, and `Demote` persisted
    directly to SQLite.
  - **In-window Dial Modal**: Masked password prompt, optional `--via` relay,
    view-only toggle, and `QUIC/UDP (low latency)` checkbox.
  - **Live Session Toolbar**: Live transport & RTT badge (`QUIC <N.N> ms` or
    `TCP`), remote monitor dropdown + refresh, `Audio: On/Muted` toggle,
    `Get Clip` / `Send Clip`, `Files` (two-pane local/remote file browser with
    chunked E2E upload, download, mkdir, delete), `Screenshot`, and zoom presets
    (`-` / `100%` / `+` / `Fit` + `Ctrl+Wheel`).
  - **Always-visible safety**: R1 20-second onboarding gate, TOFU 8-word banner,
    always-visible `End session` button, and in-app 9-topic Operator Guide (`Help`).

```powershell
cargo run -p tethercraft-app -- status --json
```
