# valinor-doc

Reads the text of a Word document: a .docx, or a .doc of Word 97 to 2003.

It's made for our own needs, and may change with them: there's no promise of
support or of stability, and it doesn't take outside contributions.

## Using it

The document goes in by standard input:

    valinor-doc pages < document.docx

It writes 1 if these are the document's pages, or 0 if they may not be (see
below), then how many there are, then for each its text's length in bytes and its
text in UTF-8. The numbers have 32 bits, the highest first.

It writes nothing else, not even an error's message, which could quote the
document. Its exit status says what happened:

| Status | |
|---|---|
| 0 | It did it |
| 2 | It was started with the wrong arguments |
| 3 | The document needs a password |
| 4 | It's damaged |
| 5 | It's over a limit: it took more than 1 GB of memory, or has too much in it |
| 6 | It isn't a .docx, nor a .doc of Word 97 or later. RTF, OpenDocument and Word 95 aren't |

Anything else, such as being stopped by a signal, is a bug.

### Pages

A Word document has no pages until a program lays it out, so these are its text
between the page breaks that are in the file:

- Those that someone put there, and sections that start a page, in both formats
- In a .docx, where pages started when Word last saved it
  (`lastRenderedPageBreak`), which many other programs don't write
- A .doc doesn't say where the rest of its pages start

The first number is 1 if there are as many as the program that saved the file says
that it has, and none has more text than fits on a page (6,000 characters, or 3,000
in a .doc that says it has one, as some programs always say so). They
can still be other ones than someone sees who opens the document with other fonts
or another program. If it's 0, each is a part of the document, which may be all
of it: don't call it a page.

### What it reads

Paragraphs and table rows are lines. A row's cells have tabs between them, or are
below each other if one of them has several paragraphs. Text boxes are after the
paragraph they belong to, notes are at the end of the page that refers to them,
and each header and footer is only on the first page that has it. Tracked changes
are taken as accepted, and fields have their results.

Left out: comments, hidden text, pictures, and the characters of fonts of symbols.
These are too, though someone may miss them:

- A number that isn't sure (see below)
- That a style hides text or starts a page, if the paragraph doesn't say so itself
- Documents inside the document, charts and diagrams
- In a .doc, how a table in a table is laid out: each paragraph is a line. A text
  box in a group of shapes is at the document's end, and those of headers are on
  the first page.

### Numbers

The numbers that Word gives to paragraphs by itself, such as "1.", "a)", "II" or
"Primero.-", are before their text. They come from the paragraph's list or its
style's. Bullets are "•". A number is left out, and only its text is there, if:

- It has the number of a higher level that no paragraph has had yet
- Its format isn't digits, letters, Roman numerals, "1º" or Spanish words, or it's in
  words past 99 or "Décimo", or nothing says that the paragraph is in Spanish. For a .doc,
  that's the language of the program that saved it.
- It's in a header, a footer or a note

Numbers in words are masculine ("Primero"), as Word has no feminine ones. "Primero"
and so on are only read up to ten, as how Word spells the rest isn't known.

## How it's safe

It's made to be safe with a damaged or malicious document: it opens no files,
starts no programs and uses no network, runs no macros and follows no links.
`src/lib.rs` forbids `unsafe`, as do `miniz_oxide` and `quick-xml`, which read
Deflate and XML. `memchr`, which `quick-xml` looks for bytes with, has some, and so
does `src/memory.rs`, to count the memory that the program has. Whoever runs it on
strangers' documents should still limit its time and memory, and what it can open.

- What's decompressed is limited to 128 MB for a document, and the memory that it
  asks for to 1 GB.
- XML that defines its own entities is refused, and nothing takes more stack for
  being deep. Tables and text boxes can be 32 deep in each other.
- A chain of sectors that goes round is refused, as are pieces of text that
  together are longer than the file.
- A document of more than 20,000 pages is refused.

Small files can still be made to take it a long time, so whoever runs it on files from
outside should give it a time limit. An ordinary document takes much less than a
second. macOS keeps the memory that a program frees for a while, so there the
program can seem to take more than it has.

## Working on it

    cargo test
    cargo clippy --all-targets -- -D warnings
    cargo fmt

`tests/files/make` makes the documents that the tests have from `demanda.rtf`, with
macOS's `textutil`. `tests/made` makes the rest by hand. Never commit a document
that isn't made for a test, nor quote one.

To build the program that's released, for this computer or for any Linux:

    cargo build --locked --profile dist
    cargo build --locked --profile dist --target x86_64-unknown-linux-musl

### Fuzzing

`fuzz/` has a target for each format, for
[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz), with AddressSanitizer:

    cargo install --locked cargo-fuzz --version 0.13.2
    fuzz/run docx 300

runs one for five minutes, and `fuzz/run all 60` both for one each. What it finds
is saved in `fuzz/artifacts`.

## Licence

MIT or Apache 2.0, as you like: see [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE). The program has `miniz_oxide`, `adler2`,
`quick-xml` and `memchr` in it, which are all under the MIT licence, some with
others to choose from. Their licences have to go with it wherever it's released.
