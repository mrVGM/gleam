//! Turns `WasmOp` into `WatOp`. This gives every value its place on the program stack, and
//! decides when values are retained and released.
//!
//! The code of every op leaves exactly one more value on the program stack, unless it never
//! returns, like a panic or a tail call.

use std::{collections::HashMap, mem};

use indexmap::{IndexMap, IndexSet};

use crate::webassembly::{
    wasm_op::{ABinOpKind, WasmFunctionArg, WasmLocal, WasmName, WasmOp},
    wat_op::{WatConstant, WatFunction, WatModule, WatOp},
};

/// Lowers the module with this name, from its constants and functions.
///
/// Panics when something in them isn't implemented yet, also in a function that nothing
/// calls. Only code after an op that never returns can contain anything.
pub fn lower_module(name: &str, ops: &[WasmOp]) -> WatModule {
    let mut module = ModuleLowering::default();
    let functions = ops.iter().map(|op| lower_function(op, &mut module)).collect();
    let ModuleLowering { strings, fixed_records, function_values } = module;
    WatModule { name: name.into(), strings, fixed_records, function_values, functions }
}

/// What the functions of a module need from its init, as in `WatModule`.
#[derive(Default)]
struct ModuleLowering {
    strings: IndexSet<String>,
    fixed_records: IndexSet<usize>,
    function_values: IndexMap<WasmName, Option<usize>>,
}

impl ModuleLowering {
    /// The index of the string literal with this text, which is added if the module doesn't have
    /// it yet.
    fn string(&mut self, text: &str) -> usize {
        let (index, _) = self.strings.insert_full(text.into());
        index
    }

    /// The index of the record without fields for the variant with this index, which is added if
    /// the module doesn't have it yet.
    fn record(&mut self, variant: usize) -> usize {
        let (index, _) = self.fixed_records.insert_full(variant);
        index
    }

    /// The index of this named function in the function values, where it is added if the module
    /// doesn't use it as a value yet.
    fn named_function(&mut self, function: &WasmName) -> usize {
        // The name identifies the function in the whole program.
        let string = self.string(&function.to_string());
        let (index, _) = self.function_values.insert_full(function.clone(), Some(string));
        index
    }
}

/// Adds what the function needs from the init to the module. Panics when something in the
/// function isn't implemented yet.
fn lower_function(op: &WasmOp, module: &mut ModuleLowering) -> WatFunction {
    match op {
        WasmOp::Function { name, arguments, return_type: _, body } => {
            let WasmOp::Block { id: _, ops } = body.as_ref() else {
                unreachable!("the body of a function is a block")
            };
            FunctionLowering::new(name, arguments, module).lower(ops)
        }
        WasmOp::Constant { name, .. } => not_implemented("constants", name),
        _ => unreachable!("a module has only constants and functions"),
    }
}

/// Something that is still to be done, in the order in which the code runs.
enum Step<'a> {
    /// Adds the code of an op, which leaves one more value on the program stack.
    Lower(&'a WasmOp),
    /// Adds the code that removes the newest value.
    Drop,
    /// Adds the code that prints the newest value.
    Echo,
    /// Adds the code that replaces the two newest values with the result of the operator.
    BinOp(ABinOpKind),
    /// Adds the code that replaces the newest value, a String, with whether it starts with
    /// this prefix.
    StringStartsWith(&'a String),
    /// Adds the code that replaces the newest value, a String, with what follows this prefix.
    StringAfterPrefix(&'a String),
    /// Adds the code that pushes an empty list, as the tail of a list that has none.
    EmptyList,
    /// Adds the code that puts this many elements in front of a list, after the code of the
    /// elements and of that list.
    CreateList { elements: u32 },
    /// Adds the code that creates a tuple, after the code of its fields.
    CreateTuple { fields: u32 },
    /// Adds the code that creates a record of the variant with this index, after the code of its
    /// fields. There is at least one.
    CreateRecord { variant: usize, fields: u32 },
    /// Adds this op, which replaces the newest value with something that it reads from it.
    Read(WatOp),
    /// Adds the call, after the code of its arguments.
    Call {
        function: &'a WasmName,
        /// How many there are.
        arguments: u32,
        is_tail: bool,
    },
    /// Adds the call of a function value, after the code of the function and then of this many
    /// arguments.
    CallValue { arguments: u32, is_tail: bool },
    /// Makes the newest value a variable. It stays in its slot, so this adds no code.
    SetVariable(&'a WasmLocal),
    /// Adds the code that releases the variables of a block, and leaves only its result.
    EndBlock {
        /// The slot where the first value of the block is, and where its result belongs.
        offset: u32,
        /// The index in `variables` where those of the block start.
        first_variable: usize,
    },
    /// Starts the first branch of an `If`, after the code of its condition.
    Then { then: &'a WasmOp, else_: &'a WasmOp },
    /// Starts the second branch, after the code of the first one.
    Else {
        else_: &'a WasmOp,
        /// The height at which both branches start.
        height: u32,
    },
    /// Adds the `If`, after the code of its second branch.
    EndIf {
        /// The height at which both branches started.
        height: u32,
        /// Whether the end of the first branch can be reached.
        then_returns: bool,
    },
}

/// The state while a function is lowered.
struct FunctionLowering<'a, 'module> {
    name: &'a WasmName,
    /// All of them, including the unnamed ones. The slot of each is its position.
    arguments: &'a [WasmFunctionArg],
    module: &'module mut ModuleLowering,
    /// How many slots there are above the start index, at this point of the code.
    height: u32,
    /// Whether the code can get to this point. It can't after an op that never returns, and
    /// then `height` means nothing.
    is_reachable: bool,
    /// The greatest height so far.
    max_height: u32,
    /// The variables that can be read at this point, from the oldest to the newest.
    variables: Vec<&'a WasmLocal>,
    /// The slot of each of these variables. Every variable of a function has a name of its
    /// own, so shadowing needs nothing special.
    slots: HashMap<&'a WasmLocal, u32>,
    /// The code of the innermost branch that isn't finished, or of the function.
    code: Vec<WatOp>,
    /// The unfinished code around it, from the outermost to the innermost. For an `If` in its
    /// second branch, this has the code before the `If` and then its first branch.
    outer_code: Vec<Vec<WatOp>>,
    /// Everything that is still to be done, and the next step is the last. Recursion
    /// could overflow the stack when ops are nested deeply. Instead, an op adds a step for
    /// each of its operands, and one that finishes it. The branches of an `If` are only added
    /// when their code starts.
    steps: Vec<Step<'a>>,
}

impl<'a, 'module> FunctionLowering<'a, 'module> {
    fn new(
        name: &'a WasmName,
        arguments: &'a [WasmFunctionArg],
        module: &'module mut ModuleLowering,
    ) -> Self {
        let height = arguments.len() as u32;
        Self {
            name,
            arguments,
            module,
            height,
            is_reachable: true,
            max_height: height,
            variables: vec![],
            slots: HashMap::new(),
            code: vec![],
            outer_code: vec![],
            steps: vec![],
        }
    }

    fn lower(mut self, body: &'a [WasmOp]) -> WatFunction {
        if body.is_empty() {
            // It has only externals.
            not_implemented("functions without a Gleam body", self.name);
        }
        self.add_block_steps(body);
        while let Some(step) = self.steps.pop() {
            // Code that is never reached isn't compiled. It can even read variables that are
            // never set, after a pattern that never matches. Only the blocks and branches
            // around it are finished.
            let finishes_outer_code =
                matches!(step, Step::EndBlock { .. } | Step::Else { .. } | Step::EndIf { .. });
            if !self.is_reachable && !finishes_outer_code {
                continue;
            }
            match step {
                Step::Lower(op) => self.lower_op(op),
                Step::Drop => {
                    self.code.push(WatOp::Drop);
                    self.height -= 1;
                }
                Step::Echo => self.code.push(WatOp::Echo),
                Step::BinOp(kind) => {
                    self.code.push(WatOp::BinOp(kind));
                    self.height -= 1;
                }
                Step::StringStartsWith(prefix) => {
                    // Not in `lower_op`, so the module only gets the literal if the code of the
                    // string returns.
                    let prefix = self.module.string(prefix);
                    self.code.push(WatOp::StringStartsWith { prefix });
                }
                Step::StringAfterPrefix(prefix) => {
                    // The runtime counts bytes, as `len` does.
                    self.code.push(WatOp::StringAfterPrefix { length: prefix.len() });
                }
                Step::EmptyList => self.push(WatConstant::EmptyList),
                Step::CreateList { elements } => {
                    self.code.push(WatOp::CreateList { elements });
                    // One slot is left of those of the elements and the tail.
                    self.height -= elements;
                }
                Step::CreateTuple { fields } => {
                    self.code.push(WatOp::CreateTuple { fields });
                    // The tuple replaces its fields. Without fields it needs a new slot.
                    self.height -= fields;
                    self.raise_height();
                }
                Step::CreateRecord { variant, fields } => {
                    self.code.push(WatOp::CreateRecord { variant, fields });
                    // One slot is left of those of the fields.
                    self.height -= fields - 1;
                }
                Step::Read(op) => self.code.push(op),
                Step::Call { function, arguments, is_tail: false } => {
                    self.code.push(WatOp::Call(function.clone()));
                    // The result replaces the arguments. Without arguments it needs a new slot.
                    self.height -= arguments;
                    self.raise_height();
                }
                Step::Call { function, arguments, is_tail: true } => {
                    // The function has to release everything itself, because nothing of it runs
                    // after the call. Only the new arguments are left, in the place of its own.
                    if self.height > arguments {
                        self.code.push(WatOp::ReleaseBelow { offset: 0, count: arguments });
                    }
                    self.code.push(WatOp::ReturnCall(function.clone()));
                    self.is_reachable = false;
                }
                Step::CallValue { arguments, is_tail: false } => {
                    self.code.push(WatOp::CallValue { arguments });
                    // The result replaces the function and its arguments.
                    self.height -= arguments;
                }
                Step::CallValue { arguments, is_tail: true } => {
                    // As for other tail calls, but the function is a value that is left too.
                    let count = arguments + 1;
                    if self.height > count {
                        self.code.push(WatOp::ReleaseBelow { offset: 0, count });
                    }
                    self.code.push(WatOp::ReturnCallValue { arguments });
                    self.is_reachable = false;
                }
                Step::SetVariable(local) => {
                    let existing = self.slots.insert(local, self.height - 1);
                    assert_eq!(existing, None, "{} sets {local} twice", self.name);
                    self.variables.push(local);
                }
                Step::EndBlock { offset, first_variable } => {
                    if self.is_reachable && self.height > offset + 1 {
                        self.code.push(WatOp::ReleaseBelow { offset, count: 1 });
                        self.height = offset + 1;
                    }
                    // Other values will use the slots, so reading these variables later must
                    // stop the compiler. This is also needed when the end is never reached,
                    // because the code of another branch can come next.
                    for local in self.variables.drain(first_variable..) {
                        let _ = self.slots.remove(local);
                    }
                }
                Step::Then { then, else_ } => {
                    // The `If` takes its condition off the stack.
                    self.height -= 1;
                    self.outer_code.push(mem::take(&mut self.code));
                    self.steps.push(Step::Else { else_, height: self.height });
                    self.steps.push(Step::Lower(then));
                }
                Step::Else { else_, height } => {
                    self.outer_code.push(mem::take(&mut self.code));
                    self.steps.push(Step::EndIf { height, then_returns: self.is_reachable });
                    self.steps.push(Step::Lower(else_));
                    // The second branch starts without the result of the first one, and also
                    // runs when the first one never returns.
                    self.height = height;
                    self.is_reachable = true;
                }
                Step::EndIf { height, then_returns } => {
                    let then = self.outer_code.pop().expect("the first branch was finished");
                    let outer = self.outer_code.pop().expect("there is code around an If");
                    let else_ = mem::replace(&mut self.code, outer);
                    self.code.push(WatOp::If { then, else_ });
                    // If the second branch never returns, `self.height` means nothing here.
                    self.height = height + 1;
                    self.is_reachable |= then_returns;
                }
            }
        }

        // The caller expects the result in the place of the arguments.
        if self.is_reachable && self.height > 1 {
            self.code.push(WatOp::ReleaseBelow { offset: 0, count: 1 });
        }
        let arguments = self.arguments.len() as u32;
        WatFunction {
            name: self.name.clone(),
            arguments,
            space: self.max_height - arguments,
            body: self.code,
        }
    }

    /// Adds the steps for the ops of a block, which results in the value of the last one.
    /// The values of the others are dropped, except for those that become variables.
    fn add_block_steps(&mut self, ops: &'a [WasmOp]) {
        // In reverse, so this starts with the last op.
        let mut ops = ops.iter().rev();
        self.steps.extend(ops.next().map(Step::Lower));
        for op in ops {
            if let WasmOp::LocalSet { local, value } = op {
                self.steps.push(Step::SetVariable(local));
                self.steps.push(Step::Lower(value));
            } else {
                self.steps.push(Step::Drop);
                self.steps.push(Step::Lower(op));
            }
        }
    }

    /// Adds the code of an op, or the steps for it if it has operands.
    fn lower_op(&mut self, op: &'a WasmOp) {
        let missing_feature = match op {
            WasmOp::ANil => return self.push(WatConstant::Nil),
            WasmOp::AInt(number) => return self.push(WatConstant::Int(*number)),
            WasmOp::ABool(value) => return self.push(WatConstant::Bool(*value)),
            WasmOp::AConstString(text) => {
                let index = self.module.string(text);
                self.code.push(WatOp::PushString { index });
                return self.raise_height();
            }
            WasmOp::AEcho { value } => {
                self.steps.push(Step::Echo);
                self.steps.push(Step::Lower(value));
                return;
            }
            WasmOp::ABinOp { kind, left, right } => match kind {
                ABinOpKind::AddInt
                | ABinOpKind::SubInt
                | ABinOpKind::MultInt
                | ABinOpKind::DivInt
                | ABinOpKind::RemainderInt
                | ABinOpKind::LtInt
                | ABinOpKind::LtEqInt
                | ABinOpKind::GtInt
                | ABinOpKind::GtEqInt
                | ABinOpKind::Eq
                | ABinOpKind::NotEq
                | ABinOpKind::Concatenate => {
                    // In reverse, so the left operand runs first.
                    self.steps.push(Step::BinOp(*kind));
                    self.steps.push(Step::Lower(right));
                    self.steps.push(Step::Lower(left));
                    return;
                }
                ABinOpKind::AddFloat
                | ABinOpKind::SubFloat
                | ABinOpKind::MultFloat
                | ABinOpKind::DivFloat
                | ABinOpKind::LtFloat
                | ABinOpKind::LtEqFloat
                | ABinOpKind::GtFloat
                | ABinOpKind::GtEqFloat => "floats",
            },

            WasmOp::AStringStartsWith { string, prefix } => {
                self.steps.push(Step::StringStartsWith(prefix));
                self.steps.push(Step::Lower(string));
                return;
            }
            WasmOp::AStringAfterPrefix { string, prefix } => {
                self.steps.push(Step::StringAfterPrefix(prefix));
                self.steps.push(Step::Lower(string));
                return;
            }

            WasmOp::AList { elements, tail } => {
                // Without elements, only the tail is left.
                if !elements.is_empty() {
                    self.steps.push(Step::CreateList { elements: elements.len() as u32 });
                }
                self.steps.push(match tail {
                    Some(tail) => Step::Lower(tail),
                    None => Step::EmptyList,
                });
                // In reverse, so the first element runs first. All of them are on the stack
                // before the list is made, because that starts with its end.
                self.steps.extend(elements.iter().rev().map(Step::Lower));
                return;
            }
            WasmOp::AListIsEmpty(list) => return self.add_read_steps(list, WatOp::ListIsEmpty),
            WasmOp::AListFirst(list) => return self.add_read_steps(list, WatOp::ListFirst),
            WasmOp::AListRest(list) => return self.add_read_steps(list, WatOp::ListRest),

            WasmOp::ATuple(fields) => {
                self.steps.push(Step::CreateTuple { fields: fields.len() as u32 });
                // In reverse, so the first field runs first.
                self.steps.extend(fields.iter().rev().map(Step::Lower));
                return;
            }
            WasmOp::ATupleGet { tuple, index } => {
                return self.add_read_steps(tuple, WatOp::TupleGet { index: *index });
            }

            WasmOp::ARecord { variant, fields } if fields.is_empty() => {
                let index = self.module.record(variant.index);
                self.code.push(WatOp::PushFixedRecord { index });
                return self.raise_height();
            }
            WasmOp::ARecord { variant, fields } => {
                self.steps.push(Step::CreateRecord {
                    variant: variant.index,
                    fields: fields.len() as u32,
                });
                // In reverse, so the first field runs first.
                self.steps.extend(fields.iter().rev().map(Step::Lower));
                return;
            }
            WasmOp::ARecordIsVariant { record, variant } => {
                let op = WatOp::RecordIsVariant { variant: variant.index };
                return self.add_read_steps(record, op);
            }
            WasmOp::ARecordGet { record, index } => {
                return self.add_read_steps(record, WatOp::RecordGet { index: *index });
            }

            WasmOp::LocalGet(local) => {
                self.code.push(WatOp::PushCopy { offset: self.slot(local) });
                return self.raise_height();
            }
            // Only the last op of a block gets here, because `add_block_steps` handles the
            // others. Nothing can read the variable after it, so only the value matters.
            WasmOp::LocalSet { local: _, value } => return self.steps.push(Step::Lower(value)),
            WasmOp::Block { id: _, ops } => {
                self.steps.push(Step::EndBlock {
                    offset: self.height,
                    first_variable: self.variables.len(),
                });
                return self.add_block_steps(ops);
            }
            WasmOp::AIf { condition, then, else_ } => {
                self.steps.push(Step::Then { then, else_ });
                self.steps.push(Step::Lower(condition));
                return;
            }
            WasmOp::Call { function, .. } if function.module != self.name.module => {
                "calls of functions in other modules"
            }
            WasmOp::Call { function, arguments, is_tail } => {
                self.steps.push(Step::Call {
                    function,
                    arguments: arguments.len() as u32,
                    is_tail: *is_tail,
                });
                // In reverse, so the first argument runs first.
                self.steps.extend(arguments.iter().rev().map(Step::Lower));
                return;
            }
            WasmOp::FunctionRef(function) if function.module != self.name.module => {
                "functions of other modules"
            }
            WasmOp::FunctionRef(function) => {
                let index = self.module.named_function(function);
                self.code.push(WatOp::PushNamedFunction { index });
                return self.raise_height();
            }
            WasmOp::CallValue { function, arguments, is_tail } => {
                self.steps.push(Step::CallValue {
                    arguments: arguments.len() as u32,
                    is_tail: *is_tail,
                });
                // In reverse, so the function runs first, and then the first argument.
                self.steps.extend(arguments.iter().rev().map(Step::Lower));
                self.steps.push(Step::Lower(function));
                return;
            }
            // Printing the message isn't implemented yet. So its code isn't lowered, and
            // doesn't run.
            WasmOp::APanic { .. } | WasmOp::Trap => {
                self.code.push(WatOp::Unreachable);
                self.is_reachable = false;
                return;
            }
            WasmOp::AFloat(_) => "floats",
            WasmOp::ABitArray(_) => "bit arrays",
            WasmOp::Closure { .. } => "anonymous functions",
            WasmOp::ConstantGet(_) => "constants",
            // It doesn't say what was missing.
            WasmOp::NotImplemented => "some of the code",

            WasmOp::Function { .. } | WasmOp::Constant { .. } => {
                unreachable!("only a module has functions and constants")
            }
        };
        not_implemented(missing_feature, self.name)
    }

    /// Adds the steps for an op that replaces the value with something that it reads from it.
    fn add_read_steps(&mut self, value: &'a WasmOp, op: WatOp) {
        self.steps.push(Step::Read(op));
        self.steps.push(Step::Lower(value));
    }

    fn push(&mut self, constant: WatConstant) {
        self.code.push(WatOp::Push(constant));
        self.raise_height();
    }

    /// The slot of an argument or a variable, counted from the start index.
    ///
    /// Panics when it can't be read at this point, which is a mistake in the compiler.
    fn slot(&self, local: &WasmLocal) -> u32 {
        let slot = match local {
            WasmLocal::Argument(name) => self
                .arguments
                .iter()
                .position(|argument| argument.name == *name)
                .map(|index| index as u32),
            WasmLocal::Variable { .. } => self.slots.get(local).copied(),
        };
        slot.unwrap_or_else(|| panic!("{} reads {local} where it isn't set", self.name))
    }

    /// For code that leaves one more value on the program stack.
    fn raise_height(&mut self) {
        self.height += 1;
        self.max_height = self.max_height.max(self.height);
    }
}

/// Stops the compiler, because the function or constant with this name needs a feature
/// that isn't implemented yet.
fn not_implemented(feature: &str, name: &WasmName) -> ! {
    panic!("the WebAssembly target doesn't support {feature} yet, which {name} needs")
}
