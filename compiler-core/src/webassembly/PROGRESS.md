# WasmOp progress

Kept up to date by the development loop in `.claude/skills/wasm-loop/SKILL.md`.

## Implemented

- Function signatures with Int, Float, String, Bool, Nil, List and record types
- Int, Float and String literals
- Binary operators

## Tour lessons used

None yet.

## Design decisions

None yet.

## Known gaps

- Int literals must fit in 64 bits. Larger ones make the compiler panic.
- BitArray and function types in signatures make the compiler panic.
- The `case` prototype in `webassembly.rs` does not use `WasmOp`. It is to be
  rewritten from scratch and deleted when the loop reaches `case`.
