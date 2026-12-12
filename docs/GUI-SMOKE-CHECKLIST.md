# Manual GUI smoke checklist

Run by hand on a desktop with a display and (for the pirate items) an
audio device. No automated test may require a display, audio device, or
network, so these behaviours are verified manually after GUI-affecting
changes. Baseline recorded before the BurntSushi-style refactor; re-run
after Phase 4 (GUI view decomposition) and at final sign-off.

## Patch flow on a fixture

- [ ] Launch `logic-patcher-gui`; main window opens titled "Logic Patcher".
- [ ] Type a name/roll, add `crates/logic-patcher-core/tests/fixtures/`
      (Folders mode) or a single fixture file (Files mode); run Patch.
- [ ] Log shows per-file `[OK] ... -> Name Roll`, progress completes,
      status reads "Done — N file(s) patched · Output: ...", and the
      output folder contains the patched copy; input is untouched.
- [ ] Switch between Patch / Inspect & Verify / Extract tabs: no layout
      jump in the log area; Inspect on a fixture logs identity + offsets;
      Verify matches/mismatches as expected.

## Pirate via logo clicks (About)

- [ ] Open About (hamburger menu → About); click the ⚓ logo 5 times
      quickly: unlock celebration plays (coins, "ARRR! A SECRET HAS
      BEEN DISCOVERED!"), window grows to 560×420, chiptune starts.
- [ ] Main window status line switches to pirate wording while active.
- [ ] Chest/parrot/captain's-log/forbidden button/version treasure all
      respond; volume slider + SOUND toggle affect playback.
- [ ] EXIT PIRATE MODE returns the same window to the About page at
      400×225, music stops, main-window status wording reverts.

## Pirate via Ctrl+Shift+P (standalone)

- [ ] From the main window, Ctrl+Shift+P opens the standalone Pirate
      window ("Captain's Patcher") directly — no About page.
- [ ] Pressing Ctrl+Shift+P again raises the existing window instead of
      opening a duplicate.
- [ ] EXIT PIRATE MODE (and Esc) closes the standalone window and stops
      the music; closing plain About never stops a Pirate window still
      open.

## Close-main-closes-all

- [ ] With About and/or Pirate windows open, closing the main window
      quits the app: secondary windows close, chiptune stops, no
      orphaned process remains.

## Windows pre-release check (CI-built artifact)

Built by the manual *Windows build* workflow on `windows-latest`
(commit `457aa58`, branch `decompile_sim`):
https://github.com/jack-thesparrow/logic-patcher/actions/runs/49002020398
— release build, **workspace tests on Windows**, and CLI smoke
(`--version`/`--help`/`inspect`) all passed; this also compile-checks
the WinMM pirate-audio FFI and the `MoveFileExW` atomic-write path,
which cannot be built in the Linux dev environment.

Artifact `logic-patcher-windows` (download from the run page;
SmartScreen may warn — binaries are unsigned):

- `logic-patcher.exe` — sha256 `4ab72745176cd5f034a719a94dd8585c19732e9280cd014bd4e16cb5f21f2425`
- `logic-patcher-gui.exe` — sha256 `c3e083f30a0ed4a6970a807bbb1780b451248b2c1402d0ab80578351f2a2ffb8`

Manual test on a Windows machine before tagging a release:

- [ ] `logic-patcher.exe --help` / `--version`; `inspect` a real
      `.logic` file; patch a copy (check `replaced_output\`); verify.
- [ ] In-place patch (`--in-place --yes`): original replaced via the
      Windows atomic-move path, timestamped `.bak` kept alongside.
- [ ] `logic-patcher-gui.exe` launches (icon in taskbar/Alt-Tab);
      patch flow on a fixture completes; output dir correct.
- [ ] Pirate via 5 logo clicks in About: celebration, window grows,
      **chiptune audibly plays (WinMM path)**; volume/mute work;
      EXIT returns to About and stops the music.
- [ ] Pirate via Ctrl+Shift+P: standalone window, no duplicate on
      re-press; EXIT/Esc closes it and stops the music.
- [ ] Close the main window with About/Pirate open: app quits fully,
      no orphaned process in Task Manager.

## Baseline status (recorded 2026-12-12, pre-refactor)

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: all pass (core 79 unit + 14 integration +
  7 semantic + 2 doc; cli 7 unit + 6 binary; gui 18).
- `cargo test -p logic-patcher-gui --no-default-features`: 18 pass.
- `cargo deny check`: ok (duplicate-version warnings only, from gpui).
- Golden CLI outputs captured outside the repo (`/tmp/opencode/golden/`)
  for `--help`, `--version`, inspect/verify per fixture, dry-run patch,
  empty-name patch, and bad-subcommand.

## Post-refactor status (2026-12-12, after Phase 4)

- [x] **Launch smoke ( automated here )**: rebuilt `logic-patcher-gui`
      launched on `DISPLAY=:0`, stayed alive rendering for 4 s+ until
      killed by timeout — no startup panic in the restructured root
      view, windows module, or job wiring.
- [ ] Patch flow, pirate logo clicks, pirate Ctrl+Shift+P, and
      close-main-closes-all: **still require a human pass** — this
      environment has no screenshot/input automation (no xdotool;
      X root-window capture unavailable), and gpui's headless
      `TestApp` needs its `test-support` feature, which was
      deliberately not added to the lockfile. The About↔Pirate root
      swap uses `Window::defer` + `replace_root` (verified against
      gpui-ce 0.3 source in the cargo registry) and all pirate logic
      reachable headlessly (engage registry, status mapping, pixel
      maps, audio lifecycle) is unit-tested.
