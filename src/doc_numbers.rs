//! The numbers of a .doc's paragraphs: its lists, their uses, and the styles that
//! have them.

use crate::bytes::{slice, u16_at, u32_at, u8_at, usize_at};
use crate::doc::operand;
use crate::numbers::{Format, Level, Levels, List, Numbers, LEVELS};
use crate::Result;
use std::collections::HashMap;
use std::rc::Rc;

/// How many styles can be based on each other
const MAX_STYLES: usize = 20;
/// The number of a style that isn't based on another
const NO_STYLE: usize = 0xfff;

const LIST_BYTES: usize = 28;
const LEVEL_BYTES: usize = 28;
const USE_BYTES: usize = 16;

const LIST: u16 = 0x460b;
const LEVEL: u16 = 0x260a;
const UPPER_CASE: u16 = 0x083b;

/// What a paragraph or a style says of its number.
#[derive(Clone, Copy, Default)]
pub struct Marks {
    /// Its style, or that which a style is based on
    style: usize,
    list: Option<i32>,
    level: Option<usize>,
}

impl Marks {
    /// By a paragraph's style, and what finds the properties that it changes.
    pub fn new<'a>(style: usize, find: impl Fn(u16) -> Option<&'a [u8]>) -> Self {
        let list = find(LIST).and_then(|value| u16_at(value, 0).ok());
        Self {
            style,
            // A negative one is the same list, with other indents
            list: list.map(|list| i32::from(list as i16).abs()),
            level: find(LEVEL).map(|value| value[0].into()),
        }
    }
}

#[derive(Default)]
pub struct Numbering {
    numbers: Numbers,
    styles: Vec<Marks>,
    is_spanish: bool,
}

impl Numbering {
    /// `lists` and `uses` are where they start in the table. The levels of all the
    /// lists come after them.
    pub fn read(
        table: &[u8],
        styles: &[u8],
        lists: Option<usize>,
        uses: Option<usize>,
        is_spanish: bool,
    ) -> Result<Self> {
        let mut numbers = Numbers::default();
        if let (Some(lists), Some(uses)) = (lists, uses) {
            let lists = read_lists(table, lists)?;
            numbers.lists = read_uses(table, uses, &lists)?;
        }
        Ok(Self {
            numbers,
            styles: read_styles(styles)?,
            is_spanish,
        })
    }

    /// The number of the next paragraph, by what it says of it.
    pub fn next(&mut self, paragraph: Marks) -> Option<String> {
        let mut found = paragraph;
        for _ in 0..MAX_STYLES {
            let Some(marks) = self.styles.get(found.style) else {
                break;
            };
            found.list = found.list.or(marks.list);
            found.level = found.level.or(marks.level);
            found.style = marks.style;
        }
        let level = found.level.unwrap_or(0);
        self.numbers.next(found.list?, level, self.is_spanish)
    }
}

fn read_styles(list: &[u8]) -> Result<Vec<Marks>> {
    if list.is_empty() {
        return Ok(Vec::new());
    }
    let about = u16_at(list, 0)? as usize;
    let base_bytes = u16_at(list, 4)? as usize;
    let mut at = 2 + about;
    let mut styles = Vec::new();
    for _ in 0..u16_at(list, 2)? {
        let length = u16_at(list, at)? as usize;
        let style = slice(list, at + 2, length)?;
        styles.push(read_style(style, base_bytes).unwrap_or(Marks {
            style: NO_STYLE,
            ..Marks::default()
        }));
        at += 2 + length.next_multiple_of(2);
    }
    Ok(styles)
}

/// A style that isn't a paragraph's, or that's damaged, has no number.
fn read_style(style: &[u8], base_bytes: usize) -> Result<Marks> {
    let kind = u16_at(style, 2)?;
    let mut marks = Marks::default();
    if kind & 0xf == 1 {
        let name = u16_at(style, base_bytes)? as usize;
        // Its length, its name, and a zero
        let at = base_bytes + 2 + 2 * name + 2;
        let length = u16_at(style, at)? as usize;
        let properties = slice(style, at + 2, length)?;
        let changes = properties.get(2..).unwrap_or_default();
        marks = Marks::new(0, |number| operand(changes, number));
    }
    marks.style = usize::from(kind >> 4);
    Ok(marks)
}

fn read_lists(table: &[u8], at: usize) -> Result<HashMap<u32, (usize, Levels)>> {
    let count = u16_at(table, at)? as usize;
    let mut level_at = at + 2 + count * LIST_BYTES;
    let mut lists = HashMap::new();
    for index in 0..count {
        let list = slice(table, at + 2 + index * LIST_BYTES, LIST_BYTES)?;
        let mut levels = Levels::default();
        let is_simple = list[26] & 1 != 0;
        for level in &mut levels[..if is_simple { 1 } else { LEVELS }] {
            *level = Some(Rc::new(read_level(table, &mut level_at)?));
        }
        lists.insert(u32_at(list, 0)?, (index, levels));
    }
    Ok(lists)
}

/// Reads a level, and leaves `at` after it.
fn read_level(table: &[u8], at: &mut usize) -> Result<Level> {
    let about = slice(table, *at, LEVEL_BYTES)?;
    let characters = slice(table, *at + LEVEL_BYTES + about[25] as usize, about[24].into())?;
    let text = *at + LEVEL_BYTES + about[25] as usize + about[24] as usize;
    let length = u16_at(table, text)? as usize;
    let (units, _) = slice(table, text + 2, 2 * length)?.as_chunks();
    let units = units.iter().map(|two| u16::from_le_bytes(*two));
    *at = text + 2 + 2 * length;
    let mut level = Level {
        start: u32_at(about, 0)?,
        format: match about[4] {
            0 => Some(Format::Decimal),
            1 => Some(Format::UpperRoman),
            2 => Some(Format::LowerRoman),
            3 => Some(Format::UpperLetter),
            4 => Some(Format::LowerLetter),
            5 => Some(Format::Ordinal),
            6 => Some(Format::CardinalText),
            7 => Some(Format::OrdinalText),
            22 => Some(Format::DecimalZero),
            23 => Some(Format::Bullet),
            255 => Some(Format::Nothing),
            _ => None,
        },
        restarts_below: (about[5] & 0x08 != 0).then_some(about[26].into()),
        is_legal: about[5] & 0x04 != 0,
        is_upper_case: operand(characters, UPPER_CASE).is_some_and(|value| value[0] == 1),
        ..Level::default()
    };
    level.set_text(char::decode_utf16(units).flatten().collect());
    Ok(level)
}

/// The uses of lists go by their places, from 1 on.
fn read_uses(
    table: &[u8],
    at: usize,
    lists: &HashMap<u32, (usize, Levels)>,
) -> Result<HashMap<i32, List>> {
    let count = usize_at(table, at)?;
    let all = slice(table, at + 4, count.saturating_mul(USE_BYTES))?;
    let mut changes = at + 4 + all.len();
    let mut uses = HashMap::new();
    for (id, about) in (1..).zip(all.chunks(USE_BYTES)) {
        let found = lists.get(&u32_at(about, 0)?);
        let (counts, levels) = found.cloned().unwrap_or_default();
        let mut list = List {
            counts,
            levels,
            ..List::default()
        };
        changes += 4;
        for _ in 0..about[12] {
            let mut start = u32_at(table, changes)?;
            let flags = u8_at(table, changes + 4)?;
            let index = usize::from(flags & 0xf);
            changes += 8;
            if flags & 0x20 != 0 {
                let level = read_level(table, &mut changes)?;
                start = level.start;
                if let Some(to) = list.levels.get_mut(index) {
                    *to = Some(Rc::new(level));
                }
            }
            if let (true, Some(to)) = (flags & 0x10 != 0, list.starts.get_mut(index)) {
                *to = Some(start);
            }
        }
        if found.is_some() {
            uses.insert(id, list);
        }
    }
    Ok(uses)
}
