//! A document as JSON (see the README), for another program to draw it, and to
//! mark places in it.

use crate::docx_numbers::{style_name, Marks, Numbering};
use crate::json::Json;
use crate::numbers::{Format, Level};
use crate::package::{Package, Part};
use crate::pictures::{Object, Pictures};
use crate::places::{note_label, read_all, Kind, Paragraph, Piece};
use crate::styles::{length, Borders, Line, Look, Styles};
use crate::tree::Tree;
use crate::xml::{is_on, text};
use crate::{Refusal, Result};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

const MAX_JSON: usize = 5 * 1024 * 1024;

/// How deep tables and text boxes can be in each other
const MAX_NESTING: usize = 32;

/// How many columns Word's tables can have
const MAX_COLUMNS: usize = 63;

/// The sides that a cell can have a border at, and what a paragraph can have between it
/// and the next one
const SIDES: [&str; 5] = ["top", "right", "bottom", "left", "between"];

/// The kinds of headers and footers that a section has
pub const PAGES: [&str; 3] = ["default", "first", "even"];

pub fn template(file: &[u8]) -> Result<String> {
    let mut package = Package::open(file)?;
    let mut part = |kind| match package.relations.of_kind(kind) {
        Some(name) => package.zip.read(name),
        None => Ok(None),
    };
    let theme = part("/theme")?.map(text);
    let styles = part("/styles")?;
    let settings = Settings::read(part("/settings")?.map(text))?;
    let numbering = Numbering::read(part("/numbering")?, styles.clone())?;
    let styles = Styles::read(styles.map(text), theme)?;
    let pictures = Pictures::find(&package)?;
    let trees = package.trees()?;
    let (texts, _) = read_all(&trees)?;
    let paragraphs: Vec<_> = texts.into_iter().map(|texts| texts.paragraphs).collect();

    let mut layout = Layout {
        package: &package,
        trees: &trees,
        paragraphs: &paragraphs,
        pictures: &pictures,
        numbering,
        levels: HashMap::new(),
        body: styles.defaults.clone(),
        styles,
        settings,
        json: Json::default(),
        nesting: 0,
        left_out: BTreeSet::new(),
        notes: Vec::new(),
        headers: Vec::new(),
        inherited: Default::default(),
    };
    layout.document()?;
    Ok(layout.json.out)
}

#[derive(Default)]
pub struct Settings {
    /// Even pages have headers and footers of their own
    pub has_even_pages: bool,
    /// Between two paragraphs there's both the space after one and that before the other,
    /// instead of the larger one
    adds_spaces: bool,
}

impl Settings {
    pub fn read(settings: Option<String>) -> Result<Self> {
        let Some(settings) = settings else {
            return Ok(Self::default());
        };
        let tree = Tree::read(&settings)?;
        let has = |of, name| {
            let setting = tree.child(of, name);
            setting.is_some_and(|setting| is_on(&tree.tag(setting)))
        };
        let compat = tree.child(0, "compat");
        Ok(Self {
            has_even_pages: has(0, "evenAndOddHeaders"),
            adds_spaces: compat.is_some_and(|of| has(of, "doNotUseHTMLParagraphAutoSpacing")),
        })
    }
}

struct Layout<'t> {
    package: &'t Package<'t>,
    trees: &'t [Tree<'t>],
    paragraphs: &'t [Vec<Paragraph>],
    pictures: &'t Pictures,
    styles: Styles,
    numbering: Numbering,
    /// What the numbers of its levels look like, by where they are
    levels: HashMap<*const Level, Look>,
    /// What text looks like if neither it nor its style or table says so
    body: Look,
    settings: Settings,
    json: Json,
    /// How many tables and text boxes it's in
    nesting: usize,
    /// The kinds of what's only a box
    left_out: BTreeSet<&'static str>,
    /// In the order that they're referred to
    notes: Vec<Note>,
    /// The parts of the headers and footers that sections have
    headers: Vec<usize>,
    /// The headers and the footers of the last section, of each kind
    inherited: [[Option<usize>; 3]; 2],
}

struct Note {
    /// Whether it's an endnote, and its ID
    of: (bool, String),
    /// Its own, instead of a number
    mark: Option<String>,
}

impl<'t> Layout<'t> {
    fn document(&mut self) -> Result<()> {
        self.json.open('{');
        self.json.key("parts").open('[');
        for part in &self.package.parts {
            self.json.string(&part.name);
        }
        self.json.close(']');
        self.json.key("pictures").open('[');
        for kind in &self.pictures.kinds {
            match kind {
                Some(kind) => self.json.string(kind),
                None => self.json.null(),
            }
        }
        self.json.close(']');
        self.json.key("default").open('{');
        if let Some(font) = &self.body.font {
            self.json.key("font").string(font);
        }
        self.json.key("size").number(points_of_size(&self.body));
        self.json.close('}');
        self.json.flag("adds_spaces", self.settings.adds_spaces);

        self.json.key("sections").open('[');
        let tree = &self.trees[0];
        let body = tree.child(0, "body").ok_or(Refusal::Unreadable)?;
        let blocks = self.blocks_in(0, body);
        let mut start = 0;
        for (index, &block) in blocks.iter().enumerate() {
            let properties = tree.child(block, "pPr").filter(|_| tree.is(block, "p"));
            if let Some(section) = properties.and_then(|of| tree.child(of, "sectPr")) {
                self.section(Some(section), &blocks[start..=index], start == 0)?;
                start = index + 1;
            }
        }
        let last = tree.child(body, "sectPr");
        if last.is_some() || start < blocks.len() || start == 0 {
            self.section(last, &blocks[start..], start == 0)?;
        }
        self.json.close(']');

        self.json.key("headers").open('[');
        for part in std::mem::take(&mut self.headers) {
            self.blocks(part, 0)?;
        }
        self.json.close(']');
        self.notes()?;
        self.json.key("left_out").open('[');
        for kind in &self.left_out {
            self.json.string(kind);
        }
        self.json.close(']');
        self.json.close('}');
        self.check_size()
    }

    fn check_size(&self) -> Result<()> {
        if self.json.out.len() > MAX_JSON {
            return Err(Refusal::TooMuch);
        }
        Ok(())
    }

    fn section(&mut self, section: Option<usize>, blocks: &[usize], is_first: bool) -> Result<()> {
        let tree = &self.trees[0];
        let child = |name| section.and_then(|section| tree.child(section, name));
        let number = |of: Option<usize>, name| of.and_then(|of| tree.number::<i32>(of, name));
        let value = |of: Option<usize>, name| of.and_then(|of| tree.attribute(of, name));
        let points = |of: Option<usize>, name, default| {
            of.and_then(|of| length(&tree.tag(of), name))
                .map_or(default, points)
        };

        self.json.open('{');
        self.json
            .key("start")
            .string(match value(child("type"), "val").as_deref() {
                Some("continuous") => "continuous",
                Some("nextColumn") => "column",
                Some("evenPage") => "even",
                Some("oddPage") => "odd",
                _ => "page",
            });
        let size = child("pgSz");
        let (width, height) = (points(size, "w", 612.0), points(size, "h", 792.0));
        self.json.key("page").numbers(&[width, height]);
        let margins = child("pgMar");
        let gutter = points(margins, "gutter", 0.0);
        let side = |name| points(margins, name, 72.0);
        let sides = [
            side("top"),
            side("right"),
            side("bottom"),
            side("left") + gutter,
        ];
        self.json.key("margins").numbers(&sides);
        self.json
            .key("header_at")
            .number(points(margins, "header", 36.0));
        self.json
            .key("footer_at")
            .number(points(margins, "footer", 36.0));

        if let Some(columns) = child("cols") {
            let own = tree
                .children(columns)
                .filter(|&child| tree.is(child, "col"))
                .count();
            let count = number(Some(columns), "num").unwrap_or(1).clamp(1, 45) as usize;
            let count = count.max(own.min(45));
            if count > 1 {
                let gap = points(Some(columns), "space", 36.0);
                self.json.key("columns").numbers(&[count as f64, gap]);
            }
        }
        let numbers = child("pgNumType");
        if let Some(first) = number(numbers, "start") {
            self.json.key("first_number").number(first.into());
        }
        if let Some(format) = value(numbers, "fmt") {
            self.json.key("number_format").string(&format);
        }

        let own_first = child("titlePg").is_some_and(|of| is_on(&tree.tag(of)));
        self.json.flag("own_first", own_first);
        self.json.flag("own_even", self.settings.has_even_pages);
        for reference in section
            .into_iter()
            .flat_map(|section| tree.children(section))
        {
            let kind = match tree.words_name(reference) {
                Some("headerReference") => 0,
                Some("footerReference") => 1,
                _ => continue,
            };
            let page = tree.attribute(reference, "type");
            let page = PAGES.iter().position(|&of| page.as_deref() == Some(of));
            let part = tree
                .attribute(reference, "id")
                .and_then(|id| self.package.part_of(&id));
            self.inherited[kind][page.unwrap_or(0)] = part;
        }
        for (key, parts) in ["header", "footer"].iter().zip(self.inherited) {
            self.json.key(key).open('{');
            let is_used = [true, own_first, self.settings.has_even_pages];
            for ((page, part), is_used) in PAGES.iter().zip(parts).zip(is_used) {
                if let Some(part) = part.filter(|_| is_used) {
                    let known = self.headers.iter().position(|&known| known == part);
                    let number = known.unwrap_or_else(|| {
                        self.headers.push(part);
                        self.headers.len() - 1
                    });
                    self.json.key(page).number(number as f64);
                }
            }
            self.json.close('}');
        }

        self.json.key("body").open('[');
        let look = self.body.clone();
        self.write_blocks(0, blocks, &look, [is_first, false])?;
        self.json.close(']');
        self.json.close('}');
        Ok(())
    }

    fn notes(&mut self) -> Result<()> {
        self.json.key("notes").open('[');
        let mut found: HashMap<(bool, String), (usize, usize)> = HashMap::new();
        for (part, tree) in self.trees.iter().enumerate() {
            let is_endnotes = tree.is(0, "endnotes");
            if is_endnotes || tree.is(0, "footnotes") {
                for note in tree.children(0) {
                    let id = tree.attribute(note, "id").unwrap_or_default();
                    found.entry((is_endnotes, id)).or_insert((part, note));
                }
            }
        }
        let mut counts = [0; 2];
        for note in std::mem::take(&mut self.notes) {
            let Note { of, mark } = note;
            let mark = mark.unwrap_or_else(|| {
                let count = &mut counts[usize::from(of.0)];
                *count += 1;
                note_label(*count, of.0)
            });
            self.json.open('{');
            self.json.key("number").string(&mark);
            self.json.key("blocks");
            // Each is there once, however many times it's referred to
            match found.remove(&of) {
                Some((part, element)) => self.blocks(part, element)?,
                None => {
                    self.json.open('[');
                    self.json.close(']');
                },
            }
            self.json.close('}');
        }
        self.json.close(']');
        Ok(())
    }

    /// The paragraphs and tables in an element, but not those in each other.
    fn blocks_in(&self, part: usize, element: usize) -> Vec<usize> {
        let tree = &self.trees[part];
        let mut blocks = Vec::new();
        let mut at = element + 1;
        while at < tree.elements[element].next {
            let next = tree.elements[at].next;
            at = match tree.words_name(at) {
                Some("p" | "tbl") => {
                    blocks.push(at);
                    next
                },
                Some("sdtPr" | "sdtEndPr" | "customXmlPr" | "tcPr" | "sectPr") => next,
                _ if tree.is_spare(at) => next,
                _ => at + 1,
            };
        }
        blocks
    }

    /// Writes a list of all the blocks in an element.
    fn blocks(&mut self, part: usize, element: usize) -> Result<()> {
        let look = self.body.clone();
        self.blocks_like(part, element, &look, [false; 2])
    }

    fn blocks_like(
        &mut self,
        part: usize,
        element: usize,
        look: &Look,
        edges: [bool; 2],
    ) -> Result<()> {
        self.json.open('[');
        self.write_blocks(part, &self.blocks_in(part, element), look, edges)?;
        self.json.close(']');
        Ok(())
    }

    /// `edges` is whether nothing is before the first one, nor after the last one, as in a
    /// cell.
    fn write_blocks(
        &mut self,
        part: usize,
        blocks: &[usize],
        look: &Look,
        edges: [bool; 2],
    ) -> Result<()> {
        let tree = &self.trees[part];
        let marks_of = |index: usize| {
            let block = *blocks.get(index)?;
            tree.is(block, "p").then(|| marks(tree, block))
        };
        let mut before = None;
        let mut now = marks_of(0);
        for (index, &block) in blocks.iter().enumerate() {
            let after = marks_of(index + 1);
            if let Some(marks) = &now {
                let mut joins = [&before, &after].map(|other| match other {
                    Some(other) => self.join(marks, other),
                    None => Joins::default(),
                });
                joins[0].is_at_edge = edges[0] && index == 0;
                joins[1].is_at_edge = edges[1] && index + 1 == blocks.len();
                self.paragraph(part, block, look, marks, joins)?;
            } else {
                self.table(part, block)?;
            }
            self.check_size()?;
            before = now;
            now = after;
        }
        Ok(())
    }

    fn join(&self, paragraph: &Marks, other: &Marks) -> Joins {
        let list = self.numbering.list(paragraph);
        Joins {
            is_of_style: paragraph.style == other.style,
            is_of_list: list.is_some() && list == self.numbering.list(other),
            is_at_edge: false,
        }
    }

    /// `joins` is for what's before it and after it.
    fn paragraph(
        &mut self,
        part: usize,
        element: usize,
        below: &Look,
        marks: &Marks,
        joins: [Joins; 2],
    ) -> Result<()> {
        let tree = &self.trees[part];
        let all = &self.paragraphs[part];
        let number = all.partition_point(|paragraph| paragraph.element < element);
        let direct = self.styles.look(tree, element);
        let level = self.numbering.level(marks);
        let mut of_list = Look::default();
        if let Some((level, _)) = &level {
            [of_list.left, of_list.first] = level.indent;
        }
        let after = level.as_ref().map_or(0, |(_, after)| *after);
        let id = marks.style.as_deref();
        let of_style = self.styles.of_paragraph(id, &of_list, after);
        let text_look = of_style.clone().over(below);
        let look = direct.over(&text_look);
        let mark = tree.child(element, "pPr");
        let mark = mark
            .map(|of| self.styles.look(tree, of))
            .unwrap_or_default();
        let mark = mark.over(&text_look);
        // Whether those of notes and headers go on with the body's numbers isn't known
        let label = match part {
            0 => self.numbering.next(marks),
            _ => None,
        };

        self.json.open('{');
        self.json.key("at").numbers(&[part as f64, number as f64]);
        if let Some(align) = look.align.filter(|&align| align != "left") {
            self.json.key("align").string(align);
        }
        let or_zero = |length: Option<i32>| points(length.unwrap_or(0));
        let indent = [look.left, look.first, look.right].map(or_zero);
        if indent != [0.0; 3] {
            self.json.key("indent").numbers(&indent);
        }
        let mut space = [look.before, look.after].map(or_zero);
        let auto = if self.settings.adds_spaces {
            [5.0, 10.0]
        } else {
            [14.0; 2]
        };
        let is_auto = [look.is_auto_before, look.is_auto_after];
        for (index, joins) in joins.iter().enumerate() {
            if is_auto[index] == Some(true) {
                let has_none = joins.is_at_edge && !self.settings.adds_spaces;
                space[index] = if has_none || joins.is_of_list {
                    0.0
                } else {
                    auto[index]
                };
            }
            if joins.is_of_style && look.is_contextual == Some(true) {
                space[index] = 0.0;
            }
        }
        if space != [0.0; 2] {
            self.json.key("space").numbers(&space);
        }
        match look.line {
            None | Some(Line::Times(240)) => (),
            Some(Line::Times(line)) => self.json.key("line").number(f64::from(line) / 240.0),
            Some(Line::Exactly(line)) => self.json.key("line_exactly").number(points(line)),
            Some(Line::AtLeast(line)) => self.json.key("line_at_least").number(points(line)),
        }
        let sides = look.borders.0.map(|side| side == Some(true));
        self.write_sides(&sides[..SIDES.len()]);
        self.json
            .flag("page_before", look.starts_page == Some(true));
        self.json
            .flag("keep_next", look.keeps_with_next == Some(true));
        self.json.flag("keep_lines", look.keeps_lines == Some(true));
        if look.controls_widows == Some(false) {
            self.json.key("widow_control").boolean(false);
        }
        if let Some((label, (level, _))) = label.zip(level) {
            self.number(&label, &level, &mark);
        }
        let paragraph = &all[number];
        let pieces = &paragraph.pieces;
        self.json
            .flag("locked", paragraph.is_locked && paragraph.is_blank());
        if pieces.iter().all(|piece| piece.text.is_empty()) {
            // Its height is that of its mark
            self.write_font(&mark);
        }
        self.json.key("runs").open('[');
        self.runs(part, pieces, &of_style, &text_look)?;
        self.json.close(']');
        self.json.close('}');
        Ok(())
    }

    /// Writes a paragraph's number, which looks as its level says, and else as the
    /// paragraph's mark.
    fn number(&mut self, label: &str, level: &Rc<Level>, mark: &Look) {
        let look = self.levels.entry(Rc::as_ptr(level));
        let look = look.or_insert_with(|| self.styles.of_level(level));
        let look = look.clone().over(mark);
        self.json.key("number").open('{');
        self.json.key("t").string(label);
        self.write_look(&look);
        // The font of a bullet can have it instead of another character
        if level.format == Some(Format::Bullet) {
            self.write_size(&look);
        } else {
            self.write_font(&look);
        }
        for (key, value) in [("align", level.align), ("then", level.then)] {
            if let Some(value) = value {
                self.json.key(key).string(value);
            }
        }
        self.json.close('}');
    }

    /// `style` is what the paragraph's style says, and `paragraph` that and what's below.
    fn runs(
        &mut self,
        part: usize,
        pieces: &[Piece],
        style: &Look,
        paragraph: &Look,
    ) -> Result<()> {
        let tree = &self.trees[part];
        let mut looks = Vec::with_capacity(pieces.len());
        let mut last: Option<(usize, Look)> = None;
        for piece in pieces {
            let look = match (piece.run, last.take()) {
                (Some(run), Some((of, look))) if run == of => look,
                (Some(run), _) => {
                    let id = style_of(tree, run, "rPr", "rStyle");
                    let of_style = self.styles.of_run(id.as_deref());
                    let of_style = of_style.toggling(style, &self.styles.defaults);
                    self.styles.look(tree, run).over(&of_style).over(paragraph)
                },
                (None, _) => paragraph.clone(),
            };
            last = piece.run.map(|run| (run, look.clone()));
            looks.push(look);
        }

        let mut index = 0;
        while let Some(piece) = pieces.get(index) {
            let look = &looks[index];
            let start = index;
            index += 1;
            if matches!(piece.kind, Kind::Note(_)) {
                continue;
            }
            // Word splits runs where nothing that's seen changes
            while pieces
                .get(index)
                .is_some_and(|next| match (piece.kind, next.kind) {
                    (Kind::Number(_), Kind::Number(_)) => piece.field == next.field,
                    (Kind::Text, Kind::Text) | (Kind::Locked, Kind::Locked) => {
                        *look == looks[index]
                    },
                    _ => false,
                })
            {
                index += 1;
            }
            self.json.open('{');
            let break_kind = match piece.kind {
                Kind::Object(object) => {
                    self.object(part, object, piece.from)?;
                    continue;
                },
                Kind::PageBreak => "page",
                Kind::ColumnBreak => "column",
                Kind::LastPage => "last_page",
                Kind::Text | Kind::Locked | Kind::Number(_) | Kind::Note(_) => "",
            };
            if !break_kind.is_empty() {
                self.json.key("break").string(break_kind);
                self.json.key("from").number(piece.from.into());
                self.json.close('}');
                continue;
            }
            let text: String = pieces[start..index]
                .iter()
                .map(|p| p.text.as_str())
                .collect();
            self.json.key("t").string(&text);
            self.json.key("from").number(piece.from.into());
            self.write_look(look);
            self.write_font(look);
            self.json.flag("locked", piece.kind != Kind::Text);
            if let Kind::Number(number) = piece.kind {
                self.json.key("number").string(number.of);
                if let Some(format) = number.format {
                    self.json.key("format").string(format);
                }
            }
            self.json.close('}');
            self.check_size()?;
        }
        // Those that it refers to are written after the body
        for (index, piece) in pieces.iter().enumerate() {
            let (reference, mark) = match piece.kind {
                Kind::Note(reference) => {
                    let after = pieces.get(index + 1);
                    let mark =
                        after.filter(|piece| matches!(piece.kind, Kind::Text | Kind::Locked));
                    let mark = mark.map(|piece| piece.text.clone());
                    (reference, Some(mark.unwrap_or_default()))
                },
                Kind::Locked => (piece.element, None),
                _ => continue,
            };
            let is_endnote = tree.is(reference, "endnoteReference");
            if is_endnote || tree.is(reference, "footnoteReference") {
                let id = tree.attribute(reference, "id").unwrap_or_default();
                let of = (is_endnote, id);
                self.notes.push(Note { of, mark });
            }
        }
        Ok(())
    }

    /// Which borders something has, if it has any.
    fn write_sides(&mut self, sides: &[bool]) {
        if !sides.contains(&true) {
            return;
        }
        self.json.key("borders").open('[');
        for (side, _) in SIDES.iter().zip(sides).filter(|(_, is_there)| **is_there) {
            self.json.string(side);
        }
        self.json.close(']');
    }

    fn write_look(&mut self, look: &Look) {
        self.json.flag("b", look.is_bold == Some(true));
        self.json.flag("i", look.is_italic == Some(true));
        self.json.flag("u", look.is_underlined == Some(true));
        self.json.flag("strike", look.is_struck == Some(true));
        self.json.flag("caps", look.is_upper_case == Some(true));
        if let Some(color) = look.color.as_deref().filter(|&color| color != "auto") {
            self.json.key("color").string(color);
        }
        if let Some(behind) = look.behind() {
            self.json.key("highlight").string(behind);
        }
    }

    /// Its font and size, if they aren't the document's.
    fn write_font(&mut self, look: &Look) {
        if let Some(font) = look.font.as_ref().filter(|_| look.font != self.body.font) {
            self.json.key("font").string(font);
        }
        self.write_size(look);
    }

    fn write_size(&mut self, look: &Look) {
        if points_of_size(look) != points_of_size(&self.body) {
            self.json.key("size").number(points_of_size(look));
        }
    }

    fn object(&mut self, part: usize, element: usize, from: u32) -> Result<()> {
        let tree = &self.trees[part];
        let object = Object::read(tree, element);
        self.json.key("object").string(object.kind);
        self.json.key("from").number(from.into());
        let Part { relations, .. } = &self.package.parts[part];
        let is_whole =
            object.write(&mut self.json, tree, element, &relations.targets, self.pictures);
        if !is_whole {
            self.left_out.insert(object.kind);
        }
        if !object.texts.is_empty() {
            self.enter()?;
            self.json.key("blocks").open('[');
            let look = self.body.clone();
            for text in object.texts {
                self.write_blocks(part, &self.blocks_in(part, text), &look, [false; 2])?;
            }
            self.json.close(']');
            self.nesting -= 1;
        }
        self.json.close('}');
        Ok(())
    }

    fn enter(&mut self) -> Result<()> {
        if self.nesting == MAX_NESTING {
            return Err(Refusal::TooMuch);
        }
        self.nesting += 1;
        Ok(())
    }

    fn table(&mut self, part: usize, element: usize) -> Result<()> {
        self.enter()?;
        let tree = &self.trees[part];
        let id = style_of(tree, element, "tblPr", "tblStyle");
        let (look, of_style) = self.styles.of_table(id.as_deref());
        let look = look.over(&self.body);
        let mut rows = rows(tree, element);
        let own = Borders::read(tree, tree.child(element, "tblPr"));
        set_borders(&mut rows, own.over(of_style));
        let mut cells = rows.iter().flat_map(|row| &row.cells);
        let is_grid = cells.all(|cell| cell.goes_on || cell.sides == [true; 4]) && !rows.is_empty();

        self.json.open('{');
        self.json.key("widths").open('[');
        let grid = tree.child(element, "tblGrid");
        let columns = grid.into_iter().flat_map(|grid| tree.children(grid));
        for column in columns.filter(|&column| tree.is(column, "gridCol")) {
            self.json
                .number(points(length(&tree.tag(column), "w").unwrap_or(0)));
        }
        self.json.close(']');
        self.json.key("borders").boolean(is_grid);
        self.json.key("rows").open('[');
        for row in rows {
            self.json.open('{');
            if let Some(height) = row.height {
                self.json.key("height").number(points(height));
            }
            self.json.flag("header", row.is_header);
            self.json.flag("whole", row.is_whole);
            self.json.key("cells").open('[');
            for cell in row.cells.iter().filter(|cell| !cell.goes_on) {
                self.json.open('{');
                self.json.key("across").number(cell.across as f64);
                self.json.key("down").number(cell.down as f64);
                if !is_grid {
                    self.write_sides(&cell.sides);
                }
                self.json.key("blocks");
                match cell.element {
                    Some(element) => self.blocks_like(part, element, &look, [true; 2])?,
                    None => self.json.numbers(&[]),
                }
                self.json.close('}');
                self.check_size()?;
            }
            self.json.close(']');
            self.json.close('}');
        }
        self.json.close(']');
        self.json.close('}');
        self.nesting -= 1;
        Ok(())
    }
}

/// Says which borders each cell has, by what its table, its row and it say.
fn set_borders(rows: &mut [Row], of_table: Borders) {
    let last_row = rows.len().saturating_sub(1);
    for (index, row) in rows.iter_mut().enumerate() {
        let [top, right, bottom, left, inside_row, inside_column] = row.borders.over(of_table).0;
        let last_cell = row.cells.len().saturating_sub(1);
        let first_cell = row.cells.iter().position(|cell| cell.element.is_some());
        for (number, cell) in row.cells.iter_mut().enumerate() {
            let is_last = index + cell.down > last_row;
            let of_table = [
                if index == 0 { top } else { inside_row },
                if number == last_cell {
                    right
                } else {
                    inside_column
                },
                if is_last { bottom } else { inside_row },
                if Some(number) == first_cell {
                    left
                } else {
                    inside_column
                },
            ];
            for (side, (own, of_table)) in cell.borders.0.iter().zip(of_table).enumerate() {
                let is_there = own.or(of_table).unwrap_or(false);
                cell.sides[side] = is_there && cell.element.is_some();
            }
        }
    }
}

/// What a paragraph has in common with one next to it.
#[derive(Default)]
struct Joins {
    is_of_style: bool,
    is_of_list: bool,
    /// There's nothing there
    is_at_edge: bool,
}

struct Row {
    borders: Borders,
    cells: Vec<Cell>,
    height: Option<i32>,
    /// It's repeated on each page that the table goes on in
    is_header: bool,
    /// It isn't split between pages
    is_whole: bool,
}

struct Cell {
    /// None for columns that its row leaves out before its first cell
    element: Option<usize>,
    across: usize,
    down: usize,
    /// It's part of one above
    goes_on: bool,
    /// What it says itself, and whether it has one at each side after all
    borders: Borders,
    sides: [bool; 4],
}

fn rows(tree: &Tree, table: usize) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    // The cell that goes on in each column
    let mut open: HashMap<usize, (usize, usize)> = HashMap::new();
    for element in inner(tree, table, "tr") {
        let mut row = Row {
            borders: Borders::read(tree, tree.child(element, "tblPrEx")),
            cells: Vec::new(),
            height: None,
            is_header: false,
            is_whole: false,
        };
        let mut column = 0;
        let properties = tree.child(element, "trPr");
        for property in properties.into_iter().flat_map(|of| tree.children(of)) {
            match tree.words_name(property) {
                Some("trHeight") => row.height = length(&tree.tag(property), "val"),
                Some("tblHeader") => row.is_header = is_on(&tree.tag(property)),
                Some("cantSplit") => row.is_whole = is_on(&tree.tag(property)),
                Some("gridBefore") => {
                    column = tree.number(property, "val").unwrap_or(0).min(MAX_COLUMNS);
                },
                _ => (),
            }
        }
        if column > 0 {
            row.cells.push(Cell {
                element: None,
                across: column,
                down: 1,
                goes_on: false,
                borders: Borders::default(),
                sides: [false; 4],
            });
        }
        for cell in inner(tree, element, "tc") {
            let property = |name| tree.child(cell, "tcPr").and_then(|of| tree.child(of, name));
            let across = property("gridSpan").and_then(|span| tree.number(span, "val"));
            let across = across.unwrap_or(1).clamp(1, MAX_COLUMNS);
            let merged = property("vMerge").map(|merged| tree.attribute(merged, "val"));
            let mut goes_on = false;
            let borders = Borders::read(tree, tree.child(cell, "tcPr"));
            match merged {
                Some(kind) if kind.as_deref() != Some("restart") => {
                    // One that nothing starts is there by itself
                    if let Some(&(row, index)) = open.get(&column) {
                        let first: &mut Cell = &mut rows[row].cells[index];
                        first.down += 1;
                        // Each part of it has its own, and the last is at its end
                        first.borders.0[2] = borders.0[2];
                        goes_on = true;
                    }
                },
                Some(_) => {
                    open.insert(column, (rows.len(), row.cells.len()));
                },
                None => {
                    open.remove(&column);
                },
            }
            row.cells.push(Cell {
                element: Some(cell),
                across,
                down: 1,
                goes_on,
                borders,
                sides: [false; 4],
            });
            column += across;
        }
        rows.push(row);
    }
    rows
}

/// A table's rows or a row's cells, but not those of tables in it.
fn inner(tree: &Tree, element: usize, name: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut at = element + 1;
    while at < tree.elements[element].next {
        let is_found = tree.is(at, name);
        if is_found {
            found.push(at);
        }
        let is_other = is_found || tree.is(at, "p") || tree.is(at, "tbl") || tree.is_spare(at);
        at = if is_other {
            tree.elements[at].next
        } else {
            at + 1
        };
    }
    found
}

/// What a paragraph says of its number.
fn marks(tree: &Tree, paragraph: usize) -> Marks {
    let Some(properties) = tree.child(paragraph, "pPr") else {
        return Marks::default();
    };
    let list = tree.child(properties, "numPr");
    let of_list = |name| list.and_then(|list| tree.child(list, name));
    let language = tree
        .child(properties, "rPr")
        .and_then(|of| tree.child(of, "lang"));
    Marks {
        style: style_of(tree, paragraph, "pPr", "pStyle"),
        list: of_list("numId").and_then(|id| tree.number(id, "val")),
        level: of_list("ilvl").and_then(|level| tree.number(level, "val")),
        language: language.and_then(|language| tree.attribute(language, "val")),
    }
}

fn style_of(tree: &Tree, element: usize, properties: &str, name: &str) -> Option<String> {
    let style = tree.child(tree.child(element, properties)?, name)?;
    style_name(&tree.tag(style), "val")
}

fn points(twentieths: i32) -> f64 {
    f64::from(twentieths) / 20.0
}

/// Text that nothing says the size of has 10 points.
fn points_of_size(look: &Look) -> f64 {
    f64::from(look.size.unwrap_or(20)) / 2.0
}
