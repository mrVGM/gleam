// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use wasmtime::Trap;

use crate::webassembly::tests::{assert_run, assert_wasm, run_gleam};

// https://tour.gleam.run/data-types/bit-arrays/
#[test]
fn tour_bit_arrays() {
    let src = r#"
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
"#;
    assert_wasm!(src);
    assert_run!(
        src,
        "Internal BitArray\nTrue\nInternal BitArray\nInternal BitArray\nInternal BitArray\n"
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

/// The segments of each bit array, and the bytes that it must have. JavaScript gives the same
/// results.
#[test]
fn segments_of_all_kinds() {
    assert_run!(
        r#"
const part = <<0xABCD:16>>

const text = <<1, 2:size(16)-little, "é", part:bits-size(4), part:bits>>

pub fn main() {
  echo text == <<1, 2, 0, 195, 169, 0xAA, 0xBC, 0xD:4>>
  let empty = <<>>
  echo <<empty:bits, "":utf8, "":utf16>> == empty
  echo <<part:bits>> == part
  echo sized(7, -3) == <<1, 2>>
  echo sized(7, 0) == <<1, 2>>
  echo sized(-2, 4) == <<1, 0xE0, 2:4>>
  echo sized(-2, 72) == <<1, -1:64, 0xFE, 2>>
  echo <<0xABC:little-size(12), 256:4, 0x1234:size(1)-unit(8)>> == <<0xBC, 0xA0, 0x34>>
  echo <<1.5, 1.5:32-float-little, 1.5:size(id(16))>>
    == <<0x3FF8:16, 0:48, 0:16, 0xC0, 0x3F, 0x3E00:16>>
  echo <<1:1, "é😀":utf16, "😀":utf16-little, "😀":utf32-little>>
    == <<1:1, 0xE9:16, 0xD83DDE00:32, 0x3DD800DE:32, 0x00F60100:32>>
  echo <<{ echo 1 }:size({ echo 8 }), { echo 2 }>> == <<1, 2>>
  echo part == <<0xAB, 0xCD>>
  let assert True = <<part:bits, 1:1>> != <<part:bits, 0:1>>
}

fn sized(value, size) {
  <<1, value:size(size), 2>>
}

fn id(x) {
  x
}
"#,
        "True\nTrue\nTrue\nTrue\nTrue\nTrue\nTrue\nTrue\nTrue\nTrue\n1\n8\n2\nTrue\nTrue\n"
    );
}

/// The segments run one after the other, so nothing after the wrong one runs. JavaScript does the
/// same.
#[test]
fn size_that_is_not_possible() {
    let run = run_gleam(
        "pub fn main() { <<{ echo 1.5 }:float-size({ echo 24 + 0 }), { echo 3 }>> }",
    );
    assert_eq!(run.output, "1.50000\n24\n");
    assert_eq!(run.trap, Some(Trap::UnreachableCodeReached));
}

/// JavaScript doesn't allow `native`.
#[test]
fn native_is_little_endian() {
    assert_wasm!("pub fn f() { <<1:native-size(16), \"a\":utf16-native>> }");
}
