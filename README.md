# logic-patcher

logic-patcher rewrites the student name and roll number stored inside
`.logic` files. It ships as a command line tool with a GUI front end, both
built on the same Rust core library.

`.logic` files are Java-serialized objects. The identity is stored as a
single length-prefixed string in modified UTF-8 (Java's `TC_STRING`). The
patcher locates that string, rewrites its payload and length, and leaves
every other byte in the file untouched.

By default, patched files are written to a separate output directory; your
originals are not modified.

> [!CAUTION]
> **Disclaimer & Important Notes**
>
> This tool is a **personal utility** for editing the name and roll-number metadata fields inside `.logic` files that **you yourself created** with the IIT Kharagpur Computer Organisation and Architecture Virtual Lab simulator.
>
> ### Intended use
> - Correcting your own name/roll number after you have already saved a circuit file.
> - Learning about the binary file format used by the simulator.
>
> ### Not intended for
> - Submitting work under someone else’s identity.
> - Circumventing academic integrity or lab submission rules.
> - Redistributing or modifying the original simulator software.
>
> **Using this tool to misrepresent authorship of lab work is academic misconduct.** Always follow your institute’s academic integrity and lab submission policies. The authors of this repository take no responsibility for any misuse. If you are unsure whether editing a file’s metadata is permitted for your course, ask your instructor or teaching assistant before using this tool — when in doubt, don’t.
>
> ### Legal / License notes
> - The `.logic` files are primarily your own work (the circuits you designed). This tool only modifies the embedded identification metadata. In `--in-place` mode it also writes a `.bak` backup copy next to each original file.
> - The template `.logic` circuits bundled under `assets/` (and written out by the `extract` command) are the maintainer’s own work, included so the file format can be studied and used as a starting point. Extracting them does not transfer any rights in the original Virtual Lab simulator.
> - The original Virtual Lab simulator remains the property of its respective rights holders (IIT Kharagpur / Virtual Labs initiative). This repository does **not** include, redistribute, or claim any rights over the simulator itself, and is **not affiliated with or endorsed by** IIT Kharagpur or the Virtual Labs initiative.
> - This project is provided “as is”, without warranty of any kind. Use at your own risk.
>
> If the official simulator later adds a proper way to edit name/roll number, prefer that method.
>
> **By using this tool you acknowledge that you understand the above and will use it only on files you created yourself, or that you have explicit permission from their author/instructor to modify.**

| Light mode | Dark mode |
|---|---|
| <img src="assets/light.png" alt="Light mode" width="360"/> | <img src="assets/dark.png" alt="Dark mode" width="360"/> |

## Features

- Patch by folder (optionally recursive, symlink-aware) or by explicit
  file list, in parallel by default.
- `inspect` and `verify` subcommands for reading identities back out of a
  file, with `--json` for machine-readable output.
- Semantic stream parsing: identity labels are located the way the
  simulator finds them (top-level `LogicLabelId` children of the diagram),
  handling long strings, shared references, duplicate and nested labels.
  `--first-only` mimics the simulator's first-label reuse instead of
  patching every identity label.
- `extract` writes the bundled template `.logic` files to a directory,
  already patched with your identity. It refuses to use a directory that
  already has contents unless you pass `--force`, which replaces them.
- `--dry-run` to preview, `--in-place` (with `.bak` backups) to modify
  files where they stand, and `--preserve-structure` to mirror the input
  folder tree in the output.
- Atomic writes: output is written to a temporary file and renamed into
  place, so a crash mid-write cannot corrupt a half-patched file.
- Files whose identity can't be recognized are copied to the output
  unchanged and reported as skipped, so the output folder always mirrors
  the input tree exactly.
- A GUI with the same engine: drag-and-drop, live progress, and light or
  dark theme following your system.
- Shell completions and a man page can be generated from the binary
  itself (`logic-patcher generate`).

## Installation

Prebuilt binaries are attached to each
[GitHub release](https://github.com/jack-thesparrow/logic-patcher/releases):

- Linux: `.deb` packages for the CLI and GUI, or the raw
  `logic-patcher-linux-x86_64` / `logic-patcher-gui-linux-x86_64` binaries.
- Windows: `logic-patcher-windows-x86_64.exe` and
  `logic-patcher-gui-windows-x86_64.exe`. No installation needed.
  Double-click `logic-patcher-gui-windows-x86_64.exe` (rename it to
  `logic-patcher-gui.exe` if you like) to open the GUI;
  `logic-patcher-windows-x86_64.exe` is the command-line tool.

The Linux GUI binary needs the usual desktop libraries (Wayland/X11,
Vulkan, fontconfig); the `.deb` declares them for you.

### From source

Building requires Rust 1.95 or newer (the workspace MSRV). Supported
platforms are Linux and Windows; macOS is not supported. On Linux, the
GUI additionally needs its system libraries installed first, e.g. on
Debian/Ubuntu:

```bash
sudo apt-get install -y \
  libxkbcommon-dev libxkbcommon-x11-dev \
  libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libwayland-dev libvulkan-dev libfontconfig1-dev
```

```bash
cargo build --release --workspace
cargo install --path crates/logic-patcher-cli
cargo install --path crates/logic-patcher-gui
```

The GUI's hidden Pirate Mode chiptune plays through the native OS audio
API (ALSA on Linux, WinMM on Windows) behind the default-on
`pirate-audio` Cargo feature. Build with `--no-default-features` for a
GUI with no audio FFI (the pixel art and pirate status text still ship,
silently).

## Usage

Patch every `.logic` file under a folder:

```bash
logic-patcher --name "Jane Doe" --roll BT21CS001 --folder ~/exams
```

Patch specific files, with a chosen output directory and worker count:

```bash
logic-patcher -n "Jane Doe" -r BT21CS001 -f a.logic -f b.logic -o ./out -j 4
```

See what identity a file currently contains, without modifying it:

```bash
$ logic-patcher inspect SR_flip_flop.logic
File: SR_flip_flop.logic
Identity: Your Name Your Roll No.
TC_STRING offset: 4766
Payload offset: 4769
MUTF-8 payload bytes: 23
```

Extract the bundled templates, patched with your identity:

```bash
logic-patcher extract --interactive
```

Run `logic-patcher --help` for all flags. Notable ones: `--dry-run`,
`--in-place`, `--json`, `--quiet`, and `--color <auto|always|never>`.

`--post-hook <CMD>` runs a shell command (`sh -c` on Unix, `cmd /C` on
Windows) after patching, with the JSON summary on its stdin. It executes
with your privileges and your shell environment, so only configure it in
config files you trust.

### GUI

```bash
logic-patcher-gui
```

Enter a name and roll number, add files or folders (drag-and-drop works
too), and choose **Patch Files**. There are also Inspect/Verify and
Extract tabs. Patched output lands in a `replaced_output` directory next
to the source unless you choose otherwise under Options.

### Library

The patching engine is the `logic-patcher-core` crate, documented on
docs.rs-style rustdoc (`cargo doc --open -p logic-patcher-core`). The
short version:

```rust
use logic_patcher_core::{Pipeline, Source, StudentIdentity};
use std::path::PathBuf;

let pipeline = Pipeline::new(
    Source::folder("input"),
    PathBuf::from("output"),
    StudentIdentity::new("Jane Doe".into(), "BT21CS001".into()),
);
let summary = pipeline.run()?;
println!("patched {}/{} files", summary.changed, summary.total);
```

## How it works

A `.logic` file is a Java Object Serialization stream. Somewhere in it,
a `TC_STRING` (tag `0x74`) holds the student identity as a 2-byte
big-endian length followed by that many bytes of modified UTF-8. The name
and roll number are stored concatenated in that one string.

The patcher parses the stream semantically (`format::semantic`): it reads
class descriptors, objects, fields, and handles, rebuilds the object
graph, and finds the identity exactly where the simulator's Save code
looks — the `text` fields of `LogicLabelId` components that are direct
children of the root diagram. It then rewrites only those string tokens
(`TC_STRING` or `TC_LONGSTRING`, shared references included), leaving
every other byte and handle untouched, and re-parses the result to verify
it before writing. The older fixed-anchor byte scan remains as a
fallback for streams the semantic parser does not implement. Files whose
identity can't be located unambiguously are skipped and reported, never
guessed at. See `docs/FORMAT.md` for the full format description.

Modified UTF-8 differs from standard UTF-8 for astral characters (they
are encoded as surrogate pairs, 6 bytes per code point), which the codec
in `logic-patcher-core::mutf8` handles explicitly.

## Development

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

MSRV is Rust 1.95, enforced in CI. Unsafe code is forbidden by lint
except where individually justified and documented (one `MoveFileExW`
call in core's atomic-write path; OS audio FFI in the GUI).

The workspace:

```
crates/logic-patcher-core/   library: format parsing, pipeline, app layer
crates/logic-patcher-cli/    the `logic-patcher` binary
crates/logic-patcher-gui/    the `logic-patcher-gui` binary (GPUI)
```

The earlier Python implementation is retired and archived at the
`python-final` git tag; the Rust workspace is the only supported
implementation.

## License

MIT. See [LICENSE](LICENSE).
