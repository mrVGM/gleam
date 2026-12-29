// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/basics/floats/
#[test]
fn tour_floats() {
    let src = r#"
pub fn main() {
  // Float arithmetic
  echo 1.0 +. 1.5
  echo 5.0 -. 1.5
  echo 5.0 /. 2.5
  echo 3.0 *. 3.5

  // Float comparisons
  let one = 1.0
  echo 2.2 >. one
  echo 2.2 <. one
  echo 2.2 >=. one
  echo 2.2 <=. one

  // Equality works for any type
  echo 3.0 == 1.5 *. 2.0
  echo 2.1 == 1.2 +. 1.0

  // Division by zero is not an error
  echo 3.14 /. 0.0
}
"#;
    assert_wasm!(src);
    assert_run!(
        src,
        "2.50000\n3.50000\n2.00000\n10.50000\n\
         True\nFalse\nTrue\nFalse\nTrue\nFalse\n0.00000\n"
    );
}

// https://tour.gleam.run/basics/assignments/
#[test]
fn tour_assignments() {
    let src = r#"
pub fn main() {
  let x = "Original"
  echo x

  // Assign `y` to the value of `x`
  let y = x
  echo y

  // Assign `x` to a new value
  let x = "New"
  echo x

  // The `y` still refers to the original value
  echo y
}
"#;
    assert_wasm!(src);
    assert_run!(src, "\"Original\"\n\"Original\"\n\"New\"\n\"Original\"\n");
}

#[test]
fn arguments() {
    assert_wasm!(
        r#"
pub fn main(a: Int, b: Int) {
  a - b
}
"#
    );
}

#[test]
fn shadowed_argument() {
    assert_wasm!(
        r#"
pub fn main(x: Int) {
  let x = x + 1
  let x = x * 2
  x
}
"#
    );
}

#[test]
fn shadowed_names_do_not_clash() {
    assert_wasm!(
        r#"
pub fn main() {
  let x = 1
  let x_1 = 2
  let x = 3
  x + x_1
}
"#
    );
}

#[test]
fn function_ending_with_let() {
    assert_wasm!(
        r#"
pub fn main() {
  let x = 1
}
"#
    );
}

// https://tour.gleam.run/basics/discard-patterns/
#[test]
fn tour_discard_patterns() {
    let src = r#"
pub fn main() {
  // This variable is never used
  let _score = 1000
}
"#;
    assert_wasm!(src);
    assert_run!(src, "");
}

// https://tour.gleam.run/basics/type-annotations/
#[test]
fn tour_type_annotations() {
    let src = r#"
pub fn main() {
  let _name: String = "Gleam"

  let _is_cool: Bool = True

  let _version: Int = 1
}
"#;
    assert_wasm!(src);
    assert_run!(src, "");
}

#[test]
fn discarded_values_are_still_evaluated() {
    assert_wasm!(
        r#"
pub fn main(x: Int) {
  let _ = echo x
  let _x = x + 1
  x
}
"#
    );
}
