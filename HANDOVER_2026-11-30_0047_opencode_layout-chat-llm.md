---
updated: 2026-11-30T00:47:00+01:00
agent: opencode-musespark
status: in-progress
tags: [tethercraft, gui, layout, chat-dock, llm-settings]
---

## Handover: layout fixes - menu bar on top, chat dock right, LLM elicitation (2026-11-30 00:47)

User correction round: the menu bar rendered UNDER the button bar, chat was
a full tab instead of a right collapsible dock, and LLM settings had no
elicitation controls. All fixed on main, gates green.

## What changed

- Menu bar moved above the tab bar (was rendered after it, so egui stacked
  it underneath). Order is now: menu bar, tabs + panel toggles, banners,
  sidebar, chat dock, central panel, audit tail.
- Chat is a right-side collapsible dock (`SidePanel::right`, resizable
  180-420 px) instead of a central tab; `AppSection::Chat` removed (tabs
  are Board/Session/Settings/Help again). Top bar and Command menu gained
  a Chat toggle. The dock shows history, send box with Enter-to-send,
  Summarize and Test buttons, and LLM answers inline.
- LLM elicitation settings: endpoint, model, plus a multiline summary
  instructions field, all persisted to `ui.json` (new `llm_instructions`
  key, old files still load). Summarize builds
  instructions-then-audit-lines; the default instructions equal the old
  hard-coded prompt, so current behavior is unchanged until edited.
- Duplicate `llm_endpoint`/`llm_model` load arms removed (leftover of an
  earlier edit; `-D warnings` caught it as unreachable patterns).

## Notes for the next agent

- `docs/GUI.md` updated (dock + elicitation). Help topic
  `SkinsAndChat` already said dock-style wording; verify it reads right.
- `CHANGELOG.md`, `CHANGELOG_LATEST.md`, `Cargo.toml` (0.11.0), and
  `Cargo.lock` have uncommitted changes from another agent's release prep.
  I did not touch them.
- Visual proof of the new layout is still open (same kittest gap as
  before). The user runs the app themselves; ask them to confirm the dock
  width and menu order on their screen.
