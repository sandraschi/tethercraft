# Handover 2026-12-13 01:40 - Claude (Opus 5.5): Help Center, skins, resize crash

Owner: Claude (Fable line). Read `git log` and `git pull --rebase` before editing.

## Done (Unreleased, see CHANGELOG)

- `crates/tethercraft-app/src/help_center.rs`: Help Center window (B.2 layout), Help menu
  model in standard order, shortcut table, HELP.md section parser and tests.
- `HELP.md`: seven standard sections first; old content kept below.
- `skin.rs`: WCAG contrast tests (text 7:1, muted and status 4.5:1); `skins_dark_then_light`.
- `ui.rs`: View > Skin menu; filterable palette; Shortcuts, Licenses, About dialogs to
  standard sizes; all status colours from the skin (no fixed YELLOW/GREEN/RED left).
- Resize crash: `ui.columns` asserts on a negative share in debug builds. Board now
  `set_min_width(BOARD_MIN_WIDTH)` (360), Files 320. Test
  `goldens::every_page_and_dialog_survives_any_window_size` (no GPU, ~50 s debug) sweeps
  9 sizes x 3 looks x 8 pages x 5 dialog states. Lesson: fixed-size goldens never catch
  this; keep the sweep.
- Deadlock found earlier by goldens: never call `ctx.wants_keyboard_input()` inside
  `ctx.input(...)`.

## Open

- `tethercraft-mcp` is not standard MCP: no `initialize`, no `tools/list`/`tools/call`,
  method name is the tool name, replies lack `jsonrpc` and `id`. Documented as a known gap
  in HELP.md. Real MCP clients cannot use it. Next candidate.
- i18n approach undecided (StudioCraft English-as-key TSV or defer).
- llms.txt, llms-full.txt, glama.json missing.
- docs/GUI.md and the booklet do not cover Dashboard, Logs, Tools, Help Center yet.
- Flaky ffi QUIC test on ubuntu CI (seen once).
- Security follow-ups: sign onboarding answer, accurate gate audit reason, fuzz targets.
