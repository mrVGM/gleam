use std::collections::{HashMap, HashSet};

use camino::Utf8PathBuf;
use wasmtime::{Instance, Store, Trap, Val};

use crate::{
    analyse::{ModuleAnalyzerConstructor, TargetSupport},
    ast::TypedModule,
    build::{Origin, Target},
    config::PackageConfig,
    line_numbers::LineNumbers,
    type_::{PRELUDE_MODULE_NAME, build_prelude},
    uid::UniqueIdGenerator,
    warning::{TypeWarningEmitter, WarningEmitter},
    webassembly::{
        expr::{module_to_ops, module_to_string},
        link::link_program,
        lower::module_to_wat,
    },
};
use host::{Host, Program};

mod allocator;
mod assert;
mod bit_arrays;
mod blocks;
mod calls;
mod case;
mod closures;
mod constants;
mod echo;
mod echo_values;
mod function_values;
mod externals;
mod functions;
mod guards;
mod heap;
mod host;
mod imports;
mod let_assert;
mod list_patterns;
mod link;
mod lists;
mod lower;
mod generics;
mod literals;
mod nil;
mod objects;
mod opaque_types;
mod operator_values;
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

/// Runs `main` of a Gleam module and checks everything it prints. It must not trap. This
/// also has the checks of `run_code`.
macro_rules! assert_run {
    ($src:expr, $output:expr $(,)?) => {{
        let run = $crate::webassembly::tests::run_gleam($src);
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

/// The real WAT of the module `my/mod`, without the runtime.
pub fn compile_wat(src: &str) -> String {
    let modules = compile_modules(&[("my/mod", src)]);
    module_to_wat(&module_to_ops(modules.last().expect("there is one module")))
}

/// What a program did when it ran.
#[derive(Debug, PartialEq, Eq)]
pub struct Run {
    /// Everything it printed, also when it trapped later.
    pub output: String,
    /// Why it stopped before the end of `main`, if it did.
    pub trap: Option<Trap>,
}

/// Runs the exported `main` of a WAT module that is complete without the runtime. Anything
/// that fails, other than a trap in `main`, is a mistake in the module and fails the test.
pub fn run_wat(wat: &str) -> Run {
    let (mut store, instance) = Program::new(wat).start();
    let trap = call(&mut store, &instance, "main").err();
    Run { output: store.into_data().output, trap }
}

/// Programs don't export these, because only the tests use them from outside.
const TEST_EXPORTS: &str = r#"
(export "init" (func $init))
(export "keep_freed" (global $rt.keep_freed))
(export "program_stack" (global $rt.program_stack))
"#;

/// Runs `main` of a Gleam module, with the checks of `run_code`.
pub fn run_gleam(src: &str) -> Run {
    run_code(&compile_wat(src))
}

/// Runs the function `main` of the module `my/mod`, from the WAT of the module.
///
/// It runs twice, once as usual and once with `$rt.keep_freed`, which finds every use of a
/// freed object. Both runs must do the same and release all values. Only a program
/// that traps can leave some, because panics release nothing.
pub fn run_code(code: &str) -> Run {
    let program = Program::new(&link_program("my/mod", &format!("{code}{TEST_EXPORTS}")));

    // The runtime has blocks of its own, which exist before `main` and after it.
    let (mut store, instance) = program.start();
    call(&mut store, &instance, "init").expect("there is enough memory");
    let expected_blocks = read_global(&mut store, &instance, "live_blocks");

    let run = run_program(&program, false, expected_blocks);
    let run_keeping_freed = run_program(&program, true, expected_blocks);
    assert_eq!(run, run_keeping_freed, "it runs differently when freed objects are kept");
    run
}

fn run_program(program: &Program, is_keeping_freed: bool, expected_blocks: u32) -> Run {
    let (mut store, instance) = program.start();
    let keep_freed = instance.get_global(&mut store, "keep_freed").expect("keep_freed");
    keep_freed
        .set(&mut store, Val::I32(is_keeping_freed.into()))
        .expect("the global is mutable");

    let trap = call(&mut store, &instance, "main").err();
    if trap.is_none() {
        let blocks = read_global(&mut store, &instance, "live_blocks");
        assert_eq!(blocks, expected_blocks, "live blocks after main");
        // Values without an object need no block, so they are only found on the stack.
        let length = program_stack_length(&mut store, &instance);
        assert_eq!(length, 0, "values on the program stack after main");
    }
    Run { output: store.into_data().output, trap }
}

fn program_stack_length(store: &mut Store<Host>, instance: &Instance) -> u32 {
    let stack = read_global(store, instance, "program_stack");
    let memory = instance.get_memory(&mut *store, "memory").expect("memory");
    let mut length = [0; 4];
    memory
        .read(store, stack as usize + 4, &mut length)
        .expect("the stack is in the memory");
    u32::from_le_bytes(length)
}

fn read_global(store: &mut Store<Host>, instance: &Instance, name: &str) -> u32 {
    let global = instance.get_global(&mut *store, name).expect(name);
    global.get(store).unwrap_i32() as u32
}

/// Calls an exported function that has no parameters and no results.
fn call(store: &mut Store<Host>, instance: &Instance, name: &str) -> Result<(), Trap> {
    let function = instance
        .get_typed_func::<(), ()>(&mut *store, name)
        .unwrap_or_else(|error| panic!("{name} can't be called: {error:?}"));
    function.call(store, ()).map_err(|error| {
        error
            .downcast()
            .unwrap_or_else(|error| panic!("{name} failed without a trap: {error:?}"))
    })
}
