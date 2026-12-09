# Champollion (Rust)

This repository now contains the **Rust port** of the Champollion Papyrus
(Papyrus Compiled EXecutable, `.pex`) decompiler — see [`rust/README.md`](rust/README.md).

The original C++ implementation lives in the upstream project history; this
Rust port reproduces its decompiler output byte-for-byte (verified against a
C++ reference build on 108 real-world Starfield scripts).

Crates: `pex` (PEX binary format) · `decompiler` (PSC decompiler + `.pas`
disassembler) · `champollion` (CLI) · `champollion-gui` (egui/eframe + wgpu).

Licensed under LGPL-3.0 (see [LICENSE](LICENSE)), inherited from the original
Champollion.
