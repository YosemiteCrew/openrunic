//! XML, as much of it as a clinical document uses.
//!
//! An element has a name exactly as it was written, prefix included, attributes, and children that are
//! elements or text. Nothing is resolved and nothing else is kept.

use std::borrow::Cow;

mod reader;
mod writer;

pub use reader::MAX_LENGTH;
pub(crate) use reader::read;
pub(crate) use writer::write;

#[derive(Debug, Clone)]
pub(crate) struct Element<'a> {
    pub name: &'a str,
    attributes: Vec<(&'a str, Cow<'a, str>)>,
    children: Vec<Node<'a>>,
    /// Where it starts in the document it was read from.
    pub offset: usize,
}

#[derive(Debug, Clone)]
enum Node<'a> {
    Element(Element<'a>),
    Text(Cow<'a, str>),
}

/// Markup within a line of text. Any other element starts a line of its own.
const INLINE: [&str; 4] = ["content", "linkHtml", "sub", "sup"];

/// Building one. An element made here holds elements or text, never both.
impl<'a> Element<'a> {
    pub fn new(name: &'a str) -> Self {
        Self {
            name,
            attributes: Vec::new(),
            children: Vec::new(),
            offset: 0,
        }
    }

    pub fn attr(mut self, name: &'a str, value: impl Into<Cow<'a, str>>) -> Self {
        self.attributes.push((name, value.into()));
        self
    }

    pub fn attr_if(self, name: &'a str, value: Option<impl Into<Cow<'a, str>>>) -> Self {
        match value {
            Some(value) => self.attr(name, value),
            None => self,
        }
    }

    pub fn with(mut self, children: impl IntoIterator<Item = Element<'a>>) -> Self {
        self.children
            .extend(children.into_iter().map(Node::Element));
        self
    }

    pub fn with_text(mut self, text: impl Into<Cow<'a, str>>) -> Self {
        self.children.push(Node::Text(text.into()));
        self
    }
}

/// Looking into one.
impl<'a> Element<'a> {
    /// An attribute that says something. When it was written twice, the last one counts.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .rev()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_ref())
            .filter(|value| !value.is_empty())
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element<'a>> {
        self.children.iter().filter_map(|child| match child {
            Node::Element(child) => Some(child),
            Node::Text(_) => None,
        })
    }

    pub fn children<'s>(&'s self, name: &'s str) -> impl Iterator<Item = &'s Element<'a>> {
        self.elements().filter(move |child| child.name == name)
    }

    pub fn child(&self, name: &str) -> Option<&Element<'a>> {
        self.elements().find(|child| child.name == name)
    }

    /// The element at the end of a path of names, taking the first of each.
    pub fn at(&self, path: &[&str]) -> Option<&Element<'a>> {
        path.iter()
            .try_fold(self, |element, name| element.child(name))
    }

    /// Every element of this name below this one, but not those inside another one of them.
    pub fn outermost(&self, name: &str) -> Vec<&Element<'a>> {
        let mut found = Vec::new();
        self.collect_outermost(name, &mut found);
        found
    }

    fn collect_outermost<'s>(&'s self, name: &str, found: &mut Vec<&'s Element<'a>>) {
        for child in self.elements() {
            if child.name == name {
                found.push(child);
            } else {
                child.collect_outermost(name, found);
            }
        }
    }

    /// All the text in an element, line by line.
    ///
    /// `Take 1<br/>2 times a day` is not `Take 12 times a day`, so what a line break, a paragraph or a
    /// list item sets apart on the page stays apart here. The row of a table is one line, with its cells as
    /// in `Latex | Hives`.
    pub fn text(&self) -> String {
        let mut lines = vec![String::new()];
        self.collect_lines(&mut lines);
        let lines: Vec<_> = lines
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .collect();
        lines.join("\n")
    }

    fn collect_lines(&self, lines: &mut Vec<String>) {
        for child in &self.children {
            match child {
                Node::Text(run) => {
                    if let Some(line) = lines.last_mut() {
                        line.push_str(run);
                    }
                }
                Node::Element(child) if INLINE.contains(&child.name) => child.collect_lines(lines),
                // What belongs to what is only said by the row that it is in and by its place there.
                Node::Element(row) if row.name == "tr" => {
                    let cells = row.children.iter().filter_map(|cell| match cell {
                        Node::Element(cell) => Some(cell.text().replace('\n', "; ")),
                        Node::Text(run) => {
                            Some(run.trim().to_owned()).filter(|run| !run.is_empty())
                        }
                    });
                    let cells: Vec<_> = cells.collect();
                    if cells.iter().any(|cell| !cell.is_empty()) {
                        lines.push(cells.join(" | "));
                    }
                }
                Node::Element(child) => {
                    lines.push(String::new());
                    child.collect_lines(lines);
                    lines.push(String::new());
                }
            }
        }
    }
}

/// Whether a character can be in an XML document at all, written out or by its number.
fn is_permitted(character: char) -> bool {
    matches!(
        character,
        '\t' | '\n' | '\r' | ' '..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..
    )
}

/// The length of a text in UTF-16 units, which is how the callers of the API count.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}
