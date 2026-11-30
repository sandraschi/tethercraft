---
updated: 2026-11-30T00:20:00+01:00
agent: opencode-musespark
status: in-progress
tags: [tethercraft, gui, menubar, baroque, card-styles, screenshot-proof]
---

## Handover: menu bar + baroque + ornaments verified green (2026-11-30 00:20)

User demanded (a) the missing menu bar and (b) the missing baroque skin,
then (c) card ornaments ("aesthetics, not decoration") and (d) visual proof.
All shipped; (d) partially, honestly reported.

## What changed

- Standard craft menu bar (Session, Edit, View, Command, Window, Help)
  with the five-dialog Help suite (palette, shortcuts, files & docs,
  licenses incl. the OpenH264 static-build + Cisco royalty note, about).
  Every item does something real. `Ctrl+,` Settings, `Ctrl+B` sidebar.
- `Baroque Velvet & Gold` skin + `Gold Damask` procedural backdrop
  (gilded lattice + rosette medallions), both selectable in Settings.
- Card decoration styles (Settings, Appearance, Card style): Clean Flat,
  Bold Drop Shadow (real `egui::Shadow`), Neon Outer Glow (accent-tinted
  fill + accent glow shadow), Baroque Double Frame (gold-on-gold nested
  frames), LCARS Bracket (accent left bar + top elbow, post-layout paint).
  Flat stays default; Baroque pairs the double frame with the damask.
- Screenshot action: saves the on-screen frame to `%TEMP%` with an audit
  line, plus a Help topic update and `docs/GUI.md` menu-bar + card-style
  sections. New state is covered by tests (41 app tests green, full
  workspace gates green, fmt clean).

## Visual proof attempt (read this before retrying)

Tried to photograph the new UI by hosting real WGC on Goliath, opening
the GUI, and capturing the desktop via a headless `serve` frame. Blocked
twice, both instructive:
1. `serve` from a fresh stranger peer is held by agy's A2 local-accept
   prompt, and `book promote` starts the R3 24 h cooling (correct behavior,
   do not bypass).
2. Desktop capture via .NET `CopyFromScreen` worked but showed a
   fullscreen video playing on the console - someone is using the machine.
   Window manipulation (minimize/focus) to stage the shot was deliberately
   NOT attempted on a live user's screen.
Cleanup done: GUI and host processes killed, test peer removed from the
address book (restored to 0 peers), temp password/frame files deleted.
Tree verified clean afterwards.

The right proof is either egui_kittest golden PNGs (fleet pattern, NOT
started: cached kittest is 0.37 vs our egui 0.32, so it needs a version
decision first, not just a dep line) or the user looking at their own
screen while the app is open. Recommended: kittest alignment as its own
task, owned with agy since it touches the GUI they built (dial modal,
host panel).

## Deliberate choices

- No photo backdrops: no image decoder in the offline cargo cache; a
  network build dep for decoration was refused. Procedural underlays only.
- No command bus for the new panels (same standing departure as before).
- The `R"(...)"` typo in a help dialog and `UiSettings::path()` misuse
  were caught by `-D warnings` before commit, not after.
