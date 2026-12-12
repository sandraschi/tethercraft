# Handover 2026-12-13 00:35 - claude (Fable 5.2) - release 0.16.1, dashboard hero

Follows `HANDOVER_2026-12-12_2340_claude_gate-chat-toggle.md`. The owner gave this agent free
rein on the repo on 2026-12-13 00:10. No newer opencode handover was found in the repo or in
mcp-central-docs at that time; opencode's last commit is `2ec53d9` (docs).

Gates green at this commit: fmt, clippy `-D warnings`, `cargo test --workspace`
(249 passed, 0 failed).

## Done since the last handover

| What | Where |
|---|---|
| **v0.16.1 released** (tag at `0124f54`): security fix, chat receipts, sidebar toggle, OSK, docs. Assets: two exes, setup.exe, portable zip as an extra, SHA256SUMS, manual PDF + EPUB. The downloaded `tethercraft.exe` matches SHA256SUMS and reports 0.16.1; the release binary refuses to host on an empty profile. | GitHub release |
| v0.16.0 release notes carry a security notice pointing at v0.16.1. Assets untouched. | GitHub release |
| GitHub private vulnerability reporting enabled. | repo settings |
| Dashboard hero and five KPI cards, true with zero sessions; cards wrap; session count fixed. | `ui.rs`: `dashboard_kpis`, `render_dashboard_hero`, `dashboard_cards_per_row` |
| Golden `dashboard_idle`. | `goldens.rs`, `tests/snapshots/` |

## How the window was checked

The goldens render headless through egui_kittest on Goliath's GPU:

    $env:UPDATE_SNAPSHOTS = '1'
    cargo test -p tethercraft-app --bin tethercraft -- --ignored dashboard_idle_hero

The PNG lands in `crates/tethercraft-app/tests/snapshots/`. The first render showed the fifth
card cut off behind the chat dock; that is why the cards are laid out in rows now. Delete the
`.old.png` and `.diff.png` files kittest leaves next to a re-blessed golden; do not commit them.

## Seen in the render, not fixed

- The chat dock is open by default with no session and takes a quarter of the width.
- Sidebar hint text and the "No chat yet" line use `ui.small`: tiny.
- "Dashboard" heading and the "TetherCraft" hero title sit directly on top of each other.
- No KPI for relay: relay is chosen per dial (`DialPrompt.via`), there is no window-wide setting
  to report.

## Open, in the owner's order

1. Logs page (audit is still a bottom dock) and Tools page (CLI verbs, MCP tools).
2. i18n.
3. Skin discoverability, Help menu in the standard shape, visual pass.
4. `llms.txt`, `llms-full.txt`, `glama.json`.

Security follow-ups, unchanged: sign the onboarding answer; accurate audit reason for the gate;
fuzz targets; the flaky `tethercraft-ffi` QUIC test (failed once in CI on `95f8c99`, passed on
rerun; its assertion does not print the error buffer, so the cause is still unknown).

## Traps

- `cargo xtask` is not an alias in this repo. Bump the version by editing
  `[workspace.package] version` in `Cargo.toml`, then `cargo check` for the lock file.
- `scripts/build_booklet.py` reads the version from `Cargo.toml` and overwrites that version's
  manual. Bump first, then build.
- Do not rewrite files with PowerShell `Get-Content -Raw | Set-Content -Encoding utf8`: Windows
  PowerShell 5.1 writes a BOM. Use the file tools.
- `scripts/release.ps1 -Publish` uploads the exes, installer, zip and SHA256SUMS. The manual PDF
  and EPUB are uploaded separately with `gh release upload`.
