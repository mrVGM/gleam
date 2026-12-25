use crate::webassembly::tests::assert_wasm;

// https://tour.gleam.run/flow-control/string-patterns/
#[test]
fn tour_string_patterns() {
    assert_wasm!(
        r#"
pub fn main() {
  echo get_name("Hello, Joe")
  echo get_name("Hello, Mike")
  echo get_name("System still working?")
}

fn get_name(x: String) -> String {
  case x {
    "Hello, " <> name -> name
    _ -> "Unknown"
  }
}
"#
    );
}

#[test]
fn nested_prefixes_and_escapes() {
    assert_wasm!(
        r#"
pub fn main(x: String) {
  case x {
    "a\nb" -> "1"
    "a\n" <> rest -> rest
    "c" as letter <> rest -> rest <> letter
    "d" <> _ -> x
    all -> all
  }
}
"#
    );
}
