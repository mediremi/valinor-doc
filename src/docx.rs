//! .docx: a zip of XML (ECMA-376).

use crate::docx_numbers::{style_name, Marks, Numbering};
use crate::flow::{Fields, Flow, Place, Section, Start};
use crate::xml::{attribute, elements, is_on, local, number, text};
use crate::zip::Zip;
use crate::{Document, Refusal, Result};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;

/// How deep tables and text boxes can be in each other
const MAX_NESTING: usize = 32;

/// Elements whose content isn't what the document says now: what was deleted or
/// moved away, properties from before a change, and what stands in for a shape in
/// older programs. The rest have only properties, some named as if they had text.
const LEFT_OUT: [&str; 12] = [
    "del",
    "moveFrom",
    "pPrChange",
    "rPrChange",
    "sectPrChange",
    "tblPrChange",
    "tblPrExChange",
    "tcPrChange",
    "trPrChange",
    "Fallback",
    "sdtPr",
    "tabs",
];

type Notes = HashMap<String, String>;

pub fn read(file: &[u8]) -> Result<Document> {
    let mut zip = Zip::open(file)?;
    let package = Relations::read(&mut zip, "", "_rels/.rels")?;
    let main = package.of_kind("/officeDocument");
    let main = main.unwrap_or("word/document.xml").to_owned();
    let Some(document) = zip.read(&main)? else {
        return Err(Refusal::NotWord);
    };

    let (folder, name) = main.rsplit_once('/').unwrap_or(("", &main));
    let relations = Relations::read(&mut zip, folder, &format!("{folder}/_rels/{name}.rels"))?;
    let mut notes = [Notes::new(), Notes::new()];
    for (notes, kind) in notes.iter_mut().zip(["/footnotes", "/endnotes"]) {
        if let Some(part) = relations.of_kind(kind) {
            if let Some(part) = zip.read(part)? {
                *notes = Story::read(part, Context::default())?.own_notes;
            }
        }
    }

    let mut part = |kind| match relations.of_kind(kind) {
        Some(part) => zip.read(part),
        None => Ok(None),
    };
    let numbering = Numbering::read(part("/numbering")?, part("/styles")?)?;
    let story = Story::read(document, Context { notes, numbering })?;
    if story.root != "document" {
        return Err(Refusal::NotWord);
    }
    // Each is read once, however many sections have it
    let mut unread = relations.targets.clone();
    let mut sections = Vec::new();
    for marked in story.sections {
        let mut section = Section {
            is_continuous: marked.is_continuous,
            ..Section::default()
        };
        for (ids, texts) in [
            (marked.headers, &mut section.headers),
            (marked.footers, &mut section.footers),
        ] {
            for id in ids {
                if let Some(part) = unread.remove(&id) {
                    if let Some(part) = zip.read(&part)? {
                        texts.push(Story::read(part, Context::default())?.flow.into_text());
                    }
                }
            }
        }
        sections.push(section);
    }
    let counted = match zip.read("docProps/app.xml")? {
        Some(part) => Story::read(part, Context::default())?.counted_pages,
        None => None,
    };
    Ok(Document::new(story.flow.into_pages(&sections)?, counted))
}

/// The parts that a part refers to. Those outside of the file are left out.
struct Relations {
    /// By their IDs
    targets: HashMap<String, String>,
    by_kind: Vec<(String, String)>,
}

impl Relations {
    fn read(zip: &mut Zip, folder: &str, name: &str) -> Result<Self> {
        let mut relations = Self {
            targets: HashMap::new(),
            by_kind: Vec::new(),
        };
        let Some(part) = zip.read(name)? else {
            return Ok(relations);
        };
        elements(part, |name, element| {
            let Some(e) = element.filter(|_| name == "Relationship") else {
                return;
            };
            if attribute(e, "TargetMode").as_deref() == Some("External") {
                return;
            }
            if let (Some(id), Some(kind), Some(target)) =
                (attribute(e, "Id"), attribute(e, "Type"), attribute(e, "Target"))
            {
                let target = resolve(folder, &target);
                relations.targets.insert(id, target.clone());
                relations.by_kind.push((kind, target));
            }
        })?;
        Ok(relations)
    }

    fn of_kind(&self, end: &str) -> Option<&str> {
        let mut parts = self.by_kind.iter();
        let part = parts.find(|(kind, _)| kind.ends_with(end));
        part.map(|(_, target)| target.as_str())
    }
}

fn resolve(folder: &str, target: &str) -> String {
    if target.starts_with('/') {
        return target.to_owned();
    }
    let mut path: Vec<&str> = folder.split('/').collect();
    for name in target.split('/') {
        match name {
            "." => (),
            ".." => {
                path.pop();
            },
            name => path.push(name),
        }
    }
    path.join("/")
}

/// What the document has in other parts. Only its body has numbers: whether those
/// of notes and headers go on with them isn't known.
#[derive(Default)]
struct Context {
    /// The footnotes and endnotes that haven't gone in its flow yet
    notes: [Notes; 2],
    numbering: Numbering,
}

/// What a part says, and what it says about its pages.
#[derive(Default)]
struct Story {
    root: String,
    flow: Flow,
    context: Context,
    /// Those that this part has, if it's the one with the notes
    own_notes: Notes,
    note_id: Option<String>,
    sections: Vec<MarkedSection>,
    counted_pages: Option<usize>,
    /// The text boxes, cells and notes that it's in, the outermost first
    outer: Vec<Text>,
    now: Text,
    /// How many elements for a paragraph's properties it's in
    in_properties: usize,
    in_section: bool,
    in_text: bool,
    in_page_count: bool,
}

#[derive(Default)]
struct MarkedSection {
    is_continuous: bool,
    has_first_page: bool,
    headers: Vec<String>,
    first_headers: Vec<String>,
    footers: Vec<String>,
    first_footers: Vec<String>,
}

/// Text that has its own paragraphs: the body's, or a cell's, note's or text
/// box's.
#[derive(Default)]
struct Text {
    flow: Flow,
    /// The rows that it's in the middle of
    rows: Vec<Vec<Flow>>,
    /// Those of the paragraph, which go after it
    boxes: String,
    fields: Fields,
    is_hidden: bool,
    /// The paragraph goes on in the next one
    has_deleted_end: bool,
    has_hidden_end: bool,
    marks: Marks,
    /// Where the paragraph's text starts, once it has some
    start: Option<Place>,
    ends_section: bool,
}

impl Story {
    fn read(part: Vec<u8>, context: Context) -> Result<Self> {
        let xml = text(part);
        let mut story = Self {
            context,
            ..Self::default()
        };
        let mut reader = Reader::from_str(&xml);
        let mut depth = 0usize;
        // The depth of the element that's left out, if it's in one
        let mut left_out = None;
        loop {
            match reader.read_event().map_err(|_| Refusal::Unreadable)? {
                Event::Start(e) => {
                    depth += 1;
                    if left_out.is_none() {
                        if story.is_left_out(&e) {
                            left_out = Some(depth);
                        } else {
                            story.start(&e)?;
                        }
                    }
                },
                Event::Empty(e) => {
                    if left_out.is_none() && !story.is_left_out(&e) {
                        story.start(&e)?;
                        story.end(local(&e));
                    }
                },
                Event::End(e) => {
                    if left_out.is_none() {
                        story.end(e.local_name().into_inner());
                    } else if left_out == Some(depth) {
                        left_out = None;
                    }
                    depth = depth.saturating_sub(1);
                },
                Event::Text(e) if left_out.is_none() => story.text(&e),
                Event::CData(e) if left_out.is_none() => story.text(&e),
                Event::GeneralRef(e) if left_out.is_none() => {
                    let c = match &*e {
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        _ => e.resolve_char_ref().ok().flatten(),
                    };
                    let c = c.ok_or(Refusal::Unreadable)?;
                    story.text(c.encode_utf8(&mut [0; 4]));
                },
                // Office doesn't allow them, and they can define entities
                Event::DocType(_) => return Err(Refusal::Unreadable),
                Event::Eof if depth > 0 => return Err(Refusal::Unreadable),
                Event::Eof => {
                    story.flow = std::mem::take(&mut story.now).finish();
                    return Ok(story);
                },
                _ => (),
            }
        }
    }

    fn is_left_out(&mut self, element: &BytesStart) -> bool {
        let name = local(element);
        // Of a paragraph's end, it's a property
        if self.in_properties > 0 && matches!(name, "del" | "moveFrom") {
            self.now.has_deleted_end = true;
        }
        LEFT_OUT.contains(&name)
    }

    fn start(&mut self, e: &BytesStart) -> Result<()> {
        let name = local(e);
        if self.root.is_empty() {
            self.root = name.to_owned();
        }
        match name {
            "pPr" => self.in_properties += 1,
            "r" => self.now.is_hidden = false,
            "vanish" if self.in_properties == 0 => self.now.is_hidden = is_on(e),
            "vanish" => self.now.has_hidden_end = is_on(e),
            "pStyle" => self.now.marks.style = style_name(e, "val"),
            "numId" => self.now.marks.list = number(e, "val"),
            "ilvl" => self.now.marks.level = number(e, "val"),
            "lang" if self.in_properties > 0 => self.now.marks.language = attribute(e, "val"),
            "t" => self.in_text = true,
            "tab" | "ptab" => self.now.push('\t'),
            "cr" => self.now.push('\n'),
            "noBreakHyphen" => self.now.push('-'),
            "br" if attribute(e, "type").as_deref() == Some("page") => {
                // The paragraph's number is before it
                self.now.start_text();
                self.now.start_page(Start::Page)
            },
            "br" => self.now.push('\n'),
            "lastRenderedPageBreak" => self.now.start_page(Start::LaidOut),
            "pageBreakBefore" if is_on(e) => self.now.start_page(Start::Paragraph),
            "sym" => {
                let code = attribute(e, "char").unwrap_or_default();
                let c = u32::from_str_radix(&code, 16).ok().and_then(char::from_u32);
                // Those of fonts of symbols mean nothing without the font
                if let Some(c) = c.filter(|c| !('\u{e000}'..='\u{f8ff}').contains(c)) {
                    self.now.push(c);
                }
            },
            "fldChar" => match attribute(e, "fldCharType").as_deref() {
                Some("begin") => self.now.fields.begin(),
                Some("separate") => self.now.fields.separate(),
                Some("end") => self.now.fields.end(),
                _ => (),
            },
            "tr" => self.now.rows.push(Vec::new()),
            "tc" | "txbxContent" => self.enter()?,
            "footnote" | "endnote" => {
                self.note_id = attribute(e, "id");
                self.enter()?;
            },
            "footnoteReference" | "endnoteReference" if self.now.is_shown() => {
                let id = attribute(e, "id").unwrap_or_default();
                let notes = &mut self.context.notes[usize::from(name == "endnoteReference")];
                // Once, however many times it's referred to
                if let Some(note) = notes.remove(&id) {
                    self.now.flow.note(&note);
                }
            },
            "sectPr" => {
                self.in_section = true;
                self.sections.push(MarkedSection::default());
            },
            "Pages" if self.root == "Properties" => self.in_page_count = true,
            _ => {
                if let (true, Some(section)) = (self.in_section, self.sections.last_mut()) {
                    section.read(e);
                }
            },
        }
        Ok(())
    }

    fn end(&mut self, name: &str) {
        match name {
            "pPr" => self.in_properties = self.in_properties.saturating_sub(1),
            "t" => self.in_text = false,
            "p" => {
                self.now.end_paragraph(&mut self.context.numbering);
                if std::mem::take(&mut self.now.ends_section) {
                    self.now.flow.start(Start::Section(self.sections.len()));
                }
            },
            "tr" => {
                if let Some(cells) = self.now.rows.pop() {
                    self.now.flow.row(cells);
                }
            },
            "tc" => {
                let cell = self.leave();
                match self.now.rows.last_mut() {
                    Some(row) => row.push(cell),
                    None => self.now.flow.append(cell),
                }
            },
            "txbxContent" => {
                let text = self.leave().into_text();
                if self.now.is_shown() {
                    self.now.boxes.push_str(&text);
                }
            },
            "footnote" | "endnote" => {
                let note = self.leave().into_text();
                if let Some(id) = self.note_id.take() {
                    self.own_notes.insert(id, note);
                }
            },
            "sectPr" => {
                self.in_section = false;
                // The last one isn't in a paragraph
                self.now.ends_section = self.in_properties > 0;
                if let Some(section) = self.sections.last_mut() {
                    section.finish();
                }
            },
            "Pages" => self.in_page_count = false,
            _ => (),
        }
    }

    fn text(&mut self, text: &str) {
        if self.in_page_count {
            self.counted_pages = text.trim().parse().ok();
        } else if self.in_text && self.now.is_shown() {
            self.now.start_text();
            // How the XML is laid out isn't how the text is
            for (index, line) in text.split(['\n', '\r']).enumerate() {
                if index > 0 {
                    self.now.flow.push(' ');
                }
                self.now.flow.push_str(line);
            }
        }
    }

    fn enter(&mut self) -> Result<()> {
        if self.outer.len() == MAX_NESTING {
            return Err(Refusal::TooMuch);
        }
        self.outer.push(std::mem::take(&mut self.now));
        Ok(())
    }

    fn leave(&mut self) -> Flow {
        let outer = self.outer.pop().unwrap_or_default();
        std::mem::replace(&mut self.now, outer).finish()
    }
}

impl MarkedSection {
    fn read(&mut self, e: &BytesStart) {
        let kind = attribute(e, "type");
        let to = match (local(e), kind.as_deref()) {
            ("type", _) => {
                let start = attribute(e, "val");
                self.is_continuous = matches!(start.as_deref(), Some("continuous" | "nextColumn"));
                return;
            },
            ("titlePg", _) => {
                self.has_first_page = is_on(e);
                return;
            },
            ("headerReference", Some("first")) => &mut self.first_headers,
            ("headerReference", _) => &mut self.headers,
            ("footerReference", Some("first")) => &mut self.first_footers,
            ("footerReference", _) => &mut self.footers,
            _ => return,
        };
        to.extend(attribute(e, "id"));
    }

    /// Its first page has a header and footer of its own only if it says so,
    /// even if they're in the file.
    fn finish(&mut self) {
        if self.has_first_page {
            self.headers.splice(0..0, self.first_headers.drain(..));
            self.footers.splice(0..0, self.first_footers.drain(..));
        }
    }
}

impl Text {
    fn is_shown(&self) -> bool {
        !self.is_hidden && !self.fields.is_code()
    }

    fn start_text(&mut self) {
        if self.is_shown() {
            self.start.get_or_insert(self.flow.place());
        }
    }

    fn push(&mut self, c: char) {
        if self.is_shown() {
            self.start_text();
            self.flow.push(c);
        }
    }

    fn start_page(&mut self, start: Start) {
        if self.is_shown() {
            self.flow.start(start);
        }
    }

    fn end_paragraph(&mut self, numbering: &mut Numbering) {
        self.is_hidden = false;
        let marks = std::mem::take(&mut self.marks);
        let has_hidden_end = std::mem::take(&mut self.has_hidden_end);
        if std::mem::take(&mut self.has_deleted_end) {
            return;
        }
        let start = self.start.take();
        // One of which nothing shows has no number
        if self.is_shown() && !(has_hidden_end && start.is_none()) {
            if let Some(number) = numbering.next(&marks) {
                let start = start.unwrap_or(self.flow.place());
                self.flow.insert(start, &format!("{number} "));
            }
            self.flow.push('\n');
        }
        self.flow.push_block(&std::mem::take(&mut self.boxes));
    }

    fn finish(mut self) -> Flow {
        self.flow.push_block(&self.boxes);
        self.flow
    }
}
