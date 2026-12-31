// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::webassembly::tests::{assert_run, assert_wasm};

// https://tour.gleam.run/data-types/custom-types/
#[test]
fn tour_custom_types() {
    let src = r#"
pub type Season {
  Spring
  Summer
  Autumn
  Winter
}

pub fn main() {
  echo weather(Spring)
  echo weather(Autumn)
}

fn weather(season: Season) -> String {
  case season {
    Spring -> "Mild"
    Summer -> "Hot"
    Autumn -> "Windy"
    Winter -> "Cold"
  }
}
"#;
    assert_wasm!(src);
    assert_run!(src, "\"Mild\"\n\"Windy\"\n");
}

// https://tour.gleam.run/data-types/records/
#[test]
fn tour_records() {
    let src = r#"
pub type Person {
  Person(name: String, age: Int, needs_glasses: Bool)
}

pub fn main() {
  let amy = Person("Amy", 26, True)
  let jared = Person(name: "Jared", age: 31, needs_glasses: True)
  let tom = Person("Tom", 28, needs_glasses: False)

  let friends = [amy, jared, tom]
  echo friends
}
"#;
    assert_wasm!(src);
    assert_run!(
        src,
        r#"[Person(name: "Amy", age: 26, needs_glasses: True), Person(name: "Jared", age: 31, needs_glasses: True), Person(name: "Tom", age: 28, needs_glasses: False)]
"#
    );
}

// https://tour.gleam.run/data-types/record-accessors/
#[test]
fn tour_record_accessors() {
    let src = r#"
pub type SchoolPerson {
  Teacher(name: String, subject: String)
  Student(name: String)
}

pub fn main() {
  let teacher = Teacher("Mr Schofield", "Physics")
  let student = Student("Koushiar")

  echo teacher.name
  echo student.name
  // echo student.subject
}
"#;
    assert_wasm!(src);
    assert_run!(src, "\"Mr Schofield\"\n\"Koushiar\"\n");
}

// https://tour.gleam.run/data-types/record-updates/
#[test]
fn tour_record_updates() {
    let src = r#"
pub type SchoolPerson {
  Teacher(name: String, subject: String, floor: Int, room: Int)
}

pub fn main() {
  let teacher1 = Teacher(name: "Mr Dodd", subject: "ICT", floor: 2, room: 2)

  // Use the update syntax
  let teacher2 = Teacher(..teacher1, subject: "PE", room: 6)

  echo teacher1
  echo teacher2
}
"#;
    assert_wasm!(src);
    assert_run!(
        src,
        r#"Teacher(name: "Mr Dodd", subject: "ICT", floor: 2, room: 2)
Teacher(name: "Mr Dodd", subject: "PE", floor: 2, room: 6)
"#
    );
}

// https://tour.gleam.run/data-types/generic-custom-types/
#[test]
fn tour_generic_custom_types() {
    let src = r#"
pub type Option(inner) {
  Some(inner)
  None
}

// An option of string
pub const name: Option(String) = Some("Annah")

// An option of int
pub const level: Option(Int) = Some(10)
"#;
    assert_wasm!(src);
    assert_run!(
        &format!("{src}\npub fn main() {{ echo name echo level == Some(10) }}"),
        "Some(\"Annah\")\nTrue\n"
    );
}

// Simplified from https://tour.gleam.run/data-types/record-pattern-matching/
// `io.println` is replaced with `echo`.
#[test]
fn tour_record_pattern_matching() {
    let src = r#"
pub type Fish {
  Starfish(name: String, favourite_colour: String)
  Jellyfish(name: String, jiggly: Bool)
}

pub type IceCream {
  IceCream(flavour: String)
}

pub fn main() {
  handle_fish(Starfish("Lucy", "Pink"))
  handle_ice_cream(IceCream("strawberry"))
}

fn handle_fish(fish: Fish) {
  case fish {
    Starfish(_, favourite_colour) -> echo favourite_colour
    Jellyfish(name, ..) -> echo name
  }
}

fn handle_ice_cream(ice_cream: IceCream) {
  // if the custom type has a single variant you can
  // destructure it using `let` instead of a case expression!
  let IceCream(flavour) = ice_cream
  echo flavour
}
"#;
    assert_wasm!(src);
    assert_run!(src, "\"Pink\"\n\"strawberry\"\n");
}

// Simplified from https://tour.gleam.run/data-types/results/
// The random number is replaced with an argument.
#[test]
fn tour_results() {
    let src = r#"
pub fn main() {
  let _ = echo buy_pastry(10, 1)
  let _ = echo buy_pastry(3, 0)
}

pub type PurchaseError {
  NotEnoughMoney(required: Int)
  NotLuckyEnough
}

fn buy_pastry(money: Int, luck: Int) -> Result(Int, PurchaseError) {
  case money >= 5 {
    True ->
      case luck == 0 {
        True -> Error(NotLuckyEnough)
        False -> Ok(money - 5)
      }
    False -> Error(NotEnoughMoney(required: 5))
  }
}
"#;
    assert_wasm!(src);
    assert_run!(src, "Ok(5)\nError(NotEnoughMoney(required: 5))\n");
}

#[test]
fn constructors_as_functions() {
    let src = r#"
pub type Pair {
  Pair(first: Int, second: String)
}

const make = Pair

pub fn main() {
  let f = Pair
  #(f(1, "a"), make(2, "b"), 3 |> Pair("c"))
}
"#;
    assert_wasm!(src);
    assert_run!(src, "");
}

#[test]
fn updating_an_expression_and_fields_in_guards() {
    assert_wasm!(
        r#"
pub type Point {
  Point(Float, x: Int, y: Int)
}

pub fn main(point: Point) {
  case point {
    p if p.x == 1 -> Point(..move(p), y: p.y + 1)
    _ -> point
  }
}

fn move(point: Point) -> Point {
  Point(..point, x: 0)
}
"#
    );
}
