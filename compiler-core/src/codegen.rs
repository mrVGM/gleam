// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2020 The Gleam contributors

#[cfg(test)]
mod tests;

use crate::{
    Error, Result,
    build::{
        ErlangAppCodegenConfiguration, ErlangOutput, Module, module_erlang_name,
        package_compiler::StdlibPackage,
    },
    config::PackageConfig,
    erlang,
    error::{FileIoAction, FileIoCause, FileKind},
    io::{FileSystemReader, FileSystemWriter},
    javascript::{self, ModuleConfig},
    type_::ModuleInterface,
    webassembly::{
        expr::module_to_fragment,
        link::{Fragment, Wasi, link, to_binary},
    },
};
use ecow::EcoString;
use erlang::escape_atom_string;
use erlang_generation::{ErlangBinaryBuilder, ErlangSourceBuilder};
use itertools::Itertools;
use src_span::LineNumbers;
use std::fmt::Debug;

use camino::{Utf8Path, Utf8PathBuf};

/// A code generator that creates a .erl Erlang module and record header files
/// for each Gleam module in the package.
#[derive(Debug)]
pub struct Erlang<'a> {
    build_directory: &'a Utf8Path,
    include_directory: &'a Utf8Path,
}

impl<'a> Erlang<'a> {
    pub fn new(build_directory: &'a Utf8Path, include_directory: &'a Utf8Path) -> Self {
        Self {
            build_directory,
            include_directory,
        }
    }

    pub fn render<Writer: FileSystemWriter>(
        &self,
        output: ErlangOutput,
        writer: Writer,
        modules: &[Module],
        root: &Utf8Path,
    ) -> Result<()> {
        for module in modules {
            let erl_name = module.erlang_name();
            self.erlang_module(output, &writer, module, &erl_name, root)?;
            self.erlang_record_headers(&writer, module, &erl_name)?;
        }
        Ok(())
    }

    fn erlang_module<Writer: FileSystemWriter>(
        &self,
        output: ErlangOutput,
        writer: &Writer,
        module: &Module,
        erl_name: &str,
        root: &Utf8Path,
    ) -> Result<()> {
        let line_numbers = LineNumbers::new(&module.code);

        match output {
            ErlangOutput::Binary => {
                let name = format!("{erl_name}.abstr");
                let path = self.build_directory.join(&name);

                let builder = ErlangBinaryBuilder::new(Some(&line_numbers));
                let output = erlang::module(builder, &module.ast, &line_numbers, root);
                tracing::debug!(name = ?name, "Generated Erlang module");
                writer.write_bytes(&path, &output)
            }
            ErlangOutput::Textual => {
                let name = format!("{erl_name}.erl");
                let path = self.build_directory.join(&name);

                let builder = ErlangSourceBuilder::default();
                let output = erlang::module(builder, &module.ast, &line_numbers, root);
                tracing::debug!(name = ?name, "Generated Erlang module");
                writer.write(&path, &output)
            }
        }
    }

    fn erlang_record_headers<Writer: FileSystemWriter>(
        &self,
        writer: &Writer,
        module: &Module,
        erl_name: &str,
    ) -> Result<()> {
        for (name, text) in erlang::records(&module.ast) {
            let name = format!("{erl_name}_{name}.hrl");
            tracing::debug!(name = ?name, "Generated Erlang header");
            writer.write(&self.include_directory.join(name), &text)?;
        }
        Ok(())
    }
}

/// A code generator that creates a .app Erlang application file for the package
#[derive(Debug)]
pub struct ErlangApp<'a> {
    output_directory: &'a Utf8Path,
    config: &'a ErlangAppCodegenConfiguration,
}

impl<'a> ErlangApp<'a> {
    pub fn new(output_directory: &'a Utf8Path, config: &'a ErlangAppCodegenConfiguration) -> Self {
        Self {
            output_directory,
            config,
        }
    }

    pub fn render<Writer: FileSystemWriter>(
        &self,
        writer: Writer,
        config: &PackageConfig,
        compiled_modules: Vec<EcoString>,
    ) -> Result<()> {
        fn tuple(key: &str, value: &str) -> String {
            format!("    {{{key}, {value}}},\n")
        }

        let path = self.output_directory.join(format!("{}.app", config.name));

        let start_module = match config.erlang.application_start_module.as_ref() {
            None => "".into(),
            Some(module) => {
                let module = module_erlang_name(module);
                let argument = match config.erlang.application_start_argument.as_ref() {
                    Some(argument) => argument.as_str(),
                    None => "[]",
                };
                tuple("mod", &format!("{{'{module}', {argument}}}"))
            }
        };

        let modules = compiled_modules
            .into_iter()
            .sorted()
            .map(escape_atom_string)
            .join(",\n               ");

        let applications = config
            .dependencies
            .keys()
            .chain(
                config
                    .dev_dependencies
                    .keys()
                    .take_while(|_| self.config.include_dev_deps),
            )
            .map(|name| self.config.package_name_overrides.get(name).unwrap_or(name))
            .chain(config.erlang.extra_applications.iter())
            .sorted()
            .join(",\n                    ");

        let text = format!(
            r#"{{application, {package}, [
{start_module}    {{vsn, "{version}"}},
    {{applications, [{applications}]}},
    {{description, "{description}"}},
    {{modules, [{modules}]}},
    {{registered, []}}
]}}.
"#,
            applications = applications,
            description = escape_erlang_string_content(&config.description),
            modules = modules,
            package = config.name,
            start_module = start_module,
            version = config.version,
        );

        writer.write(&path, &text)
    }
}

fn escape_erlang_string_content(content: &str) -> String {
    content.replace('\\', "\\\\").replace('"', "\\\"")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeScriptDeclarations {
    None,
    Emit,
}

#[derive(Debug)]
pub struct JavaScript<'a> {
    output_directory: &'a Utf8Path,
    prelude_location: &'a Utf8Path,
    project_root: &'a Utf8Path,
    typescript: TypeScriptDeclarations,
    source_map: bool,
}

impl<'a> JavaScript<'a> {
    pub fn new(
        output_directory: &'a Utf8Path,
        typescript: TypeScriptDeclarations,
        source_map: bool,
        prelude_location: &'a Utf8Path,
        project_root: &'a Utf8Path,
    ) -> Self {
        Self {
            prelude_location,
            output_directory,
            project_root,
            typescript,
            source_map,
        }
    }

    pub fn render(
        &self,
        writer: &impl FileSystemWriter,
        modules: &[Module],
        stdlib_package: StdlibPackage,
    ) -> Result<()> {
        for module in modules {
            let js_name = module.name.clone();
            if self.typescript == TypeScriptDeclarations::Emit {
                self.ts_declaration(writer, module, &js_name)?;
            }
            self.js_module(writer, module, &js_name, stdlib_package)?;
        }
        self.write_prelude(writer)?;
        Ok(())
    }

    fn write_prelude(&self, writer: &impl FileSystemWriter) -> Result<()> {
        let rexport = format!("export * from \"{}\";\n", self.prelude_location);
        let prelude_path = &self.output_directory.join("gleam.mjs");

        // This check skips unnecessary `gleam.mjs` writes which confuse
        // watchers and HMR build tools
        if !writer.exists(prelude_path) {
            writer.write(prelude_path, &rexport)?;
        }

        if self.typescript == TypeScriptDeclarations::Emit {
            let rexport = format!(
                "export * from \"{}\";\nexport type * from \"{}\";\n",
                self.prelude_location,
                self.prelude_location.as_str().replace(".mjs", ".d.mts")
            );
            let prelude_declaration_path = &self.output_directory.join("gleam.d.mts");

            // Type declaration may trigger badly configured watchers
            if !writer.exists(prelude_declaration_path) {
                writer.write(prelude_declaration_path, &rexport)?;
            }
        }

        Ok(())
    }

    fn ts_declaration(
        &self,
        writer: &impl FileSystemWriter,
        module: &Module,
        js_name: &str,
    ) -> Result<()> {
        let name = format!("{js_name}.d.mts");
        let path = self.output_directory.join(name);
        let output = javascript::ts_declaration(&module.ast);
        tracing::debug!(name = ?js_name, "Generated TS declaration");
        writer.write(&path, &output)
    }

    fn js_module(
        &self,
        writer: &impl FileSystemWriter,
        module: &Module,
        js_name: &str,
        stdlib_package: StdlibPackage,
    ) -> Result<()> {
        let name = format!("{js_name}.mjs");
        let path = self.output_directory.join(name);
        let line_numbers = LineNumbers::new(&module.code);
        let (output, source_map) = javascript::module(ModuleConfig {
            module: &module.ast,
            line_numbers: &line_numbers,
            path: &module.input_path,
            project_root: self.project_root,
            src: &module.code,
            typescript: self.typescript,
            source_map: self.source_map,
            stdlib_package,
        });
        tracing::debug!(name = ?js_name, "Generated js module");
        writer.write(&path, &output)?;

        if let Some(source_map) = source_map {
            let mut output = Vec::new();
            // We first write to a vector then build a string, hoping that
            // the `sourcemap` crate generated a valid sourcemap. If it
            // did not, it is a bug that should be reported.
            //
            // SourceMap currently does not support being written directly
            // to a string.
            source_map
                .to_writer(&mut output)
                .expect("Failed to write sourcemap to memory.");
            let content =
                String::from_utf8(output).expect("Sourcemap did not generate valid UTF-8.");
            let source_map_path = self.output_directory.join(format!("{js_name}.mjs.map"));
            tracing::debug!(path = ?source_map_path, name = ?js_name, "Emitting sourcemap for module");
            writer.write(&source_map_path, &content)?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct WebAssembly<'a> {
    output_directory: &'a Utf8Path,
}

impl<'a> WebAssembly<'a> {
    pub fn new(output_directory: &'a Utf8Path) -> Self {
        WebAssembly {
            output_directory
        }
    }

    pub fn render(
        &self,
        writer: &impl FileSystemWriter,
        modules: &[Module],
    ) -> Result<()> {

        for module in modules {
            let fragment = module_to_fragment(&module.ast);
            let wat_path = self.output_directory.join(format!("{}.wat", module.name));
            writer.write(&wat_path, &fragment.code)?;
            // The linker needs this too, also for modules that are cached by then.
            let links = serde_json::to_string(&fragment.links)
                .expect("links can be written as JSON");
            writer.write(&links_path(self.output_directory, &module.name), &links)?;
        }

        Ok(())
    }
}

/// The file with the `Links` of a module. No module can have this name.
fn links_path(package_directory: &Utf8Path, module: &EcoString) -> Utf8PathBuf {
    package_directory.join(format!("{module}.links.json"))
}

/// Joins the files that `WebAssembly` wrote for each module into a single program.
#[derive(Debug)]
pub struct WebAssemblyLinker<'a> {
    /// The directory that holds the output of every package.
    build_directory: &'a Utf8Path,
}

impl<'a> WebAssemblyLinker<'a> {
    pub fn new(build_directory: &'a Utf8Path) -> Self {
        Self { build_directory }
    }

    /// Writes the program as text and in the binary format, which is what most hosts need.
    pub fn render(
        &self,
        io: &(impl FileSystemReader + FileSystemWriter),
        root_package: &EcoString,
        modules: &imbl::HashMap<EcoString, ModuleInterface>,
        wasi: Wasi,
    ) -> Result<()> {
        let text_path = self.build_directory.join(format!("{root_package}.wat"));
        let binary_path = self.build_directory.join(format!("{root_package}.wasm"));
        if let Some(text) = self.link(io, root_package, modules, wasi)? {
            // If this fails, both files of the last build stay as they are.
            let binary = to_binary(&text);
            io.write(&text_path, &text)?;
            return io.write_bytes(&binary_path, &binary);
        }
        // The main module may have been removed since the last build.
        for path in [text_path, binary_path] {
            if io.is_file(&path) {
                io.delete_file(&path)?;
            }
        }
        Ok(())
    }

    /// The code of the whole program, or `None` if there is no module with the name of the root
    /// package.
    pub fn link(
        &self,
        io: &impl FileSystemReader,
        root_package: &EcoString,
        modules: &imbl::HashMap<EcoString, ModuleInterface>,
        wasi: Wasi,
    ) -> Result<Option<String>> {
        link(root_package, modules, wasi, |module| {
            let directory = self.build_directory.join(module.package.as_str());
            let code = io.read(&directory.join(format!("{}.wat", module.name)))?;
            let path = links_path(&directory, &module.name);
            let links =
                serde_json::from_str(&io.read(&path)?).map_err(|error| Error::FileIo {
                    kind: FileKind::File,
                    action: FileIoAction::Parse,
                    path,
                    cause: FileIoCause::Other(error.to_string()),
                })?;
            Ok(Fragment { module: module.name.clone(), code, links })
        })
    }
}
