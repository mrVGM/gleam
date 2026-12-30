// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of printing to stdout and stderr with hosts that don't write everything at once.

use wasmtime::{Caller, Engine, Extern, Linker, Module, Store};

use crate::webassembly::link::{RUNTIME, WASI_IMPORT};

/// What one call of `fd_write` does.
#[derive(Clone, Copy)]
enum Write {
    /// Writes at most this many bytes.
    AtMost(usize),
    /// Returns this error code.
    Error(i32),
}

struct Host {
    write: Write,
    /// The file descriptor that every call has to use.
    descriptor: i32,
    /// The text of each call, before it is cut.
    calls: Vec<String>,
    output: Vec<u8>,
}

fn fd_write(
    mut caller: Caller<'_, Host>,
    descriptor: i32,
    list: u32,
    count: u32,
    written: u32,
) -> i32 {
    assert_eq!((descriptor, count), (caller.data().descriptor, 1));
    let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
        panic!("the runtime exports its memory");
    };
    let word = |address: u32| {
        let bytes = memory.data(&caller).get(address as usize..).and_then(|rest| rest.first_chunk());
        u32::from_le_bytes(*bytes.expect("the address is in the memory")) as usize
    };
    let (address, length) = (word(list), word(list + 4));
    let text = memory.data(&caller).get(address..address + length).expect("the text is in the memory").to_vec();

    let host = caller.data_mut();
    host.calls.push(String::from_utf8(text.clone()).expect("the text is UTF-8"));
    match host.write {
        Write::Error(code) => code,
        Write::AtMost(limit) => {
            let part = text.get(..limit).unwrap_or(&text);
            host.output.extend(part);
            let length = part.len() as u32;
            memory
                .write(&mut caller, written as usize, &length.to_le_bytes())
                .expect("the address is in the memory");
            0
        }
    }
}

/// Prints "panic: " from the fixed texts of the runtime with each of the functions, which must do
/// the same and return without a trap.
fn print(write: Write, length: u32) -> Host {
    let host = print_with("$rt.print", 2, write, length);
    for (function, descriptor) in [("$rt.lib_print", 1), ("$rt.lib_print_error", 2)] {
        let other = print_with(function, descriptor, write, length);
        assert_eq!((&other.calls, &other.output), (&host.calls, &host.output), "{function}");
    }
    host
}

fn print_with(function: &str, descriptor: i32, write: Write, length: u32) -> Host {
    let engine = Engine::default();
    let module = Module::new(&engine, format!("{WASI_IMPORT}{RUNTIME}(export \"print\" (func {function}))"))
        .expect("the runtime is valid");
    let mut linker = Linker::new(&engine);
    let _ = linker
        .func_wrap("wasi_snapshot_preview1", "fd_write", fd_write)
        .expect("the import is defined once");
    let mut store = Store::new(&engine, Host { write, descriptor, calls: vec![], output: vec![] });
    let instance = linker.instantiate(&mut store, &module).expect("it is the only import");
    instance
        .get_typed_func::<(u32, u32), ()>(&mut store, "print")
        .expect("it is exported")
        .call(&mut store, (1992, length))
        .expect("printing never traps");
    store.into_data()
}

#[test]
fn everything_at_once() {
    let host = print(Write::AtMost(100), 7);
    assert_eq!(host.calls, ["panic: "]);
    assert_eq!(host.output, b"panic: ");
}

#[test]
fn partial_writes() {
    let host = print(Write::AtMost(3), 7);
    assert_eq!(host.calls, ["panic: ", "ic: ", " "]);
    assert_eq!(host.output, b"panic: ");
}

/// Trying again could go on forever.
#[test]
fn nothing_is_written() {
    assert_eq!(print(Write::AtMost(0), 7).calls, ["panic: "]);
}

#[test]
fn errors_are_ignored() {
    // The code of `badf`, which means that the stream is closed.
    assert_eq!(print(Write::Error(8), 7).calls, ["panic: "]);
}

#[test]
fn empty_text() {
    assert!(print(Write::AtMost(100), 0).calls.is_empty());
}
