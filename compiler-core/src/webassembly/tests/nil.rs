// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/functions/deprecations/
#[test]
fn tour_deprecations() {
    let src = r#"
pub fn main() {
  echo old_function()
  echo new_function()
}

@deprecated("Use new_function instead")
fn old_function() {
  Nil
}

fn new_function() {
  Nil
}
"#;
    assert_wasm!(src);
    assert_run!(src, "Nil\nNil\n");
}

// Simplified from https://tour.gleam.run/data-types/nil/
// `io.println` is replaced with a function of the module.
#[test]
fn tour_nil() {
    let src = r#"
const nothing = Nil

pub fn main() {
  let x = Nil
  echo x

  // let y: List(String) = Nil

  let result = ignore("Hello!")
  echo result == nothing
}

fn ignore(_message: String) -> Nil {
  Nil
}
"#;
    assert_wasm!(src);
    assert_run!(src, "Nil\nTrue\n");
}
