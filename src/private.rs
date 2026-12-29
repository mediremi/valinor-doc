//! What a document has besides its text that can say who it was for, or who wrote it.

use crate::edits::Edits;
use crate::package::{plain, Package};
use crate::places::field_name;
use crate::relations::resolve;
use crate::template::PAGES;
use crate::tree::Tree;
use crate::xml::{attribute, is_on};
use crate::zip::simple;
use crate::Result;
use std::collections::{BTreeSet, HashMap, HashSet};

/// The kinds of the parts, or of what's outside of the file, that nothing has to refer to:
/// the document's properties, a picture of it, the data of its content controls, who
/// changed it, and where its template and the data that it was merged with are.
const PRIVATE: [&str; 10] = [
    "/core-properties",
    "/extended-properties",
    "/custom-properties",
    "/thumbnail",
    "/customXml",
    "/people",
    "/attachedTemplate",
    "/mailMergeSource",
    "/mailMergeHeaderSource",
    "/recipientData",
];

/// The fields that show the document's properties and variables, which aren't there
/// afterwards. Word would show an error.
const OF_PROPERTIES: [&str; 14] = [
    "DOCPROPERTY",
    "DOCVARIABLE",
    "TITLE",
    "SUBJECT",
    "AUTHOR",
    "KEYWORDS",
    "COMMENTS",
    "LASTSAVEDBY",
    "INFO",
    "CREATEDATE",
    "SAVEDATE",
    "PRINTDATE",
    "REVNUM",
    "EDITTIME",
];

pub type Changes = HashMap<String, Option<Vec<u8>>>;

/// Whether a field shows one of the document's properties or variables.
pub fn is_of_property(code: &str) -> bool {
    OF_PROPERTIES.contains(&field_name(code).as_str())
}

/// Removes from a part with text what could put its data back, and what describes its
/// pictures.
pub fn clean(edits: &mut Edits, tree: &Tree) {
    for (number, element) in tree.elements.iter().enumerate() {
        match element.name {
            "tblCaption" | "tblDescription" | "dataBinding" => edits.remove(element.all.clone()),
            "docPr" | "cNvPr" | "shape" | "rect" | "roundrect" | "oval" | "line" | "polyline"
            | "group" | "image" | "imagedata" | "signatureline" => {
                clean_tag(edits, tree, number);
            },
            _ => (),
        }
    }
}

/// Removes the descriptions that a drawing's tag has.
fn clean_tag(edits: &mut Edits, tree: &Tree, element: usize) {
    const DESCRIPTIONS: [&str; 7] = [
        "descr",
        "title",
        "alt",
        // A copy of all of the shape, for newer programs
        "gfxdata",
        "suggestedsigner",
        "suggestedsigner2",
        "suggestedsigneremail",
    ];
    let tag = tree.tag(element);
    let mut attributes = tag.attributes();
    let mut new = format!("<{}", tag.name().as_ref());
    let mut has_changed = false;
    for attribute in attributes.with_checks(false).flatten() {
        let name = attribute.key.local_name().into_inner();
        if DESCRIPTIONS.contains(&name) {
            has_changed = true;
            continue;
        }
        let is_name = name == "name" && matches!(tree.elements[element].name, "docPr" | "cNvPr");
        let value = if is_name { "Object" } else { &*attribute.value };
        has_changed |= value != &*attribute.value;
        let value = value.replace('"', "&quot;");
        new.push_str(&format!(" {}=\"{value}\"", attribute.key.as_ref()));
    }
    if has_changed {
        let range = tree.elements[element].all.start..tree.elements[element].inside.start;
        new.push_str(if tree.xml[range.clone()].ends_with("/>") {
            "/>"
        } else {
            ">"
        });
        edits.replace(range, new);
    }
}

/// The headers and footers that no page shows, by their numbers, and what refers to them
/// in the document. A section has those of the one before it if it has none.
pub fn unused_headers(
    package: &Package,
    tree: &Tree,
    has_even_pages: bool,
) -> (HashSet<usize>, Vec<usize>) {
    let mut now: [[Option<usize>; 3]; 2] = Default::default();
    let mut references = Vec::new();
    let mut used = HashSet::new();
    for section in tree
        .descendants(0)
        .filter(|&element| tree.is(element, "sectPr"))
    {
        for reference in tree.children(section) {
            let kind = match tree.words_name(reference) {
                Some("headerReference") => 0,
                Some("footerReference") => 1,
                _ => continue,
            };
            let page = tree.attribute(reference, "type");
            let page = PAGES.iter().position(|&of| page.as_deref() == Some(of));
            now[kind][page.unwrap_or(0)] = Some(reference);
            references.push(reference);
        }
        let own_first = tree.child(section, "titlePg");
        let is_shown = [
            true,
            own_first.is_some_and(|of| is_on(&tree.tag(of))),
            has_even_pages,
        ];
        for pages in now {
            let shown = pages
                .into_iter()
                .zip(is_shown)
                .filter(|(_, is_shown)| *is_shown);
            used.extend(shown.filter_map(|(reference, _)| reference));
        }
    }
    let part = |reference: &usize| {
        let id = tree.attribute(*reference, "id")?;
        package.part_of(&id)
    };
    let used_parts: HashSet<usize> = used.iter().filter_map(part).collect();
    let unused = (1..package.parts.len()).filter(|number| {
        package.parts[*number].is_header_or_footer && !used_parts.contains(number)
    });
    references.retain(|reference| !used.contains(reference));
    (unused.collect(), references)
}

/// Leaves out the private parts and those that nothing refers to, whatever refers to
/// them, and links that aren't there any more.
pub fn leave_out(
    package: &mut Package,
    unlinked: &HashMap<String, BTreeSet<String>>,
    unused: &HashSet<usize>,
    loses_forms: bool,
    changes: &mut Changes,
) -> Result<()> {
    let unused: HashSet<String> = unused
        .iter()
        .map(|&number| comparable(&package.parts[number].name))
        .collect();
    let names: Vec<String> = package.zip.names().map(String::from).collect();
    let mut targets: HashMap<String, Vec<String>> = HashMap::new();
    let mut settings = Vec::new();
    for name in names.iter().filter(|name| name.ends_with(".rels")) {
        let Some(content) = package.zip.read(name)? else {
            continue;
        };
        let xml = plain(content)?;
        let tree = Tree::read(&xml)?;
        let (folder, file) = name.rsplit_once("_rels/").unwrap_or(("", name));
        let of = format!("{folder}{}", file.trim_end_matches(".rels"));
        let mut edits = Edits::default();
        let mut kept = Vec::new();
        for element in (0..tree.elements.len()).filter(|&n| tree.is(n, "Relationship")) {
            let value = |name| tree.attribute(element, name).unwrap_or_default();
            let kind = value("Type");
            let target = (value("TargetMode") != "External").then(|| {
                let target = resolve(folder.trim_end_matches('/'), &value("Target"));
                comparable(&target)
            });
            let is_gone = PRIVATE.iter().any(|private| kind.ends_with(private))
                || unlinked
                    .get(&of)
                    .is_some_and(|ids| ids.contains(&value("Id")))
                || target
                    .as_ref()
                    .is_some_and(|target| unused.contains(target));
            if is_gone {
                edits.remove(tree.elements[element].all.clone());
            } else if let Some(target) = target {
                if kind.ends_with("/settings") {
                    settings.push(target.clone());
                }
                kept.push(target);
            }
        }
        targets.insert(comparable(&of), kept);
        if let Some(xml) = edits.apply(&xml)? {
            changes.insert(name.clone(), Some(xml.into_bytes()));
        }
    }

    // Whatever isn't reached from the whole file or its document isn't part of it
    let mut kept: HashSet<String> = HashSet::new();
    let mut next = vec![String::new(), comparable(&package.parts[0].name)];
    while let Some(name) = next.pop() {
        if kept.insert(name.clone()) {
            next.extend(targets.remove(&name).unwrap_or_default());
        }
    }
    const KINDS: &str = "[content_types].xml";
    for name in names {
        let of = match name
            .strip_suffix(".rels")
            .and_then(|name| name.rsplit_once("_rels/"))
        {
            Some((folder, file)) => format!("{folder}{file}"),
            None => name.clone(),
        };
        if name != KINDS && !kept.contains(&comparable(&of)) {
            changes.insert(name, None);
        } else if settings.contains(&comparable(&name)) {
            clean_settings(package, name, loses_forms, changes)?;
        }
    }
    if let Some(content) = package.zip.read(KINDS)? {
        let xml = plain(content)?;
        let tree = Tree::read(&xml)?;
        let mut edits = Edits::default();
        for element in 0..tree.elements.len() {
            let part = attribute(&tree.tag(element), "PartName");
            if part.is_some_and(|part| !kept.contains(&comparable(&part))) {
                edits.remove(tree.elements[element].all.clone());
            }
        }
        if let Some(xml) = edits.apply(&xml)? {
            changes.insert(KINDS.into(), Some(xml.into_bytes()));
        }
    }
    Ok(())
}

/// Removes the document's variables, and what refers to its template and to the data that
/// it was merged with. A protection that only lets forms be filled goes with their fields.
fn clean_settings(
    package: &mut Package,
    name: String,
    loses_forms: bool,
    changes: &mut Changes,
) -> Result<()> {
    let Some(content) = package.zip.read(&name)? else {
        return Ok(());
    };
    let xml = plain(content)?;
    let tree = Tree::read(&xml)?;
    let mut edits = Edits::default();
    for element in tree.children(0) {
        let is_gone = match tree.words_name(element) {
            Some("docVars" | "attachedTemplate" | "mailMerge") => true,
            // Nobody could write where a form's field was
            Some("documentProtection") => {
                loses_forms && tree.attribute(element, "edit").as_deref() == Some("forms")
            },
            _ => false,
        };
        if is_gone {
            edits.remove(tree.elements[element].all.clone());
        }
    }
    if let Some(xml) = edits.apply(&xml)? {
        changes.insert(name, Some(xml.into_bytes()));
    }
    Ok(())
}

/// A part's name as it is in a zip or in a relation, which can have `%20` for a space.
fn comparable(name: &str) -> String {
    let mut bytes = Vec::with_capacity(name.len());
    let mut rest = name.as_bytes();
    while let [first, after @ ..] = rest {
        let digits = after.get(..2).filter(|_| *first == b'%');
        let code = digits.and_then(|digits| std::str::from_utf8(digits).ok());
        match code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                rest = &after[2..];
            },
            None => {
                bytes.push(*first);
                rest = after;
            },
        }
    }
    simple(&String::from_utf8_lossy(&bytes))
}
