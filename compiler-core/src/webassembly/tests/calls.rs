// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/functions/functions/
#[test]
fn tour_functions() {
    let src = r#"
pub fn main() {
  echo double(10)
}

fn double(a: Int) -> Int {
  multiply(a, 2)
}

fn multiply(a: Int, b: Int) -> Int {
  a * b
}
"#;
    assert_wasm!(src);
    assert_run!(src, "20\n");
}

// https://tour.gleam.run/functions/labelled-arguments/
#[test]
fn tour_labelled_arguments() {
    let src = r#"
pub fn main() {
  // Without using labels
  echo calculate(1, 2, 3)

  // Using the labels
  echo calculate(1, add: 2, multiply: 3)

  // Using the labels in a different order
  echo calculate(1, multiply: 3, add: 2)
}

fn calculate(value: Int, add addend: Int, multiply multiplier: Int) {
  value * multiplier + addend
}
"#;
    assert_wasm!(src);
    assert_run!(src, "5\n5\n5\n");
}

// https://tour.gleam.run/functions/label-shorthand-syntax/
#[test]
fn tour_label_shorthand_syntax() {
    let src = r#"
pub fn main() {
  let quantity = 5.0
  let unit_price = 10.0
  let discount = 0.2

  // Using the regular label syntax
  echo calculate_total_cost(
    quantity: quantity,
    unit_price: unit_price,
    discount: discount,
  )

  // Using the shorthand syntax
  echo calculate_total_cost(quantity:, unit_price:, discount:)
}

fn calculate_total_cost(
  quantity quantity: Float,
  unit_price price: Float,
  discount discount: Float,
) -> Float {
  let subtotal = quantity *. price
  let discount = subtotal *. discount
  subtotal -. discount
}
"#;
    assert_wasm!(src);
    assert_run!(src, "40.00000\n40.00000\n");
}

#[test]
fn nested_calls_and_compound_arguments() {
    assert_wasm!(
        r#"
pub fn main(x: Int) {
  add(add(x, 1), { zero() * 2 })
}

fn add(a: Int, b: Int) -> Int {
  a + b
}

fn zero() -> Int {
  0
}
"#
    );
}
