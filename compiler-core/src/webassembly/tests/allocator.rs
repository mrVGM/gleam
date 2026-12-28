//! Drives the allocator of the runtime from Rust, and checks its whole heap from outside.

use std::{collections::BTreeMap, ops::Range};

use wasmtime::{
    Engine, Global, Instance, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, Trap,
    TypedFunc,
};

use crate::webassembly::link::RUNTIME;

/// The runtime doesn't export these, because only the tests call them from outside.
const TEST_EXPORTS: &str = r#"
(export "alloc" (func $rt.alloc))
(export "free" (func $rt.free))
(export "first_level" (global $rt.first_level))
"#;

const MEMORY_LIMIT: usize = 256 * MIB as usize;
const MIB: u32 = 1024 * 1024;

/// The last word of the first page.
const HEAP_START: u32 = 65532;

const FIRST_LEVELS: u32 = 26;
const SECOND_LEVELS: u32 = 16;
/// Where the first blocks of the free lists are, after one word for each first level.
const LISTS: u32 = FIRST_LEVELS * 4;

/// The address, the size with the header, and whether the block is free.
type Block = (u32, u32, bool);

struct Heap {
    store: Store<StoreLimits>,
    memory: Memory,
    alloc: TypedFunc<u32, u32>,
    free: TypedFunc<u32, ()>,
    live_blocks: Global,
    first_level: Global,
    /// The requested size for each pointer that is allocated, and the byte that fills it.
    allocated: BTreeMap<u32, (u32, u8)>,
    last_fill: u8,
}

impl Heap {
    fn new() -> Self {
        let engine = Engine::default();
        let module = Module::new(&engine, format!("{RUNTIME}{TEST_EXPORTS}"))
            .expect("the runtime is valid");
        let limits = StoreLimitsBuilder::new().memory_size(MEMORY_LIMIT).build();
        let mut store = Store::new(&engine, limits);
        store.limiter(|limits| limits);
        let instance = Instance::new(&mut store, &module, &[]).expect("there are no imports");

        Self {
            memory: instance.get_memory(&mut store, "memory").expect("memory"),
            alloc: instance.get_typed_func(&mut store, "alloc").expect("alloc"),
            free: instance.get_typed_func(&mut store, "free").expect("free"),
            live_blocks: instance.get_global(&mut store, "live_blocks").expect("live_blocks"),
            first_level: instance.get_global(&mut store, "first_level").expect("first_level"),
            store,
            allocated: BTreeMap::new(),
            last_fill: 0,
        }
    }

    /// Only calls the runtime. The block isn't remembered, so `check` can't be used after it.
    fn try_alloc(&mut self, size: u32) -> Result<u32, Trap> {
        self.alloc
            .call(&mut self.store, size)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    fn alloc(&mut self, size: u32) -> u32 {
        let pointer = self.alloc_unchecked(size);
        let _ = self.check();
        pointer
    }

    /// Fills the block, but doesn't check the heap.
    fn alloc_unchecked(&mut self, size: u32) -> u32 {
        let pointer = self.try_alloc(size).expect("there is enough memory");
        assert_eq!(pointer % 8, 0, "{pointer} is not aligned");
        let fill = self.last_fill.wrapping_add(1);
        self.last_fill = fill;
        self.payload(pointer, size).fill(fill);
        let existing = self.allocated.insert(pointer, (size, fill));
        assert_eq!(existing, None, "{pointer} is already allocated");
        pointer
    }

    /// Only calls the runtime, like `try_alloc`.
    fn try_free(&mut self, pointer: u32) -> Result<(), Trap> {
        self.free
            .call(&mut self.store, pointer)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    fn free(&mut self, pointer: u32) {
        self.free_unchecked(pointer);
        let _ = self.check();
    }

    /// Checks that nothing else wrote to the block, but doesn't check the heap.
    fn free_unchecked(&mut self, pointer: u32) {
        let (size, fill) = self.allocated.remove(&pointer).expect("the pointer is allocated");
        assert!(
            self.payload(pointer, size).iter().all(|byte| *byte == fill),
            "the {size} bytes at {pointer} were overwritten"
        );
        self.try_free(pointer).expect("the pointer is allocated");
    }

    fn payload(&mut self, pointer: u32, size: u32) -> &mut [u8] {
        let start = pointer as usize;
        &mut self.memory.data_mut(&mut self.store)[start..start + size as usize]
    }

    fn pages(&self) -> u64 {
        self.memory.size(&self.store)
    }

    fn word(&self, address: u32) -> u32 {
        let start = address as usize;
        let bytes = &self.memory.data(&self.store)[start..start + 4];
        u32::from_le_bytes(bytes.try_into().expect("a word has 4 bytes"))
    }

    fn global(&mut self, global: Global) -> u32 {
        global.get(&mut self.store).unwrap_i32() as u32
    }

    /// Checks everything that must always be true, and returns all blocks from left to
    /// right.
    fn check(&mut self) -> Vec<Block> {
        let blocks = self.check_blocks();
        self.check_free_lists(&blocks);
        blocks
    }

    fn check_blocks(&mut self) -> Vec<Block> {
        let end = self.memory.data_size(&self.store) as u32 - 4;
        let mut blocks = vec![];
        let mut pointers = vec![];
        let mut address = HEAP_START;
        let mut is_left_free = false;
        while address != end {
            let header = self.word(address);
            let size = header & !7;
            let is_free = header & 1 != 0;
            assert!(size >= 16, "the block at {address} has the size {size}");
            assert_eq!(header & 4, 0, "bit 2 is set at {address}");
            assert_eq!(header & 2 != 0, is_left_free, "wrong left flag at {address}");
            assert!(size <= end - address, "the block at {address} is too long");
            if is_free {
                assert!(!is_left_free, "two free neighbours at {address}");
                assert_eq!(self.word(address + size - 4), address, "wrong last word");
            } else {
                let pointer = address + 4;
                let requested = self.allocated.get(&pointer);
                let (requested, _) = requested.expect("only allocated blocks are in use");
                assert!(requested + 4 <= size, "the block at {address} is too small");
                pointers.push(pointer);
            }
            blocks.push((address, size, is_free));
            is_left_free = is_free;
            address += size;
        }
        assert_eq!(self.word(end), if is_left_free { 2 } else { 0 }, "wrong end marker");

        assert!(pointers.iter().eq(self.allocated.keys()), "an allocated block is missing");
        assert_eq!(self.global(self.live_blocks) as usize, pointers.len());
        blocks
    }

    fn check_free_lists(&mut self, blocks: &[Block]) {
        let first_level = self.global(self.first_level);
        assert_eq!(first_level >> FIRST_LEVELS, 0);
        let mut listed = 0;
        for first in 0..FIRST_LEVELS {
            let second_level = self.word(first * 4);
            assert_eq!(second_level >> SECOND_LEVELS, 0);
            assert_eq!(is_bit_set(first_level, first), second_level != 0, "level {first}");
            for second in 0..SECOND_LEVELS {
                let mut block = self.word(LISTS + (first * SECOND_LEVELS + second) * 4);
                assert_eq!(is_bit_set(second_level, second), block != 0, "{first}, {second}");
                let mut previous = 0;
                while block != 0 {
                    let header = self.word(block);
                    let size = u64::from(header & !7);
                    assert_eq!(header & 1, 1, "{block} is in a list but not free");
                    assert!(
                        class_sizes(first, second).contains(&size),
                        "a block of {size} bytes is in the list {first}, {second}"
                    );
                    assert_eq!(self.word(block + 8), previous, "wrong previous at {block}");
                    previous = block;
                    block = self.word(block + 4);
                    listed += 1;
                }
            }
        }
        let free = blocks.iter().filter(|(_, _, is_free)| *is_free).count();
        assert_eq!(listed, free);
    }
}

fn is_bit_set(map: u32, bit: u32) -> bool {
    map >> bit & 1 == 1
}

/// The sizes of the blocks in a class.
fn class_sizes(first: u32, second: u32) -> Range<u64> {
    // The first level 0 starts at 0. Each one after it starts at a power of two, and ends
    // at the next.
    let (start, end) = if first == 0 { (0, 128) } else { (64 << first, 128 << first) };
    let width = (end - start) / u64::from(SECOND_LEVELS);
    let start = start + u64::from(second) * width;
    start..start + width
}

#[test]
fn runtime_is_valid_on_its_own() {
    let engine = Engine::default();
    for wat in [RUNTIME.to_string(), format!("(module\n{RUNTIME})")] {
        let _ = Module::new(&engine, wat).expect("the runtime is valid");
    }
}

#[test]
fn block_sizes_and_alignment() {
    let mut heap = Heap::new();
    for (requested, expected) in [
        (0, 16),
        (12, 16),
        (13, 24),
        (20, 24),
        (21, 32),
        (24, 32),
        (124, 128),
        (125, 136),
        (1000, 1008),
    ] {
        let pointer = heap.alloc(requested);
        assert!(
            heap.check().contains(&(pointer - 4, expected, false)),
            "{requested} bytes should get a block of {expected}"
        );
    }
}

#[test]
fn first_allocation() {
    let mut heap = Heap::new();
    assert_eq!(heap.alloc(24), 65536);
    assert_eq!(heap.pages(), 2);
    assert_eq!(heap.check(), [(65532, 32, false), (65564, 65504, true)]);
}

#[test]
fn growing_continues_in_the_free_end_of_the_old_memory() {
    let mut heap = Heap::new();
    assert_eq!(heap.alloc(60_000), 65536);
    assert_eq!(heap.alloc(100_000), 125_544);
    assert_eq!(heap.pages(), 4);
    assert_eq!(
        heap.check(),
        [(65532, 60_008, false), (125_540, 100_008, false), (225_548, 36_592, true)]
    );
}

/// Uses `try_alloc`, which doesn't write to the large blocks.
#[test]
fn large_blocks_and_failing_to_grow() {
    let mut heap = Heap::new();
    let _ = heap.try_alloc(150 * MIB).expect("fits into the limit");
    assert_eq!(heap.pages(), 2530);
    // Twice the memory would be more than the limit, so it grows only as much as needed.
    let _ = heap.try_alloc(50 * MIB).expect("fits into the limit");
    assert_eq!(heap.pages(), 3363);

    assert_eq!(heap.try_alloc(100 * MIB), Err(Trap::UnreachableCodeReached));
    assert_eq!(heap.pages(), 3363);
    let _ = heap.try_alloc(24).expect("the heap is still valid");
}

#[test]
fn too_large() {
    let mut heap = Heap::new();
    for size in [0x7ffffff5, u32::MAX] {
        assert_eq!(heap.try_alloc(size), Err(Trap::UnreachableCodeReached));
        // It traps before it tries to grow.
        assert_eq!(heap.pages(), 1);
    }
}

#[test]
fn reuse() {
    let mut heap = Heap::new();
    let pointer = heap.alloc(24);
    heap.free(pointer);
    assert_eq!(heap.alloc(24), pointer);
}

/// 128 and 136 bytes are in different classes, so neither block is taken for the other.
#[test]
fn reuse_of_exact_sizes() {
    let mut heap = Heap::new();
    let small = heap.alloc(124);
    let _ = heap.alloc(0);
    let large = heap.alloc(125);
    let _ = heap.alloc(0);
    heap.free(small);
    heap.free(large);

    assert_eq!(heap.alloc(125), large);
    assert_eq!(heap.alloc(124), small);
}

#[test]
fn splitting() {
    let mut heap = Heap::new();
    let pointer = heap.alloc(1000);
    let _ = heap.alloc(24);
    heap.free(pointer);

    assert_eq!(heap.alloc(24), pointer);
    assert_eq!(
        heap.check(),
        [(65532, 32, false), (65564, 976, true), (66540, 32, false), (66572, 64496, true)]
    );
}

#[test]
fn merging_in_every_order() {
    for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
        let mut heap = Heap::new();
        let _ = heap.alloc(24);
        let middle = [heap.alloc(24), heap.alloc(200), heap.alloc(1000)];
        let _ = heap.alloc(24);
        for index in order {
            heap.free(middle[index]);
        }
        assert_eq!(
            heap.check(),
            [(65532, 32, false), (65564, 1248, true), (66812, 32, false), (66844, 64224, true)],
            "freed in the order {order:?}"
        );
    }
}

/// The second block has no header of its own any more, because it was merged into the first.
#[test]
fn freed_twice() {
    let mut heap = Heap::new();
    let first = heap.alloc(24);
    let second = heap.alloc(24);
    let _ = heap.alloc(24);
    heap.free(first);
    heap.free(second);
    assert_eq!(heap.try_free(second), Err(Trap::UnreachableCodeReached));
    let _ = heap.check();
}

// One test for each seed, so that they run in parallel.

#[test]
fn random_sizes_with_seed_1() {
    allocate_and_free_at_random(1);
}

#[test]
fn random_sizes_with_seed_2() {
    allocate_and_free_at_random(2);
}

#[test]
fn random_sizes_with_seed_3() {
    allocate_and_free_at_random(3);
}

fn allocate_and_free_at_random(seed: u64) {
    let mut random = Random::new(seed);
    let mut heap = Heap::new();
    let mut pointers = vec![];
    for step in 0..20_000 {
        // The heap grows and shrinks in turns.
        let allocations_in_10 = if step / 2500 % 2 == 0 { 6 } else { 4 };
        if pointers.is_empty() || random.below(10) < allocations_in_10 {
            let size = match random.below(100) {
                0..70 => random.below(130),
                70..97 => random.below(5000),
                _ => random.below(200_000),
            };
            pointers.push(heap.alloc_unchecked(size));
        } else {
            heap.free_unchecked(random.take(&mut pointers));
        }
        if step % 16 == 0 {
            let _ = heap.check();
        }
    }

    while !pointers.is_empty() {
        heap.free_unchecked(random.take(&mut pointers));
    }
    let blocks = heap.check();
    assert_eq!(heap.global(heap.live_blocks), 0);
    let size = heap.memory.data_size(&heap.store) as u32 - 4 - HEAP_START;
    assert_eq!(blocks, [(HEAP_START, size, true)]);
}

/// The generator xorshift64, which gives the same numbers in every run.
struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        // Spreads the bits of small seeds, which would give small numbers at first.
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    fn below(&mut self, limit: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        // The high half is more random than the low one.
        (self.0 >> 32) as u32 % limit
    }

    fn take(&mut self, pointers: &mut Vec<u32>) -> u32 {
        let index = self.below(pointers.len() as u32);
        pointers.swap_remove(index as usize)
    }
}
