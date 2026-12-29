// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use std::collections::{HashMap, HashSet};

use camino::Utf8PathBuf;
use src_span::LineNumbers;
use wasmtime::{Instance, Store, Trap};

use crate::{
    analyse::{ModuleAnalyzerConstructor, TargetSupport},
    ast::TypedModule,
    build::{Origin, Target},
    config::PackageConfig,
    type_::{PRELUDE_MODULE_NAME, build_prelude},
    uid::UniqueIdGenerator,
    warning::{TypeWarningEmitter, WarningEmitter},
    webassembly::{
        expr::{module_to_fragment, module_to_op_string},
        external::ExternalFile,
        link::{Fragment, link_program, read_external_files, read_fragments},
    },
};
use heap::{HEAP_EXPORTS, Heap};
use host::{Host, Program};
use objects::{OBJECT_EXPORTS, Objects};

mod allocator;
mod assert;
mod bit_array_values;
mod bit_arrays;
mod blocks;
mod calls;
mod case;
mod closures;
mod constants;
mod echo;
mod echo_values;
mod equality_programs;
mod equality_values;
mod function_calls;
mod function_programs;
mod function_values;
mod externals;
mod ffi;
mod functions;
mod guards;
mod heap;
mod host;
mod imports;
mod let_assert;
mod list_patterns;
mod list_values;
mod link;
mod lists;
mod lower;
mod module_programs;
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
mod record_values;
mod records;
mod reference_counting;
mod run;
mod stack;
mod string_patterns;
mod string_values;
mod tail_calls;
mod tuples;
mod use_;
mod variables;
mod wat_op;

/// Compiles a module and snapshots the `WasmOp` tree of each of its functions. The
/// modules it can import come first, as pairs of a name and a source. With an output, it also
/// runs the program, as `assert_run!` does.
macro_rules! assert_wasm {
    ($(($name:literal, $module_src:literal)),+, $src:literal, $output:literal $(,)?) => {{
        $crate::webassembly::tests::assert_wasm!($(($name, $module_src)),+, $src);
        $crate::webassembly::tests::assert_run!($(($name, $module_src)),+, $src, $output);
    }};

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
/// also has the checks of `run_program`. The modules it can import come first, as in
/// `assert_wasm!`.
macro_rules! assert_run {
    ($(($name:literal, $module_src:literal)),+, $src:literal, $output:expr $(,)?) => {{
        let sources = [$(($name, $module_src)),+, ("my/mod", $src)];
        let run = $crate::webassembly::tests::run_modules(&sources);
        assert_eq!(run.trap, None, "the program printed: {}", run.output);
        assert_eq!(run.output, $output);
    }};

    ($src:expr, $output:expr $(,)?) => {{
        let run = $crate::webassembly::tests::run_modules(&[("my/mod", $src)]);
        assert_eq!(run.trap, None, "the program printed: {}", run.output);
        assert_eq!(run.output, $output);
    }};
}
pub(crate) use assert_run;

/// Compiles the modules in order, so each can import the ones before it. This skips the `.wat` files
/// that `run_modules` allows.
pub fn compile_modules(sources: &[(&str, &str)]) -> Vec<TypedModule> {
    let ids = UniqueIdGenerator::new();
    let mut importable = imbl::HashMap::new();
    let _ = importable.insert(PRELUDE_MODULE_NAME.into(), build_prelude(&ids));
    let mut config = PackageConfig::default();
    config.name = "thepackage".into();

    sources.iter().filter(|(name, _)| !name.ends_with(".wat")).map(|(name, src)| {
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
    module_to_op_string(modules.last().expect("the module was compiled last"))
}

/// The real WAT of the module `my/mod`, without the runtime.
pub fn compile_wat(src: &str) -> String {
    let modules = compile_modules(&[("my/mod", src)]);
    module_to_fragment(modules.last().expect("there is one module")).code
}

/// What a program did when it ran.
#[derive(Debug, PartialEq, Eq)]
pub struct Run {
    /// Everything it printed, also when it trapped later. After a panic, this ends with its
    /// message.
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

/// Runs `main` of a Gleam module, with the checks of `run_program`.
pub fn run_gleam(src: &str) -> Run {
    run_modules(&[("my/mod", src)])
}

/// Runs `main` of the last module, with the checks of `run_program`. Each module can import the
/// ones before it, and only those that the last one needs are linked. A source with a name that
/// ends with `.wat` is a file with external functions.
pub fn run_modules(sources: &[(&str, &str)]) -> Run {
    let modules = compile_modules(sources);
    let main = &modules.last().expect("there is a main module").type_info;
    let interfaces = modules
        .iter()
        .map(|module| (module.name.clone(), module.type_info.clone()))
        .collect();
    let fragments = read_fragments(main, &interfaces, |interface| {
        let module = modules.iter().find(|module| module.name == interface.name);
        Ok(module_to_fragment(module.expect("only compiled modules are read")))
    })
    .expect("reading a fragment can't fail here");
    let files = read_external_files(&fragments, |file| Ok(find_file(sources, file)))
        .expect("the files are valid");
    run_linked(&main.name, &fragments, &files)
}

/// The content of a file with external functions among the sources.
pub fn find_file(sources: &[(&str, &str)], file: &ExternalFile) -> Option<String> {
    assert_eq!(file.package, "thepackage");
    let (_, content) = sources.iter().find(|(name, _)| *name == file.path)?;
    Some((*content).into())
}

/// Runs `main` of the module `my/mod`, from its WAT, with the checks of `run_program`.
pub fn run_code(code: &str) -> Run {
    run_program("my/mod", &[fragment("my/mod", code)])
}

/// A module without external functions.
pub fn fragment(module: &str, code: &str) -> Fragment {
    Fragment { module: module.into(), code: code.into(), externals: vec![] }
}

/// Runs the function `main` of the module `main`, from the WAT of all modules, which is what
/// `link_program` needs.
///
/// It runs twice, once with a check of the whole heap and once with `$rt.keep_freed`, which
/// finds every use of a freed object. Both runs must do the same, release all values, and leave
/// the fixed objects of the modules as they were. Only a program that traps can leave some
/// values, because panics release nothing.
pub fn run_program(main: &str, fragments: &[Fragment]) -> Run {
    run_linked(main, fragments, &[])
}

/// Like `run_program`, with the code of the files with external functions.
fn run_linked(main: &str, fragments: &[Fragment], files: &[String]) -> Run {
    let code = link_program(Some(main), fragments, files);
    // Programs don't export the last three, because only the tests use them from outside.
    let program = Program::new(&format!(
        r#"{code}{HEAP_EXPORTS}{OBJECT_EXPORTS}
(export "init" (func $init))
(export "run" (func $fn_{main}.main))
(export "drop" (func $rt.drop))
"#
    ));

    let mut objects = Objects::init(Heap::start(&program));
    // The stacks of the runtime and the fixed objects of the modules, which exist before `main`
    // and after it.
    let expected_blocks = objects.heap.live_blocks();

    let run = run_checking_heap(objects, expected_blocks);
    let run_keeping_freed = run_keeping_freed(Heap::start(&program), expected_blocks);
    assert_eq!(run, run_keeping_freed, "it runs differently when freed objects are kept");
    run
}

/// Does what the exported `main` does after the init, and then checks the whole heap.
fn run_checking_heap(mut objects: Objects, expected_blocks: u32) -> Run {
    // With a capacity of 0, `main` gets exactly the space that it reserves, and a value too
    // many overwrites the header of the next block. Otherwise the 16 slots of a new stack would
    // hide most mistakes.
    //
    // Two mistakes still go unnoticed. When `main` reserves nothing at all, the stack keeps its
    // first block with the 16 slots. And a function that `main` calls can get more than it
    // reserves, because the stack at least doubles when it grows.
    objects.write(objects.program_stack + 8, &0_u32.to_le_bytes());

    let trap = objects.heap.call("run").and_then(|()| objects.heap.call("drop")).err();
    if trap.is_none() {
        check_all_released(&mut objects.heap, expected_blocks);
        objects.check();
    }
    Run { output: objects.heap.store.into_data().output, trap }
}

/// Calls the exported `main`, as every host does. The heap can't be checked, because the
/// blocks of freed objects stay in use without being counted.
fn run_keeping_freed(mut heap: Heap, expected_blocks: u32) -> Run {
    heap.set_global("keep_freed", 1);
    let trap = heap.call("main").err();
    if trap.is_none() {
        check_all_released(&mut heap, expected_blocks);
    }
    Run { output: heap.store.into_data().output, trap }
}

fn check_all_released(heap: &mut Heap, expected_blocks: u32) {
    assert_eq!(heap.live_blocks(), expected_blocks, "live blocks after main");
    // Values without an object need no block, so they are only found on the stack.
    let program_stack = heap.read_global("program_stack");
    let length = heap.word(program_stack + 4);
    assert_eq!(length, 0, "values on the program stack after main");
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
