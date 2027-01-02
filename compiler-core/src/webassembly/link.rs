// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Joins the modules of a program into one WAT file.
//!
//! Every function and constant has a name that is unique in the program, so the
//! code of a module can be used as it is, without changing any reference.

use std::collections::{BTreeSet, HashSet};

use ecow::EcoString;
use indexmap::IndexSet;
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    build::Target,
    dep_tree::toposort_deps,
    type_::{ModuleInterface, PRELUDE_MODULE_NAME},
    webassembly::{
        export::{CALLBACK_REFERENCES, Export, callback_export, exports},
        external::{Callback, External, ExternalType},
        wasm_op::WasmName,
    },
};

/// The allocator, the stack, reference counting, the helpers for the program stack and
/// printing, and later everything else that compiled code needs at run time.
///
/// It is a list of module fields without a `(module ...)` around it, like the code of a
/// module. It needs `WASI_IMPORT` or `NO_WASI` too.
pub const RUNTIME: &str = include_str!("runtime.wat");

/// The function that the runtime prints with.
pub const WASI_IMPORT: &str = r#"(import "wasi_snapshot_preview1" "fd_write"
 (func $rt.fd_write (param i32 i32 i32 i32) (result i32)))
"#;

/// Takes the place of `WASI_IMPORT` in a program without WASI, so nothing is printed. It returns
/// the error `badf`, as WASI does when stderr is closed.
pub const NO_WASI: &str = "(func $rt.fd_write (param i32 i32 i32 i32) (result i32) (i32.const 8))\n";

/// When a program imports WASI, which it needs to print anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wasi {
    /// Only if some function or constant uses an external function of WASI, or one of the runtime
    /// that needs it. Otherwise `echo` prints nothing, and a panic has no message.
    IfUsed,
    Always,
}

/// What a compiled module adds to a program.
#[derive(Debug, Clone)]
pub struct Fragment {
    /// The name of the module.
    pub module: EcoString,
    /// Its WAT, a list of module fields like the runtime. It must have an init function, as every
    /// `WatModule` does.
    pub code: String,
    pub links: Links,
}

/// What the linker has to know about the code of a module.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Links {
    /// The external functions that the module declares.
    pub externals: Vec<External>,
    /// The named functions that the code calls or uses as values, also those of other modules.
    pub used_functions: Vec<WasmName>,
}

/// A program that consists of the runtime and these modules. They must be in the order of
/// `read_fragments`, because their inits run in the same order.
///
/// `main` is the module with the function `main` to run, which must have no arguments. The
/// program exports `_start`, which prepares everything before it calls that one. WASI runtimes
/// call the function with this name. Without such a module it exports only the memory.
///
/// The external functions are imports, which the host has to provide, except for those of the
/// runtime. Their declarations must have been checked. Only those that some function
/// or constant of these modules uses are imported, also if that one never runs. The runtime can only
/// print if the program has WASI.
///
/// The host can call the functions in `exports`. If one of them has a String as an argument or result,
/// the program also exports `create_string` and `release_string`. The first one is also there if an
/// import results in a String, because the host needs it to create one.
///
/// If imports have functions as arguments, there is an export for each of their types, which calls
/// them. The program then also exports `retain_function` and `release_function`, and those for Strings
/// if one of these functions has any.
///
/// The result has no `(module ...)` around it either, so that tests can add more exports.
pub fn link_program(
    main: Option<&str>,
    fragments: &[Fragment],
    exports: &[Export],
    wasi: Wasi,
) -> String {
    let used_functions: HashSet<_> =
        fragments.iter().flat_map(|fragment| &fragment.links.used_functions).collect();
    let (used, unused) = fragments
        .iter()
        .flat_map(|fragment| &fragment.links.externals)
        .partition::<Vec<_>, _>(|external| used_functions.contains(&external.gleam_function));
    // The runtime already has its own functions.
    let imported = || used.iter().filter(|external| !external.is_in_runtime());
    let imports: String = imported().map(|external| format!("{}\n", external.import())).collect();
    let unused: String = unused
        .iter()
        .filter(|external| !external.is_in_runtime())
        .map(|external| format!("{}\n", external.unused()))
        .collect();
    let callbacks: IndexSet<&Callback> =
        imported().flat_map(|external| external.callbacks()).collect();
    let exports_strings = exports.iter().any(Export::has_strings)
        || callbacks.iter().any(|callback| callback.has_strings());
    let creates_strings = exports_strings
        || imported().any(|external| external.result == ExternalType::String);
    // Imports have to come before everything else.
    let (wasi_import, no_wasi) =
        if wasi == Wasi::Always || used.iter().any(|external| external.needs_wasi()) {
            (WASI_IMPORT, "")
        } else {
            ("", NO_WASI)
        };
    let create_string = if creates_strings {
        "\n(export \"create_string\" (func $rt.create_string))\n"
    } else {
        ""
    };
    // The host can create a String and release it before it calls anything else, so this needs
    // `$init` too.
    let release_string = if exports_strings {
        r#"
(func (export "release_string") (param $string i32)
 (call $init)
 (call $rt.release_string (local.get $string)))
"#
    } else {
        ""
    };
    let callback_references = if callbacks.is_empty() { "" } else { CALLBACK_REFERENCES };
    let callbacks: String =
        callbacks.iter().map(|callback| format!("\n{}", callback_export(callback))).collect();
    let exports: String = exports.iter().map(|export| format!("\n{export}")).collect();
    let code: String = fragments.iter().map(|fragment| format!("{}\n\n", fragment.code)).collect();
    let inits: String =
        fragments.iter().map(|fragment| format!("\n (call $init_{})", fragment.module)).collect();
    let main = main.map_or_else(String::new, |main| {
        format!(
            r#"
(func (export "_start")
 (call $init)
 (call $fn_{main}.main)
 (call $rt.drop))
"#
        )
    });
    format!(
        r#"{imports}{wasi_import}{RUNTIME}
{no_wasi}{unused}{code};; Everything that has to run once, before the main function of the program.
;; Does nothing after the first time, because the host can call any exported function first.
(global $is_ready (mut i32) (i32.const 0))
(func $init
 (if (global.get $is_ready) (then (return)))
 (call $rt.init){inits}
 (global.set $is_ready (i32.const 1)))
{create_string}{release_string}{callback_references}{callbacks}{main}{exports}"#
    )
}

/// The WAT file for the main module and every module it imports, directly or not.
/// `None` if there is no main module. If that has no function `main` that can run, the file
/// has everything except `_start`. It also exports the public functions of the main module, see
/// `export.rs`.
///
/// Modules loaded from the cache have no syntax tree, so `read_fragment` gets the
/// code that was generated for a module when it was compiled.
pub fn link(
    main: &EcoString,
    modules: &imbl::HashMap<EcoString, ModuleInterface>,
    wasi: Wasi,
    read_fragment: impl Fn(&ModuleInterface) -> Result<Fragment>,
) -> Result<Option<String>> {
    let Some(main_module) = modules.get(main) else {
        return Ok(None);
    };

    let fragments = read_fragments(main_module, modules, read_fragment)?;
    check_externals(&fragments)?;
    let can_run = main_module.get_main_function(Target::WebAssembly).is_ok();
    let main_function = can_run.then_some(main.as_str());
    let program = link_program(main_function, &fragments, &exports(main_module), wasi);
    // The name of the module shows up in the backtrace of a trap.
    Ok(Some(format!("(module ${main}\n{program})\n")))
}

/// Converts the text of a linked program to the binary format, which keeps the names of functions.
///
/// It checks the syntax and the names, but not the types. Panics if they are wrong, because only a
/// bug of the compiler can cause that.
pub fn to_binary(wat: &str) -> Vec<u8> {
    wat::parse_str(wat)
        .unwrap_or_else(|error| panic!("The compiler generated invalid WebAssembly: {error}"))
}

/// Checks the declarations of runtime functions, also of those that nothing uses, because the code
/// of the module calls them.
fn check_externals(fragments: &[Fragment]) -> Result<()> {
    for external in fragments.iter().flat_map(|fragment| &fragment.links.externals) {
        external.check().map_err(|problem| Error::InvalidWebAssemblyRuntimeFunction {
            function: external.gleam_function.to_string().into(),
            external: external.function.clone().into(),
            problem,
        })?;
    }
    Ok(())
}

/// The fragments of the main module and of every module it imports, directly or not.
/// Each one is there once, after those that it imports itself.
pub fn read_fragments(
    main: &ModuleInterface,
    modules: &imbl::HashMap<EcoString, ModuleInterface>,
    read_fragment: impl Fn(&ModuleInterface) -> Result<Fragment>,
) -> Result<Vec<Fragment>> {
    in_link_order(main, modules)
        .into_iter()
        .map(read_fragment)
        .collect()
}

/// Every module comes after those it imports, because a constant can only use
/// constants that are defined before it.
fn in_link_order<'a>(
    main: &'a ModuleInterface,
    modules: &'a imbl::HashMap<EcoString, ModuleInterface>,
) -> Vec<&'a ModuleInterface> {
    let mut found = BTreeSet::from([main.name.clone()]);
    let mut to_visit = vec![main];
    let mut dependencies = vec![];
    while let Some(module) = to_visit.pop() {
        let imported = imported_modules(module);
        for name in &imported {
            if found.insert(name.clone()) {
                to_visit.push(modules.get(name).expect("an imported module must have been compiled"));
            }
        }
        dependencies.push((module.name.clone(), imported.into_iter().collect()));
    }
    // Makes the order the same in every build.
    dependencies.sort();

    toposort_deps(dependencies)
        .expect("the package loader rejects import cycles")
        .iter()
        .map(|name| modules.get(name).expect("only modules that exist were visited"))
        .collect()
}

fn imported_modules(module: &ModuleInterface) -> BTreeSet<EcoString> {
    let references = &module.references;
    references.imported_modules.iter()
        // `import app/math.{add} as _` isn't among the imported modules.
        .chain(references.value_references.keys().map(|(module, _)| module))
        .filter(|name| **name != module.name && *name != PRELUDE_MODULE_NAME)
        .cloned()
        .collect()
}
