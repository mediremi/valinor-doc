//! XML, as .docx uses it. Elements go by their names without their prefixes,
//! which are up to the program that wrote them.

use crate::{Refusal, Result};
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

/// XML is in UTF-8, or UTF-16 if it starts by saying so. The mark that says so isn't
/// part of it.
pub fn text(part: Vec<u8>) -> String {
    let mut text = decoded(part);
    if text.starts_with(MARK) {
        text = text.trim_start_matches(MARK).to_owned();
    }
    text
}

/// What a part can start with, to say how it's encoded.
pub const MARK: char = '\u{feff}';

fn decoded(part: Vec<u8>) -> String {
    let units = |of: fn([u8; 2]) -> u16| -> Vec<u16> {
        let (pairs, _) = part[2..].as_chunks();
        pairs.iter().map(|pair| of(*pair)).collect()
    };
    match part[..] {
        [0xff, 0xfe, ..] => String::from_utf16_lossy(&units(u16::from_le_bytes)),
        [0xfe, 0xff, ..] => String::from_utf16_lossy(&units(u16::from_be_bytes)),
        _ => String::from_utf8(part)
            .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()),
    }
}

/// Goes through a part that has no text, only elements: `None` is the end of one.
/// What's there for older programs is left out.
pub fn elements(part: Vec<u8>, mut see: impl FnMut(&str, Option<&BytesStart>)) -> Result<()> {
    let xml = text(part);
    let mut reader = Reader::from_str(&xml);
    let mut fallbacks = 0usize;
    let mut see = |name: &str, element: Option<&BytesStart>| match (name, element) {
        ("Fallback", Some(_)) => fallbacks += 1,
        ("Fallback", None) => fallbacks = fallbacks.saturating_sub(1),
        _ if fallbacks == 0 => see(name, element),
        _ => (),
    };
    loop {
        match reader.read_event().map_err(|_| Refusal::Unreadable)? {
            Event::Start(e) => see(local(&e), Some(&e)),
            Event::Empty(e) => {
                see(local(&e), Some(&e));
                see(local(&e), None);
            },
            Event::End(e) => see(e.local_name().into_inner(), None),
            Event::DocType(_) => return Err(Refusal::Unreadable),
            Event::Eof => return Ok(()),
            _ => (),
        }
    }
}

pub fn local<'a>(element: &'a BytesStart) -> &'a str {
    element.local_name().into_inner()
}

pub fn attribute(element: &BytesStart, name: &str) -> Option<String> {
    // Looking for repeated ones takes long if there are many
    let mut attributes = element.attributes();
    let named = attributes
        .with_checks(false)
        .flatten()
        .find(|a| a.key.local_name().into_inner() == name)?;
    let value = named.normalized_value(XmlVersion::Implicit1_0).ok()?;
    Some(value.into_owned())
}

/// The character that a reference such as `&amp;` is.
pub fn reference(e: &BytesRef) -> Result<char> {
    let c = match &**e {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => e.resolve_char_ref().ok().flatten(),
    };
    c.ok_or(Refusal::Unreadable)
}

/// The number that a property has.
pub fn number<T: std::str::FromStr>(element: &BytesStart, name: &str) -> Option<T> {
    attribute(element, name)?.parse().ok()
}

/// A length or a size, rounded, as some programs write them with decimals.
pub fn rounded(element: &BytesStart, name: &str) -> Option<i32> {
    let number: f64 = attribute(element, name)?.trim().parse().ok()?;
    number.is_finite().then(|| number.round() as i32)
}

/// Whether a property that's there is on.
pub fn is_on(element: &BytesStart) -> bool {
    !matches!(attribute(element, "val").as_deref(), Some("0" | "false" | "off"))
}
