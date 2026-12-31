// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the runtime helper that prints values.

use wasmtime::Trap;

use super::{
    objects::{Value, empty_list, float, int, nil},
    program_stack::{ProgramStack, bool},
};
use crate::webassembly::{description::Descriptions, wasm_value::WasmValueType};

fn new_stack() -> ProgramStack {
    ProgramStack::with_exports(r#"(export "echo" (func $rt.echo))"#, false)
}

fn echo(stack: &mut ProgramStack) -> Result<(), Trap> {
    stack.call("echo", ())
}

/// Everything that was printed so far.
fn output(stack: &ProgramStack) -> String {
    stack.objects.heap.store.data().output()
}

#[test]
fn echo_ints_of_all_lengths() {
    let mut numbers = vec![0, i64::MIN, i64::MIN + 1, i64::MAX, 1 << 32, -(1 << 32)];
    for exponent in 1..=18 {
        let power = 10_i64.pow(exponent);
        numbers.extend([power - 1, power, 1 - power, -power]);
    }

    let mut stack = new_stack();
    for number in &numbers {
        stack.push(&[int(*number)]);
        echo(&mut stack).expect("an Int can be printed");
        stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
    }
    let expected: String = numbers.iter().map(|number| format!("{number}\n")).collect();
    assert_eq!(output(&stack), expected);
}

/// The fewest digits that are read back as the same number, always with a point. There is an
/// exponent from 1e21 up and below 0.000001. `float_text.rs` tests many more numbers.
#[test]
fn echo_floats() {
    let mut stack = new_stack();
    let mut expected = String::new();
    for (number, text) in [
        (0.0, "0.0"),
        (2.0, "2.0"),
        (100.0, "100.0"),
        (0.1, "0.1"),
        (0.1 + 0.2, "0.30000000000000004"),
        (12.05, "12.05"),
        (99.999999, "99.999999"),
        (0.05, "0.05"),
        (0.000001, "0.000001"),
        (0.0000012345678901234567, "0.0000012345678901234567"),
        (0.000000999999999999999, "9.99999999999999e-7"),
        (1e-7, "1.0e-7"),
        (1.5e-10, "1.5e-10"),
        (5e-324, "5.0e-324"),
        // The last number before all numbers are whole, and those where the distance becomes 2.
        (4_503_599_627_370_495.5, "4503599627370495.5"),
        (9_007_199_254_740_991.0, "9007199254740991.0"),
        (9_007_199_254_740_992.0, "9007199254740992.0"),
        (9_007_199_254_740_994.0, "9007199254740994.0"),
        // The digits end before the point.
        (123_456_789_012_345_680_000.0, "123456789012345680000.0"),
        (1e20, "100000000000000000000.0"),
        (999_999_999_999_999_900_000.0, "999999999999999900000.0"),
        (1e21, "1.0e21"),
        (1.5e21, "1.5e21"),
        (7e23, "7.0e23"),
        (1.23456789e100, "1.23456789e100"),
        (f64::MAX, "1.7976931348623157e308"),
        (f64::INFINITY, "Infinity"),
    ] {
        for (number, sign) in [(number, ""), (-number, "-")] {
            stack.push(&[float(number)]);
            echo(&mut stack).expect("a Float can be printed");
            stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
            expected.push_str(&format!("{sign}{text}\n"));
            // Comparing it here shows which number is wrong.
            assert_eq!(output(&stack), expected);
        }
    }
}

/// The sign of a NaN can differ between machines, so it isn't printed.
#[test]
fn echo_nan() {
    let mut stack = new_stack();
    for sign in [1.0, -1.0] {
        stack.push(&[float(f64::NAN.copysign(sign))]);
        echo(&mut stack).expect("a Float can be printed");
    }
    assert_eq!(output(&stack), "NaN\nNaN\n");
}

/// The stack is full, so this also tests that `$rt.echo` needs no room on it.
#[test]
fn echo_leaves_the_value() {
    let expected: [(Value, &str); 5] = [
        (int(-42), "-42\n"),
        (float(-4.5), "-4.5\n"),
        (bool(true), "True\n"),
        (bool(false), "False\n"),
        (nil(), "Nil\n"),
    ];
    for (value, text) in expected {
        let mut stack = new_stack();
        // The older values must not be printed.
        let mut values = vec![int(9); 15];
        values.push(value);
        stack.push(&values);

        echo(&mut stack).expect("the type can be printed");
        assert_eq!(output(&stack), text);
        assert_eq!(stack.values(), values);
        stack.check_freed(&[], 0);
    }
}

#[test]
fn echo_strings() {
    let mut stack = new_stack();
    let mut expected = String::new();
    for (text, printed) in [
        ("", r#""""#),
        ("abc", r#""abc""#),
        ("a\"b\\c\nd", r#""a\"b\\c\nd""#),
        ("\n\r\t\u{c}", r#""\n\r\t\f""#),
        // A backslash and the letter n.
        ("\\n", r#""\\n""#),
        ("\0\u{b}\u{1f} ~\u{7f}", r#""\u{0000}\u{000B}\u{001F} ~\u{007F}""#),
        ("\u{80}\u{9f}\u{a0}\u{bf}\u{c0}", "\"\\u{0080}\\u{009F}\u{a0}\u{bf}\u{c0}\""),
        ("é ß こ 👩‍💻", "\"é ß こ 👩‍💻\""),
    ] {
        let string = stack.objects.string(text);
        stack.push(&[string]);
        echo(&mut stack).expect("a String can be printed");
        assert_eq!(stack.values(), [string]);
        assert_eq!(stack.objects.count(string), 1);
        stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
        stack.check_freed(&[string], 0);

        expected.push_str(printed);
        expected.push('\n');
        // Comparing it here shows which text is wrong.
        assert_eq!(output(&stack), expected);
    }
}

/// One string with all characters that exist.
#[test]
fn echo_every_character() {
    let text: String = ('\0'..=char::MAX).collect();
    let escaped: String = text
        .chars()
        .map(|character| match character {
            '"' => r#"\""#.into(),
            '\\' => r"\\".into(),
            '\n' => r"\n".into(),
            '\r' => r"\r".into(),
            '\t' => r"\t".into(),
            '\u{c}' => r"\f".into(),
            _ if character.is_control() => format!("\\u{{{:04X}}}", u32::from(character)),
            _ => character.to_string(),
        })
        .collect();

    let mut stack = new_stack();
    let string = stack.objects.string(&text);
    stack.push(&[string]);
    echo(&mut stack).expect("a String can be printed");
    // Not `assert_eq!`, because it would print both texts.
    assert!(output(&stack) == format!("\"{escaped}\"\n"), "a character is printed wrong");
}

/// Growing the stack moves its slots behind memory that is all 0. That would be read as Nil
/// without the check for an empty stack.
#[test]
fn echo_nothing() {
    let mut stack = new_stack();
    let _: u32 = stack.call("enter", (0, 20)).expect("there is enough memory");
    assert_eq!(echo(&mut stack), Err(Trap::UnreachableCodeReached));
    assert_eq!(output(&stack), "");
}

/// Each value is the newest one of a full stack. Neither it nor the String in the list may
/// change.
#[test]
fn echo_objects() {
    let mut stack = new_stack();
    let string = stack.objects.string("a");
    let list = stack.objects.cell(string, empty_list());
    let bit_array = stack.objects.bit_array(b"abc");
    let [record, tuple, function] =
        [WasmValueType::Record, WasmValueType::Tuple, WasmValueType::Function]
            .map(|value_type| stack.objects.composite(value_type, &[int(1)]));
    let objects = [string, list, bit_array, record, tuple, function];

    stack.push(&[int(9); 15]);
    let mut expected = String::new();
    for (value, text) in [
        (empty_list(), "[]\n"),
        (list, "[\"a\"]\n"),
        (record, "(1)\n"),
        (bit_array, "<<97, 98, 99>>\n"),
        (tuple, "#(1)\n"),
        (function, "fn()\n"),
    ] {
        // The test keeps a reference of its own, so dropping the value doesn't free it.
        stack.objects.retain(value);
        stack.push(&[value]);
        echo(&mut stack).expect("the type can be printed");
        expected.push_str(text);
        assert_eq!(output(&stack), expected);
        assert_eq!(stack.values(), [&[int(9); 15][..], &[value]].concat());
        assert_eq!(stack.size(), (16, 16));

        stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
        for object in objects {
            assert_eq!(stack.objects.count(object), 1);
        }
        stack.check_freed(&[], 6);
    }
}

/// Also inside of a list, where a part is already in the buffer.
#[test]
fn echo_a_tag_that_no_type_has() {
    let mut stack = new_stack();
    let list = stack.objects.cell((10, 0), empty_list());
    for value in [(10, 0), list] {
        stack.push(&[value]);
        assert_eq!(echo(&mut stack), Err(Trap::UnreachableCodeReached));
        assert_eq!(output(&stack), "");
    }
}

/// What `echo` prints for a value that the test creates, without the newline.
fn printed(create: impl FnOnce(&mut ProgramStack) -> Value) -> String {
    let mut stack = new_stack();
    let value = create(&mut stack);
    stack.push(&[value]);
    echo(&mut stack).expect("the value can be printed");
    let output = output(&stack);
    output.strip_suffix('\n').expect("a newline comes last").into()
}

#[test]
fn echo_bit_arrays() {
    for (bits, bytes, expected) in [
        (0, &[][..], "<<>>"),
        (8, &[0], "<<0>>"),
        (24, &[1, 255, 16], "<<1, 255, 16>>"),
        (1, &[0b1000_0000], "<<1:size(1)>>"),
        (4, &[0b0011_0000], "<<3:size(4)>>"),
        (7, &[0b1111_1110], "<<127:size(7)>>"),
        (15, &[7, 0b0000_0010], "<<7, 1:size(7)>>"),
        (19, &[1, 2, 0], "<<1, 2, 0:size(3)>>"),
    ] {
        let output = printed(|stack| {
            let bit_array = stack.objects.bit_array(bytes);
            stack.objects.write(bit_array.1 as u32 + 4, &u32::to_le_bytes(bits));
            bit_array
        });
        assert_eq!(output, expected);
    }
}

/// Each kind of value is the first, a middle and the last one, and the inner values end at the
/// same time as the outer ones.
#[test]
fn echo_nested_values() {
    let output = printed(|stack| {
        let objects = &mut stack.objects;
        let string = objects.string("a, [b]");
        let bit_array = objects.bit_array(&[1, 2]);
        let empty_tuple = objects.composite(WasmValueType::Tuple, &[]);
        let last = objects.cell(empty_list(), empty_list());
        let list = objects.cell(empty_list(), last);
        let inner = objects.composite(WasmValueType::Tuple, &[list, bit_array, list]);
        let outer = objects.composite(
            WasmValueType::Tuple,
            &[inner, nil(), bool(true), empty_tuple, float(-0.5), string, inner],
        );
        let end = objects.cell(outer, empty_list());
        objects.cell(empty_tuple, end)
    });
    let inner = "#([[], []], <<1, 2>>, [[], []])";
    assert_eq!(output, format!(r##"[#(), #({inner}, Nil, True, #(), -0.5, "a, [b]", {inner})]"##));
}

#[test]
fn echo_records() {
    let long = "l".repeat(5000);
    let output = printed(|stack| {
        let mut descriptions = Descriptions::default();
        let mut variant = |name: &str, labels: &[Option<&str>]| {
            let labels: Vec<_> = labels.iter().map(|label| label.map(String::from)).collect();
            descriptions.variant(name, &labels)
        };
        let empty = variant("Empty", &[]);
        let one = variant("One", &[None]);
        let mixed = variant("Mixed", &[None, Some("b"), Some("name_2")]);
        let large = variant("Large", &[Some(&long)]);
        assert_eq!(variant("One", &[None]), one);

        let bytes: Vec<_> = descriptions.bytes().collect();
        assert_eq!(bytes.len() as u32, descriptions.size());
        // Another part of the first page that nothing uses.
        let block = 20_000;
        stack.objects.write(block, &bytes);

        let objects = &mut stack.objects;
        let empty = objects.described_record(block + empty, &[]);
        let one = objects.described_record(block + one, &[empty]);
        let list = objects.cell(one, empty_list());
        let mixed = objects.described_record(block + mixed, &[int(1), list, empty]);
        objects.described_record(block + large, &[mixed])
    });
    assert_eq!(output, format!("Large({long}: Mixed(1, b: [One(Empty)], name_2: Empty))"));
}

/// The letters start again after `z`.
#[test]
fn echo_functions() {
    for (arguments, expected) in [(0, "fn()"), (1, "fn(a)"), (3, "fn(a, b, c)")] {
        assert_eq!(printed(|stack| described_function(stack, arguments)), expected);
    }
    let output = printed(|stack| described_function(stack, 54));
    assert!(output.starts_with("fn(a, b, c, d, "), "{output}");
    assert!(output.contains(", y, z, a1, b1, "), "{output}");
    assert!(output.ends_with(", y1, z1, a2, b2)"), "{output}");
}

fn described_function(stack: &mut ProgramStack, arguments: u32) -> Value {
    // A part of the first page that nothing uses.
    stack.objects.write(20_000, &arguments.to_le_bytes());
    let function = stack.objects.composite(WasmValueType::Function, &[int(7)]);
    stack.objects.write(function.1 as u32 + 12, &20_000_u32.to_le_bytes());
    function
}

/// The buffer is written many times in between.
#[test]
fn echo_a_long_list() {
    const LENGTH: i64 = 1_000_000;
    let numbers: Vec<_> = (0..LENGTH).map(|number| number.to_string()).collect();
    let output = printed(|stack| {
        (0..LENGTH).rev().fold(empty_list(), |list, number| stack.objects.cell(int(number), list))
    });
    // Not `assert_eq!`, because it would print both texts.
    assert!(output == format!("[{}]", numbers.join(", ")), "an element is printed wrong");
}

/// Recursion would overflow the stack of wasm.
#[test]
fn echo_deeply_nested_values() {
    const LEVELS: usize = 100_000;
    let output = printed(|stack| {
        (0..LEVELS).fold(int(5), |value, _| {
            let tuple = stack.objects.composite(WasmValueType::Tuple, &[value, nil()]);
            let record = stack.objects.composite(WasmValueType::Record, &[tuple]);
            stack.objects.cell(record, empty_list())
        })
    });
    let expected = format!("{}5{}", "[(#(".repeat(LEVELS), ", Nil))]".repeat(LEVELS));
    assert!(output == expected, "a level is printed wrong");
}
