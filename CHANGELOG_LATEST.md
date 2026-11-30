# TetherCraft v0.11.0 - one-command install, dressed window

Lab pre-release. One exe does it all (`host`, `server`, GUI, CLI, Windows
service); `tethercraft-mcp.exe` is the confirm-gated MCP bridge.

## Install (any Windows PC, no checkout, no toolchain)

```powershell
$script = "$env:TEMP\tethercraft-install.ps1"
Invoke-WebRequest https://raw.githubusercontent.com/sandraschi/tethercraft/main/scripts/install-from-release.ps1 -OutFile $script
powershell -NoProfile -ExecutionPolicy Bypass -File $script
```

Needs only `gh` (`winget install GitHub.cli` if missing). SHA-verified,
per-user, PATH + Start Menu, then prints the host quickstart.

## Host the PC being controlled

```powershell
tethercraft host --port 21120 --password-file .\pw.txt --grants keyboard,clipboard,file
```

First run prints the host id plus fingerprint words. For persistence:
`tethercraft service install`, edit `%PROGRAMDATA%\TetherCraft\host.json`,
`tethercraft service start`. No silent install exists and none will.

## Connect and drive

```powershell
tethercraft book add <name> <host-id-hex> --addr <HOST-IP>:21120
tethercraft serve <name> --password-file .\pw.txt --frames 10 --out frame.ppm
tethercraft   # opens the window: Board, Session, Chat, Settings, Help + menu bar
```

Compare the fingerprint words both ends on first connect. The GUI has six
skins, six backdrops, five card styles, session chat, and a local-LLM
summarizer (bring your own Ollama; nothing phones home).

## NAT instead of LAN

Host with `--via SERVER`, controller verbs with the same `--via`, after
one direct connect pins the key. All post-handshake traffic is
ChaCha20-Poly1305 end-to-end encrypted; run your own
`tethercraft server --port 21116`.

## Caveats

Real 1080p loopback runs ~32 fps H.264 after the persistent-capture work;
two-machine glass-to-glass is still the pending measurement. Logon-screen
and UAC flows need a Winlogon helper (not built). No silent install, no
hidden tray, no web client - see `docs/FEATURES.md` for the honest list.
