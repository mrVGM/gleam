//! Tests of printing `WatOp` functions, with trees written by hand.

use super::heap::Heap;
use crate::webassembly::{
    wasm_op::WasmName,
    wat_op::{WatConstant, WatFunction, WatOp},
};

fn name(module: &str, name: &str) -> WasmName {
    WasmName { module: module.into(), name: name.into() }
}

/// A function with this many `If`s, each in the `else` branch of the one around it. All
/// have the only argument as their condition, a Bool. For `False` the innermost branch
/// gives the result, which is -1.
fn nested_ifs(levels: i64) -> WatFunction {
    let mut body = vec![WatOp::Push(WatConstant::Int(-1))];
    for level in 1..=levels {
        body = vec![
            WatOp::PushCopy { offset: 0 },
            WatOp::If { then: vec![WatOp::Push(WatConstant::Int(level))], else_: body },
        ];
    }
    body.push(WatOp::ReleaseBelow { offset: 0, count: 1 });
    WatFunction { name: name("my/mod", "nested"), arguments: 1, space: 1, body }
}

#[test]
fn every_op() {
    let function = WatFunction {
        name: name("app/v2/mod", "every_op"),
        arguments: 3,
        space: 4,
        body: vec![
            WatOp::PushCopy { offset: 0 },
            WatOp::If {
                then: vec![
                    WatOp::Push(WatConstant::Bool(false)),
                    WatOp::Push(WatConstant::Nil),
                    WatOp::Push(WatConstant::Int(i64::MIN)),
                    WatOp::ReleaseBelow { offset: 0, count: 3 },
                    WatOp::ReturnCall(name("app/v2/mod", "every_op")),
                ],
                else_: vec![
                    WatOp::Push(WatConstant::Bool(true)),
                    WatOp::If {
                        then: vec![WatOp::Push(WatConstant::Int(42)), WatOp::Drop],
                        else_: vec![],
                    },
                    WatOp::Call(name("app", "other")),
                ],
            },
            WatOp::Unreachable,
        ],
    };
    insta::assert_snapshot!(function);
}

#[test]
fn names_of_modules() {
    let functions: String = ["a", "z_9", "app/math", "a1/b_2/c3"]
        .map(|module| {
            let function = WatFunction {
                name: name(module, "add_1"),
                arguments: 0,
                space: 1,
                body: vec![WatOp::Call(name(module, "add_1"))],
            };
            function.to_string()
        })
        .concat();
    // This compiles them together with the runtime.
    let _ = Heap::with_exports(&functions);
}

#[test]
fn deeply_nested_ifs() {
    let text = nested_ifs(10_000).to_string();
    assert_eq!(text.matches("(if ").count(), 10_000);
    let indentation = text.lines().map(|line| line.len() - line.trim_start().len()).max();
    assert_eq!(indentation, Some(40));
}
