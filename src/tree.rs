//! A part's XML as a tree whose elements know where they are in it.

use crate::xml::{attribute, reference, MARK};
use crate::{Refusal, Result};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::ops::Range;

/// How deep elements can be in each other. 32 tables and text boxes are some 400.
const MAX_DEPTH: usize = 1_000;

/// Elements go by their numbers, which are in the order that they start in.
pub struct Tree<'a> {
    pub xml: &'a str,
    /// That of Word's own elements
    pub prefix: &'a str,
    pub elements: Vec<Element<'a>>,
}

pub struct Element<'a> {
    /// Without its prefix
    pub name: &'a str,
    /// Whether it has the first element's prefix, so it's Word's own. Drawings have
    /// paragraphs of another kind.
    is_words: bool,
    /// From the start of its first tag to the end of its last
    pub all: Range<usize>,
    /// Between its tags. Nothing, at its end, if it only has one.
    pub inside: Range<usize>,
    /// The number of the first element after it that isn't in it
    pub next: usize,
    pub parent: Option<usize>,
}

impl<'a> Tree<'a> {
    /// The XML can't start with a mark of its encoding, which its reader wouldn't count.
    pub fn read(xml: &'a str) -> Result<Self> {
        if xml.starts_with(MARK) {
            return Err(Refusal::Unreadable);
        }
        let mut reader = Reader::from_str(xml);
        let mut elements: Vec<Element> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        let mut words = None;
        loop {
            let start = reader.buffer_position() as usize;
            let event = reader.read_event().map_err(|_| Refusal::Unreadable)?;
            let end = reader.buffer_position() as usize;
            match event {
                Event::Start(ref e) | Event::Empty(ref e) => {
                    // The event's own copy doesn't live as long as the XML
                    let name = xml.get(start + 1..start + 1 + e.name().as_ref().len());
                    let name = name.ok_or(Refusal::Unreadable)?;
                    let (prefix, name) = name.rsplit_once(':').unwrap_or(("", name));
                    let number = elements.len();
                    elements.push(Element {
                        name,
                        is_words: *words.get_or_insert(prefix) == prefix,
                        all: start..end,
                        inside: end..end,
                        next: number + 1,
                        parent: open.last().copied(),
                    });
                    if matches!(event, Event::Start(_)) {
                        if open.len() == MAX_DEPTH {
                            return Err(Refusal::TooMuch);
                        }
                        open.push(number);
                    }
                },
                Event::End(_) => {
                    let next = elements.len();
                    let number = open.pop().ok_or(Refusal::Unreadable)?;
                    let element = &mut elements[number];
                    element.inside.end = start;
                    element.all.end = end;
                    element.next = next;
                },
                // Office doesn't allow them, and they can define entities
                Event::DocType(_) => return Err(Refusal::Unreadable),
                Event::Eof if open.is_empty() && !elements.is_empty() => {
                    let prefix = words.unwrap_or_default();
                    return Ok(Self {
                        xml,
                        prefix,
                        elements,
                    });
                },
                Event::Eof => return Err(Refusal::Unreadable),
                _ => (),
            }
        }
    }

    /// Whether it's an element of Word's with this name.
    pub fn is(&self, element: usize, name: &str) -> bool {
        self.words_name(element) == Some(name)
    }

    /// Its name, if it's one of Word's own.
    pub fn words_name(&self, element: usize) -> Option<&'a str> {
        let element = &self.elements[element];
        element.is_words.then_some(element.name)
    }

    /// The elements right in one.
    pub fn children(&self, of: usize) -> impl Iterator<Item = usize> + '_ {
        let end = self.elements[of].next;
        let first = Some(of + 1).filter(|&first| first < end);
        std::iter::successors(first, move |&child| {
            Some(self.elements[child].next).filter(|&next| next < end)
        })
    }

    /// The first of Word's own elements with this name that's right in another.
    pub fn child(&self, of: usize, name: &str) -> Option<usize> {
        self.children(of).find(|&child| self.is(child, name))
    }

    /// All the elements in one, but not those that stand in for others.
    pub fn descendants(&self, of: usize) -> impl Iterator<Item = usize> + '_ {
        let end = self.elements[of].next;
        let from = move |mut at: usize| {
            while at < end && self.is_spare(at) {
                at = self.elements[at].next;
            }
            Some(at).filter(|&at| at < end)
        };
        std::iter::successors(from(of + 1), move |&at| from(at + 1))
    }

    /// Whether another element of the same `AlternateContent` is there in its
    /// place. The first one is what Word shows.
    pub fn is_spare(&self, element: usize) -> bool {
        let Element { name, parent, .. } = self.elements[element];
        matches!((name, parent), ("Choice" | "Fallback", Some(parent)) if parent + 1 != element)
    }

    pub fn attribute(&self, element: usize, name: &str) -> Option<String> {
        attribute(&self.tag(element), name)
    }

    pub fn number<T: std::str::FromStr>(&self, element: usize, name: &str) -> Option<T> {
        self.attribute(element, name)?.trim().parse().ok()
    }

    /// Its first tag, as it's written.
    pub fn first_tag(&self, element: usize) -> &'a str {
        let Element { all, inside, .. } = &self.elements[element];
        &self.xml[all.start..inside.start]
    }

    pub fn tag(&self, element: usize) -> BytesStart<'a> {
        let tag = self.first_tag(element);
        let tag = &tag[1..tag.len() - 1];
        let tag = tag.strip_suffix('/').unwrap_or(tag);
        let name = tag.split(|c: char| c.is_ascii_whitespace()).next();
        BytesStart::from_content(tag, name.unwrap_or_default().len())
    }

    /// The text right in it.
    pub fn text(&self, element: usize) -> Result<String> {
        let mut reader = Reader::from_str(&self.xml[self.elements[element].inside.clone()]);
        let mut text = String::new();
        loop {
            match reader.read_event().map_err(|_| Refusal::Unreadable)? {
                Event::Text(e) => text.push_str(&e),
                Event::CData(e) => text.push_str(&e),
                Event::GeneralRef(e) => text.push(reference(&e)?),
                Event::Eof => return Ok(text),
                _ => (),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_know_where_they_are() {
        let xml = "<?xml version='1.0'?><w:a>ñ<w:b x='>' y=\"&lt;1\"/><c:p>&amp;<![CDATA[<]]></c:p></w:a>";
        let tree = Tree::read(xml).unwrap();
        let all = |n: usize| &xml[tree.elements[n].all.clone()];
        assert_eq!(all(1), "<w:b x='>' y=\"&lt;1\"/>");
        assert_eq!(all(2), "<c:p>&amp;<![CDATA[<]]></c:p>");
        assert_eq!(&xml[tree.elements[0].inside.clone()], &xml[26..xml.len() - 6]);
        assert_eq!(
            (tree.attribute(1, "y").unwrap(), tree.text(2).unwrap()),
            ("<1".into(), "&<".into())
        );
        assert_eq!(tree.children(0).collect::<Vec<_>>(), [1, 2]);
        assert!(tree.is(1, "b") && !tree.is(2, "p"));
    }

    #[test]
    fn only_the_first_alternative_is_there() {
        let xml = "<a><m:AlternateContent><m:Choice><b/></m:Choice><m:Fallback><c/></m:Fallback>\
            </m:AlternateContent><m:AlternateContent><m:Fallback><d/></m:Fallback>\
            </m:AlternateContent></a>";
        let tree = Tree::read(xml).unwrap();
        let names: Vec<_> = tree.descendants(0).map(|n| tree.elements[n].name).collect();
        let whole = [
            "AlternateContent",
            "Choice",
            "b",
            "AlternateContent",
            "Fallback",
            "d",
        ];
        assert_eq!(names, whole);
    }

    #[test]
    fn what_is_not_a_tree_is_refused() {
        for xml in [
            "",
            "a",
            "<a>",
            "<a></b>",
            "</a>",
            "<!DOCTYPE a><a/>",
            "\u{feff}<a/>",
        ] {
            assert_eq!(Tree::read(xml).err(), Some(Refusal::Unreadable), "{xml}");
        }
        let deep = |depth| "<a>".repeat(depth) + &"</a>".repeat(depth);
        assert!(Tree::read(&deep(MAX_DEPTH)).is_ok());
        assert_eq!(Tree::read(&deep(MAX_DEPTH + 1)).err(), Some(Refusal::TooMuch));
    }
}
