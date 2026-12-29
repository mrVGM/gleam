// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/flow-control/guards/
#[test]
fn tour_guards() {
    let src = r#"
pub fn main() {
  let numbers = [1, 2, 3, 4, 5]
  echo get_first_larger(numbers, 3)
  echo get_first_larger(numbers, 5)
}

fn get_first_larger(numbers: List(Int), limit: Int) -> Int {
  case numbers {
    [first, ..] if first > limit -> first
    [_, ..rest] -> get_first_larger(rest, limit)
    [] -> 0
  }
}
"#;
    assert_wasm!(src);
    assert_run!(src, "4\n0\n");
}

#[test]
fn guard_operators_and_scopes() {
    assert_wasm!(
        r#"
const limit = 10

pub fn main(x: Int, y: Bool) {
  case x + 1 {
    x if x == limit || { x > 3 && !y } -> x
    1 if y -> 1
    z if z != 2 -> x
    _ -> x
  }
}
"#
    );
}
