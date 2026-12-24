use crate::webassembly::tests::assert_wasm;

#[test]
fn int() {
    assert_wasm!(
        r#"
pub fn main() -> Int {
  5
}
"#
    );
}

#[test]
fn float() {
    assert_wasm!(
        r#"
pub fn main() -> Float {
  1.5
}
"#
    );
}

#[test]
fn string() {
    assert_wasm!(
        r#"
pub fn main() -> String {
  "Hello, Joe!"
}
"#
    );
}
