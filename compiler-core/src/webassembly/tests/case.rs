use crate::webassembly::tests::assert_wasm;

// Simplified from https://tour.gleam.run/flow-control/case-expressions/
// `int.random` is replaced with a function of the module.
#[test]
fn tour_case_expressions() {
    assert_wasm!(
        r#"
pub fn main() {
  let x = number()
  echo x

  let result = case x {
    // Match specific values
    0 -> "Zero"
    1 -> "One"

    // Match any other value
    _ -> "Other"
  }
  echo result
}

fn number() -> Int {
  3
}
"#
    );
}

// Simplified from https://tour.gleam.run/flow-control/variable-patterns/
// The functions of `gleam/int` are replaced with functions of the module.
#[test]
fn tour_variable_patterns() {
    assert_wasm!(
        r#"
pub fn main() {
  let result = case number() {
    // Match specific values
    0 -> "Zero"
    1 -> "One"

    // Match any other value and assign it to a variable
    other -> "It is " <> describe(other)
  }
  echo result
}

fn number() -> Int {
  3
}

fn describe(_number: Int) -> String {
  "a number"
}
"#
    );
}

#[test]
fn matching_on_other_plain_values() {
    assert_wasm!(
        r#"
pub fn bool(x: Bool) {
  case x {
    True -> 1
    False -> 0
  }
}

pub fn bool_with_catch_all(x: Bool) {
  case x {
    False -> 0
    _ -> 1
  }
}

pub fn nil(x: Nil) {
  case x {
    Nil -> 1
  }
}

pub fn float(x: Float) {
  case x {
    1.5 -> 1
    _ -> 0
  }
}

pub fn string(x: String) {
  case x {
    "a\n" -> 1
    _ -> 0
  }
}
"#
    );
}

#[test]
fn variables_of_a_clause_are_not_visible_after_it() {
    assert_wasm!(
        r#"
pub fn main(x: Int) {
  let y = 1
  let z = case x + 1 {
    0 -> y
    y -> case y * 2 {
      4 -> x
      x -> x + y
    }
  }
  x + y + z
}
"#
    );
}
