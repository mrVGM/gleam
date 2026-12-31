// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use wasmtime::{Engine, Instance, Module, Store, Trap};

use crate::{
    Error,
    webassembly::{
        expr::module_to_fragment,
        external::WASI_MODULE,
        link::{Wasi, link},
        tests::{Run, compile_modules, host::Program, run_wat},
    },
};

/// Links the module `app` with WASI, or `None` if there isn't one.
pub fn link_app(sources: &[(&str, &str)]) -> Option<String> {
    link_with(Wasi::Always, sources)
}

fn link_with(wasi: Wasi, sources: &[(&str, &str)]) -> Option<String> {
    try_link(wasi, sources).expect("the externals are correct")
}

fn try_link(wasi: Wasi, sources: &[(&str, &str)]) -> Result<Option<String>, Error> {
    let modules = compile_modules(sources);
    let interfaces = modules.iter()
        .map(|module| (module.name.clone(), module.type_info.clone()))
        .collect();
    link(&"app".into(), &interfaces, wasi, |interface| {
        let module = modules.iter().find(|module| module.name == interface.name);
        Ok(module_to_fragment(module.expect("only compiled modules are read")))
    })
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
pub fn exports(output: &str) -> Vec<String> {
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
    assert_eq!(exports(&output), ["memory", "_start", "main"]);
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

/// The names of the imports from this module.
fn imports(output: &str, from: &str) -> Vec<String> {
    let module = Module::new(&Engine::default(), output).expect("the file is valid");
    module
        .imports()
        .filter(|import| import.module() == from)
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
        assert_eq!(imports(&output, "test"), expected, "{main}");
        // The host of the tests doesn't have the import `unknown`.
        assert_eq!(run_wat(&output).trap, None, "{main}");
        // No result of an import that is used is a String.
        assert!(!exports(&output).contains(&"create_string".into()), "{main}");
    }
}

/// Runs `_start` with a host that provides nothing.
fn run_without_imports(output: &str) -> Result<(), Trap> {
    let engine = Engine::default();
    let module = Module::new(&engine, output).expect("the file is valid");
    let mut store = Store::new(&engine, ());
    let instance = Instance::new(&mut store, &module, &[]).expect("it has no imports");
    let start = instance.get_typed_func::<(), ()>(&mut store, "_start").expect("it has a main");
    start.call(&mut store, ()).map_err(|error| error.downcast().expect("it can only trap"))
}

#[test]
fn programs_without_wasi() {
    for (main, expected) in [
        ("pub fn main() { 1 + 2 }", Ok(())),
        // It prints nothing, and still results in its value.
        ("pub fn main() { case echo \"text\" { \"text\" -> Nil _ -> panic } }", Ok(())),
        ("pub fn main() { panic as { \"a\" <> \"b\" } }", Err(Trap::UnreachableCodeReached)),
        ("pub fn main() { let assert 1 = echo 2 }", Err(Trap::UnreachableCodeReached)),
    ] {
        let sources = [("app", main)];
        let output = link_with(Wasi::IfUsed, &sources).expect("there is a main module");
        assert_eq!(run_without_imports(&output), expected, "{main}");

        let output = link_with(Wasi::Always, &sources).expect("there is a main module");
        assert_eq!(imports(&output, WASI_MODULE), ["fd_write"], "{main}");
    }
}

/// Then `echo` prints too.
#[test]
fn wasi_is_there_if_it_is_used() {
    // It has no arguments, and its result fits a Bool.
    let library = r#"
@external(webassembly, "wasi_snapshot_preview1", "sched_yield")
pub fn yield() -> Bool
"#;
    for (main, expected) in [
        ("pub fn main() { echo 1 }", &[][..]),
        ("pub fn main() { echo library.yield() }", &["sched_yield", "fd_write"]),
        ("pub fn main() { echo 1 }\npub fn never_called() { library.yield }", &["sched_yield", "fd_write"]),
    ] {
        let main = format!("import library\n{main}");
        let output = link_with(Wasi::IfUsed, &[("library", library), ("app", &main)])
            .expect("there is a main module");
        assert_eq!(imports(&output, WASI_MODULE), expected, "{main}");
        let run = run_wat(&output);
        assert_eq!((run.output.is_empty(), run.trap), (expected.is_empty(), None), "{main}");
    }
}

/// The host needs nothing but WASI for them, and only if one that prints is used.
#[test]
fn runtime_functions() {
    let print = r#"@external(webassembly, "gleam_runtime", "print")
fn print(text: String) -> Nil

@external(webassembly, "gleam_runtime", "float_to_string")
fn float_to_string(number: Float) -> String
"#;
    for (main, expected) in [
        ("pub fn main() { float_to_string(1.5) }", &[][..]),
        ("pub fn main() { print(\"a\") }", &["fd_write"]),
        ("pub fn main() { print }", &["fd_write"]),
        ("pub fn main() { 1 }", &[]),
    ] {
        let source = format!("{print}\n{main}");
        let output = link_with(Wasi::IfUsed, &[("app", &source)]).expect("there is a main module");
        let module = Module::new(&Engine::default(), &output).expect("the file is valid");
        let imports: Vec<_> = module.imports().map(|import| import.name()).collect();
        assert_eq!(imports, expected, "{main}");
    }
}

/// The declarations are checked even if nothing uses them.
#[test]
fn wrong_runtime_functions() {
    let errors: Vec<_> = [
        r#""unknown")\nfn a() -> Nil"#,
        r#""alloc")\nfn a(size: Int) -> Int"#,
        r#""print")\nfn a() -> Nil"#,
        r#""print")\nfn a(text: Int) -> Nil"#,
        r#""print_error")\nfn a(text: String, other: String) -> Nil"#,
        r#""print")\nfn a(text: String) -> Int"#,
    ]
    .iter()
    .map(|declaration| {
        let source = format!("@external(webassembly, \"gleam_runtime\", {declaration}\npub fn main() {{ 1 }}")
            .replace("\\n", "\n");
        let error = try_link(Wasi::Always, &[("app", &source)]).expect_err("it is wrong");
        format!("{source}\n\n{}", error.pretty_string())
    })
    .collect();
    insta::assert_snapshot!(errors.join("\n----------\n\n"));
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
    for (source, expected) in [
        ("pub fn run() { 1 }", &["memory", "run"][..]),
        ("pub fn main(x) { x }", &["memory"]),
        ("fn main() { 1 }", &["memory"]),
        (USES_ERLANG, &["memory"]),
    ] {
        let output = link_app(&[("app", source)]).expect("there is a main module");
        assert_eq!(linked_modules(&output), ["app"]);
        assert_eq!(exports(&output), expected, "{source}");
    }
}
