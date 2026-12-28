use wasmtime::Trap;

use crate::webassembly::tests::{
    Run, assert_run, call, host::Program, run_code, run_gleam, run_wat,
};

#[test]
fn prints_and_makes_tail_calls() {
    let run = run_wat(
        r#"
(module
  (import "gleam" "print" (func $print (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "start\ndone\n")
  (global $steps (mut i32) (i32.const 1000000))
  (func $loop
    (if (i32.eqz (global.get $steps))
      (then
        (call $print (i32.const 6) (i32.const 5))
        (return)))
    (global.set $steps (i32.sub (global.get $steps) (i32.const 1)))
    (return_call $loop))
  (func (export "main")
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
  (import "gleam" "print" (func $print (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "before\nafter\n")
  (func (export "main")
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
    let program = Program::new(r#"(module (func (export "main") (loop $again (br $again))))"#);
    let (mut store, instance) = program.start_with_time_limit(1);
    assert_eq!(call(&mut store, &instance, "main"), Err(Trap::Interrupt));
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
pub fn main() {
  let list = echo ["a" <> "b", "c"]
  echo []
  let tuple = echo #(list, 1)
  echo #()
  let assert [first, ..] = tuple.0
  echo first
}
"#,
        "Internal List\nInternal List\nInternal Tuple\nInternal Tuple\n\"ab\"\n"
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

/// The first two parts of `tour_pipelines`, whose third part needs closures.
#[test]
fn string_pipeline() {
    assert_run!(
        r#"
pub fn main() {
  echo append(append("Hello", ", "), "Mike!")
  "Hello" |> append(", ") |> append("Mike!") |> echo
}

fn append(first: String, second: String) -> String {
  first <> second
}
"#,
        "\"Hello, Mike!\"\n\"Hello, Mike!\"\n"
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

/// Only what comes before the panic runs. The code after it is not even compiled.
#[test]
fn panics() {
    for (body, output) in [
        ("echo 1 panic echo 2", "1\n"),
        ("echo 1 todo", "1\n"),
        ("{}", ""),
        ("panic echo \"a\"", ""),
        // In an operand.
        ("echo { echo 1 } + panic", "1\n"),
        ("echo panic + { echo 1 }", ""),
        ("echo \"a\" <> panic", ""),
        // In the value of a variable.
        ("let x = panic echo x", ""),
        ("let x = 1 let y = { let z = 2 panic } echo x + y", ""),
        // In a condition and in branches.
        ("case panic { True -> echo 1 False -> echo 2 }", ""),
        ("echo case echo 1 { 1 -> panic _ -> todo } echo 2", "1\n"),
        ("let x = echo 1 echo x + case x { 1 -> panic _ -> 2 }", "1\n"),
        ("echo { echo True } && panic", "True\n"),
        // In a list and in a tuple.
        ("[echo 1, panic, echo 2]", "1\n"),
        ("[echo 1, ..panic]", "1\n"),
        ("#(echo 1, panic, echo 2)", "1\n"),
        // In an argument and in a called function.
        ("add(echo 1, panic, echo 2)", "1\n"),
        ("print_and_panic() echo 2", "1\n"),
        // From assertions.
        ("assert 1 + 1 == 2 echo 1 assert 1 == 2 echo 2", "1\n"),
        ("let assert 5 as x = 2 + 3 echo x let assert 6 = x echo 7", "5\n"),
        ("echo 1 let assert \"b\" <> r = \"ab\" echo r", "1\n"),
        ("let assert [a] = [echo 1, echo 2] echo a", "1\n2\n"),
        ("let assert [_, ..] = [] echo 1", ""),
        ("let assert #(1, [b]) = #(1, [2, 3]) echo b", ""),
    ] {
        let run = run_gleam(&format!(
            "
pub fn main() {{ {body} }}
fn add(a, b, c) {{ echo 3 a + b + c }}
fn print_and_panic() {{ let x = echo 1 panic x }}
"
        ));
        let expected = Run { output: output.into(), trap: Some(Trap::UnreachableCodeReached) };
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
