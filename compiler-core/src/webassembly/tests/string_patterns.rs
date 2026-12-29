// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/flow-control/string-patterns/
#[test]
fn tour_string_patterns() {
    let src = r#"
pub fn main() {
  echo get_name("Hello, Joe")
  echo get_name("Hello, Mike")
  echo get_name("System still working?")
}

fn get_name(x: String) -> String {
  case x {
    "Hello, " <> name -> name
    _ -> "Unknown"
  }
}
"#;
    assert_wasm!(src);
    assert_run!(src, "\"Joe\"\n\"Mike\"\n\"Unknown\"\n");
}

#[test]
fn nested_prefixes_and_escapes() {
    assert_wasm!(
        r#"
pub fn main(x: String) {
  case x {
    "a\nb" -> "1"
    "a\n" <> rest -> rest
    "c" as letter <> rest -> rest <> letter
    "d" <> _ -> x
    all -> all
  }
}
"#
    );
}
