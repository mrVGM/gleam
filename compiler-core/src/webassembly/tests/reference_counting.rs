//! Tests of the tags of values, and of reference counting in the runtime.

use strum::IntoEnumIterator;

use super::heap::Heap;
use crate::webassembly::wasm_value::WasmValueType;

/// Each tag of the runtime, with the name of its `WasmValueType`.
const TAG_EXPORTS: &str = r#"
(export "Nil" (global $rt.tag_nil))
(export "Int" (global $rt.tag_int))
(export "Float" (global $rt.tag_float))
(export "Bool" (global $rt.tag_bool))
(export "String" (global $rt.tag_string))
(export "BitArray" (global $rt.tag_bit_array))
(export "List" (global $rt.tag_list))
(export "Tuple" (global $rt.tag_tuple))
(export "Record" (global $rt.tag_record))
(export "Function" (global $rt.tag_function))
"#;

fn tag(value_type: WasmValueType) -> u32 {
    value_type.get_value_type_id().expect("the type isn't generic").into()
}

#[test]
fn tags_are_the_same_in_the_compiler() {
    let mut heap = Heap::with_exports(TAG_EXPORTS);
    let mut tags = vec![];
    for value_type in WasmValueType::iter() {
        if let WasmValueType::Generic = value_type {
            assert_eq!(value_type.get_value_type_id(), None);
            continue;
        }
        let name = format!("{value_type:?}");
        assert_eq!(heap.read_global(&name), tag(value_type), "{name}");
        tags.push(tag(value_type));

        let is_in_place = matches!(
            value_type,
            WasmValueType::Nil | WasmValueType::Int | WasmValueType::Float | WasmValueType::Bool
        );
        assert_eq!(is_in_place, tag(value_type) < tag(WasmValueType::String), "{name}");
    }
    tags.sort();
    assert!(tags.into_iter().eq(0..10));
}
