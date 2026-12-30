//// Functions for programs on WebAssembly. Copy this file into the `src` directory
//// of your project.
////
//// They only work on this target. A program that imports this module needs a host
//// with WASI preview 1.

// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

/// Prints text to stdout, as it is and without a newline after it.
///
/// Text that can't be written is left out, for example when stdout is closed.
@external(webassembly, "gleam_runtime", "print")
pub fn print(text: String) -> Nil

/// Prints text to stderr, as it is and without a newline after it.
@external(webassembly, "gleam_runtime", "print_error")
pub fn print_error(text: String) -> Nil

/// Returns the shortest text that stands for exactly this number, such as `2.0`,
/// `0.1` or `1.0e-7`. It is the same text that `echo` prints.
@external(webassembly, "gleam_runtime", "float_to_string")
pub fn float_to_string(number: Float) -> String

/// Prints text to stdout, with a newline after it.
pub fn println(text: String) -> Nil {
  print(text <> "\n")
}

/// Prints text to stderr, with a newline after it.
pub fn println_error(text: String) -> Nil {
  print_error(text <> "\n")
}
