// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2024 The Gleam contributors

use crate::{
    analyse::TargetSupport,
    assert_js_module_error, assert_js_module_infer, assert_module_error, assert_module_infer,
    build::Target,
    type_::tests::{compile_module_with_opts, module_error_with_target},
};

// https://github.com/gleam-lang/gleam/issues/2324
#[test]
fn javascript_only_function_used_by_erlang_module() {
    let module = r#"@external(javascript, "one", "two")
fn js_only() -> Int

pub fn main() {
  js_only()
}
"#;
    assert_module_error!(module);
    assert_js_module_infer!(module, vec![("main", "fn() -> Int")]);
}

#[test]
fn erlang_only_function_used_by_javascript_module() {
    let module = r#"@external(erlang, "one", "two")
fn erlang_only() -> Int

pub fn main() {
  erlang_only()
}
"#;
    assert_js_module_error!(module);
    assert_module_infer!(module, vec![("main", "fn() -> Int")]);
}

#[test]
fn unused_javascript_only_function_is_not_rejected_on_erlang_target() {
    assert_module_infer!(
        r#"@external(javascript, "one", "two")
fn js_only() -> Int

pub fn main() {
  10
}
"#,
        vec![("main", "fn() -> Int")]
    );
}

#[test]
fn unused_erlang_only_function_is_not_rejected_on_javascript_target() {
    assert_js_module_infer!(
        r#"@external(erlang, "one", "two")
fn erlang_only() -> Int

pub fn main() {
  10
}
"#,
        vec![("main", "fn() -> Int")]
    );
}

#[test]
fn erlang_only_function_with_javascript_external() {
    let module = r#"
@external(erlang, "one", "two")
fn erlang_only() -> Int

@external(javascript, "one", "two")
fn all_targets() -> Int {
  erlang_only()
}

pub fn main() {
  all_targets()
}
    "#;

    let expected = vec![("main", "fn() -> Int")];

    assert_module_infer!(module, expected.clone());
    assert_js_module_infer!(module, expected);
}

#[test]
fn javascript_only_function_with_erlang_external() {
    let module = r#"
@external(javascript, "one", "two")
fn javascript_only() -> Int

@external(erlang, "one", "two")
fn all_targets() -> Int {
  javascript_only()
}

pub fn main() {
  all_targets()
}
    "#;

    let expected = vec![("main", "fn() -> Int")];

    assert_module_infer!(module, expected.clone());
    assert_js_module_infer!(module, expected);
}

#[test]
fn javascript_only_function_with_javascript_external() {
    let module = r#"@external(javascript, "one", "two")
fn javascript_only() -> Int

@external(javascript, "one", "two")
pub fn uh_oh() -> Int {
  javascript_only()
}
"#;
    assert_js_module_infer!(module, vec![("uh_oh", "fn() -> Int")]);
    assert_module_error!(module);
}

#[test]
fn erlang_only_function_with_erlang_external() {
    let module = r#"@external(erlang, "one", "two")
fn erlang_only() -> Int

@external(erlang, "one", "two")
pub fn uh_oh() -> Int {
  erlang_only()
}
"#;
    assert_js_module_error!(module);
    assert_module_infer!(module, vec![("uh_oh", "fn() -> Int")]);
}

#[test]
fn erlang_targeted_function_cant_contain_javascript_only_function() {
    let module = r#"@target(erlang)
pub fn erlang_only() -> Int {
  javascript_only()
}

@external(javascript, "one", "two")
fn javascript_only() -> Int
    "#;
    assert_js_module_infer!(module, vec![]);
    assert_module_error!(module);
}

#[test]
fn javascript_targeted_function_cant_contain_erlang_only_function() {
    let module = r#"@target(javascript)
pub fn javascript_only() -> Int {
  erlang_only()
}

@external(erlang, "one", "two")
fn erlang_only() -> Int
    "#;
    assert_module_infer!(module, vec![]);
    assert_js_module_error!(module);
}

#[test]
fn imported_javascript_only_function() {
    assert_module_error!(
        (
            "module",
            r#"@external(javascript, "one", "two")
pub fn javascript_only() -> Int"#
        ),
        "import module
pub fn main() {
  module.javascript_only()
}",
    );
}

#[test]
fn javascript_only_constant() {
    assert_module_error!(
        (
            "module",
            r#"@external(javascript, "one", "two")
fn javascript_only() -> Int
const constant = javascript_only
pub const javascript_only_constant = constant
"#
        ),
        "import module
pub fn main() {
  module.javascript_only_constant()
}",
    );
}

#[test]
fn public_javascript_external() {
    let module = r#"@external(javascript, "one", "two")
pub fn main() -> Int
"#;
    assert_module_error!(module);
    assert_js_module_infer!(module, vec![("main", "fn() -> Int")]);
}

#[test]
fn public_erlang_external() {
    let module = r#"@external(erlang, "one", "two")
pub fn main() -> Int
"#;
    assert_module_infer!(module, vec![("main", "fn() -> Int")]);
    assert_js_module_error!(module);
}

#[test]
fn unsupported_target_for_unused_import() {
    // If we import a function which doesn't support the current target,
    // even if we don't use it, the compiler should error
    assert_module_error!(
        (
            "mod",
            r#"@external(javascript, "wibble", "wobble") pub fn wobble()"#
        ),
        "import mod.{wobble}"
    );
}

#[test]
fn supported_target_for_imported_value() {
    assert_module_infer!(
        (
            "mod",
            r#"@external(erlang, "wibble", "wobble") pub fn wobble() -> Int"#
        ),
        "import mod.{wobble}
pub const wobble = wobble",
        vec![("wobble", "fn() -> Int")],
    );
}

#[test]
fn javascript_mjs() {
    assert_js_module_infer!(
        r#"@external(javascript, "one.mjs", "two")
pub fn main() -> Int
"#,
        vec![("main", "fn() -> Int")]
    );
}

#[test]
fn javascript_cjs() {
    assert_js_module_infer!(
        r#"@external(javascript, "one.cjs", "two")
pub fn main() -> Int
"#,
        vec![("main", "fn() -> Int")]
    );
}

fn compiles_for(target: Target, src: &str) -> bool {
    let support = TargetSupport::Enforced;
    compile_module_with_opts("test_module", src, None, vec![], target, support, None)
        .into_result()
        .is_ok()
}

#[test]
fn webassembly_external() {
    let src = r#"@external(webassembly, "./one.wat", "two")
pub fn main(a: Int, b: Float, c: Bool, d: Nil) -> String
"#;
    assert!(compiles_for(Target::WebAssembly, src));
    assert!(!compiles_for(Target::Erlang, src));
    assert!(!compiles_for(Target::JavaScript, src));
}

#[test]
fn webassembly_program_with_other_externals() {
    let src = r#"@external(erlang, "one", "two")
@external(javascript, "one", "two")
fn other() -> Int

pub fn main() {
  other()
}
"#;
    assert!(!compiles_for(Target::WebAssembly, src));
    assert!(compiles_for(Target::Erlang, src));
    assert!(compiles_for(Target::JavaScript, src));
}

#[test]
fn webassembly_external_with_type_alias() {
    let src = r#"type Number = Int

@external(webassembly, "one", "two")
pub fn main(a: Number) -> Number
"#;
    assert!(compiles_for(Target::WebAssembly, src));
}

#[test]
fn webassembly_external_with_functions() {
    let src = r#"type Number = Int
type Callback = fn(Number, String) -> Bool

@external(webassembly, "one", "two")
pub fn main(a: fn() -> Nil, b: fn(Int, Float, Nil) -> String, c: Callback) -> Nil
"#;
    assert!(compiles_for(Target::WebAssembly, src));
}

#[test]
fn webassembly_external_with_unsupported_functions() {
    for (type_, result) in [
        ("fn(List(Int)) -> Nil", "Nil"),
        ("fn(Int) -> #(Int, Int)", "Nil"),
        ("fn(a) -> Nil", "Nil"),
        ("fn(fn() -> Nil) -> Nil", "Nil"),
        ("fn() -> fn() -> Nil", "Nil"),
        ("Int", "fn(Int) -> Int"),
    ] {
        let src = format!(
            r#"@external(webassembly, "one", "two")
pub fn main(a: {type_}) -> {result}
"#
        );
        assert!(!compiles_for(Target::WebAssembly, &src), "{src}");
    }
}

#[test]
fn webassembly_external_with_unsupported_types() {
    assert_module_error!(
        r#"@external(webassembly, "one", "two")
pub fn main(a: Int, b: List(Int), c: anything) -> #(Int, Int)
"#
    );
}

#[test]
fn webassembly_external_without_annotations() {
    let src = r#"@external(webassembly, "one", "two")
pub fn main(a, b: Wibble)
"#;
    insta::assert_snapshot!(module_error_with_target(src, vec![], Target::WebAssembly));
}

#[test]
fn webassembly_external_with_invalid_names() {
    assert_module_error!(
        r#"@external(webassembly, "one two", "three four")
pub fn main() -> Int
"#
    );
}
