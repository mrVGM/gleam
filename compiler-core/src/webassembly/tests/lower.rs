//! Tests of lowering `WasmOp` to `WatOp`. Most of them only look at the code. Whether it
//! works is tested by running it, in `run.rs`, or here when the tree is made by hand or
//! the test needs more than the output.

use crate::webassembly::{
    expr::module_to_ops,
    lower::lower_module,
    tests::{
        Run, assert_run, compile_modules, compile_wat,
        objects::{float, int},
        program_stack::{ProgramStack, bool},
        run_code,
        wat_op::exported,
    },
    wasm_op::{ABinOpKind, WasmLocal, WasmName, WasmOp, WasmVariant},
    wasm_value::WasmValueType,
    wat_op::{WatFunction, WatModule},
};

/// Lowers a module with a function `main` without arguments that has only this op in its body.
/// For trees that can't come from source, or are nested so deeply that the earlier steps of the
/// compiler overflow the stack.
fn lower_main_module(op: WasmOp) -> WatModule {
    let main = WasmOp::Function {
        name: WasmName { module: "my/mod".into(), name: "main".into() },
        arguments: vec![],
        return_type: WasmValueType::Int,
        body: Box::new(WasmOp::Block { id: 1, ops: vec![op] }),
    };
    lower_module("my/mod", &[main])
}

/// The only function of such a module.
fn lower_main(op: WasmOp) -> WatFunction {
    let mut module = lower_main_module(op);
    assert_eq!(module.functions.len(), 1);
    module.functions.pop().expect("the module has a function")
}

fn echo(value: WasmOp) -> WasmOp {
    WasmOp::AEcho { value: Box::new(value) }
}

fn bin_op(kind: ABinOpKind, left: WasmOp, right: WasmOp) -> WasmOp {
    WasmOp::ABinOp { kind, left: Box::new(left), right: Box::new(right) }
}

fn starts_with(string: WasmOp) -> WasmOp {
    WasmOp::AStringStartsWith { string: Box::new(string), prefix: "a".into() }
}

fn after_prefix(string: WasmOp) -> WasmOp {
    WasmOp::AStringAfterPrefix { string: Box::new(string), prefix: "a".into() }
}

fn list(elements: Vec<WasmOp>, tail: Option<WasmOp>) -> WasmOp {
    WasmOp::AList { elements, tail: tail.map(Box::new) }
}

fn tuple_get(tuple: WasmOp) -> WasmOp {
    WasmOp::ATupleGet { tuple: Box::new(tuple), index: 0 }
}

/// The variant of all records that are made by hand.
fn variant() -> WasmVariant {
    WasmVariant { name: "V".into(), index: 1 }
}

fn record(fields: Vec<WasmOp>) -> WasmOp {
    WasmOp::ARecord { variant: variant(), fields }
}

fn is_variant(record: WasmOp) -> WasmOp {
    WasmOp::ARecordIsVariant { record: Box::new(record), variant: variant() }
}

fn record_get(record: WasmOp) -> WasmOp {
    WasmOp::ARecordGet { record: Box::new(record), index: 0 }
}

fn variable(name: &str, shadowed: usize) -> WasmLocal {
    WasmLocal::Variable { name: name.into(), shadowed }
}

fn set(local: WasmLocal, value: WasmOp) -> WasmOp {
    WasmOp::LocalSet { local, value: Box::new(value) }
}

fn block(ops: Vec<WasmOp>) -> WasmOp {
    WasmOp::Block { id: 2, ops }
}

fn if_(condition: WasmOp, then: WasmOp, else_: WasmOp) -> WasmOp {
    WasmOp::AIf { condition: Box::new(condition), then: Box::new(then), else_: Box::new(else_) }
}

/// A call of a function `f` in the same module.
fn call(arguments: Vec<WasmOp>, is_tail: bool) -> WasmOp {
    let function = WasmName { module: "my/mod".into(), name: "f".into() };
    WasmOp::Call { function, arguments, is_tail }
}

/// An anonymous function without arguments and captures.
fn closure(body: WasmOp) -> WasmOp {
    WasmOp::Closure {
        captures: vec![],
        arguments: vec![],
        return_type: WasmValueType::Nil,
        body: Box::new(body),
    }
}

fn call_value(function: WasmOp, arguments: Vec<WasmOp>, is_tail: bool) -> WasmOp {
    WasmOp::CallValue { function: Box::new(function), arguments, is_tail }
}

/// The tree of `0 - (1 - (2 - ... last))`. All numbers are on the stack before the first
/// subtraction. For an even `last` the result is `last / 2`.
fn nested_subtractions(last: i64) -> WasmOp {
    (0..last).rev().fold(WasmOp::AInt(last), |right, number| {
        bin_op(ABinOpKind::SubInt, WasmOp::AInt(number), right)
    })
}

/// The WAT of a Gleam module, which exports its function `run`. The tests that use it only call
/// `$rt.init` and not the init of the module, so there must be no string literals or constants in
/// it, and it can't create variants without fields or use functions as values.
fn compile_run(src: &str) -> String {
    format!(r#"{}(export "run" (func $fn_my/mod.run))"#, compile_wat(src))
}

/// The program stack with the function `run` of a Gleam module, which a test can call with
/// objects that it builds itself.
fn stacks_with_run(src: &str) -> [ProgramStack; 2] {
    ProgramStack::both_with_exports(&compile_run(src))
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
    expected = "the WebAssembly target doesn't support UTF codepoints in bit arrays yet, which my/mod.f needs"
)]
fn feature_that_is_not_implemented() {
    let _ = compile_wat("pub fn f(x: UtfCodepoint) { echo <<x:utf8_codepoint>> }");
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

/// The prefixes are literals of the module, shared with `main`. The length of the first one
/// counts bytes. Nothing uses the rest in the second clause, so its code only checks the prefix.
#[test]
fn concatenation_and_prefixes() {
    insta::assert_snapshot!(compile_wat(
        r#"
pub fn main() {
  "a" <> "\u{0}é"
}

fn f(x: String) {
  case x {
    "\u{0}é" <> rest -> rest <> x
    "a" as letter <> _ -> letter
    _ -> x
  }
}
"#
    ));
}

/// Both functions use the same literal. The message of the panic and the code after it are
/// not compiled, so the module doesn't have their literals.
#[test]
fn string_literals() {
    insta::assert_snapshot!(compile_wat(
        r#"
pub fn main() {
  echo "first"
  other("shared")
}

fn other(x: String) {
  case x {
    "shared" -> "first"
    _ -> {
      panic as "message"
      "never"
    }
  }
}
"#
    ));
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

/// This copies arguments and variables, drops the copy of `b`, and ends a block that has two
/// variables. The start index is 1, because of the value below the arguments.
#[test]
fn variables_with_objects() {
    let source = "
pub fn run(a: String, b: String) {
  let c = a
  b
  let d = {
    let e = b
    let c = c
    e
  }
  c
}
";
    for mut stack in stacks_with_run(source) {
        let [a, b] = ["a", "b"].map(|text| stack.objects.string(text));
        stack.push(&[int(9), a, b]);
        stack.call::<(), ()>("run", ()).expect("the function returns");
        assert_eq!(stack.values(), [int(9), a]);
        assert_eq!(stack.objects.count(a), 1);
        stack.check_freed(&[b], 1);
    }
}

#[test]
#[should_panic(expected = "my/mod.main reads $l_a where it isn't set")]
fn variable_read_after_its_block() {
    let a = variable("a", 0);
    let inner = block(vec![set(a.clone(), WasmOp::AInt(1)), WasmOp::ANil]);
    let _ = lower_main(block(vec![inner, WasmOp::LocalGet(a)]));
}

/// Only a `LocalSet` that is directly in a block defines its variable.
#[test]
#[should_panic(expected = "my/mod.main reads $l_a where it isn't set")]
fn variable_read_after_the_expression_that_sets_it() {
    let a = variable("a", 0);
    let expression = echo(set(a.clone(), WasmOp::AInt(1)));
    let _ = lower_main(block(vec![expression, WasmOp::LocalGet(a)]));
}

/// Each variable must have a name of its own, also when Gleam code shadows it.
#[test]
#[should_panic(expected = "my/mod.main sets $l_a twice")]
fn variable_set_twice() {
    let set_a = |number| set(variable("a", 0), WasmOp::AInt(number));
    let _ = lower_main(block(vec![set_a(1), set_a(2), WasmOp::ANil]));
}

/// All variables are on the stack before the innermost value.
#[test]
fn deeply_nested_blocks() {
    let op = (0..10_000).fold(WasmOp::AInt(1), |inner, shadowed| {
        block(vec![set(variable("a", shadowed), WasmOp::AInt(1)), inner])
    });
    let function = lower_main(op);
    // Each block has a push and a release.
    assert_eq!(function.body.len(), 20_001);
    assert_eq!(function.space, 10_001);
}

/// It has an unnamed argument, a block above a temporary value, an `AIf` as an operand, and a
/// block that ends with a `let`.
#[test]
fn variables_blocks_and_branches() {
    insta::assert_snapshot!(compile_wat(
        "
pub fn run(_, x: Int, y: Bool) {
  let z = 1 - {
    let x = x + 2
    x
  }
  case y && z < 3 {
    True -> z
    _ -> {
      let z = x
    }
  }
}
"
    ));
}

#[test]
fn branches_with_objects() {
    let source = "
pub fn run(condition: Bool, a: String, b: String) {
  let result = case condition {
    True -> { let c = a c }
    False -> b
  }
  result
}
";
    for condition in [true, false] {
        for mut stack in stacks_with_run(source) {
            let [a, b] = ["a", "b"].map(|text| stack.objects.string(text));
            stack.push(&[int(9), bool(condition), a, b]);
            stack.call::<(), ()>("run", ()).expect("the function returns");
            let (result, other) = if condition { (a, b) } else { (b, a) };
            assert_eq!(stack.values(), [int(9), result]);
            assert_eq!(stack.objects.count(result), 1);
            stack.check_freed(&[other], 1);
        }
    }
}

/// The greatest height is in a branch that isn't the last one: 20 variables, `a`, `b`, and
/// four operands.
#[test]
fn space_of_variables_and_branches() {
    let variables: String = (0..20).map(|n| format!("  let x{n} = {n}\n")).collect();
    for (subject, output) in [("x0", "0\n"), ("x1", "322\n"), ("x2", "1\n")] {
        let code = compile_wat(&format!(
            "
pub fn main() {{
{variables}
  echo case {subject} {{
    0 -> 0
    1 -> {{
      let a = 100
      let b = 200
      x19 + {{ a + {{ b + x3 }} }}
    }}
    _ -> 1
  }}
}}
"
        ));
        assert!(code.contains("(call $rt.enter (i32.const 0) (i32.const 26))"), "{code}");
        assert_eq!(run_code(&code), Run { output: output.into(), trap: None });
    }
}

/// The tree of `{ a = 1; echo (x = 5) - if (y = True) { a } else { 0 } }`. Source never gives a
/// `LocalSet` as an operand or a condition. There it is only its value, and takes one slot.
#[test]
fn variable_set_in_an_expression() {
    let a = variable("a", 0);
    let condition = set(variable("y", 0), WasmOp::ABool(true));
    let function = lower_main(block(vec![
        set(a.clone(), WasmOp::AInt(1)),
        echo(bin_op(
            ABinOpKind::SubInt,
            set(variable("x", 0), WasmOp::AInt(5)),
            if_(condition, WasmOp::LocalGet(a), WasmOp::AInt(0)),
        )),
    ]));
    assert_eq!(function.space, 3);
    let run = run_code(&format!("(func $init_my/mod)\n{function}"));
    assert_eq!(run, Run { output: "4\n".into(), trap: None });
}

#[test]
#[should_panic(expected = "my/mod.main reads $l_a where it isn't set")]
fn variable_read_in_the_other_branch() {
    let a = variable("a", 0);
    let then = block(vec![set(a.clone(), WasmOp::AInt(1)), WasmOp::ANil]);
    let _ = lower_main(if_(WasmOp::ABool(true), then, WasmOp::LocalGet(a)));
}

#[test]
fn deeply_nested_conditions() {
    let op = (0..10_000).fold(WasmOp::ABool(true), |condition, _| {
        if_(condition, WasmOp::ABool(true), WasmOp::ABool(false))
    });
    let function = lower_main(op);
    // The conditions run one after the other, so their `If`s are not nested.
    assert_eq!(function.body.len(), 10_001);
    assert_eq!(function.space, 1);
}

#[test]
fn deeply_nested_first_branches() {
    let op = (0..10_000).fold(WasmOp::AInt(1), |then, _| {
        if_(WasmOp::ABool(false), then, WasmOp::AInt(2))
    });
    assert_eq!(lower_main(op).space, 1);
}

/// A `case` with many clauses gives such a tree. The innermost branch reads a variable from
/// outside of all of them.
#[test]
fn deeply_nested_second_branches() {
    let a = variable("a", 0);
    let op = (0..10_000).fold(WasmOp::LocalGet(a.clone()), |else_, _| {
        if_(WasmOp::ABool(false), WasmOp::AInt(2), else_)
    });
    let function = lower_main(block(vec![set(a, WasmOp::AInt(1)), op]));
    assert_eq!(function.space, 2);
}

/// Every step of the compiler, and wasmtime, must be able to handle this.
#[test]
fn many_clauses() {
    let clauses: String = (0..1_000).map(|n| format!("    {n} -> {n} + 1\n")).collect();
    assert_run!(
        &format!(
            "
pub fn main() {{
  let x = 999
  echo case x {{
{clauses}
    y -> y
  }}
}}
"
        ),
        "1000\n"
    );
}

/// The code after the op reads a variable that nothing sets, so lowering it would stop the
/// compiler. Source never gives a `Trap`, because the type checker rejects patterns that
/// don't cover everything.
#[test]
fn code_after_an_op_that_never_returns() {
    let unset = || WasmOp::LocalGet(variable("a", 0));
    let is_true = WasmOp::ABool(true);
    for (op, length) in [
        (WasmOp::Trap, 1),
        (bin_op(ABinOpKind::SubInt, WasmOp::AInt(1), WasmOp::Trap), 2),
        (bin_op(ABinOpKind::SubInt, WasmOp::Trap, unset()), 1),
        (starts_with(WasmOp::Trap), 1),
        (after_prefix(WasmOp::Trap), 1),
        (list(vec![WasmOp::AInt(1), WasmOp::Trap, unset()], None), 2),
        (list(vec![WasmOp::AInt(1)], Some(WasmOp::Trap)), 2),
        (WasmOp::AListIsEmpty(Box::new(WasmOp::Trap)), 1),
        (WasmOp::AListFirst(Box::new(WasmOp::Trap)), 1),
        (WasmOp::AListRest(Box::new(WasmOp::Trap)), 1),
        (WasmOp::ATuple(vec![WasmOp::AInt(1), WasmOp::Trap, unset()]), 2),
        (tuple_get(WasmOp::Trap), 1),
        (record(vec![WasmOp::AInt(1), WasmOp::Trap, unset()]), 2),
        (is_variant(WasmOp::Trap), 1),
        (record_get(WasmOp::Trap), 1),
        (echo(WasmOp::Trap), 1),
        (block(vec![WasmOp::Trap, unset()]), 1),
        (set(variable("b", 0), WasmOp::Trap), 1),
        (if_(WasmOp::Trap, unset(), unset()), 1),
        (if_(is_true, WasmOp::Trap, WasmOp::Trap), 2),
        (call(vec![WasmOp::ANil, WasmOp::Trap, unset()], false), 2),
        (call(vec![], true), 1),
        (call_value(WasmOp::Trap, vec![unset()], false), 1),
        (call_value(WasmOp::ANil, vec![WasmOp::Trap, unset()], false), 2),
        (call_value(WasmOp::ANil, vec![], true), 2),
    ] {
        let function = lower_main(block(vec![op, unset()]));
        assert_eq!(function.body.len(), length, "{function}");
    }
}

/// It has a block and branches that end with a panic, next to a branch that returns. The last
/// `case` has only branches that never return, so nothing comes after it.
#[test]
fn code_that_never_returns() {
    insta::assert_snapshot!(compile_wat(
        r#"
pub fn run(x: Int) {
  let y = 1 + case x {
    0 -> panic
    1 -> {
      let a = x
      let b = a
      todo as "later"
    }
    _ -> x
  }
  let z = case y {
    1 -> panic
    _ -> run(2 - panic)
  }
  echo z + y
}
"#
    ));
}

/// The code after an `AIf` is compiled when only one of its branches never returns.
#[test]
#[should_panic(expected = "my/mod.main reads $l_a where it isn't set")]
fn code_after_a_branch_that_returns() {
    let op = if_(WasmOp::ABool(true), WasmOp::ANil, WasmOp::Trap);
    let _ = lower_main(block(vec![op, WasmOp::LocalGet(variable("a", 0))]));
}

/// The end of the block is never reached, but its variable must still be removed.
#[test]
#[should_panic(expected = "my/mod.main reads $l_a where it isn't set")]
fn variable_of_a_branch_that_never_returns() {
    let a = variable("a", 0);
    let then = block(vec![set(a.clone(), WasmOp::AInt(1)), WasmOp::Trap]);
    let _ = lower_main(if_(WasmOp::ABool(true), then, WasmOp::LocalGet(a)));
}

#[test]
fn deeply_nested_branches_that_never_return() {
    let op = (0..10_000).fold(WasmOp::Trap, |else_, _| {
        if_(WasmOp::ABool(true), WasmOp::Trap, else_)
    });
    let function = lower_main(op);
    // The outermost condition and its `If`.
    assert_eq!(function.body.len(), 2);
    assert_eq!(function.space, 1);
}

#[test]
fn deeply_nested_conditions_that_never_return() {
    let op = (0..10_000).fold(WasmOp::Trap, |condition, _| {
        if_(condition, WasmOp::Trap, WasmOp::ANil)
    });
    let function = lower_main(op);
    // Only the innermost condition runs.
    assert_eq!(function.body.len(), 1);
    assert_eq!(function.space, 0);
}

#[test]
fn deeply_nested_right_operands_that_never_return() {
    let op = (0..10_000).fold(WasmOp::Trap, |right, _| {
        bin_op(ABinOpKind::SubInt, WasmOp::AInt(1), right)
    });
    let function = lower_main(op);
    // The left operands and the `Trap`, but no operators.
    assert_eq!(function.body.len(), 10_001);
    assert_eq!(function.space, 10_000);
}

/// `two` needs 2 slots, because the result of a call without arguments needs one too. `run`
/// has tail calls with and without arguments, and a branch that returns, so it also releases
/// its slots at the end.
#[test]
fn calls_and_tail_calls() {
    insta::assert_snapshot!(compile_wat(
        "
pub fn run(x: Int, y: Int) {
  let z = run(x, y + 1) - two()
  case z {
    0 -> run(y, z)
    1 -> two()
    _ -> z
  }
}

fn two() {
  1 + one()
}

fn one() {
  1
}
"
    ));
}

/// Each step swaps the strings and copies one of them into a variable. The program stack still
/// has its first 16 slots after a million steps, so no step leaves anything on it.
#[test]
fn tail_calls_with_objects() {
    let source = "
pub fn run(steps, a: String, b: String) {
  let next = steps - 1
  case next {
    0 -> a
    _ -> {
      let c = a
      other(b, c, next, Nil)
    }
  }
}

fn other(a: String, b: String, steps, _) {
  run(steps, a, b)
}
";
    for mut stack in stacks_with_run(source) {
        let [a, b] = ["a", "b"].map(|text| stack.objects.string(text));
        stack.push(&[int(9), int(1_000_000), a, b]);
        stack.call::<(), ()>("run", ()).expect("the function returns");
        // They were swapped 999,999 times.
        assert_eq!(stack.values(), [int(9), b]);
        assert_eq!(stack.objects.count(b), 1);
        assert_eq!(stack.size(), (2, 16));
        stack.check_freed(&[a], 1);
    }
}

#[test]
fn deeply_nested_calls() {
    let op = (0..10_000).fold(WasmOp::AInt(1), |argument, _| call(vec![argument], false));
    let function = lower_main(op);
    assert_eq!(function.body.len(), 10_001);
    assert_eq!(function.space, 1);
}

/// The first list has a tail that is an empty list, which looks the same as no tail. `empty`
/// needs 2 slots, because `#()` needs one too, although it has no fields.
#[test]
fn lists_and_tuples() {
    insta::assert_snapshot!(compile_wat(
        "
pub fn main() {
  sum([1, ..[]], #(0, Nil))
}

fn sum(list, state: #(Int, Nil)) {
  case list {
    [] -> state.0
    [first, ..rest] -> sum(rest, #(state.0 + first, Nil))
  }
}

fn empty() {
  #([], #())
}
"
    ));
}

/// The list in each list is its only element.
#[test]
fn deeply_nested_lists() {
    let op = (0..10_000).fold(WasmOp::ANil, |element, _| list(vec![element], None));
    let function = lower_main(op);
    // Each level pushes its tail and creates a list.
    assert_eq!(function.body.len(), 20_001);
    assert_eq!(function.space, 2);
}

/// Each list is the tail of the one around it, so all elements are on the stack at the same time.
#[test]
fn deeply_nested_tails() {
    let op = (0..10_000).fold(WasmOp::ANil, |tail, _| list(vec![WasmOp::ANil], Some(tail)));
    let function = lower_main(op);
    assert_eq!(function.body.len(), 20_001);
    assert_eq!(function.space, 10_001);
}

#[test]
fn deeply_nested_tuples() {
    let op = (0..10_000).fold(WasmOp::ANil, |field, _| WasmOp::ATuple(vec![field]));
    let function = lower_main(op);
    assert_eq!(function.body.len(), 10_001);
    assert_eq!(function.space, 1);
}

#[test]
fn deeply_nested_fields() {
    let op = (0..10_000).fold(WasmOp::ANil, |tuple, _| tuple_get(tuple));
    let function = lower_main(op);
    assert_eq!(function.body.len(), 10_001);
    assert_eq!(function.space, 1);
}

/// `main` uses the fixed record for `Leaf` twice, and the pattern in `add` needs none.
#[test]
fn records() {
    insta::assert_snapshot!(compile_wat(
        "
pub type Tree {
  Leaf
  Node(left: Tree, value: Int, right: Tree)
}

pub fn main() {
  let tree = Node(Leaf, 1, Leaf)
  add(Node(..tree, value: 2))
}

fn add(tree) {
  case tree {
    Leaf -> 0
    Node(right:, ..) -> tree.value + add(right)
  }
}
"
    ));
}

#[test]
fn deeply_nested_records() {
    let op = (0..10_000).fold(WasmOp::ANil, |field, _| record(vec![field]));
    let function = lower_main(op);
    assert_eq!(function.body.len(), 10_001);
    assert_eq!(function.space, 1);
}

#[test]
fn deeply_nested_fields_of_records() {
    let op = (0..10_000).fold(WasmOp::ANil, |record, _| record_get(record));
    let function = lower_main(op);
    assert_eq!(function.body.len(), 10_001);
    assert_eq!(function.space, 1);
}

/// `run_code` only gives `main` exactly the space that it reserves. This does it for a function
/// with arguments. When the capacity is the length, the stack grows by the reserved 7 slots,
/// because doubling the 2 slots isn't enough.
#[test]
fn space_of_a_function_with_arguments() {
    let code = compile_run(
        "
pub fn run(a, b) {
  let c = a + b
  case c {
    0 -> 0
    _ -> {
      let d = c * 2
      a + { b + { c + { d + 1 } } }
    }
  }
}
",
    );
    assert!(code.contains("(call $rt.enter (i32.const 2) (i32.const 7))"), "{code}");

    let mut stack = ProgramStack::with_exports(&code, false);
    stack.push(&[int(1), int(2)]);
    let capacity = stack.objects.program_stack + 8;
    stack.objects.write(capacity, &2_u32.to_le_bytes());
    stack.call::<(), ()>("run", ()).expect("the function returns");
    assert_eq!(stack.values(), [int(13)]);
    assert_eq!(stack.size(), (1, 9));
    // This checks the whole heap, so also the block after the stack.
    stack.check_freed(&[], 0);
}

#[test]
#[should_panic(
    expected = "doesn't support calls of functions in other modules yet, which my/mod.main needs"
)]
fn call_of_another_module() {
    let modules = compile_modules(&[
        ("a", "pub fn f() { 1 }"),
        ("my/mod", "import a\npub fn main() { a.f() }"),
    ]);
    let _ = lower_module("my/mod", &module_to_ops(&modules[1]));
}

#[test]
#[should_panic(
    expected = "doesn't support functions of other modules yet, which my/mod.main needs"
)]
fn function_of_another_module() {
    let modules = compile_modules(&[
        ("a", "pub fn f() { 1 }"),
        ("my/mod", "import a\npub fn main() { a.f }"),
    ]);
    let _ = lower_module("my/mod", &module_to_ops(&modules[1]));
}

/// `one` is used as a value twice, but the module has it only once. The tail call of a value in
/// `apply` has other slots to release first, and the one in `three` has nothing below the function.
#[test]
fn function_values() {
    insta::assert_snapshot!(compile_wat(
        "
pub fn main() {
  apply(one, { two }(2) + one())
}

fn apply(f, x) {
  let y = f() + x
  case y {
    0 -> two(y)
    _ -> f()
  }
}

fn one() {
  1
}

fn two(x) {
  x + 1
}

fn three() {
  { one }()
}
"
    ));
}

/// `main$3` is inside `main$1`, and gets the argument `a` of `main` from it. `main$2` has an
/// argument with the same name, so it only captures `b`. `T` has fields, so it is a function
/// too. The numbers start again in `other`.
#[test]
fn anonymous_functions() {
    insta::assert_snapshot!(compile_wat(
        "
pub type T {
  T(Int, Int)
}

pub fn main(a: Int) {
  let b = 2
  let f = fn(c) {
    let d = c
    fn() { a + d }
  }
  let g = fn(a) { a + b }
  g(f(3)())
}

fn other() {
  #(T, fn() { Nil })
}
"
    ));
}

/// The init sets `c` before `b`, which uses it. `b` needs two slots, for its element and `c`.
/// `P` has fields, so `a` holds the function `a$1`. Nothing uses `d`, but it is set too.
#[test]
fn constants() {
    insta::assert_snapshot!(compile_wat(
        "
pub type P {
  P(Int)
  Q
}

const a = P

const b = [Q, ..c]

const c = [P(1)]

const d = f

const n = 5

pub fn main() {
  #(a, b, n)
}

fn f() {
  1
}
"
    ));
}

/// The message has the name of the constant that uses the other module, and not of the one before
/// it.
#[test]
#[should_panic(expected = "doesn't support constants of other modules yet, which my/mod.y needs")]
fn part_of_a_constant_that_is_not_implemented() {
    let modules = compile_modules(&[
        ("a", "pub const z = 1"),
        ("my/mod", "import a\nconst x = [1]\nconst y = #(x, [a.z])"),
    ]);
    let _ = lower_module("my/mod", &module_to_ops(&modules[1]));
}

#[test]
#[should_panic(
    expected = "doesn't support constants of other modules yet, which my/mod.main needs"
)]
fn constant_of_another_module() {
    let modules = compile_modules(&[
        ("a", "pub const x = 1"),
        ("my/mod", "import a\npub fn main() { a.x }"),
    ]);
    let _ = lower_module("my/mod", &module_to_ops(&modules[1]));
}

/// The code after the panic isn't compiled, so the module has no function for it.
#[test]
fn anonymous_function_that_is_never_reached() {
    let modules = compile_modules(&[(
        "my/mod",
        "pub fn main() { let f = fn() { 1 } panic fn() { 2 } }",
    )]);
    let module = lower_module("my/mod", &module_to_ops(&modules[0]));
    assert_eq!(module.functions.len(), 2);
    assert_eq!(module.function_values.len(), 1);
}

#[test]
fn deeply_nested_anonymous_functions() {
    let op = (0..10_000).fold(WasmOp::ANil, |body, _| closure(body));
    let module = lower_main_module(op);
    assert_eq!(module.function_values.len(), 10_000);
    assert_eq!(module.functions.len(), 10_001);
    for function in module.functions {
        assert_eq!((function.body.len(), function.space), (1, 1));
    }
}

/// The result of each call is the function of the next one.
#[test]
fn deeply_nested_called_functions() {
    let op = (0..10_000).fold(WasmOp::ANil, |function, _| call_value(function, vec![], false));
    let function = lower_main(op);
    assert_eq!(function.body.len(), 10_001);
    assert_eq!(function.space, 1);
}

/// Each function is on the stack while its argument runs.
#[test]
fn deeply_nested_arguments_of_function_values() {
    let op = (0..10_000).fold(WasmOp::ANil, |argument, _| {
        call_value(WasmOp::ANil, vec![argument], false)
    });
    let function = lower_main(op);
    assert_eq!(function.body.len(), 20_001);
    assert_eq!(function.space, 10_001);
}

/// It only needs a slot. The code after the panic isn't compiled, so the module doesn't have
/// its record, and a pattern needs none. `B` and `D` have the same index, so they share one.
#[test]
fn variants_without_fields() {
    let function = lower_main(record(vec![]));
    assert_eq!(function.body.len(), 1);
    assert_eq!(function.space, 1);

    let modules = compile_modules(&[(
        "my/mod",
        "
pub type T { A B }
pub type U { C D E F }

pub fn main() {
  #(E, B, D, B)
  panic
  F
}

pub fn is_a(x) {
  case x {
    A -> True
    B -> False
  }
}
",
    )]);
    let module = lower_module("my/mod", &module_to_ops(&modules[0]));
    assert_eq!(module.fixed_records.into_iter().collect::<Vec<_>>(), [2, 1]);
}

/// The bits have to be the same, also the sign of -0.0. The first number is the smallest one above
/// 0. Infinity can't come from source, because the type checker rejects such a literal.
#[test]
fn float_literals() {
    let numbers = [
        5e-324,
        -2.225e-308,
        f64::MIN_POSITIVE,
        1e-7,
        0.1,
        0.30000000000000004,
        0.0,
        -0.0,
        1.0,
        -1.5,
        9007199254740992.0,
        1e21,
        7e23,
        f64::MAX,
        f64::MIN,
        f64::INFINITY,
    ];
    let function = lower_main(WasmOp::ATuple(numbers.map(WasmOp::AFloat).into()));
    let mut stack = ProgramStack::with_exports(&exported(&function), false);
    stack.call::<(), ()>("run", ()).expect("the function returns");
    let tuple = stack.values()[0];
    let (_, _, fields) = stack.objects.add_created_composite(tuple);
    assert_eq!(fields, numbers.map(float));
}
