# Security

TetherCraft lets one computer see and control another. A flaw here can hand a stranger someone's
screen, keyboard or files, so reports are taken seriously and fixed before anything else.

## What to report

- Any way to host, or to be admitted to a host, around the safety rules in
  [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md): the onboarding question (R1, R7), the stranger
  limits (R2), promotion (R3), the scam shield (R4).
- Any way for a controller to get a permission the host did not grant, or to keep a session past
  its cap.
- Anything that lets a peer, a relay, a file transfer, a clipboard item or a crafted packet run
  code, read or write outside the shared folder, or crash the host on purpose.
- Passwords, identity keys or TOTP secrets leaking into logs, command lines, recordings or the
  relay.
- A relay or rendezvous server being able to read or change session content.
- A way to install or start hosting without the person at the keyboard seeing it.

## How to report

Do not open a public issue with the details. Use GitHub's private vulnerability reporting for this
repository (Security > Report a vulnerability) when it is available, or open an issue that only
asks the maintainer for a private contact, without details.

Please include the TetherCraft version (`tethercraft --version`), the Windows version, whether the
window, the `host` verb or the service was used, and the steps to reproduce. There is one
maintainer and no bounty; you will get an answer, and credit in the changelog if you want it.

## Supported versions

Only the latest release and `main` receive fixes.

## Known limits

- The onboarding answer is stored in a plain file in the user's profile. A program already running
  as that user can write it. The gate puts a clear question and a 20-second wait in the way of a caller; it cannot stop a
  caller who talks somebody through writing that file, or malware that is already on the PC.
- Up to and including 0.19.0 a visitor's identity was not proven and wrong passwords were not limited across
  connections. Both are fixed in 0.20.0, which refuses older versions. Update every PC, and look through the
  address book for trusted helpers you did not mean to trust.
- Login attempts are limited per address (5 in 10 minutes) and for the whole host (30 in 10 minutes). Somebody who
  can reach the port can use up the second limit and keep others out for that time. All visitors over a relay
  count as one address. Use a long password and do not open the port to the internet.
- A PC's identity is a plain key file in the user's profile (`host_identity.key`). A program already running as
  that user can copy it and pose as that PC.
- The browser client and the iOS library make a new identity for every connection, so they always stay strangers.
- The two-factor code cannot be entered in any TetherCraft client yet; a host that asks for it admits nobody.
- There has been no outside security review.
- Release binaries are not code-signed yet.
- There is no fuzzing in CI yet; the parsers have unit tests for malformed input only.
