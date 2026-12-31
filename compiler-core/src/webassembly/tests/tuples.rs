// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/data-types/tuples/
#[test]
fn tour_tuples() {
    let src = r#"
pub fn main() {
  let triple = #(1, 2.2, "three")
  echo triple

  let #(a, _, _) = triple
  echo a
  echo triple.1
}
"#;
    assert_wasm!(src);
    assert_run!(src, "#(1, 2.2, \"three\")\n1\n2.2\n");
}

#[test]
fn tuple_patterns_guards_and_constants() {
    assert_wasm!(
        r#"
const origin = #(0, 0)

pub fn main(point: #(Int, Int)) -> #(Int, Int) {
  case point {
    #(0, y) -> #(y, 0)
    #(_, _) as p if p.0 > origin.1 && p.1 == 1 -> p
    _ -> origin
  }
}
"#
    );
}

#[test]
fn nested_destructuring() {
    assert_wasm!(
        r#"
pub fn main(x: Int) {
  let #(#(a, _), b) as all = #(#(x, 1), 2)
  let x = {
    let #(x, _) = all
    x
  }
  let #(c, _) = x
  a + b + c
}
"#
    );
}

#[test]
fn destructuring_as_the_last_statement() {
    assert_wasm!(
        r#"
pub fn in_a_function(x: Int) -> #(Int, Int) {
  let #(a, _) = in_a_function(x)
}

pub fn in_a_block(x: #(Int, Int)) {
  let y = {
    let #(a, _) = x
  }
  y.1
}

pub fn in_an_anonymous_function(x: Int) {
  fn() {
    let #(a, _) = #(x, 1)
  }
}
"#
    );
}

#[test]
fn destructuring_before_other_statements() {
    assert_wasm!(
        r#"
pub fn before_a_call(x: Int) -> #(Int, Int) {
  let #(a, _) = before_a_call(x)
  before_a_call(a)
}

pub fn without_variables(x: #(Int, Int)) {
  let #(_, _) = x
  x.0
}
"#
    );
}
