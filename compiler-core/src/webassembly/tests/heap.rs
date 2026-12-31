// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Drives the allocator of the runtime from Rust, and checks its whole heap from outside.
//! For the tests of everything in the runtime that uses the heap.

use std::{collections::BTreeMap, ops::Range};

use wasmtime::{Func, Global, Instance, Memory, Store, Trap, TypedFunc, Val, WasmParams, WasmResults};

use super::{
    call,
    host::{Host, Program},
};
use crate::webassembly::link::{RUNTIME, WASI_IMPORT};

/// What `Heap::start` needs. The runtime doesn't export these, because only the tests call
/// them from outside.
pub const HEAP_EXPORTS: &str = r#"
(export "alloc" (func $rt.alloc))
(export "free" (func $rt.free))
(export "live_blocks" (global $rt.live_blocks))
(export "first_level" (global $rt.first_level))
"#;

pub const MIB: u32 = 1024 * 1024;

/// The last word of the first page.
pub const HEAP_START: u32 = 65532;

const FIRST_LEVELS: u32 = 26;
const SECOND_LEVELS: u32 = 16;
/// Where the first blocks of the free lists are, after one word for each first level.
const LISTS: u32 = FIRST_LEVELS * 4;

/// The address, the size with the header, and whether the block is free.
pub type Block = (u32, u32, bool);

pub struct Heap {
    pub store: Store<Host>,
    instance: Instance,
    pub memory: Memory,
    alloc: TypedFunc<u32, u32>,
    free: TypedFunc<u32, ()>,
    live_blocks: Global,
    first_level: Global,
    /// The requested size for each pointer that is allocated, and the byte that fills it.
    allocated: BTreeMap<u32, (u32, u8)>,
    last_fill: u8,
}

impl Heap {
    pub fn new() -> Self {
        Self::with_exports("")
    }

    /// `exports` are WAT module fields that export more of the runtime.
    pub fn with_exports(exports: &str) -> Self {
        Self::start(&Program::new(&format!("{WASI_IMPORT}{RUNTIME}{HEAP_EXPORTS}{exports}")))
    }

    /// The heap of a new instance. The program must have the `HEAP_EXPORTS`.
    pub fn start(program: &Program) -> Self {
        let (mut store, instance) = program.start();

        Self {
            memory: instance.get_memory(&mut store, "memory").expect("memory"),
            alloc: instance.get_typed_func(&mut store, "alloc").expect("alloc"),
            free: instance.get_typed_func(&mut store, "free").expect("free"),
            live_blocks: instance.get_global(&mut store, "live_blocks").expect("live_blocks"),
            first_level: instance.get_global(&mut store, "first_level").expect("first_level"),
            store,
            instance,
            allocated: BTreeMap::new(),
            last_fill: 0,
        }
    }

    /// A function by the name it is exported with.
    pub fn function<Params, Results>(&mut self, name: &str) -> TypedFunc<Params, Results>
    where
        Params: WasmParams,
        Results: WasmResults,
    {
        self.instance.get_typed_func(&mut self.store, name).expect(name)
    }

    /// Like `function`, for one with a type that is only known at run time.
    pub fn any_function(&mut self, name: &str) -> Func {
        self.instance.get_func(&mut self.store, name).expect(name)
    }

    /// Calls an exported function that has no parameters and no results.
    pub fn call(&mut self, name: &str) -> Result<(), Trap> {
        call(&mut self.store, &self.instance, name)
    }

    /// Only calls the runtime. The block isn't remembered, so `check` can't be used after it.
    pub fn try_alloc(&mut self, size: u32) -> Result<u32, Trap> {
        self.alloc
            .call(&mut self.store, size)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    pub fn alloc(&mut self, size: u32) -> u32 {
        let pointer = self.alloc_unchecked(size);
        let _ = self.check();
        pointer
    }

    /// Fills the block, but doesn't check the heap.
    pub fn alloc_unchecked(&mut self, size: u32) -> u32 {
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
    pub fn try_free(&mut self, pointer: u32) -> Result<(), Trap> {
        self.free
            .call(&mut self.store, pointer)
            .map_err(|error| error.downcast().expect("only traps can happen"))
    }

    pub fn free(&mut self, pointer: u32) {
        self.free_unchecked(pointer);
        let _ = self.check();
    }

    /// Checks that nothing else wrote to the block, but doesn't check the heap.
    pub fn free_unchecked(&mut self, pointer: u32) {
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

    pub fn pages(&self) -> u64 {
        self.memory.size(&self.store)
    }

    pub fn word(&self, address: u32) -> u32 {
        let start = address as usize;
        let bytes = &self.memory.data(&self.store)[start..start + 4];
        u32::from_le_bytes(bytes.try_into().expect("a word has 4 bytes"))
    }

    /// How many blocks are in use, as counted by the runtime.
    pub fn live_blocks(&mut self) -> u32 {
        self.global(self.live_blocks)
    }

    /// The value of a global by the name it is exported with.
    pub fn read_global(&mut self, name: &str) -> u32 {
        let global = self.instance.get_global(&mut self.store, name).expect(name);
        self.global(global)
    }

    /// Sets a mutable global by the name it is exported with.
    pub fn set_global(&mut self, name: &str, value: u32) {
        let global = self.instance.get_global(&mut self.store, name).expect(name);
        global.set(&mut self.store, Val::I32(value as i32)).expect(name);
    }

    fn global(&mut self, global: Global) -> u32 {
        global.get(&mut self.store).unwrap_i32() as u32
    }

    /// The pointer of every block in use, and its size without the header, from left to right.
    /// The heap must be intact, because this doesn't check it.
    pub fn used_blocks(&self) -> Vec<(u32, u32)> {
        let end = self.memory.data_size(&self.store) as u32 - 4;
        let mut blocks = vec![];
        let mut address = HEAP_START;
        while address != end {
            let header = self.word(address);
            let size = header & !7;
            if header & 1 == 0 {
                blocks.push((address + 4, size - 4));
            }
            address += size;
        }
        blocks
    }

    /// Checks everything that must always be true, and returns all blocks from left to
    /// right.
    pub fn check(&mut self) -> Vec<Block> {
        self.check_with(&BTreeMap::new())
    }

    /// Like `check`, when the runtime allocated blocks itself. `others` has the requested
    /// size for the pointer of each of them.
    pub fn check_with(&mut self, others: &BTreeMap<u32, u32>) -> Vec<Block> {
        let blocks = self.check_blocks(others);
        self.check_free_lists(&blocks);
        blocks
    }

    fn check_blocks(&mut self, others: &BTreeMap<u32, u32>) -> Vec<Block> {
        let mut expected = others.clone();
        for (pointer, (size, _)) in &self.allocated {
            let existing = expected.insert(*pointer, *size);
            assert_eq!(existing, None, "{pointer} is allocated twice");
        }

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
                let requested = expected.get(&pointer);
                let requested = requested.expect("only allocated blocks are in use");
                assert!(requested + 4 <= size, "the block at {address} is too small");
                pointers.push(pointer);
            }
            blocks.push((address, size, is_free));
            is_left_free = is_free;
            address += size;
        }
        assert_eq!(self.word(end), if is_left_free { 2 } else { 0 }, "wrong end marker");

        assert!(pointers.iter().eq(expected.keys()), "an allocated block is missing");
        assert_eq!(self.live_blocks() as usize, pointers.len());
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

/// The generator xorshift64, which gives the same numbers in every run.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        // Spreads the bits of small seeds, which would give small numbers at first.
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    pub fn below(&mut self, limit: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        // The high half is more random than the low one.
        (self.0 >> 32) as u32 % limit
    }

    pub fn take(&mut self, pointers: &mut Vec<u32>) -> u32 {
        let index = self.below(pointers.len() as u32);
        pointers.swap_remove(index as usize)
    }
}
