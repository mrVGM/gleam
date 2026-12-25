use std::{collections::HashMap, sync::Arc};

use ecow::EcoString;
use num_bigint::BigInt;

use crate::{ast::{BinOp, Constant, Function, Pattern, Statement, TypedAssignment, TypedConstant, TypedExpr, TypedModule, TypedModuleConstant}, pretty::Documentable, strings::convert_string_escape_chars, type_::{Type, ValueConstructorVariant}, webassembly::{wasm_op::{ABinOpKind, WasmFunctionArg, WasmLocal, WasmOp}, wasm_value::WasmValueType}};

/// Numbers the blocks of one function, starting from 1, so that the output for a
/// function does not depend on what was compiled before it.
struct BlockIds {
    next: usize,
}

impl BlockIds {
    fn new() -> Self {
        Self { next: 1 }
    }

    fn next(&mut self) -> usize {
        let id = self.next;
        self.next += 1;
        id
    }
}

/// The arguments and variables that are visible at some point in a function.
struct Scope {
    visible: HashMap<EcoString, WasmLocal>,
    /// How many variables of each name the function has so far.
    defined: HashMap<EcoString, usize>,
}

impl Scope {
    fn new(func: &Function<Arc<Type>, TypedExpr>) -> Self {
        let visible = func.arguments.iter()
            .filter_map(|arg| arg.names.get_variable_name())
            .map(|name| (name.clone(), WasmLocal::Argument(name.to_string())))
            .collect();
        Self { visible, defined: HashMap::new() }
    }

    fn define(&mut self, name: &EcoString) -> WasmLocal {
        let count = self.defined.entry(name.clone()).or_insert(0);
        let local = WasmLocal::Variable { name: name.to_string(), shadowed: *count };
        *count += 1;
        let _ = self.visible.insert(name.clone(), local.clone());
        local
    }

    fn get(&self, name: &EcoString) -> WasmLocal {
        self.visible.get(name).expect("a local variable must be defined before it is used").clone()
    }
}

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
    } else if type_.fn_types().is_some() {
        WasmValueType::Function
    } else {
        WasmValueType::Record
    }
}

fn assignment_to_op(assignment: &TypedAssignment, scope: &mut Scope, block_ids: &mut BlockIds) -> WasmOp {
    match &assignment.pattern {
        Pattern::Variable { name, .. } => {
            // The value comes first, because it can use a variable that the new
            // one shadows: `let x = x + 1`.
            let value = Box::new(expression_to_op(&assignment.value, scope, block_ids));
            WasmOp::LocalSet { local: scope.define(name), value }
        }
        // There is no variable to store, but the value can have side effects and
        // is the result when the `let` ends a block.
        Pattern::Discard { .. } => expression_to_op(&assignment.value, scope, block_ids),
        _ => WasmOp::NotImplemented,
    }
}

fn statement_to_op(statement: &Statement<Arc<Type>, TypedExpr>, scope: &mut Scope, block_ids: &mut BlockIds) -> WasmOp {
    match statement {
        Statement::Expression(expression) => {
            expression_to_op(expression, scope, block_ids)
        }
        Statement::Assignment(assignment) => assignment_to_op(assignment, scope, block_ids),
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

/// The name of the function, if the expression refers to one of the module.
fn module_function_name(expression: &TypedExpr) -> Option<&EcoString> {
    match expression {
        TypedExpr::Var { constructor, .. } => match &constructor.variant {
            ValueConstructorVariant::ModuleFn { name, .. } => Some(name),
            _ => None,
        },
        _ => None,
    }
}

fn expression_to_op(expression: &TypedExpr, scope: &mut Scope, block_ids: &mut BlockIds) -> WasmOp {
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
                    computed.push(WasmOp::AConstString(convert_string_escape_chars(value).into()));
                }
                TypedExpr::BinOp { left, right, .. } => {
                    stack.push(Item::ToAssemble(expr));
                    // The left one ends on top, so it is processed first and
                    // blocks and variables are numbered in source order.
                    stack.push(Item::ToProcess(right));
                    stack.push(Item::ToProcess(left));
                }
                TypedExpr::Var { constructor, name, .. } => computed.push(match &constructor.variant {
                    ValueConstructorVariant::LocalVariable { .. } => WasmOp::LocalGet(scope.get(name)),
                    ValueConstructorVariant::Record { name, .. } if constructor.type_.is_bool() => {
                        WasmOp::ABool(name == "True")
                    }
                    ValueConstructorVariant::ModuleConstant { name, .. } => {
                        WasmOp::ConstantGet(name.to_string())
                    }
                    ValueConstructorVariant::ModuleFn { name, .. } => {
                        WasmOp::FunctionRef(name.to_string())
                    }
                    _ => WasmOp::NotImplemented,
                }),
                TypedExpr::Block { statements, .. } => {
                    computed.push(block_to_op(statements, scope, block_ids));
                }
                TypedExpr::List { elements, tail, .. } => {
                    // Pushed in reverse, so that they are processed in source order.
                    stack.push(Item::ToAssemble(expr));
                    stack.extend(tail.as_deref().map(Item::ToProcess));
                    stack.extend(elements.iter().rev().map(Item::ToProcess));
                }
                TypedExpr::Call { fun, arguments, .. } => {
                    // Pushed in reverse, so that they are processed in source order.
                    stack.push(Item::ToAssemble(expr));
                    stack.extend(arguments.iter().rev().map(|argument| Item::ToProcess(&argument.value)));
                    if module_function_name(fun).is_none() {
                        stack.push(Item::ToProcess(fun));
                    }
                }
                // Without an expression it is a pipeline step, `x |> echo`.
                TypedExpr::Echo { expression: Some(value), message: None, .. } => {
                    stack.push(Item::ToAssemble(expr));
                    stack.push(Item::ToProcess(value));
                }
                _ => computed.push(WasmOp::NotImplemented),
            },
            Item::ToAssemble(expr) => match expr {
                TypedExpr::BinOp { operator, .. } => {
                    let right = computed.pop().expect("right operand should already be computed");
                    let left = computed.pop().expect("left operand should already be computed");
                    computed.push(WasmOp::ABinOp {
                        kind: binop_to_kind(operator),
                        left: Box::new(left),
                        right: Box::new(right),
                    });
                }
                TypedExpr::List { elements, tail, .. } => {
                    let tail = tail.as_ref().map(|_| {
                        Box::new(computed.pop().expect("list tail should already be computed"))
                    });
                    let elements = computed.split_off(computed.len() - elements.len());
                    computed.push(WasmOp::AList { elements, tail });
                }
                TypedExpr::Call { fun, arguments, .. } => {
                    let arguments = computed.split_off(computed.len() - arguments.len());
                    let call = match module_function_name(fun) {
                        Some(name) => WasmOp::Call { function: name.to_string(), arguments },
                        None => {
                            let function = computed.pop().expect("called function should already be computed");
                            WasmOp::CallValue { function: Box::new(function), arguments }
                        }
                    };
                    computed.push(call);
                }
                TypedExpr::Echo { .. } => {
                    let value = computed.pop().expect("echoed value should already be computed");
                    computed.push(WasmOp::AEcho { value: Box::new(value) });
                }
                _ => unreachable!("only compound expressions push ToAssemble items"),
            },
        }
    }

    computed.pop().expect("expression_to_op should produce exactly one WasmOp")
}

/// Variables defined by the statements are not visible after the block.
fn block_to_op(statements: &[Statement<Arc<Type>, TypedExpr>], scope: &mut Scope, block_ids: &mut BlockIds) -> WasmOp {
    let id = block_ids.next();
    let visible_outside = scope.visible.clone();
    let ops = statements.iter()
        .map(|statement| statement_to_op(statement, scope, block_ids))
        .collect();
    scope.visible = visible_outside;

    WasmOp::Block { id, ops }
}

fn body_to_op(func: &Function<Arc<Type>, TypedExpr>, block_ids: &mut BlockIds) -> WasmOp {
    block_to_op(&func.body, &mut Scope::new(func), block_ids)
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

    let body = body_to_op(func, &mut BlockIds::new());
    WasmOp::Function {
        name: name.to_string(),
        arguments,
        return_type: wasm_value_type_of(&func.return_type),
        body: Box::new(body),
    }
}

fn constant_value_to_op(constant: &TypedConstant) -> WasmOp {
    match constant {
        Constant::Int { int_value, .. } => WasmOp::AInt(to_int(int_value)),
        Constant::Float { float_value, .. } => WasmOp::AFloat(float_value.value()),
        Constant::String { value, .. } => {
            WasmOp::AConstString(convert_string_escape_chars(value).into())
        }
        Constant::List { elements, tail, .. } => WasmOp::AList {
            elements: elements.iter().map(constant_value_to_op).collect(),
            tail: tail.as_ref().map(|tail| Box::new(constant_value_to_op(tail))),
        },
        Constant::StringConcatenation { left, right, .. } => WasmOp::ABinOp {
            kind: ABinOpKind::Concatenate,
            left: Box::new(constant_value_to_op(left)),
            right: Box::new(constant_value_to_op(right)),
        },
        Constant::Record { name, type_, .. } if type_.is_bool() => WasmOp::ABool(name == "True"),
        Constant::Var { constructor: Some(constructor), .. } => match &constructor.variant {
            ValueConstructorVariant::ModuleConstant { name, .. } => {
                WasmOp::ConstantGet(name.to_string())
            }
            ValueConstructorVariant::ModuleFn { name, .. } => {
                WasmOp::FunctionRef(name.to_string())
            }
            _ => WasmOp::NotImplemented,
        },
        _ => WasmOp::NotImplemented,
    }
}

fn constant_to_op(constant: &TypedModuleConstant) -> WasmOp {
    WasmOp::Constant {
        name: constant.name.to_string(),
        type_: wasm_value_type_of(&constant.type_),
        value: Box::new(constant_value_to_op(&constant.value)),
    }
}

/// The `WasmOp` trees of the module, separated by blank lines: first every
/// constant and then every function.
pub fn module_to_string(module: &TypedModule) -> String {
    let constants = module.definitions.constants.iter().map(constant_to_op);
    let functions = module.definitions.functions.iter().map(function_to_op);
    constants
        .chain(functions)
        .map(|op| op.to_doc().to_pretty_string(80))
        .collect::<Vec<_>>()
        .join("\n\n")
}

