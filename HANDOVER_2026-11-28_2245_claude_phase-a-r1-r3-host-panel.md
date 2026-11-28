---
created: 2026-11-28T22:45:00+01:00
agent: claude
model: claude-opus-5-5
status: in-progress
tags: [tethercraft, rust, remote-desktop, phase-a, scam-resistance, handover]
pinned_head: dccb349
pinned_dirty: false
---

## What's happening right now

Working through docs/COMPLETION_PLAN.md Phase A. A1 (CI) and the first half of A2 are
done and pushed. See the "Progress 2026-11-28" block under Phase A in the plan.

## Last concrete action

Pushed dccb349 (host panel plus local accept prompt). The approve gate runs inside
host_handshake before SessionStart; AcceptPolicy::Prompt (panel) or KnownOnly
(service, host --no-ui). Live smoke on Goliath: --no-ui refused a stranger in 0.2 s,
zero frames. A panel run admitted the controller after 19 s; that should have been a
human click on Allow (auto-deny is 25 s). Not confirmed with Sandra yet.

## Next step

1. Global hotkey without focus (RegisterHotKey) and capture exclusion of the prompt
   (SetWindowDisplayAffinity WDA_EXCLUDEFROMCAPTURE); needs a windows-sys dep in the app.
2. R2: forced local .tetherrec recording for stranger sessions (codec/rec.rs Recorder
   is unused today).
3. R4/R5/R6 wiring (core/risk.rs and host/shield.rs are not used by sessions).
4. A3: service user-session helper; until then the service admits promoted peers only,
   and it reads onboarding.txt from SYSTEM's profile, not the desktop user's.

## Blockers

None in code. Two-machine run (Phase C) still needs a second PC or an interactive login
on win11-automated.

## Open items from earlier handovers

- HANDOVER_2026-11-28_0310_opencode_framerate-problem-report.md and
  HANDOVER_2026-11-28_1032_agy_e2e-encryption-gui-dial.md: framerate and HKDF items
  remain open (session key derivation is still hand-rolled SHA-256, net/session.rs).

## Context the next agent needs

- Build with CARGO_TARGET_DIR=C:\cargo-target\tethercraft. D: hit 0 bytes free on
  2026-11-28 and the repo target folder was deleted; do not build into D:.
- Linux CI is reproducible locally: docker run rust:latest with the repo mounted and
  CARGO_TARGET_DIR on a named volume (tc-linux-target).
- Workspace lints deny unwrap, expect and panic; tests use a local must() helper with
  allow(clippy::panic).
- Handovers: new dated file each time, never edit this one (mcd HANDOVER_STANDARD v2.0).