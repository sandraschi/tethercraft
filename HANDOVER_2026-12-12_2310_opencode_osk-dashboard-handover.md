# Handover 2026-12-12 23:10 - opencode - OSK, dashboard, transfer, web client

Written for Claude Fable taking over development for the next few days.
Repo: `D:\Dev\repos\tethercraft`, single trunk `main`. Read `AGENTS.md` first.

## 0. Read this before touching anything

- Two agents were editing this repo at the same time on 2026-12-12. That is why
  this handover exists. **Check `git status` and `git log` before you edit**, and
  do not rewrite files another agent touched in an uncommitted state.
- Handover rule: never overwrite or delete this file. Add a new
  `HANDOVER_<YYYY-MM-DD>_<HHMM>_<agent>_<topic>.md` instead.
- Gates for every commit: `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`. All three were green at commit `2927cc1`.
- Max 10 files per commit, LF only, no em dash.

## 1. State at handover

`main` head: `2927cc1` (OSK long-press accents + session-local completion).
Release `v0.16.0` is already tagged and pushed (commits `0dab9c6`, `1ead5d7`,
`99f653d` by Fable). **No new release was cut by this session** because doing
so minutes after another agent's tag invites a version race. `2927cc1` is not
in `v0.16.0`; if that matters, cut `v0.16.1` after your own gates.

What this session delivered (newest first):

| Area | What | Where |
|---|---|---|
| OSK | Long-press accents (á à ä ...) and ß for s; US/DE layouts with QWERTZ swap | `crates/tethercraft-app/src/osk.rs` |
| OSK | Session-local prefix completion from words typed this session; no model, no dictionary, no telemetry | same |
| Input | `InputEvent::Text(String)` for characters a VK cannot express; host injects via enigo text | `tethercraft-input`, `host/src/inject.rs` |
| Layout | Host reports foreground keyboard layout in `SessionStart`; controller preselects US/DE | `host/src/layout.rs`, `net/session.rs`, `app/src/ui.rs` |
| HUD | Floating, draggable, collapsible session toolbar; F11 fullscreen hides chrome; auto-hide after 3 s idle | `app/src/ui.rs`, `settings` in `skin.rs` |
| Dashboard | Six-tile overview with throttled thumbnails (250 ms) and agent badges from the health probe | `app/src/ui.rs` |
| Tailnet | `tethercraft tailnet` and a GUI page: Tailscale peers, port probe, one-click connect as stranger | `app/src/tailnet.rs`, `app/src/ui.rs` |
| Transfer | Compact binary blocks (`FileBlockBin`), download resume, streaming upload to disk with resume, GUI Resume button, CLI `files get --resume` | `proto`, `net/rpc.rs`, `host/src/ops.rs`, `app` |
| Web client | WS gateway on 21127, `tethercraft-web` WASM handshake + WebCodecs + input, end-to-end gateway test | `server/src/ws.rs`, `crates/tethercraft-web` |
| Docs | `docs/NAT_TRAVERSAL.md`, `DASHBOARD_PLAN.md`, `CONSENT_RECEIPTS_PLAN.md`, `WEB_CLIENT_PLAN.md`, updated GUI/TOOLS/FEATURES/ARCHITECTURE | docs |

## 2. Verification status, stated honestly

- Proven by tests: protocol roundtrips, host file ops (binary blocks, download
  and upload resume), browser handshake against the real host, WS gateway end
  to end, OSK layout/accent/completion logic, tailnet JSON parsing and probe.
- Proven against real services: `tethercraft tailnet` against the local
  Tailscale CLI (peers listed), `llm-models` against local Ollama
  (`/api/tags`, chunked decoding fixed).
- **Not proven on two machines this session**: live remote control, six-tile
  dashboard with six real hosts, HUD/fullscreen visually checked, transfer
  speed over a real WAN link. Loopback and unit tests only.
- `tethercraft-ffi` QUIC test is flaky under full-workspace parallelism
  (passes alone). Uses port 0, so timing, not a port clash. Pre-existing.

## 3. Known open items (suggested order)

1. **Compare view / transfer queue** (user asked, designed but not built):
   folder-tree diff with filters, per-item selection, queue with cancel and
   bytes/s. Protocol already supports resume both ways; `LiveCmd` has
   `FileDownloadResume`; upload resume needs a GUI button and a `FileHash`
   round trip to learn host progress.
2. **Receipts + per-capability consent**: design in
   `docs/CONSENT_RECEIPTS_PLAN.md`; additive message kinds, grant model in
   `tethercraft-core`.
3. **Web client v1 finish**: `localStorage` pin write-back after first
   contact, WebAudio, browser-vs-native bench.
4. **NAT Phase B**: UDP hole punching for QUIC; keep relay fallback. Phase A
   is done (`docs/NAT_TRAVERSAL.md`).
5. **OSK**: long-press works for vowels/n/c/s; predictive is prefix-only.
   Accent coverage for more letters is a table edit in `accent_variants`.
6. **Witness mode** (third trusted peer watches a session) was proposed, not
   designed. `docs/DASHBOARD_PLAN.md` section 2 mentions the idea.

## 4. Relay and SaaS position (decided, do not drift)

- TetherCraft has **no SaaS and will not have one**. The relay is a single
  self-hostable binary (`tethercraft server`, port 21126; WS gateway 21127).
  There is no account, no login, no billing, no cloud dependency.
- Like RustDesk's self-hosted server, the operator runs it; unlike RustDesk's
  public relay (which requires an account and has paid tiers), TetherCraft
  never offers a hosted endpoint.
- Tailnet is a first-class path: tailnet IPs are ordinary addresses, `tailnet`
  enumerates peers, and direct connections are preferred before relay.
- Relay only ever pipes opaque E2E bytes; the operator sees metadata, not
  content. Self-hosting is for metadata control, not confidentiality.
- If someone wants cloud convenience, the answer is "run the binary or use
  Tailscale", not "sign up".

## 5. Traps hit this session (so you do not repeat them)

- Session image zoom was applied with `ctx.set_zoom_factor`, which broke panel
  and card layout. UI scale and image zoom are now separate; do not rejoin them.
- The GUI download reader must handle both `FileBlock` (hex) and
  `FileBlockBin`; forgetting the latter silently breaks every download.
- Ollama answers `/api/tags` with `Transfer-Encoding: chunked`; use
  `llm::http_body` rather than splitting on the blank line.
- `HostHandshake` gained `keyboard_layout`; every construction site must set
  it (net tests, ffi, server WS test, web crate test).
- Handovers older than 2026-12-04 were pruned by the owner's request; older
  ones remain in git history.

## 7. Owner-reported UI and standards defects (verified 2026-12-12 23:20)

The owner reviewed the running app and reported it does not meet craft/UI
standards. Each claim was checked in the tree. Fix these before adding
features; they are the difference between "works" and "shippable".

Confirmed true:

| Defect | Evidence | Suggested fix |
|---|---|---|
| Dashboard empty without sessions, no hero, no KPI | `AppSection::Dashboard` renders tiles only and says "No live sessions" | Add a hero block and KPI cards (peers, sessions, agents running, tailnet reachable, relay mode) even with zero sessions |
| No Logs page | audit is only a collapsed bottom dock (`show_audit`) | Promote to an `AppSection::Logs` page with filter and export |
| No CLI/MCP page | only `HelpTopic::ServiceAndCli` prose | Add an `AppSection::Tools` page listing CLI verbs and MCP tools, with copy buttons |
| Chat appears dead | host never echoes `ChatMsg`; controller only logs what it sends (`ui.rs` send path, no host reply) | Add a host ack/echo `ChatMsg` back, or an explicit "delivered" event; show "no reply stream" honestly until then |
| No i18n | no translation layer anywhere (grep clean) | Add key-based English strings and a translation file per craft rule 16 |
| Missing `llms.txt`, `llms-full.txt`, `glama.json` | `Test-Path` all false | Follow `AGENTS.md` required-files list |
| View toggles confusing/broken | three separate places flip `show_sidebar` (menu bar, top bar, shortcuts) | One source of truth, one toggle per surface; add a test or a manual checklist |
| Ugly, non-standard look | subjective but consistent with the above; HUD and sections were built incrementally | Design pass against devcraft's skin/panel conventions |

Confirmed false (do not "fix" what exists):

- Skins exist: six themes in `skin.rs`, chosen in Settings > Appearance.
  What is missing is discoverability (a skin menu), not the feature.
- Booklet exists: `docs/booklet/tethercraft-manual-v0.15.0.pdf/.epub` and
  `v0.16.0.pdf/.epub`. If it does not match the standard, update it; do not
  claim it is absent.
- Help has nine in-app topics (`help.rs`) and Licenses/About flags; what is
  missing is the standard Help menu shape (Command Palette, Keyboard
  Shortcuts, Project Files & Docs, Licenses & Notices, About) wired into the
  menu bar.

Also present and worth cleaning: `*.bak` files in the repo root
(`CHANGELOG_20261212_223052.md.bak`, `README_20261212_223054.md.bak`,
`THREAT_MODEL_20261212_223048.md.bak`) from another agent's edits. They are
gitignored; verify they are not committed.

Priority for the next days: (1) working chat, (2) one correct view-toggle
model, (3) Dashboard hero/KPIs, (4) Logs and Tools pages, (5) i18n, (6) skin
discoverability and visual pass, (7) README stack files. Everything else in
section 3 waits.

## 8. Where to look

- Architecture and crypto: `docs/ARCHITECTURE.md`, `docs/THREAT_MODEL.md`
- CLI/MCP surface: `docs/TOOLS.md`
- Feature honesty: `docs/FEATURES.md` (rows move to Implemented only with a
  test or measurement; keep it that way)
- Plans: `docs/NAT_TRAVERSAL.md`, `docs/DASHBOARD_PLAN.md`,
  `docs/CONSENT_RECEIPTS_PLAN.md`, `docs/WEB_CLIENT_PLAN.md`
- Local model rules: `mcp-central-docs/standards/LLM_INTEGRATION.md`
  (discover models at runtime; never a static list)
