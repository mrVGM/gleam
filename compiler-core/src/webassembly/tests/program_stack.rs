// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the runtime helpers that compiled code uses for the program stack, and of the one
//! that creates its strings.

use wasmtime::{Trap, TypedFunc, WasmParams, WasmResults};

use super::objects::{FREED, Objects, Value, int, nil, tag};
use crate::webassembly::wasm_value::WasmValueType;

/// The runtime doesn't export these, because only the tests call them from outside.
const PROGRAM_STACK_EXPORTS: &str = r#"
(export "enter" (func $rt.enter))
(export "push" (func $rt.push))
(export "push_retained" (func $rt.push_retained))
(export "push_object" (func $rt.push_object))
(export "push_copy" (func $rt.push_copy))
(export "drop" (func $rt.drop))
(export "pop_bool" (func $rt.pop_bool))
(export "release_below" (func $rt.release_below))
(export "create_string" (func $rt.create_string))
"#;

/// The program stack, and the objects that a test builds for it. The methods with the names
/// of the helpers only call them.
pub struct ProgramStack {
    pub objects: Objects,
    is_keeping_freed: bool,
}

impl ProgramStack {
    /// `exports` are WAT module fields, which can also be functions that use the stack.
    pub fn with_exports(exports: &str, is_keeping_freed: bool) -> Self {
        let mut objects = Objects::with_exports(&format!("{PROGRAM_STACK_EXPORTS}{exports}"));
        if is_keeping_freed {
            objects.keep_freed();
        }
        Self { objects, is_keeping_freed }
    }

    /// One that reuses the memory of freed objects, and one that keeps it. Only the first
    /// can check the whole heap, and only the second finds every use of a freed object.
    pub fn both_with_exports(exports: &str) -> [Self; 2] {
        [false, true].map(|is_keeping_freed| Self::with_exports(exports, is_keeping_freed))
    }

    fn both() -> [Self; 2] {
        Self::both_with_exports("")
    }

    /// Calls an exported function that can trap.
    pub fn call<Params, Results>(&mut self, name: &str, params: Params) -> Result<Results, Trap>
    where
        Params: WasmParams,
        Results: WasmResults,
    {
        let function: TypedFunc<Params, Results> = self.objects.heap.function(name);
        function
            .call(&mut self.objects.heap.store, params)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    fn enter(&mut self, arguments: u32, space: u32) -> Result<u32, Trap> {
        self.call("enter", (arguments, space))
    }

    fn push_retained(&mut self, value: Value) -> Result<(), Trap> {
        self.call("push_retained", value)
    }

    fn push_object(&mut self, object: Value) -> Result<(), Trap> {
        let (tag, address) = object;
        self.call("push_object", (tag, address as u32))
    }

    fn push_copy(&mut self, start: u32, offset: u32) -> Result<(), Trap> {
        self.call("push_copy", (start, offset))
    }

    fn drop(&mut self) -> Result<(), Trap> {
        self.call("drop", ())
    }

    fn pop_bool(&mut self) -> Result<u32, Trap> {
        self.call("pop_bool", ())
    }

    fn release_below(&mut self, start: u32, offset: u32, count: u32) -> Result<(), Trap> {
        self.call("release_below", (start, offset, count))
    }

    /// Moves the values to the stack. They must fit into the 16 slots of a new one.
    pub fn push(&mut self, values: &[Value]) {
        for value in values {
            self.call::<_, ()>("push", *value).expect("pushing never traps");
        }
    }

    /// Everything on the stack, from the oldest to the newest value.
    pub fn values(&self) -> Vec<Value> {
        let items = self.objects.heap.word(self.objects.program_stack);
        let (length, _) = self.size();
        (0..length).map(|index| self.objects.slot(items + index * 16)).collect()
    }

    /// The length and the capacity.
    pub fn size(&self) -> (u32, u32) {
        self.objects.stack_size(self.objects.program_stack)
    }

    /// Checks that exactly these objects were freed since the last check, and that `live`
    /// others exist.
    pub fn check_freed(&mut self, freed: &[Value], live: u32) {
        if self.is_keeping_freed {
            for object in freed {
                assert_eq!(self.objects.count(*object), FREED);
            }
        } else {
            self.objects.check_freed(freed);
        }
        assert_eq!(self.objects.live(), live);
    }
}

pub fn bool(value: bool) -> Value {
    (tag(WasmValueType::Bool), value.into())
}

#[test]
fn enter_a_function() {
    for mut stack in ProgramStack::both() {
        let values = [int(7), int(8), int(9)];
        stack.push(&values);
        assert_eq!(stack.size(), (3, 16));

        assert_eq!(stack.enter(2, 20), Ok(1));
        assert_eq!(stack.size(), (3, 32));
        assert_eq!(stack.enter(0, 0), Ok(3));
        assert_eq!(stack.size(), (3, 32));
        assert_eq!(stack.values(), values);
        stack.check_freed(&[], 0);
    }
}

#[test]
fn push_a_copy() {
    for mut stack in ProgramStack::both() {
        let [a, b] = ["a", "b"].map(|text| stack.objects.string(text));
        stack.push(&[int(9), a, b]);

        stack.push_copy(1, 0).expect("the slot exists");
        assert_eq!(stack.values(), [int(9), a, b, a]);
        assert_eq!((stack.objects.count(a), stack.objects.count(b)), (2, 1));

        stack.push_copy(1, 1).expect("the slot exists");
        assert_eq!(stack.values(), [int(9), a, b, a, b]);
        assert_eq!((stack.objects.count(a), stack.objects.count(b)), (2, 2));

        stack.push_copy(0, 0).expect("the slot exists");
        assert_eq!(stack.values(), [int(9), a, b, a, b, int(9)]);
        stack.check_freed(&[], 2);
    }
}

#[test]
fn push_a_retained_value() {
    for mut stack in ProgramStack::both() {
        let string = stack.objects.string("abc");

        stack.push_retained(string).expect("the object exists");
        stack.push_retained(int(-9)).expect("an Int has no object");
        assert_eq!(stack.values(), [string, int(-9)]);
        assert_eq!(stack.objects.count(string), 2);
        stack.check_freed(&[], 1);
    }
}

#[test]
fn push_an_object() {
    for mut stack in ProgramStack::both() {
        let string = stack.objects.string("abc");
        stack.push(&[int(9)]);

        stack.push_object(string).expect("the object exists");
        assert_eq!(stack.values(), [int(9), string]);
        assert_eq!(stack.objects.count(string), 2);

        // The reference of the test is left.
        stack.drop().expect("the stack isn't empty");
        assert_eq!(stack.values(), [int(9)]);
        assert_eq!(stack.objects.count(string), 1);
        stack.check_freed(&[], 1);
    }
}

#[test]
fn push_a_freed_object() {
    let mut stack = ProgramStack::with_exports("", true);
    let string = stack.objects.string("abc");
    stack.objects.release(string);
    assert_eq!(stack.push_object(string), Err(Trap::UnreachableCodeReached));
    assert_eq!(stack.values(), []);
}

#[test]
fn drop_a_value() {
    for mut stack in ProgramStack::both() {
        let string = stack.objects.string("abc");
        stack.push(&[string]);
        stack.push_copy(0, 0).expect("the slot exists");
        stack.push(&[int(9)]);

        stack.drop().expect("the stack isn't empty");
        assert_eq!(stack.values(), [string, string]);
        assert_eq!(stack.objects.count(string), 2);

        stack.drop().expect("the stack isn't empty");
        assert_eq!(stack.values(), [string]);
        assert_eq!(stack.objects.count(string), 1);
        stack.check_freed(&[], 1);

        stack.drop().expect("the stack isn't empty");
        assert_eq!(stack.values(), []);
        stack.check_freed(&[string], 0);
    }
}

#[test]
fn pop_a_bool() {
    for mut stack in ProgramStack::both() {
        stack.push(&[int(9), bool(false), bool(true)]);
        assert_eq!(stack.pop_bool(), Ok(1));
        assert_eq!(stack.values(), [int(9), bool(false)]);
        assert_eq!(stack.pop_bool(), Ok(0));
        assert_eq!(stack.values(), [int(9)]);
    }
}

#[test]
fn end_of_a_block() {
    for mut stack in ProgramStack::both() {
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|text| stack.objects.string(text));
        stack.push(&[int(9), a, b]);
        stack.push_copy(1, 0).expect("the slot exists");
        stack.push(&[c, d]);
        assert_eq!(stack.values(), [int(9), a, b, a, c, d]);

        stack.release_below(1, 1, 1).expect("the slots exist");
        assert_eq!(stack.values(), [int(9), a, d]);
        assert_eq!((stack.objects.count(a), stack.objects.count(d)), (1, 1));
        stack.check_freed(&[b, c], 2);
    }
}

#[test]
fn nothing_to_release() {
    for mut stack in ProgramStack::both() {
        let [a, d] = ["a", "d"].map(|text| stack.objects.string(text));
        stack.push(&[int(9), a, d]);

        stack.release_below(1, 0, 2).expect("the slots exist");
        assert_eq!(stack.values(), [int(9), a, d]);
        assert_eq!((stack.objects.count(a), stack.objects.count(d)), (1, 1));
        stack.check_freed(&[], 2);
    }
}

/// The new arguments are longer than the released part, so they move into slots that they
/// are still in.
#[test]
fn tail_call() {
    for mut stack in ProgramStack::both() {
        let [a, d] = ["a", "d"].map(|text| stack.objects.string(text));
        stack.push(&[int(9), a, d, nil()]);

        stack.release_below(1, 0, 2).expect("the slots exist");
        assert_eq!(stack.values(), [int(9), d, nil()]);
        assert_eq!(stack.objects.count(d), 1);
        stack.check_freed(&[a], 1);
    }
}

#[test]
fn tail_call_with_more_arguments() {
    for mut stack in ProgramStack::both() {
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|text| stack.objects.string(text));
        stack.push(&[int(9), a, b, c, d]);

        stack.release_below(1, 0, 3).expect("the slots exist");
        assert_eq!(stack.values(), [int(9), b, c, d]);
        stack.check_freed(&[a], 3);
    }
}

#[test]
fn tail_call_without_arguments() {
    for mut stack in ProgramStack::both() {
        let [a, b] = ["a", "b"].map(|text| stack.objects.string(text));
        stack.push(&[int(9), a, b]);

        stack.release_below(1, 0, 0).expect("the slots exist");
        assert_eq!(stack.values(), [int(9)]);
        stack.check_freed(&[a, b], 0);
    }
}

#[test]
fn release_and_keep_the_same_object() {
    for mut stack in ProgramStack::both() {
        let [a, b] = ["a", "b"].map(|text| stack.objects.string(text));
        stack.push(&[int(9), a, b]);
        stack.push_copy(1, 0).expect("the slot exists");

        stack.release_below(1, 0, 1).expect("the slots exist");
        assert_eq!(stack.values(), [int(9), a]);
        assert_eq!(stack.objects.count(a), 1);
        stack.check_freed(&[b], 1);
    }
}

#[test]
fn slots_that_do_not_exist() {
    for mut stack in ProgramStack::both() {
        assert_eq!(stack.drop(), Err(Trap::UnreachableCodeReached));
        assert_eq!(stack.pop_bool(), Err(Trap::UnreachableCodeReached));
        assert_eq!(stack.push_copy(0, 0), Err(Trap::UnreachableCodeReached));
        assert_eq!(stack.size(), (0, 16));

        let string = stack.objects.string("abc");
        let values = [int(9), string, nil()];
        stack.push(&values);
        assert_eq!(stack.push_copy(1, 2), Err(Trap::UnreachableCodeReached));
        assert_eq!(stack.release_below(1, 0, 3), Err(Trap::UnreachableCodeReached));
        assert_eq!(stack.release_below(1, 2, 1), Err(Trap::UnreachableCodeReached));
        assert_eq!(stack.values(), values);
        assert_eq!(stack.objects.count(string), 1);
        stack.check_freed(&[], 1);
    }
}

#[test]
fn create_strings() {
    let mut stack = ProgramStack::with_exports("", false);
    for length in [0, 1, 5, 1_000] {
        let string: u32 = stack.call("create_string", length).expect("there is enough memory");
        let heap = &stack.objects.heap;
        assert_eq!((heap.word(string), heap.word(string + 4)), (1, length));

        // Filling it must not overwrite the next block.
        stack.objects.write(string + 8, &vec![0xff; length as usize]);
        let _ = stack.objects.sizes.insert(string, 8 + length);
        stack.objects.check();
    }
}

/// The first length is the greatest that `$rt.create_string` allows, but there isn't enough
/// memory for it. With the 8 bytes for the count and the length, the last two would wrap to
/// 0 and 7.
#[test]
fn create_strings_that_are_too_long() {
    let mut stack = ProgramStack::with_exports("", false);
    for length in [0x7fffffec, 0x7fffffed, 0xfffffff8, 0xffffffff_u32] {
        assert_eq!(
            stack.call::<_, u32>("create_string", length),
            Err(Trap::UnreachableCodeReached),
            "{length}"
        );
    }
    stack.objects.check();
}
