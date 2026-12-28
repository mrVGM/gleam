//! Tests of the tags of values, and of reference counting in the runtime.

use std::collections::BTreeMap;

use strum::IntoEnumIterator;
use wasmtime::TypedFunc;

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

/// The runtime doesn't export these, because only the tests use them from outside.
const EXPORTS: &str = r#"
(export "init" (func $rt.init))
(export "program_stack" (global $rt.program_stack))
(export "work_stack" (global $rt.work_stack))
"#;

/// The runtime after `$rt.init`.
struct Objects {
    heap: Heap,
    program_stack: u32,
    work_stack: u32,
}

impl Objects {
    fn new() -> Self {
        let mut heap = Heap::with_exports(EXPORTS);
        let init: TypedFunc<(), ()> = heap.function("init");
        init.call(&mut heap.store, ()).expect("there is enough memory");
        Self {
            program_stack: heap.read_global("program_stack"),
            work_stack: heap.read_global("work_stack"),
            heap,
        }
    }

    /// The length and the capacity of a stack.
    fn stack_size(&self, stack: u32) -> (u32, u32) {
        (self.heap.word(stack + 4), self.heap.word(stack + 8))
    }

    /// Checks that the heap has no other blocks than those of the two stacks, and that
    /// nothing is left on the work stack.
    fn check(&mut self) {
        let mut blocks = BTreeMap::new();
        for stack in [self.program_stack, self.work_stack] {
            let (_, capacity) = self.stack_size(stack);
            for (pointer, size) in [(stack, 12), (self.heap.word(stack), capacity * 16)] {
                let existing = blocks.insert(pointer, size);
                assert_eq!(existing, None, "{pointer} is used twice");
            }
        }
        let _ = self.heap.check_with(&blocks);
        assert_eq!(self.stack_size(self.work_stack).0, 0, "the work stack isn't empty");
    }
}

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

#[test]
fn stacks_of_the_runtime() {
    let mut objects = Objects::new();
    assert_eq!((objects.program_stack, objects.work_stack), (65536, 65816));
    assert_eq!(objects.stack_size(objects.program_stack), (0, 16));
    assert_eq!(objects.stack_size(objects.work_stack), (0, 16));
    assert_eq!(objects.heap.live_blocks(), 4);
    objects.check();
}
