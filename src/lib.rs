// SPDX-License-Identifier: MIT OR Apache-2.0
//! The text of a Word document that someone else made, .docx or .doc.

#![forbid(unsafe_code)]

mod bytes;
mod cfb;
mod doc;
mod doc_numbers;
mod docx;
mod docx_numbers;
mod edits;
mod fill;
mod flow;
mod json;
mod numbers;
mod package;
mod pictures;
mod places;
mod private;
mod relations;
mod styles;
mod template;
mod tree;
mod xml;
mod zip;

#[cfg(fuzzing)]
pub mod fuzzing;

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
    /// What's asked for isn't there
    NotThere,
    /// It has tracked changes or comments
    HasChanges,
    /// It's Word's, but not a plain .docx: a .doc, a template, or one with macros
    NotPlain,
    /// The picture isn't of a kind that can be shown, or is too big
    NotShown,
}

type Result<T> = std::result::Result<T, Refusal>;

#[derive(Debug, PartialEq, Eq)]
pub struct Document {
    /// The text between the page breaks that the file has.
    pub pages: Vec<String>,
    /// Whether they seem to be its pages: there are as many as the program that
    /// saved the file says, and none has more text than a page can. If not, a
    /// "page" may be several.
    pub is_paged: bool,
}

/// Some programs say that every document has one page. A full page of small print
/// has fewer characters than this.
const MOST_ON_A_PAGE: usize = 6_000;

impl Document {
    fn new(pages: Vec<String>, counted: Option<usize>) -> Self {
        Self {
            is_paged: counted == Some(pages.len())
                && pages
                    .iter()
                    .all(|page| page.chars().count() <= MOST_ON_A_PAGE),
            pages,
        }
    }
}

pub use fill::{fill, Place};
pub use template::template;

/// One of the pictures that a `template` has, by its number there.
pub fn picture(file: &[u8], number: usize) -> Result<Vec<u8>> {
    let mut package = package::Package::open(file)?;
    pictures::Pictures::find(&package)?.read(&mut package.zip, number)
}

pub fn read(file: &[u8]) -> Result<Document> {
    if file.starts_with(b"PK\x03\x04") {
        docx::read(file)
    } else if file.starts_with(&cfb::MAGIC) {
        doc::read(file)
    } else {
        Err(Refusal::NotWord)
    }
}
