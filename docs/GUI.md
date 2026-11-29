# Controller window

`tethercraft` with no args (or `tethercraft gui`, or double-clicking
`start.bat`) opens the native egui window. Five sections in the top tab bar,
Board / Session / Chat / Settings / Help, plus a sidebar and an audit tail.

## Board: the peer kanban

One card per address-book peer, grouped into Ready to connect, First
contact (verify words), and Needs an address. Cards carry alias, id,
address, trust tier, and a green pinned-key / amber first-contact dot.
Click selects, double-click (or per-card Connect) opens the in-window dial
dialog: masked password, optional `--via` relay, view-only toggle,
non-blocking handshake. First contact shows a TOFU banner with the 8
fingerprint words until dismissed. Copy ID puts the id on the clipboard;
the sidebar search box filters by name, id, tier, or address.

## Session: the live stream

Frame view with Ctrl+wheel zoom (`Ctrl+0` resets), REC indicator, decode
error count, always-visible End session button, and a banner when the
remote stream ends. Pointer and keyboard forward to the host while the
session is not view-only. Leaving the tab keeps the session running and
drops queued frames so the background stays cheap.

## Chat: session text plus local LLM

Sent lines go to the host session log over the encrypted channel (replies
are not streamed back). The Summarize button sends the audit tail to the
configured local model and shows the answer inline; Test LLM checks the
endpoint with a one-line ping. Both say exactly what failed instead of
failing silently.

## Settings: appearance, chat LLM, about

- **Appearance**: five console skins (Tether Dark default, Club Dark,
  Midnight Ops, Daylight Booth, Synthwave Outrun), five procedural
  backdrops (Solid, Brushed Metal, Carbon Weave, Starfield, Sparkle Club),
  backdrop intensity and card opacity sliders. Persisted to `ui.json` next
  to the store; Daylight Booth keeps full contrast for bright rooms.
- **Chat & LLM**: endpoint (default local Ollama `http://127.0.0.1:11434`)
  plus model name, saved to `ui.json`. No model is bundled and nothing
  phones home; with no model set the buttons say so.
- **About**: version, transport tier, store and config paths.

Toggle the sidebar from the top bar. The R1 install gate (20-second wait,
answer stored in `onboarding.txt`) runs on first launch; yes or not-sure
enables 24 h outgoing-only with a banner.

Background pictures: backdrops are painted procedurally (no binary assets
ship in the repo). Dropping a custom photo behind the panels would need an
image decoder dependency; that trade is documented, not taken.
