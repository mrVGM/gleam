use crate::webassembly::tests::assert_wasm;

// https://tour.gleam.run/advanced-features/opaque-types/
#[test]
fn tour_opaque_types() {
    assert_wasm!(
        r#"
pub fn main() {
  let positive = new(1)
  let zero = new(0)
  let negative = new(-1)

  echo to_int(positive)
  echo to_int(zero)
  echo to_int(negative)
}

pub opaque type PositiveInt {
  PositiveInt(inner: Int)
}

pub fn new(i: Int) -> PositiveInt {
  case i >= 0 {
    True -> PositiveInt(i)
    False -> PositiveInt(0)
  }
}

pub fn to_int(i: PositiveInt) -> Int {
  i.inner
}
"#
    );
}
