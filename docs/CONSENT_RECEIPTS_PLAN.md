# Consent grants and session receipts (design)

Two differentiators that reuse code already on main: the per-message host
policy gate, the audit log, and the RPC layer. No new transport, no new crypto.

## 1. Consent grants

Today: the host accepts a session and applies a grant list for its whole
duration. Problem: "may look" and "may run this exe" are decided once.

### Model
A grant is a small signed object the host keeps in memory for one session:

```
Grant {
  caps: Vec<Cap>,          // View, Input, Clipboard, FileRead, FileWrite,
                            // Exec, Power, Tunnel, Terminal
  expires_at: SystemTime,
  one_shot: bool,          // consumed on first use
  label: String,           // shown to the host user, e.g. "fix printer"
}
```

- The session starts with the intersection of the host's policy and the
  controller's request (unchanged R2 defaults: stranger gets view only).
- A capability not in the grant is refused with `ConsentRequired` naming the
  exact capability, instead of a generic denial.
- The controller can ask to escalate (`ConsentRequest`) and the host user
  answers on their own screen. Approval appends a new grant, audited.
- `one_shot` grants are consumed by the first matching message; the next
  attempt asks again.
- Optional delegation: the approval prompt can be mirrored to a second device
  (phone) over the same E2E channel, so the person being helped is not the
  only approver. Out of v1, but the grant object already supports it.

### Wire changes (small, additive)
- `MessageKind::ConsentRequest` (controller -> host): caps, reason text.
- `MessageKind::ConsentReply` (host -> controller): granted caps, expiry,
  refusal reason.
- `MessageKind::ConsentRequired` (host -> controller): which cap was missing.
- Host policy check becomes: `policy(peer, session_grants, cap, now)`.

### Why it matters
It turns "the scammer had control for 40 minutes" into "files were never in
the grant, so no file op could even be attempted". And it is auditable per
capability, not per session.

## 2. Session receipts

### What
Every session emits a receipt the host signs with its Ed25519 key:

```
Receipt {
  version, host_id, controller_id, started_at, ended_at,
  transport: direct | relay(server),
  grants: Vec<Grant>,               // effective grants and when added
  actions: Vec<ActionRecord>,       // one per mutating verb
  frames_sent, bytes_sent, inputs_applied, denied,
  transcript_hash: hex,             // hash chain over actions
  sig: ed25519(host_key, above)
}
```

`ActionRecord` is what the host already logs: verb, path or target, result,
timestamp, and the grant that allowed it. The hash chain makes removal
detectable: each record includes the previous record's hash.

### Where it lives
- Host writes `receipts/<session-id>.json` next to recordings, and returns
  the signed receipt to the controller on `SessionEnd` (or on request).
- CLI: `tethercraft receipts ls|show|verify <file>`; verify checks signature
  against the host key and replays the chain.
- MCP: read-only tools `receipt_list`, `receipt_get`, `receipt_verify`.
  No mutating receipt tool: a receipt is evidence, not a control plane.

### Why it matters
It is the difference between "trust me, I only looked" and "here is a signed
list of exactly what happened, verifiable offline by anyone with the host's
public key". Pair it with the witness mode idea and you have a support
session that can survive a dispute.

## 3. Build order

1. Grant model in `tethercraft-core` (pure logic, tests first): caps,
   expiry, one-shot, policy intersection.
2. Host enforcement: pass grants into the message loop, replace the binary
   allow/deny with `ConsentRequired`.
3. CLI consent prompt (yes/no per cap) and `--grant` flags for scripted use.
4. Receipt builder in the host, hash chain, signing, `receipt verify`.
5. MCP read tools and GUI receipt viewer.
6. Docs: THREAT_MODEL item 4 gains per-capability consent; TOOLS gains the
   verbs; FEATURES rows move from Partial to Implemented with evidence.

## 4. Non-goals and cautions

- No "remember this decision forever" by default. Persistent grants are a
  separate, explicit feature with their own warning.
- No server-side receipt storage in v1: the server stays metadata-only. A
  receipt is host-signed and host-stored.
- Receipts must not contain screen content or clipboard payloads, only
  references and hashes, or they become a new data-leak surface.
- The hash chain is tamper-evident, not tamper-proof; the host owns its own
  files. Say that plainly in the docs.
