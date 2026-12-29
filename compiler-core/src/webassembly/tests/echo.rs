// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/basics/ints/
#[test]
fn tour_ints() {
    let src = r#"
pub fn main() {
  // Int arithmetic
  echo 1 + 1
  echo 5 - 1
  echo 5 / 2
  echo 3 * 3
  echo 5 % 2

  // Int comparisons
  echo 3 > 1 + 1
  echo 2 < 1 - 1
  echo 8 >= 1 + 3
  echo 8 <= 5 - 3

  // Equality works for any type
  echo 2 == 1 + 1
  echo 2 == 1 - 1
}
"#;
    assert_wasm!(src);
    assert_run!(src, "2\n4\n2\n9\n1\nTrue\nFalse\nTrue\nFalse\nTrue\nFalse\n");
}

// https://tour.gleam.run/basics/number-formats/
#[test]
fn tour_number_formats() {
    let src = r#"
pub fn main() {
  // Underscores
  echo 1_000_000
  echo 10_000.01

  // Binary, octal, and hex Int literals
  echo 0b00001111
  echo 0o17
  echo 0xF

  // Scientific notation Float literals
  echo 7.0e7
  echo 3.0e-4
}
"#;
    assert_wasm!(src);
    assert_run!(src, "1000000\n10000.01000\n15\n15\n15\n70000000.00000\n0.00030\n");
}

// https://tour.gleam.run/basics/equality/
#[test]
fn tour_equality() {
    let src = r#"
pub fn main() {
  echo 100 == 50 + 50
  echo 1.5 != 0.1 *. 10.0
}
"#;
    assert_wasm!(src);
    assert_run!(src, "True\nTrue\n");
}

#[test]
fn echo_inside_an_expression() {
    assert_wasm!(
        r#"
pub fn main() {
  1 + echo 2
}
"#
    );
}
