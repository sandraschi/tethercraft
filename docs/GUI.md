# Controller window

`tethercraft` with no args (or `tethercraft gui`, or double-clicking
`start.bat`) opens the native egui window. A top menu bar (Session, Edit,
View, Command, Window, Help with the standard five dialogs), four tabbed
sections, Board / Session / Settings / Help, plus a sidebar, a right-side
chat dock, and an audit tail. Looks are locked by golden screenshots
(`cargo test -p tethercraft-app -- --ignored goldens`,
`UPDATE_SNAPSHOTS=1` to bless new ones after inspecting the `.new.png`).

## Menu bar

Session (connect selected, end session, quit), Edit (copy peer ID, clear
selection), View (section tabs, sidebar and audit toggles, zoom),
Command (screenshot the on-screen frame to a temp file, open Chat, summarize
the session with the LLM, command palette), Window (sidebar and audit
toggles), Help (command palette, keyboard shortcuts, project files & docs,
licenses & notices, about TetherCraft). `Ctrl+,` opens Settings, `Ctrl+B`
toggles the sidebar.

## Board: the peer kanban

One card per address-book peer, grouped into Ready to connect, First
contact (verify words), and Needs an address. Cards carry alias, id,
address, trust tier, and a green pinned-key / amber first-contact dot.
Click selects, double-click (or per-card Connect) opens the in-window dial
dialog: masked password, optional `--via` relay, view-only toggle,
non-blocking handshake. First contact shows a TOFU banner with the 8
fingerprint words until dismissed. Copy ID puts the id on the clipboard;
the sidebar search box filters by name, id, tier, or address. Card
decorations (Settings, Appearance, Card style): Clean Flat, Bold Drop
Shadow, Neon Outer Glow, Baroque Double Frame, LCARS Bracket.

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

A right-side dock next to the live session (toggle it in the top bar).
Sent lines go to the host session log over the encrypted channel (replies
are not streamed back). The Summarize button sends the audit tail plus
your elicitation instructions to the configured local model and shows the
answer inline; Test LLM checks the endpoint with a one-line ping. Both say
exactly what failed instead of failing silently.

## Settings: appearance, chat LLM, about

- **Appearance**: six console skins (Tether Dark default, Club Dark,
  Midnight Ops, Daylight Booth, Synthwave Outrun, Baroque Velvet & Gold),
  six procedural backdrops (Solid, Brushed Metal, Carbon Weave, Starfield,
  Sparkle Club, Gold Damask), backdrop intensity, card opacity, and card
  style (Clean Flat, Bold Drop Shadow, Neon Outer Glow, Baroque Double
  Frame, LCARS Bracket) sliders and dropdowns.
  Persisted to `ui.json` next to the store; Daylight Booth keeps full
  contrast for bright rooms.
- **Chat & LLM**: endpoint (default local Ollama `http://127.0.0.1:11434`)
  plus model name plus summary instructions (your elicitation wording),
  saved to `ui.json`. No model is bundled and nothing phones home; with
  no model set the buttons say so.
- **About**: version, transport tier, store and config paths.

Toggle the sidebar from the top bar. The R1 install gate (20-second wait,
answer stored in `onboarding.txt`) runs on first launch; yes or not-sure
enables 24 h outgoing-only with a banner.

Background pictures: backdrops are painted procedurally (no binary assets
ship in the repo). Dropping a custom photo behind the panels would need an
image decoder dependency; that trade is documented, not taken.
