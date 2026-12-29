//! Changes to a part's XML, which leave the rest of it as it is.

use crate::tree::Tree;
use crate::{Refusal, Result};
use std::ops::Range;

#[derive(Default)]
pub struct Edits(Vec<Edit>);

struct Edit {
    range: Range<usize>,
    text: String,
    /// It's what someone asked for, so it can't be lost with what it's in
    is_asked_for: bool,
}

impl Edits {
    pub fn remove(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.replace(range, String::new());
        }
    }

    pub fn replace(&mut self, range: Range<usize>, text: String) {
        self.0.push(Edit {
            range,
            text,
            is_asked_for: false,
        });
    }

    /// Puts a text in place of a range, which can be empty.
    pub fn write(&mut self, range: Range<usize>, text: String) {
        self.0.push(Edit {
            range,
            text,
            is_asked_for: true,
        });
    }

    /// Removes all of an element but what's inside of another in it, or of itself.
    pub fn take_off(&mut self, tree: &Tree, element: usize, content: usize) -> Result<()> {
        let all = &tree.elements[element].all;
        let inside = &tree.elements[content].inside;
        let (before, after) = (all.start..inside.start, inside.end..all.end);
        no_namespaces(&tree.xml[before.clone()])?;
        self.remove(before);
        self.remove(after);
        Ok(())
    }

    /// The XML with its changes, or None if there are none. One inside of another, which
    /// takes out what it's in, isn't needed.
    pub fn apply(mut self, xml: &str) -> Result<Option<String>> {
        if self.0.is_empty() {
            return Ok(None);
        }
        self.0.sort_by_key(|Edit { range, .. }| {
            (range.start, !range.is_empty(), usize::MAX - range.end)
        });
        let mut out = String::with_capacity(xml.len());
        let mut at = 0;
        for edit in self.0 {
            if edit.range.start < at {
                if edit.is_asked_for {
                    return Err(Refusal::NotThere);
                }
                if edit.range.end > at {
                    return Err(Refusal::Unreadable);
                }
                continue;
            }
            out.push_str(&xml[at..edit.range.start]);
            out.push_str(&edit.text);
            at = edit.range.end;
        }
        out.push_str(&xml[at..]);
        Ok(Some(out))
    }
}

/// Refuses tags that say what a prefix is, as what's in them needs it. Word only does so
/// in a part's first tag, and in those of drawings.
pub fn no_namespaces(tags: &str) -> Result<()> {
    if tags.contains("xmlns") {
        return Err(Refusal::NotPlain);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_in_what_is_removed_are_not_needed_unless_asked_for() {
        let mut edits = Edits::default();
        edits.replace(1..1, "+".into());
        edits.remove(1..4);
        edits.remove(1..4);
        edits.replace(2..3, "x".into());
        edits.write(5..5, "-".into());
        assert_eq!(edits.apply("abcdef").unwrap().unwrap(), "a+e-f");

        let mut edits = Edits::default();
        edits.remove(1..4);
        edits.write(2..3, "x".into());
        assert_eq!(edits.apply("abcdef"), Err(Refusal::NotThere));
        let mut edits = Edits::default();
        edits.remove(1..4);
        edits.remove(3..5);
        assert_eq!(edits.apply("abcdef"), Err(Refusal::Unreadable));
        assert_eq!(Edits::default().apply("a"), Ok(None));
    }
}
