// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/advanced-features/external-gleam-fallbacks/
#[test]
fn tour_external_gleam_fallbacks() {
    let src = r#"
@external(erlang, "lists", "reverse")
pub fn reverse_list(items: List(e)) -> List(e) {
  tail_recursive_reverse(items, [])
}

fn tail_recursive_reverse(items: List(e), reversed: List(e)) -> List(e) {
  case items {
    [] -> reversed
    [first, ..rest] -> tail_recursive_reverse(rest, [first, ..reversed])
  }
}

pub fn main() {
  echo reverse_list([1, 2, 3, 4, 5])
  echo reverse_list(["a", "b", "c", "d", "e"])
}
"#;
    assert_wasm!(src);
    assert_run!(src, "Internal List\nInternal List\n");
}

/// A package can have such functions, as long as the program doesn't use them.
#[test]
fn functions_without_an_implementation() {
    assert_run!(
        ("other", r#"
@external(erlang, "other", "value")
@external(javascript, "./other.mjs", "value")
pub fn value() -> Int

pub const function = value

pub fn uses_value() { value() + 1 }

pub fn uses_function() { fn() { function() } }

pub fn works() { 42 }
"#),
        r#"
import other

pub fn main() { echo other.works() }
"#,
        "42\n"
    );
}
