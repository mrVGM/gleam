//! Tests of the runtime helpers for operators. Rust's own arithmetic gives the expected
//! results.

use wasmtime::Trap;

use super::{
    heap::Random,
    objects::{Value, int, nil, tag},
    program_stack::{ProgramStack, bool},
};
use crate::webassembly::wasm_value::WasmValueType;

/// The helpers without `$rt.`, and what each one gives for a left and a right Int.
const OPERATORS: [(&str, fn(i64, i64) -> Value); 11] = [
    ("add_int", |left, right| int(left.wrapping_add(right))),
    ("sub_int", |left, right| int(left.wrapping_sub(right))),
    ("mult_int", |left, right| int(left.wrapping_mul(right))),
    ("div_int", |left, right| int(if right == 0 { 0 } else { left.wrapping_div(right) })),
    ("remainder_int", |left, right| int(if right == 0 { 0 } else { left.wrapping_rem(right) })),
    ("lt_int", |left, right| bool(left < right)),
    ("lt_eq_int", |left, right| bool(left <= right)),
    ("gt_int", |left, right| bool(left > right)),
    ("gt_eq_int", |left, right| bool(left >= right)),
    ("eq", |left, right| bool(left == right)),
    ("not_eq", |left, right| bool(left != right)),
];

/// The values below the operands in the tests with numbers. Together with two operands they
/// fill the 16 slots of a new stack, so this also tests that operators need no room.
const OLDER_VALUES: [Value; 14] = [(1, 9); 14];

fn new_stack() -> ProgramStack {
    let exports = OPERATORS.map(|(name, _)| format!("(export \"{name}\" (func $rt.{name}))\n"));
    ProgramStack::with_exports(&exports.concat(), false)
}

fn run(stack: &mut ProgramStack, operator: &str) -> Result<(), Trap> {
    stack.call(operator, ())
}

/// Runs every operator on each pair of a left and a right operand. All of them use the same
/// stack, because compiling the runtime for each pair would be slow.
fn check_numbers(pairs: impl IntoIterator<Item = (i64, i64)>) {
    let mut stack = new_stack();
    stack.push(&OLDER_VALUES);
    for (left, right) in pairs {
        for (operator, expected) in OPERATORS {
            stack.push(&[int(left), int(right)]);
            run(&mut stack, operator)
                .unwrap_or_else(|trap| panic!("{operator} of {left} and {right}: {trap}"));

            let mut values = OLDER_VALUES.to_vec();
            values.push(expected(left, right));
            assert_eq!(stack.values(), values, "{operator} of {left} and {right}");
            stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
        }
    }
    stack.check_freed(&[], 0);
}

#[test]
fn edge_values() {
    let mut numbers = vec![i64::MIN, i64::MIN + 1, i64::MAX, i64::MAX - 1, 0];
    // The last one is the smallest number whose square doesn't fit.
    for number in [1, 2, 3, 7, 10, 1 << 31, 1 << 32, (1 << 32) + 1, 3_037_000_500] {
        numbers.extend([number, -number]);
    }
    check_numbers(
        numbers
            .iter()
            .flat_map(|left| numbers.iter().map(|right| (*left, *right))),
    );
}

#[test]
fn random_numbers() {
    let mut random = Random::new(1);
    let mut number = || {
        let [high, low] = [(); 2].map(|_| i64::from(random.below(u32::MAX)));
        // Without the second shift, nearly all numbers would be very large.
        (high << 32 | low) >> random.below(64)
    };
    let pairs: Vec<_> = (0..2_000).map(|_| (number(), number())).collect();
    check_numbers(pairs);
}

/// Equality of Ints is tested with the other operators on them.
#[test]
fn equality_of_values_in_place() {
    let mut stack = new_stack();
    for (left, right, is_equal) in [
        (nil(), nil(), true),
        (bool(false), bool(false), true),
        (bool(false), bool(true), false),
        (bool(true), bool(false), false),
        (bool(true), bool(true), true),
    ] {
        for (operator, expected) in [("eq", is_equal), ("not_eq", !is_equal)] {
            stack.push(&[left, right]);
            run(&mut stack, operator).expect("the type can be compared");
            assert_eq!(stack.values(), [bool(expected)], "{operator} of {left:?} and {right:?}");
            stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
        }
    }
    stack.check_freed(&[], 0);
}

/// The data of both operands is the same, so a missing check would give a result.
#[test]
fn equality_that_is_not_supported() {
    let same_type = [
        WasmValueType::Float,
        WasmValueType::String,
        WasmValueType::BitArray,
        WasmValueType::List,
        WasmValueType::Tuple,
        WasmValueType::Record,
        WasmValueType::Function,
    ]
    .map(|value_type| [(tag(value_type), 0); 2]);
    let different_types = [int(0), nil()];

    for operands in same_type.into_iter().chain([different_types]) {
        for operator in ["eq", "not_eq"] {
            let mut stack = new_stack();
            stack.push(&operands);
            assert_eq!(
                run(&mut stack, operator),
                Err(Trap::UnreachableCodeReached),
                "{operator} of {operands:?}"
            );
        }
    }
}

#[test]
fn missing_operands() {
    for (operator, _) in OPERATORS {
        for values in [&[][..], &[int(1)]] {
            let mut stack = new_stack();
            stack.push(values);
            assert_eq!(run(&mut stack, operator), Err(Trap::UnreachableCodeReached), "{operator}");
        }
    }
}
