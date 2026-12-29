// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the runtime helpers for operators. Rust's own arithmetic gives the expected
//! results.

use wasmtime::Trap;

use super::{
    heap::Random,
    objects::{Value, float, int, nil, tag},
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

/// Like `OPERATORS`, for Floats.
const FLOAT_OPERATORS: [(&str, fn(f64, f64) -> Value); 10] = [
    ("add_float", |left, right| float(left + right)),
    ("sub_float", |left, right| float(left - right)),
    ("mult_float", |left, right| float(left * right)),
    ("div_float", |left, right| float(if right == 0.0 { 0.0 } else { left / right })),
    ("lt_float", |left, right| bool(left < right)),
    ("lt_eq_float", |left, right| bool(left <= right)),
    ("gt_float", |left, right| bool(left > right)),
    ("gt_eq_float", |left, right| bool(left >= right)),
    ("eq", |left, right| bool(left == right)),
    ("not_eq", |left, right| bool(left != right)),
];

/// The values below the operands in the tests with numbers. Together with two operands they
/// fill the 16 slots of a new stack, so this also tests that operators need no room.
const OLDER_VALUES: [Value; 14] = [(1, 9); 14];

fn new_stack() -> ProgramStack {
    stack_with(OPERATORS.map(|(name, _)| name))
}

fn stack_with<const N: usize>(operators: [&str; N]) -> ProgramStack {
    let exports = operators.map(|name| format!("(export \"{name}\" (func $rt.{name}))\n"));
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

/// Every operator on each pair of these numbers. The bits of the results have to be right too,
/// which finds a wrong sign of zero. Only those of a NaN can be anything.
#[test]
fn floats() {
    let mut numbers = vec![f64::NAN];
    for number in [
        0.0,
        // The smallest number above 0.
        5e-324,
        f64::MIN_POSITIVE,
        0.1,
        0.2,
        1.0,
        3.0,
        10.0,
        // From here on, not every whole number is a Float.
        9_007_199_254_740_992.0,
        f64::MAX,
        f64::INFINITY,
    ] {
        numbers.extend([number, -number]);
    }

    let mut stack = stack_with(FLOAT_OPERATORS.map(|(name, _)| name));
    stack.push(&OLDER_VALUES);
    for left in &numbers {
        for right in &numbers {
            for (operator, expected) in FLOAT_OPERATORS {
                stack.push(&[float(*left), float(*right)]);
                run(&mut stack, operator)
                    .unwrap_or_else(|trap| panic!("{operator} of {left:?} and {right:?}: {trap}"));

                let mut values = stack.values();
                let result = values.pop().expect("there is a result");
                let expected = expected(*left, *right);
                assert!(
                    result == expected || (is_nan(result) && is_nan(expected)),
                    "{operator} of {left:?} and {right:?}: {result:?} instead of {expected:?}"
                );
                assert_eq!(values, OLDER_VALUES);
                stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
            }
        }
    }
    stack.check_freed(&[], 0);
}

fn is_nan((value_tag, data): Value) -> bool {
    value_tag == tag(WasmValueType::Float) && f64::from_bits(data).is_nan()
}

/// Equality of Ints and Floats is tested with the other operators on them.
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

/// Both operators alone, once with freed objects reused and once with them kept.
fn stacks_with_equality() -> [ProgramStack; 2] {
    ProgramStack::both_with_exports(
        r#"
(export "eq" (func $rt.eq))
(export "not_eq" (func $rt.not_eq))
"#,
    )
}

#[test]
fn equality_of_strings() {
    let long = "a".repeat(1_000);
    let mut long_with_other_end = long.clone();
    let _ = long_with_other_end.pop();
    long_with_other_end.push('b');

    for mut stack in stacks_with_equality() {
        for (left, right) in [
            ("", ""),
            ("", "a"),
            ("abc", "abc"),
            ("ab", "abc"),
            ("abc", "ab"),
            ("abc", "abd"),
            ("bbc", "abc"),
            ("a\0b", "a\0c"),
            // They look the same.
            ("é", "e\u{301}"),
            (&long, &long),
            (&long, &long_with_other_end),
        ] {
            for (operator, expected) in [("eq", left == right), ("not_eq", left != right)] {
                let operands = [left, right].map(|text| stack.objects.string(text));
                stack.push(&[int(9)]);
                stack.push(&operands);
                run(&mut stack, operator).expect("strings can be compared");
                assert_eq!(
                    stack.values(),
                    [int(9), bool(expected)],
                    "{operator} of {left:?} and {right:?}"
                );
                stack.check_freed(&operands, 0);
                for _ in 0..2 {
                    stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
                }
            }
        }
    }
}

/// The third reference to the string is outside of the stack.
#[test]
fn equality_of_the_same_string() {
    for mut stack in stacks_with_equality() {
        let string = stack.objects.string("abc");
        stack.objects.retain(string);
        stack.objects.retain(string);
        stack.push(&[string, string]);
        run(&mut stack, "eq").expect("strings can be compared");
        assert_eq!(stack.values(), [bool(true)]);
        assert_eq!(stack.objects.count(string), 1);
        stack.check_freed(&[], 1);
    }
}

#[test]
fn equality_of_a_string_and_an_int() {
    for operator in ["eq", "not_eq"] {
        let mut stack = new_stack();
        let string = stack.objects.string("abc");
        stack.push(&[string, int(string.1 as i64)]);
        assert_eq!(run(&mut stack, operator), Err(Trap::UnreachableCodeReached));
    }
}

#[test]
fn equality_of_a_freed_string() {
    for is_left_freed in [true, false] {
        let [_, mut stack] = stacks_with_equality();
        let [freed, string] = ["a", "b"].map(|text| stack.objects.string(text));
        stack.objects.release(freed);
        stack.push(&if is_left_freed { [freed, string] } else { [string, freed] });
        assert_eq!(run(&mut stack, "eq"), Err(Trap::UnreachableCodeReached));
    }
}

/// The data of both operands is the same, so a missing check would give a result.
#[test]
fn equality_of_different_types() {
    for operands in [[int(0), nil()], [int(0), float(0.0)]] {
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
