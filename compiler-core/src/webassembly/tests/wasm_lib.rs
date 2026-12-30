// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the functions in `wasm_lib.gleam`.

use super::{Run, run_modules_with_stdout};

const WASM_LIB: &str = include_str!("../wasm_lib.gleam");

/// Runs a program that can import `wasm_lib`, and checks what it prints to stdout and stderr.
#[track_caller]
fn assert_prints(main: &str, stdout: &str, stderr: &str) {
    let (run, printed) = run_modules_with_stdout(&[("wasm_lib", WASM_LIB), ("my/mod", main)]);
    assert_eq!(run, Run { output: stderr.into(), trap: None });
    assert_eq!(printed, stdout);
}

#[test]
fn print_to_both_streams() {
    assert_prints(
        r#"
import wasm_lib

pub fn main() {
  wasm_lib.print("a")
  wasm_lib.print_error("b")
  wasm_lib.println("c")
  wasm_lib.println_error("d")
  echo wasm_lib.print("e")
}
"#,
        "ac\ne",
        "bd\nNil\n",
    );
}

/// Unlike with `echo`, there are no quotes and escapes.
#[test]
fn text_is_printed_as_it_is() {
    assert_prints(
        r#"
import wasm_lib

pub fn main() {
  wasm_lib.print("")
  wasm_lib.println("")
  wasm_lib.println("añ😀 \"quotes\" \\ \t \u{0}.")
}
"#,
        "\nañ😀 \"quotes\" \\ \t \0.\n",
        "",
    );
}

#[test]
fn long_text_that_is_used_again() {
    assert_prints(
        r#"
import wasm_lib

fn repeat(text: String, times: Int) -> String {
  case times {
    0 -> text
    _ -> repeat(text <> text, times - 1)
  }
}

pub fn main() {
  let text = repeat("0123456789", 14)
  wasm_lib.print(text)
  echo text == repeat("0123456789", 14)
}
"#,
        &"0123456789".repeat(1 << 14),
        "True\n",
    );
}

#[test]
fn float_to_string() {
    assert_prints(
        r#"
import wasm_lib.{float_to_string, println}

fn count(n: Int) -> String {
  case n {
    0 -> float_to_string(-1.5e300)
    _ -> {
      let _ = float_to_string(0.1)
      count(n - 1)
    }
  }
}

pub fn main() {
  println(float_to_string(2.0))
  println("pi is " <> float_to_string(3.14159) <> ".")
  let text = float_to_string(0.1 +. 0.2)
  println(text)
  echo text == "0.30000000000000004"
  println(count(10_000))
}
"#,
        "2.0\npi is 3.14159.\n0.30000000000000004\n-1.5e300\n",
        "True\n",
    );
}

#[test]
fn print_as_a_value_and_in_a_tail_call() {
    assert_prints(
        r#"
import wasm_lib.{print}

const printer = print

fn apply(function: fn(String) -> Nil, text: String) -> Nil { function(text) }

fn count(n: Int) -> Nil {
  case n {
    0 -> print("end")
    _ -> count(n - 1)
  }
}

pub fn main() {
  apply(print, "a" <> "b")
  printer("c")
  "d" |> print
  count(100_000)
}
"#,
        "abcdend",
        "",
    );
}
