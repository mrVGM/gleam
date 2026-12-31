;; The runtime: handwritten functions that every program contains once.
;;
;; This file is a list of module fields without a (module ...) around them, so that it can
;; be joined with the compiled modules. It only becomes a valid module with
;; the function $rt.fd_write, which the linker adds.
;;
;; - It must be the first code of a program, except for the imports. Those have to come before
;;   every function, memory, table and global.
;; - Everything defined here is called $rt.<name>. Compiled names start with letters and
;;   then _, so the two can't clash, whatever a module is called.
;; - It may use fixed memory addresses, because it is in a program only once. Compiled
;;   modules may not.

(memory (export "memory") 1)

;; The functions that are used as values. It starts empty, and the init of each module adds
;; its own. Function objects have an index in this table.
(table $rt.functions 0 funcref)

;; ---------------------------------------------------------------------------------------
;; Allocator
;; ---------------------------------------------------------------------------------------
;;
;; The algorithm is TLSF, "two-level segregated fit" (Masmano, Ripoll, Crespo and Real,
;; 2004, http://www.gii.upv.es/tlsf/). Free blocks are kept in many lists, one for each
;; range of sizes, and bitmaps tell which lists aren't empty. So a block is found without
;; a loop. The memory layout was designed after AssemblyScript's std/assembly/rt/tlsf.ts.
;;
;; In names and comments, "left" and "right" are neighbours in memory, while "previous" and
;; "next" are neighbours in a free list.
;;
;; Blocks
;; ------
;; The heap is a row of blocks without gaps. A block is named by the address of its header,
;; and the payload, which the program uses, follows the header.
;;
;;   offset     allocated   free
;;   0          header      header
;;   4          payload     next block in the free list, or 0
;;   8          payload     previous block in the free list, or 0
;;   size - 4   payload     address of this block, so that its right neighbour finds it
;;
;; The header is the size of the whole block, including the header itself. Sizes are
;; multiples of 8, which leaves the low bits for flags:
;;
;;   header & 1    this block is free
;;   header & 2    the left neighbour is free
;;   header & -8   the size (-8 has all bits set except the lowest three)
;;
;; Two free blocks are never neighbours, because they are merged right away.
;;
;; Headers are at addresses that are 4 modulo 8, so payloads are aligned to 8. The smallest
;; block has 16 bytes: the header and the three words of a free block.
;;
;; The heap starts with the last word of the first page, at 65532, and ends with the last
;; word of the memory. That last word is the end marker: a header with the size 0 that is
;; not free, so nothing merges with it. It has the flag for its left neighbour as well.
;;
;; Size classes
;; ------------
;; There are 26 first levels with 16 second levels each. A class is one number,
;; first * 16 + second, and has one free list.
;;
;;   first level 0         sizes below 128, a class for every multiple of 8
;;   first level n, 1-25   sizes from 64 << n to below 128 << n, in 16 equal parts
;;
;; Below 256 bytes, every class holds only one size.
;;
;; Control structure
;; -----------------
;; It is at the start of the first page, and ends at 1768.
;;
;;   $rt.first_level      bit n is set when first level n has a free block
;;   0,   26 words        for each first level, bit n is set when its second level n has a
;;                        free block
;;   104, 416 words       for each class, the first block of its free list, or 0
;;
;; New memory is all 0. That is an empty control structure, and an end marker at 65532, so
;; the allocator needs no setup: the first $rt.alloc finds no block and grows the memory.
;; The rest of the first page is not used by the allocator, except for the word at 65532.

;; How many blocks are allocated and not yet freed.
(global $rt.live_blocks (mut i32) (i32.const 0))

(global $rt.first_level (mut i32) (i32.const 0))

;; Returns a pointer to at least $size bytes, aligned to 8. The bytes are not cleared.
;; Traps when there is no memory left.
(func $rt.alloc (param $size i32) (result i32)
  (local $wanted i32)
  (local $class i32)
  (local $block i32)
  (local $right i32)
  (local $rest i32)
  ;; For more than this, the block size would be 2 GiB or larger.
  (if (i32.gt_u (local.get $size) (i32.const 0x7ffffff4))
    (then (unreachable)))

  ;; From here on, $size is the size of the block: 4 bytes more for the header, rounded up
  ;; to a multiple of 8 (4 + 7 = 11), and at least 16.
  (local.set $size
    (i32.and
      (i32.add (local.get $size) (i32.const 11))
      (i32.const -8)))
  (if (i32.lt_u (local.get $size) (i32.const 16))
    (then (local.set $size (i32.const 16))))

  ;; A class can hold blocks that are smaller than $size, if $size isn't the lower end of
  ;; its range. So search from the class where all blocks are large enough, by adding the
  ;; width of a class minus 1. The width is a 16th of the highest bit of $size, which is
  ;; 1 << (31 - clz - 4). Below 128 bytes a class has only one size.
  (local.set $wanted (local.get $size))
  (if (i32.ge_u (local.get $size) (i32.const 128))
    (then
      (local.set $wanted
        (i32.add
          (local.get $size)
          (i32.sub
            (i32.shl
              (i32.const 1)
              (i32.sub (i32.const 27) (i32.clz (local.get $size))))
            (i32.const 1))))))
  (local.set $class (call $rt.size_class (local.get $wanted)))

  (local.set $block (call $rt.find_block (local.get $class)))
  (if (i32.eqz (local.get $block))
    (then
      ;; With $wanted instead of $size, the new block is in a class that is searched.
      (call $rt.grow_heap (local.get $wanted))
      (local.set $block (call $rt.find_block (local.get $class)))))
  (call $rt.unlink_block (local.get $block))

  ;; The left neighbour of a free block is never free, so the new header needs no flags.
  (local.set $rest
    (i32.sub
      (i32.and (i32.load (local.get $block)) (i32.const -8))
      (local.get $size)))
  (if (i32.ge_u (local.get $rest) (i32.const 16))
    (then
      ;; Enough is left for another block: split off the right part, and free it.
      (i32.store (local.get $block) (local.get $size))
      (local.set $right (i32.add (local.get $block) (local.get $size)))
      (i32.store (local.get $right) (i32.or (local.get $rest) (i32.const 1)))
      (call $rt.insert_block (local.get $right)))
    (else
      ;; Use the whole block, and tell its right neighbour that it isn't free any more.
      ;; -3 has all bits set except bit 1.
      (local.set $size (i32.add (local.get $size) (local.get $rest)))
      (i32.store (local.get $block) (local.get $size))
      (local.set $right (i32.add (local.get $block) (local.get $size)))
      (i32.store
        (local.get $right)
        (i32.and (i32.load (local.get $right)) (i32.const -3)))))

  (global.set $rt.live_blocks
    (i32.add (global.get $rt.live_blocks) (i32.const 1)))
  (i32.add (local.get $block) (i32.const 4)))

;; Frees the block of a pointer that $rt.alloc returned. Freeing it twice traps, as long as
;; the memory wasn't used again in between.
(func $rt.free (param $pointer i32)
  (local $block i32)
  (local $header i32)
  (local.set $block (i32.sub (local.get $pointer) (i32.const 4)))
  (local.set $header (i32.load (local.get $block)))
  (if (i32.and (local.get $header) (i32.const 1))
    (then (unreachable)))
  ;; Also needed when the block is merged into its left neighbour. This header is then
  ;; inside a free block, where only the check above still reads it.
  (i32.store (local.get $block) (i32.or (local.get $header) (i32.const 1)))
  (global.set $rt.live_blocks
    (i32.sub (global.get $rt.live_blocks) (i32.const 1)))
  (call $rt.insert_block (local.get $block)))

;; The class that blocks of this size belong to.
(func $rt.size_class (param $size i32) (result i32)
  (local $log i32)
  (if (i32.lt_u (local.get $size) (i32.const 128))
    (then (return (i32.shr_u (local.get $size) (i32.const 3)))))
  ;; The position of the highest bit, at least 7. The first level is $log - 6.
  (local.set $log (i32.sub (i32.const 31) (i32.clz (local.get $size))))
  ;; The highest 5 bits of the size are a number from 16 to 31. The lower 4 of them are the
  ;; second level, and the highest one adds 16, which is one first level. So only $log - 7
  ;; first levels have to be added.
  (i32.add
    (i32.shl (i32.sub (local.get $log) (i32.const 7)) (i32.const 4))
    (i32.shr_u (local.get $size) (i32.sub (local.get $log) (i32.const 4)))))

;; Returns a free block of this class or the next larger one that has any, or 0 if there is
;; none. The block stays in its list.
(func $rt.find_block (param $class i32) (result i32)
  (local $first i32)
  (local $map i32)
  ;; The second levels with free blocks, from the wanted one up. Shifting -1, which has all
  ;; bits set, to the left gives a mask without the lower ones.
  (local.set $first (i32.shr_u (local.get $class) (i32.const 4)))
  (local.set $map
    (i32.and
      (i32.load (i32.shl (local.get $first) (i32.const 2)))
      (i32.shl
        (i32.const -1)
        (i32.and (local.get $class) (i32.const 15)))))
  (if (i32.eqz (local.get $map))
    (then
      ;; Take the lowest larger first level with a free block, and all its second levels.
      ;; -2 instead of -1 leaves out the first level that was just searched.
      (local.set $map
        (i32.and
          (global.get $rt.first_level)
          (i32.shl (i32.const -2) (local.get $first))))
      (if (i32.eqz (local.get $map))
        (then (return (i32.const 0))))
      (local.set $first (i32.ctz (local.get $map)))
      (local.set $map (i32.load (i32.shl (local.get $first) (i32.const 2))))))
  ;; The first block in the list of the lowest class that was found.
  (i32.load offset=104
    (i32.shl
      (i32.add
        (i32.shl (local.get $first) (i32.const 4))
        (i32.ctz (local.get $map)))
      (i32.const 2))))

;; Adds a block to the free list of its class, after merging it with its free neighbours.
;; Its header must have the size and both flags, and it must not be in a list.
(func $rt.insert_block (param $block i32)
  (local $header i32)
  (local $size i32)
  (local $right i32)
  (local $class i32)
  (local $list i32)
  (local $next i32)
  (local $first i32)
  (local $map_address i32)
  (local.set $header (i32.load (local.get $block)))
  (local.set $size (i32.and (local.get $header) (i32.const -8)))

  ;; Merge with the right neighbour. The end marker is never free, so there always is one.
  (local.set $right (i32.add (local.get $block) (local.get $size)))
  (if (i32.and (i32.load (local.get $right)) (i32.const 1))
    (then
      (call $rt.unlink_block (local.get $right))
      (local.set $size
        (i32.add
          (local.get $size)
          (i32.and (i32.load (local.get $right)) (i32.const -8))))))

  ;; Merge with the left neighbour. Its address is in its last word, before this header.
  (if (i32.and (local.get $header) (i32.const 2))
    (then
      (local.set $block
        (i32.load (i32.sub (local.get $block) (i32.const 4))))
      (call $rt.unlink_block (local.get $block))
      (local.set $size
        (i32.add
          (local.get $size)
          (i32.and (i32.load (local.get $block)) (i32.const -8))))))

  ;; Write the header, the address in the last word, and the flag of the right neighbour.
  (i32.store (local.get $block) (i32.or (local.get $size) (i32.const 1)))
  (local.set $right (i32.add (local.get $block) (local.get $size)))
  (i32.store
    (i32.sub (local.get $right) (i32.const 4))
    (local.get $block))
  (i32.store
    (local.get $right)
    (i32.or (i32.load (local.get $right)) (i32.const 2)))

  ;; Put the block first in the list. $list is the offset of the list in the table at 104.
  (local.set $class (call $rt.size_class (local.get $size)))
  (local.set $list (i32.shl (local.get $class) (i32.const 2)))
  (local.set $next (i32.load offset=104 (local.get $list)))
  (i32.store offset=4 (local.get $block) (local.get $next))
  (i32.store offset=8 (local.get $block) (i32.const 0))
  (if (local.get $next)
    (then (i32.store offset=8 (local.get $next) (local.get $block))))
  (i32.store offset=104 (local.get $list) (local.get $block))

  ;; Set the bits of both levels.
  (local.set $first (i32.shr_u (local.get $class) (i32.const 4)))
  (global.set $rt.first_level
    (i32.or
      (global.get $rt.first_level)
      (i32.shl (i32.const 1) (local.get $first))))
  (local.set $map_address (i32.shl (local.get $first) (i32.const 2)))
  (i32.store
    (local.get $map_address)
    (i32.or
      (i32.load (local.get $map_address))
      (i32.shl
        (i32.const 1)
        (i32.and (local.get $class) (i32.const 15))))))

;; Removes a free block from its list. Its header stays as it is.
(func $rt.unlink_block (param $block i32)
  (local $next i32)
  (local $previous i32)
  (local $class i32)
  (local $first i32)
  (local $map_address i32)
  (local $map i32)
  (local.set $next (i32.load offset=4 (local.get $block)))
  (local.set $previous (i32.load offset=8 (local.get $block)))
  (if (local.get $next)
    (then (i32.store offset=8 (local.get $next) (local.get $previous))))
  (if (local.get $previous)
    (then
      (i32.store offset=4 (local.get $previous) (local.get $next))
      (return)))

  ;; It was the first block, so the list now starts with the next one.
  (local.set $class
    (call $rt.size_class
      (i32.and (i32.load (local.get $block)) (i32.const -8))))
  (i32.store offset=104
    (i32.shl (local.get $class) (i32.const 2))
    (local.get $next))
  (if (local.get $next)
    (then (return)))

  ;; The list is empty: clear its second-level bit, and the first-level bit if that was the
  ;; last one. The xor with -1 inverts all bits, for a mask that is 0 only at that bit.
  (local.set $first (i32.shr_u (local.get $class) (i32.const 4)))
  (local.set $map_address (i32.shl (local.get $first) (i32.const 2)))
  (local.set $map
    (i32.and
      (i32.load (local.get $map_address))
      (i32.xor
        (i32.const -1)
        (i32.shl
          (i32.const 1)
          (i32.and (local.get $class) (i32.const 15))))))
  (i32.store (local.get $map_address) (local.get $map))
  (if (i32.eqz (local.get $map))
    (then
      (global.set $rt.first_level
        (i32.and
          (global.get $rt.first_level)
          (i32.xor
            (i32.const -1)
            (i32.shl (i32.const 1) (local.get $first))))))))

;; Grows the memory and adds the new part to the heap, as a free block of at least $size
;; bytes. Traps if that isn't possible.
(func $rt.grow_heap (param $size i32)
  (local $needed i32)
  (local $pages i32)
  (local $block i32)
  ;; A page has 1 << 16 = 65536 bytes. Round up.
  (local.set $needed
    (i32.shr_u
      (i32.add (local.get $size) (i32.const 65535))
      (i32.const 16)))
  (local.set $pages (memory.size))
  ;; Try to double the memory at least, so that growing stays rare. If that is too much,
  ;; try with only what is needed. memory.grow returns -1 when it fails.
  (if (i32.eq
        (memory.grow
          (select
            (local.get $pages)
            (local.get $needed)
            (i32.gt_u (local.get $pages) (local.get $needed))))
        (i32.const -1))
    (then
      (if (i32.eq (memory.grow (local.get $needed)) (i32.const -1))
        (then (unreachable)))))

  ;; The old end marker, in the last word of the old memory, becomes the header of the new
  ;; block. It keeps its flag for the left neighbour, so that the two are merged if that is
  ;; free. The last word of the new memory is 0, which is already the new end marker.
  (local.set $block
    (i32.sub
      (i32.shl (local.get $pages) (i32.const 16))
      (i32.const 4)))
  (local.set $size
    (i32.shl
      (i32.sub (memory.size) (local.get $pages))
      (i32.const 16)))
  (i32.store
    (local.get $block)
    (i32.or
      (i32.or (local.get $size) (i32.const 1))
      (i32.and (i32.load (local.get $block)) (i32.const 2))))
  (call $rt.insert_block (local.get $block)))

;; ---------------------------------------------------------------------------------------
;; Stack
;; ---------------------------------------------------------------------------------------
;;
;; A growable stack of Gleam values. It is for the stack of the running program, and for
;; helpers that would otherwise need recursion to walk through nested values.
;;
;; A stack is two blocks of the allocator. The first one has 12 bytes, and its address is
;; what all functions here take. It never changes:
;;
;;   offset
;;   0        pointer to the items
;;   4        length: how many items are on the stack
;;   8        capacity: how many items fit
;;
;; Other code may read and write these three words directly, for example the length to see
;; whether the stack is empty.
;;
;; The second block holds the items, from the oldest to the newest. Each one is a value
;; slot of 16 bytes, so item n is at items + n * 16, or n << 4:
;;
;;   offset
;;   0        tag
;;   4        always 0
;;   8        data, aligned to 8
;;
;; - Items move to another address when the stack grows. So refer to them by their index,
;;   and load the pointer to the items again after everything that can push or reserve.
;; - The functions only move values and never change a reference count. $rt.stack_destroy
;;   doesn't release the values that are still on the stack.
;; - The capacity never shrinks, so space that was reserved stays available, whatever is
;;   pushed and popped above it in the meantime.
;; - Values are passed as the tag and then the data, and popped in the same order.

;; Returns a new empty stack. It has room for 16 items, which are 256 bytes.
(func $rt.stack_create (result i32)
  (local $stack i32)
  (local.set $stack (call $rt.alloc (i32.const 12)))
  (i32.store (local.get $stack) (call $rt.alloc (i32.const 256)))
  (i32.store offset=4 (local.get $stack) (i32.const 0))
  (i32.store offset=8 (local.get $stack) (i32.const 16))
  (local.get $stack))

;; Frees both blocks of a stack.
(func $rt.stack_destroy (param $stack i32)
  (call $rt.free (i32.load (local.get $stack)))
  (call $rt.free (local.get $stack)))

;; Makes room for $count more items than there are now. Traps when there is no memory left,
;; and leaves the stack as it was in that case.
(func $rt.stack_reserve (param $stack i32) (param $count i32)
  (local $length i32)
  (local $capacity i32)
  (local $needed i32)
  (local $items i32)
  (local.set $length (i32.load offset=4 (local.get $stack)))
  (local.set $capacity (i32.load offset=8 (local.get $stack)))
  (if (i32.le_u
        (local.get $count)
        (i32.sub (local.get $capacity) (local.get $length)))
    (then (return)))

  ;; $rt.alloc can't give more than 0x7ffffff items of 16 bytes. Checking it here keeps the
  ;; numbers below from overflowing: the new capacity is less than twice as much, and that
  ;; times 16 still fits into 32 bits.
  (if (i32.gt_u
        (local.get $count)
        (i32.sub (i32.const 0x7ffffff) (local.get $length)))
    (then (unreachable)))

  ;; Double the capacity at least, so that growing stays rare.
  (local.set $needed (i32.add (local.get $length) (local.get $count)))
  (local.set $capacity (i32.shl (local.get $capacity) (i32.const 1)))
  (if (i32.lt_u (local.get $capacity) (local.get $needed))
    (then (local.set $capacity (local.get $needed))))

  ;; Change the stack only after $rt.alloc, which can trap. Free the old items only after
  ;; copying them, because $rt.free writes into the block.
  (local.set $items
    (call $rt.alloc (i32.shl (local.get $capacity) (i32.const 4))))
  (memory.copy
    (local.get $items)
    (i32.load (local.get $stack))
    (i32.shl (local.get $length) (i32.const 4)))
  (call $rt.free (i32.load (local.get $stack)))
  (i32.store (local.get $stack) (local.get $items))
  (i32.store offset=8 (local.get $stack) (local.get $capacity)))

;; Pushes a value, and makes room for it if needed.
(func $rt.stack_push (param $stack i32) (param $tag i32) (param $data i64)
  (call $rt.stack_reserve (local.get $stack) (i32.const 1))
  (call $rt.stack_push_unchecked
    (local.get $stack)
    (local.get $tag)
    (local.get $data)))

;; Pushes a value without checking that there is room for it. Only for use after
;; $rt.stack_reserve. Compiled functions reserve once for all their pushes.
(func $rt.stack_push_unchecked (param $stack i32) (param $tag i32) (param $data i64)
  (local $length i32)
  (local $slot i32)
  (local.set $length (i32.load offset=4 (local.get $stack)))
  (local.set $slot
    (i32.add
      (i32.load (local.get $stack))
      (i32.shl (local.get $length) (i32.const 4))))
  ;; As 64 bits, the tag also sets the 4 bytes after it to 0.
  (i64.store (local.get $slot) (i64.extend_i32_u (local.get $tag)))
  (i64.store offset=8 (local.get $slot) (local.get $data))
  (i32.store offset=4
    (local.get $stack)
    (i32.add (local.get $length) (i32.const 1))))

;; Removes the newest value and returns its tag and data. Traps when the stack is empty.
(func $rt.stack_pop (param $stack i32) (result i32 i64)
  (local $length i32)
  (local $slot i32)
  (local.set $length (i32.load offset=4 (local.get $stack)))
  (if (i32.eqz (local.get $length))
    (then (unreachable)))
  ;; The newest item is at the index length - 1, which is also the new length.
  (local.set $length (i32.sub (local.get $length) (i32.const 1)))
  (i32.store offset=4 (local.get $stack) (local.get $length))
  (local.set $slot
    (i32.add
      (i32.load (local.get $stack))
      (i32.shl (local.get $length) (i32.const 4))))
  (i32.load (local.get $slot))
  (i64.load offset=8 (local.get $slot)))

;; ---------------------------------------------------------------------------------------
;; Values
;; ---------------------------------------------------------------------------------------
;;
;; Every Gleam value is a tag that says its type, and 8 bytes of data. In memory it is a
;; slot of 16 bytes, on a stack as well as inside an object: the tag at offset 0, 4 bytes
;; that are always 0, and the data at offset 8.
;;
;; The compiler has the same tags in WasmValueType::get_value_type_id. Their order lets the
;; runtime use comparisons:
;;
;;   tags          data
;;   below 4       the value itself: 0 for Nil, the i64 of an Int, the bits of the f64 of a
;;                 Float, 0 or 1 for a Bool
;;   from 4 on     the address of an object, or 0 for the empty list. The upper 4 bytes are
;;                 always 0.
;;
;;   4 and 5       the object holds no other values
;;   6             the object is a list cell
;;   above 6       the object holds any number of values
;;
;; Objects
;; -------
;; An object is one block of the allocator, and starts with its reference count. All fields
;; are words of 4 bytes, except for the slots and the bytes at the end:
;;
;;   object          offset
;;   any             0        reference count
;;
;;   String          4        length in bytes
;;                   8        the bytes, in UTF-8
;;
;;   BitArray        4        length in bits
;;                   8        the bytes. If the length isn't a multiple of 8, the last byte
;;                            has unused low bits, which are always 0.
;;
;;   List cell       4        address of the next cell, or 0
;;                   8        slot of the element
;;
;;   Tuple, Record   4        index of the variant
;;                   8        number of fields
;;                   12       address of the description of the variant for echo, or 0 for a
;;                            tuple. This is not a counted reference.
;;                   16       slots of the fields
;;
;;   Function        4        table index
;;                   8        number of captures
;;                   12       address of its description, with the number of arguments and the
;;                            name, which is unique in the program, or empty for an anonymous
;;                            function. This is not a counted reference.
;;                   16       slots of the captures

(global $rt.tag_nil i32 (i32.const 0))
(global $rt.tag_int i32 (i32.const 1))
(global $rt.tag_float i32 (i32.const 2))
(global $rt.tag_bool i32 (i32.const 3))
(global $rt.tag_string i32 (i32.const 4))
(global $rt.tag_bit_array i32 (i32.const 5))
(global $rt.tag_list i32 (i32.const 6))
(global $rt.tag_tuple i32 (i32.const 7))
(global $rt.tag_record i32 (i32.const 8))
(global $rt.tag_function i32 (i32.const 9))

;; Returns a new String object for $length bytes, with a count of 1. The caller has to write
;; the bytes, which start at offset 8.
(func $rt.create_string (param $length i32) (result i32)
  (local $string i32)
  ;; The object has 8 bytes more, for the count and the length. Beyond this limit it would be
  ;; too large for $rt.alloc, and near 4 GiB its size would even wrap to a small number.
  (if (i32.gt_u (local.get $length) (i32.const 0x7fffffec))
    (then (unreachable)))
  (local.set $string
    (call $rt.alloc (i32.add (local.get $length) (i32.const 8))))
  (i32.store (local.get $string) (i32.const 1))
  (i32.store offset=4 (local.get $string) (local.get $length))
  (local.get $string))

;; ---------------------------------------------------------------------------------------
;; Start
;; ---------------------------------------------------------------------------------------

;; The arguments, variables and temporary values of all running functions.
(global $rt.program_stack (mut i32) (i32.const 0))

;; What $rt.release still has to go through, which are values, or what $rt.equal_values still
;; has to compare, which are pairs of objects. The two can share a stack, because releasing
;; never compares and comparing never releases. Empty at any other time.
(global $rt.work_stack (mut i32) (i32.const 0))

;; Creates the stacks of the runtime. It must be called once, before anything that uses
;; one of them. Without it their address is 0, where the allocator keeps its lists.
(func $rt.init
  (global.set $rt.program_stack (call $rt.stack_create))
  (global.set $rt.work_stack (call $rt.stack_create)))

;; ---------------------------------------------------------------------------------------
;; Reference counting
;; ---------------------------------------------------------------------------------------
;;
;; Every slot with the address of an object is one reference to it, on a stack as well as
;; inside another object. The next cell of a list is a reference too, although it is not a
;; slot. An object is freed together with its last reference. Values can't form cycles, so
;; this frees everything.
;;
;; Freeing an object releases the values it holds, which can free more objects, and so on.
;; Recursion could overflow the wasm stack when values are nested deeply. So the values
;; that are still to be released are on the work stack instead.
;;
;; The order keeps that stack small. The value that was pushed last is popped first, and
;; freed with everything in it before the next one is popped. What is popped last from an
;; object therefore leaves nothing below it on the stack, however deep it is nested:
;;
;; - The next cell of a list is pushed before the element, so the length of a list doesn't
;;   matter.
;; - Slots are pushed from the last to the first. So records that are linked through their
;;   last field, such as Cons(first, rest), are as cheap as a list.
;;
;; Values that are nested deeply in another place need one item for each level.
;;
;; The count is a signed number and never below 1 while the object exists. Everything else
;; is a bug in the compiler or the runtime, and traps.
;;
;; That alone doesn't find every use of a freed object, because its memory can already
;; belong to another one. So tests can set $rt.keep_freed. Freed memory is then never used
;; again, and all its bytes are 0xff. The count of a freed object is therefore -1, which
;; $rt.retain and $rt.release trap on.

;; Whether the memory of freed objects is kept, to find bugs. Only tests export and set it.
(global $rt.keep_freed (mut i32) (i32.const 0))

;; Whether the data is the address of an object. It isn't for values that are stored in
;; place, and for the empty list.
(func $rt.is_counted (param $tag i32) (param $data i64) (result i32)
  (i32.and
    (i32.ge_u (local.get $tag) (global.get $rt.tag_string))
    (i64.ne (local.get $data) (i64.const 0))))

;; Adds a reference to a value.
(func $rt.retain (param $tag i32) (param $data i64)
  (local $object i32)
  (local $count i32)
  (if (i32.eqz (call $rt.is_counted (local.get $tag) (local.get $data)))
    (then (return)))
  (local.set $object (i32.wrap_i64 (local.get $data)))
  (local.set $count (i32.add (i32.load (local.get $object)) (i32.const 1)))
  ;; The count was 0 or negative, or it was the largest number and is now negative.
  (if (i32.lt_s (local.get $count) (i32.const 2))
    (then (unreachable)))
  (i32.store (local.get $object) (local.get $count)))

;; Removes a reference to a value, and frees everything that has no reference any more.
;; $rt.init must have been called before.
(func $rt.release (param $tag i32) (param $data i64)
  (if (call $rt.lower_count (local.get $tag) (local.get $data))
    (then (call $rt.free_object (local.get $tag) (local.get $data)))))

;; Lowers the count of a value, if it has one. Returns 1 if that was the last reference, so
;; that the object must be freed now, and 0 otherwise.
(func $rt.lower_count (param $tag i32) (param $data i64) (result i32)
  (local $object i32)
  (local $count i32)
  (if (i32.eqz (call $rt.is_counted (local.get $tag) (local.get $data)))
    (then (return (i32.const 0))))
  (local.set $object (i32.wrap_i64 (local.get $data)))
  (local.set $count (i32.sub (i32.load (local.get $object)) (i32.const 1)))
  (if (i32.gt_s (local.get $count) (i32.const 0))
    (then
      (i32.store (local.get $object) (local.get $count))
      (return (i32.const 0))))
  ;; Below 0, the object had no reference that could be removed.
  (if (local.get $count)
    (then (unreachable)))
  ;; The 0 isn't stored, because the memory is freed right away.
  (i32.const 1))

;; Frees an object without references, and everything that only it refers to. The work
;; stack is empty before and after. Nothing in here calls $rt.release or compiled code, so
;; no other call can be using the stack at the same time.
(func $rt.free_object (param $tag i32) (param $data i64)
  (loop $free
    ;; Freeing the memory writes into it, so the content has to be read before.
    (call $rt.push_content (local.get $tag) (i32.wrap_i64 (local.get $data)))
    (call $rt.free_memory (i32.wrap_i64 (local.get $data)))
    ;; Release values from the stack until one of them has to be freed as well.
    (loop $pop
      (if (i32.eqz (i32.load offset=4 (global.get $rt.work_stack)))
        (then (return)))
      (call $rt.stack_pop (global.get $rt.work_stack))
      (local.set $data)
      (local.set $tag)
      (br_if $free (call $rt.lower_count (local.get $tag) (local.get $data)))
      (br $pop))))

;; Pushes all counted values that an object holds to the work stack.
(func $rt.push_content (param $tag i32) (param $object i32)
  (local $slot i32)
  ;; Strings and bit arrays hold no values.
  (if (i32.lt_u (local.get $tag) (global.get $rt.tag_list))
    (then (return)))

  (if (i32.eq (local.get $tag) (global.get $rt.tag_list))
    (then
      ;; The address of the next cell has only 4 bytes. After it comes the element.
      (call $rt.push_counted
        (global.get $rt.tag_list)
        (i64.load32_u offset=4 (local.get $object)))
      (call $rt.push_counted
        (i32.load offset=8 (local.get $object))
        (i64.load offset=16 (local.get $object)))
      (return)))

  ;; The other objects have the number of slots at offset 8, and the first slot at offset
  ;; 16. So the last slot is at object + number * 16, and going back from the first one
  ;; leads to the start of the object.
  (local.set $slot
    (i32.add
      (local.get $object)
      (i32.shl (i32.load offset=8 (local.get $object)) (i32.const 4))))
  (loop $next
    (if (i32.ne (local.get $slot) (local.get $object))
      (then
        (call $rt.push_counted
          (i32.load (local.get $slot))
          (i64.load offset=8 (local.get $slot)))
        (local.set $slot (i32.sub (local.get $slot) (i32.const 16)))
        (br $next)))))

;; Pushes a value to the work stack if it is counted.
(func $rt.push_counted (param $tag i32) (param $data i64)
  (if (call $rt.is_counted (local.get $tag) (local.get $data))
    (then
      (call $rt.stack_push
        (global.get $rt.work_stack)
        (local.get $tag)
        (local.get $data)))))

;; Frees the memory of an object, or only marks it as freed with $rt.keep_freed.
(func $rt.free_memory (param $object i32)
  (if (i32.eqz (global.get $rt.keep_freed))
    (then
      (call $rt.free (local.get $object))
      (return)))
  ;; Fill the whole block, except for the header of 4 bytes, which has its size.
  (memory.fill
    (local.get $object)
    (i32.const 0xff)
    (i32.sub
      (i32.and
        (i32.load (i32.sub (local.get $object) (i32.const 4)))
        (i32.const -8))
      (i32.const 4)))
  (global.set $rt.live_blocks
    (i32.sub (global.get $rt.live_blocks) (i32.const 1))))

;; ---------------------------------------------------------------------------------------
;; Program stack
;; ---------------------------------------------------------------------------------------
;;
;; These are the helpers that compiled code uses for $rt.program_stack. Compiled functions
;; have no wasm parameters or results. Each one has a part of the stack instead:
;;
;;   | arguments | captures | variables and temporary values ...
;;   ^ start index
;;
;; The caller pushes the arguments, and $rt.call_value the captures. When the function
;; returns, all its slots are gone, and its result is at the start index. The function of a
;; constant leaves no result, because it moves the value into globals.
;;
;; $start is always the start index of the running function, and $offset counts slots from
;; there. The compiler knows all offsets, so they are constants in the code. The items move
;; in memory when the stack grows, so compiled code never keeps the address of a slot.
;;
;; Every slot is one reference to its object. So copying a value retains it, removing one
;; releases it, and moving one does neither.
;;
;; A slot that doesn't exist traps. Only a bug in the compiler can cause that.

;; Starts a function: makes room for $space slots above its arguments and captures, and
;; returns its start index. $arguments counts the captures too.
(func $rt.enter (param $arguments i32) (param $space i32) (result i32)
  (call $rt.stack_reserve (global.get $rt.program_stack) (local.get $space))
  (i32.sub
    (i32.load offset=4 (global.get $rt.program_stack))
    (local.get $arguments)))

;; Pushes a value without retaining it. It doesn't check that there is room, so it is only
;; for functions that reserved it with $rt.enter.
(func $rt.push (param $tag i32) (param $data i64)
  (call $rt.stack_push_unchecked
    (global.get $rt.program_stack)
    (local.get $tag)
    (local.get $data)))

;; Pushes a value and retains it, for a value that is also kept somewhere else, such as that
;; of a constant. Like $rt.push, it doesn't check that there is room.
(func $rt.push_retained (param $tag i32) (param $data i64)
  (call $rt.retain (local.get $tag) (local.get $data))
  (call $rt.push (local.get $tag) (local.get $data)))

;; Pushes a new reference to an object, so it retains the object. This is for the fixed
;; objects of a module, such as string literals. The module keeps a reference of its own to
;; each of them, so they are never freed. Like $rt.push, it doesn't check that there is room.
(func $rt.push_object (param $tag i32) (param $object i32)
  (call $rt.push_retained (local.get $tag) (i64.extend_i32_u (local.get $object))))

;; Pushes a copy of the value in a slot. Like $rt.push, it is only for functions that
;; reserved the room for it.
(func $rt.push_copy (param $start i32) (param $offset i32)
  (local $index i32)
  (local $slot i32)
  (local.set $index (i32.add (local.get $start) (local.get $offset)))
  (if (i32.ge_u
        (local.get $index)
        (i32.load offset=4 (global.get $rt.program_stack)))
    (then (unreachable)))
  (local.set $slot
    (i32.add
      (i32.load (global.get $rt.program_stack))
      (i32.shl (local.get $index) (i32.const 4))))
  (call $rt.retain
    (i32.load (local.get $slot))
    (i64.load offset=8 (local.get $slot)))
  (call $rt.push
    (i32.load (local.get $slot))
    (i64.load offset=8 (local.get $slot))))

;; Returns the data of the value in a slot, which stays there and keeps its reference. So an
;; object is only borrowed, and valid as long as the slot has the value.
(func $rt.slot_data (param $start i32) (param $offset i32) (result i64)
  (local $index i32)
  (local.set $index (i32.add (local.get $start) (local.get $offset)))
  (if (i32.ge_u
        (local.get $index)
        (i32.load offset=4 (global.get $rt.program_stack)))
    (then (unreachable)))
  (i64.load offset=8
    (i32.add
      (i32.load (global.get $rt.program_stack))
      (i32.shl (local.get $index) (i32.const 4)))))

;; Removes the newest value and releases it.
(func $rt.drop
  (call $rt.release (call $rt.stack_pop (global.get $rt.program_stack))))

;; Removes the newest value, which must be a Bool, and returns 1 for True and 0 for False.
;; There is nothing to release, because a Bool is stored in place.
(func $rt.pop_bool (result i32)
  (local $data i64)
  (call $rt.stack_pop (global.get $rt.program_stack))
  (local.set $data)
  ;; The tag.
  (drop)
  (i32.wrap_i64 (local.get $data)))

;; Releases the slots from an offset on, except for the newest $count, which move down into
;; their place. It has three uses:
;;
;;   end of a block       $offset is where its variables start, and $count is 1 for its
;;                        result
;;   end of a function    $offset is 0, and $count is 1 for its result
;;   before a tail call   $offset is 0, and $count is the number of new arguments, and 1
;;                        more for the function if it is a value
(func $rt.release_below (param $start i32) (param $offset i32) (param $count i32)
  (local $index i32)
  (local $target i32)
  (local $kept i32)
  (local $slot i32)
  (local.set $index (i32.add (local.get $start) (local.get $offset)))
  (if (i32.gt_u
        (i32.add (local.get $index) (local.get $count))
        (i32.load offset=4 (global.get $rt.program_stack)))
    (then (unreachable)))

  ;; The addresses of the first slot to release, and of the first one to keep. They stay
  ;; valid, because $rt.release never makes the program stack grow.
  (local.set $target
    (i32.add
      (i32.load (global.get $rt.program_stack))
      (i32.shl (local.get $index) (i32.const 4))))
  (local.set $kept
    (i32.add
      (i32.load (global.get $rt.program_stack))
      (i32.shl
        (i32.sub
          (i32.load offset=4 (global.get $rt.program_stack))
          (local.get $count))
        (i32.const 4))))

  (local.set $slot (local.get $target))
  (loop $next
    (if (i32.lt_u (local.get $slot) (local.get $kept))
      (then
        (call $rt.release
          (i32.load (local.get $slot))
          (i64.load offset=8 (local.get $slot)))
        (local.set $slot (i32.add (local.get $slot) (i32.const 16)))
        (br $next))))

  ;; The two ranges can overlap, which memory.copy allows.
  (memory.copy
    (local.get $target)
    (local.get $kept)
    (i32.shl (local.get $count) (i32.const 4)))
  (i32.store offset=4
    (global.get $rt.program_stack)
    (i32.add (local.get $index) (local.get $count))))

;; Calls the function value that is right below the newest $arguments values, which are its
;; arguments. The result replaces all of them.
;;
;; It makes room for the captures itself, because the caller doesn't know how many there are.
;; The call is a tail call, so this helper needs no space on the wasm stack while the function
;; runs.
;;
;; Traps when there are too few values, or when the one below the arguments isn't a function.
;; It doesn't check that the function takes this many arguments, because the type checker
;; does.
(func $rt.call_value (param $arguments i32)
  (local $length i32)
  (local $slot i32)
  (local $function i32)
  (local $end i32)
  (local $index i32)
  (local.set $length (i32.load offset=4 (global.get $rt.program_stack)))
  (if (i32.ge_u (local.get $arguments) (local.get $length))
    (then (unreachable)))
  ;; The length without the function.
  (local.set $length (i32.sub (local.get $length) (i32.const 1)))
  (local.set $slot
    (i32.add
      (i32.load (global.get $rt.program_stack))
      (i32.shl
        (i32.sub (local.get $length) (local.get $arguments))
        (i32.const 4))))
  (if (i32.ne (i32.load (local.get $slot)) (global.get $rt.tag_function))
    (then (unreachable)))

  ;; The reference in the slot moves to $function, and the arguments move down over it. The
  ;; two ranges can overlap, which memory.copy allows.
  (local.set $function (i32.load offset=8 (local.get $slot)))
  (memory.copy
    (local.get $slot)
    (i32.add (local.get $slot) (i32.const 16))
    (i32.shl (local.get $arguments) (i32.const 4)))
  (i32.store offset=4 (global.get $rt.program_stack) (local.get $length))

  ;; Push a copy of each capture. From here on, $slot is in the object and not on the stack,
  ;; which can move now. The slots start at offset 16, which is added when loading.
  (call $rt.stack_reserve
    (global.get $rt.program_stack)
    (i32.load offset=8 (local.get $function)))
  (local.set $slot (local.get $function))
  (local.set $end
    (i32.add
      (local.get $function)
      (i32.shl (i32.load offset=8 (local.get $function)) (i32.const 4))))
  (loop $next
    (if (i32.ne (local.get $slot) (local.get $end))
      (then
        (call $rt.retain
          (i32.load offset=16 (local.get $slot))
          (i64.load offset=24 (local.get $slot)))
        (call $rt.push
          (i32.load offset=16 (local.get $slot))
          (i64.load offset=24 (local.get $slot)))
        (local.set $slot (i32.add (local.get $slot) (i32.const 16)))
        (br $next))))

  ;; Release the object only after reading everything, because this can free it. The function
  ;; that is called only uses its own copies of the captures.
  (local.set $index (i32.load offset=4 (local.get $function)))
  (call $rt.release
    (global.get $rt.tag_function)
    (i64.extend_i32_u (local.get $function)))
  (return_call_indirect $rt.functions (local.get $index)))

;; ---------------------------------------------------------------------------------------
;; Operators
;; ---------------------------------------------------------------------------------------
;;
;; Each operator takes the right operand off the program stack, then the left one, and
;; pushes the result. It pops two values before it pushes one, so the caller doesn't have to
;; reserve room for it.
;;
;; The names are those of ABinOpKind in the compiler.

;; Int operators wrap when the result doesn't fit into 64 bits. The order of the operands
;; doesn't matter for an addition and a multiplication, so these two need no local.
(func $rt.add_int
  (call $rt.push_int (i64.add (call $rt.pop_int) (call $rt.pop_int))))

(func $rt.sub_int
  (local $right i64)
  (local.set $right (call $rt.pop_int))
  (call $rt.push_int (i64.sub (call $rt.pop_int) (local.get $right))))

(func $rt.mult_int
  (call $rt.push_int (i64.mul (call $rt.pop_int) (call $rt.pop_int))))

;; Rounds towards 0. Dividing by 0 gives 0.
(func $rt.div_int
  (local $left i64)
  (local $right i64)
  (local.set $right (call $rt.pop_int))
  (local.set $left (call $rt.pop_int))
  (if (i64.eqz (local.get $right))
    (then
      (call $rt.push_int (i64.const 0))
      (return)))
  ;; i64.div_s traps for the smallest Int divided by -1, because the result doesn't fit. The
  ;; subtraction wraps to the smallest Int instead, and is the same for all other numbers.
  (if (i64.eq (local.get $right) (i64.const -1))
    (then
      (call $rt.push_int (i64.sub (i64.const 0) (local.get $left)))
      (return)))
  (call $rt.push_int (i64.div_s (local.get $left) (local.get $right))))

;; The result has the sign of the left operand. The remainder of a division by 0 is 0.
(func $rt.remainder_int
  (local $left i64)
  (local $right i64)
  (local.set $right (call $rt.pop_int))
  (local.set $left (call $rt.pop_int))
  (if (i64.eqz (local.get $right))
    (then
      (call $rt.push_int (i64.const 0))
      (return)))
  ;; Unlike i64.div_s, this doesn't trap for the smallest Int and -1. It gives 0.
  (call $rt.push_int (i64.rem_s (local.get $left) (local.get $right))))

(func $rt.lt_int
  (local $right i64)
  (local.set $right (call $rt.pop_int))
  (call $rt.push_bool (i64.lt_s (call $rt.pop_int) (local.get $right))))

(func $rt.lt_eq_int
  (local $right i64)
  (local.set $right (call $rt.pop_int))
  (call $rt.push_bool (i64.le_s (call $rt.pop_int) (local.get $right))))

(func $rt.gt_int
  (local $right i64)
  (local.set $right (call $rt.pop_int))
  (call $rt.push_bool (i64.gt_s (call $rt.pop_int) (local.get $right))))

(func $rt.gt_eq_int
  (local $right i64)
  (local.set $right (call $rt.pop_int))
  (call $rt.push_bool (i64.ge_s (call $rt.pop_int) (local.get $right))))

;; Float operators follow IEEE 754, except for a division by 0. The bits of a NaN can differ
;; between machines, so nothing may depend on them. As for Int, the order of the operands
;; doesn't matter for an addition and a multiplication.
(func $rt.add_float
  (call $rt.push_float (f64.add (call $rt.pop_float) (call $rt.pop_float))))

(func $rt.sub_float
  (local $right f64)
  (local.set $right (call $rt.pop_float))
  (call $rt.push_float (f64.sub (call $rt.pop_float) (local.get $right))))

(func $rt.mult_float
  (call $rt.push_float (f64.mul (call $rt.pop_float) (call $rt.pop_float))))

;; Dividing by 0.0 or -0.0 gives 0.0, also for infinity and NaN.
(func $rt.div_float
  (local $left f64)
  (local $right f64)
  (local.set $right (call $rt.pop_float))
  (local.set $left (call $rt.pop_float))
  ;; This is also true for -0.0.
  (if (f64.eq (local.get $right) (f64.const 0))
    (then
      (call $rt.push_float (f64.const 0))
      (return)))
  (call $rt.push_float (f64.div (local.get $left) (local.get $right))))

;; Comparing with NaN gives False.
(func $rt.lt_float
  (local $right f64)
  (local.set $right (call $rt.pop_float))
  (call $rt.push_bool (f64.lt (call $rt.pop_float) (local.get $right))))

(func $rt.lt_eq_float
  (local $right f64)
  (local.set $right (call $rt.pop_float))
  (call $rt.push_bool (f64.le (call $rt.pop_float) (local.get $right))))

(func $rt.gt_float
  (local $right f64)
  (local.set $right (call $rt.pop_float))
  (call $rt.push_bool (f64.gt (call $rt.pop_float) (local.get $right))))

(func $rt.gt_eq_float
  (local $right f64)
  (local.set $right (call $rt.pop_float))
  (call $rt.push_bool (f64.ge (call $rt.pop_float) (local.get $right))))

(func $rt.eq
  (call $rt.push_bool (call $rt.pop_equal)))

(func $rt.not_eq
  (call $rt.push_bool (i32.eqz (call $rt.pop_equal))))

;; Removes the two newest values, and returns 1 if they are equal and 0 otherwise.
(func $rt.pop_equal (result i32)
  (local $left_tag i32)
  (local $left i64)
  (local $right_tag i32)
  (local $right i64)
  (local $is_equal i32)
  (call $rt.stack_pop (global.get $rt.program_stack))
  (local.set $right)
  (local.set $right_tag)
  (call $rt.stack_pop (global.get $rt.program_stack))
  (local.set $left)
  (local.set $left_tag)
  (local.set $is_equal
    (call $rt.equal_values
      (local.get $left_tag)
      (local.get $left)
      (local.get $right_tag)
      (local.get $right)))
  ;; Only after comparing, because this can free them.
  (call $rt.release (local.get $left_tag) (local.get $left))
  (call $rt.release (local.get $right_tag) (local.get $right))
  (local.get $is_equal))

;; Returns 1 if two values are equal, and 0 otherwise. It changes no reference counts, so
;; the caller must hold a reference to each value. That keeps everything in them alive.
;;
;; Recursion could overflow the wasm stack when values are nested deeply. So the parts that
;; are still to be compared are on the work stack of $rt.release instead, which is empty
;; before and after. Only pairs of lists, tuples and records are pushed. All other values
;; are compared right away.
;;
;; A pair is one item of the stack, but not a Gleam value: the tag that both objects have,
;; and as data the address of the left one in the lower 4 bytes and of the right one in the
;; upper 4 bytes. It doesn't count as a reference to them.
;;
;; The order is the same as for freeing an object, and keeps the stack small for the same
;; reasons. See "Reference counting".
(func $rt.equal_values
  (param $left_tag i32) (param $left i64) (param $right_tag i32) (param $right i64)
  (result i32)
  (local $tag i32)
  (local $pair i64)
  (if (i32.eqz
        (call $rt.equal_or_push
          (local.get $left_tag)
          (local.get $left)
          (local.get $right_tag)
          (local.get $right)))
    (then (return (i32.const 0))))

  (loop $next
    ;; Everything was compared, and nothing was different.
    (if (i32.eqz (i32.load offset=4 (global.get $rt.work_stack)))
      (then (return (i32.const 1))))
    (call $rt.stack_pop (global.get $rt.work_stack))
    (local.set $pair)
    (local.set $tag)
    (br_if $next
      (call $rt.equal_content
        (local.get $tag)
        (i32.wrap_i64 (local.get $pair))
        (i32.wrap_i64 (i64.shr_u (local.get $pair) (i64.const 32))))))

  ;; Remove the pairs that are left, by setting the length to 0. $rt.release would take them
  ;; for values.
  (i32.store offset=4 (global.get $rt.work_stack) (i32.const 0))
  (i32.const 0))

;; Compares two values without looking into lists, tuples and records. Returns 0 if they are
;; different. Otherwise returns 1: they are equal, or that isn't known yet and the pair is
;; now on the work stack.
;;
;; Traps when the tags are different, because the type checker gives both operands the same
;; type, and when there is no such tag.
(func $rt.equal_or_push
  (param $left_tag i32) (param $left i64) (param $right_tag i32) (param $right i64)
  (result i32)
  (if (i32.ne (local.get $left_tag) (local.get $right_tag))
    (then (unreachable)))
  (if (i32.gt_u (local.get $left_tag) (global.get $rt.tag_function))
    (then (unreachable)))

  ;; Before comparing the bits: 0.0 and -0.0 are equal, and NaN isn't equal to itself.
  (if (i32.eq (local.get $left_tag) (global.get $rt.tag_float))
    (then
      (return
        (f64.eq
          (f64.reinterpret_i64 (local.get $left))
          (f64.reinterpret_i64 (local.get $right))))))
  ;; The same value in place, two empty lists, or the same object. An object is equal to
  ;; itself, also if it holds NaN, so its content doesn't have to be read.
  (if (i64.eq (local.get $left) (local.get $right))
    (then (return (i32.const 1))))
  ;; From here on, the data is different. For values in place, that decides it.
  (if (i32.lt_u (local.get $left_tag) (global.get $rt.tag_string))
    (then (return (i32.const 0))))
  (if (i32.eq (local.get $left_tag) (global.get $rt.tag_function))
    (then
      (return
        (call $rt.equal_functions
          (i32.wrap_i64 (local.get $left))
          (i32.wrap_i64 (local.get $right))))))
  (if (i32.eq (local.get $left_tag) (global.get $rt.tag_string))
    (then
      (return
        (call $rt.equal_strings
          (i32.wrap_i64 (local.get $left))
          (i32.wrap_i64 (local.get $right))))))
  (if (i32.eq (local.get $left_tag) (global.get $rt.tag_bit_array))
    (then
      (return
        (call $rt.equal_bit_arrays
          (i32.wrap_i64 (local.get $left))
          (i32.wrap_i64 (local.get $right))))))
  ;; Only one of two lists is empty.
  (if (i32.or (i64.eqz (local.get $left)) (i64.eqz (local.get $right)))
    (then (return (i32.const 0))))
  ;; Two objects that hold other values. They can be equal although their addresses are
  ;; different, even for the same variant without fields, which each module creates itself.
  (call $rt.stack_push
    (global.get $rt.work_stack)
    (local.get $left_tag)
    (i64.or
      (local.get $left)
      (i64.shl (local.get $right) (i64.const 32))))
  (i32.const 1))

;; Calls $rt.equal_or_push for the parts of two lists, tuples or records, which must have
;; this tag. Returns 0 as soon as one of them is different, and 1 otherwise.
(func $rt.equal_content
  (param $tag i32) (param $left i32) (param $right i32) (result i32)
  (local $count i32)
  (local $left_slot i32)
  (local $right_slot i32)
  (if (i32.eq (local.get $tag) (global.get $rt.tag_list))
    (then
      ;; First the next cells, whose addresses have only 4 bytes, and then the elements.
      (if (i32.eqz
            (call $rt.equal_or_push
              (global.get $rt.tag_list)
              (i64.load32_u offset=4 (local.get $left))
              (global.get $rt.tag_list)
              (i64.load32_u offset=4 (local.get $right))))
        (then (return (i32.const 0))))
      (return
        (call $rt.equal_or_push
          (i32.load offset=8 (local.get $left))
          (i64.load offset=16 (local.get $left))
          (i32.load offset=8 (local.get $right))
          (i64.load offset=16 (local.get $right))))))

  ;; The variants. All tuples have the same one. The addresses of their descriptions aren't
  ;; compared, because the same one can be at another address in each module.
  (if (i32.ne
        (i32.load offset=4 (local.get $left))
        (i32.load offset=4 (local.get $right)))
    (then (return (i32.const 0))))
  ;; The same variant always has the same number of fields. Anything else is a bug in the
  ;; compiler, and would read outside of an object.
  (local.set $count (i32.load offset=8 (local.get $left)))
  (if (i32.ne (local.get $count) (i32.load offset=8 (local.get $right)))
    (then (unreachable)))

  ;; The fields, from the last to the first. As in $rt.push_content, the last slot is at
  ;; object + number * 16, and going back from the first one leads to the object.
  (local.set $left_slot
    (i32.add (local.get $left) (i32.shl (local.get $count) (i32.const 4))))
  (local.set $right_slot
    (i32.add (local.get $right) (i32.shl (local.get $count) (i32.const 4))))
  (loop $next
    (if (i32.eq (local.get $left_slot) (local.get $left))
      (then (return (i32.const 1))))
    (if (call $rt.equal_or_push
          (i32.load (local.get $left_slot))
          (i64.load offset=8 (local.get $left_slot))
          (i32.load (local.get $right_slot))
          (i64.load offset=8 (local.get $right_slot)))
      (then
        (local.set $left_slot (i32.sub (local.get $left_slot) (i32.const 16)))
        (local.set $right_slot (i32.sub (local.get $right_slot) (i32.const 16)))
        (br $next))))
  (i32.const 0))

;; Returns 1 if two Function objects are equal, and 0 otherwise. They must have different
;; addresses, because an object is always equal to itself.
;;
;; Named functions are equal if they have the same name. Each module that uses one as a value
;; has an object of its own for it, and also its own entry in the table. So neither the
;; addresses nor the table indices can tell. An anonymous function has no name, and is only
;; equal to itself.
(func $rt.equal_functions (param $left i32) (param $right i32) (result i32)
  (local $left_description i32)
  (local.set $left_description (i32.load offset=12 (local.get $left)))
  ;; The length of the name. If only the right one is anonymous, the lengths are different.
  (if (i32.eqz (i32.load offset=4 (local.get $left_description)))
    (then (return (i32.const 0))))
  ;; A description has the layout of a String, except for the count, which isn't compared.
  (call $rt.equal_strings
    (local.get $left_description)
    (i32.load offset=12 (local.get $right))))

;; Returns 1 if two BitArray objects have the same bits, and 0 otherwise. The unused bits of
;; the last byte are always 0, so whole bytes can be compared.
(func $rt.equal_bit_arrays (param $left i32) (param $right i32) (result i32)
  (local $bits i32)
  (local.set $bits (i32.load offset=4 (local.get $left)))
  (if (i32.ne (local.get $bits) (i32.load offset=4 (local.get $right)))
    (then (return (i32.const 0))))
  (call $rt.equal_bytes
    (i32.add (local.get $left) (i32.const 8))
    (i32.add (local.get $right) (i32.const 8))
    ;; The number of bytes: bits / 8, and 1 more for a rest. Adding 7 before dividing could
    ;; overflow.
    (i32.add
      (i32.shr_u (local.get $bits) (i32.const 3))
      (i32.ne (i32.and (local.get $bits) (i32.const 7)) (i32.const 0)))))

;; Returns 1 if two String objects have the same text, and 0 otherwise. Equal texts have the
;; same bytes, because characters that only look the same are different in Gleam.
(func $rt.equal_strings (param $left i32) (param $right i32) (result i32)
  (local $length i32)
  (local.set $length (i32.load offset=4 (local.get $left)))
  (if (i32.ne (local.get $length) (i32.load offset=4 (local.get $right)))
    (then (return (i32.const 0))))
  (call $rt.equal_bytes
    (i32.add (local.get $left) (i32.const 8))
    (i32.add (local.get $right) (i32.const 8))
    (local.get $length)))

;; Returns 1 if the $length bytes at two addresses are the same, and 0 otherwise.
(func $rt.equal_bytes
  (param $left i32) (param $right i32) (param $length i32) (result i32)
  (local $end i32)
  (local.set $end (i32.add (local.get $left) (local.get $length)))
  (loop $next
    (if (i32.eq (local.get $left) (local.get $end))
      (then (return (i32.const 1))))
    (if (i32.eq
          (i32.load8_u (local.get $left))
          (i32.load8_u (local.get $right)))
      (then
        (local.set $left (i32.add (local.get $left) (i32.const 1)))
        (local.set $right (i32.add (local.get $right) (i32.const 1)))
        (br $next))))
  (i32.const 0))

;; Joins two Strings. It always copies both texts to a new object, also when one of them is
;; empty.
(func $rt.concatenate
  (local $left i32)
  (local $left_length i32)
  (local $right i32)
  (local $right_length i32)
  (local $result i32)
  (local.set $right (call $rt.pop_string))
  (local.set $left (call $rt.pop_string))
  (local.set $left_length (i32.load offset=4 (local.get $left)))
  (local.set $right_length (i32.load offset=4 (local.get $right)))
  ;; Each length is at most 0x7fffffec, the limit of $rt.create_string. So the sum is at most
  ;; 0xffffffd8 and can't wrap, and $rt.create_string traps if it is above the limit.
  (local.set $result
    (call $rt.create_string
      (i32.add (local.get $left_length) (local.get $right_length))))
  (memory.copy
    (i32.add (local.get $result) (i32.const 8))
    (i32.add (local.get $left) (i32.const 8))
    (local.get $left_length))
  (memory.copy
    (i32.add
      (i32.add (local.get $result) (i32.const 8))
      (local.get $left_length))
    (i32.add (local.get $right) (i32.const 8))
    (local.get $right_length))
  ;; Only after copying, because this can free them.
  (call $rt.release_string (local.get $left))
  (call $rt.release_string (local.get $right))
  (call $rt.push_string (local.get $result)))

;; Removes the newest value, which must be an Int, and returns it. Like in $rt.pop_bool, the
;; tag isn't checked, and there is nothing to release.
(func $rt.pop_int (result i64)
  (local $data i64)
  (call $rt.stack_pop (global.get $rt.program_stack))
  (local.set $data)
  ;; The tag.
  (drop)
  (local.get $data))

;; Pushes an Int. Like $rt.push, it doesn't check that there is room.
(func $rt.push_int (param $number i64)
  (call $rt.push (global.get $rt.tag_int) (local.get $number)))

;; Removes the newest value, which must be a Float, and returns its number. The tag isn't
;; checked.
(func $rt.pop_float (result f64)
  (f64.reinterpret_i64 (call $rt.pop_int)))

;; Pushes a Float. Like $rt.push, it doesn't check that there is room.
(func $rt.push_float (param $number f64)
  (call $rt.push
    (global.get $rt.tag_float)
    (i64.reinterpret_f64 (local.get $number))))

;; Removes the newest value, which must be a String, and returns the address of its object.
;; The tag isn't checked. The reference moves to the caller, who has to release it.
(func $rt.pop_string (result i32)
  (local $data i64)
  (call $rt.stack_pop (global.get $rt.program_stack))
  (local.set $data)
  ;; The tag.
  (drop)
  (i32.wrap_i64 (local.get $data)))

;; Pushes a String object without retaining it, so the reference of the caller moves to the
;; stack. It doesn't check that there is room.
(func $rt.push_string (param $string i32)
  (call $rt.push
    (global.get $rt.tag_string)
    (i64.extend_i32_u (local.get $string))))

;; Removes a reference to a String object, and frees it if that was the last one.
(func $rt.release_string (param $string i32)
  (call $rt.release
    (global.get $rt.tag_string)
    (i64.extend_i32_u (local.get $string))))

;; Pushes a Bool, from 1 for True and 0 for False. It doesn't check that there is room.
(func $rt.push_bool (param $value i32)
  (call $rt.push (global.get $rt.tag_bool) (i64.extend_i32_u (local.get $value))))

;; ---------------------------------------------------------------------------------------
;; String prefixes
;; ---------------------------------------------------------------------------------------
;;
;; For patterns such as "Hello, " <> name. Each helper takes the String off the program
;; stack and pushes a result, so the caller doesn't have to reserve room for it.
;;
;; Lengths count bytes. This is right for every prefix, because it ends where a character
;; ends. So what follows it in a String is valid UTF-8 too.

;; Replaces the newest value, a String, with a Bool: whether it starts with the text of the
;; String object $prefix.
;;
;; The prefix is a literal of the module, whose own reference keeps it alive. So it is only
;; read here, and neither pushed, retained nor released.
(func $rt.string_starts_with (param $prefix i32)
  (local $string i32)
  (local $length i32)
  (local $result i32)
  (local.set $string (call $rt.pop_string))
  (local.set $length (i32.load offset=4 (local.get $prefix)))
  ;; A string that is shorter than the prefix can't start with it. $result stays 0 then.
  (if (i32.ge_u (i32.load offset=4 (local.get $string)) (local.get $length))
    (then
      (local.set $result
        (call $rt.equal_bytes
          (i32.add (local.get $string) (i32.const 8))
          (i32.add (local.get $prefix) (i32.const 8))
          (local.get $length)))))
  ;; Only after comparing, because this can free it.
  (call $rt.release_string (local.get $string))
  (call $rt.push_bool (local.get $result)))

;; Replaces the newest value, a String, with a new String that has everything after its first
;; $length bytes.
;;
;; This is only for a String that starts with a prefix of this length, which isn't checked
;; again. If it were shorter, the length of the rest would wrap to a number that is too large
;; for $rt.create_string, which traps. Only a bug in the compiler can cause that.
(func $rt.string_after_prefix (param $length i32)
  (local $string i32)
  (local $rest_length i32)
  (local $result i32)
  (local.set $string (call $rt.pop_string))
  (local.set $rest_length
    (i32.sub (i32.load offset=4 (local.get $string)) (local.get $length)))
  (local.set $result (call $rt.create_string (local.get $rest_length)))
  (memory.copy
    (i32.add (local.get $result) (i32.const 8))
    (i32.add
      (i32.add (local.get $string) (i32.const 8))
      (local.get $length))
    (local.get $rest_length))
  ;; Only after copying, because this can free it.
  (call $rt.release_string (local.get $string))
  (call $rt.push_string (local.get $result)))

;; ---------------------------------------------------------------------------------------
;; Lists, tuples and records
;; ---------------------------------------------------------------------------------------
;;
;; These helpers create the objects of these types, and read parts of them. They take their
;; operands off the program stack and push one result. Tuples and records are the same kind of
;; object, a composite, so they share the helpers.
;;
;; Creating moves the values into the new object, so no count changes. The object has a count
;; of 1, for its slot on the stack.
;;
;; Reading copies a part out of an object and releases the object. When the object is in a
;; variable, the slot on the stack is only a copy, and the variable keeps its own reference.
;; Otherwise it can be the last reference, and the object is freed with all its other parts.
;;
;; Like $rt.push, they don't check that there is room for the result. It fits, because each
;; one takes at least one value. Only creating a composite without fields, such as #(), takes
;; none. As for a call without arguments, the function has to reserve the slot for it.
;;
;; The compiler only reads a part after checking that it exists. So everything else is a bug
;; in the compiler, and traps.

;; Creates a list from $count elements and the list after them, its tail. The tail is the
;; newest value, and the last element is right below it. With a $count of 0, the result is the
;; tail.
(func $rt.create_list (param $count i32)
  (local $list i32)
  (local $cell i32)
  (local $tag i32)
  (local $data i64)
  ;; The reference to the tail moves into the last new cell.
  (local.set $list (call $rt.pop_object (global.get $rt.tag_list)))
  ;; From the last to the first element, each one gets a cell in front of the list so far.
  (loop $next
    (if (local.get $count)
      (then
        (call $rt.stack_pop (global.get $rt.program_stack))
        (local.set $data)
        (local.set $tag)
        (local.set $cell (call $rt.alloc (i32.const 24)))
        (i32.store (local.get $cell) (i32.const 1))
        (i32.store offset=4 (local.get $cell) (local.get $list))
        ;; As 64 bits, the tag also sets the 4 bytes after it to 0.
        (i64.store offset=8 (local.get $cell) (i64.extend_i32_u (local.get $tag)))
        (i64.store offset=16 (local.get $cell) (local.get $data))
        (local.set $list (local.get $cell))
        (local.set $count (i32.sub (local.get $count) (i32.const 1)))
        (br $next))))
  (call $rt.push (global.get $rt.tag_list) (i64.extend_i32_u (local.get $list))))

;; Replaces the newest value, a list, with a Bool: whether it is empty.
(func $rt.list_is_empty
  (local $list i32)
  (local.set $list (call $rt.pop_object (global.get $rt.tag_list)))
  (call $rt.release (global.get $rt.tag_list) (i64.extend_i32_u (local.get $list)))
  ;; This only looks at the address, so the list can be freed already.
  (call $rt.push_bool (i32.eqz (local.get $list))))

;; Replaces the newest value, a list, with its first element. Traps when the list is empty.
(func $rt.list_first
  (local $list i32)
  (local.set $list (call $rt.pop_object (global.get $rt.tag_list)))
  (if (i32.eqz (local.get $list))
    (then (unreachable)))
  (call $rt.replace_with_part
    (global.get $rt.tag_list)
    (local.get $list)
    (i32.load offset=8 (local.get $list))
    (i64.load offset=16 (local.get $list))))

;; Replaces the newest value, a list, with the list after its first element. Traps when the
;; list is empty.
(func $rt.list_rest
  (local $list i32)
  (local.set $list (call $rt.pop_object (global.get $rt.tag_list)))
  (if (i32.eqz (local.get $list))
    (then (unreachable)))
  (call $rt.replace_with_part
    (global.get $rt.tag_list)
    (local.get $list)
    (global.get $rt.tag_list)
    ;; The address of the next cell has only 4 bytes.
    (i64.load32_u offset=4 (local.get $list))))

;; Creates a tuple or a record from the newest $count values, its fields. The last field is the
;; newest value. $description is the address of the description of the variant, which description.rs
;; explains. For a tuple, $variant and $description are 0.
;;
;; It also creates functions, because their objects have the same layout. The values are then
;; the captures, $variant is the table index, and $description is the address of the description of the function.
(func $rt.create_composite
  (param $tag i32) (param $variant i32) (param $count i32) (param $description i32)
  (local $length i32)
  (local $object i32)
  (local.set $length (i32.load offset=4 (global.get $rt.program_stack)))
  (if (i32.gt_u (local.get $count) (local.get $length))
    (then (unreachable)))
  ;; The size can't wrap. A stack has at most 0x7ffffff items, so $count isn't greater either,
  ;; and the size is at most 0x80000000. $rt.alloc traps on that.
  (local.set $object
    (call $rt.alloc
      (i32.add
        (i32.shl (local.get $count) (i32.const 4))
        (i32.const 16))))
  (i32.store (local.get $object) (i32.const 1))
  (i32.store offset=4 (local.get $object) (local.get $variant))
  (i32.store offset=8 (local.get $object) (local.get $count))
  (i32.store offset=12 (local.get $object) (local.get $description))
  ;; Slots are the same on the stack and in the object, and the fields are already in order. So
  ;; they are all moved at once, and then taken off the stack.
  (local.set $length (i32.sub (local.get $length) (local.get $count)))
  (memory.copy
    (i32.add (local.get $object) (i32.const 16))
    (i32.add
      (i32.load (global.get $rt.program_stack))
      (i32.shl (local.get $length) (i32.const 4)))
    (i32.shl (local.get $count) (i32.const 4)))
  (i32.store offset=4 (global.get $rt.program_stack) (local.get $length))
  (call $rt.push (local.get $tag) (i64.extend_i32_u (local.get $object))))

;; Replaces the newest value, a tuple or a record as $tag says, with one of its fields. Traps
;; when it doesn't have that many fields.
(func $rt.get_field (param $tag i32) (param $index i32)
  (local $object i32)
  (local $slot i32)
  (local.set $object (call $rt.pop_object (local.get $tag)))
  (if (i32.ge_u
        (local.get $index)
        (i32.load offset=8 (local.get $object)))
    (then (unreachable)))
  ;; The slots start at offset 16, which is added when loading.
  (local.set $slot
    (i32.add
      (local.get $object)
      (i32.shl (local.get $index) (i32.const 4))))
  (call $rt.replace_with_part
    (local.get $tag)
    (local.get $object)
    (i32.load offset=16 (local.get $slot))
    (i64.load offset=24 (local.get $slot))))

;; Replaces the newest value, a record, with a Bool: whether it is of the variant with this
;; index. Variants without fields are records too.
(func $rt.is_variant (param $variant i32)
  (local $record i32)
  (local $result i32)
  (local.set $record (call $rt.pop_object (global.get $rt.tag_record)))
  (local.set $result
    (i32.eq (i32.load offset=4 (local.get $record)) (local.get $variant)))
  ;; Only after reading the index, because this can free the record.
  (call $rt.release (global.get $rt.tag_record) (i64.extend_i32_u (local.get $record)))
  (call $rt.push_bool (local.get $result)))

;; Removes the newest value, which must have the tag $expected, and returns the address of its
;; object, or 0 for the empty list. Any other tag traps. The reference moves to the caller.
(func $rt.pop_object (param $expected i32) (result i32)
  (local $tag i32)
  (local $data i64)
  (call $rt.stack_pop (global.get $rt.program_stack))
  (local.set $data)
  (local.set $tag)
  (if (i32.ne (local.get $tag) (local.get $expected))
    (then (unreachable)))
  (i32.wrap_i64 (local.get $data)))

;; Finishes reading a part of an object that was taken off the program stack: pushes a copy of
;; the part and releases the object. The caller has already loaded the tag and the data of the
;; part.
(func $rt.replace_with_part
  (param $object_tag i32) (param $object i32) (param $tag i32) (param $data i64)
  ;; The part must be retained first. If this is the last reference to the object, releasing it
  ;; also releases its parts, and would free this one.
  (call $rt.retain (local.get $tag) (local.get $data))
  (call $rt.release
    (local.get $object_tag)
    (i64.extend_i32_u (local.get $object)))
  (call $rt.push (local.get $tag) (local.get $data)))

;; ---------------------------------------------------------------------------------------
;; Bit arrays
;; ---------------------------------------------------------------------------------------
;;
;; A bit array expression turns each of its segments into a bit array of its own, and then
;; joins them. Each $rt.*_segment helper takes the value of a segment off the program stack,
;; after its size in bits if it has one, and pushes the bit array. So the caller doesn't have to
;; reserve room for it.

;; Returns a new BitArray object with this many bits, which are all 0, and a count of 1. Traps
;; when the length doesn't fit into 32 bits. As an unsigned number, a negative one doesn't
;; either.
(func $rt.create_bit_array (param $bits i64) (result i32)
  (local $object i32)
  (local $bytes i32)
  (if (i64.gt_u (local.get $bits) (i64.const 0xffffffff))
    (then (unreachable)))
  (local.set $bytes (call $rt.byte_count (local.get $bits)))
  (local.set $object
    (call $rt.alloc (i32.add (local.get $bytes) (i32.const 8))))
  (i32.store (local.get $object) (i32.const 1))
  (i64.store32 offset=4 (local.get $object) (local.get $bits))
  (memory.fill
    (i32.add (local.get $object) (i32.const 8))
    (i32.const 0)
    (local.get $bytes))
  (local.get $object))

;; The number of bytes for this many bits, at most 0xffffffff.
(func $rt.byte_count (param $bits i64) (result i32)
  (i32.wrap_i64
    (i64.shr_u (i64.add (local.get $bits) (i64.const 7)) (i64.const 3))))

;; Pushes a BitArray object without retaining it. It doesn't check that there is room.
(func $rt.push_bit_array (param $object i32)
  (call $rt.push
    (global.get $rt.tag_bit_array)
    (i64.extend_i32_u (local.get $object))))

;; Writes the lowest $size bits of a number to an address, with the highest byte first, or the
;; lowest one if $is_little is 1. A size above 64 repeats the sign.
;;
;; When the size isn't a multiple of 8, the last byte in memory has the lowest bits of what it
;; stands for, moved up so that its unused bits are 0. With the lowest byte first, that is the
;; highest part of the number.
(func $rt.write_int
  (param $address i32) (param $number i64) (param $size i64) (param $is_little i32)
  (local $last i32)
  (local $end i32)
  (local $step i32)
  (local $shift i64)
  (if (i64.eqz (local.get $size))
    (then (return)))
  (local.set $last
    (i32.add
      (local.get $address)
      (i32.sub (call $rt.byte_count (local.get $size)) (i32.const 1))))
  ;; Always from the lowest to the highest byte of the number.
  (if (local.get $is_little)
    (then
      (local.set $end (local.get $last))
      (local.set $step (i32.const 1)))
    (else
      (local.set $end (local.get $address))
      (local.set $address (local.get $last))
      (local.set $step (i32.const -1))))
  (loop $next
    ;; The number of unused bits in this byte.
    (local.set $shift
      (select
        (i64.and (i64.sub (i64.const 0) (local.get $size)) (i64.const 7))
        (i64.const 0)
        (i32.eq (local.get $address) (local.get $last))))
    (i64.store8
      (local.get $address)
      (i64.shl (local.get $number) (local.get $shift)))
    (if (i32.ne (local.get $address) (local.get $end))
      (then
        (local.set $number
          (i64.shr_s
            (local.get $number)
            (i64.sub (i64.const 8) (local.get $shift))))
        (local.set $address (i32.add (local.get $address) (local.get $step)))
        (br $next)))))

;; An Int. A size below 0 gives no bits, as on the other targets.
(func $rt.int_segment (param $is_little i32)
  (local $size i64)
  (local $number i64)
  (local $object i32)
  (local.set $size (call $rt.pop_int))
  (local.set $number (call $rt.pop_int))
  (if (i64.lt_s (local.get $size) (i64.const 0))
    (then (local.set $size (i64.const 0))))
  (local.set $object (call $rt.create_bit_array (local.get $size)))
  (call $rt.write_int
    (i32.add (local.get $object) (i32.const 8))
    (local.get $number)
    (local.get $size)
    (local.get $is_little))
  (call $rt.push_bit_array (local.get $object)))

;; A Float. Traps when the size isn't 16, 32 or 64. Its bits are written as those of an Int.
(func $rt.float_segment (param $is_little i32)
  (local $size i64)
  (local $number f64)
  (local $bits i64)
  (local.set $size (call $rt.pop_int))
  (local.set $number (call $rt.pop_float))
  (if (i64.eq (local.get $size) (i64.const 64))
    (then (local.set $bits (i64.reinterpret_f64 (local.get $number))))
    (else
      (if (i64.eq (local.get $size) (i64.const 32))
        (then
          (local.set $bits
            (i64.extend_i32_u
              (i32.reinterpret_f32 (f32.demote_f64 (local.get $number))))))
        (else
          (if (i64.ne (local.get $size) (i64.const 16))
            (then (unreachable)))
          (local.set $bits (call $rt.half_float (local.get $number)))))))
  ;; The sign of a NaN can differ between machines, so it is always written as 0.
  (if (f64.ne (local.get $number) (local.get $number))
    (then
      (local.set $bits
        (i64.and
          (local.get $bits)
          (i64.shr_u (i64.const -1) (i64.sub (i64.const 65) (local.get $size)))))))
  (call $rt.push_int (local.get $bits))
  (call $rt.push_int (local.get $size))
  (call $rt.int_segment (local.get $is_little)))

;; Returns the bits of the nearest 16-bit float: 1 bit for the sign, 5 for the exponent and 10
;; for the fraction. Of two that are equally near, it is the one with an even fraction, as for 32
;; bits.
(func $rt.half_float (param $number f64) (result i64)
  (local $sign i64)
  (local $exponent i64)
  (local.set $sign
    (i64.and
      (i64.shr_u (i64.reinterpret_f64 (local.get $number)) (i64.const 48))
      (i64.const 0x8000)))
  (local.set $number (f64.abs (local.get $number)))
  (if (f64.ne (local.get $number) (local.get $number))
    (then (return (i64.or (local.get $sign) (i64.const 0x7e00)))))
  ;; The largest number is 65504, and the next one would be 65536. From the middle on, it is
  ;; infinity.
  (if (f64.ge (local.get $number) (f64.const 65520))
    (then (return (i64.or (local.get $sign) (i64.const 0x7c00)))))
  ;; The number is at least 2 ^ exponent, or below 2 ^ -14, which all have the exponent -14.
  (local.set $exponent
    (i64.sub
      (i64.shr_u (i64.reinterpret_f64 (local.get $number)) (i64.const 52))
      (i64.const 1023)))
  (if (i64.lt_s (local.get $exponent) (i64.const -14))
    (then (local.set $exponent (i64.const -14))))
  ;; number * 2 ^ (10 - exponent), rounded, is the fraction, and 1024 more from 2 ^ -14 on. These
  ;; 1024 raise the exponent by 1, and so does a fraction that was rounded up to 1024.
  (i64.or
    (local.get $sign)
    (i64.add
      (i64.shl
        (i64.add (local.get $exponent) (i64.const 14))
        (i64.const 10))
      (i64.trunc_f64_u
        (f64.nearest
          (f64.mul
            (local.get $number)
            (f64.reinterpret_i64
              (i64.shl
                (i64.sub (i64.const 1033) (local.get $exponent))
                (i64.const 52)))))))))

;; The first bits of a bit array. Traps when it has fewer bits than the size, or when that is
;; negative. Without a size, the bit array itself is the segment, and this isn't called.
(func $rt.bits_segment
  (local $size i64)
  (local.set $size (call $rt.pop_int))
  (call $rt.push_first_bits
    (call $rt.pop_object (global.get $rt.tag_bit_array))
    (local.get $size)))

;; Pushes a new bit array with the first $size bits of a BitArray object, and releases that.
(func $rt.push_first_bits (param $source i32) (param $size i64)
  (local $object i32)
  (local $bytes i32)
  (local $last i32)
  (if (i64.gt_u
        (local.get $size)
        (i64.load32_u offset=4 (local.get $source)))
    (then (unreachable)))
  (local.set $object (call $rt.create_bit_array (local.get $size)))
  (local.set $bytes (call $rt.byte_count (local.get $size)))
  (memory.copy
    (i32.add (local.get $object) (i32.const 8))
    (i32.add (local.get $source) (i32.const 8))
    (local.get $bytes))
  ;; The unused bits of the last byte must be 0.
  (if (i64.ne (i64.and (local.get $size) (i64.const 7)) (i64.const 0))
    (then
      (local.set $last
        (i32.add (local.get $object) (i32.add (local.get $bytes) (i32.const 7))))
      (i32.store8
        (local.get $last)
        (i32.and
          (i32.load8_u (local.get $last))
          (i32.shl
            (i32.const 0xff)
            (i32.and
              (i32.sub (i32.const 0) (i32.wrap_i64 (local.get $size)))
              (i32.const 7)))))))
  ;; Only after copying, because this can free it.
  (call $rt.release
    (global.get $rt.tag_bit_array)
    (i64.extend_i32_u (local.get $source)))
  (call $rt.push_bit_array (local.get $object)))

;; A String in UTF-8, which are its bytes as they are.
(func $rt.utf8_segment
  (local $string i32)
  (local $length i32)
  (local $object i32)
  (local.set $string (call $rt.pop_string))
  (local.set $length (i32.load offset=4 (local.get $string)))
  (local.set $object
    (call $rt.create_bit_array
      (i64.shl (i64.extend_i32_u (local.get $length)) (i64.const 3))))
  (memory.copy
    (i32.add (local.get $object) (i32.const 8))
    (i32.add (local.get $string) (i32.const 8))
    (local.get $length))
  (call $rt.release_string (local.get $string))
  (call $rt.push_bit_array (local.get $object)))

;; A String in UTF-16 or UTF-32, as $unit says, which is the size of a unit in bits.
(func $rt.utf_segment (param $unit i64) (param $is_little i32)
  (local $string i32)
  (local $source i32)
  (local $end i32)
  (local $object i32)
  (local $size i64)
  (local $byte i32)
  (local $character i32)
  (local.set $string (call $rt.pop_string))
  (local.set $source (i32.add (local.get $string) (i32.const 8)))
  (local.set $end
    (i32.add (local.get $source) (i32.load offset=4 (local.get $string))))
  ;; No character has more units than bytes. What is left over is cut off at the end.
  (local.set $object
    (call $rt.create_bit_array
      (i64.mul (i64.load32_u offset=4 (local.get $string)) (local.get $unit))))
  (loop $next
    (if (i32.lt_u (local.get $source) (local.get $end))
      (then
        (local.set $byte (i32.load8_u (local.get $source)))
        (local.set $source (i32.add (local.get $source) (i32.const 1)))
        ;; The first byte of a character starts with as many ones as the character has bytes,
        ;; or with a 0 if it is the only one. All others start with 10, and have 6 more bits.
        (local.set $character
          (if (result i32)
            (i32.eq (i32.and (local.get $byte) (i32.const 0xc0)) (i32.const 0x80))
            (then
              (i32.or
                (i32.shl (local.get $character) (i32.const 6))
                (i32.and (local.get $byte) (i32.const 0x3f))))
            (else
              (i32.and
                (local.get $byte)
                (i32.shr_u
                  (i32.const 0x7f)
                  (i32.clz
                    (i32.shl
                      (i32.xor (local.get $byte) (i32.const 0xff))
                      (i32.const 24))))))))
        ;; Go on while the next byte belongs to the same character.
        (if (i32.lt_u (local.get $source) (local.get $end))
          (then
            (br_if $next
              (i32.eq
                (i32.and (i32.load8_u (local.get $source)) (i32.const 0xc0))
                (i32.const 0x80)))))
        ;; UTF-16 has two units for a character from 0x10000 on: 0xd800 and the upper 10 bits
        ;; of what is above 0x10000, then 0xdc00 and the lower 10 bits.
        (if (i32.and
              (i64.eq (local.get $unit) (i64.const 16))
              (i32.ge_u (local.get $character) (i32.const 0x10000)))
          (then
            (call $rt.write_unit
              (local.get $object)
              (local.get $size)
              (i32.add
                (i32.shr_u (local.get $character) (i32.const 10))
                (i32.const 0xd7c0))
              (local.get $unit)
              (local.get $is_little))
            (local.set $size (i64.add (local.get $size) (local.get $unit)))
            (local.set $character
              (i32.or
                (i32.and (local.get $character) (i32.const 0x3ff))
                (i32.const 0xdc00)))))
        (call $rt.write_unit
          (local.get $object)
          (local.get $size)
          (local.get $character)
          (local.get $unit)
          (local.get $is_little))
        (local.set $size (i64.add (local.get $size) (local.get $unit)))
        (br $next))))
  (call $rt.release_string (local.get $string))
  (call $rt.push_first_bits (local.get $object) (local.get $size)))

;; Writes a unit of $rt.utf_segment into a BitArray object, after the first $offset bits.
(func $rt.write_unit
  (param $object i32) (param $offset i64) (param $number i32) (param $unit i64)
  (param $is_little i32)
  (call $rt.write_int
    (i32.add
      (i32.add (local.get $object) (i32.const 8))
      (call $rt.byte_count (local.get $offset)))
    (i64.extend_i32_u (local.get $number))
    (local.get $unit)
    (local.get $is_little)))

;; Replaces the newest $count values, which are bit arrays, with one that has the bits of all of
;; them in order. With a $count of 0 it is empty, and the function has to reserve the slot for
;; it.
(func $rt.join_bit_arrays (param $count i32)
  (local $length i32)
  (local $first i32)
  (local $slot i32)
  (local $end i32)
  (local $size i64)
  (local $object i32)
  (local $offset i32)
  (local.set $length (i32.load offset=4 (global.get $rt.program_stack)))
  (if (i32.gt_u (local.get $count) (local.get $length))
    (then (unreachable)))
  (local.set $length (i32.sub (local.get $length) (local.get $count)))
  ;; The slots stay where they are, because nothing here makes the program stack grow.
  (local.set $first
    (i32.add
      (i32.load (global.get $rt.program_stack))
      (i32.shl (local.get $length) (i32.const 4))))
  (local.set $end
    (i32.add (local.get $first) (i32.shl (local.get $count) (i32.const 4))))

  ;; As 64 bits, the sum of the lengths can't wrap.
  (local.set $slot (local.get $first))
  (loop $next
    (if (i32.ne (local.get $slot) (local.get $end))
      (then
        (local.set $size
          (i64.add
            (local.get $size)
            (i64.load32_u offset=4 (i32.load offset=8 (local.get $slot)))))
        (local.set $slot (i32.add (local.get $slot) (i32.const 16)))
        (br $next))))
  (local.set $object (call $rt.create_bit_array (local.get $size)))

  (local.set $slot (local.get $first))
  (loop $next
    (if (i32.ne (local.get $slot) (local.get $end))
      (then
        (call $rt.write_bits
          (local.get $object)
          (local.get $offset)
          (i32.load offset=8 (local.get $slot)))
        (local.set $offset
          (i32.add
            (local.get $offset)
            (i32.load offset=4 (i32.load offset=8 (local.get $slot)))))
        (call $rt.release
          (i32.load (local.get $slot))
          (i64.load offset=8 (local.get $slot)))
        (local.set $slot (i32.add (local.get $slot) (i32.const 16)))
        (br $next))))
  (i32.store offset=4 (global.get $rt.program_stack) (local.get $length))
  (call $rt.push_bit_array (local.get $object)))

;; Writes all bits of the BitArray object $source into $target, after its first $offset bits. All
;; bits of the target from there on must be 0.
(func $rt.write_bits (param $target i32) (param $offset i32) (param $source i32)
  (local $end i32)
  (local $shift i32)
  (local $byte i32)
  (local.set $end
    (i32.add
      (local.get $source)
      (call $rt.byte_count (i64.load32_u offset=4 (local.get $source)))))
  (local.set $target
    (i32.add (local.get $target) (i32.shr_u (local.get $offset) (i32.const 3))))
  (local.set $shift (i32.and (local.get $offset) (i32.const 7)))
  ;; The bytes start at offset 8, which is added when loading and storing.
  (loop $next
    (if (i32.ne (local.get $source) (local.get $end))
      (then
        ;; Each byte of the source is written to 2 bytes of the target, as 16 bits.
        (local.set $byte
          (i32.shr_u
            (i32.shl (i32.load8_u offset=8 (local.get $source)) (i32.const 8))
            (local.get $shift)))
        (i32.store8 offset=8
          (local.get $target)
          (i32.or
            (i32.load8_u offset=8 (local.get $target))
            (i32.shr_u (local.get $byte) (i32.const 8))))
        ;; The target can end before the second one, but then there is nothing to write, because
        ;; the unused bits of the source are 0.
        (if (i32.and (local.get $byte) (i32.const 0xff))
          (then (i32.store8 offset=9 (local.get $target) (local.get $byte))))
        (local.set $source (i32.add (local.get $source) (i32.const 1)))
        (local.set $target (i32.add (local.get $target) (i32.const 1)))
        (br $next)))))

;; ---------------------------------------------------------------------------------------
;; Echo
;; ---------------------------------------------------------------------------------------
;;
;; Prints values as they are written in Gleam, with the same text as on the other targets, except
;; that a list of Ints is always printed as a list and never as a charlist. Of a function, only
;; the number of its arguments is known.
;;
;; All text goes through $rt.print, which collects it in a buffer, because each call of
;; $rt.fd_write is slow. $rt.flush writes it at the end of each echo and panic.
;;
;; These addresses in the first page are used, right after the lists of the allocator:
;;
;;   1768          "Nil"
;;   1776          "True"
;;   1784          "False"
;;   1792          a newline
;;   1800 - 1823   the text of an Int, while it is printed
;;   1824          a double quote
;;   1832 - 1833   a backslash, and the character after it in a short escape such as \n. The
;;                 character is written while it is printed.
;;   1840 - 1847   \u{0000}, where the last two digits, at 1845 and 1846, are written while it
;;                 is printed
;;   1848 - 1852   the letters of the short escapes for the characters 9 to 13, with 0 in the
;;                 place of 11, which has none
;;   1856 - 1871   the hexadecimal digits
;;   1872          a comma and a space
;;   1876          "["
;;   1880          "]"
;;   1884          "#("
;;   1888          "("
;;   1892          a colon and a space
;;   1904          ")"
;;   1908          "<<"
;;   1912          ">>"
;;   1920          ":size("
;;   1944          "fn("
;;   1952          the letter of an argument, while it is printed
;;   1968          "Infinity"
;;   1984          "NaN"
;;   1992          "panic: "
;;   2000 - 2007   the list for $rt.fd_write, with the address and the length of one text
;;   2008 - 2011   the number of bytes that $rt.fd_write has written
;;   2016 - 2647   for Floats, see "Text of Floats"
;;   2656 - 6751   the buffer of $rt.print

(data (i32.const 1768) "Nil")
(data (i32.const 1776) "True")
(data (i32.const 1784) "False")
(data (i32.const 1792) "\n")
(data (i32.const 1824) "\"")
(data (i32.const 1832) "\\")
(data (i32.const 1840) "\\u{0000}")
(data (i32.const 1848) "tn\00fr")
(data (i32.const 1856) "0123456789ABCDEF")
(data (i32.const 1872) ", ")
(data (i32.const 1876) "[")
(data (i32.const 1880) "]")
(data (i32.const 1884) "#(")
(data (i32.const 1888) "(")
(data (i32.const 1892) ": ")
(data (i32.const 1904) ")")
(data (i32.const 1908) "<<")
(data (i32.const 1912) ">>")
(data (i32.const 1920) ":size(")
(data (i32.const 1944) "fn(")
(data (i32.const 1968) "Infinity")
(data (i32.const 1984) "NaN")
(data (i32.const 1992) "panic: ")

;; How many bytes of the buffer are filled. It is 0 whenever Gleam code runs.
(global $rt.buffer_length (mut i32) (i32.const 0))

;; Prints text to stderr, but not before $rt.flush or when the buffer is full. The parameters are
;; its address and its length in bytes.
;;
;; A host may read each part that it gets as UTF-8. So a text is never split here: it goes into
;; the buffer as a whole, or is written directly if it is larger than that.
(func $rt.print (param $text i32) (param $length i32)
  (if (i32.gt_u
        (local.get $length)
        (i32.sub (i32.const 4096) (global.get $rt.buffer_length)))
    (then
      (call $rt.flush)
      (if (i32.gt_u (local.get $length) (i32.const 4096))
        (then
          (call $rt.write (i32.const 2) (local.get $text) (local.get $length))
          (return)))))
  (memory.copy
    (i32.add (i32.const 2656) (global.get $rt.buffer_length))
    (local.get $text)
    (local.get $length))
  (global.set $rt.buffer_length
    (i32.add (global.get $rt.buffer_length) (local.get $length))))

;; Writes the text in the buffer to stderr, and empties the buffer.
(func $rt.flush
  (call $rt.write (i32.const 2) (i32.const 2656) (global.get $rt.buffer_length))
  (global.set $rt.buffer_length (i32.const 0)))

;; Writes text to a file descriptor, which is 1 for stdout and 2 for stderr. The other parameters
;; are the address of the text and its length in bytes. If it can't be written, such as when stdout
;; is closed or the program has no WASI, the program goes on without it.
;;
;; The linker adds $rt.fd_write. It is a function of WASI preview 1, or one that always fails.
;; The parameters are a file descriptor, the address of a list of texts, how many there are, and
;; the address where it stores the number of written bytes. Each item of the list is the address
;; of a text and its length in bytes. The result is 0, or an error code.
(func $rt.write (param $descriptor i32) (param $text i32) (param $length i32)
  (local $written i32)
  (loop $next
    (if (i32.eqz (local.get $length))
      (then (return)))
    (i32.store (i32.const 2000) (local.get $text))
    (i32.store (i32.const 2004) (local.get $length))
    (if (call $rt.fd_write (local.get $descriptor) (i32.const 2000) (i32.const 1) (i32.const 2008))
      (then (return)))
    ;; It may have written only a part of the text. If that is nothing, trying again could go on
    ;; forever.
    (local.set $written (i32.load (i32.const 2008)))
    (if (i32.eqz (local.get $written))
      (then (return)))
    (local.set $text (i32.add (local.get $text) (local.get $written)))
    (local.set $length (i32.sub (local.get $length) (local.get $written)))
    (br $next)))

;; Prints the newest value of the program stack and a newline, and leaves the value there.
;; It pushes nothing to the program stack, so the caller doesn't have to reserve room.
;; Traps when the stack is empty.
(func $rt.echo
  (local $length i32)
  (local $slot i32)
  (local.set $length (i32.load offset=4 (global.get $rt.program_stack)))
  (if (i32.eqz (local.get $length))
    (then (unreachable)))
  (local.set $slot
    (i32.add
      (i32.load (global.get $rt.program_stack))
      (i32.shl
        (i32.sub (local.get $length) (i32.const 1))
        (i32.const 4))))
  (call $rt.print_value
    (i32.load (local.get $slot))
    (i64.load offset=8 (local.get $slot)))
  (call $rt.print (i32.const 1792) (i32.const 1))
  (call $rt.flush))

;; Prints a value without a newline. Traps for a tag that doesn't exist.
;;
;; Recursion could overflow the wasm stack when values are nested deeply. So this uses the work
;; stack of $rt.release, which is empty before and after. It has one item for each list, tuple and
;; record that is opened but not closed yet, with the innermost one on top. A list needs only
;; one, however long it is.
;;
;; An item isn't a Gleam value, but says where to go on: the tag, and as data an address in the
;; lower 4 bytes and a position in the upper 4 bytes. It doesn't count as a reference.
;;
;;   List            the address of the next cell, or 0 at the end, and 0 before the first element
;;                   or 1 after it
;;   Tuple, Record   the address of the object, and the index of the next field
;;
;; While something is on the work stack, nothing may be released. So the host must not call the
;; program from its fd_write.
(func $rt.print_value (param $tag i32) (param $data i64)
  (call $rt.print_start (local.get $tag) (local.get $data))
  (loop $next
    (if (i32.eqz (i32.load offset=4 (global.get $rt.work_stack)))
      (then (return)))
    (call $rt.stack_pop (global.get $rt.work_stack))
    (local.set $data)
    (local.set $tag)
    (if (i32.eq (local.get $tag) (global.get $rt.tag_list))
      (then
        (call $rt.print_next_element
          (i32.wrap_i64 (local.get $data))
          (i32.wrap_i64 (i64.shr_u (local.get $data) (i64.const 32)))))
      (else
        (call $rt.print_next_field
          (local.get $tag)
          (i32.wrap_i64 (local.get $data))
          (i32.wrap_i64 (i64.shr_u (local.get $data) (i64.const 32))))))
    (br $next)))

;; Pushes an item for $rt.print_value to the work stack.
(func $rt.print_later (param $tag i32) (param $address i32) (param $position i32)
  (call $rt.stack_push
    (global.get $rt.work_stack)
    (local.get $tag)
    (i64.or
      (i64.extend_i32_u (local.get $address))
      (i64.shl (i64.extend_i32_u (local.get $position)) (i64.const 32)))))

;; Prints the next element of a list, or the end of the list. $cell is the cell of the element, or
;; 0, and $position is 0 for the first one. An element that holds other values is only started.
(func $rt.print_next_element (param $cell i32) (param $position i32)
  (if (i32.eqz (local.get $cell))
    (then
      (call $rt.print (i32.const 1880) (i32.const 1))
      (return)))
  (if (local.get $position)
    (then (call $rt.print (i32.const 1872) (i32.const 2))))
  ;; Before the element, whose own item has to be above this one.
  (call $rt.print_later
    (global.get $rt.tag_list)
    (i32.load offset=4 (local.get $cell))
    (i32.const 1))
  (call $rt.print_start
    (i32.load offset=8 (local.get $cell))
    (i64.load offset=16 (local.get $cell))))

;; Prints the field of a tuple or a record at this index, with its label if it has one, or the end
;; after the last one. A field that holds other values is only started.
(func $rt.print_next_field (param $tag i32) (param $object i32) (param $index i32)
  (local $slot i32)
  (if (i32.eq (local.get $index) (i32.load offset=8 (local.get $object)))
    (then
      (call $rt.print (i32.const 1904) (i32.const 1))
      (return)))
  (if (local.get $index)
    (then (call $rt.print (i32.const 1872) (i32.const 2))))
  (call $rt.print_later
    (local.get $tag)
    (local.get $object)
    (i32.add (local.get $index) (i32.const 1)))
  (if (i32.eq (local.get $tag) (global.get $rt.tag_record))
    (then
      ;; The text at index 0 is the name of the variant.
      (if (call $rt.print_description
            (i32.load offset=12 (local.get $object))
            (i32.add (local.get $index) (i32.const 1)))
        (then (call $rt.print (i32.const 1892) (i32.const 2))))))
  ;; The slots start at offset 16, which is added when loading.
  (local.set $slot
    (i32.add (local.get $object) (i32.shl (local.get $index) (i32.const 4))))
  (call $rt.print_start
    (i32.load offset=16 (local.get $slot))
    (i64.load offset=24 (local.get $slot))))

;; Prints one of the texts in the description of a variant, and returns its length in bytes. Index
;; 0 is the name of the variant, and the labels of the fields follow. A field without a label has
;; the length 0. description.rs explains the layout.
(func $rt.print_description (param $description i32) (param $index i32) (result i32)
  (local $entry i32)
  (local.set $entry
    (i32.add (local.get $description) (i32.shl (local.get $index) (i32.const 3))))
  (call $rt.print
    (i32.add (local.get $description) (i32.load (local.get $entry)))
    (i32.load offset=4 (local.get $entry)))
  (i32.load offset=4 (local.get $entry)))

;; Prints a value, if it holds no other values. Otherwise it prints only the beginning, and
;; pushes an item for the rest to the work stack.
(func $rt.print_start (param $tag i32) (param $data i64)
  (local $object i32)
  (if (i32.eq (local.get $tag) (global.get $rt.tag_nil))
    (then
      (call $rt.print (i32.const 1768) (i32.const 3))
      (return)))
  (if (i32.eq (local.get $tag) (global.get $rt.tag_int))
    (then
      (call $rt.print_int (local.get $data))
      (return)))
  (if (i32.eq (local.get $tag) (global.get $rt.tag_float))
    (then
      (call $rt.print_float (f64.reinterpret_i64 (local.get $data)))
      (return)))
  (if (i32.eq (local.get $tag) (global.get $rt.tag_bool))
    (then
      (if (i64.eqz (local.get $data))
        (then (call $rt.print (i32.const 1784) (i32.const 5)))
        (else (call $rt.print (i32.const 1776) (i32.const 4))))
      (return)))
  (if (i32.eq (local.get $tag) (global.get $rt.tag_string))
    (then
      (call $rt.print_string (i32.wrap_i64 (local.get $data)))
      (return)))
  (if (i32.eq (local.get $tag) (global.get $rt.tag_bit_array))
    (then
      (call $rt.print_bit_array (i32.wrap_i64 (local.get $data)))
      (return)))
  (if (i32.eq (local.get $tag) (global.get $rt.tag_list))
    (then
      (call $rt.print (i32.const 1876) (i32.const 1))
      (call $rt.print_later
        (local.get $tag)
        (i32.wrap_i64 (local.get $data))
        (i32.const 0))
      (return)))
  (if (i32.eq (local.get $tag) (global.get $rt.tag_tuple))
    (then
      (call $rt.print (i32.const 1884) (i32.const 2))
      (call $rt.print_later
        (local.get $tag)
        (i32.wrap_i64 (local.get $data))
        (i32.const 0))
      (return)))
  (if (i32.eq (local.get $tag) (global.get $rt.tag_record))
    (then
      (local.set $object (i32.wrap_i64 (local.get $data)))
      (drop
        (call $rt.print_description
          (i32.load offset=12 (local.get $object))
          (i32.const 0)))
      ;; Without fields, it is only the name.
      (if (i32.load offset=8 (local.get $object))
        (then
          (call $rt.print (i32.const 1888) (i32.const 1))
          (call $rt.print_later
            (local.get $tag)
            (local.get $object)
            (i32.const 0))))
      (return)))
  (if (i32.eq (local.get $tag) (global.get $rt.tag_function))
    (then
      ;; Its description starts with the number of arguments.
      (call $rt.print_function
        (i32.load
          (i32.load offset=12 (i32.wrap_i64 (local.get $data)))))
      (return)))
  (unreachable))

;; Prints an Int in decimal. The digits are found from the last to the first, so the text is
;; written from its end at 1824 to the left. The smallest Int has the longest text, with 20
;; bytes.
(func $rt.print_int (param $number i64)
  (local $rest i64)
  (local $start i32)
  ;; The number without its sign. For the smallest Int, 0 - $number is the same number again,
  ;; but its bits are the right result when they are read as an unsigned number. That is why
  ;; the division below is unsigned.
  (local.set $rest
    (select
      (i64.sub (i64.const 0) (local.get $number))
      (local.get $number)
      (i64.lt_s (local.get $number) (i64.const 0))))

  ;; This runs at least once, so that 0 has a digit.
  (local.set $start (i32.const 1824))
  (loop $next
    (local.set $start (i32.sub (local.get $start) (i32.const 1)))
    ;; 48 is the character 0.
    (i64.store8
      (local.get $start)
      (i64.add
        (i64.rem_u (local.get $rest) (i64.const 10))
        (i64.const 48)))
    (local.set $rest (i64.div_u (local.get $rest) (i64.const 10)))
    (br_if $next (i64.ne (local.get $rest) (i64.const 0))))

  (if (i64.lt_s (local.get $number) (i64.const 0))
    (then
      (local.set $start (i32.sub (local.get $start) (i32.const 1)))
      ;; 45 is the character -.
      (i32.store8 (local.get $start) (i32.const 45))))
  (call $rt.print
    (local.get $start)
    (i32.sub (i32.const 1824) (local.get $start))))

;; Prints a BitArray object as whole bytes, such as <<1, 255>>. If its last byte has fewer than 8
;; bits, they are printed as a number with their size: <<1, 3:size(4)>>.
(func $rt.print_bit_array (param $bit_array i32)
  ;; The number of bits that are left, and the address of the next byte.
  (local $bits i32)
  (local $next i32)
  (local.set $bits (i32.load offset=4 (local.get $bit_array)))
  (local.set $next (i32.add (local.get $bit_array) (i32.const 8)))
  (call $rt.print (i32.const 1908) (i32.const 2))
  (block $end
    (loop $bytes
      (br_if $end (i32.eqz (local.get $bits)))
      (if (i32.lt_u (local.get $bits) (i32.const 8))
        (then
          ;; The bits are the highest ones of the byte.
          (call $rt.print_int
            (i64.extend_i32_u
              (i32.shr_u
                (i32.load8_u (local.get $next))
                (i32.sub (i32.const 8) (local.get $bits)))))
          (call $rt.print (i32.const 1920) (i32.const 6))
          (call $rt.print_int (i64.extend_i32_u (local.get $bits)))
          (call $rt.print (i32.const 1904) (i32.const 1))
          (br $end)))
      (call $rt.print_int (i64.load8_u (local.get $next)))
      (local.set $next (i32.add (local.get $next) (i32.const 1)))
      (local.set $bits (i32.sub (local.get $bits) (i32.const 8)))
      (if (local.get $bits)
        (then (call $rt.print (i32.const 1872) (i32.const 2))))
      (br $bytes)))
  (call $rt.print (i32.const 1912) (i32.const 2)))

;; Prints a function with this many arguments, such as fn(a, b). The program doesn't have the real
;; names of the arguments. After z come a1, b1 and so on.
(func $rt.print_function (param $arguments i32)
  (local $index i32)
  (call $rt.print (i32.const 1944) (i32.const 3))
  (block $end
    (loop $next
      (br_if $end (i32.eq (local.get $index) (local.get $arguments)))
      (if (local.get $index)
        (then (call $rt.print (i32.const 1872) (i32.const 2))))
      ;; 97 is the character a.
      (i32.store8
        (i32.const 1952)
        (i32.add (i32.rem_u (local.get $index) (i32.const 26)) (i32.const 97)))
      (call $rt.print (i32.const 1952) (i32.const 1))
      (if (i32.ge_u (local.get $index) (i32.const 26))
        (then
          (call $rt.print_int
            (i64.extend_i32_u (i32.div_u (local.get $index) (i32.const 26))))))
      (local.set $index (i32.add (local.get $index) (i32.const 1)))
      (br $next)))
  (call $rt.print (i32.const 1904) (i32.const 1)))

;; Prints a Float, in the format of $rt.write_float.
(func $rt.print_float (param $number f64)
  (call $rt.print (i32.const 2016) (call $rt.write_float (local.get $number))))

;; Prints the text of a String object in double quotes, with these characters escaped:
;;
;;   the double quote and the backslash   a backslash before them
;;   9, 10, 12 and 13                     \t, \n, \f and \r
;;   other control characters, which      \u{XXXX}
;;   are 0 to 0x1f and 0x7f to 0x9f
;;
;; The text isn't copied. Each part without escapes is printed directly from the object, and
;; the escapes between the parts one by one.
;;
;; This goes through the bytes of the UTF-8 text, and doesn't have to decode it:
;;
;; - A byte below 0x80 is a whole character with that number.
;; - The characters 0x80 to 0xbf are two bytes: 0xc2, and then the number of the character.
;;   No other character has the byte 0xc2.
;; - All other bytes belong to characters from 0xc0 on, which are never escaped.
;;
;; No part may end inside a character, as $rt.print explains. That can't happen, because a part only ends at an escaped character or at the end of the text.
(func $rt.print_string (param $string i32)
  ;; Where the part starts that isn't printed yet.
  (local $part i32)
  ;; The address of the next character, and the end of the text.
  (local $next i32)
  (local $end i32)
  ;; The number of the character, if it is below 0xc0. Otherwise its first byte or one of the
  ;; bytes after it, which are all 0x80 or more, and are not escaped.
  (local $character i32)
  ;; How many bytes to go forward.
  (local $size i32)
  (local $is_escaped i32)
  (local.set $part (i32.add (local.get $string) (i32.const 8)))
  (local.set $next (local.get $part))
  (local.set $end
    (i32.add (local.get $part) (i32.load offset=4 (local.get $string))))

  (call $rt.print (i32.const 1824) (i32.const 1))
  (loop $characters
    (if (i32.lt_u (local.get $next) (local.get $end))
      (then
        (local.set $character (i32.load8_u (local.get $next)))
        (if (i32.eq (local.get $character) (i32.const 0xc2))
          (then
            (local.set $size (i32.const 2))
            (local.set $character (i32.load8_u offset=1 (local.get $next)))
            ;; From 0xa0 on, they are not control characters.
            (local.set $is_escaped
              (i32.lt_u (local.get $character) (i32.const 0xa0))))
          (else
            (local.set $size (i32.const 1))
            ;; 0x22 is the double quote, and 0x5c the backslash.
            (local.set $is_escaped
              (i32.or
                (i32.or
                  (i32.lt_u (local.get $character) (i32.const 0x20))
                  (i32.eq (local.get $character) (i32.const 0x7f)))
                (i32.or
                  (i32.eq (local.get $character) (i32.const 0x22))
                  (i32.eq (local.get $character) (i32.const 0x5c)))))))
        (if (local.get $is_escaped)
          (then
            (call $rt.print_part (local.get $part) (local.get $next))
            (call $rt.print_escape (local.get $character))
            (local.set $part (i32.add (local.get $next) (local.get $size)))))
        (local.set $next (i32.add (local.get $next) (local.get $size)))
        (br $characters))))
  (call $rt.print_part (local.get $part) (local.get $end))
  (call $rt.print (i32.const 1824) (i32.const 1)))

;; Prints the text between two addresses, unless it is empty.
(func $rt.print_part (param $start i32) (param $end i32)
  (if (i32.ne (local.get $start) (local.get $end))
    (then
      (call $rt.print
        (local.get $start)
        (i32.sub (local.get $end) (local.get $start))))))

;; Prints the escape of one of the characters that $rt.print_string escapes.
(func $rt.print_escape (param $character i32)
  ;; The character after the backslash of a short escape, or 0 if there is no short one.
  (local $letter i32)
  ;; 0x22 is the double quote, and 0x5c the backslash. They stay the same after a backslash.
  (if (i32.or
        (i32.eq (local.get $character) (i32.const 0x22))
        (i32.eq (local.get $character) (i32.const 0x5c)))
    (then (local.set $letter (local.get $character))))
  ;; The characters 9 to 13 have their letters at 1848. Below 9 the subtraction wraps to a
  ;; large number, so one comparison is enough.
  (if (i32.lt_u
        (i32.sub (local.get $character) (i32.const 9))
        (i32.const 5))
    (then
      (local.set $letter
        (i32.load8_u offset=1848
          (i32.sub (local.get $character) (i32.const 9))))))
  (if (local.get $letter)
    (then
      (i32.store8 (i32.const 1833) (local.get $letter))
      (call $rt.print (i32.const 1832) (i32.const 2))
      (return)))

  ;; The number is below 0x100, so the first two of its four digits are always 0. Each digit
  ;; is 4 bits.
  (i32.store8
    (i32.const 1845)
    (i32.load8_u offset=1856
      (i32.shr_u (local.get $character) (i32.const 4))))
  (i32.store8
    (i32.const 1846)
    (i32.load8_u offset=1856
      (i32.and (local.get $character) (i32.const 15))))
  (call $rt.print (i32.const 1840) (i32.const 8)))

;; ---------------------------------------------------------------------------------------
;; Text of Floats
;; ---------------------------------------------------------------------------------------
;;
;; A Float is written with the fewest digits that are read back as the same number, such as 0.1.
;; If there are several such texts, it is the one that is closest to the number, or the one with an
;; even last digit if two are equally close.
;;
;; These addresses in the first page are used:
;;
;;   2016 - 2047   the text, which has at most 25 bytes
;;   2048 - 2071   the digits, at most 17
;;   2072 - 2215   \
;;   2216 - 2359    | the big numbers $r, $s, $m and $high of $rt.shortest_digits
;;   2360 - 2503    |
;;   2504 - 2647   /

;; Writes the text of a Float to address 2016, and returns its length in bytes. The format
;; depends on the size of the number:
;;
;;   1e21 and above           1.5e21, 1.0e100
;;   whole numbers            2.0, 100000000000000000000.0
;;   0.000001 and above       0.000001, 12.05
;;   below that               1.0e-7, 5.0e-324
;;   others                   0.0, -0.0, Infinity, -Infinity, NaN
;;
;; There is always a point, except in the last three.
(func $rt.write_float (param $number f64) (result i32)
  ;; Where the next character goes.
  (local $next i32)
  (local $count i32)
  (local $point i32)
  (local $exponent i32)
  (local.set $next (i32.const 2016))
  ;; First, because the sign of a NaN can differ between machines.
  (if (f64.ne (local.get $number) (local.get $number))
    (then
      (memory.copy (local.get $next) (i32.const 1984) (i32.const 3))
      (return (i32.const 3))))
  ;; The sign is the highest bit, also for -0.0.
  (if (i64.lt_s (i64.reinterpret_f64 (local.get $number)) (i64.const 0))
    (then
      ;; 45 is the character -.
      (i32.store8 (local.get $next) (i32.const 45))
      (local.set $next (i32.add (local.get $next) (i32.const 1)))
      (local.set $number (f64.neg (local.get $number)))))
  (if (f64.eq (local.get $number) (f64.const inf))
    (then
      (memory.copy (local.get $next) (i32.const 1968) (i32.const 8))
      (return (i32.sub (local.get $next) (i32.const 2008)))))

  (call $rt.float_digits (local.get $number))
  (local.set $point)
  (local.set $count)

  ;; With an exponent, the point is after the first digit.
  (if (i32.or
        (i32.gt_s (local.get $point) (i32.const 21))
        (i32.lt_s (local.get $point) (i32.const -5)))
    (then
      (local.set $exponent (i32.sub (local.get $point) (i32.const 1)))
      (local.set $point (i32.const 1))))

  (if (i32.le_s (local.get $point) (i32.const 0))
    (then
      ;; 0. and up to 5 zeros, and then all digits. 48 is the character 0, and 46 the point.
      (memory.fill
        (local.get $next)
        (i32.const 48)
        (i32.sub (i32.const 2) (local.get $point)))
      (i32.store8 offset=1 (local.get $next) (i32.const 46))
      (local.set $next
        (i32.add (local.get $next) (i32.sub (i32.const 2) (local.get $point))))
      (memory.copy (local.get $next) (i32.const 2048) (local.get $count))
      (local.set $next (i32.add (local.get $next) (local.get $count))))
    (else
      (if (i32.le_s (local.get $count) (local.get $point))
        (then
          ;; A whole number: all digits, zeros up to the point, and .0 after it.
          (memory.copy (local.get $next) (i32.const 2048) (local.get $count))
          (memory.fill
            (i32.add (local.get $next) (local.get $count))
            (i32.const 48)
            (i32.sub (i32.add (local.get $point) (i32.const 2)) (local.get $count)))
          (local.set $next (i32.add (local.get $next) (local.get $point)))
          (i32.store8 (local.get $next) (i32.const 46))
          (local.set $next (i32.add (local.get $next) (i32.const 2))))
        (else
          ;; The point is between the digits.
          (memory.copy (local.get $next) (i32.const 2048) (local.get $point))
          (local.set $next (i32.add (local.get $next) (local.get $point)))
          (i32.store8 (local.get $next) (i32.const 46))
          (local.set $next (i32.add (local.get $next) (i32.const 1)))
          (memory.copy
            (local.get $next)
            (i32.add (i32.const 2048) (local.get $point))
            (i32.sub (local.get $count) (local.get $point)))
          (local.set $next
            (i32.add
              (local.get $next)
              (i32.sub (local.get $count) (local.get $point))))))))

  (if (local.get $exponent)
    (then
      ;; 101 is the character e.
      (i32.store8 (local.get $next) (i32.const 101))
      (local.set $next (i32.add (local.get $next) (i32.const 1)))
      (if (i32.lt_s (local.get $exponent) (i32.const 0))
        (then
          (i32.store8 (local.get $next) (i32.const 45))
          (local.set $next (i32.add (local.get $next) (i32.const 1)))
          (local.set $exponent (i32.sub (i32.const 0) (local.get $exponent)))))
      (local.set $next
        (i32.add
          (local.get $next)
          (call $rt.write_digits
            (local.get $next)
            (i64.extend_i32_u (local.get $exponent)))))))
  (i32.sub (local.get $next) (i32.const 2016)))

;; Writes the decimal digits of a number to an address, and returns how many there are. 0 has one
;; digit.
(func $rt.write_digits (param $address i32) (param $number i64) (result i32)
  (local $count i32)
  (local $rest i64)
  (local.set $rest (local.get $number))
  (loop $next
    (local.set $count (i32.add (local.get $count) (i32.const 1)))
    (local.set $rest (i64.div_u (local.get $rest) (i64.const 10)))
    (br_if $next (i64.ne (local.get $rest) (i64.const 0))))
  ;; From the last digit to the first.
  (local.set $address (i32.add (local.get $address) (local.get $count)))
  (loop $next
    (local.set $address (i32.sub (local.get $address) (i32.const 1)))
    ;; 48 is the character 0.
    (i64.store8
      (local.get $address)
      (i64.add
        (i64.rem_u (local.get $number) (i64.const 10))
        (i64.const 48)))
    (local.set $number (i64.div_u (local.get $number) (i64.const 10)))
    (br_if $next (i64.ne (local.get $number) (i64.const 0))))
  (local.get $count))

;; Writes the digits of a Float to address 2048, which must be 0 or above and not infinite.
;; Returns how many there are, and where the point is, counted from the start of the digits: 12.5
;; is 125 and 2, and 0.05 is 5 and -1. There can be zeros at the end, but only before the point.
(func $rt.float_digits (param $number f64) (result i32 i32)
  (local $count i32)
  ;; Whole numbers below 1 << 53. The next smaller and larger numbers are at most 1 away, so
  ;; no digit before the point can be left out.
  (if (f64.lt (local.get $number) (f64.const 9007199254740992))
    (then
      (if (f64.eq (local.get $number) (f64.trunc (local.get $number)))
        (then
          (local.set $count
            (call $rt.write_digits
              (i32.const 2048)
              (i64.trunc_f64_u (local.get $number))))
          (return (local.get $count) (local.get $count))))))
  (call $rt.shortest_digits (i64.reinterpret_f64 (local.get $number))))

;; Does the work of $rt.float_digits for all other numbers, from the bits of the number.
;;
;; This is the algorithm of Steele and White (1990), as improved by Burger and Dybvig (1996). It
;; is exact, because it only uses whole numbers, which can have more than 1000 bits:
;;
;;   $r / $s   the number, and later what is left of it after the digits so far
;;   $m / $s   half of the distance to the next smaller number. Everything that is closer than
;;             this is read back as the same number.
;;
;; The next larger number has the same distance, except when the number is a power of 2. Then it is
;; twice as far away. $high is $r plus half of that distance.
;;
;; First, $s is multiplied by a power of 10 so that $r / $s is below 1. Then each step multiplies
;; $r and $m by 10, and the whole part of $r / $s is the next digit. It ends when the digits so far,
;; or those with the last one increased by 1, are close enough to the number.
;;
;; All four numbers have $words words of 32 bits, with the lowest one first.
(func $rt.shortest_digits (param $bits i64) (result i32 i32)
  ;; The number is $fraction * 2^$exponent.
  (local $fraction i64)
  (local $exponent i32)
  ;; 1 for a power of 2, where the next larger number is twice as far away.
  (local $is_uneven i32)
  ;; 1 if a text that is exactly in the middle between two numbers is read back as this one. That
  ;; is the one with an even fraction.
  (local $is_even i32)
  (local $words i32)
  (local $point i32)
  (local $count i32)
  (local $digit i32)
  ;; Whether the digits are close enough, and whether they are with the last one increased.
  (local $low_ends i32)
  (local $high_ends i32)
  (local $order i32)

  (local.set $fraction (i64.and (local.get $bits) (i64.const 0xfffffffffffff)))
  (local.set $exponent
    (i32.wrap_i64 (i64.shr_u (local.get $bits) (i64.const 52))))
  (if (local.get $exponent)
    (then
      ;; For the smallest exponent, the next smaller number has the same distance.
      (local.set $is_uneven
        (i32.and
          (i64.eqz (local.get $fraction))
          (i32.gt_u (local.get $exponent) (i32.const 1))))
      ;; The highest bit isn't stored.
      (local.set $fraction (i64.or (local.get $fraction) (i64.const 0x10000000000000))))
    (else
      ;; The numbers below 2^-1022 don't have that bit, and the same exponent as those above.
      (local.set $exponent (i32.const 1))))
  (local.set $exponent (i32.sub (local.get $exponent) (i32.const 1075)))
  (local.set $is_even (i64.eqz (i64.and (local.get $fraction) (i64.const 1))))

  ;; The largest numbers need 64 bits more than the exponent.
  (local.set $words
    (i32.add
      (i32.shr_u
        (i32.add
          (select
            (local.get $exponent)
            (i32.sub (i32.const 0) (local.get $exponent))
            (i32.gt_s (local.get $exponent) (i32.const 0)))
          (i32.const 64))
        (i32.const 5))
      (i32.const 1)))

  ;; Everything is multiplied by 2, or by 4 for a power of 2, so that $m is a whole number.
  (if (i32.ge_s (local.get $exponent) (i32.const 0))
    (then
      (call $rt.big_set
        (i32.const 2072)
        (local.get $fraction)
        (i32.add (local.get $exponent) (i32.add (local.get $is_uneven) (i32.const 1)))
        (local.get $words))
      (call $rt.big_set
        (i32.const 2216)
        (i64.const 1)
        (i32.add (local.get $is_uneven) (i32.const 1))
        (local.get $words))
      (call $rt.big_set
        (i32.const 2360)
        (i64.const 1)
        (local.get $exponent)
        (local.get $words)))
    (else
      (call $rt.big_set
        (i32.const 2072)
        (local.get $fraction)
        (i32.add (local.get $is_uneven) (i32.const 1))
        (local.get $words))
      (call $rt.big_set
        (i32.const 2216)
        (i64.const 1)
        (i32.sub
          (i32.add (local.get $is_uneven) (i32.const 1))
          (local.get $exponent))
        (local.get $words))
      (call $rt.big_set
        (i32.const 2360)
        (i64.const 1)
        (i32.const 0)
        (local.get $words))))

  ;; Where the point is, from the highest bit of the number and the logarithm of 2 to the base 10.
  ;; This is right or 1 too small. The small number makes sure that it is never too large.
  (local.set $point
    (i32.trunc_f64_s
      (f64.ceil
        (f64.sub
          (f64.mul
            (f64.convert_i32_s
              (i32.add
                (local.get $exponent)
                (i32.sub
                  (i32.const 63)
                  (i32.wrap_i64 (i64.clz (local.get $fraction))))))
            (f64.const 0.30102999566398120))
          (f64.const 1e-10)))))
  (if (i32.ge_s (local.get $point) (i32.const 0))
    (then
      (call $rt.big_multiply_power
        (i32.const 2216) (local.get $point) (local.get $words)))
    (else
      (call $rt.big_multiply_power
        (i32.const 2072) (i32.sub (i32.const 0) (local.get $point)) (local.get $words))
      (call $rt.big_multiply_power
        (i32.const 2360) (i32.sub (i32.const 0) (local.get $point)) (local.get $words))))
  (if (call $rt.high_ends (local.get $is_uneven) (local.get $is_even) (local.get $words))
    (then
      ;; It was 1 too small. $r and $m would be divided by 10 now, and multiplied by it below.
      (local.set $point (i32.add (local.get $point) (i32.const 1))))
    (else
      (call $rt.big_multiply (i32.const 2072) (i32.const 10) (local.get $words))
      (call $rt.big_multiply (i32.const 2360) (i32.const 10) (local.get $words))))

  (loop $next
    ;; The digit is $r / $s, and $r becomes the remainder.
    (local.set $digit (i32.const 0))
    (loop $subtract
      (if (i32.ge_s
            (call $rt.big_compare (i32.const 2072) (i32.const 2216) (local.get $words))
            (i32.const 0))
        (then
          (call $rt.big_subtract (i32.const 2072) (i32.const 2216) (local.get $words))
          (local.set $digit (i32.add (local.get $digit) (i32.const 1)))
          (br $subtract))))
    (local.set $low_ends
      (i32.lt_s
        (call $rt.big_compare (i32.const 2072) (i32.const 2360) (local.get $words))
        (local.get $is_even)))
    (local.set $high_ends
      (call $rt.high_ends (local.get $is_uneven) (local.get $is_even) (local.get $words)))

    (if (i32.and (local.get $low_ends) (local.get $high_ends))
      (then
        ;; Both are close enough. Take the closer one, which depends on whether the rest is more
        ;; than a half. $high is 2 * $r here. Exactly at the half, take the even digit, as JavaScript
        ;; does.
        (call $rt.big_add
          (i32.const 2504) (i32.const 2072) (i32.const 2072) (local.get $words))
        (local.set $high_ends
          (i32.gt_s
            (i32.add
              (call $rt.big_compare (i32.const 2504) (i32.const 2216) (local.get $words))
              (i32.and (local.get $digit) (i32.const 1)))
            (i32.const 0)))))
    ;; An increased digit is never 10, because then it would have ended one digit earlier.
    ;; 48 is the character 0.
    (i32.store8
      (i32.add (i32.const 2048) (local.get $count))
      (i32.add
        (i32.add (local.get $digit) (local.get $high_ends))
        (i32.const 48)))
    (local.set $count (i32.add (local.get $count) (i32.const 1)))
    (if (i32.eqz (i32.or (local.get $low_ends) (local.get $high_ends)))
      (then
        (call $rt.big_multiply (i32.const 2072) (i32.const 10) (local.get $words))
        (call $rt.big_multiply (i32.const 2360) (i32.const 10) (local.get $words))
        (br $next))))
  (local.get $count)
  (local.get $point))

;; Whether $r plus half of the distance to the next larger number reaches $s, so that the last
;; digit can be increased by 1. Writes $high.
(func $rt.high_ends
  (param $is_uneven i32) (param $is_even i32) (param $words i32) (result i32)
  (call $rt.big_add (i32.const 2504) (i32.const 2072) (i32.const 2360) (local.get $words))
  (if (local.get $is_uneven)
    (then
      (call $rt.big_add
        (i32.const 2504) (i32.const 2504) (i32.const 2360) (local.get $words))))
  ;; Greater, or also equal if the fraction is even.
  (i32.gt_s
    (call $rt.big_compare (i32.const 2504) (i32.const 2216) (local.get $words))
    (i32.sub (i32.const 0) (local.get $is_even))))

;; Sets a big number to $value << $shift. The value must be below 1 << 57.
(func $rt.big_set (param $address i32) (param $value i64) (param $shift i32) (param $words i32)
  (memory.fill
    (local.get $address)
    (i32.const 0)
    (i32.shl (local.get $words) (i32.const 2)))
  ;; Whole bytes are part of the address.
  (i64.store
    (i32.add (local.get $address) (i32.shr_u (local.get $shift) (i32.const 3)))
    (i64.shl
      (local.get $value)
      (i64.extend_i32_u (i32.and (local.get $shift) (i32.const 7))))))

;; Multiplies a big number by 10^$power.
(func $rt.big_multiply_power (param $address i32) (param $power i32) (param $words i32)
  (loop $next
    ;; 10^9 is the largest power that fits in a word.
    (if (i32.ge_u (local.get $power) (i32.const 9))
      (then
        (call $rt.big_multiply
          (local.get $address) (i32.const 1000000000) (local.get $words))
        (local.set $power (i32.sub (local.get $power) (i32.const 9)))
        (br $next)))
    (if (local.get $power)
      (then
        (call $rt.big_multiply (local.get $address) (i32.const 10) (local.get $words))
        (local.set $power (i32.sub (local.get $power) (i32.const 1)))
        (br $next)))))

;; Multiplies a big number by a small one. The result must fit.
(func $rt.big_multiply (param $address i32) (param $factor i32) (param $words i32)
  (local $end i32)
  ;; The product of two words, plus what is left from the word before.
  (local $product i64)
  (local.set $end
    (i32.add (local.get $address) (i32.shl (local.get $words) (i32.const 2))))
  (loop $next
    (local.set $product
      (i64.add
        (i64.mul
          (i64.load32_u (local.get $address))
          (i64.extend_i32_u (local.get $factor)))
        (i64.shr_u (local.get $product) (i64.const 32))))
    (i64.store32 (local.get $address) (local.get $product))
    (local.set $address (i32.add (local.get $address) (i32.const 4)))
    (br_if $next (i32.lt_u (local.get $address) (local.get $end)))))

;; Writes the sum of $left and $right to $target, which can be one of them. It must fit.
(func $rt.big_add (param $target i32) (param $left i32) (param $right i32) (param $words i32)
  (local $offset i32)
  (local $sum i64)
  (loop $next
    (local.set $sum
      (i64.add
        (i64.add
          (i64.load32_u (i32.add (local.get $left) (local.get $offset)))
          (i64.load32_u (i32.add (local.get $right) (local.get $offset))))
        (i64.shr_u (local.get $sum) (i64.const 32))))
    (i64.store32 (i32.add (local.get $target) (local.get $offset)) (local.get $sum))
    (local.set $offset (i32.add (local.get $offset) (i32.const 4)))
    (br_if $next
      (i32.lt_u (local.get $offset) (i32.shl (local.get $words) (i32.const 2))))))

;; Subtracts $other from the number at $target, which must not be smaller.
(func $rt.big_subtract (param $target i32) (param $other i32) (param $words i32)
  (local $end i32)
  ;; If it is negative, the highest bits are all 1, and 1 is subtracted from the next word.
  (local $difference i64)
  (local.set $end
    (i32.add (local.get $target) (i32.shl (local.get $words) (i32.const 2))))
  (loop $next
    (local.set $difference
      (i64.add
        (i64.sub
          (i64.load32_u (local.get $target))
          (i64.load32_u (local.get $other)))
        (i64.shr_s (local.get $difference) (i64.const 32))))
    (i64.store32 (local.get $target) (local.get $difference))
    (local.set $target (i32.add (local.get $target) (i32.const 4)))
    (local.set $other (i32.add (local.get $other) (i32.const 4)))
    (br_if $next (i32.lt_u (local.get $target) (local.get $end)))))

;; Returns -1 if $left is smaller than $right, 0 if they are equal, and 1 if it is larger.
(func $rt.big_compare (param $left i32) (param $right i32) (param $words i32) (result i32)
  (local $offset i32)
  (local $left_word i32)
  (local $right_word i32)
  ;; From the highest word to the lowest.
  (local.set $offset (i32.shl (local.get $words) (i32.const 2)))
  (loop $next
    (local.set $offset (i32.sub (local.get $offset) (i32.const 4)))
    (local.set $left_word (i32.load (i32.add (local.get $left) (local.get $offset))))
    (local.set $right_word (i32.load (i32.add (local.get $right) (local.get $offset))))
    (if (i32.ne (local.get $left_word) (local.get $right_word))
      (then
        (return
          (select
            (i32.const -1)
            (i32.const 1)
            (i32.lt_u (local.get $left_word) (local.get $right_word))))))
    (br_if $next (local.get $offset)))
  (i32.const 0))

;; ---------------------------------------------------------------------------------------
;; Library
;; ---------------------------------------------------------------------------------------
;;
;; The functions that Gleam code can call as externals of the module gleam_runtime. The list in
;; external.rs has their Gleam types. They get and return values as a function of the host does, so
;; a String is the address of its bytes and their number, and is only valid during the call.

;; Prints text to stdout, as it is.
(func $rt.lib_print (param $text i32) (param $length i32)
  (call $rt.write (i32.const 1) (local.get $text) (local.get $length)))

;; Prints text to stderr, as it is.
(func $rt.lib_print_error (param $text i32) (param $length i32)
  (call $rt.write (i32.const 2) (local.get $text) (local.get $length)))

;; Returns a new String with the text of a Float, as echo prints it.
(func $rt.lib_float_to_string (param $number f64) (result i32)
  (local $length i32)
  (local $string i32)
  (local.set $length (call $rt.write_float (local.get $number)))
  (local.set $string (call $rt.create_string (local.get $length)))
  (memory.copy
    (i32.add (local.get $string) (i32.const 8))
    (i32.const 2016)
    (local.get $length))
  (local.get $string))

;; ---------------------------------------------------------------------------------------
;; Panics
;; ---------------------------------------------------------------------------------------

;; Ends the program with an error. Prints a line with the newest value of the program stack,
;; which must be a String, and then traps. Unlike in $rt.echo, the text is printed as it is,
;; without quotes and escapes. Nothing is released, because the program ends here.
(func $rt.panic
  (local $message i32)
  (local.set $message (call $rt.pop_string))
  (call $rt.print (i32.const 1992) (i32.const 7))
  (call $rt.print
    (i32.add (local.get $message) (i32.const 8))
    (i32.load offset=4 (local.get $message)))
  (call $rt.print (i32.const 1792) (i32.const 1))
  (call $rt.flush)
  (unreachable))
