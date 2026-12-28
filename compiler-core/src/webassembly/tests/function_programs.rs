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
