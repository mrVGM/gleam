// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/flow-control/tail-calls/
#[test]
fn tour_tail_calls() {
    let src = r#"
pub fn main() {
  echo factorial(5)
  echo factorial(7)
}

pub fn factorial(x: Int) -> Int {
  // The public function calls the private tail recursive function
  factorial_loop(x, 1)
}

fn factorial_loop(x: Int, accumulator: Int) -> Int {
  case x {
    0 -> accumulator
    1 -> accumulator

    // The last thing this function does is call itself
    // In the previous lesson the last thing it did was multiply two ints
    _ -> factorial_loop(x - 1, accumulator * x)
  }
}
"#;
    assert_wasm!(src);
    assert_run!(src, "120\n5040\n");
}

#[test]
fn only_the_last_call_is_a_tail_call() {
    assert_wasm!(
        r#"
pub fn main(f: fn(Int) -> Int, x: Int) {
  f(x)
  let y = main(f, x)
  let g = fn(z) { f(f(z)) }
  case f(x) {
    0 -> {
      let _ = f(1)
      main(f, f(x))
    }
    1 -> f(y) + 1
    2 -> echo f(2)
    3 -> x |> f |> g
    _ -> f(3)
  }
}

pub fn ending_with_let(x: Int) {
  let y = ending_with_let(x)
}
"#
    );
}

#[test]
fn calls_in_operands_of_boolean_operators() {
    assert_wasm!(
        r#"
pub fn both(x: Bool) -> Bool { x && both(!x) }
pub fn either(x: Bool) -> Bool { both(x) || either(x) }
pub fn neither(x: Bool) -> Bool { !{ x || neither(x) } }
"#
    );
}
