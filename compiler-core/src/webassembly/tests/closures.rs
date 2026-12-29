// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/functions/anonymous-functions/
#[test]
fn tour_anonymous_functions() {
    let src = r#"
pub fn main() {
  // Assign an anonymous function to a variable
  let add_one = fn(a) { a + 1 }
  echo twice(1, add_one)

  // Pass an anonymous function as an argument
  echo twice(1, fn(a) { a * 2 })

  let secret_number = 42
  // This anonymous function always returns 42
  let secret = fn() { secret_number }
  echo secret()
}

fn twice(argument: Int, my_function: fn(Int) -> Int) -> Int {
  my_function(my_function(argument))
}
"#;
    assert_wasm!(src);
    assert_run!(src, "3\n4\n42\n");
}

// https://tour.gleam.run/functions/function-captures/
#[test]
fn tour_function_captures() {
    let src = r#"
pub fn main() {
  // These two statements are equivalent
  let add_one_v1 = fn(x) { add(1, x) }
  let add_one_v2 = add(1, _)

  echo add_one_v1(10)
  echo add_one_v2(10)
}

fn add(a: Int, b: Int) -> Int {
  a + b
}
"#;
    assert_wasm!(src);
    assert_run!(src, "11\n11\n");
}

#[test]
fn nested_functions_pass_on_captures() {
    assert_wasm!(
        r#"
pub fn main(a: Int) {
  let b = 2
  fn(c: Int) { fn() { a + b + c + a } }
}
"#
    );
}

#[test]
fn shadowing_inside_an_anonymous_function() {
    assert_wasm!(
        r#"
pub fn main(a: Int) {
  let x = 1
  let f = fn(a: Int) {
    let y = x
    let x = a
    x + y
  }
  f(a) + x
}
"#
    );
}
