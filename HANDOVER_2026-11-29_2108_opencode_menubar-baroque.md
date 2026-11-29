---
updated: 2026-11-29T21:08:00+01:00
agent: opencode-musespark
status: in-progress
tags: [tethercraft, gui, menubar, skins, baroque]
---

## Handover: menu bar + baroque theme (2026-11-29 21:08)

User asked, rightly annoyed: where is the menu bar, and where is the
baroque skin. Both landed on main, gates green (clippy `-D warnings`,
fmt, workspace tests green including 40 app tests).

## What changed

- Standard craft menu bar (`Session Edit View Command Window Help`) at the
  top of the window, per the fleet menu-bar standard's non-file-app layout
  (Session replaces File). Every item is real: connect/end/quit, copy peer
  ID, section jumps, sidebar and audit toggles, zoom in/out/reset,
  screenshot-to-temp-file, chat tab, LLM summarize, command palette.
- The five-dialog Help suite: command palette, keyboard shortcuts, project
  files & docs, licenses & notices (incl. the OpenH264 static-build +
  Cisco royalty note), about box. Shortcuts: `Ctrl+,` Settings,
  `Ctrl+B` sidebar, `Ctrl+wheel` zoom, `Ctrl+0` reset, Enter sends chat,
  double-click opens Connect.
- `Baroque Velvet & Gold` skin (burgundy velvet + antique gold) and
  `Gold Damask` procedural backdrop (gilded lattice + rosette medallions),
  selectable in Settings like the rest. Help topic and `docs/GUI.md`
  updated from five-and-five to six-and-six.
- Screenshot action saves the on-screen frame (`last_frame` stash) as
  `%TEMP%\tether-shot-<n>.ppm` with an audit line; honest about being the
  view, not a fresh capture.

## Proof and limits

- Gates only: full workspace suite green, no failures. The window was not
  screenshotted: no desktop-capture tool is wired into this loop. If agy
  wants visual proof, `egui_kittest` golden PNGs are the fleet pattern
  (celcraft uses them) and are still not implemented here.
- Card decoration styles (djcraft's double-frame / LCARS brackets) were
  deliberately not built: the skin accent ring + themed card fill carry
  the look, and per-card frame chrome is ornament without function.
- Departures from storytold SHOULD rules are unchanged from the previous
  handover (no i18n, no command-bus panels, no a11y tree). New code keeps
  color from being the only signal (dots pair with text, pins pair with
  words).

## Still open (unchanged)

GUI in-window dial + TOFU notice belong to agy's pass; board now uses the
skin accent for the selection ring. Pacing incident stays reverted.
Two-machine LAN bench, hardware H.264 MFT, Winlogon helper flows pending
per `docs/FEATURES.md`. Bare `HANDOVER.md` left untouched per the dated
handover rule.
