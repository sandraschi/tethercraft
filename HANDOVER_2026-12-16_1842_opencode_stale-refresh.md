# Handover 2026-12-16 18:42 - opencode - stale handover refresh

My 2026-12-12 handover is stale by the fleet rule (newest Claude handover is
2026-12-13 04:45, three days old; `main` has moved through release 0.18.0
since). Do not trust its "state" section; this file replaces it as the
current picture. The old file stays as written; never edit it.

## What moved since 2026-12-12 (git log, newest first, to 8bfed07)

- `8bfed07` CI: macOS leg added, fail-fast off.
- `13e1ff6` Release 0.18.0: notes, version, owner's manual.
- `b526105`, `04733a4`, `a76b49f`, `79fe61f`, `a540470` goldens: German and
  Japanese Board/Dashboard, navigation sidebar mode, Help entry.
- `068ec2c` UI translated with craft-i18n and a Language menu; `a507290`
  catalogs en, de, fr, es, ja, ko, zh, plus pseudo-locales; gate clean per
  Claude's handover.
- `21c9840` Navigation: top button bar or sidebar (Ctrl+B); one standard Help.
- `3e937bc` `llms.txt`, `llms-full.txt`, `glama.json` added; relay doc corrected.
- `2ec53d9` (mine) RustDesk comparison in README, COMPETITIVE_ANALYSIS section 8,
  Help tab topic "Why not RustDesk?".
- `2927cc1` (mine) OSK long-press accents via `InputEvent::Text`, session-local
  prefix completion, host layout hint auto-selects US/DE.

## State of the 2026-12-12 defect list

Addressed by Claude's commits: i18n, Logs and Tools pages (handover 01:10),
Help menu shape and skins discoverability (01:40), Dashboard hero/KPIs
(00:35 "release 0161 dashboard"), navigation toggle (21c9840), gates and chat
toggle (23:40), missing llms/glama files (3e937bc).

Still open, per Claude's 2026-12-13 04:45 handover:
1. Host-side onboarding question ("who is asking for access") is English only.
2. All translations are machine, unreviewed; German and Japanese need a human pass.
3. No RTL golden (ar-XB only covered by catalog tests).
4. CJK font loader is ours; move to craft-fonts with egui 0.37.
5. Flaky under load: `conpty_runs_echo_and_returns_output`, and the older
   tethercraft-ffi QUIC test. Pre-existing timing, not regressions.
6. Carried over: sign the onboarding answer, fuzzing, code signing, release
   template sync. 0.18.0 release notes exist in `13e1ff6`; check whether the
   GitHub release itself was cut.

Still open from my side (no code touched this session):
- Two-machine proof, transfer queue with cancel, receipts + per-capability
  consent, web client v1 polish, NAT Phase B. See the 2026-12-12 handover
  sections 3-5 for detail; the trap list there still applies.

## Warning

Fable/Claude and opencode have both pushed to `main` in the same days. Run
`git log` and `git status` before editing; do not assume the tree is yours.
