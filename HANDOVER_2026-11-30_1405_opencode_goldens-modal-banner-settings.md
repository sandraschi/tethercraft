---
updated: 2026-11-30T14:05:00+01:00
agent: opencode-musespark
status: in-progress
tags: [tethercraft, gui, goldens, hermetic-tests]
---

## Handover: modal/banner/settings goldens, hermetic skins (2026-11-30 14:05)

User said "i want it, proceed" on covering the dial modal, TOFU banner,
and Settings next. Done, all green, pushed.

## What changed

- Three new goldens: `dial_modal` (in-window Connect modal with masked
  password, relay field, view-only toggle, TOFU explainer), `tofu_banner`
  (top FIRST CONTACT banner with key prefix + all 8 words + dismiss),
  `settings` (full Settings page: skin/backdrop dropdowns, sliders, card
  style, LLM endpoint/model/instructions, About). Personally inspected
  all three PNGs: modal, banner, and settings all render as designed.
- Hermetic skins fix: the first bless run proved goldens read the
  machine's real `%LOCALAPPDATA%\tethercraft\ui.json` (two goldens came
  out Baroque because Sandra is trying the theme herself right now).
  Every golden now pins skin/backdrop/card-style explicitly, so no local
  config can leak into CI goldens. Re-blessed and verified byte-identical
  in compare mode.
- Bonus discovery from the leak: Baroque + Damask survives contact with a
  real user behind the glass. No changes requested yet.

## Open threads (unchanged)

- Run `cargo test -p tethercraft-app -- --ignored goldens` for visual
  regressions; `UPDATE_SNAPSHOTS=1` to bless after inspecting `.new.png`.
- No HiDPI goldens; tofu boxes instead of the ● glyph in goldens only
  (kittest bundles Latin-1 fonts; real Windows falls back to system fonts).
- The other agent's uncommitted v0.11.0 release-prep files remain
  untouched. Bare HANDOVER.md untouched per the dated-handover rule.
