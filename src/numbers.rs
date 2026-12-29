//! The numbers that Word gives to paragraphs by itself, as in "1.", "II" or
//! "Primero.-". Both formats have them in lists of nine levels.

use quick_xml::events::BytesStart;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub const LEVELS: usize = 9;

/// How many characters Word allows around a level's numbers
const MAX_TEXT: usize = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Decimal,
    /// 01, 02
    DecimalZero,
    UpperLetter,
    LowerLetter,
    UpperRoman,
    LowerRoman,
    /// Uno, Dos
    CardinalText,
    /// 1º, 2º
    Ordinal,
    /// Primero, Segundo
    OrdinalText,
    Bullet,
    Nothing,
}

#[derive(Debug)]
pub struct Level {
    pub start: u32,
    /// None if it's one that isn't known here
    pub format: Option<Format>,
    /// What's around the numbers. The characters from 0 to 8 are the numbers of
    /// those levels.
    pub text: String,
    /// It only starts again after a level with a number lower than this, instead
    /// of after any that's above it
    pub restarts_below: Option<usize>,
    /// The numbers of all its levels are in digits
    pub is_legal: bool,
    pub is_upper_case: bool,
    /// Whether its numbers are in Spanish, if it says so rather than its paragraphs
    pub is_spanish: Option<bool>,
    /// How far from the left its paragraphs are, and their first line from that, in
    /// twentieths of a point
    pub indent: [Option<i32>; 2],
    /// What says how its number looks, in a .docx
    pub look: Vec<BytesStart<'static>>,
    /// What's after its number, if it isn't a tab: a `space` or `nothing`
    pub then: Option<&'static str>,
    /// Whether its number ends where its first line starts (`right`), or goes round that
    /// (`center`)
    pub align: Option<&'static str>,
}

impl Level {
    /// Sets what's around the numbers, unless it's longer than any is.
    pub fn set_text(&mut self, text: String) {
        if text.chars().count() <= MAX_TEXT {
            self.text = text;
        }
    }
}

impl Default for Level {
    fn default() -> Self {
        Self {
            start: 0,
            format: Some(Format::Decimal),
            text: String::new(),
            restarts_below: None,
            is_legal: false,
            is_upper_case: false,
            is_spanish: None,
            indent: [None; 2],
            look: Vec::new(),
            then: None,
            align: None,
        }
    }
}

pub type Levels = [Option<Rc<Level>>; LEVELS];

/// A use of a list. Several can go on with the same numbers.
#[derive(Debug, Default)]
pub struct List {
    /// Which numbers it goes on with
    pub counts: usize,
    pub levels: Levels,
    /// The numbers that its levels start at from its first paragraph on
    pub starts: [Option<u32>; LEVELS],
}

#[derive(Debug, Default)]
pub struct Numbers {
    pub lists: HashMap<i32, List>,
    /// The last number of each level, if it has one since a higher level's last
    counts: HashMap<usize, [Option<u32>; LEVELS]>,
    used: HashSet<i32>,
}

impl Numbers {
    /// Counts the next paragraph at a level of a list. None if it shows nothing,
    /// or something that can't be known for sure.
    pub fn next(&mut self, list: i32, level: usize, is_spanish: bool) -> Option<String> {
        let is_first = !self.used.contains(&list);
        let (id, list) = (list, self.lists.get(&list)?);
        let now = list.levels.get(level)?.as_ref()?;
        let counts = self.counts.entry(list.counts).or_default();
        if is_first {
            self.used.insert(id);
            // Not the levels above, which go on
            if list.starts[level].is_some() {
                counts[level] = None;
            }
        }
        counts[level] = match counts[level] {
            Some(count) => Some(count.saturating_add(1)),
            None => Some(list.starts[level].unwrap_or(now.start)),
        };
        for below in level + 1..LEVELS {
            let limit = list.levels[below].as_ref().and_then(|l| l.restarts_below);
            if limit.is_none_or(|limit| level < limit) {
                counts[below] = None;
            }
        }

        if now.format? == Format::Bullet {
            return Some("•".into());
        }
        let mut label = String::new();
        for c in now.text.chars() {
            let of = c as usize;
            if of >= LEVELS {
                label.push(c);
                continue;
            }
            let format = match list.levels[of].as_ref()?.format {
                Some(Format::DecimalZero) => Format::DecimalZero,
                _ if now.is_legal => Format::Decimal,
                format => format?,
            };
            let is_spanish = now.is_spanish.unwrap_or(is_spanish);
            // A level above that has had no paragraph has no number for sure
            label.push_str(&number(counts[of]?, format, is_spanish)?);
        }
        if now.is_upper_case {
            label = label.to_uppercase();
        }
        Some(label.trim().to_owned()).filter(|label| !label.is_empty())
    }
}

fn number(n: u32, format: Format, is_spanish: bool) -> Option<String> {
    Some(match format {
        Format::Decimal => n.to_string(),
        Format::DecimalZero => format!("{n:02}"),
        Format::UpperLetter => letter(n)?.to_uppercase(),
        Format::LowerLetter => letter(n)?,
        Format::UpperRoman => roman(n)?,
        Format::LowerRoman => roman(n)?.to_lowercase(),
        Format::CardinalText if is_spanish => cardinal(n)?,
        Format::OrdinalText if is_spanish => ordinal(n)?,
        Format::Ordinal if is_spanish => format!("{n}º"),
        Format::Ordinal | Format::CardinalText | Format::OrdinalText | Format::Bullet => {
            return None
        },
        Format::Nothing => String::new(),
    })
}

/// From a to z, then aa, bb and so on.
fn letter(n: u32) -> Option<String> {
    let index = n.checked_sub(1).filter(|&index| index < 26 * 30)?;
    let letter = char::from(b'a' + (index % 26) as u8);
    Some(letter.to_string().repeat(index as usize / 26 + 1))
}

pub fn roman(mut n: u32) -> Option<String> {
    const SIGNS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    if !(1..4000).contains(&n) {
        return None;
    }
    let mut out = String::new();
    for (value, sign) in SIGNS {
        while n >= value {
            out.push_str(sign);
            n -= value;
        }
    }
    Some(out)
}

/// Up to 99, with a capital letter, as in Word's lists.
fn cardinal(n: u32) -> Option<String> {
    const FIRST: [&str; 30] = [
        "",
        "Uno",
        "Dos",
        "Tres",
        "Cuatro",
        "Cinco",
        "Seis",
        "Siete",
        "Ocho",
        "Nueve",
        "Diez",
        "Once",
        "Doce",
        "Trece",
        "Catorce",
        "Quince",
        "Dieciséis",
        "Diecisiete",
        "Dieciocho",
        "Diecinueve",
        "Veinte",
        "Veintiuno",
        "Veintidós",
        "Veintitrés",
        "Veinticuatro",
        "Veinticinco",
        "Veintiséis",
        "Veintisiete",
        "Veintiocho",
        "Veintinueve",
    ];
    const TENS: [&str; 7] = [
        "Treinta",
        "Cuarenta",
        "Cincuenta",
        "Sesenta",
        "Setenta",
        "Ochenta",
        "Noventa",
    ];
    match (n, n % 10) {
        (1..30, _) => Some(FIRST[n as usize].into()),
        (30..100, 0) => Some(TENS[n as usize / 10 - 3].into()),
        (30..100, one) => {
            let one = FIRST[one as usize].to_lowercase();
            Some(format!("{} y {one}", TENS[n as usize / 10 - 3]))
        },
        _ => None,
    }
}

/// Masculine, as Word has no feminine ones. From 11 on there are several spellings
/// ("undécimo", "décimo primero"), and which one Word has isn't known.
fn ordinal(n: u32) -> Option<String> {
    const FIRST: [&str; 10] = [
        "Primero", "Segundo", "Tercero", "Cuarto", "Quinto", "Sexto", "Séptimo", "Octavo",
        "Noveno", "Décimo",
    ];
    let index = n.checked_sub(1)? as usize;
    FIRST.get(index).map(|&ordinal| ordinal.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(format: Format, text: &str) -> Level {
        Level {
            start: 1,
            format: Some(format),
            text: text.into(),
            ..Level::default()
        }
    }

    fn list(levels: Vec<Level>) -> List {
        let mut list = List::default();
        for (to, level) in list.levels.iter_mut().zip(levels) {
            *to = Some(Rc::new(level));
        }
        list
    }

    /// The labels of paragraphs at levels of lists.
    fn labels(lists: Vec<List>, paragraphs: &[(i32, usize)]) -> Vec<String> {
        let mut numbers = Numbers {
            lists: (0..).zip(lists).collect(),
            ..Numbers::default()
        };
        let mut next = |&(list, level)| numbers.next(list, level, true).unwrap_or("-".into());
        paragraphs.iter().map(&mut next).collect()
    }

    fn outline() -> List {
        list(vec![
            level(Format::OrdinalText, "\0.-"),
            level(Format::Decimal, "\u{1}."),
            level(Format::LowerLetter, "\u{1}.\u{2})"),
        ])
    }

    #[test]
    fn a_level_starts_again_after_one_above_it() {
        let levels = [0, 1, 1, 2, 2, 1, 2, 0, 1];
        assert_eq!(
            labels(vec![outline()], &levels.map(|level| (0, level))),
            [
                "Primero.-",
                "1.",
                "2.",
                "2.a)",
                "2.b)",
                "3.",
                "3.a)",
                "Segundo.-",
                "1."
            ]
        );
    }

    #[test]
    fn a_level_may_start_again_only_after_some_or_none() {
        let mut lists = vec![outline()];
        lists[0].levels[1] = Some(Rc::new(Level {
            restarts_below: Some(0),
            ..level(Format::Decimal, "\u{1}.")
        }));
        let paragraphs = [(0, 0), (0, 1), (0, 0), (0, 1)];
        assert_eq!(labels(lists, &paragraphs), ["Primero.-", "1.", "Segundo.-", "2."]);
    }

    #[test]
    fn a_number_of_a_level_without_any_is_left_out() {
        assert_eq!(labels(vec![outline()], &[(0, 2), (0, 1), (0, 2)]), ["-", "1.", "1.a)"]);
    }

    #[test]
    fn uses_of_a_list_go_on_unless_they_start_again() {
        let mut again = outline();
        again.starts[0] = Some(5);
        let paragraphs = [(0, 0), (1, 0), (2, 0), (2, 0), (1, 0)];
        assert_eq!(
            labels(vec![outline(), outline(), again], &paragraphs),
            ["Primero.-", "Segundo.-", "Quinto.-", "Sexto.-", "Séptimo.-"]
        );
    }

    #[test]
    fn a_level_that_starts_again_leaves_those_above_it() {
        let mut again = outline();
        again.starts = [Some(1); LEVELS];
        let paragraphs = [(0, 0), (0, 0), (0, 1), (0, 1), (1, 1), (1, 1), (0, 0)];
        assert_eq!(
            labels(vec![outline(), again], &paragraphs),
            [
                "Primero.-",
                "Segundo.-",
                "1.",
                "2.",
                "1.",
                "2.",
                "Tercero.-"
            ]
        );
    }

    #[test]
    fn text_that_is_longer_than_any_is_left_out() {
        let label = |length| {
            let mut long = level(Format::Decimal, "");
            long.set_text("x".repeat(length));
            labels(vec![list(vec![long])], &[(0, 0)])[0].len()
        };
        assert_eq!((label(255), label(256)), (255, 1));
    }

    #[test]
    fn legal_numbers_keep_their_zeros() {
        let article = level(Format::UpperRoman, "\0");
        let section = Level {
            is_legal: true,
            ..level(Format::DecimalZero, "\0.\u{1}")
        };
        let lists = vec![list(vec![article, section])];
        assert_eq!(labels(lists, &[(0, 0), (0, 1)]), ["I", "1.01"]);
    }

    #[test]
    fn legal_numbers_capitals_and_bullets() {
        let legal = Level {
            is_legal: true,
            ..level(Format::Decimal, "\0.\u{1}")
        };
        let capitals = Level {
            is_upper_case: true,
            ..level(Format::OrdinalText, "\0. ")
        };
        let bullet = level(Format::Bullet, "\u{f0b7}");
        let lists = vec![list(vec![capitals, legal, bullet])];
        assert_eq!(labels(lists, &[(0, 0), (0, 1), (0, 2)]), ["PRIMERO.", "1.1", "•"]);
    }

    #[test]
    fn what_is_not_known_is_left_out() {
        let unknown = Level {
            format: None,
            ..level(Format::Decimal, "\0")
        };
        assert_eq!(labels(vec![list(vec![unknown])], &[(0, 0), (0, 1), (7, 0), (0, 99)]), ["-"; 4]);
        assert_eq!(number(1, Format::OrdinalText, false), None);
        assert_eq!(number(1, Format::Ordinal, false), None);
        assert_eq!(number(11, Format::OrdinalText, true), None);
        for format in [Format::UpperRoman, Format::LowerLetter, Format::OrdinalText] {
            assert_eq!(number(0, format, true), None);
            assert_eq!(number(u32::MAX, format, true), None);
        }
    }

    #[test]
    fn numbers_in_each_format() {
        let all = |format, of: &[u32]| -> Vec<String> {
            of.iter()
                .map(|&n| number(n, format, true).unwrap())
                .collect()
        };
        assert_eq!(all(Format::DecimalZero, &[7, 12]), ["07", "12"]);
        assert_eq!(all(Format::LowerLetter, &[1, 26, 27, 54]), ["a", "z", "aa", "bbb"]);
        assert_eq!(all(Format::UpperRoman, &[4, 19, 1994]), ["IV", "XIX", "MCMXCIV"]);
        assert_eq!(
            all(Format::CardinalText, &[1, 16, 22, 30, 41]),
            ["Uno", "Dieciséis", "Veintidós", "Treinta", "Cuarenta y uno"]
        );
        assert_eq!(all(Format::OrdinalText, &[1, 3, 10]), ["Primero", "Tercero", "Décimo"]);
        assert_eq!(all(Format::Ordinal, &[1, 12]), ["1º", "12º"]);
    }
}
