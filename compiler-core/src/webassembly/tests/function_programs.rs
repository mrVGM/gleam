// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Runs programs that use functions as values.

use crate::webassembly::tests::assert_run;

/// They are arguments, variables, the results of calls and branches, and parts of other values.
#[test]
fn named_functions() {
    assert_run!(
        r#"
pub type Operation {
  Operation(name: String, run: fn(Int, Int) -> Int)
}

pub fn main() {
  let f = add_one
  echo f(100)
  echo twice(f, 1)
  echo choose(True)(5) + { choose(False) }(5)
  echo apply_all([f, double, add_one, f], 5)
  let #(first, second) = #(double, #(add_one, "text"))
  echo first(second.0(1))
  echo use_operation(Operation("subtract", subtract))
  add_one
}

fn add_one(x) {
  x + 1
}

fn double(x) {
  x * 2
}

fn subtract(a, b) {
  a - b
}

fn twice(f, x) {
  f(f(x))
}

fn choose(condition) {
  case condition {
    True -> add_one
    False -> double
  }
}

fn apply_all(functions, x) {
  case functions {
    [] -> x
    [f, ..rest] -> apply_all(rest, f(x))
  }
}

fn use_operation(operation: Operation) {
  echo operation.name
  operation.run(10, 3)
}
"#,
        "101\n3\n16\n14\n4\n\"subtract\"\n7\n"
    );
}

/// The function and its arguments print, so the output shows their order.
#[test]
fn function_runs_before_its_arguments() {
    assert_run!(
        r#"
pub fn main() {
  echo { echo "function" subtract }(echo 9, echo 4)
}

fn subtract(a, b) {
  a - b
}
"#,
        "\"function\"\n9\n4\n5\n"
    );
}

/// The call in `sum` is an operand, so all of them are running at the same time.
#[test]
fn recursion_through_a_function_value() {
    assert_run!(
        "
pub type Function {
  Function(fn(Int, Function) -> Int)
}

pub fn main() {
  echo sum(1000, Function(sum))
}

fn sum(n, function) {
  let Function(f) = function
  case n {
    0 -> 0
    _ -> n + f(n - 1, function)
  }
}
",
        "500500\n"
    );
}

/// The captures are arguments, variables and parts of patterns. `nested` passes them on through
/// functions that don't use all of them. In `shadow`, the names of the inner function are also
/// those of its captures.
#[test]
fn captures() {
    assert_run!(
        r#"
pub fn main() {
  echo adder(3)(4)
  let text = "a"
  let surround = fn(b, c) { text <> b <> c <> text }
  echo surround("x", "y")
  echo surround("p", surround("q", "r"))
  let #(name, number) = #("m", 7)
  let swapped = fn() { #(number, name) }
  echo swapped().1
  echo swapped().0
  echo case [5, 6] {
    [first, ..rest] -> fn() { first + sum(rest, 0) }
    _ -> fn() { 0 }
  }()
  echo nested(1)(2)(3)()
  echo shadow(10)
}

fn adder(x: Int) {
  fn(y) { x + y }
}

fn sum(list, total) {
  case list {
    [] -> total
    [x, ..rest] -> sum(rest, total + x)
  }
}

fn nested(a) {
  let b = a * 10
  fn(c) {
    let d = c * 100
    fn(e) {
      fn() { a + b + c + d + e }
    }
  }
}

fn shadow(a: Int) {
  let x = 1
  let f = fn(a: Int) {
    let y = x
    let x = a
    x + y
  }
  f(a + 1) + x + a
}
"#,
        "7\n\"axya\"\n\"apaqraa\"\n\"m\"\n7\n11\n216\n23\n"
    );
}

#[test]
fn function_captures_and_constructors() {
    assert_run!(
        r#"
pub type Pair {
  Pair(Int, String)
}

pub type Option(a) {
  Some(a)
  None
}

pub fn main() {
  echo subtract(10, _)(3)
  echo subtract(_, 10)(3)
  let pair = Pair(_, "second")
  echo show(pair(8))
  let make = Pair
  echo show(make(1, "2"))
  let some = Some
  echo unwrap(some("inside"), "none")
  echo unwrap(map(Some(2), fn(x) { x * 21 }), 0)
  echo unwrap(map(Some("a"), some), None) == Some("a")
}

fn subtract(a, b) {
  a - b
}

fn show(pair) {
  let Pair(number, text) = pair
  echo number
  text
}

fn unwrap(option, default) {
  case option {
    Some(x) -> x
    None -> default
  }
}

fn map(option, f) {
  case option {
    Some(x) -> Some(f(x))
    None -> None
  }
}
"#,
        "7\n-7\n8\n\"second\"\n1\n\"2\"\n\"inside\"\n42\nTrue\n"
    );
}

/// The values hold named and anonymous functions, with and without captures. `compose` captures
/// functions, and `fold` calls the same one several times.
#[test]
fn functions_that_hold_values_and_functions() {
    assert_run!(
        r#"
pub fn main() {
  let n = 7
  let functions = [add_one, subtract(_, 1), fn(x) { x * n }]
  echo apply_all(functions, 5)
  echo apply_all(functions, 6)
  let text = "a"
  let #(first, second) = #(add_one, fn(x) { x <> text })
  echo first(1)
  echo second("z")
  echo compose(add_one, compose(fn(x) { x * 2 }, add_one))(5)
  echo fold([1, 2, 3], text, fn(result, x) {
    result
    <> case x {
      1 -> "one"
      _ -> text
    }
  })
}

fn add_one(x) {
  x + 1
}

fn subtract(a, b) {
  a - b
}

fn apply_all(functions, x) {
  case functions {
    [] -> x
    [f, ..rest] -> apply_all(rest, f(x))
  }
}

fn compose(f, g) {
  fn(x) { g(f(x)) }
}

fn fold(list, result, f) {
  case list {
    [] -> result
    [x, ..rest] -> fold(rest, f(result, x), f)
  }
}
"#,
        "35\n42\n2\n\"za\"\n13\n\"aoneaa\"\n"
    );
}

/// Each function prints when it is created or called, so the output shows the order.
#[test]
fn anonymous_functions_run_in_order() {
    assert_run!(
        r#"
pub fn main() {
  let outer = {
    echo "outer"
    fn(a) {
      echo "inner"
      fn(b) { a - b }
    }
  }
  echo { outer(echo 1) }(echo 2)
  echo { echo "function" fn(a, b) { echo "body" a - b } }(echo 9, echo 4)
}
"#,
        "\"outer\"\n1\n\"inner\"\n2\n-1\n\"function\"\n9\n4\n\"body\"\n5\n"
    );
}

#[test]
fn pipelines_and_use() {
    assert_run!(
        "
pub fn main() {
  echo 1 |> add_one |> fn(a) { a * 10 } |> adder(5) |> subtract(100, _)
  echo with_use(4)
}

fn add_one(x) {
  x + 1
}

fn adder(x) {
  fn(y) { x + y }
}

fn subtract(a, b) {
  a - b
}

fn with_use(x) {
  use <- run
  use #(a, _), b <- both(#(x, 2))
  a + b + x
}

fn run(f) {
  f()
}

fn both(pair: #(Int, Int), f: fn(#(Int, Int), Int) -> Int) -> Int {
  f(pair, 3)
}
",
        "75\n11\n"
    );
}

/// The captures don't fit into the 16 slots that a new program stack has, so the call has to
/// make room for them.
#[test]
fn many_captures() {
    let variables: String = (0..40).map(|n| format!("  let x{n} = {n}\n")).collect();
    let sum = (0..40).map(|n| format!("x{n}")).collect::<Vec<_>>().join(" + ");
    assert_run!(
        &format!(
            "
pub fn main() {{
  echo create()(1000)
}}

fn create() {{
{variables}
  fn(a) {{ a + {sum} }}
}}
"
        ),
        "1780\n"
    );
}

/// Each step creates functions, and calls or passes on those of the step before. Without tail
/// calls, this would overflow the stack of wasm.
#[test]
fn tail_calls_of_function_values() {
    assert_run!(
        "
pub type Step {
  Step(fn(Int, #(Int, Int), Step) -> Nil)
}

pub fn main() {
  echo loop(100_000, fn(x) { x + 1 }, 0)
  even(100_001, #(1, 2), Step(odd))
}

fn loop(n, f, x) {
  case n {
    0 -> x
    _ -> {
      let k = f
      next(n - 1, fn(y) { k(y) }, f, f(x))
    }
  }
}

fn next(n, _, f, x) {
  loop(n, f, x)
}

fn even(n, state: #(Int, Int), step) {
  case n {
    0 -> {
      echo state.0
      Nil
    }
    _ -> {
      let Step(f) = step
      f(n - 1, state, Step(fn(n, new, step) { even(n, #(state.0, new.1), step) }))
    }
  }
}

fn odd(n, state: #(Int, Int), step) {
  case n {
    0 -> {
      echo state.1
      Nil
    }
    _ -> {
      let Step(f) = step
      f(n - 1, state, Step(odd))
    }
  }
}
",
        "100000\n2\n"
    );
}

/// Each function captures the one of the step before. The last one calls all of them in turn,
/// and each call frees the function that it calls.
#[test]
fn chain_of_functions() {
    assert_run!(
        "
pub fn main() {
  echo count(100_000, fn(x) { x })
}

fn count(n, next) {
  case n {
    0 -> next(0)
    _ -> count(n - 1, fn(x) { next(x + 1) })
  }
}
",
        "100000\n"
    );
}
