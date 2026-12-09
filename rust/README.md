# Champollion-RS

Faithful Rust port of the Champollion PEX (compiled Papyrus) decompiler,
with a modern `egui`/`eframe`/`wgpu` desktop GUI.

Goal: **byte-for-byte identical decompiler output** to the original C++
implementation — same statement reconstruction, same formatting quirks
(trailing space on `Return `, opcode name spellings, type mapping,
Starfield fixups, debug line comments).

## Crates

| Crate | Ports | Notes |
|---|---|---|
| `pex` | `Pex/` | Binary reader (LE + BE/Skyrim), string table, objects, instructions (verbatim opcode table incl. `comp_gte`/`array_getlement`), debug info, `Binary::sort` |
| `decompiler` | `Decompiler/` | Arena-based node AST, `PscDecompiler` (flow blocks, expression rebuild, boolean ops, control flow, locks), `PscCodeGenerator`, `PscCoder`, `AsmCoder`, event/native-class tables (generated from `EventNames.hpp`), type-name map |
| `champollion` | `Champollion/main.cpp` | CLI with the same options (`-a -p -r -s -c -e -t -g -d -i -v …`), rayon-parallel batch mode |
| `champollion-gui` | `GUI/MainWindow` | eframe/egui + wgpu: dark modern UI, drag & drop, file list, syntax-highlighted source view, header inspector, live log, per-file or batch decompilation |

## Build

```bash
cd rust
cargo build --release          # everything, including the GUI
cargo run -p champollion -- -i script.pex        # inspect header
cargo run -p champollion -- -p out/ script.pex   # decompile to out/
```

GUI: `cargo run -p champollion-gui` (needs a display; Linux: X11/Wayland).

## Verified behaviour

Hand-built PEX binaries were decompiled and checked:

- expression propagation into temporaries (`Return 2 + 3`)
- simple `If` reconstruction and if/else paths
- `||` boolean merge across conditional blocks (`If a == 1 || b == 1`)
- `While` loop with loop-back edge, `i += 1` extraction
- `#DEBUG_LINE_NO` comments from debug info
- `.pas` disassembly (`.info`, `.userFlagsRef`, `.objectTable`, labels)

## Known gaps

- Trace mode (`-g`) rebuild logs + `DumpTree` are not ported (debug-only).
- `Decompiled_PSC_Repair.ps1` integration (PowerShell post-processor) is not ported.
- Compiler-generated function list for Starfield is empty, as in the C++.
- The C++ directory-scan bug (re-processing the directory path instead of each
  entry) was deliberately fixed in the Rust CLI.

Layout: `rust/crates/*`, workspace root `rust/Cargo.toml`.
