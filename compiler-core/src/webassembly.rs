use std::{collections::HashMap, ops::Deref, sync::{Arc, Mutex}};
use num_bigint::BigInt;
use crate::{
    ast::{Pattern, TypedExpr}, build::Module, codegen::WebAssembly, exhaustiveness::{Decision, RuntimeCheck}, type_::{Type, fields}
};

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
    DebugUnhandledExpr,
}

fn extract_vars<'a>(pattern: &'a Pattern<Arc<Type>>) -> Vec<(String, Arc<Type>)> {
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

fn handle_case<'a>(case_expr: &'a TypedExpr) -> SExprInternal<'a> {


    if let TypedExpr::Case {
        location,
        type_,
        subjects,
        clauses,
        compiled_case
    } = case_expr {
        let block_id = get_block_id();
        let locals = {
            let mut tmp: Vec<(String, Arc<Type>)> = vec![];
            for clause in clauses.iter() {
                let patterns = &clause.pattern;
                for pattern in patterns.iter() {
                    let mut cur_vars = extract_vars(pattern);
                    tmp.append(&mut cur_vars);
                }
            }

            tmp
        };

        let sub_vars = {
            let mut sub_vars: HashMap<usize, Vec<usize>> = HashMap::new();
            for (i, sub_var) in compiled_case.subject_variables.iter().enumerate() {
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

            let mut stack = vec![&compiled_case.tree];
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
        };


        enum WrappedDecision<'a> {
            ToProcess(&'a Decision),
            ToAssemble(&'a Decision)
        }


        let handle_body = |body: &crate::exhaustiveness::Body| -> SExprInternal<'a> {
            let block_id = get_block_id();
            let mut block_body = vec![];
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
                locals: vec![],
                body: block_body
            }
        };

        let handle_runtime_check = |check: &RuntimeCheck, var: usize| {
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
                            computed.push(handle_body(body));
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
                                    then: Box::new(handle_body(if_true)),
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

                                let mut inner_block_body = handle_runtime_check(check, var.id);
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
            locals,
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
            let wat = handle_case(expr);
            let wat = format!("{:#?}", wat);
            return wat;
        }
        "n/a".into()
    }
}


