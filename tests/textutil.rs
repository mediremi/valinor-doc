//! Files that macOS's `textutil` made (see tests/files/make).

use valinor_doc::{read, Document};

const FIRST: &str = "Demanda de prueba\n\
    El actor señaló “domicilio” en Coyoacán, y pidió 10 €.\n";
const LAST: &str = "uno\ndos\ntres\ncuatro\nSe tiene por no puesta — artículo 14.";
const SECOND: &str = "Segunda hoja\nenlace Ελλάδα 漢字";

#[test]
fn doc() {
    let Document { pages, is_paged } = read(include_bytes!("files/demanda.doc")).unwrap();
    assert_eq!(pages, [&format!("{FIRST}Actor\t\tJuana Núñez\n{LAST}"), SECOND]);
    assert!(!is_paged);
}

#[test]
fn docx() {
    let Document { pages, is_paged } = read(include_bytes!("files/demanda.docx")).unwrap();
    // It writes tables as paragraphs
    assert_eq!(pages, [&format!("{FIRST}Actor\n\nJuana Núñez\n{LAST}"), SECOND]);
    assert!(!is_paged);
}
