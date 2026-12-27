# From WasmOp to real WAT

Status: draft, under discussion. Nothing here is implemented yet.

## Context

`WasmOp` covers nearly all of the language tour, but the `.wat` files we write are
still pseudo code (`(@list ...)`, `(@if ...)`). This design is for step 2 of `CLAUDE.md`:
turn the tree into WAT that wasmtime can compile and run.

`WasmOp` can't be printed as WAT yet: it lacks the types of blocks and locals,
doesn't mark conversions to `Generic`, and says nothing about memory.

## Decisions

| Topic | Decision |
|---|---|
| Values | Linear memory. Typed, and boxed where generic |
| Freeing | Reference counting from the start |
| Runtime helpers | Handwritten WAT, embedded in the compiler |
| Stages | `WasmOp`, then a second tree of real instructions, then text |
| Compiling and running | The `wasmtime` crate, which also provides printing |
| Signatures of imported functions | **Open**, to discuss before stage 6 |

Proposed by Claude, not confirmed yet:

- **Printing** is one import, `gleam.print(pointer, length)`, defined through
  wasmtime's `Linker`. It writes to stderr, as `echo` does on the other targets.
  No WASI needed.
- **Int** is a wrapping `i64`. `x / 0` and `x % 0` give 0, as in Gleam elsewhere.
- **Where wasmtime goes:** `compiler-core` is also built for the browser, so there it
  can only be a dev-dependency, for tests. `compiler-cli` gets it as a normal
  dependency, for `gleam run`.

## Design

    TypedModule -> WasmOp -> ownership pass -> WatOp -> WAT text -> link.rs
      expr.rs    (typed)     ownership.rs     lower.rs   wat_op.rs  + runtime.wat

### Values

| Type | Local, argument, result | Boxed (`Generic`) |
|---|---|---|
| Int | `i64` | heap object |
| Float | `f64` | heap object |
| Bool, Nil | `i32` | pointer to a fixed object |
| all others | `i32` pointer | the same pointer |

- List elements, tuple and record fields, and captures are always boxed `i32` slots.
- Functions called through a value take and return only boxed values, so a
  `fn(Int) -> Int` can be passed where `fn(a) -> a` is expected.
- A direct `Call` uses the types in the callee's declaration.
- A new op, `AConvert { value, from, to }`, marks every place a value is boxed or
  unboxed. A call whose result is converted is not a tail call.

### Objects

Aligned to 8 bytes. Header: `i32` count, `u16` type id, `u16` variant index. The type
ids are those of `WasmValueType::get_value_type_id`.

| Object | After the header |
|---|---|
| Int, Float | 8-byte value |
| String | length in bytes, UTF-8 |
| BitArray | length in bits, bytes |
| List cell | first, rest. The empty list is one fixed object |
| Tuple | number of fields, fields |
| Record | number of fields, pointer to the variant name (for `echo`), fields |
| Function | table index, number of captures, captures |

Fixed objects (`Nil`, `True`, `False`, `[]`) start with a count of 1 held by the
runtime, so they are never freed and need no special check.

### Reference counting

Gleam values can't form cycles, so counting frees everything.

- **Functions own their arguments** and must release or pass them on. Nothing is left
  to release after a tail call, so tail calls keep working.
- `ownership.rs` walks each function backwards and marks each `LocalGet`:
  - `Move`: the last use, no change to the count
  - `Copy`: used again later, so retain
  - `Borrow`: an op only looks at the value, and the variable is still live after that
    whole op
- It adds `Release` where a branch doesn't use a variable that another branch does, and
  for unused variables, arguments and discarded statement values.
- A function called through a value loads and retains its captures first, then releases
  its closure object.
- Freeing uses a work list stored in the freed objects, so long lists don't overflow the
  stack.
- The allocator has a free list per size class and grows memory when they are empty.

### Modules stay independent

Each module is still compiled to its own text and joined by `link.rs`, so no fragment
may contain an absolute address or table index:

- **Strings** are passive `data` segments with unique names. Each literal is created
  once, at start, and kept in a global.
- **Function values** are passive `elem` segments. At start, a module grows the shared
  table and remembers where its part begins.
- **Constants** are mutable globals, set at start in the existing order.
- All of this happens in one `$init_<module>` function. The linker adds the runtime once
  and exports a `main` that calls every init in link order, then the program's `main`.

## Files

In `compiler-core/src/webassembly/`:

- `wasm_op.rs`, `expr.rs`: missing types, `AConvert`, ownership marks
- `ownership.rs`, `lower.rs`, `wat_op.rs`, `runtime.wat`: new
- `link.rs`: runtime, inits, start function
- `tests/`: `assert_wasm!` keeps its `WasmOp` snapshots, through a new
  `module_to_op_string`. A new `assert_run!` runs a program and checks what it prints.

**Outside the directories Claude may edit.** Each needs approval before its stage starts:

- `compiler-core/Cargo.toml`: `wasmtime` dev-dependency (stage 1)
- `compiler-cli/Cargo.toml`: `wasmtime` dependency (stage 7)
- `compiler-cli/src/run.rs`: replace the panic for this target (stage 7)
- `Cargo.lock`, and `deny.toml` if wasmtime's license isn't on its allowed list

`module_to_string` keeps its signature, so `codegen.rs` needs no change for this.

## Stages

Each stage is a few small commits, and all tests pass after each commit.

1. **Test setup.** Add wasmtime and `assert_run!`, proven with a handwritten module that
   prints and makes a tail call.
2. **Complete `WasmOp`.** No WAT yet, only snapshot changes.
   - result types on blocks, `AIf`, variables and field reads
   - `AConvert`, using signatures from one lookup function. It covers functions of the
     same module; imported ones wait for the open decision.
   - `&&` and `||` become `AIf`
   - unique names for discarded arguments
3. **Ownership pass**, with snapshots of the marks and releases.
4. **First running programs.** `WatOp`, its printer, the allocator, retain and release,
   and lowering of Int, Bool, Nil, variables, blocks, `AIf`, direct and tail calls,
   panics, and `echo` of those types.
5. **The rest of the values**, one commit group each:
   - strings and prefixes
   - lists, tuples and records, with structural equality
   - closures, function values and captures
   - constants
   - Float, where printing the shortest exact form is the hardest helper
   - bit array expressions
6. **Whole programs.** Settle the open decision, then support imports in the lowering,
   update `link.rs`, and switch `module_to_string` to WAT.
7. **`gleam run --target wasm`** through wasmtime in `compiler-cli`.

## Open decision, before stage 6

To box arguments correctly, a call must know the declared types of an imported function,
and the wasm code generator can't see them today. The options are:

- pass it the interfaces the build already has, with a small edit of `codegen.rs` and
  `package_compiler.rs`
- give every public function a second version where all values are boxed

Stages 1 to 5 don't depend on it, because the lookup is in one place.

## Not included

Externals (so `gleam_stdlib` too), `case` on bit arrays, `echo ... as`, source locations
in messages, and Ints beyond 64 bits. Where the lowering meets something not implemented,
the compiler stops with a clear message instead of writing broken WAT.

## Verification

- `cargo test -p gleam-core webassembly` after each commit, `cargo check --workspace`
  before it, and `cargo test -p gleam-core` at the end of each stage.
- wasmtime validates every module that `assert_run!` compiles.
- **Leaks:** the runtime counts live objects and exports the number. `assert_run!` checks
  that it is the same after `main` as after the inits, except for programs that panic.
- **Double frees:** in tests, freed objects get a marker as their type id, and touching one
  traps.
- **Stack and memory:** a tail-recursive loop of a million steps that allocates, and
  freeing a list of a million elements.
- Every tour sample already in `tests/` gets an `assert_run!`, as far as its features are
  included.
- After stage 7, `gleam run --target wasm` on a sample project with two modules.
- `PROGRESS.md` is updated with each stage. Its notes on what WAT generation has to do are
  replaced by how it is done.
