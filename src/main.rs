//! Reads a Word document from its input, and writes what's asked for:
//!
//! - `valinor-doc pages`: the text between its page breaks. 1 if those are its pages
//!   or 0 if they may not be, how many there are, then for each its length in bytes
//!   and its text. The numbers have 32 bits, the highest first.
//! - `valinor-doc template`: a .docx as JSON, to draw it and mark places in it.
//! - `valinor-doc picture 0`: the first of the pictures in that JSON.
//! - `valinor-doc fill`: a copy of a .docx with other texts in some of its places, which
//!   come before it in the input (see `Place::read_all`).
//!
//! It opens no files and says nothing but its result. Why it has none is its
//! exit status.

mod memory;

use std::io::{Read, Write};
use std::process::ExitCode;
use valinor_doc::{Document, Place, Refusal};

const WRONG_USAGE: u8 = 2;
const PROTECTED: u8 = 3;
const UNREADABLE: u8 = 4;
const OVER_A_LIMIT: u8 = 5;
const NOT_WORD: u8 = 6;
const NOT_THERE: u8 = 7;
const HAS_CHANGES: u8 = 8;
const NOT_PLAIN: u8 = 9;
const NOT_SHOWN: u8 = 10;

enum Command {
    Pages,
    Template,
    Picture(usize),
    Fill,
}

fn main() -> ExitCode {
    // Its buffer is made here, as it can't be while the program ends for having
    // too much memory
    let mut stdout = std::io::stdout();
    // A panic's message could quote the document
    std::panic::set_hook(Box::new(|_| {}));

    let Some(command) = command() else {
        return ExitCode::from(WRONG_USAGE);
    };
    let mut input = Vec::new();
    if std::io::stdin().read_to_end(&mut input).is_err() {
        return ExitCode::from(UNREADABLE);
    }
    let output = std::panic::catch_unwind(|| run(&command, &input));
    ExitCode::from(match output {
        Ok(Ok(output)) => match stdout.write_all(&output).and_then(|()| stdout.flush()) {
            Ok(()) => return ExitCode::SUCCESS,
            Err(_) => UNREADABLE,
        },
        Ok(Err(status)) => status,
        Err(_) => UNREADABLE,
    })
}

fn command() -> Option<Command> {
    let args: Option<Vec<String>> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.into_string().ok())
        .collect();
    let args = args?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["pages"] => Some(Command::Pages),
        ["template"] => Some(Command::Template),
        ["fill"] => Some(Command::Fill),
        ["picture", number] => number.parse().ok().map(Command::Picture),
        _ => None,
    }
}

fn run(command: &Command, input: &[u8]) -> Result<Vec<u8>, u8> {
    let output = match command {
        Command::Pages => valinor_doc::read(input).map(|document| framed(&document)),
        Command::Template => valinor_doc::template(input).map(String::into_bytes),
        Command::Picture(number) => valinor_doc::picture(input, *number),
        Command::Fill => {
            let (places, file) = Place::read_all(input).ok_or(WRONG_USAGE)?;
            valinor_doc::fill(file, &places)
        },
    };
    output.map_err(status)
}

fn status(refusal: Refusal) -> u8 {
    match refusal {
        Refusal::Protected => PROTECTED,
        Refusal::Unreadable => UNREADABLE,
        Refusal::TooMuch => OVER_A_LIMIT,
        Refusal::NotWord => NOT_WORD,
        Refusal::NotThere => NOT_THERE,
        Refusal::HasChanges => HAS_CHANGES,
        Refusal::NotPlain => NOT_PLAIN,
        Refusal::NotShown => NOT_SHOWN,
    }
}

fn framed(document: &Document) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(u32::from(document.is_paged).to_be_bytes());
    out.extend((document.pages.len() as u32).to_be_bytes());
    for page in &document.pages {
        out.extend((page.len() as u32).to_be_bytes());
        out.extend(page.as_bytes());
    }
    out
}
