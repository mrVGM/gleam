# Gleam WebAssembly target

This is a fork of the Gleam language repo. The goal is to make the compiler
able to produce WebAssembly code, as it already does with JavaScript.

## Plan

1. **Immediate goal:** compile Gleam to an intermediate pseudo-language,
   `WasmOp`. It is a tree-like structure that organizes the code of a single
   module.
2. **Later:** compile the `WasmOp` tree to real WebAssembly text (WAT) code.

Focus on step 1 for now. Generating real WAT comes after it.

## Not resolved yet

- **External functions.** It is not decided how `@external` works on the
  WebAssembly target: import the function of `@external(javascript, ...)`, or add
  `@external(webassembly, ...)` to the language, which needs changes outside the
  wasm files. Until then, a function with only externals and no Gleam body makes
  the compiler panic. Skip the tour lessons "Externals" and "Multi target
  externals", and don't implement this without asking the user.

## Development loop

Work is done in small passes, described in `.claude/skills/wasm-loop/SKILL.md`.
`/wasm-loop` runs one pass and `/loop /wasm-loop` keeps going. What is
implemented so far, and why `WasmOp` looks the way it does, is in
`compiler-core/src/webassembly/PROGRESS.md`.

The wasm tests run with `cargo test -p gleam-core webassembly`.

A dashboard at http://localhost:3000 shows the progress of the loop. It starts
with each session, or by hand with `bun .claude/dashboard/server.ts`.

## Rules

- Claude may modify code only in the `compiler-core/src/webassembly/`
  directory, the `compiler-core/src/webassembly.rs` file and the
  `.claude/dashboard/` directory. If a task needs a change anywhere else, stop
  and tell the user what change is needed and why, instead of making it.
- Work happens on the `wasm_target_gen` branch. Claude may commit to it, but
  must not merge it into other branches and must not push to GitHub.
- Agents that write code should use the LSP tool (rust-analyzer) to understand
  the repository better: go to definition, find references, hover for types,
  and diagnostics after edits. It can return empty results while it is still
  indexing after a start, so retry or check with grep before trusting them.
