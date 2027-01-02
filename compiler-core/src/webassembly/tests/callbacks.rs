// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of functions that are passed to the host, which calls them. `host.rs` has its side.

use wasmtime::Trap;

use super::{
    assert_run,
    exports::{Library, both},
    link::{exports, link_app},
    run_gleam, run_modules,
};

#[test]
fn all_types() {
    assert_run!(
        r#"
@external(webassembly, "test", "call_with_all")
fn call_with_all(callback: fn(Int, Float, Nil, Bool, String) -> String) -> String

@external(webassembly, "test", "is_sorted")
fn is_sorted(is_less: fn(Float, Float) -> Bool) -> Bool

@external(webassembly, "test", "call_times")
fn call_times(callback: fn() -> Nil, times: Int) -> Nil

pub fn main() {
  let text = "captured" <> "!"
  echo call_with_all(fn(a, b, c, d, e) {
    echo #(a, b, c, d, e)
    e <> text
  })
  // The result can be a literal, or the argument itself.
  echo call_with_all(fn(_, _, _, _, _) { "literal" })
  echo call_with_all(fn(_, _, _, _, e) { e })
  echo is_sorted(fn(a, b) { a <. b })
  echo is_sorted(fn(a, b) { a >. b })
  call_times(fn() { echo text Nil }, 3)
  echo call_times(fn() { panic }, 0)
}
"#,
        r#"#(-7, 2.5, Nil, True, "é")
"écaptured!"
"literal"
"é"
True
False
"captured!"
"captured!"
"captured!"
Nil
"#
    );
}

/// Named functions, also of other modules, closures, an external, and values from constants,
/// arguments and records. Two callbacks are in one call, with a number between them.
#[test]
fn all_kinds_of_functions() {
    let library = r#"
@external(webassembly, "test", "call")
pub fn call(callback: fn(Int) -> Int, number: Int) -> Int

@external(webassembly, "test", "add")
pub fn add(a: Int, b: Int) -> Int

pub fn double(x) { x * 2 }

pub const constant = double
"#;
    let app = r#"
import library.{call, double}

@external(webassembly, "test", "call_both")
fn call_both(first: fn(Int) -> Int, number: Int, second: fn(Int) -> Int) -> Int

type Handler { Handler(run: fn(Int) -> Int) }

fn next(x) { x + 1 }

fn pass(function, number) { call(function, number) }

pub fn main() {
  echo call(next, 1)
  echo call(double, 2)
  echo call(library.constant, 3)
  echo call(library.add(_, 10), 4)
  let handler = Handler(fn(x) { x - 1 })
  echo call(handler.run, 5)
  echo handler.run(5)
  echo pass(fn(x) { x }, 6)
  echo call_both(next, 10, double)
  echo call_both(next, 10, next)
}
"#;
    let run = run_modules(&[("library", library), ("app", app)]);
    assert_eq!((run.output.as_str(), run.trap), ("2\n4\n6\n14\n4\n4\n6\n22\n12\n", None));
}

/// Gleam calls the host, which calls Gleam, and so on. Each level has values of its own.
#[test]
fn nested_calls() {
    assert_run!(
        r#"
@external(webassembly, "test", "call")
fn call(callback: fn(Int) -> Int, number: Int) -> Int

fn sum(n) {
  let text = "a" <> "b"
  let result = case n {
    0 -> 0
    _ -> call(fn(x) { sum(x) + n }, n - 1)
  }
  let assert "ab" = text
  result
}

pub fn main() {
  echo sum(30)
}
"#,
        "465\n"
    );
}

#[test]
fn panic_in_a_callback() {
    let run = run_gleam(
        r#"
@external(webassembly, "test", "call")
fn call(callback: fn(Int) -> Int, number: Int) -> Int

pub fn main() {
  echo call(fn(_) { panic as "oh no" }, 1)
}
"#,
    );
    assert_eq!(run.output, "panic: oh no\n");
    assert_eq!(run.trap, Some(Trap::UnreachableCodeReached));
}

const KEPT: &str = r#"
@external(webassembly, "test", "keep")
fn keep(callback: fn(String) -> String) -> Nil

@external(webassembly, "test", "forget")
fn forget() -> Nil

pub fn start(name: String) -> Nil {
  keep(fn(text) { text <> ", " <> name })
}

pub fn start_named() -> Nil { keep(same) }

fn same(text: String) { text }

/// The function releases itself, and uses its captured value afterwards.
pub fn start_once(name: String) -> Nil {
  keep(fn(text) {
    forget()
    text <> ", " <> name
  })
}
"#;

/// The host calls the function after the call that passed it has ended.
#[test]
fn kept_callbacks() {
    for mut library in both(KEPT) {
        library.call::<(), ()>("init_for_test", ());
        let expected = library.0.live_blocks();

        let name = library.create("Bob");
        library.call::<u32, ()>("start", name);
        let name = library.create("Eve");
        library.call::<u32, ()>("start", name);
        library.call::<(), ()>("start_named", ());
        let kept = library.0.store.data().kept.clone();

        for _ in 0..3 {
            for (function, result) in kept.iter().zip(["Hi, Bob", "Hi, Eve", "Hi"]) {
                let text = library.create("Hi");
                let string = library.call("fn(String) -> String", (*function, text));
                assert_eq!(library.take(string), result);
            }
        }
        for function in kept {
            library.call::<u32, ()>("release_function", function);
        }
        assert_eq!(library.0.live_blocks(), expected);
    }
}

/// Each reference that the host adds has to be released.
#[test]
fn callback_that_is_retained_twice() {
    for mut library in both(KEPT) {
        library.call::<(), ()>("init_for_test", ());
        let expected = library.0.live_blocks();
        let name = library.create("Bob");
        library.call::<u32, ()>("start", name);
        let function = library.0.store.data().kept[0];
        library.call::<u32, ()>("retain_function", function);
        library.call::<u32, ()>("release_function", function);
        let text = library.create("Hi");
        let string = library.call("fn(String) -> String", (function, text));
        assert_eq!(library.take(string), "Hi, Bob");
        library.call::<u32, ()>("release_function", function);
        assert_eq!(library.0.live_blocks(), expected);
    }
}

#[test]
fn callback_that_releases_itself() {
    for mut library in both(KEPT) {
        library.call::<(), ()>("init_for_test", ());
        let expected = library.0.live_blocks();
        let name = library.create("Bob");
        library.call::<u32, ()>("start_once", name);
        let function = library.0.store.data().kept[0];
        let text = library.create("Hi");
        let string = library.call("fn(String) -> String", (function, text));
        assert_eq!(library.take(string), "Hi, Bob");
        assert_eq!(library.0.live_blocks(), expected);
    }
}

/// Without `retain_function`, the function is freed when the external function has returned.
#[test]
fn callbacks_are_borrowed() {
    let mut library = Library::new(
        r#"
@external(webassembly, "test", "call")
fn call(callback: fn(Int) -> Int, number: Int) -> Int

pub fn run(x: Int) -> Int {
  let text = "a" <> "b"
  call(fn(y) { let assert "ab" = text x + y }, 1)
}
"#,
    );
    library.call::<(), ()>("init_for_test", ());
    let expected = library.0.live_blocks();
    for x in 0..100 {
        assert_eq!(library.call::<i64, i64>("run", x), x + 1);
        assert_eq!(library.0.live_blocks(), expected);
    }
}

/// There is one export for each type of the externals that the program uses, in the order of the
/// source.
#[test]
fn exports_for_callbacks() {
    let externals = r#"
@external(webassembly, "test", "call")
fn call(callback: fn(Int) -> Int, number: Int) -> Int
@external(webassembly, "test", "call_both")
fn call_both(first: fn(Int) -> Int, number: Int, second: fn(Int) -> Int) -> Int
@external(webassembly, "test", "is_sorted")
fn is_sorted(is_less: fn(Float, Float) -> Bool) -> Bool
@external(webassembly, "test", "call_with_all")
fn call_with_all(callback: fn(Int, Float, Nil, Bool, String) -> String) -> String
"#;
    let all = "fn(Int, Float, Nil, Bool, String) -> String";
    for (main, expected) in [
        ("1", &[][..]),
        (
            "#(is_sorted, call_both, call)",
            &["retain_function", "release_function", "fn(Int) -> Int", "fn(Float, Float) -> Bool"],
        ),
        (
            "call_with_all",
            &["create_string", "release_string", "retain_function", "release_function", all],
        ),
    ] {
        let source = format!("{externals}\npub fn main() {{ let _ = {main} Nil }}");
        let output = link_app(&[("app", &source)]).expect("there is a main module");
        let expected = [&["memory"], expected, &["_start", "main"]].concat();
        assert_eq!(exports(&output), expected, "{main}");
    }
}

/// An argument of the type Nil has no parameter.
#[test]
fn callback_export() {
    let output = link_app(&[(
        "app",
        r#"
@external(webassembly, "test", "two")
fn external(callback: fn(Int, Nil, String) -> Bool) -> Bool
fn run() { external(fn(_, _, _) { True }) }
"#,
    )])
    .expect("there is a main module");
    let start = output.find("(func (export \"retain_function\")").expect("it is exported");
    insta::assert_snapshot!(&output[start..]);
}
