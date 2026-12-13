# Development

Pure-Rust ArtCraft workspace. Native protocol only, Windows-first; no
webapp, no ports to claim (session ports are runtime flags, see
CONFIGURATION.md). `cargo` must be on PATH (`%USERPROFILE%\.cargo\bin`;
install Rust from https://rustup.rs).

## Layout

`crates/tethercraft-{core,proto,net,capture,codec,input,host,server,store,mcp,app,probe}`.
L1 is core+store, L2 is the MCP server plus CLI verbs in `app`,
L3 is the egui controller window (`app/src/ui.rs`, peer board in
`board.rs`, operator guide in `help.rs`).

## Launcher

`.\start.ps1` (double-click `start.bat`) builds and runs the desktop app so
the window always runs current code. Flags: `-Release`, `-NoBuild`, `-New`,
`-Smoke`, `-Mcp` (stdio server), `-Cli <args>` (e.g. `-Cli status`).
Per-repo settings live in `scripts\craft.config.psd1`. Vendored scaffold
(`start.ps1`, `scripts\craft-*.ps1`, `xtask`, `installer`) comes from
`mcp-central-docs/templates/craft-app`; do not hand-edit the vendored
copies, change the template or the config instead.

## Gates (run all three before every commit)

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Denials are workspace-wide: `unwrap_used`, `expect_used`, `panic`, `todo`,
`unimplemented`. Unbuilt paths return `TetherError::NotImplemented`, never a
panic and never fake success. GUI code is covered through data-level tests
(board columns/filter/sort, help topics, section gating) plus golden
screenshots (`tests/snapshots/`, ignored in normal runs because they need a
GPU: `cargo test -p tethercraft-app -- --ignored goldens`, bless with
`UPDATE_SNAPSHOTS=1` after inspecting the `.new.png`).

## Commit discipline

Single trunk `main`, LF only, max 10 files per commit, ASCII only (no em
dash anywhere: code, docs, commits, chat). Never commit build output
(`target/`, `dist/`, `*.exe`, `*.zip`, `*.mcpb`, `*.pdb`, `*.bak`, `.env`).
Clean room holds: never open, search, or quote RustDesk sources; public
user docs are allowed. Scam resistance is mandatory: no silent-install,
hidden-tray, or screen-hiding options in consumer builds.

## Translations (decision record, 2026-12-13)

- Engine: `craft-i18n` from storytold/craft-libs, pinned at
  `249a41bd9306a1b34330ac94e596a1a8b881378a` (the fleet pin, CRAFT_SHARED_CRATES.md).
- Key model: English text as the key (StudioCraft model; CRAFT_I18N_STANDARD section 4
  approved hybrid, `key_model = "english"` in `craft-gates.toml`). Chosen by Sandra.
- Adding it needed `cargo update -p icu_normalizer@2.4.0 --precise 2.3.0` (the ICU conflict
  the standard describes).
- Fonts: a small CJK fallback in `src/i18n.rs` instead of `craft-fonts`, because craft-fonts
  needs egui 0.37 and TetherCraft is on 0.32. Replace it after the egui upgrade.
- New UI text goes through `tl!`/`tlf!`/`tln!` with a row in `crates/tethercraft-app/i18n/master.txt`;
  regenerate with `python scripts/gen_i18n_catalogs.py`. The gate:
  `python <mcp-central-docs>/scripts/craft-gates.py i18n --app-root .`
  plus `cargo test -p tethercraft-app --bin tethercraft i18n::`. Status: [i18n.md](i18n.md).
