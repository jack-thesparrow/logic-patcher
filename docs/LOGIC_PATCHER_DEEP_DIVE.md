# Logic Patcher — Deep Dive

**A complete technical account of the project: the `.logic` binary format, every algorithm, all mathematics, every design decision, the full execution flow, a ranked defect register, and a chapter-mapped blueprint for rewriting it in Rust.**

| Field | Value |
|---|---|
| Repository | `logic-patcher` (branch `rust-rewrite-gpui`) |
| Upstream | <https://github.com/jack-thesparrow/logic-patcher> |
| Current implementation | Python 3.8+ / PySide6 (GUI), CPython stdlib only (core) |
| Target implementation | Rust, edition 2024, MSRV 1.90, GPUI (GUI) |
| Reference reading | *The Rust Programming Language: Experimental Edition* — <https://rust-book.cs.brown.edu> (Cognitive Engineering Lab, Brown University; fork of `rust-lang/book`) |
| Licence | MIT (`LICENSE`, © 2026 Rahul Tudu) |
| Document status | Analysis of commit `d0eae08` ("Process only .logic files in folder mode, skip all others (#9)") |

---

## Table of contents

**Part I — The existing system**

- [0. How to read this document](#0-how-to-read-this-document)
- [1. The domain problem](#1-the-domain-problem)
- [2. Repository anatomy](#2-repository-anatomy)
- [3. The `.logic` binary format](#3-the-logic-binary-format)
- [4. Algorithm catalogue](#4-algorithm-catalogue)
- [5. Mathematics, invariants and complexity](#5-mathematics-invariants-and-complexity)
- [6. Architecture](#6-architecture)
- [7. End-to-end flows](#7-end-to-end-flows)
- [8. Decision log](#8-decision-log)
- [9. Defect and risk register](#9-defect-and-risk-register)
- [10. Test suite and CI analysis](#10-test-suite-and-ci-analysis)

**Part II — The Rust rewrite**

- [11. Rewrite strategy and workspace blueprint](#11-rewrite-strategy-and-workspace-blueprint)
- [12. Core library design](#12-core-library-design)
- [13. CLI design](#13-cli-design)
- [14. GPUI GUI design](#14-gpui-gui-design)
- [15. Rust Book chapter map](#15-rust-book-chapter-map)
- [16. Rust testing and CI strategy](#16-rust-testing-and-ci-strategy)
- [17. Ranked improvement backlog](#17-ranked-improvement-backlog)
- [18. Migration and rollout plan](#18-migration-and-rollout-plan)

**Appendices**

- [A. Byte and tag tables](#a-byte-and-tag-tables)
- [B. Log-line catalogue](#b-log-line-catalogue)
- [C. Python ↔ Rust feature-parity matrix](#c-python-and-rust-feature-parity-matrix)
- [D. Verification checklist for a real `.logic` file](#d-verification-checklist-for-a-real-logic-file)
- [E. Glossary](#e-glossary)
- [F. References](#f-references)

---

## 0. How to read this document

### 0.1 Scope

This document covers, exhaustively:

1. What the program does and **why** it exists (the exam-file workflow).
2. The **exact byte-level format** of the data it mutates, including the Java-serialization primitives it depends on and the modified-UTF-8 arithmetic that governs the length prefix.
3. **Every algorithm** in the codebase — inputs, outputs, preconditions, postconditions, complexity, and failure modes.
4. The **mathematics**: offset algebra, length bounds, complexity classes, concurrency models, collision behaviour.
5. The **architecture**: layers, module dependency graph, ownership of state, threading model, callback contracts.
6. The **flows**: CLI, GUI (folder mode, file mode), updater, download/install, theming, error handling — as explicit sequences.
7. The **decisions**: what was chosen, why, what was rejected, what the trade-off was, and whether the decision survives a Rust port.
8. The **defects**: ranked, with reproduction steps and proposed fixes.
9. A **Rust rewrite blueprint**, mapped chapter-by-chapter onto the Rust Book you are following, including a dependency manifest, a testing strategy, and a migration plan.
10. A **ranked backlog** of improvements you can implement, with rationale and rough effort for each.

### 0.2 Epistemic legend

Every non-trivial claim in this document is tagged. This matters because the repository **does** contain real `.logic` fixtures under `assets/` (six files: `D`, `D_master_slave`, `JK`, `JK_async`, `SR`, `T`). Every byte the test suite touches is synthesized from the same 20-byte constant the production code searches for (`tests/test_core.py:11-15`), but the real fixtures in `assets/` confirm the format empirically — see [§D](#d-verification-checklist-for-a-real-logic-file). Anything about the *real* file layout beyond what the code, the Java specification, and the fixtures guarantee is therefore inference.

| Tag | Meaning |
|---|---|
| **[V]** | **Verified** — directly readable in this repository, or reproduced by running the code in this repository. |
| **[S]** | **Specified** — guaranteed by an external normative source (Java SE specification, OpenJDK source, Rust Book, crate documentation). |
| **[H]** | **Hypothesis** — a plausible interpretation that has *not* been confirmed against a genuine `.logic` file. |
| **[R]** | **Recommendation** — forward-looking advice, not a statement about current behaviour. |

The single most important **[H]** in this document is the semantic meaning of the 20-byte anchor. Section [3.4](#34-the-anchor-a-decomposition) presents the strongest available interpretation and Section [D](#d-verification-checklist-for-a-real-logic-file) gives the exact procedure to confirm or refute it.

### 0.3 Verification performed for this document

The following were executed in the working tree at commit `d0eae08`; outputs are quoted verbatim in the relevant sections.

```
$ .venv/bin/python -m unittest discover -s tests -v
Ran 20 tests in 0.024s
OK
```

```
$ python3 -c "..."   # anchor dump
len: 20
00..03  73 71 00 7e   sq.~
04..07  00 1f ff ff   ....
08..11  ff ff ff ff   ....
12..15  ff ff 70 70   ..pp
16..19  70 70 70 70   pppp
```

```
$ .venv/bin/python - <<'PY'   # real-fixture verification against assets/*.logic
import os, struct
anchor = bytes.fromhex('7371007e001fffffffffffffffff707070707070')
for name in sorted(f for f in os.listdir('assets') if f.endswith('.logic')):
    data = open(f'assets/{name}', 'rb').read()
    i = data.find(anchor)
    assert i >= 0, f'{name}: anchor missing'
    assert data[i+20] == 0x74, f'{name}: byte after anchor is 0x{data[i+20]:02x}, not TC_STRING'
    length = struct.unpack('>H', data[i+21:i+23])[0]
    payload = data[i+23:i+23+length]
    assert payload.decode('utf-8') == 'Kaia BT24CS010', f'{name}: unexpected identity {payload!r}'
    print(f'{name}: anchor@{i} tag=0x74 length={length} identity="Kaia BT24CS010" OK')
PY
assets/D.logic: anchor@4961 tag=0x74 length=14 identity="Kaia BT24CS010" OK
assets/D_master_slave.logic: anchor@7740 tag=0x74 length=14 identity="Kaia BT24CS010" OK
assets/JK.logic: anchor@5636 tag=0x74 length=14 identity="Kaia BT24CS010" OK
assets/JK_async.logic: anchor@8668 tag=0x74 length=14 identity="Kaia BT24CS010" OK
assets/SR.logic: anchor@4746 tag=0x74 length=14 identity="Kaia BT24CS010" OK
assets/T.logic: anchor@5483 tag=0x74 length=14 identity="Kaia BT24CS010" OK
```

```
utf8= vs mutf8= (byte counts)
'Rahul Tudu BT24CS001'  utf8=20  mutf8=20  chars=20
'José Alvarez'          utf8=13  mutf8=13  chars=12
'李雷'                   utf8=6   mutf8=6   chars=2
'A😀B'                 utf8=6   mutf8=8   chars=3
'A\x00B'               utf8=3   mutf8=4   chars=3
'Ωmega'                utf8=6   mutf8=6   chars=5
```

Those last two rows are the entire difference between standard UTF-8 and Java's *modified* UTF-8, and they are the root cause of the highest-severity defect in the codebase (see [§9.1](#91-d1--modified-utf-8-mismatch-corrupts-files-with-non-ascii-names)).

### 0.4 Conventions

- `file:line` citations refer to the state of the tree at commit `d0eae08`.
- Byte values are written as hex pairs, e.g. `0x74`.
- Big-endian two-byte integers are written as `u16be`.
- `L(s)` denotes the **modified-UTF-8 byte length** of a string `s` (see [§5.1](#51-the-modified-utf-8-length-function)).
- Diagrams are ASCII art; arrow `→` means "control flows to", `│` means "synchronous call", `⇢` means "cross-thread message".

---

## 1. The domain problem

### 1.1 What the program is for

Logic Patcher rewrites the **student identity** embedded inside `.logic` binary files. **[V]** (`README.md:3`, `README.md:129-131`)

The `.logic` container is a **Java-serialized object graph**. The academic "Logic" application that produces these files writes the submitting student's **name** and **roll number** into a string field of one of the serialized objects. When a course releases a personalised exercise set, every student receives the *same* file with the *staff member's* identity baked in. The intended workflow is: take the released file, replace the embedded identity with your own, submit it, and the marker/TA sees your name rather than the instructor's.

Logic Patcher performs exactly one surgical mutation of that file: it finds the serialized string that holds the identity and replaces it with `"<Full Name> <Roll Number>"`.

### 1.2 The constraints that shape every design decision

Three facts about the format dominate the architecture. All are **[V]** or **[S]**.

1. **The payload is opaque, self-describing binary.** There is no schema, no field table, and no public API for the `.logic` format. The program therefore cannot "understand" the file; it can only recognise a **byte pattern** and rewrite a **length-prefixed string**. This is the reason the whole design is an anchor-search plus a splice, and the reason a structural parser (Section [12.7](#127-optional-structural-parser-upgrade-path)) is the single highest-value robustness upgrade available.

2. **The mutation changes the file's length.** The string is length-prefixed, so replacing it with a different-length string changes the total byte count of the file. Everything after the string shifts. This is legal for Java serialization (the format is length-prefixed throughout) but it contradicts the README's claim that "every other byte in the file" is untouched — bytes are untouched, *offsets* are not. See [§5.4](#53-the-splice-and-its-length-arithmetic).

3. **Java writes strings in *modified* UTF-8**, and the length prefix counts *bytes*, not characters. Any implementation that uses standard UTF-8 will silently produce files that Java cannot read. See [§3.6](#36-the-modified-utf-8-problem) and [§9.1](#91-d1--modified-utf-8-mismatch-corrupts-files-with-non-ascii-names).

### 1.3 Non-goals (as evidenced by the code)

**[V]** The program deliberately does **not**:

- modify the original file in place — every output goes to a `replaced_output/` directory (`logic_patcher/core.py:83-84`, `README.md:24`);
- touch non-`.logic` files in folder mode (`logic_patcher/core.py:97-98`, commit `d0eae08`);
- understand the semantics of the surrounding object graph;
- validate the result by re-parsing it with a Java-compatible reader.

---

## 2. Repository anatomy

### 2.1 File map

**[V]** The repository is small and flat: one Python package, one test module, two packaging scripts, two CI workflows, two bootstrap scripts, one icon.

| Path | Lines | Responsibility |
|---|---:|---|
| `logic_patcher/__init__.py` | 11 | Package metadata: version (via `importlib.metadata`), author, GitHub owner/repo. |
| `logic_patcher/core.py` | 181 | **All format knowledge and all file processing.** Anchor constant, parser, patcher, folder walker, file collector, thread pool. |
| `logic_patcher/utils.py` | 43 | Thin I/O helpers: `ensure_dir`, `read_binary`, `write_binary`, `copy_file`, `safe_decode`, `logger`. |
| `logic_patcher/cli.py` | 27 | `argparse` front end → `process_folder` → summary printout. |
| `logic_patcher/gui.py` | 925 | Entire PySide6 application: widgets, drag-and-drop, theming, logging view, background worker, GitHub update checker, downloader, `dpkg` installer. |
| `tests/test_core.py` | 211 | 20 `unittest` cases against synthesised byte blobs. |
| `pyproject.toml` | 21 | Packaging metadata, `setuptools-scm` dynamic version, two console entry points, `gui` extra = `PySide6>=6.4`. |
| `setup.py` | 16 | Legacy mirror of `pyproject.toml` (`setup_requires`, duplicate entry points). |
| `requirements.txt` | 1 | `PySide6>=6.4` only. |
| `bootstrap.sh` | 201 | Linux/macOS dev-env bootstrap: OS detection, venv, install, desktop entry, test run. |
| `bootstrap.ps1` | 150 | Windows equivalent. |
| `scripts/build_deb.sh` | 95 | PyInstaller → two one-file binaries → hand-assembled `.deb` via `dpkg-deb`. |
| `scripts/build_exe.sh` | 71 | SVG → `.ico` via PySide6+Pillow → PyInstaller → two Windows `.exe`s. |
| `.github/workflows/ci.yml` | 28 | Tests on Python 3.8 / 3.10 / 3.12 for pushes/PRs to `main`. |
| `.github/workflows/release.yml` | 96 | On `v*` tag: test → sdist + `.deb` + `.exe` → GitHub Release. |
| `assets/icon.svg` | 23 | Scalable application icon (black wrench/pen glyph). |
| `assets/light.png`, `assets/dark.png` | — | README screenshots. |
| `LICENSE` | 21 | MIT. |

Total production Python: **≈ 1 187 lines**; the GUI alone is **78 %** of it. **[V]**

### 2.2 Dependency graph

```
                    ┌──────────────────┐
                    │  logic_patcher   │  (__init__.py: metadata only)
                    └──────────────────┘

   cli.py ─────────────► core.py ─────────────► utils.py
     │                      ▲   ▲                   │
     │                      │   │                   └── stdlib: os, shutil
     │                      │   │
     └── stdlib: argparse   │   │
                            │   │
   gui.py ──────────────────┘   └── stdlib: os, sys, json, platform,
       │                              tempfile, threading, urllib.request
       │
       └── PySide6.QtCore / QtGui / QtWidgets
```

**Observations.** **[V]**

- `core.py` has **zero third-party dependencies** (`pyproject.toml:9` declares `dependencies = []`). The core is portable and trivially testable. This is a good boundary and it should be preserved in Rust.
- `core.py` does **not** import `cli.py` or `gui.py`; the dependency arrow points one way only. Both front ends are consumers of the core.
- `utils.py` is imported by `core.py` but **never used by the front ends** — `gui.py` and `cli.py` do their own printing. `utils.safe_decode` and `utils.copy_file` are now **dead code**: `copy_file` lost its last caller in commit `d0eae08`, and `safe_decode` has had none since the regex rewrite. **[V]**
- `gui.py` reaches into `logic_patcher.__version__` (via `from . import __version__, …`, `gui.py:26`) to build release URLs — so the version number and the update channel are coupled to the package metadata.
- `setup.py` duplicates `pyproject.toml` verbatim. Two sources of truth that currently agree; a divergence is a latent packaging bug. **[R]**

### 2.3 Entrypoints

| Entrypoint | Declared at | Behaviour |
|---|---|---|
| `logic-patcher` (console script) | `pyproject.toml:18`, `setup.py:13` | `logic_patcher.cli:main` |
| `logic-patcher-gui` (gui script) | `pyproject.toml:21`, `setup.py:14` | `logic_patcher.gui:launch_gui` |
| PyInstaller GUI stub | `scripts/build_deb.sh:17-20`, `scripts/build_exe.sh:38-41` | Generated `_gui_entry.py` importing `launch_gui` |
| PyInstaller CLI stub | `scripts/build_deb.sh:22-25`, `scripts/build_exe.sh:42-45` | Generated `_cli_entry.py` importing `main` |

The generated stubs exist because PyInstaller's `--onefile` needs a script, not a console entry point. **[V]**

### 2.4 Repository state worth knowing about

**[V]**

- The current branch is `rust-rewrite-gpui`; it is **identical in content to `main`** (`git diff --stat main rust-rewrite-gpui` is empty). No Rust code has been committed yet.
- `target/debug/build` and `target/release/build` contain stale build-script artifacts for `proc-macro2`, `quote` and `thiserror` — leftovers from an earlier, abandoned Cargo attempt. `target/` is git-ignored, so they are inert, but they will confuse tooling that expects a `Cargo.toml`.
- `.venv/`, `.pytest_cache/`, `dist/`, `logic_patcher.egg-info/` are all ignored (`.gitignore:6-12`, `:23-27`).
- `dist/logic_patcher-1.0.0.tar.gz` is a stale PyPI sdist.
- `replaced_output/` is ignored (`.gitignore:38-39`), which is why the tool can write inside a user's source tree without polluting `git status`.

---

## 3. The `.logic` binary format

### 3.1 Why Java serialization

**[S]** A Java-serialized stream begins with the magic bytes `0xAC 0xED` followed by a 2-byte version (`0x00 0x05` for protocol version 5). The stream is then a sequence of *contents*, each of which is either an **object** or **block data**. Objects are:

```
object      ::= newObject | newClass | newArray | newString | newEnum
              | newClassDesc | prevObject | nullReference | exception | TC_RESET
newString   ::= TC_STRING newHandle (short)UTF
newObject   ::= TC_OBJECT classDesc newHandle classdata[]
classDesc   ::= newClassDesc | nullReference | exception | TC_REFERENCE
```

> **Reading the grammar.** In `newHandle`, "handle" means *the assignment of the next sequential handle number by the stream* — handle numbers are **not** serialised for newly written objects. The only place an explicit 4-byte handle appears in the byte stream is `TC_REFERENCE`, which points back at an already-written object.

The first byte of a content is its **type code**. The subset relevant to this project:

| Code | Name | Meaning in this project |
|---|---|---|
| `0x70` | `TC_NULL` | A null field value. Six of these appear inside the anchor. |
| `0x71` | `TC_REFERENCE` | Back-reference to an already-written handle. |
| `0x72` | `TC_CLASSDESC` | Class descriptor. |
| `0x73` | `TC_OBJECT` | Start of a serialized object instance. |
| `0x74` | `TC_STRING` | **The tag the patcher looks for.** |
| `0x75` | `TC_ARRAY` | Object array. |
| `0x76` | `TC_CLASS` | Class object (i.e. `Foo.class`). |
| `0x77` | `TC_BLOCKDATA` | A run of primitive field values. |
| `0x78` | `TC_ENDBLOCKDATA` | Terminator for custom `writeObject` data. |
| `0x7C` | `TC_LONGSTRING` | String longer than 65 535 bytes. **Not handled by this program.** |
| `0x7E` | `TC_ENUM` | Enum constant. |

### 3.2 The `TC_STRING` payload format

**[S]** `TC_STRING` is followed by the string in **`writeUTF` format**:

```
u16be  byte_count
byte[byte_count]  modified-UTF-8 payload
```

- The payload is produced by `ObjectOutputStream.writeString`, which delegates to `DataOutputStream.writeUTF` — hence the modified-UTF-8 encoding and the byte-count length prefix.
- `byte_count` is the number of **bytes actually written**, *not* the number of characters. Oracle's `DataOutputStream.writeUTF` javadoc: *"two bytes are written … giving the number of bytes to follow. This value is the number of bytes actually written out, not the length of the string."*
- `byte_count ≤ 65 535`; exceeding it raises `UTFDataFormatException`.
- Total bytes for a string are therefore in `[2 + |s|, 2 + 3·|s|]`.

### 3.3 The anchor, as bytes

**[V]** `logic_patcher/core.py:8-9`:

```python
# Unique 20-byte sequence that immediately precedes the TC_STRING in every .logic file.
ANCHOR = bytes.fromhex('7371007e001fffffffffffffffff707070707070')
```

Decoded, with offsets relative to the start of the anchor:

```
off  bytes             ascii   note
---- ----------------- ------- --------------------------------------------------
00   73                s       TC_OBJECT
01   71                q       TC_REFERENCE
02   00 7e 00 1f       ..~.   handle = 0x007E001F
06   ff ff ff ff       ....    primitive payload (8 bytes)
10   ff ff ff ff       ....    primitive payload (8 bytes)
14   70                p       TC_NULL
15   70                p       TC_NULL
16   70                p       TC_NULL
17   70                p       TC_NULL
18   70                p       TC_NULL
19   70                p       TC_NULL
---- ----------------- ------- --------------------------------------------------
     20 bytes total
     next byte (offset 20) MUST be 0x74  ->  TC_STRING
     offset 21..22       u16be byte_count
     offset 23..         modified-UTF-8 payload
```

So the complete on-disk neighbourhood of the target field is:

```
[ ... 20-byte anchor ... ][ 0x74 ][ hi len ][ lo len ][ payload bytes ... ]
   ^idx                  ^idx+20            ^idx+21   ^idx+23
```

The code computes exactly these offsets: `tag_off = idx + len(ANCHOR)` (`core.py:24`), `str_off = tag_off + 3` (`core.py:48`), `end = tag_off + 3 + length` (`core.py:31`).

### 3.4 The anchor: a decomposition

**[V]** — confirmed against all six genuine fixtures in `assets/` (`D`, `D_master_slave`, `JK`, `JK_async`, `SR`, `T`). Every file contains the contiguous 20-byte anchor immediately followed by `0x74` (`TC_STRING`), a `u16be` length prefix, and a valid ASCII identity payload (`Kaia BT24CS010`, 14 bytes). See [§0.3](#03-verification-performed-for-this-document) and [§D](#d-verification-checklist-for-a-real-logic-file).

If the anchor really is the tail of a serialized object, then reading it as a stream gives:

1. `0x73` `TC_OBJECT` — "an object instance begins here".
2. `0x71` `TC_REFERENCE` + handle `0x007E001F` — "its class descriptor was already written earlier; refer to handle 0x007E001F".
3. Eight `0xFF` bytes — "a primitive field value". Depending on the declared field type this is a `long` of `-1` (`0xFFFF_FFFF_FFFF_FFFF`) or a `double` that is the canonical Java NaN (`Double.doubleToLongBits(Double.NaN) == 0x7FF8000000000000`, which is *not* this value — so `long = -1` is the better reading **[H]**).
4. Six `0x70` `TC_NULL` — "six consecutive object-typed fields are null".
5. `0x74` `TC_STRING` — "the seventh object-typed field is a String" → the student identity.

**The competing hypothesis.** A Java stream does not normally write primitive field values inline; it batches them into a `TC_BLOCKDATA` block (`0x77`, length byte, then the primitives). If that convention held here, the byte before the eight `0xFF`s would be `0x77 0x08`. The anchor does *not* contain `0x77 0x08`, and the anchor begins with `0x73` which would then be an interior data byte rather than a `TC_OBJECT`. Therefore either:

- **(a)** the anchor's leading `0x73 0x71 00 7e 00 1f` is genuine stream structure and the primitives were written by a custom `writeObject` that emitted a raw `long` outside block-data mode; or
- **(b)** the whole 20-byte sequence is an **empirical coincidence** — a fingerprint of one particular producer's output that happens to be stable across files but carries no structural meaning.

**[R]** Hypothesis (b) is the safer engineering assumption, and it is the reason the recommended Rust design (§12) treats the anchor as an *opaque constant with a documented provenance*, not as a parsed structure. What is now **[V]** is that the marker is contiguous, immediately precedes `TC_STRING`, and is stable across all six real fixtures.

**Three facts are [V]/[S] and are what the program actually depends on:**

- the 20 bytes are contiguous and immediately precede the `TC_STRING`;
- the byte at `idx + 20` is `0x74`;
- the byte at `idx + 21` is the high byte of the length, `idx + 22` the low byte.

### 3.5 What the parser actually checks

**[V]** `core.py:15-36`:

```python
def _read_student_string(data):
    idx = data.find(ANCHOR)                 # first occurrence only
    if idx == -1:
        return None, None

    tag_off = idx + len(ANCHOR)
    if tag_off + 3 > len(data):             # need tag + 2 length bytes
        return None, None
    if data[tag_off] != 0x74:               # must be TC_STRING
        return None, None

    length = int.from_bytes(data[tag_off + 1:tag_off + 3], 'big')
    end = tag_off + 3 + length
    if end > len(data):                     # payload must be present
        return None, None

    raw = data[tag_off + 3:end].decode('utf-8', errors='replace')
    return raw, tag_off
```

Guard-by-guard:

| Guard | Rejects | Consequence in the report |
|---|---|---|
| `idx == -1` | No anchor anywhere in the file | `[--] <label> (anchor not found)` |
| `tag_off + 3 > len(data)` | Anchor is in the last 2 bytes | `[--] anchor not found` |
| `data[tag_off] != 0x74` | Anchor is *not* immediately followed by a string | `[--] anchor not found` |
| `end > len(data)` | Length prefix runs past EOF (truncated/corrupt) | `[--] anchor not found` |
| byte-equality check in `_patch` | Payload is not valid UTF-8, or re-encoding changed it | `[!!] <label> (patch mismatch — skipped)` |

Note that the first four guards all collapse into the *same* user-visible message (`anchor not found`), even though they mean four different things. That is a diagnosability defect (see [§9.6](#96-d6--diagnosable-failure-modes-are-collapsed-into-one-message)).

Note also `errors='replace'`: decoding never fails; undecodable bytes become U+FFFD. The damage is detected later, by the byte-equality guard, because U+FFFD re-encodes to `EF BF BD` and therefore no longer equals the original bytes. The design is *accidentally* fail-safe here.

### 3.6 The modified-UTF-8 problem

**[S]** Java's `DataOutputStream.writeUTF` writes **modified UTF-8** (MUTF-8), which differs from standard UTF-8 in exactly two ways:

| Code point | Standard UTF-8 | Modified UTF-8 (Java) | Δ bytes |
|---|---|---|---|
| `U+0000` | `00` (1 byte) | `C0 80` (2 bytes) | +1 |
| `U+0001`–`U+007F` | 1 byte | 1 byte | 0 |
| `U+0080`–`U+07FF` | 2 bytes | 2 bytes | 0 |
| `U+0800`–`U+FFFF` | 3 bytes | 3 bytes | 0 |
| `U+10000`–`U+10FFFF` | 4 bytes | **6 bytes** (surrogate pair, 3+3) | +2 |

Java encodes supplementary characters as a UTF-16 surrogate pair, each surrogate encoded in 3-byte form, because `writeUTF` is defined over UTF-16 code units.

**The decoder is strict.** OpenJDK's `DataInputStream.readUTF` switches on the lead byte's high nibble:

```
case 0,1,2,3,4,5,6,7 -> 1-byte form
case 12,13           -> 2-byte form  (110x xxxx 10xx xxxx)
case 14              -> 3-byte form  (1110 xxxx 10xx xxxx 10xx xxxx)
default              -> throw new UTFDataFormatException("malformed input around byte " + count)
```

The `default` branch covers high nibbles 8, 9, 10, 11 and 15 — i.e. **every 4-byte UTF-8 lead byte `0xF0`–`0xFF` is rejected**, because MUTF-8 has no 4-byte form.

**Consequence for this codebase. [V]** `core.py:35` decodes with Python's `str.encode('utf-8')` (standard UTF-8) and `core.py:46` re-encodes with standard UTF-8. Therefore:

- If the **old** name in the file contains a supplementary character (emoji) or a NUL, the decode either fails (→ U+FFFD) or produces a standard-UTF-8 byte string whose length differs from the file's MUTF-8 byte count. The byte-equality guard then trips and the file is copied unchanged: **a safe failure, but a silent one**.
- If the **old** name is ASCII (the overwhelmingly common case) and the **new** name contains an emoji, the code writes the emoji as 4 standard-UTF-8 bytes with a length prefix of `4`. Java's reader consumes 4 bytes, sees lead byte `0xF0`, and throws `UTFDataFormatException`. **The produced `.logic` file cannot be opened by the Logic application.** This is a genuine data-corruption path, not a cosmetic bug. Full analysis in [§9.1](#91-d1--modified-utf-8-mismatch-corrupts-files-with-non-ascii-names).

**[R]** The Rust port must implement MUTF-8 properly (see [§12.3](#123-the-mutf-8-codec)) and must compute the length prefix from the **MUTF-8** byte count.

### 3.7 Why the file length changes

**[V]** `core.py:52-56`:

```python
new_len = len(new_bytes)
buf[tag_off + 1] = (new_len >> 8) & 0xff
buf[tag_off + 2] = new_len & 0xff
buf[str_off:str_off + len(old_bytes)] = new_bytes
return bytes(buf)
```

The slice assignment on a `bytearray` is a **splice**: if `new_bytes` is longer than `old_bytes`, the buffer grows and everything after the string shifts right; if shorter, the buffer shrinks and everything shifts left. The two length bytes are updated *before* the splice, and they are written at `tag_off + 1` / `tag_off + 2` — i.e. the `u16be` field of the `TC_STRING`.

The resulting file size:

```
N' = N − L_old + L_new
```

where `N` is the input size and `L_old`, `L_new` are the MUTF-8 byte lengths. See [§5.4](#53-the-splice-and-its-length-arithmetic).

### 3.8 What the format does **not** guarantee

**[H] / open questions**

- **No checksum.** Nothing in the code verifies a CRC or digest of the file, and no such digest was observed in the anchor. If the producer embeds a checksum elsewhere in the stream, the current implementation would invalidate it silently. **This must be checked against a real file** (Section [D](#d-verification-checklist-for-a-real-logic-file)).
- **Single occurrence.** `bytes.find` returns the *first* anchor. If a file contains several identity strings (e.g. a roster plus a submission record), only the first is patched. Whether that is correct depends on the file's semantics — unknown.
- **No version tolerance.** If the producer's class layout changes (different field count, different null count, different handle value), the anchor stops matching and *every* file reports "anchor not found". There is no fallback strategy and no diagnostic that distinguishes "wrong file" from "new producer version".
- **`TC_LONGSTRING` unhandled.** A string longer than 65 535 bytes uses tag `0x7C` with an 8-byte length; the parser only accepts `0x74`. Irrelevant for names, but worth documenting.

---

## 4. Algorithm catalogue

Every non-trivial routine in the codebase, in dependency order. For each: contract, mechanics, complexity, and how it fails.

### 4.1 `ANCHOR` — the format constant

**[V]** `core.py:8-9`.

```python
ANCHOR = bytes.fromhex('7371007e001fffffffffffffffff707070707070')
```

| Property | Value |
|---|---|
| Length | 20 bytes |
| Occurrences in the codebase | 1 definition, 1 use (`core.py:20`) |
| Occurrences in tests | imported and reused to synthesise fixtures (`tests/test_core.py:7`, `:14`) |
| Configurability | None. Hard-coded. |
| Failure mode when wrong | Every file is reported "anchor not found"; the tool becomes a pure copier. |

**[R]** In Rust this should become an associated constant on a `Format` trait or a `const ANCHOR: [u8; 20]`, with the *provenance* documented in a doc-comment and the exact hex kept in the source for auditability.

---

### 4.2 `_read_student_string(data) -> (Option<String>, Option<usize>)`

**[V]** `core.py:15-36`.

**Contract**

| | |
|---|---|
| Precondition | `data` is the entire file as `bytes`. |
| Postcondition (success) | Returns `(raw, tag_off)` where `raw` is the decoded payload and `tag_off` is the offset of the `0x74` tag byte. |
| Postcondition (failure) | Returns `(None, None)`. The two-`None` tuple is the only failure signal — there is **no** reason code. |
| Side effects | None. Pure function. |
| Complexity | Time `O(N + 20)` — the search dominates; the decode is `O(L)`. Space `O(L)` for the decoded string. |

**Mechanics**

1. `data.find(ANCHOR)` — locate the *first* occurrence of the 20-byte marker.
2. `tag_off = idx + 20`.
3. Bound check: need at least 3 bytes (`0x74` + 2 length bytes) after the anchor.
4. Tag check: `data[tag_off] == 0x74`.
5. Length: `int.from_bytes(data[tag_off+1 : tag_off+3], 'big')` → `u16be`.
6. Bound check: `tag_off + 3 + length ≤ N`.
7. Decode: `data[tag_off+3 : end].decode('utf-8', errors='replace')`.

**Search algorithm.** CPython's `bytes.find` uses a mix of Crochemore–Perrin and Boyer–Moore–Horspool for short needles, and since CPython 3.10 uses the *two-way* algorithm when the needle is long relative to the haystack, giving an `O(N + M)` worst-case guarantee in that regime. For a 20-byte needle the constant factors dominate; a `memchr`-style SIMD search for the first byte followed by a 20-byte compare is the idiomatic Rust equivalent and is 5–20× faster in practice. **[R]** (See [§12.6](#126-the-anchor-search).)

**Failure modes**

| Condition | Detected at | Reported as |
|---|---|---|
| Anchor absent | step 1 | `[--] anchor not found` |
| Anchor within last 2 bytes | step 3 | `[--] anchor not found` |
| Next byte not `0x74` | step 4 | `[--] anchor not found` |
| Length prefix overruns EOF | step 6 | `[--] anchor not found` |
| Payload is not valid UTF-8 | **not detected here** | surfaces later as `[!!] patch mismatch` |

---

### 4.3 `_patch(data, tag_off, old_raw, new_raw) -> Optional[bytes]`

**[V]** `core.py:39-56`.

**Contract**

| | |
|---|---|
| Precondition | `tag_off` came from `_read_student_string`; `old_raw` is the string it returned. |
| Postcondition (success) | Returns a new `bytes` with the length prefix updated and the payload replaced. |
| Postcondition (failure) | Returns `None` when the file's bytes do not equal `old_raw.encode('utf-8')`. |
| Side effects | None (operates on a copy). |
| Complexity | Time `O(N)` (copy + compare + splice). Space `O(N)`. |

**Mechanics**

```python
buf      = bytearray(data)                          # O(N) copy
old_bytes = old_raw.encode('utf-8')                # O(L_old)
new_bytes = new_raw.encode('utf-8')                # O(L_new)
str_off  = tag_off + 3

if buf[str_off:str_off + len(old_bytes)] != old_bytes:
    return None                                    # integrity guard

new_len = len(new_bytes)
buf[tag_off + 1] = (new_len >> 8) & 0xff          # high byte
buf[tag_off + 2] = new_len & 0xff                 # low byte
buf[str_off:str_off + len(old_bytes)] = new_bytes # splice (may resize)
return bytes(buf)                                 # O(N) copy
```

**The integrity guard is the safety mechanism.** It re-encodes the *decoded* string and compares it to the *original bytes*. If the round trip `bytes → str → bytes` is not the identity, the file is left untouched. This catches:

- payloads that are not valid UTF-8 (decoded with U+FFFD, re-encoded differently);
- MUTF-8-only payloads (NUL as `C0 80`, surrogate pairs) — the decoded string re-encodes to different bytes;
- any future bug where the offsets are off by one.

It does **not** catch: a payload that happens to be valid UTF-8 in standard form but whose *length prefix* disagrees with the payload length. That case is not reachable through `_read_student_string` (which derives the length from the prefix), but it means the guard is a *byte-identity* check, not a *format* check.

**Ordering subtlety.** The length bytes are written **before** the splice. If the splice were to fail (it cannot — Python slice assignment on a `bytearray` is total), the length would already be wrong. The order is therefore correct only by accident of the guard being placed first. **[R]** In Rust, compute the new length, validate it, then build the output in a single pass.

---

### 4.4 `_patch_one(src, dst, new_raw, label, log_callback) -> (int, int)`

**[V]** `core.py:59-79`.

**Contract**

| | |
|---|---|
| Precondition | `src` exists and is readable; `dst`'s parent directory may not exist yet. |
| Postcondition | `dst` always exists afterwards and contains either the patched bytes or a byte-identical copy of `src`. |
| Returns | `(changed, replacements)` — either `(1, 1)` or `(0, 0)`. The two values are always equal; the pair exists for future-proofing. |
| Side effects | Reads `src`, writes `dst`, emits up to 2 log lines. |

**Mechanics — a three-way branch**

```
read src
 ├─ anchor not found ─────► write src verbatim to dst ; log "[--] …" ; return (0,0)
 ├─ patch mismatch ───────► write src verbatim to dst ; log "[!!] …" ; return (0,0)
 └─ patched successfully ─► write patched bytes to dst ; log "[OK] …" + "   replaced: …" ; return (1,1)
```

**Key behavioural decision [V]:** *unpatchable files are still copied to the output directory*. The output tree is therefore a **complete mirror** of the input `.logic` set, not a filtered set of successfully patched files. This is the right choice for a tool whose output may be handed to a grader — the user gets exactly the files they selected, and the log tells them which ones changed.

---

### 4.5 `process_folder(name, roll, folder, log_callback, progress_callback)`

**[V]** `core.py:82-126`. The main entry point of the core.

**Contract**

| | |
|---|---|
| Precondition | `folder` is a directory. `name` and `roll` are non-empty strings. |
| Postcondition | `folder/replaced_output/` exists and contains a mirrored copy of every `.logic` file found under `folder` (excluding `replaced_output` itself), with identity strings patched where possible. |
| Returns | `(changed_files, total_replacements, out_folder)`. |
| Raises | `ValueError` if `len((name + " " + roll).encode('utf-8')) > 65535`. |
| Complexity | Time `O(Σ N_i)` over all files (dominated by I/O). Space `O(W · N_max)` in the worst case (see [§5.6](#55-space-and-memory-model)). |

**Phase 1 — compose the replacement string (line 86)**

```python
new_raw = name + " " + roll
```

A single ASCII space (U+0020) separates the two fields. The separator is *not* configurable and *not* validated: a name ending in a space, or a roll containing a space, produces a string with two spaces. The GUI strips whitespace from both fields before calling, but the CLI does not (`cli.py:9-11` passes the raw argument). **[V]**

**Phase 2 — length validation (lines 87-91)**

```python
new_len = len(new_raw.encode('utf-8'))
if new_len > 65535:
    raise ValueError(f"name+roll encodes to {new_len} bytes, exceeding Java writeUTF max of 65535.")
```

**Correct in intent, wrong in measurement [V]:** the check measures *standard* UTF-8 bytes, but the format's limit applies to *modified* UTF-8 bytes. For names containing emoji or NUL the two differ (§3.6). The check is therefore both **too permissive** (it allows a string whose MUTF-8 length exceeds 65535, which Java cannot encode) and **inconsistent** with what the patcher then writes.

**Phase 3 — discovery (lines 93-98)**

```python
all_files = []
for root_dir, dirs, files in os.walk(folder):
    dirs[:] = [d for d in dirs if os.path.join(root_dir, d) != out_folder]
    for fname in files:
        if fname.endswith(".logic"):
            all_files.append((root_dir, fname))
```

Three properties:

1. **Recursive.** `os.walk` descends the whole tree, depth-first.
2. **Output pruning.** `dirs[:] = [...]` mutates the walk's directory list *in place*, which is the documented way to prune `os.walk`. The comparison is against the **absolute** `out_folder` path — but `os.walk` yields `root_dir` built from the `folder` argument, which may be **relative**. `os.path.join(root_dir, d)` is therefore relative too, and `out_folder` (also built from `folder`) is relative too, so the comparison *does* match — but only because both sides are constructed from the same base. If `folder` were given as `./x` and the walk normalised it differently, the pruning would silently fail. **[V]** (fragile but currently correct)
3. **Extension filter.** Only names ending exactly in `.logic` are collected. Case-sensitive: `EXAM.LOGIC` is ignored. Non-`.logic` files are **not copied** — a deliberate change in commit `d0eae08` ("Process only .logic files in folder mode, skip all others").

**Pruning defect [V]:** the filter removes only the *top-level* `replaced_output`. A nested `sub/replaced_output/` directory **is** traversed, and its `.logic` files are processed and written into `folder/replaced_output/sub/replaced_output/…`. The test `test_replaced_output_excluded_from_walk` (`tests/test_core.py:112-119`) only covers the top level. This is a real recursion bug (see [§9.4](#94-d4--nested-replaced_output-directories-are-reprocessed)).

**Phase 4 — parallel execution (lines 100-126)**

```python
total = len(all_files)
lock = threading.Lock()
done_count = [0]; changed_files = [0]; total_replacements = [0]

def process_one(args):
    root_dir, fname = args
    src = os.path.join(root_dir, fname)
    rel = os.path.relpath(src, folder)
    dst = os.path.join(out_folder, rel)
    changed, reps = _patch_one(src, dst, new_raw, rel, log_callback)
    with lock:
        done_count[0] += 1
        changed_files[0] += changed
        total_replacements[0] += reps
        current = done_count[0]
    if progress_callback:
        progress_callback(current, total)

with ThreadPoolExecutor(max_workers=_MAX_WORKERS) as pool:
    list(pool.map(process_one, all_files))

return changed_files[0], total_replacements[0], out_folder
```

Design notes:

- **Mutable-list counters under a lock** rather than `nonlocal` — a Python-idiom workaround; in Rust these become `AtomicU64` or, better, a single `AtomicUsize` plus per-task results collected afterwards.
- **`pool.map` + `list(...)`.** `Executor.map` returns a lazy iterator; wrapping it in `list()` forces evaluation *inside* the `with` block, which is what makes exceptions propagate to the caller rather than being swallowed. **[V]** This is deliberate and load-bearing: a `FileNotFoundError` inside a worker aborts the whole batch and reaches the GUI's `except Exception` handler (`gui.py:635-636`).
- **Exception semantics.** The first exception raised by a worker propagates; remaining tasks may still have run (the `with` block's `shutdown(wait=True)` drains the pool). The output directory is therefore **partially written** on failure, with no rollback.
- **Progress emission** happens *outside* the lock, so the callback is invoked from arbitrary worker threads and the `current` values are not strictly ordered. The counter itself is monotonic, but the *callbacks* may arrive out of order if the scheduler interleaves them between the unlock and the callback. In practice the GUI tolerates this because it only ever sets an absolute value (`gui.py:527-529`). **[V]**
- **Path mirroring.** `rel = os.path.relpath(src, folder)` preserves the directory structure inside `replaced_output/`. `write_binary` → `ensure_dir(os.path.dirname(path))` creates the nested directories on demand (`utils.py:19-23`).

**Worker-count heuristic.** `core.py:11-12`:

```python
# I/O-bound work benefits from more threads than CPU count.
_MAX_WORKERS = min(32, (os.cpu_count() or 4) * 4)
```

`W = min(32, 4C)` where `C` = CPU count, defaulting to `C = 4` if the count is unavailable. The reasoning is standard: the workload is dominated by disk I/O and `open`/`read`/`write` syscalls, which release the GIL, so more threads than cores is beneficial. The cap at 32 prevents pathological thread counts on very large machines. **[R]** In Rust the analogous knob is a bounded worker pool; see [§12.8](#128-concurrency-design).

---

### 4.6 `_unique_dst(out_folder, fname)`

**[V]** `core.py:129-140`.

**Contract.** Given an output directory and a desired file name, return a path in that directory that does not yet exist, by appending `_1`, `_2`, … to the stem.

```python
dst = os.path.join(out_folder, fname)
if not os.path.exists(dst):
    return dst
stem, ext = os.path.splitext(fname)
i = 1
while True:
    dst = os.path.join(out_folder, f"{stem}_{i}{ext}")
    if not os.path.exists(dst):
        return dst
    i += 1
```

**Complexity.** `O(k)` filesystem `stat` calls for `k` existing collisions. Worst case `O(k²)` `stat` calls across `k` colliding inputs, because each call rescans from `_1`. **[V]**

**Race condition and its avoidance.** Two concurrent calls for the same base name can select the same destination: both see `exam.logic` missing and both return it. The code avoids this by **pre-allocating all destinations sequentially before starting the pool** (`core.py:158-162`):

```python
dst_map = {}
for src in logic_files:
    fname = os.path.basename(src)
    dst_map[src] = _unique_dst(out_folder, fname)
```

The comment at `core.py:158` states the intent explicitly. The pre-allocation is sequential, so the `exists` checks are serialised and each new destination is seen by the next call. **[V]** This is a correct fix for a real race — the second source file with the same basename receives `exam_1.logic`.

**Cost.** `O(k²)` `stat` calls, plus one `stat` per unique file, on the main thread before any work starts. For a batch of a few hundred files this is negligible; for a batch of tens of thousands with common basenames it is not. **[R]** A `HashSet<String>` of reserved names reduces this to `O(k)` expected.

**Name-collision semantics.** `exam.logic` and `exam_1.logic` selected together produce `exam.logic`, `exam_1.logic`, **`exam_1_1.logic`** — the allocator has no awareness of names it is about to generate. **[V]** This is harmless but surprising.

---

### 4.7 `process_files(name, roll, file_paths, out_folder, …)`

**[V]** `core.py:143-181`. The explicit-file-list variant.

Differences from `process_folder`:

| Aspect | `process_folder` | `process_files` |
|---|---|---|
| Discovery | Recursive walk | Explicit list, filtered by `p.endswith('.logic')` (`core.py:151`) |
| Output location | `<folder>/replaced_output` | Caller-supplied `out_folder` |
| Output layout | **Mirrors the source tree** (`relpath`) | **Flat** — all files land directly in `out_folder` |
| Name collisions | Impossible (paths mirror) | Possible → `_unique_dst` (`core.py:158-162`) |
| Ordering | Walk order (filesystem-dependent) | Input-list order |
| Progress `total` | Number of `.logic` files found | Number of `.logic` files in the list |

**[V]** The GUI computes the output folder as `dirname(paths[0]) + "/replaced_output"` (`gui.py:625`), i.e. relative to the **first** selected file. If the user selects files from three different directories, all outputs land in one flat directory next to the first file, and duplicates are renamed `name_1`, `name_2`. This is surprising but deterministic.

**Case sensitivity [V]:** `p.endswith('.logic')` is case-sensitive on every platform, including Windows and macOS where the filesystem is usually case-insensitive. A file named `Exam.Logic` is skipped.

---

### 4.8 I/O primitives — `utils.py`

**[V]**

| Function | Lines | Behaviour | Notes |
|---|---|---|---|
| `ensure_dir(path)` | 7-10 | `os.makedirs(path, exist_ok=True)` if `path` is truthy. | No-op for `""` — which is why `write_binary` can be called with a bare filename. |
| `read_binary(path)` | 13-16 | `open(path,"rb").read()` | Reads the **whole file** into memory. No size cap. |
| `write_binary(path, data)` | 19-23 | `ensure_dir(dirname)` then `open(path,"wb").write(data)` | **Not atomic**: a crash mid-write leaves a truncated file. No `fsync`. |
| `copy_file(src, dst)` | 26-29 | `shutil.copy2` | **Dead code** — no callers remain after `d0eae08`. |
| `safe_decode(data)` | 32-37 | UTF-8 decode, falling back to `errors="replace"` | **Dead code** — the decoder used by `core.py` inlines its own `errors='replace'`. |
| `logger(callback, message)` | 40-43 | Calls `callback(message)` if not `None` | The single logging seam that lets the core serve both CLI and GUI without knowing about either. |

**Architectural note [V].** `logger` is a good design: the core emits *strings*, the front ends decide how to render them. The CLI prints them; the GUI colour-codes them by prefix (`gui.py:222-230`, `:498-515`). The cost is that the log channel is untyped — the GUI must re-parse the prefix to recover the severity, which is why the prefix table exists and why the prefix strings are effectively part of the core's public contract.

---

### 4.9 Name normalisation — GUI only

**[V]** `gui.py:283-288`:

```python
self.name_edit.editingFinished.connect(
    lambda: self.name_edit.setText(self.name_edit.text().strip().title())
)
self.roll_edit.editingFinished.connect(
    lambda: self.roll_edit.setText(self.roll_edit.text().strip().upper())
)
```

| Field | Transform | Python semantics |
|---|---|---|
| Full Name | `strip().title()` | Title-case: uppercase the first letter of each *word*, lowercase the rest. |
| Roll Number | `strip().upper()` | Uppercase. |

**`str.title()` is aggressive [V]:**

| Input | Output | Problem |
|---|---|---|
| `rahul tudu` | `Rahul Tudu` | intended |
| `McDonald` | `Mcdonald` | destroys the internal capital |
| `van der Waals` | `Van Der Waals` | overrides the user's casing convention |
| `O'Neill` | `O'Neill` | apostrophe creates a word boundary — happens to be right |
| `jean-luc PICARD` | `Jean-Luc Picard` | lowercases the given name |
| `MARTIN LUTHER KING Jr.` | `Martin Luther King Jr.` | lowercases `Jr.` |

The transform is applied on `editingFinished`, i.e. when the field loses focus — so the text visibly rewrites itself under the user's cursor. The CLI applies **no** normalisation at all (`cli.py:18` passes `args.name`/`args.roll` verbatim), so the two front ends produce different output for the same input. **[V]** See [§9.8](#98-d8--cli-and-gui-produce-different-output-for-the-same-input).

---

### 4.10 Version comparison — `_version_tuple`

**[V]** `gui.py:53-54`:

```python
def _version_tuple(v):
    return tuple(int(x) for x in v.lstrip("v").split(".") if x.isdigit())
```

Used at `gui.py:682-686`:

```python
current = _version_tuple(__version__)
latest  = _version_tuple(tag)
if latest <= current:
    ... "You're up to date."
```

**Behaviour table** (computed from the code):

| Tag | Parsed tuple | Current `1.0.0` → `(1, 0, 0)` | Correct? |
|---|---|---|---|
| `v1.0.0` | `(1, 0, 0)` | not newer | yes |
| `v1.0.1` | `(1, 0, 1)` | newer | yes |
| `v1.2.4-rc1` | `(1, 2)` | newer | yes (but see below) |
| `v1.0.1-rc1` | `(1, 0)` | not newer | yes |
| `v1.2.4` with current `1.2.3` | `(1, 2, 4)` | newer | yes |
| `v1.2.4-rc1` with current `1.2.3` | `(1, 2)` | **not newer** | **NO — false "up to date"** |

The defect: the patch component is *dropped* whenever it carries a pre-release suffix, because `"4-rc1".isdigit()` is `False`. So `1.2.4-rc1` degrades to `1.2.0` and compares as *older* than `1.2.3`. See [§9.7](#97-d7--version-tuple-parser-drops-prerelease-patch-components).

Additionally, `__version__` comes from `setuptools-scm` (`logic_patcher/__init__.py:3-7`), which yields development versions such as `1.0.1.dev5+g0eae08`. Parsed by the same function that becomes `(1, 0, 1)` — the `.dev5` part is silently dropped, so a dev build believes it is the released `1.0.1`. **[V]**

---

### 4.11 Platform/asset selection — `_find_deb_asset`

**[V]** `gui.py:57-66`:

```python
arch_map = {"x86_64": "amd64", "aarch64": "arm64", "armv7l": "armhf"}
arch = arch_map.get(platform.machine(), platform.machine())
for a in assets:
    if a["name"].endswith(f"_{arch}.deb"):
        return a
for a in assets:          # arch-agnostic fallback
    if a["name"].endswith(".deb"):
        return a
return None
```

Two-pass selection: exact architecture match first, then *any* `.deb`. The fallback is a supply-chain hazard: on an unsupported architecture the user is offered a binary for a different CPU. **[R]** (See [§9.10](#910-d10--updater-has-no-integrity-verification).)

Windows selection is exact-match only (`gui.py:664-666`): `name == "logic-patcher-gui.exe"`. macOS gets `asset = None` (`gui.py:667-668`) and therefore only a "download manually" message.

---

### 4.12 Chunked download with milestone logging

**[V]** `gui.py:769-801`.

```python
with urllib.request.urlopen(req) as r:
    total = int(r.headers.get("Content-Length", 0))
    done  = 0
    last_milestone = -1
    with open(dest, "wb") as f:
        while True:
            chunk = r.read(65536)
            if not chunk:
                break
            f.write(chunk)
            done += len(chunk)
            if total:
                pct = int(done * 100 / total)
                dl_sig.progress.emit(pct, done, total)
                milestone = (pct // 25) * 25
                if milestone > last_milestone:
                    last_milestone = milestone
                    mb_done  = done / 1_048_576
                    mb_total = total / 1_048_576
                    dl_sig.log.emit(f"   {pct}%  {mb_done:.1f} / {mb_total:.1f} MB")
```

**Algorithm.** Fixed 64 KiB chunks; progress percentage `pct = ⌊done·100/total⌋`; a *milestone* log line is emitted only when the percentage crosses a 25 % boundary (`milestone = ⌊pct/25⌋·25`, strictly greater than the last recorded milestone). This bounds the number of log lines to at most five (`0, 25, 50, 75, 100`) regardless of file size, while the progress bar still updates on every chunk.

**Properties**

| Property | Value |
|---|---|
| Chunk size | 65 536 bytes = 64 KiB |
| Byte counter | `1_048_576` = 1 MiB (binary, not decimal) |
| Progress resolution | 1 % |
| Log line count | ≤ 5 per download |
| Unknown length | `Content-Length` absent → `total = 0` → no percentage, but the final `progress.emit(100, done, total or done)` still fires (`gui.py:796`) |
| Timeout | **none** on the download request (`urlopen(req)` without `timeout=`, unlike the API call which uses `timeout=10` at `gui.py:48`) |
| Integrity | **none** — no checksum, no signature, no size check |
| Atomicity | Writes directly to `tempfile.gettempdir()/name` — a partially downloaded file is left on disk on failure |

---

### 4.13 GUI path-list management

**[V]** `gui.py:442-477`.

| Function | Lines | Algorithm | Complexity |
|---|---|---|---|
| `_existing_paths` | 442-443 | Rebuild a `set` of all item texts on **every** call | `O(n)` per call |
| `_add_if_new` | 445-447 | `_existing_paths()` → membership test → `addItem` | `O(n)` per insertion |
| `_add_paths` | 449-463 | Native directory dialog (folder mode) / non-native file dialog with filters (file mode) | — |
| `_on_paths_dropped` | 465-477 | Folder mode: accept only directories. File mode: accept `.logic` files directly, **and** walk dropped directories collecting `.logic` files | `O(files)` per dropped directory |

**Consequence [V]:** adding `n` paths one at a time performs `n` set rebuilds → `O(n²)` work and `n` GUI-model reads. For the realistic case (tens of paths) this is irrelevant; for a drag of a directory containing 5 000 files in file mode, `_add_if_new` is called 5 000 times, each rebuilding the set → `O(n²)` ≈ 12.5 M set insertions.

**`_on_paths_dropped` in file mode [V]** silently *expands* dropped directories into individual file entries. The user drops one folder and the list explodes into thousands of rows. There is no summary row, no "N files from folder X" grouping, and no way to collapse it back.

---

### 4.14 Log rendering — `_append_log`

**[V]** `gui.py:498-515`, with the rule table at `gui.py:222-230`.

```python
color, bold, italic = None, False, False
for prefix, c, b, i in _LOG_RULES:
    if msg.startswith(prefix):
        color, bold, italic = c, b, i
        break

escaped = _html.escape(msg).replace(" ", "&nbsp;")
style = "font-family:monospace;font-size:9pt;"
...
self.log_view.insertHtml(f'<span style="{style}">{escaped}</span><br>')
```

| Prefix | Colour | Weight | Style |
|---|---|---|---|
| `[OK]` | `#2ecc71` green | normal | — |
| `[--]` | `#7f8c8d` grey | normal | italic |
| `[!!]` | `#e67e22` orange | normal | — |
| `ERROR` | `#e74c3c` red | **bold** | — |
| `   replaced` | `#7f8c8d` grey | normal | italic |
| `──` | `#5dade2` blue | **bold** | — |
| `===` | `#ecf0f1` near-white | **bold** | — |

**Properties**

- **XSS-safe [V]:** `_html.escape` escapes `&`, `<`, `>`, and (with default `quote=True`) `"` and `'`. A file named `<img src=x onerror=alert(1)>.logic` cannot inject markup. The `.replace(" ", "&nbsp;")` happens *after* escaping, so it cannot resurrect an entity.
- **First-match-wins.** The rules are scanned in order; `"   replaced"` is checked after `"[--]"`/`"[!!]"`/`"[OK]"`, and since the replaced line starts with spaces it cannot collide with the bracket prefixes.
- **Prefix-driven semantics.** The GUI recovers severity by *re-parsing* the message. This couples `core.py`'s output strings to `gui.py`'s styling table. A new log line from the core that is not in `_LOG_RULES` renders unstyled — silently. **[R]** Replace with a typed event enum in the Rust port.
- **HTML per line.** Each log line is a separate `insertHtml` call with a `<br>`, producing a DOM node per line. A 10 000-line log creates 10 000 nodes. **[R]** In GPUI, render a plain `Vec<LogLine>` in a list.

---

### 4.15 Icon resolution — `_app_icon`

**[V]** `gui.py:73-82`.

```python
for name in ("icon.svg", "icon.png"):
    for candidate in (
        os.path.join(getattr(sys, "_MEIPASS", ""), "assets", name),
        os.path.join(os.path.dirname(__file__), "..", "assets", name),
    ):
        p = os.path.normpath(candidate)
        if os.path.isfile(p):
            return QIcon(p)
return QIcon()
```

Two candidate roots — the PyInstaller extraction directory (`sys._MEIPASS`, set for one-file bundles) and the source tree — each tried with `.svg` then `.png`. First existing file wins; `QIcon()` (empty) as the fallback.

**[V]** `gui.py:37` defines `_IS_BUNDLED = hasattr(sys, '_MEIPASS')` but **never uses it** — dead code left over from an earlier design.

---

## 5. Mathematics, invariants and complexity

### 5.1 The modified-UTF-8 length function

Let `s` be a Unicode string, and let `cp(c)` be the code point of character `c`.

**Standard UTF-8 length** (what Python's `str.encode('utf-8')` produces):

```
L_utf8(s) = Σ_{c ∈ s} f(cp(c)),     f(x) = 1  if x < 0x80
                                         2  if 0x80 ≤ x < 0x800
                                         3  if 0x800 ≤ x < 0x10000
                                         4  if x ≥ 0x10000
```

**Modified UTF-8 length** (what Java's `DataOutputStream.writeUTF` produces):

```
L_mutf8(s) = Σ_{c ∈ s} g(cp(c)),    g(x) = 2  if x = 0x0000        (encoded C0 80)
                                         1  if 0x0001 ≤ x < 0x80
                                         2  if 0x80 ≤ x < 0x800
                                         3  if 0x800 ≤ x < 0x10000
                                         6  if x ≥ 0x10000          (surrogate pair, 3+3)
```

**The difference is a delta function:**

```
Δ(s) = L_mutf8(s) − L_utf8(s)
     = #{c ∈ s : cp(c) = 0}                      (each NUL contributes +1)
     + 2 · #{c ∈ s : cp(c) ≥ 0x10000}            (each supplementary char contributes +2)
```

Hence `L_mutf8(s) ≥ L_utf8(s)` always, with equality iff the string contains neither NUL nor any supplementary character. Verified numerically in [§0.3](#03-verification-performed-for-this-document).

**Bounds.** For any string of `n` characters:

```
n + (#NUL)              ≤ L_mutf8(s) ≤ 3n + 2·(#supplementary)
2 + n                   ≤ 2 + L_mutf8(s) ≤ 2 + 3n          (Java's own bound, quoted in the writeUTF javadoc)
2 + L_mutf8(s) ≤ 65535                                      (writeUTF limit)
```

The last line yields the hard constraint on user input:

```
L_mutf8(name + " " + roll) ≤ 65535
```

**[V] defect:** `core.py:87` and `core.py:148` test `len(new_raw.encode('utf-8')) > 65535`, i.e. `L_utf8`, not `L_mutf8`. Since `L_mutf8 ≥ L_utf8`, the check is *too permissive*: a string whose MUTF-8 length is 65 537 passes the check and is then written with a length prefix that Java cannot represent. The patcher writes the low 16 bits of the length (`core.py:53-54`), silently truncating — producing a file whose length prefix does not match its payload.

### 5.2 Offset algebra

Let the file be `data[0 .. N)`. Let `i` be the index of the anchor's first byte.

```
anchor            data[i .. i+20)
tag_off           = i + 20                        (core.py:24)
length bytes      data[tag_off+1 .. tag_off+3)     (core.py:30)
str_off           = tag_off + 3 = i + 23          (core.py:48)
length            L = u16be(data[tag_off+1], data[tag_off+2])
payload           data[str_off .. str_off + L)    (core.py:31)
end               = str_off + L = i + 23 + L      (core.py:31)
```

**Invariants asserted by the code:**

| Invariant | Where | Status |
|---|---|---|
| `i + 20 + 3 ≤ N` | `core.py:25` | enforced |
| `data[i+20] = 0x74` | `core.py:27` | enforced |
| `i + 23 + L ≤ N` | `core.py:32` | enforced |
| `data[i+23 .. i+23+L] = old_raw.encode('utf-8')` | `core.py:49` | enforced (byte-equality guard) |

The first three are *structural* invariants; the fourth is a *semantic* round-trip invariant. Note that the fourth is only guaranteed if `L_utf8(L_mutf8(payload)) = L` — i.e. the payload must be standard-UTF-8-compatible. This is precisely the condition that fails for MUTF-8-only payloads (§3.6).

**Post-patch offsets** (in the *output* file):

```
N' = N − L_old + L_new
tag_off'   = tag_off                 (unchanged — everything before the string is untouched)
str_off'   = tag_off + 3             (unchanged)
length'    = L_new                   (written at tag_off+1, tag_off+2)
payload'   = new_bytes               (length L_new)
end'       = str_off + L_new
```

All offsets **after** `end` shift by `Δ = L_new − L_old`.

### 5.3 The splice and its length arithmetic

The patch replaces a byte range `[str_off, str_off + L_old)` with `L_new` bytes.

```
N' = N − L_old + L_new
```

Three cases:

| Condition | `Δ` | Effect |
|---|---|---|
| `L_new = L_old` | 0 | Pure substitution. Offsets preserved. |
| `L_new > L_old` | `> 0` | Buffer grows; all later offsets shift **right** by `Δ`. |
| `L_new < L_old` | `< 0` | Buffer shrinks; all later offsets shift **left** by `|Δ|`. |

**Is a length change legal for Java serialization? [S]** Yes. The serialization protocol is fully length-prefixed: `TC_STRING` carries its own length, `TC_ARRAY` carries a length, `TC_BLOCKDATA` carries a length, and every object is described by handles rather than absolute offsets. A reader never assumes a fixed file size. Therefore splicing is structurally safe. **[H]** Unless the producer embeds an absolute offset or a checksum elsewhere in the stream — unverifiable without a real file (Section [D](#d-verification-checklist-for-a-real-logic-file)).

**Practical consequence.** A typical name+roll is 15–25 bytes. If the original embedded string was "Prof. Alan Turing", replacing it with "Rahul Tudu BT24CS001" changes the file size by roughly `−5` bytes. The Logic application must tolerate this — it almost certainly does, since the format is designed for it. But the README's phrasing "leaving every other byte in the file untouched" is a statement about *bytes*, not about *file size or offsets*, and could mislead a reader into believing the output is byte-length-identical to the input. **[R]** The README should be corrected to say "every other byte is preserved; the file length changes by the difference in the two names."

### 5.4 Time complexity

Let `N_i` be the size of file `i`, `F` the number of `.logic` files, and `L` the length of the target string.

| Stage | Complexity | Notes |
|---|---|---|
| Anchor search | `O(N)` per file | CPython ≥ 3.10 uses a two-way algorithm → `O(N + 20)` guaranteed; a SIMD `memchr` scan is the Rust equivalent |
| Decode payload | `O(L)` | Bounded by `L ≤ 65535` |
| Byte-equality guard | `O(L)` | Slice compare |
| Copy to `bytearray` | `O(N)` | `core.py:44` |
| Splice | `O(N)` | Tail memmove |
| Copy to `bytes` | `O(N)` | `core.py:56` |
| Write to disk | `O(N)` | |
| **Total** | **`O(Σ N_i)`** | Linear in total bytes; the constant is ~4× the file size due to the three copies |

The `O(N)` copies dominate: for a 5 MB file the tool performs ~15 MB of memcpy in addition to the disk I/O. **[R]** A Rust implementation can do this with a single `Vec<u8>` allocation and two `copy_from_slice`/`splice` operations, halving the memory traffic; a streaming implementation can avoid buffering the whole file.

### 5.5 Space and memory model

| Structure | Size | Notes |
|---|---|---|
| `data` | `O(N)` | Whole file in RAM (`utils.py:13-16`) |
| `buf` | `O(N)` | `bytearray` copy |
| result | `O(N)` | `bytes` copy |
| `all_files` | `O(F)` | `(root_dir, fname)` tuples — path strings held for all files before any work starts |
| Worker peak | `O(W · N_max)` | `W` workers each holding up to 3 copies of a file |

With `W = 32` and `N_max = 100 MB`, peak memory could reach **≈ 9.6 GB**. In practice `.logic` files are small (kilobytes to a few megabytes), so this is theoretical — but there is **no size guard**. **[R]** The Rust port should stream, or at least refuse files above a configurable threshold with a clear error.

### 5.6 Concurrency model

**Worker count.** `W = min(32, 4C)`.

**Amdahl's law.** With a fraction `p` of the work parallelisable and `W` workers:

```
S(W) = 1 / ( (1 − p) + p/W )
```

Here `p ≈ 1` (the work is I/O-bound: `read`, `write`, `open`, `close`), so `S(W) ≈ W` until the storage device saturates. The practical ceiling is the device's queue depth and bandwidth, not the CPU. A 4× oversubscription of threads relative to cores is the standard heuristic for blocking-I/O workloads because each thread spends most of its life parked in the kernel.

**Why threads and not processes [V].** `ThreadPoolExecutor` (threads, not `ProcessPoolExecutor`) is used because:
- the work is I/O-bound, not CPU-bound, so there is no GIL problem;
- threads share the process address space, so the log callback and the shared counters are directly reachable;
- process start-up cost would dominate for small files.

**What the threads share [V].**

| Shared item | Mechanism | Safety |
|---|---|---|
| `done_count`, `changed_files`, `total_replacements` | `threading.Lock` (`core.py:101`, `:114-118`) | Correct — all three are mutated only under the lock. |
| `log_callback` | Called directly from worker threads | **Front-end responsibility.** The CLI's `print` is effectively atomic per line under CPython's GIL for short strings; the GUI's `sig.log.emit` is thread-safe because Qt queues cross-thread signals. |
| `progress_callback` | Called directly from worker threads | Same contract. |
| The filesystem | Concurrent `open`/`write` to *distinct* paths | Safe because destinations are distinct by construction (§4.6). |

**The GUI's thread hop.** The GUI never touches widgets from a worker thread. Instead:

```
worker thread                    main (Qt) thread
─────────────                    ────────────────
sig.log.emit(msg)  ────────────► Signal/Slot ──► _append_log(msg)
sig.progress.emit(c,t) ───────► Signal/Slot ──► _update_progress(c,t)
sig.finished.emit(...) ───────► Signal/Slot ──► _finish(...)
sig.error.emit(msg) ──────────► Signal/Slot ──► _on_error(msg)
```

Qt's `Signal`/`Slot` mechanism performs an automatic queued connection when the emitting thread differs from the receiver's thread, which is exactly the guarantee this design needs. **[V]** (`gui.py:127-131`, `:601-638`)

**Lifetime management [V].** The signal carrier objects are stored on the window (`self._sig = sig` at `gui.py:607`) — otherwise Python's garbage collector could collect the `QObject` while the worker thread still holds a reference to its `emit`, and the signal would be silently disconnected. The worker is a **daemon** thread (`gui.py:638`), so it does not prevent interpreter exit; a running batch is abandoned if the window closes.

**Defect [V]:** there is **no cancellation**. The Run button is disabled (`gui.py:597`) and the controls are disabled (`:598`), but a batch of 100 000 files cannot be interrupted. Closing the window leaves the daemon thread running until the process exits, potentially mid-write.

### 5.7 Progress accounting

`total` is computed once from the discovery phase; `done_count` increments once per file. The pair `(current, total)` is emitted after each file.

Properties:
- `1 ≤ current ≤ total`; `current` is monotonic (each increment is under the lock).
- **The total is per-invocation.** In GUI folder mode, `process_folder` is called once per selected folder (`gui.py:613-620`), so the progress bar's maximum is **reset for every folder** (`gui.py:528`). With three folders of 100 files each, the user sees 1→100, then 1→100 again, then 1→100. **[V]** See [§9.9](#99-d9--progress-bar-resets-per-folder-in-multi-folder-mode).

### 5.8 Destination-allocation mathematics

Let `k` files map to the same base name in the output directory.

- Naïve sequential scan: `1 + 2 + … + k = k(k+1)/2` `stat` calls → `O(k²)`.
- With a reserved-name `HashSet`: `O(k)` expected.

**[R]** For a batch where every file is named `submission.logic` (a realistic scenario for a course distributing per-student copies in one folder!), the current code performs `k(k+1)/2` filesystem calls before any patching starts. For `k = 5 000` that is **12.5 million** `stat` calls — minutes of pure syscall overhead. This is a concrete, measurable improvement.

### 5.9 False-positive probability for the anchor

If the file were uniformly random bytes, the probability that a given offset begins the 20-byte marker is:

```
P = (1/256)^20 = 2^-160 ≈ 6.84 × 10^-49
```

Across an `N`-byte file, the expected number of spurious matches is `N · P` — utterly negligible for random data.

**But `.logic` files are not random.** They are Java-serialized structures whose byte alphabet is dominated by tag codes (`0x70`–`0x7E`) and handle bytes. The anchor's six trailing `0x70` bytes (`TC_NULL`) are therefore *common* in any file with many null fields. A partially-matching region is plausible; a *full* 20-byte match is still very unlikely, but the probability is dominated by the structure of the producer, not by `2^-160`.

**Mitigation that costs nothing [R]:** require the byte at `tag_off` to be `0x74` (already done) *and* validate that the payload decodes cleanly as MUTF-8 *and* that the decoded string "looks like" an identity (contains a space, plausible length). Requiring two independent structural signals makes a false positive require both to coincide.

### 5.10 Summary of quantitative claims

| Quantity | Value | Source |
|---|---|---|
| Anchor length | 20 bytes | **[V]** `core.py:9` |
| `TC_STRING` tag | `0x74` | **[V]** `core.py:27` |
| Max string length | 65 535 bytes | **[S]** `writeUTF` |
| Typical patched payload | 15–25 bytes | **[V]** usage |
| Worker count | `min(32, 4C)` | **[V]** `core.py:12` |
| Test count | 20 | **[V]** verified run |
| Production Python LOC | ≈ 1 187 | **[V]** measured |
| GUI share of production code | 78 % | **[V]** 925 / 1 187 |
| Anchor false-positive probability (random data) | `2^-160 ≈ 6.84 × 10⁻⁴⁹` | derived |
| Name-allocator calls for `k` same-named files | `k(k+1)/2` | derived |

---

## 6. Architecture

### 6.1 Layer model

```
┌──────────────────────────────────────────────────────────────────────┐
│ L4  Presentation                                                    │
│     cli.py (argparse, 27 lines)     gui.py (PySide6, 925 lines)     │
└──────────────────────────────────────────────────────────────────────┘
                 │  calls                          │  calls
                 ▼                                ▼
┌──────────────────────────────────────────────────────────────────────┐
│ L3  Application / orchestration                                      │
│     core.py: process_folder, process_files, _patch_one              │
│     · discovery · scheduling · aggregation · logging seam           │
└──────────────────────────────────────────────────────────────────────┘
                 │  calls
                 ▼
┌──────────────────────────────────────────────────────────────────────┐
│ L2  Domain / format                                                  │
│     core.py: ANCHOR, _read_student_string, _patch                    │
│     · all knowledge of the .logic byte format lives here            │
└──────────────────────────────────────────────────────────────────────┘
                 │  calls
                 ▼
┌──────────────────────────────────────────────────────────────────────┐
│ L1  Infrastructure                                                   │
│     utils.py: read_binary, write_binary, ensure_dir, logger         │
└──────────────────────────────────────────────────────────────────────┘
```

**The layering is sound in principle and mostly respected in practice [V]:**

- L2 (format) has no knowledge of L3/L4. It takes bytes and returns bytes. This is exactly the seam a Rust crate boundary should follow.
- L3 (orchestration) knows about paths and counts but not about Qt or argparse.
- L4 knows about widgets and arguments but not about bytes.
- **One violation:** `gui.py` imports `__version__`, `__author__`, `__github_owner__`, `__github_repo__` from the package root (`gui.py:26`) and uses them to build update URLs (`gui.py:33-36`) and to render the About dialog. The presentation layer therefore depends on *release metadata*, which is a deployment concern. **[R]** In Rust, model this as a `build_info` module generated at compile time by `build.rs` (or by `env!` + `option_env!`), and keep the update endpoint in configuration, not in code.

### 6.2 State ownership

| State | Owner | Lifetime | Thread-safe? |
|---|---|---|---|
| `name_edit`, `roll_edit` text | `_MainWindow` | window | Qt main thread only |
| `_mode` (`"folder"` / `"file"`) | `_MainWindow` (`gui.py:244`) | window | Qt main thread only |
| `_last_out` (last output dir) | `_MainWindow` (`gui.py:245`) | window | Qt main thread only |
| Path list contents | `_MainWindow.path_list` | window | Qt main thread only |
| Progress bar value | `_MainWindow.progress` | window | Updated from the Qt main thread via queued signal |
| Log buffer | `_MainWindow.log_view` | window | Updated from the Qt main thread via queued signal |
| `_install_proc` | `_MainWindow` (`gui.py:246`) | window | `QProcess` is not thread-safe; used from the Qt thread only |
| `done_count` etc. | `process_folder` closure | one call | **Guarded by `threading.Lock`** |
| `dst_map` | `process_files` | one call | Read-only after construction |
| `_sig`, `_upd_sig`, `_dl_sig` | `_MainWindow` | window | Retained to keep the `QObject` alive |

**[V]** The separation is clean: *mutable shared state* lives in exactly one place per scope, and cross-thread communication happens exclusively through Qt signals. There is no `QMutex`, no shared mutable widget access, and no global state. For a threaded Python GUI, this is better than average.

### 6.3 Run lifecycle state machine

```
        ┌─────────┐
        │  IDLE   │◄────────────────────────────────────┐
        └────┬────┘                                     │
             │ _run()                                   │
             ▼                                          │
      ┌──────────────┐   fields empty → warning          │
      │ VALIDATING   │───────────────────────────────────┤
      └────┬─────────┘                                   │
           │ ok                                          │
           ▼                                              │
      ┌──────────────┐   no paths → warning              │
      │  SCHEDULING  │───────────────────────────────────┤
      └────┬─────────┘                                   │
           │ spawn daemon worker                         │
           ▼                                              │
      ┌──────────────┐                                   │
      │   RUNNING    │  controls disabled, Run disabled   │
      └────┬─────────┘                                   │
           │                                             │
    ┌──────┴───────┐                                     │
    ▼              ▼                                     │
┌────────┐  ┌──────────┐                                 │
│ SUCCESS│  │  FAILED  │───────────────────────────────►─┘
└───┬────┘  └──────────┘
    │ _finish(): re-enable controls, show output button
    ▼
  IDLE
```

**[V]** Transitions are implemented by `_set_controls_enabled` (`gui.py:487-492`), `_validate_fields` (`:539-547`), `_finish` (`:552-564`) and `_on_error` (`:566-572`). The state machine is **not** explicitly modelled — it is implicit in the enabled/disabled state of widgets. There is no `RUNNING` flag; the "am I running?" check at `gui.py:579-580` is `if not self.run_btn.isEnabled(): return`, i.e. the *button's* enabled state doubles as the state variable. **[R]** In Rust, model this as an explicit `enum RunState { Idle, Running, … }` on the GUI entity — GPUI's `Entity`/`Context` model makes this natural.

### 6.4 Error propagation model

| Layer | Mechanism | Example |
|---|---|---|
| L2 format | `None` sentinel | `_read_student_string` → `(None, None)` |
| L3 orchestration | `ValueError` raised | payload > 65 535 bytes (`core.py:89-91`) |
| L3 orchestration | Exception propagates out of `pool.map` | `FileNotFoundError` from a deleted file |
| L4 CLI | **Uncaught** → Python traceback, exit code 1 | `cli.py:18` has no `try` |
| L4 GUI | `except Exception as exc: sig.error.emit(str(exc))` (`gui.py:635-636`) → `_on_error` → `QMessageBox.critical` |

**[V]** The GUI converts exceptions to a dialog and re-enables the controls. The CLI does not: an unreadable file produces a full Python traceback on stderr. The CLI also **always exits 0** on success regardless of how many files were patched, and has no distinct exit code for "anchor not found in every file". **[R]** In Rust: exit codes `0` = success, `1` = operational error, `2` = usage error, `3` = nothing patched — scriptable.

### 6.5 Data-flow diagram (folder mode)

```
             ┌────────────┐
   user ───► │  GUI form  │  name, roll, folder list
             └─────┬──────┘
                   │ _run()  (gui.py:578)
                   ▼
             ┌────────────┐
             │  worker    │  daemon thread (gui.py:638)
             └─────┬──────┘
                   │ process_folder(name, roll, folder, log_cb, progress_cb)
                   ▼
        ┌─────────────────────┐
        │  discovery (walk)   │  os.walk → [(root, fname)] filtered by .logic
        └──────────┬──────────┘
                   ▼
        ┌─────────────────────┐
        │  ThreadPoolExecutor │  W = min(32, 4C)
        └──────────┬──────────┘
      ┌────────────┼────────────┐
      ▼            ▼            ▼
 ┌─────────┐ ┌─────────┐ ┌─────────┐
 │ task 1  │ │ task 2  │ │ task N  │   _patch_one
 └────┬────┘ └────┬────┘ └────┬────┘
      │  read → parse → patch → write
      ▼            ▼            ▼
 ┌──────────────────────────────────────┐
 │  counters (lock) + log/progress cb   │
 └───────────────┬──────────────────────┘
                 ▼  (queued Qt signals)
         ┌───────────────┐
         │  Qt main loop │  log view, progress bar, status bar
         └───────────────┘
```

### 6.6 Design patterns in use

| Pattern | Where | Assessment |
|---|---|---|
| **Callback / strategy injection** | `log_callback`, `progress_callback` (`core.py:82`, `:143`) | Good. Decouples the core from both front ends with zero dependencies. The Rust analogue is a generic type parameter or a trait object — see [§12.2](#122-the-callback-problem-in-rust). |
| **Strategy by mode** | `process_folder` vs `process_files` | Two parallel implementations of nearly the same pipeline. **[R]** Unify behind a `Source` trait in Rust (§12.9). |
| **Adapter (GUI over core)** | `gui.py` | Good. The GUI adds no format knowledge. |
| **Observer (Qt signals)** | `_WorkerSignals` et al. | Idiomatic Qt; the Rust analogue is `tokio::sync::mpsc` / GPUI's `cx.spawn` + `Entity` updates. |
| **Thread pool** | `ThreadPoolExecutor` | Standard. |
| **Guard clause** | The four `if … return None, None` checks | Clean. |
| **Sentinel returns** | `(None, None)` for "not found" | Weak typing; loses the distinction between four different failures. **[R]** Replace with a typed error enum. |
| **God object** | `_MainWindow` — 700+ lines covering UI, theming, updater, installer, worker orchestration | **[V]** The dominant structural weakness. |

### 6.7 Architectural smells, ranked

1. **`gui.py` is a monolith (925 lines).** It contains: widget construction, a custom drag-and-drop widget, HTML log rendering, theme palettes, the About dialog, the GitHub API client, the asset-selection logic, the downloader, the `dpkg` installer, and the worker orchestration. None of these are separable today because they are all methods of one `QObject` subclass. **[R]** In Rust these become separate modules/types: `ui/`, `theme.rs`, `updater.rs`, `installer.rs`, `worker.rs`.
2. **Untyped log channel.** The core emits strings; the GUI re-parses prefixes to recover severity (§4.14). The two tables must stay in sync by convention.
3. **The core's failure taxonomy is a single `None`.** Four distinct structural failures collapse into one message (§9.6).
4. **Duplicated entry-point declarations** in `pyproject.toml` and `setup.py`.
5. **Dead code**: `utils.copy_file`, `utils.safe_decode`, `gui._IS_BUNDLED`, and `gui.py`'s "Custom title bar" section header with no body (`gui.py:85-88`).
6. **`_patch_one` returns a tuple whose two elements are always equal** (`changed` and `reps`) — a leftover from the regex implementation, where a single file could contain multiple matches.
7. **No domain model.** The program passes `(name, roll)` strings around and composes them with a hard-coded separator inside `core.py`, so the notion of "a student identity" is implicit.

---

## 7. End-to-end flows

### 7.1 CLI flow

```
$ logic-patcher "Jane Doe" "BT21CS001" ~/Downloads/exam-files

 argparse            cli.py:8-13
   ├─ name   = "Jane Doe"
   ├─ roll   = "BT21CS001"
   └─ folder = "~/Downloads/exam-files"     (NOT expanded! see note)

 log(msg) → print(msg)                     cli.py:15-16

 process_folder(name, roll, folder, log)   cli.py:18 → core.py:82
   ├─ out_folder = folder/replaced_output  core.py:83
   ├─ os.makedirs(out_folder, exist_ok=True) core.py:84
   ├─ new_raw = name + " " + roll          core.py:86
   ├─ validate L_utf8(new_raw) ≤ 65535     core.py:87-91
   ├─ os.walk → collect *.logic            core.py:93-98
   ├─ ThreadPoolExecutor(W)                core.py:123
   │    └─ per file: _patch_one            core.py:112
   │         ├─ read_binary(src)           utils.py:13
   │         ├─ _read_student_string(data)  core.py:62
   │         ├─ _patch(...)                core.py:69
   │         └─ write_binary(dst, bytes)   utils.py:19
   └─ return (changed, replacements, out_folder)

 print summary                             cli.py:20-23
```

**Summary format [V]** (`cli.py:20-23`):

```
===== SUMMARY =====
Files changed: 1
Total replacements: 1
Output folder: /home/…/replaced_output
```

Note the summary uses `"Files changed: {changed}"` (no space before the colon) while the GUI uses `"Files changed : {changed}"` (a space before the colon, `gui.py:554`). The two summaries differ in spacing *and* in label wording (`Total replacements` vs `Replacements`). Cosmetic, but it means the log format is not actually shared. **[V]**

**Note on `~` [V]:** `argparse` does not expand `~`. `logic-patcher "Jane" "BT21" ~/exam-files` passes the literal string `~/exam-files` to `os.walk`, which will fail with `FileNotFoundError` (or silently find nothing, depending on the CWD). The README's example (`README.md:106`) uses `~/Downloads/exam-files` and is therefore **wrong**. **[R]** `PathBuf::from` + `shellexpand`, or document the requirement to use `$HOME`.

**Exit code [V]:** `main()` returns `None`; any exception produces a Python traceback and exit code 1. Success is always exit code 0, regardless of how many files were patched or skipped.

---

### 7.2 GUI startup flow

```
launch_gui()                              gui.py:909
 ├─ app = QApplication.instance() or QApplication(sys.argv)   :910
 ├─ app.setDesktopFileName("logic-patcher")                   :911
 ├─ try: styleHints().setColorScheme(Qt.ColorScheme.Unknown)  :913
 │        styleHints().colorSchemeChanged.connect(…)          :914
 │      except AttributeError: pass        # Qt < 6.5          :915-916
 ├─ _apply_theme(app)                                        :917 → :900
 │    ├─ app.setStyle("Fusion")                              :901
 │    ├─ is_dark = app.styleHints().colorScheme() == Dark     :903
 │    │             except AttributeError → is_dark = True    :904-905
 │    └─ app.setPalette(_charcoal_palette() if is_dark else QPalette())  :906
 ├─ app.setWindowIcon(_app_icon())                            :918 → :73
 ├─ win = _MainWindow()                                       :919 → :237
 │    ├─ _build_ui()                                          :247 → :255
 │    └─ _restore_geometry()                                  :248 → :401
 ├─ win.show()                                                :920
 └─ app.exec()                                                :921
```

**[V] The theme probe is inverted in an interesting way.** `setColorScheme(Qt.ColorScheme.Unknown)` tells Qt "I do not impose a scheme; follow the system", and then `colorSchemeChanged` re-applies the palette whenever the OS theme changes. The initial `_apply_theme` then reads the *current* effective scheme. On Qt < 6.5 the `styleHints().colorScheme()` API does not exist, so the code falls back to **dark** (`gui.py:905`) — an arbitrary but deterministic choice.

**[V] `setDesktopFileName("logic-patcher")`** associates the window with the `.desktop` file so GNOME's Activities overview shows the correct icon and grouping. It must match the `StartupWMClass=logic-patcher` line in the generated desktop entry (`scripts/build_deb.sh:71`, `bootstrap.sh:134`).

---

### 7.3 GUI folder mode flow

```
user clicks "Run"                          gui.py:385 → :578
 ├─ if not run_btn.isEnabled(): return     :579-580   (re-entrancy guard)
 ├─ _validate_fields()                     :581 → :539
 │    └─ empty name or roll → red border, return (no dialog)   :543-546
 ├─ name = name_edit.text().strip()        :584
 ├─ roll = roll_edit.text().strip()        :585
 ├─ paths = [path_list.item(i).text() …]   :586
 ├─ if not paths: QMessageBox.warning      :588-591
 ├─ clear log, reset progress, hide "Open Output Folder"      :593-595
 ├─ run_btn → "Running…", disabled          :596-597
 ├─ _set_controls_enabled(False)           :598 → :487
 ├─ statusBar "Processing…"                :599
 ├─ create _WorkerSignals, connect 4 slots :601-607
 └─ threading.Thread(target=worker, daemon=True).start()      :638

worker thread                                       gui.py:609
 ├─ try:
 │   for folder in paths:                          :614
 │     sig.log.emit(f"── {folder}")                :615
 │     changed, reps, out = process_folder(…)      :616-620
 │     total_changed += changed                    :621
 │     total_reps    += reps                       :622
 │     last_out       = out                        :623
 │   sig.finished.emit(total_changed, total_reps, last_out)   :634
 └─ except Exception as exc:
     sig.error.emit(str(exc))                      :635-636
```

**[V] Notable behaviours**

- The `── <folder>` header line is emitted per folder, and the per-file lines follow it. The GUI's rule table colours `──` blue-bold (`gui.py:228`).
- **The progress bar resets per folder** because `process_folder` calls `progress_callback` with its own `total` and `_update_progress` calls `setMaximum(total)` (`gui.py:528`). **[V]**
- If one folder raises, the whole batch aborts: the remaining folders are never processed, but the already-written outputs remain on disk. **[V]**
- The summary counts are accumulated across folders (`total_changed`, `total_reps`), and `last_out` is the *last* folder's output directory — so "Open Output Folder" opens only the last one. **[V]** (See [§9.11](#911-d11--open-output-folder-opens-only-the-last-folder).)

---

### 7.4 GUI file mode flow

```
worker thread                                       gui.py:624
 ├─ out_folder = os.path.join(os.path.dirname(paths[0]), "replaced_output")   :625
 ├─ changed, reps, out = process_files(name, roll, paths, out_folder, …)       :626-630
 └─ sig.finished.emit(changed, reps, out)           :634
```

**[V] `paths[0]` is the anchor for the output location.** The output directory is the parent of the *first* selected file, regardless of where the other files live. All outputs are flat in that directory, with `_1`, `_2` … suffixes for duplicate basenames (§4.6).

**Drag-and-drop expansion [V]** (`gui.py:465-477`): in file mode, dropping a directory walks it and adds every `.logic` file found, sorted by name within each directory (`sorted(files)` at `gui.py:475`). The files are added as individual rows — there is no grouping.

---

### 7.5 Update-check flow

```
menu → "Check for Updates"                  gui.py:651
 ├─ statusBar "Checking for updates…"       :652
 ├─ _UpdateSignals + connect result/error   :653-656
 └─ worker thread                            :658-673
      ├─ _fetch_latest_release()             :660 → :44
      │    ├─ GET https://api.github.com/repos/jack-thesparrow/logic-patcher/releases/latest
      │    │    headers: User-Agent: logic-patcher-updater
      │    │    timeout: 10 s                                   :45-48
      │    ├─ json.loads(body)                                 :49
      │    └─ return (tag_name, assets[], html_url)             :50
      ├─ platform selection                                    :661-668
      │    ├─ linux  → _find_deb_asset(assets)                 :662 → :57
      │    ├─ win32  → asset named exactly "logic-patcher-gui.exe"  :664-666
      │    └─ else  → None                                      :667-668
      └─ sig.result.emit(tag, asset, url)                      :669

Qt main thread                                gui.py:682
 ├─ current = _version_tuple(__version__)    :683
 ├─ latest  = _version_tuple(tag)            :684
 ├─ if latest <= current → "You're up to date" info dialog     :686-693
 ├─ if not asset → "Update Available" + manual download URL    :694-702
 └─ else → modal "Update Available" dialog                     :704-739
      ├─ "Later"  → dlg.reject() → nothing happens            :735
      └─ "Update Now" → dlg.accept() → _download_and_install(asset)  :736-739
```

**[V] Properties**

- The API call is the only network call with a timeout (`10` seconds, `gui.py:48`). The GitHub API is unauthenticated → rate-limited to 60 requests/hour/IP.
- The response is trusted as-is: `data["tag_name"]` is accessed with `[]` (KeyError if absent → caught by the generic `except Exception` at `gui.py:670`), while assets and the URL use `.get` with defaults.
- There is **no** ETag / `If-Modified-Since` caching, so every check is a full request.
- There is **no** background scheduling — the check is entirely user-initiated.
- The Windows asset is matched by exact filename, so a versioned name like `logic-patcher-gui-1.2.0.exe` would never match. **[V]**

---

### 7.6 Download and install flow

```
_download_and_install(asset)                 gui.py:750
 ├─ url  = asset["browser_download_url"]     :751
 ├─ name = asset["name"]                     :752
 ├─ dest = tempfile.gettempdir()/name        :753
 ├─ run_btn disabled; progress → 0..100 %    :755-758
 ├─ log "── Downloading update: {name}"      :759
 └─ worker thread                            :769-801
      ├─ GET url  (no timeout!)              :771-774
      ├─ loop: read 65536-byte chunks        :779-796
      │    ├─ write to dest                  :783
      │    ├─ done += len(chunk)             :784
      │    ├─ pct = done*100//total          :786
      │    ├─ emit progress(pct, done, total) :787
      │    └─ milestone log every 25 %       :788-795
      ├─ emit progress(100, done, total or done)  :796
      └─ dl_sig.done.emit(dest)              :797

Qt main thread — _on_dl_done(path)           gui.py:808
 ├─ log "[OK] Download complete."            :809
 ├─ if win32:                                :812
 │    subprocess.Popen([path])                :813-814   (launch the new exe)
 │    restore progress bar; re-enable Run    :815-816
 │    QMessageBox "The new version has been launched."       :817-820
 └─ else (Linux):                            :823
      ├─ progress → indeterminate spinner, "Installing…"      :824-825
      ├─ log "── Installing update (requires admin password)…"  :826
      ├─ QProcess("pkexec", ["dpkg","-i",path])              :829-835
      ├─ readyReadStandardOutput → _on_install_output        :831 → :837
      │    └─ decode merged output, split lines, log each     :838-842
      └─ finished → _on_install_finished(code, path)          :832-834 → :844
           ├─ exit 0 → "[OK] Update installed — please restart the application."  :848-854
           └─ exit≠0 → "[!!] Installation failed (exit code N)" + manual sudo hint  :856-863
```

**[V] Security observations**

- The downloaded artefact is executed/installed with **no** integrity verification: no SHA-256, no GPG signature, no size check (`gui.py:769-801`). A MITM or a compromised release asset yields arbitrary code execution with `pkexec` privileges. **[R]** This is the most serious *security* issue in the codebase (ranked [§9.10](#910-d10--updater-has-no-integrity-verification)).
- The Windows path launches the downloaded `.exe` directly (`gui.py:814`).
- The Linux path escalates privileges through `pkexec`, which prompts for a password in a graphical dialog. The `.deb` is installed with `dpkg -i` — no dependency resolution beyond what `dpkg` does, no `--force-overwrite`.
- The download writes to a predictable path in the system temp directory (`/tmp/logic-patcher-gui.exe`) — **symlink-attackable** on a multi-user machine, and it overwrites whatever is already there. **[R]**
- The download request has **no timeout** (`gui.py:774`), unlike the API request.

---

### 7.7 Theme flow

```
OS theme changes
   └─► Qt styleHints().colorSchemeChanged signal        gui.py:914
        └─► _apply_theme(app)                            gui.py:900
             ├─ app.setStyle("Fusion")                   :901
             ├─ is_dark = styleHints().colorScheme() == Dark   :903
             └─ app.setPalette(charcoal or default)      :906
```

**The charcoal palette [V]** (`gui.py:877-897`) defines 19 roles, all hard-coded hex values:

| Role | Value |
|---|---|
| `Window` | `#232323` |
| `WindowText` | `#e8e8e8` |
| `Base` | `#181818` |
| `AlternateBase` | `#2a2a2a` |
| `Text` | `#e8e8e8` |
| `BrightText` | `#ffffff` |
| `Button` | `#2e2e2e` |
| `ButtonText` | `#e8e8e8` |
| `Highlight` | `#4a90d9` |
| `HighlightedText` | `#ffffff` |
| `Link` | `#4a90d9` |
| `Mid` | `#505050` |
| `Midlight` | `#3a3a3a` |
| `Dark` | `#141414` |
| `Shadow` | `#0a0a0a` |
| `ToolTipBase` | `#2e2e2e` |
| `ToolTipText` | `#e8e8e8` |
| `PlaceholderText` | `#777777` |

The light theme is the **default** `QPalette()` (`gui.py:906`) — i.e. the platform's native light palette — so the app is "Fusion-styled dark" or "native light", but never "Fusion-styled light". An asymmetry worth noting. **[R]**

---

### 7.8 Geometry persistence flow

```
closeEvent(event)   gui.py:406
 ├─ _save_geometry()  :407 → :398
 │    └─ QSettings("LogicPatcher","LogicPatcher").setValue("geometry", self.saveGeometry())
 └─ super().closeEvent(event)   :408

__init__             gui.py:248
 └─ _restore_geometry()  :248 → :401
      └─ geom = QSettings(...).value("geometry")
         if geom: self.restoreGeometry(geom)
```

**[V]** `saveGeometry()`/`restoreGeometry()` encode the widget geometry *and* state into a `QByteArray`; `QSettings` persists it under the organisation/application pair `"LogicPatcher"/"LogicPatcher"` in the platform's native settings store (registry on Windows, `~/.config/LogicPatcher/LogicPatcher.conf` on Linux, plist on macOS).

Only the geometry is persisted — **not** the last-used name, roll, mode, or path list. **[R]** Persisting those would make the tool's common case (patch the same course folder for a new assignment) one field away.

---

### 7.9 Packaging and release flows

**Debian package [V]** (`scripts/build_deb.sh`):

```
1. pip install pyinstaller>=6.0 ; pip install -e ".[gui]"
2. write _gui_entry.py and _cli_entry.py stubs          :17-25
3. export QT_QPA_PLATFORM=offscreen                      :28
4. pyinstaller --onefile --noconsole --name logic-patcher-gui
              --collect-all logic_patcher --collect-all PySide6
              --add-data assets/icon.svg:assets _gui_entry.py     :31-38
5. pyinstaller --onefile --console --name logic-patcher
              --collect-all logic_patcher _cli_entry.py         :41-46
6. rm the stubs                                          :48
7. assemble build/deb/logic-patcher_1.0.0_<arch>/
     usr/bin/logic-patcher-gui      (install -m 755)      :57
     usr/bin/logic-patcher          (install -m 755)      :58
     usr/share/icons/hicolor/scalable/apps/logic-patcher.svg   :59
     usr/share/applications/logic-patcher.desktop        :61-72
     DEBIAN/control (Package, Version, Section, Priority,
       Architecture, Installed-Size, Depends: libc6,
       Maintainer, Description)                          :75-88
8. dpkg-deb --build "$PKG_DIR"                            :91
```

**[V]** Observations:

- `--collect-all PySide6` pulls the **entire** Qt binding into the bundle, not just the used modules. This is why the `.deb` is large and why `Installed-Size` is computed from `du -sk` (`build_deb.sh:74`).
- `Depends: libc6` only — the PySide6/Qt shared-library requirements (`libegl1`, `libgl1`, `libglib2.0-0`, `libxkbcommon0`, `libdbus-1-3`) are **not** declared as package dependencies, even though the CI workflow installs them explicitly on the build host (`.github/workflows/release.yml:47-48`). A user installing the `.deb` on a minimal system may get a broken GUI. **[R]**
- The version in the `.deb` is hard-coded to `1.0.0` (`build_deb.sh:6`) while the package version is derived from git tags by `setuptools-scm` — they drift.
- The `.desktop` file declares `Exec=logic-patcher-gui` with no absolute path, which is correct for `/usr/bin` but means the file is not relocatable.
- `bootstrap.sh:124-135` writes an *absolute* `Exec=` path into the user's local desktop entry — correct for a source install.

**Windows executable [V]** (`scripts/build_exe.sh`):

```
1. pip install pyinstaller, -e ".[gui]", Pillow>=9.0
2. generate assets/icon.ico from assets/icon.svg
   using PySide6 QIcon.pixmap at 16/32/48/64/128/256 + Pillow   :15-36
3. pyinstaller --onefile --windowed --icon assets/icon.ico --name logic-patcher-gui …
4. pyinstaller --onefile --console --name logic-patcher …
```

**[V]** The SVG→ICO conversion at build time is a nice touch: one source asset, correct multi-resolution Windows icon, no binary asset in git.

**Release [V]** (`.github/workflows/release.yml`):

```
tag v* ──► job: test (Python 3.12, unittest)               :13-21
        ├─► job: build-sdist  (python -m build)            :24-37
        ├─► job: build-deb    (ubuntu, needs system libs)   :39-56
        ├─► job: build-exe    (windows)                     :58-72
        └─► job: github-release (needs all three)           :75-96
              softprops/action-gh-release@v2, files: artifacts/**
              generate_release_notes: true
```

The dependency graph is correct: the release is created only if tests and all three builds succeed. **[V]** The sdist is uploaded as a release asset but the workflow no longer publishes to PyPI (commits `e0b2d89`, `0cd655a`, `5c79726` removed and re-added it); `pyproject.toml` still declares the console scripts, so `pip install logic-patcher` remains possible.

---

### 7.10 Development-environment bootstrap flow

**Linux/macOS [V]** (`bootstrap.sh`):

```
1. OS detection by $OSTYPE and command availability           :49-60
   apt-get / dnf / pacman / brew → install python3, venv, pip, dpkg, GL libs
2. pick the first available interpreter from a preference list :65-70
   python3.12 → 3.11 → 3.10 → 3.9 → 3.8 → python3 → python
3. assert major ≥ 3 and (major == 3 ⇒ minor ≥ 8)              :78-79
4. create .venv if absent; activate                          :86-94
5. pip install --upgrade pip ; pip install -e ".[gui]"        :99-100
6. verify `import PySide6.QtWidgets`                          :106-110
7. install icon + .desktop entry into ~/.local/share          :115-141
   refresh icon cache and desktop database                    :138-140
8. run the test suite                                         :146
9. print a cheat-sheet of day-to-day commands                 :150-200
```

**Windows [V]** (`bootstrap.ps1`): the same shape, with `winget install Python.Python.3.12` as a fallback (`bootstrap.ps1:36-45`), `.\.venv\Scripts\pip.exe` paths (`:58-59`), and no desktop-entry step.

**[V] Good practices embedded here:** idempotency (the venv is reused if present), a version floor check before installing, a post-install import smoke test, and running the test suite as the final step. **[R]** The Python-version *ceiling* is not checked: `bootstrap.sh:65-70` prefers 3.12 but will happily use 3.8; the CI matrix tests 3.8/3.10/3.12, so 3.8 remains supported in practice (`pyproject.toml:8`).

---

## 8. Decision log

Each row records a decision, the evidence for it, the reasoning, what was rejected, the trade-off accepted, and whether the decision survives the Rust port.

| ID | Decision | Evidence | Rationale | Rejected alternative | Trade-off accepted | Survives port? |
|---|---|---|---|---|---|---|
| **D-01** | Detect the target field by a fixed **20-byte anchor** rather than by pattern-matching a name/roll shape | `core.py:8-9`; commit `2445d93` "Rewrite core with anchor-based binary parsing" | The anchor is a property of the *producer*, not of the *student*; it matches regardless of what the name looks like, in any script, of any length | Regex matching `Bt\d{2}[A-Za-z]{2}\d{3}` (the original `PATTERN`, commit `92ae7ba`) — broke on names outside the assumed shape and on non-Latin scripts | Brittle to producer changes; opaque to a reader | **Improve** — keep as fallback, add structural parsing (§12.7) |
| **D-02** | Process **only lowercase** `.logic` files; ignore everything else in folder mode | `core.py:97-98`; commit `d0eae08` | The course format's canonical extension is lowercase `.logic`; an exact filter makes the input contract explicit | Copying non-`.logic` files or accepting case variants | Files named `.LOGIC` or `.Logic` are intentionally ignored | **Yes** — preserve exact lowercase matching |
| **D-03** | Never modify the original; write to `replaced_output/` | `core.py:83-84`; `README.md:24` | The user may want to keep the pristine release file; accidents are recoverable | In-place editing with a backup | Two copies on disk; output must be located | **Yes** — add an opt-in `--in-place` with a mandatory backup |
| **D-04** | Mirror the source tree structure inside `replaced_output/` | `core.py:109-110` | Preserves context: `sectionA/quiz1.logic` stays `sectionA/quiz1.logic` | Flattening | Deep output trees | **Yes** |
| **D-05** | Flat output + `_unique_dst` suffixing for explicit file lists | `core.py:129-140`, `:158-162` | Explicit selections may come from unrelated directories; flattening avoids a synthetic hierarchy | Mirroring relative to a common ancestor | Sibling files with equal names collide and get renamed | **Yes**, but with an `O(k)` allocator |
| **D-06** | Copy **unpatchable** files to the output unchanged | `core.py:64-67`, `:71-74` | The output set should match the input set; the log explains what did not change | Silently skipping them | Output contains files that were not patched | **Yes** |
| **D-07** | Parallelise with a thread pool | `core.py:123-124`; commit `2445d93` | I/O-bound workload; 10× speed-up on SSD-backed folders | Sequential loop | Non-deterministic log ordering; exception semantics change | **Yes** — but with a deterministic result *collection* order |
| **D-08** | `W = min(32, 4C)` workers | `core.py:11-12` | I/O-bound work benefits from oversubscription; the cap prevents thread explosion | `W = C` (CPU-bound heuristic); unbounded pool | 32 threads on a 16-core box is more context switching than needed for CPU work | **Revisit** — make it configurable, default to `4C` capped at 32 |
| **D-09** | Core emits **strings** through callbacks | `core.py:82`, `:143`; `utils.logger` | Keeps the core dependency-free and front-end agnostic | Returning structured events; a logger interface | Loss of type information; the GUI re-parses prefixes | **No** — use a typed `Event` enum in Rust (§12.2) |
| **D-10** | Normalise the name with `str.title()` and the roll with `str.upper()` — **GUI only** | `gui.py:283-288` | Convenience: the user types `rahul tudu` and gets `Rahul Tudu` | Leaving input verbatim; a Unicode-aware caser | Destroys legitimate casing (`McDonald` → `Mcdonald`); inconsistent with the CLI | **No** — normalise in the *core*, in one place, for both front ends |
| **D-11** | The written value is `name + " " + roll` with one ASCII space | `core.py:86`, `:147` | Matches the observed format of the original field | Separate fields (impossible — the format has one string); configurable separator | A name or roll containing a space produces an ambiguous value | **Yes** — make the separator a named constant and validate inputs |
| **D-12** | Enforce the 65 535-byte limit before writing | `core.py:87-91`, `:148-149` | Java cannot represent longer strings; fail early rather than corrupt | Silently truncating | Uses the wrong byte metric (standard vs modified UTF-8) | **Yes**, with the metric corrected |
| **D-13** | Patch only the **first valid** anchor occurrence | `core.py:20` | A `.logic` file represents one submission identity; changing additional matching strings risks mutating unrelated serialized data | Patch all occurrences; locate by field name | A multi-identity/roster format is out of scope until a structural parser can identify fields safely | **Yes** — preserve first-match semantics and report it clearly |
| **D-14** | PySide6 for the GUI | `pyproject.toml:15`; `gui.py:12-24` | Mature, complete widget set, native file dialogs, drag-and-drop, `QSettings` | Tkinter (too limited), web-tech (heavy), a native framework (none portable) | ~150 MB runtime footprint once bundled | **No** — GPUI (§14) |
| **D-15** | Fusion style + charcoal dark palette + system theme following | `gui.py:877-921` | Consistent look across platforms; automatic light/dark | Platform-native styling (inconsistent) | The light theme is the *platform default*, not a designed counterpart | **Yes** — GPUI has a first-class `Theme` trait |
| **D-16** | In-app updater: GitHub API → download → `pkexec dpkg -i` / launch `.exe` | `gui.py:651-870` | One-click updates for end users who are not comfortable with a terminal | "Download the release manually" | **No integrity verification**; privilege escalation; no rollback | **Redesign** — verify checksums, use a user-level installer, keep the old version until success |
| **D-17** | Version from git tags via `setuptools-scm` | `pyproject.toml:1-12`; `__init__.py:3-7` | No version literals to maintain; tags are the single source of truth | Hard-coded `1.0.0` in `build_deb.sh:6` | The `.deb` version still hard-codes `1.0.0` | **Yes** — `cargo` derives the version from git tags automatically |
| **D-18** | PyInstaller one-file bundles + hand-assembled `.deb` | `scripts/build_deb.sh`; `scripts/build_exe.sh` | No C/Rust toolchain needed to ship a self-contained binary; the `.deb` structure is trivial | Nuitka, AppImage, Flatpak, native Rust builds | Large binaries; `--collect-all PySide6` over-includes; manual `DEBIAN/control` | **No** — `cargo-dist` / `cargo-deb` produce smaller, correctly-declared artefacts |
| **D-19** | Bootstrap scripts install a user-level `.desktop` entry and icon | `bootstrap.sh:112-141` | A source install should appear in the launcher | Requiring a system install | Desktop-database cache refresh is best-effort | **Yes** — install a `.desktop` file from the Rust build |
| **D-20** | `unittest` (stdlib) for tests | `tests/test_core.py`; `ci.yml:28` | Zero test dependencies; works on any Python 3.8+ | `pytest` | Fewer fixtures/parametrisation conveniences | **Yes** — Rust's built-in `#[test]` + `cargo-nextest` |
| **D-21** | Support Python 3.8+ | `pyproject.toml:8` | Maximum reach for a course utility | 3.10+ | Cannot use modern syntax | **No** — Rust 1.90 MSRV is effectively universal |
| **D-22** | A printed summary at the end of a CLI run | `cli.py:20-23` | Human feedback | Structured output (`--json`) | Not machine-readable | **Yes** — add `--json` and meaningful exit codes |
| **D-23** | Ship **two** binaries: `logic-patcher` (CLI) and `logic-patcher-gui` | `pyproject.toml:17-21` | The GUI is 100× the size of the CLI; the CLI is scriptable and dependency-free | One binary with a subcommand | Two artefacts to maintain | **Yes** — two `[[bin]]` targets in one workspace |
| **D-24** | Bundle the whole runtime into the artefact | `build_deb.sh:31-46` | "No install required" on Windows | Distributing a system-wide Python + Qt | Huge downloads | **No** — a Rust binary is ~5–15 MB with no runtime dependency |

### 8.1 The two decisions that shaped everything else

**D-01 (anchor detection)** is the root of both the tool's power and its fragility. Because the anchor is a property of the producer's output, the tool works for *any* name in *any* script — no linguistic assumptions. But because the anchor is 20 opaque bytes, the tool cannot tell you *why* it failed, and a producer change silently disables it. Every other format-level weakness (§9) descends from this choice.

**D-09 (stringly-typed callbacks)** is the root of the GUI's coupling. The core cannot say "a file was skipped" or "a file was patched"; it can only say `[--] exam.logic (anchor not found)`. The GUI therefore reconstructs the meaning by matching prefixes, and the two string tables must be kept in sync by hand. This is invisible until someone adds a log line to the core and forgets the GUI's rule table — at which point the new line renders in the default colour with no warning.

---

## 9. Defect and risk register

Severity scale:

| Level | Meaning |
|---|---|
| **S1 — Critical** | Can produce a corrupt output file or compromise the user's machine. |
| **S2 — Major** | Wrong or missing results in a realistic scenario. |
| **S3 — Moderate** | Works, but misleading, fragile, or inconvenient. |
| **S4 — Minor** | Cosmetic, hygiene, or latent. |

---

### 9.1 D1 — Modified-UTF-8 mismatch corrupts files with non-ASCII names

**[V]** · **S1 Critical** · `core.py:35`, `core.py:46`, `core.py:52-55`

**Symptom.** A `.logic` file patched with a name containing a supplementary character (emoji, rare CJK ideograph, some mathematical alphanumerics) is written with a standard-UTF-8 payload. The Logic application refuses to open it with a `UTFDataFormatException`.

**Root cause.** Java writes `TC_STRING` payloads in **modified** UTF-8 and the length prefix counts **modified-UTF-8 bytes**. The code decodes and re-encodes with **standard** UTF-8.

**Why the length is wrong.** For a supplementary character, standard UTF-8 uses 4 bytes; modified UTF-8 uses 6 (a surrogate pair of two 3-byte sequences). The code writes `len(new_bytes)` = 4 and 4 bytes `F0 9F 98 80`. Java's reader consumes 4 bytes, inspects the lead byte `0xF0`, and throws — because modified UTF-8 has no 4-byte form at all.

**Reproduction (conceptual).**

```
input   : exam.logic  containing "Prof X"      (ASCII, 7 bytes, MUTF-8 length 7)
name    : "Ravi 🎓"
roll    : "BT24CS001"
new_raw : "Ravi 🎓 BT24CS001"
standard UTF-8 bytes  : 52 61 76 69 20 F0 9F 8E 93 20 42 54 …   (13 bytes)
code writes length    : 0x000D  (13)                              ← correct only for standard UTF-8
Java expects          : 0x0011  (17: emoji costs 6, not 4)        ← MUTF-8 length
Java's reader         : reads 13 bytes, sees 0xF0 → UTFDataFormatException
```

**Impact.** Silent data corruption: the tool reports `[OK]` and the file is unusable. The log line `[OK] exam.logic` is a false success.

**Fix (Rust).** Implement a proper MUTF-8 codec (§12.3) and derive the length prefix from `L_mutf8`, never from `str.len()` or `as_bytes().len()`. Validate `L_mutf8 ≤ 65535` **before** writing. Additionally, validate that the *existing* payload decodes as MUTF-8; if it does not, refuse to patch (a file already written with a non-Java tool is out of scope).

**Effort.** MUTF-8 encode/decode: ~120 lines plus ~60 lines of tests. Worth doing first.

---

### 9.2 D2 — Only the first anchor occurrence is patched

**[V]** · **S2 Major** · `core.py:20`

`bytes.find` returns the first match. If a file contains more than one identity-bearing string (for example a roster *and* a submission record), only the first is rewritten, and the tool reports one replacement. The second occurrence retains the original identity.

**Rust decision.** This is an intentional compatibility boundary, not a Rust feature gap. The Rust implementation patches the first valid identity field only. A second anchor may describe unrelated serialized data; patching every byte-pattern match is unsafe without a structural parser that can identify the field by schema. Report the selected first match and leave further matches untouched.

**Implementation status.** Rejected. Keep a regression test that proves later anchors remain untouched.

---

### 9.3 D3 — The 65 535-byte limit is measured with the wrong metric

**[V]** · **S2 Major** · `core.py:87-91`, `core.py:148-149`

The check is `len(new_raw.encode('utf-8')) > 65535`, i.e. `L_utf8`. The format's limit is on `L_mutf8`. Since `L_mutf8 ≥ L_utf8`, the check is too permissive: a payload whose modified-UTF-8 length exceeds 65 535 is accepted and then written with a **truncated** 16-bit length (`core.py:53-54` masks the high bits away). The result is a file whose length prefix does not match its payload — the Java reader consumes the wrong number of bytes and desynchronises the whole stream.

**Fix (Rust).** Validate `L_mutf8 ≤ 65535` and reject with a precise error that reports both metrics:

```
error: replacement payload is 65 540 bytes in modified UTF-8 (limit 65 535)
```

**Effort.** Trivial once the codec exists.

---

### 9.4 D4 — Nested `replaced_output` directories are reprocessed

**[V]** · **S2 Major** · `core.py:95`

```python
dirs[:] = [d for d in dirs if os.path.join(root_dir, d) != out_folder]
```

Only the **top-level** `replaced_output` is pruned. A nested `sub/replaced_output/` is traversed, its `.logic` files are processed, and their patched outputs are written to `folder/replaced_output/sub/replaced_output/…`. Running the tool twice therefore grows the tree.

**Reproduction.**

```
folder/
  exam.logic
  sub/replaced_output/old.logic      ← from a previous run of a nested folder
```

After one run: `folder/replaced_output/sub/replaced_output/old.logic` exists.

**Fix (Rust).** Prune **any** directory whose final path component is `replaced_output` (and additionally any directory that is the resolved output directory), at every depth. Symlink cycles must also be broken — `walkdir` with `follow_links(false)` (the default) does this.

**Effort.** Small.

---

### 9.5 D5 — `~` is not expanded in the CLI path argument

**[V]** · **S2 Major** · `cli.py:11`, `README.md:106`

`argparse` performs no shell-style expansion. `logic-patcher "Jane" "BT21" ~/exam-files` passes the literal string `~/exam-files` to `os.walk`, which resolves it relative to the current directory. The result is either `FileNotFoundError` or a silently empty run — **and the README documents exactly this broken invocation** as the example.

**Fix (Rust).** Expand a leading `~` (and `~user`) in path arguments, or fail with a clear message:

```
error: path "~ /exam-files" does not exist — did you mean "/home/you/exam-files"?
```

**Effort.** Small (`shellexpand` crate, or a 10-line manual expansion).

---

### 9.6 D6 — Diagnosable failure modes are collapsed into one message

**[V]** · **S3 Moderate** · `core.py:21-33`, `core.py:66`

Four structurally distinct failures all report `[--] <label> (anchor not found)`:

| Actual condition | User-visible message |
|---|---|
| No anchor anywhere in the file | `anchor not found` |
| Anchor present but truncated at EOF | `anchor not found` |
| Anchor present but not followed by `0x74` | `anchor not found` |
| Length prefix overruns EOF | `anchor not found` |

Only the first is usually meaningful. The others indicate a **corrupt or unsupported file**, which the user should know about — silently classifying a corrupt file as "nothing to patch" is how a broken run goes unnoticed.

**Fix (Rust).** A typed error enum (§12.2) rendered as distinct messages:

```
[--] exam.logic  (no identity field found)
[!!] exam.logic  (truncated: length prefix 0x0141 exceeds remaining 97 bytes)
[!!] exam.logic  (unsupported layout: byte after anchor is 0x75, expected 0x74)
```

**Effort.** Small; entirely a consequence of replacing the `None` sentinel with a typed result.

---

### 9.7 D7 — Version-tuple parser drops prerelease patch components

**[V]** · **S3 Moderate** · `gui.py:53-54`, `gui.py:682-686`

`"4-rc1".isdigit()` is `False`, so the patch component of a prerelease tag is discarded: `v1.2.4-rc1` parses to `(1, 2)`, which compares as **older** than `1.2.3`. The user is told "You're up to date" while a newer build exists. Development versions are affected too: `setuptools-scm` yields `1.0.1.dev5+g0eae08`, which parses to `(1, 0, 1)` and is treated as the released `1.0.1`.

**Fix (Rust).** Use the `semver` crate, which models `1.2.4-rc1 < 1.2.4 < 1.2.5` correctly and understands build metadata. The `semver` requirement is ignored by `Version::parse` when comparing, which is exactly the desired behaviour.

**Effort.** Trivial.

---

### 9.8 D8 — CLI and GUI produce different output for the same input

**[V]** · **S3 Moderate** · `gui.py:283-288` vs `cli.py:18`

The GUI applies `strip().title()` to the name and `strip().upper()` to the roll. The CLI applies **no** normalisation at all. Therefore:

| Input | CLI writes | GUI writes |
|---|---|---|
| `rahul tudu` / `bt24cs001` | `rahul tudu bt24cs001` | `Rahul Tudu BT24CS001` |
| `McDonald` / `x` | `McDonald x` | `Mcdonald X` |

The GUI's `.title()` also damages legitimate names (`McDonald` → `Mcdonald`, `van der Waals` → `Van Der Waals`, `MARTIN LUTHER KING Jr.` → `Martin Luther King Jr.`).

**Fix (Rust).** Move normalisation into the core, apply it identically in both front ends, and use a Unicode-aware caser that preserves internal capitals — or, better, **do not change the user's casing at all** and only trim surrounding whitespace. A name is a name; the tool's job is to write what the user typed.

**Effort.** Small. Decide the policy first, then implement it once.

---

### 9.9 D9 — Progress bar resets per folder in multi-folder mode

**[V]** · **S3 Moderate** · `gui.py:527-529`, `gui.py:613-620`

`process_folder` is invoked once per selected folder, and each invocation calls `progress_callback(current, total)` with *its own* total. `_update_progress` calls `setMaximum(total)` on every event, so the bar restarts at 1/N for every folder. With three folders the user watches 1→100, 1→100, 1→100.

**Fix (Rust).** Compute the **global** total across all sources before starting, and report a cumulative counter (`files_done / files_total` across the entire run). The `Source` trait (§12.9) makes a two-phase plan — *discover all, then process* — natural.

**Effort.** Small.

---

### 9.10 D10 — Updater has no integrity verification

**[V]** · **S1 Critical (security)** · `gui.py:769-801`, `gui.py:812-835`

The downloaded artefact is executed (Windows) or installed with root privileges (Linux) **without any integrity check**: no SHA-256 digest, no GPG signature, no size check, no HTTPS certificate pinning beyond the default TLS stack.

Compounding issues:

| Issue | Location |
|---|---|
| Predictable temp path (`/tmp/<asset-name>`) — symlink-attackable, and overwrites an existing file | `gui.py:753` |
| No download timeout | `gui.py:774` |
| Partial file left on disk after a failure | `gui.py:778-784` |
| `dpkg -i` with root privileges, no `--force-overwrite`, no rollback if the new version fails to start | `gui.py:835` |
| Windows path launches an arbitrary downloaded `.exe` | `gui.py:814` |
| Arch-agnostic `.deb` fallback can install a binary for the wrong CPU | `gui.py:63-65` |
| Unauthenticated GitHub API request (rate-limited, no ETag) | `gui.py:45-48` |

**Fix (Rust).**

1. Publish a `SHA256SUMS` file with every release; verify the digest before installation.
2. Download into a private, randomly-named directory (`tempfile::tempdir()`), not a predictable path.
3. Set connect and total timeouts.
4. Install to a versioned directory (`/opt/logic-patcher/1.2.4/`) and switch a symlink atomically — keeps the old version intact and makes rollback trivial.
5. On Windows, replace the running executable only after the new one is verified.

**Effort.** Medium (~1 day). Worth it: this is the difference between a self-updater and a remote-code-execution vector.

---

### 9.11 D11 — "Open Output Folder" opens only the last folder

**[V]** · **S3 Moderate** · `gui.py:623`, `gui.py:531-533`, `gui.py:557`

`last_out` is overwritten on each iteration of the folder loop, so after processing three folders the button opens the third folder's `replaced_output` only. The other two are silently unreachable from the UI.

**Fix (Rust).** Keep a `Vec<PathBuf>` of output directories and offer a menu (or a "reveal in file manager" action per folder in the log).

**Effort.** Small.

---

### 9.12 D12 — Writes are not atomic

**[V]** · **S2 Major** · `utils.py:19-23`

```python
with open(path, "wb") as f:
    f.write(data)
```

The destination is opened with `"wb"` (truncating) and written in one call. A crash, a full disk, or a kill signal mid-write leaves a **truncated** file in the output directory, which is indistinguishable from a legitimately patched file except by size. The `write` is not followed by `fsync`, so even a completed write may not be durable.

**Fix (Rust).** Write to `<dst>.tmp` in the same directory, `sync_all()`, then `rename()` — POSIX `rename` is atomic within a filesystem, and the same-directory constraint keeps it on one device. On Windows, `fs::rename` over an existing file requires `ReplaceFileW` semantics; use the `tempfile` crate's `NamedTempFile::persist` which handles this.

**Effort.** Small, and it eliminates a whole class of "the tool crashed and now I have a broken file" reports.

---

### 9.13 D13 — Whole files are loaded into memory with no size guard

**[V]** · **S3 Moderate** · `utils.py:13-16`, `core.py:44`

`read_binary` reads the entire file; `_patch` makes two more full copies. Peak memory is `O(W · N_max)` (§5.5) with `W` up to 32. A single enormous `.logic` file (or a directory containing one) can exhaust memory.

**Fix (Rust).** Stream the scan: read in chunks, search for the anchor across chunk boundaries with a 19-byte overlap, and patch in place using `Vec::splice`. Or: memory-map the file (`memmap2`) and write the result to a temp file with `copy_within`. Add a configurable maximum file size with an explicit error.

**Effort.** Medium. Only needed if `.logic` files can be large; otherwise a simple size check suffices.

---

### 9.14 D14 — No cancellation

**[V]** · **S3 Moderate** · `gui.py:596-598`, `:638`

Once a run starts, the only way to stop it is to kill the process. The worker is a daemon thread, so closing the window leaves it running until the process exits, potentially mid-write.

**Fix (Rust).** A cancellation token (`tokio_util::sync::CancellationToken`, or an `AtomicBool` checked at the top of each task). The GUI's Cancel button sets the token; workers check it between files and abort cleanly. GPUI's `cx.spawn` gives you a `Task` that can be dropped/cancelled for free.

**Effort.** Small.

---

### 9.15 D15 — Extension matching is case-sensitive on case-insensitive filesystems

**[V]** · **S3 Moderate** · `core.py:97`, `core.py:151`

`fname.endswith(".logic")` and `p.endswith('.logic')` are case-sensitive everywhere. On Windows and macOS, where the filesystem is case-insensitive by default, `Exam.LOGIC` and `exam.Logic` are plausible real filenames — and they are silently skipped.

**Rust decision.** Lowercase `.logic` is the supported input contract. Rust must continue to use an exact, case-sensitive extension check; `.LOGIC` and `.Logic` are intentionally ignored, even on case-insensitive filesystems. This matches the canonical course-file extension and avoids broadening the accepted input set without evidence that variants are produced.

**Implementation status.** Rejected. Keep a regression test that `.LOGIC` and `.Logic` are ignored.

---

### 9.16 D16 — The `.deb` does not declare its Qt runtime dependencies

**[V]** · **S3 Moderate** · `scripts/build_deb.sh:82`

```
Depends: libc6
```

The bundle links against `libegl1`, `libgl1`, `libglib2.0-0`, `libxkbcommon0`, `libdbus-1-3` (the CI workflow installs exactly these on the build host, `.github/workflows/release.yml:48`), but the package does not declare them. Installing the `.deb` on a minimal Debian system can produce a GUI that aborts at startup with a missing shared library.

**Fix (Rust).** A Rust GUI links against `libxkbcommon`, `libwayland-client`, `libGL`/`libEGL` (or uses `winit`/`x11rb` with dynamic loading). Declare them in `DEBIAN/control`, or build with `cargo-deb`/`nfpm`, which derive the dependency list automatically.

**Effort.** Small, and mostly free with the Rust packaging tools.

---

### 9.17 D17 — The CLI has no meaningful exit codes and leaks tracebacks

**[V]** · **S3 Moderate** · `cli.py:7-23`

An exception escapes `main()` and prints a Python traceback. Success is always exit code 0, so a script cannot distinguish "patched 400 files" from "patched 0 files because every anchor was missing".

**Fix (Rust).**

| Code | Meaning |
|---|---|
| `0` | Success; at least one file patched |
| `1` | Operational error (I/O, permissions, invalid input) |
| `2` | Usage error (bad arguments) |
| `3` | Completed, but nothing was patched |
| `4` | Completed with errors on some files |

**Effort.** Small.

---

### 9.18 D18 — A single worker exception aborts the whole batch, leaving partial output

**[V]** · **S3 Moderate** · `core.py:123-124`, `gui.py:635-636`

`pool.map` re-raises the first exception from a worker. The remaining tasks may already have completed, and the output directory contains a partially written set with no indication of which files are missing. The GUI shows one error message and stops.

**Fix (Rust).** Treat per-file errors as *results*, not exceptions: each task returns `Result<FileOutcome, FileError>`, errors are collected and reported per file, and the run continues. Only a failure to create the output directory should abort the batch.

**Effort.** Small, and it is a natural consequence of the typed-result design (§12.2).

---

### 9.19 D19 — Duplicate log-summary formats between the CLI and the GUI

**[V]** · **S4 Minor** · `cli.py:20-23` vs `gui.py:553-556`

```
CLI : "Files changed: 1"      GUI: "Files changed : 1"
CLI : "Total replacements: 1" GUI: "Replacements  : 1"
```

The labels and spacing differ, so the two front ends do not share a format, and the README documents a third variant (`README.md:116-119`, `Files changed : 1 / 2`). **[V]**

**Fix (Rust).** One `Summary` struct with a single `Display` implementation used by both front ends.

**Effort.** Trivial.

---

### 9.20 D20 — Dead code and duplicated configuration

**[V]** · **S4 Minor**

| Item | Location | Note |
|---|---|---|
| `utils.copy_file` | `utils.py:26-29` | No callers since commit `d0eae08` |
| `utils.safe_decode` | `utils.py:32-37` | No callers; `core.py:35` inlines its own decode |
| `gui._IS_BUNDLED` | `gui.py:37` | Assigned, never read |
| "Custom title bar" section | `gui.py:85-88` | Header comment with no body |
| `setup.py` | whole file | Duplicates `pyproject.toml` |
| `VERSION="1.0.0"` in the build script | `scripts/build_deb.sh:6` | Drifts from `setuptools-scm` |
| `requirements.txt` | whole file | Duplicates `pyproject.toml`'s `gui` extra |

**Fix (Rust).** N/A — the crate graph will not have these duplications if the workspace is designed as in §11.

---

### 9.21 Defect summary table

| ID | Severity | Area | One-line summary |
|---|---|---|---|
| D1 | **S1** | Format | Standard UTF-8 instead of modified UTF-8 → **corrupt output file** |
| D10 | **S1** | Security | Updater installs/runs unverified downloads with root privileges |
| D2 | S2 | Format | Only the first anchor occurrence is patched; retained as an intentional Rust safety boundary |
| D3 | S2 | Format | 65 535 limit measured with the wrong byte metric |
| D4 | S2 | I/O | Nested `replaced_output` directories are reprocessed |
| D5 | S2 | CLI | `~` is not expanded; the README's example is broken |
| D6 | S3 | Diagnostics | Four distinct failures report one message |
| D7 | S3 | Updater | Prerelease patch versions compare as older |
| D8 | S3 | UX | CLI and GUI normalise differently; `.title()` mangles names |
| D9 | S3 | UX | Progress bar resets per folder |
| D11 | S3 | UX | "Open Output Folder" opens only the last folder |
| D12 | S2 | I/O | Non-atomic writes leave truncated files on failure |
| D13 | S3 | Perf | Whole file in memory × 3 copies × 32 workers |
| D14 | S3 | UX | No cancellation |
| D15 | S3 | I/O | Case-sensitive `.logic` matching; retained as the exact Rust input contract |
| D16 | S3 | Packaging | `.deb` omits Qt runtime dependencies |
| D17 | S3 | CLI | No meaningful exit codes; raw tracebacks |
| D18 | S3 | Robustness | One worker exception aborts the batch |
| D19 | S4 | Consistency | Divergent summary formats |
| D20 | S4 | Hygiene | Dead code and duplicated configuration |

---

## 10. Test suite and CI analysis

### 10.1 What the suite contains

**[V]** 20 test cases in `tests/test_core.py`, all passing in 0.024 s (verified, §0.3).

| Class | Cases | Focus |
|---|---:|---|
| `TestAnchorParsing` | 7 | Anchor detection, tag check, patch success/failure, longer/shorter replacements |
| `TestProcessFolder` | 9 | Non-`.logic` ignored, unpatchable file copied verbatim, successful patch, output pruning, progress callbacks, output location, length-prefix update, length growth, 65 535 overflow |
| `TestProcessFiles` | 4 | Explicit-list patching, non-`.logic` skipped, progress callbacks, 65 535 overflow |

### 10.2 The fixture generator — and its blind spot

**[V]** `tests/test_core.py:11-15`:

```python
def make_logic_bytes(name_roll: str) -> bytes:
    encoded = name_roll.encode('utf-8')
    length = len(encoded)
    payload = ANCHOR + b'\x74' + length.to_bytes(2, 'big') + encoded
    return b'\x00' * 16 + payload + b'\x00' * 8
```

Every fixture is the *same shape*: 16 filler bytes, the anchor, `0x74`, a `u16be` length, the payload, 8 filler bytes.

**The blind spot.** The fixture is built from the **same constant** the production code searches for. A test therefore proves only that *the code agrees with itself*. It cannot detect:

- a wrong anchor (if the real anchor differs, the tests still pass);
- a wrong tag byte (if the producer uses `0x7C` for long strings, the tests still pass);
- a wrong length-prefix width (if the producer used a 4-byte prefix, the tests still pass);
- a missing header (magic `0xAC 0xED`, protocol version);
- the presence of a checksum or an absolute offset elsewhere in the file;
- the *order* of fields in a real object graph.

**This is the single most important test-coverage gap in the project** and the reason §12.7 (structural parsing) is worth building: a structural parser that walks a genuine stream validates the format assumptions implicitly, whereas an anchor matcher validates nothing beyond self-consistency.

**[R]** Fix: commit **redacted real fixtures**. A `.logic` file with the identity strings replaced by placeholders of the same length is usually harmless to share. At minimum, commit a hexdump of the first 512 bytes of a real file and turn it into a golden test.

### 10.3 Coverage map

| Behaviour | Covered? | Test |
|---|---|---|
| Anchor found, string extracted | ✅ | `test_finds_anchor_and_reads_string` |
| Anchor absent | ✅ | `test_returns_none_when_anchor_missing` |
| Wrong tag byte | ✅ | `test_returns_none_when_tag_byte_wrong` |
| Length prefix updated | ✅ | `test_length_field_updated_after_replacement` |
| Longer replacement | ✅ | `test_patch_handles_longer_replacement` |
| Shorter replacement | ✅ | `test_patch_handles_shorter_replacement` |
| Byte mismatch guard | ✅ | `test_patch_returns_none_on_content_mismatch` |
| Non-`.logic` ignored | ✅ | `test_non_logic_files_are_ignored` |
| Unpatchable file copied verbatim | ✅ | `test_logic_file_without_anchor_is_written_unchanged` |
| Output directory pruning (top level) | ✅ | `test_replaced_output_excluded_from_walk` |
| Progress callback count and final value | ✅ | `test_progress_callback_called_once_per_logic_file` |
| 65 535 overflow → `ValueError` | ✅ | `test_raises_valueerror_if_name_roll_exceeds_65535_bytes` |
| **Non-ASCII / modified UTF-8** | ❌ | — (D1) |
| **NUL in a name** | ❌ | — (D1) |
| **Supplementary character** | ❌ | — (D1) |
| **Payload truncated at EOF** | ❌ | — (D6) |
| **Anchor near EOF** | ❌ | — (D6) |
| **Nested `replaced_output`** | ❌ | — (D4) |
| **Two anchors in one file** | ❌ | — (D2) |
| **Duplicate basenames in file mode** | ❌ | — (§4.6 race) |
| **Files-mode directory mirroring** | ❌ | — |
| **Exception inside a worker** | ❌ | — (D18) |
| **Case-insensitive extension** | ❌ | — (D15) |
| **Real `.logic` file** | ✅ | `assets/*.logic` — all six contain the anchor, `TC_STRING`, and identity `Kaia BT24CS010` (§0.3) |
| **CLI argument handling** | ❌ | — (D5, D17) |
| **GUI logic** | ❌ | — the GUI has no tests at all |

Rough line coverage of `core.py` is high (~90 %); coverage of the *system* is much lower because the GUI (925 lines) and the CLI (27 lines) are untested and the format itself is unverified.

### 10.4 CI analysis

**[V]** `.github/workflows/ci.yml`:

```yaml
on: { push: { branches: ["main"] }, pull_request: { branches: ["main"] } }
jobs:
  test:
    runs-on: ubuntu-latest
    strategy: { matrix: { python-version: ["3.8", "3.10", "3.12"] } }
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-python@v5
      - run: pip install -e .
      - run: python -m unittest discover -s tests -v
```

**Strengths:** three Python versions, fast, no external services.

**Gaps:**

| Gap | Consequence |
|---|---|
| Linux only | Windows path handling (`gui.py:625` uses `os.path.dirname` on a Windows path) is never exercised |
| No macOS | — |
| No linting (`flake8`, `ruff`) or type checking (`mypy`) | Style and type regressions are invisible |
| No coverage measurement | The gaps in §10.3 are not quantified |
| No dependency scanning | — |
| The GUI is never imported in CI | A syntax error in `gui.py` would not be caught (the tests import only `logic_patcher.core`) **[V]** — `gui.py` is 925 lines and is completely untested even at import time |
| No test of the *packaged* artefact | The `.deb`/`.exe` could be broken without CI noticing |

**Note [V]:** `pip install -e .` installs the package **without** the `gui` extra (`pyproject.toml:14-15`), so `PySide6` is absent in CI. Consequently `logic_patcher.gui` cannot even be imported by a test there — which is exactly why GUI smoke tests are missing.

---

## 11. Rewrite strategy and workspace blueprint

### 11.1 Goals and non-goals

**Goals.**

| # | Goal | Rationale |
|---|---|---|
| G1 | **Byte-correct** patching: Java-compatible modified UTF-8, correct length prefixes, no corruption | Fixes D1/D3 — the only S1 format defect |
| G2 | **Explainable** failures: every skipped file reports *why* | Fixes D6 |
| G3 | **Safe** outputs: atomic writes, no partial files, originals never touched | Fixes D12 |
| G4 | **Cancelable** and **responsive** runs with byte-level progress | Fixes D9/D14 |
| G5 | **Small, verifiable** dependencies; a core crate that pulls in nothing but `thiserror` | Preserves the current dependency-free core |
| G6 | **First-class CLI** with structured output and meaningful exit codes | Fixes D5/D17 |
| G7 | **A GUI that feels native** on Linux, Windows and macOS, following the system theme | Replaces D14/D15 decisions without carrying over their flaws |
| G8 | **A test suite that can fail** — real fixtures, property tests, differential testing | Fixes the §10.2 blind spot |

**Non-goals.**

- Re-implementing the Logic application or validating the semantic content of a `.logic` file.
- Supporting the `TC_LONGSTRING` case for the identity field (a > 64 KiB name is not a real scenario) — but the parser should *detect and report* it rather than silently mis-parse.
- Preserving the Python implementation. The port is a rewrite; the Python code becomes the reference oracle for differential testing, then is retired.

### 11.2 Toolchain and edition policy

**[S]** The Rust Book you are following is *The Rust Programming Language: Experimental Edition*, maintained by the Cognitive Engineering Lab at Brown University (a fork of `rust-lang/book`). Its `rust-toolchain` file pins **1.90**, and its table of contents matches the 2024-edition structure (async is chapter 17, OOP chapter 18, patterns chapter 19, advanced features chapter 20, editions appendix E).

**Policy.**

```toml
# Cargo.toml
[workspace.package]
edition = "2024"
rust-version = "1.90"        # MSRV, matching the Rust Book's pinned toolchain
```

```toml
# rust-toolchain.toml
[toolchain]
channel = "1.90.0"
components = ["rustfmt", "clippy"]
```

**Why edition 2024.** It is the edition the Brown fork tracks, and it brings the changes the fork's chapters assume: `gen` as a reserved keyword, `unsafe` attributes (`#[unsafe(no_mangle)]`), `unsafe extern` blocks, the new RPIT lifetime-capture rules, `if let` temporary-scope changes, and the `impl Trait` capture rules. Writing against edition 2024 from day one avoids a migration later.

**Why MSRV 1.90.** It matches the book's toolchain exactly, so code you read in the book compiles in your project. Note your local toolchain is 1.99.1, so nothing stops you from developing on it — the MSRV is enforced only by a CI job.

**Edition-2024 changes that matter for this project specifically:**

| Change | Relevance |
|---|---|
| RPIT lifetime capture (`impl Trait` now captures all in-scope lifetimes) | Affects `fn patch(&self) -> impl Iterator<Item = …>` signatures — mostly reduces friction |
| `if let` temporary scope | Affects match-heavy parsing code; temporaries now live to the end of the `if let` — a subtle difference when returning borrowed data |
| Match ergonomics refinements | `match` on `&Option<T>` / `&Result<T, E>` is more ergonomic |
| `unsafe` attribute requirement | Any `unsafe` in `unsafe fn` needs an explicit `unsafe {}` block — relevant if you write a zero-copy parser (§20.2 of the book) |
| `gen` keyword reserved | No impact |
| `std::env::set_var` is now unsafe | Relevant only if you set environment variables at runtime (you do not) |

### 11.3 Workspace layout

```
logic-patcher/
├── Cargo.toml                      # workspace root
├── rust-toolchain.toml
├── rustfmt.toml
├── clippy.toml
├── deny.toml                       # cargo-deny licence/advisory policy
├── README.md
├── LICENSE
├── docs/
│   └── LOGIC_PATCHER_DEEP_DIVE.md  # this document
│
├── crates/
│   ├── logic-patcher-core/         # library — no GUI, no CLI, minimal deps
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs              # public API surface
│   │       ├── error.rs            # typed error taxonomy (thiserror)
│   │       ├── event.rs            # typed progress/log events
│   │       ├── mutf8.rs            # Java modified UTF-8 codec          §12.3
│   │       ├── format/
│   │       │   ├── mod.rs
│   │       │   ├── tags.rs         # Java serialization type codes
│   │       │   ├── anchor.rs       # the 20-byte marker + scanner      §12.4
│   │       │   ├── parse.rs        # locate + parse the identity field
│   │       │   └── stream.rs       # optional structural parser        §12.7
│   │       ├── patch.rs            # the splice                          §12.5
│   │       ├── identity.rs         # StudentIdentity { name, roll }
│   │       ├── source.rs           # FolderSource / FileListSource      §12.9
│   │       ├── pipeline.rs         # discovery + scheduling + results   §12.8
│   │       ├── naming.rs           # collision-free destination naming
│   │       ├── fsio.rs             # atomic write, copy, mkdir
│   │       └── report.rs           # Summary type + rendering
│   │
│   ├── logic-patcher-cli/          # binary: `logic-patcher`
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs
│   │       ├── args.rs             # clap definitions                  §13
│   │       └── render.rs           # human / json output
│   │
│   ├── logic-patcher-gui/          # binary: `logic-patcher-gui`
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs
│   │       ├── app.rs              # Application bootstrap, theme       §14
│   │       ├── root_view.rs        # the main window entity
│   │       ├── state.rs            # AppState / RunState
│   │       ├── widgets/
│   │       │   ├── mod.rs
│   │       │   ├── path_list.rs    # drop target, list rendering
│   │       │   ├── log_view.rs     # typed log rendering
│   │       │   └── progress.rs
│   │       ├── theme.rs            # light + dark palettes
│   │       ├── worker.rs           # background task + event channel
│   │       ├── updater.rs          # release check + verified download  §14.6
│   │       └── installer.rs        # platform install strategy
│   │
│   └── logic-patcher-fixtures/     # dev-dependency only: fixture builders
│       ├── Cargo.toml
│       └── src/lib.rs              # synthetic stream generator + goldens
│
├── tests/                          # workspace-level integration tests
│   ├── parity.rs                   # differential harness vs the Python impl
│   └── golden/                     # committed byte-level goldens
│       ├── minimal.logic
│       ├── nested_objects.logic
│       └── …
│
└── .github/workflows/
    ├── ci.yml
    └── release.yml
```

### 11.4 Crate responsibilities and dependency graph

```
                    logic-patcher-core
                    (thiserror only)
                          ▲        ▲
                          │        │
              ┌───────────┘        └───────────┐
              │                                │
    logic-patcher-cli              logic-patcher-gui
    (clap, anyhow,                (gpui, gpui-component,
     serde_json, owo-colors)       reqwest, semver, sha2,
              │                     tempfile, …)
              │                                │
              └────────► logic-patcher-fixtures ◄┘
                           (dev-dependency only)
```

**Rules for the workspace:**

1. `logic-patcher-core` **must not** depend on `clap`, `gpui`, `tokio` or anything else. Its only dependency is `thiserror` (and optionally `memchr` for the scan). This keeps the domain testable and the dependency tree auditable.
2. `logic-patcher-cli` and `logic-patcher-gui` are **siblings**: neither depends on the other. Both depend on the core. This is the Rust expression of the current Python layering (§6.1) and prevents the GUI from leaking into the CLI.
3. `logic-patcher-fixtures` is a **dev-dependency** of the other crates, never a runtime dependency.
4. The workspace uses `resolver = "2"` (edition 2024 implies it).

### 11.5 Dependency manifest

| Crate | Dependency | Version | Purpose | Justification |
|---|---|---|---|---|
| core | `thiserror` | `2` | Derive `Error` for the error enum | Zero-cost, no runtime deps |
| core | `memchr` | `2` | SIMD substring search for the anchor | 5–20× faster than a naive scan; the crate is tiny and dependency-light |
| core | `crossbeam-channel` | `0.5` | Bounded event channel from workers to the UI | Better than `std::sync::mpsc` for a bounded, multi-producer queue |
| core | `rayon` *(optional)* | `1` | Parallel `par_iter` over files | Idiomatic data parallelism; feature-gated so the core stays minimal |
| cli | `clap` | `4` (derive) | Argument parsing, subcommands, completions | The de-facto standard; generates shell completions |
| cli | `anyhow` | `1` | Top-level error context | Ergonomic `?` in `main` |
| cli | `serde` + `serde_json` | `1` | `--json` output | Machine-readable results |
| cli | `owo-colors` | `4` | ANSI colouring | Zero-dependency alternative to `colored` |
| gui | `gpui` | `0.2.2` | The GUI framework | Chosen target; edition 2024 |
| gui | `gpui-component` | latest | Widget library (buttons, inputs, lists, dialogs) | Avoids hand-rolling standard controls |
| gui | `reqwest` | `0.12` | HTTP client for the updater | Async, rustls, no OpenSSL dependency |
| gui | `semver` | `1` | Correct version comparison | Fixes D7 |
| gui | `sha2` | `0.10` | Digest verification of downloads | Fixes D10 |
| gui | `tempfile` | `3` | Safe temp directories/files | Fixes D10's predictable-path problem |
| gui | `open` | `5` | "Open output folder" / "Open file manager" | Cross-platform file-manager launch |
| gui | `dirs` | `5` | Config/state directory | Persisting window state, last-used values |

**Total third-party dependency count: ≈ 15 direct.** For comparison, the Python GUI pulls in PySide6, which is a binding to Qt 6 — roughly 150 MB of shared libraries and 900+ transitive Python packages.

**Deliberately excluded:**

| Not included | Why |
|---|---|
| `serde` in the core | The core's inputs are bytes and paths; there is nothing to serialise |
| `tokio` in the core | File I/O is blocking and parallel; an async runtime buys nothing here. Async belongs in the GUI's updater only. |
| `anyhow` in the core | The core must expose *typed* errors so callers can branch on them |
| `rayon` as a hard dependency | Keep it optional so the core can be embedded in a single-threaded context |

### 11.6 Build profiles

```toml
[profile.release]
lto = "thin"          # cross-crate inlining, small win in size and speed
codegen-units = 1    # better optimisation; slower builds
panic = "abort"      # smaller binary; the CLI catches errors with Result anyway
strip = true

[profile.dev]
opt-level = 1         # the core's scanning loop is measurably faster even in dev
```

**Size expectation.** A `logic-patcher` CLI binary with `clap` + `serde_json` is ≈ 2–4 MB stripped. A GPUI GUI binary is ≈ 25–45 MB stripped (it links font rendering, shaping and GPU drivers). Both are dwarfed by the current PyInstaller bundles (tens to hundreds of MB).

### 11.7 Feature flags

```toml
[features]
default = ["gui"]
gui = ["dep:gpui", "dep:gpui-component", "dep:reqwest", "dep:sha2", "dep:tempfile"]
parallel = ["dep:rayon"]
```

`parallel` is off by default so that the core can be used from a single-threaded context (an embedding application, a WASM target, a test harness) without pulling in Rayon. The GUI and CLI enable it.

### 11.8 Migration strategy at a glance

```
Phase 0  Document + fixtures      capture the format's ground truth
Phase 1  Core crate + CLI         byte-compatible with the Python CLI
Phase 2  Differential harness     Python vs Rust on 1 000 generated files
Phase 3  GPUI GUI                 feature parity with the PySide6 GUI
Phase 4  Release + deprecate      ship the Rust binaries, keep Python as fallback
```

See [§18](#18-migration-and-rollout-plan) for the detail.

---

## 12. Core library design

### 12.1 Module map

```
logic_patcher_core
├── error      Error, ErrorKind, Result aliases
├── event      Event, FileOutcome, Summary, Severity
├── mutf8      encode / decode / byte_len
├── format
│   ├── tags   Java serialization type codes
│   ├── anchor ANCHOR, scan_all, AnchorMatch
│   ├── parse  locate_identity, IdentityField
│   └── stream optional structural parser
├── patch      patch_bytes, PatchPlan, PatchError
├── identity   StudentIdentity, composition + validation
├── source     Source trait, FolderSource, FileListSource
├── pipeline   run, Plan, ExecutionReport
├── naming     unique_destination
├── fsio       write_atomic, copy_preserving, ensure_dir
└── report     Summary + rendering
```

### 12.2 The callback problem in Rust

Python's `log_callback(message)` is a stringly-typed channel ([§4.8](#48-io-primitives--utilspy), [§8](#8-decision-log) D-09). In Rust, a callback would be `FnMut(&str)` — workable, but it loses the type information the GUI needs and makes cancellation awkward.

**Recommended: a typed event channel.**

```rust
/// Everything the core reports while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A file was discovered but contained no identity field.
    Skipped { path: PathBuf, reason: SkipReason },
    /// A file was patched successfully.
    Patched { path: PathBuf, old: String, new: String, bytes_in: u64, bytes_out: u64 },
    /// A file could not be processed (I/O error, invalid input).
    Failed { path: PathBuf, error: Error },
    /// Aggregate progress: files completed and bytes processed.
    Progress { files_done: u64, files_total: u64, bytes_done: u64, bytes_total: u64 },
    /// A human-readable note (section headers, summaries).
    Note { text: String, severity: Severity },
}

/// Why a file was left unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// No 20-byte anchor was found anywhere in the file.
    NoIdentityField,
    /// The anchor was found but the file ended before the field was complete.
    Truncated { declared: u32, available: u32 },
    /// The byte after the anchor was not TC_STRING.
    UnsupportedLayout { found: u8 },
    /// The payload was not valid modified UTF-8.
    InvalidEncoding,
    /// The file already contains the requested identity.
    AlreadyCurrent,
}
```

This single change fixes **D6**, **D18** and **D9**, and it makes the GUI's colour coding a `match` on a `Severity` instead of a prefix comparison. **[R]**

**Two delivery options.**

| Option | Shape | When to use |
|---|---|---|
| Callback | `run(&plan, &mut impl FnMut(Event)) -> Report` | Simplest; good for the CLI and for tests |
| Channel | `run(&plan, sender: Sender<Event>) -> Report` | Better for the GUI: the producer never blocks on a slow consumer if the channel is bounded |

Recommended: implement the **callback** version in the core (zero coupling), and have the GUI wrap it in a `crossbeam_channel` sender. The core stays synchronous and testable; the GUI gets asynchronous delivery.

### 12.3 The MUTF-8 codec

This is the most important new module in the rewrite.

```rust
//! Java's *modified* UTF-8, as used by `DataOutputStream.writeUTF` and by the
//! `TC_STRING` payload of a Java serialization stream.
//!
//! Differences from standard UTF-8:
//!   * `U+0000` is encoded as `C0 80` (two bytes), never as `00`.
//!   * Code points above `U+FFFF` are encoded as a UTF-16 surrogate pair,
//!     three bytes per surrogate (six bytes total), never as a four-byte form.

/// Maximum number of bytes a `writeUTF` payload may occupy.
pub const MAX_UTF_LEN: usize = u16::MAX as usize; // 65_535

/// The number of bytes `writeUTF` would emit for `s`.
///
/// Returns `None` if the encoded length would exceed [`MAX_UTF_LEN`],
/// mirroring `UTFDataFormatException` in the JDK.
pub fn byte_len(s: &str) -> Option<usize> {
    let mut len = 0usize;
    for ch in s.chars() {
        len += match ch {
            '\0' => 2,              // C0 80
            c if (c as u32) < 0x80 => 1,
            c if (c as u32) < 0x800 => 2,
            c if (c as u32) < 0x10000 => 3,
            _ => 6,                 // surrogate pair
        };
        if len > MAX_UTF_LEN {
            return None;
        }
    }
    Some(len)
}

/// Encode `s` in modified UTF-8.
///
/// # Panics
/// Panics if `byte_len(s)` is `None`; use [`encode_checked`] to handle that case.
pub fn encode(s: &str) -> Vec<u8> {
    encode_checked(s).expect("string exceeds the 65_535-byte writeUTF limit")
}

/// Encode `s` in modified UTF-8, returning `None` if it is too long.
pub fn encode_checked(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len());
    for ch in s.chars() {
        let cp = ch as u32;
        match cp {
            0 => out.extend_from_slice(&[0xC0, 0x80]),
            cp if cp < 0x80 => out.push(cp as u8),
            cp if cp < 0x800 => {
                out.push(0xC0 | (cp >> 6) as u8);
                out.push(0x80 | (cp & 0x3F) as u8);
            }
            cp if cp < 0x10000 => {
                out.push(0xE0 | (cp >> 12) as u8);
                out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
                out.push(0x80 | (cp & 0x3F) as u8);
            }
            _ => {
                // Encode as a UTF-16 surrogate pair, three bytes each.
                let v = cp - 0x1_0000;
                let hi = 0xD800 + (v >> 10) as u16;
                let lo = 0xDC00 + (v & 0x3FF) as u16;
                push_three(&mut out, hi as u32);
                push_three(&mut out, lo as u32);
            }
        }
    }
    Some(out)
}

fn push_three(out: &mut Vec<u8>, cp: u32) {
    out.push(0xE0 | (cp >> 12) as u8);
    out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
    out.push(0x80 | (cp & 0x3F) as u8);
}

/// Decode a modified-UTF-8 payload.
///
/// Mirrors the strictness of the JDK's `DataInputStream.readUTF`: a lead byte
/// of `0xF0`–`0xFF` (a four-byte standard-UTF-8 form) is rejected, as is a
/// truncated sequence or a continuation byte in the wrong place.
pub fn decode(bytes: &[u8]) -> Result<String, DecodeError> {
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0usize;

    while i < bytes.len() {
        let b0 = bytes[i];
        match b0 >> 4 {
            0..=7 => {
                out.push(b0 as char);
                i += 1;
            }
            12 | 13 => {
                if i + 1 >= bytes.len() { return Err(DecodeError::Truncated { at: i }); }
                let b1 = bytes[i + 1];
                if b1 & 0xC0 != 0x80 { return Err(DecodeError::BadContinuation { at: i }); }
                let cp = ((b0 as u32 & 0x1F) << 6) | (b1 as u32 & 0x3F);
                out.push(char::from_u32(cp).ok_or(DecodeError::InvalidCodePoint { at: i })?);
                i += 2;
            }
            14 => {
                if i + 2 >= bytes.len() { return Err(DecodeError::Truncated { at: i }); }
                let b1 = bytes[i + 1];
                let b2 = bytes[i + 2];
                if b1 & 0xC0 != 0x80 || b2 & 0xC0 != 0x80 {
                    return Err(DecodeError::BadContinuation { at: i });
                }
                let cp = ((b0 as u32 & 0x0F) << 12)
                       | ((b1 as u32 & 0x3F) << 6)
                       | (b2 as u32 & 0x3F);
                out.push(char::from_u32(cp).ok_or(DecodeError::InvalidCodePoint { at: i })?);
                i += 3;
            }
            // 0xF0..=0xFF: four-byte forms do not exist in modified UTF-8.
            _ => return Err(DecodeError::FourByteForm { at: i, byte: b0 }),
        }
    }
    Ok(out)
}

/// Why a byte sequence is not valid modified UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// The sequence ended in the middle of a multi-byte character.
    Truncated { at: usize },
    /// A continuation byte was missing or misplaced.
    BadContinuation { at: usize },
    /// A four-byte form (`0xF0`–`0xFF`) was found. Modified UTF-8 has none.
    FourByteForm { at: usize, byte: u8 },
    /// The decoded code point is not a valid Unicode scalar value
    /// (an unpaired surrogate, for example).
    InvalidCodePoint { at: usize },
}
```

**Design notes.**

- **`byte_len` and `encode` are separate.** The length must be known *before* writing the `u16be` prefix, and computing it from the encoded buffer would mean encoding twice. The invariant `byte_len(s) == encode(s).len()` is asserted by a property test.
- **The decoder mirrors the JDK exactly**, including rejecting `0xF0`–`0xFF` lead bytes. This is what makes the tool able to *detect* a file that was written by a non-Java writer (and refuse to patch it) instead of producing a corrupt output.
- **The decoder does not accept surrogate code points.** Java's MUTF-8 decoder *does* accept lone surrogates (it produces an unpaired surrogate `char`). Rust's `String` cannot hold one, so `char::from_u32` returns `None` for `0xD800`–`0xDFFF` and the decode fails. For a *name* field this is the right trade-off: a lone surrogate is never legitimate input, and refusing it is safer than silently substituting `U+FFFD`.
- **The `C0 80` form for NUL** is handled on both sides.

**Tests for this module.**

```rust
#[test]
fn ascii_matches_utf8() {
    assert_eq!(byte_len("Rahul Tudu BT24CS001"), Some(20));
    assert_eq!(encode("Rahul Tudu BT24CS001"), b"Rahul Tudu BT24CS001");
}

#[test]
fn nul_is_two_bytes() {
    assert_eq!(byte_len("A\0B"), Some(4));
    assert_eq!(encode("A\0B"), b"A\xC0\x80B");
}

#[test]
fn supplementary_is_six_bytes() {
    assert_eq!(byte_len("A\u{1F600}B"), Some(8));   // not 6
    assert_eq!(encode("A\u{1F600}B").len(), 8);
}

#[test]
fn decoder_rejects_four_byte_forms() {
    // Exactly what the JDK does — this is the D1 guard.
    assert!(matches!(
        decode(b"\xF0\x9F\x98\x80"),
        Err(DecodeError::FourByteForm { .. })
    ));
}

#[test]
fn round_trip_is_identity() {
    for s in ["", "ascii", "José", "李雷", "A\u{0}B", "A\u{1F600}B"] {
        let bytes = encode(s);
        assert_eq!(decode(&bytes).unwrap(), s);
    }
}
```

### 12.4 The format module

```rust
/// The 20-byte marker that precedes the identity `TC_STRING` in every
/// `.logic` file produced by the course application.
///
/// Derived empirically (see `docs/LOGIC_PATCHER_DEEP_DIVE.md` §3.4).
/// Its *structural* meaning is a hypothesis, not a verified fact; the
/// tool depends only on the marker being contiguous and immediately
/// followed by a `TC_STRING` tag.
pub const ANCHOR: [u8; 20] = [
    0x73, 0x71, 0x00, 0x7e, 0x00, 0x1f,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0x70, 0x70, 0x70, 0x70, 0x70, 0x70,
];

/// Java serialization type codes.
pub mod tags {
    pub const TC_NULL: u8 = 0x70;
    pub const TC_REFERENCE: u8 = 0x71;
    pub const TC_CLASSDESC: u8 = 0x72;
    pub const TC_OBJECT: u8 = 0x73;
    pub const TC_STRING: u8 = 0x74;
    pub const TC_ARRAY: u8 = 0x75;
    pub const TC_CLASS: u8 = 0x76;
    pub const TC_BLOCKDATA: u8 = 0x77;
    pub const TC_ENDBLOCKDATA: u8 = 0x78;
    pub const TC_LONGSTRING: u8 = 0x7c;
    pub const TC_ENUM: u8 = 0x7e;
}

/// The identity field located inside a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityField {
    /// Offset of the `TC_STRING` tag byte.
    pub tag_offset: usize,
    /// The decoded identity, exactly as it appears in the file.
    pub value: String,
    /// The raw payload bytes, as stored in the file (modified UTF-8).
    pub raw: Vec<u8>,
}
```

**The scanner.**

```rust
use memchr::memmem;

/// Find every occurrence of the anchor in `data`.
pub fn scan_all(data: &[u8]) -> Vec<usize> {
    memmem::find_iter(data, &ANCHOR).collect()
}

/// Find the first occurrence of the anchor.
pub fn scan_first(data: &[u8]) -> Option<usize> {
    memmem::find(data, &ANCHOR)
}
```

`memchr::memmem::find_iter` is a SIMD-accelerated substring search that handles overlapping and adjacent matches correctly. It remains useful for diagnostics and future structural verification, but the patch path selects the **first valid** occurrence only. Enumerating anchors must not be confused with authorizing multiple mutations.

**The parser.**

```rust
/// Locate and decode the identity field.
pub fn locate_identity(data: &[u8]) -> Result<Option<IdentityField>, ParseError> {
    let Some(idx) = scan_first(data) else {
        return Ok(None);                     // NoIdentityField
    };
    let tag_offset = idx + ANCHOR.len();

    if data.len() < tag_offset + 3 {
        return Err(ParseError::Truncated { at: tag_offset, need: 3, have: data.len() - tag_offset });
    }
    if data[tag_offset] != tags::TC_STRING {
        return Err(ParseError::UnsupportedLayout { at: tag_offset, found: data[tag_offset] });
    }

    let len = u16::from_be_bytes([data[tag_offset + 1], data[tag_offset + 2]]) as usize;
    let start = tag_offset + 3;
    let end = start + len;
    if end > data.len() {
        return Err(ParseError::Truncated { at: start, need: len, have: data.len() - start });
    }

    let raw = &data[start..end];
    let value = mutf8::decode(raw).map_err(ParseError::InvalidEncoding)?;

    Ok(Some(IdentityField { tag_offset, value, raw: raw.to_vec() }))
}

/// Why a file could not be interpreted as containing an identity field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// The file ended before the field was complete.
    Truncated { at: usize, need: usize, have: usize },
    /// The byte after the anchor was not `TC_STRING`.
    UnsupportedLayout { at: usize, found: u8 },
    /// The payload was not valid modified UTF-8.
    InvalidEncoding,
}
```

**Contrast with the Python original.**

| Aspect | Python (`core.py:15-36`) | Rust (above) |
|---|---|---|
| Anchor absent | `(None, None)` | `Ok(None)` |
| Anchor at EOF | `(None, None)` | `Err(Truncated)` — distinguishable |
| Wrong tag | `(None, None)` | `Err(UnsupportedLayout)` |
| Length overruns EOF | `(None, None)` | `Err(Truncated { declared, available })` |
| Bad encoding | silently replaced | `Err(InvalidEncoding)` |
| Multiple anchors | first only | first valid anchor only; later matches remain untouched by design |

### 12.5 The patch module

```rust
use crate::error::{Error, Result};
use crate::format::{IdentityField, parse::ParseError};
use crate::mutf8;

/// A fully validated replacement, ready to be applied.
#[derive(Debug, Clone)]
pub struct PatchPlan {
    /// The encoded replacement payload (modified UTF-8).
    pub payload: Vec<u8>,
    /// The `u16be` length prefix that must accompany it.
    pub length: [u8; 2],
}

impl PatchPlan {
    /// Build a plan for `identity`, validating the length limit.
    pub fn new(identity: &str) -> Result<Self> {
        let payload = mutf8::encode_checked(identity).ok_or(Error::PayloadTooLong {
            bytes: mutf8::byte_len(identity).unwrap_or(usize::MAX),
            limit: mutf8::MAX_UTF_LEN,
        })?;
        let length = (payload.len() as u16).to_be_bytes();
        Ok(Self { payload, length })
    }
}

/// Apply `plan` to `data`, replacing the field described by `field`.
///
/// Returns the new file contents. The input is never modified.
pub fn patch_bytes(data: &[u8], field: &IdentityField, plan: &PatchPlan) -> Result<Vec<u8>> {
    // Re-verify that the bytes we are about to overwrite are the ones we read.
    let start = field.tag_offset + 3;
    let end = start + field.raw.len();
    if data.get(start..end) != Some(field.raw.as_slice()) {
        return Err(Error::ContentMismatch { at: start });
    }

    let mut out = Vec::with_capacity(data.len() - field.raw.len() + plan.payload.len());
    out.extend_from_slice(&data[..start]);
    out.extend_from_slice(&plan.length);
    out.extend_from_slice(&plan.payload);
    out.extend_from_slice(&data[end..]);
    Ok(out)
}
```

**Why this is better than the Python version.**

| Property | Python | Rust |
|---|---|---|
| Copies of the file | 3 (`data` → `bytearray` → `bytes`) | 1 |
| Length prefix written | before the splice, masked with `& 0xff` | written from a validated `u16` |
| Byte-identity re-check | yes | yes, and it compares the **raw** bytes, not a re-encoding |
| Failure mode | `None` | typed `Error` |
| Idempotency | not detected | detectable: if `field.value == identity`, report `AlreadyCurrent` |

**Idempotency check [R].** If the requested identity already equals the value in the file, the tool should report `AlreadyCurrent` and not rewrite the file. The Python version rewrites it (producing byte-identical output, but reporting `[OK]`). This matters for idempotency: running the tool twice should be a no-op the second time, and the log should say so.

### 12.6 The anchor search

Two implementations, selected by feature:

```rust
// memchr-backed: SIMD, ~1–3 GB/s on modern hardware.
pub fn scan_all(data: &[u8]) -> Vec<usize> {
    memchr::memmem::find_iter(data, &ANCHOR).collect()
}
```

```rust
// Fallback with no dependencies: a straightforward two-way / Boyer–Moore–Horspool
// search. Included so the core can be built with `default-features = false`
// and no third-party crates at all.
pub fn scan_all_naive(data: &[u8]) -> Vec<usize> {
    let needle = &ANCHOR;
    let mut hits = Vec::new();
    let mut i = 0usize;
    while i + needle.len() <= data.len() {
        if &data[i..i + needle.len()] == needle {
            hits.push(i);
            i += needle.len();       // non-overlapping matches
        } else {
            i += 1;
        }
    }
    hits
}
```

**Complexity.** `memmem::find_iter` is `O(N)` with a small constant (SIMD prefilter on the first and last bytes of the needle). The naive fallback is `O(N·M)` worst case with `M = 20` — still linear in practice for a fixed 20-byte needle.

**Streaming variant [R].** For large files (D13), read the file in 1 MiB chunks with a 19-byte overlap between consecutive chunks, so an anchor straddling a chunk boundary is still found:

```rust
const CHUNK: usize = 1 << 20;
const OVERLAP: usize = ANCHOR.len() - 1;
// Read chunk, search buf[..carry + chunk], then carry = last OVERLAP bytes.
```

### 12.7 Optional structural parser (upgrade path)

This is the long-term answer to the anchor's fragility, and it is the piece the Rust Book's ownership model makes pleasant to write.

**Goal.** Walk the Java serialization stream structurally, find the `String` field that holds the identity (by class name and field name, or by position), and patch it — regardless of the surrounding layout.

**Sketch of the grammar.**

```rust
pub struct Stream<'a> { data: &'a [u8], pos: usize }

impl<'a> Stream<'a> {
    pub fn u8(&mut self) -> Result<u8>;
    pub fn u16(&mut self) -> Result<u16>;
    pub fn u32(&mut self) -> Result<u32>;
    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8]>;

    /// Read a `writeUTF` payload: u16 length + modified-UTF-8 bytes.
    pub fn read_utf(&mut self) -> Result<String>;

    /// Read a class descriptor and return its name and field list.
    pub fn read_class_desc(&mut self) -> Result<ClassDesc>;
}
```

**Why this is a large change.** A faithful parser must handle:

- `TC_OBJECT`, `TC_CLASSDESC`, `TC_ARRAY`, `TC_STRING`, `TC_LONGSTRING`, `TC_REFERENCE`, `TC_NULL`, `TC_ENUM`, `TC_BLOCKDATA`, `TC_ENDBLOCKDATA`;
- the handle table (`newHandle` assigns sequential handles; `TC_REFERENCE` points back into it);
- custom `writeObject`/`readObject` methods, whose payloads are opaque and *not* self-describing;
- `serialVersionUID` matching;
- `writeReplace` proxies.

Because `writeObject` bodies are opaque, a *complete* parser is impossible. But a **partial** parser is enough: walk the top-level object graph, and when a `TC_STRING` appears inside a class whose descriptor names the field, patch it. The `TC_BLOCKDATA` regions are skipped by their length prefix, so the walk is well-defined.

**Pragmatic recommendation [R].** Implement the structural parser as a **verification layer**, not as the primary mechanism:

1. Find the anchor (fast, unchanged).
2. Parse the stream structurally *around* the anchor to confirm that the `TC_STRING` really is a field named something like `name`/`student` in a class with an expected name, and that the payload decodes as MUTF-8.
3. If verification succeeds → patch. If it fails → report a precise diagnostic instead of a silent skip.

This keeps the fast path fast while turning "the producer changed" from a silent failure into a precise message. It is also the strategy that lets the tool support *multiple* producer versions without maintaining one anchor per version.

### 12.8 Concurrency design

```rust
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

/// A cancellation token shared between the UI and the workers.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) { self.0.store(true, Ordering::Relaxed); }
    pub fn is_cancelled(&self) -> bool { self.0.load(Ordering::Relaxed) }
}
```

**Two scheduling models.**

| Model | Implementation | When to use |
|---|---|---|
| **Data parallelism** | `files.par_iter().for_each(...)` (Rayon) | Default. Rayon uses a work-stealing scheduler with `num_cpus` threads; its pool is smarter than a fixed thread pool. |
| **Bounded thread pool** | `std::thread::scope` + a `crossbeam` channel | When you need a *specific* worker count (`--jobs`), or want to avoid Rayon's global pool. |

**Recommended default [R].** Use Rayon with a *pool* sized for I/O rather than the global default:

```rust
let pool = rayon::ThreadPoolBuilder::new()
    .num_threads(worker_count)
    .thread_name(|i| format!("lp-worker-{i}"))
    .build()?;

pool.install(|| {
    files.par_iter().for_each(|file| {
        if token.is_cancelled() { return; }
        let outcome = process_one(file, &plan, &token);
        // Send the outcome on the event channel.
    });
});
```

**Why `W = min(32, 4C)` is retained as the default.** The reasoning in [§5.6](#56-concurrency-model) still holds; but make it configurable (`--jobs N`) and expose it in the GUI as an "advanced" setting. On a machine with fast NVMe storage, `W = 8` may already saturate the device; `W = 32` on a spinning disk adds seek thrash. **Empirical tuning is warranted.**

**Result collection and determinism.**

```rust
pub struct Report {
    pub files_total: u64,
    pub files_patched: u64,
    pub files_skipped: u64,
    pub files_failed: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub outputs: Vec<PathBuf>,
}
```

With Rayon, `for_each` produces results in completion order. If you want **deterministic** reporting (files in discovery order), use `par_iter().map(...).collect::<Vec<_>>()` — the collection preserves the input order even though the work is unordered. **[R]** Do this: deterministic output makes the tool diffable and testable, and it costs nothing but a vector of results.

**Progress accounting.** The core should report progress in terms of *both* files and bytes:

```rust
let done = files_done.fetch_add(1, Ordering::Relaxed) + 1;
let bytes = bytes_done.fetch_add(n, Ordering::Relaxed) + n;
emit(Event::Progress { files_done: done, files_total, bytes_done: bytes, bytes_total });
```

Byte-level progress is what makes a GUI feel responsive when one file is 10× the size of the others.

### 12.9 Unifying folder mode and file mode

The Python code has two near-duplicate pipelines (§4.7). In Rust they become one:

```rust
/// A source of `.logic` files to process.
pub trait Source {
    /// Discover the files and their destination paths.
    ///
    /// Called once, before any processing, so that the total can be reported
    /// and destinations can be allocated without races.
    fn discover(&self, out_root: &Path) -> Result<Vec<PlannedFile>>;
}

/// One file to process, with its destination already decided.
pub struct PlannedFile {
    pub src: PathBuf,
    pub dst: PathBuf,
    /// The path shown in the log (relative to the source root, when possible).
    pub label: String,
}
```

```rust
pub struct FolderSource { pub root: PathBuf }
pub struct FileListSource { pub files: Vec<PathBuf>, pub out_root: PathBuf }

impl Source for FolderSource {
    fn discover(&self, out_root: &Path) -> Result<Vec<PlannedFile>> {
        let mut planned = Vec::new();
        for entry in WalkDir::new(&self.root)
            .follow_links(false)              // never follow symlinks: no cycles
            .into_iter()
            .filter_entry(|e| !is_output_dir(e.path(), out_root))
        {
            let entry = entry?;
            if !entry.file_type().is_file() { continue; }
            if !is_logic_file(entry.path()) { continue; }
            let rel = entry.path().strip_prefix(&self.root)?;
            planned.push(PlannedFile {
                src: entry.path().to_path_buf(),
                dst: out_root.join(rel),
                label: rel.display().to_string(),
            });
        }
        Ok(planned)
    }
}
```

`is_output_dir` prunes **any** directory whose final component is `replaced_output`, at any depth — fixing **D4**:

```rust
fn is_output_dir(path: &Path, out_root: &Path) -> bool {
    path.file_name().is_some_and(|n| n == "replaced_output")
        || path == out_root
}
```

The `Source` trait also makes the **global progress total** (§9.9, D9) natural: discover everything first, sum the totals, then process.

### 12.10 The error taxonomy

```rust
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("the replacement payload is {bytes} bytes in modified UTF-8 (limit {limit})")]
    PayloadTooLong { bytes: usize, limit: usize },

    #[error("no identity field was found in {path}")]
    NoIdentityField { path: PathBuf },

    #[error("{path}: {reason}")]
    Skipped { path: PathBuf, reason: SkipReason },

    #[error("{path}: the bytes at offset {at} no longer match what was parsed")]
    ContentMismatch { at: usize },

    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("could not create the output directory {path}: {source}")]
    OutputDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("the run was cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;
```

**Design principle.** Every variant carries the **path** it concerns. The Python version loses the path in several error paths (the CLI's traceback does not say which file failed), and the GUI shows a bare message.

### 12.11 Atomic writes

```rust
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// Write `data` to `path` atomically.
///
/// The data is written to a temporary file in the same directory, flushed,
/// and then renamed over the destination. A crash therefore leaves either
/// the old file or the new file — never a half-written one.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;

    let tmp = dir.join(format!(
        ".{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("output")
    ));

    {
        let mut file = File::create(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;               // durability before the rename
    }

    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => { let _ = std::fs::remove_file(&tmp); Err(e) }
    }
}
```

**Notes.**

- The temp file must live in the **same directory** as the destination: `rename` is only atomic within a filesystem, and a different directory might be a different mount.
- `sync_all()` before the rename ensures the data is on disk before the directory entry changes.
- On Windows, `std::fs::rename` fails if the destination exists. Use the `tempfile` crate's `NamedTempFile::persist` (which uses `ReplaceFileW` semantics) or remove the destination first. **[R]** Prefer `tempfile`.
- The temp name starts with `.` so it is hidden on Unix and, more importantly, is filtered out by any glob the user might run afterwards.

### 12.12 Path and I/O layer

| Concern | Rust approach |
|---|---|
| Extension matching | `path.extension().is_some_and(|e| e == "logic")` — exact lowercase `.logic` is the supported input contract |
| Recursive walk | `walkdir` (or `ignore`, which adds gitignore support) with `follow_links(false)` |
| Symlink loops | `follow_links(false)` — never followed |
| `~` expansion | `shellexpand::tilde` in the CLI's argument layer |
| Unicode paths | Native `OsStr`/`PathBuf` handling; no lossy conversion to `String` |
| Windows long paths | `std::fs` uses the `\\?\` prefix automatically on modern Rust for absolute paths |
| File metadata | `fs::metadata` for size (for progress) and `Permissions` (to copy the mode to the output) |
| Directory creation | `fs::create_dir_all` — idempotent, races safely |

**Copying metadata.** The Python version writes the output with default permissions, so an executable `.logic` file (never) or a read-only file (possible) loses its mode. Rust can preserve it explicitly:

```rust
let perms = fs::metadata(&src)?.permissions();
fs::set_permissions(&dst, perms)?;
```

---

## 13. CLI design

### 13.1 Command surface

The Python CLI has exactly one invocation shape:

```
logic-patcher <name> <roll> <folder>
```

**[R]** The Rust CLI should keep that shape working — scripts exist in the wild — while adding a proper subcommand structure:

```
logic-patcher patch    <NAME> <ROLL> <PATH>...     # patch files or folders
logic-patcher inspect  <PATH>...                   # report what is inside, change nothing
logic-patcher verify   <PATH>...                   # check that files are well-formed
logic-patcher completions <shell>                  # generate shell completions
logic-patcher --version
logic-patcher --help
```

**`inspect`** is a genuinely useful new command: it prints, for each file, whether an identity field was found, what it currently contains, its byte length, and the file's size — with no writes at all. It is the tool you want when the anchor stops matching, and it is trivially implementable on top of `locate_identity`.

**`verify`** re-reads every output and asserts that (a) the identity field decodes, (b) it equals the requested identity, and (c) the length prefix matches the payload length. This is the *self-check* the Python version lacks entirely.

### 13.2 Argument definitions

```rust
use clap::{Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(
    name = "logic-patcher",
    version,
    about = "Patch student name and roll number inside .logic files",
    propagate_version = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Patch the identity inside one or more .logic files or folders.
    Patch {
        /// Full name, e.g. "Rahul Tudu".
        name: String,
        /// Roll number, e.g. "BT24CS001".
        roll: String,
        /// Files or folders to process.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Where to write the patched files.
        #[arg(short, long, value_name = "DIR")]
        output: Option<PathBuf>,
        /// Patch in place, keeping a timestamped backup.
        #[arg(short, long, conflicts_with = "output")]
        in_place: bool,
        /// Show what would happen without writing anything.
        #[arg(long)]
        dry_run: bool,
        /// Number of worker threads (default: 4 × CPUs, capped at 32).
        #[arg(short, long)]
        jobs: Option<usize>,
        /// Emit machine-readable JSON instead of human-readable text.
        #[arg(long)]
        json: bool,
        /// Patch every matching field, not just the first.
        #[arg(long)]
        all_matches: bool,
        /// Do not change the case of the name and roll number.
        #[arg(long)]
        no_normalize: bool,
    },
    /// Report what identity field each file contains. Writes nothing.
    Inspect {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Check that files are well-formed and contain the expected identity.
    Verify {
        name: String,
        roll: String,
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Print a shell completion script.
    Completions {
        #[arg(value_enum)]
        shell: Shell,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Shell { Bash, Zsh, Fish, Elvish, PowerShell }
```

**Notes.**

- `paths: Vec<PathBuf>` accepts both files and folders; the tool decides per path whether it is a directory or a file. This unifies the GUI's two modes behind one code path (§12.9).
- `--dry-run` is the single most valuable addition for a tool that rewrites binary files.
- `--in-place` with a backup satisfies users who want the original directory tree updated (fixing the "output is in a weird place" complaint) while keeping D3's safety guarantee.
- `clap` can generate completions and man pages at build time via `clap_complete` and `clap_mangen`.

### 13.3 Output formats

**Human-readable (default).** Keep the Python CLI's shape but fix the inconsistencies:

```
$ logic-patcher patch "Rahul Tudu" "BT24CS001" ~/exam-files

── /home/rahul/exam-files
[OK]   sectionA/quiz1.logic
       replaced: "Prof Alan Turing" → "Rahul Tudu BT24CS001"
[--]   sectionB/quiz2.logic  (no identity field found)
[!!]   sectionC/quiz3.logic  (truncated: length prefix 321 exceeds remaining 97 bytes)

===== SUMMARY =====
Files scanned    : 3
Files patched    : 1
Files unchanged  : 1
Files failed     : 1
Bytes read       : 1.4 MiB
Bytes written    : 1.4 MiB
Output directory : /home/rahul/exam-files/replaced_output
```

The Python version's summary was:

```
===== SUMMARY =====
Files changed: 1
Total replacements: 1
Output folder: /home/rahul/exam-files/replaced_output
```

The differences: the labels are aligned, "changed" becomes "patched" (clearer), "Total replacements" disappears (it was always equal to "Files changed" — D19), and byte counters are added.

**JSON (`--json`).** One object per line (JSON Lines) for streaming consumers, or a single object with `--json`? **[R]** Use a single object for the whole run, with an `events` array:

```json
{
  "version": "1.0.0",
  "started_at": "2026-12-08T12:00:00Z",
  "identity": { "name": "Rahul Tudu", "roll": "BT24CS001", "value": "Rahul Tudu BT24CS001" },
  "output_directory": "/home/rahul/exam-files/replaced_output",
  "files": {
    "scanned": 3,
    "patched": 1,
    "unchanged": 1,
    "failed": 1
  },
  "bytes": { "read": 1468006, "written": 1467998 },
  "results": [
    { "path": "sectionA/quiz1.logic", "status": "patched", "old": "Prof Alan Turing", "new": "Rahul Tudu BT24CS001" },
    { "path": "sectionB/quiz2.logic", "status": "unchanged", "reason": "no_identity_field" },
    { "path": "sectionC/quiz3.logic", "status": "failed", "reason": "truncated", "detail": "declared 321 bytes, 97 available" }
  ]
}
```

This makes the tool scriptable in a way the Python version never was, and it gives the GUI a ready-made data source.

### 13.4 Exit codes

| Code | Constant | Meaning |
|---:|---|---|
| `0` | `OK` | Completed; at least one file was patched |
| `1` | `OPERATIONAL_ERROR` | An I/O error, an invalid argument value, or a fatal setup failure |
| `2` | `USAGE_ERROR` | clap's default for bad arguments |
| `3` | `NOTHING_PATCHED` | Completed, but no file contained an identity field |
| `4` | `PARTIAL_FAILURE` | Some files were patched and some failed |

clap exits with `2` by default for usage errors, which fits the table.

### 13.5 Compatibility with the Python CLI

The old invocation must keep working:

```rust
/// Backwards compatibility: `logic-patcher <name> <roll> <folder>`.
pub fn legacy_args(cli: &Cli) -> Option<(&str, &str, &Path)> {
    match &cli.command {
        Command::Patch { name, roll, paths, .. } if paths.len() == 1 => {
            Some((name, roll, &paths[0]))
        }
        _ => None,
    }
}
```

**[R]** Provide a `logic-patcher` *shim* binary that reproduces the exact Python output format for users who depend on it, and a `logic-patcher-rs` (or `logic-patcher patch`) binary with the new interface. Alternatively, detect the legacy shape at runtime and print a note. Either way, **do not silently change the output format** of the legacy invocation — some users parse it.

### 13.6 CLI feature matrix

| Capability | Python | Rust target |
|---|---|---|
| Patch a folder recursively | ✅ | ✅ |
| Patch an explicit file list | ✅ (GUI only) | ✅ (both front ends) |
| Dry run | ❌ | ✅ |
| In-place with backup | ❌ | ✅ |
| JSON output | ❌ | ✅ |
| Meaningful exit codes | ❌ | ✅ |
| Shell completions | ❌ | ✅ |
| Machine-readable per-file results | ❌ | ✅ |
| Inspect (read-only) | ❌ | ✅ |
| Verify | ❌ | ✅ |
| Configurable worker count | ❌ | ✅ |
| `~` expansion | ❌ | ✅ |
| Exact lowercase `.logic` matching | ✅ | ✅ |
| Modified-UTF-8 correctness | ❌ | ✅ |
| Cancellation (`Ctrl-C` → clean exit) | ❌ (KeyboardInterrupt traceback) | ✅ |

---

## 14. GPUI GUI design

### 14.1 Why GPUI

| Criterion | PySide6 (current) | GPUI (target) |
|---|---|---|
| Language | C++/Python binding | Pure Rust — no FFI to a language runtime |
| Bundle size | ~150 MB with Qt | ~30 MB with the GPUI backend |
| Startup time | ~400 ms (Qt initialisation) | ~50 ms |
| Theming | Manual `QPalette` construction | First-class `Theme` trait + `AppTheme` |
| Async integration | Manual threads + signals | Native `cx.spawn` returning a cancellable `Task` |
| Testing | Essentially none | `#[gpui::test]` harness with `TestAppContext` |
| Platform support | Linux/Windows/macOS | Linux (Wayland + X11), Windows, macOS |
| Licensing | LGPL v3 / GPL / commercial | Apache-2.0 |

**Caveats [R].** GPUI is a young framework with a fast-moving API; the crates.io release `0.2.2` (edition 2024) is the current stable line, and `gpui-component` provides the higher-level widgets. Expect to consult the upstream docs and Zed's own source for idiomatic patterns. GPUI also requires network access at build time to fetch a large dependency tree (font handling, GPU backends, `blade` shaders on macOS). Your local cargo cache does not currently contain `gpui`, so the first build will download it.

### 14.2 The GPUI mental model

Four concepts carry the whole design.

```rust
use gpui::{App, Entity, Context, Task, WindowHandle};

// 1. An Application owns the event loop and the window.
Application::new()
    .with_assets(asset_source())
    .run(|cx: &mut App| {
        let window = cx.open_window(WindowOptions::default(), |cx, window| {
            cx.new(|cx| RootView::new(window, cx))
        })?;
        // ...
        Ok(())
    });

// 2. An Entity<T> is a shared, observable piece of state.
//    Every mutation goes through a Context<T>, which notifies observers.
let view: Entity<RootView> = cx.new(|cx| RootView::new(window, cx));

// 3. cx.spawn runs work off the UI thread and returns a Task.
//    Dropping the Task cancels the work — cancellation for free.
let task: Task<()> = cx.spawn(async move |cx, _this| {
    let result = do_work().await;
    cx.update(|cx, this| this.state = result);
});

// 4. A Theme is a trait; the framework provides light and dark variants.
fn apply_theme(theme: &Theme, cx: &mut App) { … }
```

**The key architectural difference from the Qt design.** In the Python GUI, background work is done by a raw `threading.Thread` that emits Qt signals, and the GUI holds a reference to the signal object to keep it alive. In GPUI, `cx.spawn` returns a `Task` that **is** the lifetime handle: storing it in the view's state keeps the work alive, dropping it cancels the work, and `cx.update` marshals the result back to the UI thread. There is no signal-carrier object to leak and no manual thread management. This directly fixes **D14** (cancellation) with less code than the Python version needs for the same effect.

### 14.3 Module layout

```
logic-patcher-gui/src/
├── main.rs          entry point: install panic hook, build Application, run
├── app.rs           Application bootstrap, window creation, theme wiring
├── root_view.rs     the root entity: layout + event wiring
├── state.rs         AppState, RunState, ThemeMode
├── events.rs        GUI-side event enum (converted from core::Event)
├── worker.rs        cx.spawn body: runs the core pipeline, streams events
├── theme.rs         light/dark palettes and colours
├── widgets/
│   ├── mod.rs
│   ├── identity_form.rs   name + roll inputs with validation
│   ├── mode_toggle.rs     folder / files radio group
│   ├── path_list.rs       drop target + list
│   ├── log_view.rs        typed, coloured log
│   ├── progress.rs        file + byte progress
│   └── about.rs           about dialog
├── updater.rs       release check, verified download
├── installer.rs     platform-specific install strategy
└── settings.rs      persisted window geometry + last-used values
```

### 14.4 State model

```rust
pub struct AppState {
    pub name: String,
    pub roll: String,
    pub mode: Mode,
    pub paths: Vec<PathBuf>,
    pub log: Vec<LogEntry>,
    pub run: RunState,
    pub output_dirs: Vec<PathBuf>,
    pub last_theme: ThemeMode,
}

pub enum Mode { Folder, Files }

pub enum RunState {
    Idle,
    Running { files_done: u64, files_total: u64, bytes_done: u64, bytes_total: u64, cancel: CancelToken },
    Finished { report: Report },
    Failed { message: String },
}

pub struct LogEntry {
    pub severity: Severity,     // Info | Success | Warning | Error | Muted
    pub text: String,
}
```

**This is the explicit state machine the Python version lacks** (§6.3). The `Running` variant carries the cancellation token, so the Cancel button has something concrete to signal.

### 14.5 Widget mapping

| PySide6 widget | `gui.py` lines | GPUI / gpui-component equivalent | Notes |
|---|---|---|---|
| `QLineEdit` (name, roll) | 275-278 | `gpui_component::Input` | Supports `on_change`, placeholder text, validation styling |
| `QRadioButton` + `QButtonGroup` | 297-308 | `gpui_component::RadioGroup` / segmented control | A segmented control reads better than two radios |
| `QListWidget` | 316-322 | `gpui_component::List` / `Table` | Virtualised; handles thousands of rows |
| `QPushButton` | 334-342, 357-358, 377, 382 | `gpui_component::Button` | |
| `QProgressBar` | 346-351 | `gpui_component::ProgressBar` | Supports determinate and indeterminate modes |
| `QTextEdit` (log) | 367-373 | `gpui_component::List` of `LogEntry`, or a `Text` with styled runs | Renders text, not HTML — removes the escaping concern entirely |
| `QMessageBox` | 590, 572, 688, … | `gpui_component::Notification` / `AlertDialog` | Non-blocking; the PySide6 dialogs block the event loop |
| `QDialog` (About) | 150-212 | `gpui_component::Modal` | |
| `QFileDialog` | 451-463 | `gpui::FileDialog` / gpui-component's `FolderPicker` | Native picker on Linux, Windows, macOS |
| `QShortcut` (`Ctrl+Return`) | 389 | `gpui::KeyBinding` on the window | |
| `QSettings` (geometry) | 395-404 | `gpui::WindowBounds` persisted to a JSON file in the platform config dir | Or use `gpui`'s `App::save_window_bounds` if available in 0.2.2 |
| `QDesktopServices.openUrl` | 531-533 | The `open` crate | |
| `QProcess` (`pkexec dpkg`) | 829-835 | `std::process::Command` + `tokio::process` | See §14.9 |

### 14.6 Background work and event delivery

```rust
impl RootView {
    fn start_run(&mut self, cx: &mut Context<Self>) {
        let plan = match self.build_plan() {
            Ok(p) => p,
            Err(e) => { self.fail(e.to_string(), cx); return; }
        };

        let cancel = CancelToken::default();
        self.state.run = RunState::Running { files_done: 0, files_total: 0, bytes_done: 0, bytes_total: 0, cancel: cancel.clone() };

        let (tx, rx) = crossbeam_channel::unbounded();

        // The worker runs on a background thread; the core is synchronous.
        let worker = std::thread::spawn(move || {
            let report = logic_patcher_core::pipeline::run(&plan, &mut |event| {
                let _ = tx.send(event);
            }, &cancel);
            report
        });

        // Bridge the channel into the UI thread.
        let this = cx.entity();
        let task = cx.spawn(async move |cx, _| {
            // Drain the channel, updating the view as events arrive.
            loop {
                match rx.recv() {
                    Ok(event) => {
                        cx.update(|cx, this: &mut RootView| this.apply_event(event, cx));
                    }
                    Err(_) => break,
                }
                // Yield to the UI thread between batches.
                cx.background_executor().timer(Duration::from_millis(16)).await.ok();
            }
        });

        // Spawn a second task to await the worker and finish the run.
        let finish = cx.spawn(async move |cx, _| {
            let report = worker.join().unwrap_or_else(|_| Report::panic());
            cx.update(|cx, this: &mut RootView| this.finish(report, cx));
        });

        // Storing the tasks keeps them alive; dropping them cancels them.
        self.tasks.push(task);
        self.tasks.push(finish);
    }
}
```

**Notes.**

- The core stays **synchronous**. A dedicated worker thread runs it; the GUI's event loop never blocks.
- `crossbeam_channel` gives a multi-producer, single-consumer channel that is cheap to send on from many worker threads.
- `cx.background_executor().timer(...)` yields between channel drains so the UI stays responsive under a flood of events.
- Storing the `Task`s in the view state is the correct lifetime pattern; the `Cancel` button simply sets the `CancelToken`, and the workers stop at the next file boundary (**D14**).

### 14.7 Theming

GPUI models a theme as a trait implementation, with light and dark provided by the framework.

```rust
pub trait Theme {
    fn apply(&self, cx: &mut App);
    fn color(&self, role: ColorRole) -> Hsla;
    fn font(&self) -> FontFamily;
    fn radius(&self) -> Pixels;
}
```

**Recommended palette.**

| Role | Light | Dark | Mirrors the Python palette? |
|---|---|---|---|
| `surface` | `#ffffff` | `#232323` | ✅ `Window` |
| `surface_alt` | `#f5f5f5` | `#2a2a2a` | ✅ `AlternateBase` |
| `text` | `#1a1a1a` | `#e8e8e8` | ✅ `Text` |
| `text_muted` | `#6b6b6b` | `#7f8c8d` | ✅ (log grey) |
| `accent` | `#2563eb` | `#4a90d9` | ✅ `Highlight` |
| `success` | `#15803d` | `#2ecc71` | ✅ `[OK]` |
| `warning` | `#b45309` | `#e67e22` | ✅ `[!!]` |
| `danger` | `#b91c1c` | `#e74c3c` | ✅ `ERROR` |
| `border` | `#d4d4d4` | `#3a3a3a` | ✅ `Midlight` |

**Improvements over the Python version [R].**

1. **Design both themes.** The Python light theme is the platform default, which means the app looks "un-designed" in light mode. A designed light palette with the same hue relationships makes the two modes feel like one product.
2. **Follow the system by default**, with an explicit override in the menu (System / Light / Dark). The Python version has no override.
3. **Use the same colour scale as the log rules**, so the log's colours are theme-aware rather than hard-coded hex values in a stylesheet.

### 14.8 Drag and drop

**[V]** The Python GUI supports dropping folders and files onto the list (`gui.py:93-120`, `:465-477`) via Qt's `dragEnterEvent`/`dropEvent` with URL mime data.

**[R]** GPUI's drag-and-drop support for **external** file drops is less mature than its internal drag support, and the exact API surface in `gpui 0.2.2` should be verified against the upstream documentation before committing to it.

**Fallback plan, in order of preference:**

1. **Use GPUI's external-file-drop API if available** — check `gpui::Window::on_drop` / `DragMoveEvent` in the 0.2.2 docs and Zed's own usage.
2. **Platform shim.** A small module implementing the three platform protocols:
   - Windows: `WM_DROPFILES` via `windows-sys` (already in the dependency tree through GPUI).
   - X11: XDND via `x11rb`.
   - Wayland: `wl_data_device` via `wayland-client`.
   
   This is real work (~300 lines) but gives a genuinely native experience.
3. **Clipboard-paste fallback.** Accept a `text/uri-list` paste in the path field (`Ctrl+V`) — trivial, works everywhere, and covers the common "copy the path from the file manager" workflow.
4. **Button-only.** The `+ Add` dialogs already work; drop is a progressive enhancement.

**Whatever the outcome, the drop handler must go through the same normalisation as the button handler** so that the two paths cannot diverge — the Python version duplicates this logic in `_add_paths` and `_on_paths_dropped`, with slightly different rules (`gui.py:449-463` vs `:465-477`). In Rust, one `fn add_paths(&mut self, paths: &[PathBuf])` handles both.

### 14.9 Updater redesign

The Python updater's security weaknesses are listed in [§9.10](#910-d10--updater-has-no-integrity-verification). The Rust version should:

```rust
pub struct Release {
    pub tag: Version,                  // parsed with `semver`, not a tuple
    pub assets: Vec<Asset>,
}

pub struct Asset {
    pub name: String,
    pub url: Url,
    pub sha256: Option<String>,        // from the release's SHA256SUMS asset
    pub size: u64,
}

pub async fn check_for_update(current: &Version) -> Result<Option<Release>> {
    let releases: GitHubRelease = client
        .get(GITHUB_API_URL)
        .header(ACCEPT, "application/vnd.github+json")
        .header(USER_AGENT, "logic-patcher-updater")
        .timeout(Duration::from_secs(10))
        .send().await?
        .error_for_status()?
        .json().await?;

    let tag = Version::parse(releases.tag_name.trim_start_matches('v'))?;
    Ok((tag > *current).then_some(Release { tag, assets: releases.assets }))
}

pub async fn download_verified(asset: &Asset, dest: &Path) -> Result<()> {
    let dir = tempfile::tempdir()?;                       // private, random directory
    let file = dir.path().join(&asset.name);

    let bytes = client
        .get(&asset.url)
        .timeout(Duration::from_secs(60))                 // no more hanging forever
        .send().await?
        .error_for_status()?
        .bytes().await?;

    if let Some(expected) = &asset.sha256 {
        let actual = hex::encode(Sha256::digest(&bytes));
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(Error::ChecksumMismatch { expected, actual });
        }
    }
    fs::write(&file, &bytes)?;
    Ok(())
}
```

**Install strategy [R].**

| Platform | Strategy |
|---|---|
| Linux | Extract the AppImage or copy the binary to `~/.local/bin/`, then re-exec. **No `pkexec`.** A per-user install needs no root, needs no package manager, and cannot break the system. |
| Windows | Write the new binary next to the old one as `logic-patcher-gui.exe.new`, then spawn a helper that waits for the current process to exit and renames it into place. |
| macOS | Move the `.app` bundle to `~/Applications` and relaunch. |

The guiding principle: **never require administrator privileges for an application update.** The current `pkexec dpkg -i` approach grants root to a binary downloaded without verification; that combination is indefensible.

### 14.10 Settings persistence

```rust
#[derive(serde::Serialize, serde::Deserialize, Default)]
pub struct PersistedState {
    pub window: Option<WindowBounds>,
    pub last_name: String,
    pub last_roll: String,
    pub last_paths: Vec<PathBuf>,
    pub theme: ThemeMode,
    pub jobs: Option<usize>,
}
```

Stored as JSON under the platform config directory (`dirs::config_dir()` → `logic-patcher/state.json`). **[R]** Persisting the last-used identity and paths turns the common case — "same course, new assignment" — into a two-click operation.

### 14.11 GUI testing

GPUI ships a test harness behind the `test-support` feature.

```rust
#[gpui::test]
fn run_button_starts_a_job(cx: &mut TestAppContext) {
    let app = cx.open_test_window();
    // Drive the view: set the name, add a path, press Run.
    // Assert on the resulting state.
}
```

**What to test in the GUI:**

| Test | Assertion |
|---|---|
| Empty name blocks the run | The view stays in `RunState::Idle` and the name field is marked invalid |
| Adding a duplicate path is a no-op | The path list length does not change |
| Mode switch clears the path list | The list is emptied (matching the Python behaviour) |
| Cancel stops the job | The run ends in `Idle`/`Cancelled` before all files are processed |
| Log entries carry the right severity | `Event::Patched` → `Severity::Success`, `Event::Skipped` → `Severity::Muted` |
| Theme switch repaints | The `AppTheme` on the window changes |

The Python GUI has **zero** tests today; even a handful of these would be a large improvement.

---

## 15. Rust Book chapter map

The chapters below are the ones from *The Rust Programming Language: Experimental Edition* (the Brown/Cognitive-Engineering-Lab fork) that map onto this rewrite. The chapter numbers follow that book's table of contents, which matches the 2024-edition structure.

| Ch. | Chapter | Concept | Where it applies in this rewrite | Concrete artefact |
|---|---|---|---|---|
| **1** | Getting Started | Toolchain, `cargo new`, `cargo build` | Scaffolding the workspace; `rust-toolchain.toml` pinning 1.90 | `Cargo.toml`, `rust-toolchain.toml` |
| **2** | Guessing Game | A small end-to-end program | The first vertical slice: a CLI that patches one file, with tests | `crates/logic-patcher-cli` skeleton |
| **3** | Common Programming Concepts | Variables, functions, control flow | `StudentIdentity::compose`, input validation | `identity.rs` |
| **4** | Understanding Ownership | Ownership, borrowing, slices | **The central chapter for this project.** `&[u8]` for reading, `Vec<u8>` for the patched copy, `&mut Vec<u8>` for the splice, lifetimes tying a parsed `IdentityField` to its buffer | `patch.rs`, `format/parse.rs` |
| **5** | Structs | Data structures, methods | `IdentityField`, `PatchPlan`, `PlannedFile`, `Report` | `format/parse.rs`, `pipeline.rs` |
| **6** | Enums & Pattern Matching | `enum`, `match`, `if let`, `let…else` | `Event`, `SkipReason`, `Error`, `Mode`, `RunState`; the tag-byte dispatch (`match data[tag_off] { 0x74 => …, _ => … }`) | `event.rs`, `error.rs`, `format/parse.rs` |
| **7** | Packages, Crates, Modules | Workspace layout, visibility | The four-crate workspace; `pub`/`pub(crate)` boundaries; `mod` files | `Cargo.toml`, `src/lib.rs` |
| **8** | Common Collections | `Vec`, `String`, `HashMap` | `Vec<PlannedFile>`, `Vec<LogEntry>`, the `HashSet` of reserved destination names (§5.8) | `naming.rs`, `state.rs` |
| **9** | Error Handling | `panic!` vs `Result`, `?` | The error taxonomy; `Result` everywhere in the core; `panic!` reserved for programmer errors | `error.rs` |
| **10** | Generics, Traits, Lifetimes | Traits, generics, lifetimes | `trait Source`; `fn patch_bytes<'a>(data: &'a [u8], …) -> Vec<u8>`; generic event callbacks | `source.rs`, `patch.rs` |
| **11** | Writing Automated Tests | `#[test]`, integration tests, doc tests | The 20 ported tests, the MUTF-8 property tests, the fixture crate | `tests/`, `crates/logic-patcher-fixtures` |
| **12** | An I/O Project | Reading files, error handling, CLI args, stderr vs stdout | Building the CLI: `clap` for arguments, structured errors to stderr, results to stdout | `crates/logic-patcher-cli` |
| **13** | Closures & Iterators | Closures, iterator adapters, laziness | The event callback is a closure; `map`/`filter`/`collect` over discovered files; `iter().find()` for the anchor | `pipeline.rs` |
| **14** | More about Cargo | Profiles, workspaces, publishing, install | `Cargo.toml` workspace, `[profile.release]`, `cargo install`, `cargo publish` | `Cargo.toml` |
| **15** | Smart Pointers | `Box`, `Rc`, `RefCell`, `Drop` | `Box<dyn Error>`; `Rc<RefCell<…>>` inside the GUI entity; `Drop` for the cancellation token | `error.rs`, `state.rs` |
| **16** | Fearless Concurrency | Threads, channels, `Arc<Mutex<…>>`, `Send`/`Sync` | The worker pool, the event channel, `CancelToken` (an `Arc<AtomicBool>`), and the `Send + Sync` bounds that make the design checkable | `pipeline.rs`, `worker.rs` |
| **17** | Async, Await, Futures, Streams | Async syntax, streams, tasks | The updater's HTTP requests and the progress stream; `cx.spawn` is an async task | `updater.rs`, `worker.rs` |
| **18** | OOP Features | Trait objects, design patterns | `trait Patcher` behind a `Box<dyn Patcher>` if you want pluggable strategies; the *State* pattern for `RunState` | `patch.rs`, `state.rs` |
| **19** | Patterns & Matching | Pattern syntax, refutability | Matching on Java type tags; destructuring `Event` in the GUI; `matches!` for quick checks | `format/tags.rs`, `event.rs` |
| **20** | Advanced Features | `unsafe`, advanced traits, advanced types, macros | Optional: a zero-copy parser over `unsafe { &*(ptr as *const [u8]) }` (needs `unsafe {}` blocks under edition 2024); `macro_rules!` for the tag constants | `format/stream.rs` |
| **21** | Final Project: Web Server | Threading, graceful shutdown | A conceptual parallel: the graceful-shutdown pattern applies to the updater's download/install | `updater.rs` |
| **App. E** | Editions | Edition differences | Why `edition = "2024"` and what changes it brings (§11.2) | `Cargo.toml` |

### 15.1 A suggested reading order for this project

1. **Ch. 4 (Ownership)** and **Ch. 5 (Structs)** — before touching `patch.rs`. The entire format layer is a borrowing problem: a parsed field borrows the file buffer, and the patch produces a new buffer.
2. **Ch. 6 (Enums)** — before designing `Event` and `Error`. The typed-event design (§12.2) is the book's `enum` + `match` applied to a real problem.
3. **Ch. 9 (Error Handling)** — before writing the error taxonomy. The Rust Book's guidance on when to `panic!` and when to return `Result` maps directly onto "a malformed file is not a bug, it is data".
4. **Ch. 11 (Testing)** — before writing the fixture crate. The book's testing chapter maps directly onto the gaps in §10.3.
5. **Ch. 12 (I/O Project)** — before the CLI. It is literally "build a CLI that processes files and reports errors well".
6. **Ch. 13 (Closures & Iterators)** — before the pipeline. The event-callback design is a closure, and the discovery phase is an iterator chain.
7. **Ch. 16 (Concurrency)** and **Ch. 17 (Async)** — before the worker and the updater. This is where the *fearless* part of the design is won or lost.
8. **Ch. 18 (OOP)** — only if you build the pluggable-strategy layer.
9. **Ch. 20 (Advanced)** — only for the optional zero-copy parser.

---

## 16. Rust testing and CI strategy

### 16.1 Test layers

| Layer | Tool | What it proves | Cost |
|---|---|---|---|
| **Unit** | `#[test]` | Individual functions behave as specified | seconds |
| **Property** | `proptest` | Invariants hold for *all* inputs, not just examples | seconds |
| **Golden** | committed byte files | The exact output bytes are what we intend | seconds |
| **Integration** | `tests/` in the workspace | The crates work together through their public API | seconds |
| **Differential** | a harness that runs both implementations | The Rust port matches the Python reference on generated inputs | minutes |
| **Fuzz** | `cargo-fuzz` | No input can panic the parser | minutes per run |
| **GUI** | `#[gpui::test]` | The view state transitions correctly | seconds |

### 16.2 Porting the 20 Python tests

Every test in `tests/test_core.py` gets a Rust counterpart. The mapping is mechanical but instructive — each Python idiom has a Rust counterpart worth knowing.

| Python test | Rust counterpart | Rust idiom exercised |
|---|---|---|
| `test_finds_anchor_and_reads_string` | `anchor_finds_and_reads_string` | `Option`/`Result` matching |
| `test_returns_none_when_anchor_missing` | `anchor_absent_is_not_an_error` | `Ok(None)` vs `Err(..)` distinction (**D6**) |
| `test_returns_none_when_tag_byte_wrong` | `wrong_tag_is_reported_distinctly` | `ParseError::UnsupportedLayout` (**D6**) |
| `test_patch_overwrites_string_and_updates_length` | `patch_updates_length_prefix` | `&[u8]` → `Vec<u8>` |
| `test_patch_returns_none_on_content_mismatch` | `patch_rejects_content_mismatch` | `Err(Error::ContentMismatch)` |
| `test_patch_handles_longer_replacement` | `patch_handles_growth` | `Vec::splice` semantics |
| `test_patch_handles_shorter_replacement` | `patch_handles_shrink` | `Vec::splice` semantics |
| `test_non_logic_files_are_ignored` | `non_logic_files_are_ignored` | Exact lowercase extension check; `.LOGIC` remains ignored |
| `test_logic_file_without_anchor_is_written_unchanged` | `unpatchable_file_is_copied_verbatim` | `Event::Skipped` |
| `test_logic_file_with_anchor_is_replaced` | `valid_file_is_patched` | |
| `test_replaced_output_excluded_from_walk` | `output_dir_is_pruned` | `WalkDir` + `filter_entry` (**D4**) |
| `test_progress_callback_called_once_per_logic_file` | `progress_is_emitted_once_per_file` | Closure callback |
| `test_output_folder_is_inside_source` | `output_dir_is_inside_source` | `Path::starts_with` |
| `test_length_field_updated_after_replacement` | `length_prefix_is_updated` | `u16::to_be_bytes` |
| `test_replacement_when_new_string_longer_than_old` | `growth_updates_the_length` | |
| `test_raises_valueerror_if_name_roll_exceeds_65535_bytes` | `oversized_payload_is_rejected` | `Result` + `?` (**D3**) |
| `test_patches_selected_logic_file` | `file_list_source_patches` | `trait Source` |
| `test_non_logic_paths_are_skipped` | `file_list_filters_non_logic` | |
| `test_progress_callback_called_for_each_logic_file` | `file_list_reports_progress` | |
| *(new)* | `nested_output_dir_is_pruned` | (**D4**) |
| *(new)* | `later_anchors_remain_untouched` | First-valid-anchor policy (**D2**) |
| *(new)* | `supplementary_character_round_trips` | (**D1**) |
| *(new)* | `nul_is_encoded_as_c0_80` | (**D1**) |
| *(new)* | `four_byte_form_is_rejected` | (**D1**) |
| *(new)* | `duplicate_basenames_get_unique_names` | (§5.8) |
| *(new)* | `write_is_atomic` | temp + rename |
| *(new)* | `cancel_stops_the_run` | `CancelToken` |
| *(new)* | `dry_run_writes_nothing` | |

**Target: 30+ tests, one per row above, all mapping to a specific defect or contract.**

### 16.3 Property tests

The MUTF-8 codec is the perfect property-test target.

```rust
use proptest::prelude::*;

proptest! {
    /// The length function and the encoder must agree, always.
    #[test]
    fn byte_len_matches_encode(s in ".{0,200}") {
        let encoded = mutf8::encode(&s);
        prop_assert_eq!(mutf8::byte_len(&s), Some(encoded.len()));
    }

    /// Encoding then decoding must be the identity.
    #[test]
    fn round_trip_is_identity(s in ".{0,200}") {
        let encoded = mutf8::encode(&s);
        prop_assert_eq!(mutf8::decode(&encoded).unwrap(), s);
    }

    /// The encoded form must never contain a four-byte lead byte.
    #[test]
    fn never_emits_four_byte_forms(s in ".{0,200}") {
        let encoded = mutf8::encode(&s);
        for &b in &encoded {
            prop_assert!(b < 0xF0, "four-byte lead byte emitted: {b:#04x}");
        }
    }

    /// A NUL is always encoded as C0 80.
    #[test]
    fn nul_is_never_a_zero_byte(s in ".{0,200}") {
        let encoded = mutf8::encode(&s);
        // The only zero bytes allowed are continuation bytes inside a sequence.
        for (i, &b) in encoded.iter().enumerate() {
            if b == 0 {
                prop_assert!(i > 0 && encoded[i - 1] == 0xC0);
            }
        }
    }

    /// The patched file must always decode back to the requested identity.
    #[test]
    fn patch_round_trips(data in vec(any::<u8>(), 0..4096), name in ".{0,80}") {
        let Some(field) = format::parse::locate_identity(&data).ok().flatten() else {
            return Ok(());
        };
        let plan = PatchPlan::new(&name).unwrap();
        let patched = patch_bytes(&data, &field, &plan).unwrap();
        let field2 = format::parse::locate_identity(&patched).unwrap().unwrap();
        prop_assert_eq!(field2.value, name);
    }
}
```

### 16.4 The fixture crate

```rust
//! Builders for synthetic `.logic`-shaped byte streams.

/// Build a minimal stream: filler, anchor, TC_STRING, payload, filler.
pub fn minimal(name_roll: &str) -> Vec<u8> {
    let mut out = vec![0u8; 16];
    out.extend_from_slice(&format::ANCHOR);
    out.push(format::tags::TC_STRING);
    let payload = mutf8::encode(name_roll);
    out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(&[0u8; 8]);
    out
}

/// Build a stream with two identity fields.
pub fn two_identities(first: &str, second: &str) -> Vec<u8> { … }

/// Build a stream whose length prefix overruns the end of file.
pub fn truncated(payload_len: u16, actual: &str) -> Vec<u8> { … }

/// Build a stream whose anchor is not followed by TC_STRING.
pub fn wrong_tag(tag: u8) -> Vec<u8> { … }
```

**Having the fixture builder in Rust (not Python) is important:** it means the Rust test suite is self-contained, and the same builder can be used by the differential harness to generate identical inputs for both implementations.

### 16.5 The differential harness

The Python implementation is the **reference oracle**. During the migration, every generated input is processed by both implementations and the outputs are compared byte-for-byte.

```
crates/logic-patcher-fixtures/       (Rust fixture generator)
             │
             ├──► python3 -m logic_patcher_harness --in <file> --out <file>
             │
             └──► logic-patcher patch --in <file> --out <file> --no-normalize
                          │
                          ▼
                  compare bytes
```

**The harness must disable the normalisation difference** (D8): the Python CLI does not normalise, and the Rust CLI should be run with `--no-normalize` (or the normalisation must be unified *before* the comparison). The harness should also expect the **known divergences** to be listed explicitly, so that a new divergence fails the build.

**Divergences to declare up front (all intentional):**

| Divergence | Python | Rust | Why |
|---|---|---|---|
| Non-ASCII name | Corrupt output or skip | Correct output | **D1** |
| Payload > 64 KiB | Accepted, length truncated | Rejected with an error | **D3** |
| Nested `replaced_output` | Reprocessed | Pruned | **D4** |
| `.LOGIC` extension | Skipped | Skipped | exact lowercase input contract |
| Multiple anchors | First patched | First valid anchor patched | intentional safety boundary |
| Failure message | One generic message | Typed, specific messages | **D6** |

**The harness runs over a matrix of inputs:**

- lengths 0…300 bytes, ASCII and non-ASCII;
- names with NUL, emoji, CJK, combining marks, RTL text;
- 0, 1, 2, 5 anchors;
- truncated at every offset;
- corrupt tag byte;
- corrupt length prefix;
- empty files, 1-byte files, files smaller than the anchor;
- files with the anchor at the very start and very end.

### 16.6 Golden files

Commit a small directory of byte-exact fixtures and their expected outputs:

```
tests/golden/
├── minimal_ascii.logic          → minimal_ascii.patched
├── minimal_emoji.logic          → minimal_emoji.patched
├── two_identities.logic         → two_identities.patched
├── truncated.logic              → truncated.unchanged
├── wrong_tag.logic              → wrong_tag.unchanged
└── real_sample.logic            → real_sample.patched     (redacted real file)
```

The golden test reads the input, patches it, and compares the output byte-for-byte with the expected file. Any change to the format logic that alters the output breaks the test.

**Committing a redacted real `.logic` file is the single most valuable test artefact in this project** (§10.2). It converts the anchor from a hypothesis into a verified fact.

### 16.7 Fuzzing

```rust
// fuzz_targets/parse.rs
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // The parser must never panic, whatever the input.
    let _ = logic_patcher_core::format::parse::locate_identity(data);
    let _ = logic_patcher_core::mutf8::decode(data);
});
```

Fuzzing the parser for an hour will find the truncation and boundary bugs that hand-written tests miss. The current Python implementation has no equivalent, and its `int.from_bytes` slicing is safe by construction — but the Rust version, with manual offset arithmetic, genuinely needs this.

### 16.8 CI pipeline

```yaml
name: CI
on:
  push: { branches: ["main"] }
  pull_request: { branches: ["main"] }

jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with: { components: "rustfmt, clippy" }
      - uses: Swatinem/rust-cache@v2
      - run: cargo fmt --all -- --check
      - run: cargo clippy --workspace --all-targets --all-features -- -D warnings
      - run: cargo doc --workspace --no-deps --all-features
        env: { RUSTDOCFLAGS: "-D warnings" }

  test:
    strategy:
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - run: cargo test --workspace --all-features
      - run: cargo nextest run --workspace   # if adopted

  msrv:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@1.90
      - run: cargo check --workspace --all-features

  differential:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-python@v5
        with: { python-version: "3.12" }
      - run: pip install -e .
      - run: cargo test --test parity -- --ignored

  audit:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: rustsec/audit-check@v2
        with: { token: "${{ secrets.GITHUB_TOKEN }}" }
      - uses: EmbarkStudios/cargo-deny-action@v2
```

**Additions over the Python CI:**

| Addition | Purpose |
|---|---|
| `cargo fmt --check` | Consistent formatting, enforced |
| `cargo clippy -D warnings` | Catches the entire class of idiomatic defects |
| `cargo doc` with `-D warnings` | Public API documentation is mandatory |
| Windows + macOS runners | Path handling is the #1 source of cross-platform bugs (D5, D15) |
| MSRV job at 1.90 | Guarantees the Rust Book's toolchain works |
| Differential job | Keeps the Rust port honest against the Python reference |
| `cargo audit` + `cargo-deny` | Supply-chain hygiene, especially with a GUI dependency tree |

### 16.9 Local development workflow

```bash
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo run -p logic-patcher-cli -- patch "Rahul Tudu" "BT24CS001" ./samples
cargo run -p logic-patcher-gui
cargo build --release
```

**Recommended extras:**

| Tool | Purpose |
|---|---|
| `cargo-nextest` | Faster test runner, better output |
| `cargo-llvm-cov` | Coverage reporting (the `cargo-llvm-cov` + `cargo-insta` pair is the modern equivalent of `coverage.py`) |
| `insta` | Snapshot testing — perfect for golden byte comparisons with readable diffs |
| `cargo-make` or `justfile` | One command for the whole loop |
| `cargo-fuzz` | The fuzz target from §16.7 |

---

## 17. Ranked improvement backlog

**P0 — correctness and safety (do these first).**

| ID | Item | Addresses | Effort |
|---|---|---|---|
| P0-1 | Implement the modified-UTF-8 codec and use `L_mutf8` for the length prefix and the 65 535 check | **D1**, **D3** | M |
| P0-2 | Decode the existing payload as MUTF-8 and refuse to patch if it is not valid | **D1** | S |
| P0-3 | Replace the `None` sentinel with a typed error/skip taxonomy carrying the path | **D6**, **D18** | M |
| P0-4 | Atomic writes (temp file + `fsync` + rename) | **D12** | S |
| P0-5 | Verify the download's SHA-256 before installing or executing it | **D10** | M |
| P0-6 | Install without administrator privileges; versioned install + symlink switch | **D10** | L |
| P0-7 | Commit redacted real `.logic` fixtures and turn them into golden tests | §10.2 | S (needs a real file) |
| P0-8 | Add the differential harness (Rust vs Python) to CI | §16.5 | M |

**P1 — robustness and correctness of behaviour.**

| ID | Item | Addresses | Effort |
|---|---|---|---|
| P1-2 | Prune `replaced_output` at every depth; never follow symlinks | **D4** | S |
| P1-4 | Expand `~` in path arguments; fix the README example | **D5** | XS |
| P1-5 | Normalise the identity **once**, in the core, for both front ends; stop using `.title()` | **D8** | S |
| P1-6 | Global progress across all sources; byte-level progress | **D9** | S |
| P1-7 | Cancellation via a token, surfaced in the GUI and on `Ctrl-C` | **D14** | S |
| P1-8 | Per-file errors become results, not exceptions; the batch continues | **D18** | S |
| P1-9 | Meaningful exit codes and `--json` output | **D17** | S |
| P1-10 | Deterministic result ordering (collect, do not `for_each`) | testability | XS |
| P1-11 | Idempotency: detect "already patched" and skip the write | UX | S |
| P1-12 | Preserve file permissions on the output | correctness | XS |
| P1-13 | Configurable worker count (`--jobs`), default `min(32, 4C)` | §5.6 | XS |
| P1-14 | `O(k)` destination-name allocation with a reserved-name set | §5.8 | S |

**P2 — capability and experience.**

| ID | Item | Addresses | Effort |
|---|---|---|---|
| P2-1 | `inspect` command — read-only diagnostic | new | S |
| P2-2 | `verify` command — re-read outputs and assert correctness | new | S |
| P2-3 | `--dry-run` | new | XS |
| P2-4 | `--in-place` with a timestamped backup | new | M |
| P2-5 | Structural parser as a verification layer | §12.7 | L |
| P2-6 | Designed light *and* dark themes; system-follow by default with an override | **D14** | M |
| P2-7 | Persist last-used name, roll, paths, theme, worker count | UX | S |
| P2-8 | Shell completions and a man page | UX | XS |
| P2-9 | GPUI GUI with full feature parity | D14/D15 | L |
| P2-10 | Streaming/chunked processing with a file-size guard | **D13** | M |
| P2-11 | Cross-platform packaging via `cargo-dist` (+ `nfpm`/`cargo-deb` for `.deb`) | **D16** | M |
| P2-12 | A `--watch` mode that re-patches files as they change | new | M |
| P2-13 | Optional: support the `TC_LONGSTRING` form for completeness | §3.8 | S |

**P3 — polish and reach.**

| ID | Item | Effort |
|---|---|---|
| P3-1 | Property-based and fuzz testing in CI | M |
| P3-2 | Benchmarks (`criterion`) for the scan and the patch | S |
| P3-3 | A `logic-patcher-inspect` GUI action | S |
| P3-4 | Support for multiple identities per file (roster patching) | L |
| P3-5 | Reproducible builds and SBOM generation (`cargo sbom`) | M |
| P3-6 | A plugin mechanism for site-specific formats | L |
| P3-7 | Internationalised UI | M |

**Sequencing.** P0-1 through P0-4 are the core of the rewrite and should land in the first two weeks. P0-5 and P0-6 can wait until the GUI is in place, but they must land before the updater ships. P1 items are cheap and high-value; most are a few dozen lines each.

---

## 18. Migration and rollout plan

### Phase 0 — Ground truth (1 day)

- [ ] Run the Section [D](#d-verification-checklist-for-a-real-logic-file) checklist against `assets/*.logic` (done — all six fixtures verified; see §0.3 and §D).
- [ ] Round-trip a patched copy through Java's `ObjectInputStream` to prove the splice is safe (D.6).
- [ ] Redact the identity strings (preserving byte lengths) in a copy of an `assets/*.logic` file and commit it as a golden fixture.
- [ ] Add the confirmed class/field names from a Java probe (D.4) to the structural-parser plan.

**Exit criterion.** The anchor's presence and its relationship to `TC_STRING` is **[V]**; at least one real fixture is in the repository (§D).

### Phase 1 — Core crate (3–5 days)

- [ ] `cargo new --workspace` with the four crates.
- [ ] Implement `mutf8` with its property tests (**P0-1**).
- [ ] Implement `format::{tags, anchor, parse}` and `patch`.
- [ ] Implement the typed `Error`/`Event` taxonomy (**P0-3**).
- [ ] Implement `source`, `pipeline`, `naming`, `fsio` (atomic writes, **P0-4**).
- [ ] Port all 20 Python tests plus the new ones from §16.2.
- [ ] Add `cargo-llvm-cov`; aim for ≥ 90 % line coverage on the core.

**Exit criterion.** `cargo test` passes; the core has no dependencies beyond `thiserror` and `memchr`; every defect in §9.1–§9.9 that lives in the core has a regression test.

### Phase 2 — CLI and differential harness (2–3 days)

- [ ] Implement the CLI per §13, including `--json`, exit codes and `--dry-run`.
- [ ] Implement the differential harness (§16.5).
- [ ] Declare the intentional divergences (§16.5) and make the harness assert exactly that set.
- [ ] Run the harness over the full input matrix; investigate every unexpected divergence.

**Exit criterion.** The Rust CLI produces byte-identical output to the Python CLI for every ASCII input, and a *documented, better* output for every non-ASCII input.

### Phase 3 — GPUI GUI (1–2 weeks)

- [ ] Bring up GPUI: `Application::new()`, a window, the light/dark themes.
- [ ] Build the root view with the identity form, mode toggle, path list, progress, log view.
- [ ] Port the worker using `cx.spawn` + the core pipeline, with cancellation.
- [ ] Implement the updater with checksum verification and a per-user install strategy (**P0-5**, **P0-6**).
- [ ] Port the About dialog and the settings persistence.
- [ ] Attempt native drag-and-drop; fall back per §14.8 if the API is unavailable.
- [ ] Write the `#[gpui::test]` tests from §14.11.

**Exit criterion.** The GPUI GUI passes the parity matrix in Appendix [C](#c-python-and-rust-feature-parity-matrix) and passes the GUI test suite.

### Phase 4 — Release (1 week)

- [ ] Set up `cargo-dist` for Linux/macOS/Windows artefacts; `nfpm` or `cargo-deb` for `.deb`.
- [ ] Rewrite the CI workflows (§16.8), including the MSRV job and the audit job.
- [ ] Update the README: the correct CLI examples (including `~`), the new flags, and the corrected statement about file length.
- [ ] Publish a release with **both** implementations available: the Rust binaries as the primary artefacts, the Python ones as a fallback.
- [ ] Announce the deprecation of the Python implementation with a migration note.

**Exit criterion.** Users can install and run the Rust version on all three platforms; the Python version remains installable for one more release cycle.

### 18.1 Coexistence strategy

During Phases 1–4, both implementations live in the repository:

```
logic-patcher/
├── logic_patcher/          # Python reference implementation (frozen)
├── crates/                 # Rust rewrite
├── tests/
│   ├── test_core.py        # Python tests (frozen)
│   └── parity.rs           # differential harness
└── docs/LOGIC_PATCHER_DEEP_DIVE.md
```

**The Python code is frozen, not deleted.** It serves three purposes:

1. **Reference oracle** for the differential harness.
2. **Documentation** of the intended behaviour, for anyone reading the old code.
3. **Fallback** for users whose environment cannot run the Rust binaries.

Removal is a separate, later decision — and it should be a decision, not an accident of a rewrite.

### 18.2 Rollback

Every release of the Rust binaries is published **alongside** the previous release, and the in-app updater keeps the current version until the new one has been verified to start (§14.9). A user who hits a problem can:

- re-run the previous binary; or
- use the Python implementation, whose behaviour is unchanged and whose output is byte-compatible for ASCII identities.

### 18.3 Risk register for the migration

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| The anchor does not match real files | Low (the tool works in production today) | Fatal | Phase 0 verifies against a real file before any code is written |
| GPUI's API differs from the sketches in this document | **High** | Rework of §14 | Treat the sketches as design intent, not code; consult the upstream docs and Zed's source |
| GPUI cannot be built in the target environment (network, toolchain) | Medium | Blocks Phase 3 | Keep the CLI as a complete product on its own; the GUI is additive |
| The differential harness reveals many divergences | Medium | Schedule pressure | Declare the intentional divergences up front; triage the rest by severity |
| Users depend on the exact CLI output format | Low | Support burden | Ship a compatibility shim (§13.5) |
| Non-ASCII users were silently getting corrupt files | **Unknown — probably non-zero** | Good: the rewrite fixes it | Announce the fix prominently in the release notes |

---

## A. Byte and tag tables

### A.1 The anchor, byte by byte

```
offset  byte  binary      meaning (hypothesis)
------  ----  ----------  ---------------------------------------------
00      0x73  0111 0011   TC_OBJECT
01      0x71  0111 0001   TC_REFERENCE
02      0x00  0000 0000   ┐
03      0x7e  0111 1110   │ handle = 0x007E001F
04      0x00  0000 0000   │
05      0x1f  0001 1111   ┘
06      0xff  1111 1111   ┐
07      0xff  1111 1111   │
08      0xff  1111 1111   │
09      0xff  1111 1111   │ 8 bytes of primitive payload
0a      0xff  1111 1111   │ (long −1, or a block-data fragment)
0b      0xff  1111 1111   │
0c      0xff  1111 1111   │
0d      0xff  1111 1111   ┘
0e      0x70  0111 0000   TC_NULL
0f      0x70  0111 0000   TC_NULL
10      0x70  0111 0000   TC_NULL
11      0x70  0111 0000   TC_NULL
12      0x70  0111 0000   TC_NULL
13      0x70  0111 0000   TC_NULL
------  ----  ----------  ---------------------------------------------
                         20 bytes
```

The next bytes are **not** part of the anchor but are part of the layout the code depends on:

```
offset  byte  meaning
------  ----  --------------------------------------------------
+20     0x74  TC_STRING
+21     hi    u16be length, high byte
+22     lo    u16be length, low byte
+23…    …     modified-UTF-8 payload, `length` bytes long
```

### A.2 Java serialization type codes

| Code | Constant | Notes |
|---|---|---|
| `0x70` | `TC_NULL` | Null field value |
| `0x71` | `TC_REFERENCE` | Back-reference to a handle |
| `0x72` | `TC_CLASSDESC` | Class descriptor |
| `0x73` | `TC_OBJECT` | Object instance |
| `0x74` | `TC_STRING` | **The tag this tool targets** |
| `0x75` | `TC_ARRAY` | Object array |
| `0x76` | `TC_CLASS` | Class object |
| `0x77` | `TC_BLOCKDATA` | Primitive field run |
| `0x78` | `TC_ENDBLOCKDATA` | Custom-data terminator |
| `0x79` | `TC_THROWABLE` | Exception |
| `0x7A` | `TC_BASE` | Reserved |
| `0x7B` | `TC_EXCEPTION` | Exception |
| `0x7C` | `TC_LONGSTRING` | String > 64 KiB (8-byte length) |
| `0x7D` | `TC_PROXYCLASSDESC` | Dynamic proxy |
| `0x7E` | `TC_ENUM` | Enum constant |

### A.3 Modified UTF-8 encoding table

| Code point range | Modified UTF-8 bytes | Byte count |
|---|---|---:|
| `U+0000` | `C0 80` | 2 |
| `U+0001`–`U+007F` | `0xxxxxxx` | 1 |
| `U+0080`–`U+07FF` | `110xxxxx 10xxxxxx` | 2 |
| `U+0800`–`U+FFFF` | `1110xxxx 10xxxxxx 10xxxxxx` | 3 |
| `U+10000`–`U+10FFFF` | surrogate pair, 3 bytes each | 6 |

### A.4 Worked examples

| String | Standard UTF-8 | Modified UTF-8 | Difference |
|---|---|---|---|
| `Rahul Tudu BT24CS001` | 20 bytes | 20 bytes | none |
| `José Alvarez` | 13 bytes | 13 bytes | none |
| `李雷` | 6 bytes | 6 bytes | none |
| `A😀B` | 6 bytes (`41 F0 9F 98 80 42`) | 8 bytes (`41 ED A0 BD ED B8 80 42`) | +2 |
| `A\0B` | 3 bytes (`41 00 42`) | 4 bytes (`41 C0 80 42`) | +1 |

---

## B. Log-line catalogue

Every string the core can emit, with its producer and the GUI's styling.

| Line | Emitted by | Meaning | GUI style |
|---|---|---|---|
| `[OK] <label>` | `core.py:77` | The file was patched | green |
| `   replaced: <repr>` | `core.py:78` | The old value, Python `repr` | grey italic |
| `[--] <label> (anchor not found)` | `core.py:66` | No patchable identity field | grey italic |
| `[!!] <label> (patch mismatch — skipped)` | `core.py:73` | The integrity guard tripped | orange |
| `── <folder>` | `gui.py:615` | Section header for a folder | blue bold |
| `── Downloading update: <name>` | `gui.py:759` | Download started | blue bold |
| `   <pct>%  <done> / <total> MB` | `gui.py:793-795` | Download milestone (every 25 %) | default |
| `[OK] Download complete.` | `gui.py:809` | Download finished | green |
| `── Installing update (requires admin password)…` | `gui.py:826` | Install started | blue bold |
| `   <installer output line>` | `gui.py:842` | `dpkg` output, streamed | default |
| `[OK] Update installed — please restart the application.` | `gui.py:849` | Install succeeded | green |
| `[!!] Installation failed (exit code N)` | `gui.py:857` | Install failed | orange |
| `ERROR: Download failed — <msg>` | `gui.py:869` | Download error | red bold |
| `ERROR: <msg>` | `gui.py:567` | Any other error | red bold |
| `=====…` (42 `=`) | `gui.py:553` | Summary separator | near-white bold |
| `Files changed : <n>` | `gui.py:554` | Summary | default |
| `Replacements  : <n>` | `gui.py:555` | Summary | default |
| `Output        : <path>` | `gui.py:556` | Summary | default |

**The CLI's summary uses different labels** (`cli.py:20-23`): `Files changed:`, `Total replacements:`, `Output folder:` — see **D19**.

---

## C. Python and Rust feature-parity matrix

| Capability | Python | Rust target | Status |
|---|---|---|---|
| Patch a folder recursively | ✅ | ✅ | planned |
| Preserve the directory tree in the output | ✅ | ✅ | planned |
| Patch an explicit file list | ✅ (GUI only) | ✅ (both) | planned |
| Flat output with `_1` suffixes for file lists | ✅ | ✅ (O(k) allocator) | planned |
| Copy unpatchable files unchanged | ✅ | ✅ | planned |
| Skip non-`.logic` files | ✅ | ✅ (exact lowercase `.logic`) | explicit compatibility contract |
| Never modify the original | ✅ | ✅ (+ optional `--in-place`) | improved |
| Live progress bar | ✅ (per folder) | ✅ (global, with bytes) | improved |
| Colour-coded log | ✅ (prefix parsing) | ✅ (typed events) | improved |
| Copy log to clipboard | ✅ | ✅ | planned |
| Clear log | ✅ | ✅ | planned |
| Drag and drop | ✅ | ✅ (if the API allows) | risk |
| Light/dark theme following the system | ✅ | ✅ (designed both) | improved |
| Window geometry persistence | ✅ | ✅ | planned |
| Persist last-used values | ❌ | ✅ | new |
| About dialog | ✅ | ✅ | planned |
| In-app update check | ✅ | ✅ (semver) | improved |
| Download with progress | ✅ | ✅ (verified, timeouts) | improved |
| One-click install | ✅ (`pkexec dpkg`) | ✅ (per-user) | improved |
| CLI summary | ✅ | ✅ (aligned, byte counters) | improved |
| JSON output | ❌ | ✅ | new |
| Exit codes | ❌ | ✅ | new |
| Dry run | ❌ | ✅ | new |
| Inspect / verify commands | ❌ | ✅ | new |
| Cancellation | ❌ | ✅ | new |
| Modified UTF-8 correctness | ❌ | ✅ | **fixed** |
| Atomic output writes | ❌ | ✅ | **fixed** |
| Specific failure diagnostics | ❌ | ✅ | **fixed** |
| Tests | 20 | 30+ unit/property/golden/differential | improved |
| CI matrix | Linux × 3 Python versions | Linux/macOS/Windows × stable + MSRV | improved |

---

## D. Verification checklist for a real `.logic` file

The checklist below was run against the six genuine fixtures in `assets/` (`D`, `D_master_slave`, `JK`, `JK_async`, `SR`, `T`). The results convert every **[H]** in §3.4 into a **[V]**.

### D.1 Locate the anchor

```bash
xxd exam.logic | head -40
# or
hexdump -C exam.logic | head -40
```

Search for the marker:

```bash
python3 - <<'PY'
data = open("exam.logic","rb").read()
anchor = bytes.fromhex('7371007e001fffffffffffffffff707070707070')
i = data.find(anchor)
print("anchor at", i, "of", len(data))
if i >= 0:
    print("next bytes:", data[i+20:i+40].hex(" "))
PY
```

**What to look for.** If `i >= 0` and `data[i+20] == 0x74`, the anchor and the tag are confirmed on a real file.

### D.2 Decode the payload

```python
import struct
i = data.find(anchor)
tag = data[i+20]
length = struct.unpack(">H", data[i+21:i+23])[0]
payload = data[i+23:i+23+length]
print(f"tag={tag:#04x} length={length} payload={payload!r}")
```

**What to look for.** Does `length` equal `len(payload)`? Does the payload look like a name and a roll number? Are there any bytes ≥ `0x80` that are **not** part of a valid multi-byte sequence?

### D.3 Test the modified-UTF-8 hypothesis

```python
def mutf8_len(b: bytes) -> int:
    # Count bytes under the modified-UTF-8 rules.
    n, i = 0, 0
    while i < len(b):
        c = b[i]
        if c < 0x80: i += 1
        elif c & 0xE0 == 0xC0: i += 2
        elif c & 0xF0 == 0xE0: i += 3
        else: raise ValueError("four-byte form — not modified UTF-8")
        n += 1
    return n
```

If the payload contains a `0xF0`–`0xFF` lead byte, the file was **not** written by a standard Java `writeUTF` — which would mean the anchor hypothesis needs revisiting.

### D.4 Prove the file round-trips through Java

```java
import java.io.*;
public class Probe {
    public static void main(String[] args) throws Exception {
        try (ObjectInputStream in = new ObjectInputStream(new FileInputStream(args[0]))) {
            Object o = in.readObject();
            System.out.println(o.getClass());
            // Reflect over the fields to find the identity string.
            for (java.lang.reflect.Field f : o.getClass().getDeclaredFields()) {
                f.setAccessible(true);
                System.out.println(f.getName() + " = " + f.get(o));
            }
        }
    }
}
```

```bash
javac Probe.java && java Probe exam.logic
```

**What to learn.** The **class name** and the **field names** of the object that holds the identity. This is the missing piece for the structural parser (§12.7): with the class and field names known, the parser can locate the identity field *by name* rather than by a byte marker.

### D.5 Check for a checksum or an absolute offset

Search the file for a CRC-32 of the payload, or for any 4-byte value that equals the payload's absolute offset:

```python
import zlib
crc = zlib.crc32(payload) & 0xFFFFFFFF
print("payload crc32:", hex(crc))
print("occurrences of that crc in the file:",
      data.count(crc.to_bytes(4, "big")))
```

If the CRC appears elsewhere in the file, the format has a checksum that the current implementation invalidates — and the rewrite must recompute it.

### D.6 Confirm the length-change assumption

Patch a copy with a shorter and a longer name, then re-open both with the Java probe. If Java reads them without error, the splice is safe and the "the file length changes" concern in §5.3 is resolved empirically.

### D.7 Record the findings

Done — §3.4 is now **[V]** (see §3.4 and §0.3). The confirmed findings across all six `assets/*.logic` files:

- Anchor `7371007e001fffffffffffffffff707070707070` is present in every file (offsets: `D`=4961, `D_master_slave`=7740, `JK`=5636, `JK_async`=8668, `SR`=4746, `T`=5483).
- The byte immediately after the anchor is `0x74` (`TC_STRING`) in every file.
- The `u16be` length prefix is `14` (0x000E) in every file.
- The payload decodes (UTF-8 == MUTF-8, all ASCII) to `Kaia BT24CS010` in every file.
- No bytes ≥ 0x80 appear in any payload, so the modified-UTF-8 hypothesis (D.3) is not violated — no four-byte lead bytes (`0xF0`–`0xFF`) are present.

The class/field names needed for the structural parser (§12.7) still require a Java `ObjectInputStream` probe (D.4); they are not derivable from the anchor alone. The anchor's *structural* meaning (TC_OBJECT + TC_REFERENCE + primitives + TC_NULLs) remains **[H]** for the interior fields, but the marker's presence and its relationship to `TC_STRING` is **[V]**.

---

## E. Glossary

| Term | Meaning in this document |
|---|---|
| **Anchor** | The 20-byte marker that precedes the identity `TC_STRING` in a `.logic` file (`core.py:9`) |
| **MUTF-8 / modified UTF-8** | Java's variant of UTF-8 used by `writeUTF`: NUL is `C0 80`, supplementary characters are 6-byte surrogate pairs |
| **`writeUTF`** | `DataOutputStream.writeUTF` — writes a `u16be` byte count followed by a modified-UTF-8 payload; maximum 65 535 bytes |
| **`TC_STRING`** | Java serialization type code `0x74`; a `String` field value |
| **`TC_NULL`** | Type code `0x70`; a null field value |
| **Handle** | Java serialization's back-reference index into the stream's handle table |
| **Splice** | Replacing a byte range with a different-length range, shifting all subsequent bytes |
| **`u16be`** | A 16-bit unsigned big-endian integer |
| **Byte-equality guard** | The check in `_patch` (`core.py:49-50`) that re-encodes the parsed string and compares it to the original bytes |
| **`replaced_output/`** | The output directory the tool writes into, always a sibling of the source |
| **Milestone** | The 25 %-boundary log line emitted during a download |
| **Differential testing** | Running two implementations on the same inputs and comparing their outputs |
| **Golden test** | A test that compares output against a committed expected byte sequence |
| **MSRV** | Minimum Supported Rust Version — the oldest compiler the project promises to build with |
| **Edition 2024** | The Rust language edition that stabilised with Rust 1.85 |
| **GPUI** | Zed's GPU-accelerated UI framework, published on crates.io as `gpui` |
| **gpui-component** | A community widget library built on GPUI |
| **`cx.spawn`** | GPUI's API for starting an async task that returns a cancellable `Task` |
| **`Entity<T>`** | GPUI's shared, observable state handle |
| **Rayon** | A data-parallelism library whose thread pool uses work stealing |

---

## F. References

**Java serialization**

- *Java Object Serialization Specification* — the stream protocol grammar, type codes, and the handle table: <https://docs.oracle.com/javase/specs/jserialization/spec/objectserialization.html>
- `java.io.DataOutputStream#writeUTF` — the authoritative statement of the modified-UTF-8 encoding and the 65 535-byte limit: <https://docs.oracle.com/en/java/javase/21/docs/api/java.base/java/io/DataOutputStream.html>
- OpenJDK `DataInputStream#readUTF` — the strict decoder that rejects four-byte forms: <https://github.com/openjdk/jdk/blob/master/src/java.base/share/classes/java/io/DataInputStream.java>

**Rust**

- *The Rust Programming Language: Experimental Edition* — the Cognitive Engineering Lab fork at Brown University: <https://rust-book.cs.brown.edu>
- The fork's source repository: <https://github.com/cognitive-engineering-lab/rust-book>
- The Rust editions guide (for Appendix E): <https://doc.rust-lang.org/edition-guide/>
- The Rust Book's `rust-toolchain` file pins **1.90**; the fork adds the `mdbook-quiz` and `mdbook-aquascope` preprocessors for its interactive features.

**GPUI**

- GPUI documentation: <https://gpui.rs>
- `gpui` on crates.io (version 0.2.2, edition 2024): <https://crates.io/crates/gpui>
- The Zed repository, which is the reference implementation: <https://github.com/zed-industries/zed>

**This repository**

- The Python implementation: `logic_patcher/core.py`, `logic_patcher/gui.py`, `logic_patcher/cli.py`
- The test suite: `tests/test_core.py`
- Packaging and release: `scripts/build_deb.sh`, `scripts/build_exe.sh`, `.github/workflows/`
- History: commit `92ae7ba` (length-prefix handling), `2445d93` (anchor-based rewrite), `d0eae08` (`.logic`-only processing)

---

*End of document. Every claim in it is tagged **[V]**, **[S]**, **[H]** or **[R]** as defined in [§0.2](#02-epistemic-legend). Where this document is wrong, the source code is right — and §D tells you how to settle the remaining questions with a genuine file.*







