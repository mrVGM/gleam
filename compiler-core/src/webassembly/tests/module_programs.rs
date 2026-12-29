// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Runs programs of several modules.

use crate::webassembly::tests::assert_run;

/// The names of the modules sort the other way around, and both `y` and `my/mod` import `z`. The
/// init of `y` reads the constants of `z`, so it has to run after that of `z`.
///
/// The type checker replaces an unqualified constant in a guard by its value. So `my/mod` reads
/// `z.hidden`, which is private, to create the list of `limits` again.
#[test]
fn constants_and_types_of_other_modules() {
    assert_run!(
        (
            "z",
            "
pub type Shape {
  Empty
  Rect(width: Int, height: Int)
}

pub opaque type Id {
  Id(Int)
}

pub const id = Id(7)

pub const limit = 10

const hidden = [limit]

pub const limits = [1, ..hidden]

pub fn number(id: Id) {
  let Id(number) = id
  number
}

pub fn double(x) {
  x * 2
}
"
        ),
        (
            "y",
            "
import z as shapes

pub const square = shapes.Rect(shapes.limit, 2)

pub const all = [shapes.Empty, square]

pub const functions = #(shapes.double, shapes.Rect)

pub const limits = [0, ..shapes.limits]
"
        ),
        "
import y
import z.{type Shape, Empty, Rect, limits as short}

const both = #(y.limits, z.id)

pub fn main() {
  echo sum(both.0, 0)
  echo z.number(both.1)
  let #(double, rect) = y.functions
  echo double(z.limit)
  echo area(rect(3, 4))
  let assert [empty, last] = y.all
  echo area(empty)
  echo area(last)
  echo find([1, 10])
  echo find([0, 1, 10])
  echo find([])
}

fn sum(list, total) {
  case list {
    [] -> total
    [first, ..rest] -> sum(rest, total + first)
  }
}

fn area(shape: Shape) {
  case shape {
    Empty -> 0
    Rect(width, height) if width == z.limit -> 0 - height
    z.Rect(width:, height:) -> width * height
  }
}

fn find(list) {
  case list {
    _ if list == short -> \"short\"
    _ if list == y.limits -> \"long\"
    _ -> \"none\"
  }
}
",
        "11\n7\n20\n12\n0\n-2\n\"short\"\n\"long\"\n\"none\"\n"
    );
}

/// Each module has its own objects for `None` and for the function `a.f`. A function is equal to
/// itself in every module, but not to one with the same name in another module.
#[test]
fn equality_between_modules() {
    assert_run!(
        (
            "a",
            "
pub type Option(a) {
  Some(a)
  None
}

pub const none = None

pub const function = f

pub const constructor = Some

pub fn f(x: Int) {
  x
}

pub fn get_f() {
  f
}

pub fn is_f(function) {
  function == f
}
"
        ),
        "
import a.{None, Some}

const function = a.f

pub fn main() {
  echo None == a.none
  echo Some(None) == Some(a.none)
  echo None == Some(1)
  echo a.f == a.get_f()
  echo function == a.function
  echo a.is_f(function)
  echo a.is_f(f)
  echo a.constructor == a.constructor
  echo a.constructor(1) == Some(1)
}

fn f(x: Int) {
  x
}
",
        "True\nTrue\nFalse\nTrue\nTrue\nTrue\nFalse\nTrue\nTrue\n"
    );
}

/// All names in the WAT must be different. The modules `a/b` and `a` have parts of the names of
/// each other, and all of them have the function `main`, with an anonymous function in it.
#[test]
fn similar_names() {
    assert_run!(
        ("a/b", "pub const c = \"a/b.c\"\npub fn main() { fn() { c } }"),
        ("a", "pub fn b() { \"a.b\" }\npub fn main() { fn() { b() } }"),
        ("init", "pub fn a() { \"init.a\" }\npub fn main() { fn() { a() } }"),
        ("a_b", "pub fn c() { \"a_b.c\" }\npub fn main() { fn() { c() } }"),
        "
import a
import a/b
import a_b
import init

pub fn main() {
  let f = fn() { \"my/mod\" }
  echo f()
  echo a.main()()
  echo b.main()()
  echo a_b.main()()
  echo init.main()()
}
",
        "\"my/mod\"\n\"a.b\"\n\"a/b.c\"\n\"a_b.c\"\n\"init.a\"\n"
    );
}

/// Without tail calls in both modules, this would overflow the stack of wasm.
#[test]
fn tail_calls_between_modules() {
    assert_run!(
        (
            "a",
            "
pub fn next(steps, state, loop) {
  loop(steps - 1, state)
}
"
        ),
        "
import a

pub fn main() {
  echo loop(100_000, [0]) == [100_000]
}

fn loop(steps, state) {
  case steps, state {
    0, _ -> state
    _, [total, ..] -> a.next(steps, [total + 1], loop)
    _, [] -> state
  }
}
",
        "True\n"
    );
}
