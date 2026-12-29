// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/functions/generic-functions/
#[test]
fn tour_generic_functions() {
    let src = r#"
pub fn main() {
  let add_one = fn(x) { x + 1 }
  let exclaim = fn(x) { x <> "!" }

  // Invalid, Int and String are not the same type
  // twice(10, exclaim)

  // Here the type variable is replaced by the type Int
  echo twice(10, add_one)

  // Here the type variable is replaced by the type String
  echo twice("Hello", exclaim)
}

// The name `value` refers to the same type multiple times
fn twice(argument: value, my_function: fn(value) -> value) -> value {
  my_function(my_function(argument))
}
"#;
    assert_wasm!(src);
    assert_run!(src, "12\n\"Hello!!\"\n");
}

#[test]
fn inferred_generic_types() {
    let src = r#"
pub fn main() {
  identity(fn(x) { x })(1)
}

fn identity(x) {
  x
}

pub fn first(a, _b) {
  a
}

pub fn wrap(x: a) -> List(a) {
  [x]
}
"#;
    assert_wasm!(src);
    assert_run!(src, "");
}
