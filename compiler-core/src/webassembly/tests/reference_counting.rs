//! Tests of the tags of values, and of reference counting in the runtime.

use std::collections::BTreeMap;

use strum::IntoEnumIterator;
use wasmtime::{Trap, TypedFunc};

use super::heap::{Heap, Random};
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
(export "retain" (func $rt.retain))
(export "release" (func $rt.release))
(export "program_stack" (global $rt.program_stack))
(export "work_stack" (global $rt.work_stack))
(export "keep_freed" (global $rt.keep_freed))
"#;

/// These build values with a million objects, which takes seconds from Rust. Each function
/// has the number of levels as its parameter, and returns the address of the value.
const BUILDERS: &str = r#"
(func $test.string (result i64)
  (local $string i32)
  (local.set $string (call $rt.alloc (i32.const 8)))
  (i32.store (local.get $string) (i32.const 1))
  (i32.store offset=4 (local.get $string) (i32.const 0))
  (i64.extend_i32_u (local.get $string)))

(func $test.cell (param $tag i32) (param $data i64) (param $next i32) (result i32)
  (local $cell i32)
  (local.set $cell (call $rt.alloc (i32.const 24)))
  (i32.store (local.get $cell) (i32.const 1))
  (i32.store offset=4 (local.get $cell) (local.get $next))
  (i64.store offset=8 (local.get $cell) (i64.extend_i32_u (local.get $tag)))
  (i64.store offset=16 (local.get $cell) (local.get $data))
  (local.get $cell))

;; A tuple with one field.
(func $test.tuple (param $tag i32) (param $data i64) (result i32)
  (local $tuple i32)
  (local.set $tuple (call $rt.alloc (i32.const 32)))
  (i32.store (local.get $tuple) (i32.const 1))
  (i32.store offset=4 (local.get $tuple) (i32.const 0))
  (i32.store offset=8 (local.get $tuple) (i32.const 1))
  (i32.store offset=12 (local.get $tuple) (i32.const 0))
  (i64.store offset=16 (local.get $tuple) (i64.extend_i32_u (local.get $tag)))
  (i64.store offset=24 (local.get $tuple) (local.get $data))
  (local.get $tuple))

;; ["", "", ...], where every string is an object of its own.
(func (export "long_list") (param $levels i32) (result i32)
  (local $list i32)
  (loop $next
    (local.set $list
      (call $test.cell
        (global.get $rt.tag_string)
        (call $test.string)
        (local.get $list)))
    (local.set $levels (i32.sub (local.get $levels) (i32.const 1)))
    (br_if $next (local.get $levels)))
  (local.get $list))

;; #(#(#(... #(Nil)))), with one tuple more than there are levels.
(func (export "nested_tuple") (param $levels i32) (result i32)
  (local $tuple i32)
  (local.set $tuple (call $test.tuple (global.get $rt.tag_nil) (i64.const 0)))
  (loop $next
    (local.set $tuple
      (call $test.tuple
        (global.get $rt.tag_tuple)
        (i64.extend_i32_u (local.get $tuple))))
    (local.set $levels (i32.sub (local.get $levels) (i32.const 1)))
    (br_if $next (local.get $levels)))
  (local.get $tuple))

;; [[[..., 7], 7], 7], where every level has two cells. No Gleam program can have this
;; list, because its elements have different types, but the runtime doesn't mind.
(func (export "nested_list") (param $levels i32) (result i32)
  (local $list i32)
  (loop $next
    (local.set $list
      (call $test.cell
        (global.get $rt.tag_list)
        (i64.extend_i32_u (local.get $list))
        (call $test.cell (global.get $rt.tag_int) (i64.const 7) (i32.const 0))))
    (local.set $levels (i32.sub (local.get $levels) (i32.const 1)))
    (br_if $next (local.get $levels)))
  (local.get $list))
"#;

/// The types with a pointer to an object.
const COUNTED: [WasmValueType; 6] = [
    WasmValueType::String,
    WasmValueType::BitArray,
    WasmValueType::List,
    WasmValueType::Tuple,
    WasmValueType::Record,
    WasmValueType::Function,
];

/// The count of an object that was freed with `$rt.keep_freed`.
const FREED: u32 = u32::MAX;

/// The blocks of the program stack and the work stack, two for each.
const STACK_BLOCKS: u32 = 4;

/// The tag and the data.
type Value = (u32, u64);

/// The runtime after `$rt.init`, and the objects that a test builds in its heap. A new
/// object has a count of 1. Building it moves the values into it, without retaining them.
struct Objects {
    heap: Heap,
    retain: TypedFunc<Value, ()>,
    release: TypedFunc<Value, ()>,
    program_stack: u32,
    work_stack: u32,
    /// The requested size for the address of each object that must exist.
    sizes: BTreeMap<u32, u32>,
}

impl Objects {
    fn new() -> Self {
        let mut heap = Heap::with_exports(&format!("{EXPORTS}{BUILDERS}"));
        let init: TypedFunc<(), ()> = heap.function("init");
        init.call(&mut heap.store, ()).expect("there is enough memory");
        Self {
            retain: heap.function("retain"),
            release: heap.function("release"),
            program_stack: heap.read_global("program_stack"),
            work_stack: heap.read_global("work_stack"),
            heap,
            sizes: BTreeMap::new(),
        }
    }

    /// The runtime keeps the memory of freed objects. They are blocks in use that are not
    /// counted as live, so `check` can't be used.
    fn keeping_freed() -> Self {
        let mut objects = Self::new();
        objects.heap.set_global("keep_freed", 1);
        objects
    }

    fn string(&mut self, text: &str) -> Value {
        let length = text.len() as u32;
        self.object(WasmValueType::String, &[1, length], text.as_bytes())
    }

    fn bit_array(&mut self, bytes: &[u8]) -> Value {
        let bits = bytes.len() as u32 * 8;
        self.object(WasmValueType::BitArray, &[1, bits], bytes)
    }

    /// `next` must be a list.
    fn cell(&mut self, element: Value, next: Value) -> Value {
        assert_eq!(next.0, tag(WasmValueType::List));
        self.object(WasmValueType::List, &[1, next.1 as u32], &slots(&[element]))
    }

    /// A tuple, a record or a function with these fields or captures. The variant or table
    /// index is 3, which the runtime must not use for anything here.
    fn composite(&mut self, value_type: WasmValueType, values: &[Value]) -> Value {
        self.object(value_type, &[1, 3, values.len() as u32, 0], &slots(values))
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

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.heap
            .memory
            .write(&mut self.heap.store, address as usize, bytes)
            .expect("the address is in the memory");
    }

    fn try_retain(&mut self, value: Value) -> Result<(), Trap> {
        self.retain
            .call(&mut self.heap.store, value)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    fn retain(&mut self, value: Value) {
        self.try_retain(value).expect("the value exists");
    }

    fn try_release(&mut self, value: Value) -> Result<(), Trap> {
        self.release
            .call(&mut self.heap.store, value)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    fn release(&mut self, value: Value) {
        self.try_release(value).expect("the value exists");
    }

    fn count(&self, object: Value) -> u32 {
        self.heap.word(object.1 as u32)
    }

    /// How many objects exist, as counted by the runtime.
    fn live(&mut self) -> u32 {
        self.heap.live_blocks() - STACK_BLOCKS
    }

    /// Checks that exactly these objects were freed since the last check.
    fn check_freed(&mut self, objects: &[Value]) {
        for (_, address) in objects {
            let _ = self.sizes.remove(&(*address as u32)).expect("the object existed");
        }
        self.check();
    }

    /// The length and the capacity of a stack.
    fn stack_size(&self, stack: u32) -> (u32, u32) {
        (self.heap.word(stack + 4), self.heap.word(stack + 8))
    }

    /// Checks the whole heap. Its blocks must be the objects that must exist and the two
    /// stacks, and nothing may be left on the work stack.
    fn check(&mut self) {
        let mut blocks = self.sizes.clone();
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

fn nil() -> Value {
    (tag(WasmValueType::Nil), 0)
}

fn int(number: i64) -> Value {
    (tag(WasmValueType::Int), number as u64)
}

fn empty_list() -> Value {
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

#[test]
fn values_without_an_object() {
    let mut objects = Objects::new();
    let before = objects.heap.memory.data(&objects.heap.store).to_vec();
    // 65536 is also the address of the program stack.
    for value in [
        nil(),
        int(0),
        int(65536),
        int(-1),
        (tag(WasmValueType::Float), 1.5_f64.to_bits()),
        (tag(WasmValueType::Bool), 1),
        empty_list(),
    ] {
        objects.retain(value);
        objects.release(value);
        let is_same = before == objects.heap.memory.data(&objects.heap.store);
        assert!(is_same, "{value:?} changed the memory");
    }
}

#[test]
fn every_kind_of_object() {
    for value_type in COUNTED {
        let mut objects = Objects::new();
        let string = objects.string("a\0b");
        let bits = objects.bit_array(&[1, 2, 3]);
        let unrelated = objects.string("unrelated");
        // The objects that are freed together with the first of them.
        let freed = match value_type {
            WasmValueType::String => vec![objects.string("not empty")],
            WasmValueType::BitArray => vec![objects.bit_array(&[255; 100])],
            WasmValueType::List => {
                let last = objects.cell(bits, empty_list());
                vec![objects.cell(string, last), last, string, bits]
            }
            _ => {
                let values = [string, bits, int(65536), empty_list(), nil()];
                vec![objects.composite(value_type, &values), string, bits]
            }
        };
        let object = freed[0];
        objects.check();

        objects.retain(object);
        assert_eq!(objects.count(object), 2, "{value_type:?}");
        objects.release(object);
        assert_eq!(objects.count(object), 1, "{value_type:?}");
        objects.check();
        objects.release(object);
        objects.check_freed(&freed);
        assert_eq!(objects.count(unrelated), 1);
    }
}

#[test]
fn shared_objects() {
    let mut objects = Objects::new();
    let string = objects.string("shared");
    objects.retain(string);
    let tuple = objects.composite(WasmValueType::Tuple, &[string, string]);
    objects.retain(string);
    objects.retain(tuple);
    let function = objects.composite(WasmValueType::Function, &[string, tuple]);
    assert_eq!((objects.count(string), objects.count(tuple)), (3, 2));

    objects.release(tuple);
    assert_eq!((objects.count(string), objects.count(tuple)), (3, 1));
    objects.check();

    objects.release(function);
    objects.check_freed(&[string, tuple, function]);
    assert_eq!(objects.live(), 0);
}

#[test]
fn largest_count() {
    let mut objects = Objects::new();
    let string = objects.string("popular");
    objects.write(string.1 as u32, &0x7fff_fffe_u32.to_le_bytes());

    objects.retain(string);
    assert_eq!(objects.count(string), 0x7fff_ffff);
    assert_eq!(objects.try_retain(string), Err(Trap::UnreachableCodeReached));
    assert_eq!(objects.count(string), 0x7fff_ffff);
    objects.release(string);
    assert_eq!(objects.count(string), 0x7fff_fffe);
}

#[test]
fn using_freed_objects() {
    let mut objects = Objects::keeping_freed();
    for value_type in COUNTED {
        let object = match value_type {
            WasmValueType::String => objects.string("abc"),
            WasmValueType::BitArray => objects.bit_array(&[1, 2, 3]),
            WasmValueType::List => objects.cell(int(1), empty_list()),
            _ => objects.composite(value_type, &[]),
        };
        objects.release(object);
        assert_eq!((objects.live(), objects.count(object)), (0, FREED), "{value_type:?}");

        assert_eq!(objects.try_retain(object), Err(Trap::UnreachableCodeReached));
        assert_eq!(objects.try_release(object), Err(Trap::UnreachableCodeReached));
        assert_eq!((objects.live(), objects.count(object)), (0, FREED), "{value_type:?}");

        // It would get the same address if the memory was used again.
        let other = objects.string("abc");
        assert_ne!(other.1, object.1);
        objects.release(other);
    }
}

#[test]
fn memory_of_freed_objects() {
    let mut objects = Objects::keeping_freed();
    let string = objects.string("twelve bytes");
    let next = objects.string("next");
    let end = string.1 as u32 + 20;
    assert_eq!(next.1 as u32, end + 4, "only the header is between them");
    let header = objects.heap.word(end);

    objects.release(string);
    for offset in [0, 4, 8, 12, 16] {
        assert_eq!(objects.heap.word(string.1 as u32 + offset), u32::MAX, "at {offset}");
    }
    assert_eq!(objects.heap.word(end), header);
    assert_eq!(objects.count(next), 1);
}

/// The tuple holds the string twice, but it was never retained.
#[test]
fn too_few_references() {
    let mut objects = Objects::keeping_freed();
    let string = objects.string("abc");
    let tuple = objects.composite(WasmValueType::Tuple, &[string, string]);
    assert_eq!(objects.try_release(tuple), Err(Trap::UnreachableCodeReached));
}

// The next tests free values with very many levels, and check how large the work stack got.
// One test for each shape, so that they run in parallel.

#[test]
fn list_of_a_million_strings() {
    free_a_million_levels("long_list", WasmValueType::List, 2_000_000, 16);
}

#[test]
fn a_million_nested_tuples() {
    free_a_million_levels("nested_tuple", WasmValueType::Tuple, 1_000_001, 16);
}

/// Each level leaves its second cell on the work stack.
#[test]
fn a_million_nested_lists() {
    free_a_million_levels("nested_list", WasmValueType::List, 2_000_000, 1 << 20);
}

fn free_a_million_levels(
    builder: &str,
    value_type: WasmValueType,
    objects_built: u32,
    work_stack_capacity: u32,
) {
    let mut objects = Objects::new();
    let build: TypedFunc<u32, u32> = objects.heap.function(builder);
    let address = build
        .call(&mut objects.heap.store, 1_000_000)
        .expect("there is enough memory");
    assert_eq!(objects.live(), objects_built);

    objects.release((tag(value_type), address.into()));
    assert_eq!(objects.live(), 0);
    assert_eq!(objects.stack_size(objects.work_stack), (0, work_stack_capacity));
    objects.check();
}

/// The usual order of fields, as in `Cons(first, rest)`.
#[test]
fn records_linked_by_their_last_field() {
    free_linked_records(|string, rest| [string, rest], 16);
}

/// Each record leaves its string on the work stack.
#[test]
fn records_linked_by_their_first_field() {
    free_linked_records(|string, rest| [rest, string], 1 << 17);
}

fn free_linked_records(fields: fn(Value, Value) -> [Value; 2], work_stack_capacity: u32) {
    let mut objects = Objects::new();
    let mut record = nil();
    for _ in 0..100_000 {
        let string = objects.string("");
        record = objects.composite(WasmValueType::Record, &fields(string, record));
    }
    assert_eq!(objects.live(), 200_000);

    objects.release(record);
    assert_eq!(objects.live(), 0);
    assert_eq!(objects.stack_size(objects.work_stack), (0, work_stack_capacity));
    objects.sizes.clear();
    objects.check();
}

// One test for each seed, so that they run in parallel.

#[test]
fn random_objects_with_seed_1() {
    use_objects_at_random(1, Objects::new());
}

#[test]
fn random_objects_with_seed_2() {
    use_objects_at_random(2, Objects::new());
}

#[test]
fn random_objects_with_seed_3_keeping_freed() {
    use_objects_at_random(3, Objects::keeping_freed());
}

fn use_objects_at_random(seed: u64, objects: Objects) {
    let mut random = Random::new(seed);
    let mut model = Model::new(objects);
    for step in 0..20_000 {
        // The number of objects grows and shrinks in turns.
        let new_in_10 = if step / 2500 % 2 == 0 { 6 } else { 3 };
        let choice = random.below(10);
        if model.references.is_empty() || choice < new_in_10 {
            model.create(&mut random);
        } else if choice == new_in_10 {
            let index = model.random_reference(&mut random);
            model.copy(index);
        } else {
            let index = model.random_reference(&mut random);
            model.release(index);
        }
        if step % 16 == 0 {
            model.check();
        }
    }

    while !model.references.is_empty() {
        model.release(0);
    }
    model.check();
    assert_eq!(model.objects.live(), 0);
}

/// An object as it should be.
struct ModelObject {
    value: Value,
    count: u32,
    /// The ids of the objects it has references to.
    holds: Vec<usize>,
}

/// Counts the references of each object without the runtime, to compare the two.
struct Model {
    objects: Objects,
    is_keeping_freed: bool,
    /// All objects that were ever created. The index is the id. Those with a count of 0 are
    /// freed.
    created: Vec<ModelObject>,
    /// The ids of the objects that the test has references to, once for each reference.
    references: Vec<usize>,
}

impl Model {
    fn new(mut objects: Objects) -> Self {
        Self {
            is_keeping_freed: objects.heap.read_global("keep_freed") != 0,
            objects,
            created: vec![],
            references: vec![],
        }
    }

    fn random_reference(&self, random: &mut Random) -> usize {
        random.below(self.references.len() as u32) as usize
    }

    /// Creates an object of a random type, and keeps the reference to it. It can only hold
    /// objects that are older, so there are no cycles.
    fn create(&mut self, random: &mut Random) {
        let value_type = COUNTED[random.below(COUNTED.len() as u32) as usize];
        let mut holds = vec![];
        let value = match value_type {
            WasmValueType::String => {
                let length = random.below(60) as usize;
                self.objects.string(&"a".repeat(length))
            }
            WasmValueType::BitArray => {
                let length = random.below(60) as usize;
                self.objects.bit_array(&vec![7; length])
            }
            WasmValueType::List => {
                let element = self.random_value(random, &mut holds);
                let next = self.random_list(random, &mut holds);
                self.objects.cell(element, next)
            }
            _ => {
                let values: Vec<Value> = (0..random.below(6))
                    .map(|_| self.random_value(random, &mut holds))
                    .collect();
                self.objects.composite(value_type, &values)
            }
        };
        self.references.push(self.created.len());
        self.created.push(ModelObject { value, count: 1, holds });
    }

    /// A value for a new object. If it is an object itself, its id is added to `holds`.
    fn random_value(&mut self, random: &mut Random, holds: &mut Vec<usize>) -> Value {
        if self.references.is_empty() || random.below(3) == 0 {
            // 65536 is also the address of the program stack.
            return [nil(), int(65536), empty_list()][random.below(3) as usize];
        }
        let index = self.random_reference(random);
        self.give_away(index, random, holds)
    }

    /// Like `random_value`, but always a list.
    fn random_list(&mut self, random: &mut Random, holds: &mut Vec<usize>) -> Value {
        if self.references.is_empty() {
            return empty_list();
        }
        let index = self.random_reference(random);
        if self.created[self.references[index]].value.0 != tag(WasmValueType::List) {
            return empty_list();
        }
        self.give_away(index, random, holds)
    }

    /// Moves a reference of the test into a new object, or a copy of it.
    fn give_away(&mut self, index: usize, random: &mut Random, holds: &mut Vec<usize>) -> Value {
        if random.below(2) == 0 {
            self.copy(index);
        }
        let id = self.references.swap_remove(index);
        holds.push(id);
        self.created[id].value
    }

    /// Retains an object, and keeps one more reference to it.
    fn copy(&mut self, index: usize) {
        let id = self.references[index];
        self.objects.retain(self.created[id].value);
        self.created[id].count += 1;
        self.references.push(id);
    }

    fn release(&mut self, index: usize) {
        let id = self.references.swap_remove(index);
        self.objects.release(self.created[id].value);

        let mut to_release = vec![id];
        while let Some(id) = to_release.pop() {
            let object = &mut self.created[id];
            object.count -= 1;
            if object.count == 0 {
                to_release.extend(&object.holds);
                let _ = self.objects.sizes.remove(&(object.value.1 as u32));
            }
        }
    }

    /// Compares all counts, and checks the heap if that is possible.
    fn check(&mut self) {
        for object in &self.created {
            // The memory of a freed object can have any content, unless it is kept.
            if object.count > 0 || self.is_keeping_freed {
                let expected = if object.count > 0 { object.count } else { FREED };
                assert_eq!(self.objects.count(object.value), expected);
            }
        }
        let live = self.created.iter().filter(|object| object.count > 0).count();
        assert_eq!(self.objects.live() as usize, live);
        if !self.is_keeping_freed {
            self.objects.check();
        }
    }
}
