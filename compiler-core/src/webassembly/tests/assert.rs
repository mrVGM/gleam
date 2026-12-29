// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use wasmtime::Trap;

use crate::webassembly::tests::{Run, assert_wasm, run_gleam};

// https://tour.gleam.run/advanced-features/bool-assert/
#[test]
fn tour_bool_assert() {
    let src = r#"
pub fn main() {
  assert add(1, 2) == 3

  assert add(1, 2) < add(1, 3)

  assert add(6, 2) == add(2, 6) as "Addition should be commutative"

  assert add(2, 2) == 5
}

fn add(a: Int, b: Int) -> Int {
  a + b
}
"#;
    assert_wasm!(src);
    // The last assertion is false.
    let run = run_gleam(src);
    let trap = Some(Trap::UnreachableCodeReached);
    assert_eq!(run, Run { output: "panic: Assertion failed.\n".into(), trap });
}

#[test]
fn conditions_and_messages() {
    assert_wasm!(
        r#"
pub fn main(x: Bool, name: String) -> Int {
  assert x
  assert !x && is_valid(name) as { "Invalid: " <> name }
  1
}

fn is_valid(name: String) -> Bool {
  assert name != ""
  True
}
"#
    );
}
