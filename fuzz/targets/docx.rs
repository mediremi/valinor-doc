//! Reads any zip, or a zip of any parts, which are apart by a zero byte.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../tests/made/mod.rs"]
mod made;

const RELATIONS: &[u8] = b"<r><Relationship Id='f' Type='/footnotes' Target='f'/>\
    <Relationship Id='e' Type='/endnotes' Target='e'/>\
    <Relationship Id='h' Type='/header' Target='h'/>\
    <Relationship Id='n' Type='/numbering' Target='n'/>\
    <Relationship Id='s' Type='/styles' Target='s'/></r>";

fuzz_target!(|input: &[u8]| {
    if input.starts_with(b"PK") {
        let _ = valinor_doc::read(input);
        return;
    }
    let mut parts = input.split(|&byte| byte == 0);
    let mut files = vec![("word/_rels/document.xml.rels", RELATIONS)];
    for name in [
        "word/document.xml",
        "word/f",
        "word/e",
        "word/h",
        "docProps/app.xml",
        "word/n",
        "word/s",
    ] {
        files.push((name, parts.next().unwrap_or_default()));
    }
    let _ = valinor_doc::read(&made::zip(&files, false));
});
