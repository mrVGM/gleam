// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Runs a program of the WebAssembly target in wasmtime, inside this process.

use std::{
    io::{LineWriter, Stderr, Write},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

use camino::Utf8Path;
use gleam_core::error::Error;
use wasmtime::{Caller, Config, Engine, Extern, Linker, Module, Store, Trap};

/// In bytes. A simple recursive function needs about 48 of them for each level, so this is enough
/// for a million levels.
const WASM_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The stack of the thread also has to hold what wasmtime and `print` need.
const THREAD_STACK_SIZE: usize = WASM_STACK_SIZE + 8 * 1024 * 1024;

/// Whether a program runs in this process, so that Ctrl+C has to end the process.
pub static IS_RUNNING: AtomicBool = AtomicBool::new(false);

/// Runs `main` of a linked WAT file. Returns the exit code, which is 1 if the program panicked.
pub fn run(path: &Utf8Path) -> Result<i32, Error> {
    let wat = crate::fs::read(path)?;
    IS_RUNNING.store(true, Ordering::SeqCst);
    let result = thread::Builder::new()
        .stack_size(THREAD_STACK_SIZE)
        .spawn(move || run_main(&wat))
        .expect("Starting the thread of the program")
        .join()
        .expect("Running the program");

    match result {
        Ok(()) => Ok(0),
        Err(error) => {
            // A panic of the program has already printed its message.
            if error.downcast_ref() != Some(&Trap::UnreachableCodeReached) {
                eprintln!("error: {error:#}");
            }
            Ok(1)
        }
    }
}

fn run_main(wat: &str) -> wasmtime::Result<()> {
    let mut config = Config::new();
    let _ = config.max_wasm_stack(WASM_STACK_SIZE);
    // No async code runs, but wasmtime requires this to be at least as large.
    let _ = config.async_stack_size(THREAD_STACK_SIZE);
    // With a full stack, it would have a million lines.
    let _ = config.wasm_backtrace_max_frames(None);
    let engine = Engine::new(&config)?;
    let module = Module::new(&engine, wat)?;
    let mut linker = Linker::new(&engine);
    let _ = linker.func_wrap("gleam", "print", print)?;

    // One line is several calls of `print`, so it is only written when it is complete.
    let mut store = Store::new(&engine, LineWriter::new(std::io::stderr()));
    let instance = linker.instantiate(&mut store, &module)?;
    let main = instance.get_typed_func::<(), ()>(&mut store, "main")?;
    let result = main.call(&mut store, ());
    store.data_mut().flush()?;
    result
}

/// The import `gleam.print(pointer, length)`, which writes text to stderr.
fn print(
    mut caller: Caller<'_, LineWriter<Stderr>>,
    pointer: u32,
    length: u32,
) -> wasmtime::Result<()> {
    let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
        return Err(wasmtime::Error::msg(
            "the program doesn't export its memory",
        ));
    };
    let mut text = vec![0; length as usize];
    memory.read(&caller, pointer as usize, &mut text)?;
    caller.data_mut().write_all(&text)?;
    Ok(())
}

#[cfg(test)]
fn run_with_body(body: &str) -> i32 {
    let directory = tempfile::tempdir().expect("creating a directory");
    let path = Utf8Path::from_path(directory.path())
        .expect("a path in UTF-8")
        .join("program.wat");
    let wat = format!(
        r#"(module
  (import "gleam" "print" (func $print (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "hello\n")
  (func $count (param $n i32) (result i32)
    (if (result i32) (i32.eqz (local.get $n))
      (then (i32.const 0))
      (else (i32.add (i32.const 1) (call $count (i32.sub (local.get $n) (i32.const 1)))))))
  (func (export "main") {body}))"#
    );
    crate::fs::write(&path, &wat).expect("writing the program");
    run(&path).expect("reading the program")
}

#[test]
fn exit_code_of_a_program() {
    assert_eq!(
        run_with_body("(call $print (i32.const 0) (i32.const 6))"),
        0
    );
}

#[test]
fn exit_code_of_a_panic() {
    assert_eq!(run_with_body("(unreachable)"), 1);
}

#[test]
fn deep_recursion() {
    assert_eq!(run_with_body("(drop (call $count (i32.const 1000000)))"), 0);
}
