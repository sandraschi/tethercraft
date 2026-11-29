# Installing TetherCraft

TetherCraft is a single-binary pure-Rust remote desktop app (GUI + CLI +
host + relay server), with a companion `tethercraft-mcp.exe` for AI agents.
Current release: **v0.10.0** ([notes](https://github.com/sandraschi/tethercraft/releases/tag/v0.10.0)).

## The one-liner (any Windows PC with `gh`)

Tell your agent: **install tethercraft from github sandraschi.**
It runs `scripts/install-from-release.ps1` from the repo (or below by hand):

```powershell
winget install GitHub.cli --source winget --silent  # if gh is missing
$script = "$env:TEMP\tethercraft-install.ps1"
Invoke-WebRequest https://raw.githubusercontent.com/sandraschi/tethercraft/main/scripts/install-from-release.ps1 -OutFile $script
powershell -NoProfile -ExecutionPolicy Bypass -File $script
```

Needs only `gh` (`winget install GitHub.cli`). Downloads the release exes,
checks SHA256, installs per-user to `%LOCALAPPDATA%\Programs\TetherCraft`
(PATH + Start Menu, no elevation).

## By hand (no repo, no toolchain)

1. `gh release download --repo sandraschi/tethercraft --pattern "tethercraft*.exe" --dir .\dl`
2. Copy both exes to `%LOCALAPPDATA%\Programs\TetherCraft`, add that folder
   to your user PATH, done. Double-click `tethercraft.exe` to open the GUI.

## From source

```powershell
git clone https://github.com/sandraschi/tethercraft.git
cd tethercraft
.\start.bat
```

Needs the Rust toolchain (https://rustup.rs). `start.bat` builds and opens
the window; `.\start.ps1 -Smoke` proves the build with a CLI status check.

## Host this PC (the one being controlled)

Same exe, host mode. Console host first (keep the window open):

```powershell
tethercraft host --port 21120 --password-file .\pw.txt --grants keyboard,clipboard,file
```

First run prints the host id and fingerprint words. Then, as admin, for
persistence across logoffs:

```powershell
tethercraft service install
# edit %PROGRAMDATA%\TetherCraft\host.json (password_file, grants)
tethercraft service start
```

Manage with `service stop` / `service uninstall`. The template config
grants nothing until you edit it. No silent install exists and none is
planned: every step is an explicit command you run yourself.

## MCP setup (for AI agents)

Point the client at the stdio server `tethercraft-mcp.exe` (same folder).
Read tools are open; mutating tools need `confirm=true` with the password in
a file (`password_file`), never on the command line.

## Uninstall

1. `tethercraft service uninstall` (elevated, if the service was installed).
2. Delete `%LOCALAPPDATA%\Programs\TetherCraft` and remove it from user PATH.
3. Optionally remove `%LOCALAPPDATA%\tethercraft\` (store, audit) and
   `%PROGRAMDATA%\TetherCraft\` (service config).
