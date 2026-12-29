//! What `fill` changes in a .docx, and what it doesn't.

mod made;

use made::{files, p, pack, parts_of, r, unzip, whole};
use valinor_doc::{fill, template, Place, Refusal};

const DOCUMENT: &str = "word/document.xml";

fn place(paragraph: u32, from: u32, expected: &str, text: &str) -> Place {
    Place {
        part: DOCUMENT.into(),
        paragraph,
        from,
        to: from + expected.encode_utf16().count() as u32,
        expected: expected.into(),
        is_empty: false,
        text: text.into(),
    }
}

fn empty(place: Place) -> Place {
    Place {
        is_empty: true,
        ..place
    }
}

/// The body of a document of a body, after filling places in it.
fn filled(body: &str, places: &[Place]) -> String {
    let files = unzip(&fill(&whole(body), places).unwrap());
    body_of(&files, DOCUMENT)
}

fn body_of(files: &[(String, Vec<u8>)], part: &str) -> String {
    let (_, content) = files.iter().find(|(name, _)| name == part).unwrap();
    let xml = std::str::from_utf8(content).unwrap();
    let (_, xml) = xml.split_once("<w:body>").unwrap();
    xml.strip_suffix("</w:body></w:document>")
        .unwrap()
        .to_owned()
}

fn refusal(body: &str, place: Place) -> Option<Refusal> {
    fill(&whole(body), &[place]).err()
}

fn t(text: &str) -> String {
    format!("<w:t xml:space=\"preserve\">{text}</w:t>")
}

#[test]
fn a_place_can_start_and_end_in_the_middle_of_a_run() {
    let body = "<w:p><w:r w:rsidR=\"1\"><w:rPr><w:b/></w:rPr><w:t>de Ju</w:t></w:r><w:proofErr/>\
        <w:r><w:t>an</w:t></w:r><w:r><w:t xml:space=\"preserve\"> Pérez,</w:t><w:tab/></w:r></w:p>";
    assert_eq!(
        filled(body, &[place(0, 3, "Juan Pérez", "Ana")]),
        format!(
            "<w:p><w:r w:rsidR=\"1\"><w:rPr><w:b/></w:rPr>{}</w:r>\
             <w:r><w:rPr><w:b/></w:rPr>{}</w:r><w:r w:rsidR=\"1\"><w:rPr><w:b/></w:rPr></w:r>\
             <w:proofErr/><w:r></w:r><w:r>{}<w:tab/></w:r></w:p>",
            t("de "),
            t("Ana"),
            t(",")
        )
    );
}

#[test]
fn a_run_can_have_several_places() {
    let body = p("a Uno b Dos😀");
    let places = [
        place(0, 8, "Dos", "2"),
        place(0, 2, "Uno", "1"),
        place(0, 11, "😀", "3"),
    ];
    let run = |text| format!("<w:r>{}</w:r>", t(text));
    let whole = run("a ") + &run("1") + &run(" b ") + &run("2") + "<w:r></w:r>" + &run("3");
    assert_eq!(filled(&body, &places), format!("<w:p>{whole}<w:r></w:r></w:p>"));
}

#[test]
fn an_empty_place_is_highlighted_and_a_filled_one_is_not() {
    let look = "<w:rFonts w:ascii=\"Arial\"/><w:sz w:val=\"24\"/><w:highlight w:val=\"green\"/>\
        <w:u w:val=\"single\"/><w:shd w:fill=\"FFFF00\"/><w:lang w:val=\"es-MX\"/>";
    let new = |body: &str, place| {
        let body = filled(body, &[place]);
        let (_, run) = body.split_once("</w:r><w:r><w:rPr>").unwrap();
        run.split_once("</w:rPr>").unwrap().0.to_owned()
    };
    let body = format!("<w:p>{}</w:p>", r(look, "____"));
    let place = place(0, 0, "____", "[Nombre]");
    assert_eq!(
        new(&body, place.clone()),
        "<w:rFonts w:ascii=\"Arial\"/><w:sz w:val=\"24\"/><w:u w:val=\"single\"/>\
         <w:lang w:val=\"es-MX\"/>"
    );
    assert_eq!(
        new(&body, empty(place.clone())),
        "<w:rFonts w:ascii=\"Arial\"/><w:sz w:val=\"24\"/><w:highlight w:val=\"yellow\"/>\
         <w:u w:val=\"single\"/><w:lang w:val=\"es-MX\"/>"
    );
    assert_eq!(new(&p("____"), empty(place.clone())), "<w:highlight w:val=\"yellow\"/>");
    // Word's newer properties are after all of the standard's
    let body = format!("<w:p>{}</w:p>", r("<w14:ligatures/>", "____"));
    assert_eq!(new(&body, empty(place)), "<w:highlight w:val=\"yellow\"/><w14:ligatures/>");
}

#[test]
fn texts_can_have_any_characters() {
    let body = filled(&p("x"), &[place(0, 0, "x", " a\t<&>\r\n\u{0}\u{ffff}é😀")]);
    let new = format!("{}<w:tab/>{}<w:br/>{}", t(" a"), t("&lt;&amp;&gt;"), t("é😀"));
    assert!(body.contains(&format!("<w:r>{new}</w:r>")), "{body}");
    let body = filled(&p("a&amp;b x"), &[place(0, 4, "x", "")]);
    assert_eq!(body, format!("<w:p><w:r>{}</w:r></w:p>", t("a&amp;b ")));
}

const NAME: &str = "Fulana Zutano";

/// Everything that could still have what was there.
#[test]
fn nothing_of_what_was_there_is_left() {
    let run = r("", NAME);
    let text = format!("<w:txbxContent><w:p>{run}</w:p></w:txbxContent>");
    let body = format!(
        "<w:p><w:hyperlink r:id=\"L1\">{}</w:hyperlink><w:hyperlink r:id=\"L2\"><w:r><w:t>b</w:t></w:r>\
         </w:hyperlink></w:p>\
         <w:sdt><w:sdtPr><w:alias w:val=\"{NAME}\"/><w:showingPlcHdr/><w:dataBinding w:xpath=\"x\"/></w:sdtPr>\
         <w:sdtContent><w:p>{}</w:p></w:sdtContent></w:sdt>\
         <w:p><w:smartTag><w:smartTagPr><w:attr w:val=\"{NAME}\"/></w:smartTagPr>{run}</w:smartTag></w:p>\
         <w:p><w:r><mc:AlternateContent><mc:Choice Requires=\"wps\"><w:drawing>{text}</w:drawing></mc:Choice>\
         <mc:Fallback><w:pict>{text}</w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>\
         <w:p><w:sdt><w:sdtPr><w15:dataBinding/><w:text/></w:sdtPr><w:sdtContent><w:r/></w:sdtContent></w:sdt></w:p>",
        r("<w:rStyle w:val=\"Link\"/><w:b/>", NAME),
        r("<w:rStyle w:val=\"PlaceholderText\"/>", NAME),
    );
    let mut files = files(&body, &[]);
    let replace = |files: &mut Vec<(String, Vec<u8>)>, name: &str, from: &str, to: &str| {
        let (_, content) = files.iter_mut().find(|(of, _)| of == name).unwrap();
        *content = String::from_utf8(content.clone())
            .unwrap()
            .replace(from, to)
            .into();
    };
    replace(
        &mut files,
        "word/_rels/document.xml.rels",
        "</Relationships>",
        &format!(
            "<Relationship Id=\"L1\" Type=\"x/hyperlink\" Target=\"mailto:{NAME}\" TargetMode=\"External\"/>\
             <Relationship Id=\"L2\" Type=\"x/hyperlink\" Target=\"http://b\" TargetMode=\"External\"/>\
             <Relationship Id=\"c\" Type=\"x/customXml\" Target=\"../customXml/item1.xml\"/>\
             <Relationship Id=\"p\" Type=\"x/people\" Target=\"people.xml\"/></Relationships>"
        ),
    );
    replace(
        &mut files,
        "_rels/.rels",
        "</Relationships>",
        "<Relationship Id=\"a\" Type=\"x/extended-properties\" Target=\"docProps/app.xml\"/>\
         <Relationship Id=\"b\" Type=\"x/metadata/core-properties\" Target=\"/otro/core.xml\"/>\
         <Relationship Id=\"t\" Type=\"x/thumbnail\" Target=\"docProps/thumbnail.jpeg\"/></Relationships>",
    );
    replace(
        &mut files,
        "[Content_Types].xml",
        "</Types>",
        "<Override PartName=\"/docProps/app.xml\" ContentType=\"a\"/>\
         <Override PartName=\"/word/people.xml\" ContentType=\"a\"/></Types>",
    );
    for name in [
        "docProps/app.xml",
        "otro/core.xml",
        "docProps/thumbnail.jpeg",
        "customXml/item1.xml",
        "customXml/_rels/item1.xml.rels",
        "word/people.xml",
    ] {
        files.push((name.into(), format!("<a b=\"{NAME}\"/>").into()));
    }

    let places = [
        place(0, 0, NAME, "uno"),
        place(1, 0, NAME, "dos"),
        place(2, 0, NAME, "tres"),
        place(4, 0, NAME, "cuatro"),
    ];
    let output = unzip(&fill(&pack(&files), &places).unwrap());
    let names: Vec<_> = output.iter().map(|(name, _)| name.as_str()).collect();
    let kept = [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/_rels/document.xml.rels",
        DOCUMENT,
    ];
    assert_eq!(names, kept);
    for (name, content) in &output {
        let content = std::str::from_utf8(content).unwrap();
        for word in [
            NAME,
            "Fulana",
            "docProps",
            "customXml",
            "people",
            "core",
            "dataBinding",
        ] {
            assert!(!content.contains(word), "{word} in {name}: {content}");
        }
    }
    let relations = std::str::from_utf8(&output[2].1).unwrap();
    assert!(relations.contains("\"L2\"") && !relations.contains("\"L1\""));

    let new = |look: &str, text| format!("<w:r></w:r><w:r>{look}{}</w:r><w:r></w:r>", t(text));
    let new = |look, text| new(look, text).replace("<w:r></w:r>", "<w:r><w:rPr></w:rPr></w:r>");
    let body = body_of(&output, DOCUMENT);
    assert!(body.contains("<w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">uno</w:t>"));
    assert!(body.contains("<w:hyperlink r:id=\"L2\">"));
    assert!(body.contains("<w:r><w:t xml:space=\"preserve\">dos</w:t></w:r>"));
    assert!(body.contains(&format!("<w:p>{}</w:p><w:p><w:r><mc:Alt", new("", "tres"))));
    assert!(body.contains("<mc:Fallback></mc:Fallback></mc:AlternateContent>"));
    assert!(body.ends_with(
        "<w:sdt><w:sdtPr><w:text/></w:sdtPr><w:sdtContent><w:r/></w:sdtContent></w:sdt></w:p>"
    ));
}

fn field(code: &str, result: &str) -> String {
    let mark = |kind| format!("<w:r><w:fldChar w:fldCharType=\"{kind}\"/></w:r>");
    let code = format!("<w:r><w:instrText>{code}</w:instrText></w:r>");
    mark("begin") + &code + &mark("separate") + result + &mark("end")
}

/// The paragraphs of a body, without the runs that have nothing left in them.
fn tidy(xml: &str) -> String {
    xml.replace("<w:rPr></w:rPr>", "")
        .replace("<w:r></w:r>", "")
}

#[test]
fn a_field_that_someone_filled_is_taken_off() {
    let link = "<w:rStyle w:val=\"Hyperlink\"/>";
    let of_link = r(link, "a fulana") + &field("PAGE", &r("", "1")) + &r(link, "@x");
    let body =
        format!("<w:p>{}{}</w:p>", field("HYPERLINK \"mailto:fulana\"", &of_link), r("", "z"));
    let run = |text| format!("<w:r>{}</w:r>", t(text));
    let page = tidy(&field("PAGE", &run("1")));
    let after = tidy(&filled(&body, &[place(0, 2, "fulana", "ana")]));
    let rest = tidy(&(r("", "@x") + &r("", "z")));
    assert_eq!(after, format!("<w:p>{}{}{page}{rest}</w:p>", run("a "), run("ana")));

    let form = "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"><w:ffData><w:default w:val=\"Fulana\"/>\
        </w:ffData></w:fldChar><w:instrText>FORMTEXT</w:instrText><w:fldChar w:fldCharType=\"separate\"/>\
        <w:t>Fulana</w:t><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>";
    assert_eq!(
        tidy(&filled(form, &[place(0, 0, "Fulana", "Ana")])),
        format!("<w:p>{}</w:p>", run("Ana"))
    );
    // One that isn't filled stays
    assert_eq!(filled(form, &[]), form);
    let simple = "<w:p><w:fldSimple w:instr=\"MERGEFIELD Nombre\"><w:fldData>x</w:fldData>\
        <w:r><w:t>Fulana</w:t></w:r></w:fldSimple></w:p>";
    assert_eq!(
        tidy(&filled(simple, &[place(0, 0, "Fulana", "Ana")])),
        format!("<w:p>{}</w:p>", run("Ana"))
    );
}

#[test]
fn fields_of_properties_are_their_text() {
    let body = format!(
        "<w:p>{}<w:fldSimple w:instr=\"AUTHOR\">{}</w:fldSimple></w:p>",
        field(&format!("DOCPROPERTY {}", "x"), &r("", "uno")),
        r("", "dos")
    );
    let run = |text| format!("<w:r>{}</w:r>", t(text));
    assert_eq!(tidy(&filled(&body, &[])), format!("<w:p>{}{}</w:p>", run("uno"), run("dos")));
}

#[test]
fn what_repeats_a_place_has_its_text_too() {
    let bookmark = format!(
        "<w:p><w:bookmarkStart w:id=\"1\" w:name=\"Parte\"/>{}<w:bookmarkEnd w:id=\"1\"/>{}</w:p>",
        r("", "la C. Fulana"),
        r("", ".")
    );
    let body = bookmark
        + &format!(
            "<w:p>{}{}</w:p>",
            r("", "a "),
            field("REF parte \\h", &r("<w:b/>", "la C. Fulana"))
        )
        + &format!("<w:p>{}</w:p>", field("REF Parte \\* Upper", &r("", "LA C. FULANA")))
        + "<w:sectPr><w:headerReference r:id=\"h\"/></w:sectPr>";
    let header = format!(
        "<w:p><w:fldSimple w:instr=\"REF Parte\">{}</w:fldSimple></w:p>",
        r("", "la C. Fulana")
    );
    let file = pack(&files(&body, &[("header", "h", header.as_bytes())]));
    let output = unzip(&fill(&file, &[place(0, 6, "Fulana", "Ana")]).unwrap());
    let body = body_of(&output, DOCUMENT);
    assert_eq!(body.matches(">Ana</w:t>").count(), 2);
    assert_eq!(body.matches("REF").count(), 2);
    assert!(!body.contains("Fulana") && body.contains("LA C. FULANA"));
    let (_, header) = output
        .iter()
        .find(|(name, _)| name == "word/h.xml")
        .unwrap();
    let header = std::str::from_utf8(header).unwrap();
    assert!(header.contains(">Ana</w:t>") && header.contains("REF") && !header.contains("Fulana"));
}

#[test]
fn what_repeats_some_of_a_place_has_its_text() {
    let start = |id: u32, name: &str| format!("<w:bookmarkStart w:id=\"{id}\" w:name=\"{name}\"/>");
    let end = |id: u32| format!("<w:bookmarkEnd w:id=\"{id}\"/>");
    let of = |name: &str, text: &str| {
        format!("<w:p>{}</w:p>", field(&format!("REF {name}"), &r("", text)))
    };
    // The place starts before one, ends after another, and has a third one in it
    let body = format!(
        "<w:p>{}{}{}{}{}{}{}</w:p>",
        r("", "Eva "),
        start(1, "a") + &start(3, "c"),
        r("", "Paz"),
        end(3),
        r("", " y otros"),
        end(1),
        r("", ".")
    );
    let body = body + &of("a", "Paz y otros") + &of("c", "Paz");
    let after = filled(&body, &[place(0, 0, "Eva Paz", "Ana")]);
    assert!(!after.contains("Paz") && !after.contains("REF"), "{after}");
    assert_eq!(after.matches(">Ana</w:t>").count(), 3);
    assert_eq!(after.matches("> y otros</w:t>").count(), 2);
    let after = filled(&body, &[place(0, 4, "Paz y otros.", "Ana")]);
    assert!(!after.contains("Paz") && after.matches("REF").count() == 2);
    assert_eq!(after.matches(">Ana</w:t>").count(), 3);

    // One can repeat what another does
    let chain = format!("<w:p>{}{}{}</w:p>", start(1, "a"), r("", "Eva"), end(1))
        + &format!("<w:p>{}{}{}</w:p>", start(2, "b"), field("REF a", &r("", "Eva")), end(2))
        + &of("b", "Eva");
    let after = filled(&chain, &[place(0, 0, "Eva", "Ana")]);
    assert_eq!((after.matches(">Ana</w:t>").count(), after.contains("Eva")), (3, false));
}

#[test]
fn what_repeats_a_place_can_be_on_two_pages() {
    let bookmark = format!(
        "<w:p>{}<w:bookmarkStart w:id=\"1\" w:name=\"a\"/>{}<w:bookmarkEnd w:id=\"1\"/>{}</w:p>",
        r("", "Eva"),
        r("", "Paz"),
        r("", "Sol")
    );
    let result = "<w:r><w:t>P</w:t><w:lastRenderedPageBreak/><w:t>az</w:t></w:r>";
    let body = bookmark + &format!("<w:p>{}</w:p>", field("REF a", result));
    let after = filled(&body, &[place(0, 3, "Paz", "Ana")]);
    assert_eq!(after.matches(">Ana</w:t>").count(), 2);
    assert!(!after.contains("Paz") && !after.contains(">P<") && !after.contains(">az<"));

    // What's right before the bookmark and right after it isn't in it
    let after = filled(&body, &[place(0, 0, "Eva", "Ana"), place(0, 6, "Sol", "Ana")]);
    assert_eq!(after.matches(">Ana</w:t>").count(), 2);
    assert!(after.contains(result) && after.contains("REF a"));
}

#[test]
fn all_the_fields_around_a_place_are_taken_off() {
    let run = |text| format!("<w:p><w:r>{}</w:r></w:p>", t(text));
    let place = [place(0, 0, "Eva", "Ana")];
    let nested = field("HYPERLINK \"x\"", &field("FORMTEXT", &r("", "Eva")));
    assert_eq!(tidy(&filled(&format!("<w:p>{nested}</w:p>"), &place)), run("Ana"));
    // With those in its code
    let inner = field("REF x", &r("", "no"));
    let code = format!("HYPERLINK </w:instrText></w:r>{inner}<w:r><w:instrText>");
    let body = format!("<w:p>{}</w:p>", field(&code, &r("", "Eva")));
    assert_eq!(tidy(&filled(&body, &place)), run("Ana"));
}

#[test]
fn a_link_stays_while_something_has_it() {
    let link = format!("<w:hyperlink r:id=\"L\">{}</w:hyperlink>", r("", "Eva"));
    let mut files = files(&format!("<w:p>{link}{link}</w:p>"), &[]);
    let (_, relations) = files
        .iter_mut()
        .find(|(name, _)| name.ends_with("document.xml.rels"))
        .unwrap();
    let of_link = "<Relationship Id=\"L\" Type=\"x/hyperlink\" Target=\"mailto:eva\" \
        TargetMode=\"External\"/></Relationships>";
    *relations = String::from_utf8(relations.clone())
        .unwrap()
        .replace("</Relationships>", of_link)
        .into();
    let has = |places: &[Place]| {
        let output = unzip(&fill(&pack(&files), places).unwrap());
        output
            .iter()
            .any(|(_, content)| String::from_utf8_lossy(content).contains("mailto:eva"))
    };
    let (first, second) = (place(0, 0, "Eva", "Ana"), place(0, 3, "Eva", "Ana"));
    assert!(has(std::slice::from_ref(&first)) && !has(&[first, second]));
}

#[test]
fn only_what_stood_for_a_text_to_come_loses_its_style() {
    let style = "<w:rStyle w:val=\"PlaceholderText\"/>";
    let of = |more: &str| {
        let body = format!(
            "<w:p><w:sdt><w:sdtPr>{more}</w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt></w:p>",
            r(style, "Clic aqui")
        );
        filled(&body, &[place(0, 5, "aqui", "Ana")])
            .matches(style)
            .count()
    };
    assert_eq!((of("<w:showingPlcHdr/>"), of("")), (0, 3));
}

#[test]
fn what_repeats_a_place_can_be_in_a_text_box() {
    let text =
        format!("<w:txbxContent><w:p>{}</w:p></w:txbxContent>", field("REF a", &r("", "Eva")));
    let body = format!(
        "<w:p><w:bookmarkStart w:id=\"1\" w:name=\"a\"/>{}<w:bookmarkEnd w:id=\"1\"/></w:p>\
         <w:p><w:r><mc:AlternateContent><mc:Choice><w:drawing>{text}</w:drawing></mc:Choice>\
         <mc:Fallback><w:pict>{text}</w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>",
        r("", "Eva")
    );
    let after = filled(&body, &[place(0, 0, "Eva", "Ana")]);
    assert_eq!(after.matches(">Ana</w:t>").count(), 2);
    assert!(!after.contains("Eva") && after.contains("<mc:Fallback></mc:Fallback>"));
}

#[test]
fn a_reference_that_is_not_as_its_bookmark_is_text() {
    // It's of two paragraphs
    let body = format!("<w:p><w:bookmarkStart w:id=\"1\" w:name=\"a\"/>{}</w:p>", r("", "Eva"))
        + &format!("<w:p>{}<w:bookmarkEnd w:id=\"1\"/></w:p>", r("", "Paz"))
        + &format!("<w:p>{}</w:p>", field("REF a", &r("", "Eva")))
        + &format!("<w:p>{}</w:p>", field("REF nada", &r("", "Eva")))
        + &format!("<w:p><w:fldSimple w:instr=\"REF a\">{}</w:fldSimple></w:p>", r("", "Eva"));
    let places = [0, 2, 4].map(|paragraph| place(paragraph, 0, "Eva", "Ana"));
    let after = filled(&body, &places);
    assert_eq!(after.matches(">Ana</w:t>").count(), 3);
    assert!(!after.contains("REF a") && after.contains("REF nada"));
}

#[test]
fn a_field_around_a_paragraph_without_text_is_taken_off() {
    let around = r("", "a") + "</w:p><w:p/><w:p>" + &r("", "b");
    let run = |text| format!("<w:p><w:r>{}</w:r></w:p>", t(text));
    let body = format!("<w:p>{}</w:p>", field("REF x", &around));
    let after = tidy(&filled(&body, &[place(1, 0, "", "Ana")]));
    assert_eq!(after, run("a") + &run("Ana") + &run("b"));

    // One that's all in it
    let form = "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"><w:ffData><w:textInput>\
        <w:default w:val=\"Eva\"/></w:textInput></w:ffData></w:fldChar></w:r><w:r><w:instrText>FORMTEXT\
        </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>\
        <w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>";
    assert_eq!(tidy(&filled(form, &[place(0, 0, "", "Ana")])), run("Ana"));
    let date = format!("<w:p>{}</w:p>", field("DATE", ""));
    assert_eq!(refusal(&date, place(0, 0, "", "Ana")), Some(Refusal::NotThere));
}

#[test]
fn a_protection_of_forms_goes_with_their_fields() {
    let has = |kind: &str, body: &str, places: &[Place]| {
        let settings =
            format!("<w:documentProtection w:edit=\"{kind}\" w:enforcement=\"1\"/><w:zoom/>");
        let file = pack(&files(body, &[("settings", "s", settings.as_bytes())]));
        let output = unzip(&fill(&file, places).unwrap());
        let (_, settings) = output
            .iter()
            .find(|(name, _)| name == "word/s.xml")
            .unwrap();
        String::from_utf8_lossy(settings).contains("documentProtection")
    };
    let form = format!("<w:p>{}</w:p>", field("FORMTEXT", &r("", "Eva")));
    let control = format!("<w:sdt><w:sdtContent>{}</w:sdtContent></w:sdt>", p("Eva"));
    let place = [place(0, 0, "Eva", "Ana")];
    let blank = [Place {
        expected: String::new(),
        to: 0,
        ..place[0].clone()
    }];
    let empty = format!("<w:p>{}</w:p>", field("FORMTEXT", ""));
    assert!(!has("forms", &empty, &blank));
    assert!(!has("forms", &form, &place) && !has("forms", &control, &place));
    assert!(has("forms", &form, &[]) && has("readOnly", &form, &place));
}

#[test]
fn a_property_in_the_code_of_a_field_stays_there() {
    let inner = field("DOCPROPERTY x", &r("", "1"));
    let body = format!(
        "<w:p>{}</w:p>",
        field(&format!("IF </w:instrText></w:r>{inner}<w:r><w:instrText> = 1"), &r("", "si"))
    );
    assert_eq!(filled(&body, &[]), body);
    let body = format!("<w:p>{}</w:p>", field("SAVEDATE", &r("", "hoy")));
    assert_eq!(tidy(&filled(&body, &[])), format!("<w:p><w:r>{}</w:r></w:p>", t("hoy")));
}

#[test]
fn a_paragraph_without_text_can_be_filled() {
    let mark = "<w:pPr><w:rPr><w:b/><w:highlight w:val=\"yellow\"/></w:rPr></w:pPr>";
    let run = |look: &str| format!("<w:r>{look}{}</w:r>", t("Ana"));
    let place = |paragraph| place(paragraph, 0, "", "Ana");
    let body = format!("<w:p/><w:p>{mark}</w:p><w:p w:rsidR=\"1\"/><w:p><w:r/></w:p>");
    assert_eq!(
        filled(&body, &[place(3), place(1), place(2)]),
        format!(
            "<w:p/><w:p>{mark}{}</w:p><w:p w:rsidR=\"1\">{}</w:p><w:p>{}<w:r/></w:p>",
            run("<w:rPr><w:b/></w:rPr>"),
            run(""),
            run("")
        )
    );
    assert_eq!(fill(&whole(&body), &[place(1), place(1)]), Err(Refusal::NotThere));
    let body = filled("<w:p/>", &[empty(place(0))]);
    assert_eq!(
        body,
        format!("<w:p>{}</w:p>", run("<w:rPr><w:highlight w:val=\"yellow\"/></w:rPr>"))
    );
}

#[test]
fn headers_that_no_page_shows_are_left_out() {
    let section = |of: &str, more: &str| {
        format!("<w:sectPr><w:headerReference w:type=\"{of}\" r:id=\"{of}\"/>{more}</w:sectPr>")
    };
    let end = |section| format!("<w:p><w:pPr>{section}</w:pPr></w:p>");
    let header = p("Fulana");
    let parts = ["first", "even", "default"].map(|id| ("header", id, header.as_bytes()));
    let kept = |body: &str, more: &[(&str, &str, &[u8])]| {
        let parts = [&parts[..], more].concat();
        let output = unzip(&fill(&pack(&files(body, &parts)), &[]).unwrap());
        let text = |name: &str| {
            let (_, content) = output.iter().find(|(of, _)| of == name).unwrap();
            String::from_utf8(content.clone()).unwrap()
        };
        let mut kept = Vec::new();
        for (_, id, _) in parts.iter().filter(|(kind, ..)| *kind == "header") {
            let name = format!("word/{id}.xml");
            let is_there = output.iter().any(|(of, _)| *of == name);
            assert_eq!(text("[Content_Types].xml").contains(&name), is_there);
            assert_eq!(
                text("word/_rels/document.xml.rels").contains(&format!("\"{id}\"")),
                is_there
            );
            assert_eq!(text(DOCUMENT).contains(&format!("r:id=\"{id}\"")), is_there);
            kept.extend(is_there.then(|| id.to_string()));
        }
        kept
    };
    let all = end(section("first", "")) + &end(section("even", "")) + &section("default", "");
    assert_eq!(kept(&all, &[]), ["default"]);
    // A later section has those of the ones before it
    let own_first = end(section("first", "")) + &section("default", "<w:titlePg/>");
    assert_eq!(kept(&own_first, &[]), ["first", "default"]);
    let even = [("settings", "s", &b"<w:evenAndOddHeaders/>"[..])];
    assert_eq!(kept(&all, &even), ["even", "default"]);

    let unused = Place {
        part: "word/first.xml".into(),
        ..place(0, 0, "Fulana", "Ana")
    };
    let file = pack(&files(&all, &parts));
    assert_eq!(fill(&file, &[unused]), Err(Refusal::NotThere));
}

#[test]
fn settings_and_drawings_do_not_say_who_it_was_for() {
    let settings =
        "<w:attachedTemplate r:id=\"t\"/><w:mailMerge><w:query w:val=\"Fulana\"/></w:mailMerge>\
        <w:zoom/><w:docVars><w:docVar w:name=\"a\" w:val=\"Fulana\"/></w:docVars>";
    let body = "<w:tbl><w:tblPr><w:tblCaption w:val=\"Fulana\"/><w:tblDescription w:val=\"Fulana\"/></w:tblPr></w:tbl>\
        <w:p><w:r><w:drawing><wp:inline><wp:docPr id=\"1\" name=\"Fulana\" descr=\"Fulana\"/>\
        <pic:cNvPr id=\"2\" name=\"Fulana.png\" title='a \"Fulana\"'></pic:cNvPr></wp:inline></w:drawing>\
        <w:pict><v:shape id='s\"s' alt=\"Fulana\" o:gfxdata=\"x\"><v:imagedata o:title=\"Fulana\"/>\
        <o:signatureline o:suggestedsigner=\"Fulana\"/></v:shape></w:pict></w:r></w:p>";
    let mut files = files(
        body,
        &[
            ("settings", "s", settings.as_bytes()),
            ("image", "a b.png", b"x"),
        ],
    );
    let of_settings = "<Relationships><Relationship Id=\"t\" Type=\"x/attachedTemplate\" \
        Target=\"file:///C:/Fulana/x.dotx\" TargetMode=\"External\"/>\
        <Relationship Id=\"m\" Type=\"x/mailMergeSource\" Target=\"file:///C:/Fulana/x.xlsx\" \
        TargetMode=\"External\"/><Relationship Id=\"d\" Type=\"x/recipientData\" Target=\"fulanos.xml\"/>\
        <Relationship Id=\"c\" Type=\"x/custom-properties\" Target=\"propias.xml\"/></Relationships>";
    for name in ["word/fulanos.xml", "word/propias.xml"] {
        files.push((name.into(), b"Fulana".to_vec()));
    }
    files.push(("word/_rels/s.xml.rels".into(), of_settings.into()));
    files.push(("word/perdida.xml".into(), b"Fulana".to_vec()));
    let (_, relations) = &mut files[2];
    *relations = String::from_utf8(relations.clone())
        .unwrap()
        .replace("=\"a b.png\"/", "=\"a%20b.png\"/")
        .into();

    let output = unzip(&fill(&pack(&files), &[]).unwrap());
    let names: Vec<_> = output.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.contains(&"word/a b.png") && !names.contains(&"word/perdida.xml"));
    for (name, content) in &output {
        let content = String::from_utf8(content.clone()).unwrap();
        assert!(!content.contains("Fulana") && !content.contains("gfxdata"), "{name}: {content}");
        assert!(name != "word/s.xml" || content.contains("><w:zoom/></w:settings>"));
    }
    let body = body_of(&output, DOCUMENT);
    assert!(body.contains(
        "<wp:docPr id=\"1\" name=\"Object\"/><pic:cNvPr id=\"2\" name=\"Object\"></pic:cNvPr>"
    ));
    assert!(body.contains("<v:shape id=\"s&quot;s\"><v:imagedata/><o:signatureline/></v:shape>"));
}

#[test]
fn prefixes_that_are_said_around_a_place_are_refused() {
    let own = "xmlns:x=\"x\"";
    for body in [
        format!("<w:p><w:r {own}><w:t>a</w:t></w:r></w:p>"),
        format!("<w:p><w:r><w:rPr {own}/><w:t>a</w:t></w:r></w:p>"),
        format!("<w:p><w:hyperlink {own}>{}</w:hyperlink></w:p>", r("", "a")),
        format!("<w:sdt><w:sdtContent {own}>{}</w:sdtContent></w:sdt>", p("a")),
    ] {
        assert_eq!(refusal(&body, place(0, 0, "a", "x")), Some(Refusal::NotPlain), "{body}");
        assert!(fill(&whole(&body), &[]).is_ok());
    }
    let body = format!("<w:p {own}>{}</w:p>", r("", "a"));
    assert_eq!(refusal(&body, place(0, 0, "a", "x")), None);
}

/// What Word would never write, but has to be said.
#[test]
fn a_place_that_would_be_lost_is_refused() {
    let twice = format!(
        "<w:sdt><w:sdtContent>{}</w:sdtContent><w:sdtContent>{}</w:sdtContent></w:sdt>",
        p("a"),
        p("b")
    );
    assert_eq!(refusal(&twice, place(1, 0, "b", "x")), Some(Refusal::NotThere));
    // These are one part, as names in a zip can be in any case
    let body =
        "<w:sectPr><w:headerReference r:id=\"h\"/><w:footerReference r:id=\"H\"/></w:sectPr>";
    let mut files = files(
        body,
        &[
            ("header", "h", p("Fulana").as_bytes()),
            ("footer", "H", b""),
        ],
    );
    files.retain(|(name, _)| name != "word/H.xml");
    let place = |part: &str| Place {
        part: part.into(),
        ..place(0, 0, "Fulana", "Ana")
    };
    let output = unzip(&fill(&pack(&files), &[place("word/h.xml")]).unwrap());
    let headers: Vec<_> = output
        .iter()
        .filter(|(name, _)| name == "word/h.xml")
        .collect();
    assert!(headers.len() == 1 && String::from_utf8_lossy(&headers[0].1).contains(">Ana<"));
    assert_eq!(fill(&pack(&files), &[place("word/H.xml")]), Err(Refusal::NotThere));
}

#[test]
fn a_place_in_what_is_left_out_is_refused() {
    // Some of what's in alternatives, which are written as one
    let body = "<w:p><w:r><mc:AlternateContent><mc:Choice><w:t>a</w:t><w:t>b</w:t></mc:Choice>\
        </mc:AlternateContent></w:r></w:p>";
    assert_eq!(refusal(body, place(0, 0, "a", "x")), Some(Refusal::NotThere));
    assert_eq!(refusal(body, place(0, 1, "b", "x")), Some(Refusal::NotThere));
    // An empty paragraph in a code, and in a result that Word works out
    for code in [
        "DATE </w:instrText></w:r></w:p><w:p/><w:p><w:r><w:instrText>",
        "DATE",
    ] {
        let result = r("", "a") + "</w:p><w:p/><w:p>";
        let body = format!("<w:p>{}</w:p><w:p/>", field(code, &result));
        assert_eq!(refusal(&body, place(1, 0, "", "x")), Some(Refusal::NotThere), "{code}");
        let last = body.matches("<w:p").count() as u32 - 1;
        assert_eq!(refusal(&body, place(last, 0, "", "x")), None);
    }
    let inside = format!("<w:dataBinding>{}</w:dataBinding>", p("a"));
    assert_eq!(refusal(&inside, place(0, 0, "a", "x")), Some(Refusal::NotThere));
}

/// What another program would have in its place isn't lost.
#[test]
fn filling_nothing_leaves_all_other_parts_as_they_were() {
    let seed = include_bytes!("../fuzz/seeds/template/all");
    let mut parts = parts_of(seed);
    parts.push(("docProps/app.xml".into(), b"<Properties/>".to_vec()));
    let output = unzip(&fill(&pack(&parts), &[]).unwrap());
    assert_eq!(output.len(), parts.len() - 1);
    for (name, content) in &output {
        let (_, before) = parts.iter().find(|(of, _)| of == name).unwrap();
        let mut before = before.clone();
        if name == DOCUMENT {
            let xml = String::from_utf8(before).unwrap();
            before = xml.replace("<w:dataBinding/>", "").into();
        }
        assert_eq!(*content, before, "{name}");
    }

    // The file itself is the same if there's nothing to leave out
    let plain = whole(&p("x"));
    assert_eq!(unzip(&fill(&plain, &[]).unwrap()), unzip(&plain));
}

#[test]
fn places_can_be_in_headers_notes_and_nested_tables() {
    let cell = |content: &str| format!("<w:tbl><w:tr><w:tc>{content}</w:tc></w:tr></w:tbl>");
    let body = cell(&(cell(&p("dentro")) + "<w:p/>"))
        + "<w:sectPr><w:headerReference w:type=\"default\" r:id=\"h\"/></w:sectPr>";
    let note = format!("<w:footnote w:id=\"2\">{}</w:footnote>", p("nota"));
    let header = p("membrete");
    let parts: [(&str, &str, &[u8]); 2] = [
        ("header", "h", header.as_bytes()),
        ("footnotes", "f", note.as_bytes()),
    ];
    let of = |part: &str, expected, text| Place {
        part: part.into(),
        ..place(0, 0, expected, text)
    };
    let places = [
        of("word/h.xml", "membrete", "H"),
        of("word/f.xml", "nota", "N"),
        of(DOCUMENT, "dentro", "D"),
    ];
    let output = unzip(&fill(&pack(&files(&body, &parts)), &places).unwrap());
    for (name, text) in [("word/h.xml", "H"), ("word/f.xml", "N"), (DOCUMENT, "D")] {
        let (_, content) = output.iter().find(|(of, _)| of == name).unwrap();
        assert!(std::str::from_utf8(content)
            .unwrap()
            .contains(&format!(">{text}</w:t>")));
    }
}

#[test]
fn a_place_that_is_not_there_is_refused() {
    let not_there = Some(Refusal::NotThere);
    let body = p("a 😀 b");
    assert_eq!(refusal(&body, place(0, 0, "a 😀 b", "x")), None);
    assert_eq!(refusal(&body, place(0, 1, "a", "x")), not_there);
    assert_eq!(refusal(&body, place(0, 5, "b ", "x")), not_there);
    assert_eq!(refusal(&body, place(1, 0, "a", "x")), not_there);
    assert_eq!(refusal(&body, place(0, 0, "", "x")), not_there);
    assert_eq!(refusal(&p(""), place(0, 1, "", "x")), not_there);
    let page = "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>";
    assert_eq!(refusal(page, place(0, 0, "", "x")), not_there);
    assert_eq!(refusal(&body, place(0, 90, "a", "x")), not_there);
    // In the middle of a character
    assert_eq!(refusal(&body, place(0, 3, "\u{fffd}", "x")), not_there);
    let elsewhere = Place {
        part: "word/styles.xml".into(),
        ..place(0, 0, "a", "x")
    };
    assert_eq!(refusal(&body, elsewhere), not_there);
    let backwards = Place {
        to: 0,
        ..place(0, 5, "b", "x")
    };
    assert_eq!(refusal(&body, backwards), not_there);
    let twice = [place(0, 0, "a ", "x"), place(0, 1, " ", "x")];
    assert_eq!(fill(&whole(&body), &twice).err(), not_there);

    // What Word works out, objects, page breaks and copies for older programs
    let field = format!("<w:p><w:fldSimple w:instr=\"DATE\">{}</w:fldSimple></w:p>", r("", "hoy"));
    assert_eq!(refusal(&field, place(0, 0, "hoy", "x")), not_there);
    let object = format!("<w:p>{}<w:r><w:drawing/></w:r></w:p>", r("", "a"));
    assert_eq!(refusal(&object, place(0, 0, "a\u{fffc}", "x")), not_there);
    let page = format!("<w:p>{}<w:r><w:br w:type=\"page\"/></w:r></w:p>", r("", "a"));
    assert_eq!(refusal(&page, place(0, 0, "a\n", "x")), not_there);
    let copy = format!(
        "<mc:AlternateContent><mc:Choice/><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
        p("a")
    );
    assert_eq!(refusal(&copy, place(0, 0, "a", "x")), not_there);
}

#[test]
fn it_refuses_what_template_does_and_what_is_too_much() {
    let changed = whole("<w:p><w:ins/></w:p>");
    assert_eq!(fill(&changed, &[]), Err(Refusal::HasChanges));
    let long = "x".repeat(1024 * 1024);
    assert_eq!(refusal(&p("a"), place(0, 0, "a", &long)), Some(Refusal::TooMuch));
    let file = whole(&p(&"a".repeat(10_001)));
    let places: Vec<_> = (0..10_001).map(|n| place(0, n, "a", "x")).collect();
    assert_eq!(fill(&file, &places).err(), Some(Refusal::TooMuch));
    assert!(fill(&file, &places[1..]).is_ok());
    // Each place has a copy of its run's properties
    let look = format!("<w:lang w:val=\"{}\"/>", "x".repeat(10_000));
    let file = whole(&format!("<w:p>{}</w:p>", r(&look, &"a".repeat(10_000))));
    assert_eq!(fill(&file, &places[..10_000]).err(), Some(Refusal::TooMuch));
}

/// Numbers that are always the same, so that what fails does again.
struct Random(u64);

impl Random {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most as u64) as usize
    }

    fn text(&mut self, most: usize) -> String {
        const CHARS: [&str; 8] = ["a", "ñ", " ", "😀", "漢", "&amp;", "&lt;", "."];
        (0..self.below(most + 1))
            .map(|_| CHARS[self.below(8)])
            .collect()
    }
}

/// Each run as one per character: how it looks, and the character in XML.
type Characters = Vec<(usize, String)>;

/// After filling, a document is as if it had been written with the new texts.
#[test]
fn only_the_places_change() {
    const LOOKS: [&str; 5] = [
        "",
        "<w:b/>",
        "<w:i/><w:highlight w:val=\"yellow\"/><w:u w:val=\"single\"/>",
        "<w:sz w:val=\"30\"/>",
        // What's written in one with a highlight has none
        "<w:i/><w:u w:val=\"single\"/>",
    ];
    let characters = |look: usize, text: &str| -> Characters {
        let mut all = Vec::new();
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            let end = if c == '&' {
                rest.find(';').unwrap() + 1
            } else {
                c.len_utf8()
            };
            all.push((look, rest[..end].to_owned()));
            rest = &rest[end..];
        }
        all
    };
    let plain = |xml: &str| xml.replace("&lt;", "<").replace("&amp;", "&");
    let units = |all: &Characters| {
        all.iter()
            .map(|(_, c)| plain(c).encode_utf16().count() as u32)
            .sum::<u32>()
    };
    let xml = |paragraphs: &[Vec<Characters>]| -> String {
        let run = |run: &Characters| -> String {
            let Some((look, _)) = run.first() else {
                return "<w:r/>".into();
            };
            r(LOOKS[*look], &run.iter().map(|(_, c)| c.as_str()).collect::<String>())
        };
        let paragraph = |runs: &Vec<Characters>| {
            format!("<w:p>{}</w:p>", runs.iter().map(run).collect::<String>())
        };
        paragraphs.iter().map(paragraph).collect()
    };

    let mut random = Random(0x5eed);
    for _ in 0..500 {
        let mut before = Vec::new();
        let mut after = Vec::new();
        let mut places = Vec::new();
        for paragraph in 0..random.below(4) as u32 {
            let runs: Vec<Characters> = (0..random.below(6))
                .map(|_| {
                    let look = random.below(4);
                    let text = random.text(5);
                    characters(look, &text)
                })
                .collect();
            let all = runs.concat();
            before.push(runs);
            // Runs of one character each, but those of what's written
            let mut new: Vec<Characters> = Vec::new();
            let mut at = 0;
            while at < all.len() {
                if random.below(4) > 0 {
                    new.push(vec![all[at].clone()]);
                    at += 1;
                    continue;
                }
                let end = at + 1 + random.below(all.len() - at);
                let text = random.text(6);
                let expected: String = all[at..end].iter().map(|(_, c)| plain(c)).collect();
                let from = units(&all[..at].to_vec());
                places.push(place(paragraph, from, &expected, &plain(&text)));
                let look = if all[at].0 == 2 { 4 } else { all[at].0 };
                new.push(characters(look, &text));
                at = end;
            }
            after.push(new);
        }
        let output = fill(&whole(&xml(&before)), &places).unwrap();
        let expected = template(&whole(&xml(&after))).unwrap();
        assert_eq!(template(&output).unwrap(), expected, "{before:?} {places:?}");
    }
}
