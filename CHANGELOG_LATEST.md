# TetherCraft v0.17.0

A window and agent release. No wire change since 0.16.1: a 0.17.0 controller and a 0.16.1 host
work together, and the other way round. Coming from 0.16.0, update both ends (see 0.16.1).

## Agents: standard MCP

- **`tethercraft-mcp` now speaks standard MCP**, so Claude Desktop, Cursor, opencode and any
  other MCP client can launch it and use it. Up to 0.16.1 it answered `initialize` with
  "unknown method" and no MCP client could connect.
- All 30 tools describe their arguments and say whether they only read, or change something on
  the remote PC.
- The safety rules are unchanged. A tool that touches the remote PC still needs
  `confirm: true`; without it the agent gets a readable refusal and nothing reaches the host.
  Every call is audited, and the host still checks its own permissions.
- Scripts written for the old line format keep working.
- Claude Desktop, in `claude_desktop_config.json` (put your user name in place of `you`):

  ```json
  { "mcpServers": { "tethercraft": {
    "command": "C:\\Users\\you\\AppData\\Local\\Programs\\TetherCraft\\tethercraft-mcp.exe" } } }
  ```

## Window

- **Dashboard**: peers, open sessions, watched apps, tailnet PCs answering, and whether this PC
  may host, all true with no session open.
- **Logs**: the audit lines as a page, with local times, a filter, Copy and Save to file.
- **Tools**: every command-line verb and every MCP tool with its help line, read from the
  program itself. All 37 verbs now have help text, also in `tethercraft --help`.
- **Help Center**: one resizable window with Get Started, Usage, Tips, Pitfalls & Safety,
  Planned Extensions, Other Crafts, the bundled skill and the project docs, as readable pages.
  The Help menu follows the fleet standard; the Command Palette and Keyboard Shortcuts can be
  filtered.
- **View > Skin**: switch skins in one click. Status colours now come from the skin; on
  Daylight Booth the old fixed yellow and green were nearly invisible. Every skin is tested
  for contrast.
- The chat dock starts closed and opens when the host writes.

## Fixed

- Dragging the window very narrow could stop a debug build ("Negative width makes no sense")
  and drew the Board columns wrongly in release builds. The Board and Files now keep a minimum
  width. A test opens every page and Help dialog at nine window sizes, from 40x40 up.

## Not in this release

- Binaries are still not code-signed. Check `SHA256SUMS.txt`.
- Windows only, as before.
