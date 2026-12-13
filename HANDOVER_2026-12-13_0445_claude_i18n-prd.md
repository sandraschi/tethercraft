# Handover 2026-12-13 04:45 - Claude (Opus 5.5) - i18n and PRD

Agent: Claude (model Opus 5.5), surface: Claude app cloud session linked to Goliath via winops and fileops.

## Done (commits a507290..2a5d441 on main)

- UI translated via craft-i18n (StudioCraft standard, English text as key). Language menu before Help,
  stored as `locale=` in ui.json, default `auto` (system language).
- Locales: en, de, fr, es always; ja, ko, zh when a CJK system font exists. Pseudo-locales en-XA and ar-XB.
- Catalogs are generated: edit `crates/tethercraft-app/i18n/master.txt`, run
  `python -I scripts/gen_i18n_catalogs.py`. 140 rows per catalog.
- Gate green: `python mcp-central-docs/scripts/craft-gates.py i18n --app-root .` (0 problems).
- Tests: clippy clean, tethercraft-app tests and goldens green; earlier full-workspace run 299/0.
- New goldens board_de, dashboard_de, board_ja; every page x every language x two sizes smoke test.
- docs/PRD.md (moved from mcd, plain Part 1 plus status table), docs/TIERED_PLAN.md, docs/i18n.md.

## Open

1. Onboarding question (host side "who is asking for access") is still English only. PRD R1 wants
   it in the local language; translate it next, then the remaining dialogs listed in docs/i18n.md.
2. All translations are machine, unreviewed. German and Japanese should get a human pass first.
3. No RTL golden yet (ar-XB is only checked by the catalog tests).
4. CJK fonts: our own small loader because craft-fonts needs egui 0.37. Switch to craft-fonts when
   the app moves to egui 0.37. Baseline tweak `CJK_Y_OFFSET = 0.18` looks right in board_ja.
5. Flaky: `conpty_runs_echo_and_returns_output` failed once under load, passed 3/3 alone. Timing,
   pre-existing. Also the older flaky ffi QUIC test.
6. Carried over: sign the onboarding answer, fuzzing, code signing, release template sync to other
   craft repos. 0.18.0 not cut; needs Sandra's yes.
