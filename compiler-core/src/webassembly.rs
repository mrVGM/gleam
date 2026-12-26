use std::fmt::Display;
use std::{collections::HashMap, ops::Deref, sync::{Arc, Mutex}};
use num_bigint::BigInt;
use crate::{
    ast::{Pattern, TypedExpr}, build::Module, codegen::WebAssembly, exhaustiveness::{Decision, RuntimeCheck, Variable}, type_::Type
};

pub mod wasm_value;
pub mod wasm_op;
pub mod expr;
pub mod link;
pub mod expr_scratch;

#[cfg(test)]
mod tests;

static BLOCK_COUNTER: Mutex<usize> = Mutex::new(1);

fn get_block_id() -> usize {
    let counter = &mut *BLOCK_COUNTER.lock().unwrap();
    let id = *counter;
    *counter = *counter + 1;
    id
}

fn big_int_to_i64(n: &BigInt) -> i64 {
    let n_str = n.to_string();
    let res = n_str.parse::<i64>().expect("@@@ Can't parse into i64");
    res
}

#[derive(Debug)]
enum RTCheckType {
    Int(i64),
    Float(f64),
    String(String),
    Variant(usize),
}

#[derive(Debug)]
enum SExprInternal<'a> {
    ConstInt(i64),
    ConstFloat(f64),
    ConstString(String),

    PushIntFromValueStack,
    PushFloatFromValueStack,
    PushAddressFromValueStack,

    DataAccess(usize),
    LocalSet(String),
    Block {
        id: usize,
        locals: Vec<(String, Arc<Type>)>,
        body: Vec<SExprInternal<'a>>,
    },
    If {
        then: Box<SExprInternal<'a>>,
        else_: Box<SExprInternal<'a>>,
    },
    Break(usize),
    BreakIf(usize),

    Guard,
    RuntimeCheck(RTCheckType),

    Nop,
    Trap,

    Unhandled(&'a TypedExpr),
}

impl Display for SExprInternal<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

        enum WrappedExpr<'a> {
            ToProcess(&'a SExprInternal<'a>),
            ToAssemble(&'a SExprInternal<'a>),
        }

        struct GenLines(Vec<String>);
        impl GenLines {
            fn indent(&mut self, indentation: u8) {
                let indent = "  ".repeat(indentation as usize);
                for line in self.0.iter_mut() {
                    *line = format!("{indent}{line}");
                }
            }
        }

        let to_proc = WrappedExpr::ToProcess(self);
        let mut stack: Vec<WrappedExpr> = vec![to_proc];
        let mut computed: Vec<GenLines> = vec![];

        while let Some(expr) = stack.pop() {
            match expr {
                WrappedExpr::ToProcess(sexpr_internal) => {
                    match sexpr_internal {
                        SExprInternal::ConstInt(i) => {
                            computed.push(GenLines(
                                vec![
                                    format!["(i64.const {i})"],
                                ]
                            ));
                        }
                        SExprInternal::ConstFloat(f) => {
                            computed.push(GenLines(
                                vec![
                                    format!["(f64.const {f})"],
                                ]
                            ));
                        }
                        SExprInternal::ConstString(s) => {
                            computed.push(GenLines(
                                vec![
                                    format!["(?string.const {s})"],
                                ]
                            ));
                        }
                        SExprInternal::PushIntFromValueStack => {
                            computed.push(GenLines(
                                vec![
                                    format!["?push.int"],
                                ]
                            ));
                        }
                        SExprInternal::PushFloatFromValueStack => {
                            computed.push(GenLines(
                                vec![
                                    format!["?push.float"],
                                ]
                            ));
                        }
                        SExprInternal::PushAddressFromValueStack => {
                            computed.push(GenLines(
                                vec![
                                    format!["?push.address"],
                                ]
                            ));
                        }
                        SExprInternal::DataAccess(offset) => {
                            computed.push(GenLines(
                                vec![
                                    format!["(?data.access {offset})"],
                                ]
                            ));
                        }
                        SExprInternal::LocalSet(name) => {
                            computed.push(GenLines(
                                vec![
                                    format!["(local.set {name})"],
                                ]
                            ));
                        }
                        SExprInternal::Block { id, locals, body } => {
                            stack.push(WrappedExpr::ToAssemble(sexpr_internal));
                            for x in body.iter() {
                                stack.push(WrappedExpr::ToProcess(x));
                            }
                        }
                        SExprInternal::If { then, else_ } => {
                            stack.push(WrappedExpr::ToAssemble(sexpr_internal));
                            stack.push(WrappedExpr::ToProcess(then));
                            stack.push(WrappedExpr::ToProcess(else_));
                        }
                        SExprInternal::Break(id) => {
                            computed.push(GenLines(
                                vec![
                                    format!["(break $bl_{id})"],
                                ]
                            ));
                        }
                        SExprInternal::BreakIf(id) => {
                            computed.push(GenLines(
                                vec![
                                    format!["(br_if $bl_{id})"],
                                ]
                            ));
                        }
                        SExprInternal::Guard => {
                            computed.push(GenLines(
                                vec![
                                    format!["guard"],
                                ]
                            ));
                        }
                        SExprInternal::RuntimeCheck(rtcheck_type) => {
                            match rtcheck_type {
                                RTCheckType::Int(i) => {
                                    computed.push(GenLines(
                                        vec![
                                            format!["(?check.int {i})"],
                                        ]
                                    ));
                                }
                                RTCheckType::Float(f) => {
                                    computed.push(GenLines(
                                        vec![
                                            format!["(?check.float f)"],
                                        ]
                                    ));
                                }
                                RTCheckType::String(s) => {
                                    computed.push(GenLines(
                                        vec![
                                            format!["(?check.string {s})"],
                                        ]
                                    ));
                                }
                                RTCheckType::Variant(variant) => {
                                    computed.push(GenLines(
                                        vec![
                                            format!["(?check.variant {variant})"],
                                        ]
                                    ));
                                }
                            }
                        }
                        SExprInternal::Nop => {
                            computed.push(GenLines(
                                vec![
                                    format!["nop"],
                                ]
                            ));
                        }
                        SExprInternal::Trap => {
                            computed.push(GenLines(
                                vec![
                                    format!["trap"],
                                ]
                            ));
                        }
                        SExprInternal::Unhandled(typed_expr) => {
                            computed.push(GenLines(
                                vec![
                                    format!["?unhandled.expr"],
                                ]
                            ));
                        }
                    }
                }
                WrappedExpr::ToAssemble(sexpr_internal) => {
                    match sexpr_internal {
                        SExprInternal::Block { id, locals, body } => {
                            let mut lines_local: Vec<_> =
                                locals.iter()
                                .map(|(name, type_)| {
                                    format!["(?local {name})"]
                                })
                                .collect();

                            let mut locals = GenLines(lines_local);
                            locals.indent(1);
                            let GenLines(mut locals) = locals;

                            let mut tmp = vec![
                                format!["(block $bl_{id}"]
                            ];
                            tmp.append(&mut locals);

                            let mut body = {
                                let mut tmp = vec![];
                                for _ in 0..body.len() {
                                    tmp.push(computed.pop().unwrap());
                                }
                                for item in tmp.iter_mut() {
                                    item.indent(1);
                                }
                                tmp
                            };

                            for item in body.into_iter() {
                                let GenLines(mut item) = item;
                                tmp.append(&mut item);
                            }
                            tmp.push(
                                format![")"]
                            );

                            computed.push(GenLines(tmp));
                        }

                        SExprInternal::If { then, else_ } => {
                            let mut then = computed.pop().unwrap();
                            let mut else_ = computed.pop().unwrap();

                            then.indent(1);
                            else_.indent(1);

                            let mut tmp = vec![
                                format!["(if"],
                            ];
                            tmp.append(&mut then.0);
                            tmp.append(&mut else_.0);
                            tmp.push(
                                format!(")"),
                            );

                            computed.push(GenLines(tmp));
                        }
                        _ => { }
                    }
                }
            }
        }

        let GenLines(res) = computed.pop().unwrap();

        for line in res.iter() {
            f.write_str(&format!["{line}\n"])?;
        }
        Ok(())
    }
}


fn extract_vars_from_pattern<'a>(pattern: &'a Pattern<Arc<Type>>) -> Vec<(String, Arc<Type>)> {
    let mut vars = vec![];

    let mut stack = vec![pattern];
    while let Some(pattern) = stack.pop() {
        match pattern {
            Pattern::Variable {
                location,
                name,
                type_,
                origin
            } => {
                let name = name.to_string();
                vars.push((name, Arc::clone(type_)));
            }
            Pattern::Constructor {
                location,
                name_location,
                name,
                arguments,
                module,
                constructor,
                spread,
                type_
            } => {
                for arg in arguments.iter() {
                    stack.push(&arg.value);
                }
            }

            Pattern::Discard { name, location, type_ } => {}
            Pattern::Int { location, value, int_value } => {}
            Pattern::Float { location, value, float_value } => {}
            Pattern::String { location, value } => {}

            _ => {
                todo!("@@@ Handle pattern {:#?}", pattern);
            }
        }
    }

    vars
}

fn extract_subvars_from_decision(
    initial: &Vec<Variable>,
    root: &Decision
) -> HashMap<usize, Vec<usize>> {
    let mut sub_vars: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, sub_var) in initial.iter().enumerate() {
        let _ = sub_vars.insert(sub_var.id, vec![i]);
    }

    let mut gen_subvars_from_runtime_checks = |var_id: usize, check: &RuntimeCheck| {
        let sub_var = sub_vars.get(&var_id).expect("@@@ Should be able to find it!").clone();
        match check {
            RuntimeCheck::Variant {
                match_,
                index,
                labels,
                fields
            } => {
                for (i, var) in fields.iter().enumerate() {
                    let mut new_address = sub_var.clone();
                    new_address.push(i);
                    let _ = sub_vars.insert(var.id, new_address);
                }
            }
            RuntimeCheck::Int { int_value } => {}
            RuntimeCheck::Float { float_value } => {}
            RuntimeCheck::String { value } => {}
            _ => {
                todo!("@@@ Handle other runtime checks {:#?}", check);
            }
        }
    };

    let mut stack = vec![root];
    while let Some(decision) = stack.pop() {
        if let Decision::Switch {
            var,
            choices,
            fallback,
            fallback_check
        } = decision {
            for (check, decision) in choices.iter() {
                gen_subvars_from_runtime_checks(var.id, &check);
                stack.push(&decision)
            }

            match fallback_check.deref() {
                crate::exhaustiveness::FallbackCheck::RuntimeCheck { check } => {
                    gen_subvars_from_runtime_checks(var.id, &check);
                }
                crate::exhaustiveness::FallbackCheck::CatchAll {
                    ignored_checks
                } => {
                    for check in ignored_checks.iter() {
                        gen_subvars_from_runtime_checks(var.id, &check);
                    }
                }
                crate::exhaustiveness::FallbackCheck::InfiniteCatchAll => { }
            }

            stack.push(fallback.deref());
        }
    }

    sub_vars
}

fn gen_case<'a>(case_expr: &'a TypedExpr) -> SExprInternal<'a> {
    if let TypedExpr::Case {
        location,
        type_,
        subjects,
        clauses,
        compiled_case
    } = case_expr {
        let block_id = get_block_id();
        let sub_vars = extract_subvars_from_decision(&compiled_case.subject_variables, &compiled_case.tree);

        enum WrappedDecision<'a> {
            ToProcess(&'a Decision),
            ToAssemble(&'a Decision)
        }

        let gen_body = |body: &crate::exhaustiveness::Body| -> SExprInternal<'a> {
            let block_id = get_block_id();
            let mut block_body = vec![];

            let locals = {
                let mut locals = vec![];
                let patterns = &clauses[body.clause_index].pattern;
                for pattern in patterns.iter() {
                    let mut tmp = extract_vars_from_pattern(pattern);
                    locals.append(&mut tmp);
                }

                locals
            };

            for (name, bound_value) in body.bindings.iter() {
                match bound_value {
                    crate::exhaustiveness::BoundValue::Variable(variable) => {
                        let local_var_type = 'var_type: {
                            for (local_name, type_) in locals.iter() {
                                if name.eq(local_name) {
                                    break 'var_type type_;
                                }
                            }
                            unreachable!("@@@ Should be able to find the local var")
                        };

                        let sub_var_address = {
                            let tmp = sub_vars.get(&variable.id);
                            match tmp {
                                Some(x) => x,
                                None => {
                                    unreachable!(
                                        "@@@ Should be able to find the sub var {:#?} {:#?}",
                                        variable,
                                        sub_vars,
                                    )
                                }
                            }
                        };

                        for accessor in sub_var_address.iter() {
                            block_body.push(SExprInternal::DataAccess(*accessor));
                        }

                        if local_var_type.is_int() {
                            block_body.push(SExprInternal::PushIntFromValueStack);
                        }
                        else if local_var_type.is_float() {
                            block_body.push(SExprInternal::PushFloatFromValueStack);
                        }
                        else {
                            block_body.push(SExprInternal::PushAddressFromValueStack);
                        }
                    }
                    crate::exhaustiveness::BoundValue::LiteralString(eco_string) => {
                        block_body.push(SExprInternal::ConstString(eco_string.into()));
                    }
                    crate::exhaustiveness::BoundValue::LiteralInt(big_int) => {
                        block_body.push(SExprInternal::ConstInt(big_int_to_i64(big_int)));
                    }
                    crate::exhaustiveness::BoundValue::LiteralFloat(eco_string) => {
                        let value = eco_string.parse::<f64>().expect("@@@ Can't parse into f64");
                        block_body.push(SExprInternal::ConstFloat(value));
                    }
                    crate::exhaustiveness::BoundValue::BitArraySlice { bit_array, read_action } => {
                        todo!("@@@ Handle Bit Arrays");
                    }
                }

                block_body.push(SExprInternal::LocalSet(name.into()));
            }

            let clause = &clauses[body.clause_index];
            let then = &clause.then;
            block_body.push(SExprInternal::Unhandled(then));

            SExprInternal::Block {
                id: block_id,
                locals: locals,
                body: block_body
            }
        };

        let gen_runtime_check = |check: &RuntimeCheck, var: usize| {
            let mut rt_check = vec![];
            let sub_var = sub_vars.get(&var).expect("@@@ Should be able to find it!");
            for accessor in sub_var.iter() {
                rt_check.push(SExprInternal::DataAccess(*accessor));
            }

            match check {
                RuntimeCheck::Int {
                    int_value
                } => {
                    let value = big_int_to_i64(int_value);
                    rt_check.push(
                        SExprInternal::RuntimeCheck(
                            RTCheckType::Int(value)
                        )
                    );
                }
                RuntimeCheck::Float {
                    float_value
                } => {
                    let value = float_value.value();
                    rt_check.push(
                        SExprInternal::RuntimeCheck(
                            RTCheckType::Float(value)
                        )
                    );
                }
                RuntimeCheck::String {
                    value
                } => {
                    rt_check.push(
                        SExprInternal::RuntimeCheck(
                            RTCheckType::String(value.into())
                        )
                    );
                }
                RuntimeCheck::Variant {
                    match_,
                    index,
                    labels,
                    fields
                } => {
                    rt_check.push(
                        SExprInternal::RuntimeCheck(
                            RTCheckType::Variant(*index)
                        )
                    );
                }
                _ => {
                    todo!("@@@ Handle runtime check {:#?}", check);
                }
            }

            rt_check
        };

        let mut stack = vec![WrappedDecision::ToProcess(&compiled_case.tree)];
        let mut computed: Vec<SExprInternal> = vec![];

        while let Some(decision) = stack.pop() {
            match decision {
                WrappedDecision::ToProcess(decision) => {
                    match decision {
                        Decision::Run { body } => {
                            computed.push(gen_body(body));
                        }
                        Decision::Guard {
                            guard,
                            if_true,
                            if_false
                        } => {
                            stack.push(WrappedDecision::ToAssemble(decision));
                            stack.push(WrappedDecision::ToProcess(if_false));
                        }
                        Decision::Switch {
                            var,
                            choices,
                            fallback,
                            fallback_check
                        } => {
                            stack.push(WrappedDecision::ToAssemble(decision));
                            for (runtime_check, decision) in choices.iter() {
                                stack.push(WrappedDecision::ToProcess(decision));
                            }
                            stack.push(WrappedDecision::ToProcess(fallback));
                        }
                        Decision::Fail => {
                            computed.push(SExprInternal::Trap);
                        }
                    }
                }
                WrappedDecision::ToAssemble(decision) => {
                    match decision {
                        Decision::Guard {
                            guard,
                            if_true,
                            if_false
                        } => {
                            let guard = 'the_guard: {
                                let clause = &clauses[*guard];
                                if let Some(guard) = &clause.guard {
                                    break 'the_guard guard;
                                }
                                unreachable!("@@@ Should have guard!")
                            };

                            let block_body = vec![
                                SExprInternal::Guard,
                                SExprInternal::If {
                                    then: Box::new(gen_body(if_true)),
                                    else_: Box::new(computed.pop().expect("@@@ Should find the computed else!")),
                                }
                            ];

                            computed.push(SExprInternal::Block {
                                id: get_block_id(),
                                locals: vec![],
                                body: block_body,
                            });
                        }
                        Decision::Switch {
                            var,
                            choices,
                            fallback,
                            fallback_check
                        } => {
                            let master_block_id = get_block_id();

                            let mut block_body = vec![];
                            for (check, _) in choices.iter() {
                                let inner_block_id = get_block_id();
                                let decision = computed.pop()
                                    .expect("@@@ Should find the computed decision");

                                let mut inner_block_body = gen_runtime_check(check, var.id);
                                inner_block_body.push(SExprInternal::BreakIf(inner_block_id));
                                inner_block_body.push(decision);
                                inner_block_body.push(SExprInternal::Break(master_block_id));

                                block_body.push(SExprInternal::Block {
                                    id: inner_block_id,
                                    locals: vec![],
                                    body: inner_block_body
                                });
                            }

                            {
                                let fallback_block_id = get_block_id();
                                let decision = computed.pop()
                                    .expect("@@@ Should find the computed decision");

                                let mut fallback_block_body = vec![
                                    decision,
                                    SExprInternal::Break(master_block_id),
                                ];

                                block_body.push(SExprInternal::Block {
                                    id: fallback_block_id,
                                    locals: vec![],
                                    body: fallback_block_body
                                });
                            }

                            computed.push(SExprInternal::Block {
                                id: master_block_id,
                                locals: vec![],
                                body: block_body
                            });
                        }
                        _ => unreachable!()
                    }
                }
            }
        }

        let block = computed.pop()
            .expect("@@@ Should have a single block computed!");

        let mut tmp: Vec<SExprInternal<'a>> = subjects.iter().map(|subject| {
            SExprInternal::Unhandled(subject)
        }).collect();
        tmp.push(block);

        return SExprInternal::Block {
            id: block_id,
            locals: vec![],
            body: tmp,
        };
    }

    unreachable!("@@@ Only case expressions should be passed!");
}

impl<'a> WebAssembly<'a> {
    pub fn analyze(
        module: &Module
    ) -> String {
        let case = 'the_case: {
            for fun in module.ast.definitions.functions.iter() {
                for statement in fun.body.iter() {
                    match statement {
                        crate::ast::Statement::Expression(expr) => {
                            match expr {
                                TypedExpr::Case { .. } => {
                                    break 'the_case Some(expr);
                                }
                                _ => { }
                            }
                        }
                        _ => { }
                    }
                }
            }
            None
        };
        if let Some(expr) = case {
            let wat = gen_case(expr);
            let wat = format!("{}", wat);
            return wat;
        }
        "n/a".into()
    }
}


