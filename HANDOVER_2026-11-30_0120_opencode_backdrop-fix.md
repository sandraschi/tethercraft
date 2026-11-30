---
updated: 2026-11-30T01:20:00+01:00
agent: opencode-musespark
status: in-progress
tags: [tethercraft, gui, backdrop, geometry, visual-proof]
---

## Handover: backdrops fixed, geometry proven, visual proof still open (2026-11-30 01:20)

User report: "backdrops are borked". Two real defects found by review,
no screen to look at (see below).

## What changed

- Column container frames on the peer board were opaque panel fill, paving
  over the procedural backdrop almost everywhere. Containers are now
  transparent; only the cards carry an opaque fill (with the opacity
  slider). Backdrops are actually visible now.
- Replaced hand-derived diagonal endpoint math in Carbon Weave and Gold
  Damask with `diag_down` / `diag_up`: exact rect-clipped segments of the
  lines x - y = k and x + y = k, None when the line misses. New test
  `diag_segments_stay_on_rect` sweeps both families over k and asserts
  every endpoint lies on the rect, plus a known-answer case and
  far-away misses. The old formulas drew lines from off-rect points and
  relied on clipping to hide it.
- Gates green (42 app tests), committed as `2e0e6f8`, pushed.

## Visual proof: attempted twice, blocked twice, both instructive

1. Served the desktop to itself via loopback while the GUI ran: the
   in-window dial path requires a live host session, and the spare test
   peer is a stranger, so the A2 local-accept prompt held the session.
   `book promote` starts the R3 24 h cooling. Correct behavior, do not
   bypass - but it means loopback screenshots need a pre-promoted peer.
2. Direct desktop capture via .NET showed a fullscreen video playing on
   Goliath's console. Did not touch window staging on a live machine.
   Cleaned up: GUI and host processes killed, test peer removed (address
   book back to 0), all temp files deleted.

Standing recommendation: egui_kittest golden PNGs (fleet pattern), blocked
only on a version decision (cached 0.37 vs our egui 0.32). Until then, the
user runs the app and looks - which is what happened here.

## Untouched, as instructed or by rule

- Another agent's uncommitted v0.11.0 release prep (CHANGELOG.md,
  CHANGELOG_LATEST.md, Cargo.toml, Cargo.lock) left alone.
- Bare HANDOVER.md left alone per the dated-handover rule.
