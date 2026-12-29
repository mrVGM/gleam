// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Runs WAT modules in wasmtime, with everything they can import, and with limits for
//! the memory and the time.

use std::{sync::LazyLock, thread, time::Duration};

use wasmtime::{
    Caller, Config, Engine, Extern, Instance, Linker, Module, Store, StoreLimits,
    StoreLimitsBuilder,
};

/// In bytes. A module that needs more can't grow its memory.
const MEMORY_LIMIT: usize = 256 * 1024 * 1024;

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
    /// Everything the module printed.
    pub output: String,
    limits: StoreLimits,
}

/// A compiled module. Compiling takes much longer than starting it, so a test that needs
/// several instances should share it.
pub struct Program {
    module: Module,
    linker: Linker<Host>,
}

impl Program {
    /// Panics if the WAT is invalid.
    pub fn new(wat: &str) -> Self {
        let module =
            Module::new(&ENGINE, wat).unwrap_or_else(|error| panic!("invalid WAT: {error:?}"));
        let mut linker = Linker::new(&ENGINE);
        let _ = linker
            .func_wrap("gleam", "print", print)
            .expect("the import is defined once");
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
        let host = Host { output: String::new(), limits };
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

/// The import `gleam.print(pointer, length)`, which here collects the text.
fn print(mut caller: Caller<'_, Host>, pointer: u32, length: u32) -> wasmtime::Result<()> {
    let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
        return Err(wasmtime::Error::msg("the module doesn't export its memory"));
    };
    let mut bytes = vec![0; length as usize];
    memory.read(&caller, pointer as usize, &mut bytes)?;
    caller.data_mut().output.push_str(&String::from_utf8(bytes)?);
    Ok(())
}
