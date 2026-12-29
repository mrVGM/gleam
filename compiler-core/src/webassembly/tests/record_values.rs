// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of the runtime helper that checks the variant of a record. Those that create records and
//! read their fields are the same as for tuples, and are tested in `list_values.rs`.

use wasmtime::Trap;

use super::{
    objects::{empty_list, int, nil},
    program_stack::{ProgramStack, bool},
};
use crate::webassembly::wasm_value::WasmValueType;

const EXPORTS: &str = r#"(export "is_variant" (func $rt.is_variant))"#;

/// The variant index of every object that `Objects::composite` builds.
const VARIANT: u32 = 3;

fn is_variant(stack: &mut ProgramStack, variant: u32) -> Result<(), Trap> {
    stack.call("is_variant", variant)
}

fn drop_newest(stack: &mut ProgramStack) {
    stack.call::<(), ()>("drop", ()).expect("the stack isn't empty");
}

/// The first call with each record leaves it alive, because it has a second reference. The
/// second call frees it.
#[test]
fn variants_of_records() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        stack.push(&[int(9)]);
        for variant in [VARIANT, 0, 2, 4, u32::MAX] {
            let string = stack.objects.string("a");
            let record = stack.objects.composite(WasmValueType::Record, &[string, int(1)]);
            stack.objects.retain(record);
            for (freed, live) in [(&[][..], 2), (&[record, string], 0)] {
                stack.push(&[record]);
                is_variant(&mut stack, variant).expect("it is a record");
                assert_eq!(stack.values(), [int(9), bool(variant == VARIANT)], "{variant}");
                stack.check_freed(freed, live);
                drop_newest(&mut stack);
            }
        }
    }
}

#[test]
fn variant_of_a_record_without_fields() {
    for mut stack in ProgramStack::both_with_exports(EXPORTS) {
        let record = stack.objects.composite(WasmValueType::Record, &[]);
        stack.push(&[record]);
        is_variant(&mut stack, VARIANT).expect("it is a record");
        assert_eq!(stack.values(), [bool(true)]);
        stack.check_freed(&[record], 0);
    }
}

/// The record is in the last of the 16 slots of a new stack.
#[test]
fn is_variant_needs_no_room() {
    let mut stack = ProgramStack::with_exports(EXPORTS, false);
    let record = stack.objects.composite(WasmValueType::Record, &[]);
    stack.push(&[int(9); 15]);
    stack.push(&[record]);
    is_variant(&mut stack, VARIANT).expect("it is a record");
    assert_eq!(stack.size(), (16, 16));
    stack.check_freed(&[record], 0);
}

/// The Int is the address of the second page, so without a check of the tag it could be read. The
/// tuple and the function have the same layout as a record.
#[test]
fn variants_of_other_values() {
    let mut stack = ProgramStack::with_exports(EXPORTS, false);
    let trap = Err(Trap::UnreachableCodeReached);
    assert_eq!(is_variant(&mut stack, VARIANT), trap, "without a value");

    let string = stack.objects.string("abc");
    let list = stack.objects.cell(int(1), empty_list());
    let [tuple, function] = [WasmValueType::Tuple, WasmValueType::Function]
        .map(|value_type| stack.objects.composite(value_type, &[]));
    for value in [string, tuple, list, empty_list(), function, int(65536), nil(), bool(true)] {
        stack.push(&[value]);
        assert_eq!(is_variant(&mut stack, VARIANT), trap, "{value:?}");
    }
}

/// Every word of a freed object is 0xffffffff, also the variant index.
#[test]
fn variant_of_a_freed_record() {
    for variant in [VARIANT, u32::MAX] {
        let mut stack = ProgramStack::with_exports(EXPORTS, true);
        let record = stack.objects.composite(WasmValueType::Record, &[]);
        stack.objects.release(record);
        stack.push(&[record]);
        assert_eq!(is_variant(&mut stack, variant), Err(Trap::UnreachableCodeReached), "{variant}");
    }
}
