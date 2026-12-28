//! Tests of the runtime helper that prints values.

use wasmtime::Trap;

use super::{
    objects::{Value, int, nil},
    program_stack::{ProgramStack, bool},
};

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

/// Growing the stack moves its slots behind memory that is all 0. That would be read as Nil
/// without the check for an empty stack.
#[test]
fn echo_nothing() {
    let mut stack = new_stack();
    let _: u32 = stack.call("enter", (0, 20)).expect("there is enough memory");
    assert_eq!(echo(&mut stack), Err(Trap::UnreachableCodeReached));
    assert_eq!(output(&stack), "");
}

#[test]
fn echo_a_type_that_is_not_supported() {
    let mut stack = new_stack();
    let string = stack.objects.string("abc");
    stack.push(&[string]);
    assert_eq!(echo(&mut stack), Err(Trap::UnreachableCodeReached));
    assert_eq!(output(&stack), "");
}
