//! What `template` says of a .docx. Its JSON is compared as text, so these are also
//! examples of it.

mod made;

use made::{cfb, files, p, pack, r, whole, zip, Doc};
use valinor_doc::{picture, template, Refusal};

/// A picture of one pixel.
const PNG: &[u8] =
    b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\
    \0\0\0\rIDATx\x9cc\xf8\xff\xff?\0\x05\xfe\x02\xfe\xa75\x81\x84\0\0\0\0IEND\xaeB`\x82";

/// What's between two texts of the JSON.
fn between(json: &str, start: &str, end: &str) -> String {
    let (_, json) = json.split_once(start).unwrap();
    json.split_once(end).unwrap().0.to_owned()
}

fn with(body: &str, parts: &[(&str, &str, &str)]) -> String {
    let parts: Vec<_> = parts
        .iter()
        .map(|&(a, b, c)| (a, b, c.as_bytes()))
        .collect();
    template(&pack(&files(body, &parts))).unwrap()
}

/// The blocks of a document of one section.
fn blocks(body: &str) -> String {
    body_of(&with(body, &[]))
}

fn body_of(json: &str) -> String {
    between(json, "\"body\":[", "]}],\"headers\":")
}

/// The runs of a paragraph with this in it.
fn runs(content: &str) -> String {
    let blocks = blocks(&format!("<w:p>{content}</w:p>"));
    let runs = blocks.strip_prefix("{\"at\":[0,0],").unwrap();
    runs.strip_prefix("\"runs\":[")
        .unwrap()
        .strip_suffix("]}")
        .unwrap()
        .to_owned()
}

fn field(code: &str, result: &str) -> String {
    let mark = |kind| format!("<w:r><w:fldChar w:fldCharType=\"{kind}\"/></w:r>");
    let code = format!("<w:r><w:instrText>{code}</w:instrText></w:r>");
    mark("begin") + &code + &mark("separate") + result + &mark("end")
}

#[test]
fn a_whole_document() {
    let json = template(&whole(&p("Contrato"))).unwrap();
    assert_eq!(
        json,
        "{\"parts\":[\"word/document.xml\"],\"pictures\":[],\"default\":{\"size\":10},\
         \"sections\":[{\"start\":\"page\",\"page\":[612,792],\"margins\":[72,72,72,72],\
         \"header_at\":36,\"footer_at\":36,\"header\":{},\"footer\":{},\"body\":[\
         {\"at\":[0,0],\"runs\":[{\"t\":\"Contrato\",\"from\":0}]}]}],\
         \"headers\":[],\"notes\":[],\"left_out\":[]}"
    );
}

#[test]
fn runs_that_look_the_same_are_one_and_places_are_in_utf_16() {
    let content = r("<w:b/>", "Ju") + "<w:proofErr/>" + &r("<w:b/>", "án 😀") + &r("", "x &amp; y");
    let content = content
        + "<w:r><w:tab/><w:t>a</w:t><w:br/><w:noBreakHyphen/><w:sym w:char=\"F0FC\"/></w:r>";
    assert_eq!(
        runs(&content),
        "{\"t\":\"Juán 😀\",\"from\":0,\"b\":true},{\"t\":\"x & y\\ta\\n\u{2011}\u{25a1}\",\"from\":7}"
    );
}

#[test]
fn spaces_at_the_ends_are_only_there_if_they_are_kept() {
    let content = "<w:r><w:t> a </w:t><w:t xml:space=\"preserve\"> b\n</w:t></w:r>";
    assert_eq!(runs(content), "{\"t\":\"a b \",\"from\":0}");
}

#[test]
fn results_of_fields_are_locked() {
    let content = r("", "a") + &field(" DATE ", &r("", "hoy")) + &r("", "b");
    let expected = "{\"t\":\"a\",\"from\":0},{\"t\":\"hoy\",\"from\":1,\"locked\":true},\
        {\"t\":\"b\",\"from\":4}";
    assert_eq!(runs(&content), expected);
    let simple = format!("<w:fldSimple w:instr=\"DATE\">{}</w:fldSimple>", r("", "hoy"));
    assert_eq!(runs(&(r("", "a") + &simple + &r("", "b"))), expected);

    // One can go over several paragraphs, and its code can have others
    let begin = field(&field("X", &r("", "no")), &r("", "uno"));
    let (begin, end) = begin.rsplit_once("<w:r>").unwrap();
    let body = format!("<w:p>{begin}</w:p>{}<w:p><w:r>{end}{}</w:p>", p("dos"), r("", "tres"));
    assert_eq!(
        blocks(&body),
        "{\"at\":[0,0],\"runs\":[{\"t\":\"uno\",\"from\":0,\"locked\":true}]},\
         {\"at\":[0,1],\"runs\":[{\"t\":\"dos\",\"from\":0,\"locked\":true}]},\
         {\"at\":[0,2],\"runs\":[{\"t\":\"tres\",\"from\":0}]}"
    );
}

#[test]
fn what_someone_wrote_in_a_field_is_text() {
    for code in [
        "HYPERLINK \"mailto:x\"",
        " FORMTEXT ",
        "MERGEFIELD Nombre",
        "title \\* Upper",
    ] {
        let content = r("", "a") + &field(code, &r("", "b")) + &r("", "c");
        assert_eq!(runs(&content), "{\"t\":\"abc\",\"from\":0}", "{code}");
    }
    let simple = format!("<w:fldSimple w:instr=\"AUTHOR\">{}</w:fldSimple>", r("", "a"));
    assert_eq!(runs(&simple), "{\"t\":\"a\",\"from\":0}");

    // Not if Word works out what it's in, as in a table of contents
    let link = field("HYPERLINK", &(r("", "a") + &field("PAGEREF x", &r("", "1"))));
    let locked = "{\"t\":\"a1\",\"from\":0,\"locked\":true}";
    assert_eq!(runs(&field("TOC", &link)), locked);
    let text = "{\"t\":\"a\",\"from\":0},{\"t\":\"1\",\"from\":1,\"locked\":true}";
    assert_eq!(runs(&link), text);
}

#[test]
fn fields_can_be_in_each_other_and_in_parts_of_their_own() {
    // A single element in one that's locked
    let inner = format!("<w:fldSimple w:instr=\"AUTHOR\">{}</w:fldSimple>", r("", "a"));
    let locked = "{\"t\":\"a\",\"from\":0,\"locked\":true}";
    assert_eq!(runs(&field("IF 1", &inner)), locked);
    // What's in a code isn't there, whatever it's in
    let inner = field("AUTHOR", &(r("", "no") + &inner));
    let code = format!("IF </w:instrText></w:r>{inner}<w:r><w:instrText>");
    assert_eq!(runs(&field(&code, &r("", "a"))), locked);

    // One that doesn't end in a note is only of that note
    let open = "<w:r><w:fldChar w:fldCharType=\"begin\"/><w:instrText>DATE</w:instrText>\
        <w:fldChar w:fldCharType=\"separate\"/><w:t>hoy</w:t></w:r>";
    let notes = format!("<w:footnote w:id=\"1\"><w:p>{open}</w:p></w:footnote>")
        + &format!("<w:footnote w:id=\"2\">{}</w:footnote>", p("texto"));
    let body =
        "<w:p><w:r><w:footnoteReference w:id=\"1\"/><w:footnoteReference w:id=\"2\"/></w:r></w:p>";
    let json = with(body, &[("footnotes", "f", &notes)]);
    assert!(json.contains("{\"t\":\"hoy\",\"from\":0,\"locked\":true}"));
    assert!(json.contains("{\"t\":\"texto\",\"from\":0}"));
}

#[test]
fn alternatives_are_read_once() {
    let content = "<w:r><mc:AlternateContent><mc:Choice><w:t>a</w:t></mc:Choice><mc:Choice>\
        <w:t>b</w:t></mc:Choice><mc:Fallback><w:t>c</w:t></mc:Fallback></mc:AlternateContent></w:r>";
    assert_eq!(runs(content), "{\"t\":\"a\",\"from\":0}");
    let around = "<mc:AlternateContent><mc:Choice><w:r><w:t>a</w:t></w:r></mc:Choice>\
        <mc:Fallback><w:r><w:t>c</w:t></w:r></mc:Fallback></mc:AlternateContent>";
    assert_eq!(runs(around), "{\"t\":\"a\",\"from\":0}");
}

#[test]
fn only_what_repeats_a_bookmark_as_it_is_is_locked() {
    let bookmark = |content: &str| {
        format!(
            "<w:p>{}<w:bookmarkStart w:id=\"1\" w:name=\"Uno\"/>{content}<w:bookmarkEnd w:id=\"1\"/></w:p>",
            r("", "la ")
        )
    };
    let is_locked = |body: &str, code: &str, result: &str| {
        let json = blocks(&(body.to_owned() + &format!("<w:p>{}</w:p>", field(code, result))));
        json.rsplit_once("\"at\"")
            .unwrap()
            .1
            .contains("\"locked\":true")
    };
    let one = bookmark(&r("", "Eva"));
    assert!(is_locked(&one, "REF uno \\h", &r("", "Eva")));
    assert!(is_locked(
        &one,
        "REF Uno",
        "<w:r><w:t>E</w:t><w:lastRenderedPageBreak/><w:t>va</w:t></w:r>"
    ));
    assert!(!is_locked(&one, "REF Uno \\* Upper", &r("", "EVA")));
    assert!(!is_locked(&one, "REF Dos", &r("", "Eva")));
    let two = bookmark(&(r("", "Eva") + "</w:p><w:p>" + &r("", "Paz")));
    assert!(!is_locked(&two, "REF Uno", &r("", "Eva")));
    // The end of one that has more in it
    let result = r("", "x") + &field("PAGE", &r("", "1")) + &r("", "Eva");
    let json = blocks(&(one.clone() + &format!("<w:p>{}</w:p>", field("REF Uno", &result))));
    assert!(json.ends_with("{\"t\":\"Eva\",\"from\":2}]}"), "{json}");
    // It's still in one that Word works out
    assert!(is_locked(&one, "IF 1", &field("REF Dos", &r("", "Eva"))));
}

#[test]
fn controls_of_forms_show_what_is_chosen() {
    let control = |code: &str, data: &str| {
        let begin = format!(
            "<w:r><w:fldChar w:fldCharType=\"begin\"><w:ffData>{data}</w:ffData></w:fldChar>"
        );
        begin
            + &format!(
                "<w:instrText> {code} </w:instrText><w:fldChar w:fldCharType=\"end\"/></w:r>"
            )
    };
    let list = |chosen: &str| {
        let entries = "<w:listEntry w:val=\"uno\"/><w:listEntry w:val=\"dos\"/>";
        control("FORMDROPDOWN", &format!("<w:ddList>{chosen}{entries}</w:ddList>"))
    };
    let shown = |content: &str| runs(&(content.to_owned() + &r("", "x")));
    let locked = |text: &str| {
        let from = text.chars().count();
        format!("{{\"t\":\"{text}\",\"from\":0,\"locked\":true}},{{\"t\":\"x\",\"from\":{from}}}")
    };
    assert_eq!(shown(&list("<w:result w:val=\"1\"/><w:default w:val=\"0\"/>")), locked("dos"));
    assert_eq!(shown(&list("<w:default w:val=\"1\"/>")), locked("dos"));
    assert_eq!(shown(&list("")), locked("uno"));
    assert_eq!(shown(&list("<w:result w:val=\"9\"/>")), locked("uno"));
    let tick = |state: &str| control("FORMCHECKBOX", &format!("<w:checkBox>{state}</w:checkBox>"));
    assert_eq!(shown(&tick("<w:default w:val=\"0\"/><w:checked/>")), locked("\u{2612}"));
    assert_eq!(shown(&tick("<w:default w:val=\"1\"/>")), locked("\u{2612}"));
    assert_eq!(
        shown(&tick("<w:default w:val=\"1\"/><w:checked w:val=\"0\"/>")),
        locked("\u{2610}")
    );
    assert_eq!(shown(&control("FORMDROPDOWN", "")), "{\"t\":\"x\",\"from\":0}");
}

#[test]
fn numbers_of_pages_say_what_they_are() {
    let content = field(" PAGE  \\* roman \\* MERGEFORMAT", &(r("", "i") + &r("<w:b/>", "v")))
        + &format!("<w:fldSimple w:instr=\"NUMPAGES\">{}</w:fldSimple>", r("", "9"))
        + "<w:r><w:fldChar w:fldCharType=\"begin\"/><w:instrText>SECTION</w:instrText>\
           <w:instrText>PAGES</w:instrText><w:fldChar w:fldCharType=\"end\"/></w:r>";
    assert_eq!(
        runs(&content),
        "{\"t\":\"iv\",\"from\":0,\"locked\":true,\"number\":\"page\",\"format\":\"lowerRoman\"},\
         {\"t\":\"9\",\"from\":2,\"locked\":true,\"number\":\"pages\"},\
         {\"t\":\"\",\"from\":3,\"locked\":true,\"number\":\"section_pages\"}"
    );
}

#[test]
fn what_links_and_controls_have_is_text() {
    let content = format!(
        "<w:hyperlink>{}</w:hyperlink><w:sdt><w:sdtPr><w:rPr><w:b/></w:rPr></w:sdtPr>\
         <w:sdtContent>{}</w:sdtContent></w:sdt><w:smartTag>{}</w:smartTag>",
        r("", "a"),
        r("", "b"),
        r("", "c")
    );
    assert_eq!(runs(&content), "{\"t\":\"abc\",\"from\":0}");
}

#[test]
fn breaks_say_where_they_are() {
    let content = "<w:r><w:lastRenderedPageBreak/><w:t>a</w:t><w:br w:type=\"page\"/>\
        <w:br w:type=\"column\"/><w:t>b</w:t></w:r>";
    assert_eq!(
        runs(content),
        "{\"break\":\"last_page\",\"from\":0},{\"t\":\"a\",\"from\":0},\
         {\"break\":\"page\",\"from\":1},{\"break\":\"column\",\"from\":2},\
         {\"t\":\"b\",\"from\":3}"
    );
}

#[test]
fn paragraphs_say_how_they_are_laid_out() {
    let body =
        "<w:p><w:pPr><w:keepNext/><w:keepLines/><w:pageBreakBefore/><w:widowControl w:val=\"0\"/>\
        <w:spacing w:before=\"120\" w:after=\"240\" w:line=\"360\" w:lineRule=\"auto\"/>\
        <w:ind w:left=\"720\" w:right=\"100\" w:hanging=\"360\"/><w:jc w:val=\"both\"/>\
        <w:rPr><w:sz w:val=\"28\"/></w:rPr></w:pPr></w:p>\
        <w:p><w:pPr><w:spacing w:line=\"250\" w:lineRule=\"exact\"/></w:pPr></w:p>\
        <w:p><w:pPr><w:spacing w:line=\"250\" w:lineRule=\"atLeast\"/></w:pPr></w:p>";
    assert_eq!(
        blocks(body),
        "{\"at\":[0,0],\"align\":\"justify\",\"indent\":[36,-18,5],\"space\":[6,12],\"line\":1.5,\
         \"page_before\":true,\"keep_next\":true,\"keep_lines\":true,\"widow_control\":false,\
         \"size\":14,\"runs\":[]},\
         {\"at\":[0,1],\"line_exactly\":12.5,\"runs\":[]},\
         {\"at\":[0,2],\"line_at_least\":12.5,\"runs\":[]}"
    );
}

#[test]
fn styles_say_what_a_paragraph_does_not() {
    let styles = "<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme=\"minorHAnsi\"/>\
        <w:sz w:val=\"22\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr>\
        <w:spacing w:after=\"160\"/></w:pPr></w:pPrDefault></w:docDefaults>\
        <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"N\"><w:pPr><w:jc w:val=\"both\"/>\
        </w:pPr></w:style>\
        <w:style w:type=\"paragraph\" w:styleId=\"L\"><w:basedOn w:val=\"N\"/><w:pPr>\
        <w:contextualSpacing/></w:pPr><w:rPr><w:b/><w:caps/></w:rPr></w:style>\
        <w:style w:type=\"character\" w:styleId=\"C\"><w:rPr><w:b w:val=\"0\"/><w:i/>\
        <w:rFonts w:ascii=\"Arial\"/></w:rPr></w:style>\
        <w:style w:type=\"paragraph\" w:styleId=\"O\"><w:basedOn w:val=\"O\"/></w:style>";
    let theme = "<a:fontScheme><a:majorFont><a:latin typeface=\"Aptos Display\"/></a:majorFont>\
        <a:minorFont><a:latin typeface=\"Aptos\"/></a:minorFont></a:fontScheme>";
    let of = |style, runs: &str| {
        format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{runs}</w:p>")
    };
    let runs = r("", "a") + &r("<w:rStyle w:val=\"C\"/><w:u w:val=\"single\"/>", "b");
    let body = of("L", &runs) + &of("L", "") + &p("x") + &of("O", "");
    let json = with(&body, &[("styles", "s", styles), ("theme", "t", theme)]);
    assert!(json.contains("\"default\":{\"font\":\"Aptos\",\"size\":11}"));
    assert_eq!(
        body_of(&json),
        "{\"at\":[0,0],\"align\":\"justify\",\"runs\":[\
         {\"t\":\"a\",\"from\":0,\"b\":true,\"caps\":true},\
         {\"t\":\"b\",\"from\":1,\"b\":true,\"i\":true,\"u\":true,\"caps\":true,\"font\":\"Arial\"}]},\
         {\"at\":[0,1],\"align\":\"justify\",\"space\":[0,8],\"runs\":[]},\
         {\"at\":[0,2],\"align\":\"justify\",\"space\":[0,8],\"runs\":[{\"t\":\"x\",\"from\":0}]},\
         {\"at\":[0,3],\"space\":[0,8],\"runs\":[]}"
    );
}

#[test]
fn text_and_paragraphs_can_each_have_spacing() {
    let styles = "<w:style w:type=\"paragraph\" w:styleId=\"T\"><w:pPr>\
        <w:spacing w:before=\"240\" w:after=\"60\" w:line=\"360\"/></w:pPr>\
        <w:rPr><w:spacing w:val=\"-10\"/><w:sz w:val=\"56\"/></w:rPr></w:style>";
    let body =
        "<w:p><w:pPr><w:pStyle w:val=\"T\"/><w:rPr><w:spacing w:val=\"5\"/></w:rPr></w:pPr></w:p>";
    assert_eq!(
        body_of(&with(body, &[("styles", "s", styles)])),
        "{\"at\":[0,0],\"space\":[12,3],\"line\":1.5,\"size\":28,\"runs\":[]}"
    );
}

#[test]
fn spaces_can_be_as_in_a_page_of_the_web() {
    let auto = |before: &str, after: &str| {
        format!(
            "<w:spacing w:before=\"100\" w:beforeAutospacing=\"{before}\" \
             w:after=\"100\" w:afterAutospacing=\"{after}\"/>"
        )
    };
    let styles = format!(
        "<w:style w:type=\"paragraph\" w:styleId=\"W\"><w:pPr>{}</w:pPr></w:style>",
        auto("1", "1")
    );
    let list = "<w:numPr><w:numId w:val=\"5\"/></w:numPr>";
    let of = |more: &str| format!("<w:p><w:pPr><w:pStyle w:val=\"W\"/>{more}</w:pPr></w:p>");
    let body = of("") + &of(&auto("0", "0")) + &of(list) + &of(list) + &of("");
    let spaces = |settings: &str| {
        let parts = [
            ("styles", "s", styles.as_str()),
            ("numbering", "n", LISTS),
            ("settings", "e", settings),
        ];
        let json = with(&body, &parts);
        let spaces = json
            .split("\"space\":")
            .skip(1)
            .map(|space| space.split_once(']').unwrap().0);
        (spaces.collect::<Vec<_>>().join(" "), json.contains("\"adds_spaces\":true"))
    };
    assert_eq!(spaces(""), ("[0,14 [5,5 [14,0 [0,14 [14,14".into(), false));
    let old = "<w:compat><w:doNotUseHTMLParagraphAutoSpacing/></w:compat>";
    assert_eq!(spaces(old), ("[5,10 [5,5 [5,0 [0,10 [5,10".into(), true));
}

#[test]
fn paragraphs_without_a_list_are_not_in_the_same_one() {
    let one = "<w:p><w:pPr><w:numPr><w:numId w:val=\"0\"/></w:numPr>\
        <w:spacing w:beforeAutospacing=\"1\" w:afterAutospacing=\"1\"/></w:pPr></w:p>";
    let json = blocks(&(p("x") + one + one));
    assert_eq!(json.matches("\"space\":[14,14]").count(), 2);
}

#[test]
fn automatic_spaces_are_not_at_the_edges_of_a_cell() {
    let auto =
        "<w:p><w:pPr><w:spacing w:beforeAutospacing=\"1\" w:afterAutospacing=\"1\"/></w:pPr></w:p>";
    let table =
        format!("<w:tbl><w:tr><w:tc>{auto}{auto}{auto}</w:tc><w:tc>{auto}</w:tc></w:tr></w:tbl>");
    let section = "<w:p><w:pPr><w:sectPr/></w:pPr></w:p>";
    let body = table + auto + section + auto;
    let spaces = |settings: &str| {
        let json = with(&body, &[("settings", "e", settings)]);
        let spaces = json
            .split("\"space\":")
            .skip(1)
            .map(|space| space.split_once(']').unwrap().0);
        spaces.collect::<Vec<_>>().join(" ")
    };
    // The one that's alone in a cell has none
    assert_eq!(spaces(""), "[0,14 [14,14 [14,0 [14,14 [14,14");
    let old = "<w:compat><w:doNotUseHTMLParagraphAutoSpacing/></w:compat>";
    assert_eq!(spaces(old), ["[5,10"; 6].join(" "));
}

#[test]
fn paragraphs_where_nothing_can_be_put_are_locked() {
    let is_locked = |content: &str| {
        let blocks = blocks(&format!("<w:p>{content}</w:p>"));
        let of = |n| blocks.contains(&format!("{{\"at\":[0,{n}],\"locked\":true,\"runs\":[]}}"));
        (of(0), of(1))
    };
    let around = r("", "a") + "</w:p><w:p/><w:p>" + &r("", "b");
    assert_eq!(is_locked(&field("DATE", &around)), (false, true));
    assert_eq!(is_locked(&field("FORMTEXT", &around)), (false, false));
    assert_eq!(is_locked(&field("DATE", "")), (true, false));
    assert_eq!(is_locked(&field("FORMTEXT", "")), (false, false));
    assert_eq!(is_locked(""), (false, false));
}

#[test]
fn text_has_its_colours() {
    let styles = "<w:style w:type=\"character\" w:styleId=\"C\"><w:rPr><w:color w:val=\"0563C1\"/>\
        <w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"FFFF00\"/></w:rPr></w:style>";
    let content = r("<w:rStyle w:val=\"C\"/>", "a")
        + &r("<w:rStyle w:val=\"C\"/><w:color w:val=\"auto\"/><w:shd w:fill=\"auto\"/>", "b")
        + &r("<w:rStyle w:val=\"C\"/><w:highlight w:val=\"green\"/>", "c")
        + &r("<w:highlight w:val=\"none\"/><w:color w:val=\"red;x\"/>", "d")
        + &r("<w:highlight w:val=\"url(x)\"/><w:shd w:fill=\"12345G\"/>", "e");
    let json = with(&format!("<w:p>{content}</w:p>"), &[("styles", "s", styles)]);
    assert_eq!(
        between(&json, "\"runs\":[", "]}]}]"),
        "{\"t\":\"a\",\"from\":0,\"color\":\"0563C1\",\"highlight\":\"FFFF00\"},{\"t\":\"b\",\"from\":1},\
         {\"t\":\"c\",\"from\":2,\"color\":\"0563C1\",\"highlight\":\"green\"},{\"t\":\"d\",\"from\":3},\
         {\"t\":\"e\",\"from\":4}"
    );
}

#[test]
fn paragraphs_can_have_borders() {
    let body = "<w:p><w:pPr><w:pBdr><w:top w:val=\"single\"/><w:bottom w:val=\"double\"/>\
        <w:left w:val=\"nil\"/></w:pBdr></w:pPr></w:p>";
    assert_eq!(blocks(body), "{\"at\":[0,0],\"borders\":[\"top\",\"bottom\"],\"runs\":[]}");
    let body = body.replace("w:left w:val=\"nil\"", "w:between w:val=\"single\"");
    assert!(blocks(&body).contains("\"borders\":[\"top\",\"bottom\",\"between\"]"));
}

#[test]
fn lengths_can_have_decimals() {
    let body =
        "<w:p><w:pPr><w:ind w:left=\"1700.7874\" w:firstLine=\"NaN\"/><w:jc w:val=\"right\"/>\
        <w:rPr><w:sz w:val=\"23.6\"/></w:rPr></w:pPr></w:p>\
        <w:p><w:pPr><w:ind w:right=\"40\" w:firstLine=\"200.2\"/></w:pPr></w:p>\
        <w:sectPr><w:pgSz w:w=\"12000.4\" w:h=\"1e99\"/><w:pgMar w:left=\"99.6\"/></w:sectPr>";
    let json = blocks(body);
    let first = "{\"at\":[0,0],\"align\":\"right\",\"indent\":[85.05,0,0],\"size\":12,\"runs\":[]}";
    let second = "{\"at\":[0,1],\"indent\":[0,10,2],\"runs\":[]}";
    assert_eq!(json, format!("{first},{second}"));
    let json = with(body, &[]);
    assert!(json.contains("\"page\":[600,1584],\"margins\":[72,72,72,5]"));
}

#[test]
fn what_two_styles_say_of_text_is_off() {
    let bold = "<w:rPr><w:b/><w:strike/></w:rPr>";
    let styles = |defaults: &str| {
        format!(
            "<w:docDefaults><w:rPrDefault>{defaults}</w:rPrDefault></w:docDefaults>\
             <w:style w:type=\"paragraph\" w:styleId=\"P\">{bold}</w:style>\
             <w:style w:type=\"character\" w:styleId=\"C\">{bold}</w:style>\
             <w:style w:type=\"character\" w:styleId=\"D\"><w:basedOn w:val=\"C\"/>{bold}</w:style>"
        )
    };
    let runs =
        r("<w:rStyle w:val=\"D\"/>", "a") + &r("<w:rStyle w:val=\"C\"/><w:b/>", "b") + &r("", "c");
    let body = format!("<w:p><w:pPr><w:pStyle w:val=\"P\"/></w:pPr>{runs}</w:p>")
        + &format!("<w:p>{}</w:p>", r("<w:rStyle w:val=\"D\"/>", "d"));
    let json = body_of(&with(&body, &[("styles", "s", &styles(""))]));
    let both = "\"b\":true,\"strike\":true}";
    assert!(json.contains("{\"t\":\"a\",\"from\":0},{\"t\":\"b\",\"from\":1,\"b\":true}"));
    assert!(json.contains(&format!("{{\"t\":\"c\",\"from\":2,{both}")));
    assert!(json.contains(&format!("{{\"t\":\"d\",\"from\":0,{both}")));
    // Unless all of the document has it
    let json = body_of(&with(&body, &[("styles", "s", &styles(bold))]));
    assert!(json.contains(&format!("{{\"t\":\"abc\",\"from\":0,{both}")));
}

#[test]
fn text_can_say_that_it_has_no_line() {
    let content = r("<w:u w:val=\"none\"/>", "a")
        + &r("<w:strike/><w:dstrike w:val=\"0\"/>", "b")
        + &r("<w:strike w:val=\"0\"/><w:dstrike/>", "c")
        + &r("<w:strike w:val=\"0\"/><w:dstrike w:val=\"0\"/>", "d");
    assert_eq!(
        runs(&content),
        "{\"t\":\"a\",\"from\":0},{\"t\":\"bc\",\"from\":1,\"strike\":true},{\"t\":\"d\",\"from\":3}"
    );
}

#[test]
fn a_first_page_can_say_that_it_is_like_the_others() {
    let body = "<w:sectPr><w:headerReference w:type=\"first\" r:id=\"h\"/><w:titlePg w:val=\"0\"/></w:sectPr>";
    let json = with(body, &[("header", "h", &p("x"))]);
    assert!(json.contains("\"header\":{}") && !json.contains("own_first"));
}

#[test]
fn headings_have_the_font_of_the_theme_for_them() {
    let theme = "<a:majorFont><a:latin typeface=\"Aptos Display\"/></a:majorFont>\
        <a:minorFont><a:latin typeface=\"Aptos\"/></a:minorFont>";
    let body =
        format!("<w:p>{}</w:p>", r("<w:rFonts w:asciiTheme=\"majorHAnsi\" w:ascii=\"X\"/>", "a"));
    assert!(with(&body, &[("theme", "t", theme)]).contains("\"font\":\"Aptos Display\""));
}

const LISTS: &str =
    "<w:abstractNum w:abstractNumId=\"1\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/>\
    <w:numFmt w:val=\"decimal\"/><w:suff w:val=\"space\"/><w:lvlText w:val=\"%1.\"/>\
    <w:lvlJc w:val=\"right\"/><w:pPr><w:ind w:left=\"360\" w:hanging=\"360\"/></w:pPr>\
    <w:rPr><w:b w:val=\"0\"/><w:u w:val=\"single\"/><w:rFonts w:ascii=\"Arial\"/></w:rPr></w:lvl>\
    <w:lvl w:ilvl=\"1\"><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"\u{f0b7}\"/>\
    <w:rPr><w:rFonts w:ascii=\"Symbol\"/></w:rPr></w:lvl></w:abstractNum>\
    <w:num w:numId=\"5\"><w:abstractNumId w:val=\"1\"/></w:num>";

#[test]
fn numbers_of_lists_have_looks_of_their_own() {
    let styles =
        "<w:style w:type=\"paragraph\" w:styleId=\"H\"><w:rPr><w:b/><w:caps/></w:rPr></w:style>";
    let of = |level| {
        format!(
            "<w:p><w:pPr><w:pStyle w:val=\"H\"/><w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"5\"/>\
             </w:numPr><w:rPr><w:i/><w:sz w:val=\"30\"/></w:rPr></w:pPr></w:p>"
        )
    };
    let header = of(0);
    let body = of(0) + &of(1) + "<w:sectPr><w:headerReference r:id=\"h\"/></w:sectPr>";
    let parts = [
        ("numbering", "n", LISTS),
        ("styles", "s", styles),
        ("header", "h", &header),
    ];
    let json = with(&body, &parts);
    assert!(json.contains(
        "\"number\":{\"t\":\"1.\",\"i\":true,\"u\":true,\"caps\":true,\"font\":\"Arial\",\"size\":15,\
         \"align\":\"right\",\"then\":\"space\"}"
    ));
    let bullet = "\"number\":{\"t\":\"•\",\"b\":true,\"i\":true,\"caps\":true,\"size\":15}";
    assert!(json.contains(bullet));
    // Whether those of headers go on with the body's isn't known
    assert_eq!(json.matches("\"number\"").count(), 2);
}

#[test]
fn a_list_comes_before_what_its_style_is_based_on() {
    let list = "<w:numPr><w:numId w:val=\"5\"/></w:numPr>";
    let indented = "<w:ind w:left=\"720\"/>";
    let style = |id: &str, of: &str, properties: &str| {
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:basedOn w:val=\"{of}\"/>\
             <w:pPr>{properties}</w:pPr></w:style>"
        )
    };
    let styles = style("I", "", indented)
        + &style("L", "I", list)
        + &style("B", "L", "")
        + &style("O", "I", &format!("{list}{indented}"))
        + &style("A", "L", indented);
    let of = |style: &str, more: &str| {
        let json = with(
            &format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{more}</w:pPr></w:p>"),
            &[("numbering", "n", LISTS), ("styles", "s", &styles)],
        );
        between(&json, "\"indent\":[", "]")
    };
    assert_eq!(of("L", ""), "18,-18,0");
    assert_eq!(of("B", ""), "18,-18,0");
    // Its own indent, or that of a style based on it, comes before
    assert_eq!(of("O", ""), "36,-18,0");
    assert_eq!(of("A", ""), "36,-18,0");
    // A list that the paragraph has itself comes before all of them
    assert_eq!(of("A", list), "18,-18,0");
    assert_eq!(of("I", list), "18,-18,0");
}

#[test]
fn parts_can_start_with_a_mark_of_their_encoding() {
    let styles = "<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme=\"minorHAnsi\"/>\
        <w:sz w:val=\"28\"/></w:rPr></w:rPrDefault></w:docDefaults>";
    let theme = "<a:minorFont><a:latin typeface=\"Aptos\"/></a:minorFont>";
    let parts = [
        ("styles", "s", styles.as_bytes()),
        ("theme", "t", theme.as_bytes()),
        ("settings", "e", b"<w:evenAndOddHeaders/>"),
    ];
    let mut files = files(&p("x"), &parts);
    for marks in ["", "\u{feff}", "\u{feff}"] {
        for (_, content) in files.iter_mut().filter(|(name, _)| name.ends_with(".xml")) {
            content.splice(0..0, marks.bytes());
        }
        let json = template(&pack(&files)).unwrap();
        assert!(json.contains("\"default\":{\"font\":\"Aptos\",\"size\":14}"), "{json}");
        assert!(json.contains("\"own_even\":true"));
    }
}

#[test]
fn paragraphs_of_lists_have_their_numbers_and_indents() {
    let lists = "<w:abstractNum w:abstractNumId=\"1\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/>\
        <w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"%1.\"/><w:pPr>\
        <w:ind w:left=\"720\" w:hanging=\"360\"/></w:pPr></w:lvl></w:abstractNum>\
        <w:num w:numId=\"5\"><w:abstractNumId w:val=\"1\"/></w:num>";
    let of = |more: &str| {
        format!("<w:p><w:pPr><w:numPr><w:numId w:val=\"5\"/></w:numPr>{more}</w:pPr></w:p>")
    };
    let body = of("") + &of("<w:ind w:left=\"0\"/>");
    assert_eq!(
        body_of(&with(&body, &[("numbering", "n", lists)])),
        "{\"at\":[0,0],\"indent\":[36,-18,0],\"number\":{\"t\":\"1.\"},\"runs\":[]},\
         {\"at\":[0,1],\"indent\":[0,-18,0],\"number\":{\"t\":\"2.\"},\"runs\":[]}"
    );
}

#[test]
fn sections_have_their_pages_and_headers() {
    let first = "<w:p><w:pPr><w:sectPr><w:headerReference w:type=\"default\" r:id=\"h1\"/>\
        <w:headerReference w:type=\"first\" r:id=\"h2\"/><w:headerReference w:type=\"even\" r:id=\"h3\"/>\
        <w:footerReference w:type=\"default\" r:id=\"f1\"/>\
        <w:pgSz w:w=\"15840\" w:h=\"12240\" w:orient=\"landscape\"/>\
        <w:pgMar w:top=\"1440\" w:right=\"720\" w:bottom=\"1000\" w:left=\"1440\" w:header=\"708\" \
        w:footer=\"0\" w:gutter=\"200\"/><w:pgNumType w:fmt=\"upperRoman\" w:start=\"0\"/>\
        <w:cols w:num=\"2\" w:space=\"720\"/><w:titlePg/></w:sectPr></w:pPr></w:p>";
    let body = first.to_owned()
        + &p("dos")
        + "<w:sectPr><w:headerReference w:type=\"default\" r:id=\"h3\"/>\
           <w:type w:val=\"continuous\"/></w:sectPr>";
    let parts = [
        ("header", "h1", p("Uno")),
        ("header", "h2", p("Primera")),
        ("header", "h3", p("Tres")),
        ("footer", "f1", p("Pie")),
    ];
    let mut parts: Vec<_> = parts.iter().map(|(a, b, c)| (*a, *b, c.as_str())).collect();
    let json = with(&body, &parts);
    assert_eq!(
        between(&json, "\"sections\":[", ",\"notes\":"),
        "{\"start\":\"page\",\"page\":[792,612],\"margins\":[72,36,50,82],\"header_at\":35.4,\
         \"footer_at\":0,\"columns\":[2,36],\"first_number\":0,\"number_format\":\"upperRoman\",\
         \"own_first\":true,\"header\":{\"default\":0,\"first\":1},\"footer\":{\"default\":2},\
         \"body\":[{\"at\":[0,0],\"runs\":[]}]},\
         {\"start\":\"continuous\",\"page\":[612,792],\"margins\":[72,72,72,72],\"header_at\":36,\
         \"footer_at\":36,\"header\":{\"default\":3},\"footer\":{\"default\":2},\
         \"body\":[{\"at\":[0,1],\"runs\":[{\"t\":\"dos\",\"from\":0}]}]}],\
         \"headers\":[[{\"at\":[1,0],\"runs\":[{\"t\":\"Uno\",\"from\":0}]}],\
         [{\"at\":[2,0],\"runs\":[{\"t\":\"Primera\",\"from\":0}]}],\
         [{\"at\":[4,0],\"runs\":[{\"t\":\"Pie\",\"from\":0}]}],\
         [{\"at\":[3,0],\"runs\":[{\"t\":\"Tres\",\"from\":0}]}]]"
    );
    assert_eq!(
        between(&json, "\"parts\":", ",\"pictures\""),
        "[\"word/document.xml\",\"word/h1.xml\",\"word/h2.xml\",\"word/h3.xml\",\"word/f1.xml\"]"
    );
    parts.push(("settings", "s", "<w:evenAndOddHeaders/>"));
    let json = with(&body, &parts);
    assert!(json.contains(
        "\"own_first\":true,\"own_even\":true,\"header\":{\"default\":0,\"first\":1,\"even\":2}"
    ));
    assert!(json.contains("\"own_even\":true,\"header\":{\"default\":2,\"even\":2}"));
}

#[test]
fn tables_have_cells_that_can_go_over_others() {
    let cell = |properties: &str, content: &str| {
        format!("<w:tc><w:tcPr>{properties}</w:tcPr>{content}</w:tc>")
    };
    let inner = format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", cell("", &p("x")));
    let body = format!(
        "<w:tbl><w:tblPr><w:tblBorders>{}</w:tblBorders></w:tblPr>\
         <w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"1000\"/><w:tblGridChange w:id=\"0\">\
         <w:tblGrid><w:gridCol w:w=\"1\"/></w:tblGrid></w:tblGridChange></w:tblGrid>\
         <w:tr><w:trPr><w:tblHeader/><w:cantSplit/><w:trHeight w:val=\"400\"/></w:trPr>{}</w:tr>\
         <w:tr>{}{}</w:tr><w:sdt><w:sdtContent><w:tr>{}{}</w:tr></w:sdtContent></w:sdt>\
         <w:tr><w:trPr><w:gridBefore w:val=\"1\"/></w:trPr>{}</w:tr></w:tbl>",
        ["top", "right", "bottom", "left", "insideH", "insideV"]
            .map(|side| format!("<w:{side} w:val=\"single\"/>"))
            .concat(),
        cell("<w:gridSpan w:val=\"2\"/>", "<w:p/>"),
        cell("<w:vMerge w:val=\"restart\"/>", &inner),
        cell("", "<w:p/>"),
        cell("<w:vMerge/>", "<w:p/>"),
        cell("", &p("y")),
        cell("", "<w:p/>"),
    );
    let one = |across, down, blocks: &str| {
        format!("{{\"across\":{across},\"down\":{down},\"blocks\":[{blocks}]}}")
    };
    let all_around = |across, down, blocks: &str| {
        let sides = "\"borders\":[\"top\",\"right\",\"bottom\",\"left\"],\"blocks\"";
        one(across, down, blocks).replacen("\"blocks\"", sides, 1)
    };
    let empty = |n| format!("{{\"at\":[0,{n}],\"runs\":[]}}");
    let text = |n, text| format!("{{\"at\":[0,{n}],\"runs\":[{{\"t\":\"{text}\",\"from\":0}}]}}");
    let inner = format!(
        "{{\"widths\":[],\"borders\":false,\"rows\":[{{\"cells\":[{}]}}]}}",
        one(1, 1, &text(1, "x"))
    );
    assert_eq!(
        blocks(&body),
        format!(
            "{{\"widths\":[100,50],\"borders\":false,\"rows\":[\
             {{\"height\":20,\"header\":true,\"whole\":true,\"cells\":[{}]}},\
             {{\"cells\":[{},{}]}},{{\"cells\":[{}]}},{{\"cells\":[{},{}]}}]}}",
            all_around(2, 1, &empty(0)),
            all_around(1, 2, &inner),
            all_around(1, 1, &empty(2)),
            all_around(1, 1, &text(4, "y")),
            one(1, 1, ""),
            all_around(1, 1, &empty(5)),
        )
    );
}

/// The sides with a border of each cell of a table.
fn sides(json: &str) -> Vec<String> {
    let cells = json.split("\"across\":").skip(1);
    let sides = cells.map(|cell| {
        let (own, _) = cell.split_once("\"blocks\"").unwrap();
        own.split('"')
            .filter(|side| ["top", "right", "bottom", "left"].contains(side))
            .collect()
    });
    sides.map(|sides: Vec<_>| sides.join(" ")).collect()
}

#[test]
fn cells_have_the_borders_that_they_or_their_table_say() {
    let line = |side: &str| format!("<w:{side} w:val=\"single\"/>");
    let cell = |borders: &str| {
        format!("<w:tc><w:tcPr><w:tcBorders>{borders}</w:tcBorders></w:tcPr>{}</w:tc>", p("x"))
    };
    // A line to sign on
    let row = cell("") + &cell(&line("top"));
    let json = blocks(&format!("<w:tbl><w:tr>{row}</w:tr></w:tbl>"));
    assert!(json.contains("\"borders\":false,\"rows\""));
    assert_eq!(sides(&json), ["", "top"]);

    // Those of the table are around it and between its cells
    let inside = "<w:left w:val=\"nil\"/>".to_owned() + &line("bottom");
    let table = |borders: &str| {
        let rows = format!("<w:tr>{}{}</w:tr>", cell(""), cell("")).repeat(2)
            + &format!(
                "<w:tr><w:tblPrEx><w:tblBorders>{}</w:tblBorders></w:tblPrEx>\
                 <w:trPr><w:gridBefore w:val=\"1\"/></w:trPr>{}</w:tr>",
                line("left"),
                cell(&inside.replace("left", "right"))
            );
        blocks(&format!(
            "<w:tbl><w:tblPr><w:tblBorders>{borders}</w:tblBorders></w:tblPr>{rows}</w:tbl>"
        ))
    };
    let outer = line("top") + &line("right") + &line("start") + "<w:bottom w:val=\"none\"/>";
    let of_outer = ["top left", "top right", "left", "right", "", "bottom left"];
    assert_eq!(sides(&table(&outer)), of_outer);
    let of_inner = [
        "right bottom",
        "bottom left",
        "top right bottom",
        "top bottom left",
        "",
        "top bottom left",
    ];
    assert_eq!(sides(&table(&(line("insideH") + &line("insideV")))), of_inner);

    let grid = ["top", "right", "bottom", "left", "insideH", "insideV"]
        .map(line)
        .concat();
    let json = blocks(&format!(
        "<w:tbl><w:tblPr><w:tblBorders>{grid}</w:tblBorders></w:tblPr><w:tr>{0}{0}</w:tr></w:tbl>",
        cell("")
    ));
    assert!(json.contains("\"borders\":true"));
    assert_eq!(sides(&json), ["", ""]);

    // A cell over several has the bottom of its last one
    let part = |kind: &str, borders: &str| {
        cell(borders).replace("<w:tcPr>", &format!("<w:tcPr><w:vMerge{kind}/>"))
    };
    let start = part(" w:val=\"restart\"", &(line("top") + &line("bottom")));
    let rows = [&start, &part("", ""), &start, &part("", &line("bottom"))];
    let rows: String = rows.map(|cell| format!("<w:tr>{cell}</w:tr>")).concat();
    let json = blocks(&format!("<w:tbl>{rows}</w:tbl>"));
    assert_eq!(sides(&json), ["top", "top bottom"]);
    assert_eq!(json.matches("\"down\":2").count(), 2);
}

#[test]
fn a_cell_without_a_merge_ends_the_one_above_it() {
    let cell = |merge: &str| format!("<w:tr><w:tc><w:tcPr>{merge}</w:tcPr></w:tc></w:tr>");
    let rows = cell("<w:vMerge w:val=\"restart\"/>") + &cell("") + &cell("<w:vMerge/>");
    let json = blocks(&format!("<w:tbl>{rows}</w:tbl>"));
    assert_eq!(json.matches("\"down\":1").count(), 3);
}

#[test]
fn styles_of_tables_have_text_and_borders() {
    let border = |side| format!("<w:tblBorders><w:{side} w:val=\"single\"/></w:tblBorders>");
    let styles = format!(
        "<w:style w:type=\"table\" w:default=\"1\" w:styleId=\"N\"><w:tblPr>{}</w:tblPr>\
         <w:rPr><w:i/></w:rPr></w:style><w:style w:type=\"table\" w:styleId=\"T\">\
         <w:basedOn w:val=\"N\"/><w:tblPr>{}</w:tblPr><w:pPr><w:jc w:val=\"center\"/></w:pPr></w:style>",
        border("top"),
        border("bottom")
    );
    let table = |style: &str| {
        format!("<w:tbl><w:tblPr>{style}</w:tblPr><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>", p("x"))
    };
    let of = |style: &str| body_of(&with(&table(style), &[("styles", "s", &styles)]));
    let by_default = of("");
    assert_eq!(sides(&by_default), ["top"]);
    assert!(by_default.contains("\"i\":true") && !by_default.contains("center"));
    let own = of("<w:tblStyle w:val=\"T\"/>");
    assert_eq!(sides(&own), ["top bottom"]);
    assert!(own.contains("\"i\":true") && own.contains("\"align\":\"center\""));
}

#[test]
fn notes_have_numbers_that_are_locked() {
    let body = format!(
        "<w:p>{}<w:r><w:footnoteReference w:id=\"7\"/></w:r><w:r><w:endnoteReference w:id=\"2\"/>\
         </w:r><w:r><w:footnoteReference w:customMarkFollows=\"1\" w:id=\"3\"/><w:t>*</w:t></w:r></w:p>",
        r("", "a")
    );
    let notes = "<w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p>\
        </w:footnote>"
        .to_owned()
        + &format!("<w:footnote w:id=\"7\">{}</w:footnote>", p("Nota"))
        + &format!("<w:footnote w:id=\"3\">{}</w:footnote>", p("Propia"));
    let last = format!("<w:endnote w:id=\"2\">{}</w:endnote>", p("Al final"));
    let json = with(&body, &[("footnotes", "f", &notes), ("endnotes", "e", &last)]);
    assert!(json.contains(
        "{\"t\":\"a\",\"from\":0},{\"t\":\"[1][i]\",\"from\":1,\"locked\":true},{\"t\":\"*\",\"from\":7}"
    ));
    assert_eq!(
        between(&json, "\"notes\":", ",\"left_out\""),
        "[{\"number\":\"[1]\",\"blocks\":[{\"at\":[1,1],\"runs\":[{\"t\":\"Nota\",\"from\":0}]}]},\
         {\"number\":\"[i]\",\"blocks\":[{\"at\":[2,0],\"runs\":[{\"t\":\"Al final\",\"from\":0}]}]},\
         {\"number\":\"*\",\"blocks\":[{\"at\":[1,2],\"runs\":[{\"t\":\"Propia\",\"from\":0}]}]}]"
    );
}

#[test]
fn the_own_mark_of_a_note_can_be_in_another_run() {
    let own =
        |id| format!("<w:r><w:footnoteReference w:customMarkFollows=\"1\" w:id=\"{id}\"/></w:r>");
    let body = format!("<w:p>{}{}</w:p><w:p>{}</w:p>", own(1), r("", "**"), own(2));
    let json = with(&body, &[]);
    assert!(json.contains("\"runs\":[{\"t\":\"**\",\"from\":0}]"));
    assert_eq!(
        between(&json, "\"notes\":", ",\"left_out\""),
        "[{\"number\":\"**\",\"blocks\":[]},{\"number\":\"\",\"blocks\":[]}]"
    );
}

const SIZE: &str = "<wp:extent cx=\"1270000\" cy=\"635000\"/>";

fn blip(id: &str) -> String {
    format!(
        "<a:graphic><a:graphicData><pic:pic><pic:blipFill><a:blip r:embed=\"{id}\"/>\
         <a:srcRect l=\"12500\" b=\"-5000\"/></pic:blipFill></pic:pic></a:graphicData></a:graphic>"
    )
}

#[test]
fn pictures_have_their_sizes_and_places() {
    let run = |content: &str| format!("<w:p><w:r>{content}</w:r></w:p>");
    let inline = format!(
        "<w:drawing><wp:inline>{SIZE}<wp:docPr descr=\"Un sello\"/>{}</wp:inline></w:drawing>",
        blip("uno.png")
    );
    let anchored = format!(
        "<w:drawing><wp:anchor behindDoc=\"1\"><wp:positionH relativeFrom=\"margin\">\
         <wp:align>center</wp:align></wp:positionH><mc:AlternateContent><mc:Choice>\
         <wp:positionV relativeFrom=\"page\"><wp14:pctPosVOffset>9</wp14:pctPosVOffset></wp:positionV>\
         </mc:Choice><mc:Fallback><wp:positionV relativeFrom=\"page\"><wp:posOffset>-127000</wp:posOffset>\
         </wp:positionV></mc:Fallback></mc:AlternateContent>{SIZE}<wp:wrapSquare/>{}</wp:anchor></w:drawing>",
        blip("dos.png").replace("l=\"12500\" b=\"-5000\"", "")
    );
    let old = "<w:pict><v:shapetype style=\"width:9pt\"/><v:shape alt=\"Escudo\" \
        style=\"position:absolute;margin-left:1in;margin-top:0;width:50pt;height:25.4mm;z-index:-1;\
        mso-position-horizontal-relative:page;mso-position-vertical:top\">\
        <v:imagedata r:id=\"uno.png\" cropleft=\"6554f\"/><w10:wrap type=\"topAndBottom\"/></v:shape></w:pict>";
    let linked = "<w:drawing><wp:inline><a:blip r:link=\"fuera\"/></wp:inline></w:drawing>";
    let body = run(&inline) + &run(&anchored) + &run(old) + &run(linked);
    let files = files(
        &body,
        &[
            ("image", "uno.png", PNG),
            ("image", "dos.png", b"\x01\0\0\0EMF"),
        ],
    );
    let file = pack(&files);
    let json = template(&file).unwrap();
    assert!(json.contains("\"pictures\":[\"png\",null]"));
    assert!(json.ends_with("\"left_out\":[\"picture\"]}"));
    let objects: Vec<_> = json.split("\"runs\":[").skip(1).collect();
    assert!(objects[0].starts_with(
        "{\"object\":\"picture\",\"from\":0,\"picture\":0,\"width\":100,\"height\":50,\
         \"alt\":\"Un sello\",\"crop\":[12.5,0,0,-5]}]}"
    ));
    let second = "{\"object\":\"picture\",\"from\":0,\"width\":100,\"height\":50,\"anchor\":{\
         \"x\":{\"from\":\"margin\",\"align\":\"center\"},\"y\":{\"from\":\"page\",\"offset\":-10},\"wrap\":\"square\",\"behind\":true}}]}";
    assert!(objects[1].starts_with(second), "{}", objects[1]);
    assert!(objects[2].starts_with(
        "{\"object\":\"picture\",\"from\":0,\"picture\":0,\"width\":50,\"height\":72,\
         \"alt\":\"Escudo\",\"crop\":[10,0,0,0],\"anchor\":{\"x\":{\"from\":\"page\",\"offset\":72},\
         \"y\":{\"from\":\"paragraph\",\"align\":\"top\"},\"wrap\":\"top_bottom\",\"behind\":true}}]}"
    ));
    assert!(objects[3].starts_with("{\"object\":\"picture\",\"from\":0}]}"));

    assert_eq!(picture(&file, 0).unwrap(), PNG);
    assert_eq!(picture(&file, 1), Err(Refusal::NotShown));
    assert_eq!(picture(&file, 2), Err(Refusal::NotThere));
}

#[test]
fn a_picture_that_is_too_big_is_not_shown() {
    let mut large = PNG.to_vec();
    large.resize(10 * 1024 * 1024 + 1, 0);
    let file = pack(&files(&p("x"), &[("image", "uno.png", &large)]));
    assert!(template(&file).unwrap().contains("\"pictures\":[null]"));
    assert_eq!(picture(&file, 0), Err(Refusal::NotShown));
}

#[test]
fn text_boxes_are_in_their_shapes_once() {
    let text = format!("<w:txbxContent>{}</w:txbxContent>", p("Sello"));
    let shape = format!(
        "<w:p>{}<w:r><mc:AlternateContent><mc:Choice Requires=\"wps\"><w:drawing><wp:inline>{SIZE}\
         <wps:wsp><wps:txbx>{text}</wps:txbx></wps:wsp></wp:inline></w:drawing></mc:Choice>\
         <mc:Fallback><w:pict><v:shape><v:textbox>{text}</v:textbox></v:shape></w:pict></mc:Fallback>\
         </mc:AlternateContent></w:r>{}</w:p>",
        r("", "a"),
        r("", "b")
    );
    assert_eq!(
        blocks(&(shape + &p("fin"))),
        "{\"at\":[0,0],\"runs\":[{\"t\":\"a\",\"from\":0},{\"object\":\"shape\",\"from\":1,\
         \"width\":100,\"height\":50,\"blocks\":[{\"at\":[0,1],\"runs\":[{\"t\":\"Sello\",\"from\":0}]}]},\
         {\"t\":\"b\",\"from\":2}]},{\"at\":[0,3],\"runs\":[{\"t\":\"fin\",\"from\":0}]}"
    );
}

#[test]
fn a_text_box_with_a_picture_is_a_shape() {
    let picture = format!(
        "<w:p><w:r><w:drawing><wp:inline>{SIZE}{}</wp:inline></w:drawing></w:r></w:p>",
        blip("uno.png")
    );
    let content = format!(
        "<w:r><w:drawing><wp:inline>{SIZE}<wps:txbx><w:txbxContent>{picture}</w:txbxContent></wps:txbx>\
         </wp:inline></w:drawing></w:r>"
    );
    let file = files(&format!("<w:p>{content}</w:p>"), &[("image", "uno.png", PNG)]);
    let json = template(&pack(&file)).unwrap();
    assert!(json.contains(
        "{\"object\":\"shape\",\"from\":0,\"width\":100,\"height\":50,\"blocks\":[{\"at\":[0,1],\"runs\":[\
         {\"object\":\"picture\",\"from\":0,\"picture\":0,"
    ));
}

#[test]
fn a_horizontal_line_across_the_column_has_no_width() {
    let line = |style: &str| {
        runs(&format!("<w:r><w:pict><v:rect style=\"{style}\" o:hr=\"t\"/></w:pict></w:r>"))
    };
    let shape = "{\"object\":\"shape\",\"from\":0,";
    assert_eq!(line("width:0;height:1.5pt"), format!("{shape}\"height\":1.5}}"));
    assert_eq!(line("width:9pt;height:1.5pt"), format!("{shape}\"width\":9,\"height\":1.5}}"));
}

#[test]
fn equations_and_charts_are_objects() {
    let chart =
        format!("<w:r><w:drawing><wp:inline>{SIZE}<c:chart/></wp:inline></w:drawing></w:r>");
    let content = format!("<m:oMath><m:r><m:t>x</m:t></m:r></m:oMath>{chart}");
    assert_eq!(
        runs(&content),
        "{\"object\":\"equation\",\"from\":0},\
         {\"object\":\"chart\",\"from\":1,\"width\":100,\"height\":50}"
    );
}

#[test]
fn a_size_that_is_not_a_number_is_nothing() {
    let size = SIZE.replace("1270000", "NaN").replace("635000", "inf");
    let old = "<w:pict><v:shape style=\"width:nanpt;height:1e999pt\">\
        <v:imagedata cropleft=\"nanf\" croptop=\"inf\"/></v:shape></w:pict>";
    let content = format!("<w:r><w:drawing><wp:anchor>{size}</wp:anchor></w:drawing>{old}</w:r>");
    let runs = runs(&content).to_lowercase();
    assert!(!runs.contains("nan") && !runs.contains("inf"), "{runs}");
}

#[test]
fn drawings_have_paragraphs_of_another_kind() {
    let canvas = "<w:p><w:r><w:drawing><a:p><a:r><a:t>no</a:t></a:r></a:p></w:drawing></w:r></w:p>";
    assert!(blocks(&(canvas.to_owned() + &p("b"))).contains("{\"at\":[0,1]"));
}

#[test]
fn changes_and_comments_are_refused() {
    let refusal = |body: &str| template(&whole(body)).err();
    for change in [
        "<w:ins><w:r/></w:ins>",
        "<w:del><w:r><w:delText>x</w:delText></w:r></w:del>",
        "<w:moveTo/>",
        "<w:r><w:rPr><w:rPrChange/></w:rPr></w:r>",
        "<w:pPr><w:rPr><w:ins/></w:rPr></w:pPr>",
        "<w:commentRangeStart w:id=\"1\"/>",
    ] {
        assert_eq!(refusal(&format!("<w:p>{change}</w:p>")), Some(Refusal::HasChanges), "{change}");
    }
    let mut parts = [("comments", "c", &b"<w:comment w:id=\"1\"/>"[..])];
    assert_eq!(template(&pack(&files("", &parts))), Err(Refusal::HasChanges));
    parts[0].2 = b"";
    assert!(template(&pack(&files("", &parts))).is_ok());
    let header = [("header", "h", &b"<w:p><w:del/></w:p>"[..])];
    assert_eq!(template(&pack(&files("", &header))), Err(Refusal::HasChanges));
}

#[test]
fn only_a_plain_docx_is_taken() {
    let doc = Doc::new("texto\r");
    assert_eq!(template(&doc.file()), Err(Refusal::NotPlain));
    let mut protected = Doc::new("texto\r");
    protected.flags = 0x0100;
    assert_eq!(template(&protected.file()), Err(Refusal::Protected));
    assert_eq!(template(&cfb(&[("EncryptedPackage", b"x")])), Err(Refusal::Protected));
    assert_eq!(template(&cfb(&[("Workbook", b"x")])), Err(Refusal::NotWord));
    assert_eq!(template(b"hola"), Err(Refusal::NotWord));
    assert_eq!(template(&zip(&[("a.txt", b"hola")], false)), Err(Refusal::NotWord));

    let plain = files(&p("x"), &[]);
    let changed = |name: &str, from: &str, to: &str| {
        let mut files = plain.clone();
        for (_, content) in files.iter_mut().filter(|(of, _)| of == name) {
            *content = String::from_utf8(content.clone())
                .unwrap()
                .replace(from, to)
                .into();
        }
        template(&pack(&files)).err()
    };
    let kinds = "[Content_Types].xml";
    let main = "openxmlformats-officedocument.wordprocessingml.document.main";
    for (kind, refusal) in [
        ("ms-word.document.macroEnabled.main", Refusal::NotPlain),
        (
            "openxmlformats-officedocument.wordprocessingml.template.main",
            Refusal::NotPlain,
        ),
        ("openxmlformats-officedocument.spreadsheetml.sheet.main", Refusal::NotWord),
    ] {
        assert_eq!(changed(kinds, main, kind), Some(refusal));
    }
    assert_eq!(changed(kinds, "Override", "x"), Some(Refusal::Unreadable));
    let document = "word/document.xml";
    assert_eq!(
        changed(document, "<w:document ", "<!DOCTYPE x><w:document "),
        Some(Refusal::Unreadable)
    );
    assert_eq!(changed(document, "w:document", "w:styles"), Some(Refusal::NotWord));
    assert_eq!(changed(document, "w:", ""), Some(Refusal::NotPlain));
    assert_eq!(changed(document, "<w:p>", "<w:altChunk/><w:p>"), Some(Refusal::NotPlain));
    assert_eq!(
        changed(
            document,
            "<w:document ",
            "<?xml version=\"1.0\" encoding=\"latin1\"?><w:document "
        ),
        Some(Refusal::NotPlain)
    );
    assert_eq!(changed(document, "<w:document ", "\u{feff}<w:document "), None);

    let with = |name: &str, content: Vec<u8>| {
        let mut files = plain.clone();
        files.retain(|(of, _)| of != name);
        files.push((name.into(), content));
        template(&pack(&files)).err()
    };
    let wide: Vec<u8> = "\u{feff}<w:document/>"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(with(document, wide), Some(Refusal::NotPlain));
    assert_eq!(with("word/vbaProject.bin", vec![1]), Some(Refusal::NotPlain));
    let signature = "<Relationship Id=\"s\" Target=\"_xmlsignatures/origin.sigs\" \
        Type=\"http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin\"/>\
        </Relationships>";
    assert_eq!(changed("_rels/.rels", "</Relationships>", signature), Some(Refusal::NotPlain));
}

#[test]
fn what_is_too_much_is_refused() {
    let refusal = |file: &[u8]| template(file).err();
    let mut large = whole(&p("x"));
    large.resize(10 * 1024 * 1024 + 1, 0);
    assert_eq!(refusal(&large), Some(Refusal::TooMuch));
    // Half of the most that a file can have, but too much JSON
    assert_eq!(refusal(&whole(&"<w:p/>".repeat(300_000))), Some(Refusal::TooMuch));
    let bomb = whole(&" ".repeat(200 << 20));
    assert_eq!(refusal(&bomb), Some(Refusal::TooMuch));
    let nested = |depth| {
        let body = "<w:tbl><w:tr><w:tc>".repeat(depth) + &"</w:tc></w:tr></w:tbl>".repeat(depth);
        refusal(&whole(&body))
    };
    assert_eq!((nested(32), nested(33)), (None, Some(Refusal::TooMuch)));
}
