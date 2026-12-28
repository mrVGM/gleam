//! Runs programs that compare lists, tuples and records with `==` and `!=`.

use crate::webassembly::tests::assert_run;

/// The operands are literals, variables and fields. `a` and `t` are used again after comparing
/// them, so that must not free them.
#[test]
fn equality_of_lists_and_tuples() {
    assert_run!(
        r#"
pub fn main() {
  let a = ["a" <> "b", "c"]
  echo a == ["ab", "c"]
  echo a != ["ab", "c"]
  echo a == ["ab"]
  echo a == ["ab", "c", ""]
  echo a == ["ab", "d"]
  echo a == a
  echo [] == []
  echo a == []
  echo [[1], [], [2, 3]] == [[1], [], [2, 3]]
  echo [[1], [], [2, 3]] == [[1], [2], [3]]
  let t = #(1, a, #(True, Nil))
  echo t == #(1, ["ab", ..["c"]], #(True, Nil))
  echo t == #(1, a, #(False, Nil))
  echo t != #(2, a, #(True, Nil))
  echo #() == #()
  echo #(t, t) == #(t, #(1, a, t.2))
  let assert [first, ..] = t.1
  echo first
}
"#,
        "True\nFalse\nFalse\nFalse\nFalse\nTrue\nTrue\nFalse\nTrue\nFalse\n\
         True\nFalse\nTrue\nTrue\nTrue\n\"ab\"\n"
    );
}

/// `Cat` and `Dog` have the same fields, and `Fish` and `Bird` have none. `find` compares values
/// of a generic type.
#[test]
fn equality_of_records() {
    assert_run!(
        r#"
pub type Pet {
  Cat(name: String, age: Int)
  Dog(name: String, age: Int)
  Fish
  Bird
}

pub type Option(a) {
  Some(a)
  None
}

pub fn main() {
  let cat = Cat("To" <> "m", 3)
  echo cat == Cat("Tom", 3)
  echo cat == Cat("Tom", 4)
  echo cat == Dog("Tom", 3)
  echo cat == Fish
  echo Fish == Fish
  echo Fish == Bird
  echo Fish != Bird
  echo Cat(..cat, age: 4) == Cat(age: 4, name: "Tom")
  echo Some(cat) == Some(Cat("Tom", 3))
  echo Some(Some(cat)) == Some(None)
  echo None == find([], Fish)
  echo find([Bird, Dog("Rex", 1), cat], Dog("Rex", 1)) == Some(1)
  echo Ok([cat, Fish]) == Ok([Cat("Tom", 3), Fish])
  echo Ok(1) == Error(1)
  echo cat.name
}

fn find(list: List(a), wanted: a) -> Option(Int) {
  find_from(list, wanted, 0)
}

fn find_from(list: List(a), wanted: a, index: Int) -> Option(Int) {
  case list {
    [] -> None
    [first, ..] if first == wanted -> Some(index)
    [_, ..rest] -> find_from(rest, wanted, index + 1)
  }
}
"#,
        "True\nFalse\nFalse\nFalse\nTrue\nFalse\nTrue\nTrue\n\
         True\nFalse\nTrue\nTrue\nTrue\nFalse\n\"Tom\"\n"
    );
}

/// The assertions pass, so they print nothing.
#[test]
fn equality_in_guards_and_assertions() {
    assert_run!(
        r#"
pub type Point {
  Point(x: Int, y: Int)
}

pub fn main() {
  echo f(#(Point(1, 2), [Point(1, 2)]))
  echo f(#(Point(1, 2), [Point(1, 3), Point(1, 2)]))
  echo f(#(Point(1, 2), []))
  assert [Point(0, 0)] == [Point(0, 0)]
  assert !{ Point(0, 0) == Point(0, 1) } && #(1, "a") != #(1, "b")
}

fn f(x) {
  case x {
    #(point, [first, ..]) if point == first -> "first"
    #(_, list) if list == [] -> "empty"
    #(_, list) if list != [] -> "other"
    _ -> "never"
  }
}
"#,
        "\"first\"\n\"other\"\n\"empty\"\n"
    );
}

/// The values that are different differ only at the end of the list or the chain. The chain is
/// linked by its first field. Building the values takes nearly all of the time.
#[test]
fn equality_of_long_lists_and_chains() {
    assert_run!(
        "
pub type Chain {
  End
  Link(rest: Chain, last: Int)
}

pub fn main() {
  let list = build(500_000, [0])
  echo list == build(500_000, [1])
  echo list == build(500_000, [0])
  let chain = link(100_000, End)
  echo chain == link(100_000, End)
  echo chain == link(100_000, Link(End, 0))
}

fn build(n, list) {
  case n {
    0 -> list
    _ -> build(n - 1, [n, ..list])
  }
}

fn link(n, chain) {
  case n {
    0 -> chain
    _ -> link(n - 1, Link(chain, n))
  }
}
",
        "False\nTrue\nTrue\nFalse\n"
    );
}

/// Each step frees both operands. Every second time they are equal.
#[test]
fn comparisons_in_a_loop() {
    assert_run!(
        "
pub fn main() {
  echo repeat(100_000, #(1, [2, 3]), 0)
}

fn repeat(n, last, equal) {
  case n, last == #(n % 2, [2, 3]) {
    0, _ -> equal
    _, True -> repeat(n - 1, #(1, [2, 3]), equal + 1)
    _, False -> repeat(n - 1, #(1, [2, 3]), equal)
  }
}
",
        "50000\n"
    );
}
