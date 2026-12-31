// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

pub mod wasm_value;
pub mod wasm_op;
pub mod wat_op;
pub mod description;
pub mod expr;
pub mod export;
pub mod external;
pub mod lower;
pub mod link;

#[cfg(test)]
mod tests;
