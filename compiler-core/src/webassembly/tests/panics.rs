// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use wasmtime::Trap;

use crate::webassembly::tests::{Run, assert_wasm, run_gleam};

// https://tour.gleam.run/advanced-features/todo/
#[test]
fn tour_todo() {
    let src = r#"
pub fn main() {
  todo as "I haven't written this code yet!"
}

pub fn todo_without_reason() {
  todo
}
"#;
    assert_wasm!(src);
    let run = run_gleam(src);
    let trap = Some(Trap::UnreachableCodeReached);
    let output = "panic: I haven't written this code yet!\n".into();
    assert_eq!(run, Run { output, trap });
}

// Simplified from https://tour.gleam.run/advanced-features/panic/
// `io.println` is replaced with `echo`.
#[test]
fn tour_panic() {
    let src = r#"
pub fn main() {
  print_score(10)
  print_score(100_000)
  print_score(-1)
}

pub fn print_score(score: Int) {
  case score {
    score if score > 1000 -> echo "High score!"
    score if score > 0 -> echo "Still working on it"
    _ -> panic as "Scores should never be negative!"
  }
}
"#;
    assert_wasm!(src);
    let run = run_gleam(src);
    let output = "\"Still working on it\"
\"High score!\"
panic: Scores should never be negative!
"
    .into();
    let trap = Some(Trap::UnreachableCodeReached);
    assert_eq!(run, Run { output, trap });
}

#[test]
fn messages() {
    assert_wasm!(
        r#"
pub fn main(reason: String) -> Int {
  case reason {
    "" -> panic
    "a" -> todo as message(reason)
    _ -> 1 + panic as { "Failed: " <> reason }
  }
}

fn message(reason: String) -> String {
  reason
}

pub fn empty() -> Int {}
"#
    );
}
