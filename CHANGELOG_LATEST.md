# TetherCraft v0.16.1

A security fix release. Update both ends: the chat change adds a message kind that a 0.16.0
controller does not know.

## Security

- **The `host` command now asks the safety question too.** Up to 0.16.0 only the window asked
  "did someone tell you to install this?". `tethercraft host ...` typed or pasted into a terminal
  started hosting without the warning, the siren or the wait. Now a PC that never answered does
  not host from the window, the command line or the service, and a PC inside its 24 hour
  outgoing-only window does not host either. The question can only be answered in the window.
- Tests that start the real program on an empty profile guard this.
- `SECURITY.md` added; private vulnerability reporting is enabled on GitHub
  (Security > Report a vulnerability).
- `LICENSE-APACHE` added (the project was already declared `MIT OR Apache-2.0`).
- The threat model no longer claims fuzzing in CI. There is none yet.

Known limit: the answer is a plain file in the user's profile. This stops a caller who dictates a
command line; it does not stop software already running as that user.

## Chat

- Each chat line is confirmed by the host and marked `[delivered]`.
- When the host runs without its panel (service, `--no-ui`), the chat dock says once that nobody
  there can read or answer.
- The dock no longer says replies are not streamed back. They are, from the host panel.
- A command sent right after a chat line (CLI, MCP) no longer fails.

## View

- One sidebar toggle with one label, "Peers sidebar (Ctrl+B)". Menus close after the click.
  Ctrl+B is left alone while you type in a text field.

## Also in this release

- On-screen keyboard: long-press accents and session-local word completion.
- README, competitive analysis and Help: a checked comparison with RustDesk.

## Not in this release

- No new screenshots: the window changed only in the chat dock text and the menu label.
- Binaries are still not code-signed. Check `SHA256SUMS.txt`.
