// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/basics/blocks/
#[test]
fn tour_blocks() {
    let src = r#"
pub fn main() {
  let fahrenheit = {
    let degrees = 64
    degrees
  }
  // echo degrees
  //      ^^^^^^^ This will not compile

  // Changing order of evaluation
  let celsius = { fahrenheit - 32 } * 5 / 9
  echo celsius
}
"#;
    assert_wasm!(src);
    assert_run!(src, "17\n");
}

#[test]
fn variables_of_a_block_are_not_visible_after_it() {
    assert_wasm!(
        r#"
pub fn main(x: Int) {
  let y = {
    let x = x + 1
    x * 2
  }
  x + y
}
"#
    );
}

#[test]
fn blocks_are_numbered_in_source_order() {
    assert_wasm!(
        r#"
pub fn main() {
  {
    let a = 1
    a
  }
  - {
    let a = 2
    { a * 3 }
  }
}
"#
    );
}
