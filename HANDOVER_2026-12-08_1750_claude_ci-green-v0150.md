---
updated: 2026-12-08T17:50:00+01:00
agent: claude-opus-5.5 (Claude app cloud session, Claude Code harness)
status: released
tags: [tethercraft, ci, release, v0.15.0]
---

## Handover: CI green again, v0.15.0 released (2026-12-08 17:50)

- CI was red on every push from 2026-12-04 (agy's v0.12.0 to v0.14.0 work):
  Windows-only items in `tethercraft-host/src/clipboard.rs` and
  `tethercraft-app/src/gamepad_poll.rs` broke the Linux leg, and fail-fast
  cancelled the Windows leg. Fixed in 80090ba with cfg gates only. Both legs
  green since; 201 tests on Windows, Linux tests green too.
- Agy's undated root `HANDOVER.md` removed on Sandra's instruction.
- v0.15.0 published via `scripts/release.ps1 -Publish`: gates green, smoke ok,
  `tethercraft.exe`, `tethercraft-mcp.exe`, per-user setup.exe, portable zip
  (extra), SHA256SUMS. `install-from-release.ps1` resolves v0.15.0, SHA ok.
- Notes state plainly that v0.12.0 to v0.14.0 shipped with CI red.
- The TeamViewer CVE text in docs/COMPETITIVE_ANALYSIS.md stays (Sandra: real).

## Open

- Unverified end to end: TOTP and 120 fps between two machines, controller
  passthrough with a physical pad plus ViGEmBus, A3 service helper as SYSTEM.
- Two-machine LAN/Tailscale bench, HKDF key derivation, external crypto review.