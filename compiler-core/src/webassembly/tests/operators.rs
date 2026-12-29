// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::assert_wasm;

#[test]
fn int_arithmetic() {
    assert_wasm!(
        r#"
pub fn add() { 1 + 2 }
pub fn subtract() { 1 - 2 }
pub fn multiply() { 1 * 2 }
pub fn divide() { 1 / 2 }
pub fn remainder() { 1 % 2 }
"#
    );
}

#[test]
fn float_arithmetic() {
    assert_wasm!(
        r#"
pub fn add() { 1.0 +. 2.0 }
pub fn subtract() { 1.0 -. 2.0 }
pub fn multiply() { 1.0 *. 2.0 }
pub fn divide() { 1.0 /. 2.0 }
"#
    );
}

#[test]
fn int_comparison() {
    assert_wasm!(
        r#"
pub fn less() { 1 < 2 }
pub fn less_or_equal() { 1 <= 2 }
pub fn greater() { 1 > 2 }
pub fn greater_or_equal() { 1 >= 2 }
"#
    );
}

#[test]
fn float_comparison() {
    assert_wasm!(
        r#"
pub fn less() { 1.0 <. 2.0 }
pub fn less_or_equal() { 1.0 <=. 2.0 }
pub fn greater() { 1.0 >. 2.0 }
pub fn greater_or_equal() { 1.0 >=. 2.0 }
"#
    );
}

#[test]
fn equality() {
    assert_wasm!(
        r#"
pub fn equal() { 1 == 2 }
pub fn not_equal() { 1 != 2 }
"#
    );
}

#[test]
fn boolean_logic() {
    assert_wasm!(
        r#"
pub fn and() { 1 < 2 && 3 < 4 }
pub fn or() { 1 < 2 || 3 < 4 }
"#
    );
}

#[test]
fn string_concatenation() {
    assert_wasm!(
        r#"
pub fn main() { "Hello, " <> "Joe!" }
"#
    );
}

#[test]
fn nested_operators_keep_their_order() {
    assert_wasm!(
        r#"
pub fn main() { 1 - 2 * 3 - 4 }
"#
    );
}

#[test]
fn negation() {
    assert_wasm!(
        r#"
pub fn main(x: Int, y: Bool) {
  echo -x
  echo -{ x + 1 } * 2
  echo !y
  !{ y || x > 1 }
}
"#
    );
}

#[test]
fn variables_in_the_right_operand() {
    assert_wasm!(
        r#"
pub fn main(x: Int) {
  let y = 1
  x > y && {
    let y = 2
    x < y
  } || x == y
}
"#
    );
}
