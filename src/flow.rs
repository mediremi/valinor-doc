//! Text in reading order with the page breaks in it, which both formats are
//! read into.

use crate::{Refusal, Result};
use std::collections::HashSet;

const MAX_PAGES: usize = 20_000;

/// What starts a piece of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Nothing: it goes on where the last one ended
    Same,
    /// A page break that someone put there
    Page,
    /// A paragraph that always starts a page
    Paragraph,
    /// A section, by its number. Its kind says whether it starts a page.
    Section(usize),
    /// Where a page started when Word last laid the document out. Word marks
    /// those of the other kinds with it too.
    LaidOut,
}

#[derive(Debug)]
struct Piece {
    start: Start,
    text: String,
    /// The footnotes and endnotes that it refers to
    notes: String,
}

#[derive(Debug, Default)]
pub struct Flow {
    /// The first one, if there's any, starts with `Start::Same`
    pieces: Vec<Piece>,
}

/// Where text ends, for putting something there later.
#[derive(Debug, Clone, Copy)]
pub struct Place {
    piece: usize,
    byte: usize,
}

#[derive(Debug, Default)]
pub struct Section {
    /// It goes on in the page where the last one ended
    pub is_continuous: bool,
    pub headers: Vec<String>,
    pub footers: Vec<String>,
}

impl Flow {
    pub fn start(&mut self, start: Start) {
        if self.pieces.is_empty() && start != Start::Same {
            self.start(Start::Same);
        }
        self.pieces.push(Piece {
            start,
            text: String::new(),
            notes: String::new(),
        });
    }

    fn last(&mut self) -> &mut Piece {
        if self.pieces.is_empty() {
            self.start(Start::Same);
        }
        let last = self.pieces.len() - 1;
        &mut self.pieces[last]
    }

    pub fn push(&mut self, c: char) {
        self.last().text.push(c);
    }

    /// Where its text ends.
    pub fn place(&mut self) -> Place {
        let byte = self.last().text.len();
        Place {
            piece: self.pieces.len() - 1,
            byte,
        }
    }

    pub fn insert(&mut self, at: Place, text: &str) {
        self.pieces[at.piece].text.insert_str(at.byte, text);
    }

    pub fn push_str(&mut self, text: &str) {
        self.last().text.push_str(text);
    }

    /// Adds a text of its own after the paragraph, such as a text box.
    pub fn push_block(&mut self, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.push_str(text);
            self.push('\n');
        }
    }

    pub fn note(&mut self, note: &str) {
        let notes = &mut self.last().notes;
        notes.push_str(note.trim());
        notes.push('\n');
    }

    pub fn append(&mut self, other: Flow) {
        for piece in other.pieces {
            if piece.start != Start::Same {
                self.start(piece.start);
            }
            let last = self.last();
            add(&mut last.text, piece.text);
            add(&mut last.notes, piece.notes);
        }
    }

    /// Adds a table's row. A row that goes over a page break has it in each of
    /// its cells, so what they have before it goes together, and so does what
    /// they have after it.
    pub fn row(&mut self, mut cells: Vec<Flow>) {
        // If the whole row is after a break, each cell that has it starts with it
        let is_after_break = cells
            .iter()
            .filter(|cell| cell.pieces.len() > 1)
            .all(|cell| is_blank(&cell.pieces[0].text));
        if is_after_break {
            let mut start = None;
            for cell in &mut cells {
                if cell.pieces.len() > 1 {
                    cell.pieces.remove(0);
                    start = start.or(Some(cell.pieces[0].start));
                    cell.pieces[0].start = Start::Same;
                }
            }
            if let Some(start) = start {
                self.start(start);
            }
        }

        let mut parts: Vec<(Start, Vec<String>, String)> = Vec::new();
        for cell in cells {
            let is_empty = cell.pieces.is_empty();
            for (index, piece) in cell.pieces.into_iter().enumerate() {
                if index == parts.len() {
                    parts.push((piece.start, Vec::new(), String::new()));
                }
                parts[index].1.push(piece.text);
                parts[index].2.push_str(&piece.notes);
            }
            if is_empty {
                if parts.is_empty() {
                    parts.push((Start::Same, Vec::new(), String::new()));
                }
                parts[0].1.push(String::new());
            }
        }
        for (start, texts, notes) in parts {
            if start != Start::Same {
                self.start(start);
            }
            let texts = texts.into_iter().map(trimmed).collect::<Vec<_>>();
            // Cells with paragraphs in them are easier to read below each other
            let has_lines = texts.iter().any(|text| text.contains('\n'));
            if texts.iter().any(|text| !text.is_empty()) {
                let to = &mut self.last().text;
                for (index, text) in texts.into_iter().enumerate() {
                    if index > 0 && !has_lines {
                        to.push('\t');
                    }
                    let is_line = has_lines && !text.is_empty();
                    add(to, text);
                    if is_line {
                        to.push('\n');
                    }
                }
                if !has_lines {
                    to.push('\n');
                }
            }
            add(&mut self.last().notes, notes);
        }
    }

    /// All of its text, for what's on one page: a note, a header or a text box.
    pub fn into_text(self) -> String {
        let mut text = String::new();
        for piece in self.pieces {
            add(&mut text, piece.text);
            add(&mut text, piece.notes);
        }
        text
    }

    /// The text of each page. A header or footer is only in the first page that
    /// has it, and notes are at the end of the page that refers to them.
    pub fn into_pages(self, sections: &[Section]) -> Result<Vec<String>> {
        let mut pages = vec![Page::default()];
        let mut seen = HashSet::new();
        // Whether nothing has been written yet
        let mut is_blank_yet = true;
        // Whether the page was started by a break that Word may mark again
        let mut is_marked_again = false;
        if let Some(section) = sections.first() {
            pages[0].add(section, &mut seen);
        }
        for piece in self.pieces {
            let is_first = pages.len() == 1 && is_blank_yet;
            let is_new = match piece.start {
                Start::Same => false,
                Start::Page => true,
                Start::Paragraph => !is_first,
                Start::Section(number) => sections.get(number).is_none_or(|s| !s.is_continuous),
                Start::LaidOut => !is_marked_again,
            };
            if piece.start == Start::LaidOut {
                is_marked_again = false;
            } else if is_new {
                is_marked_again = true;
            }
            if is_new {
                if pages.len() == MAX_PAGES {
                    return Err(Refusal::TooMuch);
                }
                pages.push(Page::default());
            }
            let last = pages.len() - 1;
            let page = &mut pages[last];
            if let Start::Section(number) = piece.start {
                if let Some(section) = sections.get(number) {
                    page.add(section, &mut seen);
                }
            }
            if !is_blank(&piece.text) {
                is_blank_yet = false;
                is_marked_again = false;
            }
            add(&mut page.text, piece.text);
            add(&mut page.notes, piece.notes);
        }
        Ok(pages.into_iter().map(Page::text).collect())
    }
}

#[derive(Default)]
struct Page {
    headers: String,
    text: String,
    notes: String,
    footers: String,
}

impl Page {
    fn add<'a>(&mut self, section: &'a Section, seen: &mut HashSet<&'a str>) {
        for (texts, to) in [
            (&section.headers, &mut self.headers),
            (&section.footers, &mut self.footers),
        ] {
            for text in texts {
                if seen.insert(text.trim()) {
                    to.push_str(text.trim());
                    to.push('\n');
                }
            }
        }
    }

    /// What it says, with at most one empty line at a time.
    fn text(self) -> String {
        let mut text = String::new();
        for part in [&self.headers, &self.text, &self.notes, &self.footers] {
            let mut empty_lines = 0;
            for line in part.lines() {
                let start = text.len();
                if start > 0 {
                    text.push_str(if empty_lines > 0 { "\n\n" } else { "\n" });
                }
                let words = text.len();
                text.extend(line.chars().filter_map(plain));
                text.truncate(text.trim_end().len().max(words));
                if text[words..].trim().is_empty() {
                    text.truncate(start);
                    empty_lines += 1;
                } else {
                    empty_lines = 0;
                }
            }
        }
        text
    }
}

/// A character as someone would search for it.
fn plain(c: char) -> Option<char> {
    match c {
        '\t' => Some(c),
        // Spaces and hyphens where a line can't end
        '\u{a0}' | '\u{202f}' => Some(' '),
        '\u{2011}' => Some('-'),
        // Where a word may be hyphenated
        '\u{ad}' => None,
        c if c.is_control() => None,
        c => Some(c),
    }
}

/// Adds a text, without copying it if it's the first one: one in many tables would
/// be copied for each.
fn add(to: &mut String, text: String) {
    if to.is_empty() {
        *to = text;
    } else {
        to.push_str(&text);
    }
}

fn trimmed(mut text: String) -> String {
    text.truncate(text.trim_end().len());
    text.drain(..text.len() - text.trim_start().len());
    text
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// The fields that text is in. A field has its code, then its result.
#[derive(Debug, Default)]
pub struct Fields {
    /// Whether each is still at its code, the outermost first
    open: Vec<bool>,
    at_code: usize,
}

impl Fields {
    pub fn begin(&mut self) {
        self.open.push(true);
        self.at_code += 1;
    }

    pub fn separate(&mut self) {
        if let Some(is_at_code @ true) = self.open.last_mut() {
            *is_at_code = false;
            self.at_code -= 1;
        }
    }

    pub fn end(&mut self) {
        if self.open.pop() == Some(true) {
            self.at_code -= 1;
        }
    }

    /// Whether what comes now is part of a field's code.
    pub fn is_code(&self) -> bool {
        self.at_code > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flow of texts, and what starts each.
    fn flow(pieces: &[(Start, &str)]) -> Flow {
        let mut flow = Flow::default();
        for (start, text) in pieces {
            if *start != Start::Same {
                flow.start(*start);
            }
            flow.push_str(text);
        }
        flow
    }

    fn pages(flow: Flow) -> Vec<String> {
        flow.into_pages(&[]).unwrap()
    }

    #[test]
    fn a_row_over_a_page_break_has_each_cells_part_on_its_page() {
        use Start::{LaidOut, Same};
        let mut table = Flow::default();
        table.row(vec![
            flow(&[(Same, "a"), (LaidOut, "b")]),
            Flow::default(),
            flow(&[(Same, "c"), (LaidOut, "d")]),
        ]);
        assert_eq!(pages(table), ["a\t\tc", "b\td"]);
    }

    #[test]
    fn a_row_that_starts_a_page_is_whole() {
        use Start::{LaidOut, Same};
        let mut table = flow(&[(Same, "antes\n")]);
        table.row(vec![flow(&[(LaidOut, "a")]), flow(&[(Same, "b")])]);
        table.row(vec![
            flow(&[(Same, ""), (LaidOut, "c")]),
            flow(&[(Same, ""), (LaidOut, "d")]),
        ]);
        assert_eq!(pages(table), ["antes", "a\tb", "c\td"]);
    }

    #[test]
    fn an_empty_page_is_a_page() {
        use Start::{LaidOut, Page, Paragraph, Same};
        let breaks = [
            (Same, "a"),
            (Page, ""),
            (LaidOut, ""),
            (Page, ""),
            (LaidOut, "b"),
        ];
        assert_eq!(pages(flow(&breaks)), ["a", "", "b"]);
        // It would start the page that's already there
        assert_eq!(pages(flow(&[(Paragraph, "a")])), ["a"]);
    }

    #[test]
    fn a_long_blank_start_is_read_once() {
        let mut breaks = vec![(Start::Paragraph, ""); 100_000];
        let blank = " ".repeat(1_000_000);
        breaks.insert(0, (Start::Same, &blank));
        let before = std::time::Instant::now();
        assert_eq!(pages(flow(&breaks)), [""]);
        assert!(before.elapsed().as_secs() < 5);
    }

    #[test]
    fn too_many_pages_are_refused() {
        let breaks = vec![(Start::Page, ""); MAX_PAGES];
        assert_eq!(flow(&breaks).into_pages(&[]), Err(Refusal::TooMuch));
    }

    #[test]
    fn text_is_as_someone_would_search_for_it() {
        let text = "a\u{a0}b \n\n\n\nc\u{ad}d\u{2011}e\u{1}\n";
        assert_eq!(pages(flow(&[(Start::Same, text)])), ["a b\n\ncd-e"]);
    }

    #[test]
    fn fields_that_end_without_starting_change_nothing() {
        let mut fields = Fields::default();
        fields.end();
        fields.separate();
        assert!(!fields.is_code());
        fields.begin();
        fields.begin();
        fields.separate();
        fields.end();
        assert!(fields.is_code());
        fields.separate();
        assert!(!fields.is_code());
    }
}
