use crate::webassembly::tests::assert_wasm;

// https://tour.gleam.run/advanced-features/bool-assert/
#[test]
fn tour_bool_assert() {
    assert_wasm!(
        r#"
pub fn main() {
  assert add(1, 2) == 3

  assert add(1, 2) < add(1, 3)

  assert add(6, 2) == add(2, 6) as "Addition should be commutative"

  assert add(2, 2) == 5
}

fn add(a: Int, b: Int) -> Int {
  a + b
}
"#
    );
}

#[test]
fn conditions_and_messages() {
    assert_wasm!(
        r#"
pub fn main(x: Bool, name: String) -> Int {
  assert x
  assert !x && is_valid(name) as { "Invalid: " <> name }
  1
}

fn is_valid(name: String) -> Bool {
  assert name != ""
  True
}
"#
    );
}
