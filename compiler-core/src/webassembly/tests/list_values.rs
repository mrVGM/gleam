//! Tests of the runtime helpers that create lists, and that read parts of them.

use wasmtime::Trap;

use super::{
    objects::{Value, empty_list, int, nil},
    program_stack::{ProgramStack, bool},
};
use crate::webassembly::wasm_value::WasmValueType;

const EXPORTS: &str = r#"
(export "create_list" (func $rt.create_list))
(export "list_is_empty" (func $rt.list_is_empty))
(export "list_first" (func $rt.list_first))
(export "list_rest" (func $rt.list_rest))
"#;

/// For the tests that only need one stack, and don't use freed objects.
fn new_stack() -> ProgramStack {
    ProgramStack::with_exports(EXPORTS, false)
}

fn newest(stack: &ProgramStack) -> Value {
    *stack.values().last().expect("the stack isn't empty")
}

fn drop_newest(stack: &mut ProgramStack) {
    stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
}

fn create_list(stack: &mut ProgramStack, count: u32) -> Result<(), Trap> {
    stack.call("create_list", count)
}

fn list_is_empty(stack: &mut ProgramStack) -> Result<(), Trap> {
    stack.call("list_is_empty", ())
}

fn list_first(stack: &mut ProgramStack) -> Result<(), Trap> {
    stack.call("list_first", ())
}

fn list_rest(stack: &mut ProgramStack) -> Result<(), Trap> {
    stack.call("list_rest", ())
}

/// Creates a list of 4 elements in front of the tail, checks it, and drops it again.
/// `tail_objects` are the cells of the tail and everything in them. No other objects may exist.
fn create_and_drop_list(stack: &mut ProgramStack, tail: Value, tail_objects: &[Value]) {
    let [a, b] = ["a", "b"].map(|text| stack.objects.string(text));
    let elements = [a, int(-1), empty_list(), b];
    stack.push(&[int(9)]);
    stack.push(&elements);
    stack.push(&[tail]);
    create_list(stack, 4).expect("there is enough memory");

    let list = newest(stack);
    assert_eq!(stack.values(), [int(9), list]);
    let mut objects = [&[a, b], tail_objects].concat();
    for object in &objects {
        assert_eq!(stack.objects.count(*object), 1);
    }
    let mut next = list;
    for expected in elements {
        objects.push(next);
        let (element, rest) = stack.objects.add_created_cell(next);
        assert_eq!(element, expected);
        next = rest;
    }
    assert_eq!(next, tail);
    stack.check_freed(&[], objects.len() as u32);

    drop_newest(stack);
    stack.check_freed(&objects, 0);
    assert_eq!(stack.values(), [int(9)]);
    drop_newest(stack);
}

#[test]
fn create_lists() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        create_and_drop_list(&mut stack, empty_list(), &[]);
        let string = stack.objects.string("c");
        let tail = stack.objects.cell(string, empty_list());
        create_and_drop_list(&mut stack, tail, &[tail, string]);
    }
}

#[test]
fn create_list_without_elements() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let cell = stack.objects.cell(int(1), empty_list());
        for tail in [empty_list(), cell] {
            stack.push(&[int(9), tail]);
            create_list(&mut stack, 0).expect("the tail is a list");
            assert_eq!(stack.values(), [int(9), tail]);
            drop_newest(&mut stack);
            drop_newest(&mut stack);
        }
        stack.check_freed(&[cell], 0);
    }
}

/// One element is in the list twice, and the test keeps a reference to the tail.
#[test]
fn create_list_of_shared_values() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let element = stack.objects.string("a");
        stack.objects.retain(element);
        let tail = stack.objects.cell(int(1), empty_list());
        stack.objects.retain(tail);
        stack.push(&[int(9), element, element, tail]);
        create_list(&mut stack, 2).expect("there is enough memory");

        let first = newest(&stack);
        let (_, second) = stack.objects.add_created_cell(first);
        assert_eq!(stack.objects.add_created_cell(second), (element, tail));
        assert_eq!((stack.objects.count(element), stack.objects.count(tail)), (2, 2));

        drop_newest(&mut stack);
        assert_eq!(stack.values(), [int(9)]);
        assert_eq!(stack.objects.count(tail), 1);
        stack.check_freed(&[first, second, element], 1);
    }
}

/// Reads a part of an object when the stack has the only reference to it, and drops the part.
/// Reading must free the objects in `freed`, and dropping those in `kept`. No others may exist.
fn read_last_reference(
    stack: &mut ProgramStack,
    read: impl FnOnce(&mut ProgramStack) -> Result<(), Trap>,
    object: Value,
    part: Value,
    freed: &[Value],
    kept: &[Value],
) {
    stack.push(&[int(9), object]);
    read(stack).expect("the object has this part");
    assert_eq!(stack.values(), [int(9), part]);
    for object in kept {
        assert_eq!(stack.objects.count(*object), 1);
    }
    stack.check_freed(freed, kept.len() as u32);

    drop_newest(stack);
    stack.check_freed(kept, 0);
    drop_newest(stack);
}

/// Reads a part of an object to which the test keeps a reference, as a variable does. Then it
/// releases everything. `objects` are the object and all objects in it. No others may exist.
fn read_shared(
    stack: &mut ProgramStack,
    read: impl FnOnce(&mut ProgramStack) -> Result<(), Trap>,
    object: Value,
    part: Value,
    objects: &[Value],
) {
    stack.objects.retain(object);
    stack.push(&[int(9), object]);
    read(stack).expect("the object has this part");
    assert_eq!(stack.values(), [int(9), part]);
    for object in objects {
        let expected = if *object == part { 2 } else { 1 };
        assert_eq!(stack.objects.count(*object), expected);
    }
    stack.check_freed(&[], objects.len() as u32);

    drop_newest(stack);
    stack.objects.release(object);
    stack.check_freed(objects, 0);
    drop_newest(stack);
}

/// The objects of the list `["a", "b"]`: the list, its first element, the rest, and the second
/// element.
fn list_of_strings(stack: &mut ProgramStack) -> [Value; 4] {
    let [a, b] = ["a", "b"].map(|text| stack.objects.string(text));
    let rest = stack.objects.cell(b, empty_list());
    let list = stack.objects.cell(a, rest);
    [list, a, rest, b]
}

#[test]
fn first_and_rest_of_a_list() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let [list, a, rest, b] = list_of_strings(&mut stack);
        read_last_reference(&mut stack, list_first, list, a, &[list, rest, b], &[a]);
        let [list, a, rest, b] = list_of_strings(&mut stack);
        read_last_reference(&mut stack, list_rest, list, rest, &[list, a], &[rest, b]);
    }
}

#[test]
fn first_and_rest_of_a_list_that_is_still_used() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let objects @ [list, a, _, _] = list_of_strings(&mut stack);
        read_shared(&mut stack, list_first, list, a, &objects);
        let objects @ [list, _, rest, _] = list_of_strings(&mut stack);
        read_shared(&mut stack, list_rest, list, rest, &objects);
    }
}

/// Neither part is an object.
#[test]
fn first_and_rest_of_a_list_with_one_int() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let list = stack.objects.cell(int(-7), empty_list());
        read_last_reference(&mut stack, list_first, list, int(-7), &[list], &[]);
        let list = stack.objects.cell(int(-7), empty_list());
        read_last_reference(&mut stack, list_rest, list, empty_list(), &[list], &[]);
    }
}

/// The first call with the cell leaves it alive, because it has a second reference. The second
/// call frees it.
#[test]
fn empty_and_other_lists() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        stack.push(&[int(9), empty_list()]);
        list_is_empty(&mut stack).expect("it is a list");
        assert_eq!(stack.values(), [int(9), bool(true)]);
        drop_newest(&mut stack);

        let string = stack.objects.string("a");
        let list = stack.objects.cell(string, empty_list());
        stack.objects.retain(list);
        for (freed, live) in [(&[][..], 2), (&[list, string], 0)] {
            stack.push(&[list]);
            list_is_empty(&mut stack).expect("it is a list");
            assert_eq!(stack.values(), [int(9), bool(false)]);
            stack.check_freed(freed, live);
            drop_newest(&mut stack);
        }
    }
}

/// The operands are in the last of the 16 slots of a new stack.
#[test]
fn lists_need_no_room() {
    let mut stack = new_stack();
    stack.push(&[int(9); 14]);
    stack.push(&[int(1), empty_list()]);
    create_list(&mut stack, 1).expect("there is enough memory");
    let list = newest(&stack);
    let _ = stack.objects.add_created_cell(list);
    assert_eq!(stack.size(), (15, 16));

    for (helper, result) in
        [("list_is_empty", bool(false)), ("list_first", int(1)), ("list_rest", empty_list())]
    {
        stack.objects.retain(list);
        stack.push(&[list]);
        stack.call::<_, ()>(helper, ()).expect("the list has one element");
        assert_eq!(newest(&stack), result);
        assert_eq!(stack.size(), (16, 16));
        drop_newest(&mut stack);
    }
    stack.check_freed(&[], 1);
}

/// The Int is the address of the second page, so without a check of the tag it could be read.
#[test]
fn read_lists_that_are_none() {
    for helper in ["list_is_empty", "list_first", "list_rest"] {
        let mut stack = new_stack();
        let trap = Err(Trap::UnreachableCodeReached);
        assert_eq!(stack.call::<_, ()>(helper, ()), trap, "{helper} without a value");

        let string = stack.objects.string("abc");
        let tuple = stack.objects.composite(WasmValueType::Tuple, &[int(1)]);
        for value in [string, tuple, int(65536), nil()] {
            stack.push(&[value]);
            assert_eq!(stack.call::<_, ()>(helper, ()), trap, "{helper} of {value:?}");
        }
    }
}

#[test]
fn first_and_rest_of_an_empty_list() {
    let mut stack = new_stack();
    stack.push(&[empty_list()]);
    assert_eq!(list_first(&mut stack), Err(Trap::UnreachableCodeReached));
    stack.push(&[empty_list()]);
    assert_eq!(list_rest(&mut stack), Err(Trap::UnreachableCodeReached));
}

/// There is no tail, there are too few elements, or the tail isn't a list.
#[test]
fn create_list_without_all_operands() {
    for (values, count) in [
        (&[][..], 0),
        (&[empty_list()], 1),
        (&[empty_list()], u32::MAX),
        (&[int(1), empty_list()], 2),
        (&[int(1), int(2)], 1),
    ] {
        let mut stack = new_stack();
        stack.push(values);
        assert_eq!(
            create_list(&mut stack, count),
            Err(Trap::UnreachableCodeReached),
            "{count} elements from {values:?}"
        );
    }
}

/// Every word of a freed object is 0xffffffff. Which trap this gives depends on which of them is
/// used first.
#[test]
fn read_a_freed_list() {
    for helper in ["list_is_empty", "list_first", "list_rest"] {
        let mut stack = ProgramStack::with_exports(EXPORTS, true);
        let list = stack.objects.cell(int(1), empty_list());
        stack.objects.release(list);
        stack.push(&[list]);
        assert!(stack.call::<_, ()>(helper, ()).is_err(), "{helper}");
    }
}
