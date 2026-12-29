// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use crate::{
    Error,
    webassembly::{
        external::{ExternalFile, ExternalSource},
        ffi::{ExternalFileProblem, prepare},
        link::read_external_files,
        tests::{assert_run, compile_modules, find_file},
        expr::module_to_fragment,
    },
};

fn file() -> ExternalFile {
    ExternalFile { package: "pkg".into(), path: "app/a.wat".into() }
}

#[test]
fn names() {
    let source = r#"
;; $comment "
(; $a (; (module ;) " $b ;)
(global $count (mut i32) (i32.const 0))
(data $text "$c \" $d\\")
(func (;$no;) $add (param $a.b i32) (result i32)
  (call $rt.create_string (global.get $count)))
(func $"b c" (call $"rt.drop") (call $"add"))
(func(export "x")(call $add))
(func $rt.mine)
"#;
    let expected = r#"
;; $comment "
(; $a (; (module ;) " $b ;)
(global $ffi_pkg/app/a.wat.count (mut i32) (i32.const 0))
(data $ffi_pkg/app/a.wat.text "$c \" $d\\")
(func (;$no;) $ffi_pkg/app/a.wat.add (param $ffi_pkg/app/a.wat.a.b i32) (result i32)
  (call $rt.create_string (global.get $ffi_pkg/app/a.wat.count)))
(func $"ffi_pkg/app/a.wat.b c" (call $"rt.drop") (call $"ffi_pkg/app/a.wat.add"))
(func(export "x")(call $ffi_pkg/app/a.wat.add))
(func $rt.mine)
"#;
    let prepared = prepare(&file(), source).expect("the file is valid");
    assert_eq!(prepared.code, expected);
    let mut functions: Vec<_> = prepared.functions.into_iter().collect();
    functions.sort();
    assert_eq!(functions, ["add", "b c", "rt.mine"]);
}

#[test]
fn problems() {
    use ExternalFileProblem::{HasImport, HasModule, Unbalanced};
    for (source, expected) in [
        ("(module (func $a))", HasModule),
        (";; é\n( (; b ;) module $name)", HasModule),
        (r#"(import "a" "b" (func $a))"#, HasImport),
        (r#"(func $a (import "a" "b"))"#, HasImport),
        ("(func $a", Unbalanced),
        ("(func $a))", Unbalanced),
        (")(", Unbalanced),
        (r#"(data "a)"#, Unbalanced),
        (r#"(data "a\")"#, Unbalanced),
        (r#"(func $"a)"#, Unbalanced),
        ("(func $a) (; (; ;)", Unbalanced),
    ] {
        assert_eq!(prepare(&file(), source), Err(expected), "{source}");
    }
    for source in ["", "\u{feff}", ";; the end", "(func $module (call $import))", r#"(data "(module")"#] {
        assert!(prepare(&file(), source).is_ok(), "{source}");
    }
}

#[test]
fn paths() {
    let path = |path| match ExternalSource::new("pkg", "a/b/c", path) {
        ExternalSource::File(file) => (file.path.clone(), file.is_outside_of_package()),
        ExternalSource::Host { module } => panic!("{module} isn't a file"),
    };
    assert_eq!(path("./x.wat"), ("a/b/x.wat".into(), false));
    assert_eq!(path("x.wat"), ("a/b/x.wat".into(), false));
    assert_eq!(path("../d/./x.wat"), ("a/d/x.wat".into(), false));
    assert_eq!(path("../../x.wat"), ("x.wat".into(), false));
    assert_eq!(path("../../../x.wat"), ("../x.wat".into(), true));
    assert_eq!(path("../../../../x.wat"), ("../../x.wat".into(), true));
}

/// The error for a module `my/mod` with a function `add` from this path, when there is a file
/// `my/ffi.wat` with this content.
fn link_error(path: &str, content: &str) -> Error {
    let source = format!(
        "@external(webassembly, \"{path}\", \"add\")\npub fn plus(a: Int, b: Int) -> Int"
    );
    let sources = [("my/ffi.wat", content), ("my/mod", source.as_str())];
    let fragments: Vec<_> = compile_modules(&sources).iter().map(module_to_fragment).collect();
    read_external_files(&fragments, |file| Ok(find_file(&sources, file)))
        .expect_err("the file can't be linked")
}

#[test]
fn errors() {
    let errors: Vec<_> = [
        ("../../ffi.wat", ""),
        ("../ffi.wat", ""),
        ("./ffi.wat", "(module)"),
        ("./ffi.wat", "(import \"a\" \"b\" (func $add))"),
        ("./ffi.wat", "(func $add"),
        ("./ffi.wat", "(func $plus) ;; $add"),
    ]
    .map(|(path, content)| link_error(path, content).pretty_string())
    .into();
    insta::assert_snapshot!(errors.join("\n"));
}

/// The files have names of their own, and each one is linked once. So both modules use the same
/// counter of the first file.
#[test]
fn several_files() {
    assert_run!(
        ("counter.wat", r#"
(global $count (mut i64) (i64.const 0))
(func $next (result i64) (call $helper) (global.get $count))
(func $helper (global.set $count (i64.add (global.get $count) (i64.const 1))))"#),
        ("my/other.wat", r#"
(func $helper (param $x i64) (result i64) (i64.mul (local.get $x) (i64.const 2)))
(func $next (param $x i64) (result i64) (call $helper (local.get $x)))
;; the end"#),
        ("counter", r#"
@external(webassembly, "./counter.wat", "next")
pub fn next() -> Int
"#),
        r#"
import counter

@external(webassembly, "../counter.wat", "next")
fn next() -> Int

@external(webassembly, "./other.wat", "next")
fn double(x: Int) -> Int

pub fn main() {
  echo counter.next()
  echo next()
  echo double(21)
  echo counter.next()
}
"#,
        "1\n2\n42\n3\n"
    );
}

/// The file can use the runtime, to create Strings and to keep data in the memory.
#[test]
fn strings() {
    assert_run!(
        ("my/text.wat", r#"
(func $reverse (param $bytes i32) (param $length i32) (result i32)
  (local $result i32)
  (local $i i32)
  (local.set $result (call $rt.create_string (local.get $length)))
  (block $done
    (loop $next
      (br_if $done (i32.eq (local.get $i) (local.get $length)))
      (i32.store8 offset=7
        (i32.add (local.get $result) (i32.sub (local.get $length) (local.get $i)))
        (i32.load8_u (i32.add (local.get $bytes) (local.get $i))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $next)))
  (local.get $result))

(func $is_empty (param $bytes i32) (param $length i32) (result i32)
  (i32.eqz (local.get $length)))"#),
        r#"
@external(webassembly, "./text.wat", "reverse")
fn reverse(text: String) -> String

@external(webassembly, "./text.wat", "is_empty")
fn is_empty(text: String) -> Bool

pub fn main() {
  let text = "abc" <> "def"
  echo reverse(text)
  echo reverse(reverse(text)) == text
  echo is_empty(reverse(""))
  echo is_empty(text)
}
"#,
        "\"fedcba\"\nTrue\nTrue\nFalse\n"
    );
}
