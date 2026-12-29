// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/basics/lists/
#[test]
fn tour_lists() {
    let src = r#"
pub fn main() {
  let ints = [1, 2, 3]

  echo ints

  // Immutably prepend
  echo [-1, 0, ..ints]

  // Uncomment this to see the error
  // echo ["zero", ..ints]

  // The original lists are unchanged
  echo ints
}
"#;
    assert_wasm!(src);
    assert_run!(src, "Internal List\nInternal List\nInternal List\n");
}

#[test]
fn empty_list() {
    assert_wasm!(
        r#"
pub fn main() -> List(Int) {
  []
}
"#
    );
}

#[test]
fn nested_lists_and_compound_elements() {
    assert_wasm!(
        r#"
pub fn main(x: Int) {
  [[x + 1, { x * 2 }], [], [3, ..[4, 5]]]
}
"#
    );
}
