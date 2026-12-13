# Handover 2026-12-13 01:10 - claude (Fable 5.2) - Logs and Tools pages, window fixes

Follows `HANDOVER_2026-12-13_0035_claude_release-0161-dashboard.md`. Gates green at this
commit: fmt, clippy `-D warnings`, `cargo test --workspace` (258 passed, 0 failed).

## Done

| What | Where |
|---|---|
| Logs page: filter, count, copy, save | `ui.rs` `render_logs`; logic in `pages.rs` |
| Tools page: CLI verbs from clap, MCP tools from the server binary | `ui.rs` `render_tools`; `pages.rs`; `main.rs` `cli_tool_rows` |
| Help lines for the 32 verbs that had none | doc comments on `enum Cmd` in `main.rs`, wording from `docs/TOOLS.md` |
| Audit lines carry the local clock time | `ui.rs` `push_audit` |
| Chat dock starts closed, opens when the host writes | `ui.rs` `on_chat_received` |
| Small hint texts enlarged; duplicate Dashboard heading removed | `ui.rs` |
| Goldens: two new, six re-rendered | `goldens.rs`, `tests/snapshots/` (second commit: ten-file rule) |

## Checked how

- All eight goldens were rendered on Goliath's GPU. Dashboard, Logs and Tools were looked at.
  The Board, dial, TOFU and Settings goldens were re-rendered but not looked at one by one.
- The real `tethercraft-mcp` answers `tools/list` with 30 tools in the shape `parse_mcp_tools`
  expects (checked by feeding it the request from a file).
- **Not checked**: the Tools page finding the MCP binary in an installed copy (it looks next
  to the running program), and Save to file from the real window.

## Traps

- kittest in update mode leaves a `.new.png` beside every golden that did not change, and
  `.old.png` / `.diff.png` beside every one that did. Delete them before committing.
- Piping a request into `tethercraft-mcp.exe` from Windows PowerShell adds a byte-order mark
  and the server answers "bad json". Use a file and `cmd /c "... < file"`.
- A golden cannot hold `push_audit` output: it stamps the wall clock. Set `app.audit` directly.

## Open, in the owner's order

1. i18n.
2. Skin discoverability, Help menu in the standard shape, visual pass.
3. `llms.txt`, `llms-full.txt`, `glama.json`.

Unchanged from the last handover: sign the onboarding answer, accurate audit reason for the
gate, fuzz targets, the flaky `tethercraft-ffi` QUIC test. The Dashboard, Logs and Tools pages
are on `main` only; v0.16.1 does not have them, and the manual and `docs/GUI.md` do not
describe them yet.
