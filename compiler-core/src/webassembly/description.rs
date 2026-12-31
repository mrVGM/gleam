// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! What `echo` has to know about the records of a module and can't find in the objects.
//!
//! The linked program has all descriptions of a module in one block of memory, which the init of
//! the module fills. So the init has the same few instructions for any number of them. Objects have the
//! address of their description, and `runtime.wat` reads it.
//!
//! The description of a variant has its name and the labels of its fields. It starts with a pair
//! of `i32` for the name, and then one for each field:
//!
//! - where the text starts, counted from the start of the description
//! - its length in bytes, which is 0 for a field without a label
//!
//! After them come the texts in UTF-8.

use indexmap::IndexMap;

/// All descriptions that a module needs. Each one is there once.
#[derive(Debug, Default)]
pub struct Descriptions {
    /// The descriptions, in the order of the block, and where each one starts there.
    offsets: IndexMap<Vec<u8>, u32>,
    /// The size of all of them in bytes.
    size: u32,
}

impl Descriptions {
    /// Where the description of a variant starts in the block. It is added if the module doesn't
    /// have it yet.
    pub fn variant(&mut self, name: &str, labels: &[Option<String>]) -> u32 {
        let texts = || [name].into_iter().chain(labels.iter().map(|label| label.as_deref().unwrap_or_default()));
        let mut description = vec![];
        let mut start = 8 * texts().count() as u32;
        for text in texts() {
            let length = text.len() as u32;
            description.extend(start.to_le_bytes());
            description.extend(length.to_le_bytes());
            start += length;
        }
        description.extend(texts().flat_map(str::bytes));
        self.add(description)
    }

    fn add(&mut self, mut description: Vec<u8>) -> u32 {
        // So that the numbers of the next one are aligned.
        description.resize(description.len().next_multiple_of(4), 0);
        let length = description.len() as u32;
        let offset = *self.offsets.entry(description).or_insert(self.size);
        // Only a new one starts at the end.
        if offset == self.size {
            self.size += length;
        }
        offset
    }

    /// The size of the block in bytes, which is 0 if there are none.
    pub fn size(&self) -> u32 {
        self.size
    }

    /// The content of the block.
    pub fn bytes(&self) -> impl Iterator<Item = u8> {
        self.offsets.keys().flatten().copied()
    }
}
