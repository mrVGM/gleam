//! Turns `WasmOp` into `WatOp`. This gives every value its place on the program stack, and
//! decides when values are retained and released.
//!
//! The code of every op leaves exactly one more value on the program stack.

use itertools::Itertools;

use crate::webassembly::{
    wasm_op::{ABinOpKind, WasmName, WasmOp},
    wat_op::{WatConstant, WatFunction, WatOp},
};

/// The WAT code of a module, from its constants and functions.
///
/// Panics when something in them isn't implemented yet, also in a function that nothing
/// calls.
pub fn module_to_wat(ops: &[WasmOp]) -> String {
    ops.iter().map(lower_function).join("\n\n")
}

/// Panics when something in the function isn't implemented yet.
pub fn lower_function(op: &WasmOp) -> WatFunction {
    match op {
        WasmOp::Function { name, arguments, return_type: _, body } => {
            let WasmOp::Block { id: _, ops } = body.as_ref() else {
                unreachable!("the body of a function is a block")
            };
            FunctionLowering::new(name, arguments.len() as u32).lower(ops)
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
}

/// The state while a function is lowered.
struct FunctionLowering<'a> {
    name: &'a WasmName,
    /// How many arguments the function has, including the unnamed ones.
    arguments: u32,
    /// How many slots there are above the start index, at this point of the code.
    height: u32,
    /// The greatest height so far.
    max_height: u32,
    code: Vec<WatOp>,
    /// Everything that is still to be done, and the next step is the last. Recursion
    /// could overflow the stack when ops are nested deeply. Instead, an op adds a step for
    /// each of its operands, and one that finishes it.
    steps: Vec<Step<'a>>,
}

impl<'a> FunctionLowering<'a> {
    fn new(name: &'a WasmName, arguments: u32) -> Self {
        Self {
            name,
            arguments,
            height: arguments,
            max_height: arguments,
            code: vec![],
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
            }
        }

        // The caller expects the result in the place of the arguments.
        if self.height > 1 {
            self.code.push(WatOp::ReleaseBelow { offset: 0, count: 1 });
        }
        WatFunction {
            name: self.name.clone(),
            arguments: self.arguments,
            space: self.max_height - self.arguments,
            body: self.code,
        }
    }

    /// Adds the steps for the ops of a block, which results in the value of the last one.
    /// The values of the others are dropped.
    fn add_block_steps(&mut self, ops: &'a [WasmOp]) {
        // In reverse, so this starts with the last op.
        let mut ops = ops.iter().rev();
        self.steps.extend(ops.next().map(Step::Lower));
        for op in ops {
            self.steps.push(Step::Drop);
            self.steps.push(Step::Lower(op));
        }
    }

    /// Adds the code of an op, or the steps for it if it has operands.
    fn lower_op(&mut self, op: &'a WasmOp) {
        let missing_feature = match op {
            WasmOp::ANil => return self.push(WatConstant::Nil),
            WasmOp::AInt(number) => return self.push(WatConstant::Int(*number)),
            WasmOp::ABool(value) => return self.push(WatConstant::Bool(*value)),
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
                | ABinOpKind::NotEq => {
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
                ABinOpKind::Concatenate => "strings",
            },

            WasmOp::LocalSet { .. } | WasmOp::LocalGet(_) => "variables",
            WasmOp::Block { .. } => "blocks",
            WasmOp::AIf { .. } => "conditions",
            WasmOp::Call { .. } => "calls",
            WasmOp::APanic { .. } | WasmOp::Trap => "panics",
            WasmOp::AFloat(_) => "floats",
            WasmOp::AConstString(_)
            | WasmOp::AStringStartsWith { .. }
            | WasmOp::AStringAfterPrefix { .. } => "strings",
            WasmOp::AList { .. }
            | WasmOp::AListIsEmpty(_)
            | WasmOp::AListFirst(_)
            | WasmOp::AListRest(_) => "lists",
            WasmOp::ATuple(_) | WasmOp::ATupleGet { .. } => "tuples",
            WasmOp::ARecord { .. }
            | WasmOp::ARecordIsVariant { .. }
            | WasmOp::ARecordGet { .. } => "records",
            WasmOp::ABitArray(_) => "bit arrays",
            WasmOp::FunctionRef(_) | WasmOp::Closure { .. } | WasmOp::CallValue { .. } => {
                "function values"
            }
            WasmOp::ConstantGet(_) => "constants",
            // It doesn't say what was missing.
            WasmOp::NotImplemented => "some of the code",

            WasmOp::Function { .. } | WasmOp::Constant { .. } => {
                unreachable!("only a module has functions and constants")
            }
        };
        not_implemented(missing_feature, self.name)
    }

    fn push(&mut self, constant: WatConstant) {
        self.code.push(WatOp::Push(constant));
        self.height += 1;
        self.max_height = self.max_height.max(self.height);
    }
}

/// Stops the compiler, because the function or constant with this name needs a feature
/// that isn't implemented yet.
fn not_implemented(feature: &str, name: &WasmName) -> ! {
    panic!("the WebAssembly target doesn't support {feature} yet, which {name} needs")
}
