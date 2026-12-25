use crate::pretty::{Document, Documentable};

#[derive(Debug, Clone, Copy)]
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
    /// `None` for a generic type, because the value it stands for has a type of
    /// its own when running.
    pub fn get_value_type_id(&self) -> Option<u8> {
        let id = match self {
            WasmValueType::Nil => 0,
            WasmValueType::Int => 1,
            WasmValueType::Float => 2,
            WasmValueType::String => 3,
            WasmValueType::List => 4,
            WasmValueType::Record => 5,
            WasmValueType::Bool => 6,
            WasmValueType::Function => 7,
            WasmValueType::Tuple => 8,
            WasmValueType::BitArray => 9,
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

