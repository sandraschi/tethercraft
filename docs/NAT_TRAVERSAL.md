# NAT traversal plan - relay-first to direct-first (Phase A done)

Landed: server `direct` addrs (A1), net `fetch` + `dial_first` + `auto_connect`
(A2), app direct-first `live_session` + `route` verb (A3), host `register` +
heartbeat in CLI and service (A4). Next is the two-machine proof, then Phase B.

Goal: keep relay-first reliability, add direct-first attempts so LAN, Tailscale,
and easy NATs skip the relay without changing trust or crypto. No display driver,
no kernel work. WGC capture only.

Status on main today:
- Direct TCP dial works on LAN. Proven Goliath to VirtualBox guest.
- QUIC/UDP dial works with `quic://host:port`, pinned Ed25519 cert.
- WAN uses `tethercraft-server` bridge/claim: host `await_bridge` + `check` poll,
  controller `bridge`, both `claim` with one-time token, then `bridge_pair`
  pipes raw bytes. 60 s token expiry with sweep.
- E2E runs inside `SessionStream`: SPAKE2 PAKE, then directional ChaCha20-Poly1305
  keys bound to SPAKE2 secret plus both Ed25519 keys. Relay sees opaque bytes only.
  Threat model item 9 already covers this.
- `Candidate` + `sort_candidates` + `punch_udp` exist as stubs. `punch_udp`
  returns NotImplemented until a two-network run proves it.

Non-goals for Phase A:
- No UDP hole punching packet loop yet.
- No STUN server, no UPnP/NAT-PMP/PCP yet.
- No change to permissions, tiers R1-R7, audit log, TOFU pinning, or E2E.

## Approach

Problem: `register` stores only the observed TCP source addr (ephemeral port),
so `lookup` cannot give a dialable direct addr for a host behind NAT.
Controller with `--via SERVER` therefore always relays, even when direct would work.

Phase A fixes the address book, not the NAT:
1. Host registers its real listen addrs alongside the observed addr.
2. Controller fetches candidates from the server, sorts host first, tries direct
   with short timeouts, falls back to relay.
3. Handshake, TOFU, permissions, and audit are identical on both paths.

This is safe because candidate addrs are hints only. Authentication still happens
in SPAKE2 + pinned key + E2E. A malicious server can suggest a wrong addr (DoS)
but cannot read or forge a session.

## Phase A design (this task)

Server (`crates/tethercraft-server/src/lib.rs`):
- `Req` gains optional `direct: Vec<String>`. Max 8 entries, each max 64 chars,
  trimmed, empties dropped. Invalid entries are ignored, never rejected, so old
  clients keep working.
- `Entry` stores `direct: Vec<String>` plus existing `addr` (observed) and `key`.
- `PeerRecord` gains `direct: Vec<String>` with serde default for backward compat.
- `register` accepts old shape (no direct) and new shape (with direct).
- `lookup` returns `{id, key, addr, direct}` where `addr` stays the observed addr.
- Existing ops (`heartbeat`, `list`, `attach_relay`, `send`, `await_bridge`,
  `check`, `bridge`, `claim`) unchanged.

Net (`crates/tethercraft-net/src/session.rs` + new `candidates.rs` or inline):
- `fetch_candidates(server, target) -> (observed: Option<String>, direct: Vec<String>)`
  via a short `lookup` connection. Timeout 5 s. Never fails the session, empty
  list means relay-only.
- `dial_first(candidates, timeout_each)`: try each `host:port` and
  `quic://host:port` in sorted order. TCP 2 s each, QUIC 2 s each. First success wins.
- `auto_connect(server, target, direct_addr_hint)`: candidates = hint + fetched,
  deduped, sorted with existing `sort_candidates`. Try direct, then `relay_connect`.
  Return value notes which path won for logging and audit.
- No new crypto. `controller_handshake` runs unchanged on whichever socket wins.

App (`crates/tethercraft-app/src/main.rs`):
- `live_session(peer, password, via)`: when `via` is set, call `auto_connect`
  instead of straight `relay_connect`. Direct attempt first, relay fallback.
  Keep the current hard rule: relay needs a known host key, no TOFU over relay.
- Log one line: `direct <addr>` or `relay via <server>` at info level, plus audit event.
- New `route <peer> [--via SERVER]` verb (read-only): prints sorted candidates and
  which would be tried first. No session, no password, for debugging NATs.

Tests (must pass before merge):
- `server::register_lookup_roundtrips_direct`: register with direct list,
  lookup returns same list, old client without direct still works.
- `server::direct_list_is_capped`: 20 entries in, max 8 stored, empties dropped.
- `net::sort_candidates_host_first`: already exists, extend with relay-last case.
- `net::auto_prefers_direct_loopback`: bind a loopback listener, register its addr
  as direct, assert `dial_first` hits it without touching relay.
- Full gates: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`.

## Phase B sketch (next, not started)

UDP hole punching for QUIC:
- Both sides open UDP to rendezvous, server records observed `ip:port` per id.
- Server swaps observed addrs (with consent: only to the paired peer id).
- Both sides send simultaneous UDP probes to each other for 5 s while relay
  socket stays warm. First QUIC handshake to complete wins, loser closes.
- Needs two real networks to prove. Loopback cannot prove NAT behavior.
- Files: `net/src/punch.rs`, server `exchange` op, app `--direct-first` flag.

## Phase C sketch (later)

- UPnP/NAT-PMP/PCP port map attempt for 21120 before punch. One small dep, helps
  home routers only. Corporate and CGNAT still relay.
- STUN-lite: reuse rendezvous observed addr, no separate STUN server.
- Metrics: direct hit rate, punch success rate, relay fallback rate in audit log.

## Rollout

1. Land this doc + server direct addrs + net dial_first + app auto fallback.
2. Two-machine run: LAN direct, Tailscale direct, WAN relay fallback. Record in BENCH.md.
3. Then design Phase B behind a flag, never changing Phase A fallback.

## Files touched (Phase A budget, max 10 per commit)

- `docs/NAT_TRAVERSAL.md` (this file, new)
- `crates/tethercraft-server/src/lib.rs` (register/lookup direct)
- `crates/tethercraft-net/src/session.rs` (fetch + dial_first + auto_connect)
- `crates/tethercraft-app/src/main.rs` (live_session auto, route verb)
- `docs/TOOLS.md`, `docs/ARCHITECTURE.md`, `docs/FEATURES.md` (rows only)
- New `HANDOVER_*.md` at root on completion

Security invariants that never change:
- Pinned key enforced before PAKE on both paths.
- E2E enabled before SessionStart on both paths.
- Host permission check per message, audit log per session.
- Relay operator sees metadata only, never plaintext.
