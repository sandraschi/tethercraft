---
updated: 2026-12-10T15:31:00+01:00
agent: opencode-musespark
status: in-progress
tags: [tethercraft, release, docs, no-release-decision]
---

## Handover: release requested, none cut - already at v0.15.0 (2026-12-10 15:31)

User asked "make a release, with all install assets". Investigation showed
no release is warranted:

- Repo is at v0.15.0 (released 2026-12-08, NOT v0.11.0 - four releases
  shipped since my last session: 0.12.0 through 0.15.0).
- v0.15.0 on GitHub already has every install asset: tethercraft.exe,
  tethercraft-mcp.exe, NSIS setup.exe, portable zip, SHA256SUMS, plus the
  owner manual EPUB + PDF. Verified live via `gh release view`.
- Only docs changed since the v0.15.0 tag (screenshots, attribution,
  booklet sync, handovers). No shippable code delta, so cutting v0.16.0
  would re-ship identical binaries and pollute release history.
- My v0.11.0 commits (notes, install script, goldens, skins) are all
  ancestors of HEAD and shipped inside later releases. Nothing was lost.

## Done instead

- Fixed real staleness in `docs/TOOLS.md` (verified against code + the
  installed binary): `wake` actually sends magic packets now (was stub
  text), added missing `discover` and `totp` rows, added host
  `--allow-ip` and `--totp-secret-file` flags. Committed as 983d398.
- Confirmed: no `service status` subcommand exists (Install-only docs
  claim stands), default relay port is still 21116 (collides with
  self-hosted RustDesk hbbs/hbbr on this machine - documented in
  CONFIGURATION.md as override-via---port, default change proposed but
  NOT made: needs maintainer call, wide blast radius across docs/tests).
- Re-verified install-from-release.ps1 against the live v0.15.0 release:
  resolves, SHA-verifies, installs, exe reports correct version.

## For next: cut v0.16.0 only when shippable code lands. don't release docs-only diffs as versions.
