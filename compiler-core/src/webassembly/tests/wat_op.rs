// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of printing `WatOp` modules and functions, and of running the result, with trees
//! written by hand.

use super::{
    Run,
    heap::Heap,
    objects::int,
    program_stack::{ProgramStack, bool},
    fragment, run_program,
};
use crate::webassembly::{
    description::Descriptions,
    wasm_op::{ABinOpKind, WasmName, WasmSegmentKind},
    wat_op::{FixedRecord, FunctionValue, WatConstant, WatFunction, WatModule, WatOp},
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
                    WatOp::Push(WatConstant::Float(-0.5)),
                    WatOp::PushString { index: 12 },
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
                    WatOp::ReturnCallValue { arguments: 0 },
                ],
            },
            WatOp::PushNamedFunction { index: 9 },
            WatOp::CreateFunction { index: 10, captures: 2, description: 40 },
            WatOp::CallValue { arguments: 3 },
            WatOp::PushConstant(name("a/b", "limit")),
            WatOp::SetConstant(name("a/b", "limit")),
            WatOp::BinOp(ABinOpKind::SubInt),
            WatOp::StringStartsWith { prefix: 3 },
            WatOp::StringAfterPrefix { length: 7 },
            WatOp::Push(WatConstant::EmptyList),
            WatOp::CreateList { elements: 2 },
            WatOp::ListIsEmpty,
            WatOp::ListFirst,
            WatOp::ListRest,
            WatOp::CreateTuple { fields: 2 },
            WatOp::TupleGet { index: 1 },
            WatOp::PushFixedRecord { index: 11 },
            WatOp::CreateRecord { variant: 5, fields: 2, description: 20 },
            WatOp::RecordIsVariant { variant: 5 },
            WatOp::RecordGet { index: 1 },
            WatOp::CreateSegment { kind: WasmSegmentKind::Int, is_little_endian: false },
            WatOp::CreateSegment { kind: WasmSegmentKind::Float, is_little_endian: true },
            WatOp::CreateSegment { kind: WasmSegmentKind::Bits, is_little_endian: false },
            WatOp::CreateSegment { kind: WasmSegmentKind::Utf8, is_little_endian: false },
            WatOp::CreateSegment { kind: WasmSegmentKind::Utf16, is_little_endian: false },
            WatOp::CreateSegment { kind: WasmSegmentKind::Utf32, is_little_endian: true },
            WatOp::JoinBitArrays { segments: 6 },
            WatOp::Echo,
            WatOp::Panic,
            WatOp::Unreachable,
        ],
    };
    insta::assert_snapshot!(function);
}

/// The last string has a character that changes the direction of the text. The
/// variant index of each fixed record is different from its position. The function values are
/// an anonymous function between two named ones, and the last one is of another module. The init
/// sets the constant last, because its code can use everything else.
#[test]
fn module_with_strings() {
    let texts =
        ["", "a \"b\" ~", "\\n", "\n", "a\0b\u{7f}", "é", "\u{202e}"];
    let main = WatFunction {
        name: name("my/mod", "main"),
        arguments: 0,
        space: 1,
        body: vec![WatOp::PushString { index: 6 }],
    };
    let limit = WatFunction {
        name: name("my/mod", "limit"),
        arguments: 0,
        space: 1,
        body: vec![
            WatOp::Push(WatConstant::Int(5)),
            WatOp::SetConstant(name("my/mod", "limit")),
        ],
    };
    let mut descriptions = Descriptions::default();
    let four = descriptions.variant("Four", &[]);
    let zero = descriptions.variant("Zero", &[None, Some("label".into())]);
    let mut function = |name: WasmName, is_named: bool, arguments| {
        let description = descriptions.function(is_named.then_some(&name), arguments);
        (name, FunctionValue { is_named, description })
    };
    let function_values = [
        function(name("my/mod", "main"), true, 0),
        function(name("my/mod", "main$1"), false, 2),
        function(name("a", "f"), true, 1),
    ];
    let module = WatModule {
        name: "my/mod".into(),
        strings: texts.map(String::from).into_iter().collect(),
        descriptions,
        fixed_records: [(4, four), (0, zero)]
            .map(|(variant, description)| FixedRecord { variant, description })
            .into_iter()
            .collect(),
        function_values: function_values.into_iter().collect(),
        constants: vec![name("my/mod", "limit")],
        functions: vec![limit, main],
        used_functions: Default::default(),
    };
    insta::assert_snapshot!(module);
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

/// The text of the function, and an export of it with the name `run`.
pub fn exported(function: &WatFunction) -> String {
    format!("{function}\n(export \"run\" (func $fn_{}))\n", function.name)
}

/// This is the function
///
///     fn swap(again, x, y) {
///       case again {
///         True -> {
///           let z = y
///           swap(False, z, x)
///         }
///         False -> {
///           let w = x
///           w
///         }
///       }
///     }
///
/// where the last `w` is a copy, so that the end of its block has a variable to release.
fn swap() -> WatFunction {
    let name = name("my/mod", "swap");
    WatFunction {
        name: name.clone(),
        arguments: 3,
        space: 4,
        body: vec![
            WatOp::PushCopy { offset: 0 },
            WatOp::If {
                then: vec![
                    WatOp::PushCopy { offset: 2 },
                    WatOp::Push(WatConstant::Bool(false)),
                    WatOp::PushCopy { offset: 3 },
                    WatOp::PushCopy { offset: 1 },
                    WatOp::ReleaseBelow { offset: 0, count: 3 },
                    WatOp::ReturnCall(name),
                ],
                else_: vec![
                    WatOp::PushCopy { offset: 1 },
                    WatOp::PushCopy { offset: 3 },
                    WatOp::ReleaseBelow { offset: 3, count: 1 },
                ],
            },
            WatOp::ReleaseBelow { offset: 0, count: 1 },
        ],
    }
}

#[test]
fn run_blocks_and_a_tail_call() {
    for mut stack in ProgramStack::both_with_exports(&exported(&swap())) {
        let [x, y] = ["x", "y"].map(|text| stack.objects.string(text));
        stack.push(&[bool(true), x, y]);

        stack.call::<(), ()>("run", ()).expect("the function returns");
        assert_eq!(stack.values(), [y]);
        assert_eq!(stack.objects.count(y), 1);
        stack.check_freed(&[x], 1);
    }
}

/// The function of the test calls `swap(True, x, y)` with its arguments `x` and `y`, after
/// a value that nothing uses.
#[test]
fn run_a_call() {
    let caller = WatFunction {
        name: name("app", "main"),
        arguments: 2,
        space: 3,
        body: vec![
            WatOp::Push(WatConstant::Nil),
            WatOp::Drop,
            WatOp::Push(WatConstant::Bool(true)),
            WatOp::PushCopy { offset: 0 },
            WatOp::PushCopy { offset: 1 },
            WatOp::Call(name("my/mod", "swap")),
            WatOp::ReleaseBelow { offset: 0, count: 1 },
        ],
    };
    let functions = format!("{}\n{}", swap(), exported(&caller));
    for mut stack in ProgramStack::both_with_exports(&functions) {
        let [x, y] = ["x", "y"].map(|text| stack.objects.string(text));
        // The first value belongs to another function, so the start index isn't 0.
        stack.push(&[int(9), x, y]);

        stack.call::<(), ()>("run", ()).expect("the function returns");
        assert_eq!(stack.values(), [int(9), y]);
        assert_eq!(stack.objects.count(y), 1);
        stack.check_freed(&[x], 1);
    }
}

/// Only 2,000 levels, because compiling them takes much longer than printing.
#[test]
fn run_deeply_nested_ifs() {
    let mut stack = ProgramStack::with_exports(&exported(&nested_ifs(2_000)), false);
    stack.push(&[bool(false)]);
    stack.call::<(), ()>("run", ()).expect("the function returns");
    assert_eq!(stack.values(), [int(-1)]);

    // The outermost `If` has the highest number.
    stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
    stack.push(&[bool(true)]);
    stack.call::<(), ()>("run", ()).expect("the function returns");
    assert_eq!(stack.values(), [int(2_000)]);
}

/// A module without strings, records and constants. The function values are named and have no
/// arguments.
fn module_with_function_values(
    module: &str,
    function_values: &[&WasmName],
    functions: Vec<WatFunction>,
) -> WatModule {
    let mut descriptions = Descriptions::default();
    let function_values = function_values
        .iter()
        .map(|name| {
            let description = descriptions.function(Some(name), 0);
            ((*name).clone(), FunctionValue { is_named: true, description })
        })
        .collect();
    WatModule {
        name: module.into(),
        strings: Default::default(),
        descriptions,
        fixed_records: [].into_iter().collect(),
        function_values,
        constants: vec![],
        functions,
        used_functions: Default::default(),
    }
}

/// Two modules use the function `f` of `a` as a value, and each one has its own object and table
/// entry for it. `a` also has `g`, and `get_f` and `get_g` return the two functions. This is the
/// `main` of `my/mod`:
///
///     echo a.f == a.get_f()
///     echo a.f == a.get_g()
///     echo { a.f }()
///     echo a.get_g()()
///
/// The index of `a.f` in the function values and its description are at different places in the two.
#[test]
fn run_two_modules_with_the_same_function_value() {
    let function = |name, space, body| WatFunction { name, arguments: 0, space, body };
    let [f, g, get_f, get_g] = ["f", "g", "get_f", "get_g"].map(|text| name("a", text));

    let a = module_with_function_values(
        "a",
        &[&g, &f],
        vec![
            function(f.clone(), 1, vec![WatOp::Push(WatConstant::Int(1))]),
            function(g.clone(), 1, vec![WatOp::Push(WatConstant::Int(2))]),
            function(get_f.clone(), 1, vec![WatOp::PushNamedFunction { index: 1 }]),
            function(get_g.clone(), 1, vec![WatOp::PushNamedFunction { index: 0 }]),
        ],
    );

    let push_f = || WatOp::PushNamedFunction { index: 0 };
    let main = vec![
        push_f(),
        WatOp::Call(get_f),
        WatOp::BinOp(ABinOpKind::Eq),
        WatOp::Echo,
        WatOp::Drop,
        push_f(),
        WatOp::Call(get_g.clone()),
        WatOp::BinOp(ABinOpKind::Eq),
        WatOp::Echo,
        WatOp::Drop,
        push_f(),
        WatOp::CallValue { arguments: 0 },
        WatOp::Echo,
        WatOp::Drop,
        WatOp::Call(get_g),
        WatOp::CallValue { arguments: 0 },
        WatOp::Echo,
    ];
    let my_mod = module_with_function_values(
        "my/mod",
        &[&f],
        vec![function(name("my/mod", "main"), 2, main)],
    );

    let fragments = [fragment("a", &a.to_string()), fragment("my/mod", &my_mod.to_string())];
    let run = run_program("my/mod", &fragments);
    assert_eq!(run, Run { output: "True\nFalse\n1\n2\n".into(), trap: None });
}
