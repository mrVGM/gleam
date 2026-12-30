// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the allocator of the runtime.

use wasmtime::{Engine, Module, Trap};

use super::heap::{HEAP_START, Heap, MIB, Random};
use crate::webassembly::link::{NO_WASI, RUNTIME, WASI_IMPORT};

#[test]
fn runtime_is_valid_without_modules() {
    let engine = Engine::default();
    for wat in [format!("{WASI_IMPORT}{RUNTIME}"), format!("(module\n{RUNTIME}{NO_WASI})")] {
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
    assert_eq!(heap.live_blocks(), 0);
    let size = heap.memory.data_size(&heap.store) as u32 - 4 - HEAP_START;
    assert_eq!(blocks, [(HEAP_START, size, true)]);
}
