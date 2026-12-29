// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the runtime helpers for bit array expressions.

use wasmtime::WasmParams;

use super::{
    heap::Random,
    objects::{Value, float, int},
    program_stack::ProgramStack,
};

const EXPORTS: &str = r#"
(export "int_segment" (func $rt.int_segment))
(export "float_segment" (func $rt.float_segment))
(export "bits_segment" (func $rt.bits_segment))
(export "utf8_segment" (func $rt.utf8_segment))
(export "utf_segment" (func $rt.utf_segment))
(export "join_bit_arrays" (func $rt.join_bit_arrays))
"#;

/// What `$is_little` means for the bits of a number.
const ENDIANNESS: [(i32, fn(i64, u32) -> Vec<bool>); 2] =
    [(0, bits_of), (1, little_endian_bits_of)];

fn new_stack() -> ProgramStack {
    ProgramStack::with_exports(EXPORTS, false)
}

/// Calls a helper, which must release all objects that the test built. Then they aren't in
/// `sizes`, so `check_result` finds one that still exists.
fn call(stack: &mut ProgramStack, helper: &str, params: impl WasmParams) {
    stack.call::<_, ()>(helper, params).expect("the operands are possible");
    stack.objects.sizes.clear();
}

/// The bits as bytes, with 0 for the unused ones of the last byte.
fn to_bytes(bits: &[bool]) -> Vec<u8> {
    bits.chunks(8)
        .map(|byte| byte.iter().zip(0..).map(|(bit, index)| u8::from(*bit) << (7 - index)).sum())
        .collect()
}

/// Checks the only value on the stack, and that nothing else is left. Then drops it.
fn check_result(stack: &mut ProgramStack, expected: &[bool], context: &str) {
    let values = stack.values();
    assert_eq!(values.len(), 1, "{context}");
    let result = stack.objects.add_created_bit_array(values[0]);
    assert_eq!(result, (expected.len() as u32, to_bytes(expected)), "{context}");
    stack.check_freed(&[], 1);
    stack.call::<(), ()>("drop", ()).expect("there is a value");
    stack.check_freed(&values, 0);
}

fn bits_of(number: i64, size: u32) -> Vec<bool> {
    (0..size).rev().map(|index| number >> index.min(63) & 1 == 1).collect()
}

/// With the lowest byte first, only the last byte can have fewer than 8 bits.
fn little_endian_bits_of(number: i64, size: u32) -> Vec<bool> {
    (0..size.div_ceil(8))
        .flat_map(|index| bits_of(number >> (index * 8).min(63), (size - index * 8).min(8)))
        .collect()
}

#[test]
fn int_segments() {
    let mut stack = new_stack();
    for number in [0, 1, -1, -2, 0x0123_4567_89ab_cdef, i64::MIN, i64::MAX] {
        for size in [i64::MIN, -1, 0, 1, 3, 7, 8, 9, 12, 16, 31, 32, 33, 63, 64, 65, 68, 72, 1001] {
            for (is_little, to_bits) in ENDIANNESS {
                stack.push(&[int(number), int(size)]);
                call(&mut stack, "int_segment", is_little);
                let expected = to_bits(number, size.max(0) as u32);
                check_result(&mut stack, &expected, &format!("{number} with {size} bits"));
            }
        }
    }
}

/// The expected bits with 16 are those of `DataView.setFloat16` in JavaScript. For the others,
/// Rust has the same conversion, except for the sign of NaN.
#[test]
fn float_segments() {
    let cases = [
        (0.0, 0),
        (-0.0, 0x8000),
        (1.0, 0x3c00),
        (-1.5, 0xbe00),
        (0.1, 0x2e66),
        // Rounded up to the next exponent.
        (1.99999, 0x4000),
        // In the middle of two numbers, and just above it.
        (1.00048828125, 0x3c00),
        (1.0004882812509095, 0x3c01),
        (1.00146484375, 0x3c02),
        (65519.0, 0x7bff),
        (-65520.0, 0xfc00),
        (1e300, 0x7c00),
        (f64::INFINITY, 0x7c00),
        (f64::NAN, 0x7e00),
        (-f64::NAN, 0x7e00),
        // The smallest number with a full fraction, the smallest one, and half of that.
        (2_f64.powi(-14), 0x0400),
        (2_f64.powi(-24), 1),
        (2_f64.powi(-24) * 1.5, 2),
        (2_f64.powi(-25), 0),
        (5e-324, 0),
    ];
    let mut stack = new_stack();
    for (number, half) in cases {
        let (single, double) = match number.is_nan() {
            true => (0x7fc0_0000, 0x7ff8 << 48),
            false => ((number as f32).to_bits(), number.to_bits() as i64),
        };
        for (size, bits) in [(16, half), (32, single.into()), (64, double)] {
            for (is_little, to_bits) in ENDIANNESS {
                stack.push(&[float(number), int(size.into())]);
                call(&mut stack, "float_segment", is_little);
                let expected = to_bits(bits, size);
                check_result(&mut stack, &expected, &format!("{number} with {size} bits"));
            }
        }
    }
}

#[test]
fn text_segments() {
    let mut stack = new_stack();
    // The first and last characters of each length in UTF-8 and UTF-16.
    let all = "\0\u{7f}\u{80}\u{7ff}\u{800}\u{d7ff}\u{e000}\u{ffff}\u{10000}\u{10ffff}";
    for text in ["", "a", "é", "日", "😀", "a😀b", all] {
        let units_16: Vec<_> = text.encode_utf16().map(i64::from).collect();
        let units_32: Vec<_> = text.chars().map(|unit| u32::from(unit).into()).collect();
        for (size, units) in [(16, units_16), (32, units_32)] {
            for (is_little, to_bits) in ENDIANNESS {
                let string = stack.objects.string(text);
                stack.push(&[string]);
                call(&mut stack, "utf_segment", (i64::from(size), is_little));
                let expected: Vec<_> =
                    units.iter().flat_map(|unit| to_bits(*unit, size)).collect();
                check_result(&mut stack, &expected, &format!("{text:?} with {size} bits"));
            }
        }
        let string = stack.objects.string(text);
        stack.push(&[string]);
        call(&mut stack, "utf8_segment", ());
        let expected: Vec<_> = text.bytes().flat_map(|byte| bits_of(byte.into(), 8)).collect();
        check_result(&mut stack, &expected, &format!("{text:?} in UTF-8"));
    }
}

/// The first bits of random bit arrays, joined.
#[test]
fn slices_and_joins() {
    let mut stack = new_stack();
    let mut random = Random::new(1);
    for count in (0..8).cycle().take(200) {
        let mut expected = vec![];
        for _ in 0..count {
            let bytes: Vec<u8> = (0..random.below(5)).map(|_| random.below(256) as u8).collect();
            let size = random.below(bytes.len() as u32 * 8 + 1);
            let bits = bytes.iter().flat_map(|byte| bits_of((*byte).into(), 8));
            expected.extend(bits.take(size as usize));
            let source = stack.objects.bit_array(&bytes);
            stack.push(&[source, int(size.into())]);
            call(&mut stack, "bits_segment", ());
        }
        call(&mut stack, "join_bit_arrays", count);
        check_result(&mut stack, &expected, &format!("{expected:?}"));
    }
}

#[test]
fn sizes_that_trap() {
    let check = |helper: &str, value: fn(&mut ProgramStack) -> Value, sizes: &[i64]| {
        for size in sizes {
            let mut stack = new_stack();
            let value = value(&mut stack);
            stack.push(&[value, int(*size)]);
            let result: Result<(), _> = match helper {
                "bits_segment" => stack.call(helper, ()),
                _ => stack.call(helper, 0),
            };
            assert!(result.is_err(), "{helper} with {size} bits");
        }
    };
    check("int_segment", |_| int(1), &[1 << 32, i64::MAX]);
    check("float_segment", |_| float(1.0), &[-16, 0, 8, 24, 65, (1 << 32) + 16]);
    check("bits_segment", |stack| stack.objects.bit_array(&[1, 2]), &[-1, 17, 1 << 32]);
}
