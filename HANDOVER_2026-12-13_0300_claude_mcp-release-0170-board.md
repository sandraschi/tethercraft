# Handover 2026-12-13 03:00 - Claude (Opus 5.5): MCP, release 0.17.0, narrow board, llms files

Owner: Claude (Fable line). Read `git log` and `git pull --rebase` before editing.

## Done

- `tethercraft-mcp` speaks standard MCP (JSON-RPC 2.0, protocol 2025-06-18; initialize,
  ping, tools/list with schemas and hints, tools/call). Old line format kept. Verified with
  the MCP Inspector CLI. Tests: protocol unit tests, `crates/tethercraft-mcp/tests/stdio.rs`.
- Release 0.17.0 published (installer, plain exes, portable zip, manual PDF/EPUB). Hashes of
  downloaded assets checked; released MCP binary handshakes.
- Release smoke: `McpInitSmoke = $true` in `scripts/craft.config.psd1`; template change in
  mcp-central-docs `templates/craft-app/scripts/release.ps1` (810d858e). Other craft repos
  not synced.
- Board: `board_columns()` stacks the three groups when 3 x 210 px do not fit (cards
  overlapped at 640 px). Painted status dots (font lacks the glyph). Narrow goldens added.
- `llms.txt`, `llms-full.txt`, `glama.json`; tests keep llms-full.txt in step with the CLI
  verbs and MCP tools.

## Open

- i18n approach undecided (StudioCraft English-as-key TSV, or defer). Ask Sandra.
- Craft README stack standard also requires `docs/PRD.md` (with the disclaimer) and
  `docs/TIERED_PLAN.md`; neither exists yet.
- Flaky ffi QUIC test on ubuntu CI (seen once).
- Security follow-ups: sign the onboarding answer, accurate gate audit reason, fuzz targets.
- Goliath was short of RAM tonight (WSL VMs, a large Python process); `cargo -j 4` or
  `-j 2` avoids allocation failures in the compiler.
