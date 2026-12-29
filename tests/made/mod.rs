//! Word documents made by hand, for what `textutil` can't make.
#![allow(dead_code)]

use std::ops::Range;

/// A zip of files, compressed or not.
pub fn zip(files: &[(&str, &[u8])], is_compressed: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();
    for (name, content) in files {
        let data = if is_compressed {
            miniz_oxide::deflate::compress_to_vec(content, 6)
        } else {
            content.to_vec()
        };
        let at = out.len() as u32;
        let mut checksum = !0u32;
        for byte in *content {
            checksum ^= u32::from(*byte);
            for _ in 0..8 {
                checksum = (checksum >> 1) ^ (0xedb8_8320 * (checksum & 1));
            }
        }
        // From the flags to the length of the name's extra data
        let mut about = vec![0, 0, if is_compressed { 8 } else { 0 }, 0];
        about.extend([0; 4]);
        about.extend((!checksum).to_le_bytes());
        about.extend((data.len() as u32).to_le_bytes());
        about.extend((content.len() as u32).to_le_bytes());
        about.extend((name.len() as u16).to_le_bytes());
        about.extend([0; 2]);

        out.extend(b"PK\x03\x04\x14\x00");
        out.extend(&about);
        out.extend(name.as_bytes());
        out.extend(&data);

        directory.extend(b"PK\x01\x02\x14\x00\x14\x00");
        directory.extend(&about);
        directory.extend([0; 10]);
        directory.extend(at.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let count = (files.len() as u16).to_le_bytes();
    let start = out.len() as u32;
    out.extend(&directory);
    out.extend(b"PK\x05\x06\x00\x00\x00\x00");
    out.extend(count);
    out.extend(count);
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0; 2]);
    out
}

/// The files in a zip that has nothing unusual in it.
pub fn unzip(file: &[u8]) -> Vec<(String, Vec<u8>)> {
    let u16_at = |at: usize| u16::from_le_bytes([file[at], file[at + 1]]) as usize;
    let u32_at = |at: usize| u16_at(at) | u16_at(at + 2) << 16;
    let end = file.len() - 22;
    let mut at = u32_at(end + 16);
    let mut files = Vec::new();
    for _ in 0..u16_at(end + 10) {
        let name = &file[at + 46..at + 46 + u16_at(at + 28)];
        let entry = u32_at(at + 42);
        let start = entry + 30 + u16_at(entry + 26) + u16_at(entry + 28);
        let data = &file[start..start + u32_at(at + 20)];
        let content = match u16_at(at + 10) {
            0 => data.to_vec(),
            _ => miniz_oxide::inflate::decompress_to_vec(data).unwrap(),
        };
        files.push((String::from_utf8(name.to_vec()).unwrap(), content));
        at += 46 + u16_at(at + 28) + u16_at(at + 30) + u16_at(at + 32);
    }
    files
}

/// A .docx of a body, and other parts: their kinds, IDs and what's in them.
pub fn docx_with(body: &str, parts: &[(&str, &str, &str)]) -> Vec<u8> {
    let document = format!("<w:document><w:body>{body}</w:body></w:document>");
    let mut relations = String::from("<Relationships>");
    let mut files = vec![];
    for (kind, id, content) in parts {
        relations += &format!(r#"<Relationship Id="{id}" Type="x/{kind}" Target="{id}.xml"/>"#);
        files.push((format!("word/{id}.xml"), format!("<w:{kind}>{content}</w:{kind}>")));
    }
    relations += "</Relationships>";
    files.push(("word/_rels/document.xml.rels".into(), relations));
    files.push(("word/document.xml".into(), document));
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, content)| (name.as_str(), content.as_bytes()))
        .collect();
    zip(&files, true)
}

pub fn docx(body: &str) -> Vec<u8> {
    docx_with(body, &[])
}

/// A paragraph of a .docx.
pub fn p(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

const NAMESPACES: &str =
    "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
    xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
    xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" \
    xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
    xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
    xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\" \
    xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\" \
    xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" \
    xmlns:v=\"urn:schemas-microsoft-com:vml\" \
    xmlns:o=\"urn:schemas-microsoft-com:office:office\" \
    xmlns:w10=\"urn:schemas-microsoft-com:office:word\"";

const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const KIND: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";

/// The files of a .docx that Word would open, with the namespaces and kinds that it
/// needs. Other parts are their kinds, IDs and what's in them, and an ID ending in
/// "png" and so on is a picture's.
pub fn files(body: &str, parts: &[(&str, &str, &[u8])]) -> Vec<(String, Vec<u8>)> {
    let mut kinds = format!(
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" \
         ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"png\" ContentType=\"image/png\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/word/document.xml\" ContentType=\"{KIND}.document.main+xml\"/>"
    );
    let relations = "<Relationships \
        xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">";
    let mut of_document = relations.to_owned();
    let mut files = Vec::new();
    for (kind, id, content) in parts {
        let name = if id.contains('.') {
            id.to_string()
        } else {
            kinds += &format!(
                "<Override PartName=\"/word/{id}.xml\" ContentType=\"{KIND}.{kind}+xml\"/>"
            );
            format!("{id}.xml")
        };
        of_document +=
            &format!("<Relationship Id=\"{id}\" Type=\"{OFFICE}/{kind}\" Target=\"{name}\"/>");
        let root = match *kind {
            "header" => "w:hdr",
            "footer" => "w:ftr",
            "theme" => "a:theme",
            kind => &format!("w:{kind}"),
        };
        let content = if *kind == "image" {
            content.to_vec()
        } else {
            let content = std::str::from_utf8(content).unwrap();
            format!("<{root} {NAMESPACES}>{content}</{root}>").into_bytes()
        };
        files.push((format!("word/{name}"), content));
    }
    let of_file = format!(
        "{relations}<Relationship Id=\"d\" Type=\"{OFFICE}/officeDocument\" \
         Target=\"word/document.xml\"/></Relationships>"
    );
    let document = format!("<w:document {NAMESPACES}><w:body>{body}</w:body></w:document>");
    let start = [
        ("[Content_Types].xml", kinds + "</Types>"),
        ("_rels/.rels", of_file),
        ("word/_rels/document.xml.rels", of_document + "</Relationships>"),
        ("word/document.xml", document),
    ];
    let start = start.map(|(name, content)| (name.to_owned(), content.into_bytes()));
    start.into_iter().chain(files).collect()
}

/// A .docx of parts that are apart by a zero byte, for the fuzz targets: the body, a
/// header, footnotes, lists, styles, a theme, settings and a picture.
pub fn parts_of(input: &[u8]) -> Vec<(String, Vec<u8>)> {
    let texts: Vec<_> = input
        .splitn(8, |&byte| byte == 0)
        .map(String::from_utf8_lossy)
        .collect();
    let text = |index: usize| texts.get(index).map_or("", |text| text);
    let kinds = [
        ("header", "h"),
        ("footnotes", "f"),
        ("numbering", "n"),
        ("styles", "s"),
        ("theme", "t"),
        ("settings", "e"),
        ("image", "i.png"),
    ];
    let parts: Vec<(&str, &str, &[u8])> = (1..)
        .zip(kinds)
        .map(|(index, (kind, id))| (kind, id, text(index).as_bytes()))
        .collect();
    files(text(0), &parts)
}

pub fn pack(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, content)| (name.as_str(), content.as_slice()))
        .collect();
    zip(&files, true)
}

/// A .docx that Word would open, of a body.
pub fn whole(body: &str) -> Vec<u8> {
    pack(&files(body, &[]))
}

/// A run of a .docx, with properties.
pub fn r(properties: &str, text: &str) -> String {
    format!("<w:r><w:rPr>{properties}</w:rPr><w:t xml:space=\"preserve\">{text}</w:t></w:r>")
}

const SECTOR: usize = 512;
const MINI: usize = 64;
const CUTOFF: usize = 4096;
const END: u32 = 0xffff_fffe;

/// A compound file of streams.
pub fn cfb(streams: &[(&str, &[u8])]) -> Vec<u8> {
    fn chain(table: &mut Vec<u32>, count: usize) -> u32 {
        if count == 0 {
            return END;
        }
        let start = table.len() as u32;
        table.extend((1..count as u32).map(|n| start + n));
        table.push(END);
        start
    }
    fn padded(content: &[u8], to: usize) -> Vec<u8> {
        let mut content = content.to_vec();
        content.resize(content.len().next_multiple_of(to), 0);
        content
    }

    let mut next = Vec::new();
    let mut sectors = Vec::new();
    let mut mini = Vec::new();
    let mut mini_next = Vec::new();
    let mut entries = Vec::new();
    for (name, content) in streams {
        let start = if content.len() < CUTOFF {
            mini.extend(padded(content, MINI));
            chain(&mut mini_next, content.len().div_ceil(MINI))
        } else {
            sectors.extend(padded(content, SECTOR));
            chain(&mut next, content.len().div_ceil(SECTOR))
        };
        entries.push((*name, 2, start, content.len()));
    }
    let start = chain(&mut next, mini.len().div_ceil(SECTOR));
    sectors.extend(padded(&mini, SECTOR));
    entries.insert(0, ("Root Entry", 5, start, mini.len()));

    let mini_table: Vec<u8> = mini_next.iter().flat_map(|n| n.to_le_bytes()).collect();
    let mini_table_start = chain(&mut next, mini_table.len().div_ceil(SECTOR));
    let mut mini_table = mini_table;
    mini_table.resize(mini_table.len().next_multiple_of(SECTOR), 0xff);
    sectors.extend(&mini_table);

    let mut directory = Vec::new();
    for (number, (name, kind, start, bytes)) in entries.iter().enumerate() {
        let mut entry: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        entry.resize(66, 0);
        entry.extend([*kind, 1]);
        // The root has the first below it, and each has the next to its right
        let is_last = number + 1 == entries.len();
        let after = if is_last { u32::MAX } else { number as u32 + 1 };
        let (right, below) = if number == 0 {
            (u32::MAX, after)
        } else {
            (after, u32::MAX)
        };
        for number in [u32::MAX, right, below] {
            entry.extend(number.to_le_bytes());
        }
        entry.resize(116, 0);
        entry.extend(start.to_le_bytes());
        entry.extend((*bytes as u64).to_le_bytes());
        directory.extend(entry);
    }
    let directory_start = chain(&mut next, directory.len().div_ceil(SECTOR));
    sectors.extend(padded(&directory, SECTOR));

    let mut tables = 1;
    while (next.len() + tables) * 4 > tables * SECTOR {
        tables += 1;
    }
    assert!(tables <= 109);
    let first_table = next.len() as u32;
    next.extend(vec![0xffff_fffd; tables]);
    next.resize(tables * SECTOR / 4, u32::MAX);

    let mut out = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1".to_vec();
    out.resize(24, 0);
    for number in [0x3e, 3, 0xfffe, 9, 6u16] {
        out.extend(number.to_le_bytes());
    }
    out.resize(44, 0);
    let mini_tables = (mini_table.len() / SECTOR) as u32;
    let cutoff = CUTOFF as u32;
    for number in [
        tables as u32,
        directory_start,
        0,
        cutoff,
        mini_table_start,
        mini_tables,
        END,
        0,
    ] {
        out.extend(number.to_le_bytes());
    }
    out.extend((0..tables as u32).flat_map(|n| (first_table + n).to_le_bytes()));
    out.resize(SECTOR, 0xff);
    out.extend(sectors);
    out.extend(next.iter().flat_map(|n| n.to_le_bytes()));
    out
}

/// What a .doc is made of. Places are in characters.
#[derive(Default)]
pub struct Doc {
    text: Vec<u16>,
    /// Those that have 16 bits a character, for the rest to have 8
    pub wide: Vec<Range<usize>>,
    /// How long the body is, and each of what comes after it
    lengths: [usize; 8],
    /// The changes of characters, and of paragraphs
    pub characters: Vec<(Range<usize>, Vec<u8>)>,
    pub paragraphs: Vec<(Range<usize>, Vec<u8>)>,
    lists: Vec<(usize, Vec<u8>)>,
    /// Where each section starts, and its kind of break
    pub sections: Vec<(usize, u8)>,
    pub flags: u16,
    pub language: u16,
    /// The stream of that name
    pub data: Vec<u8>,
}

pub const BODY: usize = 0;
pub const FOOTNOTES: usize = 1;
pub const HEADERS: usize = 2;
pub const COMMENTS: usize = 4;
pub const ENDNOTES: usize = 5;
pub const TEXT_BOXES: usize = 6;
pub const HEADER_TEXT_BOXES: usize = 7;

pub const DELETED: [u8; 3] = [0x00, 0x08, 1];
pub const HIDDEN: [u8; 3] = [0x3c, 0x08, 1];
pub const SPECIAL: [u8; 3] = [0x55, 0x08, 1];
pub const IN_TABLE: [u8; 3] = [0x16, 0x24, 1];
pub const ROW_END: [u8; 6] = [0x16, 0x24, 1, 0x17, 0x24, 1];
pub const PAGE_BREAK_BEFORE: [u8; 3] = [0x07, 0x24, 1];

const TEXT_AT: usize = 1024;

/// Places, then what there is about each.
pub fn plc(places: &[usize], about: &[Vec<u8>]) -> Vec<u8> {
    let places = places.iter().flat_map(|&at| (at as u32).to_le_bytes());
    places.chain(about.concat()).collect()
}

impl Doc {
    pub fn new(body: &str) -> Self {
        let mut doc = Self::default();
        doc.story(BODY, body);
        doc
    }

    /// Adds what comes after the body. They go in the order of their numbers.
    pub fn story(&mut self, number: usize, text: &str) {
        let before = self.text.len();
        self.text.extend(text.encode_utf16());
        self.lengths[number] = self.text.len() - before;
    }

    pub fn list(&mut self, number: usize, content: Vec<u8>) {
        self.lists.push((number, content));
    }

    /// Where a text starts in the body.
    pub fn find(&self, text: &str) -> Range<usize> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut windows = self.text.windows(text.len());
        let start = windows.position(|window| window == text).unwrap();
        start..start + text.len()
    }

    pub fn streams(&self) -> (Vec<u8>, Vec<u8>) {
        let mut word = vec![0; TEXT_AT];
        let mut pieces = (vec![0], vec![]);
        let mut places = Vec::new();
        let is_wide = |at: usize| self.wide.iter().any(|wide| wide.contains(&at));
        for (at, &unit) in self.text.iter().enumerate() {
            if at == 0 || is_wide(at) != is_wide(at - 1) {
                let place = match is_wide(at) {
                    true => word.len(),
                    false => (word.len() * 2) | 0x4000_0000,
                };
                let mut piece = vec![0; 2];
                piece.extend((place as u32).to_le_bytes());
                piece.extend([0; 2]);
                pieces.1.push(piece);
                if at > 0 {
                    pieces.0.push(at);
                }
            }
            places.push(word.len());
            match is_wide(at) {
                true => word.extend(unit.to_le_bytes()),
                false => word.push(narrow(unit)),
            }
        }
        places.push(word.len());
        pieces.0.push(self.text.len());

        let pieces = plc(&pieces.0, &pieces.1);
        let mut clx = vec![2];
        clx.extend((pieces.len() as u32).to_le_bytes());
        clx.extend(pieces);
        let mut lists = self.lists.clone();
        lists.push((33, clx));

        for (list, runs, entry_bytes) in [(12, &self.characters, 1), (13, &self.paragraphs, 13)] {
            if runs.is_empty() {
                continue;
            }
            // Runs follow each other, so between two there's one without changes
            let mut starts = Vec::new();
            for (at, changes) in runs {
                if starts.last().map(|(start, _)| *start) == Some(places[at.start]) {
                    starts.pop();
                }
                starts.push((places[at.start], changes.as_slice()));
                starts.push((places[at.end], &[]));
            }
            let (last, _) = starts.pop().unwrap();
            let count = starts.len();
            let mut page = vec![0; 512];
            page[511] = count as u8;
            let mut free = 510;
            for (index, (start, changes)) in starts.iter().enumerate() {
                page[4 * index..][..4].copy_from_slice(&(*start as u32).to_le_bytes());
                if !changes.is_empty() {
                    let mut entry = match list {
                        12 => vec![changes.len() as u8],
                        // Half of its length, and its style's number
                        _ => vec![0, (changes.len() as u8 + 2).div_ceil(2), 0, 0],
                    };
                    entry.extend(*changes);
                    entry.resize(entry.len().next_multiple_of(2), 0);
                    free -= entry.len();
                    page[free..][..entry.len()].copy_from_slice(&entry);
                    page[4 * (count + 1) + entry_bytes * index] = (free / 2) as u8;
                }
            }
            page[4 * count..][..4].copy_from_slice(&(last as u32).to_le_bytes());
            word.resize(word.len().next_multiple_of(512), 0);
            let number = (word.len() / 512) as u32;
            word.extend(page);
            lists.push((list, plc(&[places[0], last], &[number.to_le_bytes().to_vec()])));
        }

        if !self.sections.is_empty() {
            let mut about = Vec::new();
            for (_, kind) in &self.sections {
                let mut section = vec![0; 2];
                section.extend((word.len() as u32).to_le_bytes());
                section.resize(12, 0);
                about.push(section);
                word.extend([3, 0, 0x09, 0x30, *kind]);
            }
            let mut starts: Vec<usize> = self.sections.iter().map(|(at, _)| *at).collect();
            starts.push(self.lengths[BODY]);
            lists.push((6, plc(&starts, &about)));
        }

        let mut table = vec![0; 16];
        let flags = self.flags | 0x0200;
        for (at, number) in [
            (0, 0xa5ec),
            (2, 0xc1),
            (6, self.language),
            (10, flags),
            (152, 93),
        ] {
            word[at..at + 2].copy_from_slice(&u16::to_le_bytes(number));
        }
        for (index, length) in self.lengths.iter().enumerate() {
            word[76 + 4 * index..][..4].copy_from_slice(&(*length as u32).to_le_bytes());
        }
        for (number, content) in lists {
            let at = 154 + 8 * number;
            word[at..at + 4].copy_from_slice(&(table.len() as u32).to_le_bytes());
            word[at + 4..at + 8].copy_from_slice(&(content.len() as u32).to_le_bytes());
            table.extend(content);
        }
        (word, table)
    }

    pub fn file(&self) -> Vec<u8> {
        let (word, table) = self.streams();
        cfb(&[
            ("1Table", &table),
            ("WordDocument", &word),
            ("Data", &self.data),
        ])
    }
}

/// Windows's 8 bits, for the characters that the tests have.
fn narrow(unit: u16) -> u8 {
    match char::from_u32(unit.into()) {
        Some('“') => 0x93,
        Some('”') => 0x94,
        Some('€') => 0x80,
        _ => u8::try_from(unit).unwrap(),
    }
}
