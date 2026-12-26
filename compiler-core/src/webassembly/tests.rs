use std::collections::{HashMap, HashSet};

use camino::Utf8PathBuf;

use crate::{
    analyse::{ModuleAnalyzerConstructor, TargetSupport},
    ast::TypedModule,
    build::{Origin, Target},
    config::PackageConfig,
    line_numbers::LineNumbers,
    type_::{PRELUDE_MODULE_NAME, build_prelude},
    uid::UniqueIdGenerator,
    warning::{TypeWarningEmitter, WarningEmitter},
    webassembly::expr::module_to_string,
};

mod assert;
mod bit_arrays;
mod blocks;
mod calls;
mod case;
mod closures;
mod constants;
mod echo;
mod function_values;
mod externals;
mod functions;
mod guards;
mod imports;
mod let_assert;
mod list_patterns;
mod link;
mod lists;
mod generics;
mod literals;
mod nil;
mod opaque_types;
mod operators;
mod panics;
mod pipelines;
mod records;
mod string_patterns;
mod tail_calls;
mod tuples;
mod use_;
mod variables;

/// Compiles a module and snapshots the `WasmOp` tree of each of its functions. The
/// modules it can import come first, as pairs of a name and a source.
macro_rules! assert_wasm {
    ($(($name:literal, $module_src:literal)),+, $src:literal $(,)?) => {{
        let dependencies = [$(($name, $module_src)),+];
        let compiled = $crate::webassembly::tests::compile_wasm(&dependencies, $src);
        let mut output = String::from("----- SOURCE CODE\n");
        for (name, src) in dependencies {
            output.push_str(&format!("-- {name}.gleam\n{src}\n\n"));
        }
        output.push_str(&format!("-- my/mod.gleam\n{}\n\n----- COMPILED WASM\n{compiled}", $src));
        insta::assert_snapshot!(insta::internals::AutoName, output, $src);
    }};

    ($src:expr $(,)?) => {{
        let compiled = $crate::webassembly::tests::compile_wasm(&[], $src);
        let output = format!(
            "----- SOURCE CODE\n{}\n\n----- COMPILED WASM\n{}",
            $src, compiled
        );
        insta::assert_snapshot!(insta::internals::AutoName, output, $src);
    }};
}
pub(crate) use assert_wasm;

/// Compiles the modules in order, so each can import the ones before it.
pub fn compile_modules(sources: &[(&str, &str)]) -> Vec<TypedModule> {
    let ids = UniqueIdGenerator::new();
    let mut importable = im::HashMap::new();
    let _ = importable.insert(PRELUDE_MODULE_NAME.into(), build_prelude(&ids));
    let mut config = PackageConfig::default();
    config.name = "thepackage".into();

    sources.iter().map(|(name, src)| {
        let mut ast =
            crate::parse::parse_module(Utf8PathBuf::from("test/path"), src, &WarningEmitter::null())
                .expect("syntax error")
                .module;
        ast.name = (*name).into();

        let module = ModuleAnalyzerConstructor::<()> {
            target: Target::WebAssembly,
            ids: &ids,
            origin: Origin::Src,
            importable_modules: &importable,
            warnings: &TypeWarningEmitter::null(),
            direct_dependencies: &HashMap::new(),
            dev_dependencies: &HashSet::new(),
            target_support: TargetSupport::NotEnforced,
            package_config: &config,
        }
        .infer_module(ast, LineNumbers::new(src), "src/module.gleam".into())
        .expect("should successfully infer");
        let _ = importable.insert((*name).into(), module.type_info.clone());
        module
    }).collect()
}

pub fn compile_wasm(dependencies: &[(&str, &str)], src: &str) -> String {
    let sources = [dependencies, &[("my/mod", src)]].concat();
    let modules = compile_modules(&sources);
    module_to_string(modules.last().expect("the module was compiled last"))
}
