<!--
  SPDX-License-Identifier: Apache-2.0
  SPDX-FileCopyrightText: 2026 The Gleam contributors
-->

# Gleam on WebAssembly

This target compiles a Gleam project to one WebAssembly file. This page explains how such a program
works, and how it exchanges functions, Strings and callbacks with its **host**, which is whatever runs
it: bun, a browser, wasmtime, or your own application.

- [Quick start](#quick-start)
- [How a program computes](#how-a-program-computes)
- [Calling the host from Gleam](#calling-the-host-from-gleam)
- [Calling Gleam from the host](#calling-gleam-from-the-host)
- [Strings](#strings)
- [Callbacks](#callbacks)
- [WASI, echo and panics](#wasi-echo-and-panics)
- [WASI functions](#wasi-functions)
- [Limits](#limits)

The examples for the host are in JavaScript. The design behind all of this is in
[wat_implementations.md](wat_implementations.md).

## Quick start

`src/app.gleam`, in a project with the name `app`:

```gleam
pub fn main() {
  echo add(1, 2)
}

pub fn add(a: Int, b: Int) -> Int {
  a + b
}
```

`gleam run --target wasm` runs `main` and prints `3`. `gleam build --target wasm` writes the program to
`build/dev/webassembly/`, as `app.wasm` and as readable text in `app.wat`. Any host can load it:

```js
const file = Bun.file("build/dev/webassembly/app.wasm");
const module = new WebAssembly.Module(await file.arrayBuffer());
const gleam = new WebAssembly.Instance(module, {}).exports;

console.log(gleam.add(1n, 2n)); // 3n
```

## How a program computes

### From Gleam to WebAssembly

```
Gleam -> WasmOp -> WatOp -> WebAssembly text
                                 |
          runtime.wat + all modules -> app.wat -> app.wasm
```

Each module is first translated to `WasmOp`, a tree that is still close to Gleam, and then to `WatOp`,
which has the real steps. The linker joins all modules with [runtime.wat](runtime.wat). That is the
handwritten part of every program, with the memory allocator, the operators, comparing and printing.

### Values

Every value is a tag, which says its type, and 8 bytes of data.

| Types | Data |
|---|---|
| Int, Float, Bool, Nil | the value itself |
| String, List, Tuple, custom types, BitArray, function | the address of an object in memory |

An Int has 64 bits and wraps around when a result is too large. Generic code works with any value,
because they all have the same size.

### The program stack

WebAssembly has a stack of its own, but it can only hold numbers, and the program couldn't look for
objects there. So Gleam values are on a separate **program stack** in memory. It holds the arguments,
variables and intermediate results of all running functions, and grows when needed.

Each step takes its operands from the top and puts its result there. This is the call `add(1, 2)`:

```
the caller pushes the arguments     | 1 | 2 |
add pushes copies of a and b        | 1 | 2 | 1 | 2 |
+ replaces them with the sum        | 1 | 2 | 3 |
add releases its arguments          | 3 |
```

For the caller, a call replaces the arguments with the result. Compiled functions therefore have no
WebAssembly parameters, and the host can't call them directly. It uses small wrappers, which move
values between WebAssembly parameters and the program stack.

### Memory

There is no garbage collector. Each object counts how many references to it exist, and is freed
together with the last one. Freed memory is used again. The memory of the program grows when
it is full, but WebAssembly has no way to make it smaller.

Gleam code never has to think about this. The host does, when it works with [Strings](#strings) and
[callbacks](#callbacks).

### Recursion

A tail call replaces the running function, so a loop written as a tail call can run forever. Any other
recursion uses the stack of WebAssembly, and traps when that is full. How deep it can go depends on the host.

## Calling the host from Gleam

An external function is implemented by the host. The attribute has the module and the name of the import:

```gleam
@external(webassembly, "app", "next_number")
fn next_number(after: Int) -> Int

pub fn run() -> Int {
  next_number(41)
}
```

```js
const imports = {
  app: {
    next_number: (after) => after + 1n,
  },
};
```

The host passes `imports` as the second argument of `new WebAssembly.Instance`. These types are possible:

| Gleam | Argument | Result | In JavaScript |
|---|---|---|---|
| Int | `i64` | `i64` | BigInt |
| Float | `f64` | `f64` | number |
| Bool | `i32`, 1 or 0 | `i32`, anything but 0 is True | number |
| Nil | nothing | nothing | nothing |
| String | two `i32`, see [Strings](#strings) | `i32`, see [Strings](#strings) | address |
| function | `i32`, see [Callbacks](#callbacks) | not possible | address |

- Anything else, such as a List, is a compile error.
- The host only has to provide the functions that some code in the program uses. It doesn't matter
  whether that code ever runs.
- Nothing checks that the host's function has the right types. Some hosts, such as wasmtime, refuse to start the
  program if they are different. JavaScript converts values, or throws an error when the function is called.
- The module name `gleam_runtime` is reserved for functions that [runtime.wat](runtime.wat) has, such as
  [print](#printing-from-gleam).

## Calling Gleam from the host

The host can call the public functions of the **main module**, the one with the name of the project:

```gleam
pub fn circle_area(radius: Float) -> Float {
  radius *. radius *. 3.14
}

pub fn is_even(number: Int) -> Bool {
  number % 2 == 0
}
```

```js
console.log(gleam.circle_area(2)); // 12.56
console.log(gleam.is_even(3n)); // 0
```

- **Types:** arguments can be Int, Float, Bool and String. Results can also be Nil. Int, Float and
  Bool look as in the table above. A function with any other type isn't exported, and the build doesn't
  report that. This includes functions whose result type isn't known, such as `pub fn fail() { panic }`. With
  `-> Nil` it is exported.
- **Start:** the first call prepares the program, so the host can call any function first. If the
  main module has a function `main` without arguments, `_start()` runs it.
- **Nested calls:** a function of the host can call Gleam again while Gleam waits for it.
- **After a panic**, or any other trap, create a new instance. The old one still answers, but the values
  of the functions that were running are never freed.

A program can also export the following names. They are reserved, so a public function with such a
name isn't exported:

| Export | Purpose |
|---|---|
| `memory` | the memory of the program, always there |
| `create_string`, `release_string` | [Strings](#strings) |
| `retain_function`, `release_function` | [Callbacks](#callbacks) |

Each pair is only there if the program needs it. A program where only the result of an external function is a
String has just `create_string`.

## Strings

A String is an object in the memory of the program, and the host works with its address:

| Offset | Size | Content |
|---|---|---|
| 0 | 4 bytes | reference count, only for the program |
| 4 | 4 bytes | length of the text in bytes |
| 8 | the length | the text in UTF-8 |

What the host gets or passes depends on the direction:

| | Argument | Result |
|---|---|---|
| **External function** (Gleam calls the host) | The host gets **two numbers**: the address of the *text* and its length. They are only valid during the call. | The host creates a String and returns its address. Gleam frees it. |
| **Exported function** (the host calls Gleam) | The host creates a String and passes its address. Gleam frees it. | The host gets the address of a String, and **must release it** with `release_string`. |

`create_string(length)` reserves the memory and writes the count and the length. The host then only
writes the text. These helpers do everything in JavaScript:

```js
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { ignoreBOM: true });

// The text at an address, such as an argument of an external function.
function readText(address, length) {
  return decoder.decode(new Uint8Array(gleam.memory.buffer, address >>> 0, length >>> 0));
}

// Creates a String, as an argument for Gleam or the result of an external function.
function toGleam(text) {
  const bytes = encoder.encode(text);
  const address = gleam.create_string(bytes.length) >>> 0;
  new Uint8Array(gleam.memory.buffer, address + 8, bytes.length).set(bytes);
  return address;
}

// Reads a String that Gleam returned, and releases it.
function fromGleam(address) {
  const length = new DataView(gleam.memory.buffer).getUint32((address >>> 0) + 4, true);
  const text = readText((address >>> 0) + 8, length);
  gleam.release_string(address);
  return text;
}
```

Addresses are unsigned, but JavaScript reads an `i32` as a signed number. `>>> 0` corrects that.

With them, Strings work in both directions:

```gleam
@external(webassembly, "app", "translate")
fn translate(text: String) -> String

pub fn greet(name: String) -> String {
  translate("Hello") <> ", " <> name <> "!"
}
```

```js
const imports = {
  app: {
    translate: (address, length) =>
      toGleam(readText(address, length) === "Hello" ? "Hallo" : "?"),
  },
};
```

```js
console.log(fromGleam(gleam.greet(toGleam("Zoë")))); // Hallo, Zoë!
```

Nothing checks these rules, and breaking them can damage other values:

- **Use each address once:** either pass it to Gleam or release it. A String that Gleam returned can
  also be the next argument, and then it isn't released. A String that is never passed on or released stays in memory.
- **Don't change a String** that Gleam returned. It can be a constant of the program.
- **Write valid UTF-8**, exactly as many bytes as were passed to `create_string`.
- **Make a new view** of `gleam.memory.buffer` after every call. When the memory grows, older views
  are empty.

## Callbacks

Gleam can pass a function to an external function. In Gleam, it is a normal parameter:

```gleam
@external(webassembly, "app", "log")
fn log(text: String) -> Nil

@external(webassembly, "app", "set_timeout")
fn set_timeout(callback: fn() -> Nil, milliseconds: Int) -> Nil

@external(webassembly, "app", "sum")
fn sum(count: Int, callback: fn(Int) -> Int) -> Int

pub fn main() {
  let name = "Lucy"
  set_timeout(fn() { log("Hello later, " <> name) }, 100)
  sum(4, fn(number) { number * number })
}
```

The host gets the address of the function, and calls it with an export that is **named after the type**
of the function. The address is its first argument:

```js
const imports = {
  app: {
    log: (address, length) => console.log(readText(address, length)),

    // Calls the function later.
    set_timeout(callback, milliseconds) {
      gleam.retain_function(callback);
      setTimeout(() => {
        gleam["fn() -> Nil"](callback);
        gleam.release_function(callback);
      }, Number(milliseconds));
    },

    // Calls the function only during the call of sum.
    sum(count, callback) {
      let total = 0n;
      for (let number = 1n; number <= count; number++) {
        total += gleam["fn(Int) -> Int"](callback, number);
      }
      return total;
    },
  },
};
```

- **Keeping a function:** the address is only valid until the external function returns. To use it
  later, call `retain_function` before that, and `release_function` when you don't need it anymore, once for each
  `retain_function`. In between, the function can be called any number of times.
- **Captured values**, such as `name` above, stay with the function. That is why the host gets an address,
  and not an index in the function table of the program.
- **Types:** arguments and results can be Int, Float, Bool, Nil and String. A Nil argument is left out.
- **Strings** work as in exported functions: create an argument with `create_string`, and release a
  result with `release_string`.
- Use the exact name of the type, with a space after each comma: `fn(Int, String) -> Bool`.

## WASI, echo and panics

WASI is a standard set of functions for WebAssembly programs, such as for files and printing. Hosts like
wasmtime provide them, others like bun only if you add them. This target uses **WASI preview 1**, which
is the import module `wasi_snapshot_preview1`.

### When a program uses WASI

A program only imports WASI if one of these is true:

- Its code uses a function that prints, such as `print`. See [Printing from Gleam](#printing-from-gleam).
- Its code uses an external function of the module `wasi_snapshot_preview1`.
- The `gleam.toml` of the project asks for it:

  ```toml
  [webassembly]
  wasi = true
  ```

`echo` and panics alone **don't** add the import, so that a simple program runs in every host.
`gleam run` always uses WASI, whatever the setting is. So `echo` can print there, and print nothing in
the built file.

### What changes without WASI

| | With WASI | Without WASI |
|---|---|---|
| `echo` | prints the value to stderr | prints nothing. It still returns the value. |
| `panic`, `todo`, `assert`, `let assert` | prints a line such as `panic: oh no` to stderr, and then stops the program with a trap | only the trap, without the message |

A trap ends the call of the host with an error. In JavaScript that is a `WebAssembly.RuntimeError`, with
a text such as `Unreachable code should not be executed`. It doesn't say why the program stopped, so use
`wasi = true` while you look for a problem. In JavaScript, one function is enough to see the output:

```js
const imports = {
  wasi_snapshot_preview1: {
    // The list has the address and the length of one text.
    fd_write(descriptor, list, count, written) {
      const view = new DataView(gleam.memory.buffer);
      const address = view.getUint32(list, true);
      const length = view.getUint32(list + 4, true);
      process.stderr.write(new Uint8Array(gleam.memory.buffer, address, length));
      view.setUint32(written, length, true);
      return 0;
    },
  },
};
```

This is enough for programs of this target, which always write one text at a time. `fd_write` must not call Gleam again.

### Printing from Gleam

Copy [wasm_lib.gleam](wasm_lib.gleam) into the `src` directory of your project. It has these functions:

| Function | Purpose |
|---|---|
| `print`, `println` | print to stdout, `println` with a newline |
| `print_error`, `println_error` | print to stderr |
| `float_to_string` | the text of a Float, such as `0.1` |

A program that imports this module needs WASI, also if it only uses `float_to_string`. To print without
WASI, declare an external function of your host, such as `log` in the example for [callbacks](#callbacks).

## WASI functions

These are all 46 functions of WASI preview 1, and how far Gleam code can use them.

**Integrated**

| Function | Used for |
|---|---|
| `fd_write` | `echo`, panics, and `print`, `println`, `print_error` and `println_error` |

**Possible with your own `@external`**

| Function | Purpose |
|---|---|
| `sched_yield` | lets other threads run. Declare it as `fn() -> Bool`. True means that it failed. |

**Not integrated yet**

| Topic | Functions |
|---|---|
| Arguments | `args_get`, `args_sizes_get` |
| Environment variables | `environ_get`, `environ_sizes_get` |
| Clocks | `clock_res_get`, `clock_time_get` |
| Random numbers | `random_get` |
| Ending the program | `proc_exit`, `proc_raise` |
| Waiting | `poll_oneoff` |
| Reading and writing files | `fd_read`, `fd_pread`, `fd_pwrite`, `fd_seek`, `fd_tell`, `fd_sync`, `fd_datasync`, `fd_close`, `fd_renumber`, `fd_advise`, `fd_allocate` |
| Information about open files | `fd_fdstat_get`, `fd_fdstat_set_flags`, `fd_fdstat_set_rights`, `fd_filestat_get`, `fd_filestat_set_size`, `fd_filestat_set_times` |
| Directories that the host opened | `fd_prestat_get`, `fd_prestat_dir_name`, `fd_readdir` |
| Files and directories by path | `path_open`, `path_create_directory`, `path_remove_directory`, `path_unlink_file`, `path_rename`, `path_link`, `path_symlink`, `path_readlink`, `path_filestat_get`, `path_filestat_set_times` |
| Network | `sock_accept`, `sock_recv`, `sock_send`, `sock_shutdown` |

An `@external` isn't enough for these. They take `i32` numbers, while an Int is an `i64`, and most of them
write their results to an address, which Gleam code doesn't have. Each one needs a function in
[runtime.wat](runtime.wat) that does this work, as `print` has one. Until then, a host can offer
the same things with functions of its own.

## Limits

These don't work yet:

- Projects that depend on `gleam_stdlib`.
- `echo` with a message, `echo x as "..."`, and the line with the file name that `echo` prints on other targets.
- UTF codepoints in bit arrays, and bit arrays in patterns.
- `gleam test`, `gleam dev` and `gleam run -m`.
- Lists, tuples, custom types and bit arrays as arguments or results between Gleam and the host.
- External types.

The complete list is in [PROGRESS.md](PROGRESS.md).
