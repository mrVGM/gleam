// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use wasmtime::Trap;

use crate::webassembly::tests::{Run, assert_wasm, run_gleam};

// https://tour.gleam.run/advanced-features/let-assert/
#[test]
fn tour_let_assert() {
    let src = r#"
pub fn main() {
  let a = unsafely_get_first_element([123])
  echo a

  let b = unsafely_get_first_element([])
  echo b
}

pub fn unsafely_get_first_element(items: List(a)) -> a {
  // This will panic if the list is empty.
  // A regular `let` would not permit this partial pattern
  let assert [first, ..] = items as "List should not be empty"
  first
}
"#;
    assert_wasm!(src);
    let run = run_gleam(src);
    let trap = Some(Trap::UnreachableCodeReached);
    let output = "123\npanic: List should not be empty\n".into();
    assert_eq!(run, Run { output, trap });
}

#[test]
fn nested_patterns() {
    assert_wasm!(
        r#"
pub fn main(x: Result(#(Int, List(String)), Nil)) {
  let assert Ok(#(1, ["a" <> rest, _])) = x
  rest
}
"#
    );
}

#[test]
fn last_variants_and_literals() {
    assert_wasm!(
        r#"
pub fn main(x: Result(Int, String), y: Bool, z: List(Int)) {
  let assert Error(e) = x as { "not " <> "an error" }
  let assert False = y
  let assert [] = z
  let assert "b" as b = e
  let assert 5 = 5
  let assert whole = b
  whole
}
"#
    );
}

#[test]
fn pattern_that_never_matches() {
    assert_wasm!(
        r#"
pub fn main() {
  let assert Error(e) = Ok(10)
  e
}
"#
    );
}

#[test]
fn let_assert_as_the_last_statement() {
    assert_wasm!(
        r#"
pub fn can_match(x: Result(Int, Nil)) {
  let assert Ok(_) = x
}

pub fn never_matches() {
  let assert Error(_) = Ok(1)
}
"#
    );
}
