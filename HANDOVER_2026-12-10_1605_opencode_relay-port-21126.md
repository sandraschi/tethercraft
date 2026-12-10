---
updated: 2026-12-10T16:05:00+01:00
agent: opencode-musespark
status: in-progress
tags: [tethercraft, relay, ports, rustdesk-collision]
---

## Handover: relay default port 21116 -> 21126 (2026-12-10 16:05)

User decision, executed verbatim: the rendezvous/relay default moves off
RustDesk's self-hosted range. 21116/21117 on this machine are hbbs/hbbr,
found live via Get-NetTCPConnection while the relay refused to bind
(os error 10013, "access denied").

## What changed (commit b73976b, pushed)

- `server --port` default 21116 -> 21126 (`main.rs` + parse test).
- Test fixtures using `relay.example:21116` updated to 21126.
- `docs/CONFIGURATION.md` ports table + `docs/TOOLS.md` server row updated.
- `CHANGELOG.md` "Unreleased" entry describing the move and why.
- Verified: full gates green (fmt, clippy -D warnings, workspace tests 0
  failed), fresh debug build reports `[default: 21126]`.
- Deliberately NOT changed: historical CHANGELOG entries, dated handovers,
  host default 21120 (already outside 21115-21119), discover UDP 21121.

## Open threads

- The running demo relay stays on 21122 (explicit flag, unaffected).
- Consider a TROUBLESHOOTING.md "port in use: check hbbs/hbbr" entry if
  this bites again; left out to keep this change surgical.
- A v0.16.0 (or patch) release to ship this is a maintainer call; the
  change is committed on main, unreleased.
