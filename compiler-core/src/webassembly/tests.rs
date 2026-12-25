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
mod let_assert;
mod list_patterns;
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

/// Compiles a single module without imports and snapshots the `WasmOp` tree of
/// each of its functions.
macro_rules! assert_wasm {
    ($src:expr $(,)?) => {{
        let compiled = $crate::webassembly::tests::compile_wasm($src);
        let output = format!(
            "----- SOURCE CODE\n{}\n\n----- COMPILED WASM\n{}",
            $src, compiled
        );
        insta::assert_snapshot!(insta::internals::AutoName, output, $src);
    }};
}
pub(crate) use assert_wasm;

fn compile(src: &str) -> TypedModule {
    let ids = UniqueIdGenerator::new();
    let mut modules = im::HashMap::new();
    let _ = modules.insert(PRELUDE_MODULE_NAME.into(), build_prelude(&ids));

    let mut ast =
        crate::parse::parse_module(Utf8PathBuf::from("test/path"), src, &WarningEmitter::null())
            .expect("syntax error")
            .module;
    ast.name = "my/mod".into();
    let mut config = PackageConfig::default();
    config.name = "thepackage".into();

    ModuleAnalyzerConstructor::<()> {
        target: Target::WebAssembly,
        ids: &ids,
        origin: Origin::Src,
        importable_modules: &modules,
        warnings: &TypeWarningEmitter::null(),
        direct_dependencies: &HashMap::new(),
        dev_dependencies: &HashSet::new(),
        target_support: TargetSupport::NotEnforced,
        package_config: &config,
    }
    .infer_module(ast, LineNumbers::new(src), "src/module.gleam".into())
    .expect("should successfully infer")
}

pub fn compile_wasm(src: &str) -> String {
    module_to_string(&compile(src))
}
