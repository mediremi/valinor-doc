# valinor-doc

Reads the text of a Word document: a .docx, or a .doc of Word 97 to 2003. It also
describes a .docx for another program to draw it, and fills places in one.

It's made for our own needs, and may change with them: there's no promise of
support or of stability, and it doesn't take outside contributions.

## Using it

The document goes in by standard input:

    valinor-doc pages < document.docx      its text, page by page
    valinor-doc template < document.docx   its layout, as JSON
    valinor-doc picture 0 < document.docx  one of the pictures in that JSON
    valinor-doc fill < input               a copy with other texts in some places

`pages` writes 1 if these are the document's pages, or 0 if they may not be (see
below), then how many there are, then for each its text's length in bytes and its
text in UTF-8. The numbers have 32 bits, the highest first.

It never writes anything else, not even an error's message, which could quote the
document. Its exit status says what happened:

| Status | |
|---|---|
| 0 | It did it |
| 2 | It was started with the wrong arguments, or what `fill` got isn't what it takes |
| 3 | The document needs a password |
| 4 | It's damaged |
| 5 | It's over a limit: it took more than 1 GB of memory, or has too much in it |
| 6 | It isn't a .docx, nor a .doc of Word 97 or later. RTF, OpenDocument and Word 95 aren't |
| 7 | What's asked for isn't there: there's no such picture, or a place has another text or can't be filled |
| 8 | It has tracked changes or comments |
| 9 | It's Word's, but not a plain .docx, and only `pages` can read it: a .doc, a template (.dotx), or a file with macros, a signature, XML that isn't UTF-8 or other documents in it. Saving it again as a .docx is enough |
| 10 | The picture isn't a PNG, a JPEG or a GIF, or is over 10 MB |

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

## `template`

It takes a plain .docx of up to 10 MB, and writes up to 5 MB of JSON:

```json
{
  "parts": ["word/document.xml", "word/header1.xml"],
  "pictures": ["png", null],
  "default": {"font": "Calibri", "size": 11},
  "sections": [{
    "start": "page", "page": [612, 792], "margins": [72, 72, 72, 72],
    "header_at": 36, "footer_at": 36, "header": {"default": 0}, "footer": {},
    "body": [
      {"at": [0, 0], "align": "center", "space": [0, 8], "line": 1.15, "keep_next": true,
       "number": {"t": "1.", "b": true}, "runs": [
        {"t": "Lease of ", "from": 0, "b": true},
        {"t": "A Street 1", "from": 9}
      ]},
      {"widths": [234, 234], "borders": true, "rows": [
        {"cells": [{"across": 1, "down": 1, "blocks": []}]}
      ]}
    ]
  }],
  "headers": [[
    {"at": [1, 0], "runs": [
      {"object": "picture", "from": 0, "picture": 0, "width": 120, "height": 40},
      {"t": "Page ", "from": 1},
      {"t": "1", "from": 6, "locked": true, "number": "page"}
    ]}
  ]],
  "notes": [],
  "left_out": []
}
```

Lengths are in points. What's optional below is left out if it's false, nothing or
the default.

**A place** in the document is a part, a paragraph and where it starts and ends in the
paragraph's text. `at` has the first two: the index in `parts`, and the number of the
paragraph there. `from` is where a run starts, in units of UTF-16, as in JavaScript. A
paragraph's text is that of all of its runs joined; an object and a page or column
break are one unit each.

- `pictures`: the kind of each, `png`, `jpeg` or `gif`, or null if `picture` won't
  give it.
- `default`: the document's `font` and `size`. Without a font, Word uses Times New Roman.
- `sections`: `start` is how it starts: `page`, `continuous`, `column`, `odd` or `even`.
  `page` is its width and height, and `margins` its top, right, bottom and left. Word
  gives the header or footer more room if it needs it, unless the margin is negative.
  Optional: `columns` (how many, and the space between them), `first_number` if page
  numbers start again, and `number_format`, by its name in the standard (`upperRoman`).
- `header` and `footer`: the index in `headers` of the one for each kind of page. With
  `own_first`, the section's first page has `first`, or nothing if it isn't there, and
  with `own_even` even pages have `even`. All the others have `default`.
- A paragraph's optional `align` (`center`, `right` or `justify`), `indent` (from the
  left, of the first line from that, and from the right), `space` (before and after),
  `line` (times the font's height), `line_exactly`, `line_at_least`, `page_before`,
  `keep_next`, `keep_lines`, `widow_control` (true unless it's there), and `number`. An
  empty one can have a `font` and `size`.
- Between two paragraphs there's the larger of the space after one and that before the
  other, not both, unless the document has `adds_spaces`.
- A paragraph can have `borders`, a list of which of `top`, `right`, `bottom`, `left` and
  `between` it has. Those next to each other with the same ones and the same indent are in
  one box: between them there's only a line if they have `between`, which is nothing
  otherwise.
- One without text is `locked` if it's in what Word works out: nothing can be put there.
- A `number` has its text (`t`), as in `pages`, and what a run can have of how it looks. It
  starts where the first line does, unless its `align` is `right`, when it ends there, or
  `center`. After it there's a tab, unless `then` is `space` or `nothing`.
- A run's optional `b`, `i`, `u`, `strike`, `caps`, `font` and `size`, its `color` as six
  hexadecimal digits, and its `highlight`: the same, or a name that Word has for one
  (`yellow`, `darkBlue`). Without a `color`, text on a dark one is white.
- `locked` text is what Word works out by itself, such as a field's result or a note's
  number, and what's chosen in a form's list or box (☐ or ☒). What someone wrote in a link,
  a form or a merge isn't, nor are the document's properties. A cross-reference (`REF`) is
  if it has all of its bookmark's text, in one paragraph and as it is there. If it's a
  page's, `number` is `page`, `pages` (how many there are) or `section_pages`, with a
  `format` if it has its own; its text may be empty.
- `{"break": "page", "from": 7}` is a page break, or a `column` break. `last_page` is
  where a page started when Word last saved it: a hint, which isn't in the text.
- An `object` is a `picture`, `shape`, `chart` or `equation`, most with a `width` and a
  `height`. A picture has its index in `pictures`, if it can be shown, its `alt` text, and
  what's cut (`crop`) from its left, top, right and bottom, in percent. A shape has the
  `blocks` that are in it. A horizontal line across the column is a shape without a `width`.
- One that isn't in the line of text has an `anchor`: `x` and `y`, each with what it's
  `from` (`page`, `margin`, `column`, `paragraph` or another of the standard's) and an
  `offset` or an `align`; `wrap` (`square`, `tight`, `through`, `top_bottom` or `none`);
  and `behind` if it's behind the text.
- A table's `widths` are those of its columns, which can be more or fewer than its cells
  go over in a damaged one. If `borders` is true, each cell has one at each side.
  Otherwise, those that have any have their own `borders`: which of `top`, `right`,
  `bottom` and `left`. There's one between two cells if either has it.
- A table's cells go over `across` columns and `down` rows, and those that others go
  over aren't there. Optional in a row: `height`, `header` if it's repeated on each page,
  and `whole` if it isn't split between pages.
- `notes`: the footnotes and endnotes, in the order that the text refers to them: each
  has its `number`, which is `[1]`, `[i]` or its own mark (`*`), as it is in the text, and
  the `blocks` that it says.
- `left_out`: the kinds of objects that can only be drawn as a box.

Its strings are what the document has: escape them. It isn't all that Word knows, so a
page can end elsewhere than in Word. These aren't there:

- Of text: superscript, small capitals and the space between letters
- Of paragraphs: tab stops, shading, frames (`framePr`), and how borders look
- Of tables: alignment, indent (`tblInd`), where one that floats is (`tblpPr`), cells'
  margins, colours and vertical alignment, conditional formats, how borders look, and
  whether heights are exact
- Of pages: mirrored margins, borders, line numbers, vertical alignment, and columns of
  different widths
- That a picture is rotated

Hidden text is there as if it
weren't hidden, and a character of a font of symbols is "□".

Nothing outside of the file is ever fetched, so a picture that's only linked is a box.

## `fill`

It writes a copy of a .docx with other texts in some of its places, which are those
that `template` gives. Its input is how many places there are, each place, and then the
document. A place is:

1. Its part, such as `word/document.xml`
2. Its paragraph, where it starts and where it ends: three numbers
3. The text that has to be there. It can be nothing, from 0 to 0, only in a paragraph
   without any text, such as an empty cell's, and not in what Word works out
4. A byte: 0, or 1 if it's still to be filled, for its text to be highlighted in yellow
5. The text to write, in which a tab and a new line are those of Word

Numbers have 32 bits, the highest first, and a text is its length in bytes and then its
UTF-8. For example, in hexadecimal, to write "Ana" in place of "Eva" at the start of a
document:

    00000001                                       one place
    00000011 776f72642f646f63756d656e742e786d6c    word/document.xml
    00000000 00000000 00000003                     paragraph 0, from 0 to 3
    00000003 457661                                Eva
    00                                             filled
    00000003 416e61                                Ana
    504b0304...                                    the .docx

The new text looks like the first character that it replaces, but without a highlight or
shading. A new line in it stretches the line before it in a justified paragraph.

If any place has another text than it should, or has locked text, an object or a page
break, or is over another place or in a header that no page shows, nothing is written
(status 7). Neither is it if a tag around a place says what a prefix of XML is, which
Word doesn't do there (status 9). It takes up to 10,000 places with 1 MB of text, and
writes up to 20 MB.

The rest of the document is copied as it is, byte by byte, except for what could still
say what was there before:

- The document's properties, its thumbnail, the names of those who changed it and the
  data that its content controls show (`docProps`, `customXml` and `people.xml`) are
  left out, as are the links from controls to that data (`dataBinding`). Fields that show
  properties or variables are now their text.
- The document's variables, and where its template and the data that it was merged with
  are, are left out.
- So are headers and footers that no page shows, and parts that nothing refers to.
- Drawings and tables lose their names and alternative texts, and signature lines who
  should sign.
- A link, a form's field, a content control or a tag around a place is taken off, and its
  text stays, without a link's style. A protection that only lets forms be filled then
  goes too, or nobody could write there.
- A cross-reference (`REF`) that `template` says is `locked` has the new text of its
  bookmark too. It isn't one any more if the place starts before the bookmark. The others
  are text, with places of their own, and are taken off if they have one.
- The copy for older programs of a text box with a place in it is emptied. They
  don't show that text box.

These stay, and can have what was there before: names of bookmarks, codes of fields, links
and controls that have no place in them, glossaries, what pictures show, the text of
watermarks, the workbooks of charts and other files in the document, and what Word works
out again by itself, such as a table of contents. The last is `locked` in what `template`
says of the copy.

If a bookmark has nothing left in it, Word shows an error in what refers to it once it
works that out again.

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
  being deep. Tables and text boxes can be 32 deep in each other, and for `template`
  and `fill`, elements 1,000.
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

`fuzz/` has a target for each format, for `template` and for `fill`, for
[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz), with AddressSanitizer:

    cargo install --locked cargo-fuzz --version 0.13.2
    fuzz/run docx 300

runs one for five minutes, and `fuzz/run all 60` all of them for one each. What it finds
is saved in `fuzz/artifacts`.

## Licence

MIT or Apache 2.0, as you like: see [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE). The program has `miniz_oxide`, `adler2`,
`quick-xml` and `memchr` in it, which are all under the MIT licence, some with
others to choose from. Their licences have to go with it wherever it's released.
