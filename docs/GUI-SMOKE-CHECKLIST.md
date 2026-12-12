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
