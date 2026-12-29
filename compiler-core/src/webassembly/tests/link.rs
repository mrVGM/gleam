use crate::webassembly::{
    expr::module_to_string,
    link::link,
    tests::{Run, compile_modules, run_modules},
};

/// Links the module `app`, or `None` if there isn't one.
fn link_app(sources: &[(&str, &str)]) -> Option<String> {
    let modules = compile_modules(sources);
    let interfaces = modules.iter()
        .map(|module| (module.name.clone(), module.type_info.clone()))
        .collect();
    link(&"app".into(), &interfaces, |interface| {
        let module = modules.iter().find(|module| module.name == interface.name);
        Ok(module_to_string(module.expect("only compiled modules are read")))
    })
    .expect("reading a fragment can't fail here")
}

/// The names of the linked modules, in order.
fn linked_modules(output: &str) -> Vec<&str> {
    output.lines().filter_map(|line| line.strip_prefix(" ;; ")).collect()
}

#[test]
fn whole_program() {
    let sources = [
        ("app/types", "pub type Unit { Unit }"),
        ("app/base", "pub const limit = 10\npub fn run(x: Int) { x + limit }"),
        ("app/a", "import app/base\npub const limit = [base.limit]\npub fn run(x) { base.run(x) }"),
        ("app/b", "import app/base\nimport app/types\npub fn run(x, _: types.Unit) { base.run(x) }"),
        ("app/unused", "pub fn run() { 1 }"),
        ("app", "import app/types\nimport app/b\nimport app/a\npub fn main() { echo a.run(1) + b.run(2, types.Unit) }"),
    ];
    insta::assert_snapshot!(link_app(&sources).expect("there is a main module"));
    // The snapshot has the pseudo code, but the order is the same in the real program.
    assert_eq!(run_modules(&sources), Run { output: "23\n".into(), trap: None });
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

#[test]
fn no_main_function() {
    let output = link_app(&[("app", "pub fn run() { 1 }")]).expect("there is a main module");
    assert!(!output.contains("(export"));
}
