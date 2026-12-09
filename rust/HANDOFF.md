# Champollion Rust Port — Handoff Notes

Date: session of the initial port. Project: /mnt/sata/projects/Champollion
Rust workspace: /mnt/sata/projects/Champollion/rust

## State: WORKING end-to-end

All four crates compile (Rust 1.98):
- crates/pex          — PEX binary format reader (LE + BE/Skyrim), full port of Pex/
- crates/decompiler  — full port of Decompiler/ (AST, PscDecompiler, PscCodeGenerator, PscCoder, AsmCoder, EventNames data)
- crates/champollion — CLI (clap), same flags as C++ main.cpp
- crates/champollion-gui — eframe 0.32 + egui + wgpu dark modern GUI (builds; not visually verified — headless env)

## Verified (hand-built .pex binaries in /tmp)
- test_hello.pex: expression propagation, If reconstruction, DEBUG_LINE_NO
- test_bool.pex: `||` boolean merge, While loop, `i += 1` extraction, Return-quirk
- .pas disassembly output correct (.info/.objectTable/labels)

## Key fidelity decisions
- StringTable::Index = u16 with 0xFFFF as the C++ "invalid/undefined" state.
- Value::toString float formatting replicated (fixed 9 digits + trim).
- OPCODES table copied verbatim (keeps `comp_gte`, `array_getlement` typos).
- EventNames/NativeClasses generated from C++ header via python script
  (Skyrim 110 events, FO4 91 native/133 events, SF 100/237).
- Node AST is an arena (Vec<Node>) with parent back-pointers; WithNode
  select/from/on + NodeComparer ported on top.
- C++ localtime formatting -> chrono::Local.

## Known gaps (next steps)
1. Trace mode (-g): rebuild-*.txt logs + DumpTree.hpp not ported (debug-only).
2. Decompiled_PSC_Repair.ps1 (PowerShell) not ported — GUI/C++ runs it for Starfield.
3. Starfield compiler-generated funcs list is empty in C++ too — parity OK.
4. GUI not visually checked (no display here): run `cargo run -p champollion-gui`.
5. Warnings not cleaned (cargo fix will handle most).
6. AsmCoder: C++ writes labels with `write(indent(i) << "_label" << n << ':')` —
   Rust port matches; verify against real large .pex from a game install.
7. Fuzz against real Skyrim/FO4/FO76/Starfield .pex files and diff vs C++ build.

## Test files
The python builders for the test pex files are inline in the session (not
saved); to re-create, see handoff or rebuild using the format knowledge in
crates/pex/src/reader.rs (the reader IS the format spec).

## PARITY: ACHIEVED (real-world verification)
Built the C++ reference (/tmp/cxx-build/Champollion/Champollion, v1.3.2) and
decompiled 108 real Starfield scripts (Cassiopeia Papyrus Extender + Starborn
Prime mod) with both binaries: **0 differing files, all md5 checksums
identical**.

Bugs found and fixed on real files:
1. ArrayCreate child slot was 1, must be 0 (C++ FieldIndexNodeMixin<0>) — crash.
2. rebuild_boolean_operators: C++ sets advance=0 in the OR branch even when
   the merge doesn't apply -> infinite loop on real scripts; Rust now only
   stalls when a merge happened (advances otherwise).
3. CallMethod parameter slot: C++ FieldParametersNodeMixin<1> (object=0,
   params=1) — port had params at 0, overwriting the object -> "().method()".
4. IfElse/While override computeInstructionBounds (bound = condition range,
   not whole body) — port used the generic min/max -> wrong #DEBUG_LINE_NO.
5. Synthetic method names (find/add/rfind/...) live in the decompiler's temp
   string table; C++ Index carries its own table pointer, the port resolved
   them against the PEX table -> ".OnActivate()" instead of ".find()".
   Fixed by resolving method names to String at node creation.

Remaining known gaps: trace mode (-g) rebuild logs + DumpTree; PSC Repair
PowerShell integration; Skyrim big-endian PEX not yet exercised on real files.
