// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the runtime helper that calls function values.

use wasmtime::Trap;

use super::{
    objects::{FREED, Value, int, nil},
    program_stack::ProgramStack,
};
use crate::webassembly::wasm_value::WasmValueType;

/// `Objects::composite` creates functions with the table index 3, so `fill_table` puts the
/// function `$nothing` there. It leaves its slots as they are, so a test sees what a function
/// gets. All other indices trap.
const EXPORTS: &str = r#"
(elem $test.functions func $test.trap $test.trap $test.trap $test.nothing)
(func $test.trap (unreachable))
(func $test.nothing)
(func (export "fill_table")
  (drop (table.grow $rt.functions (ref.null func) (i32.const 4)))
  (table.init $rt.functions $test.functions (i32.const 0) (i32.const 0) (i32.const 4)))
(export "call_value" (func $rt.call_value))
"#;

fn stacks() -> [ProgramStack; 2] {
    let mut stacks = ProgramStack::both_with_exports(EXPORTS);
    for stack in &mut stacks {
        stack.call::<(), ()>("fill_table", ()).expect("the table can grow");
    }
    stacks
}

fn call_value(stack: &mut ProgramStack, arguments: u32) -> Result<(), Trap> {
    stack.call("call_value", arguments)
}

fn function(stack: &mut ProgramStack, captures: &[Value]) -> Value {
    stack.objects.composite(WasmValueType::Function, captures)
}

fn strings(stack: &mut ProgramStack, count: u32) -> Vec<Value> {
    (0..count).map(|number| stack.objects.string(&number.to_string())).collect()
}

/// Calls a function with new strings as its arguments and captures, above a value that must
/// stay. If it is shared, the test has another reference to the function.
fn check_slots(stack: &mut ProgramStack, arguments: u32, captures: u32, is_shared: bool) {
    let argument_values = strings(stack, arguments);
    let capture_values = strings(stack, captures);
    let function = function(stack, &capture_values);
    if is_shared {
        stack.objects.retain(function);
    }
    stack.push(&[int(9), function]);
    stack.push(&argument_values);
    call_value(stack, arguments).expect("the function returns");

    let strings = [argument_values, capture_values.clone()].concat();
    let slots = [&[int(9)], &strings[..]].concat();
    assert_eq!(stack.values(), slots, "{arguments} arguments and {captures} captures");
    let live = arguments + captures;
    if is_shared {
        // The object still holds its captures.
        assert_eq!(stack.objects.count(function), 1);
        for capture in capture_values {
            assert_eq!(stack.objects.count(capture), 2);
        }
        stack.check_freed(&[], live + 1);
        stack.objects.release(function);
    }
    stack.check_freed(&[function], live);
    for string in &strings {
        assert_eq!(stack.objects.count(*string), 1);
    }

    for _ in slots {
        stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
    }
    stack.check_freed(&strings, 0);
}

#[test]
fn slots_of_a_called_function() {
    for mut stack in stacks() {
        for arguments in 0..=3 {
            for captures in [0, 1, 2, 20] {
                for is_shared in [false, true] {
                    check_slots(&mut stack, arguments, captures, is_shared);
                }
            }
        }
    }
}

/// The 16 slots of a new stack are all used. Pushing the captures without making room for them
/// would overwrite the next block of the heap.
#[test]
fn room_for_captures() {
    for mut stack in stacks() {
        let function = function(&mut stack, &[int(1), int(2), int(3)]);
        stack.push(&[nil(); 14]);
        stack.push(&[function, int(8)]);
        assert_eq!(stack.size(), (16, 16));

        call_value(&mut stack, 1).expect("the function returns");
        assert_eq!(stack.size(), (18, 32));
        assert_eq!(stack.values()[..14], [nil(); 14]);
        assert_eq!(stack.values()[14..], [int(8), int(1), int(2), int(3)]);
        stack.check_freed(&[function], 0);
    }
}

/// These trap before they change anything.
#[test]
fn calls_without_a_function() {
    for mut stack in stacks() {
        assert_eq!(call_value(&mut stack, 0), Err(Trap::UnreachableCodeReached));

        let function = function(&mut stack, &[]);
        let record = stack.objects.record(3, &[]);
        let values = [function, record, int(1)];
        stack.push(&values);
        // With 0 and 1 arguments, the value below them has another type. With 2 the call would
        // be right, and with more there are too few values.
        for arguments in [0, 1, 3, 4, u32::MAX] {
            assert_eq!(
                call_value(&mut stack, arguments),
                Err(Trap::UnreachableCodeReached),
                "{arguments} arguments"
            );
        }
        assert_eq!(stack.values(), values);
        stack.check_freed(&[], 2);
    }
}

#[test]
fn call_of_a_freed_function() {
    let mut stack = ProgramStack::with_exports(EXPORTS, true);
    let function = function(&mut stack, &[]);
    stack.objects.release(function);
    assert_eq!(stack.objects.count(function), FREED);
    stack.push(&[function]);
    assert_eq!(call_value(&mut stack, 0), Err(Trap::UnreachableCodeReached));
}

/// The table is still empty here.
#[test]
fn call_with_an_index_outside_of_the_table() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let function = function(&mut stack, &[]);
        stack.push(&[function]);
        assert_eq!(call_value(&mut stack, 0), Err(Trap::TableOutOfBounds));
    }
}
