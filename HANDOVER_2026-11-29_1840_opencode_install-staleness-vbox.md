---
updated: 2026-11-29T18:40:00+01:00
agent: opencode-musespark
status: in-progress
tags: [tethercraft, install, docs-staleness, vmtest, handover]
---

## Handover: install streamline, staleness pass, VBox note (2026-11-29 18:40)

Sandra asked for three things: (1) installing v0.10.0 is too complex,
make it "tell Claude: install tethercraft from github sandraschi" and done;
(2) check the PRD and readme stack for staleness; (3) record that driving a
VBox Windows guest over RustDesk-remote-controlled Goliath drops typed text
(works fine sitting at Goliath), so VM testing needs a direct console link.

### 1. Install: one command, proven end to end

New owned script `scripts/install-from-release.ps1` (PS 5.1, ASCII only):
resolves latest release via `gh`, downloads both exes, verifies SHA256SUMS,
installs per-user to `%LOCALAPPDATA%\Programs\TetherCraft` (PATH + Start
Menu), broadcasts `WM_SETTINGCHANGE` so new terminals see PATH without
logoff, prints the host quickstart. Tested here for real: downloaded v0.10.0,
SHA ok, installed, exe runs (`status --json` reports E2E tier 3 transport).

Naked-PC bootstrap (README + INSTALL.md):

```powershell
winget install GitHub.cli --source winget --silent  # if gh is missing
$script = "$env:TEMP\tethercraft-install.ps1"
Invoke-WebRequest https://raw.githubusercontent.com/sandraschi/tethercraft/main/scripts/install-from-release.ps1 -OutFile $script
powershell -NoProfile -ExecutionPolicy Bypass -File $script
```

README has the agent one-liner at the top; INSTALL.md rewritten short
(v0.10.0, no `service status` - that verb does not exist).

PATH gotcha found while verifying: a fresh `powershell.exe -Command`
inline test executed the PATH *contents* as code (quoting artifact of the
test, not the installer). Verified properly instead: registry User PATH
entry is byte-clean, exe runs by absolute path, Start Menu link exists.
The `WM_SETTINGCHANGE` broadcast was added to the script for this reason.

### 2. Staleness pass: what was wrong, what is fixed

- v0.10.0 shipped WITH E2E (44a6a61 is an ancestor), but the published
  release notes said "self-host only until E2E lands". Fixed in
  CHANGELOG.md + CHANGELOG_LATEST.md and on the GitHub release itself
  (`gh release edit`, verified).
- `help.rs` Relay topic was already refreshed by agy (E2E + dial modal).
- README Controller UI now mentions the in-window dial dialog + TOFU banner.
- README Install section: v0.9.0 references gone, one-liner in.
- Matrix left alone on purpose: it maps PRD section 6 rows; Partial/Planned
  states are still truthful (hole punching, IPv6, WebSocket, MSI pending).
- Canonical PRD is `mcp-central-docs/projects/remotecraft/PRD.md` (shared
  interop spec, different session owns it - not touched).
- mcp-central-docs project page bumped to v0.10.0 + 154 tests green
  (separate commit over there).

### 3. VBox-over-RustDesk warning

Typed text does not reach a VirtualBox guest when Goliath itself is driven
over RustDesk; direct console is fine. Suspected lost/reordered key events
across the RustDesk link, not a TetherCraft defect. Recorded in
`docs/VMTEST.md` ("Known interference" section) with the rule of thumb:
VM-test TetherCraft only over a direct link (sitting at Goliath, or
kaffeehaus/bathtub without RustDesk in the path). And for the record:
RustDesk has no AI in the loop, so sabotage is off the table - joke logged.

### Open threads (unchanged)

- GUI in-window dial exists (agy); TOFU-notice surface still open per
  earlier notes - verify against current ui.rs before claiming.
- `start.ps1` Floor check off (Tier 3 workstation chrome not built).
- Two-machine LAN/Tailscale glass-to-glass still pending (second PC or
  interactive win11-automated login).
- The `service status` verb does not exist; INSTALL.md no longer claims it.
  If a status verb is wanted, that is a feature request, not a doc fix.
