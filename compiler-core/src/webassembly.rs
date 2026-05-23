// TODO:
// 1. Check the order of values, when creating records
// 2. let assert with never explicitly matched value

use std::{fmt::Debug, ops::Deref};
use ecow::EcoString;
use crate::{
    ast::TypedExpr, build::Module, codegen::WebAssembly
};

#[derive(Debug, Clone)]
enum AssemblyInstr {
    Int(i64),
    Float(f64),
    Record {
        variant: u16,
        size: u16,
    },
    LocalVar,

    CheckVariant {
        index: u16,
        var_offset: Vec<u16>,
    },
    Block(u16),
    BlockEnd,
    BreakBlock(u16),
    BindToLocal(EcoString, Vec<u16>),

    SplitStatement,
    OtherConst,
}

type Assignment = crate::ast::Assignment<std::sync::Arc<crate::type_::Type>, TypedExpr>;
fn handle_assignment<'a>(
    assignment: &'a Assignment
) -> (impl Debug, Vec<AssemblyInstr>) {

    use crate::ast::Pattern;
    use crate::type_::Type;
    use std::sync::Arc;

    #[derive(Debug, Clone)]
    enum Debugs<'a> {
        LocalVar(&'a EcoString)
    }

    let var_names: Vec<Debugs<'a>> = {
        let mut var_names: Vec<Debugs<'a>> = vec![];
        let mut stack: Vec<&Pattern<Arc<Type>>> = vec![&assignment.pattern];

        while let Some(pattern) = stack.pop() {
            match pattern {
                crate::ast::Pattern::Variable {
                    location,
                    name,
                    type_,
                    origin
                } => {
                    var_names.push(Debugs::LocalVar(name));
                }
                crate::ast::Pattern::Constructor {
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
                _ => {
                    todo!("@@@ Other patterns")
                }
            }
        }
        var_names
    };

    let value: Vec<AssemblyInstr> = {
        let mut instr = vec![];
        let mut stack: Vec<&TypedExpr> = vec![&assignment.value];

        while let Some(expr) = stack.pop() {

            match expr {
                TypedExpr::Int {
                    location,
                    type_,
                    value,
                    int_value
                } => {
                    let val = value.parse::<i64>();
                    let val = val.expect("@@@ Can't parse value to i64");
                    instr.push(AssemblyInstr::Int(val));
                }
                TypedExpr::Float { location,
                    type_,
                    value,
                    float_value
                } => {
                    instr.push(AssemblyInstr::Float(float_value.value()));
                }
                TypedExpr::Var {
                    location,
                    constructor,
                    name
                } => {
                    match &constructor.variant {
                        crate::type_::ValueConstructorVariant::Record {
                            name,
                            arity,
                            field_map,
                            location,
                            module,
                            variants_count,
                            variant_index,
                            documentation
                        } => {
                            instr.push(AssemblyInstr::Record {
                                variant: *variant_index,
                                size: *arity,
                            });
                        }

                        crate::type_::ValueConstructorVariant::LocalVariable {
                            location,
                            origin
                        } => {
                            instr.push(AssemblyInstr::LocalVar);
                        }

                        _ => {
                            todo!("@@@ Handle other types or constructors {:#?}", constructor.variant)
                        }
                    }
                }
                TypedExpr::Call {
                    location,
                    type_,
                    fun,
                    arguments,
                    open_parenthesis
                } => {
                    stack.push(fun);
                    for arg in arguments.iter() {
                        stack.push(&arg.value);
                    }
                }
                _ => {
                    todo!("@@@ Handle other expressions {:#?}", expr)
                }
            }
        }

        instr
    };

    let check = {
        struct SubjectVar<'a> {
            id: usize,
            value_offset_path: Vec<u16>,
            name: Option<&'a EcoString>,
        }

        let mut block_id: u16 = 0;
        let mut get_block_id = || {
            let res = block_id;
            block_id += 1;
            res
        };

        type RuntimeCheckData = (u16, Vec<u16>);
        enum WrappedDecision<'a> {
            CloseBlock,
            TheDecision {
                runtime_check: Option<RuntimeCheckData>,
                decision: &'a crate::exhaustiveness::Decision,
            }
        }

        let subject_vars: Vec<SubjectVar<'a>> = assignment.compiled_case.subject_variables
            .iter().map(|x| {
                SubjectVar {
                    id: x.id,
                    value_offset_path: vec![x.id as u16],
                    name: None,
                }
            })
        .collect();
        let subject_vars = std::cell::RefCell::new(subject_vars);

        let mut stack = vec![
            WrappedDecision::CloseBlock,
            WrappedDecision::TheDecision {
                runtime_check: None,
                decision: &assignment.compiled_case.tree,
            },
        ];
        let mut instr = vec![AssemblyInstr::Block(get_block_id())];

        use crate::exhaustiveness::RuntimeCheck;
        let do_check = |check: &RuntimeCheck, var: usize|
            -> RuntimeCheckData {
                let mut subject_vars = subject_vars.borrow_mut();
                let var = 'the_var: {
                    for subject_var in subject_vars.iter() {
                        if subject_var.id == var {
                            break 'the_var subject_var;
                        }
                    }
                    unreachable!("@@@ Should always find the subject var")
                };

                match check {
                    RuntimeCheck::Variant {
                        match_,
                        index,
                        labels,
                        fields
                    } => {
                        let mut new_vars = fields.iter().enumerate()
                            .map(|(index, f)| {
                                let mut path = var.value_offset_path.clone();
                                path.push(index as u16);
                                SubjectVar {
                                    id: f.id,
                                    value_offset_path: path,
                                    name: None,
                                }
                            });

                        let res = (
                            *index as u16,
                            var.value_offset_path.clone()
                        );

                        let mut new_vars = new_vars.collect();
                        subject_vars.append(&mut new_vars);

                        res
                    }
                    _ => {
                        todo!("@@@ Handle other checks {:#?}", check)
                    }
                }
            };

        while let Some(decision) = stack.pop() {

            match decision {
                WrappedDecision::CloseBlock => {
                    instr.push(AssemblyInstr::BlockEnd);
                }
                WrappedDecision::TheDecision {
                    runtime_check,
                    decision,
                } => {
                    if let Some((index, var_offset)) = runtime_check {
                        instr.push(AssemblyInstr::Block(get_block_id()));
                        instr.push(AssemblyInstr::CheckVariant {
                            index: index,
                            var_offset: var_offset,
                        });
                        stack.push(WrappedDecision::CloseBlock);
                    }

                    match decision {
                        crate::exhaustiveness::Decision::Run {
                            body
                        } => {
                            for binding in body.bindings.iter() {
                                let (name, bound_value) = &binding;

                                match bound_value {
                                    crate::exhaustiveness::BoundValue::Variable(variable) => {
                                        for var in subject_vars.borrow().iter() {
                                            if var.id == variable.id {
                                                instr.push(AssemblyInstr::BindToLocal(name.clone(), var.value_offset_path.clone()));
                                                break;
                                            }
                                        }
                                    }
                                    _ => {
                                        todo!("@@@ Handle other kind of bindings {:#?}", bound_value)
                                    }
                                }
                            }
                            instr.push(AssemblyInstr::BreakBlock(0));
                        }
                        crate::exhaustiveness::Decision::Switch {
                            var,
                            choices,
                            fallback,
                            fallback_check
                        } => {
                            {
                                let runtime_check = {
                                    let check_ref = fallback_check.deref();
                                    match check_ref {
                                        crate::exhaustiveness::FallbackCheck::RuntimeCheck {
                                            check
                                        } => {
                                            do_check(check, var.id)
                                        }
                                        _ => {
                                            todo!("@@@ Handle the other checks {:#?}", check_ref)
                                        }
                                    }
                                };
                                stack.push(WrappedDecision::TheDecision{
                                    runtime_check: Some(runtime_check),
                                    decision: fallback.deref(),
                                });
                            }

                            for (check, decision) in choices.iter().rev() {
                                let runtime_check = do_check(check, var.id);
                                stack.push(WrappedDecision::TheDecision {
                                    runtime_check: Some(runtime_check),
                                    decision: decision,
                                });
                            }
                        }
                        _ => {
                            todo!("@@@ Handle decisions {:#?}", decision)
                        }
                    }
                }
            }


        }
        instr
    };

    let instr = {
        let mut value = value;
        let mut check = check;
        value.append(&mut check);
        value
    };

    (var_names, instr)
}

impl<'a> WebAssembly<'a> {
    pub fn analyze(
        module: &Module
    ) -> String {
        let mut info = String::new();
        for func in module.ast.definitions.functions.iter() {
            for statement in func.body.iter() {
                match statement {
                    crate::ast::Statement::Assignment(assignment) => {
                        let (debugs, value_instr) = handle_assignment(assignment);
                        info += &format!("debugs: {:?}\n", debugs);
                        info += &format!("value instr: {:?}\n", value_instr);
                    }
                    _ => {}
                }
            }
        }

        info
    }
}


