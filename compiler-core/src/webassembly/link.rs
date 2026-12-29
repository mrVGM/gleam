//! Joins the modules of a program into one WAT file.
//!
//! Every function and constant has a name that is unique in the program, so the
//! code of a module can be used as it is, without changing any reference.

use std::collections::BTreeSet;

use ecow::EcoString;

use crate::{
    Result,
    build::Target,
    dep_tree::toposort_deps,
    type_::{ModuleInterface, PRELUDE_MODULE_NAME},
};

/// The allocator, the stack, reference counting, the helpers for the program stack and
/// printing, and later everything else that compiled code needs at run time.
///
/// It is a list of module fields without a `(module ...)` around it, like the code of a
/// module. It has to be the first fragment of a program, because in WAT imports must come
/// before everything else.
pub const RUNTIME: &str = include_str!("runtime.wat");

/// A program that consists of the runtime and these modules, which are pairs of a name and its
/// WAT, a list of module fields like the runtime. They must be in the order of
/// `read_fragments`, because their inits run in the same order.
///
/// Each module must have an init function, as every `WatModule` does, and the module `main` a
/// function `main` without arguments. Neither is checked here. The program exports its own
/// `main`, which prepares everything before it calls that one.
pub fn link_program(main: &str, fragments: &[(EcoString, String)]) -> String {
    let code: String = fragments.iter().map(|(_, code)| format!("{code}\n\n")).collect();
    let inits: String =
        fragments.iter().map(|(module, _)| format!("\n (call $init_{module})")).collect();
    format!(
        r#"{RUNTIME}
{code};; Everything that has to run once, before the main function of the program.
(func $init
 (call $rt.init){inits})

(func (export "main")
 (call $init)
 (call $fn_{main}.main)
 (call $rt.drop))
"#
    )
}

/// The WAT file for the main module and every module it imports, directly or not.
/// `None` if there is no main module.
///
/// Modules loaded from the cache have no syntax tree, so `read_fragment` gets the
/// code that was generated for a module when it was compiled.
pub fn link(
    main: &EcoString,
    modules: &im::HashMap<EcoString, ModuleInterface>,
    read_fragment: impl Fn(&ModuleInterface) -> Result<String>,
) -> Result<Option<String>> {
    let Some(main_module) = modules.get(main) else {
        return Ok(None);
    };

    let mut output = format!("(module ${main}\n");
    for (name, fragment) in read_fragments(main_module, modules, read_fragment)? {
        // A module with only types has no code.
        if fragment.is_empty() {
            continue;
        }
        output.push_str(&format!(" ;; {name}\n"));
        for line in fragment.lines() {
            if !line.is_empty() {
                output.push(' ');
                output.push_str(line);
            }
            output.push('\n');
        }
        output.push('\n');
    }
    if main_module.get_main_function(Target::WebAssembly).is_ok() {
        output.push_str(&format!(" (export \"main\" (func $fn_{main}.main))\n"));
    }
    output.push_str(")\n");
    Ok(Some(output))
}

/// The name and the code of the main module and of every module it imports, directly or not.
/// Each one is there once, after those that it imports itself.
pub fn read_fragments(
    main: &ModuleInterface,
    modules: &im::HashMap<EcoString, ModuleInterface>,
    read_fragment: impl Fn(&ModuleInterface) -> Result<String>,
) -> Result<Vec<(EcoString, String)>> {
    in_link_order(main, modules)
        .into_iter()
        .map(|module| Ok((module.name.clone(), read_fragment(module)?)))
        .collect()
}

/// Every module comes after those it imports, because a constant can only use
/// constants that are defined before it.
fn in_link_order<'a>(
    main: &'a ModuleInterface,
    modules: &'a im::HashMap<EcoString, ModuleInterface>,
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
