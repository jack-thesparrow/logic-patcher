# Changelog

All notable changes to logic-patcher are recorded here. Dates follow the
release tag dates.

## Unreleased

### Fixed

- Pirate Mode's chiptune was silent on Linux stacks where the ALSA
  plugin rejects hand-driven playback (PipeWire: `snd_pcm_writei` fails
  with EINVAL and a manual `snd_pcm_mmap_begin` reports zero available
  frames forever). Playback now goes through `snd_pcm_mmap_writei` —
  the same helper `aplay --mmap` uses — falling back to
  `snd_pcm_writei` on devices without mmap.
- Closing the main patcher window now closes the whole app with it:
  About and Pirate windows no longer stay open (with the music playing)
  after the main window is closed.
- The hidden Pirate shortcut (Ctrl+Shift+P) now opens the Pirate
  window directly as a standalone window, skipping the About window
  entirely; its EXIT button closes the window instead of returning to
  an About page. Pressing the shortcut inside About likewise goes
  straight to the standalone Pirate window.

## 2.0.2 - 2026-12-11

### Removed

- macOS support: dropped from CI, release targets, and the GUI updater.
  Supported platforms are now Linux and Windows.

### Changed

- `extract` no longer deletes a non-empty output directory. It fails with a
  clear error unless `--force` is passed (the CLI flag was previously ignored).
- The GUI Extract tab patches only into a fresh or empty folder, so it no
  longer rewrites existing `.logic` files that happen to be nearby.
- `inspect` and `verify` in the core library return data and no longer print.
- In-place backups get unique names, so same-named files in different
  folders, or runs within the same second, no longer overwrite each other.
- Pirate Mode's chiptune (GUI only) no longer spawns PATH-resolved player
  binaries as a fallback; audio plays only through the native ALSA/WinMM
  APIs loaded at runtime. All audio FFI now sits behind the default-on
  `pirate-audio` Cargo feature — build the GUI with `--no-default-features`
  for a binary with no unsafe audio code and no `libloading` dependency
  (the pixel art and pirate status text still ship).

### Fixed

- The strict anchor scanner checks that the tag byte is `TC_STRING`.
- Writing to the input path without `--in-place` is refused instead of
  overwriting the original without a backup.
- Identity validation also runs on the background job APIs.
- The update check has a 10-second timeout.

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
