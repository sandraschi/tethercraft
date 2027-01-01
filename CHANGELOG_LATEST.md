# TetherCraft v0.20.1

A small update. 0.20.0 and 0.20.1 work with each other; 0.19.0 and older cannot connect.

- Fixed: `tethercraft-mcp setup` could break the `config.toml` of Codex when TetherCraft was already entered there
  with quotes or in an inline table. On Linux and macOS a private settings file of an AI client stays private and
  keeps its owner, and a linked one stays a link.
- Fixed: when several TetherCraft programs start for the first time in the same moment, none of them reports the new
  identity file as damaged any more.
- The "LCARS Bracket" card style is now called "Pill Bracket". It looks the same.

## New in v0.20.0

**Update both PCs.** The login exchange changed: 0.20.0 and 0.19.0 or older cannot connect to each other.

- fix(security): both sides now prove that they hold the identity key they show. Before, a visitor who knew the
  password could claim to be another PC. Look through your address book for trusted helpers you did not mean to trust.
- fix(security): wrong passwords are counted per address over all connections, five in ten minutes, and thirty for
  the whole host. Before, every new connection started from zero.
- fix(net): every PC has one lasting identity for window, commands, hosting and assistant server, so a trusted
  helper is recognised on return and can use files, commands and access without a click. `tethercraft id` shows it.
- fix(host): visitors introduce themselves with their computer name; two with the same name get separate entries.
- fix(app): Promote on the Board keeps the 24 hour wait, as `book promote` does. It took effect at once.
- fix(host): sending files to the other PC works. The host ignored the blocks, so every upload, folder sync and
  broadcast to it ended with an error after 30 seconds.
- fix(sync): `sync` compares the right files. With a remote folder other than `.` it took every file for missing
  on the other side, so `--direction pull --delete --confirm` could delete the whole local folder. It also makes a
  missing remote folder, and `--conflict keep-both` stores the second version as `NAME.conflict-HASH` instead of
  copying over one. `--delete` now needs `--direction push` or `pull`.
- fix(security): file names sent by the other PC cannot lead out of the folder a download, `sync` or
  `collect-files` writes to.
- fix(net): a damaged identity file is reported instead of being replaced silently.
- feat(app): a program icon, in the window, the taskbar, the Start menu and Explorer.
- feat(app): a welcome screen with three ways to begin and three checks of what is ready. It comes after the
  safety question; untick it to skip it, Help > Welcome Screen... or `tethercraft gui --welcome` shows it again.
- feat(app): an empty board offers "Search the network" and "Add a PC" instead of naming a command, and a
  search that finds nothing says so.
- fix(app): 8 MB of stack for the main thread, as on Linux; debug builds overflowed the 1 MB Windows gives.
- docs: README rewritten with what was really tried and what does not work yet; help corrected (two-factor login
  locks every visitor out for now, and a grey picture is the scam protection).
- fix(app): no "translation catalog" warning in the terminal at every start.
- fix(release): the programs start on a Windows without the Visual C++ runtime. Up to 0.19.0 they need
  `VCRUNTIME140.dll` and do not start on a fresh Windows.
- fix(app): no black console window beside the app, and none flash up when it runs a helper program. In a
  terminal the command line prints as before. Before Windows 11 24H2 a console may show for a moment at the start.
- fix(installer): brings `tethercraft-mcp.exe`, which the Tools page and `tethercraft-mcp setup` need, and
  asks to close a running TetherCraft first.
- fix(mcp): `tethercraft-mcp setup` hands the folder lock (`--allow-path`, `--require-allow-path`)
  and the other server options on to the client. Before, it registered the client without them, so
  the server ran unlocked. To correct an entry, run `setup --client NAME` again with your lock and
  `--force`, which also drops comments and your own additions to the entry.
- fix(mcp): `setup` fails when it left an entry as it was, or when a named folder cannot be used.

## Install

Download the per-user `tethercraft-0.20.1-setup.exe` (no admin rights, adds a Start menu entry and an
uninstaller) or the plain `.exe` files below. `SHA256SUMS.txt` lists the checksums. The owner's manual is attached
as PDF (print, A5) and EPUB (phone, tablet, e-reader). The programs are not signed: Windows may ask, choose
"More info", then "Run anyway". Early software, not yet tested between two separate PCs.

Full history: CHANGELOG.md.
