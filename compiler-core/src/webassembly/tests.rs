use std::collections::{HashMap, HashSet};

use camino::Utf8PathBuf;
use wasmtime::{Caller, Engine, Extern, Linker, Module, Store, Trap};

use crate::{
    analyse::{ModuleAnalyzerConstructor, TargetSupport},
    ast::TypedModule,
    build::{Origin, Target},
    config::PackageConfig,
    line_numbers::LineNumbers,
    type_::{PRELUDE_MODULE_NAME, build_prelude},
    uid::UniqueIdGenerator,
    warning::{TypeWarningEmitter, WarningEmitter},
    webassembly::expr::module_to_string,
};

mod allocator;
mod assert;
mod bit_arrays;
mod blocks;
mod calls;
mod case;
mod closures;
mod constants;
mod echo;
mod function_values;
mod externals;
mod functions;
mod guards;
mod heap;
mod imports;
mod let_assert;
mod list_patterns;
mod link;
mod lists;
mod generics;
mod literals;
mod nil;
mod objects;
mod opaque_types;
mod operators;
mod panics;
mod pipelines;
mod program_stack;
mod records;
mod reference_counting;
mod run;
mod stack;
mod string_patterns;
mod tail_calls;
mod tuples;
mod use_;
mod variables;
mod wat_op;

/// Compiles a module and snapshots the `WasmOp` tree of each of its functions. The
/// modules it can import come first, as pairs of a name and a source.
macro_rules! assert_wasm {
    ($(($name:literal, $module_src:literal)),+, $src:literal $(,)?) => {{
        let dependencies = [$(($name, $module_src)),+];
        let compiled = $crate::webassembly::tests::compile_wasm(&dependencies, $src);
        let mut output = String::from("----- SOURCE CODE\n");
        for (name, src) in dependencies {
            output.push_str(&format!("-- {name}.gleam\n{src}\n\n"));
        }
        output.push_str(&format!("-- my/mod.gleam\n{}\n\n----- COMPILED WASM\n{compiled}", $src));
        insta::assert_snapshot!(insta::internals::AutoName, output, $src);
    }};

    ($src:expr $(,)?) => {{
        let compiled = $crate::webassembly::tests::compile_wasm(&[], $src);
        let output = format!(
            "----- SOURCE CODE\n{}\n\n----- COMPILED WASM\n{}",
            $src, compiled
        );
        insta::assert_snapshot!(insta::internals::AutoName, output, $src);
    }};
}
pub(crate) use assert_wasm;

/// Runs a WAT module and checks everything it prints. It must not trap.
macro_rules! assert_run {
    ($wat:expr, $output:expr $(,)?) => {{
        let run = $crate::webassembly::tests::run_wat($wat);
        assert_eq!(run.trap, None, "the program printed: {}", run.output);
        assert_eq!(run.output, $output);
    }};
}
pub(crate) use assert_run;

/// Compiles the modules in order, so each can import the ones before it.
pub fn compile_modules(sources: &[(&str, &str)]) -> Vec<TypedModule> {
    let ids = UniqueIdGenerator::new();
    let mut importable = im::HashMap::new();
    let _ = importable.insert(PRELUDE_MODULE_NAME.into(), build_prelude(&ids));
    let mut config = PackageConfig::default();
    config.name = "thepackage".into();

    sources.iter().map(|(name, src)| {
        let mut ast =
            crate::parse::parse_module(Utf8PathBuf::from("test/path"), src, &WarningEmitter::null())
                .expect("syntax error")
                .module;
        ast.name = (*name).into();

        let module = ModuleAnalyzerConstructor::<()> {
            target: Target::WebAssembly,
            ids: &ids,
            origin: Origin::Src,
            importable_modules: &importable,
            warnings: &TypeWarningEmitter::null(),
            direct_dependencies: &HashMap::new(),
            dev_dependencies: &HashSet::new(),
            target_support: TargetSupport::NotEnforced,
            package_config: &config,
        }
        .infer_module(ast, LineNumbers::new(src), "src/module.gleam".into())
        .expect("should successfully infer");
        let _ = importable.insert((*name).into(), module.type_info.clone());
        module
    }).collect()
}

pub fn compile_wasm(dependencies: &[(&str, &str)], src: &str) -> String {
    let sources = [dependencies, &[("my/mod", src)]].concat();
    let modules = compile_modules(&sources);
    module_to_string(modules.last().expect("the module was compiled last"))
}

/// What a program did when it ran.
#[derive(Debug)]
pub struct Run {
    /// Everything it printed, also when it trapped later.
    pub output: String,
    /// Why it stopped before the end of `main`, if it did.
    pub trap: Option<Trap>,
}

/// Runs the exported `main` of a WAT module. Anything that fails, other than a trap in
/// `main`, is a mistake in the module and fails the test.
pub fn run_wat(wat: &str) -> Run {
    let engine = Engine::default();
    let module = Module::new(&engine, wat).unwrap_or_else(|error| panic!("invalid WAT: {error:?}"));

    let mut linker: Linker<String> = Linker::new(&engine);
    let _ = linker
        .func_wrap("gleam", "print", print)
        .expect("the import is defined once");

    let mut store = Store::new(&engine, String::new());
    let main = linker
        .instantiate(&mut store, &module)
        .and_then(|instance| instance.get_typed_func::<(), ()>(&mut store, "main"))
        .unwrap_or_else(|error| panic!("the module can't be started: {error:?}"));
    let trap = main.call(&mut store, ()).err().map(|error| {
        error
            .downcast::<Trap>()
            .unwrap_or_else(|error| panic!("main failed without a trap: {error:?}"))
    });
    Run { output: store.into_data(), trap }
}

/// The import `gleam.print(pointer, length)`, which here collects the text.
fn print(mut caller: Caller<'_, String>, pointer: u32, length: u32) -> wasmtime::Result<()> {
    let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
        return Err(wasmtime::Error::msg("the module doesn't export its memory"));
    };
    let mut bytes = vec![0; length as usize];
    memory.read(&caller, pointer as usize, &mut bytes)?;
    caller.data_mut().push_str(&String::from_utf8(bytes)?);
    Ok(())
}
