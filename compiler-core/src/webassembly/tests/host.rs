//! Runs WAT modules in wasmtime, with everything they can import and with a memory limit.

use wasmtime::{
    Caller, Engine, Extern, Instance, Linker, Module, Store, StoreLimits, StoreLimitsBuilder,
};

/// In bytes. A module that needs more can't grow its memory.
const MEMORY_LIMIT: usize = 256 * 1024 * 1024;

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
        let engine = Engine::default();
        let module =
            Module::new(&engine, wat).unwrap_or_else(|error| panic!("invalid WAT: {error:?}"));
        let mut linker = Linker::new(&engine);
        let _ = linker
            .func_wrap("gleam", "print", print)
            .expect("the import is defined once");
        Self { module, linker }
    }

    /// A new instance, which has its own memory and globals.
    pub fn start(&self) -> (Store<Host>, Instance) {
        let limits = StoreLimitsBuilder::new().memory_size(MEMORY_LIMIT).build();
        let host = Host { output: String::new(), limits };
        let mut store = Store::new(self.module.engine(), host);
        store.limiter(|host| &mut host.limits);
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
