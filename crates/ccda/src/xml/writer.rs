//! Writing a document another system will read.
//!
//! The same document always comes out as the same text. That is what makes two exports comparable, and a
//! signature over one worth something.

use super::{Element, Node, is_permitted};

/// Writes a document, two spaces to a level.
pub(crate) fn write(root: &Element<'_>) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    root.write(&mut out, 0);
    out.push('\n');
    out
}

impl Element<'_> {
    fn write(&self, out: &mut String, depth: usize) {
        out.push('<');
        out.push_str(self.name);
        for (name, value) in &self.attributes {
            out.push(' ');
            out.push_str(name);
            out.push_str("=\"");
            escape(value, out);
            out.push('"');
        }
        if self.children.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        let mut lines = false;
        for child in &self.children {
            match child {
                // On the line of its element: a break here would become part of the text.
                Node::Text(text) => escape(text, out),
                Node::Element(child) => {
                    lines = true;
                    start_line(out, depth + 1);
                    child.write(out, depth + 1);
                }
            }
        }
        if lines {
            start_line(out, depth);
        }
        out.push_str("</");
        out.push_str(self.name);
        out.push('>');
    }
}

fn start_line(out: &mut String, depth: usize) {
    out.push('\n');
    out.extend(std::iter::repeat_n("  ", depth));
}

/// Characters XML has no way to carry are left out. They turn up in names that came through a scanner or
/// a spreadsheet, and the alternative is a document nobody can open.
fn escape(text: &str, out: &mut String) {
    for character in text.chars().filter(|character| is_permitted(*character)) {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(character),
        }
    }
}
