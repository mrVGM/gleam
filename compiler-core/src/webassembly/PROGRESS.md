<!--
  SPDX-License-Identifier: Apache-2.0
  SPDX-FileCopyrightText: 2026 The Gleam contributors
-->

# WasmOp progress

Kept up to date by the development loops: `.claude/skills/wasm-loop/SKILL.md` for `WasmOp`
and `.claude/skills/wat-loop/SKILL.md` for generating WAT.

## WAT generation

The design and the content of each stage are in `wat_implementations.md`.

| Stage | Status |
|---|---|
| 1. Test setup | done |
| 2. Complete `WasmOp` | done |
| 3. First running programs | done |
| 4. The rest of the values | done |
| 5. Whole programs | done |
| 6. `gleam run --target wasm` | done |

What works:

- Tests compile one or more Gleam modules to real WAT and run `main` of the last one in wasmtime.
  `assert_run!` checks what it prints, that it releases everything, that it never uses a
  freed object, and that the heap is intact.
- `gleam build --target wasm` writes the WAT of each module, and the linked program as
  `<package>.wat` and `<package>.wasm`. It exports `_start` and
  `memory`. It has no imports, unless its code uses external functions or the project has
  `wasi = true`. With WASI, it imports `fd_write` and can print.
- `@external(webassembly, ...)` calls functions of the host, with Int, Float, Bool, Nil
  and String.
- The host can call the public functions of the main module that have only Int, Float, Bool and String, or
  Nil as the result.
- `wasm_lib.gleam` can be copied into a project. It has `print` and `println` for stdout, and
  `print_error` and `println_error` for stderr, and `float_to_string`.
- `gleam run --target wasm` links the program with WASI and runs it in wasmtime, inside the `gleam` process
  (`compiler-cli/src/run_wasm.rs`). `echo` and panics print to stderr. The exit code is 1 after a
  panic or another trap, and 130 after Ctrl+C.
- Programs can use all types, and everything in the list "Implemented"
  below except UTF codepoints in bit arrays. These are still missing or simpler
  than on the other targets:
  - `echo` prints only a fixed text for lists, tuples, records and functions, such as
    `Internal List`.
  - Panics print only their message, such as `panic: Still working on it`, and then trap.
    `todo`, `assert` and `let assert` have the same `panic: ` before it.
  - For everything else `lower.rs` panics with the name of the missing feature, which
    `gleam build` shows as a bug of the compiler. The linked files of an earlier build stay
    as they were. This also happens in constants and functions that nothing uses and branches
    that never run. Only code after an op that never returns is skipped.
- The tour samples that need nothing else run in the tests too, with `assert_run!` next to
  `assert_wasm!`.
- In `runtime.wat`:
  - the allocator: `$rt.alloc` and `$rt.free`
  - growable stacks of values: `$rt.stack_create` and the other `$rt.stack_` functions
  - the tags of values, and the layouts of all objects
  - `$rt.init`, which creates the program stack and the work stack of `$rt.release`
  - reference counting for all objects: `$rt.retain` and `$rt.release`
  - the helpers that compiled code uses for the program stack, such as `$rt.push` and
    `$rt.release_below`
  - the operators on Int and Float, such as `$rt.add_int`, and equality of all types
  - calling function values: `$rt.call_value`, and the table of these functions
  - bit array expressions: `$rt.join_bit_arrays`, and a helper for each kind of segment
  - creating and reading lists, tuples and records, such as `$rt.create_list` and
    `$rt.get_field`
  - printing Nil, Bool, Int, Float and String, and a fixed text for all other types:
    `$rt.echo`. The line with the source location, colours and
    the message of `echo ... as` are missing.
  - printing the message of a panic: `$rt.panic`

  Their tests drive them from Rust and check the whole heap (`tests/heap.rs`).
- `WatOp`, the tree of real instructions, and its printer in `wat_op.rs`. `lower.rs` makes
  it from `WasmOp`, and `link_program` in `link.rs` joins the runtime and all modules of a
  program. `link` makes the linked file from it. The pseudo code of `WasmOp` is only in the
  snapshots of `assert_wasm!`, from `module_to_op_string`.
- `$rt.echo` calls `fd_write` several times for one `echo`, and each call is written right away.

Decisions that are not in the design:

- wasmtime is on version 48. Only its long-term support releases are used, which are those whose
  number is a multiple of 12. An upgrade can change the version of `rustc-hash`, and with it the
  order in which `pubgrub` resolves packages. Gleam's resolver depends on that order when a
  package has optional dependencies. So run the `dependency::` tests many times after an
  upgrade, since they can still pass in some runs.
- The printer of `WatOp` writes to the formatter instead of making a `Document`, because
  lines never have to be broken. Indentation stops at 40 spaces, or the text would grow
  with the square of the depth.
- `lower.rs` doesn't use recursion. It has a stack of steps: an op adds one for each of its
  operands, and one that finishes it.
- `assert_run!` notices when `main` reserves too little space, but not always for the
  functions that it calls. These need a test like `space_is_the_greatest_height` in
  `tests/lower.rs`.
- A read of a variable's part, such as the first element of a list, copies the variable to
  the stack first. Reading directly from its slot was measured, and saves only 3 to 11%.
- A program can have at most 100,000 different string literals, because each one has a data
  segment and wasmtime allows no more of them. Each module that uses a named function as a
  value has a literal for its name, which counts too.

Not decided yet:

- How `echo` prints the content of nested values, which was put off: whether a list of
  printable Ints is a charlist, as on the other targets, whether a record has field labels,
  and whether a bit array with valid UTF-8 is a string. The other targets differ for the last
  two. Printing the names of variants needs them as fixed strings. In a prototype, that made
  the init of a module with 4,000 variants take 8 s more to compile, so measure it.

## Implemented

- Function signatures with Int, Float, String, Bool, Nil, List, function, record
  and generic types
- Int, Float and String literals, including string escapes
- `True`, `False` and `Nil`
- Binary operators, `!x` and `-x`
- `echo` without a message, also as a pipeline step
- `let` with a variable name, and reading variables and arguments
- `let` with a discard pattern, `_` or `_name`
- Block expressions
- List literals, also with a tail: `[1, 2, ..rest]`
- Calls of named functions, also with labelled arguments
- Tail calls
- Named functions as values, and calls of functions held in values
- Anonymous functions, including the variables they capture, and function captures
- Pipelines
- `case` with Int, Float, String, Bool, Nil and variable patterns, string
  prefixes, lists, tuples and records, also with guards
- Tuples and `.0` access
- Bit array expressions
- `use`
- `todo` and `panic`
- `let assert`
- `assert`
- Records of custom types, with field access and updates, and constructors as
  functions
- `let` with a pattern that always matches, such as `#(a, b)`
- Module constants holding literals, functions, lists, tuples, records, bit arrays or
  other constants
- Imports of modules, with qualified, aliased and unqualified functions, constants
  and constructors
- External functions of the host
- One program from all modules, `build/dev/webassembly/<package>.wat`, and the same in the binary
  format, `<package>.wasm`, which browsers, node and bun can load

## Tour lessons used

- Ints: `echo`. This also covers Number formats and Equality.
- Floats: local variables. This also covers Assignments.
- Strings: string escapes.
- Bools: `True` and `False`.
- Discard patterns: `let _x`. This also covers Type annotations.
- Blocks: block expressions. Type aliases needed nothing new.
- Lists: list literals and prepending.
- Constants: module constants.
- Functions: calls. This also covers Labelled arguments and Label shorthand syntax.
- Higher order functions: functions as values.
- Anonymous functions: closures. This also covers Function captures.
- Generic functions: the `Generic` value type.
- Pipelines: pipelines and `|> echo`.
- Deprecations: `Nil`. This also covers the Nil lesson.
- Case expressions: `case` on plain values. This also covers Variable patterns.
- String patterns: string prefixes.
- List patterns: matching on lists. This also covers Recursion, List recursion,
  Multiple subjects, Alternative patterns and Pattern aliases.
- Tail calls: marking them.
- Tuples: tuples and `let` with a pattern.
- Custom types: records. This also covers Records, Record accessors, Record pattern
  matching, Record updates, Generic custom types and Results.
- Bit arrays: bit array expressions.
- External gleam fallbacks: needed nothing new.
- Bool assert: assert.
- Let assert: let assert.
- Todo: todo and panic. This also covers Panic.
- Use: use expressions. Opaque types needed nothing new.
- Modules: qualified imports. This also covers Unqualified imports.
- Guards: guards. No lesson uses `!x` and `-x`, which were added along with them.

## Design decisions

- Blocks are numbered per function, starting from 1 (`BlockIds` in `expr.rs`).
  A counter shared by the whole process made the output depend on what else was
  compiled before, so snapshots could change between test runs.
- A `Block` lists the ops of its statements and results in the value of the last one.
  The values of the others are unused, so `lower.rs` drops them.
  Every block and branch leaves one value or never returns, and the variables of a block
  aren't read after it.
- `AEcho` results in the value it prints, because `echo` can be used inside
  other expressions.
- `LocalSet` holds the value it stores and also results in it, because a function
  can end with a `let`.
- `let _x = value` lowers to just the value, with no op of its own. The value
  still has to run, and is the result when the `let` comes last.
- A block expression is a nested `Block`, even with a single statement. Variables
  defined in it are not visible after it, but their numbers are not reused, since
  all variables of a function share one set of locals.
- `AList` holds all elements and an optional tail, instead of one op per prepended
  element. The elements run left to right and then the tail, but a linked list is
  built from its end. So all of them are on the program stack before the list is made.
- Constants are module-level values, as in JavaScript, and not copied to where
  they are used, as in Erlang. They come before the functions, each after the
  constants it uses. WAT globals only allow simple initial values, so all
  constants are set when the module starts.
- Functions and constants are named after the module that defines them, as in
  `$fn_app/math.add` (`WasmName`). The names are unique in the program, so an import
  needs no op of its own and modules are linked by putting their code together.
- Each module is still written to a file of its own, and `link.rs` joins those files.
  A module loaded from the build cache has no syntax tree to lower again. A change of
  the output format needs `gleam clean`, or old files are linked, such as the pseudo code of
  older compilers. A change of `runtime.wat` doesn't, because every build links again.
- The linked file has the module named after the package and what it imports, directly
  or not. Imported modules come first, because constants can use theirs. `main` is
  exported if it is public and has no arguments. Otherwise the file has only the rest.
- `import app/math.{add} as _` isn't in the `imported_modules` of a module, so the
  linker also looks at the values it references.
- An unqualified constant in a guard is replaced by its value, also one of the same
  module. The type checker does that. So the guard creates a list in it again each time,
  and a constructor in it is a new function, which isn't equal to the constant. JavaScript
  gives the same results.
- `Call` names a function. Labels need nothing here, because the type
  checker already puts the arguments in the order of the parameters.
- `CallValue` calls a function held in a value. It is separate from `Call` because
  a direct call is cheaper, and a value may hold a closure with captured
  variables. The design describes how it is stored.
- Calls in tail position are marked with `is_tail` once the body of a function is
  complete, and printed as `return_call`. WebAssembly has instructions for them, so
  recursion doesn't have to become a loop, as it does in JavaScript, and calls of
  other functions benefit too.
- `Closure` stays in the tree where the function is written and lists the locals it
  captures. `lower.rs` moves the body to a function of its own. A
  function between a variable and its use captures it too, to pass it on.
- Blocks and variables of anonymous functions are numbered together with those of
  the function around them, so a captured variable keeps its name in the body.
- `Generic` is the type of values whose type is a type variable. One function is
  generated for all types, instead of a copy for each, as on the other targets.
- A pipeline is a `Block` that stores the value of each step in a variable, `$l__pipe`,
  as the type checker expands it. An `echo` step stores nothing, because the
  variable already holds the value it results in.
- `case` follows the decision tree that the compiler already makes from the
  patterns, as in JavaScript. A subject that isn't a variable is stored in
  `$l__subject` first, so it runs only once. The last branch has no check, since
  one of the patterns always matches.
- The parts of a value that a pattern gives access to, such as the rest of a string,
  are stored in `$l__part` once the check passed, and only if they are used.
- The string prefix ops hold the prefix itself and not its length, so they don't
  depend on how strings are encoded.
- Tuples have ops and a value type of their own, not those of records, so that
  `echo` can tell them apart.
- `let` with a pattern puts its checks and variables directly into the surrounding
  block, since later statements read the variables. Only when it comes last does it add
  the whole value, as the result.
- A record holds its variant and its fields in order. Labels are gone, because the
  type checker turns them into positions. `Result` is a custom type like any other,
  but `Bool` and `Nil` have ops of their own.
- A constructor used as a function lowers to a `Closure` that makes the record.
- `APanic` always holds a message, with the same defaults as JavaScript. `Trap` stays
  for code that the type checker proved can't run.
- A `let` has one pattern, so its checks run one after the other instead of nesting.
  Each check of a `let assert` has its own `APanic`, which repeats the message in the
  code, but at most one of them runs.
- The segments of a bit array hold their size in bits, with the unit and the
  default size already applied.
- `!x` lowers to `x == False` and `-x` to `0 - x`, so they need no ops.
- A clause that the tree reaches in several places is lowered once for each.
- Operands are lowered left to right, so numbering follows the source.
- Shadowing variables get a number, `$l_x` then `$l_x$1`, because they can have
  different types and the old value may still be needed. Arguments are read as
  `$arg_x`.
- `AConstString` holds the content of the string, with escapes already decoded.
  They are added back, in WAT syntax, only when printing.
- `&&` and `||` lower to `AIf`, because the right operand must only run when the left one
  doesn't decide the result. A call in the right operand can be a tail call. `ABinOp`
  always runs both of its operands.

## Known gaps

- Building a long string piece by piece with `<>` is slow, because each step copies the
  whole text. 100,000 steps with 10 bytes each take 1.6 s, and with 100 bytes more than
  30 s. A fix needs variables that are moved at their last use, and strings with spare
  capacity.
- Comparing two values that were built separately, and where each level holds the level below
  twice, takes twice as long with each level. 25 levels took 1 s. The JavaScript target has
  no protection against this either.
- A program that runs out of memory traps without a message. Releasing a value can need
  memory too, if it is nested very deeply other than through its last field or next cell.
- Int literals must fit in 64 bits. Larger ones make the compiler panic.
- The size of a bit array segment times its unit is computed with 64 bits and wraps, or makes
  the compiler panic for literals. Only sizes above 2^55 can do this.
- Records don't hold the labels of their fields, which `echo` may want to print.
- `case` with patterns of bit arrays is not implemented. A `let assert` with one, such as
  `let assert <<a>> = x`, makes the compiler panic when its variables are used later.
- `APanic` doesn't hold the module, function and line that Gleam reports with the
  error.
- `echo` with a message (`echo x as "..."`) is not implemented. `AEcho` also lacks
  the source location that the other targets print.
- Projects that depend on `gleam_stdlib` can't be built. Functions with only Erlang and
  JavaScript externals are left out, but modules such as `gleam/string` also have code
  with `@target` that has no variant for this target.
- Externals can't have lists, tuples, records, functions, bit arrays or generic types as
  arguments or results, and types can't be external.
- Public functions with other types aren't exported, and neither are those with the names `memory`,
  `create_string` and `release_string`. The build doesn't report this.
- Without WASI, `echo` prints nothing and a panic gives no message, only the trap of the host.
- A program needs a host import if any function in its modules uses it, also if nothing calls that
  function.
- Gleam code can't call most WASI functions, because Int is passed as `i64` and they expect `i32`.
- Packages without a module named after them get no linked file, and the linked file
  includes functions that nothing calls.
- `gleam run -m` with another module, `gleam test` and `gleam dev` show an error, because only
  the module named after the package is linked.
- Programs can't read the arguments of `gleam run`.
- A project with `wasm_lib.gleam` in it only compiles for WebAssembly, because its functions have no
  implementation for the other targets. A program that imports it always needs WASI.
- A failed `let assert` doesn't report the value that didn't match, and a failed
  `assert` doesn't report the operands or arguments of its condition.
