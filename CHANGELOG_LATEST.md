# TetherCraft v0.10.0 - single exe, relay, live command bus

Lab pre-release (self-hosted, same-LAN or Tailscale use). One exe does it
all: `host`, `server` (rendezvous + relay), Windows service, GUI, CLI.

## Install (any Windows PC, no toolchain)

1. Download `tethercraft-0.10.0-windows-x64.exe` below, rename to
   `tethercraft.exe`.
2. Or on the repo: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install-craft.ps1`
   (per-user install to `%LOCALAPPDATA%\Programs\TetherCraft`, PATH entry,
   Start Menu shortcut, no elevation).
3. Make a password file, e.g. `pw.txt` with one line, the password.

## Install as a host (the PC that gets controlled)

Same exe, host mode. Quick console host:

```powershell
.\tethercraft.exe host --port 21120 --password-file .\pw.txt --grants keyboard,clipboard,file --codec h264
```

First run prints the host id plus fingerprint words - keep that window open.
As a service (needs elevation, survives logoff):

```powershell
.\tethercraft.exe service install
notepad "$env:PROGRAMDATA\TetherCraft\host.json"  # set password_file + grants
.\tethercraft.exe service start
```

## Connect (the PC you sit at)

```powershell
.\tethercraft.exe book add <name> <host-id-hex> --addr <HOST-LAN-IP>:21120 --alias <alias>
.\tethercraft.exe serve <name> --password-file .\pw.txt --frames 10 --out frame.ppm
.\tethercraft.exe gui
```

Compare the fingerprint words both ends on first connect. GUI bare run
(`tethercraft.exe` with no args) opens the window.

## NAT instead of LAN

Host with `--via <server>`, controller verbs with the same `--via`, after
one direct connect pins the key. Run the relay yourself:
`tethercraft.exe server --port 21116`. Sessions are ChaCha20-Poly1305
end-to-end encrypted (directional keys derived from the SPAKE2 secret), so
the relay operator sees only ciphertext - self-hosting is still recommended
while hole punching is deferred.

## Caveats

Real 1080p runs ~1-2 fps (one-shot capture per frame is the current cap;
persistent capture is next). No silent install, no hidden tray: every install
step is an explicit command you run yourself.
