//! `valinor-doc pages` reads a Word document from its input and writes the text
//! between its page breaks: 1 if those are its pages or 0 if they may not be, how
//! many there are, then for each its length in bytes and its text. The numbers
//! have 32 bits, the highest first.
//!
//! It opens no files and says nothing but its result. Why it has none is its
//! exit status.

mod memory;

use std::io::{Read, Write};
use std::process::ExitCode;
use valinor_doc::{Document, Refusal};

const WRONG_USAGE: u8 = 2;
const PROTECTED: u8 = 3;
const UNREADABLE: u8 = 4;
const OVER_A_LIMIT: u8 = 5;
const NOT_WORD: u8 = 6;

fn main() -> ExitCode {
    // Its buffer is made here, as it can't be while the program ends for having
    // too much memory
    let mut stdout = std::io::stdout();
    // A panic's message could quote the document
    std::panic::set_hook(Box::new(|_| {}));

    if std::env::args_os().skip(1).ne(["pages"]) {
        return ExitCode::from(WRONG_USAGE);
    }
    let mut file = Vec::new();
    if std::io::stdin().read_to_end(&mut file).is_err() {
        return ExitCode::from(UNREADABLE);
    }
    ExitCode::from(match std::panic::catch_unwind(|| valinor_doc::read(&file)) {
        Ok(Ok(document)) => match write(&mut stdout, &document) {
            Ok(()) => return ExitCode::SUCCESS,
            Err(_) => UNREADABLE,
        },
        Ok(Err(Refusal::NotWord)) => NOT_WORD,
        Ok(Err(Refusal::Protected)) => PROTECTED,
        Ok(Err(Refusal::TooMuch)) => OVER_A_LIMIT,
        Ok(Err(Refusal::Unreadable)) | Err(_) => UNREADABLE,
    })
}

fn write(out: &mut impl Write, document: &Document) -> std::io::Result<()> {
    out.write_all(&u32::from(document.is_paged).to_be_bytes())?;
    out.write_all(&(document.pages.len() as u32).to_be_bytes())?;
    for page in &document.pages {
        out.write_all(&(page.len() as u32).to_be_bytes())?;
        out.write_all(page.as_bytes())?;
    }
    out.flush()
}
