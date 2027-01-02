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
pub struct Library(pub Heap);

impl Library {
    pub fn new(source: &str) -> Self {
        Self::with_modules(&[("app", source)])
    }

    pub fn with_modules(sources: &[(&str, &str)]) -> Self {
        let output = link_app(sources).expect("there is a main module");
        let fields = output.trim_end().strip_suffix(')').expect("it is a module");
        Self(Heap::start(&Program::new(format!("{fields}{HEAP_EXPORTS}{OBJECT_EXPORTS}
(export \"init_for_test\" (func $init)))"))))
    }

    pub fn try_call<P: WasmParams, R: WasmResults>(&mut self, name: &str, arguments: P) -> Result<R, Trap> {
        let function = self.0.function::<P, R>(name);
        function
            .call(&mut self.0.store, arguments)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    /// Also checks that the program stack is empty afterwards.
    #[track_caller]
    pub fn call<P: WasmParams, R: WasmResults>(&mut self, name: &str, arguments: P) -> R {
        let result = self.try_call(name, arguments).expect(name);
        assert_eq!(self.stack_length(), 0, "values on the program stack after {name}");
        result
    }

    fn stack_length(&mut self) -> u32 {
        let program_stack = self.0.read_global("program_stack");
        self.0.word(program_stack + 4)
    }

    /// A String for an argument, as the host has to create it.
    pub fn create(&mut self, text: &str) -> u32 {
        let string = self.call("create_string", text.len() as u32);
        self.0.memory
            .write(&mut self.0.store, string as usize + 8, text.as_bytes())
            .expect("it is in the memory");
        string
    }

    /// The text of a result, which is released.
    #[track_caller]
    pub fn take(&mut self, string: u32) -> String {
        let length = self.0.word(string + 4) as usize;
        let start = string as usize + 8;
        let bytes = self.0.memory.data(&self.0.store).get(start..start + length);
        let text = String::from_utf8(bytes.expect("it is in the memory").to_vec()).expect("it is UTF-8");
        self.call::<u32, ()>("release_string", string);
        text
    }

    pub fn output(&self) -> String {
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

const TEXTS: &str = r#"
const constant = "constant"

pub fn greet(name: String) -> String { "Hello, " <> name <> "!" }
pub fn same(text: String) { text }
pub fn unused(_text: String) { 1 }
pub fn twice(text: String) { text <> text }
pub fn rest(text: String) {
  case text {
    "a" <> rest -> rest
    _ -> "none"
  }
}
pub fn literal() { "literal é" }
pub fn get_constant() { constant }
pub fn is_empty(text: String) { text == "" }
pub fn mixed(a: String, b: Int, c: String, d: Float, e: Bool) -> String {
  case b == 2 && d == 1.5 && e {
    True -> c <> a
    False -> "wrong"
  }
}
"#;

/// Two instances. In the second one, using a freed String traps or gives a wrong text.
pub fn both(source: &str) -> [Library; 2] {
    [0, 1].map(|keep_freed| {
        let mut library = Library::new(source);
        library.0.set_global("keep_freed", keep_freed);
        library
    })
}

#[test]
fn strings() {
    for mut library in both(TEXTS) {
        // Everything that the program keeps exists after the first call.
        library.call::<(), ()>("init_for_test", ());
        let expected = library.0.live_blocks();
        let long = "añ😀".repeat(50_000);
        for text in ["", "a", "añ😀", "\0 \" \n", &long] {
            for (function, result) in [
                ("greet", format!("Hello, {text}!")),
                ("same", text.into()),
                ("twice", text.repeat(2)),
                ("rest", text.strip_prefix('a').unwrap_or("none").into()),
            ] {
                let argument = library.create(text);
                let string = library.call(function, argument);
                assert_eq!(library.take(string), result, "{function}");
            }
            let argument = library.create(text);
            assert_eq!(library.call::<u32, i64>("unused", argument), 1);
            let argument = library.create(text);
            assert_eq!(library.call::<u32, i32>("is_empty", argument), i32::from(text.is_empty()));
            assert_eq!(library.0.live_blocks(), expected);
        }

        let (a, c) = (library.create("a"), library.create("c"));
        let string = library.call("mixed", (a, 2_i64, c, 1.5, 1));
        assert_eq!(library.take(string), "ca");
        assert_eq!(library.0.live_blocks(), expected);
    }
}

/// The program has its own reference to these, so the host can't free the memory directly.
#[test]
fn literals_and_constants_are_kept() {
    for mut library in both(TEXTS) {
        for (function, text) in [("literal", "literal é"), ("get_constant", "constant")] {
            let first: u32 = library.call(function, ());
            assert_eq!(library.0.word(first), if function == "literal" { 2 } else { 3 });
            assert_eq!(library.take(first), text);
            let expected = library.0.live_blocks();
            for _ in 0..1000 {
                let string: u32 = library.call(function, ());
                assert_eq!(string, first);
                assert_eq!(library.take(string), text);
            }
            assert_eq!(library.0.live_blocks(), expected);
        }
    }
}

/// The call takes over the reference that the host got.
#[test]
fn results_as_arguments() {
    for mut library in both(TEXTS) {
        library.call::<(), ()>("init_for_test", ());
        let expected = library.0.live_blocks();
        for _ in 0..1000 {
            let literal: u32 = library.call("literal", ());
            let greeting: u32 = library.call("greet", literal);
            let same: u32 = library.call("same", greeting);
            let twice = library.call("twice", same);
            assert_eq!(library.take(twice), "Hello, literal é!Hello, literal é!");
            assert_eq!(library.0.live_blocks(), expected);
        }
        let literal = library.call("literal", ());
        assert_eq!(library.take(literal), "literal é");
    }
}

/// Without a call that has prepared the program before.
#[test]
fn strings_before_any_call() {
    for mut library in both(TEXTS) {
        let string = library.0.function::<u32, u32>("create_string");
        let string = string.call(&mut library.0.store, 3).expect("there is enough memory");
        library.call::<u32, ()>("release_string", string);
        let argument = library.create("b");
        let string = library.call("greet", argument);
        assert_eq!(library.take(string), "Hello, b!");

        let mut library = Library::new(TEXTS);
        let first = library.0.function::<u32, u32>("create_string");
        let first = first.call(&mut library.0.store, 0).expect("there is enough memory");
        let string = library.call("greet", first);
        assert_eq!(library.take(string), "Hello, !");
    }
}

#[test]
fn the_host_calls_back_with_strings() {
    for mut library in both(
        r#"
@external(webassembly, "test", "call_back_text")
fn call_back(text: String) -> String

pub fn callback_text(text: String) -> String {
  case text {
    "." <> rest -> "(" <> call_back(rest) <> ")"
    _ -> text
  }
}
"#,
    ) {
        library.call::<(), ()>("init_for_test", ());
        let expected = library.0.live_blocks();
        for _ in 0..10 {
            let argument = library.create("....é");
            let string = library.call("callback_text", argument);
            assert_eq!(library.take(string), "((((é))))");
            assert_eq!(library.0.live_blocks(), expected);
        }
    }
}

/// Programs that don't need them don't have `create_string` and `release_string`.
#[test]
fn exports_for_strings() {
    let both = &["memory", "create_string", "release_string", "run"][..];
    for (source, expected) in [
        ("pub fn run(x: String) { 1 }", both),
        ("pub fn run() { \"a\" }", both),
        ("pub fn run() { \"a\" == \"b\" }", &["memory", "run"]),
        // An import that results in a String only needs to create them.
        (
            "@external(webassembly, \"test\", \"repeat\")
fn repeat(a: String, b: Int) -> String
pub fn run() { repeat(\"a\", 2) == \"aa\" }",
            &["memory", "create_string", "run"],
        ),
    ] {
        let output = link_app(&[("app", source)]).expect("there is a main module");
        assert_eq!(exports(&output), expected, "{source}");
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
pub fn release_string(x: Int) { x }
pub fn retain_function(x: Int) { x }
pub fn release_function(x: Int) { x }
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
        "pub fn run(a: Int, b: Float, c: Bool) -> Nil { run(a, b, c) }
pub fn main() -> Bool { True }
pub fn text(a: String) -> String { a }",
    )])
    .expect("there is a main module");
    let (_, wrappers) = output.split_once("(func $export_").expect("there are wrappers");
    insta::assert_snapshot!(format!("(func $export_{wrappers}"));
}
