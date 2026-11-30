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
