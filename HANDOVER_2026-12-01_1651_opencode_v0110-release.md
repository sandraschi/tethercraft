# Handover: v0.11.0 released with all install assets (2026-12-01 16:51 UTC+1)

## What was done
Cut and published **tethercraft v0.11.0** (`9dd4c5a` on main, tag pushed):
- Bumped workspace version 0.10.0 → 0.11.0, wrote CHANGELOG 0.11.0 entry
  (one-command install, menu bar + help suite, 6 skins / 6 backdrops / 5 card
  styles, chat dock + local LLM, README split, skill, E2E-corrected notes,
  VBox-over-RustDesk warning) and rewrote CHANGELOG_LATEST.md as the
  release notes.
- Ran full gates green: `cargo fmt --check`, `clippy --workspace --all-targets
  -- -D warnings` (only pre-existing xtask manifest warning), full workspace
  `cargo test` (0 failures; 6 ignored = GPU goldens, as designed).
- Published via `scripts/release.ps1 -Publish -SkipGates`: tag pushed,
  GitHub release created from CHANGELOG_LATEST.md, all 5 assets uploaded
  and verified via `gh release view`: tethercraft.exe (10.9 MB),
  tethercraft-mcp.exe (3 MB), **tethercraft-0.11.0-setup.exe NSIS installer
  (3.6 MB, first release to include one)**, portable zip, SHA256SUMS.txt.

## Install assets proven by running them (not just built)
- `install-from-release.ps1` against the live v0.11.0: resolved latest,
  SHA256-verified both exes, installed per-user. Installed binary runs and
  reports E2E tier 3 transport.
- NSIS setup.exe run silently (`/S`): uninst.exe written, Start Menu folder
  created, installed `tethercraft --version` reports 0.11.0.
- Install dir left populated on Goliath (`%LOCALAPPDATA%\Programs\TetherCraft`)
  as the machine's working install.

## Notes for next agent
- The other agent's earlier uncommitted v0.11.0 prep in CHANGELOG/Cargo files
  is superseded: my 0.11.0 entry + version bump + lockfile are committed as
  `9dd4c5a`. If they had local-only release notes text, it was not present in
  the tree I found (only version/file scaffolding inferred from status).
- dist/ is gitignored build output; left on disk, harmless.
- NSIS (makensis) was installed via winget to build the setup.exe; it stays
  installed on Goliath for future releases.
- Mcpb bundle skipped per config (`Mcpb = $false`); no `.mcpb` asset this
  release. If a Claude Desktop bundle is wanted, that is a separate task
  (needs manifest + prompts pack + bunx pack).
