// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Functions with `@external(webassembly, ...)`, and how values are passed to them.
//!
//! The code outside of Gleam sees plain wasm types, and nothing of the program stack:
//!
//! | Gleam  | Parameters                               | Result                          |
//! |--------|------------------------------------------|---------------------------------|
//! | Int    | `i64`                                    | `i64`                           |
//! | Float  | `f64`                                    | `f64`                           |
//! | Bool   | `i32`, 1 for True and 0 for False        | `i32`, anything but 0 is True   |
//! | Nil    | none                                     | none                            |
//! | String | two `i32`: the address of the UTF-8      | `i32`: a new String object from |
//! |        | bytes, and how many there are            | `$rt.create_string`             |
//!
//! Arguments are borrowed. They are only valid during the call, and the caller releases them.

use std::fmt::{Display, Formatter};

use serde::{Deserialize, Serialize};

use crate::webassembly::{wasm_op::WasmName, wasm_value::WasmValueType};

/// The module of all functions of WASI preview 1.
pub const WASI_MODULE: &str = "wasi_snapshot_preview1";

/// A type of which values can be passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExternalType {
    Int,
    Float,
    Bool,
    Nil,
    String,
}

impl ExternalType {
    pub fn new(value_type: WasmValueType) -> Self {
        match value_type {
            WasmValueType::Int => Self::Int,
            WasmValueType::Float => Self::Float,
            WasmValueType::Bool => Self::Bool,
            WasmValueType::Nil => Self::Nil,
            WasmValueType::String => Self::String,
            WasmValueType::List
            | WasmValueType::Record
            | WasmValueType::Function
            | WasmValueType::Tuple
            | WasmValueType::BitArray
            | WasmValueType::Generic => {
                unreachable!("the type checker rejects externals with other types")
            }
        }
    }

    fn parameters(self) -> &'static str {
        match self {
            Self::Int => " i64",
            Self::Float => " f64",
            Self::Bool => " i32",
            Self::Nil => "",
            Self::String => " i32 i32",
        }
    }

    fn result(self) -> &'static str {
        match self {
            Self::Int => " i64",
            Self::Float => " f64",
            Self::Bool | Self::String => " i32",
            Self::Nil => "",
        }
    }
}

/// The external implementation of a Gleam function.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct External {
    /// The Gleam function.
    pub gleam_function: WasmName,
    /// The first string of the attribute.
    pub module: String,
    /// The second string of the attribute.
    pub function: String,
    pub arguments: Vec<ExternalType>,
    pub result: ExternalType,
}

impl External {
    /// The import that the host has to provide. Every Gleam function has one of its own, because
    /// they can give the same import different types.
    ///
    /// The names need no escaping, because the type checker allows only a few characters.
    pub fn import(&self) -> String {
        let Self { module, function, .. } = self;
        format!(r#"(import "{module}" "{function}" (func {}))"#, self.signature())
    }

    /// A function that takes the place of the import when nothing in the program uses it, so that
    /// the host doesn't have to provide it. The code of the module still has a call of it.
    pub fn unused(&self) -> String {
        format!("(func {} (unreachable))", self.signature())
    }

    pub fn is_wasi(&self) -> bool {
        self.module == WASI_MODULE
    }

    fn signature(&self) -> String {
        let parameters: String =
            self.arguments.iter().map(|argument| argument.parameters()).collect();
        format!("{} (param{parameters}) (result{})", self.identifier(), self.result.result())
    }

    /// The WAT name of the function to call.
    fn identifier(&self) -> String {
        format!("$import_{}", self.gleam_function)
    }
}

/// Prints the call, which reads the arguments from the first slots of the function and pushes the
/// result.
impl Display for External {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let mut call = format!("(call {}", self.identifier());
        for (offset, argument) in self.arguments.iter().enumerate() {
            let data = format!("(call $rt.slot_data (local.get $start) (i32.const {offset}))");
            call.push_str(&match argument {
                ExternalType::Int => format!(" {data}"),
                ExternalType::Float => format!(" (f64.reinterpret_i64 {data})"),
                ExternalType::Bool => format!(" (i32.wrap_i64 {data})"),
                ExternalType::Nil => continue,
                // A String object has its length at offset 4 and its bytes at offset 8.
                ExternalType::String => format!(
                    " (i32.add (i32.wrap_i64 {data}) (i32.const 8)) (i32.load offset=4 (i32.wrap_i64 {data}))"
                ),
            });
        }
        call.push(')');

        match self.result {
            ExternalType::Int => write!(f, "(call $rt.push_int {call})"),
            ExternalType::Float => write!(f, "(call $rt.push_float {call})"),
            ExternalType::Bool => {
                write!(f, "(call $rt.push_bool (i32.ne {call} (i32.const 0)))")
            }
            ExternalType::Nil => {
                write!(f, "{call} (call $rt.push (global.get $rt.tag_nil) (i64.const 0))")
            }
            ExternalType::String => write!(f, "(call $rt.push_string {call})"),
        }
    }
}
