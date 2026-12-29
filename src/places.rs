//! Where a part's texts are: its paragraphs by their numbers, and what's in each by
//! its place there, in units of UTF-16.

use crate::tree::Tree;
use crate::xml::is_on;
use crate::Result;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

/// What an object has for text.
const OBJECT: &str = "\u{fffc}";

/// What a symbol of a font has for text, as it means nothing without the font.
const SYMBOL: &str = "\u{25a1}";

pub struct Texts {
    pub paragraphs: Vec<Paragraph>,
    /// The fields, by their numbers less one
    pub fields: Vec<FieldParts>,
}

/// Where a field is.
#[derive(Default)]
pub struct FieldParts {
    pub code: String,
    /// The bookmark whose text it repeats, in lower case
    repeats: Option<String>,
    /// Its result is text like any other
    pub is_text: bool,
    /// The number of the one that it's in, or 0, and whether it's in the code of one
    pub outer: u32,
    pub is_in_code: bool,
    /// It, if it's a single one
    pub element: Option<usize>,
    /// The elements of its code and of its marks, if it isn't
    pub marks: Vec<usize>,
    /// Those that its result has text in
    pub runs: Vec<usize>,
}

/// Every `w:p` of a part is one, those in text boxes and what stands in for others
/// too, in the order that they start in.
pub struct Paragraph {
    pub element: usize,
    pub pieces: Vec<Piece>,
    /// The bookmarks that start and end in it, by their names
    pub bookmarks: Vec<(String, Range<u32>)>,
    /// The number of the field that it starts in, or 0
    pub field: u32,
    /// The fields that start in it, by their numbers less one
    pub fields: Range<usize>,
    /// Text can't be put at its start, as that's in a field's code, or in a result that Word
    /// works out, or it has a field of its own that Word works out
    pub is_locked: bool,
}

impl Paragraph {
    /// Whether it has no text, nor anything that has a place in it.
    pub fn is_blank(&self) -> bool {
        let is_blank = |piece: &Piece| piece.text.is_empty() && piece.kind == Kind::LastPage;
        self.pieces.iter().all(is_blank)
    }
}

/// An element with some of a paragraph's text.
#[derive(Debug, Clone)]
pub struct Piece {
    /// What's right in its run
    pub element: usize,
    /// An equation is in none
    pub run: Option<usize>,
    pub from: u32,
    pub text: String,
    pub kind: Kind,
    /// The number of the field that it's a result of, or 0
    pub field: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// What Word works out by itself: the results of most fields, and the numbers of notes
    Locked,
    Number(Number),
    /// The element that it is, which can be inside of the one in the run
    Object(usize),
    PageBreak,
    ColumnBreak,
    /// Where a page started when Word last saved the document. It has no text.
    LastPage,
    /// What refers to a note whose own mark is the text after it. It has no text.
    Note(usize),
}

/// A field with a page's number, or how many there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Number {
    pub of: &'static str,
    pub format: Option<&'static str>,
}

/// The body's fields, or those of a text box or a note.
#[derive(Default)]
struct Story {
    end: usize,
    fields: Vec<Field>,
    /// How many of them are still at their code
    at_code: usize,
    /// The number of the outermost of these, or 0
    code_of: u32,
    /// Those that are single elements: where each ends, and its index
    simple: Vec<(usize, usize)>,
}

impl Story {
    fn leave_code(&mut self) {
        self.at_code -= 1;
        if self.at_code == 0 {
            self.code_of = 0;
        }
    }

    fn is_locked(&self) -> bool {
        self.fields.last().is_some_and(|field| field.is_locked)
    }
}

#[derive(Default)]
struct Field {
    number: u32,
    is_at_code: bool,
    has_result: bool,
    /// What a control of a form says of itself
    data: Option<usize>,
    shows: Option<Number>,
    /// Whether Word can change its result by itself, or that of one that it's in
    is_locked: bool,
    /// It's a single element
    is_simple: bool,
}

struct Reader<'t, 'a> {
    tree: &'t Tree<'a>,
    stories: Vec<Story>,
    fields: Vec<FieldParts>,
    /// The numbers of those that don't repeat a text as it is
    loose: &'t HashSet<u32>,
    /// How many references there are to footnotes, and to endnotes
    notes: [u32; 2],
}

/// Where a field repeats the text of a bookmark: its number, its paragraph and where its
/// result starts there, and the part, the paragraph and the range of the bookmark.
pub struct Repeat {
    pub part: usize,
    pub field: u32,
    pub paragraph: usize,
    pub from: u32,
    pub of: (usize, usize),
    pub range: Range<u32>,
}

/// Reads all the parts, with the fields that repeat a text of one of them. A field that
/// should but has another, or is of several paragraphs, has text like any other: nobody
/// can tell what should be there instead.
pub fn read_all(trees: &[Tree]) -> Result<(Vec<Texts>, Vec<Repeat>)> {
    let none = HashSet::new();
    let texts = trees
        .iter()
        .map(|tree| read(tree, &none))
        .collect::<Result<Vec<_>>>()?;
    let repeats = repeats(&texts);
    let mut are_repeats = HashSet::new();
    are_repeats.extend(repeats.iter().map(|repeat| (repeat.part, repeat.field)));
    let again = trees
        .iter()
        .zip(texts)
        .enumerate()
        .map(|(part, (tree, texts))| {
            let loose: HashSet<u32> = (1..)
                .zip(&texts.fields)
                .filter(|(_, field)| field.repeats.is_some())
                .map(|(number, _)| number)
                .filter(|&number| !are_repeats.contains(&(part, number)))
                .collect();
            if loose.is_empty() {
                return Ok(texts);
            }
            read(tree, &loose)
        });
    Ok((again.collect::<Result<_>>()?, repeats))
}

fn repeats(all: &[Texts]) -> Vec<Repeat> {
    let mut bookmarks = HashMap::new();
    for (part, texts) in all.iter().enumerate() {
        for (number, paragraph) in texts.paragraphs.iter().enumerate() {
            for (name, range) in &paragraph.bookmarks {
                let bookmark = ((part, number), range);
                bookmarks.entry(name.to_lowercase()).or_insert(bookmark);
            }
        }
    }
    let units = |pieces: &[Piece]| -> Vec<u16> {
        let units = pieces.iter().flat_map(|piece| piece.text.encode_utf16());
        units.collect()
    };
    // What the paragraphs with bookmarks say
    let mut said = HashMap::new();
    let mut found = BTreeMap::new();
    for (part, texts) in all.iter().enumerate() {
        for (paragraph, Paragraph { pieces, .. }) in texts.paragraphs.iter().enumerate() {
            for result in pieces.chunk_by(|a, b| a.field == b.field) {
                let field = result[0].field;
                let parts = (field as usize)
                    .checked_sub(1)
                    .map(|index| &texts.fields[index]);
                let name = parts.and_then(|field| field.repeats.as_ref());
                let Some(&(of, range)) = name.and_then(|name| bookmarks.get(name)) else {
                    continue;
                };
                let whole = said
                    .entry(of)
                    .or_insert_with(|| units(&all[of.0].paragraphs[of.1].pieces));
                let is_same = result
                    .iter()
                    .all(|piece| matches!(piece.kind, Kind::Locked | Kind::LastPage))
                    && units(result) == whole[range.start as usize..range.end as usize];
                // Not one that goes on elsewhere
                let is_other = found.contains_key(&(part, field));
                let repeat = Repeat {
                    part,
                    field,
                    paragraph,
                    from: result[0].from,
                    of,
                    range: range.clone(),
                };
                found.insert((part, field), (is_same && !is_other).then_some(repeat));
            }
        }
    }
    found.into_values().flatten().collect()
}

/// The bookmark whose text a field repeats, in lower case.
fn repeated(code: &str) -> Option<String> {
    let name = code.split_whitespace().nth(1)?;
    (field_name(code) == "REF").then(|| name.trim_matches('"').to_lowercase())
}

fn read(tree: &Tree, loose: &HashSet<u32>) -> Result<Texts> {
    let mut reader = Reader {
        tree,
        loose,
        stories: vec![Story::default()],
        fields: Vec::new(),
        notes: [0; 2],
    };
    let mut paragraphs = Vec::new();
    for element in 0..tree.elements.len() {
        while reader.stories.len() > 1 && reader.story().end <= element {
            reader.stories.pop();
        }
        match tree.words_name(element) {
            Some("p") => paragraphs.push(reader.paragraph(element)?),
            Some("txbxContent" | "footnote" | "endnote") => reader.stories.push(Story {
                end: tree.elements[element].next,
                ..Story::default()
            }),
            _ => (),
        }
    }
    for (number, field) in (1..).zip(&mut reader.fields) {
        field.repeats = repeated(&field.code);
        field.is_text = keeps_result(&field.code) || loose.contains(&number);
    }
    for paragraph in &mut paragraphs {
        let mut fields = reader.fields[paragraph.fields.clone()].iter();
        paragraph.is_locked |= fields.any(|field| !field.is_text);
    }
    Ok(Texts {
        paragraphs,
        fields: reader.fields,
    })
}

/// How a note's number is shown, where it's referred to and in the note.
pub fn note_label(number: u32, is_endnote: bool) -> String {
    let roman = is_endnote.then(|| crate::numbers::roman(number)).flatten();
    match roman {
        Some(roman) => format!("[{}]", roman.to_lowercase()),
        None => format!("[{number}]"),
    }
}

impl Reader<'_, '_> {
    fn story(&mut self) -> &mut Story {
        let last = self.stories.len() - 1;
        &mut self.stories[last]
    }

    /// The number of a field that starts here.
    fn new_field(&mut self) -> u32 {
        let story = self.story();
        let outer = story.fields.last().map_or(0, |field| field.number);
        let is_in_code = story.at_code > 0;
        self.fields.push(FieldParts {
            outer,
            is_in_code,
            ..FieldParts::default()
        });
        self.fields.len() as u32
    }

    /// Keeps an element as part of a field, and of the code that this one is in.
    fn mark(&mut self, element: usize, field: u32) {
        let code_of = self.story().code_of;
        for number in [field, code_of].into_iter().filter(|&number| number > 0) {
            let marks = &mut self.fields[number as usize - 1].marks;
            if marks.last() != Some(&element) {
                marks.push(element);
            }
        }
    }

    fn paragraph(&mut self, paragraph: usize) -> Result<Paragraph> {
        let tree = self.tree;
        let mut pieces = Pieces::default();
        let mut open_bookmarks = HashMap::new();
        let mut bookmarks = Vec::new();
        let first_field = self.fields.len();
        let story = self.story();
        let field = story.fields.last().map_or(0, |field| field.number);
        let is_locked = story.at_code > 0 || story.is_locked();
        let mut at = paragraph + 1;
        while at < tree.elements[paragraph].next {
            self.end_simple_fields(at);
            let element = &tree.elements[at];
            at = match (tree.words_name(at), element.name) {
                (Some("r"), _) => {
                    for child in tree.children(at) {
                        self.piece(&mut pieces, at, child, child)?;
                    }
                    element.next
                },
                (Some("bookmarkStart"), _) => {
                    let name = tree.attribute(at, "name").unwrap_or_default();
                    open_bookmarks.insert(tree.attribute(at, "id"), (name, pieces.end));
                    element.next
                },
                (Some("bookmarkEnd"), _) => {
                    let start = open_bookmarks.remove(&tree.attribute(at, "id"));
                    bookmarks.extend(start.map(|(name, start)| (name, start..pieces.end)));
                    element.next
                },
                (Some("fldSimple"), _) => {
                    let code = tree.attribute(at, "instr").unwrap_or_default();
                    let number = self.new_field();
                    let is_text = keeps_result(&code) || self.loose.contains(&number);
                    let field = Field {
                        number,
                        shows: number_of(&code),
                        is_locked: self.story().is_locked() || !is_text,
                        is_simple: true,
                        ..Field::default()
                    };
                    let story = self.story();
                    story.simple.push((element.next, story.fields.len()));
                    story.fields.push(field);
                    let field = &mut self.fields[number as usize - 1];
                    field.code = code;
                    field.element = Some(at);
                    at + 1
                },
                (None, "oMath" | "oMathPara") => {
                    self.push(&mut pieces, None, at, OBJECT.into(), Kind::Object(at));
                    element.next
                },
                // Their properties can have what looks like text
                (Some("p" | "pPr" | "sdtPr" | "sdtEndPr" | "smartTagPr" | "customXmlPr"), _) => {
                    element.next
                },
                _ if tree.is_spare(at) => element.next,
                _ => at + 1,
            };
        }
        self.end_simple_fields(at);
        Ok(Paragraph {
            element: paragraph,
            pieces: pieces.all,
            bookmarks,
            field,
            fields: first_field..self.fields.len(),
            is_locked,
        })
    }

    /// Reads what's right in a run, or in what's chosen of its alternatives.
    fn piece(
        &mut self,
        pieces: &mut Pieces,
        run: usize,
        element: usize,
        shown: usize,
    ) -> Result<()> {
        let tree = self.tree;
        if self.story().at_code > 0 && !tree.is(shown, "fldChar") && !tree.is(shown, "rPr") {
            let field = self.story().fields.last().filter(|field| field.is_at_code);
            let number = field.map_or(0, |field| field.number);
            self.mark(element, number);
        }
        let text = match (tree.words_name(shown), tree.elements[shown].name) {
            (Some("t"), _) => {
                let text = tree.text(shown)?;
                let keeps_spaces = tree.attribute(shown, "space").as_deref() == Some("preserve");
                // How the XML is laid out isn't how the text is
                let spaces = [' ', '\n', '\r', '\t'];
                let text = if keeps_spaces {
                    &text
                } else {
                    text.trim_matches(spaces)
                };
                text.replace(['\n', '\r'], " ")
            },
            (Some("tab" | "ptab"), _) => "\t".into(),
            (Some("cr"), _) => "\n".into(),
            (Some("noBreakHyphen"), _) => "\u{2011}".into(),
            (Some("softHyphen"), _) => "\u{ad}".into(),
            (Some("sym"), _) | (None, "symEx") => {
                let code = tree.attribute(shown, "char").unwrap_or_default();
                let c = u32::from_str_radix(&code, 16).ok().and_then(char::from_u32);
                let c = c.filter(|&c| c >= ' ' && !('\u{e000}'..='\u{f8ff}').contains(&c));
                c.map_or(SYMBOL.into(), String::from)
            },
            (Some("br"), _) => {
                let kind = match tree.attribute(shown, "type").as_deref() {
                    Some("page") => Kind::PageBreak,
                    Some("column") => Kind::ColumnBreak,
                    _ => Kind::Text,
                };
                self.push(pieces, Some(run), element, "\n".into(), kind);
                return Ok(());
            },
            (Some("lastRenderedPageBreak"), _) => {
                self.push(pieces, Some(run), element, String::new(), Kind::LastPage);
                return Ok(());
            },
            (Some("drawing" | "pict" | "object" | "ruby"), _) | (None, "contentPart") => {
                self.push(pieces, Some(run), element, OBJECT.into(), Kind::Object(shown));
                return Ok(());
            },
            (Some(name @ ("footnoteReference" | "endnoteReference")), _) => {
                let has_own_mark = tree.attribute(shown, "customMarkFollows");
                if matches!(has_own_mark.as_deref(), Some("1" | "true" | "on")) {
                    self.push(pieces, Some(run), element, String::new(), Kind::Note(shown));
                } else if self.story().at_code == 0 {
                    let is_endnote = name == "endnoteReference";
                    let count = &mut self.notes[usize::from(is_endnote)];
                    *count += 1;
                    let label = note_label(*count, is_endnote);
                    self.push(pieces, Some(run), element, label, Kind::Locked);
                }
                return Ok(());
            },
            (Some("instrText"), _) => {
                let code = tree.text(shown)?;
                if let Some(field) = self.story().fields.last().filter(|f| f.is_at_code) {
                    let number = field.number as usize;
                    self.fields[number - 1].code.push_str(&code);
                }
                return Ok(());
            },
            (Some("fldChar"), _) => {
                let kind = tree.attribute(shown, "fldCharType");
                self.field_mark(pieces, run, element, kind.as_deref());
                return Ok(());
            },
            (None, "AlternateContent") => {
                let chosen = tree.children(shown).next();
                for child in chosen.into_iter().flat_map(|chosen| tree.children(chosen)) {
                    // Alternatives aren't in each other
                    if tree.elements[child].name != "AlternateContent" {
                        self.piece(pieces, run, element, child)?;
                    }
                }
                return Ok(());
            },
            _ => return Ok(()),
        };
        self.push(pieces, Some(run), element, text, Kind::Text);
        Ok(())
    }

    fn push(
        &mut self,
        pieces: &mut Pieces,
        run: Option<usize>,
        element: usize,
        text: String,
        kind: Kind,
    ) {
        let story = self.story();
        if story.at_code > 0 {
            return;
        }
        let field = story.fields.last_mut();
        let kind = match (&field, kind) {
            (Some(field), Kind::Text) if field.is_locked => {
                field.shows.map_or(Kind::Locked, Kind::Number)
            },
            _ => kind,
        };
        let field = field.map_or(0, |field| {
            field.has_result = true;
            field.number
        });
        if let Some(run) = run.filter(|_| field > 0) {
            self.fields[field as usize - 1].runs.push(run);
        }
        pieces.push(run, element, text, kind, field);
    }

    fn field_mark(&mut self, pieces: &mut Pieces, run: usize, element: usize, kind: Option<&str>) {
        let last = self.story().fields.last().map_or(0, |field| field.number);
        match kind {
            Some("begin") => {
                let number = self.new_field();
                self.mark(element, number);
                let data = self.tree.child(element, "ffData");
                let story = self.story();
                if story.at_code == 0 {
                    story.code_of = number;
                }
                story.at_code += 1;
                story.fields.push(Field {
                    number,
                    is_at_code: true,
                    data,
                    ..Field::default()
                });
            },
            Some("separate") => {
                self.mark(element, last);
                let field = self.story().fields.last();
                if !field.is_some_and(|field| field.is_at_code) {
                    return;
                }
                let code = self.code(last);
                let shows = number_of(code);
                let is_text = keeps_result(code) || self.loose.contains(&last);
                let story = self.story();
                let mut fields = story.fields.iter_mut().rev();
                if let Some(field) = fields.next() {
                    let is_outer_locked = fields.next().is_some_and(|outer| outer.is_locked);
                    field.is_at_code = false;
                    field.shows = shows;
                    field.is_locked = is_outer_locked || !is_text;
                    story.leave_code();
                }
            },
            Some("end") => {
                let story = self.story();
                let Some(field) = story.fields.pop_if(|field| !field.is_simple) else {
                    return;
                };
                if field.is_at_code {
                    story.leave_code();
                }
                let is_shown = story.at_code == 0 && !field.has_result;
                self.mark(element, field.number);
                if !is_shown {
                    return;
                }
                let code = self.code(field.number);
                // Word works it out when it shows it
                let shown = match number_of(code) {
                    Some(shows) => Some((String::new(), Kind::Number(shows))),
                    None => form_text(self.tree, code, field.data).map(|text| (text, Kind::Locked)),
                };
                if let Some((text, kind)) = shown {
                    pieces.push(Some(run), element, text, kind, field.number);
                }
            },
            _ => (),
        }
    }

    fn code(&self, field: u32) -> &str {
        let field = (field as usize)
            .checked_sub(1)
            .and_then(|index| self.fields.get(index));
        field.map_or("", |field| &field.code)
    }

    fn end_simple_fields(&mut self, at: usize) {
        let story = self.story();
        while let Some((_, start)) = story.simple.pop_if(|(end, _)| *end <= at) {
            // With those that never ended in it
            for field in story.fields.split_off(start) {
                if field.is_at_code {
                    story.leave_code();
                }
            }
        }
    }
}

#[derive(Default)]
struct Pieces {
    all: Vec<Piece>,
    end: u32,
}

impl Pieces {
    fn push(&mut self, run: Option<usize>, element: usize, text: String, kind: Kind, field: u32) {
        let from = self.end;
        // A file has at most 128 MB of text
        self.end += text.encode_utf16().count() as u32;
        if !text.is_empty() || matches!(kind, Kind::Number(_) | Kind::LastPage | Kind::Note(_)) {
            self.all.push(Piece {
                element,
                run,
                from,
                text,
                kind,
                field,
            });
        }
    }
}

/// Fields whose results are what someone wrote, or the document's properties, which
/// seldom change.
const KEPT: [&str; 18] = [
    "HYPERLINK",
    "FORMTEXT",
    "MERGEFIELD",
    "FILLIN",
    "DOCPROPERTY",
    "DOCVARIABLE",
    "TITLE",
    "SUBJECT",
    "AUTHOR",
    "KEYWORDS",
    "COMMENTS",
    "LASTSAVEDBY",
    "INFO",
    "CREATEDATE",
    "SAVEDATE",
    "PRINTDATE",
    "REVNUM",
    "EDITTIME",
];

/// What a field is, which its code starts with.
pub fn field_name(code: &str) -> String {
    let name = code
        .trim_start()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .next();
    name.unwrap_or_default().to_ascii_uppercase()
}

/// Whether a field's result is text like any other.
fn keeps_result(code: &str) -> bool {
    KEPT.contains(&field_name(code).as_str())
}

/// What a list or a box to tick of a form shows, which its field has no result for.
fn form_text(tree: &Tree, code: &str, data: Option<usize>) -> Option<String> {
    let of = |control, name| tree.child(control, name);
    match field_name(code).as_str() {
        "FORMDROPDOWN" => {
            let list = of(data?, "ddList")?;
            let chosen = of(list, "result").or(of(list, "default"));
            let chosen = chosen.and_then(|chosen| tree.number(chosen, "val"));
            let entries = || {
                tree.children(list)
                    .filter(|&entry| tree.is(entry, "listEntry"))
            };
            let entry = entries().nth(chosen.unwrap_or(0)).or(entries().next())?;
            tree.attribute(entry, "val").filter(|text| !text.is_empty())
        },
        "FORMCHECKBOX" => {
            let control = data.and_then(|data| of(data, "checkBox"));
            let state = control.and_then(|it| of(it, "checked").or(of(it, "default")));
            let is_ticked = state.is_some_and(|state| is_on(&tree.tag(state)));
            Some(if is_ticked { "\u{2612}" } else { "\u{2610}" }.into())
        },
        _ => None,
    }
}

/// What a field shows by its code, such as `PAGE \* roman`, if that's a page's number.
fn number_of(code: &str) -> Option<Number> {
    let code = code.replace("\\*", " \\* ");
    let mut words = code.split_whitespace();
    let of = match words.next()?.to_ascii_uppercase().as_str() {
        "PAGE" => "page",
        "NUMPAGES" => "pages",
        "SECTIONPAGES" => "section_pages",
        _ => return None,
    };
    let words: Vec<&str> = words.collect();
    let format = words
        .windows(2)
        .filter(|pair| pair[0] == "\\*")
        .find_map(|pair| {
            let is_upper_case = pair[1].starts_with(|c: char| c.is_ascii_uppercase());
            Some(match (pair[1].to_ascii_lowercase().as_str(), is_upper_case) {
                ("arabic", _) => "decimal",
                ("roman", true) => "upperRoman",
                ("roman", false) => "lowerRoman",
                ("alphabetic", true) => "upperLetter",
                ("alphabetic", false) => "lowerLetter",
                ("ordinal", _) => "ordinal",
                ("cardtext", _) => "cardinalText",
                ("ordtext", _) => "ordinalText",
                ("arabicdash", _) => "numberInDash",
                _ => return None,
            })
        });
    Some(Number { of, format })
}
