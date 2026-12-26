//! Reading a document somebody else wrote.
//!
//! Written here, and small, because of what it leaves out. A document type declaration is where an XML
//! document gets to define things of its own, so one is refused and nothing in a document can be
//! defined: the only references that mean anything are XML's own five and characters by their number.
//! Nothing here opens a file or a connection.
//!
//! It moves forward through the text once, so the work grows with the length of the document and not
//! with what is in it.
//!
//! It does not check that a document is a valid one. Names are taken as they are written, and elements
//! nobody here knows are kept, because a document from a real system has extensions in it.

use std::borrow::Cow;

use super::{Element, Node, is_permitted, units};
use crate::Error;

/// The longest document that is read, in characters.
///
/// A large real one is a few hundred thousand. These three limits are here, and not with a caller,
/// because anything that reads a document wants to know how long that can take.
pub const MAX_LENGTH: usize = 8_000_000;
/// The most elements in one. A year of history takes a few thousand.
const MAX_ELEMENTS: usize = 200_000;
/// How deep they nest. The standard's own structure needs fewer than twenty.
const MAX_DEPTH: usize = 100;

/// The five references XML defines.
const REFERENCES: [(&str, char); 5] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
];
/// The longest name or number a reference can have before it is taken for a stray ampersand.
const LONGEST_REFERENCE: usize = 11;

/// Reads a document and returns its root.
pub(crate) fn read(source: &str) -> Result<Element<'_>, Error> {
    let length = source.chars().count();
    if length > MAX_LENGTH {
        return Err(Error::new(
            format!(
                "This document is {length} characters; this reader accepts {MAX_LENGTH}. A clinical document larger than that is a transport or export defect rather than a chart."
            ),
            0,
        ));
    }
    let mut reader = Reader {
        rest: source,
        offset: 0,
        elements: 0,
        depth: 0,
    };
    // Some systems start a UTF-8 file with a byte-order mark.
    reader.eat("\u{FEFF}");

    reader.skip_around_root()?;
    if reader.rest.starts_with("<!DOCTYPE") {
        return Err(reader.error("This document carries a DOCTYPE. A clinical document has no use for one, and it is refused rather than ignored."));
    }
    let root = reader.element()?;
    reader.skip_around_root()?;
    if reader.rest.is_empty() {
        Ok(root)
    } else {
        Err(reader.error("Content after the root element"))
    }
}

struct Reader<'a> {
    /// What has not been read yet.
    rest: &'a str,
    /// Where that starts, in UTF-16 units.
    offset: usize,
    elements: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    fn error(&self, message: impl Into<Cow<'static, str>>) -> Error {
        Error::new(message, self.offset)
    }

    /// Moves past the next `bytes`, which end where something was found, and returns them.
    fn take(&mut self, bytes: usize) -> &'a str {
        let (taken, rest) = self.rest.split_at(bytes);
        self.rest = rest;
        self.offset += units(taken);
        taken
    }

    /// Moves past `expected` when it comes next.
    fn eat(&mut self, expected: &str) -> bool {
        let next = self.rest.starts_with(expected);
        if next {
            self.take(expected.len());
        }
        next
    }

    fn skip_space(&mut self) {
        let rest = self.rest.trim_start_matches([' ', '\t', '\n', '\r']);
        self.take(self.rest.len() - rest.len());
    }

    /// The text up to `end`, moving past both, or `None` when there is no `end`.
    fn until(&mut self, end: &str) -> Option<&'a str> {
        let taken = self.rest.find(end).map(|at| self.take(at))?;
        self.take(end.len());
        Some(taken)
    }

    /// Moves past a comment or a processing instruction when one comes next.
    fn skip_aside(&mut self) -> Result<bool, Error> {
        for (start, end, what) in [
            ("<!--", "-->", "comment"),
            ("<?", "?>", "processing instruction"),
        ] {
            if self.rest.starts_with(start) {
                return match self.until(end) {
                    Some(_) => Ok(true),
                    None => Err(self.error(format!("Unterminated {what}"))),
                };
            }
        }
        Ok(false)
    }

    fn skip_around_root(&mut self) -> Result<(), Error> {
        loop {
            self.skip_space();
            if !self.skip_aside()? {
                return Ok(());
            }
        }
    }

    fn element(&mut self) -> Result<Element<'a>, Error> {
        let offset = self.offset;
        if !self.eat("<") {
            return Err(self.error("Expected an element"));
        }
        self.elements += 1;
        if self.elements > MAX_ELEMENTS {
            return Err(self.error(format!(
                "This document has more than {MAX_ELEMENTS} elements, which no chart does."
            )));
        }

        let name = self.name("element name")?;
        let attributes = self.attributes()?;
        let children = if self.eat("/>") {
            Vec::new()
        } else if self.eat(">") {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return Err(self.error(format!(
                    "This document nests more than {MAX_DEPTH} elements deep; C-CDA's own structure needs a fraction of that."
                )));
            }
            let children = self.children(name)?;
            self.depth -= 1;
            children
        } else {
            return Err(self.error(format!("Malformed start tag for <{name}>")));
        };
        Ok(Element {
            name,
            attributes,
            children,
            offset,
        })
    }

    fn attributes(&mut self) -> Result<Vec<(&'a str, Cow<'a, str>)>, Error> {
        let mut attributes = Vec::new();
        loop {
            self.skip_space();
            if self.rest.is_empty() || self.rest.starts_with(['>', '/']) {
                return Ok(attributes);
            }
            let name = self.name("attribute name")?;
            self.skip_space();
            if !self.eat("=") {
                return Err(self.error(format!("Attribute {name} has no value")));
            }
            self.skip_space();
            let quote = if self.eat("\"") {
                "\""
            } else if self.eat("'") {
                "'"
            } else {
                return Err(self.error(format!("Attribute {name} is not quoted")));
            };
            let start = self.offset;
            let Some(value) = self.until(quote) else {
                return Err(self.error(format!("Unterminated value for {name}")));
            };
            attributes.push((name, resolved(value, start)?));
        }
    }

    fn children(&mut self, parent: &str) -> Result<Vec<Node<'a>>, Error> {
        let mut children = Vec::new();
        loop {
            let start = self.offset;
            let text = self.take(self.rest.find('<').unwrap_or(self.rest.len()));
            if !text.is_empty() {
                children.push(Node::Text(resolved(text, start)?));
            }
            if self.rest.is_empty() {
                return Err(self.error(format!("<{parent}> is never closed")));
            }

            let start = self.offset;
            if self.eat("</") {
                let name = self.name("closing tag")?;
                self.skip_space();
                if !self.eat(">") {
                    return Err(self.error(format!("Malformed closing tag for <{parent}>")));
                }
                if name != parent {
                    return Err(Error::new(
                        format!("<{parent}> is closed by </{name}>"),
                        start,
                    ));
                }
                return Ok(children);
            }
            if self.skip_aside()? {
                continue;
            }
            if self.eat("<![CDATA[") {
                // Taken as it is: this is how XML quotes text that is not to be read as XML.
                let Some(text) = self.until("]]>") else {
                    return Err(Error::new("Unterminated CDATA section", start));
                };
                children.push(Node::Text(Cow::Borrowed(text)));
            } else if self.rest.starts_with("<!") {
                return Err(self.error(
                    "A declaration does not belong inside an element, and none is read here.",
                ));
            } else {
                children.push(Node::Element(self.element()?));
            }
        }
    }

    /// Wider than XML allows. Refusing a document over the name of an element is not this reader's job.
    fn name(&mut self, what: &str) -> Result<&'a str, Error> {
        let end = self
            .rest
            .find(|c: char| {
                !(c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.') || c >= '\u{C0}')
            })
            .unwrap_or(self.rest.len());
        if end == 0 {
            return Err(self.error(format!("Expected {what}")));
        }
        Ok(self.take(end))
    }
}

/// Text with its references replaced by what they stand for. `offset` is where the text starts.
fn resolved(text: &str, mut offset: usize) -> Result<Cow<'_, str>, Error> {
    let Some((before, mut rest)) = text.split_once('&') else {
        return Ok(Cow::Borrowed(text));
    };
    let mut out = String::with_capacity(text.len());
    out.push_str(before);
    offset += units(before);
    loop {
        let (name, after) = rest
            .split_once(';')
            .filter(|(name, _)| name.len() <= LONGEST_REFERENCE)
            .ok_or_else(|| Error::new("Unterminated entity reference", offset))?;
        out.push(character(name).map_err(|message| Error::new(message, offset))?);
        offset += units(name) + 2;

        let Some((before, next)) = after.split_once('&') else {
            out.push_str(after);
            return Ok(Cow::Owned(out));
        };
        out.push_str(before);
        offset += units(before);
        rest = next;
    }
}

/// What `&name;` stands for.
fn character(name: &str) -> Result<char, String> {
    let Some(number) = name.strip_prefix('#') else {
        return REFERENCES
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, character)| *character)
            .ok_or_else(|| {
                format!("Unknown entity &{name};. Only the five that XML defines are read.")
            });
    };
    let (digits, base) = match number.strip_prefix(['x', 'X']) {
        Some(digits) => (digits, 16),
        None => (number, 10),
    };
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(base)) {
        return Err(format!("Character reference &{name}; is not a number"));
    }
    u32::from_str_radix(digits, base)
        .ok()
        .and_then(char::from_u32)
        .filter(|character| is_permitted(*character))
        .ok_or_else(|| {
            format!("Character reference &{name}; names a code point XML does not permit")
        })
}
