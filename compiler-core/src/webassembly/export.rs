// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Functions of a program that its host can call.
//!
//! Compiled functions have their arguments and results on the program stack, which a host knows
//! nothing about. So each exported function gets a wrapper with wasm parameters:
//!
//! | Gleam      | Parameter and result                     |
//! |------------|------------------------------------------|
//! | Int, Float | `i64`, `f64`                             |
//! | Bool       | `i32`, where anything but 0 is True      |
//! | String     | `i32`, the address of a String object    |
//! | Nil        | no result, and not allowed as a parameter |
//!
//! A String is one reference to its object, which moves with the address. So an argument belongs to
//! the program after the call, and a result to the host, which has to release it. This is unlike the
//! arguments of external functions, which are only borrowed.

use std::fmt::{Display, Formatter};

use ecow::EcoString;

use super::{
    expr::{wasm_name, wasm_value_type_of},
    external::ExternalType,
    wasm_op::WasmName,
    wasm_value::WasmValueType,
};
use crate::{
    build::Target,
    type_::{ModuleInterface, Type, ValueConstructor, ValueConstructorVariant},
};

/// Names that a program already exports for other things. `_start` is not a name in Gleam.
const RESERVED_NAMES: [&str; 3] = ["memory", "create_string", "release_string"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    function: WasmName,
    /// Everything but Nil.
    arguments: Vec<ExternalType>,
    result: ExternalType,
}

impl Export {
    /// Whether the host has to create or release Strings to call it.
    pub fn has_strings(&self) -> bool {
        self.arguments.contains(&ExternalType::String) || self.result == ExternalType::String
    }
}

/// The public functions of a module that can be exported, in the order of the source.
pub fn exports(module: &ModuleInterface) -> Vec<Export> {
    let mut exports: Vec<_> = module
        .values
        .iter()
        .filter_map(|(name, value)| {
            Some((value.definition_location().span.start, export(module, name, value)?))
        })
        .collect();
    exports.sort_by_key(|(start, _)| *start);
    exports.into_iter().map(|(_, export)| export).collect()
}

/// `None` if the value isn't a public function of the module with Gleam code for this target, or if
/// it has other types.
fn export(module: &ModuleInterface, name: &EcoString, value: &ValueConstructor) -> Option<Export> {
    let ValueConstructorVariant::ModuleFn { implementations, external_webassembly: None, .. } =
        &value.variant
    else {
        return None;
    };
    if !value.publicity.is_public()
        || !implementations.supports(Target::WebAssembly)
        || RESERVED_NAMES.contains(&name.as_str())
    {
        return None;
    }

    let (arguments, result) = value.type_.fn_types()?;
    let arguments =
        arguments.iter().map(|argument| argument_type(argument)).collect::<Option<_>>()?;
    let result =
        if result.is_nil() { ExternalType::Nil } else { argument_type(&result)? };
    Some(Export { function: wasm_name(&module.name, name), arguments, result })
}

/// The types that a host can pass.
fn argument_type(type_: &Type) -> Option<ExternalType> {
    match wasm_value_type_of(type_) {
        WasmValueType::Int => Some(ExternalType::Int),
        WasmValueType::Float => Some(ExternalType::Float),
        WasmValueType::Bool => Some(ExternalType::Bool),
        WasmValueType::String => Some(ExternalType::String),
        WasmValueType::Nil
        | WasmValueType::List
        | WasmValueType::Record
        | WasmValueType::Function
        | WasmValueType::Tuple
        | WasmValueType::BitArray
        | WasmValueType::Generic => None,
    }
}

/// Prints the wrapper. It pushes the arguments, and the function replaces them with its result. So
/// the program stack is as before when it returns, also if the program was already running and
/// called the host.
///
/// The count of a String doesn't change, because its reference only moves to the stack or from it.
///
/// `$init` comes first, because the host can call any function first.
impl Display for Export {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let Self { function, arguments, result } = self;
        write!(f, "(func $export_{function} (export \"{}\")", function.name)?;
        for (index, argument) in arguments.iter().enumerate() {
            // A String has the same type as in the result, and not two numbers as for externals.
            write!(f, " (param ${index}{})", argument.result())?;
        }
        writeln!(f, " (result{})", result.result())?;
        writeln!(f, " (call $init)")?;
        if !arguments.is_empty() {
            writeln!(f, " (drop (call $rt.enter (i32.const 0) (i32.const {})))", arguments.len())?;
        }
        for (index, argument) in arguments.iter().enumerate() {
            let argument = match argument {
                ExternalType::Int => format!("(call $rt.push_int (local.get ${index}))"),
                ExternalType::Float => format!("(call $rt.push_float (local.get ${index}))"),
                ExternalType::Bool => {
                    format!("(call $rt.push_bool (i32.ne (local.get ${index}) (i32.const 0)))")
                }
                ExternalType::String => format!("(call $rt.push_string (local.get ${index}))"),
                ExternalType::Nil => unreachable!("functions with a Nil argument aren't exported"),
            };
            writeln!(f, " {argument}")?;
        }
        writeln!(f, " (call $fn_{function})")?;
        let result = match result {
            ExternalType::Int => "(call $rt.pop_int)",
            ExternalType::Float => "(call $rt.pop_float)",
            ExternalType::Bool => "(call $rt.pop_bool)",
            ExternalType::Nil => "(call $rt.drop)",
            ExternalType::String => "(call $rt.pop_string)",
        };
        writeln!(f, " {result})")
    }
}
