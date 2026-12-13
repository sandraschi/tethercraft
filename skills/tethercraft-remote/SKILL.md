---
name: tethercraft-remote
description: Drive TetherCraft remote-desktop sessions over MCP (connect, files, exec, tunnel, chat, screenshots) or the JSON CLI with confirm gates and audit.
---

# TetherCraft Remote-Control Skill

Use this skill when driving TetherCraft via MCP (`tethercraft-mcp` stdio server) or CLI (`tethercraft <cmd> --json`) to connect to a host and run file transfer, exec, tunnels, chat, screenshots, or folder sync. Every mutating call needs `confirm=true` and lands in the host audit log; passwords come from a file, never inline.

## 1. Connect (MCP sessions are one per peer)

- `connect` with `peer`, `password_file`, optional `via` relay, `confirm=true`. First contact records the host key and returns the fingerprint words: report them to the human for out-of-band verification before trusting.
- `sessions` lists open sessions; `disconnect` closes one (send `SessionEnd` first via the tool).
- CLI equivalent: `tethercraft connect <peer> --password-file pw.txt [--headless out.ppm]` or `tethercraft serve <peer> --password-file pw.txt --frames 10 --out frame.ppm`.

## 2. Files, sync, and exec

- `file_list`, `file_get` (saves to a local path), `file_put` (reads a local path), `file_rename`, `file_rm`, `file_mkdir`, `file_hash` (diff without downloading). Remote paths are share-root-relative.
- `exec` runs one command with a 30 s kill and 64 KiB output cap; `restart`, `shutdown`, `lock` take an optional `delay_secs`.
- CLI batch over many peers: `broadcast-file`, `collect-files`, `batch` with a JSON manifest (`ops: exec|put|get|chat`).

## 3. Tunnels, chat, screenshots, input

- `tunnel_open {channel, target}`, `tunnel_send {channel, data_hex}`, `tunnel_close {channel}` for one TCP forward each (port-forward style, host sees `host:port`).
- `chat_send {text}` (1..4096 chars) lands in the host session log; there is no host-to-controller chat stream.
- `screenshot {out}` saves one frame server-side; `input {event}` injects a validated input event (needs the matching host grant).
- CLI mirror: `tethercraft tunnel <peer> <local:target>`, `tethercraft chat`, `tethercraft screenshot`, `tethercraft sync --dry-run` for plans.

## 4. Relay (NAT) and service hosts

- Direct LAN or Tailscale by default. For NAT: host with `tethercraft host --via SERVER`, controller tools with `via: SERVER`, after one direct connect pins the key. The relay only pipes ChaCha20-Poly1305 ciphertext (E2E).
- A Windows host service reads `%PROGRAMDATA%\TetherCraft\host.json` (`service install|start|stop|uninstall`); the template grants nothing until edited.

## 5. Refusals you must surface, never work around

- A tool result with `isError` saying it "needs confirm=true" (legacy line format: `needs_confirm`): ask the human, then resend with `confirm=true`; never add it silently.
- `unknown peer`, `no live session`, `bad or expired token`: reconnect or re-bridge; do not invent addresses or keys.
- `stranger`-tier denials on files/terminal/tunnel/power: expected host policy, report it and stop - never coach around permission gates, the R1 onboarding question, or TOFU word checks.
