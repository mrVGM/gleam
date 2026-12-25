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
}

impl WasmValueType {
    pub fn get_value_type_id(&self) -> u8 {
        match self {
            WasmValueType::Nil => 0,
            WasmValueType::Int => 1,
            WasmValueType::Float => 2,
            WasmValueType::String => 3,
            WasmValueType::List => 4,
            WasmValueType::Record => 5,
            WasmValueType::Bool => 6,
            WasmValueType::Function => 7,
        }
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
        }
        .to_doc()
    }
}

