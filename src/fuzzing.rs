//! What the fuzz targets need that the program doesn't.

use crate::{Document, Result};

/// The two streams of a .doc, without the compound file around them.
pub fn doc(word: &[u8], table: &[u8]) -> Result<Document> {
    // The second one has what's in `Data` too
    crate::doc::read_streams(word, table, table)
}

/// Each paragraph's text in a part, as places have it.
fn texts(file: &[u8], part: &str) -> Option<Vec<String>> {
    let package = crate::package::Package::open(file).ok()?;
    let number = package.parts.iter().position(|of| of.name == part)?;
    let trees = package.trees().ok()?;
    let (mut texts, _) = crate::places::read_all(&trees).ok()?;
    let paragraphs = texts.swap_remove(number).paragraphs.into_iter();
    let text = |pieces: Vec<crate::places::Piece>| pieces.into_iter().map(|piece| piece.text);
    Some(
        paragraphs
            .map(|paragraph| text(paragraph.pieces).collect())
            .collect(),
    )
}

/// What's in a place, if there's anything.
pub fn text(file: &[u8], part: &str, paragraph: usize, from: u32, to: u32) -> Option<String> {
    let text = texts(file, part)?.into_iter().nth(paragraph)?;
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16(units.get(from as usize..to as usize)?).ok()
}

/// Whether a paragraph has a text in it.
pub fn has_text(file: &[u8], part: &str, text: &str) -> bool {
    texts(file, part).is_some_and(|texts| texts.iter().any(|of| of.contains(text)))
}
