# Controller window

`tethercraft` with no args (or `tethercraft gui`, or double-clicking
`start.bat`) opens the native egui window. A top menu bar (Session, Edit,
View, Command, Window, Language, Help), seven sections (Board, Dashboard, Tailnet,
Session, Logs, Tools, Settings) plus a Help entry that opens the Help
Center, a right-side chat dock, and an audit tail. The section navigation
is either a top button bar (default) or a left sidebar: `Ctrl+B`, View >
Navigation or Window switches between them, and the choice is saved in
`ui.json`. Looks are locked by golden screenshots
(`cargo test -p tethercraft-app -- --ignored goldens`,
`UPDATE_SNAPSHOTS=1` to bless new ones after inspecting the `.new.png`).

## Menu bar

Session (connect selected, end session, quit), Edit (copy peer ID, clear
selection), View (every section, Help Center, a Navigation submenu with
Top button bar and Sidebar, the audit toggle, zoom, and a Skin submenu
listing every skin, dark ones first), Command (screenshot the on-screen
frame to a temp file, open Chat, summarize the session with the LLM,
command palette), Window (switch navigation, chat dock and audit
toggles), Help (in the
fleet standard order: Command Palette `Ctrl+Shift+P`, Keyboard Shortcuts
`F1`, the Help Center pages, Licenses & Notices, About). `Ctrl+,` opens
Settings, `Ctrl+B` switches the navigation between top bar and sidebar.
Language offers Auto (follows Windows), English, Deutsch, Francais,
Espanol, and Japanese, Korean and Chinese when a CJK font is installed;
the choice is saved in `ui.json` (`locale=`). See docs/i18n.md for what is
translated and how.

The Command Palette filters as you type and Enter runs the first match.
Keyboard Shortcuts is grouped and filterable. About lists the version,
platform, licence and where the settings, address book and host service
config live.

## Welcome screen

Shown at the start, after the safety question has been answered: three cards (Find PCs on this network, Add a PC
by address, Share this PC), and three pills that say whether this PC may be shared, how many PCs the address book
holds, and whether Tailscale is installed. Escape or Go to the Board closes it. Untick "Show this welcome screen on
startup" to skip it; Help > Welcome Screen... or `tethercraft gui --welcome` brings it back.

## Board: the peer kanban

One card per address-book peer, grouped into Ready to connect, First
contact (verify words), and Needs an address. Cards carry alias, id,
address, trust tier, and a green pinned-key / amber first-contact dot.
Click selects, double-click (or per-card Connect) opens the in-window dial
dialog: masked password, optional `--via` relay, view-only toggle,
non-blocking handshake. First contact shows a TOFU banner with the 8
fingerprint words until dismissed. Copy ID puts the id on the clipboard;
the filter box filters by name, id, tier, or address.

The toolbar above the cards holds the peer tools: filter, Connect,
+ Add, Edit, Remove, Promote, Demote, Scan LAN (UDP 21121 discovery, with
one-click add for what it finds) and Wake-on-LAN by MAC address. Card
decorations (Settings, Appearance, Card style): Clean Flat, Bold Drop
Shadow, Neon Outer Glow, Baroque Double Frame, LCARS Bracket.

## Dashboard

A summary that is true with no session open: peers (and how many are one
click from a session), open sessions, watched apps running on hosts,
tailnet PCs answering (`?` until a scan ran), and whether this PC may host.
Buttons lead to the Board and the Tailnet page. The cards wrap to fewer per
row in a narrow window.

## Session: the live stream

Frame view with Ctrl+wheel zoom (`Ctrl+0` resets), REC indicator, decode
error count, always-visible End session button, and a banner when the
remote stream ends. Pointer and keyboard forward to the host while the
session is not view-only. Leaving the tab keeps the session running and
drops queued frames so the background stays cheap.

### HUD and fullscreen

The session toolbar is a floating egui window anchored top-centre over the
stream, not a fixed row: it can be dragged anywhere, collapses to a small
`HUD` pill with `-`, and expands again from the pill. Because it is a
separate egui layer it keeps drawing above the image, which is what makes
fullscreen usable.

`Full` (or F11) hides the menu bar, the section tabs and both side panels and
asks the window manager for real fullscreen; `Esc` or `Exit full` returns.
The HUD stays over the stream in both modes, so End session, quality, audio,
pointer mode and the OSK toggle are always one click away.

With auto-hide on (Settings, default on), the HUD collapses to its pill after
3 s without pointer movement or a click, and a popup in the HUD keeps it open.
Moving the pointer to the top edge brings it back; the pill is always there
as a fallback.

### Pointer modes and the on-screen keyboard

- Pointer mode is chosen in the HUD: `Mouse` (absolute), `Touch`
  (tap/hold/swipe), `Trackpad` (relative with a painted virtual cursor) and
  `Gaming` (raw relative deltas).
- `Keyboard` toggles a QWERTY on-screen keyboard docked under the canvas:
  sticky Shift/Ctrl/Alt/Win, an Fn row, Ctrl+C/V/Z, Alt+Tab and Win+D, and
  arrow keys. It sends ordinary `InputEvent::Key` messages with Windows VK
  codes to the host, so the host needs no special support; it is for
  keyboardless Windows tablets, and the same intent maps to the FFI key
  calls for the future iPad client.
- Layout picker in the OSK bar: `US` or `DE`. German relabels the punctuation
  caps (ö ä ü ß) and turns the physical y and z keys into QWERTZ. The virtual
  keys are the Windows physical-key codes, so choose the layout the host is
  actually using; on a US host, DE sends the same physical keys a German
  keyboard would.
- The host reports its foreground keyboard layout in `SessionStart`, so
  connecting preselects US or DE automatically (`de`, `de-at`, `de-ch`,
  `en-us`, `en-gb`); an unknown tag leaves your last choice alone, and the
  picker always overrides.

## Chat: session text plus local LLM

A right-side dock next to the live session (toggle it in the top bar). It
starts closed and opens by itself when the host writes. Sent lines go to
the host over the encrypted channel and the host acknowledges them. The Summarize button sends the audit tail plus
your elicitation instructions to the configured local model and shows the
answer inline; Test LLM checks the endpoint with a one-line ping. Both say
exactly what failed instead of failing silently.

## Logs

This window's audit lines as a page of their own, each stamped with the
local time. A filter keeps lines where every typed word matches (any case);
the count, Copy shown and Save to file (a `logs` folder next to the
window settings) work on what the filter shows. The audit dock at the
bottom stays.

## Tools

Every command-line verb with its help line and a Copy button, read from
the program's own argument definitions, and every MCP tool, asked from
`tethercraft-mcp` itself. Neither list is typed by hand, so neither can
drift from the program.

## Help Center

One resizable window (`F1` for shortcuts; Help menu for the pages) with
side tabs: Get Started, Functions, Usage, Tips & Tricks, Pitfalls &
Safety, Planned Extensions, Other Crafts, Bundled Skills, and Project
Files & Docs (README, tools, features, threat model, security policy,
changelog). Pages are rendered markdown in a reading column with Copy;
`Esc` closes it.

## Settings: appearance, chat LLM, about

- **Appearance**: six console skins (Tether Dark default, Club Dark,
  Midnight Ops, Daylight Booth, Synthwave Outrun, Baroque Velvet & Gold),
  six procedural backdrops (Solid, Brushed Metal, Carbon Weave, Starfield,
  Sparkle Club, Gold Damask), backdrop intensity, card opacity, and card
  style (Clean Flat, Bold Drop Shadow, Neon Outer Glow, Baroque Double
  Frame, LCARS Bracket) sliders and dropdowns.
  Persisted to `ui.json` next to the store; Daylight Booth keeps full
  contrast for bright rooms. Status colours (connected, warning, error,
  pinned key) come from the skin, and tests hold every skin to WCAG
  contrast: 7:1 for text, 4.5:1 for muted text and status colours.
- **Chat & LLM**: endpoint (default local Ollama `http://127.0.0.1:11434`)
  plus model name plus summary instructions (your elicitation wording),
  saved to `ui.json`. No model is bundled and nothing phones home; with
  no model set the buttons say so.
- **About**: version, transport tier, store and config paths.

The R1 install gate (20-second wait,
answer stored in `onboarding.txt`) runs on first launch; yes or not-sure
enables 24 h outgoing-only with a banner.

Background pictures: backdrops are painted procedurally (no binary assets
ship in the repo). Dropping a custom photo behind the panels would need an
image decoder dependency; that trade is documented, not taken.
