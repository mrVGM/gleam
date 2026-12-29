// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// Simplified from https://tour.gleam.run/functions/pipelines/
// The functions of the standard library are replaced with one of the module.
#[test]
fn tour_pipelines() {
    let src = r#"
pub fn main() {
  // Without the pipe operator
  echo append(append("Hello", ", "), "Mike!")

  // With the pipe operator
  "Hello"
  |> append(", ")
  |> append("Mike!")
  |> echo

  // Changing order with function capturing
  "1"
  |> append("2")
  |> append("3", _)
  |> echo
}

fn append(first: String, second: String) -> String {
  first <> second
}
"#;
    assert_wasm!(src);
    assert_run!(src, "\"Hello, Mike!\"\n\"Hello, Mike!\"\n\"312\"\n");
}

#[test]
fn echo_in_the_middle_of_a_pipeline() {
    let src = r#"
pub fn main() {
  1 |> echo |> increment |> echo |> increment
}

fn increment(x: Int) -> Int {
  x + 1
}
"#;
    assert_wasm!(src);
    assert_run!(src, "1\n2\n");
}

#[test]
fn pipelines_into_function_values() {
    assert_wasm!(
        r#"
pub fn main(double: fn(Int) -> Int) {
  let x = 1 |> double |> fn(a) { a + 1 } |> adder(2)
  { x |> double } + { 3 |> double }
}

fn adder(x: Int) -> fn(Int) -> Int {
  fn(y) { x + y }
}
"#
    );
}
