// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/functions/higher-order-functions/
#[test]
fn tour_higher_order_functions() {
    let src = r#"
pub fn main() {
  // Call a function with another function
  echo twice(1, add_one)

  // Functions can be assigned to variables
  let my_function = add_one
  echo my_function(100)
}

fn twice(argument: Int, passed_function: fn(Int) -> Int) -> Int {
  passed_function(passed_function(argument))
}

fn add_one(argument: Int) -> Int {
  argument + 1
}
"#;
    assert_wasm!(src);
    assert_run!(src, "3\n101\n");
}

#[test]
fn function_types_are_inferred() {
    let src = r#"
pub fn main() {
  apply(negate, 1)
}

fn apply(function, argument) {
  function(argument + 1) + 1
}

fn negate(x: Int) -> Int {
  0 - x
}
"#;
    assert_wasm!(src);
    assert_run!(src, "");
}

#[test]
fn calling_the_result_of_an_expression() {
    let src = r#"
const default = increment

pub fn main() {
  { choose() }(1) + choose()(2) + default(3)
}

fn choose() -> fn(Int) -> Int {
  increment
}

fn increment(x: Int) -> Int {
  x + 1
}
"#;
    assert_wasm!(src);
    assert_run!(src, "");
}
