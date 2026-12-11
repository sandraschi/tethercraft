# Dashboard and tailnet plan (six live remotes with agents)

Goal: one window showing six or more remote PCs at once, each tile live,
showing whether that PC is currently running an agent (agy, opencode) and
letting you connect with one click. Plus a tailnet page that lists every
machine in your Tailscale network, whether TetherCraft is installed and
listening, and a Connect button per row.

No new trust model: every tile is a normal E2E session, the host still
applies R1-R7, still asks its local user on first contact, and still audits.
Nothing here connects without an explicit click.

## 1. Where the pieces already exist

- Multi-Session Tabs (`ControllerUi::parked_sessions`) already keeps several
  sessions alive and drains their frames in the background.
- `QualitySet` already changes a live session's fps and quality.
- Health probe: `tethercraft health [peer] --watch opencode,antigravity,...`
  already runs locally or over an E2E session and reports watched processes.
- LAN discovery exists but is UDP subnet broadcast, so it does not cross a
  tailnet.
- Tailnet addresses already work as plain addresses: `host:21120` over the
  100.x.y.z range. There is no enumeration and no install check.

## 2. Six-tile dashboard

### Layout
- Grid of tiles, 2x3 for six, NxM beyond that. Each tile has a header with
  alias, path (direct/relay), RTT, agent badges, and a status dot.
- Tile sizes adapt: focused tile renders at full frame rate and native
  resolution; the other tiles render at reduced quality.

### Quality budget (the part that makes six possible)
Six concurrent 1080p H.264 decodes on the controller is the real limit.
Therefore:
- Focused tile: host fps as configured (10-30), full resolution.
- Unfocused tiles: send `QualitySet` with low fps (2-5) and let the host
  downscale capture; existing message, no protocol change.
- Frames only for visible tiles; hidden tabs stop requesting and the host
  drops to keyframe-only or paused.
- Decode on demand: a tile that has not received a frame for N seconds
  shows "paused" rather than a frozen stale image.

### Agent presence
- Reuse `HealthReq`/`HealthResp` with the existing `--watch` names
  (`opencode`, `antigravity`, `cursor`, `ollama`, `docker`, plus `agy`
  once the process name is confirmed).
- Poll every 15-30 s across all connected tiles, staggered to avoid a burst.
- Badge per tile: `agy: running`, `opencode: running`, `none`.
- A tile whose agent is running gets a distinct border so six machines read
  at a glance.
- Stretch: if the agent writes a status file or exposes a local port, show
  busy/idle instead of just running. Needs a decision; not v1.

### Session lifetime
- Dashboard reconnect policy: if a session ends, the tile keeps the peer
  card and shows "disconnected, reconnect" rather than vanishing.
- No auto-reconnect without a click by default; an explicit checkbox per
  tile ("keep trying") is allowed because it is still the local user's
  choice and the host still gates each new session.

## 3. Tailnet page

### Enumerate
- Read `tailscale status --json` via the installed CLI
  (`C:\Program Files\Tailscale\tailscale.exe` on Windows). Parse `Peers`:
  `HostName`, `DNSName`, `TailscaleIPs[0]`, `Online`, `OS`, `Tags`.
- No API token, no cloud call: the CLI already has the local state.
- If the CLI is missing or logged out, show the exact command to fix it
  instead of an empty list.

### Probe install status
- For each online peer, TCP connect to `ip:21120` with a 300-400 ms timeout,
  concurrently, capped in flight.
- Result meanings, stated honestly in the UI:
  - `open`: something listens on the TetherCraft port
  - `closed`: no listener (not installed, not running, or firewalled)
  - `timeout`: likely firewall or offline
- The probe does not handshake, so it creates no session and no audit noise,
  and leaks nothing beyond "a port answered".

### Connect
- Known peer (id present in the address book): direct dial, normal handshake,
  pinned key enforced.
- Unknown peer: open the Connect modal prefilled with the tailnet address;
  first contact is TOFU with the 8 words and the host still has to accept.
- The row keeps the explicit click requirement; no auto-connect from the list.

### Keep it honest
- A port that answers is not proof of TetherCraft. The UI says "port open",
  not "TetherCraft verified", until a real handshake happens.
- Peers that are `Online: false` in Tailscale are shown greyed, not probed.

## 4. Implementation slices

A1. `tethercraft tailnet [--port 21120] [--json]` - DONE (2026-12-11)
- `src/tailnet.rs`: run `tailscale status --json`, parse peers (`Peer` and
  `Peers` shapes), skip funnel ingress nodes, probe the port, print table or
  JSON. Unit tests use fixtures and a loopback listener.

A2. GUI tailnet page - DONE (2026-12-11)
- New `Tailnet` section: Rescan (background thread, no UI stall), filter,
  honest status column, Connect per row. Connect adds the machine as a
  stranger (no key) and opens the normal dial prompt; host still decides.
  Peer ids come from `sanitize_peer_id` (hostname lowercased, IP fallback).

A3. Dashboard grid - DONE (2026-12-11)
- New `Dashboard` section: foreground session plus parked tabs as tiles,
  thumbnails refreshed at most every 250 ms, one click focuses a tile,
  "Throttle background to Low" sends `QualitySet` 15 fps / 1500 kbps to every
  session. Six tiles fit at 2-3 columns depending on width.

A4. Agent presence polish
- Confirm the `agy` process name, add badges, optional status file.

A5. Bench
- Six tiles on Goliath, record CPU/GPU and controller decode cost in
  `BENCH.md`; if six is too heavy at 1080p, document the per-tile cap that
  makes it work.

## 5. Risks

- Six decoders is the honest limit; the quality budget is not optional.
- Tailscale CLI JSON is not a stable contract; parse tolerantly and keep the
  fields we need optional.
- A dashboard of always-on sessions tempts auto-reconnect; keep the click
  requirement so a stolen laptop cannot silently watch six machines.
- Do not probe aggressively on large tailnets (cap concurrency, cache
  results for ~60 s).
