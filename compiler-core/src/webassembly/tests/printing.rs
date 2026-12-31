// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of printing to stdout and stderr with hosts that don't write everything at once.

use wasmtime::{Caller, Engine, Extern, Instance, Linker, Module, Store};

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
    let export = format!(
        "(func (export \"print\") (param i32 i32)
           (call {function} (local.get 0) (local.get 1))
           (call $rt.flush))"
    );
    let (mut store, instance) = start(&export, descriptor, write);
    instance
        .get_typed_func::<(u32, u32), ()>(&mut store, "print")
        .expect("it is exported")
        .call(&mut store, (1992, length))
        .expect("printing never traps");
    store.into_data()
}

/// Starts the runtime with these exports.
fn start(exports: &str, descriptor: i32, write: Write) -> (Store<Host>, Instance) {
    let engine = Engine::default();
    let module = Module::new(&engine, format!("{WASI_IMPORT}{RUNTIME}{exports}"))
        .expect("the runtime is valid");
    let mut linker = Linker::new(&engine);
    let _ = linker
        .func_wrap("wasi_snapshot_preview1", "fd_write", fd_write)
        .expect("the import is defined once");
    let mut store = Store::new(&engine, Host { write, descriptor, calls: vec![], output: vec![] });
    let instance = linker.instantiate(&mut store, &module).expect("it is the only import");
    (store, instance)
}

/// Prints texts of these lengths one after the other, and then writes what is left in the buffer.
/// Returns the lengths of the texts in each write.
fn writes(lengths: &[usize]) -> Vec<usize> {
    let exports = r#"(export "print" (func $rt.print)) (export "flush" (func $rt.flush))"#;
    let (mut store, instance) = start(exports, 2, Write::AtMost(1000));
    let print = instance.get_typed_func::<(u32, u32), ()>(&mut store, "print").expect("it exists");
    let flush = instance.get_typed_func::<(), ()>(&mut store, "flush").expect("it exists");
    let memory = instance.get_memory(&mut store, "memory").expect("it exists");

    let mut expected = String::new();
    for (index, length) in lengths.iter().enumerate() {
        // Each text has another first letter, and ends with a character of two bytes.
        let first = char::from(b'a' + index as u8);
        let text = format!("{first}{}é", "-".repeat(length - 3));
        memory.write(&mut store, 10_000, text.as_bytes()).expect("the address is in the memory");
        print.call(&mut store, (10_000, *length as u32)).expect("printing never traps");
        expected.push_str(&text);
    }
    flush.call(&mut store, ()).expect("printing never traps");
    // The buffer is empty now, so this does nothing.
    flush.call(&mut store, ()).expect("printing never traps");

    let host = store.into_data();
    assert!(host.output == expected.as_bytes(), "a part is missing or wrong: {lengths:?}");
    // The host writes 1,000 bytes at once, and is then called again with the rest.
    let mut rest = 0;
    host.calls
        .iter()
        .map(String::len)
        .filter(|length| {
            let is_new = rest == 0;
            rest = length.saturating_sub(1000);
            is_new
        })
        .collect()
}

#[test]
fn texts_are_collected() {
    assert_eq!(writes(&[3, 4, 5]), [12]);
    assert_eq!(writes(&[4095]), [4095]);
    assert_eq!(writes(&[4096]), [4096]);
    // Exactly full, and one byte too much.
    assert_eq!(writes(&[4000, 96, 3]), [4096, 3]);
    assert_eq!(writes(&[4000, 97, 3]), [4000, 100]);
}

/// The text before it is written first, and nothing of a large text stays in the buffer.
#[test]
fn texts_larger_than_the_buffer() {
    assert_eq!(writes(&[4097]), [4097]);
    assert_eq!(writes(&[5, 20_000, 6, 7]), [5, 20_000, 13]);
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
