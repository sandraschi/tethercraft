# TetherCraft v0.12.1 - Mouse/Touch/Trackpad modes & On-Screen Keyboard

Patch release on top of `v0.12.0` adding tablet and touchscreen ergonomics for
keyboardless Windows tablets / Surface devices and future iPad controllers.

## What's new in v0.12.1

- **Switchable Pointer Mode (`Input: Mouse | Touch | Trackpad`)** in the
  Session toolbar:
  - **Mouse**: direct absolute desktop cursor.
  - **Touch**: tap = `TouchTap`, 450 ms hold = `TouchHold` (right-click),
    drag = `TouchSwipe`.
  - **Trackpad**: relative finger drag moves a visible virtual cursor overlay
    without your finger covering the target; tap = left-click, hold = right-click.
- **Touch-friendly On-Screen Keyboard (`Keyboard` button)**:
  - Full QWERTY + number/symbol rows with live shifted labels, `Bksp`, `Enter`,
    `Space`, and arrow keys.
  - Sticky `Shift`, `Ctrl`, `Alt`, and `Win` modifiers (latch visually and
    auto-release after the next key press).
  - `Esc`, `Tab`, toggleable `Fn` (`F1`-`F12`) row, `Home`/`End`/`PgUp`/`PgDn`/`Del`,
    one-tap shortcuts (`Ctrl+C`, `Ctrl+V`, `Ctrl+Z`, `Alt+Tab`, `Win+D`), and
    dedicated Trackpad `L-Click`, `R-Click`, `Scr Up`, `Scr Dn` buttons.

## Install (any Windows PC, no checkout, no toolchain)

```powershell
$script = "$env:TEMP\tethercraft-install.ps1"
Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/sandraschi/tethercraft/main/scripts/install-from-release.ps1 -OutFile $script
powershell -NoProfile -ExecutionPolicy Bypass -File $script
```

SHA256-verified, per-user (PATH + Start Menu). Or download `tethercraft.exe` /
`tethercraft-0.12.1-setup.exe` directly from the assets below.
