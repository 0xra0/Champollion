# Champollion-RS

**Papyrus decompiler for Skyrim, Fallout 4, Fallout 76 and Starfield** — a
complete Rust rewrite of [Champollion](https://github.com/Orvid/Champollion)
with a modern desktop GUI.

[![Rust CI](https://github.com/0xra0/Champollion/actions/workflows/rust.yml/badge.svg)](https://github.com/0xra0/Champollion/actions/workflows/rust.yml)
![License](https://img.shields.io/badge/license-LGPL--3.0-blue)

Decompiles compiled Papyrus scripts (`.pex`) back into readable Papyrus
source (`.psc`), producing output **byte-for-byte identical to the original
C++ Champollion v1.3.2** — verified against a C++ reference build on 108
real-world Starfield scripts (all 108 md5-identical).

![Champollion GUI decompiling STBPQuestEvent01.pex (Starborn Prime mod)](docs/screenshot.png)

## Features

- **Decompile `.pex` → `.psc`** for Skyrim (big-endian PEX), Fallout 4,
  Fallout 76 and Starfield
- **Human-readable assembly** (`.pas`) output with jump labels
- **Modern GUI** (egui + wgpu): drag & drop, live decompilation, syntax
  highlighting, header inspector, per-file or batch mode
- **CLI** with glob input, recursive directory scanning and parallel
  decompilation (rayon)
- `champollion-gui [files-or-dirs...]` preloads scripts on launch;
  `--screenshot <out.png>` stages a demo state, captures the window and exits
  (used to generate the screenshot above)
- Struct member / property group ordering restored from PEX debug info
- Debug line number comments (`; #DEBUG_LINE_NO:`) from PEX debug data
- Experimental Starfield syntax (`Guard`, `TryGuard`,
  `GetMatchingStructs`) with `;***` warning markers
- Starfield debug-function fixups (inoperative-function skip + regex
  repair hacks, as in the original)

## Install

Download a prebuilt binary from
[Releases](https://github.com/0xra0/Champollion/releases)
(`champollion-Linux.zip` / `champollion-Windows.zip`, both include the GUI),
or build from source:

```bash
git clone https://github.com/0xra0/Champollion.git
cd Champollion/rust
cargo build --release
# binaries in target/release/: champollion (CLI), champollion-gui (GUI)
```

## CLI usage

```bash
# print header info and exit
champollion -i Script.pex

# decompile a file (or many, globs welcome) into out/
champollion -p out/ *.pex

# recursively decompile a mod's Scripts folder, in parallel,
# with assembly comments and the PEX header included
champollion -t -r -p out/ -c -e "Path/To/Scripts/"

# also write .pas disassembly to asm/
champollion -a asm/ -p out/ Script.pex
```

Options: `-c` assembly comments · `-e` header block · `-t` threaded ·
`-r` recursive · `-s` recreate subdirs · `-d` decompile debug functions ·
`--no-debug-line` drop line comments · `-i` info · `-v` verbose.

## Workspace layout

| Crate | Purpose |
|---|---|
| [`crates/pex`](rust/crates/pex) | PEX binary format: reader for little-endian (F4/FO76/SF) and big-endian (Skyrim) files, string table, opcodes, debug info |
| [`crates/decompiler`](rust/crates/decompiler) | The decompiler: control-flow graph → statement tree → Papyrus source, plus `.pas` disassembler |
| [`crates/champollion-cli`](rust/crates/champollion-cli) | The `champollion` command-line tool |
| [`crates/champollion-gui`](rust/crates/champollion-gui) | The `champollion-gui` desktop app (eframe/egui/wgpu) |

## Fidelity

The port tracks the C++ implementation closely — opcode table (typos
included), statement reconstruction heuristics, `::temp` expression
propagation, boolean-operator merging, type-name mapping, Starfield fixups
and output formatting quirks are all reproduced. Regression tests build
minimal PEX binaries in memory and assert the decompiled shapes; the
real-world corpus check is described in [`rust/HANDOFF.md`](rust/HANDOFF.md).

## License

LGPL-3.0 — inherited from the original Champollion. See [LICENSE](LICENSE).
