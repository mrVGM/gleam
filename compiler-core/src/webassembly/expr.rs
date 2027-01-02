// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

use std::{collections::HashMap, sync::Arc};

use ecow::EcoString;
use num_bigint::BigInt;

use pretty_arena::{DocumentArena, Documentable};

use crate::{ast::{AssignmentKind, PIPE_VARIABLE, BinOp, BitArrayOption, BitArraySegment, ClauseGuard, Constant, TypedClause, TypedClauseGuard, Function, Pattern, Statement, TypedArg, TypedAssignment, TypedConstant, TypedExpr, TypedModule, TypedModuleConstant, TypedPipelineAssignment}, build::Target, exhaustiveness::{Body, BoundValue, CompiledCase, Decision, FallbackCheck, RuntimeCheck, Variable}, strings::convert_string_escape_chars, type_::{FieldMap, ModuleValueConstructor, Type, TypedCallArg, ValueConstructorVariant}, webassembly::{external::{External, ExternalArgument, ExternalType}, link::{Fragment, Links}, lower::lower_module, wasm_op::{ABinOpKind, WasmFunctionArg, WasmLocal, WasmName, WasmOp, WasmPanicKind, WasmSegment, WasmSegmentKind, WasmVariant}, wasm_value::WasmValueType}};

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
    visible: HashMap<EcoString, Visible>,
    /// How many variables of each name the function has so far. Its anonymous
    /// functions are included, so that their variables can't clash with captures.
    defined: HashMap<EcoString, usize>,
    /// What each of the anonymous functions being lowered captures, from the
    /// outermost to the innermost.
    captures: Vec<Vec<WasmLocal>>,
}

#[derive(Clone)]
struct Visible {
    local: WasmLocal,
    /// How many anonymous functions surround the definition.
    depth: usize,
}

impl Scope {
    fn new() -> Self {
        Self { visible: HashMap::new(), defined: HashMap::new(), captures: vec![] }
    }

    fn show(&mut self, name: &EcoString, local: WasmLocal) {
        let depth = self.captures.len();
        let _ = self.visible.insert(name.clone(), Visible { local, depth });
    }

    fn define_arguments(&mut self, arguments: &[TypedArg]) {
        for name in arguments.iter().filter_map(|arg| arg.get_variable_name()) {
            self.show(name, WasmLocal::Argument(name.to_string()));
        }
    }

    fn define(&mut self, name: &EcoString) -> WasmLocal {
        let count = self.defined.entry(name.clone()).or_insert(0);
        let local = WasmLocal::Variable { name: name.to_string(), shadowed: *count };
        *count += 1;
        self.show(name, local.clone());
        local
    }

    fn get(&mut self, name: &EcoString) -> WasmLocal {
        let Visible { local, depth } = self.visible.get(name)
            .expect("a local variable must be defined before it is used")
            .clone();
        // Every function between the definition and this use has to pass it on.
        for captures in self.captures.iter_mut().skip(depth) {
            if !captures.contains(&local) {
                captures.push(local.clone());
            }
        }
        local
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

pub fn wasm_value_type_of(type_: &Type) -> WasmValueType {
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
        WasmValueType::BitArray
    } else if type_.fn_types().is_some() {
        WasmValueType::Function
    } else if type_.tuple_types().is_some() {
        WasmValueType::Tuple
    } else if type_.is_variable() {
        WasmValueType::Generic
    } else {
        WasmValueType::Record
    }
}

/// Adds the ops of a `let` to those of the block it is in.
fn assignment_to_ops(
    assignment: &TypedAssignment,
    is_last: bool,
    ops: &mut Vec<WasmOp>,
    scope: &mut Scope,
    block_ids: &mut BlockIds,
) {
    match &assignment.pattern {
        Pattern::Variable { name, .. } => {
            // The value comes first, because it can use a variable that the new
            // one shadows: `let x = x + 1`.
            let value = Box::new(expression_to_op(&assignment.value, scope, block_ids));
            ops.push(WasmOp::LocalSet { local: scope.define(name), value });
        }
        // There is no variable to store, but the value can have side effects and
        // is the result when the `let` ends a block.
        Pattern::Discard { .. } => ops.push(expression_to_op(&assignment.value, scope, block_ids)),
        _ => destructuring_to_ops(assignment, is_last, ops, scope, block_ids),
    }
}

/// A `let` with a pattern that gives access to parts of the value. Its ops go
/// directly into the surrounding block, since the statements after it can read the
/// variables. It adds none if there is nothing to check or to store, unless it is
/// the last statement, which gives the block its value.
///
/// There is only one pattern, so at most one path through the decision tree leads
/// to a match. The checks on it run one after the other, and stop the program when
/// one fails, which only `let assert` allows.
fn destructuring_to_ops(
    assignment: &TypedAssignment,
    is_last: bool,
    ops: &mut Vec<WasmOp>,
    scope: &mut Scope,
    block_ids: &mut BlockIds,
) {
    let CompiledCase { tree, subject_variables } = &assignment.compiled_case;
    let [subject] = subject_variables.as_slice() else {
        unreachable!("a `let` has exactly one subject")
    };

    let local = subject_to_local(&assignment.value, ops, scope, block_ids);
    let mut case = CaseLowering { clauses: &[], locals: HashMap::from([(subject.id, local.clone())]) };

    let mut decision = tree;
    while let Decision::Switch { var, choices, fallback, fallback_check } = decision {
        let last_check = match fallback_check {
            FallbackCheck::RuntimeCheck { check } => Some(check.as_ref()),
            FallbackCheck::InfiniteCatchAll | FallbackCheck::CatchAll { .. } => None,
        };
        if !choices.iter().map(|(check, _)| check).chain(last_check).all(is_implemented) {
            ops.push(WasmOp::NotImplemented);
            return;
        }

        let matching = choices.iter().find(|(_, decision)| can_match(decision));
        let (check, next) = match matching {
            Some((check, next)) => (Some(check), next),
            None => (last_check, fallback.as_ref()),
        };
        if !can_match(next) {
            break;
        }
        let condition = match (matching, check) {
            (Some((check, _)), _) if can_match(fallback) => {
                unreachable!("one pattern can't match both with and without {check:?}")
            }
            // Every value that gets here matches.
            (None, _) if choices.is_empty() => None,
            (_, Some(check)) => Some(case.check_to_op(check, var)),
            (_, None) => {
                ops.push(WasmOp::NotImplemented);
                return;
            }
        };
        if let Some(condition) = condition {
            ops.push(WasmOp::AIf {
                condition: Box::new(condition),
                then: Box::new(WasmOp::ANil),
                else_: Box::new(failed_match_to_op(assignment, scope, block_ids)),
            });
        }
        if let Some(check) = check {
            ops.extend(case.used_parts_to_ops(check, var, next, scope));
        }
        decision = next;
    }
    if let Decision::Run { body } = decision {
        ops.extend(case.bindings_to_ops(body, scope));
        // The result of a `let` is the whole value, which only the last statement
        // of a block needs.
        if is_last {
            ops.push(WasmOp::LocalGet(local));
        }
    } else {
        // The pattern never matches. The code after it can't run, but it can still
        // name the variables.
        ops.push(failed_match_to_op(assignment, scope, block_ids));
        for variable in assignment.pattern.bound_variables() {
            let _ = scope.define(&variable.name());
        }
    }
}

/// Whether the decision tree has a path that leads to a match.
fn can_match(decision: &Decision) -> bool {
    match decision {
        Decision::Run { .. } | Decision::Guard { .. } => true,
        Decision::Switch { choices, fallback, .. } => {
            choices.iter().any(|(_, decision)| can_match(decision)) || can_match(fallback)
        }
        Decision::Fail => false,
    }
}

fn failed_match_to_op(assignment: &TypedAssignment, scope: &mut Scope, block_ids: &mut BlockIds) -> WasmOp {
    let AssignmentKind::Assert { message, .. } = &assignment.kind else {
        // The type checker rejects a `let` with a pattern that can fail.
        return WasmOp::Trap;
    };
    let message = match message {
        Some(message) => expression_to_op(message, scope, block_ids),
        // The same as in JavaScript.
        None => WasmOp::AConstString("Pattern match failed, no pattern matched the value.".into()),
    };
    WasmOp::APanic { kind: WasmPanicKind::LetAssert, message: Box::new(message) }
}

/// Adds the ops of a statement to those of the block it is in. The last statement
/// always adds one, which gives the block its value or never returns.
fn statement_to_ops(
    statement: &Statement<Arc<Type>, TypedExpr>,
    is_last: bool,
    ops: &mut Vec<WasmOp>,
    scope: &mut Scope,
    block_ids: &mut BlockIds,
) {
    match statement {
        Statement::Expression(expression) => ops.push(expression_to_op(expression, scope, block_ids)),
        Statement::Assignment(assignment) => assignment_to_ops(assignment, is_last, ops, scope, block_ids),
        // The type checker already turned it into a call with a callback.
        Statement::Use(use_) => ops.push(expression_to_op(&use_.call, scope, block_ids)),
        Statement::Assert(assert) => {
            let condition = Box::new(expression_to_op(&assert.value, scope, block_ids));
            let message = match &assert.message {
                Some(message) => expression_to_op(message, scope, block_ids),
                // The same as in JavaScript.
                None => WasmOp::AConstString("Assertion failed.".into()),
            };
            ops.push(WasmOp::AIf {
                condition,
                // An `assert` results in `Nil`.
                then: Box::new(WasmOp::ANil),
                else_: Box::new(WasmOp::APanic { kind: WasmPanicKind::Assert, message: Box::new(message) }),
            });
        }
    }
}

/// Applies the operator to operands that are already lowered, the left one first.
fn binop_to_op(operator: &BinOp, left: WasmOp, right: WasmOp) -> WasmOp {
    let (left, right) = (Box::new(left), Box::new(right));
    let kind = match operator {
        // The right operand only runs if the left one doesn't decide the result.
        BinOp::And => {
            return WasmOp::AIf {
                condition: left,
                then: right,
                else_: Box::new(WasmOp::ABool(false)),
            };
        }
        BinOp::Or => {
            return WasmOp::AIf {
                condition: left,
                then: Box::new(WasmOp::ABool(true)),
                else_: right,
            };
        }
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
    };
    WasmOp::ABinOp { kind, left, right }
}

pub fn wasm_name(module: &EcoString, name: &EcoString) -> WasmName {
    WasmName { module: module.to_string(), name: name.to_string() }
}

/// The name of the function, if the expression refers to one of a module.
fn module_function_name(expression: &TypedExpr) -> Option<WasmName> {
    match expression {
        TypedExpr::Var { constructor, .. } => match &constructor.variant {
            ValueConstructorVariant::ModuleFn { module, name, .. } => Some(wasm_name(module, name)),
            _ => None,
        },
        TypedExpr::ModuleSelect { constructor: ModuleValueConstructor::Fn { module, name, .. }, .. } => {
            Some(wasm_name(module, name))
        }
        _ => None,
    }
}

fn not(value: WasmOp) -> WasmOp {
    WasmOp::ABinOp {
        kind: ABinOpKind::Eq,
        left: Box::new(value),
        right: Box::new(WasmOp::ABool(false)),
    }
}

/// The variant that the expression constructs, if it is a constructor.
fn constructed_variant(expression: &TypedExpr) -> Option<WasmVariant> {
    match expression {
        TypedExpr::Var { constructor, .. } => variant_of(&constructor.variant),
        TypedExpr::ModuleSelect {
            constructor: ModuleValueConstructor::Record { name, variant_index, arity, field_map, .. }, ..
        } => Some(WasmVariant {
            name: name.to_string(),
            index: *variant_index as usize,
            labels: field_labels(*arity, field_map.as_ref()),
        }),
        _ => None,
    }
}

fn variant_of(constructor: &ValueConstructorVariant) -> Option<WasmVariant> {
    match constructor {
        ValueConstructorVariant::Record { name, variant_index, arity, field_map, .. } => Some(WasmVariant {
            name: name.to_string(),
            index: *variant_index as usize,
            labels: field_labels(*arity, field_map.as_ref()),
        }),
        _ => None,
    }
}

/// The labels of the fields of a variant, in order. Without any labels there is no map.
fn field_labels(arity: u16, field_map: Option<&FieldMap>) -> Vec<Option<String>> {
    let mut labels = vec![None; arity.into()];
    for (label, index) in field_map.iter().flat_map(|map| &map.fields) {
        labels[*index as usize] = Some(label.to_string());
    }
    labels
}

/// A named function that isn't called.
fn function_ref(module: &EcoString, name: &EcoString, type_: &Type) -> WasmOp {
    let (arguments, _) = type_.fn_types().expect("a function has the type of a function");
    WasmOp::FunctionRef { name: wasm_name(module, name), arguments: arguments.len() as u32 }
}

/// A constructor that isn't called. Without fields it is a record, and otherwise a
/// function that makes one. `Bool` and `Nil` have ops of their own.
fn constructor_to_op(variant: WasmVariant, type_: &Type) -> WasmOp {
    if type_.is_bool() {
        return WasmOp::ABool(variant.name == "True");
    }
    if type_.is_nil() {
        return WasmOp::ANil;
    }
    let Some((field_types, return_type)) = type_.fn_types() else {
        return WasmOp::ARecord { variant, fields: vec![] };
    };
    let arguments: Vec<_> = field_types.iter().enumerate()
        .map(|(index, type_)| WasmFunctionArg { name: index.to_string(), type_: wasm_value_type_of(type_) })
        .collect();
    let fields = arguments.iter()
        .map(|argument| WasmOp::LocalGet(WasmLocal::Argument(argument.name.clone())))
        .collect();
    WasmOp::Closure {
        captures: vec![],
        arguments,
        return_type: wasm_value_type_of(&return_type),
        body: Box::new(WasmOp::ARecord { variant, fields }),
    }
}

fn segment_to_wasm<Value>(
    segment: &BitArraySegment<Value, Arc<Type>>,
    mut value_to_op: impl FnMut(&Value) -> WasmOp,
) -> WasmSegment {
    let has = |is_option: fn(&BitArrayOption<Value>) -> bool| segment.options.iter().any(is_option);
    let is_utf16 = has(|option| matches!(option, BitArrayOption::Utf16 { .. } | BitArrayOption::Utf16Codepoint { .. }));
    let is_utf32 = has(|option| matches!(option, BitArrayOption::Utf32 { .. } | BitArrayOption::Utf32Codepoint { .. }));

    let type_ = &segment.type_;
    let kind = if type_.is_int() {
        WasmSegmentKind::Int
    } else if type_.is_float() {
        WasmSegmentKind::Float
    } else if type_.is_bit_array() {
        WasmSegmentKind::Bits
    } else {
        match (type_.is_string(), is_utf16, is_utf32) {
            (true, true, _) => WasmSegmentKind::Utf16,
            (true, _, true) => WasmSegmentKind::Utf32,
            (true, _, _) => WasmSegmentKind::Utf8,
            (false, true, _) => WasmSegmentKind::Utf16Codepoint,
            (false, _, true) => WasmSegmentKind::Utf32Codepoint,
            (false, _, _) => WasmSegmentKind::Utf8Codepoint,
        }
    };

    let value = value_to_op(&segment.value);
    let size = segment.size().map(|size| match (value_to_op(size), i64::from(segment.unit())) {
        (WasmOp::AInt(size), unit) => WasmOp::AInt(size * unit),
        (size, 1) => size,
        (size, unit) => WasmOp::ABinOp {
            kind: ABinOpKind::MultInt,
            left: Box::new(size),
            right: Box::new(WasmOp::AInt(unit)),
        },
    });
    let default_size = match kind {
        WasmSegmentKind::Int => Some(WasmOp::AInt(8)),
        WasmSegmentKind::Float => Some(WasmOp::AInt(64)),
        _ => None,
    };

    WasmSegment {
        kind,
        // The native order of WebAssembly is little endian. `endianness` takes it for big.
        is_little_endian: !segment.endianness().is_big()
            || has(|option| matches!(option, BitArrayOption::Native { .. })),
        value,
        size: size.or(default_size),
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
                    ValueConstructorVariant::Record { .. } => {
                        let variant = variant_of(&constructor.variant).expect("a record constructor must have a variant");
                        constructor_to_op(variant, &constructor.type_)
                    }
                    ValueConstructorVariant::ModuleConstant { module, name, .. } => {
                        WasmOp::ConstantGet(wasm_name(module, name))
                    }
                    ValueConstructorVariant::ModuleFn { module, name, .. } => {
                        function_ref(module, name, &constructor.type_)
                    }
                    _ => WasmOp::NotImplemented,
                }),
                TypedExpr::ModuleSelect { constructor, module_name, label, type_, .. } => {
                    computed.push(match constructor {
                        ModuleValueConstructor::Fn { module, name, .. } => {
                            function_ref(module, name, type_)
                        }
                        ModuleValueConstructor::Constant { .. } => {
                            WasmOp::ConstantGet(wasm_name(module_name, label))
                        }
                        ModuleValueConstructor::Record { .. } => {
                            let variant = constructed_variant(expr).expect("a record constructor must have a variant");
                            constructor_to_op(variant, type_)
                        }
                    });
                }
                TypedExpr::NegateBool { value, .. } | TypedExpr::NegateInt { value, .. } => {
                    stack.push(Item::ToAssemble(expr));
                    stack.push(Item::ToProcess(value));
                }
                TypedExpr::Tuple { elements, .. } => {
                    // Pushed in reverse, so that they are processed in source order.
                    stack.push(Item::ToAssemble(expr));
                    stack.extend(elements.iter().rev().map(Item::ToProcess));
                }
                TypedExpr::TupleIndex { tuple, .. } => {
                    stack.push(Item::ToAssemble(expr));
                    stack.push(Item::ToProcess(tuple));
                }
                TypedExpr::RecordAccess { record, .. } | TypedExpr::PositionalAccess { record, .. } => {
                    stack.push(Item::ToAssemble(expr));
                    stack.push(Item::ToProcess(record));
                }
                TypedExpr::RecordUpdate {
                    updated_record_assigned_name, updated_record, constructor, arguments, ..
                } => {
                    let assigned = updated_record_assigned_name.as_ref().map(|name| (name, updated_record.as_ref()));
                    computed.push(record_update_to_op(assigned, constructor, arguments, scope, block_ids));
                }
                TypedExpr::BitArray { segments, .. } => {
                    let segments = segments.iter()
                        .map(|segment| segment_to_wasm(segment, |value| expression_to_op(value, scope, block_ids)))
                        .collect();
                    computed.push(WasmOp::ABitArray(segments));
                }
                TypedExpr::Fn { arguments, body, type_, .. } => {
                    computed.push(closure_to_op(arguments, body, type_, scope, block_ids));
                }
                TypedExpr::Block { statements, .. } => {
                    computed.push(block_to_op(statements, scope, block_ids));
                }
                TypedExpr::Case { subjects, clauses, compiled_case, .. } => {
                    computed.push(case_to_op(subjects, clauses, compiled_case, scope, block_ids));
                }
                TypedExpr::Pipeline { first_value, assignments, finally, .. } => {
                    let steps = std::iter::once(first_value)
                        .chain(assignments.iter().map(|(assignment, _)| assignment));
                    computed.push(pipeline_to_op(steps, finally, scope, block_ids));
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
                    if module_function_name(fun).is_none() && constructed_variant(fun).is_none() {
                        stack.push(Item::ToProcess(fun));
                    }
                }
                // The pipeline step `x |> echo`, which prints the value of the last step.
                TypedExpr::Echo { expression: None, message: None, .. } => {
                    let value = WasmOp::LocalGet(scope.get(&PIPE_VARIABLE.into()));
                    computed.push(WasmOp::AEcho { value: Box::new(value) });
                }
                TypedExpr::Echo { expression: Some(value), message: None, .. } => {
                    stack.push(Item::ToAssemble(expr));
                    stack.push(Item::ToProcess(value));
                }
                TypedExpr::Todo { message: Some(message), .. } | TypedExpr::Panic { message: Some(message), .. } => {
                    stack.push(Item::ToAssemble(expr));
                    stack.push(Item::ToProcess(message));
                }
                // The default messages are the same as in JavaScript.
                TypedExpr::Todo { message: None, .. } => computed.push(WasmOp::APanic {
                    kind: WasmPanicKind::Todo,
                    message: Box::new(WasmOp::AConstString(
                        "`todo` expression evaluated. This code has not yet been implemented.".into(),
                    )),
                }),
                TypedExpr::Panic { message: None, .. } => computed.push(WasmOp::APanic {
                    kind: WasmPanicKind::Panic,
                    message: Box::new(WasmOp::AConstString("`panic` expression evaluated.".into())),
                }),
                _ => computed.push(WasmOp::NotImplemented),
            },
            Item::ToAssemble(expr) => match expr {
                TypedExpr::BinOp { operator, .. } => {
                    let right = computed.pop().expect("right operand should already be computed");
                    let left = computed.pop().expect("left operand should already be computed");
                    computed.push(binop_to_op(operator, left, right));
                }
                TypedExpr::Tuple { elements, .. } => {
                    let elements = computed.split_off(computed.len() - elements.len());
                    computed.push(WasmOp::ATuple(elements));
                }
                TypedExpr::TupleIndex { index, .. } => {
                    let tuple = computed.pop().expect("tuple should already be computed");
                    computed.push(WasmOp::ATupleGet { tuple: Box::new(tuple), index: *index });
                }
                TypedExpr::RecordAccess { index, .. } | TypedExpr::PositionalAccess { index, .. } => {
                    let record = computed.pop().expect("record should already be computed");
                    computed.push(WasmOp::ARecordGet { record: Box::new(record), index: *index });
                }
                TypedExpr::NegateBool { .. } => {
                    let value = computed.pop().expect("negated value should already be computed");
                    computed.push(not(value));
                }
                TypedExpr::NegateInt { .. } => {
                    let value = computed.pop().expect("negated value should already be computed");
                    computed.push(WasmOp::ABinOp {
                        kind: ABinOpKind::SubInt,
                        left: Box::new(WasmOp::AInt(0)),
                        right: Box::new(value),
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
                    let call = match (module_function_name(fun), constructed_variant(fun)) {
                        (_, Some(variant)) => WasmOp::ARecord { variant, fields: arguments },
                        (Some(name), None) => WasmOp::Call { function: name, arguments, is_tail: false },
                        (None, None) => {
                            let function = computed.pop().expect("called function should already be computed");
                            WasmOp::CallValue { function: Box::new(function), arguments, is_tail: false }
                        }
                    };
                    computed.push(call);
                }
                TypedExpr::Echo { .. } => {
                    let value = computed.pop().expect("echoed value should already be computed");
                    computed.push(WasmOp::AEcho { value: Box::new(value) });
                }
                TypedExpr::Todo { .. } | TypedExpr::Panic { .. } => {
                    let message = computed.pop().expect("message should already be computed");
                    let kind = match expr {
                        TypedExpr::Todo { .. } => WasmPanicKind::Todo,
                        _ => WasmPanicKind::Panic,
                    };
                    computed.push(WasmOp::APanic { kind, message: Box::new(message) });
                }
                _ => unreachable!("only compound expressions push ToAssemble items"),
            },
        }
    }

    computed.pop().expect("expression_to_op should produce exactly one WasmOp")
}

/// The type checker adds the fields that don't change to the arguments. They read
/// the record from a variable, which it names if the code doesn't have one.
fn record_update_to_op(
    assigned: Option<(&EcoString, &TypedExpr)>,
    constructor: &TypedExpr,
    arguments: &[TypedCallArg],
    scope: &mut Scope,
    block_ids: &mut BlockIds,
) -> WasmOp {
    let Some(variant) = constructed_variant(constructor) else {
        return WasmOp::NotImplemented;
    };
    let id = assigned.map(|_| block_ids.next());
    let visible_outside = scope.visible.clone();
    let assignment = assigned.map(|(name, record)| {
        let value = Box::new(expression_to_op(record, scope, block_ids));
        WasmOp::LocalSet { local: scope.define(name), value }
    });
    let fields = arguments.iter()
        .map(|argument| expression_to_op(&argument.value, scope, block_ids))
        .collect();
    scope.visible = visible_outside;

    let record = WasmOp::ARecord { variant, fields };
    match (id, assignment) {
        (Some(id), Some(assignment)) => WasmOp::Block { id, ops: vec![assignment, record] },
        _ => record,
    }
}

/// Variables defined by the statements are not visible after the block.
fn block_to_op(statements: &[Statement<Arc<Type>, TypedExpr>], scope: &mut Scope, block_ids: &mut BlockIds) -> WasmOp {
    let id = block_ids.next();
    let visible_outside = scope.visible.clone();
    let mut ops = vec![];
    for (index, statement) in statements.iter().enumerate() {
        let is_last = index + 1 == statements.len();
        statement_to_ops(statement, is_last, &mut ops, scope, block_ids);
    }
    scope.visible = visible_outside;

    WasmOp::Block { id, ops }
}

/// The type checker turns the steps into assignments to a variable, which each
/// step shadows and the next one reads.
fn pipeline_to_op<'a>(
    steps: impl Iterator<Item = &'a TypedPipelineAssignment>,
    finally: &TypedExpr,
    scope: &mut Scope,
    block_ids: &mut BlockIds,
) -> WasmOp {
    let id = block_ids.next();
    let visible_outside = scope.visible.clone();
    let mut ops = vec![];
    for step in steps {
        let value = expression_to_op(&step.value, scope, block_ids);
        ops.push(match step.value.as_ref() {
            // It results in the value of the step before, which stays in its variable.
            TypedExpr::Echo { expression: None, .. } => value,
            _ => WasmOp::LocalSet { local: scope.define(&step.name), value: Box::new(value) },
        });
    }
    ops.push(expression_to_op(finally, scope, block_ids));
    scope.visible = visible_outside;

    WasmOp::Block { id, ops }
}

/// Names the variable that holds a subject. Variables written in Gleam can't
/// start with an underscore, so it can't clash with them.
const SUBJECT_VARIABLE: &str = "_subject";

/// Names the variables that hold a part of a subject, such as the rest of a string.
const PART_VARIABLE: &str = "_part";

/// Follows the decision tree that the compiler made from the patterns.
struct CaseLowering<'a> {
    clauses: &'a [TypedClause],
    /// Where each variable of the decision tree is stored, by its id.
    locals: HashMap<usize, WasmLocal>,
}

/// The variable that holds the value to match on, which is stored first if needed.
fn subject_to_local(
    subject: &TypedExpr,
    ops: &mut Vec<WasmOp>,
    scope: &mut Scope,
    block_ids: &mut BlockIds,
) -> WasmLocal {
    match expression_to_op(subject, scope, block_ids) {
        // It already is in a variable, and variables never change.
        WasmOp::LocalGet(local) => local,
        value => {
            let local = scope.define(&SUBJECT_VARIABLE.into());
            ops.push(WasmOp::LocalSet { local: local.clone(), value: Box::new(value) });
            local
        }
    }
}

fn case_to_op(
    subjects: &[TypedExpr],
    clauses: &[TypedClause],
    compiled_case: &CompiledCase,
    scope: &mut Scope,
    block_ids: &mut BlockIds,
) -> WasmOp {
    let id = block_ids.next();
    let visible_outside = scope.visible.clone();
    let mut ops = vec![];
    let mut locals = HashMap::new();
    for (subject, variable) in subjects.iter().zip(&compiled_case.subject_variables) {
        let local = subject_to_local(subject, &mut ops, scope, block_ids);
        let _ = locals.insert(variable.id, local);
    }
    let mut case = CaseLowering { clauses, locals };
    ops.push(case.decision_to_op(&compiled_case.tree, scope, block_ids));
    scope.visible = visible_outside;

    WasmOp::Block { id, ops }
}

impl CaseLowering<'_> {
    fn local(&self, variable: &Variable) -> WasmLocal {
        self.locals.get(&variable.id).expect("a variable must be stored before it is matched on").clone()
    }

    fn decision_to_op(&mut self, decision: &Decision, scope: &mut Scope, block_ids: &mut BlockIds) -> WasmOp {
        match decision {
            Decision::Run { body } => self.body_to_op(body, scope, block_ids),
            Decision::Switch { var, choices, fallback, fallback_check } => {
                let last_check = match fallback_check {
                    FallbackCheck::RuntimeCheck { check } => Some(check.as_ref()),
                    FallbackCheck::InfiniteCatchAll | FallbackCheck::CatchAll { .. } => None,
                };
                if !choices.iter().map(|(check, _)| check).chain(last_check).all(|check| is_implemented(check)) {
                    return WasmOp::NotImplemented;
                }
                let mut branches = vec![];
                for (check, decision) in choices {
                    let condition = self.check_to_op(check, var);
                    branches.push((condition, self.branch_to_op(Some(check), var, decision, scope, block_ids)));
                }
                // One of the patterns always matches, so the last one isn't checked.
                let fallback = self.branch_to_op(last_check, var, fallback, scope, block_ids);
                branches.into_iter().rev().fold(fallback, |else_, (condition, then)| WasmOp::AIf {
                    condition: Box::new(condition),
                    then: Box::new(then),
                    else_: Box::new(else_),
                })
            }
            Decision::Guard { guard, if_true, if_false } => {
                let clause = self.clause(*guard);
                let guard = clause.guard.as_ref().expect("a clause with a guard decision must have a guard");

                // The guard can use the variables of the pattern, but what runs
                // when it is false belongs to other clauses.
                let id = (!if_true.bindings.is_empty()).then(|| block_ids.next());
                let visible_outside = scope.visible.clone();
                let mut ops = self.bindings_to_ops(if_true, scope);
                let condition = guard_to_op(guard, scope);
                let then = expression_to_op(&clause.then, scope, block_ids);
                scope.visible = visible_outside;
                let else_ = self.decision_to_op(if_false, scope, block_ids);
                let if_ = WasmOp::AIf {
                    condition: Box::new(condition),
                    then: Box::new(then),
                    else_: Box::new(else_),
                };
                match id {
                    Some(id) => {
                        ops.push(if_);
                        WasmOp::Block { id, ops }
                    }
                    None => if_,
                }
            }
            // The type checker rejects a `case` that doesn't cover every value.
            Decision::Fail => WasmOp::Trap,
        }
    }

    /// The rest of the tree after the variable passed the check. The parts of the
    /// value that it uses are stored first.
    fn branch_to_op(
        &mut self,
        check: Option<&RuntimeCheck>,
        variable: &Variable,
        decision: &Decision,
        scope: &mut Scope,
        block_ids: &mut BlockIds,
    ) -> WasmOp {
        let visible_outside = scope.visible.clone();
        let mut ops = check
            .map(|check| self.used_parts_to_ops(check, variable, decision, scope))
            .unwrap_or_default();
        if ops.is_empty() {
            return self.decision_to_op(decision, scope, block_ids);
        }

        let id = block_ids.next();
        ops.push(self.decision_to_op(decision, scope, block_ids));
        scope.visible = visible_outside;

        WasmOp::Block { id, ops }
    }

    /// Stores the parts of the value that the rest of the tree uses.
    fn used_parts_to_ops(
        &mut self,
        check: &RuntimeCheck,
        variable: &Variable,
        decision: &Decision,
        scope: &mut Scope,
    ) -> Vec<WasmOp> {
        let mut parts = self.parts_of(check, variable);
        parts.retain(|(part, _)| uses_variable(decision, part));
        parts.into_iter().map(|(part, value)| {
            let local = scope.define(&PART_VARIABLE.into());
            let _ = self.locals.insert(part.id, local.clone());
            WasmOp::LocalSet { local, value: Box::new(value) }
        }).collect()
    }

    /// The parts that a value is known to have once it passed the check, and how
    /// to get them.
    fn parts_of<'c>(&self, check: &'c RuntimeCheck, variable: &Variable) -> Vec<(&'c Variable, WasmOp)> {
        let value = || Box::new(WasmOp::LocalGet(self.local(variable)));
        match check {
            RuntimeCheck::Tuple { elements, .. } => elements.iter().zip(0..)
                .map(|(element, index)| (element, WasmOp::ATupleGet { tuple: value(), index }))
                .collect(),
            RuntimeCheck::Variant { fields, .. } => fields.iter().zip(0..)
                .map(|(field, index)| (field, WasmOp::ARecordGet { record: value(), index }))
                .collect(),
            RuntimeCheck::NonEmptyList { first, rest } => vec![
                (first, WasmOp::AListFirst(value())),
                (rest, WasmOp::AListRest(value())),
            ],
            RuntimeCheck::StringPrefix { prefix, rest } => vec![(rest, WasmOp::AStringAfterPrefix {
                string: value(),
                prefix: convert_string_escape_chars(prefix).into(),
            })],
            _ => vec![],
        }
    }

    /// Whether the variable passes the check.
    fn check_to_op(&self, check: &RuntimeCheck, variable: &Variable) -> WasmOp {
        let value = Box::new(WasmOp::LocalGet(self.local(variable)));
        let expected = match check {
            RuntimeCheck::Int { int_value } => WasmOp::AInt(to_int(int_value)),
            RuntimeCheck::Float { float_value } => WasmOp::AFloat(float_value.value()),
            RuntimeCheck::String { value } => {
                WasmOp::AConstString(convert_string_escape_chars(value).into())
            }
            // `True` is the first variant of `Bool`.
            RuntimeCheck::Variant { index, .. } if variable.type_.is_bool() => WasmOp::ABool(*index == 0),
            RuntimeCheck::Variant { match_, index, .. } => return WasmOp::ARecordIsVariant {
                record: value,
                variant: WasmVariant {
                    name: match_.variant_name().to_string(),
                    index: *index,
                    labels: vec![],
                },
            },
            RuntimeCheck::StringPrefix { prefix, .. } => return WasmOp::AStringStartsWith {
                string: value,
                prefix: convert_string_escape_chars(prefix).into(),
            },
            RuntimeCheck::EmptyList => return WasmOp::AListIsEmpty(value),
            RuntimeCheck::NonEmptyList { .. } => return not(WasmOp::AListIsEmpty(value)),
            _ => return WasmOp::NotImplemented,
        };
        WasmOp::ABinOp { kind: ABinOpKind::Eq, left: value, right: Box::new(expected) }
    }

    fn clause(&self, index: usize) -> &TypedClause {
        self.clauses.get(index).expect("a decision must lead to an existing clause")
    }

    /// Stores the variables of the pattern.
    fn bindings_to_ops(&self, body: &Body, scope: &mut Scope) -> Vec<WasmOp> {
        body.bindings.iter().map(|(name, value)| {
            let value = match value {
                BoundValue::Variable(variable) => WasmOp::LocalGet(self.local(variable)),
                BoundValue::LiteralString(value) => {
                    WasmOp::AConstString(convert_string_escape_chars(value).into())
                }
                BoundValue::StringSlice { subject, prefix } => WasmOp::AStringAfterPrefix {
                    string: Box::new(WasmOp::LocalGet(self.local(subject))),
                    prefix: convert_string_escape_chars(prefix).into(),
                },
                BoundValue::LiteralInt(_)
                | BoundValue::LiteralFloat(_)
                | BoundValue::BitArraySlice { .. } => WasmOp::NotImplemented,
            };
            WasmOp::LocalSet { local: scope.define(name), value: Box::new(value) }
        }).collect()
    }

    /// Stores the variables of the pattern and runs the code of the clause.
    fn body_to_op(&self, body: &Body, scope: &mut Scope, block_ids: &mut BlockIds) -> WasmOp {
        let then = &self.clause(body.clause_index).then;
        if body.bindings.is_empty() {
            return expression_to_op(then, scope, block_ids);
        }

        let id = block_ids.next();
        let visible_outside = scope.visible.clone();
        let mut ops = self.bindings_to_ops(body, scope);
        ops.push(expression_to_op(then, scope, block_ids));
        scope.visible = visible_outside;

        WasmOp::Block { id, ops }
    }
}

fn guard_to_op(guard: &TypedClauseGuard, scope: &mut Scope) -> WasmOp {
    match guard {
        ClauseGuard::Block { value, .. } => guard_to_op(value, scope),
        ClauseGuard::BinaryOperator { operator, left, right, .. } => {
            let left = guard_to_op(left, scope);
            let right = guard_to_op(right, scope);
            binop_to_op(operator, left, right)
        }
        ClauseGuard::Not { expression, .. } => not(guard_to_op(expression, scope)),
        ClauseGuard::Var { name, .. } => WasmOp::LocalGet(scope.get(name)),
        ClauseGuard::Constant(constant) => constant_value_to_op(constant),
        ClauseGuard::TupleIndex { tuple, index, .. } => WasmOp::ATupleGet {
            tuple: Box::new(guard_to_op(tuple, scope)),
            index: *index,
        },
        ClauseGuard::FieldAccess { container, index: Some(index), .. } => WasmOp::ARecordGet {
            record: Box::new(guard_to_op(container, scope)),
            index: *index,
        },
        ClauseGuard::ModuleSelect { module_name, label, .. } => {
            WasmOp::ConstantGet(wasm_name(module_name, label))
        }
        ClauseGuard::FieldAccess { index: None, .. }
        | ClauseGuard::Invalid { .. } => WasmOp::NotImplemented,
    }
}

fn is_implemented(check: &RuntimeCheck) -> bool {
    match check {
        RuntimeCheck::Int { .. }
        | RuntimeCheck::Float { .. }
        | RuntimeCheck::String { .. }
        | RuntimeCheck::StringPrefix { .. }
        | RuntimeCheck::Tuple { .. }
        | RuntimeCheck::Variant { .. }
        | RuntimeCheck::EmptyList
        | RuntimeCheck::NonEmptyList { .. } => true,
        RuntimeCheck::BitArray { .. } => false,
    }
}

/// Whether the decision checks the variable or binds it to a name.
fn uses_variable(decision: &Decision, variable: &Variable) -> bool {
    let is_bound_by = |body: &Body| body.bindings.iter().any(|(_, value)| match value {
        BoundValue::Variable(bound)
        | BoundValue::BitArraySlice { bit_array: bound, .. }
        | BoundValue::StringSlice { subject: bound, .. } => bound.id == variable.id,
        BoundValue::LiteralString(_) | BoundValue::LiteralInt(_) | BoundValue::LiteralFloat(_) => false,
    });
    match decision {
        Decision::Run { body } => is_bound_by(body),
        Decision::Guard { if_true, if_false, .. } => is_bound_by(if_true) || uses_variable(if_false, variable),
        Decision::Switch { var, choices, fallback, fallback_check } => {
            // Even without choices, the only possible check can have parts to get.
            let is_read = !choices.is_empty()
                || matches!(fallback_check, FallbackCheck::RuntimeCheck { .. });
            (var.id == variable.id && is_read)
                || choices.iter().any(|(_, decision)| uses_variable(decision, variable))
                || uses_variable(fallback, variable)
        }
        Decision::Fail => false,
    }
}

fn arguments_to_wasm(arguments: &[TypedArg]) -> Vec<WasmFunctionArg> {
    arguments.iter().map(|arg| {
        let name = arg.get_variable_name()
            .map(|n| n.to_string())
            .unwrap_or_else(|| "_".to_string());
        WasmFunctionArg { name, type_: wasm_value_type_of(&arg.type_) }
    }).collect()
}

fn closure_to_op(
    arguments: &[TypedArg],
    body: &[Statement<Arc<Type>, TypedExpr>],
    type_: &Type,
    scope: &mut Scope,
    block_ids: &mut BlockIds,
) -> WasmOp {
    let (_, return_type) = type_.fn_types().expect("an anonymous function must have a function type");

    let visible_outside = scope.visible.clone();
    scope.captures.push(vec![]);
    scope.define_arguments(arguments);
    let mut body = block_to_op(body, scope, block_ids);
    body.mark_tail_calls();
    let captures = scope.captures.pop().expect("the captures of this function were pushed above");
    scope.visible = visible_outside;

    WasmOp::Closure {
        captures,
        arguments: arguments_to_wasm(arguments),
        return_type: wasm_value_type_of(&return_type),
        body: Box::new(body),
    }
}

fn function_to_op(module: &EcoString, func: &Function<Arc<Type>, TypedExpr>) -> WasmOp {
    let (_, name) = func.name.as_ref().expect("A module's function must be named");

    // It is used even if there is a Gleam body too.
    if let Some((external_module, external_function, _)) = &func.external_webassembly {
        let arguments = func.arguments.iter().map(|argument| ExternalArgument::new(&argument.type_));
        let supported = "the type checker rejects externals with other types";
        return WasmOp::ExternalFunction {
            external: External {
                gleam_function: wasm_name(module, name),
                module: external_module.to_string(),
                function: external_function.to_string(),
                arguments: arguments.collect::<Option<_>>().expect(supported),
                result: ExternalType::new(&func.return_type).expect(supported),
            },
            arguments: arguments_to_wasm(&func.arguments),
            return_type: wasm_value_type_of(&func.return_type),
        };
    }

    let mut scope = Scope::new();
    scope.define_arguments(&func.arguments);
    let mut body = block_to_op(&func.body, &mut scope, &mut BlockIds::new());
    body.mark_tail_calls();

    WasmOp::Function {
        name: wasm_name(module, name),
        arguments: arguments_to_wasm(&func.arguments),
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
        Constant::Tuple { elements, .. } => {
            WasmOp::ATuple(elements.iter().map(constant_value_to_op).collect())
        }
        Constant::BitArray { segments, .. } => WasmOp::ABitArray(
            segments.iter().map(|segment| segment_to_wasm(segment, constant_value_to_op)).collect(),
        ),
        // The type checker allows no other operators in constants.
        Constant::BinaryOperator { operator: BinOp::Concatenate, left, right, .. } => WasmOp::ABinOp {
            kind: ABinOpKind::Concatenate,
            left: Box::new(constant_value_to_op(left)),
            right: Box::new(constant_value_to_op(right)),
        },
        Constant::Record { name, type_, .. } if type_.is_bool() => WasmOp::ABool(name == "True"),
        Constant::Record { type_, .. } if type_.is_nil() => WasmOp::ANil,
        Constant::Record { record_constructor: Some(constructor), arguments, type_, .. } => {
            match (variant_of(&constructor.variant), arguments) {
                (Some(variant), Some(arguments)) => WasmOp::ARecord {
                    variant,
                    fields: arguments.iter().map(|argument| constant_value_to_op(&argument.value)).collect(),
                },
                (Some(variant), None) => constructor_to_op(variant, type_),
                (None, _) => WasmOp::NotImplemented,
            }
        }
        Constant::Var { constructor: Some(constructor), .. } => match &constructor.variant {
            ValueConstructorVariant::ModuleConstant { module, name, .. } => {
                WasmOp::ConstantGet(wasm_name(module, name))
            }
            ValueConstructorVariant::ModuleFn { module, name, .. } => {
                function_ref(module, name, &constructor.type_)
            }
            _ => WasmOp::NotImplemented,
        },
        _ => WasmOp::NotImplemented,
    }
}

fn constant_to_op(module: &EcoString, constant: &TypedModuleConstant) -> WasmOp {
    WasmOp::Constant {
        name: wasm_name(module, &constant.name),
        type_: wasm_value_type_of(&constant.type_),
        value: Box::new(constant_value_to_op(&constant.value)),
    }
}

/// The `WasmOp` trees of the module: first every constant and then every function. Those that can't
/// run on WebAssembly are left out, because they need a function that only has externals of other
/// targets. Everything that uses one of them is left out as well, so nothing can refer to it.
pub fn module_to_ops(module: &TypedModule) -> Vec<WasmOp> {
    let constants = module.definitions.constants.iter()
        .filter(|constant| constant.implementations.supports(Target::WebAssembly))
        .map(|constant| constant_to_op(&module.name, constant));
    let functions = module.definitions.functions.iter()
        .filter(|function| function.implementations.supports(Target::WebAssembly))
        .map(|function| function_to_op(&module.name, function));
    constants.chain(functions).collect()
}

/// The module as a fragment of a program. `link` in `link.rs` joins them.
///
/// Panics when something in the module isn't implemented yet.
pub fn module_to_fragment(module: &TypedModule) -> Fragment {
    let wat = lower_module(&module.name, &module_to_ops(module));
    Fragment {
        module: module.name.clone(),
        code: wat.to_string(),
        links: Links {
            externals: wat.externals(),
            used_functions: wat.used_functions.into_iter().collect(),
        },
    }
}

/// The text of the `WasmOp` trees of the module, separated by blank lines. It is pseudo code,
/// which only the tests use.
pub fn module_to_op_string(module: &TypedModule) -> String {
    let arena = DocumentArena::new();
    module_to_ops(module)
        .into_iter()
        .map(|op| op.to_doc(&arena).to_pretty_string(80))
        .collect::<Vec<_>>()
        .join("\n\n")
}
