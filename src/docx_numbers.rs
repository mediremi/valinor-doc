//! The numbers of a .docx's paragraphs: its lists (numbering.xml), and the styles
//! that have them (styles.xml).

use crate::numbers::{Format, Level, Levels, List, Numbers, LEVELS};
use crate::styles::IN_LOOKS;
use crate::xml::{attribute, elements, is_on, number, rounded};
use crate::Result;
use quick_xml::events::BytesStart;
use std::collections::HashMap;
use std::rc::Rc;

/// How many styles can be based on each other
pub const MAX_STYLES: usize = 20;

/// A longer name isn't one that Word gives to a style
const MAX_NAME: usize = 255;

/// What a paragraph or a style says of its number.
#[derive(Debug, Default)]
pub struct Marks {
    /// Its style, or that which a style is based on
    pub style: Option<String>,
    pub list: Option<i32>,
    pub level: Option<usize>,
    pub language: Option<String>,
}

#[derive(Default)]
pub struct Numbering {
    numbers: Numbers,
    styles: HashMap<String, Marks>,
    default_style: Option<String>,
    default_language: Option<String>,
    /// The level that a list has for a style
    levels_by_style: HashMap<(i32, String), usize>,
}

/// A list's levels, that its uses share.
#[derive(Default)]
struct Definition {
    levels: Levels,
    /// The style that each of its levels is for
    styles: [Option<String>; LEVELS],
    /// The style whose list it is, if it isn't here
    link: Option<String>,
}

#[derive(Default)]
struct Use {
    id: i32,
    of: Option<i32>,
    levels: Levels,
    starts: [Option<u32>; LEVELS],
}

impl Numbering {
    pub fn read(lists: Option<Vec<u8>>, styles: Option<Vec<u8>>) -> Result<Self> {
        let mut numbering = Self::default();
        if let Some(styles) = styles {
            numbering.read_styles(styles)?;
        }
        if let Some(lists) = lists {
            numbering.read_lists(lists)?;
        }
        Ok(numbering)
    }

    /// The number of the next paragraph, by what it says of it.
    pub fn next(&mut self, paragraph: &Marks) -> Option<String> {
        let (list, level, is_spanish) = self.find(paragraph)?;
        self.numbers.next(list, level, is_spanish)
    }

    /// The list that a paragraph is in.
    pub fn list(&self, paragraph: &Marks) -> Option<i32> {
        // 0 is for those that aren't in the one of their style
        let list = self.find(paragraph).map(|(list, ..)| list);
        list.filter(|&list| list != 0)
    }

    /// The level of a paragraph's list, and how many of its styles have a say before that:
    /// those up to the one that has the list, or none if it says so itself.
    pub fn level(&self, paragraph: &Marks) -> Option<(Rc<Level>, usize)> {
        let (list, level, _) = self.find(paragraph)?;
        let level = self.numbers.lists.get(&list)?.levels.get(level)?.clone()?;
        let styles = self.styles_of(paragraph);
        let with_list = styles.iter().position(|(_, marks)| marks.list.is_some());
        let before = with_list.filter(|_| paragraph.list.is_none());
        Some((level, before.map_or(0, |index| index + 1)))
    }

    /// A paragraph's style, and those that it's based on.
    fn styles_of(&self, paragraph: &Marks) -> Vec<(&String, &Marks)> {
        let mut styles = Vec::new();
        let mut name = paragraph.style.as_ref().or(self.default_style.as_ref());
        while let Some((id, marks)) = name.and_then(|name| self.styles.get_key_value(name)) {
            if styles.len() == MAX_STYLES {
                break;
            }
            styles.push((id, marks));
            name = marks.style.as_ref();
        }
        styles
    }

    /// A paragraph's list and its level there, and whether it's in Spanish.
    fn find(&self, paragraph: &Marks) -> Option<(i32, usize, bool)> {
        let styles = self.styles_of(paragraph);
        let of_styles = || styles.iter().map(|(_, marks)| marks);

        let list = paragraph
            .list
            .or(of_styles().find_map(|marks| marks.list))?;
        // A list says which of its levels a style has, whatever the style says
        let level_of_style = |&(id, marks): &(&String, &Marks)| {
            let by_list = self.levels_by_style.get(&(list, id.clone()));
            by_list.copied().or(marks.level)
        };
        let level = paragraph.level.or(styles.iter().find_map(level_of_style));
        let language = paragraph.language.as_ref();
        let language = language
            .or(of_styles().find_map(|marks| marks.language.as_ref()))
            .or(self.default_language.as_ref());
        let is_spanish = language.is_some_and(|language| is_spanish(language));
        Some((list, level.unwrap_or(0), is_spanish))
    }

    fn read_styles(&mut self, part: Vec<u8>) -> Result<()> {
        let mut now: Option<(String, Marks)> = None;
        elements(part, |name, element| match (name, element, &mut now) {
            ("style", Some(e), _) => {
                let id = style_name(e, "styleId").unwrap_or_default();
                let is_default = matches!(attribute(e, "default").as_deref(), Some("1" | "true"));
                if is_default && attribute(e, "type").as_deref() == Some("paragraph") {
                    self.default_style = Some(id.clone());
                }
                now = Some((id, Marks::default()));
            },
            ("style", None, _) => self.styles.extend(now.take()),
            ("basedOn", Some(e), Some((_, marks))) => marks.style = style_name(e, "val"),
            ("numId", Some(e), Some((_, marks))) => marks.list = number(e, "val"),
            ("ilvl", Some(e), Some((_, marks))) => marks.level = number(e, "val"),
            ("lang", Some(e), Some((_, marks))) => marks.language = attribute(e, "val"),
            ("lang", Some(e), None) => self.default_language = attribute(e, "val"),
            _ => (),
        })
    }

    fn read_lists(&mut self, part: Vec<u8>) -> Result<()> {
        let mut definitions: HashMap<i32, Definition> = HashMap::new();
        let mut uses: Vec<Use> = Vec::new();
        let mut definition: Option<(i32, Definition)> = None;
        let mut level: Option<(usize, Level)> = None;
        let mut starts = None;
        elements(part, |name, element| {
            let Some(e) = element else {
                match name {
                    "abstractNum" => definitions.extend(definition.take()),
                    "lvl" => {
                        if let Some((index, level)) = level.take() {
                            let levels = match &mut definition {
                                Some((_, definition)) => Some(&mut definition.levels),
                                None => uses.last_mut().map(|list| &mut list.levels),
                            };
                            let to = levels.and_then(|levels| levels.get_mut(index));
                            if let Some(to) = to {
                                *to = Some(Rc::new(level));
                            }
                        }
                    },
                    _ => (),
                }
                return;
            };
            if let Some((index, level)) = &mut level {
                if name == "pStyle" {
                    if let (Some((_, list)), Some(style)) = (&mut definition, style_name(e, "val"))
                    {
                        if let Some(of_level) = list.styles.get_mut(*index) {
                            *of_level = Some(style);
                        }
                    }
                }
                level.read(name, e);
                return;
            }
            match name {
                "abstractNum" => {
                    let id = number(e, "abstractNumId").unwrap_or(-1);
                    definition = Some((id, Definition::default()));
                },
                "numStyleLink" => {
                    if let Some((_, definition)) = &mut definition {
                        definition.link = style_name(e, "val");
                    }
                },
                "lvl" => level = number(e, "ilvl").map(|index| (index, Level::default())),
                "num" => uses.push(Use {
                    id: number(e, "numId").unwrap_or(0),
                    ..Use::default()
                }),
                "abstractNumId" => {
                    if let Some(list) = uses.last_mut() {
                        list.of = number(e, "val");
                    }
                },
                "lvlOverride" => starts = number(e, "ilvl"),
                "startOverride" => {
                    let list = uses.last_mut();
                    let start = list
                        .zip(starts)
                        .and_then(|(l, at): (_, usize)| l.starts.get_mut(at));
                    if let Some(start) = start {
                        *start = number(e, "val");
                    }
                },
                _ => (),
            }
        })?;

        let by_id: HashMap<i32, i32> = uses
            .iter()
            .filter_map(|list| Some((list.id, list.of?)))
            .collect();
        // Those that say the same go on with each other's numbers
        let mut counts: HashMap<i32, usize> = HashMap::new();
        for list in &uses {
            let Some(mut of) = list.of else {
                continue;
            };
            // 0 is for paragraphs without a number, and the others have one use each
            if list.id == 0 || self.numbers.lists.contains_key(&list.id) {
                continue;
            }
            let link = definitions.get(&of).and_then(|found| found.link.as_ref());
            if let Some(style) = link.and_then(|link| self.styles.get(link)) {
                let linked = style.list.and_then(|list| by_id.get(&list));
                of = linked.copied().unwrap_or(of);
            }
            let Some(definition) = definitions.get(&of) else {
                continue;
            };
            let mut levels = definition.levels.clone();
            for (level, own) in levels.iter_mut().zip(&list.levels) {
                if own.is_some() {
                    level.clone_from(own);
                }
            }
            for (level, style) in definition.styles.iter().enumerate() {
                if let Some(style) = style {
                    let of_style = (list.id, style.clone());
                    self.levels_by_style.insert(of_style, level);
                }
            }
            let next = counts.len();
            let list_of_use = List {
                counts: *counts.entry(of).or_insert(next),
                levels,
                starts: list.starts,
            };
            self.numbers.lists.insert(list.id, list_of_use);
        }
        Ok(())
    }
}

impl Level {
    fn read(&mut self, name: &str, e: &BytesStart) {
        if IN_LOOKS.contains(&name) && self.look.len() < IN_LOOKS.len() {
            self.look.push(e.to_owned());
        }
        match name {
            "start" => self.start = number(e, "val").unwrap_or(0),
            "numFmt" => self.format = format(&attribute(e, "val").unwrap_or_default()),
            "lvlText" => self.set_text(level_text(&attribute(e, "val").unwrap_or_default())),
            "ind" => {
                let hanging = rounded(e, "hanging").map(i32::saturating_neg);
                self.indent = [
                    rounded(e, "left").or(rounded(e, "start")),
                    hanging.or(rounded(e, "firstLine")),
                ];
            },
            "suff" => {
                self.then = match attribute(e, "val").as_deref() {
                    Some("space") => Some("space"),
                    Some("nothing") => Some("nothing"),
                    _ => None,
                };
            },
            "lvlJc" => {
                self.align = match attribute(e, "val").as_deref() {
                    Some("right" | "end") => Some("right"),
                    Some("center") => Some("center"),
                    _ => None,
                };
            },
            "lvlRestart" => self.restarts_below = number(e, "val"),
            "isLgl" => self.is_legal = is_on(e),
            "caps" => self.is_upper_case = is_on(e),
            "lang" => self.is_spanish = attribute(e, "val").map(|language| is_spanish(&language)),
            _ => (),
        }
    }
}

/// The name that a style goes by, or None if it's too long to be one.
pub fn style_name(e: &BytesStart, attribute_name: &str) -> Option<String> {
    attribute(e, attribute_name).filter(|name| name.len() <= MAX_NAME)
}

fn is_spanish(language: &str) -> bool {
    language == "es" || language.starts_with("es-")
}

fn format(name: &str) -> Option<Format> {
    Some(match name {
        "decimal" => Format::Decimal,
        "decimalZero" => Format::DecimalZero,
        "upperLetter" => Format::UpperLetter,
        "lowerLetter" => Format::LowerLetter,
        "upperRoman" => Format::UpperRoman,
        "lowerRoman" => Format::LowerRoman,
        "cardinalText" => Format::CardinalText,
        "ordinal" => Format::Ordinal,
        "ordinalText" => Format::OrdinalText,
        "bullet" => Format::Bullet,
        "none" => Format::Nothing,
        _ => return None,
    })
}

/// "%1" is the first level's number, and so on.
fn level_text(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(level @ '1'..='9') if c == '%' => {
                out.push(char::from(*level as u8 - b'1'));
                chars.next();
            },
            _ => out.push(c),
        }
    }
    out
}
