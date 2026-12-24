use crate::webassembly::tests::assert_wasm;

#[test]
fn argument_types() {
    assert_wasm!(
        r#"
pub type Person {
  Person(name: String)
}

pub fn main(
  a: Int,
  b: Float,
  c: String,
  d: Bool,
  e: Nil,
  f: List(Int),
  g: Person,
) -> Int {
  1
}
"#
    );
}

#[test]
fn discarded_argument() {
    assert_wasm!(
        r#"
pub fn main(_unused: Int) -> Int {
  1
}
"#
    );
}

#[test]
fn blocks_are_numbered_per_function() {
    assert_wasm!(
        r#"
pub fn first() -> Int {
  1
}

pub fn second() -> Int {
  2
}
"#
    );
}
