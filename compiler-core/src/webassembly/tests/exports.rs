// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of functions that the host calls.

use wasmtime::{Trap, WasmParams, WasmResults};

use super::{
    heap::{HEAP_EXPORTS, Heap},
    host::Program,
    link::{exports, link_app},
    objects::OBJECT_EXPORTS,
};

/// A program that is linked as in a build, and has no other calls than those of the test.
struct Library(Heap);

impl Library {
    fn new(source: &str) -> Self {
        Self::with_modules(&[("app", source)])
    }

    fn with_modules(sources: &[(&str, &str)]) -> Self {
        let output = link_app(sources).expect("there is a main module");
        let fields = output.trim_end().strip_suffix(')').expect("it is a module");
        Self(Heap::start(&Program::new(format!("{fields}{HEAP_EXPORTS}{OBJECT_EXPORTS})"))))
    }

    fn try_call<P: WasmParams, R: WasmResults>(&mut self, name: &str, arguments: P) -> Result<R, Trap> {
        let function = self.0.function::<P, R>(name);
        function
            .call(&mut self.0.store, arguments)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    /// Also checks that the program stack is empty afterwards.
    #[track_caller]
    fn call<P: WasmParams, R: WasmResults>(&mut self, name: &str, arguments: P) -> R {
        let result = self.try_call(name, arguments).expect(name);
        assert_eq!(self.stack_length(), 0, "values on the program stack after {name}");
        result
    }

    fn stack_length(&mut self) -> u32 {
        let program_stack = self.0.read_global("program_stack");
        self.0.word(program_stack + 4)
    }

    fn output(&self) -> String {
        self.0.store.data().output()
    }
}

#[test]
fn all_types() {
    let mut library = Library::new(
        "
pub fn int(x: Int) { x }
pub fn float(x: Float) { x }
pub fn not(x: Bool) { !x }
pub fn is_true(x: Bool) { x == True }
pub fn nothing() { Nil }
pub fn mixed(a: Int, b: Float, c: Bool, d: Int) -> Float {
  case c {
    True if a > d -> b
    _ -> 0.0 -. b
  }
}
",
    );
    for number in [0, 1, -1, i64::MAX, i64::MIN] {
        assert_eq!(library.call::<i64, i64>("int", number), number);
    }
    for number in [0.0, -0.0, 0.1, f64::MAX, f64::INFINITY, f64::NAN] {
        let result: f64 = library.call("float", number);
        assert_eq!(result.to_bits(), number.to_bits());
    }
    // Anything but 0 is True, and compares as True.
    for (value, expected) in [(0, 0), (1, 1), (2, 1), (-1, 1)] {
        assert_eq!(library.call::<i32, i32>("is_true", value), expected);
        assert_eq!(library.call::<i32, i32>("not", value), 1 - expected);
    }
    library.call::<(), ()>("nothing", ());
    // The arguments are in the right order.
    assert_eq!(library.call::<_, f64>("mixed", (2_i64, 1.5, 1, 1_i64)), 1.5);
    assert_eq!(library.call::<_, f64>("mixed", (1_i64, 1.5, 1, 2_i64)), -1.5);
    assert_eq!(library.call::<_, f64>("mixed", (2_i64, 1.5, 0, 1_i64)), -1.5);
}

/// A new stack has only 16 slots.
#[test]
fn more_arguments_than_slots() {
    let names: Vec<_> = (0..40).map(|index| format!("a{index}")).collect();
    // Every argument has its own weight, so that a wrong order changes the result.
    let sum: Vec<_> = names.iter().enumerate().map(|(index, name)| format!("{name} * {index}")).collect();
    let source = format!("pub fn sum({}) {{ {} }}", names.join(", "), sum.join(" + "));
    let mut library = Library::new(&source);

    let function = library.0.any_function("sum");
    let arguments: Vec<_> = (0..40).map(|index| wasmtime::Val::I64(1000 + index)).collect();
    let mut results = [wasmtime::Val::I64(0)];
    function.call(&mut library.0.store, &arguments, &mut results).expect("it doesn't trap");
    let expected: i64 = (0..40).map(|index| (1000 + index) * index).sum();
    assert_eq!(results[0].i64(), Some(expected));
    assert_eq!(library.stack_length(), 0);
}

const MODULES: [(&str, &str); 2] = [
    ("app/base", "pub const limits = [1, 2, 3]\npub fn name() { \"base\" }"),
    (
        "app",
        r#"
import app/base

const text = "text"

pub fn main() { echo "main" }

pub fn sum(x: Int) -> Int {
  let assert "text" = text
  let assert "base" <> _ = base.name() <> text
  add_all(base.limits, x)
}

fn add_all(numbers, sum) {
  case numbers {
    [] -> sum
    [first, ..rest] -> add_all(rest, sum + first)
  }
}
"#,
    ),
];

/// The strings and constants of all modules must exist, whatever is called first.
#[test]
fn before_and_after_start() {
    let mut library = Library::with_modules(&MODULES);
    assert_eq!(library.call::<i64, i64>("sum", 10), 16);
    assert_eq!(library.output(), "");
    for _ in 0..2 {
        library.call::<(), ()>("_start", ());
        assert_eq!(library.call::<i64, i64>("sum", 20), 26);
    }
    assert_eq!(library.output(), "\"main\"\n\"main\"\n");

    let mut library = Library::with_modules(&MODULES);
    library.call::<(), ()>("_start", ());
    assert_eq!(library.call::<i64, i64>("sum", 10), 16);
}

/// Preparing the program happens only once, and no call leaves anything behind.
#[test]
fn everything_is_released() {
    let mut library = Library::with_modules(&MODULES);
    let _: i64 = library.call("sum", 1_i64);
    let expected = library.0.live_blocks();
    for number in 0..1000_i64 {
        assert_eq!(library.call::<i64, i64>("sum", number), number + 6);
        library.call::<(), ()>("_start", ());
        assert_eq!(library.0.live_blocks(), expected);
    }
}

/// The host function `call_back` calls the export `callback`, while the program still runs and has
/// values on its stack.
#[test]
fn the_host_calls_back() {
    let mut library = Library::new(
        r#"
@external(webassembly, "test", "call_back")
fn call_back(n: Int) -> Int

pub fn callback(n: Int) -> Int {
  let text = "a" <> "b"
  let result = case n {
    0 -> 0
    _ -> n + call_back(n - 1)
  }
  let assert "ab" = text
  result
}
"#,
    );
    assert_eq!(library.call::<i64, i64>("callback", 0), 0);
    let expected = library.0.live_blocks();
    // The program stack grows inside of the calls. Much deeper calls overflow the wasm stack of the
    // tests, because every level has the functions of wasmtime on it too.
    for depth in [30, 60] {
        assert_eq!(library.call::<i64, i64>("callback", depth), depth * (depth + 1) / 2);
    }
    assert_eq!(library.0.live_blocks(), expected);
}

/// The instance still works, but the values of the function that panicked are never released.
#[test]
fn after_a_panic() {
    let mut library = Library::new(
        "
pub fn half(x: Int) -> Int {
  let text = \"a\" <> \"b\"
  case x % 2 {
    0 -> x / 2
    _ -> panic as text
  }
}
",
    );
    assert_eq!(library.call::<i64, i64>("half", 10), 5);
    assert_eq!(library.try_call::<i64, i64>("half", 5), Err(Trap::UnreachableCodeReached));
    assert_eq!(library.output(), "panic: ab\n");
    assert_eq!(library.try_call::<i64, i64>("half", 12), Ok(6));
    assert_ne!(library.stack_length(), 0);
}

#[test]
fn exported_functions() {
    let output = link_app(&[
        ("app/other", "pub fn other(x: Int) { x }"),
        (
            "app",
            r#"
import app/other

type Number = Int

pub type Wrapper { Wrapper(Int) }

// In the order of the source, not of the names.
pub fn inferred(x) { x + 1 }
pub fn alias(x: Number) -> Number { x }
pub fn labelled(first x: Int, second y: Float) { labelled(second: y, first: x) + 1 }
pub fn main() -> Int { inferred(1) }

// None of these.
pub fn memory() { 1 }
pub fn create_string(length: Int) { length }
fn private(x: Int) { x }
@internal
pub fn internal(x: Int) { private(x) }
pub const constant = inferred
pub fn generic(x) { x }
pub fn generic_result(x: Int) { panic as { "a" } }
pub fn nil_argument(x: Nil) { 1 }
pub fn text(x: String) { 1 }
pub fn text_result(x: Int) { "a" }
pub fn record(x: Wrapper) { 1 }
pub fn list_result() { [1] }
pub fn function_argument(f: fn(Int) -> Int) { f(1) }
@external(webassembly, "test", "half")
pub fn external(x: Float) -> Float
@external(erlang, "one", "two")
pub fn erlang(x: Int) -> Int
pub fn uses_erlang(x: Int) { erlang(x) }
"#,
        ),
    ])
    .expect("there is a main module");
    assert_eq!(exports(&output), ["memory", "_start", "inferred", "alias", "labelled", "main"]);
}

/// The only way to get the result of `main`.
#[test]
fn result_of_main() {
    let mut library = Library::new("pub fn main() { 40 + 2 }");
    assert_eq!(library.call::<(), i64>("main", ()), 42);
}

/// Any name in Gleam can be a name in WAT, also if it means something there.
#[test]
fn names() {
    let mut library = Library::new("pub fn module(x: Int) { x }\npub fn func_1(x: Int) { x }\npub fn init() { 7 }");
    assert_eq!(library.call::<i64, i64>("module", 1), 1);
    assert_eq!(library.call::<i64, i64>("func_1", 1), 1);
    assert_eq!(library.call::<(), i64>("init", ()), 7);
}

#[test]
fn wrapper() {
    let output = link_app(&[(
        "app",
        "pub fn run(a: Int, b: Float, c: Bool) -> Nil { run(a, b, c) }\npub fn main() -> Bool { True }",
    )])
    .expect("there is a main module");
    let (_, wrappers) = output.split_once("(func $export_").expect("there are wrappers");
    insta::assert_snapshot!(format!("(func $export_{wrappers}"));
}
