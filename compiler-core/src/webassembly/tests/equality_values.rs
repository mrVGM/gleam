// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the runtime helpers for `==` and `!=` with values that hold others, bit arrays and
//! functions. Equality of all other values is tested in `operator_values.rs`.

use wasmtime::{Trap, TypedFunc};

use super::{
    heap::Random,
    objects::{Value, empty_list, float, int, nil, tag},
    program_stack::{ProgramStack, bool},
};
use crate::webassembly::wasm_value::WasmValueType;

const EXPORTS: &str = r#"
(export "eq" (func $rt.eq))
(export "not_eq" (func $rt.not_eq))
"#;

/// A Gleam value in Rust, whose own equality gives the expected results.
#[derive(Debug, Clone, PartialEq)]
enum Model {
    Nil,
    Int(i64),
    Float(f64),
    Bool(bool),
    String(&'static str),
    BitArray(Vec<u8>),
    List(Vec<Model>),
    Tuple(Vec<Model>),
    /// The variant index and the fields.
    Record(u32, Vec<Model>),
}

use Model::{BitArray, Bool, Float, Int, List, Nil, Record, String, Tuple};

/// Builds a value that shares nothing with others, and adds all its objects to `created`.
fn build(stack: &mut ProgramStack, model: &Model, created: &mut Vec<Value>) -> Value {
    let object = match model {
        Nil => return nil(),
        Int(number) => return int(*number),
        Float(number) => return float(*number),
        Bool(value) => return bool(*value),
        String(text) => stack.objects.string(text),
        BitArray(bytes) => stack.objects.bit_array(bytes),
        List(elements) => {
            let mut list = empty_list();
            for element in elements.iter().rev() {
                let element = build(stack, element, created);
                list = stack.objects.cell(element, list);
                created.push(list);
            }
            return list;
        }
        Tuple(fields) => {
            let fields = build_all(stack, fields, created);
            stack.objects.composite(WasmValueType::Tuple, &fields)
        }
        Record(variant, fields) => {
            let fields = build_all(stack, fields, created);
            stack.objects.record(*variant, &fields)
        }
    };
    created.push(object);
    object
}

fn build_all(
    stack: &mut ProgramStack,
    models: &[Model],
    created: &mut Vec<Value>,
) -> Vec<Value> {
    models.iter().map(|model| build(stack, model, created)).collect()
}

/// The values below the operands in `check`. Together with two operands they fill the 16 slots
/// of a new stack, so this also tests that comparing needs no room.
const OLDER_VALUES: [Value; 14] = [(1, 9); 14];

fn full_stacks() -> [ProgramStack; 2] {
    let mut stacks = ProgramStack::both_with_exports(EXPORTS);
    for stack in &mut stacks {
        stack.push(&OLDER_VALUES);
    }
    stacks
}

/// Compares two values in both orders and with both operators. The stack must be one of the
/// `full_stacks`.
fn check(stack: &mut ProgramStack, left: &Model, right: &Model) {
    let is_equal = left == right;
    for (left, right) in [(left, right), (right, left)] {
        for (operator, expected) in [("eq", is_equal), ("not_eq", !is_equal)] {
            let mut created = vec![];
            let operands = [left, right].map(|model| build(stack, model, &mut created));
            for operand in operands {
                stack.objects.retain(operand);
            }
            // The first time, the operands have another reference, as those from variables do.
            // The second time, everything is freed.
            for (freed, live) in [(&[][..], created.len()), (&created, 0)] {
                stack.push(&operands);
                stack.call::<(), ()>(operator, ()).expect("the types can be compared");

                let mut values = OLDER_VALUES.to_vec();
                values.push(bool(expected));
                assert_eq!(stack.values(), values, "{operator} of {left:?} and {right:?}");
                assert_eq!(stack.size(), (15, 16));
                assert_eq!(work_stack_size(stack).0, 0);
                stack.check_freed(freed, live as u32);
                drop_newest(stack);
            }
        }
    }
}

/// The length and the capacity.
fn work_stack_size(stack: &ProgramStack) -> (u32, u32) {
    stack.objects.stack_size(stack.objects.work_stack)
}

fn drop_newest(stack: &mut ProgramStack) {
    stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
}

fn eq(stack: &mut ProgramStack, left: Value, right: Value) -> Result<(), Trap> {
    stack.push(&[left, right]);
    stack.call("eq", ())
}

/// Checks that `==` gives this result and frees exactly these objects, so that none are left.
fn check_eq(
    stack: &mut ProgramStack,
    [left, right]: [Value; 2],
    expected: bool,
    freed: &[Value],
) {
    eq(stack, left, right).expect("the types can be compared");
    assert_eq!(stack.values(), [bool(expected)], "{left:?} and {right:?}");
    stack.check_freed(freed, 0);
    drop_newest(stack);
}

/// All values of a group have the same type, and each one is only equal to itself.
#[test]
fn equality_of_nested_values() {
    let ints = |numbers: &[i64]| List(numbers.iter().copied().map(Int).collect());
    let strings = |texts: &[&'static str]| List(texts.iter().copied().map(String).collect());
    let some = |value| Record(0, vec![value]);
    let none = || Record(1, vec![]);
    let groups = [
        vec![
            ints(&[]),
            ints(&[1]),
            ints(&[1, 2]),
            ints(&[1, 3]),
            ints(&[2, 1]),
            ints(&[1, 2, 3]),
        ],
        // The last two have the same strings, but not in the same lists.
        vec![
            List(vec![]),
            List(vec![strings(&[])]),
            List(vec![strings(&[]), strings(&[])]),
            List(vec![strings(&[""])]),
            List(vec![strings(&["a"]), strings(&["b", "c"])]),
            List(vec![strings(&["a", "b"]), strings(&["c"])]),
        ],
        vec![Tuple(vec![])],
        // Each one differs from the first in one field.
        vec![
            Tuple(vec![Int(1), String("a"), Nil, Bool(true)]),
            Tuple(vec![Int(2), String("a"), Nil, Bool(true)]),
            Tuple(vec![Int(1), String("b"), Nil, Bool(true)]),
            Tuple(vec![Int(1), String("a"), Nil, Bool(false)]),
        ],
        vec![none(), some(none()), some(some(none())), some(some(some(none())))],
        // Variants with the same fields, and without fields.
        vec![
            Record(0, vec![Int(1)]),
            Record(1, vec![Int(1)]),
            Record(2, vec![]),
            Record(3, vec![]),
            Record(4, vec![Int(1), Int(1)]),
            Record(u32::MAX, vec![Int(1), Int(1)]),
        ],
        vec![
            some(Tuple(vec![ints(&[1]), String("a")])),
            some(Tuple(vec![ints(&[1]), String("b")])),
            some(Tuple(vec![ints(&[2]), String("a")])),
            none(),
        ],
        vec![
            BitArray(vec![]),
            BitArray(vec![0]),
            BitArray(vec![1]),
            BitArray(vec![0, 0]),
            BitArray([[7; 100], [8; 100]].concat()),
            BitArray([[7; 100], [9; 100]].concat()),
        ],
    ];

    for mut stack in full_stacks() {
        for group in &groups {
            for (index, left) in group.iter().enumerate() {
                for right in &group[index..] {
                    check(&mut stack, left, right);
                }
            }
        }
    }
}

/// Every pair of these numbers, alone and inside other values. No objects are shared, so a NaN is
/// always different.
#[test]
fn equality_of_floats() {
    let numbers = [0.0, -0.0, 1.5, -1.5, f64::INFINITY, f64::NAN];
    let wrappers: [fn(Model) -> Model; 5] = [
        |number| number,
        |number| List(vec![Float(1.0), number, Float(1.0)]),
        |number| Tuple(vec![Float(1.0), number, Float(1.0)]),
        |number| Record(1, vec![number]),
        |number| List(vec![Tuple(vec![number])]),
    ];
    for mut stack in full_stacks() {
        for wrap in wrappers {
            for (index, left) in numbers.iter().enumerate() {
                for right in &numbers[index..] {
                    check(&mut stack, &wrap(Float(*left)), &wrap(Float(*right)));
                }
            }
        }
    }
}

/// The types of random values.
enum Type {
    Int,
    String,
    BitArray,
    List(Box<Type>),
    Tuple(Vec<Type>),
    /// The types of the fields of each variant.
    Record(Vec<Vec<Type>>),
}

/// A type with at most this many levels of lists, tuples and records.
fn random_type(random: &mut Random, levels: u32) -> Type {
    match random.below(if levels == 0 { 3 } else { 9 }) {
        0 => Type::Int,
        1 => Type::String,
        2 => Type::BitArray,
        3 | 4 => Type::List(Box::new(random_type(random, levels - 1))),
        5 | 6 => Type::Tuple(random_types(random, levels - 1)),
        _ => {
            let variants = 1 + random.below(3);
            Type::Record((0..variants).map(|_| random_types(random, levels - 1)).collect())
        }
    }
}

fn random_types(random: &mut Random, levels: u32) -> Vec<Type> {
    (0..random.below(4)).map(|_| random_type(random, levels)).collect()
}

/// There are only a few different numbers and texts, so that many values are equal.
fn random_value(random: &mut Random, type_: &Type) -> Model {
    match type_ {
        Type::Int => Int(random.below(4).into()),
        Type::String => String(["", "a", "b", "ab"][random.below(4) as usize]),
        Type::BitArray => BitArray(vec![0; random.below(3) as usize]),
        Type::List(type_) => {
            List((0..random.below(4)).map(|_| random_value(random, type_)).collect())
        }
        Type::Tuple(types) => Tuple(random_values_of(random, types)),
        Type::Record(variants) => {
            let variant = random.below(variants.len() as u32);
            Record(variant, random_values_of(random, &variants[variant as usize]))
        }
    }
}

fn random_values_of(random: &mut Random, types: &[Type]) -> Vec<Model> {
    types.iter().map(|type_| random_value(random, type_)).collect()
}

/// A copy of a value of this type, where each part has a chance to be a new random value.
fn change(random: &mut Random, type_: &Type, value: &Model) -> Model {
    if random.below(5) == 0 {
        return random_value(random, type_);
    }
    match (type_, value) {
        (Type::List(type_), List(elements)) => {
            List(elements.iter().map(|element| change(random, type_, element)).collect())
        }
        (Type::Tuple(types), Tuple(fields)) => Tuple(change_all(random, types, fields)),
        (Type::Record(variants), Record(variant, fields)) => {
            Record(*variant, change_all(random, &variants[*variant as usize], fields))
        }
        _ => value.clone(),
    }
}

fn change_all(random: &mut Random, types: &[Type], values: &[Model]) -> Vec<Model> {
    types.iter().zip(values).map(|(type_, value)| change(random, type_, value)).collect()
}

#[test]
fn equality_of_random_values() {
    let mut random = Random::new(1);
    for mut stack in full_stacks() {
        let mut equal = 0;
        for _ in 0..200 {
            let type_ = random_type(&mut random, 4);
            let left = random_value(&mut random, &type_);
            let right = change(&mut random, &type_, &left);
            equal += u32::from(left == right);
            check(&mut stack, &left, &right);
        }
        assert!((50..150).contains(&equal), "{equal} of 200 pairs are equal");
    }
}

/// Bit arrays whose length in bits isn't a multiple of 8.
#[test]
fn equality_of_bit_arrays_with_incomplete_bytes() {
    let mut stack = ProgramStack::with_exports(EXPORTS, false);
    let cases: [((&[u8], u32), (&[u8], u32), bool); 6] = [
        ((&[0b1010_0000], 3), (&[0b1010_0000], 3), true),
        ((&[0b1010_0000], 3), (&[0b1010_0000], 4), false),
        ((&[0b1010_0000], 3), (&[0b1000_0000], 3), false),
        ((&[1, 0b1000_0000], 9), (&[1, 0b1000_0000], 9), true),
        ((&[1, 0b1000_0000], 9), (&[1, 0], 9), false),
        ((&[1, 0], 9), (&[1, 0], 16), false),
    ];
    for (left, right, expected) in cases {
        let operands = [left, right].map(|(bytes, bits)| {
            let object = stack.objects.bit_array(bytes);
            stack.objects.write(object.1 as u32 + 4, &bits.to_le_bytes());
            object
        });
        check_eq(&mut stack, operands, expected, &operands);
    }
}

/// Two anonymous functions with the same code and the same captures are different.
#[test]
fn equality_of_functions() {
    let create = |stack: &mut ProgramStack| {
        stack.objects.composite(WasmValueType::Function, &[int(1)])
    };
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        for (is_same, is_in_tuples) in
            [(true, false), (false, false), (true, true), (false, true)]
        {
            let left = create(&mut stack);
            let mut freed = vec![left];
            let right = if is_same {
                stack.objects.retain(left);
                left
            } else {
                let right = create(&mut stack);
                freed.push(right);
                right
            };

            let mut operands = [left, right];
            if is_in_tuples {
                operands = operands
                    .map(|value| stack.objects.composite(WasmValueType::Tuple, &[value]));
                freed.extend(operands);
            }
            check_eq(&mut stack, operands, is_same, &freed);
        }
    }
}

/// They are equal if the names have the same text, whatever their table indices and the
/// addresses of the names are. A function without a name is different from all others. The names
/// are not freed with the functions.
#[test]
fn equality_of_named_functions() {
    /// The table index and the name.
    type Function = (u32, Option<&'static str>);
    let cases: [(Function, Function, bool); 5] = [
        ((1, Some("a.f")), (2, Some("a.f")), true),
        ((1, Some("a.f")), (2, Some("a.g")), false),
        ((1, Some("a.f")), (1, Some("b.f")), false),
        ((3, Some("a.f")), (3, None), false),
        ((3, None), (3, Some("a.f")), false),
    ];
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        for (left, right, expected) in cases {
            for is_in_tuples in [false, true] {
                let mut names = vec![];
                let mut operands = [left, right].map(|(table_index, name)| {
                    let Some(name) = name else {
                        return stack.objects.composite(WasmValueType::Function, &[]);
                    };
                    let name = stack.objects.string(name);
                    names.push(name);
                    stack.objects.named_function(table_index, name)
                });
                let mut freed = operands.to_vec();
                if is_in_tuples {
                    operands = operands
                        .map(|value| stack.objects.composite(WasmValueType::Tuple, &[value]));
                    freed.extend(operands);
                }

                eq(&mut stack, operands[0], operands[1]).expect("functions can be compared");
                assert_eq!(stack.values(), [bool(expected)], "{left:?} and {right:?}");
                stack.check_freed(&freed, names.len() as u32);
                drop_newest(&mut stack);
                for name in &names {
                    assert_eq!(stack.objects.count(*name), 1);
                    stack.objects.release(*name);
                }
                stack.check_freed(&names, 0);
            }
        }
    }
}

/// An object is equal to itself without being read. Otherwise the NaN in it would make the
/// object different.
#[test]
fn equality_of_the_same_object() {
    let float = float(f64::NAN);
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let string = stack.objects.string("a");
        let tuple = stack.objects.composite(WasmValueType::Tuple, &[string, float]);
        stack.objects.retain(tuple);
        check_eq(&mut stack, [tuple; 2], true, &[tuple, string]);

        // The same element in two lists.
        let string = stack.objects.string("a");
        let tuple = stack.objects.composite(WasmValueType::Tuple, &[string, float]);
        stack.objects.retain(tuple);
        let lists = [(); 2].map(|_| stack.objects.cell(tuple, empty_list()));
        check_eq(&mut stack, lists, true, &[lists[0], lists[1], tuple, string]);
    }
}

/// `[shared, "a", shared]` and `[shared, last, shared]`, with the same object for `shared` and
/// the same last cell. A wrong count would free something too early or not at all.
#[test]
fn equality_of_values_that_share_parts() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        for (last, expected) in [("a", true), ("b", false)] {
            let shared = stack.objects.string("shared");
            let end = stack.objects.cell(shared, empty_list());
            for value in [shared, shared, end] {
                stack.objects.retain(value);
            }
            let mut freed = vec![shared, end];
            let lists = ["a", last].map(|text| {
                let string = stack.objects.string(text);
                let rest = stack.objects.cell(string, end);
                let list = stack.objects.cell(shared, rest);
                freed.extend([string, rest, list]);
                list
            });
            check_eq(&mut stack, lists, expected, &freed);
        }
    }
}

/// The address of the description is at offset 12. Two modules can have the same one in two places.
#[test]
fn equality_of_records_with_descriptions_at_different_addresses() {
    let mut stack = ProgramStack::with_exports(EXPORTS, false);
    let records = [1_000_u32, 2_000].map(|name| {
        let record = stack.objects.record(0, &[int(1)]);
        stack.objects.write(record.1 as u32 + 12, &name.to_le_bytes());
        record
    });
    check_eq(&mut stack, records, true, &records);
}

/// Checks that `==` traps. That can leave pairs on the work stack, which are removed here, so
/// that the stack can be used again.
fn check_eq_traps(stack: &mut ProgramStack, operands: [Value; 2], name: &str) {
    check_eq_traps_with(stack, operands, name, Trap::UnreachableCodeReached);
}

fn check_eq_traps_with(
    stack: &mut ProgramStack,
    [left, right]: [Value; 2],
    name: &str,
    trap: Trap,
) {
    assert_eq!(
        eq(stack, left, right),
        Err(trap),
        "{name}: {left:?} and {right:?}"
    );
    stack.objects.write(stack.objects.work_stack + 4, &0_u32.to_le_bytes());
}

/// Only a bug in the compiler could cause these.
#[test]
fn equality_that_traps() {
    let mut stack = ProgramStack::with_exports(EXPORTS, false);
    let no_such_type = (tag(WasmValueType::Function) + 1, 0);
    for operands in [
        [int(0), nil()],
        [int(0), float(0.0)],
        [int(0), empty_list()],
        [no_such_type, no_such_type],
    ] {
        check_eq_traps(&mut stack, operands, "alone");
        let lists = operands.map(|value| stack.objects.cell(value, empty_list()));
        check_eq_traps(&mut stack, lists, "in a list");
        let tuples =
            operands.map(|value| stack.objects.composite(WasmValueType::Tuple, &[value]));
        check_eq_traps(&mut stack, tuples, "in a tuple");
        let records = operands.map(|value| stack.objects.record(0, &[value]));
        check_eq_traps(&mut stack, records, "in a record");
    }

    for value_type in [WasmValueType::Tuple, WasmValueType::Record] {
        let operands = [&[int(1)][..], &[int(1), int(2)]]
            .map(|fields| stack.objects.composite(value_type, fields));
        check_eq_traps(&mut stack, operands, "different numbers of fields");
    }

    // The two have the same layout.
    let operands = [WasmValueType::Tuple, WasmValueType::Record]
        .map(|value_type| stack.objects.composite(value_type, &[]));
    check_eq_traps(&mut stack, operands, "a tuple and a record");
}

/// The address of the description of a freed function is outside of the memory.
#[test]
fn equality_of_freed_objects() {
    let mut stack = ProgramStack::with_exports(EXPORTS, true);
    let types: [(&str, fn(&mut ProgramStack) -> Value); 5] = [
        ("list", |stack| stack.objects.cell(int(1), empty_list())),
        ("tuple", |stack| stack.objects.composite(WasmValueType::Tuple, &[int(1)])),
        ("record", |stack| stack.objects.record(0, &[int(1)])),
        ("bit array", |stack| stack.objects.bit_array(&[1])),
        ("function", |stack| stack.objects.composite(WasmValueType::Function, &[int(1)])),
    ];
    for (name, create) in types {
        let freed = create(&mut stack);
        stack.objects.release(freed);
        let left = create(&mut stack);
        check_eq_traps(&mut stack, [left, freed], name);
        let right = create(&mut stack);
        let trap = match name {
            "function" => Trap::MemoryOutOfBounds,
            _ => Trap::UnreachableCodeReached,
        };
        check_eq_traps_with(&mut stack, [freed, right], name, trap);
        check_eq_traps(&mut stack, [freed, freed], name);
    }
}

/// Exports a function that builds `[[1], [1], ..., [last]]` with `$length` elements. Building it
/// from Rust would take long.
const LONG_LIST: &str = r#"
(func $test.cell (param $tag i32) (param $data i32) (param $next i32) (result i32)
  (local $cell i32)
  (local.set $cell (call $rt.alloc (i32.const 24)))
  (i32.store (local.get $cell) (i32.const 1))
  (i32.store offset=4 (local.get $cell) (local.get $next))
  (i64.store offset=8 (local.get $cell) (i64.extend_i32_u (local.get $tag)))
  (i64.store offset=16 (local.get $cell) (i64.extend_i32_u (local.get $data)))
  (local.get $cell))

(func (export "long_list") (param $length i32) (param $last i32) (result i32)
  (local $number i32)
  (local $list i32)
  ;; From the last element to the first.
  (local.set $number (local.get $last))
  (loop $next
    (local.set $list
      (call $test.cell
        (global.get $rt.tag_list)
        (call $test.cell (global.get $rt.tag_int) (local.get $number) (i32.const 0))
        (local.get $list)))
    (local.set $number (i32.const 1))
    (local.set $length (i32.sub (local.get $length) (i32.const 1)))
    (br_if $next (local.get $length)))
  (local.get $list))
"#;

/// Each element is compared before the rest of the list, so the work stack doesn't grow. The
/// elements are lists too, because an Int would never be on the work stack.
#[test]
fn equality_of_long_lists() {
    let mut stack = ProgramStack::with_exports(&format!("{EXPORTS}{LONG_LIST}"), false);
    for (last, expected) in [(1, true), (2, false)] {
        let build: TypedFunc<(u32, u32), u32> = stack.objects.heap.function("long_list");
        let lists = [1, last].map(|last| {
            let address = build
                .call(&mut stack.objects.heap.store, (500_000, last))
                .expect("there is enough memory");
            (tag(WasmValueType::List), address.into())
        });
        check_eq(&mut stack, lists, expected, &[]);
        assert_eq!(work_stack_size(&stack), (0, 16));
    }
}

/// Compares values with 5,000 levels, which are equal or differ only in the innermost one, and
/// checks how large the work stack gets. `link` creates a level from a tuple and the level below.
fn check_linked_values(
    work_stack_capacity: u32,
    link: fn(&mut ProgramStack, Value, Value) -> Value,
) {
    let mut stack = ProgramStack::with_exports(EXPORTS, false);
    for (last, expected) in [(1, true), (2, false)] {
        let operands = [1, last].map(|last| {
            let mut value = stack.objects.composite(WasmValueType::Tuple, &[int(last)]);
            for _ in 0..5_000 {
                let tuple = stack.objects.composite(WasmValueType::Tuple, &[int(7)]);
                value = link(&mut stack, tuple, value);
            }
            value
        });
        // Freeing the values needs the work stack too, so it has to wait.
        for operand in operands {
            stack.objects.retain(operand);
        }
        eq(&mut stack, operands[0], operands[1]).expect("the types can be compared");
        assert_eq!(stack.values(), [bool(expected)]);
        assert_eq!(work_stack_size(&stack), (0, work_stack_capacity));
        stack.objects.check();
        drop_newest(&mut stack);

        for operand in operands {
            stack.objects.release(operand);
        }
        stack.objects.sizes.clear();
        stack.check_freed(&[], 0);
    }
}

/// `Cons(first, rest)`: each tuple is compared before the rest, as in a list.
#[test]
fn equality_of_records_linked_by_their_last_field() {
    check_linked_values(16, |stack, tuple, rest| stack.objects.record(0, &[tuple, rest]));
}

/// The tuple of each level waits on the work stack. Its capacity doubles from 16 on, and 8,192
/// is the first that is enough for 5,000 levels.
#[test]
fn equality_of_records_linked_by_their_first_field() {
    check_linked_values(8_192, |stack, tuple, rest| stack.objects.record(0, &[rest, tuple]));
}

/// `[rest, tuple]`: the second cell of each level waits on the work stack.
#[test]
fn equality_of_deeply_nested_lists() {
    check_linked_values(8_192, |stack, tuple, rest| {
        let second = stack.objects.cell(tuple, empty_list());
        stack.objects.cell(rest, second)
    });
}
