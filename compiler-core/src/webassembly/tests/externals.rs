// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm, compile_wat};

// https://tour.gleam.run/advanced-features/external-gleam-fallbacks/
#[test]
fn tour_external_gleam_fallbacks() {
    let src = r#"
@external(erlang, "lists", "reverse")
pub fn reverse_list(items: List(e)) -> List(e) {
  tail_recursive_reverse(items, [])
}

fn tail_recursive_reverse(items: List(e), reversed: List(e)) -> List(e) {
  case items {
    [] -> reversed
    [first, ..rest] -> tail_recursive_reverse(rest, [first, ..reversed])
  }
}

pub fn main() {
  echo reverse_list([1, 2, 3, 4, 5])
  echo reverse_list(["a", "b", "c", "d", "e"])
}
"#;
    assert_wasm!(src);
    assert_run!(
        src,
        r#"[5, 4, 3, 2, 1]
["e", "d", "c", "b", "a"]
"#
    );
}

/// A package can have such functions, as long as the program doesn't use them.
#[test]
fn functions_without_an_implementation() {
    assert_run!(
        ("other", r#"
@external(erlang, "other", "value")
@external(javascript, "./other.mjs", "value")
pub fn value() -> Int

pub const function = value

pub fn uses_value() { value() + 1 }

pub fn uses_function() { fn() { function() } }

pub fn works() { 42 }
"#),
        r#"
import other

pub fn main() { echo other.works() }
"#,
        "42\n"
    );
}

#[test]
fn host_import() {
    let src = r#"
@external(webassembly, "test", "describe")
fn describe(a: Int, b: Float, c: Bool, d: Nil, e: String) -> String

pub fn main() {
  echo describe(-7, 1.5, True, Nil, "text")
  echo describe(1, -0.0, False, Nil, "")
}
"#;
    assert_wasm!(src);
    assert_run!(src, "\"-7 1.5 1 text\"\n\"1 -0.0 0 \"\n");
    insta::assert_snapshot!(compile_wat(src));
}

#[test]
fn every_result_type() {
    assert_run!(
        r#"
@external(webassembly, "test", "add")
fn add(a: Int, b: Int) -> Int

@external(webassembly, "test", "half")
fn half(number: Float) -> Float

@external(webassembly, "test", "not")
fn not(value: Bool) -> Bool

@external(webassembly, "test", "two")
fn two() -> Bool

@external(webassembly, "test", "nothing")
fn nothing() -> Nil

@external(webassembly, "test", "repeat")
fn repeat(text: String, times: Int) -> String

pub fn main() {
  echo add(9_223_372_036_854_775_807, 1)
  echo half(-5.0)
  echo not(True)
  echo not(False)
  echo two() == True
  echo nothing()
  echo repeat("añ😀", 2)
  echo repeat("a", 0) == ""
}
"#,
        "-9223372036854775808\n-2.5\nFalse\nTrue\nTrue\nNil\n\"añ😀añ😀\"\nTrue\n"
    );
}

/// The function gets the bytes of a String that is used again after it, or never.
#[test]
fn string_arguments() {
    assert_run!(
        r#"
@external(webassembly, "test", "length")
fn length(text: String) -> Int

@external(webassembly, "test", "repeat")
fn repeat(text: String, times: Int) -> String

@external(webassembly, "test", "check")
fn check(text: String) -> Nil

pub fn main() {
  let text = "a" <> repeat("é", 3)
  echo length(text)
  echo length("")
  echo length(repeat("ab", 100_000))
  check(text)
  echo check("a" <> repeat("é", 3))
  echo text
}
"#,
        "7\n0\n200000\nNil\n\"aééé\"\n"
    );
}

#[test]
fn external_as_a_value_and_in_a_tail_call() {
    assert_run!(
        r#"
@external(webassembly, "test", "add")
fn add(a: Int, b: Int) -> Int

const constant = add

fn apply(function: fn(Int, Int) -> Int) { function(1, 2) }

fn count(n: Int, total: Int) -> Int {
  case n {
    0 -> add(total, 0)
    _ -> count(n - 1, add(total, 1))
  }
}

pub fn main() {
  echo apply(add)
  echo constant(3, 4)
  echo 5 |> add(6)
  echo add(_, 7)(8)
  echo add == constant
  echo count(100_000, 0)
}
"#,
        "3\n7\n11\n15\nTrue\n100000\n"
    );
}

#[test]
fn external_wins_over_a_gleam_body() {
    assert_run!(
        r#"
@external(erlang, "one", "two")
@external(webassembly, "test", "add")
fn add(a: Int, b: Int) -> Int { a * b }

pub fn main() { echo add(10, 10) }
"#,
        "20\n"
    );
}

/// Two functions can use the same import, and a module can have the externals of a program that
/// another one uses.
#[test]
fn externals_of_several_modules() {
    assert_run!(
        ("numbers", r#"
@external(webassembly, "test", "add")
pub fn add(a: Int, b: Int) -> Int

@external(webassembly, "test", "add")
fn plus(a: Int, b: Int) -> Int

pub const operator = plus
"#),
        r#"
import numbers

@external(webassembly, "test", "add")
fn add(a: Int, b: Int) -> Int

pub fn main() { echo add(numbers.add(1, 2), numbers.operator(3, 4)) }
"#,
        "10\n"
    );
}
