// SPDX-License-Identifier: MIT OR Apache-2.0
//! The text of a Word document that someone else made, .docx or .doc.

#![forbid(unsafe_code)]

mod bytes;
mod flow;
mod numbers;
mod zip;

#[cfg(test)]
#[path = "../tests/made/mod.rs"]
mod made;

/// Why a file has no text to give. It never quotes the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It isn't a .docx, nor a .doc of Word 97 or later
    NotWord,
    /// It needs a password
    Protected,
    /// It's damaged
    Unreadable,
    /// It's over a limit
    TooMuch,
}

type Result<T> = std::result::Result<T, Refusal>;
