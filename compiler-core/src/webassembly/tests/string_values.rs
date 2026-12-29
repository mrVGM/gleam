// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the runtime helpers that join strings and match on their prefixes. Rust's own
//! strings give the expected results.

use wasmtime::Trap;

use super::{
    objects::{Value, int},
    program_stack::{ProgramStack, bool},
};

const EXPORTS: &str = r#"
(export "concatenate" (func $rt.concatenate))
(export "string_starts_with" (func $rt.string_starts_with))
(export "string_after_prefix" (func $rt.string_after_prefix))
"#;

/// For the tests that only need one stack, and don't use freed objects.
fn new_stack() -> ProgramStack {
    ProgramStack::with_exports(EXPORTS, false)
}

/// Some are prefixes of others, or differ from them only in the length or the last byte. Some
/// share only the first bytes of a character, or its first code point.
fn texts() -> Vec<String> {
    let mut texts = [
        "",
        "a",
        "ab",
        "abc",
        "abd",
        "b",
        "a\0",
        "a\0b",
        "\0",
        // They look the same.
        "é",
        "e\u{301}",
        // It starts with the same byte as the first "é".
        "Ã",
        "日本",
        "日",
        "👩",
        "👩\u{200d}💻",
        "\n",
        "\\n",
        "abcdefg",
        "abcdefgh",
    ]
    .map(String::from)
    .to_vec();
    texts.push("a".repeat(1_000));
    texts.push("a".repeat(999) + "b");
    texts
}

/// Every text with every other one, and with itself.
fn pairs_of_texts() -> Vec<(String, String)> {
    let texts = texts();
    texts
        .iter()
        .flat_map(|left| texts.iter().map(|right| (left.clone(), right.clone())))
        .collect()
}

/// The text of the newest value, which must be a String that the runtime just created.
fn created_text(stack: &mut ProgramStack) -> String {
    let string = *stack.values().last().expect("the stack isn't empty");
    stack.objects.add_created_string(string)
}

/// Removes the newest value, a String with a count of 1, and checks that this frees it. `live`
/// other objects must exist.
fn drop_string(stack: &mut ProgramStack, live: u32) {
    let string = *stack.values().last().expect("the stack isn't empty");
    stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
    stack.check_freed(&[string], live);
}

fn concatenate(stack: &mut ProgramStack) -> Result<(), Trap> {
    stack.call("concatenate", ())
}

/// The prefix isn't on the stack. The helper gets its address.
fn string_starts_with(stack: &mut ProgramStack, prefix: Value) -> Result<(), Trap> {
    stack.call("string_starts_with", prefix.1 as u32)
}

fn string_after_prefix(stack: &mut ProgramStack, length: usize) -> Result<(), Trap> {
    stack.call("string_after_prefix", length as u32)
}

#[test]
fn concatenate_texts() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        stack.push(&[int(9)]);
        for (left, right) in pairs_of_texts() {
            let operands = [&left, &right].map(|text| stack.objects.string(text));
            stack.push(&operands);
            concatenate(&mut stack).expect("there is enough memory");
            assert_eq!(created_text(&mut stack), format!("{left}{right}"));
            stack.check_freed(&operands, 1);
            drop_string(&mut stack, 0);
            assert_eq!(stack.values(), [int(9)]);
        }
    }
}

#[test]
fn concatenate_the_same_string() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let string = stack.objects.string("abc");
        stack.objects.retain(string);
        stack.push(&[string, string]);
        concatenate(&mut stack).expect("there is enough memory");
        assert_eq!(created_text(&mut stack), "abcabc");
        assert_eq!(stack.size().0, 1);
        stack.check_freed(&[string], 1);
    }
}

/// The variables of a program keep their own references.
#[test]
fn concatenate_strings_that_are_still_used() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let operands = ["ab", "c"].map(|text| stack.objects.string(text));
        for operand in operands {
            stack.objects.retain(operand);
        }
        stack.push(&operands);
        concatenate(&mut stack).expect("there is enough memory");
        assert_eq!(created_text(&mut stack), "abc");
        assert_eq!(operands.map(|operand| stack.objects.count(operand)), [1, 1]);
        stack.check_freed(&[], 3);
    }
}

/// The operands are in the last two of the 16 slots of a new stack.
#[test]
fn concatenate_needs_no_room() {
    let mut stack = new_stack();
    stack.push(&[int(9); 14]);
    let operands = ["abc"; 2].map(|text| stack.objects.string(text));
    stack.push(&operands);
    concatenate(&mut stack).expect("there is enough memory");
    assert_eq!(created_text(&mut stack), "abcabc");
    assert_eq!(stack.size(), (15, 16));
    stack.check_freed(&operands, 1);
}

/// The strings only say that they are this long, without the memory for it. So it has to trap
/// before it reads them, which would be a `MemoryOutOfBounds`.
#[test]
fn concatenate_to_a_string_that_is_too_long() {
    for lengths in [[0x7fffffec, 1], [0x7fffffec, 0x7fffffec], [0x40000000, 0x40000000_u32]] {
        let mut stack = new_stack();
        let operands = lengths.map(|length| {
            let string = stack.objects.string("");
            stack.objects.write(string.1 as u32 + 4, &length.to_le_bytes());
            string
        });
        stack.push(&operands);
        assert_eq!(
            concatenate(&mut stack),
            Err(Trap::UnreachableCodeReached),
            "{lengths:?}"
        );
    }
}

/// The length of a freed string is 0xffffffff. Which trap this gives depends on the length of
/// the other one.
#[test]
fn concatenate_a_freed_string() {
    for is_left_freed in [true, false] {
        for text in ["", "a", "abcdefgh"] {
            let mut stack = ProgramStack::with_exports(EXPORTS, true);
            let [freed, string] = ["x", text].map(|text| stack.objects.string(text));
            stack.objects.release(freed);
            stack.push(&if is_left_freed { [freed, string] } else { [string, freed] });
            assert!(concatenate(&mut stack).is_err(), "{is_left_freed} {text:?}");
        }
    }
}

#[test]
fn concatenate_without_operands() {
    for texts in [&[][..], &["abc"]] {
        let mut stack = new_stack();
        for text in texts {
            let string = stack.objects.string(text);
            stack.push(&[string]);
        }
        assert_eq!(concatenate(&mut stack), Err(Trap::UnreachableCodeReached), "{texts:?}");
    }
}

/// The first call leaves the string alive, because it has a second reference. The second call
/// frees it.
#[test]
fn string_starts_with_prefix() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        stack.push(&[int(9)]);
        for (text, prefix_text) in pairs_of_texts() {
            let [string, prefix] = [&text, &prefix_text].map(|text| stack.objects.string(text));
            stack.objects.retain(string);
            for (freed, live) in [(&[][..], 2), (&[string], 1)] {
                stack.push(&[string]);
                string_starts_with(&mut stack, prefix).expect("both strings exist");
                assert_eq!(
                    stack.values(),
                    [int(9), bool(text.starts_with(&prefix_text))],
                    "{text:?} starts with {prefix_text:?}"
                );
                assert_eq!(stack.objects.count(prefix), 1);
                stack.check_freed(freed, live);
                if freed.is_empty() {
                    assert_eq!(stack.objects.count(string), 1);
                }
                stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
            }
            stack.objects.release(prefix);
            stack.check_freed(&[prefix], 0);
        }
    }
}

#[test]
fn string_after_its_prefix() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        stack.push(&[int(9)]);
        for (text, prefix) in pairs_of_texts() {
            let Some(rest) = text.strip_prefix(&prefix) else { continue };
            let string = stack.objects.string(&text);
            stack.push(&[string]);
            string_after_prefix(&mut stack, prefix.len()).expect("the string is long enough");
            assert_eq!(created_text(&mut stack), rest, "{text:?} after {prefix:?}");
            stack.check_freed(&[string], 1);
            drop_string(&mut stack, 0);
            assert_eq!(stack.values(), [int(9)]);
        }
    }
}

/// The variable that is matched keeps its own reference.
#[test]
fn string_after_prefix_of_a_string_that_is_still_used() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let string = stack.objects.string("abc");
        stack.objects.retain(string);
        stack.push(&[string]);
        string_after_prefix(&mut stack, 1).expect("the string is long enough");
        assert_eq!(created_text(&mut stack), "bc");
        assert_eq!(stack.objects.count(string), 1);
        stack.check_freed(&[], 2);
    }
}

/// The string is in the last of the 16 slots of a new stack.
#[test]
fn prefixes_need_no_room() {
    let mut stack = new_stack();
    stack.push(&[int(9); 15]);
    let [string, prefix] = ["abc", "a"].map(|text| stack.objects.string(text));
    stack.objects.retain(string);

    stack.push(&[string]);
    string_starts_with(&mut stack, prefix).expect("both strings exist");
    assert_eq!(stack.values().last(), Some(&bool(true)));
    assert_eq!(stack.size(), (16, 16));
    stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");

    stack.push(&[string]);
    string_after_prefix(&mut stack, 1).expect("the string is long enough");
    assert_eq!(created_text(&mut stack), "bc");
    assert_eq!(stack.size(), (16, 16));
    stack.check_freed(&[string], 2);
}

#[test]
fn string_after_prefix_of_a_string_that_is_too_short() {
    let mut stack = new_stack();
    let string = stack.objects.string("ab");
    stack.push(&[string]);
    assert_eq!(string_after_prefix(&mut stack, 3), Err(Trap::UnreachableCodeReached));
}

#[test]
fn prefixes_of_a_freed_string() {
    for text in ["", "a", "abcdefgh"] {
        let new_stack_with_freed_string = || {
            let mut stack = ProgramStack::with_exports(EXPORTS, true);
            let string = stack.objects.string(text);
            stack.objects.release(string);
            stack.push(&[string]);
            stack
        };
        let mut stack = new_stack_with_freed_string();
        let prefix = stack.objects.string("a");
        assert_eq!(string_starts_with(&mut stack, prefix), Err(Trap::UnreachableCodeReached));
        let mut stack = new_stack_with_freed_string();
        assert_eq!(string_after_prefix(&mut stack, 1), Err(Trap::UnreachableCodeReached));
    }
}

#[test]
fn prefixes_without_a_string() {
    let mut stack = new_stack();
    let prefix = stack.objects.string("");
    assert_eq!(string_starts_with(&mut stack, prefix), Err(Trap::UnreachableCodeReached));
    assert_eq!(string_after_prefix(&mut stack, 0), Err(Trap::UnreachableCodeReached));
}
