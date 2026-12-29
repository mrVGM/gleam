// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/flow-control/list-recursion/
#[test]
fn tour_list_recursion() {
    let src = r#"
pub fn main() {
  let sum = sum_list([18, 56, 35, 85, 91], 0)
  echo sum
}

fn sum_list(list: List(Int), total: Int) -> Int {
  case list {
    [first, ..rest] -> sum_list(rest, total + first)
    [] -> total
  }
}
"#;
    assert_wasm!(src);
    assert_run!(src, "285\n");
}

// Simplified from https://tour.gleam.run/flow-control/list-patterns/
// The random list is replaced with an argument.
#[test]
fn tour_list_patterns() {
    let src = r#"
pub fn main(x: List(Int)) {
  let result = case x {
    [] -> "Empty list"
    [1] -> "List of just 1"
    [4, ..] -> "List starting with 4"
    [_, _] -> "List of 2 elements"
    _ -> "Some other list"
  }
  echo result
}
"#;
    assert_wasm!(src);
    let src = src.replace("pub fn main", "fn run");
    assert_run!(
        &format!("{src}\npub fn main() {{ run([]) run([1]) run([4, 1]) run([1, 4]) run([1, 2, 3]) }}"),
        r#""Empty list"
"List of just 1"
"List starting with 4"
"List of 2 elements"
"Some other list"
"#
    );
}

#[test]
fn nested_lists_and_non_empty_first() {
    assert_wasm!(
        r#"
pub fn main(x: List(List(Int))) {
  case x {
    [[first, ..], ..rest] -> [[first], ..rest]
    _ -> x
  }
}
"#
    );
}
