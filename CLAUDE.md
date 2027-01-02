<!--
  SPDX-License-Identifier: Apache-2.0
  SPDX-FileCopyrightText: 2026 The Gleam contributors
-->

# Gleam WebAssembly target

This is a fork of the Gleam language repo. The goal is to make the compiler
able to produce WebAssembly code, as it already does with JavaScript.

## Plan

1. **Mostly done:** compile Gleam to an intermediate pseudo-language,
   `WasmOp`. It is a tree-like structure that organizes the code of a single
   module.
2. **Immediate goal:** compile the `WasmOp` tree to real WebAssembly text (WAT)
   code. The design is in
   `compiler-core/src/webassembly/wat_implementations.md`.

Focus on step 2 for now.

## External functions

`@external(webassembly, "<module>", "<function>")` calls a function that
the host, such as wasmtime, already provides. Functions can't come from other
`.wat` files. Only the module name `gleam_runtime` is different: it stands for a
fixed list of functions in `runtime.wat`, such as `print`, which
`wasm_lib.gleam` declares for users. Only Int, Float, Bool, Nil and String can
be passed so far, and functions with these types as arguments. Other types need
a decision of the user first. See "External functions" in `wat_implementations.md`. Skip the tour lessons
"Externals" and "Multi target externals", because they use Erlang and JavaScript
code.

## Development loop

Work is done in small passes, by one of two skills in `.claude/skills/`:

- `/wat-loop` implements the WAT design, one small task at a time.
- `/wasm-loop` adds language features that are still missing in `WasmOp`.

Each runs one pass, and `/loop /wat-loop` or `/loop /wasm-loop` keeps going.
What is implemented so far, and why `WasmOp` looks the way it does, is in
`compiler-core/src/webassembly/PROGRESS.md`.

The wasm tests run with `cargo test -p gleam-core webassembly`.

A dashboard at http://localhost:3000 shows the progress of the loops. It starts
with each session, or by hand with `bun .claude/dashboard/server.ts`.

## Rules

- Claude may modify code only in the `compiler-core/src/webassembly/`
  directory, the `compiler-core/src/webassembly.rs` file and the
  `.claude/dashboard/` directory. If a task needs a change anywhere else, stop
  and tell the user what change is needed and why, instead of making it.
- Both loops work on the `wasm_target_gen` branch. Claude may commit to it, but
  must not merge it into other branches and must not push to GitHub.
- Agents that write code should use the LSP tool (rust-analyzer) to understand
  the repository better: go to definition, find references, hover for types,
  and diagnostics after edits. It can return empty results while it is still
  indexing after a start, so retry or check with grep before trusting them.
