//! What's read of a .docx.

mod made;

use made::{docx, docx_with, p, zip};
use valinor_doc::{read, Refusal};

fn pages(file: &[u8]) -> Vec<String> {
    read(file).unwrap().pages
}

/// The text of a paragraph with this in it.
fn paragraph(content: &str) -> String {
    pages(&docx(&format!("<w:p>{content}</w:p>"))).join("|")
}

fn run(text: &str) -> String {
    format!("<w:r><w:t>{text}</w:t></w:r>")
}

#[test]
fn paragraphs_are_lines() {
    let body = p("Juicio de amparo") + "<w:p/><w:p/>" + &p("“Señaló” a Núñez &amp; hijos&#233;");
    assert_eq!(pages(&docx(&body)), ["Juicio de amparo\n\n“Señaló” a Núñez & hijosé"]);
}

#[test]
fn characters_that_are_elements() {
    let content = "<w:pPr><w:tabs><w:tab/></w:tabs></w:pPr><w:r><w:t>a</w:t><w:tab/><w:t>b</w:t>\
        <w:br/><w:t>12</w:t><w:noBreakHyphen/><w:t>20</w:t><w:softHyphen/><w:t>24</w:t>\
        <w:sym w:font=\"Wingdings\" w:char=\"F0FC\"/></w:r>";
    assert_eq!(paragraph(content), "a\tb\n12-2024");
}

#[test]
fn tracked_changes_are_accepted() {
    let content = run("El plazo es de ")
        + "<w:del><w:r><w:delText>tres</w:delText></w:r></w:del>"
        + &format!("<w:ins>{}</w:ins>", run("cinco"))
        + &format!("<w:moveFrom>{}</w:moveFrom>", run(" meses"))
        + &format!("<w:moveTo>{}</w:moveTo>", run(" días"));
    assert_eq!(paragraph(&content), "El plazo es de cinco días");
}

#[test]
fn a_paragraph_whose_end_was_deleted_goes_on() {
    let body = format!(
        "<w:p><w:pPr><w:rPr><w:del/></w:rPr></w:pPr>{}</w:p>{}",
        run("El juez "),
        p("resolvió")
    );
    assert_eq!(pages(&docx(&body)), ["El juez resolvió"]);
}

#[test]
fn hidden_text_is_left_out() {
    let content = "<w:r><w:rPr><w:vanish/></w:rPr><w:t>oculto</w:t></w:r>\
        <w:r><w:rPr><w:vanish w:val=\"0\"/></w:rPr><w:t>visto</w:t></w:r>";
    assert_eq!(paragraph(content), "visto");
}

#[test]
fn fields_have_their_results() {
    let mark = |kind| format!("<w:r><w:fldChar w:fldCharType=\"{kind}\"/></w:r>");
    let code = "<w:r><w:instrText>REF _x</w:instrText></w:r>";
    let inner = mark("begin") + code + &mark("separate") + &run("interior") + &mark("end");
    let outer = mark("begin") + code + &inner + &mark("separate") + &run("foja 7") + &mark("end");
    assert_eq!(paragraph(&(run("véase ") + &outer + &run("."))), "véase foja 7.");
    let simple = format!("<w:fldSimple w:instr=\"PAGE\">{}</w:fldSimple>", run("3"));
    assert_eq!(paragraph(&simple), "3");
}

#[test]
fn a_row_of_short_cells_is_a_line() {
    let cell = |text: &str| format!("<w:tc>{text}</w:tc>");
    let row = |cells: &[String]| format!("<w:tr>{}</w:tr>", cells.concat());
    let short = row(&[cell(&p("Actor")), cell("<w:p/>"), cell(&p("Juana Núñez"))]);
    let long = row(&[cell(&(p("uno") + &p("dos"))), cell(&p("tres"))]);
    let inner = format!("<w:tbl>{}</w:tbl>", row(&[cell(&p("x")), cell(&p("y"))]));
    let nested = row(&[cell(&inner)]);
    let body = p("Partes") + &format!("<w:tbl>{short}{long}{nested}</w:tbl>") + &p("Fin");
    assert_eq!(pages(&docx(&body)), ["Partes\nActor\t\tJuana Núñez\nuno\ndos\ntres\nx\ty\nFin"]);
}

#[test]
fn text_boxes_come_once_after_their_paragraph() {
    let text = format!("<w:txbxContent>{}</w:txbxContent>", p("SELLO"));
    let shape = format!(
        "<w:r><mc:AlternateContent><mc:Choice>{text}</mc:Choice><mc:Fallback>{text}</mc:Fallback>\
         </mc:AlternateContent></w:r>"
    );
    let body = format!("<w:p>{}{shape}{}</w:p>", run("Con "), run("firma")) + &p("Fin");
    assert_eq!(pages(&docx(&body)), ["Con firma\nSELLO\nFin"]);
}

/// The lines of paragraphs with these properties, in a document with these lists
/// and styles.
fn numbered(lists: &str, styles: &str, paragraphs: &[&str]) -> Vec<String> {
    let paragraph = |properties| format!("<w:p><w:pPr>{properties}</w:pPr>{}</w:p>", run("x"));
    let body: String = paragraphs.iter().map(paragraph).collect();
    let parts = [("numbering", "n", lists), ("styles", "s", styles)];
    let pages = pages(&docx_with(&body, &parts));
    pages[0].lines().map(String::from).collect()
}

fn in_list(list: u8, level: u8) -> String {
    format!("<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{list}\"/></w:numPr>")
}

fn level(level: u8, format: &str, text: &str, more: &str) -> String {
    format!(
        "<w:lvl w:ilvl=\"{level}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{format}\"/>{more}\
         <w:lvlText w:val=\"{text}\"/></w:lvl>"
    )
}

/// Clauses of three levels, and a style for the second.
fn clauses() -> String {
    "<w:abstractNum w:abstractNumId=\"7\">".to_owned()
        + &level(0, "ordinalText", "%1.-", "<w:rPr><w:caps/></w:rPr>")
        + &level(1, "decimal", "%2.", "<w:pStyle w:val=\"Inciso\"/>")
        + &level(2, "lowerLetter", "%2.%3)", "")
        + "</w:abstractNum>"
}

const SPANISH: &str = "<w:docDefaults><w:lang w:val=\"es-MX\"/></w:docDefaults>";

#[test]
fn paragraphs_have_the_numbers_of_their_lists() {
    let lists = clauses()
        + "<w:num w:numId=\"1\"><w:abstractNumId w:val=\"7\"/></w:num>\
           <w:num w:numId=\"2\"><w:abstractNumId w:val=\"7\"/><w:lvlOverride w:ilvl=\"0\">\
           <w:startOverride w:val=\"4\"/></w:lvlOverride></w:num>";
    let of = [
        (1, 0),
        (1, 1),
        (1, 2),
        (1, 2),
        (1, 0),
        (1, 1),
        (2, 0),
        (2, 0),
        (0, 0),
    ];
    let of = of.map(|(list, level)| in_list(list, level));
    let lines = numbered(&lists, SPANISH, &of.each_ref().map(String::as_str));
    let labels = [
        "PRIMERO.- x",
        "1. x",
        "1.a) x",
        "1.b) x",
        "SEGUNDO.- x",
        "1. x",
    ];
    assert_eq!(lines[..6], labels);
    assert_eq!(lines[6..], ["CUARTO.- x", "QUINTO.- x", "x"]);

    // The words of another language aren't known
    let lines = numbered(&lists, "", &[&in_list(1, 0), &in_list(1, 1)]);
    assert_eq!(lines, ["x", "1. x"]);
}

#[test]
fn a_style_can_have_a_number() {
    let lists = clauses() + "<w:num w:numId=\"1\"><w:abstractNumId w:val=\"7\"/></w:num>";
    let styles = SPANISH.to_owned()
        + "<w:style w:styleId=\"Inciso\"><w:numPr><w:numId w:val=\"1\"/></w:numPr></w:style>\
           <w:style w:styleId=\"Otro\"><w:basedOn w:val=\"Inciso\"/></w:style>\
           <w:style w:styleId=\"Sin\"><w:basedOn w:val=\"Inciso\"/>\
           <w:numPr><w:numId w:val=\"0\"/></w:numPr></w:style>\
           <w:style w:styleId=\"Rueda\"><w:basedOn w:val=\"Rueda\"/></w:style>";
    let of = ["Inciso", "Otro", "Sin", "Rueda"].map(|id| format!("<w:pStyle w:val=\"{id}\"/>"));
    let mut of: Vec<&str> = of.iter().map(String::as_str).collect();
    let direct = "<w:pStyle w:val=\"Inciso\"/><w:numPr><w:ilvl w:val=\"2\"/></w:numPr>";
    of.push(direct);
    assert_eq!(numbered(&lists, &styles, &of), ["1. x", "2. x", "x", "x", "2.a) x"]);
}

#[test]
fn a_number_goes_where_its_text_starts() {
    let lists = clauses() + "<w:num w:numId=\"1\"><w:abstractNumId w:val=\"7\"/></w:num>";
    let properties = in_list(1, 1);
    let paragraph = |before: &str, content: &str| {
        format!("<w:p><w:pPr>{before}{properties}</w:pPr>{content}</w:p>")
    };
    let hidden = "<w:rPr><w:vanish/></w:rPr>";
    let body = paragraph("", &run("uno"))
        + &paragraph("<w:rPr><w:del/></w:rPr>", &run("dos "))
        + &paragraph("", &run("y más"))
        + &paragraph(hidden, &format!("<w:r>{hidden}<w:t>oculto</w:t></w:r>"))
        + &paragraph("", &(LAID_OUT.to_owned() + &run("tres")))
        + &paragraph("<w:pageBreakBefore/>", &run("cuatro"))
        + &format!("<w:tr><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr>", paragraph("", ""), p("celda"));
    let file = docx_with(&body, &[("numbering", "n", &lists)]);
    assert_eq!(pages(&file), ["1. uno\n2. dos y más", "3. tres", "4. cuatro\n5.\tcelda"]);
}

#[test]
fn a_list_has_one_use_of_each_number() {
    let lists = clauses()
        + "<w:abstractNum w:abstractNumId=\"8\"/>"
        + "<w:num w:numId=\"1\"><w:abstractNumId w:val=\"7\"/></w:num>"
        + "<w:num w:numId=\"1\"><w:abstractNumId w:val=\"8\"/></w:num>";
    assert_eq!(numbered(&lists, SPANISH, &[&in_list(1, 1)]), ["1. x"]);
}

#[test]
fn a_style_with_too_long_a_name_is_none() {
    let lists = clauses() + "<w:num w:numId=\"1\"><w:abstractNumId w:val=\"7\"/></w:num>";
    let number = |length| {
        let name = "x".repeat(length);
        let style = format!(
            "<w:style w:styleId=\"{name}\"><w:numPr><w:ilvl w:val=\"1\"/>\
             <w:numId w:val=\"1\"/></w:numPr></w:style>"
        );
        numbered(&lists, &style, &[&format!("<w:pStyle w:val=\"{name}\"/>")])
    };
    assert_eq!(number(255), ["1. x"]);
    assert_eq!(number(256), ["x"]);
}

#[test]
fn ordinals_in_digits() {
    let lists = "<w:abstractNum w:abstractNumId=\"7\">".to_owned()
        + &level(0, "ordinal", "%1", "")
        + "</w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"7\"/></w:num>";
    let of = in_list(1, 0);
    assert_eq!(numbered(&lists, SPANISH, &[&of, &of]), ["1º x", "2º x"]);
}

#[test]
fn a_format_of_its_own_is_left_out() {
    let format = "<mc:Choice><w:numFmt w:val=\"custom\"/></mc:Choice>\
        <mc:Fallback><w:numFmt w:val=\"decimal\"/></mc:Fallback>";
    let lists = "<w:abstractNum w:abstractNumId=\"7\">".to_owned()
        + &level(0, "decimal", "%1.", format)
        + "</w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"7\"/></w:num>";
    assert_eq!(numbered(&lists, "", &[&in_list(1, 0)]), ["x"]);
}

const PAGE: &str = "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>";
const LAID_OUT: &str = "<w:r><w:lastRenderedPageBreak/></w:r>";

#[test]
fn notes_are_on_the_page_that_refers_to_them_once() {
    let reference = "<w:r><w:footnoteReference w:id=\"2\"/></w:r>";
    let end = "<w:r><w:endnoteReference w:id=\"2\"/></w:r>";
    let body = format!("<w:p>{}{reference}{reference}</w:p>", run("Artículo 14"))
        + PAGE
        + &format!("<w:p>{}{end}</w:p>", run("Artículo 16"));
    let note = |kind: &str, text: &str| format!("<w:{kind} w:id=\"2\">{}</w:{kind}>", p(text));
    let file = docx_with(
        &body,
        &[
            ("footnotes", "f", &note("footnote", "Constitución.")),
            ("endnotes", "e", &note("endnote", "Ídem.")),
            ("comments", "c", &note("comment", "¡Revisar!")),
        ],
    );
    assert_eq!(pages(&file), ["Artículo 14\nConstitución.", "Artículo 16\nÍdem."]);
}

#[test]
fn headers_and_footers_come_once_where_their_section_starts() {
    let has = "<w:headerReference w:type=\"default\" r:id=\"h1\"/>\
        <w:headerReference w:type=\"first\" r:id=\"h3\"/>\
        <w:footerReference w:type=\"default\" r:id=\"f1\"/>";
    let second = "<w:headerReference r:id=\"h2\"/><w:footerReference r:id=\"f1\"/>";
    let body = format!("<w:p><w:pPr><w:sectPr>{has}</w:sectPr></w:pPr>{}</w:p>", run("uno"))
        + &p("dos")
        + &format!("<w:sectPr>{second}</w:sectPr>");
    let file = docx_with(
        &body,
        &[
            ("header", "h1", &p("Expediente 12/2024")),
            ("header", "h2", &p("Anexo")),
            ("header", "h3", &p("Nunca se ve")),
            ("footer", "f1", &p("Página 1")),
        ],
    );
    assert_eq!(pages(&file), ["Expediente 12/2024\nuno\nPágina 1", "Anexo\ndos"]);
}

#[test]
fn a_break_that_word_marks_again_is_one() {
    let body = p("uno") + PAGE + &format!("<w:p>{LAID_OUT}{}</w:p>", run("dos"));
    let body = body + &format!("<w:p>{}{LAID_OUT}{}</w:p>", run("más "), run("tres"));
    assert_eq!(pages(&docx(&body)), ["uno", "dos\nmás", "tres"]);
}

#[test]
fn a_section_starts_a_page_if_its_kind_does() {
    let section = |kind: &str| format!("<w:sectPr><w:type w:val=\"{kind}\"/></w:sectPr>");
    let end = |text: &str, kind: &str| {
        format!("<w:p><w:pPr>{}</w:pPr>{}</w:p>", section(kind), run(text))
    };
    let body = end("uno", "nextPage")
        + &end("dos", "continuous")
        + &end("tres", "oddPage")
        + "<w:p><w:pPr><w:pageBreakBefore/></w:pPr><w:r><w:t>cuatro</w:t></w:r></w:p>"
        + &section("continuous");
    assert_eq!(pages(&docx(&body)), ["uno\ndos", "tres", "cuatro"]);
}

#[test]
fn it_says_if_they_are_the_pages_that_word_counted() {
    let with_count = |body: &str, count: &str| {
        let document = format!("<w:document>{body}</w:document>");
        let about = format!("<Properties><Pages>{count}</Pages></Properties>");
        let files: [(&str, &[u8]); 2] = [
            ("word/document.xml", document.as_bytes()),
            ("docProps/app.xml", about.as_bytes()),
        ];
        read(&zip(&files, true)).unwrap().is_paged
    };
    let body = p("uno") + PAGE + &p("dos");
    assert!(with_count(&body, "2"));
    assert!(!with_count(&body, "9"));
    assert!(!with_count(&body, "?"));
    assert!(!with_count(&p(&"mucho ".repeat(2_000)), "1"));
    assert!(!read(&docx(&p("uno"))).unwrap().is_paged);
}

#[test]
fn utf_16_and_other_places_and_prefixes() {
    let mut document = vec![0xff, 0xfe];
    let xml = "<n:document><n:p><n:r><n:t>Acción</n:t></n:r></n:p></n:document>";
    document.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    let relations = "<Relationships><Relationship Id='a' Type='x/officeDocument' \
        Target='/Otro/Cuerpo.xml'/></Relationships>";
    let files: [(&str, &[u8]); 2] = [
        ("_rels/.rels", relations.as_bytes()),
        ("otro\\cuerpo.xml", &document),
    ];
    assert_eq!(pages(&zip(&files, false)), ["Acción"]);
}

#[test]
fn why_it_is_refused() {
    let refusal = |file: &[u8]| read(file).unwrap_err();
    assert_eq!(refusal(b""), Refusal::NotWord);
    assert_eq!(refusal(b"%PDF-1.7"), Refusal::NotWord);
    assert_eq!(refusal(&zip(&[("a.txt", b"hola")], false)), Refusal::NotWord);
    let sheet = "<Relationships><Relationship Id='a' Type='x/officeDocument' \
        Target='xl/workbook.xml'/></Relationships>";
    let files: [(&str, &[u8]); 2] = [
        ("_rels/.rels", sheet.as_bytes()),
        ("xl/workbook.xml", b"<workbook/>"),
    ];
    assert_eq!(refusal(&zip(&files, false)), Refusal::NotWord);

    let whole = docx(&p("uno"));
    assert_eq!(refusal(&whole[..whole.len() - 30]), Refusal::Unreadable);
    let mut encrypted = whole;
    let entry = encrypted.windows(4).rposition(|w| w == b"PK\x01\x02");
    encrypted[entry.unwrap() + 8] |= 1;
    assert_eq!(refusal(&encrypted), Refusal::Protected);
}

/// None of these would be there in a document of Word's.
#[test]
fn hostile_xml_is_refused() {
    let refusal = |xml: &str| read(&zip(&[("word/document.xml", xml.as_bytes())], true));
    let laughs = "<!DOCTYPE d [<!ENTITY a \"ja\"><!ENTITY b \"&a;&a;\">]>\
        <w:document><w:p><w:r><w:t>&b;</w:t></w:r></w:p></w:document>";
    assert_eq!(refusal(laughs), Err(Refusal::Unreadable));
    assert_eq!(refusal("<w:document><w:t>&b;</w:t></w:document>"), Err(Refusal::Unreadable));
    assert_eq!(refusal("<w:document><w:p>"), Err(Refusal::Unreadable));
    assert_eq!(refusal("<w:document></w:p>"), Err(Refusal::Unreadable));
    let cells = "<w:tr><w:tc>".repeat(100) + &"</w:tc></w:tr>".repeat(100);
    let cells = format!("<w:document>{cells}</w:document>");
    assert_eq!(refusal(&cells), Err(Refusal::TooMuch));
    // It's only deep, which takes no stack
    let deep = "<w:x>".repeat(1_000_000) + &"</w:x>".repeat(1_000_000);
    assert!(refusal(&format!("<w:document>{deep}</w:document>")).is_ok());
}

#[test]
fn a_zip_bomb_is_too_much() {
    let bomb = vec![b' '; 200 * 1024 * 1024];
    let file = zip(&[("word/document.xml", &bomb)], true);
    assert!(file.len() < 1024 * 1024);
    assert_eq!(read(&file), Err(Refusal::TooMuch));
}
