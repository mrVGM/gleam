// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

#[test]
fn int() {
    assert_wasm!(
        r#"
pub fn main() -> Int {
  5
}
"#
    );
}

#[test]
fn float() {
    assert_wasm!(
        r#"
pub fn main() -> Float {
  1.5
}
"#
    );
}

#[test]
fn string() {
    assert_wasm!(
        r#"
pub fn main() -> String {
  "Hello, Joe!"
}
"#
    );
}

// https://tour.gleam.run/basics/strings/
#[test]
fn tour_strings() {
    let src = r#"
pub fn main() {
  // String literals
  echo "👩‍💻 こんにちは Gleam 🏳️‍🌈"
  echo "multi
    line
    string"
  echo "\u{1F600}"

  // Double quote can be escaped
  echo "\"X\" marks the spot"

  // String concatenation
  echo "One " <> "Two"
}
"#;
    assert_wasm!(src);
    assert_run!(
        src,
        r#""👩‍💻 こんにちは Gleam 🏳️‍🌈"
"multi\n    line\n    string"
"😀"
"\"X\" marks the spot"
"One Two"
"#
    );
}

#[test]
fn string_escapes() {
    assert_wasm!(
        r#"
pub fn main() {
  "a\\n b\n c\t d\r e\f f\u{0} (g)"
}
"#
    );
}

// https://tour.gleam.run/basics/bools/
#[test]
fn tour_bools() {
    let src = r#"
pub fn main() {
  // Bool operators
  echo True && False
  echo True && True
  echo False || False
  echo False || True
}
"#;
    assert_wasm!(src);
    assert_run!(src, "False\nTrue\nFalse\nTrue\n");
}
