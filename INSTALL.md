# Installing TetherCraft

TetherCraft is a single-binary pure-Rust remote desktop app (GUI + CLI +
host + relay server), with a companion `tethercraft-mcp.exe` for AI agents.
The current release is on the [release page](https://github.com/sandraschi/tethercraft/releases/latest).

## With the installer

Download `tethercraft-<version>-setup.exe` from the release page and run it. It installs for your user only
(`%LOCALAPPDATA%\Programs\TetherCraft`), adds a Start menu entry and an uninstaller, and needs no admin rights.
It is not signed, so Windows shows a warning: **More info**, then **Run anyway**. It does not add the folder to
PATH; in a terminal, change to that folder first. Version 0.19.0 needs the Visual C++ runtime, later ones do not.

## The one-liner (any Windows PC)

Tell your agent: **install tethercraft from github sandraschi.**
It runs `scripts/install-from-release.ps1` from the repo (or below by hand):

```powershell
$script = "$env:TEMP\tethercraft-install.ps1"
Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/sandraschi/tethercraft/main/scripts/install-from-release.ps1 -OutFile $script
powershell -NoProfile -ExecutionPolicy Bypass -File $script
```

Needs no `gh` and no login (public GitHub API). Downloads the release exes,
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

Today every visitor needs somebody at this PC who clicks **Allow**, and files, terminal and access without a
click do not work between two PCs yet, whatever is granted ([SECURITY.md](SECURITY.md)).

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
