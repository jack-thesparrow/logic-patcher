# The `.logic` format, semantically

This document describes the Java Object Serialization stream subset that
`logic-patcher-core::format::semantic` understands, how the simulator
stores the student identity inside it, and the patching policies built on
top. It is the reference for anyone extending the parser.

## 1. Stream framing

A `.logic` file is one Java serialization stream: magic `AC ED`, version
`00 05`, then a single top-level value (the root model object). The parser
also tolerates `TC_RESET` (`0x79`) records and trailing top-level values,
resetting the handle table at resets, matching JDK behaviour.

| Token | Byte | Handling |
|---|---|---|
| `TC_NULL` | `0x70` | null reference |
| `TC_REFERENCE` | `0x71` | 4-byte handle; must already be assigned |
| `TC_CLASSDESC` | `0x72` | new class descriptor (§2) |
| `TC_OBJECT` | `0x73` | descriptor, then object handle, then classdata (§3) |
| `TC_STRING` | `0x74` | u16 length + modified UTF-8 payload |
| `TC_ARRAY` | `0x75` | descriptor, handle, i32 length, elements |
| `TC_CLASS` | `0x76` | descriptor + handle (value recorded, unused) |
| `TC_BLOCKDATA` | `0x77` | u8 length + raw bytes (custom classdata only) |
| `TC_ENDBLOCKDATA` | `0x78` | terminates custom classdata / annotations |
| `TC_RESET` | `0x79` | clears handles, restarts numbering at `0x7E0000` |
| `TC_BLOCKDATALONG` | `0x7A` | u32 length + raw bytes |
| `TC_LONGSTRING` | `0x7C` | u64 length + modified UTF-8 payload |
| `TC_PROXYCLASSDESC` | `0x7D` | **unsupported** → anchor fallback |
| `TC_ENUM` | `0x7E` | descriptor, handle, constant-name value |
| anything else | — | **unsupported token** → anchor fallback |

Handles are assigned sequentially from `0x7E0000` in encoder order:
class-descriptor handles right after the serialVersionUID (before flags
and fields, whose type strings consume the following handles), object and
array handles after their descriptor, string handles at their tokens.

## 2. Class descriptors

`TC_CLASSDESC`: UTF class name, 8-byte serialVersionUID, (handle),
1-byte flags, u16 field count, field descriptors — primitive codes
`B C D F I J S Z` with a name; `L`/`[` with a name plus a type-string
value (a string token or reference) — then a class annotation terminated
by `TC_ENDBLOCKDATA`, then the superclass descriptor (`TC_CLASSDESC`,
`TC_REFERENCE`, or `TC_NULL` for `Object`). Field order in the descriptor
is the JDK’s canonical order (primitives first, then objects, by name,
per class); classdata follows the hierarchy top-superclass-first.

Flag bits used: `SC_WRITE_METHOD 0x01`, `SC_SERIALIZABLE 0x02`,
`SC_EXTERNALIZABLE 0x04`, `SC_BLOCK_DATA 0x08`.

## 3. Classdata

- **Default serialization** (most model classes): fields in hierarchy
  order — primitives inline with their natural widths, object fields as
  value tokens.
- **Write-method classes** (`SC_WRITE_METHOD`, e.g. `ArrayList`,
  `Hashtable`, `Vector`, `PropertyChangeSupport`): data ends with
  `TC_ENDBLOCKDATA`. Generic parsers cannot know each class’s exact
  `writeObject` split between `defaultWriteObject()` fields and custom
  output, so the parser uses the JDK’s two phases with one heuristic:
  if the classdata starts with a block-data record (or the end marker),
  the writer used `writeInt`-style custom output and consists of
  block-data records and embedded values; otherwise it first consumes
  the classdesc fields (`defaultWriteObject` — primitives raw, object
  fields as tokens — which is how e.g. `PropertyChangeSupport` starts),
  then custom tokens/block-data. The heuristic can in principle be
  fooled by a raw primitive field whose first byte is `0x77`; such a
  stream then fails to parse and the caller falls back to the anchor
  path. Every bundled simulator file parses cleanly.
- **Externalizable without block-data framing**: unsupported → anchor
  fallback. Block-data externalizable data uses the custom loop.

Depth is budgeted at one per object-graph nesting level (cap 1024;
real files nest tens of levels — e.g. deeply nested RAM circuits).

## 4. Where the identity lives (simulator semantics)

Verified from the shipped bytecode (`org.eclipse.gef.e4.BaseWidget`,
actions `$2`/`$2$1` = Save, `$1` = Open):

- **Save** scans the root diagram’s direct children for a
  `LogicLabelId`. If one exists, its `text` is the identity. Otherwise a
  dialog asks for name and roll number, creates a `LogicLabelId`
  (`setLabelContents(name + " " + roll)`), adds it as the last child,
  and saves. There is no post-save “edit identity” UI.
- **Open** is a bare `ObjectInputStream.readObject()` after an extension
  check — no integrity verification of any kind.
- The palette offers only the ordinary `LogicLabel`; `LogicLabelId` is
  system-created. Duplicates are possible only by cloning the identity
  label, and nested ones by cloning into a `Circuit`
  (`Circuit extends LogicDiagram`, with its own `children`).

Model facts:

- Root object: `LogicDiagram` (`children: List`, `bits: byte[]`, rulers,
  `connectionRouter`, zoom, flags). `children` is an `ArrayList`
  (write-method classdata: block-data size, embedded elements, a `TC_NULL`
  terminator, `TC_ENDBLOCKDATA`).
- `LogicLabelId` (`serialVersionUID = 1`): fields `color`, `text`
  (alphabetical in the descriptor). All real templates contain exactly
  one top-level identity label, appended last.

## 5. Patcher policies on top of the parse

- **Primary/fallback layering.** A fully successful semantic parse is
  authoritative. Anchor fallback is used only when the semantic parser
  errors (unsupported construct or malformed bytes, including the
  synthetic anchor-only bytes used in older unit tests).
- **Zero top-level labels in a fully parsed diagram** → definitive skip
  (“no identity label found”); the anchor is *not* consulted, so a nested
  label can never be mistaken for the identity.
- **Multiple top-level labels** → patch **all** by default (consistent
  whichever label a checker reads; the count is reported), or only the
  first with `--first-only` (mirroring the simulator’s reuse-on-save).
- **Nested labels** (inside a `Circuit`) are never patched; their count
  and texts are reported by `inspect`/the scan result.
- **Null `text`** → the file is skipped (“identity label has empty
  text”); there is no token to splice.
- **Shared strings** (`TC_REFERENCE` to an earlier definition) are
  rewritten once at the definition site; every label referencing them
  then reads the new identity after load.
- **Long strings**: a label text longer than 65,535 modified-UTF-8 bytes
  is a `TC_LONGSTRING` on disk; rewriting uses `TC_STRING` when the new
  identity fits and `TC_LONGSTRING` otherwise.
- **Verification**: after splicing, the output is re-parsed and the
  selected labels must read exactly the new identity; anything else is
  an error and the output is discarded. All bytes outside the replaced
  string-definition tokens — including every handle — are preserved.
- **Already-current**: if every selected label already equals the target
  identity, the file is mirrored unchanged.

The resulting guarantee: for any file this simulator build can save, the
patcher either emits a stream whose object graph is identical except for
the selected identity texts, or refuses with a specific reason. It never
guesses at a different label, and never writes a partially patched file
(writes are atomic; see `ARCHITECTURE.md`).

## 6. Known limits

- A future simulator format with a different identity *mechanism* (e.g.
  real fields on `LogicDiagram`) needs a patcher update; the parser
  detects “no `LogicLabelId` identity” and refuses rather than guessing.
- Checker semantics outside the file (LMS records, file hashes) are out
  of scope: the in-file identity is display data unless the checker binds
  it externally.
- The write-method heuristic (§3) is the one deliberate approximation;
  failure mode is a parse error → anchor fallback, never corruption.
- Synthetic fixtures under `tests/fixtures/` (generated by
  `scripts/gen_semantic_fixtures.py`) use faithful stream grammar but
  subset model fields; they validate the parser and policies, and are
  **not** loadable by the simulator. Simulator-load evidence comes from
  the real templates in `assets/`, exercised through
  `scripts/verify-simulator-load.sh` (deserializes with the simulator's
  own model classes, with `LogicSubpart.createImage` stubbed to null so
  static initializers don’t require SWT image creation headlessly).

## 7. Test corpus

- `assets/**/*.logic` (19 real simulator-saved templates): semantic and
  anchor views must agree exactly (identity text, span, counts), and the
  pipeline must patch all of them (differential tests in
  `tests/semantic_tests.rs`).
- `tests/fixtures/*.logic`: two top-level labels, nested label, shared
  string, `TC_LONGSTRING` label, null text, no label.
- Mutation testing (unit + `cargo-fuzz` target `read_identity`):
  arbitrary corruptions of real files must yield `Ok`/`Err`, never a
  panic, through both parsers and the semantic patch round-trip.
- Simulator load check (`scripts/verify-simulator-load.sh`): patched
  outputs must deserialize with the simulator jar’s own `LogicDiagram`
  classes and read back the intended identity label text. Verified on
  all 19 templates patched to a Unicode identity (JDK 21).
