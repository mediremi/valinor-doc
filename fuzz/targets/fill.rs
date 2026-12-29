//! Fills a place of a .docx of any parts, which are apart by a zero byte. The first four
//! bytes say which.
#![no_main]

use libfuzzer_sys::fuzz_target;
use valinor_doc::{fill, fuzzing, template, Place};

#[path = "../../tests/made/mod.rs"]
mod made;

fuzz_target!(|input: &[u8]| {
    let _ = Place::read_all(input);
    let Some((&[paragraph, from, to, is_empty], parts)) = input.split_first_chunk() else {
        return;
    };
    let file = made::pack(&made::parts_of(parts));
    let (from, to) = (from.into(), to.into());
    let part = if is_empty & 2 == 0 {
        "word/document.xml"
    } else {
        "word/h.xml"
    };
    let Some(expected) = fuzzing::text(&file, part, paragraph.into(), from, to) else {
        return;
    };
    let place = Place {
        part: part.into(),
        paragraph: paragraph.into(),
        from,
        to,
        expected,
        is_empty: is_empty & 1 == 1,
        text: "Ñ<\n>\t😀".into(),
    };
    if let Ok(filled) = fill(&file, &[place]) {
        // It's still a document, if it was one, with the new text where the old one was
        if template(&file).is_ok() {
            template(&filled).unwrap();
        }
        assert!(fuzzing::has_text(&filled, part, "Ñ<\n>\t😀"));
    }
});
