// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Joins the modules of a program into one WAT file.
//!
//! Every function and constant has a name that is unique in the program, so the
//! code of a module can be used as it is, without changing any reference.

use std::collections::BTreeSet;

use ecow::EcoString;
use indexmap::IndexMap;

use crate::{
    Error, Result,
    build::Target,
    dep_tree::toposort_deps,
    type_::{ModuleInterface, PRELUDE_MODULE_NAME},
    webassembly::{
        external::{External, ExternalFile, ExternalSource, ExternalType},
        ffi::{ExternalCode, ExternalFileProblem, prepare},
    },
};

/// The allocator, the stack, reference counting, the helpers for the program stack and
/// printing, and later everything else that compiled code needs at run time.
///
/// It is a list of module fields without a `(module ...)` around it, like the code of a
/// module. It has to come before the modules, because in WAT imports must come before everything
/// else, and it has one.
pub const RUNTIME: &str = include_str!("runtime.wat");

/// What a compiled module adds to a program.
#[derive(Debug, Clone)]
pub struct Fragment {
    /// The name of the module.
    pub module: EcoString,
    /// Its WAT, a list of module fields like the runtime. It must have an init function, as every
    /// `WatModule` does.
    pub code: String,
    /// The functions that the code calls but doesn't define.
    pub externals: Vec<External>,
}

/// A program that consists of the runtime and these modules. They must be in the order of
/// `read_fragments`, because their inits run in the same order.
///
/// `main` is the module with the function `main` to run, which must have no arguments. The
/// program exports its own `main`, which prepares everything before it calls that one. Without
/// such a module it exports only the memory.
///
/// The external functions are in `files`, the result of `read_external_files`, or they are imports,
/// which the host has to provide. If one of the imports results in a String, the program also exports `create_string`, because the host needs it to create one.
///
/// The result has no `(module ...)` around it either, so that tests can add more exports.
pub fn link_program(main: Option<&str>, fragments: &[Fragment], files: &[String]) -> String {
    let mut imports = String::new();
    let mut creates_strings = false;
    for external in fragments.iter().flat_map(|fragment| &fragment.externals) {
        if let Some(import) = external.import() {
            imports.push_str(&import);
            imports.push('\n');
            creates_strings |= external.result == ExternalType::String;
        }
    }
    let files: String = files.iter().map(|code| format!("{code}\n\n")).collect();
    let create_string = if creates_strings {
        "\n(export \"create_string\" (func $rt.create_string))\n"
    } else {
        ""
    };
    let code: String = fragments.iter().map(|fragment| format!("{}\n\n", fragment.code)).collect();
    let inits: String =
        fragments.iter().map(|fragment| format!("\n (call $init_{})", fragment.module)).collect();
    let main = main.map_or_else(String::new, |main| {
        format!(
            r#"
(func (export "main")
 (call $init)
 (call $fn_{main}.main)
 (call $rt.drop))
"#
        )
    });
    format!(
        r#"{imports}{RUNTIME}
{files}{code};; Everything that has to run once, before the main function of the program.
(func $init
 (call $rt.init){inits})
{create_string}{main}"#
    )
}

/// The WAT file for the main module and every module it imports, directly or not.
/// `None` if there is no main module. If that has no function `main` that can run, the file
/// has everything except the exported `main`.
///
/// Modules loaded from the cache have no syntax tree, so `read_fragment` gets the
/// code that was generated for a module when it was compiled. `read_file` gets the content of a
/// `.wat` file with external functions, or `None` if there is no such file.
pub fn link(
    main: &EcoString,
    modules: &imbl::HashMap<EcoString, ModuleInterface>,
    read_fragment: impl Fn(&ModuleInterface) -> Result<Fragment>,
    read_file: impl Fn(&ExternalFile) -> Result<Option<String>>,
) -> Result<Option<String>> {
    let Some(main_module) = modules.get(main) else {
        return Ok(None);
    };

    let fragments = read_fragments(main_module, modules, read_fragment)?;
    let files = read_external_files(&fragments, read_file)?;
    let can_run = main_module.get_main_function(Target::WebAssembly).is_ok();
    let program = link_program(can_run.then_some(main.as_str()), &fragments, &files);
    // The name of the module shows up in the backtrace of a trap.
    Ok(Some(format!("(module ${main}\n{program})\n")))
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

/// The code of all files with external functions that the modules use. Each one is there once, so
/// all modules share its globals.
pub fn read_external_files(
    fragments: &[Fragment],
    read_file: impl Fn(&ExternalFile) -> Result<Option<String>>,
) -> Result<Vec<String>> {
    let mut files: IndexMap<&ExternalFile, ExternalCode> = IndexMap::new();
    for external in fragments.iter().flat_map(|fragment| &fragment.externals) {
        let ExternalSource::File(file) = &external.source else {
            continue;
        };
        let error = |problem| Error::InvalidWebAssemblyFile {
            function: external.gleam_function.to_string().into(),
            file: file.path.clone().into(),
            problem,
        };
        if !files.contains_key(file) {
            if file.is_outside_of_package() {
                return Err(error(ExternalFileProblem::OutsideOfPackage));
            }
            let source = read_file(file)?.ok_or_else(|| error(ExternalFileProblem::Missing))?;
            let _ = files.insert(file, prepare(file, &source).map_err(error)?);
        }
        if !files.get(file).is_some_and(|code| code.functions.contains(&external.function)) {
            return Err(error(ExternalFileProblem::UndefinedFunction(external.function.clone())));
        }
    }
    Ok(files.into_values().map(|file| file.code).collect())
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
