// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// Simplified from https://tour.gleam.run/advanced-features/use/
// The functions of `gleam/result` are defined in the module.
#[test]
fn tour_use() {
    let src = r#"
pub fn main() {
  let _ = echo with_use()
  let _ = echo without_use()
}

pub fn with_use() -> Result(String, Nil) {
  use username <- try(get_username())
  use password <- try(get_password())
  use greeting <- map(log_in(username, password))
  greeting <> ", " <> username
}

pub fn without_use() -> Result(String, Nil) {
  try(get_username(), fn(username) {
    try(get_password(), fn(password) {
      map(log_in(username, password), fn(greeting) {
        greeting <> ", " <> username
      })
    })
  })
}

fn try(result: Result(a, e), f: fn(a) -> Result(b, e)) -> Result(b, e) {
  case result {
    Ok(x) -> f(x)
    Error(e) -> Error(e)
  }
}

fn map(result: Result(a, e), f: fn(a) -> b) -> Result(b, e) {
  case result {
    Ok(x) -> Ok(f(x))
    Error(e) -> Error(e)
  }
}

fn get_username() -> Result(String, Nil) {
  Ok("alice")
}

fn get_password() -> Result(String, Nil) {
  Ok("hunter2")
}

fn log_in(_username: String, _password: String) -> Result(String, Nil) {
  Ok("Welcome")
}
"#;
    assert_wasm!(src);
    assert_run!(src, "Ok(\"Welcome, alice\")\nOk(\"Welcome, alice\")\n");
}

#[test]
fn use_with_patterns_and_without_arguments() {
    assert_wasm!(
        r#"
pub fn main(x: Int) -> Int {
  use <- run
  use #(a, _), b <- both(#(x, 2))
  a + b + x
}

fn run(f: fn() -> a) -> a {
  f()
}

fn both(pair: #(Int, Int), f: fn(#(Int, Int), Int) -> Int) -> Int {
  f(pair, 3)
}
"#
    );
}
