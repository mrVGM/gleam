//! The tree of real WebAssembly instructions, and its printer. It comes after `WasmOp`,
//! which says nothing about memory or reference counting.
//!
//! All Gleam values are on the program stack, which `runtime.wat` describes. So every op
//! leaves the stack of wasm itself as it was, and any sequence of ops is valid WAT.

use std::fmt::{Display, Formatter, Result, Write};

use crate::webassembly::{
    wasm_op::{ABinOpKind, WasmName},
    wasm_value::WasmValueType,
};

/// Everything that a module adds to a program.
#[derive(Debug)]
pub struct WatModule {
    pub name: String,
    pub functions: Vec<WatFunction>,
}

/// A compiled function. Its start index is the slot of its first argument, and all offsets
/// in its body count from there.
#[derive(Debug)]
pub struct WatFunction {
    pub name: WasmName,
    /// How many slots the caller fills for it.
    pub arguments: u32,
    /// The most slots it ever uses above the arguments.
    pub space: u32,
    pub body: Vec<WatOp>,
}

#[derive(Debug)]
pub enum WatOp {
    Push(WatConstant),
    /// Pushes a copy of the value in a slot, and retains it.
    PushCopy { offset: u32 },
    /// Removes the newest value and releases it.
    Drop,
    /// Releases the slots from the offset on, except for the newest `count`, which move
    /// down into their place.
    ReleaseBelow { offset: u32, count: u32 },
    /// Replaces the arguments, which are the newest values, with the result.
    Call(WasmName),
    /// A tail call. The arguments must be the only slots of the function that are left.
    ReturnCall(WasmName),
    /// Takes a Bool off the program stack.
    If { then: Vec<WatOp>, else_: Vec<WatOp> },
    /// Replaces the two newest values, the left and then the right operand, with the result.
    BinOp(ABinOpKind),
    /// Prints the newest value, and leaves it where it is.
    Echo,
    /// Traps.
    Unreachable,
}

/// A value that is known when compiling and needs no object.
#[derive(Debug, Clone, Copy)]
pub enum WatConstant {
    Nil,
    Int(i64),
    Bool(bool),
}

impl WatConstant {
    fn tag_and_data(self) -> (u8, i64) {
        let (value_type, data) = match self {
            WatConstant::Nil => (WasmValueType::Nil, 0),
            WatConstant::Int(number) => (WasmValueType::Int, number),
            WatConstant::Bool(value) => (WasmValueType::Bool, value.into()),
        };
        let tag = value_type.get_value_type_id().expect("the type isn't generic");
        (tag, data)
    }
}

/// Deeper lines are not indented more than this. Otherwise the size of the text would grow
/// with the square of the depth, and a `case` with many clauses is nested very deeply.
const MAX_INDENTATION: usize = 40;

/// Something that is still to be printed.
enum Pending<'a> {
    Op(&'a WatOp),
    /// A line with an opening parenthesis that a later `Close` belongs to.
    Open(&'static str),
    Close,
}

/// Prints the module as a list of WAT module fields.
///
/// Every module has an init function, also when it is empty. So the linker can call it
/// without looking at the code.
impl Display for WatModule {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let Self { name, functions } = self;
        writeln!(f, "(func $init_{name}")?;
        f.write_char(')')?;
        for function in functions {
            write!(f, "\n\n{function}")?;
        }
        Ok(())
    }
}

/// Prints the function as a WAT module field.
///
/// Names need no escaping: Gleam names have only letters, digits and `_`, and module names
/// also `/`. All of these can be in a WAT identifier, and so can the `.` between the two.
impl Display for WatFunction {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let Self { name, arguments, space, body } = self;
        writeln!(f, "(func $fn_{name}")?;
        writeln!(f, " (local $start i32)")?;
        writeln!(
            f,
            " (local.set $start (call $rt.enter (i32.const {arguments}) (i32.const {space})))"
        )?;

        // Recursion could overflow the stack when `If`s are nested deeply. So this has
        // everything that is still to be printed, and the next one is the last.
        let mut pending: Vec<_> = body.iter().rev().map(Pending::Op).collect();
        let mut depth = 1;
        while let Some(next) = pending.pop() {
            if let Pending::Close = next {
                depth -= 1;
            }
            write!(f, "{:1$}", "", depth.min(MAX_INDENTATION))?;
            match next {
                Pending::Op(WatOp::If { then, else_ }) => {
                    writeln!(f, "(if (call $rt.pop_bool)")?;
                    depth += 1;
                    // In reverse, so this starts with the end of the `if`.
                    pending.push(Pending::Close);
                    pending.push(Pending::Close);
                    pending.extend(else_.iter().rev().map(Pending::Op));
                    pending.push(Pending::Open("(else"));
                    pending.push(Pending::Close);
                    pending.extend(then.iter().rev().map(Pending::Op));
                    pending.push(Pending::Open("(then"));
                }
                Pending::Op(WatOp::Push(constant)) => {
                    let (tag, data) = constant.tag_and_data();
                    writeln!(f, "(call $rt.push (i32.const {tag}) (i64.const {data}))")?;
                }
                Pending::Op(WatOp::PushCopy { offset }) => {
                    writeln!(f, "(call $rt.push_copy (local.get $start) (i32.const {offset}))")?;
                }
                Pending::Op(WatOp::Drop) => writeln!(f, "(call $rt.drop)")?,
                Pending::Op(WatOp::ReleaseBelow { offset, count }) => writeln!(
                    f,
                    "(call $rt.release_below (local.get $start) (i32.const {offset}) (i32.const {count}))"
                )?,
                Pending::Op(WatOp::Call(name)) => writeln!(f, "(call $fn_{name})")?,
                Pending::Op(WatOp::ReturnCall(name)) => writeln!(f, "(return_call $fn_{name})")?,
                Pending::Op(WatOp::BinOp(kind)) => writeln!(f, "(call $rt.{})", kind.name())?,
                Pending::Op(WatOp::Echo) => writeln!(f, "(call $rt.echo)")?,
                Pending::Op(WatOp::Unreachable) => writeln!(f, "(unreachable)")?,
                Pending::Open(line) => {
                    writeln!(f, "{line}")?;
                    depth += 1;
                }
                Pending::Close => writeln!(f, ")")?,
            }
        }
        f.write_char(')')
    }
}
