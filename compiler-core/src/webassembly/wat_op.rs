// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! The tree of real WebAssembly instructions, and its printer. It comes after `WasmOp`,
//! which says nothing about memory or reference counting.
//!
//! All Gleam values are on the program stack, which `runtime.wat` describes. So every op
//! leaves the stack of wasm itself as it was, and any sequence of ops is valid WAT.

use std::fmt::{Display, Formatter, Result, Write};

use indexmap::{IndexMap, IndexSet};

use crate::webassembly::{
    description::Descriptions,
    external::External,
    wasm_op::{ABinOpKind, WasmName, WasmSegmentKind},
    wasm_value::WasmValueType,
};

/// Everything that a module adds to a program.
#[derive(Debug)]
pub struct WatModule {
    pub name: String,
    /// The content of its string literals, including the prefixes in patterns. Each one is there
    /// once, in the order of first use.
    pub strings: IndexSet<String>,
    /// What `echo` needs to print the records and functions that it creates.
    pub descriptions: Descriptions,
    /// The records without fields that it creates, in the order of first use. Each one is there
    /// once.
    pub fixed_records: IndexSet<FixedRecord>,
    /// The functions that it uses as values, in the order of their entries in the table. A named
    /// one can also be a function of another module.
    pub function_values: IndexMap<WasmName, FunctionValue>,
    /// Its constants, in the order in which the init sets them. Each one comes after those that
    /// it uses. Its code is the function with the same name in `functions`.
    pub constants: Vec<WasmName>,
    pub functions: Vec<WatFunction>,
    /// The named functions that its code calls or uses as values, also those of other modules.
    pub used_functions: IndexSet<WasmName>,
}

/// A record without fields. Variants of several types share it if they have the same index and
/// name, because the type checker keeps the types apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FixedRecord {
    /// The position of its variant in the custom type.
    pub variant: usize,
    /// Where the description of the variant starts in `WatModule::descriptions`.
    pub description: u32,
}

/// A function that is used as a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FunctionValue {
    /// A named function has a fixed object. For an anonymous one, each evaluation creates an
    /// object.
    pub is_named: bool,
    /// Where its description starts in `WatModule::descriptions`.
    pub description: u32,
}

impl WatModule {
    /// The external functions that it needs. The linker has to provide them.
    pub fn externals(&self) -> Vec<External> {
        // Only the functions made for externals have this op, and never inside of another op.
        let ops = self.functions.iter().flat_map(|function| &function.body);
        ops.filter_map(|op| match op {
            WatOp::CallExternal(external) => Some(external.clone()),
            _ => None,
        })
        .collect()
    }
}

/// A compiled function. Its start index is the slot of its first argument, and all offsets
/// in its body count from there.
///
/// It replaces its arguments with its result. Only the function of a constant leaves nothing on
/// the program stack, because it ends with `SetConstant`.
#[derive(Debug)]
pub struct WatFunction {
    pub name: WasmName,
    /// How many slots are filled when it starts: its arguments, and then its captures.
    pub arguments: u32,
    /// The most slots it ever uses above the arguments.
    pub space: u32,
    pub body: Vec<WatOp>,
}

#[derive(Debug)]
pub enum WatOp {
    Push(WatConstant),
    /// Pushes the string literal with this index in `WatModule::strings`, and retains it. The
    /// module is that of the function.
    PushString { index: usize },
    /// Pushes a copy of the value in a slot, and retains it.
    PushCopy { offset: u32 },
    /// Removes the newest value and releases it.
    Drop,
    /// Releases the slots from the offset on, except for the newest `count`, which move
    /// down into their place.
    ReleaseBelow { offset: u32, count: u32 },
    /// Replaces the arguments, which are the newest values, with the result.
    Call(WasmName),
    /// A tail call. The arguments must be the only slots of the function that are left.
    ReturnCall(WasmName),
    /// Calls a function outside of Gleam and pushes its result. The arguments are the first slots of
    /// the function that has this op, and they stay there.
    CallExternal(External),
    /// Pushes the fixed object of the named function with this index in
    /// `WatModule::function_values`, and retains it. The module is that of the function that has
    /// this op.
    PushNamedFunction { index: usize },
    /// Replaces the newest values, which are this many captures, with a function value that
    /// holds them. Without captures, it needs a new slot. The index is that of the anonymous
    /// function in `WatModule::function_values`, and `description` is where its description starts
    /// in `WatModule::descriptions`.
    CreateFunction { index: usize, captures: u32, description: u32 },
    /// Calls the function value that is right below the newest values, which are this many
    /// arguments. The result replaces all of them.
    CallValue { arguments: u32 },
    /// A tail call of a function value. The function and its arguments must be the only slots of
    /// the caller that are left.
    ReturnCallValue { arguments: u32 },
    /// Pushes the value of a constant, and retains it.
    PushConstant(WasmName),
    /// Moves the newest value into the globals of a constant.
    SetConstant(WasmName),
    /// Takes a Bool off the program stack.
    If { then: Vec<WatOp>, else_: Vec<WatOp> },
    /// Replaces the two newest values, the left and then the right operand, with the result.
    BinOp(ABinOpKind),
    /// Replaces the newest value, a String, with a Bool: whether it starts with the string
    /// literal with this index in `WatModule::strings`. The literal isn't pushed.
    StringStartsWith { prefix: usize },
    /// Replaces the newest value, a String that is at least this long, with what follows its
    /// first `length` bytes.
    StringAfterPrefix { length: usize },
    /// Replaces the newest values, which are this many elements and then the list after them,
    /// with a list of all of them.
    CreateList { elements: u32 },
    /// Replaces the newest value, a list, with a Bool: whether it is empty.
    ListIsEmpty,
    /// Replaces the newest value, a list that isn't empty, with its first element.
    ListFirst,
    /// Replaces the newest value, a list that isn't empty, with the list after its first
    /// element.
    ListRest,
    /// Replaces the newest values, which are this many fields, with a tuple of them. Without
    /// fields, it pushes `#()`.
    CreateTuple { fields: u32 },
    /// Replaces the newest value, a tuple, with its field at this index.
    TupleGet { index: u64 },
    /// Pushes the record without fields that has this index in `WatModule::fixed_records`, and
    /// retains it. The module is that of the function.
    PushFixedRecord { index: usize },
    /// Replaces the newest values, which are this many fields, with a record of them. There is
    /// at least one. `variant` is the position of its variant in the custom type, and
    /// `description` is where that of the variant starts in `WatModule::descriptions`. The module
    /// is that of the function.
    CreateRecord { variant: usize, fields: u32, description: u32 },
    /// Replaces the newest value, a record, with a Bool: whether it is of the variant with this
    /// index.
    RecordIsVariant { variant: usize },
    /// Replaces the newest value, a record, with its field at this index.
    RecordGet { index: u64 },
    /// Replaces the newest value with a bit array of its bits. The size in bits is above it, except
    /// for text, which has none.
    CreateSegment { kind: WasmSegmentKind, is_little_endian: bool },
    /// Replaces the newest values, which are this many bit arrays, with one that has the bits of
    /// all of them. Without segments, it pushes `<<>>`.
    JoinBitArrays { segments: u32 },
    /// Prints the newest value, and leaves it where it is.
    Echo,
    /// Prints the newest value, a String, as the message of a panic, and then traps.
    Panic,
    /// Traps, without a message.
    Unreachable,
}

/// A value that is known when compiling and needs no object.
#[derive(Debug, Clone, Copy)]
pub enum WatConstant {
    Nil,
    Int(i64),
    /// Never NaN, because no literal gives one.
    Float(f64),
    Bool(bool),
    EmptyList,
}

impl WatConstant {
    /// The data is a WAT expression that gives an i64.
    fn tag_and_data(self) -> (u8, String) {
        let i64_const = |number: i64| format!("(i64.const {number})");
        let (value_type, data) = match self {
            WatConstant::Nil => (WasmValueType::Nil, i64_const(0)),
            WatConstant::Int(number) => (WasmValueType::Int, i64_const(number)),
            // `{:?}` gives the shortest text that is read as exactly the same number.
            WatConstant::Float(number) => {
                (WasmValueType::Float, format!("(i64.reinterpret_f64 (f64.const {number:?}))"))
            }
            WatConstant::Bool(value) => (WasmValueType::Bool, i64_const(value.into())),
            WatConstant::EmptyList => (WasmValueType::List, i64_const(0)),
        };
        (tag(value_type), data)
    }
}

fn tag(value_type: WasmValueType) -> u8 {
    value_type.get_value_type_id().expect("the type isn't generic")
}

/// Deeper lines are not indented more than this. Otherwise the size of the text would grow
/// with the square of the depth, and a `case` with many clauses is nested very deeply.
const MAX_INDENTATION: usize = 40;

/// Something that is still to be printed.
enum Pending<'a> {
    Op(&'a WatOp),
    /// A line with an opening parenthesis that a later `Close` belongs to.
    Open(&'static str),
    Close,
}

/// Prints the module as a list of WAT module fields.
///
/// Every module has an init function, also when it is empty. So the linker can call it
/// without looking at the code.
///
/// Each string literal is a passive data segment and a global with the same name. The init
/// creates a String object, fills it from the segment, and keeps its address in the global.
/// This is the module's own reference to the object, so the literal is never freed.
///
/// The descriptions are one more data segment and global, if there are any. The init copies them
/// to a block of memory, which is never freed either.
///
/// Each fixed record also has a global, and the init moves the only reference to the record there.
/// It creates them on the program stack, one at a time. It reserves no space for that, because
/// `$rt.init` runs first and makes a stack with 16 slots.
///
/// The function values are a passive element segment. The init adds them to the table of the
/// runtime, and a global with the same name as the segment has the index of the first one. Each
/// named function also has a fixed object, which works as that of a record.
///
/// Each constant has two globals, for the tag and the data of its value. The init ends with
/// calls of the functions that set them, because their code uses everything else that the init
/// creates. The globals keep their reference to the value, so it is never freed.
impl Display for WatModule {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let Self {
            name,
            strings,
            descriptions,
            fixed_records,
            function_values,
            constants,
            functions,
            used_functions: _,
        } = self;
        // The indices of the named functions, with their descriptions.
        let named_functions: Vec<_> = function_values
            .values()
            .enumerate()
            .filter(|(_, function)| function.is_named)
            .map(|(index, function)| (index, function.description))
            .collect();

        for (index, text) in strings.iter().enumerate() {
            write!(f, "(data $string_{name}.{index} \"")?;
            write_escaped(f, text.bytes())?;
            writeln!(f, "\")")?;
            writeln!(f, "(global $string_{name}.{index} (mut i32) (i32.const 0))\n")?;
        }
        if descriptions.size() > 0 {
            write!(f, "(data $descriptions_{name} \"")?;
            write_escaped(f, descriptions.bytes())?;
            writeln!(f, "\")")?;
            writeln!(f, "(global $descriptions_{name} (mut i32) (i32.const 0))\n")?;
        }
        for index in 0..fixed_records.len() {
            writeln!(f, "(global $record_{name}.{index} (mut i32) (i32.const 0))\n")?;
        }
        if !function_values.is_empty() {
            write!(f, "(elem $functions_{name} func")?;
            for function in function_values.keys() {
                write!(f, " $fn_{function}")?;
            }
            writeln!(f, ")")?;
            writeln!(f, "(global $functions_{name} (mut i32) (i32.const 0))\n")?;
        }
        for (index, _) in &named_functions {
            writeln!(f, "(global $function_{name}.{index} (mut i32) (i32.const 0))\n")?;
        }
        for constant in constants {
            writeln!(f, "(global $constant_tag_{constant} (mut i32) (i32.const 0))")?;
            writeln!(f, "(global $constant_data_{constant} (mut i64) (i64.const 0))\n")?;
        }

        writeln!(f, "(func $init_{name}")?;
        for (index, text) in strings.iter().enumerate() {
            let string = format!("$string_{name}.{index}");
            let length = text.len();
            writeln!(f, " (global.set {string} (call $rt.create_string (i32.const {length})))")?;
            // The bytes of a String object start at offset 8.
            writeln!(
                f,
                " (memory.init {string} (i32.add (global.get {string}) (i32.const 8)) (i32.const 0) (i32.const {length}))"
            )?;
        }
        if descriptions.size() > 0 {
            let segment = format!("$descriptions_{name}");
            let size = descriptions.size();
            writeln!(f, " (global.set {segment} (call $rt.alloc (i32.const {size})))")?;
            writeln!(
                f,
                " (memory.init {segment} (global.get {segment}) (i32.const 0) (i32.const {size}))"
            )?;
        }
        let record_tag = tag(WasmValueType::Record);
        for (index, FixedRecord { variant, description }) in fixed_records.iter().enumerate() {
            let description = description_address(name, *description);
            writeln!(
                f,
                " (call $rt.create_composite (i32.const {record_tag}) (i32.const {variant}) (i32.const 0) {description})"
            )?;
            writeln!(
                f,
                " (global.set $record_{name}.{index} (call $rt.pop_object (i32.const {record_tag})))"
            )?;
        }
        if !function_values.is_empty() {
            let count = function_values.len();
            let functions = format!("$functions_{name}");
            // `table.grow` returns the old size, which is the index of the first new entry. If it
            // fails it returns -1, and then `table.init` traps.
            writeln!(
                f,
                " (global.set {functions} (table.grow $rt.functions (ref.null func) (i32.const {count})))"
            )?;
            writeln!(
                f,
                " (table.init $rt.functions {functions} (global.get {functions}) (i32.const 0) (i32.const {count}))"
            )?;
        }
        let function_tag = tag(WasmValueType::Function);
        for (index, description) in named_functions {
            writeln!(f, " {}", create_function(name, index, 0, description))?;
            writeln!(
                f,
                " (global.set $function_{name}.{index} (call $rt.pop_object (i32.const {function_tag})))"
            )?;
        }
        for constant in constants {
            writeln!(f, " (call $fn_{constant})")?;
        }
        f.write_char(')')?;

        for function in functions {
            write!(f, "\n\n{function}")?;
        }
        Ok(())
    }
}

/// The WAT expression for the address of the description that starts at this offset in
/// `WatModule::descriptions`.
fn description_address(module: &str, offset: u32) -> String {
    format!("(i32.add (global.get $descriptions_{module}) (i32.const {offset}))")
}

/// The call that replaces the newest values, which are this many captures, with a Function object.
/// The index is that of the function in `WatModule::function_values`, and `description` is where
/// its description starts in `WatModule::descriptions`.
///
/// The object has the layout of a record, with the table index as the index of the variant.
fn create_function(module: &str, index: usize, captures: u32, description: u32) -> String {
    let tag = tag(WasmValueType::Function);
    let description = description_address(module, description);
    let table_index = format!("(i32.add (global.get $functions_{module}) (i32.const {index}))");
    format!(
        "(call $rt.create_composite (i32.const {tag}) {table_index} (i32.const {captures}) {description})"
    )
}

/// Prints the content of a data segment as a WAT string. Only printable ASCII is written as it is, and every
/// other byte with its number. WAT also allows other characters, but wasmtime rejects some of
/// them, such as those that change the direction of the text. And a line break would get the
/// indentation that `link` adds to each line.
fn write_escaped(f: &mut Formatter<'_>, bytes: impl Iterator<Item = u8>) -> Result {
    for byte in bytes {
        match byte {
            b'"' | b'\\' => write!(f, "\\{}", char::from(byte))?,
            b' '..=b'~' => f.write_char(char::from(byte))?,
            _ => write!(f, "\\{byte:02x}")?,
        }
    }
    Ok(())
}

/// Prints the function as a WAT module field.
///
/// Names need no escaping: Gleam names have only letters, digits and `_`, module names also
/// `/`, and the names of anonymous functions `$`. All of these can be in a WAT identifier, and so
/// can the `.` between the two.
impl Display for WatFunction {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let Self { name, arguments, space, body } = self;
        writeln!(f, "(func $fn_{name}")?;
        writeln!(f, " (local $start i32)")?;
        writeln!(
            f,
            " (local.set $start (call $rt.enter (i32.const {arguments}) (i32.const {space})))"
        )?;

        // Recursion could overflow the stack when `If`s are nested deeply. So this has
        // everything that is still to be printed, and the next one is the last.
        let mut pending: Vec<_> = body.iter().rev().map(Pending::Op).collect();
        let mut depth = 1;
        while let Some(next) = pending.pop() {
            if let Pending::Close = next {
                depth -= 1;
            }
            let indentation = depth.min(MAX_INDENTATION);
            write!(f, "{:indentation$}", "")?;
            match next {
                Pending::Op(WatOp::If { then, else_ }) => {
                    writeln!(f, "(if (call $rt.pop_bool)")?;
                    depth += 1;
                    // In reverse, so this starts with the end of the `if`.
                    pending.push(Pending::Close);
                    pending.push(Pending::Close);
                    pending.extend(else_.iter().rev().map(Pending::Op));
                    pending.push(Pending::Open("(else"));
                    pending.push(Pending::Close);
                    pending.extend(then.iter().rev().map(Pending::Op));
                    pending.push(Pending::Open("(then"));
                }
                Pending::Op(WatOp::Push(constant)) => {
                    let (tag, data) = constant.tag_and_data();
                    writeln!(f, "(call $rt.push (i32.const {tag}) {data})")?;
                }
                Pending::Op(WatOp::PushString { index }) => {
                    let tag = tag(WasmValueType::String);
                    let module = &name.module;
                    writeln!(
                        f,
                        "(call $rt.push_object (i32.const {tag}) (global.get $string_{module}.{index}))"
                    )?;
                }
                Pending::Op(WatOp::PushCopy { offset }) => {
                    writeln!(f, "(call $rt.push_copy (local.get $start) (i32.const {offset}))")?;
                }
                Pending::Op(WatOp::Drop) => writeln!(f, "(call $rt.drop)")?,
                Pending::Op(WatOp::ReleaseBelow { offset, count }) => writeln!(
                    f,
                    "(call $rt.release_below (local.get $start) (i32.const {offset}) (i32.const {count}))"
                )?,
                Pending::Op(WatOp::Call(name)) => writeln!(f, "(call $fn_{name})")?,
                Pending::Op(WatOp::ReturnCall(name)) => writeln!(f, "(return_call $fn_{name})")?,
                Pending::Op(WatOp::CallExternal(external)) => writeln!(f, "{external}")?,
                Pending::Op(WatOp::PushNamedFunction { index }) => {
                    let tag = tag(WasmValueType::Function);
                    let module = &name.module;
                    writeln!(
                        f,
                        "(call $rt.push_object (i32.const {tag}) (global.get $function_{module}.{index}))"
                    )?;
                }
                Pending::Op(WatOp::CreateFunction { index, captures, description }) => {
                    let op = create_function(&name.module, *index, *captures, *description);
                    writeln!(f, "{op}")?;
                }
                Pending::Op(WatOp::CallValue { arguments }) => {
                    writeln!(f, "(call $rt.call_value (i32.const {arguments}))")?;
                }
                Pending::Op(WatOp::ReturnCallValue { arguments }) => {
                    writeln!(f, "(return_call $rt.call_value (i32.const {arguments}))")?;
                }
                Pending::Op(WatOp::PushConstant(name)) => writeln!(
                    f,
                    "(call $rt.push_retained (global.get $constant_tag_{name}) (global.get $constant_data_{name}))"
                )?,
                Pending::Op(WatOp::SetConstant(name)) => {
                    // It returns the tag and then the data, so the data is on top.
                    writeln!(f, "(call $rt.stack_pop (global.get $rt.program_stack))")?;
                    writeln!(f, "{:indentation$}(global.set $constant_data_{name})", "")?;
                    writeln!(f, "{:indentation$}(global.set $constant_tag_{name})", "")?;
                }
                Pending::Op(WatOp::BinOp(kind)) => writeln!(f, "(call $rt.{})", kind.name())?,
                Pending::Op(WatOp::StringStartsWith { prefix }) => {
                    let module = &name.module;
                    writeln!(
                        f,
                        "(call $rt.string_starts_with (global.get $string_{module}.{prefix}))"
                    )?;
                }
                Pending::Op(WatOp::StringAfterPrefix { length }) => {
                    writeln!(f, "(call $rt.string_after_prefix (i32.const {length}))")?;
                }
                Pending::Op(WatOp::CreateList { elements }) => {
                    writeln!(f, "(call $rt.create_list (i32.const {elements}))")?;
                }
                Pending::Op(WatOp::ListIsEmpty) => writeln!(f, "(call $rt.list_is_empty)")?,
                Pending::Op(WatOp::ListFirst) => writeln!(f, "(call $rt.list_first)")?,
                Pending::Op(WatOp::ListRest) => writeln!(f, "(call $rt.list_rest)")?,
                Pending::Op(WatOp::CreateTuple { fields }) => {
                    let tag = tag(WasmValueType::Tuple);
                    // A tuple has no variants, so their index and the description are 0.
                    writeln!(
                        f,
                        "(call $rt.create_composite (i32.const {tag}) (i32.const 0) (i32.const {fields}) (i32.const 0))"
                    )?;
                }
                Pending::Op(WatOp::TupleGet { index }) => {
                    let tag = tag(WasmValueType::Tuple);
                    writeln!(f, "(call $rt.get_field (i32.const {tag}) (i32.const {index}))")?;
                }
                Pending::Op(WatOp::PushFixedRecord { index }) => {
                    let tag = tag(WasmValueType::Record);
                    let module = &name.module;
                    writeln!(
                        f,
                        "(call $rt.push_object (i32.const {tag}) (global.get $record_{module}.{index}))"
                    )?;
                }
                Pending::Op(WatOp::CreateRecord { variant, fields, description }) => {
                    let tag = tag(WasmValueType::Record);
                    let description = description_address(&name.module, *description);
                    writeln!(
                        f,
                        "(call $rt.create_composite (i32.const {tag}) (i32.const {variant}) (i32.const {fields}) {description})"
                    )?;
                }
                Pending::Op(WatOp::RecordIsVariant { variant }) => {
                    writeln!(f, "(call $rt.is_variant (i32.const {variant}))")?;
                }
                Pending::Op(WatOp::RecordGet { index }) => {
                    let tag = tag(WasmValueType::Record);
                    writeln!(f, "(call $rt.get_field (i32.const {tag}) (i32.const {index}))")?;
                }
                Pending::Op(WatOp::CreateSegment { kind, is_little_endian }) => {
                    let is_little = u8::from(*is_little_endian);
                    match kind {
                        WasmSegmentKind::Int => {
                            writeln!(f, "(call $rt.int_segment (i32.const {is_little}))")?;
                        }
                        WasmSegmentKind::Float => {
                            writeln!(f, "(call $rt.float_segment (i32.const {is_little}))")?;
                        }
                        WasmSegmentKind::Bits => writeln!(f, "(call $rt.bits_segment)")?,
                        WasmSegmentKind::Utf8 => writeln!(f, "(call $rt.utf8_segment)")?,
                        WasmSegmentKind::Utf16 => writeln!(
                            f,
                            "(call $rt.utf_segment (i64.const 16) (i32.const {is_little}))"
                        )?,
                        WasmSegmentKind::Utf32 => writeln!(
                            f,
                            "(call $rt.utf_segment (i64.const 32) (i32.const {is_little}))"
                        )?,
                        WasmSegmentKind::Utf8Codepoint
                        | WasmSegmentKind::Utf16Codepoint
                        | WasmSegmentKind::Utf32Codepoint => {
                            unreachable!("codepoints aren't lowered yet")
                        }
                    }
                }
                Pending::Op(WatOp::JoinBitArrays { segments }) => {
                    writeln!(f, "(call $rt.join_bit_arrays (i32.const {segments}))")?;
                }
                Pending::Op(WatOp::Echo) => writeln!(f, "(call $rt.echo)")?,
                Pending::Op(WatOp::Panic) => writeln!(f, "(call $rt.panic)")?,
                Pending::Op(WatOp::Unreachable) => writeln!(f, "(unreachable)")?,
                Pending::Open(line) => {
                    writeln!(f, "{line}")?;
                    depth += 1;
                }
                Pending::Close => writeln!(f, ")")?,
            }
        }
        f.write_char(')')
    }
}
