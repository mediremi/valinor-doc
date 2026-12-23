//! What the fuzz targets need that the program doesn't.

use crate::{Document, Result};

/// The two streams of a .doc, without the compound file around them.
pub fn doc(word: &[u8], table: &[u8]) -> Result<Document> {
    // The second one has what's in `Data` too
    crate::doc::read_streams(word, table, table)
}
