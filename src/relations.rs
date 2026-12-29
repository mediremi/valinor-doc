//! What the parts of a .docx have to do with each other.

use crate::xml::{attribute, elements};
use crate::zip::Zip;
use crate::Result;
use std::collections::HashMap;

/// The parts that a part refers to. Those outside of the file are left out.
pub struct Relations {
    /// By their IDs
    pub targets: HashMap<String, String>,
    /// With what each is, in the order that the file has them
    pub by_kind: Vec<(String, String)>,
}

impl Relations {
    /// Those of a part, or of the whole file if it has no name.
    pub fn of(zip: &mut Zip, part: &str) -> Result<Self> {
        let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
        let mut relations = Self {
            targets: HashMap::new(),
            by_kind: Vec::new(),
        };
        let Some(part) = zip.read(&format!("{folder}/_rels/{name}.rels"))? else {
            return Ok(relations);
        };
        elements(part, |name, element| {
            let Some(e) = element.filter(|_| name == "Relationship") else {
                return;
            };
            if attribute(e, "TargetMode").as_deref() == Some("External") {
                return;
            }
            if let (Some(id), Some(kind), Some(target)) =
                (attribute(e, "Id"), attribute(e, "Type"), attribute(e, "Target"))
            {
                let target = resolve(folder, &target);
                relations.targets.insert(id, target.clone());
                relations.by_kind.push((kind, target));
            }
        })?;
        Ok(relations)
    }

    /// The part with the document's body, of the whole file's.
    pub fn main(&self) -> String {
        let main = self.of_kind("/officeDocument");
        main.unwrap_or("word/document.xml").to_owned()
    }

    pub fn of_kind(&self, end: &str) -> Option<&str> {
        let mut parts = self.by_kind.iter();
        let part = parts.find(|(kind, _)| kind.ends_with(end));
        part.map(|(_, target)| target.as_str())
    }
}

/// A part's name, from what a part in this folder calls it.
pub fn resolve(folder: &str, target: &str) -> String {
    if let Some(name) = target.strip_prefix('/') {
        return name.to_owned();
    }
    let mut path: Vec<&str> = folder.split('/').filter(|name| !name.is_empty()).collect();
    for name in target.split('/') {
        match name {
            "." => (),
            ".." => {
                path.pop();
            },
            name => path.push(name),
        }
    }
    path.join("/")
}
