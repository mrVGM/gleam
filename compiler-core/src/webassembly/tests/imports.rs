// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/basics/modules/
#[test]
fn qualified_and_aliased_functions() {
    assert_wasm!(
        ("app/math", "pub fn add(a: Int, b: Int) { echo a + b }"),
        ("app/text", "pub fn shout(text: String) { echo text <> \"!\" }"),
        r#"
import app/math
import app/text as words

pub fn main() {
  let _ = words.shout("hi")
  math.add(1, 2)
}
"#,
        "\"hi!\"\n3\n"
    );
}

// https://tour.gleam.run/basics/unqualified-imports/
#[test]
fn unqualified_functions() {
    assert_wasm!(
        ("app/math", "pub fn add(a: Int, b: Int) { echo a + b }"),
        r#"
import app/math.{add, add as plus}

fn sub(a, b) { a - b }

pub fn main() {
  sub(add(1, 2), plus(3, 4))
}
"#,
        "3\n7\n"
    );
}

#[test]
fn functions_as_values_and_in_pipelines() {
    assert_wasm!(
        (
            "app/math",
            "pub fn add(a: Int, b: Int) { echo a + b }\npub fn double(a: Int) { echo a * 2 }"
        ),
        r#"
import app/math

pub fn main() {
  let f = math.double
  1 |> math.add(2) |> math.double |> f
}
"#,
        "3\n6\n12\n"
    );
}

#[test]
fn imported_constants() {
    assert_wasm!(
        ("app/config", "pub const limit = 10\npub fn check(x: Int) { x }"),
        r#"
import app/config.{limit}

pub const limits = [config.limit, limit]

pub const check = config.check

pub fn main(x: Int) {
  case x {
    _ if x > config.limit -> config.limit
    _ if x == limit -> limit
    _ -> 0
  }
}
"#
    );
}

#[test]
fn imported_records() {
    assert_wasm!(
        ("app/shape", "pub type Shape { Empty Rect(width: Int, height: Int) }"),
        r#"
import app/shape.{Rect}

pub const square = shape.Rect(1, 1)

pub fn main(s: shape.Shape) {
  let make = shape.Rect
  case s {
    shape.Empty -> shape.Rect(height: 2, width: 1)
    Rect(width: 3, ..) as rect -> shape.Rect(..rect, height: 4)
    shape.Rect(width:, ..) if width == 5 -> make(5, 6)
    _ -> shape.Empty
  }
}
"#
    );
}

#[test]
fn qualified_prelude_values() {
    let src = r#"
import gleam

pub fn main() {
  #(gleam.True, gleam.False, gleam.Nil, gleam.Ok(1), gleam.Error)
}
"#;
    assert_wasm!(src);
    assert_run!(src, "");
}
