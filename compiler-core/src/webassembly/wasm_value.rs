#[derive(Debug)]
pub enum WasmValueType {
    Nil,
    Int,
    Float,
    String,
    List,
    Record,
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
        }
    }
}

