//! Tests of the runtime helper that prints values.

use wasmtime::Trap;

use super::{
    objects::{Value, empty_list, int, nil, tag},
    program_stack::{ProgramStack, bool},
};
use crate::webassembly::wasm_value::WasmValueType;

fn new_stack() -> ProgramStack {
    ProgramStack::with_exports(r#"(export "echo" (func $rt.echo))"#, false)
}

fn echo(stack: &mut ProgramStack) -> Result<(), Trap> {
    stack.call("echo", ())
}

/// Everything that was printed so far.
fn output(stack: &ProgramStack) -> &str {
    &stack.objects.heap.store.data().output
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

/// The stack is full, so this also tests that `$rt.echo` needs no room on it.
#[test]
fn echo_leaves_the_value() {
    let expected: [(Value, &str); 4] = [
        (int(-42), "-42\n"),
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
fn echo_without_content() {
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
        (empty_list(), "Internal List\n"),
        (list, "Internal List\n"),
        (record, "Internal Record\n"),
        (bit_array, "Internal BitArray\n"),
        (tuple, "Internal Tuple\n"),
        (function, "Internal Function\n"),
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

/// A Float, and a tag that no type has.
#[test]
fn echo_a_type_that_is_not_supported() {
    for tag in [tag(WasmValueType::Float), 10] {
        let mut stack = new_stack();
        stack.push(&[(tag, 0)]);
        assert_eq!(echo(&mut stack), Err(Trap::UnreachableCodeReached));
        assert_eq!(output(&stack), "");
    }
}
