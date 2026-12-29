use crate::webassembly::tests::assert_wasm;

// https://tour.gleam.run/data-types/bit-arrays/
#[test]
fn tour_bit_arrays() {
    assert_wasm!(
        r#"
pub fn main() {
  // 8 bit int. In binary: 00000011
  echo <<3>>
  echo <<3>> == <<3:size(8)>>

  // 16 bit int. In binary: 0001100000000011
  echo <<6147:size(16)>>

  // A bit array of UTF8 data
  echo <<"Hello, Joe!":utf8>>

  // Concatenation
  let first = <<4>>
  let second = <<2>>
  echo <<first:bits, second:bits>>
}
"#
    );
}

#[test]
fn segment_options() {
    assert_wasm!(
        r#"
const magic = <<1, 2:size(16)-little, "a">>

pub fn main(x: BitArray, n: Int) -> BitArray {
  echo <<>>
  echo <<1:little-size(n), 2:size(n)-unit(8), 1.5, 2.5:32-float-little>>
  echo <<x:bits-size(n), x:bits-size(3)-unit(8), { n + 1 }:4>>
  echo <<"a", "b":utf16, "c":utf32-little>>
  magic
}
"#
    );
}

/// JavaScript doesn't allow `native`.
#[test]
fn native_is_little_endian() {
    assert_wasm!("pub fn f() { <<1:native-size(16), \"a\":utf16-native>> }");
}
