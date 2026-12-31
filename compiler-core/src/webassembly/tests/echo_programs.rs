// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of programs that print values with content, such as records. The names of variants and
//! the labels of fields come from the compiler, and `echo_values.rs` tests the rest.

use super::{assert_run, run_modules};

#[test]
fn names_and_labels() {
    assert_run!(
        r#"
pub type T {
  Plain
  Unlabelled(Int, String)
  Labelled(first: Int, second_2: List(T))
  Mixed(Float, name: String)
}

pub fn main() {
  echo Plain
  echo Unlabelled(1, "a\n")
  let labelled = echo Labelled(second_2: [Plain, Mixed(1.5, name: "b")], first: 2)
  let assert Labelled(second_2: [_, mixed], ..) = labelled
  echo mixed
  echo #(labelled, Plain)
}
"#,
        r#"Plain
Unlabelled(1, "a\n")
Labelled(first: 2, second_2: [Plain, Mixed(1.5, name: "b")])
Mixed(1.5, name: "b")
#(Labelled(first: 2, second_2: [Plain, Mixed(1.5, name: "b")]), Plain)
"#
    );
}

/// The order of the labels isn't that of the alphabet, and the variants of the two types have the
/// same indices. `Same` has two different descriptions.
#[test]
fn several_types() {
    assert_run!(
        "
pub type A { A1 A2(z: Int, m: Int, a: Int) A3 }
pub type B { B1 B2(Int, Int, Int) B3 }
pub type C { Same(x: Int) }

pub fn main() {
  echo #(A1, B1, A3, B3)
  echo #(A2(1, 2, 3), B2(1, 2, 3))
  echo Same(4)
}
",
        "#(A1, B1, A3, B3)
#(A2(z: 1, m: 2, a: 3), B2(1, 2, 3))
Same(x: 4)
"
    );
}

#[test]
fn results_and_other_built_in_types() {
    assert_run!(
        "
pub fn main() {
  let _ = echo Ok(Error(Nil))
  let f = Ok
  let _ = echo f([True, False])
  let _ = echo [Ok(1), Error(<<1:4>>)]
}
",
        "Ok(Error(Nil))\nOk([True, False])\n[Ok(1), Error(<<1:size(4)>>)]\n"
    );
}

/// Records made by an update, by a constructor used as a function, by a constant, and with a
/// generic type.
#[test]
fn records_made_in_other_ways() {
    assert_run!(
        r#"
pub type User(a) {
  User(name: String, extra: a)
}

const default = User("nobody", [None])

pub type Option {
  Some(Int)
  None
}

fn apply(f, x, y) {
  f(x, y)
}

pub fn main() {
  echo default
  echo User(..default, name: "Bob")
  echo apply(User, "Eve", Some(1))
  echo { User("Al", _) }(None)
}
"#,
        r#"User(name: "nobody", extra: [None])
User(name: "Bob", extra: [None])
User(name: "Eve", extra: Some(1))
User(name: "Al", extra: None)
"#
    );
}

/// The records of a type come from several modules, each with its own descriptions, and are equal.
/// `app` creates the first one with a qualified constructor, and only gets the opaque one.
#[test]
fn records_of_other_modules() {
    let types = r#"
pub type Pet {
  Fish
  Cat(name: String, age: Int)
}

pub opaque type Secret {
  Secret(key: Int)
}

pub fn secret() { Secret(42) }
pub fn cat() { Cat("Nubi", 3) }
pub fn fish() { Fish }
"#;
    let app = r#"
import types.{Cat as Tiger}

pub type Own { Own(pet: types.Pet) }

pub fn main() {
  echo types.Cat("Nubi", age: 3)
  echo Tiger("Tora", 4)
  echo types.secret()
  echo [Own(types.fish()), Own(types.Fish), Own(types.cat())]
  echo types.Cat("Nubi", 3) == types.cat()
  echo types.Fish == types.fish()
  echo types.Cat
}
"#;
    let run = run_modules(&[("types", types), ("app", app)]);
    assert_eq!(run.trap, None);
    assert_eq!(
        run.output,
        r#"Cat(name: "Nubi", age: 3)
Cat(name: "Tora", age: 4)
Secret(key: 42)
[Own(pet: Fish), Own(pet: Fish), Own(pet: Cat(name: "Nubi", age: 3))]
True
True
fn(a, b)
"#
    );
}

/// Named functions, also of the host and of other modules, anonymous ones with captures, and
/// constructors.
#[test]
fn functions() {
    let library = "
pub fn two(x, y) { x + y }
pub const constant = two
";
    let app = r#"
import library

pub type T { T(a: Int, b: Int, c: Int) }

@external(webassembly, "test", "add")
fn add(x: Int, y: Int) -> Int

fn none() { 1 }

pub fn main() {
  echo none
  echo library.two
  echo library.constant
  echo add
  let captured = echo 5
  echo fn(x) { x + captured }
  echo [library.two(1, _)]
  echo #(T, Ok)
  echo library.two == library.constant
  echo { fn(x) { x } } == fn(x) { x }
}
"#;
    let run = run_modules(&[("library", library), ("app", app)]);
    assert_eq!(run.trap, None);
    assert_eq!(
        run.output,
        "fn()
fn(a, b)
fn(a, b)
fn(a, b)
5
fn(a)
[fn(a)]
#(fn(a, b, c), fn(a))
True
False
"
    );
}

/// The inner values are released again too, which overflows no stack either.
#[test]
fn deeply_nested_records() {
    let run = super::run_gleam(
        "
pub type Tree {
  Leaf
  Node(children: List(Tree), size: Int)
}

fn nest(tree, levels) {
  case levels {
    0 -> tree
    _ -> nest(Node([Leaf, tree], levels), levels - 1)
  }
}

pub fn main() {
  echo nest(Leaf, 100_000)
}
",
    );
    assert_eq!(run.trap, None);
    let opening = "Node(children: [Leaf, ".repeat(100_000);
    let closing: String =
        (1..=100_000).rev().map(|level| format!("], size: {level})")).collect();
    assert!(run.output == format!("{opening}Leaf{closing}\n"), "a level is printed wrong");
}

/// The init of the module has the same few instructions for all of the descriptions.
#[test]
fn a_type_with_many_variants() {
    let variants: String =
        (0..2000).map(|index| format!("  V{index}(field_{index}: Int)\n")).collect();
    let values: Vec<_> = (0..2000).map(|index| format!("V{index}({index})")).collect();
    let run = super::run_gleam(&format!(
        "pub type T {{\n{variants}}}\npub fn main() {{ echo [{}] }}",
        values.join(", ")
    ));
    assert_eq!(run.trap, None);
    let expected: Vec<_> =
        (0..2000).map(|index| format!("V{index}(field_{index}: {index})")).collect();
    assert_eq!(run.output, format!("[{}]\n", expected.join(", ")));
}
