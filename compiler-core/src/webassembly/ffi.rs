// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Prepares the `.wat` files with external functions, so that they can be linked.
//!
//! Such a file is a list of module fields without a `(module ...)` around it, like
//! `runtime.wat`. It can use everything in the runtime, and must refer to things by name, because
//! their numbers are different in every program.
//!
//! This doesn't check that the file is valid WAT, which happens when the program is loaded. It
//! only finds what would break the rest of the program, or give an error that is hard to
//! understand.

use std::collections::HashSet;

use crate::webassembly::external::ExternalFile;

/// Why a file can't be linked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalFileProblem {
    /// The path leads to a place outside of the package.
    OutsideOfPackage,
    Missing,
    /// It has a `(module ...)`.
    HasModule,
    /// Only the attributes of functions can add imports to a program.
    HasImport,
    /// Something isn't closed, or closed too often: a parenthesis, a string or a comment.
    Unbalanced,
    /// There is no function with this name.
    UndefinedFunction(String),
}

/// A file that is ready to be linked.
#[derive(Debug, PartialEq, Eq)]
pub struct ExternalCode {
    pub code: String,
    /// The names of the functions it defines, as they are in the file.
    pub functions: HashSet<String>,
}

enum Token<'a> {
    Open,
    Close,
    /// A name, with the `$`. The rest can be a string, as in `$"a b"`.
    Name(&'a str),
    /// A keyword or a number.
    Word(&'a str),
    String,
    /// White space, a comment, or a character that is an error outside of strings and comments.
    Other,
}

/// Every name in the file, except for those of the runtime, gets the prefix of the file. So
/// several files can use the same name.
pub fn prepare(file: &ExternalFile, source: &str) -> Result<ExternalCode, ExternalFileProblem> {
    let prefix = file.name_prefix();
    let mut code = String::with_capacity(source.len());
    let mut functions = HashSet::new();
    let mut depth = 0_usize;
    // Whether only white space and comments came after the last `(`, or after a `(func` that
    // isn't inside of something else.
    let mut after_open = false;
    let mut after_func = false;

    let mut rest = source;
    while !rest.is_empty() {
        let (token, length) = next_token(rest).ok_or(ExternalFileProblem::Unbalanced)?;
        let (text, after) = rest.split_at(length);
        rest = after;

        match token {
            Token::Name(name) => {
                // Both `$a` and `$"a"` are the name `a`.
                let start = if name.starts_with("$\"") { 2 } else { 1 };
                let (sigil, name) = name.split_at(start);
                code.push_str(sigil);
                if !name.starts_with("rt.") {
                    code.push_str(&prefix);
                }
                code.push_str(name);
                if after_func {
                    let _ = functions.insert(name.trim_end_matches('"').into());
                }
            }
            Token::Open | Token::Close | Token::Word(_) | Token::String | Token::Other => {
                code.push_str(text);
            }
        }

        let is_field = after_open && depth == 1;
        match token {
            Token::Other => continue,
            Token::Word("module") if is_field => return Err(ExternalFileProblem::HasModule),
            // Also inside of a function, table, memory or global.
            Token::Word("import") if after_open => return Err(ExternalFileProblem::HasImport),
            Token::Open => depth += 1,
            Token::Close => {
                depth = depth.checked_sub(1).ok_or(ExternalFileProblem::Unbalanced)?;
            }
            Token::Name(_) | Token::Word(_) | Token::String => {}
        }
        after_open = matches!(token, Token::Open);
        after_func = is_field && matches!(token, Token::Word("func"));
    }

    if depth > 0 {
        return Err(ExternalFileProblem::Unbalanced);
    }
    Ok(ExternalCode { code, functions })
}

/// The first token and its length in bytes. `None` if it is a string or a comment that doesn't
/// end. The text must not be empty.
fn next_token(text: &str) -> Option<(Token<'_>, usize)> {
    if text.starts_with(";;") {
        return Some((Token::Other, text.find('\n').unwrap_or(text.len())));
    }
    if text.starts_with("(;") {
        return Some((Token::Other, block_comment_length(text)?));
    }

    let word_length = text.find(|character| !is_word_character(character)).unwrap_or(text.len());
    let (word, after_word) = text.split_at(word_length);
    if word == "$" && after_word.starts_with('"') {
        let length = 1 + string_length(after_word)?;
        return Some((Token::Name(text.get(..length)?), length));
    }
    if word.starts_with('$') {
        return Some((Token::Name(word), word_length));
    }
    if !word.is_empty() {
        return Some((Token::Word(word), word_length));
    }

    match text.chars().next()? {
        '(' => Some((Token::Open, 1)),
        ')' => Some((Token::Close, 1)),
        '"' => Some((Token::String, string_length(text)?)),
        character => Some((Token::Other, character.len_utf8())),
    }
}

/// Whether names, keywords and numbers can have this character.
fn is_word_character(character: char) -> bool {
    character.is_ascii_graphic() && !matches!(character, '"' | '(' | ')' | ',' | ';' | '[' | ']' | '{' | '}')
}

/// The length of the string at the start of the text, with its quotes.
fn string_length(text: &str) -> Option<usize> {
    let mut is_escaped = false;
    for (index, byte) in text.bytes().enumerate().skip(1) {
        match byte {
            _ if is_escaped => is_escaped = false,
            b'\\' => is_escaped = true,
            b'"' => return Some(index + 1),
            _ => {}
        }
    }
    None
}

/// The length of the comment at the start of the text. There can be other comments inside of it.
fn block_comment_length(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut position = 0;
    loop {
        let rest = text.get(position..)?;
        if rest.starts_with("(;") {
            depth += 1;
            position += 2;
        } else if rest.starts_with(";)") {
            depth -= 1;
            position += 2;
            if depth == 0 {
                return Some(position);
            }
        } else {
            position += rest.chars().next()?.len_utf8();
        }
    }
}
