// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use wasmtime::{Engine, Module};

use crate::webassembly::{
    expr::module_to_fragment,
    link::link,
    tests::{Run, compile_modules, host::Program, run_wat},
};

/// Links the module `app`, or `None` if there isn't one.
fn link_app(sources: &[(&str, &str)]) -> Option<String> {
    let modules = compile_modules(sources);
    let interfaces = modules.iter()
        .map(|module| (module.name.clone(), module.type_info.clone()))
        .collect();
    link(&"app".into(), &interfaces, |interface| {
        let module = modules.iter().find(|module| module.name == interface.name);
        Ok(module_to_fragment(module.expect("only compiled modules are read")))
    })
    .expect("reading a fragment can't fail here")
}

/// The names of the linked modules, in the order of their inits.
fn linked_modules(output: &str) -> Vec<&str> {
    output
        .lines()
        .filter_map(|line| line.trim_start_matches([' ', '(']).strip_prefix("call $init_"))
        .map(|line| line.trim_end_matches(')'))
        .collect()
}

/// The names of everything that the linked file exports. Panics if the file is invalid.
fn exports(output: &str) -> Vec<String> {
    let (mut store, instance) = Program::new(output).start();
    instance.exports(&mut store).map(|export| export.name().into()).collect()
}

#[test]
fn whole_program() {
    let output = link_app(&[
        ("app/types", "pub type Unit { Unit }"),
        ("app/base", "pub const limit = 10\npub fn run(x: Int) { x + limit }"),
        ("app/a", "import app/base\npub const limit = [base.limit]\npub fn run(x) { base.run(x) }"),
        ("app/b", "import app/base\nimport app/types\npub fn run(x, _: types.Unit) { base.run(x) }"),
        ("app/unused", "pub fn run() { 1 }"),
        ("app", "import app/types\nimport app/b\nimport app/a\npub fn main() { echo a.run(1) + b.run(2, types.Unit) }"),
    ]).expect("there is a main module");
    assert_eq!(linked_modules(&output), ["app/base", "app/a", "app/types", "app/b", "app"]);
    assert_eq!(exports(&output), ["memory", "_start"]);
    assert_eq!(run_wat(&output), Run { output: "23\n".into(), trap: None });
}

/// Only a program that needs it exports `create_string`.
#[test]
fn exports_for_externals() {
    for (type_, function, expected) in [
        ("Int", "add", &["memory", "_start"][..]),
        ("String", "repeat", &["memory", "create_string", "_start"]),
    ] {
        let source = format!(
            "@external(webassembly, \"test\", \"{function}\")
fn external(a: {type_}, b: Int) -> {type_}

pub fn main() {{ external }}"
        );
        let output = link_app(&[("app", &source)]).expect("there is a main module");
        assert_eq!(exports(&output), expected);
    }
}

/// The names of the imports from the module `test`.
fn test_imports(output: &str) -> Vec<String> {
    let module = Module::new(&Engine::default(), output).expect("the file is valid");
    module
        .imports()
        .filter(|import| import.module() == "test")
        .map(|import| import.name().into())
        .collect()
}

/// The host doesn't have to provide the others. It is enough that some code uses a function, also
/// if that code never runs.
#[test]
fn imports_only_used_externals() {
    let library = r#"
@external(webassembly, "test", "add")
pub fn add(a: Int, b: Int) -> Int

@external(webassembly, "test", "unknown")
pub fn unused(text: String, number: Float) -> String

@external(webassembly, "test", "half")
fn half(number: Float) -> Float

pub fn never_called() { half(1.0) }
"#;
    for (main, expected) in [
        ("pub fn main() { 1 }", &["half"][..]),
        ("pub fn main() { library.add(1, 2) }", &["add", "half"]),
        ("pub fn main() { echo library.add(1, 2) }", &["add", "half"]),
        ("pub fn main() { library.add }", &["add", "half"]),
        // Constants are always set, also when nothing uses them.
        ("const add = library.add\npub fn main() { 1 }", &["add", "half"]),
        ("pub fn main() { fn() { library.add(1, 2) } }", &["add", "half"]),
    ] {
        let main = format!("import library\n{main}");
        let output = link_app(&[("library", library), ("app", &main)]).expect("there is a main module");
        assert_eq!(test_imports(&output), expected, "{main}");
        // The host of the tests doesn't have the import `unknown`.
        assert_eq!(run_wat(&output).trap, None, "{main}");
        assert_eq!(exports(&output), ["memory", "_start"], "{main}");
    }
}

/// So every runtime with WASI preview 1 can run it.
#[test]
fn imports_only_wasi() {
    let output = link_app(&[("app", "pub fn main() { echo 1 panic }")]).expect("there is a main module");
    let module = Module::new(&Engine::default(), output).expect("the file is valid");
    let imports: Vec<_> = module.imports().map(|import| (import.module(), import.name())).collect();
    assert_eq!(imports, [("wasi_snapshot_preview1", "fd_write")]);
}

#[test]
fn imports_come_first() {
    // The names sort the other way around.
    let output = link_app(&[
        ("z", "pub const x = 1"),
        ("y", "import z\npub const x = z.x"),
        ("app", "import y\npub const x = y.x"),
    ]).expect("there is a main module");
    assert_eq!(linked_modules(&output), ["z", "y", "app"]);
}

#[test]
fn import_without_a_module_name() {
    let output = link_app(&[
        ("app/math", "pub fn add(a: Int, b: Int) { a + b }"),
        ("app", "import app/math.{add} as _\npub fn main() { add(1, 2) }"),
    ]).expect("there is a main module");
    assert_eq!(linked_modules(&output), ["app/math", "app"]);
}

#[test]
fn no_main_module() {
    assert_eq!(link_app(&[("other", "pub fn main() { 1 }")]), None);
}

/// Its `main` has no implementation for WebAssembly.
const USES_ERLANG: &str = r#"
@external(erlang, "one", "two")
fn erlang() -> Int

pub fn main() { erlang() }
"#;

/// The rest of the program is still there, and the file is valid.
#[test]
fn no_main_function_that_can_run() {
    for source in ["pub fn run() { 1 }", "pub fn main(x) { x }", "fn main() { 1 }", USES_ERLANG] {
        let output = link_app(&[("app", source)]).expect("there is a main module");
        assert_eq!(linked_modules(&output), ["app"]);
        assert_eq!(exports(&output), ["memory"], "{source}");
    }
}
