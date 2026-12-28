//! Tests of lowering `WasmOp` to `WatOp`. Most of them only look at the code. Whether it
//! works is tested by running it, in `run.rs`, or here when the tree is made by hand.

use crate::webassembly::{
    lower::lower_function,
    tests::{
        Run, compile_wat, objects::int, program_stack::ProgramStack, run_code, wat_op::exported,
    },
    wasm_op::{ABinOpKind, WasmName, WasmOp},
    wasm_value::WasmValueType,
    wat_op::WatFunction,
};

/// Lowers a function `main` without arguments that has only this op in its body. For trees
/// that can't come from source, or are nested so deeply that the earlier steps of the
/// compiler overflow the stack.
fn lower_main(op: WasmOp) -> WatFunction {
    lower_function(&WasmOp::Function {
        name: WasmName { module: "my/mod".into(), name: "main".into() },
        arguments: vec![],
        return_type: WasmValueType::Int,
        body: Box::new(WasmOp::Block { id: 1, ops: vec![op] }),
    })
}

fn echo(value: WasmOp) -> WasmOp {
    WasmOp::AEcho { value: Box::new(value) }
}

fn bin_op(kind: ABinOpKind, left: WasmOp, right: WasmOp) -> WasmOp {
    WasmOp::ABinOp { kind, left: Box::new(left), right: Box::new(right) }
}

/// The tree of `0 - (1 - (2 - ... last))`. All numbers are on the stack before the first
/// subtraction. For an even `last` the result is `last / 2`.
fn nested_subtractions(last: i64) -> WasmOp {
    (0..last).rev().fold(WasmOp::AInt(last), |right, number| {
        bin_op(ABinOpKind::SubInt, WasmOp::AInt(number), right)
    })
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

#[test]
fn deeply_nested_ops() {
    let mut op = WasmOp::AInt(1);
    for _ in 0..10_000 {
        op = echo(op);
    }
    let function = lower_main(op);
    assert_eq!(function.body.len(), 10_001);
    assert_eq!(function.space, 1);
}

/// `!True` comes last, because it needs less space than the ops before it. So the space must
/// be the greatest height, and not the last one.
#[test]
fn operators() {
    insta::assert_snapshot!(compile_wat(
        "
pub fn main() {
  echo 1 - 2 * 3 - 4
  echo 5 / 6 != 7 % 8
  !True
}
"
    ));
}

#[test]
#[should_panic(expected = "doesn't support floats yet, which my/mod.main needs")]
fn float_operator() {
    let _ = compile_wat("pub fn main() { 1.0 +. 2.0 }");
}

#[test]
#[should_panic(expected = "doesn't support strings yet, which my/mod.main needs")]
fn concatenation() {
    let _ = compile_wat(r#"pub fn main() { "a" <> "b" }"#);
}

/// The operands are `echo 1` to `echo 4`. In source they would need blocks around them, which
/// can't be lowered yet, because `echo 1 - echo 2` means `echo { 1 - echo 2 }`.
#[test]
fn left_operand_runs_first() {
    let echo_int = |number| echo(WasmOp::AInt(number));
    let function = lower_main(echo(bin_op(
        ABinOpKind::SubInt,
        bin_op(ABinOpKind::MultInt, echo_int(1), echo_int(2)),
        bin_op(ABinOpKind::AddInt, echo_int(3), echo_int(4)),
    )));
    let run = run_code(&function.to_string());
    assert_eq!(run, Run { output: "1\n2\n3\n4\n-5\n".into(), trap: None });
}

#[test]
fn deeply_nested_left_operands() {
    let mut op = WasmOp::AInt(0);
    for _ in 0..10_000 {
        op = bin_op(ABinOpKind::AddInt, op, WasmOp::AInt(1));
    }
    let function = lower_main(op);
    assert_eq!(function.body.len(), 20_001);
    assert_eq!(function.space, 2);
}

#[test]
fn deeply_nested_right_operands() {
    let function = lower_main(nested_subtractions(10_000));
    assert_eq!(function.body.len(), 20_001);
    assert_eq!(function.space, 10_001);
}

/// `$rt.push` doesn't check that there is room. With too little space, the values overwrite
/// the next block of the heap, and only the check of the whole heap finds that. A new stack
/// has 16 slots, so it takes at least 17 values.
///
/// The last `- 1` is pushed when the stack is nearly empty again, so the space must be the
/// greatest height, and not the last one.
#[test]
fn space_is_the_greatest_height() {
    for last in [16, 1_000] {
        let op = bin_op(ABinOpKind::SubInt, nested_subtractions(last), WasmOp::AInt(1));
        let function = lower_main(op);
        assert_eq!(i64::from(function.space), last + 1);

        let mut stack = ProgramStack::with_exports(&exported(&function), false);
        stack.call::<(), ()>("run", ()).expect("the function returns");
        assert_eq!(stack.values(), [int(last / 2 - 1)]);
        stack.check_freed(&[], 0);
    }
}
