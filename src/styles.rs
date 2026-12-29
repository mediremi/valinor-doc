//! What a document's text looks like, by its styles and by what it says itself.

use crate::docx_numbers::{style_name, MAX_STYLES};
use crate::numbers::Level;
use crate::tree::Tree;
use crate::xml::{attribute, is_on, local, rounded};
use crate::Result;
use quick_xml::events::BytesStart;
use std::collections::HashMap;
use std::rc::Rc;

/// The longest name of a font that Windows allows is 31
const MAX_FONT_NAME: usize = 100;

/// The largest that Word has are 1,638 points for text and 22 inches for the rest
const MAX_SIZE: i32 = 2 * 1_638;
const MAX_LENGTH: i32 = 22 * 1_440;

/// What's said of text and of paragraphs. Nothing is None, for what's below it to say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub is_bold: Option<bool>,
    pub is_italic: Option<bool>,
    pub is_underlined: Option<bool>,
    pub is_struck: Option<bool>,
    pub is_upper_case: Option<bool>,
    /// In half points
    pub size: Option<u32>,
    pub font: Option<Rc<str>>,
    /// In hexadecimal, or `auto`
    pub color: Option<Rc<str>>,
    /// The colour behind it, as a marker's: its name, or `none`
    pub highlight: Option<Rc<str>>,
    /// The colour behind it, in hexadecimal, or `auto`
    pub shade: Option<Rc<str>>,

    pub align: Option<&'static str>,
    // Lengths are in twentieths of a point
    pub left: Option<i32>,
    pub right: Option<i32>,
    pub first: Option<i32>,
    pub before: Option<i32>,
    pub after: Option<i32>,
    /// Whether what's before it and after it are as in a page of the web, instead of these
    pub is_auto_before: Option<bool>,
    pub is_auto_after: Option<bool>,
    pub line: Option<Line>,
    pub starts_page: Option<bool>,
    pub keeps_with_next: Option<bool>,
    pub keeps_lines: Option<bool>,
    pub controls_widows: Option<bool>,
    /// It has no space between it and paragraphs of its style
    pub is_contextual: Option<bool>,
    pub borders: Borders,
}

/// How high a line is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Line {
    /// In 240ths of what its font has
    Times(i32),
    Exactly(i32),
    AtLeast(i32),
}

impl Look {
    /// What's said here over what's said below.
    pub fn over(self, below: &Self) -> Self {
        Self {
            is_bold: self.is_bold.or(below.is_bold),
            is_italic: self.is_italic.or(below.is_italic),
            is_underlined: self.is_underlined.or(below.is_underlined),
            is_struck: self.is_struck.or(below.is_struck),
            is_upper_case: self.is_upper_case.or(below.is_upper_case),
            size: self.size.or(below.size),
            font: self.font.or_else(|| below.font.clone()),
            color: self.color.or_else(|| below.color.clone()),
            highlight: self.highlight.or_else(|| below.highlight.clone()),
            shade: self.shade.or_else(|| below.shade.clone()),
            align: self.align.or(below.align),
            left: self.left.or(below.left),
            right: self.right.or(below.right),
            first: self.first.or(below.first),
            before: self.before.or(below.before),
            after: self.after.or(below.after),
            is_auto_before: self.is_auto_before.or(below.is_auto_before),
            is_auto_after: self.is_auto_after.or(below.is_auto_after),
            line: self.line.or(below.line),
            starts_page: self.starts_page.or(below.starts_page),
            keeps_with_next: self.keeps_with_next.or(below.keeps_with_next),
            keeps_lines: self.keeps_lines.or(below.keeps_lines),
            controls_widows: self.controls_widows.or(below.controls_widows),
            is_contextual: self.is_contextual.or(below.is_contextual),
            borders: self.borders.over(below.borders),
        }
    }

    /// What's behind its text, if there's anything.
    pub fn behind(&self) -> Option<&str> {
        let marker = self.highlight.as_deref().filter(|&name| name != "none");
        marker.or(self.shade.as_deref().filter(|&color| color != "auto"))
    }

    /// What a style of characters says over its paragraph's style, where a property that
    /// both have is off, unless all of the document has it (17.7.3 of the standard).
    pub fn toggling(self, paragraph: &Self, defaults: &Self) -> Self {
        let toggled = |of: fn(&Self) -> Option<bool>| {
            let is_other = of(paragraph) != Some(true) || of(defaults) == Some(true);
            (of(&self) == Some(true)).then_some(is_other)
        };
        Self {
            is_bold: toggled(|look| look.is_bold),
            is_italic: toggled(|look| look.is_italic),
            is_struck: toggled(|look| look.is_struck),
            is_upper_case: toggled(|look| look.is_upper_case),
            ..self
        }
    }
}

/// A length in twentieths of a point, or what Word's largest is if it's more.
pub fn length(element: &BytesStart, name: &str) -> Option<i32> {
    Some(rounded(element, name)?.clamp(-MAX_LENGTH, MAX_LENGTH))
}

#[derive(Default)]
pub struct Styles {
    /// What's said of all text
    pub defaults: Look,
    by_id: HashMap<String, Style>,
    default_paragraph: Option<String>,
    default_table: Option<String>,
    /// The fonts of the document's theme, for headings and for the rest
    fonts: [Option<Rc<str>>; 2],
}

#[derive(Default)]
struct Style {
    look: Look,
    based_on: Option<String>,
    borders: Borders,
}

impl Styles {
    pub fn read(styles: Option<String>, theme: Option<String>) -> Result<Self> {
        let mut all = Self::default();
        if let Some(theme) = theme {
            let tree = Tree::read(&theme)?;
            for element in 0..tree.elements.len() {
                let index = match tree.elements[element].name {
                    "majorFont" => 0,
                    "minorFont" => 1,
                    _ => continue,
                };
                let mut children = tree.children(element);
                let latin = children.find(|&child| tree.elements[child].name == "latin");
                all.fonts[index] = latin.and_then(|latin| font(&tree.tag(latin), "typeface"));
            }
        }
        let Some(styles) = styles else {
            return Ok(all);
        };
        let tree = Tree::read(&styles)?;
        for element in tree.children(0) {
            if tree.is(element, "docDefaults") {
                for part in tree.children(element) {
                    all.defaults = all.look(&tree, part).over(&all.defaults);
                }
            }
            if !tree.is(element, "style") {
                continue;
            }
            let Some(id) = style_name(&tree.tag(element), "styleId") else {
                continue;
            };
            let is_default = tree.attribute(element, "default");
            if matches!(is_default.as_deref(), Some("1" | "true")) {
                match tree.attribute(element, "type").as_deref() {
                    Some("paragraph") => all.default_paragraph = Some(id.clone()),
                    Some("table") => all.default_table = Some(id.clone()),
                    _ => (),
                }
            }
            let based_on = tree.child(element, "basedOn");
            let style = Style {
                look: all.look(&tree, element),
                based_on: based_on.and_then(|based_on| style_name(&tree.tag(based_on), "val")),
                borders: Borders::read(&tree, tree.child(element, "tblPr")),
            };
            all.by_id.insert(id, style);
        }
        Ok(all)
    }

    /// The styles that this one is based on, itself first.
    fn chain(&self, id: Option<&str>) -> impl Iterator<Item = &Style> {
        let first = id.and_then(|id| self.by_id.get(id));
        std::iter::successors(first, |style| self.by_id.get(style.based_on.as_ref()?))
            .take(MAX_STYLES)
    }

    fn look_of(&self, id: Option<&str>) -> Look {
        self.chain(id)
            .fold(Look::default(), |look, style| look.over(&style.look))
    }

    /// What a paragraph's style says, with what its list does after so many of the styles
    /// that it's based on.
    pub fn of_paragraph(&self, id: Option<&str>, list: &Look, after: usize) -> Look {
        let mut styles = self.chain(id.or(self.default_paragraph.as_deref()));
        let first = styles.by_ref().take(after);
        let look = first.fold(Look::default(), |look, style| look.over(&style.look));
        styles.fold(look.over(list), |look, style| look.over(&style.look))
    }

    pub fn of_run(&self, id: Option<&str>) -> Look {
        self.look_of(id)
    }

    /// What a table's style says of its text, and what borders it has.
    pub fn of_table(&self, id: Option<&str>) -> (Look, Borders) {
        let id = id.or(self.default_table.as_deref());
        let borders = self.chain(id).map(|style| style.borders);
        (self.look_of(id), borders.fold(Borders::default(), Borders::over))
    }

    /// What the `rPr` and `pPr` right in an element say.
    pub fn look(&self, tree: &Tree, element: usize) -> Look {
        let mut look = Look::default();
        for properties in tree.children(element) {
            let kind = tree.words_name(properties);
            if kind == Some("pPr") {
                look.borders = Borders::read(tree, Some(properties));
            }
            for property in tree.children(properties) {
                // Some have the same name in both
                let name = tree.words_name(property).unwrap_or_default();
                match kind {
                    Some("rPr") => self.read_of_text(&mut look, name, &tree.tag(property)),
                    Some("pPr") => read_of_paragraph(&mut look, name, &tree.tag(property)),
                    _ => (),
                }
            }
        }
        look
    }

    /// What the number of a list's level looks like.
    pub fn of_level(&self, level: &Level) -> Look {
        let mut look = Look::default();
        for property in &level.look {
            self.read_of_text(&mut look, local(property), property);
        }
        look
    }

    fn read_of_text(&self, look: &mut Look, name: &str, property: &BytesStart) {
        match name {
            "b" => look.is_bold = Some(is_on(property)),
            "i" => look.is_italic = Some(is_on(property)),
            "u" => look.is_underlined = Some(attribute(property, "val").as_deref() != Some("none")),
            // With one line or two
            "strike" | "dstrike" => {
                let is_struck = is_on(property) || look.is_struck == Some(true);
                look.is_struck = Some(is_struck);
            },
            "caps" => look.is_upper_case = Some(is_on(property)),
            "sz" => {
                let size = rounded(property, "val");
                look.size = size.map(|size| size.clamp(1, MAX_SIZE) as u32);
            },
            "color" => look.color = color(property, "val"),
            "shd" => look.shade = color(property, "fill"),
            "highlight" => {
                let name = attribute(property, "val");
                let name = name.filter(|name| MARKERS.contains(&name.as_str()));
                look.highlight = name.map(|name| name.into());
            },
            "rFonts" => {
                let theme = attribute(property, "asciiTheme");
                let of_theme = theme.and_then(|theme| {
                    let index = usize::from(!theme.starts_with("major"));
                    self.fonts[index].clone()
                });
                look.font = of_theme.or_else(|| font(property, "ascii"));
            },
            _ => (),
        }
    }
}

/// What `read_of_text` reads.
pub const IN_LOOKS: [&str; 11] = [
    "b",
    "i",
    "u",
    "strike",
    "dstrike",
    "caps",
    "sz",
    "rFonts",
    "color",
    "highlight",
    "shd",
];

/// The colours that `highlight` can be, by their names in the standard
const MARKERS: [&str; 17] = [
    "none",
    "black",
    "blue",
    "cyan",
    "green",
    "magenta",
    "red",
    "yellow",
    "white",
    "darkBlue",
    "darkCyan",
    "darkGreen",
    "darkMagenta",
    "darkRed",
    "darkYellow",
    "darkGray",
    "lightGray",
];

/// Six digits, or `auto`. None for anything else.
fn color(property: &BytesStart, name: &str) -> Option<Rc<str>> {
    let color = attribute(property, name)?;
    let is_color = color.len() == 6 && color.bytes().all(|byte| byte.is_ascii_hexdigit());
    (is_color || color == "auto").then(|| color.into())
}

fn read_of_paragraph(look: &mut Look, name: &str, property: &BytesStart) {
    let is_on = || Some(is_on(property));
    let length = |name| length(property, name);
    match name {
        "jc" => {
            look.align = Some(match attribute(property, "val").as_deref() {
                Some("center") => "center",
                Some("right" | "end") => "right",
                Some("both" | "distribute") => "justify",
                _ => "left",
            });
        },
        "ind" => {
            look.left = length("left").or(length("start"));
            look.right = length("right").or(length("end"));
            let hanging = length("hanging").map(|hanging| -hanging);
            look.first = hanging.or(length("firstLine"));
        },
        "spacing" => {
            look.before = length("before");
            look.after = length("after");
            let is_auto = |name| {
                let is_auto = attribute(property, name)?;
                Some(!matches!(is_auto.as_str(), "0" | "false" | "off"))
            };
            look.is_auto_before = is_auto("beforeAutospacing");
            look.is_auto_after = is_auto("afterAutospacing");
            look.line =
                length("line").map(|line| match attribute(property, "lineRule").as_deref() {
                    Some("exact") => Line::Exactly(line),
                    Some("atLeast") => Line::AtLeast(line),
                    _ => Line::Times(line),
                });
        },
        "pageBreakBefore" => look.starts_page = is_on(),
        "keepNext" => look.keeps_with_next = is_on(),
        "keepLines" => look.keeps_lines = is_on(),
        "widowControl" => look.controls_widows = is_on(),
        "contextualSpacing" => look.is_contextual = is_on(),
        _ => (),
    }
}

/// Whether a paragraph, a table or a cell has a border at its top, right, bottom and left, and a
/// table between its rows and between its columns, or a paragraph between it and the next. None is for what's below it to say.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Borders(pub [Option<bool>; 6]);

impl Borders {
    /// What the properties of a paragraph, a table, a row or a cell say.
    pub fn read(tree: &Tree, properties: Option<usize>) -> Self {
        let mut borders = Self::default();
        let mut children = properties.into_iter().flat_map(|of| tree.children(of));
        let all = children
            .find(|&of| matches!(tree.words_name(of), Some("tblBorders" | "tcBorders" | "pBdr")));
        for border in all.into_iter().flat_map(|all| tree.children(all)) {
            let index = match tree.words_name(border) {
                Some("top") => 0,
                Some("right" | "end") => 1,
                Some("bottom") => 2,
                Some("left" | "start") => 3,
                Some("insideH" | "between") => 4,
                Some("insideV") => 5,
                _ => continue,
            };
            let kind = tree.attribute(border, "val");
            let is_there = !matches!(kind.as_deref(), None | Some("nil" | "none"));
            borders.0[index] = Some(is_there);
        }
        borders
    }

    /// What's said here over what's said below.
    pub fn over(self, below: Self) -> Self {
        Self(std::array::from_fn(|index| self.0[index].or(below.0[index])))
    }
}

fn font(element: &BytesStart, name: &str) -> Option<Rc<str>> {
    let name = attribute(element, name)?;
    (!name.is_empty() && name.len() <= MAX_FONT_NAME).then(|| name.into())
}
