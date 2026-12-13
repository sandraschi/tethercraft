# `tethercraft-mcp` (L2 MCP Stdio Server)

Standard Model Context Protocol server for **TetherCraft** over standard input
and output (JSON-RPC 2.0, protocol 2025-06-18; 2025-03-26 and 2024-11-05 also
accepted). Any MCP client can launch it, for example Claude Desktop:

```json
{ "mcpServers": { "tethercraft": {
  "command": "C:\\Users\\you\\AppData\\Local\\Programs\\TetherCraft\\tethercraft-mcp.exe" } } }
```

It offers 30 tools, each with an input schema: read-only tools for status,
peers, health, sessions, audit and monitors, and session tools to connect to a
peer and then move files, run commands, chat, take screenshots, open tunnels
and restart, shut down or lock the host.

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
