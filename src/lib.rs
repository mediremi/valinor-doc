// SPDX-License-Identifier: MIT OR Apache-2.0
//! The text of a Word document that someone else made, .docx or .doc.

#![forbid(unsafe_code)]

mod bytes;
mod cfb;
mod doc;
mod doc_numbers;
mod docx;
mod docx_numbers;
mod flow;
mod numbers;
mod relations;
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

pub fn read(file: &[u8]) -> Result<Document> {
    if file.starts_with(b"PK\x03\x04") {
        docx::read(file)
    } else if file.starts_with(&cfb::MAGIC) {
        doc::read(file)
    } else {
        Err(Refusal::NotWord)
    }
}
