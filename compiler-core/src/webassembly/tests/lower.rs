//! Tests of lowering `WasmOp` to `WatOp`. They only look at the code. Whether it works is
//! tested by running it, in `run.rs`.

use crate::webassembly::{
    expr::module_to_ops,
    lower::{lower_function, module_to_wat},
    tests::compile_modules,
    wasm_op::{WasmName, WasmOp},
    wasm_value::WasmValueType,
};

fn compile_wat(src: &str) -> String {
    let modules = compile_modules(&[("my/mod", src)]);
    module_to_wat(&module_to_ops(modules.last().expect("there is one module")))
}

#[test]
fn functions_with_literals_and_echo() {
    insta::assert_snapshot!(compile_wat(
        "
pub fn main() {
  echo 1
  True
  echo echo Nil
}

pub fn ignore_arguments(_, _name: Int) {
  echo False
  -2
}
"
    ));
}

#[test]
#[should_panic(
    expected = "the WebAssembly target doesn't support strings yet, which my/mod.main needs"
)]
fn feature_that_is_not_implemented() {
    let _ = compile_wat(r#"pub fn main() { echo "a" }"#);
}

#[test]
#[should_panic(
    expected = "the WebAssembly target doesn't support constants yet, which my/mod.x needs"
)]
fn constant() {
    let _ = compile_wat("const x = 1");
}

#[test]
#[should_panic(expected = "functions without a Gleam body")]
fn function_without_a_body() {
    let _ = compile_wat("@external(javascript, \"a\", \"b\")\nfn f() -> Int");
}

/// The tree isn't made from source, because the earlier steps of the compiler overflow the
/// stack with much less nesting.
#[test]
fn deeply_nested_ops() {
    let mut op = WasmOp::AInt(1);
    for _ in 0..10_000 {
        op = WasmOp::AEcho { value: Box::new(op) };
    }
    let function = lower_function(&WasmOp::Function {
        name: WasmName { module: "my/mod".into(), name: "main".into() },
        arguments: vec![],
        return_type: WasmValueType::Int,
        body: Box::new(WasmOp::Block { id: 1, ops: vec![op] }),
    });
    assert_eq!(function.body.len(), 10_001);
    assert_eq!(function.space, 1);
}
