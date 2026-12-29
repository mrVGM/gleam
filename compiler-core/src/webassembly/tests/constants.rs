// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/basics/constants/
#[test]
fn tour_constants() {
    let src = r#"
const ints: List(Int) = [1, 2, 3]

const floats = [1.1, 2.2, 3.3]

pub fn main() {
  echo ints
  echo ints == [1, 2, 3]

  echo floats
  echo floats == [1.1, 2.2, 3.3]
}
"#;
    assert_wasm!(src);
    assert_run!(src, "Internal List\nTrue\nInternal List\nTrue\n");
}

#[test]
fn constants_using_other_constants() {
    assert_wasm!(
        r#"
pub const greeting = "Hello, " <> name

pub const numbers = [0, ..rest]

const name = "Joe\n"

const rest = [1, 2]

pub const enabled = True
"#
    );
}

#[test]
fn variable_shadowing_a_constant() {
    let src = r#"
const x = 1

pub fn main() {
  let y = x
  let x = 2
  x + y
}
"#;
    assert_wasm!(src);
    assert_run!(src, "");
}
