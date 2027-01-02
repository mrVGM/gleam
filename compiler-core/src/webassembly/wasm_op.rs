// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use std::fmt::Display;

use ecow::EcoString;
use pretty_arena::{Document, DocumentArena, Documentable, docvec};
use serde::{Deserialize, Serialize};

use crate::webassembly::{external::External, wasm_value::WasmValueType};

#[derive(Debug)]
pub struct WasmFunctionArg {
    pub name: String,
    pub type_: WasmValueType,
}

#[derive(Debug, Clone, Copy)]
pub enum ABinOpKind {
    Eq,
    NotEq,
    LtInt,
    LtEqInt,
    LtFloat,
    LtEqFloat,
    GtEqInt,
    GtInt,
    GtEqFloat,
    GtFloat,
    AddInt,
    AddFloat,
    SubInt,
    SubFloat,
    MultInt,
    MultFloat,
    DivInt,
    DivFloat,
    RemainderInt,
    Concatenate,
}

impl ABinOpKind {
    /// The helper for it in `runtime.wat` is `$rt.<name>`, once it is implemented.
    pub fn name(self) -> &'static str {
        match self {
            ABinOpKind::Eq => "eq",
            ABinOpKind::NotEq => "not_eq",
            ABinOpKind::LtInt => "lt_int",
            ABinOpKind::LtEqInt => "lt_eq_int",
            ABinOpKind::LtFloat => "lt_float",
            ABinOpKind::LtEqFloat => "lt_eq_float",
            ABinOpKind::GtEqInt => "gt_eq_int",
            ABinOpKind::GtInt => "gt_int",
            ABinOpKind::GtEqFloat => "gt_eq_float",
            ABinOpKind::GtFloat => "gt_float",
            ABinOpKind::AddInt => "add_int",
            ABinOpKind::AddFloat => "add_float",
            ABinOpKind::SubInt => "sub_int",
            ABinOpKind::SubFloat => "sub_float",
            ABinOpKind::MultInt => "mult_int",
            ABinOpKind::MultFloat => "mult_float",
            ABinOpKind::DivInt => "div_int",
            ABinOpKind::DivFloat => "div_float",
            ABinOpKind::RemainderInt => "remainder_int",
            ABinOpKind::Concatenate => "concatenate",
        }
    }
}

impl<'string, 'doc> Documentable<'string, 'doc> for ABinOpKind {
    fn to_doc(self, arena: &'doc DocumentArena<'string, 'doc>) -> Document<'string, 'doc> {
        self.name().to_doc(arena)
    }
}

/// Why a program stops with an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmPanicKind {
    Todo,
    Panic,
    LetAssert,
    Assert,
}

impl<'string, 'doc> Documentable<'string, 'doc> for WasmPanicKind {
    fn to_doc(self, arena: &'doc DocumentArena<'string, 'doc>) -> Document<'string, 'doc> {
        match self {
            WasmPanicKind::Todo => "todo",
            WasmPanicKind::Panic => "panic",
            WasmPanicKind::LetAssert => "let_assert",
            WasmPanicKind::Assert => "assert",
        }
        .to_doc(arena)
    }
}

/// How the value of a bit array segment is turned into bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmSegmentKind {
    Int,
    Float,
    /// The bits of another bit array.
    Bits,
    Utf8,
    Utf16,
    Utf32,
    Utf8Codepoint,
    Utf16Codepoint,
    Utf32Codepoint,
}

impl<'string, 'doc> Documentable<'string, 'doc> for WasmSegmentKind {
    fn to_doc(self, arena: &'doc DocumentArena<'string, 'doc>) -> Document<'string, 'doc> {
        match self {
            WasmSegmentKind::Int => "int",
            WasmSegmentKind::Float => "float",
            WasmSegmentKind::Bits => "bits",
            WasmSegmentKind::Utf8 => "utf8",
            WasmSegmentKind::Utf16 => "utf16",
            WasmSegmentKind::Utf32 => "utf32",
            WasmSegmentKind::Utf8Codepoint => "utf8_codepoint",
            WasmSegmentKind::Utf16Codepoint => "utf16_codepoint",
            WasmSegmentKind::Utf32Codepoint => "utf32_codepoint",
        }
        .to_doc(arena)
    }
}

#[derive(Debug)]
pub struct WasmSegment {
    pub kind: WasmSegmentKind,
    pub is_little_endian: bool,
    pub value: WasmOp,
    /// The number of bits, or `None` to use all those of the value. It is always
    /// there for ints and floats, and never for text.
    pub size: Option<WasmOp>,
}

/// One of the variants of a custom type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmVariant {
    pub name: String,
    /// The position among the variants of the type, counted from 0. It tells them
    /// apart, and the name is for printing.
    pub index: usize,
    /// The labels of its fields in order, which are for printing too. In a check for the variant
    /// this is empty.
    pub labels: Vec<Option<String>>,
}

impl<'string, 'doc> Documentable<'string, 'doc> for &WasmVariant {
    fn to_doc(self, arena: &'doc DocumentArena<'string, 'doc>) -> Document<'string, 'doc> {
        text(arena, format!["{} {}", self.name, self.index])
    }
}

/// The name of a function or a constant, which is unique in the whole program.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WasmName {
    /// The module that defines it.
    pub module: String,
    pub name: String,
}

impl Display for WasmName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Gleam names can't contain `.`, so different names never print the same.
        write!(f, "{}.{}", self.module, self.name)
    }
}

/// Something a function can read by name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WasmLocal {
    Argument(String),
    Variable {
        name: String,
        /// How many earlier variables of the function have the same name. Gleam
        /// allows shadowing, but each variable needs a name of its own here.
        shadowed: usize,
    },
}

impl Display for WasmLocal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WasmLocal::Argument(name) => write!(f, "$arg_{name}"),
            WasmLocal::Variable { name, shadowed: 0 } => write!(f, "$l_{name}"),
            // Gleam names can't contain `$`, so this can't clash with another one.
            WasmLocal::Variable { name, shadowed } => write!(f, "$l_{name}${shadowed}"),
        }
    }
}

impl<'string, 'doc> Documentable<'string, 'doc> for WasmLocal {
    fn to_doc(self, arena: &'doc DocumentArena<'string, 'doc>) -> Document<'string, 'doc> {
        text(arena, self.to_string())
    }
}

#[derive(Debug)]
pub enum WasmOp {
    /// Stores the value in a variable, and results in that same value.
    LocalSet {
        local: WasmLocal,
        value: Box<WasmOp>,
    },
    LocalGet(WasmLocal),

    /// Holds the content of the string, without any escape sequences.
    AConstString(String),
    AInt(i64),
    AFloat(f64),
    ABool(bool),
    ANil,

    /// A list of the elements, in order, followed by those of the tail if there
    /// is one: `[1, 2, ..tail]`.
    AList {
        elements: Vec<WasmOp>,
        tail: Option<Box<WasmOp>>,
    },

    AListIsEmpty(Box<WasmOp>),
    /// The first element of a list that is known not to be empty.
    AListFirst(Box<WasmOp>),
    /// The elements after the first of a list that is known not to be empty.
    AListRest(Box<WasmOp>),

    ATuple(Vec<WasmOp>),
    /// The element of a tuple at an index, counted from 0.
    ATupleGet {
        tuple: Box<WasmOp>,
        index: u64,
    },

    /// A value of a custom type, with its fields in the order of the definition.
    ARecord {
        variant: WasmVariant,
        fields: Vec<WasmOp>,
    },
    /// Whether a value of a custom type is of the variant.
    ARecordIsVariant {
        record: Box<WasmOp>,
        variant: WasmVariant,
    },
    /// The field of a record at an index, counted from 0.
    ARecordGet {
        record: Box<WasmOp>,
        index: u64,
    },

    /// A bit array made of the segments, one after the other.
    ABitArray(Vec<WasmSegment>),

    /// Runs both operands, the left one first.
    ABinOp {
        kind: ABinOpKind,
        left: Box<WasmOp>,
        right: Box<WasmOp>,
    },

    /// Whether the string starts with the prefix.
    AStringStartsWith {
        string: Box<WasmOp>,
        prefix: String,
    },
    /// What follows the prefix in a string that is known to start with it.
    AStringAfterPrefix {
        string: Box<WasmOp>,
        prefix: String,
    },

    /// Prints the value for debugging, and results in that same value.
    AEcho {
        value: Box<WasmOp>,
    },

    /// Stops the program with an error message, so it never results in a value.
    APanic {
        kind: WasmPanicKind,
        message: Box<WasmOp>,
    },

    Trap,

    /// Runs the ops in order and results in the value of the last one. The values
    /// of the others are unused. The variables it stores aren't read after it.
    Block {
        id: usize,
        ops: Vec<WasmOp>,
    },
    /// Results in the value of one branch, and runs only that one.
    AIf {
        condition: Box<WasmOp>,
        then: Box<WasmOp>,
        else_: Box<WasmOp>,
    },

    Function {
        name: WasmName,
        arguments: Vec<WasmFunctionArg>,
        return_type: WasmValueType,
        body: Box<WasmOp>,
    },
    /// A function that is implemented outside of Gleam. It is called like any other.
    ExternalFunction {
        external: External,
        /// For printing. `external` has the whole types.
        arguments: Vec<WasmFunctionArg>,
        return_type: WasmValueType,
    },

    /// Calls a function by name. The arguments run in order.
    Call {
        function: WasmName,
        arguments: Vec<WasmOp>,
        is_tail: bool,
    },

    /// A named function, used as a value. The number of its arguments is for printing.
    FunctionRef { name: WasmName, arguments: u32 },
    /// An anonymous function.
    Closure {
        /// The locals of the surrounding functions that the body reads. They
        /// have the same name in the body, which never clashes with its own.
        captures: Vec<WasmLocal>,
        arguments: Vec<WasmFunctionArg>,
        return_type: WasmValueType,
        body: Box<WasmOp>,
    },
    /// Calls the function that a value holds. The function is evaluated first,
    /// and then the arguments in order.
    CallValue {
        function: Box<WasmOp>,
        arguments: Vec<WasmOp>,
        is_tail: bool,
    },

    /// A constant of the module. It is evaluated only once.
    Constant {
        name: WasmName,
        type_: WasmValueType,
        value: Box<WasmOp>,
    },
    ConstantGet(WasmName),

    NotImplemented,
}

impl WasmOp {
    /// Marks the calls that are the last thing the body of a function does. They
    /// can reuse its stack frame, so recursion doesn't overflow the stack.
    pub fn mark_tail_calls(&mut self) {
        let mut in_tail_position = vec![self];
        while let Some(op) = in_tail_position.pop() {
            match op {
                WasmOp::Block { ops, .. } => in_tail_position.extend(ops.last_mut()),
                WasmOp::AIf { then, else_, .. } => {
                    in_tail_position.push(then);
                    in_tail_position.push(else_);
                }
                WasmOp::Call { is_tail, .. } | WasmOp::CallValue { is_tail, .. } => *is_tail = true,
                _ => {}
            }
        }
    }
}

/// A string literal in the syntax of WAT.
fn quoted(string: &str) -> String {
    let mut quoted = String::with_capacity(string.len() + 2);
    quoted.push('"');
    for char in string.chars() {
        match char {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            char if char.is_control() => {
                quoted.push_str(&format!("\\u{{{:x}}}", char as u32));
            }
            char => quoted.push(char),
        }
    }
    quoted.push('"');
    quoted
}

fn text<'string, 'doc>(
    arena: &'doc DocumentArena<'string, 'doc>,
    text: impl Into<EcoString>,
) -> Document<'string, 'doc> {
    text.into().to_doc(arena)
}

/// The parameters and the result of a function.
fn signature_to_docs<'string, 'doc>(
    arena: &'doc DocumentArena<'string, 'doc>,
    arguments: &[WasmFunctionArg],
    return_type: WasmValueType,
) -> Vec<Document<'string, 'doc>> {
    let mut docs: Vec<Document<'string, 'doc>> = arguments.iter().map(|arg| {
        docvec![
            arena,
            text(arena, format!["(param $arg_{} ", arg.name]),
            arg.type_.to_doc(arena),
            text(arena, ")"),
        ]
    }).collect();
    docs.push(docvec![arena, "(result ", return_type.to_doc(arena), ")"]);
    docs
}

impl<'string, 'doc> Documentable<'string, 'doc> for WasmOp {
    fn to_doc(self, arena: &'doc DocumentArena<'string, 'doc>) -> Document<'string, 'doc> {
        enum Item<'b> {
            ToProcess(&'b WasmOp),
            ToAssemble(&'b WasmOp),
        }

        let mut stack = vec![Item::ToProcess(&self)];
        let mut computed = vec![];

        while let Some(item) = stack.pop() {
            match item {
                Item::ToProcess(wasm_op) => {
                    match wasm_op {
                        WasmOp::LocalSet { local: _, value } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(value));
                        }
                        WasmOp::LocalGet(local) => {
                            computed.push(docvec![
                                arena,
                                text(arena, "(local.get "),
                                local.clone().to_doc(arena),
                                text(arena, ")"),
                            ]);
                        }
                        WasmOp::AConstString(s) => {
                            computed.push(text(arena, format![
                                "(@a_const_string {})", quoted(s)
                            ]));
                        }
                        WasmOp::AInt(x) => {
                            computed.push(text(arena, format![
                                "(@a_const_int {x})"
                            ]));
                        }
                        WasmOp::AFloat(x) => {
                            computed.push(text(arena, format![
                                "(@a_const_float {x})"
                            ]));
                        }
                        WasmOp::ABool(x) => {
                            computed.push(text(arena, format![
                                "(@a_const_bool {x})"
                            ]));
                        }
                        WasmOp::ANil => {
                            computed.push("(@a_const_nil)".to_doc(arena));
                        }
                        WasmOp::AList { elements, tail } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.extend(elements.iter().map(Item::ToProcess));
                            stack.extend(tail.as_deref().map(Item::ToProcess));
                        }
                        WasmOp::ABinOp { left, right, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(left));
                            stack.push(Item::ToProcess(right));
                        }
                        WasmOp::AListIsEmpty(list) | WasmOp::AListFirst(list) | WasmOp::AListRest(list) => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(list));
                        }
                        WasmOp::ATuple(elements) => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.extend(elements.iter().map(Item::ToProcess));
                        }
                        WasmOp::ARecord { fields, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.extend(fields.iter().map(Item::ToProcess));
                        }
                        WasmOp::ARecordIsVariant { record, .. } | WasmOp::ARecordGet { record, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(record));
                        }
                        WasmOp::ABitArray(segments) => {
                            stack.push(Item::ToAssemble(wasm_op));
                            for segment in segments {
                                stack.push(Item::ToProcess(&segment.value));
                                stack.extend(segment.size.as_ref().map(Item::ToProcess));
                            }
                        }
                        WasmOp::ATupleGet { tuple, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(tuple));
                        }
                        WasmOp::AStringStartsWith { string, .. }
                        | WasmOp::AStringAfterPrefix { string, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(string));
                        }
                        WasmOp::AEcho { value } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(value));
                        }
                        WasmOp::APanic { message, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(message));
                        }
                        WasmOp::Trap => {
                            computed.push(text(arena, "unreachable"));
                        }
                        WasmOp::Block { id: _, ops } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            for op in ops.iter() {
                                stack.push(Item::ToProcess(op));
                            }
                        }
                        WasmOp::AIf { condition, then, else_ } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(condition));
                            stack.push(Item::ToProcess(then));
                            stack.push(Item::ToProcess(else_));
                        }
                        WasmOp::Function { body, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(body));
                        }
                        WasmOp::Call { arguments, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.extend(arguments.iter().map(Item::ToProcess));
                        }
                        WasmOp::ExternalFunction { external, arguments, return_type } => {
                            let External { gleam_function: name, module, function, .. } = external;
                            let signature: Vec<_> = signature_to_docs(arena, arguments, *return_type)
                                .into_iter()
                                .flat_map(|doc| [arena.break_("", " "), doc])
                                .collect();
                            let doc = docvec![
                                arena,
                                text(arena, format!["(func $fn_{name}"]),
                                docvec![
                                    arena,
                                    arena.break_("", " "),
                                    text(arena, format!["(@external \"{module}\" \"{function}\")"]),
                                    arena.concat(signature),
                                ].nest(arena, 1),
                                arena.break_("", ""),
                                ")",
                            ];
                            computed.push(doc.group(arena));
                        }
                        WasmOp::FunctionRef { name, .. } => {
                            computed.push(text(arena, format![
                                "(ref.func $fn_{name})"
                            ]));
                        }
                        WasmOp::Closure { body, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(body));
                        }
                        WasmOp::CallValue { function, arguments, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(function));
                            stack.extend(arguments.iter().map(Item::ToProcess));
                        }
                        WasmOp::Constant { value, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(value));
                        }
                        WasmOp::ConstantGet(name) => {
                            computed.push(text(arena, format![
                                "(global.get $c_{name})"
                            ]));
                        }
                        WasmOp::NotImplemented => {
                            computed.push(text(arena, format![
                                "(NOT IMPLEMENTED)"
                            ]));
                        }
                    }
                }
                Item::ToAssemble(wasm_op) => {
                    match wasm_op {
                        WasmOp::Block { id, ops } => {
                            let mut comp = vec![];
                            for _ in ops.iter() {
                                if let Some(op) = computed.pop() {
                                    comp.push(op);
                                }
                            }

                            let comp = {
                                let mut tmp = vec![];
                                let last = comp.len() - 1;
                                for (i, d) in comp.into_iter().enumerate() {
                                    tmp.push(d);
                                    if i < last {
                                        let br = arena.break_("", " ");
                                        tmp.push(br);
                                    }
                                }
                                tmp
                            };

                            let doc = docvec![
                                arena,
                                arena.break_("", " "),
                                arena.concat(comp),
                            ];
                            let doc = doc.nest(arena, 1);
                            let doc = docvec![arena, doc, arena.break_("", "")];

                            let doc = doc.surround(
                                arena,
                                text(arena, format!["(block $bl_{id}"]),
                                text(arena, format![")"]),
                            );
                            computed.push(doc);
                        }
                        WasmOp::ABinOp { kind, left: _, right: _ } => {
                            let left = computed.pop().expect("@@@ Should be able to unwrap it!");
                            let right = computed.pop().expect("@@@ Should be able to unwrap it!");

                            let comp = vec![(*kind).to_doc(arena), left, right];
                            let comp = {
                                let mut tmp = vec![];
                                let last = comp.len() - 1;
                                for (i, d) in comp.into_iter().enumerate() {
                                    tmp.push(d);
                                    if i < last {
                                        let br = arena.break_("", " ");
                                        tmp.push(br);
                                    }
                                }
                                tmp
                            };

                            let doc = docvec![
                                arena,
                                arena.break_("", " "),
                                arena.concat(comp),
                            ];
                            let doc = doc.nest(arena, 1);
                            let doc = docvec![arena, doc, arena.break_("", "")];

                            let doc = doc.surround(
                                arena,
                                text(arena, format!["(@bin_op"]),
                                text(arena, format![")"]),
                            );
                            computed.push(doc);
                        }
                        WasmOp::LocalSet { local, value: _ } => {
                            let value = computed.pop().expect("@@@ Should be able to unwrap it!");

                            let doc = docvec![
                                arena,
                                arena.break_("", " "),
                                local.clone().to_doc(arena),
                                arena.break_("", " "),
                                value,
                            ];
                            let doc = doc.nest(arena, 1);
                            let doc = docvec![arena, doc, arena.break_("", "")];

                            let doc = doc.surround(
                                arena,
                                text(arena, "(@local_set"),
                                text(arena, ")"),
                            );
                            computed.push(doc);
                        }
                        WasmOp::AList { elements, tail } => {
                            let mut items = vec![];
                            for _ in elements {
                                items.push(arena.break_("", " "));
                                items.push(computed.pop().expect("list element should already be printed"));
                            }
                            if tail.is_some() {
                                let tail = computed.pop().expect("list tail should already be printed");
                                items.push(arena.break_("", " "));
                                items.push(tail.surround(arena, "(@tail ", ")"));
                            }

                            let doc = arena.concat(items).nest(arena, 1);
                            let doc = docvec![arena, doc, arena.break_("", "")];
                            computed.push(doc.surround(arena, "(@list", ")"));
                        }
                        WasmOp::Call { function, arguments, is_tail } => {
                            let mut items = vec![];
                            for _ in arguments {
                                items.push(arena.break_("", " "));
                                items.push(computed.pop().expect("argument should already be printed"));
                            }

                            let doc = docvec![arena, arena.concat(items).nest(arena, 1), arena.break_("", "")];
                            let call = if *is_tail { "return_call" } else { "call" };
                            computed.push(doc.surround(
                                arena,
                                text(arena, format!["({call} $fn_{function}"]),
                                ")",
                            ));
                        }
                        WasmOp::Closure { captures, arguments, return_type, body: _ } => {
                            let mut items = vec![];
                            if !captures.is_empty() {
                                items.push(arena.break_("", " "));
                                items.push("(@captures".to_doc(arena));
                                for local in captures {
                                    items.push(" ".to_doc(arena));
                                    items.push(local.clone().to_doc(arena));
                                }
                                items.push(")".to_doc(arena));
                            }
                            for item in signature_to_docs(arena, arguments, *return_type) {
                                items.push(arena.break_("", " "));
                                items.push(item);
                            }
                            items.push(arena.break_("", " "));
                            items.push(computed.pop().expect("closure body should already be printed"));

                            let doc = docvec![arena, arena.concat(items).nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, "(@closure", ")"));
                        }
                        WasmOp::CallValue { arguments, is_tail, .. } => {
                            let mut items = vec![];
                            // The function comes before the arguments.
                            for _ in 0..arguments.len() + 1 {
                                items.push(arena.break_("", " "));
                                items.push(computed.pop().expect("operand should already be printed"));
                            }

                            let doc = docvec![arena, arena.concat(items).nest(arena, 1), arena.break_("", "")];
                            let call = if *is_tail { "(@return_call_value" } else { "(@call_value" };
                            computed.push(doc.surround(arena, call, ")"));
                        }
                        WasmOp::Constant { name, type_, value: _ } => {
                            let value = computed.pop().expect("constant value should already be printed");

                            let doc = docvec![
                                arena,
                                arena.break_("", " "),
                                type_.to_doc(arena),
                                arena.break_("", " "),
                                value,
                            ];
                            let doc = docvec![arena, doc.nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(
                                arena,
                                text(arena, format!["(global $c_{name}"]),
                                ")",
                            ));
                        }
                        WasmOp::AListIsEmpty(_) | WasmOp::AListFirst(_) | WasmOp::AListRest(_) => {
                            let list = computed.pop().expect("list should already be printed");
                            let name = match wasm_op {
                                WasmOp::AListIsEmpty(_) => "(@list_is_empty",
                                WasmOp::AListFirst(_) => "(@list_first",
                                _ => "(@list_rest",
                            };
                            let doc = docvec![arena, docvec![arena, arena.break_("", " "), list].nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, name, ")"));
                        }
                        WasmOp::ATuple(elements) => {
                            let mut items = vec![];
                            for _ in elements {
                                items.push(arena.break_("", " "));
                                items.push(computed.pop().expect("tuple element should already be printed"));
                            }
                            let doc = docvec![arena, arena.concat(items).nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, "(@tuple", ")"));
                        }
                        WasmOp::ARecord { variant, fields } => {
                            let mut items = vec![arena.break_("", " "), variant.to_doc(arena)];
                            for _ in fields {
                                items.push(arena.break_("", " "));
                                items.push(computed.pop().expect("field should already be printed"));
                            }
                            let doc = docvec![arena, arena.concat(items).nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, "(@record", ")"));
                        }
                        WasmOp::ARecordIsVariant { variant, .. } => {
                            let record = computed.pop().expect("record should already be printed");
                            let doc = docvec![arena, arena.break_("", " "), record, arena.break_("", " "), variant.to_doc(arena)];
                            let doc = docvec![arena, doc.nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, "(@record_is_variant", ")"));
                        }
                        WasmOp::ARecordGet { index, .. } => {
                            let record = computed.pop().expect("record should already be printed");
                            let doc = docvec![
                                arena,
                                arena.break_("", " "),
                                record,
                                arena.break_("", " "),
                                text(arena, format!["{index}"]),
                            ];
                            let doc = docvec![arena, doc.nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, "(@record_get", ")"));
                        }
                        WasmOp::APanic { kind, .. } => {
                            let message = computed.pop().expect("message should already be printed");
                            let doc = docvec![arena, arena.break_("", " "), kind.to_doc(arena), arena.break_("", " "), message];
                            let doc = docvec![arena, doc.nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, "(@panic", ")"));
                        }
                        WasmOp::ABitArray(segments) => {
                            let mut items = vec![];
                            for segment in segments {
                                let value = computed.pop().expect("segment value should already be printed");
                                let size = segment.size.as_ref().map(|_| {
                                    computed.pop().expect("segment size should already be printed")
                                });

                                let mut doc = docvec![arena, "(@segment ", segment.kind.to_doc(arena)];
                                if segment.is_little_endian {
                                    doc = doc.append(arena, " little");
                                }
                                doc = doc.append(arena, " ").append(arena, value);
                                if let Some(size) = size {
                                    doc = doc.append(arena, size.surround(arena, " (@size ", ")"));
                                }
                                items.push(arena.break_("", " "));
                                items.push(doc.append(arena, ")"));
                            }
                            let doc = docvec![arena, arena.concat(items).nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, "(@bit_array", ")"));
                        }
                        WasmOp::ATupleGet { index, .. } => {
                            let tuple = computed.pop().expect("tuple should already be printed");
                            let doc = docvec![
                                arena,
                                arena.break_("", " "),
                                tuple,
                                arena.break_("", " "),
                                text(arena, format!["{index}"]),
                            ];
                            let doc = docvec![arena, doc.nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, "(@tuple_get", ")"));
                        }
                        WasmOp::AStringStartsWith { string: _, prefix }
                        | WasmOp::AStringAfterPrefix { string: _, prefix } => {
                            let string = computed.pop().expect("string should already be printed");
                            let name = match wasm_op {
                                WasmOp::AStringStartsWith { .. } => "(@string_starts_with",
                                _ => "(@string_after_prefix",
                            };

                            let doc = docvec![
                                arena,
                                arena.break_("", " "),
                                string,
                                arena.break_("", " "),
                                text(arena, quoted(prefix)),
                            ];
                            let doc = docvec![arena, doc.nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, name, ")"));
                        }
                        WasmOp::AEcho { value: _ } => {
                            let value = computed.pop().expect("@@@ Should be able to unwrap it!");

                            let doc = docvec![arena, arena.break_("", " "), value].nest(arena, 1);
                            let doc = docvec![arena, doc, arena.break_("", "")];

                            let doc = doc.surround(
                                arena,
                                text(arena, "(@echo"),
                                text(arena, ")"),
                            );
                            computed.push(doc);
                        }
                        WasmOp::AIf { .. } => {
                            let condition = computed.pop().expect("condition should already be printed");
                            let then = computed.pop().expect("then branch should already be printed");
                            let else_ = computed.pop().expect("else branch should already be printed");

                            let doc = docvec![
                                arena,
                                arena.break_("", " "),
                                condition,
                                arena.break_("", " "),
                                then.surround(arena, "(then ", ")"),
                                arena.break_("", " "),
                                else_.surround(arena, "(else ", ")"),
                            ];
                            let doc = docvec![arena, doc.nest(arena, 1), arena.break_("", "")];
                            computed.push(doc.surround(arena, "(@if", ")"));
                        }
                        WasmOp::Function { name, arguments, return_type, body: _ } => {
                            let body = computed.pop().expect("@@@ Should be able to unwrap it!");

                            let mut comp = signature_to_docs(arena, arguments, *return_type);
                            comp.push(body);

                            let comp = {
                                let mut tmp = vec![];
                                let last = comp.len() - 1;
                                for (i, d) in comp.into_iter().enumerate() {
                                    tmp.push(d);
                                    if i < last {
                                        let br = arena.break_("", " ");
                                        tmp.push(br);
                                    }
                                }
                                tmp
                            };

                            let doc = docvec![
                                arena,
                                arena.break_("", " "),
                                arena.concat(comp),
                            ];
                            let doc = doc.nest(arena, 1);
                            let doc = docvec![arena, doc, arena.break_("", "")];

                            let doc = doc.surround(
                                arena,
                                text(arena, format!["(func $fn_{name}"]),
                                text(arena, format![")"]),
                            );
                            computed.push(doc);
                        }
                        _ => unreachable!(),
                    }
                }
            }
        }

        let res = computed.pop().expect("@@@ Should have a single result!");
        res
    }
}


