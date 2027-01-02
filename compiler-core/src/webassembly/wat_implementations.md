<!--
  SPDX-License-Identifier: Apache-2.0
  SPDX-FileCopyrightText: 2026 The Gleam contributors
-->

# From WasmOp to real WAT

Status: accepted. It is implemented in small tasks by the loop in
`.claude/skills/wat-loop/SKILL.md`, and `PROGRESS.md` shows how far it is.
[README.md](README.md) explains the target to its users.

## Context

`WasmOp` covers nearly all of the language tour, but before this design the `.wat` files were
pseudo code (`(@list ...)`, `(@if ...)`). This design is for step 2 of `CLAUDE.md`:
turn the tree into WAT that wasmtime can compile and run.

`WasmOp` can't be printed as WAT: it says nothing about memory, or about when values are
retained and released.

## Decisions

| Topic | Decision |
|---|---|
| Values | A type tag and 8 bytes of data, the same for every type. 16 bytes in memory |
| Memory | Linear memory only, no wasm GC objects |
| Allocator | TLSF, as in AssemblyScript |
| Stack | A growable data structure in the runtime, allocated with TLSF |
| Calls | Functions without wasm parameters. Arguments, variables and results are on one global program stack |
| Strings | Length in bytes, then UTF-8. Not zero-terminated |
| Freeing | Reference counting from the start. Each slot with a pointer counts as one reference |
| Runtime helpers | Handwritten WAT, embedded in the compiler |
| Stages | `WasmOp`, then a second tree of real instructions, then text |
| Compiling and running | The `wasmtime` crate, with the `wasmtime-wasi` crate for printing |

Also decided:

- **Printing** is one import, `fd_write` of WASI preview 1 (`wasi_snapshot_preview1`), so
  every runtime with this version of WASI can run a program. `echo` writes to stderr with it, as
  on the other targets, and Gleam code can print to stdout and stderr with `wasm_lib.gleam`. WASI reads the text from the memory of the
  program, which `runtime.wat` exports as `memory`. Printing never fails: text that can't be
  written is left out. Preview 2 would need a component around the program.
- **WASI is only imported when it is needed**, so a simple program runs in any host. That is if
  its code uses an external function of WASI or a function that prints, or if the `gleam.toml` of the root project has
  `wasi = true` in the section `[webassembly]`. Otherwise the linker adds a `$rt.fd_write` that
  always fails, so `echo` prints nothing and a panic only traps. `gleam run` always links with
  WASI, but only in memory. The built file follows the setting.
- **External functions** use `@external(webassembly, "<module>", "<function>")`. Each
  one is an import, which the host must already provide, except for those of `gleam_runtime`. Linking other `.wat` files with
  functions was implemented and then removed on purpose. See "External functions" below.
- **Int** is a wrapping `i64`. `x / 0` and `x % 0` give 0, as in Gleam elsewhere.
- **Where wasmtime goes:** `compiler-core` is also built for the browser, so there it
  can only be a dev-dependency, for tests. `compiler-cli` gets it as a normal
  dependency, for `gleam run`.

Decided for now, and may change later:

- **Variants without fields** are fixed objects of each module that uses them, created at
  start, so using `None` doesn't allocate. Types share them if their
  variants have the same index and name.
- **`echo` prints the same as on JavaScript**, such as `User(name: "Bob", ids: [1, 2])`, except that a list
  of Ints is always a list, and never `charlist.from_string("Hi")`. That is only useful on Erlang.
- **`echo` of a function** prints only its signature, such as `fn(a, b)`. The arguments always have
  these names, because the program doesn't have the real ones.
- **`echo` of a Float** prints the shortest digits that are read back as the same number:
  `2.0`, `0.1`, `-0.0`, with an exponent from 1e21 up and below 0.000001, such as `1.0e21` and
  `1.0e-7`. The digits are the same as in JavaScript. The others are `Infinity`, `-Infinity` and
  `NaN`, which never has a sign. `$rt.write_float` finds the digits with exact arithmetic on large
  integers. Algorithms such as Ryu are faster, but every program would need their tables of about
  10 KB.
- **Panics** print one line and then trap, such as `panic: Still working on it`. It starts with
  `panic: ` for `todo`, `assert` and `let assert` too, whose default messages say what they are.
  It goes through `$rt.print` as well, because that already writes to stderr. The message is
  printed as it is, so one with line breaks takes more than one line. Without WASI there is only
  the trap.
- **Equality** is one runtime function that compares contents. A named function is equal to
  itself everywhere, also between modules. Any other function, such as a closure or a
  constructor used as a value, is only equal if it is the same object. For Floats,
  `0.0 == -0.0` is True, and NaN isn't equal to itself. All of this is as in JavaScript.

## Design

    TypedModule -> WasmOp -> WatOp -> WAT text -> link.rs
      expr.rs      lower.rs   wat_op.rs        + runtime.wat

### Values

Every value has the same shape: a tag that says its type, and 8 bytes of data.

| Type | Data |
|---|---|
| Nil | 0 |
| Int | the `i64` |
| Float | the bits of the `f64` |
| Bool | 0 or 1 |
| List | pointer to the first cell, or 0 for `[]` |
| String, BitArray, Tuple, Record, Function | pointer to the object |

- **In memory** a value is a 16-byte slot: the tag at offset 0, 4 unused bytes that are 0,
  and the data at offset 8, so the data is always aligned.
- Slots are the same on the program stack and inside heap objects.
- Generic code needs no conversions, and a call needs no types from the callee, also when
  it is in another module.
- Tags are the ids of `WasmValueType::get_value_type_id`, renumbered so that all types
  stored in place come before those with a pointer. One comparison then tells whether a
  value is counted.
- Pointers are 4 bytes, so the upper half of the data is 0 for them.

### Objects

Aligned to 8 bytes. Each starts with an `i32` reference count, and the fields before the
first slot take 8 or 16 bytes, so that slots are aligned too. The type is in the tag of
the values that point to the object, so the object doesn't repeat it.

| Object | After the count |
|---|---|
| String | length in bytes, UTF-8 bytes |
| BitArray | length in bits, bytes |
| List cell | pointer to the next cell or 0, first element (a slot) |
| Composite (Tuple, Record) | variant index, number of fields, pointer to the description of the variant (for `echo`), fields (slots) |
| Function | table index, number of captures, pointer to the description, captures (slots) |

Strings store their length because `"a\u{0000}b"` is a valid Gleam string, which a
terminator would cut short, and because `<>`, `==` and printing all need the length.

The unused low bits in the last byte of a BitArray are always 0, so that comparing the bytes
is enough.

Tuples and records share the Composite layout, so they also share the code for creating,
reading, comparing and freeing them. They keep separate tags, which tell `echo` how to
print them. A tuple has no variant, so its pointer and its variant index are 0. A description has the
name of the variant and the labels of its fields. `description.rs` explains the layout.

A Function has the same layout, so it is created in the same way. Its description has the number
of its arguments and its name. That is `<module>.<name>`, which is unique in the program, or empty
for an anonymous function. The pointers to descriptions aren't counted references.

Fixed objects, such as string literals, start with a count of 1 held by the module that
creates them, so they are never freed and need no special check.

### Allocator

TLSF, handwritten in `runtime.wat`. Allocating and freeing take constant time, and free
neighbours are merged. It grows the wasm memory when no free block is large enough, to at
least twice its size. If there is no memory left, the program traps without a message.

New memory is already a valid empty heap, so the allocator needs no init function.

### Stack

A data structure of the runtime, not a Gleam value, so it has no reference count:

- The stack is a small block with a pointer to its items, its length and its capacity.
  Items are 16-byte slots, and length and capacity count items, not bytes.
- `push` on a full stack allocates a block twice as large, copies the items and frees the
  old block. The address of the stack itself never changes.
- The operations are create, reserve space, push, pop and destroy. They only move values
  and never change a reference count. Popping from an empty stack traps.
- The capacity never shrinks, so a function keeps the space it reserved while others run.
  The memory is only given back when the stack is destroyed.

The program stack is one of these. The runtime also uses stacks instead of recursion to
free, compare and print nested values, so deep nesting doesn't overflow the wasm stack.

### Program stack and calls

One global stack, the program stack, holds the arguments, captures, variables and temporary
values of all running functions. Compiled functions have no wasm parameters or results, so
they all have the type `() -> ()`. Runtime helpers are handwritten and use normal wasm
parameters and locals.

    start index -> | arguments | captures | variables and temporary values ...

- **Start index.** The only wasm local. A function sets it on entry to the length of the
  stack minus the number of its arguments and captures.
- **Expressions** take their operands from the top of the stack and push one value.
- **Variables** are the slot where their value was pushed. The compiler knows how many
  values are on the stack at every point, so the offset from the start index is a constant
  in the code. Reading a variable pushes a copy.
- **Blocks and branches** leave exactly one value. At the end of a block its variables are
  released, and the result moves down into their place. When a block ends with a `let`,
  its value is the result, since nothing can read the variable any more.
- **After an op that never returns**, the rest of the block is not compiled. It never runs,
  and can name variables that were never set, after a `let assert` whose pattern never
  matches. These ops are panics, traps, tail calls, and any op that always runs one. So a
  missing feature in that code doesn't stop the compiler.
- **Deep recursion** that isn't a tail call uses the wasm stack, and traps when that is
  full. With the defaults of wasmtime this happens at about 10,000 levels.
- **Results.** A function releases all its slots and leaves its result at the start index.
  For the caller, a call replaces the arguments with one result.
- **Tail calls** compute the new arguments first, because they may use the old ones:
  1. push the new arguments
  2. release everything from the start index up to them
  3. move them down to the start index
  4. `return_call`
- **Calling a function value.** The function is evaluated before its arguments, so it is
  below them. The helper `$rt.call_value` moves the arguments down over it, reserves room
  for its captures and pushes copies of them, releases the Function object and makes the
  call with `return_call_indirect`. In a tail call, the slots of the caller are released
  first, as above, except for the function and the arguments. The number of arguments isn't
  checked, because the type checker guarantees it.
- **Anonymous functions** become functions of the module, named after the function around
  them, such as `main$1`. Function captures and constructors used as values are anonymous
  functions too. Each evaluation creates a new object. Named functions are values without
  captures.
- **Indices, not addresses.** The stack moves in memory when it grows, so code never keeps
  the address of a slot.
- **Space** is checked once when a function starts, for the most slots it can use, and not
  on every push. Helpers that push check for themselves.

For example:

```gleam
fn count(list, total) {
  case list {
    [] -> total
    [_, ..rest] -> count(rest, total + 1)
  }
}
```

The second clause changes the stack like this:

| Step | Stack from the start index |
|---|---|
| start | list, total |
| set `rest`, retained | list, total, rest |
| push the new arguments, `rest` retained again | list, total, rest, rest, total + 1 |
| release the old slots, which frees the first cell if nothing else uses it | -, -, -, rest, total + 1 |
| move the arguments down, then `return_call` | rest, total + 1 |

### Lowering

Compiled code uses the program stack through a few runtime helpers:

| Helper | |
|---|---|
| `$rt.enter` | reserves the space of a function and returns its start index |
| `$rt.push` | pushes a value that needs no object |
| `$rt.push_copy` | pushes a copy of a slot, retained |
| `$rt.drop` | removes the newest value and releases it |
| `$rt.pop_bool` | takes a Bool off the stack, for `if` |
| `$rt.release_below` | releases the slots from an offset on, except for the newest ones, which move down into their place. Used at the end of blocks and functions and before tail calls |

They trap on slots that don't exist, which only a bug in the compiler can cause.

The lowering tracks the **height**, the number of slots above the start index. It is the number of
arguments at the start, including unnamed ones (`_`). Every op raises it by one. `space` is the
greatest height minus the number of arguments.

| `WasmOp` | Instructions |
|---|---|
| `AInt`, `AFloat`, `ABool`, `ANil` | `Push` |
| `AConstString` | `PushString`, which pushes the object that the module created for the literal, retained |
| `LocalGet` of an argument | `PushCopy` with its position |
| `LocalGet` of a variable | `PushCopy` with the height before its value was pushed |
| `LocalSet`, not last in its block | the value. It stays where it is and becomes the variable, so there is no other instruction |
| `LocalSet`, last in its block | only the value. Nothing can read the variable any more |
| any other op of a block that isn't the last | the op, then `Drop` |
| end of a `Block` | `ReleaseBelow { offset: height before the block, count: 1 }`, only if the block has variables |
| `AIf` | the condition, then `If`. Both branches start at the height without the Bool and end one higher |
| `Function` | the body, and at its end `ReleaseBelow { offset: 0, count: 1 }`, only if the height is more than 1. The block that is the body has no end of its own, so everything is released once |
| `Call` | the arguments in order, then `Call`. The height is then that before the arguments, plus 1 |
| `Call` with `is_tail` | the arguments, `ReleaseBelow { offset: 0, count: arguments }` if there is anything below them, then `ReturnCall` |
| `APanic` | the message, then `(call $rt.panic)`, which prints it and traps. If the message itself never returns, there is no call |
| `Trap` | `Unreachable`, without a message, because the type checker proved that it never runs |
| `AEcho` | the value, then `(call $rt.echo)`, a helper without parameters that prints the newest value and leaves it |
| `ABinOp` | left, right, then `(call $rt.<kind>)`, such as `$rt.add_int`: a helper without parameters that replaces both operands with the result |
| `AStringStartsWith` | the string, then `(call $rt.string_starts_with <prefix>)` with the address of the prefix, which is a literal of the module |
| `AStringAfterPrefix` | the string, then `(call $rt.string_after_prefix <length>)` with the length of the prefix in bytes |
| `AList` | the elements in order, then the tail or an empty list, then `(call $rt.create_list <count>)`. `[]` is only the empty list |
| `AListIsEmpty`, `AListFirst`, `AListRest` | the list, then `(call $rt.list_is_empty)`, `$rt.list_first` or `$rt.list_rest` |
| `ATuple` | the fields in order, then `(call $rt.create_composite <tag> <variant> <count> <name>)`, with 0 as the variant and the name |
| `ATupleGet` | the tuple, then `(call $rt.get_field <tag> <index>)` |
| `ARecord` | the fields in order, then `$rt.create_composite`, as for a tuple, with the variant index. Without fields, only `(call $rt.push_object <tag> <record>)` with the fixed object, retained |
| `ARecordIsVariant` | the record, then `(call $rt.is_variant <variant>)`, which consumes it |
| `ARecordGet` | as `ATupleGet` |
| `FunctionRef` | `(call $rt.push_object <tag> <function>)` with the fixed object of the module for it, retained |
| `Closure` | `PushCopy` for each capture, then `$rt.create_composite`, as for a record, with the table index as the variant index |
| `CallValue` | the function, the arguments in order, then `(call $rt.call_value <arguments>)`. With `is_tail`, `ReleaseBelow { offset: 0, count: arguments + 1 }` if there is anything below them, then `return_call` |
| `ABitArray` | for each segment in order the value, the size if it has one, then a helper that replaces them with a bit array, such as `(call $rt.int_segment <is little>)`. Then `(call $rt.join_bit_arrays <count>)`, unless there is exactly one segment |
| `LocalGet` of a capture | `PushCopy` with its position after the arguments |
| `Constant` | a function without arguments: the value, then `SetConstant`, which moves it from the stack into the globals. It is the only function that leaves no result |
| `ConstantGet` | `(call $rt.push_retained <tag> <data>)` with the globals of the constant |
| anything else | the compiler stops with a clear message |

A chain of `AIf` or of operands can be very long, so neither the lowering nor the printer
may use recursion for it.

Every variable of a function has a name of its own in `WasmOp`, so one map from names to
slots is enough. The end of a block removes its variables from it. Reading a variable that
isn't in it is a bug in the compiler, and stops it with a message. A `LocalSet` that isn't
directly in a block doesn't occur. It would only give its value.

Int operators wrap. Division rounds towards 0, and a remainder has the sign of the left
operand, as on the other targets. `$rt.div_int` gives 0 for `x / 0`, and must handle the
smallest Int divided by -1, where `i64.div_s` traps. The result wraps to the smallest Int.

Float operators follow IEEE 754, as in JavaScript, with one exception: dividing by 0.0 or
-0.0 gives 0.0 for every left operand, also for NaN. The bits of a NaN can differ between
machines, so nothing may depend on them.

`$rt.eq` and `$rt.not_eq` remove both operands, so they release them after comparing. They
trap for two values of different types, which only a bug in the compiler can cause. Floats
are compared as numbers and not by their bits, before the check for the same data, which
would make a NaN equal to itself.

Comparing lists, tuples and records uses the work stack of `$rt.release`, which is empty
whenever a comparison starts. An item is a pair of objects that still have to be compared:
their tag, and both addresses in the data. It isn't a Gleam value and holds no references.
The next cell of a list and the last field are compared last, as in `$rt.release`, so long
lists need little space. The same address always means equal, also for an object that
holds a NaN. Different addresses only mean
different for anonymous functions. Named functions are compared by their names.

A helper can read a fixed object of the module by its address, without a slot or a
reference, because the module's own reference keeps the object alive. The prefix helpers do
this. They replace the string, which they release, with the result.

`<>` always makes a new String and copies both operands, also when one is empty.

All elements of a list literal are on the program stack before the list is made, because it
is built from its end, and the elements have to run in order. So a literal with n elements
needs n + 1 slots.

Bit array segments work as in JavaScript. An Int with a size of 0 or less gives no bits. A
Float size other than 16, 32 and 64, a bit array with fewer bits than its size, and more than
0xffffffff bits trap. Only 16-bit Floats are different, because JavaScript's conversion gives
wrong numbers for some: they are rounded as IEEE 754 says. A NaN is always written without a
sign.

Reading a part of a list, tuple or record consumes the object, which is usually the copy that
`LocalGet` pushed. The helper retains the part, then releases the object, then pushes the
part. In this order, because the release can free the object and all that only it holds.
Reading what isn't there traps: the first of `[]`, a missing field, or a value with another
tag.

### Reference counting

Gleam values can't form cycles, so counting frees everything. There is one rule: **every
slot that holds a pointer counts as one reference**, on the program stack or in an object.
The pointer to the next cell of a list counts too.

- **Copying** a value retains it: reading a variable, a field, an element or a constant.
- **Moving** a value doesn't change its count: a result or argument that moves down, or
  values taken from the stack into a new list, record or closure.
- **Removing** a value releases it.
- A new object starts with a count of 1, for the slot it is pushed to.
- Captures are retained when the Function object is created and released when it is freed,
  which can be after the function that created it returned.
- Retain and release do nothing for tags stored in place and for `[]`.
- `release` is a runtime helper that also frees what an object holds. It works through a
  separate stack kept for this, and returns when that is empty. It never calls itself:
  1. push the value
  2. pop a value and lower its count by one
  3. if the count is now 0, push the counted values the object holds, and free its memory
  4. go on with step 2 until the stack is empty
- For a list cell, the next cell is pushed first and the element after it. The element is
  then popped first and fully released before the next cell, so the stack stays small for
  long lists too. Fields and captures are pushed from the last to the first, so that
  records that form a list, such as `Cons(first, rest)`, are as cheap.
- The count is signed. Retaining or releasing an object whose count isn't positive traps,
  and so does going beyond 0x7fffffff, which 4 GiB of memory can't reach.
- Panics release nothing, because the program ends there.

The costs, accepted for the first version: every value goes through memory, so arithmetic
is slower than with wasm locals, and a variable is kept until its block ends or a tail call
is made, not only until its last use.

### Modules stay independent

Each module is still compiled to its own text and joined by `link.rs`, so no fragment
may contain an absolute address or table index:

- **Strings** are passive `data` segments with unique names. Each literal is created
  once, at start, and kept in a global.
- **Variants without fields** have a global each. They are created after the strings, through
  the program stack, which has room for them in its first 16 slots. The same variant can have
  a different object in each module, so equal addresses can only be a shortcut for equality.
- **Function values** are passive `elem` segments. At start, a module grows the shared
  table and remembers where its part begins. A module has a fixed object for each named
  function that it uses as a value. Each module has its own table entry for such a function,
  so the table index doesn't identify it, but its name does.
- **Constants** are pairs of mutable globals, for the tag and the data. Each constant has a
  function with its name, which reserves its own space, computes the value and moves it into
  the globals. The init calls these functions as its last step, in the order of `WasmOp`,
  which has every constant after those that it uses. The module keeps its reference to the
  value forever. Constants that nothing uses are set too.
- **The runtime** has names that start with `$rt.`, which compiled names can't. It comes
  first in a program, because it has an import, and those have to come before everything else.
  Only the imports of external functions are before it.
- All of this happens in one `$init_<module>` function. Every module has one, also when it
  is empty, so the linker can call it without looking at the code.
- The linker adds the runtime once and writes two functions. `$init` calls `$rt.init`,
  which creates the stacks of the runtime, and then every init in link order, but only the first
  time that it is called. The exported
  `_start` calls `$init`, then the program's `main`, and releases its result. WASI runtimes
  call the function with this name. It is left out
  if the main module has no public `main` without arguments.
- The build also converts the linked file to the binary format, `<package>.wasm`, with the crate
  `wat`. Names of functions are kept for backtraces. Text that can't be converted is a bug of the
  compiler, so it panics before it writes either file.
- The linked file is one `(module $<package> ...)`. The files of the modules have no such
  wrapper and aren't valid on their own, because they use the runtime. A program exports only
  `_start` and `memory`, the public functions of the main module that a host can call,
  `create_string` if an import results in a String, and it and `release_string` if one of those
  functions has a String.

### External functions

```gleam
@external(webassembly, "my_host", "add")
pub fn add(a: Int, b: Int) -> Int
```

The host gets plain wasm types. It sees nothing of the program stack.

| Gleam | Parameters | Result |
|---|---|---|
| Int, Float | `i64`, `f64` | the same |
| Bool | `i32`, 1 or 0 | `i32`, anything but 0 is True |
| Nil | none | none |
| String | two `i32`: the address of the UTF-8 bytes, and how many there are | `i32`: a new String object |
| function | `i32`: the address of the Function object, see "Callbacks" | not allowed |

The type checker rejects all other types for now, and external types.

- **Strings:** arguments are borrowed, so they are only valid during the call. A result must be
  a new object from the export `create_string(length)`, with valid UTF-8 from offset 8 on. The
  caller takes over the only reference to it.
- **Lowering:** an external becomes a normal `$fn_<module>.<name>`. It reads its arguments from
  their slots, pushes the result and releases the arguments. So calls, tail calls and function
  values need nothing special. The external is used even if there is a Gleam body too.
- **Imports** are named `$import_<module>.<name>`, after the Gleam function. A program has the
  imports that some function or constant in its modules uses, also if that one never runs. For
  any other external, the linker writes a function with the same name that traps, so the code of
  the module stays the same. `gleam run` has only the functions of WASI, and wasmtime names the one that is missing. WASI functions take
  addresses, so they can't print a String. So for now, externals are only useful with a host
  that provides its own functions.
- **Runtime functions** are externals of the reserved module `gleam_runtime`, such as `print`. They
  have no import, and the call goes to `$rt.lib_<name>` in `runtime.wat`. They handle memory
  themselves, so Gleam code never sees an address. Only functions from the list in `external.rs`
  can be declared, with exactly the types there. Anything else is an error when linking, also if
  nothing uses the declaration. The list also says which ones need WASI: `float_to_string`
  doesn't, but a program that imports `wasm_lib` always does, because `println` in it counts as
  used. A new function needs an entry in that list, its code in
  `runtime.wat` and a declaration in `wasm_lib.gleam`.
- **`wasm_lib.gleam`** has these declarations, and functions that are built on them, such as
  `println`. Users copy it into their project.
- **Cached modules** have no syntax tree, so each module also gets a `<module>.links.json`
  for the linker, with its externals and the functions that its code uses (`Links`).
- Functions and constants that can't run on this target are left out, because they need a function
  with only Erlang or JavaScript externals. The type checker makes sure that nothing uses them.

### Callbacks

```gleam
@external(webassembly, "app", "on_click")
fn on_click(callback: fn(Int) -> Nil) -> Nil
```

```js
on_click(callback) {
  gleam.retain_function(callback);  // because it is called after on_click has returned
  button.onclick = () => gleam["fn(Int) -> Nil"](callback, 1n);
}
```

- **The host gets the address of the Function object.** An index in the functions table isn't enough,
  because the captures are in the object, and compiled functions take their arguments from the program
  stack.
- **Borrowed:** as with Strings, the address is only valid during the external call. To keep the function,
  the host calls the export `retain_function(address)`, and later `release_function(address)` once for each
  of these calls. Nothing checks this. A wrong use of an address can damage other values.
- **Calling:** there is one export for each type of callback, named after it. Its first parameter is the
  address. It pushes the function and the arguments, and runs `$rt.call_value`. The function can be called any
  number of times, also while the program waits for the host, and it can release itself while it runs.
- **Types:** Int, Float, Bool, Nil and String, for arguments and results. They work as in exported
  functions, so a String is the address of a whole object, and its reference moves. A Nil argument has no
  parameter.
- **Exports:** only for the types in externals that the program uses. They also add `retain_function` and
  `release_function`, and `create_string` and `release_string` if one of the types has a String.

### Exported functions

```gleam
pub fn add(a: Int, b: Int) -> Int { a + b }
```

The host can call the public functions of the main module by their names, such as
`exports.add(1n, 2n)` in JavaScript. For each one the linker writes a wrapper, `$export_<module>.<name>`,
which has wasm parameters, pushes them to the program stack, and pops the result.

- **Types:** Int, Float and Bool, which look the same to the host as in external functions, String, and
  Nil as a result. A function with any other type in its signature isn't exported, also not a generic one.
- **Strings** are the address of the whole object, `i32`: the length in bytes is at offset 4, and the
  UTF-8 bytes from offset 8 on. The address stands for one reference, which moves with it, so the
  wrapper doesn't change the count. This is unlike the arguments of external functions, which are the
  address of the bytes and the length, and only borrowed.
  - The host creates an argument with the export `create_string(length)`, which writes the count and the
    length, and then writes the bytes. The program takes it over and frees it.
  - The host reads a result, and then calls the export `release_string(address)`. It can't free the memory
    directly, because the program has its own reference to a literal or a constant. It can also pass the
    result on as an argument, and then doesn't release it.
  - Each address can only be used once, for one argument or for `release_string`. Nothing checks this, and
    a String that is released too often can damage other values.
  - Any call can make the memory grow. In JavaScript, the host then needs a new view of it.
- **Not exported** either are `@internal` functions, external functions, those that can't run on this
  target, and those named `memory`, `create_string`, `release_string`, `retain_function` or
  `release_function`.
- **No start needed:** every wrapper calls `$init` first, which does something only the first time. So a
  host can use a program without `_start`, or call that later, and more than once.
- **Nested calls:** a function of the host can call exported functions while the program waits for it.
- **After a panic** or another trap, the host should create a new instance. The old one still works, but
  the values of the functions that were running are never released.

## Files

In `compiler-core/src/webassembly/`:

- `wasm_op.rs`, `expr.rs`: the small change of stage 2
- `wasm_value.rs`: renumbered type ids
- `lower.rs`, `wat_op.rs`, `runtime.wat`: new
- `link.rs`: runtime, inits, start function
- `external.rs`: external functions, and the list of runtime functions
- `export.rs`: exported functions
- `wasm_lib.gleam`: the runtime functions for users, to copy into a project
- `tests/`: `assert_wasm!` keeps its `WasmOp` snapshots, through a new
  `module_to_op_string`. A new `assert_run!` runs a program and checks what it prints.

**Outside the directories Claude may edit.** Each needs approval before its stage starts:

- `compiler-core/Cargo.toml`: `wasmtime` dev-dependency (stage 1)
- `compiler-core/Cargo.toml`: `wat` dependency, for the `.wasm` file
- `compiler-core/src/codegen.rs`: writes the linked files
- `compiler-cli/Cargo.toml`: `wasmtime` dependency (stage 6)
- `compiler-cli/src/run.rs`: replace the panic for this target (stage 6)
- `Cargo.lock`, and `deny.toml` if wasmtime's license isn't on its allowed list

`module_to_string` keeps its signature, so `codegen.rs` needs no change for this.

## Stages

Each stage is a few small commits, and all tests pass after each commit.

1. **Test setup.** Add wasmtime and `assert_run!`, proven with a handwritten module that
   prints and makes a tail call. `assert_run!` takes WAT until stage 3, then Gleam source.
2. **Complete `WasmOp`.** No WAT yet, only snapshot changes.
   - `&&` and `||` become `AIf`
   - a `let` with a pattern puts its ops directly into the surrounding block, because its
     variables are used after it and a block releases its variables at its end
   - `Nop`, which leaves no value, is replaced by `ANil`
3. **First running programs.**
   - the runtime's allocator and stack, each with tests of its own
   - `WatOp`, its printer, retain and release
   - lowering of Int, Bool, Nil, variables, blocks, `AIf`, direct and tail calls, panics,
     and `echo` of those types
   - the operators on Int and Bool
   - a function in `link.rs` that joins the runtime and one compiled module into a program,
     which `assert_run!` uses. The real linked file still holds the pseudo code until
     stage 5.
   - panics only trap here. They print their message from stage 4 on, when there are
     strings.
4. **The rest of the values**, one commit group each:
   - strings and prefixes
   - lists, tuples and records, with structural equality
   - closures, function values and captures
   - constants
   - Float, first printed with a fixed number of digits
   - bit array expressions
   - messages of panics
5. **Whole programs.** Support imports in the lowering, update `link.rs`, and switch
   `module_to_string` to WAT.
6. **`gleam run --target wasm`** through wasmtime in `compiler-cli`. It has a wasm
   stack of 64 MiB, for deep recursion, which is enough for about a million levels of a simple
   function. The program runs on a thread of its own, because the main thread has less.

## Not included

`gleam_stdlib`, externals with other types than those above, `case` on bit arrays, UTF codepoints in
bit arrays, which no program can get without it, `echo ... as`, source locations
in messages, and Ints beyond 64 bits. Where the lowering meets something not implemented,
the compiler stops with a clear message instead of writing broken WAT.

## Verification

- `cargo test -p gleam-core webassembly` after each commit, `cargo check --workspace`
  before it, and `cargo test -p gleam-core` at the end of each stage.
- wasmtime validates every module that `assert_run!` compiles.
- **Leaks:** the allocator counts live blocks, and tests export the number. `assert_run!` checks
  that it is the same after `main` as after the inits, except for programs that panic. The
  blocks of the runtime's own stacks count too, so these are created before the inits end.
  The program stack must be empty after `main`.
- **Heap and space:** `assert_run!` also checks the whole heap after `main`. Before `main`
  it sets the capacity of the program stack to 0, so `main` gets exactly the space that it
  reserves, and one value too many overwrites the next block of the heap. Other functions
  can get more than they reserve, because the stack at least doubles when it grows. And if
  `main` reserves nothing at all, the stack keeps its first 16 slots.
- **Fixed objects**, including those that constants hold, are still there after `main`, with
  the same content as after the inits.
  This includes their counts, because a literal that is retained too often is no leaked
  block, so no other check finds it.
- **Endless loops:** the tests stop a module after 30 seconds, with the epoch interruption
  of wasmtime. Its fuel would make the tests much slower.
- **Double frees:** in tests, freed objects get a marker as their count and their memory
  isn't reused. Retaining or releasing one traps. They don't count as live blocks. Tests
  switch this on with the global `$rt.keep_freed`, which programs don't export. The marker
  is a count of -1.
- **Stack and memory:** a tail-recursive loop of a million steps that allocates, and
  freeing a list of a million elements. In compiled programs both need the values of
  stage 4. In stage 3 the loop only counts.
- Every tour sample already in `tests/` gets an `assert_run!`, as far as its features are
  included.
- After stage 6, `gleam run --target wasm` on a sample project with two modules.
- `PROGRESS.md` is updated with each stage. Its notes on what WAT generation has to do are
  replaced by how it is done.
