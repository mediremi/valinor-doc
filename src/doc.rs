//! .doc, of Word 97 to 2003 (MS-DOC). The text is in pieces, each in 8 or 16
//! bits a character, and all that's known about it goes by a position: in the
//! file (FC), as for what's deleted, or in the text (CP), as for its notes.

use crate::bytes::{slice, u16_at, u32_at, u8_at, usize_at};
use crate::cfb::Cfb;
use crate::doc_numbers::{Marks, Numbering};
use crate::flow::{Fields, Flow, Section, Start};
use crate::{Document, Refusal, Result};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

// The characters that aren't text
const HIDDEN: u16 = 0;
const CELL_END: u16 = 0x07;
const LINE_END: u16 = 0x0b;
/// A page break, or the end of a section
const PAGE_END: u16 = 0x0c;
const PARAGRAPH_END: u16 = 0x0d;
const COLUMN_END: u16 = 0x0e;
const FIELD_BEGIN: u16 = 0x13;
const FIELD_SEPARATE: u16 = 0x14;
const FIELD_END: u16 = 0x15;
const HYPHEN: u16 = 0x1e;
// Those that are text unless their properties say that they're special: a symbol of
// another font, and what's around a content control
const SYMBOL: u16 = 0x28;
const CONTROL_START: u16 = 0x3c;
const CONTROL_END: u16 = 0x3e;
// Our own, in place of CELL_END and PARAGRAPH_END, for what a paragraph's
// properties say of them
const ROW_END: u16 = 0x06;
const PARAGRAPH_END_IN_CELL: u16 = 0x10;

/// The lists that the start of the file has the places of, by their numbers
mod list {
    pub const STYLES: usize = 1;
    pub const FOOTNOTE_PLACES: usize = 2;
    pub const FOOTNOTES: usize = 3;
    pub const SECTIONS: usize = 6;
    pub const HEADERS: usize = 11;
    pub const CHARACTERS: usize = 12;
    pub const PARAGRAPHS: usize = 13;
    pub const PROPERTIES: usize = 31;
    pub const PIECES: usize = 33;
    pub const SHAPES: usize = 40;
    pub const ENDNOTE_PLACES: usize = 46;
    pub const ENDNOTES: usize = 47;
    pub const TEXT_BOXES: usize = 56;
    pub const NUMBERED: usize = 73;
    pub const NUMBERED_USES: usize = 74;
}

/// Of all the properties that are read from the `Data` stream, as paragraphs can
/// share them
const MAX_ELSEWHERE: usize = 64 * 1024 * 1024;

/// Some programs say that every .doc has one page. One with more characters than
/// this seldom has.
const MOST_ON_ONE_PAGE: usize = 3_000;

/// Properties, by the numbers of what sets them
mod property {
    pub const DELETED: u16 = 0x0800;
    pub const VANISHED: u16 = 0x083c;
    /// The character stands for something else
    pub const SPECIAL: u16 = 0x0855;
    pub const IN_TABLE: u16 = 0x2416;
    pub const ROW_END: u16 = 0x2417;
    pub const PAGE_BREAK_BEFORE: u16 = 0x2407;
    pub const SECTION_BREAK: u16 = 0x3009;
    /// The place in the `Data` stream of a paragraph's properties, instead of
    /// those that it has here
    pub const ELSEWHERE: u16 = 0x6646;
    /// The place there of more properties, which a table has
    pub const MORE_ELSEWHERE: u16 = 0x646b;
}

pub fn read(file: &[u8]) -> Result<Document> {
    let cfb = Cfb::open(file)?;
    if cfb.has("EncryptedPackage") {
        // A .docx with a password
        return Err(Refusal::Protected);
    }
    if !cfb.has("WordDocument") {
        return Err(Refusal::NotWord);
    }
    let word = cfb.read("WordDocument")?;
    let flags = flags(&word)?;
    let table = cfb.read(if flags & 0x0200 != 0 {
        "1Table"
    } else {
        "0Table"
    })?;
    // It has mostly pictures, so it can do without it
    let data = cfb.read("Data").unwrap_or_default();
    read_streams(&word, &table, &data)
}

fn flags(word: &[u8]) -> Result<u16> {
    // Word 6 and 95 have another number, and another layout
    if u16_at(word, 0)? != 0xa5ec || u16_at(word, 2)? < 0xc0 {
        return Err(Refusal::NotWord);
    }
    let flags = u16_at(word, 10)?;
    if flags & 0x0100 != 0 {
        return Err(Refusal::Protected);
    }
    Ok(flags)
}

pub fn read_streams(word: &[u8], table: &[u8], data: &[u8]) -> Result<Document> {
    flags(word)?;
    let doc = Doc::open(word, table, data)?;
    let [body, footnotes, headers, _, _, endnotes, boxes, header_boxes] = doc.stories()?;

    let mut extras: HashMap<usize, Extra> = HashMap::new();
    for &at in &doc.page_breaks_before {
        extras.entry(at).or_default().has_page_break = true;
    }
    let mut sections = Vec::new();
    let marked = doc.plc(list::SECTIONS, 12)?;
    for (number, (at, section)) in marked.iter().enumerate() {
        extras.entry(at.start).or_default().section = Some(number);
        sections.push(Section {
            is_continuous: is_continuous(word, section),
            ..Section::default()
        });
    }
    // The first six are what's between a page's text and its notes. Then each
    // section has six: for even and odd pages, its headers and then its footers,
    // and those of its first page.
    let stories = doc.stories_of(list::HEADERS);
    for (number, (at, _)) in stories.iter().enumerate().skip(6) {
        let Some(section) = sections.get_mut(number / 6 - 1) else {
            break;
        };
        let text = doc.text(&headers, at);
        match number % 6 {
            0 | 1 | 4 => section.headers.push(text),
            _ => section.footers.push(text),
        }
    }
    // Those in headers, as in a letterhead, aren't matched to their section
    if let Some(section) = sections.first_mut() {
        let all = 0..header_boxes.len();
        section.headers.push(doc.text(&header_boxes, &all));
    }
    for (places, notes, story) in [
        (list::FOOTNOTE_PLACES, list::FOOTNOTES, &footnotes),
        (list::ENDNOTE_PLACES, list::ENDNOTES, &endnotes),
    ] {
        let places = doc.plc(places, 2).unwrap_or_default();
        for ((place, _), (at, _)) in places.iter().zip(&doc.stories_of(notes)) {
            let note = doc.text(story, at);
            extras.entry(place.start).or_default().notes.push(note);
        }
    }

    // A text box is where its shape is, which it has the number of
    let shapes = doc.plc(list::SHAPES, 26).unwrap_or_default();
    let mut places = HashMap::new();
    for (at, shape) in &shapes {
        places.insert(u32_at(shape, 0)?, at.start);
    }
    let mut unplaced = String::new();
    for (at, text_box) in &doc.plc(list::TEXT_BOXES, 22).unwrap_or_default() {
        let text = doc.text(&boxes, at);
        match places.get(&u32_at(text_box, 14)?) {
            Some(&place) if place < body.end => {
                extras.entry(place).or_default().boxes.push_str(&text)
            },
            _ => unplaced.push_str(&text),
        }
    }

    // Text matters more than its numbers, so damage in those only loses them
    let mut numbering = doc.numbering().unwrap_or_default();
    let mut flow = doc.flow(body, &extras, &mut numbering);
    flow.push_block(&unplaced);
    let pages = flow.into_pages(&sections)?;
    let counted = doc.list(list::PROPERTIES).and_then(|list| u16_at(list, 46));
    let counted = counted.ok().filter(|&counted| {
        counted != 1
            || pages
                .iter()
                .all(|page| page.chars().count() <= MOST_ON_ONE_PAGE)
    });
    Ok(Document::new(pages, counted.map(usize::from)))
}

/// What there is at a character of the body.
#[derive(Default)]
struct Extra {
    has_page_break: bool,
    /// The number of the section that starts there
    section: Option<usize>,
    notes: Vec<String>,
    boxes: String,
}

struct Doc<'a> {
    word: &'a [u8],
    table: &'a [u8],
    data: &'a [u8],
    /// The characters, without those that were deleted or are hidden
    units: Vec<u16>,
    page_breaks_before: Vec<usize>,
    /// What the paragraphs that end at a character say of their numbers
    marks: HashMap<usize, Marks>,
}

impl<'a> Doc<'a> {
    fn open(word: &'a [u8], table: &'a [u8], data: &'a [u8]) -> Result<Self> {
        let mut doc = Self {
            word,
            table,
            data,
            units: Vec::new(),
            page_breaks_before: Vec::new(),
            marks: HashMap::new(),
        };
        doc.read_pieces()?;
        Ok(doc)
    }

    /// One of the lists that `list` has the numbers of. It's empty if the
    /// document has none.
    fn list(&self, number: usize) -> Result<&'a [u8]> {
        if number >= u16_at(self.word, 152)? as usize {
            return Ok(&[]);
        }
        let at = 154 + 8 * number;
        match usize_at(self.word, at + 4)? {
            0 => Ok(&[]),
            length => slice(self.table, usize_at(self.word, at)?, length),
        }
    }

    fn numbering(&self) -> Result<Numbering> {
        let start = |number| {
            let is_there = !self.list(number).ok()?.is_empty();
            usize_at(self.word, 154 + 8 * number)
                .ok()
                .filter(|_| is_there)
        };
        Numbering::read(
            self.table,
            self.list(list::STYLES)?,
            start(list::NUMBERED),
            start(list::NUMBERED_USES),
            // The language of the program that saved it
            u16_at(self.word, 6)? & 0x3ff == 0x0a,
        )
    }

    /// A list of places, with `bytes` bytes about each.
    fn plc(&self, number: usize, bytes: usize) -> Result<Plc<'a>> {
        plc(self.list(number)?, bytes)
    }

    /// Where the headers or notes are in their story. The list's last place means
    /// nothing. If the list is damaged, only they are lost.
    fn stories_of(&self, number: usize) -> Plc<'a> {
        let list = self.list(number).unwrap_or_default();
        plc(&list[..list.len().saturating_sub(4)], 0).unwrap_or_default()
    }

    /// Where the body is, and what comes after it: footnotes, headers, macros,
    /// comments, endnotes, text boxes, and the headers' text boxes.
    fn stories(&self) -> Result<[Range<usize>; 8]> {
        let mut stories = [const { 0..0 }; 8];
        let mut start = 0usize;
        for (number, story) in stories.iter_mut().enumerate() {
            let end = start + usize_at(self.word, 76 + 4 * number)?;
            *story = start..end;
            start = end;
        }
        if start > self.units.len() {
            return Err(Refusal::Unreadable);
        }
        Ok(stories)
    }

    fn read_pieces(&mut self) -> Result<()> {
        let list = self.list(list::PIECES)?;
        // Whether each change hides the pieces that have it, by its number
        let mut changes = Vec::new();
        let mut at = 0;
        while u8_at(list, at)? == 1 {
            let length = u16_at(list, at + 1)? as usize;
            changes.push(is_hidden(slice(list, at + 3, length)?));
            at += 3 + length;
        }
        let pieces = plc(slice(list, at + 5, usize_at(list, at + 1)?)?, 8)?;

        let characters = self.runs(list::CHARACTERS, |page, at| {
            let length = u8_at(page, at)? as usize;
            let changes = slice(page, at + 1, length)?;
            let is_special = value(changes, property::SPECIAL) == Some(1);
            Ok(match is_hidden(changes) {
                true => Some(Character::Hidden),
                false => is_special.then_some(Character::Special),
            })
        })?;
        let mut bytes_left = MAX_ELSEWHERE;
        let paragraphs = self.runs(list::PARAGRAPHS, |page, at| {
            Paragraph::read(page, at, self.data, &mut bytes_left).map(Some)
        })?;

        for (at, piece) in &pieces {
            let place = u32_at(piece, 2)?;
            // In 8 bits it's twice what it is
            let (start, bytes) = match place & 0x4000_0000 {
                0 => ((place & 0x3fff_ffff) as usize, 2),
                _ => ((place & 0x3fff_ffff) as usize / 2, 1),
            };
            let text = slice(self.word, start, at.len().saturating_mul(bytes))?;
            // Each has its own place in the file, so more is damage
            if self.units.len() + at.len() > self.word.len() {
                return Err(Refusal::Unreadable);
            }
            let is_piece_hidden = match u16_at(piece, 6)? {
                // One change, by a number of its own: deleted, or hidden
                change if change & 1 == 0 => {
                    matches!(change >> 1 & 0x7f, 0x41 | 0x5c) && change >> 8 == 1
                },
                change => changes.get(change as usize >> 1) == Some(&true),
            };
            for (index, unit) in text.chunks_exact(bytes).enumerate() {
                let place = start + index * bytes;
                let paragraph = paragraphs.at(place);
                if paragraph.is_some_and(|(at, p)| at.start == place && p.has_page_break) {
                    self.page_breaks_before.push(self.units.len());
                }
                let unit = match *unit {
                    [low, high] => u16::from_le_bytes([low, high]),
                    [byte] => windows_1252(byte),
                    _ => HIDDEN,
                };
                let paragraph = paragraph.map(|(_, paragraph)| paragraph);
                if let (CELL_END | PAGE_END | PARAGRAPH_END, Some(paragraph)) = (unit, paragraph) {
                    if !paragraph.is_row_end {
                        self.marks.insert(self.units.len(), paragraph.marks);
                    }
                }
                let character = characters.at(place).map(|(_, character)| character);
                self.units.push(match unit {
                    CELL_END if paragraph.is_some_and(|p| p.is_row_end) => ROW_END,
                    // One that's deleted still has its cell
                    CELL_END => CELL_END,
                    _ if is_piece_hidden || character == Some(&Character::Hidden) => HIDDEN,
                    SYMBOL | CONTROL_START | CONTROL_END if character.is_some() => HIDDEN,
                    PARAGRAPH_END if paragraph.is_some_and(|p| p.is_in_table) => {
                        PARAGRAPH_END_IN_CELL
                    },
                    ROW_END | PARAGRAPH_END_IN_CELL => HIDDEN,
                    unit => unit,
                });
            }
        }
        Ok(())
    }

    /// The places in the file that `read` finds something about, from pages of
    /// 512 bytes that a list has the numbers of.
    fn runs<T>(
        &self,
        list: usize,
        mut read: impl FnMut(&[u8], usize) -> Result<Option<T>>,
    ) -> Result<Runs<T>> {
        // How much a page has about each run, of which the first byte is where
        // its properties are
        let entry_bytes = if list == list::PARAGRAPHS { 13 } else { 1 };
        let mut runs = Vec::new();
        let mut seen = HashSet::new();
        for (_, number) in &self.plc(list, 4)? {
            let number = usize_at(number, 0)? & 0x003f_ffff;
            if !seen.insert(number) {
                continue;
            }
            let page = slice(self.word, number * 512, 512)?;
            let count = page[511] as usize;
            for index in 0..count {
                let start = usize_at(page, 4 * index)?;
                let end = usize_at(page, 4 * index + 4)?;
                let at = u8_at(page, 4 * (count + 1) + entry_bytes * index)? as usize * 2;
                if at > 0 {
                    if let Some(found) = read(page, at)? {
                        runs.push((start..end, found));
                    }
                }
            }
        }
        runs.sort_by_key(|(at, _)| at.start);
        Ok(Runs(runs))
    }

    /// The text at a place in a story.
    fn text(&self, story: &Range<usize>, at: &Range<usize>) -> String {
        let start = story.start.saturating_add(at.start).min(story.end);
        let end = story.start.saturating_add(at.end).min(story.end);
        self.flow(start..end, &HashMap::new(), &mut Numbering::default())
            .into_text()
    }

    fn flow(
        &self,
        at: Range<usize>,
        extras: &HashMap<usize, Extra>,
        numbering: &mut Numbering,
    ) -> Flow {
        let mut flow = Flow::default();
        // A cell's text is known to be one when it ends
        let mut row = Vec::new();
        let mut now = Flow::default();
        let mut boxes = String::new();
        let mut fields = Fields::default();
        let mut half = None;
        // Where the paragraph's text starts, once it has some
        let mut start = None;
        let mut is_numbered = false;
        for at in at {
            let unit = self.units[at];
            match unit {
                FIELD_BEGIN => fields.begin(),
                FIELD_SEPARATE => fields.separate(),
                FIELD_END => fields.end(),
                _ => (),
            }
            let is_shown = !fields.is_code();
            let extra = extras.get(&at);
            if let Some(extra) = extra {
                if extra.has_page_break && is_shown {
                    now.start(Start::Paragraph);
                }
                if unit != HIDDEN && is_shown {
                    extra.notes.iter().for_each(|note| now.note(note));
                    boxes.push_str(&extra.boxes);
                }
            }
            let mut number = || {
                let marks = self.marks.get(&at).filter(|_| is_shown && !is_numbered)?;
                numbering.next(*marks)
            };
            match unit {
                CELL_END | PARAGRAPH_END | PARAGRAPH_END_IN_CELL | PAGE_END => {
                    if let Some(number) = number() {
                        let start = start.unwrap_or(now.place());
                        now.insert(start, &format!("{number} "));
                    }
                    start = None;
                    // A page break in the middle of a paragraph
                    let next = extras.get(&(at + 1));
                    let is_end = next.is_some_and(|extra| extra.section.is_some());
                    is_numbered = unit == PAGE_END && !is_end;
                },
                ROW_END | HIDDEN | FIELD_BEGIN..=FIELD_END => (),
                _ if is_shown => start = start.or(Some(now.place())),
                _ => (),
            }
            match unit {
                CELL_END | ROW_END => {
                    now.push_block(&std::mem::take(&mut boxes));
                    if unit == CELL_END {
                        row.push(std::mem::take(&mut now));
                    } else {
                        flow.row(std::mem::take(&mut row));
                    }
                },
                _ if !is_shown => (),
                PARAGRAPH_END | PARAGRAPH_END_IN_CELL | PAGE_END => {
                    now.push('\n');
                    now.push_block(&std::mem::take(&mut boxes));
                    if unit != PARAGRAPH_END_IN_CELL {
                        flow.row(std::mem::take(&mut row));
                        flow.append(std::mem::take(&mut now));
                    }
                    if unit == PAGE_END {
                        let section = extras.get(&(at + 1)).and_then(|extra| extra.section);
                        flow.start(section.map_or(Start::Page, Start::Section));
                    }
                },
                LINE_END | COLUMN_END => now.push('\n'),
                HYPHEN => now.push('-'),
                0x09 => now.push('\t'),
                0..0x20 => (),
                0xd800..0xdc00 => {
                    half = Some(unit);
                    continue;
                },
                _ => {
                    // The other half of a character, or a whole one
                    let units = half.into_iter().chain([unit]);
                    char::decode_utf16(units)
                        .flatten()
                        .for_each(|c| now.push(c));
                },
            }
            half = None;
        }
        flow.row(row);
        flow.append(now);
        flow.push_block(&boxes);
        flow
    }
}

/// What's known of a character.
#[derive(PartialEq)]
enum Character {
    Hidden,
    Special,
}

#[derive(Clone, Copy)]
struct Paragraph {
    is_in_table: bool,
    is_row_end: bool,
    has_page_break: bool,
    marks: Marks,
}

impl Paragraph {
    fn read(page: &[u8], at: usize, data: &[u8], bytes_left: &mut usize) -> Result<Self> {
        // Half of its length, or 0 and then that
        let (start, length) = match u8_at(page, at)? as usize {
            0 => (at + 2, u8_at(page, at + 1)? as usize * 2),
            half => (at + 1, half * 2 - 1),
        };
        let properties = slice(page, start, length)?;
        // Its style's number comes first
        let own = properties.get(2..).unwrap_or_default();
        // A row of many cells has more than fits here. Those don't say where others
        // are, so nothing goes round.
        let find = |number| operand(own, number).and_then(|at| elsewhere(data, at).ok());
        let changes = match (find(property::ELSEWHERE), find(property::MORE_ELSEWHERE)) {
            (Some(all), _) => [all, &[]],
            (None, Some(more)) => [more, own],
            (None, None) => [own, &[]],
        };
        if !std::ptr::eq(changes[0], own) {
            let left = bytes_left.checked_sub(changes[0].len());
            *bytes_left = left.ok_or(Refusal::TooMuch)?;
        }
        let find = |number| changes.iter().find_map(|changes| operand(changes, number));
        let has = |number| find(number).is_some_and(|value| value[0] != 0);
        Ok(Self {
            is_in_table: has(property::IN_TABLE),
            is_row_end: has(property::ROW_END),
            has_page_break: has(property::PAGE_BREAK_BEFORE),
            marks: Marks::new(u16_at(properties, 0).unwrap_or(0).into(), find),
        })
    }
}

/// The properties that a paragraph has at a place in the `Data` stream.
fn elsewhere<'a>(data: &'a [u8], place: &[u8]) -> Result<&'a [u8]> {
    let at = usize_at(place, 0)?;
    let length = u16_at(data, at)? as usize;
    slice(data, at + 2, length)
}

/// What's known of places in the file, in their order.
struct Runs<T>(Vec<(Range<usize>, T)>);

impl<T> Runs<T> {
    fn at(&self, place: usize) -> Option<&(Range<usize>, T)> {
        let after = self.0.partition_point(|(at, _)| at.start <= place);
        let run = self.0.get(after.checked_sub(1)?)?;
        run.0.contains(&place).then_some(run)
    }
}

type Plc<'a> = Vec<(Range<usize>, &'a [u8])>;

/// A list of places that follow each other, then `bytes` bytes about each.
fn plc(list: &[u8], bytes: usize) -> Result<Plc<'_>> {
    let count = list.len().saturating_sub(4) / (4 + bytes);
    (0..count)
        .map(|index| {
            let at = usize_at(list, 4 * index)?..usize_at(list, 4 * index + 4)?;
            if at.start > at.end {
                return Err(Refusal::Unreadable);
            }
            Ok((at, slice(list, 4 * (count + 1) + bytes * index, bytes)?))
        })
        .collect()
}

fn is_continuous(word: &[u8], section: &[u8]) -> bool {
    let changes = usize_at(section, 2).and_then(|at| {
        let length = u16_at(word, at)? as usize;
        slice(word, at + 2, length)
    });
    // In the same page, or in its next column
    changes.is_ok_and(|changes| matches!(value(changes, property::SECTION_BREAK), Some(0 | 1)))
}

fn is_hidden(changes: &[u8]) -> bool {
    // 0x81 is the opposite of what the style says, which is seldom that it's hidden
    let is_on = |number| matches!(value(changes, number), Some(1 | 0x81));
    is_on(property::DELETED) || is_on(property::VANISHED)
}

/// The value of one byte that the last change of a property gives it.
fn value(changes: &[u8], property: u16) -> Option<u8> {
    operand(changes, property).map(|value| value[0])
}

/// What the last change of a property gives it, which isn't empty.
pub fn operand(changes: &[u8], property: u16) -> Option<&[u8]> {
    let mut found = None;
    let mut at = 0;
    while let Ok(number) = u16_at(changes, at) {
        at += 2;
        let next = *changes.get(at)?;
        let length = match number >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            // They say how long they are, those of a table's cells in 16 bits
            _ if number == 0xd608 => u16_at(changes, at).ok()? as usize + 1,
            _ => next as usize + 1,
        };
        if number == property {
            found = changes.get(at..at + length);
        }
        at += length;
    }
    found
}

/// The characters in 8 bits are those of Windows in Western Europe.
fn windows_1252(byte: u8) -> u16 {
    const FROM_0X80: [u16; 32] = [
        0x20ac, 0x81, 0x201a, 0x0192, 0x201e, 0x2026, 0x2020, 0x2021, 0x02c6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x8d, 0x017d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013,
        0x2014, 0x02dc, 0x2122, 0x0161, 0x203a, 0x0153, 0x9d, 0x017e, 0x0178,
    ];
    match byte {
        0x80..=0x9f => FROM_0X80[byte as usize - 0x80],
        _ => byte.into(),
    }
}
