# `tethercraft-mcp` (L2 MCP Server)

Standard Model Context Protocol server for **TetherCraft** built on
`craft-biz::mcp` and `craft-mcp-connect` (JSON-RPC 2.0, protocol `2026-07-28`;
`2025-06-18`, `2025-03-26`, and `2024-11-05` also accepted). Bare invocation
runs stdio MCP, so any MCP client can launch it with zero arguments, for
example Claude Desktop:

```json
{ "mcpServers": { "tethercraft": {
  "command": "C:\\Users\\you\\AppData\\Local\\Programs\\TetherCraft\\tethercraft-mcp.exe" } } }
```

Or auto-register across all 11 supported AI clients (Antigravity, Claude
Desktop, Claude Code, Cursor, OpenCode, Codex, Gemini CLI, Windsurf, VS Code,
Copilot, Zed):

```powershell
tethercraft-mcp setup --dry-run
tethercraft-mcp setup
tethercraft-mcp setup --require-allow-path --allow-path D:\Remote
```

`setup` hands the options below (all but the `--http` ones) on to the client, the folder lock
included. A client that is already registered with other options is left as it is, and `setup`
says so and fails; so is a config file with comments. `--force` replaces or removes the entry,
but it also drops the comments in that file and your own additions to the entry (`env`, `cwd`),
so limit it with `--client NAME`; a backup is kept. To remove an entry without `--force`, give the
same options again with `--remove` while the folder still exists.

It offers 30 annotated tools (or 12 tools under `--compact`: 8 core tools plus
`find_commands`, `describe_command`, `call_command`, and `batch`), MCP
resources (`tethercraft://status`, `tethercraft://peers`, `tethercraft://audit`,
`tethercraft://peer/{id}`) with `resources/subscribe`, workflow `prompts`, and
`completion/complete`. Optional flags:

- `--compact` / `--all-tools` (or `TETHERCRAFT_MCP_COMPACT=1`)
- `--param-check off|warn|strict`
- `--allow-path DIR` / `--require-allow-path` (Windows lexical path confinement on local file paths)
- `--http 127.0.0.1:PORT` with mandatory Bearer auth (`--http-token-file`, `TETHERCRAFT_MCP_TOKEN`, or generated token to `--http-info-file`) and `Origin`/`Host` 403 checks

Safety rules the server keeps:

- Every tool that touches a remote PC needs `confirm: true`; without it the
  call returns an `isError` result and nothing reaches the host.
- The host still checks its own permissions per message, and the person at
  the host sees the session.
- Every call is written to the audit log, refused or not.
- Passwords come from a file (`password_file`), never from the call.
- A first connect records the host key and returns four words to read to the
  person at the host.

Full tool table: [docs/TOOLS.md](../../docs/TOOLS.md). Tests:
`cargo test -p tethercraft-mcp` (protocol unit tests plus a stdio test that
runs the real binary).
