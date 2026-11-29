---
updated: 2026-11-29T20:07:00+01:00
agent: opencode-musespark
status: in-progress
tags: [tethercraft, gui, skins, chat, llm, docs, skill]
---

## Handover: djcraft-style beauty pass (2026-11-29 20:07)

Sandra asked for: djcraft esthetics (skins, background pics), enhanced
chat + LLM, a skill, good settings subsection, switchable sidebar/button
bar, and a friendly cartoon README split into sub-READMEs. All landed on
main, gates green (162 workspace tests passed, clippy `-D warnings` clean,
fmt clean). Departures from storytold craft-agents SHOULDs are listed at
the bottom, with reasons, per that standard's own rule.

### What landed

- `skin.rs` (new): 5 console skins (Tether Dark default, Club Dark,
  Midnight Ops, Daylight Booth high-contrast light, Synthwave Outrun), 5
  procedural backdrops (Solid, Brushed Metal, Carbon Weave, Starfield,
  Sparkle Club) painted per-frame behind Board/Help/Chat/Settings (never
  over the live stream), `ui.json` persistence next to the store, plus
  tests (unique names, light-mode contrast floor, roundtrip, fallbacks).
  Backdrops are procedural, not image files: no `image` decoder exists in
  the offline cargo cache, and adding a network build dep for decoration
  was the wrong trade. Custom photo backgrounds stay a documented
  non-goal in `docs/GUI.md` until a decoder is vendored.
- Window sections grew Board / Session / Chat / Settings / Help with a
  top tab bar; sidebar is toggleable from the top bar.
- `llm.rs` (new): dependency-free local-LLM client (manual HTTP/1.0 over
  TcpStream to an Ollama-compatible `/api/chat`, non-streaming). Chat tab
  sends session chat over the E2E channel with local echo (host does not
  stream replies back - stated in UI and help), Summarize sends the audit
  tail, Test pings the endpoint. Every failure is a readable string;
  worker threads keep the window responsive.
- Settings section: appearance (skin/backdrop dropdowns, intensity and
  card-opacity sliders), Chat & LLM (endpoint, model, save, test), About.
  LLM settings persist to `ui.json`; the dial modal and board were
  untouched except the skin accent ring and card fill.
- `skills/tethercraft-remote/SKILL.md`: frontmatter plus MCP/CLI workflow,
  relay/service notes, and explicit refusal rules (confirm gates, no
  coaching around R1/R2/TOFU).
- README split: cartoon mascot (`docs/assets/mascot.webp`, generated,
  verified visually) on a short friendly root README; feature matrix and
  closing plan moved to `docs/FEATURES.md` (screenshot + audit log rows
  re-graded Implemented with evidence); Controller UI deep-dive to
  `docs/GUI.md`; new `docs/ARCHITECTURE.md` was reverted on discovery
  that agy owns one - root README links to theirs instead.
- Staleness pass: published v0.10.0 notes denied E2E (it shipped in
  v0.10.0) - fixed in CHANGELOG, CHANGELOG_LATEST, and on the GitHub
  release via `gh release edit`. README install/one-liner now v0.10.0
  with the raw-githubusercontent bootstrap (hash-verified identical).
  VBox-over-RustDesk typing failure recorded in `docs/VMTEST.md`.
- Verified end to end: `scripts/install-from-release.ps1` installs from
  the live release (SHA ok), exe runs, `tethercraft status` reports E2E
  tier 3. New `start.ps1 -Smoke` path untouched.

### Deliberate departures from storytold craft-agents SHOULD

- Rule 15 (translation system, English-as-key): no i18n infra exists in
  this repo; all new user-facing strings are plain English. A translation
  pass is a separate project, not smuggled into a beauty pass.
- Rule 14 (panels act only through registered commands): no command bus
  exists in the egui layer; settings write `ui.json` directly and chat
  sends over the session. Honest local behavior, no fake command layer.
- Rule 21 (accessibility treeread + live regions): not implemented; no
  a11y test harness exists here. Color is never the only signal (dots
  pair with text, pins pair with words).
- The `service status` verb does not exist: INSTALL.md claimed it and
  that claim was removed rather than building a stub.

### Open threads (not mine unless asked)

- GUI in-window dial + TOFU notice are agy's; board now uses the skin
  accent for the selection ring - visual check welcome.
- The pacing incident (deadline pacing vs latest-wins) stays reverted;
  agy's sync_channel(2) fix is the standing solution.
- Two-machine LAN bench, hardware H.264 MFT, Winlogon helper flows:
  unchanged, see `docs/FEATURES.md` real blockers.
- Bare `HANDOVER.md` in repo root predates the dated-handover rule and
  was left untouched per the new standard; it is superseded by dated
  files including this one.
