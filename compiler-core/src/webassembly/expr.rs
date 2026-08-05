use std::sync::Arc;

use num_bigint::BigInt;

use crate::{ast::{BinOp, Function, Statement, TypedExpr, TypedStatement}, pretty::{Document, Documentable}, type_::Type, webassembly::{get_block_id, wasm_op::{ABinOpKind, WasmFunctionArg, WasmOp}, wasm_value::WasmValueType}};

pub fn to_int(value: &BigInt) -> i64 {
    let val_str = value.to_string();
    let val = val_str.parse::<i64>();
    match val {
        Ok(x) => x,
        Err(_) => {
            panic!("Can't parse to {:?} i64", val);
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum LanguageItem<'a> {
    Expr(&'a TypedExpr),
    Statement(&'a TypedStatement)
}


#[derive(Debug, Clone, Copy)]
enum WorkItem<'a> {
    ToProcess(LanguageItem<'a>),
    ToAssemble(LanguageItem<'a>),
}

#[derive(Debug)]
struct ReadyWasm(Vec<WasmOp>);

pub fn process_simple<'a>(
    item: WorkItem<'a>,
    stack: &mut Vec<WorkItem<'a>>,
    ready: &mut Vec<ReadyWasm>
) -> bool {
    match item {
        WorkItem::ToProcess(language_item) => {
            match language_item {
                LanguageItem::Expr(typed_expr) => {
                    match typed_expr {
                        TypedExpr::Int {
                            location,
                            type_,
                            value,
                            int_value
                        } => {
                            let ready_wasm = ReadyWasm(vec![
                                WasmOp::WConstInt(to_int(int_value)),
                                WasmOp::W2A(WasmValueType::Int),
                            ]);

                            ready.push(ready_wasm);
                        }
                        TypedExpr::Float {
                            location,
                            type_,
                            value,
                            float_value
                        } => {
                            let ready_wasm = ReadyWasm(vec![
                                WasmOp::WConstFloat(float_value.value()),
                                WasmOp::W2A(WasmValueType::Float),
                            ]);

                            ready.push(ready_wasm);
                        }
                        TypedExpr::String {
                            location,
                            type_,
                            value
                        } => {
                            let ready_wasm = ReadyWasm(vec![
                                WasmOp::AConstString(value.into()),
                                WasmOp::W2A(WasmValueType::String),
                            ]);

                            ready.push(ready_wasm);
                        }
                        TypedExpr::List {
                            location,
                            type_,
                            elements,
                            tail
                        } => {
                            todo!();
                        }
                        TypedExpr::Call { location, type_, fun, arguments, open_parenthesis } => todo!(),
                        TypedExpr::BinOp { location, type_, operator, operator_start, left, right } => todo!(),
                        TypedExpr::Case { location, type_, subjects, clauses, compiled_case } => todo!(),
                        TypedExpr::RecordAccess { location, field_start, type_, label, index, record, documentation } => todo!(),
                        TypedExpr::PositionalAccess { location, type_, index, record } => todo!(),
                        TypedExpr::ModuleSelect { location, field_start, type_, label, module_name, module_alias, constructor } => todo!(),
                        TypedExpr::Tuple { location, type_, elements } => todo!(),
                        TypedExpr::TupleIndex { location, type_, index, tuple } => todo!(),
                        TypedExpr::Todo { location, message, kind, type_ } => todo!(),
                        TypedExpr::Panic { location, message, type_ } => todo!(),
                        TypedExpr::Echo { location, type_, expression, message } => todo!(),
                        TypedExpr::BitArray { location, type_, segments } => todo!(),
                        TypedExpr::RecordUpdate { location, spread_start, type_, updated_record, updated_record_assigned_name, constructor, arguments } => todo!(),
                        TypedExpr::NegateBool { location, value } => todo!(),
                        TypedExpr::NegateInt { location, value } => todo!(),
                        TypedExpr::Invalid { location, type_, extra_information } => todo!(),
                        TypedExpr::Block { location, statements } => todo!(),
                        TypedExpr::Pipeline { location, first_value, assignments, finally, finally_kind } => todo!(),
                        TypedExpr::Var { location, constructor, name } => todo!(),
                        TypedExpr::Fn { location, type_, kind, arguments, body, return_annotation, purity } => todo!(),
                    }
                }
                _ => {
                    return false;
                }
            }
        }
        WorkItem::ToAssemble(language_item) => {
            match language_item {
                LanguageItem::Expr(typed_expr) => {
                }
                _ => { return false; }
            }
        }
    }

    true
}

fn wasm_value_type_of(type_: &Type) -> WasmValueType {
    if type_.is_int() {
        WasmValueType::Int
    } else if type_.is_float() {
        WasmValueType::Float
    } else if type_.is_string() {
        WasmValueType::String
    } else if type_.is_bool() {
        WasmValueType::Bool
    } else if type_.is_nil() {
        WasmValueType::Nil
    } else if type_.is_list() {
        WasmValueType::List
    } else if type_.is_bit_array() {
        todo!("BitArray not yet supported")
    } else if matches!(type_, Type::Fn { .. }) {
        todo!("function-typed values not yet supported")
    } else {
        WasmValueType::Record
    }
}

fn statement_to_op(statement: &Statement<Arc<Type>, TypedExpr>) -> WasmOp {
    match statement {
        Statement::Expression(expression) => {
            expression_to_op(expression)
        }
        _ => WasmOp::NotImplemented
    }
}

fn binop_to_kind(op: &BinOp) -> ABinOpKind {
    match op {
        BinOp::And => ABinOpKind::And,
        BinOp::Or => ABinOpKind::Or,
        BinOp::Eq => ABinOpKind::Eq,
        BinOp::NotEq => ABinOpKind::NotEq,
        BinOp::LtInt => ABinOpKind::LtInt,
        BinOp::LtEqInt => ABinOpKind::LtEqInt,
        BinOp::LtFloat => ABinOpKind::LtFloat,
        BinOp::LtEqFloat => ABinOpKind::LtEqFloat,
        BinOp::GtEqInt => ABinOpKind::GtEqInt,
        BinOp::GtInt => ABinOpKind::GtInt,
        BinOp::GtEqFloat => ABinOpKind::GtEqFloat,
        BinOp::GtFloat => ABinOpKind::GtFloat,
        BinOp::AddInt => ABinOpKind::AddInt,
        BinOp::AddFloat => ABinOpKind::AddFloat,
        BinOp::SubInt => ABinOpKind::SubInt,
        BinOp::SubFloat => ABinOpKind::SubFloat,
        BinOp::MultInt => ABinOpKind::MultInt,
        BinOp::MultFloat => ABinOpKind::MultFloat,
        BinOp::DivInt => ABinOpKind::DivInt,
        BinOp::DivFloat => ABinOpKind::DivFloat,
        BinOp::RemainderInt => ABinOpKind::RemainderInt,
        BinOp::Concatenate => ABinOpKind::Concatenate,
    }
}

fn expression_to_op(expression: &TypedExpr) -> WasmOp {
    enum Item<'a> {
        ToProcess(&'a TypedExpr),
        ToAssemble(&'a TypedExpr),
    }

    let mut stack = vec![Item::ToProcess(expression)];
    let mut computed: Vec<WasmOp> = vec![];

    while let Some(item) = stack.pop() {
        match item {
            Item::ToProcess(expr) => match expr {
                TypedExpr::Int { int_value, .. } => {
                    computed.push(WasmOp::AInt(to_int(int_value)));
                }
                TypedExpr::Float { float_value, .. } => {
                    computed.push(WasmOp::AFloat(float_value.value()));
                }
                TypedExpr::String { value, .. } => {
                    computed.push(WasmOp::AConstString(value.into()));
                }
                TypedExpr::BinOp { left, right, .. } => {
                    stack.push(Item::ToAssemble(expr));
                    stack.push(Item::ToProcess(left));
                    stack.push(Item::ToProcess(right));
                }
                _ => computed.push(WasmOp::NotImplemented),
            },
            Item::ToAssemble(expr) => match expr {
                TypedExpr::BinOp { operator, .. } => {
                    let left = computed.pop().expect("left operand should already be computed");
                    let right = computed.pop().expect("right operand should already be computed");
                    computed.push(WasmOp::ABinOp {
                        kind: binop_to_kind(operator),
                        left: Box::new(left),
                        right: Box::new(right),
                    });
                }
                _ => unreachable!("only compound expressions push ToAssemble items"),
            },
        }
    }

    computed.pop().expect("expression_to_op should produce exactly one WasmOp")
}

fn body_to_op(func: &Function<Arc<Type>, TypedExpr>) -> WasmOp {
    let ops = func.body.iter().map(|statement| {
        statement_to_op(statement)
    });

    WasmOp::Block {
        id: get_block_id(),
        ops: ops.collect()
    }
}

fn function_to_op(func: &Function<Arc<Type>, TypedExpr>) -> WasmOp {
    let (_, name) = func.name.as_ref().expect("A module's function must be named");

    let arguments = func.arguments.iter().map(|arg| {
        let arg_name = arg.names.get_variable_name()
            .map(|n| n.to_string())
            .unwrap_or_else(|| "_".to_string());
        WasmFunctionArg {
            name: arg_name,
            type_: wasm_value_type_of(&arg.type_),
        }
    }).collect();

    let body = body_to_op(func);
    WasmOp::Function {
        name: name.to_string(),
        arguments,
        return_type: wasm_value_type_of(&func.return_type),
        body: Box::new(body),
    }
}

pub fn function_to_doc<'a>(func: &Function<Arc<Type>, TypedExpr>) -> Document<'a> {
    function_to_op(func)
        .to_doc()
}

