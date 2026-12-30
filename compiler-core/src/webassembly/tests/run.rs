// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use wasmtime::Trap;

use crate::webassembly::tests::{
    Run, assert_run, call, host::Program, run_code, run_gleam, run_wat,
};

#[test]
fn prints_and_makes_tail_calls() {
    let run = run_wat(
        r#"
(module
  (import "wasi_snapshot_preview1" "fd_write"
    (func $fd_write (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (func $print (param $text i32) (param $length i32)
    (i32.store (i32.const 100) (local.get $text))
    (i32.store (i32.const 104) (local.get $length))
    (if (call $fd_write (i32.const 2) (i32.const 100) (i32.const 1) (i32.const 108))
      (then (unreachable))))
  (data (i32.const 0) "start\ndone\n")
  (global $steps (mut i32) (i32.const 1000000))
  (func $loop
    (if (i32.eqz (global.get $steps))
      (then
        (call $print (i32.const 6) (i32.const 5))
        (return)))
    (global.set $steps (i32.sub (global.get $steps) (i32.const 1)))
    (return_call $loop))
  (func (export "_start")
    (call $print (i32.const 0) (i32.const 6))
    (call $loop)))
"#,
    );
    assert_eq!(run, Run { output: "start\ndone\n".into(), trap: None });
}

#[test]
fn reports_a_trap_and_what_was_printed_before_it() {
    let run = run_wat(
        r#"
(module
  (import "wasi_snapshot_preview1" "fd_write"
    (func $fd_write (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (func $print (param $text i32) (param $length i32)
    (i32.store (i32.const 100) (local.get $text))
    (i32.store (i32.const 104) (local.get $length))
    (if (call $fd_write (i32.const 2) (i32.const 100) (i32.const 1) (i32.const 108))
      (then (unreachable))))
  (data (i32.const 0) "before\nafter\n")
  (func (export "_start")
    (call $print (i32.const 0) (i32.const 7))
    (unreachable)
    (call $print (i32.const 7) (i32.const 6))))
"#,
    );
    assert_eq!(run.output, "before\n");
    assert_eq!(run.trap, Some(Trap::UnreachableCodeReached));
}

#[test]
fn stops_an_endless_loop() {
    let program = Program::new(r#"(module (func (export "_start") (loop $again (br $again))))"#);
    let (mut store, instance) = program.start_with_time_limit(1);
    assert_eq!(call(&mut store, &instance, "_start"), Err(Trap::Interrupt));
}

#[test]
fn echo_ints() {
    assert_run!(
        "
pub fn main() {
  echo 0
  echo 7
  echo 10
  echo 1_000_000
  echo -1
  echo -120
  echo 9_223_372_036_854_775_807
  echo -9_223_372_036_854_775_808
}
",
        "0\n7\n10\n1000000\n-1\n-120\n9223372036854775807\n-9223372036854775808\n"
    );
}

#[test]
fn echo_bools_and_nil() {
    assert_run!(
        "
pub fn main() {
  echo True
  echo False
  echo Nil
}
",
        "True\nFalse\nNil\n"
    );
}

/// The last one has a character that changes the direction of the text, which wasmtime doesn't
/// allow in WAT.
#[test]
fn echo_strings() {
    assert_run!(
        r#"
pub fn main() {
  echo "Hello, Joe!"
  echo ""
  echo "a\\n b\n c\t d\r e\f f\u{0} (g) \"h\""
  echo "multi
  line"
  echo "\u{1F600} é \u{A0}"
  echo echo "twice"
  echo "a\u{202E}b"
  "last"
}
"#,
        r#""Hello, Joe!"
""
"a\\n b\n c\t d\r e\f f\u{0000} (g) \"h\""
"multi\n  line"
"#
        .to_owned()
            + "\"\u{1F600} é \u{A0}\"\n\"twice\"\n\"twice\"\n\"a\u{202E}b\"\n"
    );
}

/// For now, these types have a fixed text. `echo` still results in the whole value.
#[test]
fn echo_without_content() {
    assert_run!(
        r#"
pub type T {
  A
  B(Int)
}

pub fn main() {
  let list = echo ["a" <> "b", "c"]
  echo []
  let tuple = echo #(list, 1)
  echo #()
  let assert [first, ..] = tuple.0
  echo first
  echo B(1)
  echo A
  echo Ok(list)
}
"#,
        r#"Internal List
Internal List
Internal Tuple
Internal Tuple
"ab"
Internal Record
Internal Record
Internal Record
"#
    );
}

#[test]
fn echo_results_in_its_value() {
    assert_run!(
        "
pub fn main() {
  echo echo 1
  2
  echo True
}
",
        "1\n1\nTrue\n"
    );
}

#[test]
fn int_arithmetic() {
    assert_run!(
        "
pub fn main() {
  echo 1 + 2
  echo 1 - 2 * 3 - 4
  echo -7 / 2
  echo -7 % 2
  echo 7 / 0
  echo 7 % 0
  echo - 5
}
",
        "3\n-9\n-3\n-1\n0\n0\n-5\n"
    );
}

#[test]
fn int_arithmetic_wraps() {
    assert_run!(
        "
pub fn main() {
  echo 9_223_372_036_854_775_807 + 1
  echo -9_223_372_036_854_775_808 / -1
  echo - -9_223_372_036_854_775_808
}
",
        "-9223372036854775808\n-9223372036854775808\n-9223372036854775808\n"
    );
}

#[test]
fn int_comparisons() {
    assert_run!(
        "
pub fn main() {
  echo 1 < 2
  echo 2 <= 1
  echo 1 > 2
  echo 2 >= 2
}
",
        "True\nFalse\nFalse\nTrue\n"
    );
}

#[test]
fn equality_and_negation() {
    assert_run!(
        "
pub fn main() {
  echo 1 == 1
  echo 1 != 1
  echo True == False
  echo Nil == Nil
  echo !True
  echo !False
}
",
        "True\nFalse\nFalse\nTrue\nFalse\nTrue\n"
    );
}

/// The strings come from literals, variables, arguments and patterns. The last call compares
/// different strings 100,000 times and swaps them each time.
#[test]
fn equality_of_strings() {
    assert_run!(
        r#"
pub fn main() {
  let a = "a"
  let b = { let c = a c }
  echo a == b
  echo a != "a"
  echo a == "b"
  echo pick("two", a, "c")
  echo pick("a\u{0}b", a, "c")
  echo pick("a", a, "c")
  echo pick("", a, "c")
  repeat(100_000, "x", "y")
}

fn pick(x: String, a: String, b: String) {
  case x {
    "two" -> a
    "a\u{0}b" as y -> y
    "a" | "b" -> b
    _ -> "other"
  }
}

fn repeat(n, a: String, b: String) {
  case n, a == b {
    0, _ -> echo a
    _, True -> echo "never"
    _, _ -> repeat(n - 1, b, a)
  }
}
"#,
        r#"True
False
False
"a"
"a\u{0000}b"
"c"
"other"
"x"
"#
    );
}

/// The operands are literals, variables, blocks that print, and results of other `<>`. The
/// two at the end aren't printed, so one is dropped and the other is the result of `main`.
#[test]
fn concatenation() {
    assert_run!(
        r#"
pub fn main() {
  let a = "one"
  echo a <> " " <> "two"
  echo "" <> ""
  echo a <> ""
  echo "" <> a
  echo a <> a
  echo "é" <> "\u{0}\n" <> "👩" <> "\u{200D}💻"
  echo { echo "x" } <> { echo "y" }
  echo { a <> "!" } == "one!"
  echo case "one" <> "two" { "onetwo" -> 1 _ -> 2 }
  echo a
  a <> "unused"
  a <> "result"
}
"#,
        "\"one two\"
\"\"
\"one\"
\"one\"
\"oneone\"
\"é\\u{0000}\\n👩\u{200D}💻\"
\"x\"
\"y\"
\"xy\"
True
1
\"one\"
"
    );
}

/// The prefixes have escapes, characters of several bytes, and an emoji that starts with another
/// one. The end of `main` matches with `let assert`, and then reads the matched variable again.
// After the check of the longer prefix, the shorter one is known to match, so the rest is only
// sliced from the string.
#[test]
fn string_prefix_that_is_known_to_match() {
    assert_run!(
        r#"
fn rest(string, use_longer) {
  case string {
    "a\nb" <> rest if use_longer -> rest
    "a\n" <> rest -> rest
    _ -> "none"
  }
}

pub fn main() {
  echo rest("a\nbcd", True)
  echo rest("a\nbcd", False)
  echo rest("a\nx", False)
  echo rest("b", False)
}
"#,
        "\"cd\"\n\"bcd\"\n\"x\"\n\"none\"\n"
    );
}

#[test]
fn string_prefixes() {
    assert_run!(
        r#"
pub fn main() {
  echo f("Hello, Joe")
  echo f("Hello, ")
  echo f("Hello,")
  echo f("")
  echo f("é: 日本")
  echo f("e\u{301}: no")
  echo f("👩\u{200D}💻👩")
  echo f("👩!")
  echo f("\u{0}\u{0}")
  echo f("\u{0}a")
  echo f("a\n\"\\b")
  echo f("a\\n")
  echo f("ab1")
  echo f("abc1")
  echo f("abcd")
  echo f("x1")
  echo f("y2")
  echo f("z3")
  let assert "ab" <> rest = "abcd"
  echo rest
  let assert "" <> all = rest
  echo all
  echo rest
}

fn f(x: String) -> String {
  case x {
    "Hello, " <> name -> name
    "é: " <> rest -> rest
    "👩\u{200D}💻" <> rest -> "coder " <> rest
    "👩" <> rest -> "woman " <> rest
    "\u{0}\u{0}" <> _ -> "zeros " <> x
    "\u{0}" <> rest -> "zero " <> rest
    "a\n\"\\" <> rest -> "escapes " <> rest
    "a\\n" <> rest -> "backslash " <> rest
    "abcd" -> "whole"
    "ab" <> rest if rest == "1" -> "guard " <> rest
    "abc" <> rest -> "abc " <> rest
    "x" as letter <> rest | "y" as letter <> rest -> rest <> letter
    "" -> "empty"
    other -> "other " <> other
  }
}
"#,
        "\"Joe\"
\"\"
\"other Hello,\"
\"empty\"
\"日本\"
\"other e\u{301}: no\"
\"coder 👩\"
\"woman !\"
\"zeros \\u{0000}\\u{0000}\"
\"zero a\"
\"escapes b\"
\"backslash \"
\"guard 1\"
\"abc 1\"
\"whole\"
\"1x\"
\"2y\"
\"other z3\"
\"cd\"
\"cd\"
\"cd\"
"
    );
}

/// The first two loops build a text of 10,000 bytes and take it apart, and the last one makes
/// 200,000 short strings. A string that a step doesn't release is a leaked block. The run that
/// keeps freed objects needs the memory for all strings of the first two loops, about 50 MB, so
/// they can't be much longer.
#[test]
fn strings_in_loops() {
    assert_run!(
        r#"
pub fn main() {
  let text = build(5000, "")
  echo count(text, 0)
  echo repeat(100_000, "ab")
}

fn build(n, text) {
  case n {
    0 -> text
    _ -> build(n - 1, text <> "é")
  }
}

fn count(text, total) {
  case text {
    "é" <> rest -> count(rest, total + 1)
    "" -> total
    _ -> -1
  }
}

fn repeat(n, text: String) {
  case n, text {
    0, _ -> text
    _, "a" <> rest -> repeat(n - 1, rest <> "a")
    _, "b" <> rest -> repeat(n - 1, rest <> "b")
    _, _ -> "never"
  }
}
"#,
        "5000\n\"ab\"\n"
    );
}

/// Each literal has a data segment, a global and an object of its own.
#[test]
fn many_literals() {
    let echoes: String = (0..2_000).map(|n| format!("  echo \"text {n}\"\n")).collect();
    let output: String = (0..2_000).map(|n| format!("\"text {n}\"\n")).collect();
    assert_run!(&format!("pub fn main() {{\n{echoes}}}"), output);
}

/// It has 100,000 lines, so `echo` prints as many parts and escapes.
#[test]
fn long_literal() {
    let text = r"long é\n".repeat(100_000);
    let src = format!(
        r#"
pub fn main() {{
  let text = "{text}"
  echo text
  echo text == "{text}"
}}
"#
    );
    let run = run_gleam(&src);
    assert_eq!(run.trap, None);
    // Not `assert_eq!`, because it would print both texts.
    assert!(run.output == format!("\"{text}\"\nTrue\n"), "the text is printed wrong");
}

/// The `echo` in the operand prints first.
#[test]
fn echo_in_an_operand() {
    assert_run!(
        "
pub fn main() {
  echo 1 - echo 2
}
",
        "2\n-1\n"
    );
}

/// The operands print, so the output shows their order.
#[test]
fn operands_run_in_order() {
    assert_run!(
        "
pub fn main() {
  echo { echo 1 } - { echo 2 }
  echo { echo 1 } * { echo 2 } - { { echo 3 } + { echo 4 } }
}
",
        "1\n2\n-1\n1\n2\n3\n4\n-5\n"
    );
}

#[test]
fn variables() {
    assert_run!(
        "
pub fn main() {
  let x = 5
  let y = x + 1
  let x = x * y
  echo x
  echo y
  let _ = echo 7
  let z as w = y
  echo z + w
}
",
        "30\n6\n7\n12\n"
    );
}

#[test]
fn main_ending_with_let() {
    assert_run!(
        "
pub fn main() {
  let x = echo 1
  let y = echo x + 1
}
",
        "1\n2\n"
    );
}

/// The third `echo` has a block with variables between two operands. If they weren't released at
/// the end of the block, the operator after it would use one of them.
#[test]
fn blocks() {
    assert_run!(
        "
pub fn main() {
  let x = 5
  let y = {
    let x = x + 1
    let z = x * 2
    z - 1
  }
  echo x
  echo y
  echo 100 - { let a = 1 let b = 2 a + b } - x
  echo { let a = 3 }
  { let a = 4 a }
  echo x
}
",
        "5\n11\n92\n3\n5\n"
    );
}

#[test]
fn pipeline_with_echo() {
    assert_run!(
        "
pub fn main() {
  1 |> echo |> echo
}
",
        "1\n1\n"
    );
}

/// The right operand only runs, and prints, when the left one doesn't decide the result.
#[test]
fn logical_operators() {
    assert_run!(
        "
pub fn main() {
  echo { echo True } && { echo False }
  echo { echo False } && { echo True }
  echo { echo True } || { echo False }
  echo { echo False } || { echo True }
}
",
        "True\nFalse\nFalse\nFalse\nFalse\nTrue\nTrue\nFalse\nTrue\nTrue\n"
    );
}

#[test]
fn case_on_int() {
    assert_run!(
        "
pub fn main() {
  let x = 2
  echo case x {
    0 -> 10
    1 | 2 -> 20
    _ -> 30
  }
  echo case x + 1 {
    0 -> 10
    y -> case y * 2 {
      6 -> x + y
      x -> x
    }
  }
  echo case x, x + 1 {
    2, 2 -> 1
    _, 3 as z -> z * 100
    _, _ -> 3
  }
  echo x
}
",
        "20\n5\n300\n2\n"
    );
}

#[test]
fn case_on_bool_and_nil() {
    assert_run!(
        "
pub fn main() {
  let x = 1 < 2
  echo case x {
    True -> 1
    False -> 2
  }
  echo case !x {
    True -> 1
    _ -> 2
  }
  echo case echo Nil {
    Nil -> 3
  }
}
",
        "1\n2\nNil\n3\n"
    );
}

#[test]
fn guards() {
    assert_run!(
        "
pub fn main() {
  let limit = 3
  echo case limit + 1 {
    x if x < limit -> 1
    4 if limit == 0 -> 2
    x if x > limit && { x == 5 || !{ x == 6 } } -> x * 10
    _ -> 4
  }
}
",
        "40\n"
    );
}

/// Each value of `one` goes into a branch that returns, next to others that don't. The code
/// after them still uses the right slots.
#[test]
fn branches_that_panic() {
    assert_run!(
        "
pub fn main() {
  let one = 1
  let x = case one {
    1 -> 2
    _ -> panic
  }
  let y = case one {
    2 -> panic
    _ -> 3
  }
  let z = 100 - case one {
    0 -> {
      let a = 5
      todo
    }
    1 -> {
      let b = x
      b + y
    }
    _ -> panic
  }
  assert z == 95
  let assert 95 as w = z
  echo x + y + w
  echo { echo False } && panic
}
",
        "100\nFalse\nFalse\n"
    );
}

/// Only what comes before the panic runs, and then its message is printed. The code after it is
/// not even compiled.
#[test]
fn panics() {
    let panic = "`panic` expression evaluated.";
    let todo = "`todo` expression evaluated. This code has not yet been implemented.";
    let assert = "Assertion failed.";
    let let_assert = "Pattern match failed, no pattern matched the value.";
    for (body, output, message) in [
        ("echo 1 panic echo 2", "1\n", panic),
        ("echo 1 todo", "1\n", todo),
        ("{}", "", todo),
        ("panic echo \"a\"", "", panic),
        // In an operand.
        ("echo { echo 1 } + panic", "1\n", panic),
        ("echo panic + { echo 1 }", "", panic),
        ("echo \"a\" <> panic", "", panic),
        // In the value of a variable.
        ("let x = panic echo x", "", panic),
        ("let x = 1 let y = { let z = 2 panic } echo x + y", "", panic),
        // In a condition and in branches.
        ("case panic { True -> echo 1 False -> echo 2 }", "", panic),
        ("echo case echo 1 { 1 -> panic _ -> todo } echo 2", "1\n", panic),
        ("let x = echo 1 echo x + case x { 1 -> panic _ -> 2 }", "1\n", panic),
        ("echo { echo True } && panic", "True\n", panic),
        // In a list and in a tuple.
        ("[echo 1, panic, echo 2]", "1\n", panic),
        ("[echo 1, ..panic]", "1\n", panic),
        ("#(echo 1, panic, echo 2)", "1\n", panic),
        // In a record.
        ("T(echo 1, panic, echo 2)", "1\n", panic),
        // In an argument and in a called function.
        ("add(echo 1, panic, echo 2)", "1\n", panic),
        ("print_and_panic() echo 2", "1\n", panic),
        // From assertions.
        ("assert 1 + 1 == 2 echo 1 assert 1 == 2 echo 2", "1\n", assert),
        ("echo T(1, 2, 3) == T(1, 2, 3) assert [E] == [T(1, 2, 3)] echo 1", "True\n", assert),
        ("let assert 5 as x = 2 + 3 echo x let assert 6 = x echo 7", "5\n", let_assert),
        ("echo 1 let assert \"b\" <> r = \"ab\" echo r", "1\n", let_assert),
        ("let assert [a] = [echo 1, echo 2] echo a", "1\n2\n", let_assert),
        ("let assert [_, ..] = [] echo 1", "", let_assert),
        ("let assert #(1, [b]) = #(1, [2, 3]) echo b", "", let_assert),
        ("let assert E = T(1, 2, 3) echo 1", "", let_assert),
        ("let assert T(1, b, _) = T(echo 2, 2, 3) echo b", "2\n", let_assert),
        ("let assert Error(e) = Ok(echo 10) echo e", "10\n", let_assert),
        ("let assert Ok(T(..)) = Ok(E) echo 1", "", let_assert),
        // The message is printed as it is.
        ("panic as \"\"", "", ""),
        ("todo as \"a \\\"b\\\"\\n\\\\ é\"", "", "a \"b\"\n\\ é"),
        // The message is an expression, which runs first and can panic too.
        ("panic as { echo 1 let x = \"a\" x <> \"b\" }", "1\n", "ab"),
        ("panic as { echo 1 panic as \"inner\" }", "1\n", "inner"),
        ("panic as case echo 1 { 1 -> \"one\" _ -> todo }", "1\n", "one"),
        ("assert 1 == 2 as message(\"a\")", "\"a\"\n", "message a"),
        // It only runs when the assertion fails. A `let assert` has it once for each check.
        ("assert True as message(\"a\") let assert 1 = 1 as message(\"b\") todo", "", todo),
        ("let assert [1, 2] = [1, 3] as { let x = \"a\" x <> \"b\" }", "", "ab"),
        // In an anonymous function, with a captured variable.
        ("let x = \"a\" let f = fn(y) { panic as { x <> y } } f(\"b\")", "", "ab"),
    ] {
        let run = run_gleam(&format!(
            "
pub type T {{ E T(Int, Int, Int) }}
pub fn main() {{ {body} }}
fn add(a, b, c) {{ echo 3 a + b + c }}
fn print_and_panic() {{ let x = echo 1 panic x }}
fn message(x) {{ echo x \"message \" <> x }}
"
        ));
        let output = format!("{output}panic: {message}\n");
        let expected = Run { output, trap: Some(Trap::UnreachableCodeReached) };
        assert_eq!(run, expected, "{body}");
    }
}

/// It has nested calls, a block as an argument, arguments that aren't used, and functions that
/// call each other.
#[test]
fn calls() {
    assert_run!(
        "
pub fn main() {
  let x = 10
  echo subtract(subtract(x, 1), { echo two() } * 2) - two()
  nothing(1, x)
  is_even(7)
}

fn subtract(a, b) {
  a - b
}

fn two() {
  2
}

fn nothing(_, _) {
  Nil
}

fn is_even(n) {
  case n {
    0 -> echo True
    _ -> is_odd(n - 1)
  }
}

fn is_odd(n) {
  case n {
    0 -> echo False
    _ -> is_even(n - 1)
  }
}
",
        "2\n3\nFalse\n"
    );
}

/// The result of a call takes the place of its arguments, so the variables after it have the
/// right slots.
#[test]
fn variables_after_calls() {
    assert_run!(
        "
pub fn main() {
  let a = subtract(10, 1)
  let b = subtract(a, two())
  echo a
  echo b
  echo subtract({ let c = subtract(b, 1) c * 2 }, a)
}

fn subtract(a, b) {
  a - b
}

fn two() {
  2
}
",
        "9\n7\n3\n"
    );
}

/// Each call is an operand, so all of them are running at the same time.
#[test]
fn recursion_without_tail_calls() {
    assert_run!(
        "
pub fn main() {
  echo sum(5000)
}

fn sum(n) {
  case n {
    0 -> 0
    _ -> n + sum(n - 1)
  }
}
",
        "12502500\n"
    );
}

/// Without tail calls, this would overflow the stack of wasm.
#[test]
fn million_steps() {
    assert_run!(
        "
pub fn main() {
  echo count(1_000_000, 0)
}

fn count(steps, total) {
  case steps {
    0 -> total
    _ -> count(steps - 1, total + steps)
  }
}
",
        "500000500000\n"
    );
}

/// Each step creates a cell and a tuple, and reads them again later. Then the whole list is freed
/// at once, because `main` still has it at its end.
#[test]
fn million_elements() {
    assert_run!(
        "
pub fn main() {
  let list = build(1_000_000, [])
  echo sum(list, 0)
}

fn build(n, list) {
  case n {
    0 -> list
    _ -> build(n - 1, [#(n, Nil), ..list])
  }
}

fn sum(list, total) {
  case list {
    [] -> total
    [#(n, _), ..rest] -> sum(rest, total + n)
  }
}
",
        "500000500000\n"
    );
}

/// Recursion that is too deep stops the program cleanly.
#[test]
fn endless_recursion() {
    let run = run_gleam(
        "
pub fn main() {
  f(1)
}

fn f(x) {
  1 + f(x)
}
",
    );
    assert_eq!(run, Run { output: String::new(), trap: Some(Trap::StackOverflow) });
}

/// The lists share cells, and are read while something else still uses them and when nothing
/// does. Two that nothing uses are dropped, and the last one is the result of `main`.
#[test]
fn lists() {
    assert_run!(
        r#"
pub fn main() {
  let a = "x" <> "y"
  let one = [a]
  let two = ["1", a, ..one]
  let three = ["2", ..one]
  echo join(two, "")
  echo join(three, "")
  echo join(one, "")
  echo join([], "empty")
  echo join(reverse(two, []), "")
  echo join(append(two, three), "")
  echo describe([])
  echo describe([[]])
  echo describe([[], []])
  echo describe([["a", "b"], ["c"]])
  echo describe([["a"], [], []])
  echo describe([["z", ..one]])
  let assert [first, _, ..rest] = two
  echo first
  echo join(rest, "")
  let assert [] = []
  let _ = [a, "unused"]
  [a, "dropped"]
  [a, ..two]
}

fn join(list: List(String), text: String) -> String {
  case list {
    [] -> text
    [first, ..rest] -> join(rest, text <> first)
  }
}

fn reverse(list, reversed) {
  case list {
    [] -> reversed
    [first, ..rest] -> reverse(rest, [first, ..reversed])
  }
}

fn append(a, b) {
  case a {
    [] -> b
    [first, ..rest] -> [first, ..append(rest, b)]
  }
}

fn describe(lists: List(List(String))) -> String {
  case lists {
    [] -> "none"
    [[]] -> "one empty"
    [[], ..] -> "first empty"
    [["a", second], ..rest] -> second <> describe(rest)
    [[x, y] as inner, ..] if x == "z" -> y <> join(inner, "")
    [[first, ..], [], ..] -> first <> " then empty"
    [[first, ..], ..] -> first <> " first"
  }
}
"#,
        r#""1xyxy"
"2xy"
"xy"
"empty"
"xyxy1"
"1xyxy2xy"
"none"
"one empty"
"first empty"
"bc first"
"a then empty"
"xyzxy"
"1"
"xy"
"#
    );
}

/// The fields are read from variables, by patterns and in guards, and from tuples that nothing
/// else uses.
#[test]
fn tuples() {
    assert_run!(
        r#"
pub fn main() {
  let s = "a" <> "b"
  let t = #(1, #(s, Nil), [s, "c"])
  echo t.0
  echo t.1.0
  echo t.1.1
  let #(n, #(text, _), list) as all = t
  echo n + all.0
  echo text <> s
  echo case t {
    #(2, _, _) -> "no"
    #(_, #("ab", Nil), [_, last]) -> last
    _ -> "no"
  }
  echo case all, list {
    #(1, pair, _), [first, ..] if pair.0 == first -> first <> "!"
    _, _ -> "no"
  }
  echo swap(swap(#(s, 5))).0
  echo swap(#(s, 5)).0
  echo #(s, "temporary").1
  let #() = #()
  #(s, "dropped")
  let #(_, _) = swap(#(1, s))
}

fn swap(pair) {
  let #(a, b) = pair
  #(b, a)
}
"#,
        "1\n\"ab\"\nNil\n2\n\"abab\"\n\"c\"\n\"ab!\"\n\"ab\"\n5\n\"temporary\"\n"
    );
}

/// `#()` replaces no fields, so it needs a slot of its own. `main` needs no other slot at that
/// point or later, so without it the stack would be too small.
#[test]
fn tuple_without_fields() {
    assert_run!("pub fn main() { echo #(1, #()).0 }", "1\n");
}

/// The elements and fields print, so the output shows their order.
#[test]
fn elements_run_in_order() {
    assert_run!(
        "
pub fn main() {
  let list = [echo 1, { echo 2 } + { echo 3 }, ..{ echo 4 [echo 5] }]
  let tuple = #(echo 6, [echo 7], echo 8)
  echo sum(list, 0)
  echo tuple.2
}

fn sum(list, total) {
  case list {
    [] -> total
    [first, ..rest] -> sum(rest, total + first)
  }
}
",
        "1\n2\n3\n4\n5\n6\n7\n8\n11\n8\n"
    );
}

/// `double` makes no tail call, so all 5,000 calls run at the same time.
#[test]
fn recursion_over_lists() {
    assert_run!(
        "
pub fn main() {
  let list = double(build(5000, []))
  let #(small, large) = split(list, 5000, [], [])
  echo length(small, 0)
  echo length(large, 0)
  echo length(list, 0)
}

fn build(n, list) {
  case n {
    0 -> list
    _ -> build(n - 1, [n, ..list])
  }
}

fn double(list) {
  case list {
    [] -> []
    [first, ..rest] -> [first * 2, ..double(rest)]
  }
}

fn length(list, total) {
  case list {
    [] -> total
    [_, ..rest] -> length(rest, total + 1)
  }
}

fn split(list, limit, small, large) {
  case list {
    [] -> #(small, large)
    [first, ..rest] if first > limit -> split(rest, limit, small, [first, ..large])
    [first, ..rest] -> split(rest, limit, [first, ..small], large)
  }
}
",
        "2500\n2500\n5000\n"
    );
}

/// All elements are on the program stack before the list or the tuple is made.
#[test]
fn literal_with_many_elements() {
    let items: Vec<_> = (1..=10_000).map(|n| n.to_string()).collect();
    let items = items.join(", ");
    assert_run!(
        &format!(
            "
pub fn main() {{
  echo check([{items}, ..[10_001]], 1)
  echo #({items}).9999
}}

fn check(list, next) {{
  case list {{
    [] -> next
    [first, ..rest] if first == next -> check(rest, next + 1)
    _ -> -1
  }}
}}
"
        ),
        "10002\n10000\n"
    );
}

/// The fields are read from variables, by patterns, and from a record that nothing else uses.
/// `Point` is a fixed record that is also a field of others.
#[test]
fn records() {
    assert_run!(
        r#"
pub type Shape {
  Point
  Circle(name: String, radius: Int)
  Rect(name: String, width: Int, height: Int)
  Group(first: Shape, rest: Shape)
}

pub type Box {
  Box(name: String, shape: Shape)
}

pub fn main() {
  let name = "a" <> "b"
  let circle = Circle(name, 2)
  let rect = Rect(height: 4, name: "rect", width: 3)
  echo describe(Point)
  echo describe(circle)
  echo describe(rect)
  echo describe(Group(Point, Group(circle, rect)))
  echo describe(Group(Point, Point))
  let box = Box(name <> "!", circle)
  echo box.name
  echo describe(box.shape)
  echo describe(Box("temporary", rect).shape)
  let Box(shape: shape, ..) as same = box
  echo describe(shape) <> same.name
  let assert Circle(radius:, ..) = shape
  echo radius
  echo circle.radius + rect.width
  let assert Point = Point
  Box("dropped", circle)
  Point
  Box(name, Point)
}

fn describe(shape: Shape) -> String {
  case shape {
    Point -> "point"
    Circle(name, radius: 2) -> name <> " 2"
    Circle(..) -> "circle"
    Group(Point, Point) -> "points"
    Group(first, rest) -> describe(first) <> ", " <> describe(rest)
    Rect(name: "r" <> rest, ..) -> rest
    Rect(..) -> "rect"
  }
}
"#,
        r#""point"
"ab 2"
"ect"
"point, ab 2, ect"
"points"
"ab!"
"ab 2"
"ect"
"ab 2ab!"
2
5
"#
    );
}

/// The updated records are variables and the result of a call. The last update runs its
/// arguments in the order of the fields.
#[test]
fn updates() {
    assert_run!(
        r#"
pub type Person {
  Person(name: String, age: Int, pet: Pet)
}

pub type Pet {
  NoPet
  Pet(name: String)
}

pub fn main() {
  let a = Person("a" <> "b", 1, NoPet)
  let b = Person(..a, age: a.age + 1)
  let c = Person(..b, pet: Pet("cat"), name: b.name <> "c")
  let d = Person(..older(c), name: "d")
  show(a)
  show(b)
  show(c)
  show(d)
  show(Person(..c, name: echo "name", pet: { echo "pet" NoPet }))
}

fn older(person: Person) -> Person {
  Person(..person, age: person.age + 10)
}

fn show(person: Person) {
  echo person.name
  echo person.age
  echo case person {
    Person(pet: Pet(name), ..) -> name
    Person(pet: NoPet, ..) -> "none"
  }
}
"#,
        r#""ab"
1
"none"
"ab"
2
"none"
"abc"
2
"cat"
"d"
12
"cat"
"name"
"pet"
"name"
2
"none"
"#
    );
}

/// `Ok` and `Error` are records too. `None` and `DivisionByZero` are fields of other records.
#[test]
fn results_and_generics() {
    assert_run!(
        r#"
pub type Option(a) {
  Some(a)
  None
}

pub type Failure {
  DivisionByZero
  Negative(Int)
}

pub fn main() {
  show(divide(7, 2))
  show(divide(7, 0))
  show(divide(-7, 2))
  echo unwrap(Some("text"), "default")
  echo unwrap(None, "default")
  echo unwrap(unwrap(Some(Some(1)), None), 2)
  echo unwrap(first([]), 3)
  echo unwrap(first([4, 5]), 3)
  let assert Ok(None) = Ok(None)
  let assert Ok(x) = divide(9, 3)
  echo x
  echo case Some(1), None {
    Some(_), Some(_) -> "both"
    None, _ | _, None -> "one is missing"
  }
  Ok(Nil)
}

fn divide(a: Int, b: Int) -> Result(Int, Failure) {
  case a, b {
    _, 0 -> Error(DivisionByZero)
    _, _ if a < 0 -> Error(Negative(a))
    _, _ -> Ok(a / b)
  }
}

fn show(result: Result(Int, Failure)) {
  case result {
    Ok(number) -> echo number
    Error(DivisionByZero) -> echo 0
    Error(Negative(number)) -> echo number
  }
}

fn unwrap(option: Option(a), default: a) -> a {
  case option {
    Some(value) -> value
    None -> default
  }
}

fn first(list: List(a)) -> Option(a) {
  case list {
    [first, ..] -> Some(first)
    [] -> None
  }
}
"#,
        r#"3
0
-7
"text"
"default"
1
3
4
3
"one is missing"
"#
    );
}

/// The type has one variant, so no pattern checks it. A field is read from a variable and from
/// another field.
#[test]
fn guards_with_fields() {
    assert_run!(
        r#"
pub type Point {
  Point(x: Int, y: Int)
}

pub type Line {
  Line(from: Point, to: Point)
}

pub fn main() {
  echo f(Line(Point(1, 2), Point(1, 3)))
  echo f(Line(Point(1, 2), Point(4, 2)))
  echo f(Line(Point(1, 2), Point(3, 4)))
}

fn f(line: Line) {
  case line {
    l if l.from.x == l.to.x -> "vertical"
    Line(from:, to:) if from.y == to.y -> "horizontal"
    _ -> "other"
  }
}
"#,
        "\"vertical\"\n\"horizontal\"\n\"other\"\n"
    );
}

/// The fields print, so the output shows their order. The type checker sorts them by position, so
/// 7 comes before 6.
#[test]
fn fields_run_in_order() {
    assert_run!(
        "
pub type T { T(a: Int, b: T, c: Int) E }
pub fn main() {
  let t = T(echo 1, { echo 2 T(echo 3, E, echo 4) }, c: echo 5)
  let t = T(c: echo 6, a: echo 7, b: t)
  t.c
  echo t.a
}
",
        "1\n2\n3\n4\n5\n7\n6\n7\n"
    );
}

/// The tree is at most 25 levels deep. Every insertion copies the nodes on its way, and the new
/// tree shares all others with the old one.
#[test]
fn tree() {
    assert_run!(
        "
pub type Tree {
  Leaf
  Node(left: Tree, value: Int, right: Tree)
}

pub fn main() {
  let tree = build(1000, 7, Leaf)
  echo size(tree)
  echo sum(tree)
  echo contains(tree, 500)
  echo contains(tree, 1001)
  echo is_sorted(to_list(tree, []))
}

// The numbers from 0 to 1008 in a mixed order.
fn build(steps, value, tree) {
  case steps {
    0 -> tree
    _ -> build(steps - 1, { value * 11 + 3 } % 1009, insert(tree, value))
  }
}

fn insert(tree, new) {
  case tree {
    Leaf -> Node(Leaf, new, Leaf)
    Node(left, value, right) if new < value -> Node(insert(left, new), value, right)
    Node(left, value, right) if new > value -> Node(left, value, insert(right, new))
    _ -> tree
  }
}

fn size(tree) {
  case tree {
    Leaf -> 0
    Node(left, _, right) -> size(left) + 1 + size(right)
  }
}

fn sum(tree) {
  case tree {
    Leaf -> 0
    Node(left, value, right) -> sum(left) + value + sum(right)
  }
}

fn contains(tree, wanted) {
  case tree {
    Leaf -> False
    Node(value:, ..) if value == wanted -> True
    Node(left, value, _) if wanted < value -> contains(left, wanted)
    Node(right:, ..) -> contains(right, wanted)
  }
}

fn to_list(tree, rest) {
  case tree {
    Leaf -> rest
    Node(left, value, right) -> to_list(left, [value, ..to_list(right, rest)])
  }
}

fn is_sorted(list) {
  case list {
    [a, b, ..] if a >= b -> False
    [_, ..rest] -> is_sorted(rest)
    [] -> True
  }
}
",
        "1000\n504318\nTrue\nTrue\nTrue\n"
    );
}

/// `None` of `a` and of `b` have the same index, so they share a fixed record of `my/mod`. The
/// other two modules have only types.
#[test]
fn variants_of_other_modules() {
    assert_run!(
        ("a", "pub type Option(a) { Some(a) None }"),
        ("b", "pub type T { Some(Int) None }"),
        "
import a.{Some}
import b
pub fn main() {
  echo f(Some(2))
  echo f(a.None)
  echo g(b.None)
  echo g(b.Some(4))
}
fn f(x) { case x { Some(n) -> n a.None -> 1 } }
fn g(x) { case x { b.Some(n) -> n b.None -> 3 } }
",
        "2\n1\n3\n4\n"
    );
}

/// Each step frees the tuple and the list of the step before. The run that keeps freed objects
/// grows to 128 MiB, half of the limit, so a step can't make much more.
#[test]
fn million_steps_that_allocate() {
    assert_run!(
        "
pub fn main() {
  let #(total, list) = loop(1_000_000, #(0, []))
  echo total
  let assert [last] = list
  echo last
}

fn loop(steps, state) {
  case steps {
    0 -> state
    _ -> {
      let #(total, _) = state
      loop(steps - 1, #(total + steps, [steps]))
    }
  }
}
",
        "500000500000\n1\n"
    );
}

/// The whole list is freed at once, at the end of `main`.
#[test]
fn list_with_a_million_elements() {
    assert_run!(
        "
pub fn main() {
  let list = build(1_000_000, [])
  let assert [first, second, ..] = list
  echo first + second
}

fn build(n, list) {
  case n {
    0 -> list
    _ -> build(n - 1, [n, ..list])
  }
}
",
        "3\n"
    );
}

/// The whole chain is freed at once, at the end of `main`.
#[test]
fn chain_with_a_million_records() {
    assert_run!(
        "
pub type Chain {
  End
  Link(first: Int, rest: Chain)
}

pub fn main() {
  let chain = build(1_000_000, End)
  echo sum(chain, 0)
}

fn build(n, chain) {
  case n {
    0 -> chain
    _ -> build(n - 1, Link(n, chain))
  }
}

fn sum(chain, total) {
  case chain {
    End -> total
    Link(first, rest) -> sum(rest, total + first)
  }
}
",
        "500000500000\n"
    );
}

/// Each step frees the two records of the step before. The run that keeps freed objects stays below
/// the limit of 256 MiB, but the records can't be much larger.
#[test]
fn million_steps_with_records() {
    assert_run!(
        "
pub type State {
  Start
  State(total: Int, last: Step)
}

pub type Step {
  None
  Step(Int)
}

pub fn main() {
  let assert State(total, last: Step(last)) = loop(1_000_000, Start)
  echo total
  echo last
}

fn loop(steps, state) {
  case steps, state {
    0, _ -> state
    _, Start -> loop(steps, State(0, None))
    _, State(total:, ..) -> loop(steps - 1, State(total + steps, Step(steps)))
  }
}
",
        "500000500000\n1\n"
    );
}

/// Each variant has a fixed record with a global of its own, and a clause that checks its index.
#[test]
fn many_variants() {
    let variants: String = (0..1_000).map(|n| format!("  V{n}\n")).collect();
    let clauses: String = (0..999).map(|n| format!("    V{n} -> V{}\n", n + 1)).collect();
    assert_run!(
        &format!(
            "
pub type V {{
{variants}}}

pub fn main() {{
  echo count(V0, 0)
}}

fn count(v, steps) {{
  case next(v) {{
    V0 -> steps + 1
    v -> count(v, steps + 1)
  }}
}}

fn next(v) {{
  case v {{
{clauses}    V999 -> V0
  }}
}}
"
        ),
        "1000\n"
    );
}

/// The constants have values of all types, and some use constants that come later in the source.
/// The loop reads one of them 1,000 times. The init also sets `unused`.
#[test]
fn constants() {
    assert_run!(
        r#"
pub type Option(a) {
  Some(a)
  None
}

pub type Shape {
  Named(name: String, inside: Shape)
  Empty
}

pub const total = #(numbers, greeting)

pub const greeting = "Hello, " <> name <> "!"

const numbers = [0, ..rest]

const name = "Joe"

const rest = [1, 2]

const nested = Named(greeting, Named("b", Empty))

const updated = Named(..nested, name: "c")

const none: Option(Int) = None

const yes = True

const nothing = Nil

const empty = []

const smallest = -9223372036854775808

const unused = [name, "unused"]

pub fn main() {
  echo greeting
  echo total == #([0, 1, 2], "Hello, Joe!")
  echo nested == Named("Hello, Joe!", Named("b", Empty))
  echo updated == Named("c", Named("b", Empty))
  echo none == None
  echo yes
  echo nothing
  echo empty == []
  echo smallest
  echo case greeting {
    x if x == greeting && numbers != rest -> name
    _ -> "other"
  }
  echo repeat(1000, "")
  total
}

fn repeat(steps, last) {
  case steps, nested {
    0, _ -> last
    _, Named(name, Named(_, _)) -> repeat(steps - 1, name)
    _, _ -> "other"
  }
}
"#,
        r#""Hello, Joe!"
True
True
True
True
True
Nil
True
-9223372036854775808
"Joe"
"Hello, Joe!"
"#
    );
}

/// `make` holds one object, so it equals itself, but not another function that is created from
/// `Pair`. The last `echo` isn't `"same"`, because the type checker replaces a constant in a guard
/// by its value. So that guard compares two functions, as it does in JavaScript.
#[test]
fn constants_with_functions() {
    assert_run!(
        r#"
pub type Pair {
  Pair(first: Int, second: Int)
}

const make = Pair

const same = make

const makes = [Pair, Pair]

const add = increment

const table = [#("add", add), #("subtract", decrement)]

pub fn main() {
  echo make(1, 2) == Pair(1, 2)
  echo make == make
  echo make == same
  echo make == Pair
  echo makes == makes
  echo case makes {
    [a, b] -> a == b
    _ -> True
  }
  echo add == increment
  echo run(table, 10)
  echo case Nil {
    _ if make == make -> "same"
    _ -> "different"
  }
}

fn run(table, x: Int) {
  case table {
    [] -> x
    [#("add", f), ..rest] -> run(rest, f(x) * 2)
    [#(_, f), ..rest] -> run(rest, f(x))
  }
}

fn increment(x: Int) {
  x + 1
}

fn decrement(x: Int) {
  x - 1
}
"#,
        "True\nTrue\nTrue\nFalse\nTrue\nFalse\nTrue\n21\n\"different\"\n"
    );
}

/// All elements are on the stack before the list is made, so the function of the constant needs
/// much more than the 16 slots of a new stack.
#[test]
fn constant_with_many_elements() {
    let items: Vec<_> = (1..=10_000).map(|n| n.to_string()).collect();
    let items = items.join(", ");
    assert_run!(
        &format!(
            "
const list = [{items}]

pub fn main() {{
  echo check(list, 1)
}}

fn check(list, next) {{
  case list {{
    [] -> next
    [first, ..rest] if first == next -> check(rest, next + 1)
    _ -> -1
  }}
}}
"
        ),
        "10001\n"
    );
}

/// Each constant uses the one after it in the source, so the init sets the
/// last one first.
#[test]
fn many_constants() {
    let constants: String =
        (0..200).map(|n| format!("const c{n} = [{n}, ..c{}]\n", n + 1)).collect();
    assert_run!(
        &format!(
            "
{constants}const c200 = []

pub fn main() {{
  echo sum(c0, 0)
}}

fn sum(list, total) {{
  case list {{
    [] -> total
    [first, ..rest] -> sum(rest, total + first)
  }}
}}
"
        ),
        "19900\n"
    );
}

#[test]
#[should_panic(expected = "live blocks after main")]
fn finds_a_leak() {
    let _ = run_code(
        r#"
(func $init_my/mod)

(func $fn_my/mod.main
  (drop (call $rt.alloc (i32.const 8)))
  (call $rt.push (i32.const 0) (i64.const 0)))
"#,
    );
}

#[test]
#[should_panic(expected = "values on the program stack after main")]
fn finds_a_value_left_on_the_stack() {
    let _ = run_code(
        r#"
(func $init_my/mod)

(func $fn_my/mod.main
  (call $rt.push (i32.const 0) (i64.const 0))
  (call $rt.push (i32.const 0) (i64.const 0)))
"#,
    );
}

/// The module keeps a reference to the string, so it isn't a leaked block.
#[test]
#[should_panic(expected = "the fixed object at")]
fn finds_a_literal_that_is_not_released() {
    let _ = run_code(
        r#"
(global $string (mut i32) (i32.const 0))

(func $init_my/mod
  (global.set $string (call $rt.create_string (i32.const 0))))

(func $fn_my/mod.main
  (call $rt.retain (i32.const 4) (i64.extend_i32_u (global.get $string)))
  (call $rt.push (i32.const 0) (i64.const 0)))
"#,
    );
}

/// The second string gets the memory of the first one, so releasing the first one again
/// frees the second. Only a run that keeps freed objects traps.
#[test]
#[should_panic(expected = "it runs differently when freed objects are kept")]
fn finds_a_use_of_a_freed_object() {
    let _ = run_code(
        r#"
(func $init_my/mod)

(func $empty_string (result i64)
  (local $string i32)
  (local.set $string (call $rt.alloc (i32.const 8)))
  (i64.store (local.get $string) (i64.const 1))
  (i64.extend_i32_u (local.get $string)))

(func $fn_my/mod.main
  (local $first i64)
  (local.set $first (call $empty_string))
  (call $rt.release (i32.const 4) (local.get $first))
  (drop (call $empty_string))
  (call $rt.release (i32.const 4) (local.get $first))
  (call $rt.push (i32.const 0) (i64.const 0)))
"#,
    );
}

/// It reserves one slot and pushes two values. The second one overwrites the header of the
/// block after the program stack.
#[test]
#[should_panic(expected = "has the size 0")]
fn finds_a_space_that_is_too_small() {
    let _ = run_code(
        r#"
(func $init_my/mod)

(func $fn_my/mod.main
  (drop (call $rt.enter (i32.const 0) (i32.const 1)))
  (call $rt.push (i32.const 0) (i64.const 0))
  (call $rt.push (i32.const 0) (i64.const 0))
  (call $rt.drop))
"#,
    );
}

/// The results are compared, so that this doesn't depend on how `echo` prints them.
#[test]
fn float_literals_and_arithmetic() {
    assert_run!(
        "
const large = 1_000.5

const smallest = 5.0e-324

pub fn main() {
  echo large == 1000.5
  echo 7.0e23 == 700_000_000_000_000_000_000_000.0
  echo 1.0e-7 == 0.0000001
  echo 1. == 01.00
  echo smallest >. 0.0
  echo smallest /. 2.0 == 0.0
  echo 0.1 +. 0.2 == 0.3
  echo 0.1 +. 0.2 == 0.30000000000000004
  echo subtract(5.0, 1.5) == 3.5
  echo subtract(1.5, 5.0) == -3.5
  echo 3.0 *. -3.5 == -10.5
  echo 7.0 /. 2.0 == 3.5
}

fn subtract(a, b) {
  a -. b
}
",
        "True\nTrue\nTrue\nTrue\nTrue\nTrue\nFalse\nTrue\nTrue\nTrue\nTrue\nTrue\n"
    );
}

/// JavaScript gives the same results. Each division by zero gives 0.0, also that of NaN.
#[test]
fn float_division_by_zero_infinity_and_nan() {
    assert_run!(
        r#"
pub fn main() {
  let infinity = 1.0e308 *. 10.0
  let nan = infinity -. infinity
  echo [1.0 /. 0.0, -1.0 /. -0.0, 0.0 /. 0.0, infinity /. 0.0, nan /. 0.0]
    == [0.0, 0.0, 0.0, 0.0, 0.0]
  echo 1.0 /. infinity == 0.0
  echo infinity == infinity
  echo infinity >. 1.7976931348623157e308
  echo 0.0 -. infinity == -1.0e308 *. 10.0
  let quotient = infinity /. infinity
  echo quotient == quotient
  echo "nan"
  echo nan == nan
  echo nan != nan
  echo nan <. nan
  echo nan <=. nan
  echo nan >. 1.0
  echo 1.0 >=. nan
}
"#,
        "True\nTrue\nTrue\nTrue\nTrue\nFalse\n\"nan\"\n\
         False\nTrue\nFalse\nFalse\nFalse\nFalse\n"
    );
}

/// `0.0` and `-0.0` match the same values. But the decision tree takes them for different
/// patterns, so in `pairs` the value `#(-0.0, 2)` gives "d" and not "b". JavaScript gives the same
/// results.
#[test]
fn float_patterns_and_guards() {
    assert_run!(
        r#"
pub fn main() {
  let infinity = 1.0e308 *. 10.0
  let nan = infinity -. infinity
  echo zero(0.0) <> zero(-0.0) <> zero(1.0) <> zero(nan)
  echo minus_zero(0.0) <> minus_zero(-0.0) <> minus_zero(nan)
  echo both(0.0) <> both(-0.0) <> both(1.5) <> both(15.0)
  echo pairs(#(0.0, 1)) <> pairs(#(0.0, 2)) <> pairs(#(-0.0, 1)) <> pairs(#(-0.0, 2))
  echo guard(0.0) <> guard(4.0) <> guard(1.0) <> guard(infinity) <> guard(nan)
  let assert 1.5 as x = 3.0 /. 2.0
  echo x == 1.5
}

fn zero(x) {
  case x {
    0.0 -> "0"
    _ -> "_"
  }
}

fn minus_zero(x) {
  case x {
    -0.0 -> "0"
    _ -> "_"
  }
}

fn both(x) {
  case x {
    0.0 -> "a"
    -0.0 -> "b"
    1.5 -> "c"
    1.5e1 -> "d"
    _ -> "_"
  }
}

fn pairs(x) {
  case x {
    #(0.0, 1) -> "a"
    #(-0.0, 2) -> "b"
    #(_, 1) -> "c"
    #(0.0, _) -> "d"
    _ -> "_"
  }
}

fn guard(x) {
  case x {
    y if y /. 0.0 == y -> "a"
    y if y *. 2.0 >. 6.0 && y -. 1.0 <. 100.0 && y /. 2.0 >=. 2.0 -> "b"
    y if y +. 1.0 <=. 2.0 -> "c"
    _ -> "_"
  }
}
"#,
        "\"00__\"\n\"00_\"\n\"aacd\"\n\"adad\"\n\"abc__\"\nTrue\n"
    );
}
