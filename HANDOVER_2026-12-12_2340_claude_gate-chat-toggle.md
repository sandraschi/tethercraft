# Handover 2026-12-12 23:40 - claude (Fable 5.2) - onboarding gate, chat receipts, sidebar toggle

Follows `HANDOVER_2026-12-12_2310_opencode_osk-dashboard-handover.md`. Claude owns the repo for
now; opencode stepped back. Gates green at this commit: fmt, clippy `-D warnings`,
`cargo test --workspace` (246 passed, 0 failed, 6 ignored).

## Correction to the previous handover

It says v0.16.0 was tagged by Fable with commits `0dab9c6`, `1ead5d7`, `99f653d`. The tag
`v0.16.0` points at `0dab9c6`. This session made neither `0dab9c6` nor `1ead5d7`, and did not
tag or release anything. `99f653d` is this session's security fix and came after the tag: it is
not in the v0.16.0 assets.

## Done

| Commit | What |
|---|---|
| `99f653d` | R1 / R7: the `host` verb and the service now ask the same onboarding decision as the window (`core::Onboarding::hosting_block`). Tests start the real binary on an empty profile. SECURITY.md, LICENSE-APACHE. |
| this one | Chat receipts (`MessageKind::ChatAck`), honest chat dock text, requests after chat no longer confused by chat traffic, one sidebar toggle. |

## What was found about the two owner-reported defects

- **Chat "dead".** The host-to-controller chat path already worked (host panel reply box ->
  `SessionControl::chat_out` -> `ChatMsg` -> `remote:` line). What was missing was any sign that
  a sent line arrived, and the dock said replies are not streamed back, which was untrue. With a
  host that has no panel (service, `--no-ui`) nobody can answer; the controller now says so.
- **Sidebar toggle "broken".** All four places flipped the same bool, so no double flip was
  found in the code. What differed: two labels for one thing, menus that stayed open after the
  click, and Ctrl+B firing while typing. Those are fixed. **Not verified by eye**: the window
  was not opened in this session. If the toggle still feels wrong, the next step is to watch it.

## Open, in the owner's priority order

1. Dashboard hero and KPI cards.
2. Logs page (audit is still a bottom dock) and Tools page (CLI verbs, MCP tools).
3. i18n.
4. Skin discoverability, Help menu in the standard shape, visual pass.
5. `llms.txt`, `llms-full.txt`, `glama.json`.

Security follow-ups from this session, not started:

- The onboarding answer is a plain file. Sign it with the host identity key.
- The session audit line reads `refused-outgoing-only` for both gate reasons;
  `HostingBlock::as_str` has the right words, the host crate does not use them yet.
- No fuzz targets. THREAT_MODEL item 10 now says so.
- README and code comments say "RustDesk-style" (Storytold naming rule).
- GitHub private vulnerability reporting is off for this repo; SECURITY.md points to it.

## Release

Not cut. `main` holds a security fix and a protocol addition that v0.16.0 lacks. A v0.16.1 needs
the owner's go.

## Traps

- `rpc::rpc` returns the first envelope that is not a frame. Any new unsolicited host message
  must be added to its skip list, or the next request on that session fails with
  "host answered X with Y". There is a test for chat now
  (`a_request_right_after_chat_still_gets_its_own_answer`); copy it for the next such kind.
- New `MessageKind` variants go last. The wire encodes the variant index.
- `permission_for_kind` in `tethercraft-host/src/lib.rs` is an exhaustive match: a new kind does
  not compile until it is placed there.
