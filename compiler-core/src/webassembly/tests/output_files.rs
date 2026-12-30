// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the files that a build writes for the whole program.

use camino::{Utf8Path, Utf8PathBuf};
use wasmtime::{Engine, Module};

use super::{compile_modules, host::Program};
use crate::{
    codegen::WebAssemblyLinker,
    io::{FileSystemReader, FileSystemWriter, memory::InMemoryFileSystem},
    webassembly::{expr::module_to_fragment, link::Wasi},
};

const TEXT: &str = "/build/app.wat";
const BINARY: &str = "/build/app.wasm";

/// Writes the files of each module, as a build does, and then links them.
fn render(io: &InMemoryFileSystem, sources: &[(&str, &str)]) {
    let modules = compile_modules(sources);
    for module in &modules {
        let fragment = module_to_fragment(module);
        let path = Utf8PathBuf::from(format!("/build/{}/{}", module.type_info.package, module.name));
        let links = serde_json::to_string(&fragment.links).expect("links can be written as JSON");
        io.write(&path.with_extension("wat"), &fragment.code).expect("it is in memory");
        io.write(&path.with_extension("links.json"), &links).expect("it is in memory");
    }
    let interfaces =
        modules.iter().map(|module| (module.name.clone(), module.type_info.clone())).collect();
    WebAssemblyLinker::new(Utf8Path::new("/build"))
        .render(io, &"app".into(), &interfaces, Wasi::IfUsed)
        .expect("the program can be linked");
}

/// The names of the imports and exports. Panics if the code is invalid.
fn interface(code: &[u8]) -> (Vec<String>, Vec<String>) {
    let module = Module::new(&Engine::default(), code).expect("the code is valid");
    (
        module.imports().map(|import| import.name().into()).collect(),
        module.exports().map(|export| export.name().into()).collect(),
    )
}

const PRINT: &str = r#"
@external(webassembly, "gleam_runtime", "print")
fn print(text: String) -> Nil

pub fn main() { print("añ😀") }
"#;

#[test]
fn text_and_binary() {
    let io = InMemoryFileSystem::new();
    for (source, imports) in [("pub fn main() { 1 }", &[][..]), (PRINT, &["fd_write"])] {
        render(&io, &[("app", source)]);
        let text = io.read(Utf8Path::new(TEXT)).expect("the text is written");
        let binary = io.read_bytes(Utf8Path::new(BINARY)).expect("the binary is written");

        assert!(binary.starts_with(b"\0asm\x01\0\0\0"));
        let (binary_imports, binary_exports) = interface(&binary);
        assert_eq!(binary_imports, imports);
        assert_eq!((binary_imports, binary_exports), interface(text.as_bytes()));
    }
}

#[test]
fn binary_runs() {
    let io = InMemoryFileSystem::new();
    render(&io, &[("app", PRINT)]);
    let binary = io.read_bytes(Utf8Path::new(BINARY)).expect("the binary is written");

    let (mut store, instance) = Program::new(binary).start();
    instance
        .get_typed_func::<(), ()>(&mut store, "_start")
        .expect("it is exported")
        .call(&mut store, ())
        .expect("it doesn't trap");
    assert_eq!(store.data().stdout(), "añ😀");
}

#[test]
fn old_files_are_deleted_without_a_main_module() {
    let io = InMemoryFileSystem::new();
    let exist = || [TEXT, BINARY].map(|path| io.is_file(Utf8Path::new(path)));
    let other = [("other", "pub fn main() { 1 }")];

    render(&io, &[("app", "pub fn main() { 1 }")]);
    assert_eq!(exist(), [true, true]);
    render(&io, &other);
    assert_eq!(exist(), [false, false]);

    // An older compiler only wrote the text.
    io.write(Utf8Path::new(TEXT), "(module)").expect("it is in memory");
    render(&io, &other);
    assert_eq!(exist(), [false, false]);
}
