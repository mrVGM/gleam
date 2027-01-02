// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Runs WAT modules in wasmtime, with everything they can import, and with limits for
//! the memory and the time.

use std::{sync::LazyLock, thread, time::Duration};

use wasmtime::{
    AsContextMut, Caller, Config, Engine, Extern, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, WasmParams, WasmResults,
};
use wasmtime_wasi::{
    WasiCtxBuilder,
    p1::{WasiP1Ctx, add_to_linker_sync},
    p2::pipe::MemoryOutputPipe,
};

/// In bytes. A module that needs more can't grow its memory.
const MEMORY_LIMIT: usize = 256 * 1024 * 1024;

/// In bytes. A module that prints more traps.
const OUTPUT_LIMIT: usize = 64 * 1024 * 1024;

/// In seconds, from the start of an instance. The slowest tests need a few seconds,
/// and the rest is for slow machines.
const TIME_LIMIT: u64 = 30;

/// The engine of all tests, which stops modules that run for too long, such as endless
/// loops. It counts epochs, and a thread that never ends starts a new one every second.
/// Limiting the instructions with the fuel of wasmtime would make the tests much slower.
static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
    let mut config = Config::new();
    let _ = config.epoch_interruption(true);
    let engine = Engine::new(&config).expect("the configuration is valid");

    let clock = engine.clone();
    let _ = thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(1));
            clock.increment_epoch();
        }
    });
    engine
});

/// What the host keeps for each running module.
pub struct Host {
    wasi: WasiP1Ctx,
    /// What the module writes to stdout and stderr. The context has clones, which share their
    /// content.
    stdout: MemoryOutputPipe,
    stderr: MemoryOutputPipe,
    limits: StoreLimits,
    /// The callbacks that the import `keep` has retained, the newest one last.
    pub kept: Vec<u32>,
}

impl Host {
    /// Everything the module printed to stderr so far, which is where `echo` and panics print.
    pub fn output(&self) -> String {
        text(&self.stderr)
    }

    /// Everything the module printed to stdout so far.
    pub fn stdout(&self) -> String {
        text(&self.stdout)
    }
}

fn text(pipe: &MemoryOutputPipe) -> String {
    String::from_utf8(pipe.contents().into()).expect("only UTF-8 is printed")
}

/// A compiled module. Compiling takes much longer than starting it, so a test that needs
/// several instances should share it.
pub struct Program {
    module: Module,
    linker: Linker<Host>,
}

impl Program {
    /// Takes WAT or the binary format, and panics if it is invalid.
    pub fn new(code: impl AsRef<[u8]>) -> Self {
        let module =
            Module::new(&ENGINE, code).unwrap_or_else(|error| panic!("invalid code: {error:?}"));
        let mut linker = Linker::new(&ENGINE);
        add_to_linker_sync(&mut linker, |host: &mut Host| &mut host.wasi)
            .expect("the imports are defined once");
        define_test_imports(&mut linker).expect("the imports are defined once");
        Self { module, linker }
    }

    /// A new instance, which has its own memory and globals.
    pub fn start(&self) -> (Store<Host>, Instance) {
        self.start_with_time_limit(TIME_LIMIT)
    }

    /// When the time is over, the running function traps with `Trap::Interrupt`. The first
    /// second can be shorter, because it ends with the current epoch.
    pub fn start_with_time_limit(&self, seconds: u64) -> (Store<Host>, Instance) {
        let limits = StoreLimitsBuilder::new().memory_size(MEMORY_LIMIT).build();
        let stdout = MemoryOutputPipe::new(OUTPUT_LIMIT);
        let stderr = MemoryOutputPipe::new(OUTPUT_LIMIT);
        let wasi =
            WasiCtxBuilder::new().stdout(stdout.clone()).stderr(stderr.clone()).build_p1();
        let host = Host { wasi, stdout, stderr, limits, kept: vec![] };
        let mut store = Store::new(&ENGINE, host);
        store.limiter(|host| &mut host.limits);
        store.set_epoch_deadline(seconds);
        let instance = self
            .linker
            .instantiate(&mut store, &self.module)
            .unwrap_or_else(|error| panic!("the module can't be started: {error:?}"));
        (store, instance)
    }
}

fn memory(caller: &mut Caller<'_, Host>) -> wasmtime::Result<Memory> {
    match caller.get_export("memory") {
        Some(Extern::Memory(memory)) => Ok(memory),
        _ => Err(wasmtime::Error::msg("the module doesn't export its memory")),
    }
}

/// The imports of the module `test`, for the tests of external functions.
fn define_test_imports(linker: &mut Linker<Host>) -> wasmtime::Result<()> {
    let _ = linker
        .func_wrap("test", "add", |a: i64, b: i64| a.wrapping_add(b))?
        .func_wrap("test", "half", |number: f64| number / 2.0)?
        .func_wrap("test", "not", |value: i32| i32::from(value == 0))?
        // Not 1, but it is True all the same.
        .func_wrap("test", "two", || 2)?
        .func_wrap("test", "nothing", || {})?
        .func_wrap("test", "length", |_pointer: u32, length: u32| i64::from(length))?
        .func_wrap("test", "check", check)?
        .func_wrap("test", "repeat", repeat)?
        .func_wrap("test", "call_back", call_back)?
        .func_wrap("test", "call_back_text", call_back_text)?
        .func_wrap("test", "describe", describe)?
        .func_wrap("test", "call", |mut caller: Caller<'_, Host>, function: u32, number: i64| {
            call_export::<_, i64>(&mut caller, "fn(Int) -> Int", (function, number))
        })?
        .func_wrap("test", "call_both", call_both)?
        .func_wrap("test", "call_times", call_times)?
        .func_wrap("test", "call_with_all", call_with_all)?
        .func_wrap("test", "is_sorted", is_sorted)?
        .func_wrap("test", "keep", keep)?
        .func_wrap("test", "forget", forget)?;
    Ok(())
}

/// Traps if the text isn't `aééé`. It has a String as an argument, but no result.
fn check(mut caller: Caller<'_, Host>, pointer: u32, length: u32) -> wasmtime::Result<()> {
    match read_text(&mut caller, pointer, length)?.as_str() {
        "aééé" => Ok(()),
        text => Err(wasmtime::Error::msg(format!("the wrong text: {text}"))),
    }
}

/// Calls the function `callback` of the program that is calling this.
fn call_back(mut caller: Caller<'_, Host>, number: i64) -> wasmtime::Result<i64> {
    let Some(Extern::Func(callback)) = caller.get_export("callback") else {
        return Err(wasmtime::Error::msg("the module doesn't export callback"));
    };
    callback.typed::<i64, i64>(&caller)?.call(caller.as_context_mut(), number)
}

/// Calls `callback_text`, with a copy of the text. Its result is a new reference, and becomes that of
/// the caller.
fn call_back_text(mut caller: Caller<'_, Host>, pointer: u32, length: u32) -> wasmtime::Result<u32> {
    let text = read_text(&mut caller, pointer, length)?;
    let string = create_string(&mut caller, &text)?;
    let Some(Extern::Func(callback)) = caller.get_export("callback_text") else {
        return Err(wasmtime::Error::msg("the module doesn't export callback_text"));
    };
    callback.typed::<u32, u32>(&caller)?.call(caller.as_context_mut(), string)
}

fn repeat(mut caller: Caller<'_, Host>, pointer: u32, length: u32, times: i64) -> wasmtime::Result<u32> {
    let text = read_text(&mut caller, pointer, length)?;
    create_string(&mut caller, &text.repeat(times as usize))
}

/// Its Gleam function has a Nil between the Bool and the String.
fn describe(
    mut caller: Caller<'_, Host>,
    int: i64,
    float: f64,
    bool: i32,
    pointer: u32,
    length: u32,
) -> wasmtime::Result<u32> {
    let text = read_text(&mut caller, pointer, length)?;
    create_string(&mut caller, &format!("{int} {float:?} {bool} {text}"))
}

/// Calls an export of the program that is calling this.
fn call_export<P: WasmParams, R: WasmResults>(
    caller: &mut Caller<'_, Host>,
    name: &str,
    arguments: P,
) -> wasmtime::Result<R> {
    let Some(Extern::Func(function)) = caller.get_export(name) else {
        return Err(wasmtime::Error::msg(format!("the module doesn't export {name}")));
    };
    function.typed::<P, R>(&*caller)?.call(caller.as_context_mut(), arguments)
}

/// `second(first(number))`
fn call_both(
    mut caller: Caller<'_, Host>,
    first: u32,
    number: i64,
    second: u32,
) -> wasmtime::Result<i64> {
    let number: i64 = call_export(&mut caller, "fn(Int) -> Int", (first, number))?;
    call_export(&mut caller, "fn(Int) -> Int", (second, number))
}

fn call_times(mut caller: Caller<'_, Host>, function: u32, times: i64) -> wasmtime::Result<()> {
    for _ in 0..times {
        call_export::<_, ()>(&mut caller, "fn() -> Nil", function)?;
    }
    Ok(())
}

/// Passes one value of each type. The String is a new one, and the result belongs to the caller.
fn call_with_all(mut caller: Caller<'_, Host>, function: u32) -> wasmtime::Result<u32> {
    let text = create_string(&mut caller, "é")?;
    call_export(
        &mut caller,
        "fn(Int, Float, Nil, Bool, String) -> String",
        // Anything but 0 is True.
        (function, -7_i64, 2.5_f64, 2_i32, text),
    )
}

/// Whether the function returns True for 1.5 and 2.5, and False for the other way around.
fn is_sorted(mut caller: Caller<'_, Host>, is_less: u32) -> wasmtime::Result<i32> {
    let name = "fn(Float, Float) -> Bool";
    let first: i32 = call_export(&mut caller, name, (is_less, 1.5_f64, 2.5_f64))?;
    let second: i32 = call_export(&mut caller, name, (is_less, 2.5_f64, 1.5_f64))?;
    Ok(i32::from((first, second) == (1, 0)))
}

fn keep(mut caller: Caller<'_, Host>, function: u32) -> wasmtime::Result<()> {
    call_export::<_, ()>(&mut caller, "retain_function", function)?;
    caller.data_mut().kept.push(function);
    Ok(())
}

/// Releases the newest callback that was kept.
fn forget(mut caller: Caller<'_, Host>) -> wasmtime::Result<()> {
    let function = caller.data_mut().kept.pop().expect("there is a callback");
    call_export(&mut caller, "release_function", function)
}

fn read_text(caller: &mut Caller<'_, Host>, pointer: u32, length: u32) -> wasmtime::Result<String> {
    let memory = memory(caller)?;
    let mut bytes = vec![0; length as usize];
    memory.read(&*caller, pointer as usize, &mut bytes)?;
    Ok(String::from_utf8(bytes)?)
}

/// A new String object, as a host has to create it.
fn create_string(caller: &mut Caller<'_, Host>, text: &str) -> wasmtime::Result<u32> {
    let Some(Extern::Func(create)) = caller.get_export("create_string") else {
        return Err(wasmtime::Error::msg("the module doesn't export create_string"));
    };
    let string = create
        .typed::<u32, u32>(&*caller)?
        .call(caller.as_context_mut(), text.len() as u32)?;
    // Only now, because creating it can make the memory grow.
    memory(caller)?.write(caller.as_context_mut(), string as usize + 8, text.as_bytes())?;
    Ok(string)
}
