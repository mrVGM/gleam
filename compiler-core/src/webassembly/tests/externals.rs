use crate::webassembly::tests::assert_wasm;

// https://tour.gleam.run/advanced-features/external-gleam-fallbacks/
#[test]
fn tour_external_gleam_fallbacks() {
    assert_wasm!(
        r#"
@external(erlang, "lists", "reverse")
pub fn reverse_list(items: List(e)) -> List(e) {
  tail_recursive_reverse(items, [])
}

fn tail_recursive_reverse(items: List(e), reversed: List(e)) -> List(e) {
  case items {
    [] -> reversed
    [first, ..rest] -> tail_recursive_reverse(rest, [first, ..reversed])
  }
}

pub fn main() {
  echo reverse_list([1, 2, 3, 4, 5])
  echo reverse_list(["a", "b", "c", "d", "e"])
}
"#
    );
}
