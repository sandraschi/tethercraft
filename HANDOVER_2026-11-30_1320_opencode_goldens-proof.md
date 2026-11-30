---
updated: 2026-11-30T13:20:00+01:00
agent: opencode-musespark
status: in-progress
tags: [tethercraft, gui, goldens, kittest, visual-proof]
---

## Handover: golden screenshots land, visual proof done (2026-11-30 13:20)

User demanded real visual proof instead of my "run it and look" punt, and
allowed the kittest dependency to do it.

## What changed

- `egui_kittest 0.32` (matching our egui, NOT the 0.37 the rest of the
  fleet uses) as a dev-dependency with `snapshot + wgpu + eframe`
  features. `crates/tethercraft-app/src/goldens.rs` renders the real
  `ControllerUi` through `Harness::build_eframe` with seeded demo peers
  covering all three board columns.
- Two goldens committed under `crates/tethercraft-app/tests/snapshots/`:
  `board_default` (Tether Dark, Solid, Clean Flat) and `board_baroque`
  (Baroque Velvet & Gold, Gold Damask, Baroque Double Frame). I inspected
  both PNGs myself: menu bar on top, three columns with counts and hints,
  cards with alias/id/addr/tier/key state plus Connect/Copy ID, right chat
  dock, sidebar with filter, bottom audit bar. The damask lattice, double
  gold frames, and baroque palette all render as designed.
- Goldens are `#[ignore]`d in normal runs (they need a GPU renderer) so
  GPU-less CI stays green: `cargo test -p tethercraft-app -- --ignored
  goldens`, bless with `UPDATE_SNAPSHOTS=1` after inspecting the
  `.new.png`. Verified green in compare mode. Docs updated
  (`docs/GUI.md`, `docs/DEVELOPMENT.md` gates section).

## Correction to my earlier handover

I wrote that "celcraft uses egui_kittest golden PNGs". Wrong: celcraft has
no kittest anywhere; the fleet pattern lives in homecraft/lookcraft-style
repos (snapshot + wgpu features, tests/snapshots, UPDATE_SNAPSHOTS=1).
Ours follows that pattern at egui 0.32.

## Known limits

- Status dots render as tofu boxes in goldens (kittest uses bundled fonts
  only). Real Windows builds fall back to system fonts and draw the dot.
  Do not "fix" this by changing the UI glyph.
- 1280x800 goldens only; no HiDPI variant yet.
- The in-window dial modal, TOFU banner, Settings, and Help pages have no
  goldens yet. Natural next goldens if the user wants more coverage.
