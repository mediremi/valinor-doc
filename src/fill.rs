//! Writes texts in marked places of a .docx, and copies the rest of it.

use crate::edits::{no_namespaces, Edits};
use crate::package::Package;
use crate::places::{field_name, read_all, Kind, Paragraph, Piece, Repeat, Texts};
use crate::private::{clean, is_of_property, leave_out, unused_headers, Changes};
use crate::template::Settings;
use crate::tree::Tree;
use crate::xml::text;
use crate::zip::simple;
use crate::{Refusal, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

const MAX_PLACES: usize = 10_000;

/// Of what the places say
const MAX_TEXT: usize = 1024 * 1024;

/// Of the XML that's written for them, as each can repeat its run's properties
const MAX_WRITTEN: usize = 32 * 1024 * 1024;

const MAX_OUTPUT: usize = 20 * 1024 * 1024;

/// What comes after `highlight` in a run's properties. The standard says that they can be
/// in any order, but its first edition doesn't, and Word writes them in this one.
const AFTER_HIGHLIGHT: [&str; 13] = [
    "u",
    "effect",
    "bdr",
    "shd",
    "fitText",
    "vertAlign",
    "rtl",
    "cs",
    "em",
    "lang",
    "eastAsianLayout",
    "specVanish",
    "oMath",
];

/// Where to write a text, as `template` says where things are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub part: String,
    pub paragraph: u32,
    pub from: u32,
    pub to: u32,
    /// What has to be there. Nothing, for a paragraph without any text.
    pub expected: String,
    /// It's still to be filled, so its text is highlighted
    pub is_empty: bool,
    pub text: String,
}

impl Place {
    /// Reads what `valinor-doc fill` has for its input: how many places there are, each
    /// of them, and the document, which is the rest. None if it isn't that.
    pub fn read_all(mut input: &[u8]) -> Option<(Vec<Self>, &[u8])> {
        fn number(input: &mut &[u8]) -> Option<u32> {
            let (number, rest) = input.split_first_chunk()?;
            *input = rest;
            Some(u32::from_be_bytes(*number))
        }
        fn string(input: &mut &[u8]) -> Option<String> {
            let length = number(input)? as usize;
            let (text, rest) = input.split_at_checked(length)?;
            *input = rest;
            String::from_utf8(text.to_vec()).ok()
        }
        fn look(input: &mut &[u8]) -> Option<bool> {
            let (&look, rest) = input.split_first()?;
            *input = rest;
            (look <= 1).then_some(look == 1)
        }
        let input = &mut input;
        let places = (0..number(input)?)
            .map(|_| {
                Some(Self {
                    part: string(input)?,
                    paragraph: number(input)?,
                    from: number(input)?,
                    to: number(input)?,
                    expected: string(input)?,
                    is_empty: look(input)?,
                    text: string(input)?,
                })
            })
            .collect::<Option<_>>()?;
        Some((places, input))
    }
}

pub fn fill(file: &[u8], places: &[Place]) -> Result<Vec<u8>> {
    let length = |place: &Place| place.part.len() + place.expected.len() + place.text.len();
    if places.len() > MAX_PLACES || places.iter().map(length).sum::<usize>() > MAX_TEXT {
        return Err(Refusal::TooMuch);
    }
    let mut package = Package::open(file)?;
    let settings = match package.relations.of_kind("/settings") {
        Some(name) => package.zip.read(name)?.map(text),
        None => None,
    };
    let has_even_pages = Settings::read(settings)?.has_even_pages;
    let trees = package.trees()?;
    let (texts, repeats) = read_all(&trees)?;
    let (unused, references) = unused_headers(&package, &trees[0], has_even_pages);

    let numbers: HashMap<&str, usize> = package
        .parts
        .iter()
        .enumerate()
        .map(|(number, part)| (part.name.as_str(), number))
        .collect();
    let mut targets: Vec<Vec<Target>> = trees.iter().map(|_| Vec::new()).collect();
    for place in places {
        let part = numbers
            .get(place.part.as_str())
            .filter(|part| !unused.contains(part));
        targets[*part.ok_or(Refusal::NotThere)?].push(Target {
            place,
            from: place.from,
            to: place.to,
            paragraph: place.paragraph as usize,
            repeat: None,
        });
    }
    add_repeated(&trees, &texts, &repeats, &mut targets)?;

    let mut changes = Changes::new();
    // The links of each part that aren't there any more
    let mut unlinked = HashMap::new();
    let mut written = 0;
    let mut loses_forms = false;
    for (number, (tree, texts)) in trees.iter().zip(&texts).enumerate() {
        if unused.contains(&number) {
            continue;
        }
        let mut filling = Filling {
            tree,
            texts,
            edits: Edits::default(),
            written: 0,
            taken_off: HashSet::new(),
            fields_taken_off: HashSet::new(),
            fields_seen: HashSet::new(),
            plain_runs: HashSet::new(),
            links: BTreeSet::new(),
            loses_forms: false,
        };
        clean(&mut filling.edits, tree);
        if number == 0 {
            for &reference in &references {
                filling.edits.remove(tree.elements[reference].all.clone());
            }
        }
        filling.take_off_properties()?;
        filling.fill(std::mem::take(&mut targets[number]))?;
        written += filling.written;
        if written > MAX_WRITTEN {
            return Err(Refusal::TooMuch);
        }
        loses_forms |= filling.loses_forms;
        let mut links = filling.links;
        if let Some(xml) = filling.edits.apply(tree.xml)? {
            // Another link can be to the same place
            let is_used = |id: &String| {
                xml.contains(&format!("\"{id}\"")) || xml.contains(&format!("'{id}'"))
            };
            links.retain(|id| !is_used(id));
            let name = simple(&package.parts[number].name);
            unlinked.insert(name.clone(), links);
            changes.insert(name, Some(xml.into_bytes()));
        }
    }
    drop(trees);
    leave_out(&mut package, &unlinked, &unused, loses_forms, &mut changes)?;
    let output = package.zip.with(&changes)?;
    if output.len() > MAX_OUTPUT {
        return Err(Refusal::TooMuch);
    }
    Ok(output)
}

/// Where a place's text goes: the place itself, or where a field repeats some of it.
#[derive(Clone, Copy)]
struct Target<'t> {
    place: &'t Place,
    paragraph: usize,
    from: u32,
    to: u32,
    repeat: Option<Repeated>,
}

#[derive(Clone, Copy)]
struct Repeated {
    field: u32,
    /// The new text isn't in the bookmark, so the field can't go on repeating it
    is_taken_off: bool,
}

/// Adds where fields repeat a place, as they do with the text of the bookmark that it's
/// in, even in part.
fn add_repeated(
    trees: &[Tree],
    texts: &[Texts],
    repeats: &[Repeat],
    targets: &mut [Vec<Target>],
) -> Result<()> {
    let mut by_paragraph: HashMap<(usize, usize), Vec<&Repeat>> = HashMap::new();
    for repeat in repeats {
        let element = texts[repeat.part].paragraphs[repeat.paragraph].element;
        // A copy for older programs is emptied with the one that Word shows
        if !is_in_spare(&trees[repeat.part], element) {
            by_paragraph.entry(repeat.of).or_default().push(repeat);
        }
    }
    let mut next: Vec<(usize, Target)> = Vec::new();
    for (part, targets) in targets.iter().enumerate() {
        next.extend(targets.iter().map(|&target| (part, target)));
    }
    // Another field can repeat that of one
    let mut known = HashSet::new();
    while let Some((part, target)) = next.pop() {
        for repeat in by_paragraph
            .get(&(part, target.paragraph))
            .into_iter()
            .flatten()
        {
            let range = &repeat.range;
            let (from, to) = (target.from.max(range.start), target.to.min(range.end));
            if from >= to || !known.insert((repeat.part, repeat.field, from)) {
                continue;
            }
            if known.len() > MAX_PLACES {
                return Err(Refusal::TooMuch);
            }
            let repeated = Target {
                place: target.place,
                paragraph: repeat.paragraph,
                from: repeat.from + from - range.start,
                to: repeat.from + to - range.start,
                repeat: Some(Repeated {
                    field: repeat.field,
                    is_taken_off: target.from < range.start,
                }),
            };
            targets[repeat.part].push(repeated);
            next.push((repeat.part, repeated));
        }
    }
    Ok(())
}

fn is_in_spare(tree: &Tree, element: usize) -> bool {
    std::iter::successors(Some(element), |&inner| tree.elements[inner].parent)
        .any(|element| tree.is_spare(element))
}

/// What changes in a part.
struct Filling<'t> {
    tree: &'t Tree<'t>,
    texts: &'t Texts,
    edits: Edits,
    /// How much XML there is for the places
    written: usize,
    /// The elements around places, and the numbers of fields, that have been taken off
    taken_off: HashSet<usize>,
    fields_taken_off: HashSet<u32>,
    /// Those around places, which are only looked at once
    fields_seen: HashSet<u32>,
    /// The runs that lose their styles, as these were for what was taken off
    plain_runs: HashSet<usize>,
    /// The IDs of links that aren't there any more
    links: BTreeSet<String>,
    /// A field or a control of a form has been taken off
    loses_forms: bool,
}

/// What's taken from an element with text.
struct Cut<'t> {
    /// In units from where its text starts
    range: Range<u32>,
    /// The place that's written here, if it starts in it
    writes: Option<&'t Place>,
}

impl<'t> Filling<'t> {
    /// Makes text of what shows the document's properties.
    fn take_off_properties(&mut self) -> Result<()> {
        for (index, field) in self.texts.fields.iter().enumerate() {
            // The result of one that has it in its code stays, and so does all of it
            if is_of_property(&field.code) && !field.is_in_code {
                self.take_off_field(index as u32 + 1)?;
            }
        }
        Ok(())
    }

    /// Takes off a field, and those that it's in, but not those that Word works out.
    fn take_off_fields(&mut self, mut field: u32) -> Result<()> {
        while field > 0 && self.fields_seen.insert(field) {
            let parts = &self.texts.fields[field as usize - 1];
            if parts.is_text {
                self.take_off_field(field)?;
            }
            field = parts.outer;
        }
        Ok(())
    }

    fn take_off_field(&mut self, number: u32) -> Result<()> {
        if !self.fields_taken_off.insert(number) {
            return Ok(());
        }
        let field = &self.texts.fields[number as usize - 1];
        for &mark in &field.marks {
            self.edits.remove(self.tree.elements[mark].all.clone());
        }
        if let Some(element) = field.element {
            if let Some(data) = self.tree.child(element, "fldData") {
                self.edits.remove(self.tree.elements[data].all.clone());
            }
            self.edits.take_off(self.tree, element, element)?;
        }
        let name = field_name(&field.code);
        self.loses_forms |= name == "FORMTEXT";
        if name == "HYPERLINK" {
            for &run in &field.runs {
                self.take_off_style(run);
            }
        }
        Ok(())
    }

    fn take_off_style(&mut self, run: usize) {
        let tree = self.tree;
        if self.plain_runs.insert(run) {
            let properties = tree.child(run, "rPr");
            if let Some(style) = properties.and_then(|of| tree.child(of, "rStyle")) {
                self.edits.remove(tree.elements[style].all.clone());
            }
        }
    }

    fn fill(&mut self, mut targets: Vec<Target<'t>>) -> Result<()> {
        targets.sort_by_key(|target| (target.paragraph, target.from));
        for pair in targets.windows(2) {
            if pair[0].paragraph == pair[1].paragraph && pair[1].from < pair[0].to {
                return Err(Refusal::NotThere);
            }
        }
        // The element of each cut, which is after those before it
        let mut cuts: BTreeMap<usize, (&Piece, Vec<Cut>)> = BTreeMap::new();
        let mut last_blank = None;
        for target in targets {
            let paragraph = self.texts.paragraphs.get(target.paragraph);
            let paragraph = paragraph.ok_or(Refusal::NotThere)?;
            let (place, pieces) = (target.place, &paragraph.pieces);
            if place.expected.is_empty() {
                let is_first = last_blank.replace(target.paragraph) != Some(target.paragraph);
                if place.from != 0 || place.to != 0 || !is_first {
                    return Err(Refusal::NotThere);
                }
                self.write_blank(paragraph, place)?;
                continue;
            }
            let end = |piece: &Piece| piece.from + units(&piece.text);
            let first = pieces.partition_point(|piece| end(piece) <= target.from);
            let mut found = String::new();
            let mut writes = Some(place);
            for (index, piece) in pieces.iter().enumerate().skip(first) {
                if piece.from >= target.to {
                    break;
                }
                if piece.text.is_empty() {
                    continue;
                }
                let of_same = |other: Option<&Piece>| {
                    other.is_some_and(|other| other.element == piece.element)
                };
                let is_part = index > 0 && of_same(pieces.get(index - 1));
                let is_text = piece.kind == Kind::Text
                    || (target.repeat.is_some() && piece.kind == Kind::Locked);
                if !is_text || is_part || of_same(pieces.get(index + 1)) {
                    return Err(Refusal::NotThere);
                }
                let range = target.from.max(piece.from)..target.to.min(end(piece));
                let range = range.start - piece.from..range.end - piece.from;
                found.push_str(cut(&piece.text, &range)?);
                let (_, cuts) = cuts.entry(piece.element).or_insert((piece, Vec::new()));
                cuts.push(Cut {
                    range,
                    writes: writes.take(),
                });
            }
            let is_there = target.repeat.is_some() || found == place.expected;
            if target.from >= target.to || !is_there {
                return Err(Refusal::NotThere);
            }
            if let Some(repeat) = target.repeat.filter(|repeat| repeat.is_taken_off) {
                self.take_off_field(repeat.field)?;
            }
        }
        for (element, (piece, cuts)) in cuts {
            self.write(element, piece, &cuts)?;
            if self.written > MAX_WRITTEN {
                return Err(Refusal::TooMuch);
            }
        }
        Ok(())
    }

    /// Writes a place in a paragraph that has no text, as those of a form's cells do. It
    /// looks as what someone would type there.
    fn write_blank(&mut self, paragraph: &Paragraph, place: &Place) -> Result<()> {
        let tree = self.tree;
        if paragraph.is_locked || !paragraph.is_blank() {
            return Err(Refusal::NotThere);
        }
        self.take_off_around(paragraph.element)?;
        self.take_off_fields(paragraph.field)?;
        for field in paragraph.fields.clone() {
            self.take_off_field(field as u32 + 1)?;
        }
        if place.text.is_empty() {
            return Ok(());
        }
        let properties = tree.child(paragraph.element, "pPr");
        let mark = properties.and_then(|of| tree.child(of, "rPr"));
        if let Some(mark) = mark {
            no_namespaces(tree.first_tag(mark))?;
        }
        let w = tree.prefix;
        let mut out = format!("<{w}:r>{}", self.look(mark, false, place.is_empty));
        self.write_text(&mut out, &place.text);
        out.push_str(&format!("</{w}:r>"));
        let element = &tree.elements[paragraph.element];
        let at = properties.map_or(element.inside.start, |of| tree.elements[of].all.end);
        if element.inside.start == element.all.end {
            // It has one tag, and now needs two
            let tag = tree.first_tag(paragraph.element).trim_end_matches("/>");
            out = format!("{tag}>{out}</{w}:p>");
            self.written += out.len();
            self.edits.write(element.all.clone(), out);
        } else {
            self.written += out.len();
            self.edits.write(at..at, out);
        }
        Ok(())
    }

    /// Writes an element's text without its cuts, with the texts of the places that start
    /// in it in runs of their own.
    fn write(&mut self, element: usize, piece: &Piece, cuts: &[Cut]) -> Result<()> {
        let tree = self.tree;
        let run = piece.run.ok_or(Refusal::NotThere)?;
        self.take_off_around(run)?;
        self.take_off_fields(piece.field)?;
        let w = tree.prefix;
        let first_tag = tree.first_tag(run);
        no_namespaces(first_tag)?;
        let properties = tree.child(run, "rPr");
        let mut own_look = String::new();
        if let Some(properties) = properties {
            no_namespaces(tree.first_tag(properties))?;
            own_look.push_str(&tree.xml[tree.elements[properties].all.clone()]);
            let style = tree.child(properties, "rStyle");
            if let Some(style) = style.filter(|_| self.plain_runs.contains(&run)) {
                let start = tree.elements[properties].all.start;
                let style = &tree.elements[style].all;
                own_look.replace_range(style.start - start..style.end - start, "");
            }
        }

        let mut out = String::new();
        let mut at = 0;
        for Cut { range, writes } in cuts {
            self.write_text(&mut out, cut(&piece.text, &(at..range.start))?);
            at = range.end;
            if let Some(place) = writes.filter(|place| !place.text.is_empty()) {
                let is_plain = self.plain_runs.contains(&run);
                let look = self.look(properties, is_plain, place.is_empty);
                out.push_str(&format!("</{w}:r><{w}:r>{look}"));
                self.write_text(&mut out, &place.text);
                out.push_str(&format!("</{w}:r>{first_tag}{own_look}"));
            }
            if out.len() > MAX_WRITTEN {
                return Err(Refusal::TooMuch);
            }
        }
        self.write_text(&mut out, cut(&piece.text, &(at..units(&piece.text)))?);
        self.written += out.len();
        self.edits.write(tree.elements[element].all.clone(), out);
        Ok(())
    }

    fn write_text(&self, out: &mut String, text: &str) {
        let w = self.tree.prefix;
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                out.push_str(&format!("<{w}:br/>"));
            }
            for (index, text) in line.split('\t').enumerate() {
                if index > 0 {
                    out.push_str(&format!("<{w}:tab/>"));
                }
                if text.is_empty() {
                    continue;
                }
                out.push_str(&format!("<{w}:t xml:space=\"preserve\">"));
                for c in text.chars() {
                    match c {
                        '&' => out.push_str("&amp;"),
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        // XML can't have these
                        '\u{fffe}' | '\u{ffff}' => (),
                        c if c < ' ' => (),
                        c => out.push(c),
                    }
                }
                out.push_str(&format!("</{w}:t>"));
            }
        }
    }

    /// The properties of the run of a place's text: those of the run where it starts, or of
    /// its paragraph's mark, without the colour behind it that blanks often have.
    fn look(&self, properties: Option<usize>, loses_style: bool, is_highlighted: bool) -> String {
        let tree = self.tree;
        let w = tree.prefix;
        let mut mark = is_highlighted.then(|| format!("<{w}:highlight {w}:val=\"yellow\"/>"));
        let mut inside = String::new();
        for property in properties.into_iter().flat_map(|of| tree.children(of)) {
            let is_after = match tree.words_name(property) {
                Some("highlight" | "shd") => continue,
                Some("rStyle") if loses_style => continue,
                Some(name) => AFTER_HIGHLIGHT.contains(&name),
                None => tree.elements[property].name != "AlternateContent",
            };
            if is_after {
                inside.push_str(&mark.take().unwrap_or_default());
            }
            inside.push_str(&tree.xml[tree.elements[property].all.clone()]);
        }
        inside.push_str(&mark.unwrap_or_default());
        if inside.is_empty() {
            return inside;
        }
        format!("<{w}:rPr>{inside}</{w}:rPr>")
    }

    /// Takes off what's around a run or a paragraph that has to do with what was there:
    /// links to it, content controls and tags, which can have it too, and its copies for
    /// older programs.
    fn take_off_around(&mut self, start: usize) -> Result<()> {
        let tree = self.tree;
        let mut inner = start;
        while let Some(element) = tree.elements[inner].parent {
            if tree.is_spare(inner) {
                return Err(Refusal::NotThere);
            }
            if self.taken_off.insert(element) {
                self.take_off(element, inner)?;
            }
            inner = element;
        }
        Ok(())
    }

    /// Takes off an element, if it's one of those, from around another right in it.
    fn take_off(&mut self, element: usize, inner: usize) -> Result<()> {
        let tree = self.tree;
        match (tree.words_name(element), tree.elements[element].name) {
            (Some(name @ ("hyperlink" | "smartTag" | "customXml")), _) => {
                self.links.extend(tree.attribute(element, "id"));
                for of in ["smartTagPr", "customXmlPr"] {
                    if let Some(properties) = tree.child(element, of) {
                        self.edits.remove(tree.elements[properties].all.clone());
                    }
                }
                if name == "hyperlink" {
                    self.take_off_styles(element);
                }
                self.edits.take_off(tree, element, element)?;
            },
            (Some("sdt"), _) => {
                self.loses_forms = true;
                let properties = tree.child(element, "sdtPr");
                // What stood for a text to come has a style of its own
                if properties.is_some_and(|of| tree.child(of, "showingPlcHdr").is_some()) {
                    self.take_off_styles(element);
                }
                if let Some(content) = tree.child(element, "sdtContent") {
                    no_namespaces(tree.first_tag(content))?;
                    self.edits.take_off(tree, element, content)?;
                }
            },
            (None, "AlternateContent") => {
                for other in tree.children(element).filter(|&other| other != inner) {
                    let other = &tree.elements[other];
                    // Word says that shapes have to have a `Fallback`
                    self.edits.remove(match other.name {
                        "Fallback" => other.inside.clone(),
                        _ => other.all.clone(),
                    });
                }
            },
            _ => (),
        }
        Ok(())
    }

    fn take_off_styles(&mut self, element: usize) {
        for run in self
            .tree
            .descendants(element)
            .filter(|&inner| self.tree.is(inner, "r"))
        {
            self.take_off_style(run);
        }
    }
}

fn units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

/// The part of a text between two places in UTF-16, which can't be in the middle of a
/// character.
fn cut<'a>(text: &'a str, range: &Range<u32>) -> Result<&'a str> {
    let byte = |unit: u32| {
        let mut at = 0;
        let mut chars = text.char_indices();
        loop {
            match chars.next() {
                Some((byte, _)) if at == unit => return Ok(byte),
                None if at == unit => return Ok(text.len()),
                Some((_, c)) if at < unit => at += c.len_utf16() as u32,
                _ => return Err(Refusal::NotThere),
            }
        }
    };
    text.get(byte(range.start)?..byte(range.end)?)
        .ok_or(Refusal::NotThere)
}
