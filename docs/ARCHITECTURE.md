# logic-patcher architecture

This document describes what the code does and why it is safe to run on
untrusted `.logic` files: the on-disk format, the encoding math, the
patch pipeline, and the invariants every layer maintains.

## Workspace layout

| Crate | Role |
|---|---|
| `logic-patcher-core` | Library. Format parsing, MUTF-8 codec, processing pipeline, and the `app` layer both frontends call. |
| `logic-patcher-cli` | The `logic-patcher` binary: argument parsing, config file, rendering of progress and summaries. |
| `logic-patcher-gui` | The `logic-patcher-gui` binary (GPUI). Presentation only; all patching goes through the core `app` layer on worker threads. |

Dependency direction is strictly one-way: frontends depend on core, core
depends on nothing internal. The GUI never touches the format itself; it
validates the identity fields the same way core does, then hands work to
core on a background thread and renders the `Event` stream it gets back
(progress, per-file outcomes, completion).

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
  `--no-parallel` selects sequential). A `CancelToken` is checked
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
  confirmation at the CLI layer.

## Atomic writes

All output goes through `fsio::atomic_write`: the new content is written
to a `tempfile::NamedTempFile` **in the destination directory**, flushed,
then renamed over the target — `persist` (rename) on Unix, and
`MoveFileExW` with `REPLACE_EXISTING | WRITE_THROUGH` on Windows.
Rename within one directory is atomic on both platforms, so readers
either see the old file or the complete new file; a crash mid-write
leaves at worst an orphaned temp file, never a torn `.logic`. Temp
files are cleaned up unless the rename has consumed them.

## Error model

Errors are typed at each layer and converted at boundaries, never
stringified early:

| Layer | Type | Notes |
|---|---|---|
| codec | `mutf8::DecodeError` | truncated / bad continuation / 4-byte form / invalid code point |
| format | `format::ParseError`, `format::PatchError` | layout, bounds, tag, mismatch, too-long |
| identity | `identity::IdentityError` | empty name/roll, encoded length overflow |
| app | `app::AppError` | wraps the above plus I/O; what frontends match on |
| pipeline | per-file `FileOutcome::Error` | one bad file never aborts the batch |

Frontends may use `anyhow` at the outermost edge (the CLI does); the
library itself never returns `anyhow::Error` or panics on bad input.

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
   decode to what the caller expects to replace, the file is reported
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

## Testing

- Unit tests per module (codec round-trips, anchor scanning variants,
  naming collisions, outcome rendering).
- Golden integration tests (`crates/logic-patcher-core/tests/`) run the
  full pipeline over fixture `.logic` files and compare outputs
  byte-for-byte.
- `cargo test --workspace`, `cargo clippy -- -D warnings`, and
  `cargo fmt --check` are the CI gates; MSRV (1.95) is checked too.
