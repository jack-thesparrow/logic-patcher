# Changelog

All notable changes to logic-patcher are recorded here. Dates follow the
release tag dates.

## 2.0.1 - 2026-12-11

### Added

- Manual Windows build workflow (`.github/workflows/windows-build.yml`):
  dispatch it from the Actions tab to download smoke-testable `.exe`
  artifacts before tagging a release.
- `docs/ARCHITECTURE.md`: format specification, modified UTF-8 math,
  pipeline design, and safety invariants. The previous LaTeX
  documentation was removed.

### Removed

- Retired the Python implementation (`logic_patcher/` and its test
  suite), archived at the `python-final` git tag. The differential-test
  harness crate and its scheduled workflow were removed with it; the
  core crate's golden integration tests remain the regression net.

### Fixed

- Windows GUI binary now embeds the application icon (Explorer,
  taskbar, and Alt-Tab show it instead of the default placeholder).
- Hamburger button icon is drawn as three bars instead of the U+2630
  glyph, which rendered as a placeholder box on Windows.

- GUI identity fields now scroll horizontally to follow the cursor.
- Log lines containing emoji wrap at word boundaries instead of
  clipping; color emoji now render in path rows and the status line.
- Log rendering cap adapts to window height (500 minimum) with a
  "showing last N of M lines" indicator.

## 2.0.0 - 2026-12-10

The Rust rewrite. The Python implementation was retained at this point
as a reference and differential-test oracle; it has since been retired
(see Unreleased).

### Core library (`logic-patcher-core`)

- New `app` layer (`run_patch`, `run_extract`, `inspect`, `verify`) over
  the existing format/pipeline modules, shared by the CLI and GUI.
- Explicit re-exports at the crate root; every public item documented.
- MUTF-8 codec, anchor scanning, and TC_STRING patching carried over
  byte-for-byte, with the astral-plane (surrogate pair) encoding handled
  explicitly.

### CLI (`logic-patcher`)

- Subcommands: `extract`, `inspect`, `verify`, `generate` (shell
  completions and man page).
- `--json` machine-readable output, `--color`, `--dry-run`,
  `--in-place` with backups, `--preserve-structure`, parallel workers.
- Exit codes: 0 success, 1 operational error, 2 usage error.

### GUI (`logic-patcher-gui`)

- New GPUI-based desktop app: patch, inspect/verify, and extract tabs;
  drag-and-drop; system light/dark themes with selectable accent themes.
- Full keyboard editing in the identity fields (selection, word
  navigation, clipboard, grapheme-correct cursor movement) and color
  emoji rendering.
- Morphing transitions for menus, dropdowns, and tab switches; draggable
  log scrollbar; custom titlebar with restore-aware window controls.
- Update checks against GitHub releases.

### Build and release

- Workspace MSRV declared (Rust 1.95) and enforced in CI.
- Static musl CLI and `.deb` packaging on Linux; portable `.exe` on
  Windows.
