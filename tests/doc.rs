//! What's read of a .doc.

mod made;

use made::*;
use valinor_doc::{read, Refusal};

fn pages(doc: &Doc) -> Vec<String> {
    read(&doc.file()).unwrap().pages
}

#[test]
fn pieces_of_8_and_16_bits() {
    let mut doc = Doc::new("“Señaló” 10 €\rΔ 漢 😀 fin\rNúñez\r");
    let greek = doc.find("Δ 漢 😀");
    doc.wide.push(greek);
    assert_eq!(pages(&doc), ["“Señaló” 10 €\nΔ 漢 😀 fin\nNúñez"]);
}

#[test]
fn deleted_and_hidden_text_is_left_out() {
    let mut doc = Doc::new("El plazo es de tres cinco días oculto\rFin\r");
    let (deleted, hidden) = (doc.find("tres "), doc.find(" oculto"));
    doc.characters = vec![(deleted, DELETED.into()), (hidden, HIDDEN.into())];
    assert_eq!(pages(&doc), ["El plazo es de cinco días\nFin"]);
}

#[test]
fn fields_have_their_results() {
    let doc = Doc::new("véase \x13 REF \x13 X \x14interior\x15\x14foja 7\x15.\r");
    assert_eq!(pages(&doc), ["véase foja 7."]);
}

#[test]
fn characters_that_are_not_text() {
    let doc = Doc::new("a\tb\x0b12\x1e20\x1f24\x01\x08\x05\r");
    assert_eq!(pages(&doc), ["a\tb\n12-2024"]);
}

#[test]
fn characters_that_stand_for_something_else() {
    let mut doc = Doc::new("(a) <b> ( <c>\r");
    doc.characters = [8..9, 10..11, 12..13].map(|at| (at, SPECIAL.into())).into();
    assert_eq!(pages(&doc), ["(a) <b>  c"]);
}

#[test]
fn a_row_of_short_cells_is_a_line() {
    let mut doc = Doc::new("Partes\rActor\x07\x07Juana\x07\x07uno\rdos\x07tres\x07\x07Fin\r");
    let at = |text| doc.find(text).start;
    let (first, second, end) = (at("Actor"), at("uno"), at("Fin"));
    doc.paragraphs = vec![
        (first..second - 1, IN_TABLE.into()),
        (second - 1..second, ROW_END.into()),
        (second..end - 1, IN_TABLE.into()),
        (end - 1..end, ROW_END.into()),
    ];
    assert_eq!(pages(&doc), ["Partes\nActor\t\tJuana\nuno\ndos\ntres\nFin"]);
}

/// Rows whose properties are in the `Data` stream, as they don't fit elsewhere.
#[test]
fn a_row_can_have_its_properties_in_another_stream() {
    let rows = |properties: &[u8]| {
        let mut doc = Doc::new("Actor\x07Juana\x07\x07Reo\x07Luis\x07\x07Fin\r");
        doc.paragraphs = vec![
            (0..12, IN_TABLE.into()),
            (12..13, properties.into()),
            (13..22, IN_TABLE.into()),
            (22..23, properties.into()),
        ];
        doc.data = vec![9, 9, 6, 0];
        doc.data.extend(ROW_END);
        pages(&doc)
    };
    let lines = ["Actor\tJuana\nReo\tLuis\nFin"];
    assert_eq!(rows(&[0x46, 0x66, 2, 0, 0, 0]), lines);
    let with_own = [&IN_TABLE[..], &[0x6b, 0x64, 2, 0, 0, 0]].concat();
    assert_eq!(rows(&with_own), lines);
    // The text is there even if they aren't
    for place in [[3, 0, 0, 0], [0xff; 4]] {
        let nowhere = [&[0x46, 0x66][..], &place].concat();
        assert!(rows(&nowhere)[0].contains("Juana"));
    }
}

/// Properties that say that they're where they are.
#[test]
fn properties_in_another_stream_do_not_go_round() {
    let mut doc = Doc::new("uno\r");
    doc.paragraphs = vec![(0..4, vec![0x46, 0x66, 0, 0, 0, 0])];
    doc.data = vec![6, 0, 0x46, 0x66, 0, 0, 0, 0];
    assert_eq!(pages(&doc), ["uno"]);
}

#[test]
fn page_breaks_and_sections() {
    let mut doc = Doc::new("uno\r\x0cdos\x0ctres\x0ccuatro\rcinco\r");
    let at = |text| doc.find(text).start;
    let last = at("cinco");
    doc.sections = vec![(0, 2), (at("tres"), 0), (at("cuatro"), 2)];
    doc.paragraphs = vec![(last..last + 6, PAGE_BREAK_BEFORE.into())];
    assert_eq!(pages(&doc), ["uno", "dos\ntres", "cuatro", "cinco"]);
}

#[test]
fn notes_are_on_the_page_that_refers_to_them() {
    let mut doc = Doc::new("Artículo 14\x02\r\x0cArtículo 16\x02\r");
    doc.story(FOOTNOTES, "\x02 Constitución.\r\r");
    doc.story(COMMENTS, "¡Revisar!\r");
    doc.story(ENDNOTES, "\x02 Ídem.\r\r");
    doc.list(2, plc(&[11, 27], &[vec![1, 0]]));
    doc.list(3, plc(&[0, 16, 17], &[]));
    doc.list(46, plc(&[25, 27], &[vec![1, 0]]));
    doc.list(47, plc(&[0, 8, 9], &[]));
    assert_eq!(pages(&doc), ["Artículo 14\nConstitución.", "Artículo 16\nÍdem."]);
}

#[test]
fn headers_and_footers_come_once_where_their_section_starts() {
    let mut doc = Doc::new("uno\x0cdos\r");
    doc.sections = vec![(0, 2), (4, 2)];
    doc.story(HEADERS, "Expediente\r\rPágina 1\r\rAnexo\r\r");
    doc.story(HEADER_TEXT_BOXES, "DESPACHO\r\r");
    // Six that aren't headers, then a header and footer for odd pages, and
    // another header for the second section
    let places = [
        0, 0, 0, 0, 0, 0, 0, 0, 12, 12, 22, 22, 22, 22, 29, 29, 29, 29, 29, 29,
    ];
    doc.list(11, plc(&places, &[]));
    assert_eq!(pages(&doc), ["Expediente\nDESPACHO\nuno\nPágina 1", "Anexo\ndos"]);
}

/// The last place in the lists of notes and headers can be any number.
#[test]
fn a_last_place_that_means_nothing() {
    let mut doc = Doc::new("uno\x02 dos\x02\r");
    doc.sections = vec![(0, 2)];
    doc.story(FOOTNOTES, "pie\r\r");
    doc.story(HEADERS, "Expediente\r\r");
    doc.story(ENDNOTES, "final\r\r");
    doc.list(2, plc(&[3, 9], &[vec![1, 0]]));
    doc.list(3, plc(&[0, 4, 1], &[]));
    doc.list(11, plc(&[0, 0, 0, 0, 0, 0, 0, 0, 12, 12, 12, 12, 12, 3], &[]));
    doc.list(46, plc(&[8, 9], &[vec![1, 0]]));
    doc.list(47, plc(&[0, 6, 1], &[]));
    assert_eq!(pages(&doc), ["Expediente\nuno dos\npie\nfinal"]);
}

#[test]
fn a_damaged_list_loses_only_what_it_has() {
    for list in [2, 3, 11, 40, 46, 47, 56] {
        let mut doc = Doc::new("uno\x02\r");
        doc.sections = vec![(0, 2)];
        doc.list(list, [[9, 0, 0, 0], [1, 0, 0, 0]].concat().repeat(30));
        assert_eq!(pages(&doc), ["uno"], "{list}");
    }
}

#[test]
fn text_boxes_come_after_their_paragraph() {
    let mut doc = Doc::new("Con \x08firma\rFin\r");
    doc.story(TEXT_BOXES, "SELLO\r\rAPARTE\r\r");
    let shape = |id: u32, bytes: usize, at: usize| {
        let mut shape = vec![0; bytes];
        shape[at..at + 4].copy_from_slice(&id.to_le_bytes());
        shape
    };
    doc.list(40, plc(&[4, 14], &[shape(1025, 26, 0)]));
    doc.list(56, plc(&[0, 7, 15], &[shape(1025, 22, 14), shape(9, 22, 14)]));
    assert_eq!(pages(&doc), ["Con firma\nSELLO\nFin\nAPARTE"]);
}

/// A level of a list: its first number, format, and text.
fn level(start: u8, format: u8, text: &str) -> Vec<u8> {
    let mut level = vec![0; 28];
    (level[0], level[4]) = (start, format);
    level.extend((text.len() as u16).to_le_bytes());
    level.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    level
}

#[test]
fn paragraphs_have_the_numbers_of_their_lists() {
    let mut doc = Doc::new("a\rb\rc\rd\re\x0cf\rg\rh\r");
    doc.language = 0x080a;

    let mut lists = vec![1, 0];
    let mut list = vec![0; 28];
    list[0] = 77;
    lists.extend(list);
    let levels = [
        level(1, 7, "\0.-"),
        level(1, 5, "\x01."),
        level(1, 4, "\x01.\x02)"),
    ];
    lists.extend(levels.concat());
    lists.extend(level(1, 255, "").repeat(6));
    doc.list(73, lists);

    // Two uses of it, of which the second starts at 5
    let mut uses = vec![2, 0, 0, 0];
    for changes in [0, 1] {
        let mut one = vec![0; 16];
        (one[0], one[12]) = (77, changes);
        uses.extend(one);
    }
    uses.extend([0xff; 8]);
    uses.extend([5, 0, 0, 0, 0x10, 0, 0, 0]);
    doc.list(74, uses);

    // Its first style is in the list, at the second level
    let changes = [0x0a, 0x26, 1, 0x0b, 0x46, 1, 0];
    let mut style = vec![0, 0, 0xf1, 0xff, 0, 0, 0, 0, 0, 0];
    style.extend([1, 0, b'N', 0, 0, 0, 9, 0, 0, 0]);
    style.extend(changes);
    let mut styles = vec![4, 0, 1, 0, 10, 0, style.len() as u8, 0];
    styles.extend(style);
    doc.list(1, styles);

    let of = |list, level| vec![0x0a, 0x26, level, 0x0b, 0x46, list, 0];
    doc.paragraphs = vec![
        (0..2, of(1, 0)),
        (2..4, IN_TABLE.into()),
        (4..6, of(1, 2)),
        (6..8, of(1, 0)),
        (8..12, of(1, 1)),
        (12..14, of(2, 0)),
        (14..16, of(0, 0)),
    ];
    assert_eq!(
        pages(&doc),
        [
            "Primero.- a\n1º. b\n1º.a) c\nSegundo.- d\n1º. e",
            "f\nQuinto.- g\nh"
        ]
    );

    // Without its lists' levels it still has its text
    doc.list(73, vec![1, 0]);
    assert_eq!(pages(&doc), ["a\nb\nc\nd\ne", "f\ng\nh"]);
}

#[test]
fn it_says_if_they_are_the_pages_that_word_counted() {
    let is_paged = |count: u8| {
        let mut doc = Doc::new("uno\r\x0cdos\r");
        let mut properties = vec![0; 84];
        properties[46] = count;
        doc.list(31, properties);
        read(&doc.file()).unwrap().is_paged
    };
    assert!(is_paged(2));
    assert!(!is_paged(9));

    // Some programs say 1 whatever it has
    let is_one_page = |characters: usize| {
        let mut doc = Doc::new(&"mucho ".repeat(characters / 6));
        let mut properties = vec![0; 84];
        properties[46] = 1;
        doc.list(31, properties);
        read(&doc.file()).unwrap().is_paged
    };
    assert!(is_one_page(2_400));
    assert!(!is_one_page(3_600));
}

#[test]
fn why_it_is_refused() {
    let refusal = |file: &[u8]| read(file).unwrap_err();
    assert_eq!(refusal(&cfb(&[("Workbook", b"x")])), Refusal::NotWord);
    assert_eq!(refusal(&cfb(&[("EncryptedPackage", b"x")])), Refusal::Protected);
    // Word 95
    assert_eq!(refusal(&cfb(&[("WordDocument", b"\xdc\xa5\x68\0")])), Refusal::NotWord);

    let mut doc = Doc::new("uno\r");
    let whole = doc.file();
    assert_eq!(refusal(&whole[..1_000]), Refusal::Unreadable);
    doc.flags = 0x0100;
    assert_eq!(refusal(&doc.file()), Refusal::Protected);
}

#[test]
fn a_chain_that_goes_round_is_refused() {
    let mut file = Doc::new(&"mucho texto ".repeat(1_000)).file();
    // The table of what comes after each sector is the last one: every sector
    // comes after itself
    let table = file.len() - 512;
    for (number, next) in file[table..].as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *next = (number as u32).to_le_bytes();
    }
    assert_eq!(read(&file), Err(Refusal::Unreadable));
}

/// Pieces that all have the same megabyte would be hundreds of gigabytes.
#[test]
fn text_that_is_used_again_and_again_is_refused() {
    let doc = Doc::new(&"a".repeat(1_000_000));
    let (word, mut table) = doc.streams();
    let clx = table.len() - 21;
    table.truncate(clx);
    let count = 300_000;
    let piece = [0, 0, 0, 8, 0, 0x40, 0, 0];
    let places: Vec<usize> = (0..=count).map(|n| n * 2_000).collect();
    let pieces = plc(&places, &vec![piece.to_vec(); count]);
    table.push(2);
    table.extend((pieces.len() as u32).to_le_bytes());
    table.extend(pieces);
    let mut word = word;
    let length = (table.len() - clx) as u32;
    word[154 + 8 * 33 + 4..][..4].copy_from_slice(&length.to_le_bytes());
    let file = cfb(&[("1Table", &table), ("WordDocument", &word)]);
    assert_eq!(read(&file), Err(Refusal::Unreadable));
}

/// Damage anywhere may lose text, but never stops the program.
#[test]
fn damaged_files_never_panic() {
    let mut doc = Doc::new("uno\x07dos\x07\x07Fin\x02\r");
    doc.story(FOOTNOTES, "nota\r\r");
    doc.list(2, plc(&[11, 13], &[vec![1, 0]]));
    doc.list(3, plc(&[0, 5, 6], &[]));
    doc.paragraphs = vec![(0..8, IN_TABLE.into()), (8..9, ROW_END.into())];
    doc.characters = vec![(4..7, DELETED.into())];
    doc.sections = vec![(0, 2)];
    let whole = doc.file();
    for at in 0..whole.len() {
        for value in [0, 1, 0x7f, 0xff] {
            let mut file = whole.clone();
            file[at] = value;
            let _ = read(&file);
        }
    }
}
