# WasmOp progress

Kept up to date by the development loop in `.claude/skills/wasm-loop/SKILL.md`.

## Implemented

- Function signatures with Int, Float, String, Bool, Nil, List and record types
- Int, Float and String literals
- Binary operators

## Tour lessons used

None yet.

## Design decisions

- Blocks are numbered per function, starting from 1 (`BlockIds` in `expr.rs`).
  A counter shared by the whole process made the output depend on what else was
  compiled before, so snapshots could change between test runs.

## Known gaps

- Int literals must fit in 64 bits. Larger ones make the compiler panic.
- BitArray and function types in signatures make the compiler panic.
- The `case` prototype in `webassembly.rs` does not use `WasmOp`. It is to be
  rewritten from scratch and deleted when the loop reaches `case`.
- Block expressions (`{ 1 - 2 } * 3`) are not implemented.
- String literals are printed without quotes or escapes, so a string containing
  spaces or parentheses is ambiguous in the output.
- `codegen.rs` only writes the first function of the first module. The tests
  print every function, so they do not show this.
