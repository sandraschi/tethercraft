# TetherCraft v0.19.0

Changes since v0.18.0:

- fix(relay): do not swallow the peer's first bytes with the claim reply
- fix(scripts): make Get-FileHash resolve under Windows PowerShell 5.1
- docs: refresh version claims to 0.18.0 and list current UI
- tests: widen ConPTY and FFI frame timeouts for parallel runs

## Install

Download the per-user `tethercraft-0.19.0-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual is attached as PDF
(print, A5) and EPUB (phone, tablet, e-reader). The exes are unsigned:
Windows SmartScreen may ask, choose "More info" then "Run anyway".

---

_Previous release notes, kept for reference (full history in CHANGELOG.md):_

# TetherCraft v0.18.0

A window release. No wire change: a 0.18.0 controller and a 0.17.0 or 0.16.1 host work together,
and the other way round.

## Languages

- New **Language** menu: Auto (follows Windows), English, Deutsch, Francais, Espanol, and
  Japanese, Korean and Chinese when a CJK font is installed. The choice is saved.
- Translated: menus, navigation, Board, Dashboard, Help menu and Help Center tabs, dialog titles,
  session and file-manager buttons, the host panel's main controls. The rest is still English,
  including the onboarding safety question (next).
- All translations are machine-made and **unreviewed**; corrections welcome (docs/i18n.md).

## Navigation and Help

- Section navigation is a top button bar (default) or a left sidebar: `Ctrl+B`, View >
  Navigation or Window. The old Peers sidebar is gone; its tools are a toolbar above the Board.
- One Help: the Help menu in the fleet standard order, and the Help Center with all topics.

## Narrow windows

- Board columns stack into one scrolling column below 3 x 210 px instead of drawing cards over
  each other; Dashboard cards wrap. Checked by screenshots at 640 and 900 px, in English and
  German, and every page in every language is rendered at 640 x 480 in the tests.
- Painted status dots (the font had no round dot glyph).

## Docs and agents

- docs/PRD.md (with plain-language Part 1), docs/TIERED_PLAN.md, docs/i18n.md.
- `llms.txt`, `llms-full.txt`, `glama.json`; release smoke checks the MCP `initialize`.

Full notes: CHANGELOG.md.
