use crate::{docvec, pretty::{Document, Documentable, break_}, webassembly::wasm_value::WasmValueType};

#[derive(Debug)]
pub struct WasmFunctionArg {
    pub name: String,
    pub type_: WasmValueType,
}

#[derive(Debug)]
pub enum WasmOp {
    Local(String),
    LocalSet(String),
    LocalGet(String),

    WConstInt(i64),
    WConstFloat(f64),
    WConstBool(bool),
    WConstNil,

    AConstString(String),
    AInt(i64),
    AFloat(f64),

    W2A(WasmValueType),
    A2W(WasmValueType),

    APushToTop(usize),
    APackToRecord {
        variant: u16,
        members: u16,
    },
    APrependToList,

    // Boolean logic
    AAnd,
    AOr,

    // Equality
    AEq,
    ANotEq,

    // Order comparison
    ALtInt,
    ALtEqInt,
    ALtFloat,
    ALtEqFloat,
    AGtEqInt,
    AGtInt,
    AGtEqFloat,
    AGtFloat,

    // Maths
    AAddInt,
    AAddFloat,
    ASubInt,
    ASubFloat,
    AMultInt,
    AMultFloat,
    ADivInt,
    ADivFloat,
    ARemainderInt,

    // Strings
    AConcatenate,

    Nop,
    Trap,

    Block {
        id: usize,
        ops: Vec<WasmOp>,
    },
    If {
        id: usize,
        then: Box<WasmOp>,
        else_: Box<WasmOp>,
    },
    BreakIf(usize),

    Function {
        name: String,
        arguments: Vec<WasmFunctionArg>,
        return_type: WasmValueType,
        body: Box<WasmOp>,
    },

    NotImplemented,
}

impl<'a> Documentable<'a> for WasmOp {
    fn to_doc(self) -> Document<'a> {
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
                        WasmOp::Local(name) => {
                            let s = format!["(@local {name})"];
                            computed.push(Document::eco_string(s.into()));
                        }
                        WasmOp::LocalSet(var) => {
                            computed.push(
                                Document::eco_string(format!["(local.set $l_{var})"].into())
                            );
                        }
                        WasmOp::LocalGet(var) => {
                            computed.push(Document::eco_string(format![
                                "(local.get $l_{var})"
                            ].into()));
                        }
                        WasmOp::WConstInt(x) => {
                            computed.push(Document::eco_string(format![
                                "i64.const {x}"
                            ].into()));
                        }
                        WasmOp::WConstFloat(x) => {
                            computed.push(Document::eco_string(format![
                                "f64.const {x}"
                            ].into()));
                        }
                        WasmOp::WConstBool(x) => {
                            let x = *x as u8;
                            computed.push(Document::eco_string(format![
                                "i32.const {x}"
                            ].into()));
                        }
                        WasmOp::WConstNil => {
                            computed.push(Document::eco_string(format![
                                "i32.const 0"
                            ].into()));
                        }
                        WasmOp::AConstString(s) => {
                            computed.push(Document::eco_string(format![
                                "(@a_const_string {s})"
                            ].into()));
                        }
                        WasmOp::AInt(x) => {
                            computed.push(Document::eco_string(format![
                                "(@a_const_int {x})"
                            ].into()));
                        }
                        WasmOp::AFloat(x) => {
                            computed.push(Document::eco_string(format![
                                "(@a_const_float {x})"
                            ].into()));
                        }
                        WasmOp::W2A(_wasm_value_type) => {
                            computed.push(Document::eco_string("@w2a".into()));
                        }
                        WasmOp::A2W(_wasm_value_type) => {
                            computed.push(Document::eco_string("@a2w".into()));
                        }
                        WasmOp::APushToTop(offset) => {
                            computed.push(Document::eco_string(format![
                                "(@push_to_top {offset})"
                            ].into()));
                        }
                        WasmOp::APackToRecord { variant, members } => {
                            computed.push(Document::eco_string(format![
                                "(@pack_to_record {variant} {members})"
                            ].into()));
                        }
                        WasmOp::APrependToList => {
                            computed.push(Document::eco_string("@prepend".into()));
                        }
                        WasmOp::AAnd => {
                            computed.push(Document::eco_string("@and".into()));
                        }
                        WasmOp::AOr => {
                            computed.push(Document::eco_string("@or".into()));
                        }
                        WasmOp::AEq => {
                            computed.push(Document::eco_string("@eq".into()));
                        }
                        WasmOp::ANotEq => {
                            computed.push(Document::eco_string("@not_eq".into()));
                        }
                        WasmOp::ALtInt => {
                            computed.push(Document::eco_string("@lt_int".into()));
                        }
                        WasmOp::ALtEqInt => {
                            computed.push(Document::eco_string("@lt_eq_int".into()));
                        }
                        WasmOp::ALtFloat => {
                            computed.push(Document::eco_string("@lt_float".into()));
                        }
                        WasmOp::ALtEqFloat => {
                            computed.push(Document::eco_string("@lt_eq_float".into()));
                        }
                        WasmOp::AGtEqInt => {
                            computed.push(Document::eco_string("@gt_eq_int".into()));
                        }
                        WasmOp::AGtInt => {
                            computed.push(Document::eco_string("@gt_int".into()));
                        }
                        WasmOp::AGtEqFloat => {
                            computed.push(Document::eco_string("@gt_eq_float".into()));
                        }
                        WasmOp::AGtFloat => {
                            computed.push(Document::eco_string("@gt_float".into()));
                        }
                        WasmOp::AAddInt => {
                            computed.push(Document::eco_string("@add_int".into()));
                        }
                        WasmOp::AAddFloat => {
                            computed.push(Document::eco_string("@add_float".into()));
                        }
                        WasmOp::ASubInt => {
                            computed.push(Document::eco_string("@sub_int".into()));
                        }
                        WasmOp::ASubFloat => {
                            computed.push(Document::eco_string("@sub_float".into()));
                        }
                        WasmOp::AMultInt => {
                            computed.push(Document::eco_string("@mult_int".into()));
                        }
                        WasmOp::AMultFloat => {
                            computed.push(Document::eco_string("@mult_float".into()));
                        }
                        WasmOp::ADivInt => {
                            computed.push(Document::eco_string("@div_int".into()));
                        }
                        WasmOp::ADivFloat => {
                            computed.push(Document::eco_string("@div_float".into()));
                        }
                        WasmOp::ARemainderInt => {
                            computed.push(Document::eco_string("@remainder_int".into()));
                        }
                        WasmOp::AConcatenate => {
                            computed.push(Document::eco_string("@concatenate".into()));
                        }
                        WasmOp::Nop => {
                            computed.push(Document::eco_string("nop".into()));
                        }
                        WasmOp::Trap => {
                            computed.push(Document::eco_string("unreachable".into()));
                        }
                        WasmOp::Block { id: _, ops } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            for op in ops.iter() {
                                stack.push(Item::ToProcess(op));
                            }
                        }
                        WasmOp::If { id: _, then, else_ } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(then));
                            stack.push(Item::ToProcess(else_));
                        }
                        WasmOp::BreakIf(block) => {
                            computed.push(Document::eco_string(format![
                                "@break_if {block}"
                            ].into()));
                        }
                        WasmOp::Function { body, .. } => {
                            stack.push(Item::ToAssemble(wasm_op));
                            stack.push(Item::ToProcess(body));
                        }
                        WasmOp::NotImplemented => {
                            computed.push(Document::eco_string(format![
                                "(NOT IMPLEMENTED)"
                            ].into()));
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
                                        let br = break_("", " ");
                                        tmp.push(br);
                                    }
                                }
                                tmp
                            };

                            let doc = docvec![
                                break_("", " "),
                                comp,
                            ];
                            let doc = doc.nest(1);
                            let doc = docvec![doc, break_("", "")];

                            let doc = doc.surround(
                                Document::eco_string(format!["(block $bl_{id}"].into()),
                                Document::eco_string(format![")"].into()),
                            );
                            computed.push(doc);
                        }
                        WasmOp::If { id, then: _, else_: _ } => {
                            let then = computed.pop().expect("@@@ Should be able to unwrap it!");
                            let else_ = computed.pop().expect("@@@ Should be able to unwrap it!");
                            let then = then.force_break();
                            let else_ = else_.force_break();
                            let body = docvec![
                                break_("", " "),
                                then,
                                break_("", " "),
                                else_,
                            ];
                            let body = body.nest(1);
                            let body = docvec![body, break_("", "")];

                            let doc = body.surround(
                                Document::eco_string(format!["(if &bl_{id}"].into()),
                                Document::eco_string(format![")"].into()),
                            );
                            computed.push(doc);
                        }
                        WasmOp::Function { name, arguments, return_type, body: _ } => {
                            let body = computed.pop().expect("@@@ Should be able to unwrap it!");

                            let mut comp: Vec<Document> = arguments.iter().map(|arg| {
                                docvec![
                                    Document::eco_string(format!["(param $arg_{} ", arg.name].into()),
                                    arg.type_.to_doc(),
                                    Document::eco_string(")".into()),
                                ]
                            }).collect();

                            comp.push(docvec![
                                Document::eco_string("(result ".into()),
                                return_type.to_doc(),
                                Document::eco_string(")".into()),
                            ]);
                            comp.push(body);

                            let comp = {
                                let mut tmp = vec![];
                                let last = comp.len() - 1;
                                for (i, d) in comp.into_iter().enumerate() {
                                    tmp.push(d);
                                    if i < last {
                                        let br = break_("", " ");
                                        tmp.push(br);
                                    }
                                }
                                tmp
                            };

                            let doc = docvec![
                                break_("", " "),
                                comp,
                            ];
                            let doc = doc.nest(1);
                            let doc = docvec![doc, break_("", "")];

                            let doc = doc.surround(
                                Document::eco_string(format!["(func $fn_{name}"].into()),
                                Document::eco_string(format![")"].into()),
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


