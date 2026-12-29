// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// Simplified from https://tour.gleam.run/flow-control/case-expressions/
// `int.random` is replaced with a function of the module.
#[test]
fn tour_case_expressions() {
    let src = r#"
pub fn main() {
  let x = number()
  echo x

  let result = case x {
    // Match specific values
    0 -> "Zero"
    1 -> "One"

    // Match any other value
    _ -> "Other"
  }
  echo result
}

fn number() -> Int {
  3
}
"#;
    assert_wasm!(src);
    assert_run!(src, "3\n\"Other\"\n");
}

// Simplified from https://tour.gleam.run/flow-control/variable-patterns/
// The functions of `gleam/int` are replaced with functions of the module.
#[test]
fn tour_variable_patterns() {
    let src = r#"
pub fn main() {
  let result = case number() {
    // Match specific values
    0 -> "Zero"
    1 -> "One"

    // Match any other value and assign it to a variable
    other -> "It is " <> describe(other)
  }
  echo result
}

fn number() -> Int {
  3
}

fn describe(_number: Int) -> String {
  "a number"
}
"#;
    assert_wasm!(src);
    assert_run!(src, "\"It is a number\"\n");
}

#[test]
fn matching_on_other_plain_values() {
    assert_wasm!(
        r#"
pub fn bool(x: Bool) {
  case x {
    True -> 1
    False -> 0
  }
}

pub fn bool_with_catch_all(x: Bool) {
  case x {
    False -> 0
    _ -> 1
  }
}

pub fn nil(x: Nil) {
  case x {
    Nil -> 1
  }
}

pub fn float(x: Float) {
  case x {
    1.5 -> 1
    _ -> 0
  }
}

pub fn string(x: String) {
  case x {
    "a\n" -> 1
    _ -> 0
  }
}
"#
    );
}

#[test]
fn variables_of_a_clause_are_not_visible_after_it() {
    assert_wasm!(
        r#"
pub fn main(x: Int) {
  let y = 1
  let z = case x + 1 {
    0 -> y
    y -> case y * 2 {
      4 -> x
      x -> x + y
    }
  }
  x + y + z
}
"#
    );
}

// https://tour.gleam.run/flow-control/recursion/
#[test]
fn tour_recursion() {
    let src = r#"
pub fn main() {
  echo factorial(5)
  echo factorial(7)
}

// A recursive functions that calculates factorial
pub fn factorial(x: Int) -> Int {
  case x {
    // Base case
    0 -> 1
    1 -> 1

    // Recursive case
    _ -> x * factorial(step_towards_zero(x))
  }
}

fn step_towards_zero(x: Int) -> Int {
  case x >= 0 {
    True -> x - 1
    False -> x + 1
  }
}
"#;
    assert_wasm!(src);
    assert_run!(src, "120\n5040\n");
}

// https://tour.gleam.run/flow-control/pattern-aliases/
#[test]
fn tour_pattern_aliases() {
    let src = r#"
pub fn main() {
  echo get_first_non_empty([[], [1, 2, 3], [4, 5]])
  echo get_first_non_empty([[1, 2], [3, 4, 5], []])
  echo get_first_non_empty([[], [], []])
}

fn get_first_non_empty(lists: List(List(t))) -> List(t) {
  case lists {
    [[_, ..] as first, ..] -> first
    [_, ..rest] -> get_first_non_empty(rest)
    [] -> []
  }
}
"#;
    assert_wasm!(src);
    assert_run!(src, "Internal List\nInternal List\nInternal List\n");
}

// Simplified from https://tour.gleam.run/flow-control/multiple-subjects/
// The random numbers are replaced with arguments.
#[test]
fn tour_multiple_subjects() {
    let src = r#"
pub fn main(x: Int, y: Int) {
  let result = case x, y {
    0, 0 -> "Both are zero"
    0, _ -> "First is zero"
    _, 0 -> "Second is zero"
    _, _ -> "Neither are zero"
  }
  echo result
}
"#;
    assert_wasm!(src);
    let src = src.replace("pub fn main", "fn run");
    assert_run!(
        &format!("{src}\npub fn main() {{ run(0, 0) run(0, 1) run(1, 0) run(1, 1) }}"),
        r#""Both are zero"
"First is zero"
"Second is zero"
"Neither are zero"
"#
    );
}

// Simplified from https://tour.gleam.run/flow-control/alternative-patterns/
// The random number is replaced with an argument.
#[test]
fn tour_alternative_patterns() {
    let src = r#"
pub fn main(number: Int) {
  let result = case number {
    2 | 4 | 6 | 8 -> "This is an even number"
    1 | 3 | 5 | 7 -> "This is an odd number"
    _ -> "I'm not sure"
  }
  echo result
}
"#;
    assert_wasm!(src);
    let src = src.replace("pub fn main", "fn run");
    assert_run!(
        &format!("{src}\npub fn main() {{ run(4) run(7) run(9) }}"),
        r#""This is an even number"
"This is an odd number"
"I'm not sure"
"#
    );
}
