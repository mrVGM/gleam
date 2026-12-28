//! Tests of the growable stack of the runtime.

use std::collections::BTreeMap;

use wasmtime::{Trap, TypedFunc, WasmParams, WasmResults};

use super::heap::{Heap, MIB, Random};

/// The runtime doesn't export these, because only the tests call them from outside.
const STACK_EXPORTS: &str = r#"
(export "stack_create" (func $rt.stack_create))
(export "stack_destroy" (func $rt.stack_destroy))
(export "stack_reserve" (func $rt.stack_reserve))
(export "stack_push" (func $rt.stack_push))
(export "stack_push_unchecked" (func $rt.stack_push_unchecked))
(export "stack_pop" (func $rt.stack_pop))
"#;

const NEW_CAPACITY: u32 = 16;

/// The tag and the data.
type Value = (u32, u64);

/// The three words of a stack.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Header {
    items: u32,
    length: u32,
    capacity: u32,
}

/// Any number of stacks in one heap. A stack is named by its address.
struct Stacks {
    heap: Heap,
    create: TypedFunc<(), u32>,
    destroy: TypedFunc<u32, ()>,
    reserve: TypedFunc<(u32, u32), ()>,
    push: TypedFunc<(u32, u32, u64), ()>,
    push_unchecked: TypedFunc<(u32, u32, u64), ()>,
    pop: TypedFunc<u32, Value>,
    /// What must be on each stack, from the oldest to the newest value.
    expected: BTreeMap<u32, Vec<Value>>,
}

impl Stacks {
    fn new() -> Self {
        let mut heap = Heap::with_exports(STACK_EXPORTS);
        Self {
            create: function(&mut heap, "stack_create"),
            destroy: function(&mut heap, "stack_destroy"),
            reserve: function(&mut heap, "stack_reserve"),
            push: function(&mut heap, "stack_push"),
            push_unchecked: function(&mut heap, "stack_push_unchecked"),
            pop: function(&mut heap, "stack_pop"),
            heap,
            expected: BTreeMap::new(),
        }
    }

    fn create(&mut self) -> u32 {
        let stack = self.create.call(&mut self.heap.store, ()).expect("there is enough memory");
        let existing = self.expected.insert(stack, vec![]);
        assert_eq!(existing, None, "there already is a stack at {stack}");
        stack
    }

    fn destroy(&mut self, stack: u32) {
        let _ = self.expected.remove(&stack).expect("the stack exists");
        self.destroy.call(&mut self.heap.store, stack).expect("the stack exists");
    }

    fn try_reserve(&mut self, stack: u32, count: u32) -> Result<(), Trap> {
        self.reserve
            .call(&mut self.heap.store, (stack, count))
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    fn push(&mut self, stack: u32, (tag, data): Value) {
        self.push
            .call(&mut self.heap.store, (stack, tag, data))
            .expect("there is enough memory");
        self.values(stack).push((tag, data));
    }

    /// Needs space that was reserved before.
    fn push_unchecked(&mut self, stack: u32, (tag, data): Value) {
        self.push_unchecked
            .call(&mut self.heap.store, (stack, tag, data))
            .expect("there is enough space");
        self.values(stack).push((tag, data));
    }

    /// Only calls the runtime, for a stack that is empty.
    fn try_pop(&mut self, stack: u32) -> Result<Value, Trap> {
        self.pop
            .call(&mut self.heap.store, stack)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    /// Checks that the popped value is the right one.
    fn pop(&mut self, stack: u32) {
        let expected = self.values(stack).pop().expect("the stack is not empty");
        assert_eq!(self.try_pop(stack), Ok(expected));
    }

    fn values(&mut self, stack: u32) -> &mut Vec<Value> {
        self.expected.get_mut(&stack).expect("the stack exists")
    }

    fn header(&self, stack: u32) -> Header {
        Header {
            items: self.heap.word(stack),
            length: self.heap.word(stack + 4),
            capacity: self.heap.word(stack + 8),
        }
    }

    /// Checks all stacks with everything on them, and that the heap has no other blocks than
    /// theirs and the ones that the test allocated.
    fn check(&mut self) {
        let mut blocks = BTreeMap::new();
        for (stack, values) in &self.expected {
            let Header { items, length, capacity } = self.header(*stack);
            assert_eq!(length as usize, values.len());
            assert!(length <= capacity, "{length} items, but only room for {capacity}");
            assert_eq!(items % 8, 0, "{items} is not aligned");
            for (index, (tag, data)) in values.iter().enumerate() {
                let slot = items + index as u32 * 16;
                let words = [0, 4, 8, 12].map(|offset| self.heap.word(slot + offset));
                let expected = [*tag, 0, *data as u32, (*data >> 32) as u32];
                assert_eq!(words, expected, "wrong item {index}");
            }
            for (pointer, size) in [(*stack, 12), (items, capacity * 16)] {
                let existing = blocks.insert(pointer, size);
                assert_eq!(existing, None, "{pointer} is used twice");
            }
        }
        let _ = self.heap.check_with(&blocks);
    }
}

fn function<Params, Results>(heap: &mut Heap, name: &str) -> TypedFunc<Params, Results>
where
    Params: WasmParams,
    Results: WasmResults,
{
    heap.instance.get_typed_func(&mut heap.store, name).expect(name)
}

/// A different tag and different data for each number.
fn value(number: u32) -> Value {
    (!number, u64::from(number + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

#[test]
fn new_stack() {
    let mut stacks = Stacks::new();
    let stack = stacks.create();
    stacks.check();
    assert_eq!(stack, 65536);
    assert_eq!(
        stacks.header(stack),
        Header { items: 65552, length: 0, capacity: NEW_CAPACITY }
    );
    assert_eq!(stacks.heap.live_blocks(), 2);

    stacks.destroy(stack);
    stacks.check();
    assert_eq!(stacks.heap.live_blocks(), 0);
}

#[test]
fn all_bits_of_a_value() {
    let mut stacks = Stacks::new();
    // The stack gets this memory, so it isn't 0 before the pushes.
    let pointer = stacks.heap.alloc_unchecked(1000);
    stacks.heap.free_unchecked(pointer);

    let stack = stacks.create();
    let values = [
        (0, 0),
        (1, 1),
        (0x8000_0000, 1 << 63),
        (u32::MAX, u64::MAX),
        (0x0123_4567, 0x89ab_cdef_0011_2233),
        (3, (-1.5_f64).to_bits()),
    ];
    for value in values {
        stacks.push(stack, value);
        stacks.check();
    }
    for _ in values {
        stacks.pop(stack);
        stacks.check();
    }
}

#[test]
fn popping_from_an_empty_stack() {
    let mut stacks = Stacks::new();
    let stack = stacks.create();
    assert_eq!(stacks.try_pop(stack), Err(Trap::UnreachableCodeReached));
    stacks.check();

    stacks.push(stack, value(0));
    stacks.check();
    stacks.pop(stack);
    stacks.check();
    assert_eq!(stacks.try_pop(stack), Err(Trap::UnreachableCodeReached));
    stacks.check();
}

#[test]
fn growing() {
    let mut stacks = Stacks::new();
    let stack = stacks.create();
    let mut capacities = vec![NEW_CAPACITY];
    for number in 0..300 {
        stacks.push(stack, value(number));
        // Also checks that the stack still has the same address, and only two blocks.
        stacks.check();
        capacities.push(stacks.header(stack).capacity);
    }
    capacities.dedup();
    assert_eq!(capacities, [16, 32, 64, 128, 256, 512]);
    assert_eq!(stacks.heap.live_blocks(), 2);

    let full = stacks.header(stack);
    for _ in 0..300 {
        stacks.pop(stack);
        stacks.check();
    }
    assert_eq!(stacks.header(stack), Header { length: 0, ..full });
}

#[test]
fn reserving() {
    let mut stacks = Stacks::new();
    let stack = stacks.create();
    for number in 0..10 {
        stacks.push(stack, value(number));
    }
    for (count, capacity) in [(0, 16), (6, 16), (7, 32), (22, 32), (90, 100), (91, 200)] {
        let before = stacks.header(stack);
        stacks.try_reserve(stack, count).expect("there is enough memory");
        stacks.check();
        let after = stacks.header(stack);
        assert_eq!(after.capacity, capacity, "after reserving {count}");
        assert_eq!(
            after.items == before.items,
            after.capacity == before.capacity,
            "the items only move to get more room"
        );
    }

    let reserved = stacks.header(stack);
    for number in 10..200 {
        stacks.push_unchecked(stack, value(number));
        stacks.check();
    }
    assert_eq!(stacks.header(stack), Header { length: 200, ..reserved });

    stacks.push(stack, value(200));
    stacks.check();
    assert_eq!(stacks.header(stack).capacity, 400);
}

#[test]
fn reserving_too_much() {
    let mut stacks = Stacks::new();
    let stack = stacks.create();
    stacks.push(stack, value(0));
    let header = stacks.header(stack);
    let pages = stacks.heap.pages();
    // The first two only fail because of the memory limit of the tests, which is 256 MiB. The
    // second one is the most that is possible at all. For the last two, the size in bytes or
    // the number of items would overflow.
    for count in [16 * MIB, 0x7ff_fffe, 0x7ff_ffff, 0x1000_0000, u32::MAX] {
        assert_eq!(
            stacks.try_reserve(stack, count),
            Err(Trap::UnreachableCodeReached),
            "reserving {count}"
        );
        assert_eq!(stacks.header(stack), header);
        assert_eq!(stacks.heap.pages(), pages);
        stacks.check();
    }

    stacks.push(stack, value(1));
    stacks.check();
}

#[test]
fn two_stacks() {
    let mut stacks = Stacks::new();
    let first = stacks.create();
    let second = stacks.create();
    for number in 0..100 {
        stacks.push(first, value(number));
        stacks.check();
        stacks.push(second, value(1000 + number));
        stacks.check();
    }

    stacks.destroy(first);
    stacks.check();
    for _ in 0..100 {
        stacks.pop(second);
        stacks.check();
    }
}

// One test for each seed, so that they run in parallel.

#[test]
fn random_operations_with_seed_1() {
    use_stacks_at_random(1);
}

#[test]
fn random_operations_with_seed_2() {
    use_stacks_at_random(2);
}

/// Three stacks grow and shrink, between other blocks that come and go.
fn use_stacks_at_random(seed: u64) {
    let mut random = Random::new(seed);
    let mut stacks = Stacks::new();
    let first_block = stacks.heap.alloc_unchecked(100);
    let addresses = [stacks.create(), stacks.create(), stacks.create()];
    let mut pointers = vec![];
    for step in 0..20_000 {
        let stack = addresses[random.below(3) as usize];
        match random.below(10) {
            0 => pointers.push(stacks.heap.alloc_unchecked(random.below(5000))),
            1 if !pointers.is_empty() => {
                stacks.heap.free_unchecked(random.take(&mut pointers));
            }
            2 => {
                let count = random.below(40);
                stacks.try_reserve(stack, count).expect("there is enough memory");
            }
            _ => {
                // The stacks get longer and shorter in turns.
                let pushes_in_10 = if step / 2500 % 2 == 0 { 7 } else { 3 };
                if stacks.values(stack).is_empty() || random.below(10) < pushes_in_10 {
                    stacks.push(stack, random_value(&mut random));
                } else {
                    stacks.pop(stack);
                }
            }
        }
        if step % 16 == 0 {
            stacks.check();
        }
    }

    for stack in addresses {
        while !stacks.values(stack).is_empty() {
            stacks.pop(stack);
        }
    }
    for pointer in pointers {
        stacks.heap.free_unchecked(pointer);
    }
    stacks.check();
    // Two for each stack, and the first one.
    assert_eq!(stacks.heap.live_blocks(), 7);

    for stack in addresses {
        stacks.destroy(stack);
        stacks.check();
    }
    assert_eq!(stacks.heap.live_blocks(), 1);

    stacks.heap.free_unchecked(first_block);
    let blocks = stacks.heap.check();
    assert_eq!(blocks.len(), 1, "everything is merged into one free block");
}

fn random_value(random: &mut Random) -> Value {
    let [tag, high, low] = [(); 3].map(|()| random.below(u32::MAX));
    (tag, u64::from(high) << 32 | u64::from(low))
}
