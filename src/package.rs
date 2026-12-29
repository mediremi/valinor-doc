//! A .docx to be drawn or filled, once it's sure that it's a plain one.

use crate::relations::Relations;
use crate::tree::Tree;
use crate::xml::{attribute, elements, MARK};
use crate::zip::{simple, Zip};
use crate::{cfb, doc, Refusal, Result};
use std::collections::{HashMap, HashSet};

pub const MAX_FILE: usize = 10 * 1024 * 1024;

const MAIN: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";

pub struct Package<'a> {
    pub zip: Zip<'a>,
    /// Those of the document's body
    pub relations: Relations,
    /// Those with text, the body's first
    pub parts: Vec<Part>,
    /// Which of the parts has each name
    numbers: HashMap<String, usize>,
}

pub struct Part {
    pub name: String,
    pub is_header_or_footer: bool,
    pub xml: String,
    pub relations: Relations,
}

impl<'a> Package<'a> {
    pub fn open(file: &'a [u8]) -> Result<Self> {
        if file.len() > MAX_FILE {
            return Err(Refusal::TooMuch);
        }
        if file.starts_with(&cfb::MAGIC) {
            return Err(match doc::read(file) {
                Err(refusal @ (Refusal::Protected | Refusal::NotWord)) => refusal,
                _ => Refusal::NotPlain,
            });
        }
        if !file.starts_with(b"PK\x03\x04") {
            return Err(Refusal::NotWord);
        }
        let mut zip = Zip::open(file)?;
        let whole = Relations::of(&mut zip, "")?;
        let main = whole.main();
        check_kind(&mut zip, &main)?;
        let is_signed = whole.of_kind("/digital-signature/origin").is_some();
        if is_signed || zip.names().any(|name| name.ends_with("vbaproject.bin")) {
            return Err(Refusal::NotPlain);
        }

        let relations = Relations::of(&mut zip, &main)?;
        if let Some(comments) = relations.of_kind("/comments") {
            if let Some(comments) = zip.read(comments)? {
                let mut has_some = false;
                elements(comments, |name, _| has_some |= name == "comment")?;
                if has_some {
                    return Err(Refusal::HasChanges);
                }
            }
        }
        let mut known = HashSet::from([simple(&main)]);
        let mut names = vec![(main, false)];
        for kind in ["/header", "/footer", "/footnotes", "/endnotes"] {
            for (_, name) in relations
                .by_kind
                .iter()
                .filter(|(of, _)| of.ends_with(kind))
            {
                if known.insert(simple(name)) {
                    names.push((name.clone(), matches!(kind, "/header" | "/footer")));
                }
            }
        }
        let mut parts = Vec::new();
        let mut numbers = HashMap::new();
        for (name, is_header_or_footer) in names {
            if let Some(content) = zip.read(&name)? {
                numbers.insert(simple(&name), parts.len());
                parts.push(Part {
                    xml: plain(content)?,
                    relations: Relations::of(&mut zip, &name)?,
                    name,
                    is_header_or_footer,
                });
            }
        }
        Ok(Self {
            zip,
            relations,
            parts,
            numbers,
        })
    }

    /// Each part's tree, if none has tracked changes, nor other documents in it.
    pub fn trees(&self) -> Result<Vec<Tree<'_>>> {
        let trees: Vec<Tree> = self
            .parts
            .iter()
            .map(|part| Tree::read(&part.xml))
            .collect::<Result<_>>()?;
        if !trees[0].is(0, "document") {
            return Err(Refusal::NotWord);
        }
        for tree in &trees {
            // Without a prefix, the attributes that Word needs can't have one
            if tree.prefix.is_empty() {
                return Err(Refusal::NotPlain);
            }
            for element in 0..tree.elements.len() {
                match tree.words_name(element) {
                    Some("altChunk" | "subDoc") => return Err(Refusal::NotPlain),
                    Some(name) if is_change(name) => return Err(Refusal::HasChanges),
                    _ => (),
                }
            }
        }
        Ok(trees)
    }

    /// The number of a part that the body refers to by an ID.
    pub fn part_of(&self, id: &str) -> Option<usize> {
        let name = self.relations.targets.get(id)?;
        self.numbers.get(&simple(name)).copied()
    }
}

/// Whether an element is there for a tracked change, or a comment. Word leaves the
/// columns that a table had, without who changed them, even once there are no changes
/// that someone can accept.
fn is_change(name: &str) -> bool {
    (name.ends_with("Change") && name != "tblGridChange")
        || [
            "move",
            "customXmlIns",
            "customXmlDel",
            "customXmlMove",
            "comment",
        ]
        .iter()
        .any(|start| name.starts_with(start))
        || matches!(
            name,
            "ins" | "del" | "delText" | "delInstrText" | "cellIns" | "cellDel" | "cellMerge"
        )
}

/// Refuses what isn't a .docx: a template, or one with macros, or a workbook.
fn check_kind(zip: &mut Zip, main: &str) -> Result<()> {
    if zip.start_of(main, 0)?.is_none() {
        return Err(Refusal::NotWord);
    }
    let kinds = zip.read("[Content_Types].xml")?;
    let mut kind = None;
    elements(kinds.ok_or(Refusal::Unreadable)?, |name, element| {
        if let Some(e) = element.filter(|_| name == "Override") {
            let part = attribute(e, "PartName").unwrap_or_default();
            if simple(&part) == simple(main) {
                kind = attribute(e, "ContentType");
            }
        }
    })?;
    match kind.ok_or(Refusal::Unreadable)? {
        kind if kind == MAIN => Ok(()),
        kind if kind.contains("word") => Err(Refusal::NotPlain),
        _ => Err(Refusal::NotWord),
    }
}

/// A part in UTF-8, as Word writes them, without the mark that it can start with.
pub fn plain(content: Vec<u8>) -> Result<String> {
    let xml = String::from_utf8(content).map_err(|_| Refusal::NotPlain)?;
    let xml = if xml.starts_with(MARK) {
        xml.trim_start_matches(MARK).to_owned()
    } else {
        xml
    };
    // What says otherwise comes first, if anything does
    let declaration = xml
        .strip_prefix("<?xml")
        .and_then(|xml| xml.split_once("?>"));
    if let Some((declaration, _)) = declaration {
        let declaration = declaration.to_lowercase();
        if declaration.contains("encoding") && !declaration.contains("utf-8") {
            return Err(Refusal::NotPlain);
        }
    }
    Ok(xml)
}
