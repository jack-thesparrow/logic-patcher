# logic-patcher architecture

This document describes what the code does and why it is safe to run on
untrusted `.logic` files: the on-disk format, the encoding math, the
patch pipeline, and the invariants every layer maintains. It was
rewritten to match the post-refactor tree (library-first split: core
library, thin CLI binary, GPUI binary with extracted pure logic).

## Workspace layout and module map

Dependency direction is strictly one-way: frontends depend on core,
core depends on nothing internal. The library does no printing, no arg
parsing, and no stdin prompting.

| Crate | Role |
|---|---|
| `logic-patcher-core` | Library. Format parsing, MUTF-8 codec, processing pipeline, and the `app` layer both frontends call. Typed errors, no `anyhow`/`thiserror`. |
| `logic-patcher-cli` | The `logic-patcher` binary: parse args → call core → render → exit. All exit-code mapping lives in `main.rs`. No `anyhow`. |
| `logic-patcher-gui` | The `logic-patcher-gui` binary (GPUI). Presentation only; all patching goes through the core `app` layer on worker threads. No `anyhow`. |

### `logic-patcher-core`

| Module | Responsibility |
|---|---|
| `format/anchor.rs` | Strict 20-byte anchor scan (memchr when enabled, std window search otherwise) + TC_STRING validation helpers. |
| `format/parse.rs` | Anchor-path identity read (`read_student_identity`, `ParseError`). |
| `format/patch.rs` | Anchor-path splice (`patch`, `PatchError`). |
| `format/semantic.rs` | Semantic stream parser + semantic splice (`find_identity_labels`, `patch_semantic`, `SemanticError`). See size note below. |
| `format/tags.rs` | Java serialization `TC_*` constants. |
| `mutf8.rs` | Java modified UTF-8 codec (`encode`/`decode`/`byte_len`, `DecodeError`). |
| `identity.rs` | `StudentIdentity` validation, `extract_identity`, `IdentityError`. |
| `source.rs` | Folder scan / explicit file list (`Source`, `FolderConfig`, `is_logic_file`). |
| `naming.rs` | Collision-free destination mapping (`unique_destinations`). |
| `fsio.rs` | Atomic writes + bounded reads. The crate's only `unsafe` (Windows `MoveFileExW`). |
| `pipeline/mod.rs` | `Pipeline` orchestration: collect → confirm → map destinations → run (sequential or rayon) → events. `CancelToken`, `Summary`, `default_workers`. |
| `pipeline/process.rs` | Per-file work: semantic-first attempt, copy-unchanged mirroring, writes, in-place backups. |
| `pipeline/error.rs` | `PipelineError` (thread-pool build is `cfg(feature = "rayon")`). |
| `outcome.rs` | `FileOutcome`/`SkipReason`/`OutcomeSummary` — the per-file report model. |
| `event.rs` | Pipeline progress events (`Event::as_log_line`). |
| `app/mod.rs` | Facade + shared typed error `AppError`. |
| `app/patch.rs` | `run_patch` / `spawn_patch_job` (+ `PatchConfig`, incl. the caller-supplied `confirm_in_place` handler). |
| `app/extract.rs` | `run_extract` / `spawn_extract_job`, bundled-asset writing. |
| `app/inspect.rs` | `inspect` / `verify` for one file. |
| `error.rs` | Unified crate `Error` enum. |

### `logic-patcher-cli`

| Module | Responsibility |
|---|---|
| `main.rs` | Bootstrap + **all** exit-code mapping (`ExitCode`, usage=2/error=1/no-files=3) + final printing. |
| `args.rs` | Clap definitions only; pure `Args::validate() -> Result<(), UsageError>` (no printing). |
| `patch.rs` | Patch orchestration: build core config, Ctrl-C wiring, in-place prompt handler, `--post-hook`. Returns `PatchOutcome`. |
| `render.rs` | Pure formatting: `format_event`, `event_to_json`, `format_final_summary`, `format_json_summary`. |
| `extract.rs` / `inspect.rs` | Subcommand adapters returning rendered text/results. |
| `config.rs` | `logic-patcher.toml` loading with typed `ConfigError`. |
| `error.rs` | Typed CLI-edge errors (`CliError`, `PromptError`) — manual `Display` reproducing the historic anyhow-chain wording byte-for-byte. |

### `logic-patcher-gui`

| Module | Responsibility |
|---|---|
| `main.rs` | Bootstrap only: open main window, install the main-close observer (delegated to `ui::windows`). |
| `state.rs` | Headless `PatcherState` (already GPUI-free; no `gpui` imports). All transitions unit-tested without a window. |
| `jobs.rs` | Job lifecycle: `JobHandle` owns spawn (patch/extract), the shared `CancelToken`, and pure channel polling (`PollStep`). |
| `theme.rs` | Palettes (`ThemeColors`, `AccentTheme`) + font helpers (`mono_font`, `text_input_font`, `emoji_font`). |
| `updater.rs` | Check-only GitHub Releases updater; typed `FetchError`. |
| `ui/mod.rs` | Root composition only: `PatcherView` struct, keyboard handling, animation stepping, `Render` assembly. See size note. |
| `ui/text_edit.rs` | `TextEditState` + pure cursor/selection/edit ops + grapheme/word/emoji helpers. |
| `ui/animation.rs` | Pure `approach`/easing math. |
| `ui/windows.rs` | Secondary windows: bounds, About/Pirate open/raise/dedupe, resize handles, main-close observer. |
| `ui/patch_tab.rs` | `PatchTabView` (options state) + patch handlers + mode-row/options rendering. |
| `ui/path_list.rs` | Path-list component + shared progress bar. |
| `ui/inspect_tab.rs` | `InspectTabView` (target file) + inspect/verify handlers + rendering. |
| `ui/extract_tab.rs` | `ExtractTabView` marker + extract start handler + rendering. |
| `ui/titlebar.rs`, `identity.rs`, `log.rs`, `footer.rs`, `tabs.rs` | Chrome rendering on the root view (titlebar/menu, identity fields, log view + scrollbar, footer, update banner/tab bar/tab-content dispatch). |
| `ui/about.rs` | About-only root view (logo-click counting → unlock). |
| `ui/pirate_view.rs` | Pirate root view: unlock celebration + pirate page. See size note. |
| `pirate/mod.rs` | Engage registry (refcounted), phrases, typed status mapping. |
| `pirate/art.rs` | Pixel palette, cell renderer, pixel maps. |
| `pirate/audio/mod.rs` | Singleton chiptune player, WAV streaming, volume. Owns the crate's `unsafe` allow. |
| `pirate/audio/alsa.rs` | ALSA via dlopen: `snd_pcm_mmap_writei` primary, `snd_pcm_writei` fallback. |
| `pirate/audio/winmm.rs` | WinMM waveOut via dlopen `winmm.dll`. |

Tabs are per-tab state structs (`PatchTabView`/`InspectTabView`/
`ExtractTabView`) held by the single root `PatcherView` entity, with
handlers/rendering as `PatcherView` extension methods in the tab files.
They are deliberately **not** separate GPUI entities: identity fields,
logs, footers, keyboard focus, and job polling are shared root state,
and entity-per-tab would require parent-pointer plumbing through every
listener for no behavioural gain. About/Pirate *are* separate root
views because they are separate windows/roots: the logo unlock swaps
the window root (`Window::defer` + `replace_root`, gpui-ce 0.3) in the
same window, and EXIT swaps back or closes — exactly the pre-split
morph/close semantics, with engagement ownership transferring to the
new root so `Drop` disengages exactly once.

### File-size justifications (over ~600 lines)

| File | Lines | Why it stays whole |
|---|---|---|
| `core/src/format/semantic.rs` | ~1110 | One grammar implementation (stream parser + scanner + splice + tests). Splitting parser from patcher would scatter shared handle/graph types for no functional gain; the parser is fuzz-covered as one unit. |
| `gui/src/ui/pirate_view.rs` | ~890 | One visual surface: `render_pirate` is a single chained builder (~590 lines). Splitting it would fragment one screen's composition without a responsibility boundary. |
| `gui/src/ui/mod.rs` | ~720 | Root composition: view struct + keyboard handling + animation stepping + `Render` assembly + cursor element. This is the one place all wiring legitimately meets. |
| `gui/src/state.rs` | ~666 | One cohesive pure state machine plus its unit tests (~120 lines). |
| `core/src/pipeline/mod.rs` | ~645 | Run orchestration plus its unit tests (~330 lines of tests). |
| `core/tests/integration_tests.rs` | ~671 | Test file (contract surface, not production code). |

## The `.logic` format (as used here)

A `.logic` file is a Java Object Serialization stream whose root object
is a `LogicDiagram`. The simulator has no identity *field*: on first save
it appends a `LogicLabelId` component holding `"{name} {roll}"` in its
`text` field, and on later saves it reuses the first top-level
`LogicLabelId` child's text. `docs/FORMAT.md` describes the implemented
stream grammar, handle allocation, and the simulator's save/load flow
(verified against the shipped bytecode).

Locating the identity is therefore **semantic first** (`format::semantic`):
the parser walks objects, class descriptors, fields, and handles,
rebuilds the graph, and returns the root diagram's direct `LogicLabelId`
children in order — handling `TC_STRING`, `TC_LONGSTRING`, `TC_NULL`, and
shared `TC_REFERENCE` texts. Nested labels (inside a `Circuit`) are
reported but never patched, because the simulator does not read them as
identity. Patching splices only the selected labels' string-definition
tokens (`patch all` by default, `--first-only` to mimic the simulator's
first-label reuse), then re-parses the output and verifies the selected
labels before anything is written.

The older **anchor scan** (`format::anchor`) is retained as the fallback
for streams the semantic parser does not implement: a strict 20-byte
byte pattern (14-byte prefix + exactly 6 `TC_NULL` padding bytes,
matching simulator output) followed by a validated `TC_STRING` tag. A
fully parsed stream with no top-level identity label is a definitive
skip — the anchor is not consulted, so a nested label can never be
mistaken for the identity. Anything unrecognized is skipped, never
guessed at.

The identity payload is the string `"{name} {roll}"` — name and roll
number joined by a single space (`StudentIdentity`'s `Display`).

## Modified UTF-8: the math

Java's `writeUTF`/`readUTF` use *modified* UTF-8, which differs from
standard UTF-8 in exactly two ways:

1. `U+0000` is encoded as `C0 80` (2 bytes), never as a bare `00`.
2. Supplementary code points (`U+10000..=U+10FFFF`) are encoded as a
   UTF-16 surrogate pair — two 3-byte sequences, 6 bytes total — never
   as a 4-byte UTF-8 sequence.

Per-character byte costs, which also drive the length budget below:

| Code point range | Bytes | Encoding |
|---|---|---|
| `U+0000` | 2 | `C0 80` |
| `U+0001..=U+007F` | 1 | the byte itself |
| `U+0080..=U+07FF` | 2 | `110xxxxx 10xxxxxx` |
| `U+0800..=U+FFFF` (BMP) | 3 | `1110xxxx 10xxxxxx 10xxxxxx` |
| `U+10000..=U+10FFFF` | 6 | surrogate pair, each 3-byte encoded |

For an astral code point `cp`, with `v = cp − 0x10000` (20 bits):

```
high = 0xD800 + (v >> 10)        // top 10 bits
low  = 0xDC00 + (v & 0x3FF)      // bottom 10 bits
```

each then encoded in the 3-byte form. Worked example, `😀` = U+1F600:
`v = 0xF600`, high = `0xD83D`, low = `0xDE00`, giving bytes
`ED A0 BD ED B8 80`.

The length prefix is a `u16`, so the encoded payload — name, the joining
space, and roll number — must fit in **65,535 bytes**, sum of the
per-character costs above. `mutf8::byte_len` computes this cost without
allocating and returns `None` past the limit (mirroring the JDK's
`UTFDataFormatException`); `StudentIdentity::validate` rejects such
identities before any file is touched.

Decoding mirrors the JDK's strictness and rejects: 4-byte lead bytes
(`F0..FF`), truncated sequences, malformed continuation bytes, and
unpaired surrogates (`DecodeError`). This matters because a patched file
must round-trip through Java's own `readUTF`, and a permissive decoder
could "successfully" patch a file Java then refuses to open.

## Patch algorithm

For each candidate file, the pipeline tries the semantic path first
(`format::semantic`), then the anchor path (`format::patch`) as fallback:

1. **Semantic:** parse the stream; collect the root diagram's top-level
   `LogicLabelId` texts (resolving shared references). Select all of them,
   or only the first under `--first-only`. Splice each selected label's
   string-definition token (`TC_STRING`/`TC_LONGSTRING`) with the encoded
   new identity, then re-parse and verify before writing. No labels, or a
   selected label with null text, is a skip with a specific reason.
2. **Anchor fallback:** scan for the strict anchor; validate the tag byte
   and that `payload_start + payload_len ≤ file_len` and
   `payload_len ≤ 65 535`. Decode the existing payload; on mismatch the
   patch for that file aborts with a typed error — reported, not forced.
   Encode with `encode_checked` (`None` → `TooLong`) and splice the
   length+payload span in place.

In both paths every byte outside the replaced string spans is copied
verbatim, and handles are never renumbered (no objects are added or
removed). Nothing else in the stream is interpreted or rewritten.

## Pipeline

`logic-patcher-core::pipeline` turns a `Source` into per-file outcomes:

- **Sources.** A folder scan (recursive or not, symlinks followed only
  on request) or an explicit file list. Only `*.logic` names qualify;
  directories named `replaced_output` are pruned during the walk so
  outputs are never re-ingested as inputs. A symlink encountered with
  following disabled is a `Skipped(SymlinkRejected)` outcome, not an
  error.
- **Outcomes.** Every input file produces exactly one `FileOutcome`:
  `Patched`, `AlreadyCurrent`, `Skipped` (with a `SkipReason`: anchor
  not found, not a `.logic` file, output dir pruned, symlink rejected,
  dry run), or `Error`. Files that are skipped because their identity
  can't be parsed, and files that are already current, are copied to
  the output unchanged (except in dry-run or in-place mode), so the
  output folder is always a complete mirror of the inputs. The run
  summary (`changed`/`unchanged`/`errors`/…) is a fold over these.
- **Execution.** Files are processed on a rayon pool (`--jobs`,
  `--no-parallel` selects sequential; without the `rayon` feature the
  run is always sequential). A `CancelToken` is checked
  between files, so cancellation never interrupts a file mid-write.
  Progress and per-file outcomes stream out as `Event`s.
- **Destinations.** Default output mirrors each file into
  `replaced_output/` beside its source (or an `--output` directory);
  `--preserve-structure` mirrors the input tree under the output root.
  `naming::unique_destinations` guarantees no two inputs in one run map
  to the same output path — within-batch collisions get numbered
  suffixes. Outputs left by previous runs are overwritten, not
  suffixed: the output directory is derived space, so re-running a
  patch converges on the same paths instead of accumulating
  `Name_1.logic` copies.
- **In-place mode** writes back to the source path and first copies the
  original to a timestamped `.bak` (in `--backup-dir` if given), kept
  even on success. A failed write leaves the original untouched (the
  write is atomic; see below). In-place without `--yes` requires
  confirmation **from the frontend**: the pipeline takes a
  caller-supplied handler (`with_in_place_confirmation` /
  `PatchConfig::confirm_in_place`); with no handler the run is refused
  with `PipelineError::CancelledByUser`. The CLI installs its
  stderr/stdin prompt as that handler; the GUI always passes force.

## Atomic writes

All output goes through `fsio::atomic_write`: the new content is written
to a `tempfile::NamedTempFile` **in the destination directory**, flushed,
then renamed over the target — `persist` (rename) on Unix, and
`MoveFileExW` with `REPLACE_EXISTING | WRITE_THROUGH` on Windows.
Rename within one directory is atomic on both platforms, so readers
either see the old file or the complete new file; a crash mid-write
leaves at worst an orphaned temp file, never a torn `.logic`. Temp
files are cleaned up unless the rename has consumed them.

## Data flow

```
CLI:  main ──► patch::run_patch_command ──► core::app::run_patch ──► Pipeline (threads)
      │              │ on_event: render::format_event / progress bar / JSON collect
      │              └─► render::* (pure strings) ──► main prints ──► exit code
      └─► extract/inspect adapters ──► core::app::* ──► main prints

GUI:  PatcherView (root entity) ──► jobs::JobHandle::spawn_* ──► core::app::spawn_*_job (thread)
      │        ▲ 16 ms poll loop applies Event ──► state::PatcherState::apply_event
      └─► tab views (patch_tab / inspect_tab / extract_tab) ──► same jobs/state
      └─► ui::windows (About/Pirate roots, main-close observer)
```

GUI worker threads are plain `std::thread`s spawned by the core `app`
layer (`spawn_patch_job`/`spawn_extract_job`); the view polls their
`mpsc` channels. No async framework is involved on either side.

## Error model

Errors are typed at each layer and converted at boundaries, never
stringified early. Implementations are hand-written `Display` +
`std::error::Error` with `source()` chaining — no `thiserror` in core,
no `anyhow` anywhere in the workspace (removed from CLI and GUI in the
audit phase).

| Layer | Type | Notes |
|---|---|---|
| codec | `mutf8::DecodeError` | truncated / bad continuation / 4-byte form / invalid code point |
| format | `format::ParseError` (incl. typed `Identity(IdentityError)`), `format::PatchError`, `format::SemanticError` | layout, bounds, tag, mismatch, too-long |
| identity | `identity::IdentityError` | empty name/roll, encoded length overflow |
| fsio | `fsio::FsioError` | atomic replace, oversized input (carries path+size) |
| source/naming | `SourceError`, `NamingError` | carry the offending path |
| pipeline | `pipeline::PipelineError` | pool build (rayon), source-not-under-root, unconfirmed in-place |
| crate | `error::Error` | wraps the above; `source()` chains through |
| app | `app::AppError` | wraps crate errors + typed `Parse(ParseError)`, `Read{path, source}`, `Mismatch{..}`, `InvalidFormat{path}`, `OutputNotEmpty(path)` |
| pipeline outcomes | per-file `FileOutcome::Failed{error: String}` | one bad file never aborts the batch; the message is rendered at this boundary from the typed error |

Frontends match on typed errors and format at their own edge. Display
wording is part of the CLI contract and is preserved from the
pre-refactor strings (verified against golden CLI captures).

## Unsafe inventory

The workspace denies `unsafe_code`; the only justified exceptions,
each isolated in its own module with SAFETY comments:

1. **Core `fsio.rs`** — one `MoveFileExW` call for atomic replace on
   Windows (`#[cfg(windows)]`). Both wide strings are freshly built,
   NUL-terminated buffers that outlive the synchronous call.
2. **GUI `pirate/audio/alsa.rs`** — dlopen'd ALSA FFI (`snd_pcm_*`,
   including the `snd_pcm_mmap_writei` primary path with `snd_pcm_writei`
   fallback). Device state is created, used, and dropped inside the
   writer thread; `Drop` calls `snd_pcm_drop`/`snd_pcm_close` before
   the library handle is released.
3. **GUI `pirate/audio/winmm.rs`** — dlopen'd WinMM waveOut FFI.
   Buffers are owned `Vec<u8>`s whose pointers are handed to
   `waveOutPrepareHeader`; `Drop` resets/closes after unpreparing.

The `pirate-audio` feature gates all of the above; with it off the
pirate module is pure safe rendering code. `audio/mod.rs` carries the
module-scoped `#![allow(unsafe_code)]`.

## Dependencies and features

Audited for justification (see `deny.toml`; `cargo deny check` is
green apart from gpui's duplicate-version warnings):

- **Core:** `memchr` (optional, anchor scan), `rayon` (optional,
  parallel pipeline), `walkdir`, `tempfile`, `include_dir` (bundled
  assets), `serde` (inspect JSON shape), `windows-sys` (Windows only).
  `--no-default-features` builds and runs sequentially with a std
  anchor search — identical semantics, slower scan.
- **CLI:** `clap` (+ derive/complete/mangen), `serde`/`serde_json`,
  `owo-colors`, `ctrlc`, `toml`, `indicatif` — each maps to a visible
  feature (flags, completions/manpage, color, Ctrl-C, config,
  progress bar).
- **GUI:** `gpui`/`gpui_platform`, `libloading` (optional, pirate
  audio), `rfd` (pickers), `open` (links), `ureq` (update check),
  `unicode-segmentation` (graphemes), `serde`/`serde_json` (release
  payload). `winres` is a Windows-only build dependency.

Features: core `memchr`/`rayon` (both default-on, independently
optional); GUI `pirate-audio` (default-on; off = silent pirate mode,
no FFI, no libloading).

**MSRV 1.95** is the honest floor (gpui-ce 0.3 requires it; CI has an
msrv job). `Cargo.lock` pins `parlance 0.1.1`: `parlance 0.1.2`
declares rustc 1.96 and would silently break the floor via gpui's text
stack — see the note in the workspace `Cargo.toml`.

## Safety invariants

These are the properties the test suite defends; breaking one is a bug
regardless of intent:

1. **Parsing never panics on malformed input.** Every offset is checked
   against the buffer length before indexing; payload bounds are
   validated (`len ≤ 65 535` and `start + len ≤ file_len`) before any
   slice is taken. Truncated, random, or adversarial files produce
   `Skipped`/`Error` outcomes, not crashes.
2. **Only the identity span changes.** Byte-for-byte, output equals input
   outside `[tag_offset+1, payload_end)`.
3. **Identity is validated before any file is touched** — non-empty
   name/roll whose encoded length fits the 65,535-byte budget.
4. **Mismatches abort that file's patch.** If the stored payload doesn't
   decode to what the caller expects to read, the file is reported
   as skipped; the source is left alone (an unchanged copy may still be
   written to the output destination, per the mirroring rule above).
5. **Dry-run performs zero writes.** Skipped-with-`DryRun` is an outcome,
   not a special code path that might forget a write.
6. **Outputs never clobber inputs** except in explicit in-place mode
   (which backs up first), and never clobber each other within a run;
   outputs from previous runs are overwritten (derived space).
7. **Symlinks are not followed by default**, and output directories are
   pruned from folder scans.
8. **Cancellation is cooperative and between files** — a file being
   written always finishes atomically or not at all.
9. **The library never prompts, prints, or reads stdin.** Interactive
   confirmation is a caller-supplied handler; absence of a handler
   refuses unforced in-place runs instead of prompting.

## Testing policy

- **Unit tests beside pure code** (codec, naming, outcome, identity,
  text editing, animation, job polling, updater parsing, theme WCAG
  contrast). GUI logic that can be pure is pure and headless-tested:
  `state.rs`, `text_edit`, `animation`, and `jobs::poll` need no
  display, audio device, or network.
- **Integration tests only through public APIs**: core
  `tests/integration_tests.rs` (pipeline contract) and
  `tests/semantic_tests.rs` (`.logic` fixtures — the behavioural
  contract for format changes; they must stay green unchanged), CLI
  `tests/cli_binary.rs` (binary contract: exit codes, `--json` shape,
  dry-run purity, extract `--force` safety), run unmodified by the
  refactor.
- **Parser fuzzing**: deterministic mutation tests in-tree plus the
  `fuzz/` crate (`read_identity` target) for cargo-fuzz.
- **No test requires a display, audio device, or network.** (The
  pirate audio test exercises the lifecycle and tolerates a missing
  device silently.)
- **Manual GUI smoke** (`docs/GUI-SMOKE-CHECKLIST.md`) covers what
  automation cannot: patch flow on a fixture, pirate via logo clicks,
  pirate via Ctrl+Shift+P, close-main-closes-all. Recorded status:
  the rebuilt binary launches on a live display and renders without
  panicking; interactive flows still need a human pass (no
  screenshot/input automation in the refactor environment, and
  gpui's headless `TestApp` would require its `test-support` feature,
  which was deliberately not pulled into the lockfile).

## Gates

Every phase of the refactor was gated on: `cargo fmt --check`,
`cargo clippy --workspace --all-targets -- -D warnings` (workspace
lints also set `clippy::all = deny`; core adds `missing_docs = deny`),
`cargo test --workspace`, `cargo test -p logic-patcher-gui
--no-default-features`, and golden CLI output comparison (help,
version, inspect/verify per fixture, dry-run patch, error paths).
`cargo deny check` and the fuzz target build are part of final
sign-off.
