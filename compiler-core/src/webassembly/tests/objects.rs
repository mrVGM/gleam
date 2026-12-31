// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Builds Gleam values in the heap of the runtime from Rust, and checks which of them exist.
//! For the tests of everything in the runtime that uses values.

use std::collections::BTreeMap;

use wasmtime::{Trap, TypedFunc};

use super::heap::Heap;
use crate::webassembly::wasm_value::WasmValueType;

/// What `Objects::init` needs, besides an exported `init`. The runtime doesn't export these,
/// because only the tests use them from outside.
pub const OBJECT_EXPORTS: &str = r#"
(export "retain" (func $rt.retain))
(export "release" (func $rt.release))
(export "program_stack" (global $rt.program_stack))
(export "work_stack" (global $rt.work_stack))
(export "keep_freed" (global $rt.keep_freed))
"#;

/// The count of an object that was freed with `$rt.keep_freed`.
pub const FREED: u32 = u32::MAX;

/// The blocks of the program stack and the work stack, two for each.
const STACK_BLOCKS: u32 = 4;

/// The tag and the data.
pub type Value = (u32, u64);

/// The runtime after its init, and the objects that a test builds in its heap. A new
/// object has a count of 1. Building it moves the values into it, without retaining them.
pub struct Objects {
    pub heap: Heap,
    retain: TypedFunc<Value, ()>,
    release: TypedFunc<Value, ()>,
    pub program_stack: u32,
    pub work_stack: u32,
    /// The requested size for the address of each object that must exist.
    pub sizes: BTreeMap<u32, u32>,
    /// The content of each fixed object by its address, as the init left it.
    fixed_objects: BTreeMap<u32, Vec<u8>>,
}

impl Objects {
    pub fn new() -> Self {
        Self::with_exports("")
    }

    /// `exports` are WAT module fields that export more of the runtime.
    pub fn with_exports(exports: &str) -> Self {
        let init = r#"(export "init" (func $rt.init))"#;
        Self::init(Heap::with_exports(&format!("{OBJECT_EXPORTS}{init}{exports}")))
    }

    /// Calls the function that the program exports as `init`, which must call `$rt.init`. The
    /// program must also have the `OBJECT_EXPORTS`.
    ///
    /// All other blocks that the init leaves are the fixed objects of the program, such as its
    /// string literals and the objects that its constants hold.
    pub fn init(mut heap: Heap) -> Self {
        let init: TypedFunc<(), ()> = heap.function("init");
        init.call(&mut heap.store, ()).expect("the init doesn't trap");
        let mut objects = Self {
            retain: heap.function("retain"),
            release: heap.function("release"),
            program_stack: heap.read_global("program_stack"),
            work_stack: heap.read_global("work_stack"),
            heap,
            sizes: BTreeMap::new(),
            fixed_objects: BTreeMap::new(),
        };
        let stack_blocks = objects.stack_blocks().map(|(pointer, _)| pointer);
        objects.fixed_objects = objects
            .heap
            .used_blocks()
            .into_iter()
            .filter(|(pointer, _)| !stack_blocks.contains(pointer))
            .map(|(pointer, size)| (pointer, objects.bytes(pointer, size).to_vec()))
            .collect();
        objects
    }

    pub fn keeping_freed() -> Self {
        let mut objects = Self::new();
        objects.keep_freed();
        objects
    }

    /// From now on, the runtime keeps the memory of freed objects. They are blocks in use
    /// that are not counted as live, so `check` can't be used.
    pub fn keep_freed(&mut self) {
        self.heap.set_global("keep_freed", 1);
    }

    pub fn string(&mut self, text: &str) -> Value {
        let length = text.len() as u32;
        self.object(WasmValueType::String, &[1, length], text.as_bytes())
    }

    /// The text of a String that the runtime created. It must have a count of 1. From now on,
    /// it is one of the objects that must exist.
    pub fn add_created_string(&mut self, string: Value) -> String {
        assert_eq!(string.0, tag(WasmValueType::String));
        let address = string.1 as u32;
        let length = self.heap.word(address + 4);
        self.add_created(string, 8 + length);
        String::from_utf8(self.bytes(address + 8, length).to_vec()).expect("the text is UTF-8")
    }

    /// The element and the next cell, or `[]`, of a list cell that the runtime created. It must
    /// have a count of 1. From now on, it is one of the objects that must exist.
    pub fn add_created_cell(&mut self, list: Value) -> (Value, Value) {
        assert_eq!(list.0, tag(WasmValueType::List));
        assert_ne!(list, empty_list());
        self.add_created(list, 24);
        let address = list.1 as u32;
        let next = self.heap.word(address + 4);
        (self.slot(address + 8), (tag(WasmValueType::List), next.into()))
    }

    /// The variant index, the address of the name, and the fields of a tuple or a record that the
    /// runtime created. It must have a count of 1. From now on, it is one of the objects that
    /// must exist.
    pub fn add_created_composite(&mut self, object: Value) -> (u32, u32, Vec<Value>) {
        assert!([WasmValueType::Tuple, WasmValueType::Record].map(tag).contains(&object.0));
        let address = object.1 as u32;
        let [variant, count, name] = [4, 8, 12].map(|offset| self.heap.word(address + offset));
        self.add_created(object, 16 + count * 16);
        let fields = (0..count).map(|index| self.slot(address + 16 + index * 16)).collect();
        (variant, name, fields)
    }

    /// Adds an object of this size to those that must exist.
    fn add_created(&mut self, object: Value, size: u32) {
        assert_eq!(self.count(object), 1);
        let address = object.1 as u32;
        let existing = self.sizes.insert(address, size);
        assert_eq!(existing, None, "there already is an object at {address}");
    }

    /// The value in the slot at this address, on a stack or in an object.
    pub fn slot(&self, address: u32) -> Value {
        let [tag, unused, low, high] =
            [0, 4, 8, 12].map(|offset| self.heap.word(address + offset));
        assert_eq!(unused, 0, "the 4 bytes after the tag at {address}");
        (tag, u64::from(high) << 32 | u64::from(low))
    }

    /// The length in bits and the bytes of a BitArray that the runtime created. It must have a
    /// count of 1. From now on, it is one of the objects that must exist.
    pub fn add_created_bit_array(&mut self, bit_array: Value) -> (u32, Vec<u8>) {
        assert_eq!(bit_array.0, tag(WasmValueType::BitArray));
        let address = bit_array.1 as u32;
        let bits = self.heap.word(address + 4);
        let length = bits.div_ceil(8);
        self.add_created(bit_array, 8 + length);
        (bits, self.bytes(address + 8, length).to_vec())
    }

    pub fn bit_array(&mut self, bytes: &[u8]) -> Value {
        let bits = bytes.len() as u32 * 8;
        self.object(WasmValueType::BitArray, &[1, bits], bytes)
    }

    /// `next` must be a list.
    pub fn cell(&mut self, element: Value, next: Value) -> Value {
        assert_eq!(next.0, tag(WasmValueType::List));
        self.object(WasmValueType::List, &[1, next.1 as u32], &slots(&[element]))
    }

    /// A record with a description, which is no reference and must exist as long as the record.
    pub fn described_record(&mut self, description: u32, fields: &[Value]) -> Value {
        let words = [1, 0, fields.len() as u32, description];
        self.object(WasmValueType::Record, &words, &slots(fields))
    }

    /// A tuple, a record or a function with these fields or captures. The variant or table
    /// index is 3, which the runtime must not use for anything here.
    pub fn composite(&mut self, value_type: WasmValueType, values: &[Value]) -> Value {
        // A function has the address of its name there, or 0.
        let description =
            if matches!(value_type, WasmValueType::Function) { 0 } else { NO_DESCRIPTION };
        self.object(value_type, &[1, 3, values.len() as u32, description], &slots(values))
    }

    /// A record of the variant with this index.
    pub fn record(&mut self, variant: u32, fields: &[Value]) -> Value {
        let words = [1, variant, fields.len() as u32, NO_DESCRIPTION];
        self.object(WasmValueType::Record, &words, &slots(fields))
    }

    /// A function without captures that has this name, a String. This is no reference to the
    /// String, so it must exist as long as the function.
    pub fn named_function(&mut self, table_index: u32, name: Value) -> Value {
        assert_eq!(name.0, tag(WasmValueType::String));
        self.object(WasmValueType::Function, &[1, table_index, 0, name.1 as u32], &[])
    }

    fn object(&mut self, value_type: WasmValueType, words: &[u32], rest: &[u8]) -> Value {
        let mut bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        bytes.extend(rest);
        let size = bytes.len() as u32;
        let address = self.heap.try_alloc(size).expect("there is enough memory");
        self.write(address, &bytes);
        let existing = self.sizes.insert(address, size);
        assert_eq!(existing, None, "there already is an object at {address}");
        (tag(value_type), address.into())
    }

    pub fn write(&mut self, address: u32, bytes: &[u8]) {
        self.heap
            .memory
            .write(&mut self.heap.store, address as usize, bytes)
            .expect("the address is in the memory");
    }

    fn bytes(&self, address: u32, size: u32) -> &[u8] {
        let start = address as usize;
        &self.heap.memory.data(&self.heap.store)[start..start + size as usize]
    }

    pub fn try_retain(&mut self, value: Value) -> Result<(), Trap> {
        self.retain
            .call(&mut self.heap.store, value)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    pub fn retain(&mut self, value: Value) {
        self.try_retain(value).expect("the value exists");
    }

    pub fn try_release(&mut self, value: Value) -> Result<(), Trap> {
        self.release
            .call(&mut self.heap.store, value)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    pub fn release(&mut self, value: Value) {
        self.try_release(value).expect("the value exists");
    }

    pub fn count(&self, object: Value) -> u32 {
        self.heap.word(object.1 as u32)
    }

    /// How many objects exist, as counted by the runtime.
    pub fn live(&mut self) -> u32 {
        self.heap.live_blocks() - STACK_BLOCKS
    }

    /// Checks that exactly these objects were freed since the last check.
    pub fn check_freed(&mut self, objects: &[Value]) {
        for (_, address) in objects {
            let _ = self.sizes.remove(&(*address as u32)).expect("the object existed");
        }
        self.check();
    }

    /// The length and the capacity of a stack.
    pub fn stack_size(&self, stack: u32) -> (u32, u32) {
        (self.heap.word(stack + 4), self.heap.word(stack + 8))
    }

    /// The pointer and the requested size of each block of the two stacks.
    fn stack_blocks(&self) -> [(u32, u32); STACK_BLOCKS as usize] {
        let [program, work] = [self.program_stack, self.work_stack];
        let items = |stack| (self.heap.word(stack), self.stack_size(stack).1 * 16);
        [(program, 12), items(program), (work, 12), items(work)]
    }

    /// Checks the whole heap. Its blocks must be the objects that must exist, the fixed objects
    /// and the two stacks, and nothing may be left on the work stack.
    ///
    /// The fixed objects must have the same content as after the init, which includes their
    /// counts. One that is retained too often is no leaked block, so only this finds it.
    pub fn check(&mut self) {
        let mut blocks = self.sizes.clone();
        let fixed_blocks =
            self.fixed_objects.iter().map(|(pointer, bytes)| (*pointer, bytes.len() as u32));
        for (pointer, size) in fixed_blocks.chain(self.stack_blocks()) {
            let existing = blocks.insert(pointer, size);
            assert_eq!(existing, None, "{pointer} is used twice");
        }
        let _ = self.heap.check_with(&blocks);
        assert_eq!(self.stack_size(self.work_stack).0, 0, "the work stack isn't empty");
        for (pointer, bytes) in &self.fixed_objects {
            assert_eq!(
                self.bytes(*pointer, bytes.len() as u32),
                bytes,
                "the fixed object at {pointer} changed"
            );
        }
    }
}

/// The address of a description in which every text is empty. Nothing uses this part of the first
/// page, so it is all 0.
const NO_DESCRIPTION: u32 = 60_000;

pub fn tag(value_type: WasmValueType) -> u32 {
    value_type.get_value_type_id().expect("the type isn't generic").into()
}

pub fn nil() -> Value {
    (tag(WasmValueType::Nil), 0)
}

pub fn int(number: i64) -> Value {
    (tag(WasmValueType::Int), number as u64)
}

pub fn float(number: f64) -> Value {
    (tag(WasmValueType::Float), number.to_bits())
}

pub fn empty_list() -> Value {
    (tag(WasmValueType::List), 0)
}

/// The bytes of values in memory.
fn slots(values: &[Value]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|(tag, data)| [u64::from(*tag).to_le_bytes(), data.to_le_bytes()])
        .flatten()
        .collect()
}
