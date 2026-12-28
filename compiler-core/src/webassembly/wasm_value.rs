use strum::EnumIter;

use crate::pretty::{Document, Documentable};

#[derive(Debug, Clone, Copy, EnumIter)]
pub enum WasmValueType {
    Nil,
    Int,
    Float,
    String,
    List,
    Record,
    Bool,
    Function,
    Tuple,
    BitArray,
    /// The type is a type variable, so it is only known when running.
    Generic,
}

impl WasmValueType {
    /// The tag that values of this type have when running. `None` for a generic
    /// type, because the value it stands for has a type of its own when running.
    ///
    /// `runtime.wat` defines the same numbers, and relies on their order: first the
    /// types that are stored in place, then those with a pointer to an object. Of the
    /// objects, first come those that hold no other values, then `List`, then those
    /// that hold any number of values.
    pub fn get_value_type_id(&self) -> Option<u8> {
        let id = match self {
            WasmValueType::Nil => 0,
            WasmValueType::Int => 1,
            WasmValueType::Float => 2,
            WasmValueType::Bool => 3,
            WasmValueType::String => 4,
            WasmValueType::BitArray => 5,
            WasmValueType::List => 6,
            WasmValueType::Tuple => 7,
            WasmValueType::Record => 8,
            WasmValueType::Function => 9,
            WasmValueType::Generic => return None,
        };
        Some(id)
    }
}

impl<'a> Documentable<'a> for WasmValueType {
    fn to_doc(self) -> Document<'a> {
        match self {
            WasmValueType::Nil => "Nil",
            WasmValueType::Int => "Int",
            WasmValueType::Float => "Float",
            WasmValueType::String => "String",
            WasmValueType::List => "List",
            WasmValueType::Record => "Record",
            WasmValueType::Bool => "Bool",
            WasmValueType::Function => "Function",
            WasmValueType::Tuple => "Tuple",
            WasmValueType::BitArray => "BitArray",
            WasmValueType::Generic => "Generic",
        }
        .to_doc()
    }
}

