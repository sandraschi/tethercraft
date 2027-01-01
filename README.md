# TetherCraft

**See and help your own PCs, and those of people you trust**, directly and encrypted, in pure Rust.
No account, no company server in between, and rules that make it a bad tool for phone scammers.

**[Download for Windows](https://github.com/sandraschi/tethercraft/releases/latest)** | [First steps](#first-steps) | [What works and what does not yet](#status)

![Tether the robot mascot: a teal cartoon robot holding a glowing tether cable plugged into a monitor](docs/assets/mascot.webp)

> **Did somebody on the phone tell you to install this? Hang up.** Microsoft, banks and the police never do
> that. TetherCraft asks this question at the first start, and *yes* or *not sure* keeps your PC closed.

![The welcome screen: find PCs on this network, add a PC by address, share this PC](docs/screenshots/welcome.png)

## What you can do

- **See the other screen and use it** - live picture, mouse, keyboard, several monitors, several PCs in tabs.
- **Copy and paste between PCs** - clipboard text and pictures.
- **Find your PCs** - search the local network, list the PCs in your Tailscale network, wake a sleeping one.
- **Stay in charge while sharing** - every visitor needs your password and your click on **Allow**, gets only
  what you granted, and is thrown out with one button.
- **Be protected from scams** - strangers can only watch unless you grant more, never get files or a terminal,
  are recorded on your own PC and leave after 30 minutes. The picture is covered while a known banking or
  password window is in front.
- **Run it from the command line or an AI assistant** - every function is also a command with JSON output, and
  an MCP server with 30 tools asks for confirmation before it changes anything.

## Status

Version 0.20.1, early software. The table says what was really tried, last on 2026-12-31 with several TetherCraft
programs on one fresh Windows 11. A test between two separate PCs is still to come.

| Feature | State |
|---|---|
| Live screen, mouse and keyboard over the network (TCP and QUIC) | Implemented |
| Clipboard text, chat, screenshots, monitor list | Implemented |
| Finding PCs on the local network, address book, pinned keys with eight words to compare | Implemented |
| Safety question, visitor approval, recording of strangers, covered picture | Implemented |
| Sound from the other PC, clipboard pictures, switching monitors | Implemented, so far covered by the project's own tests only |
| Recognising a trusted helper on return; file transfer, folder sync, commands and access without a click for them | Implemented |
| Tunnels, terminal window | Implemented, so far covered by the project's own tests only |
| Two-factor code at login | Partial: the host can ask for it, but no TetherCraft window or command can answer yet |
| Own relay server for PCs behind a router | Partial: works, but you run it yourself; there is no public one |
| Starting to share from the window | Planned: today it takes one command in a terminal |
| Sharing a Linux or macOS PC, phones, Windows logon screen and admin prompts | Planned |

**Please know before you rely on it:**

- **Both PCs need 0.20.0 or newer.** Older versions cannot prove which PC they are and are refused.
- **A trusted helper can do a lot.** Files, commands and access without a click work for them if you grant it, so
  promote only somebody you know. Promotion takes a day, on purpose; Demote takes it back at once.
- **Use a long password** and do not open the port to the internet. After five wrong passwords an address has to
  wait ten minutes, but that does not make a short password a good one.
- No outside security review has been done. Known limits: [SECURITY.md](SECURITY.md).
- The program is not signed, so Windows shows a warning.

More detail: [feature matrix](docs/FEATURES.md), [measurements](docs/BENCH.md), [changes](CHANGELOG.md).

## Install

**Windows 11:** download the `setup.exe` from the
[release page](https://github.com/sandraschi/tethercraft/releases/latest) and run it. It needs no admin rights.
At the warning choose **More info**, then **Run anyway**.

The release page also has a portable zip, the single programs and checksums. The one-line install, building
from source and the Windows service are in [INSTALL.md](INSTALL.md).

**Linux and macOS:** no download.

## First steps

You need TetherCraft on both PCs. Start it once on each and answer the safety question.

**On the PC you want to see**, write a long password into a file and start sharing in a terminal:

```powershell
cd "$env:LOCALAPPDATA\Programs\TetherCraft"
.\tethercraft.exe host --password-file "$HOME\tether-password.txt" --grants keyboard,clipboard
```

Allow the Windows firewall question. The terminal shows eight words; keep them ready.

**On your own PC:**

1. Choose **Search the network** on the welcome screen and add the PC. If it is not on the same network, choose
   **Add a PC** and type its address, for example the one from Tailscale.
2. Double-click its card, type the password and press **Connect**.
3. Somebody at the other PC clicks **Allow**.
4. At the first connection, compare the eight words by phone. If they match, it is the right PC.

**The picture is plain grey?** That is the scam protection on the other PC. It covers the picture when something
looks risky, and also when TetherCraft itself is in front there, which always happens if you try both ends on
one PC. Click **I know this person, continue** in the small host window.

The full guide is [HELP.md](HELP.md), which is also the help inside the app.

## Screenshots

| The board: your PCs as cards | Light skin | German |
|---|---|---|
| ![Board with three demo PCs](docs/screenshots/board.png) | ![Welcome screen in the light skin](docs/screenshots/welcome-light.png) | ![Welcome screen in German](docs/screenshots/welcome-german.png) |

The PCs shown are made up. There are six skins, and seven interface languages: English, German, French, Spanish,
Japanese, Korean and Chinese. The translations are machine-made and some pages are still in English.

## Use it with an AI assistant

`tethercraft-mcp` lets an assistant list your PCs, look at a screen or check on a host. Everything that changes
something waits for your confirmation. On the **Tools** page of the app, or with `tethercraft-mcp setup`, you
register it in your client. The [bundled skill](skills/tethercraft-remote/SKILL.md) explains the tools.

## Why it exists

Remote help is useful, and it is also how phone scammers empty bank accounts. TetherCraft was started to keep
the first and make the second hard. The [comic strip](docs/COMPETITIVE_ANALYSIS.md) tells the story, together
with a comparison with other programs; the seven safety rules are in the
[threat model](docs/THREAT_MODEL.md).

## Documentation

| For | Read |
|---|---|
| Using it | [HELP.md](HELP.md), [window guide](docs/GUI.md), [all commands](docs/TOOLS.md), [settings](docs/CONFIGURATION.md), [troubleshooting](docs/TROUBLESHOOTING.md) |
| Reading offline | Owner's manual 0.20.1 as [EPUB](https://github.com/sandraschi/tethercraft/releases/download/v0.20.1/tethercraft-manual-v0.20.1.epub) or [PDF](https://github.com/sandraschi/tethercraft/releases/download/v0.20.1/tethercraft-manual-v0.20.1.pdf) |
| Deciding | [use cases](docs/USE_CASES.md), [threat model](docs/THREAT_MODEL.md), [security](SECURITY.md), [comparison](docs/COMPETITIVE_ANALYSIS.md) |
| Developing | [architecture](docs/ARCHITECTURE.md), [development](docs/DEVELOPMENT.md), [game streaming plan](docs/GAME_STREAMING.md), [all documents](docs/README.md) |

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

## Licence

MIT or Apache-2.0, your choice. Pictures and other material: [ATTRIBUTION.md](ATTRIBUTION.md).
