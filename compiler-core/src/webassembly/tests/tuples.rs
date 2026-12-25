use crate::webassembly::tests::assert_wasm;

// https://tour.gleam.run/data-types/tuples/
#[test]
fn tour_tuples() {
    assert_wasm!(
        r#"
pub fn main() {
  let triple = #(1, 2.2, "three")
  echo triple

  let #(a, _, _) = triple
  echo a
  echo triple.1
}
"#
    );
}

#[test]
fn tuple_patterns_guards_and_constants() {
    assert_wasm!(
        r#"
const origin = #(0, 0)

pub fn main(point: #(Int, Int)) -> #(Int, Int) {
  case point {
    #(0, y) -> #(y, 0)
    #(_, _) as p if p.0 > origin.1 && p.1 == 1 -> p
    _ -> origin
  }
}
"#
    );
}

#[test]
fn nested_destructuring() {
    assert_wasm!(
        r#"
pub fn main(x: Int) {
  let #(#(a, _), b) as all = #(#(x, 1), 2)
  let x = {
    let #(x, _) = all
    x
  }
  let #(c, _) = x
  a + b + c
}
"#
    );
}
