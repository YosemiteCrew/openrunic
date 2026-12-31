//! What a form looks like on paper.
//!
//! It is not the page from the screen in black and white. Paper has pages, so a break its author asked
//! for is a block of its own: a consent whose signature lands alone on the third page has to be printed
//! again. Paper has nothing to type into, so a signature is a line to sign on. And a group is a table,
//! because labels and answers one under the other are hard to read for three medicines and useless for
//! ten.

use crate::{Field, Form, Kind};

/// How many lines an empty table has to write on, unless the group asks for more.
const EMPTY_LINES: usize = 3;

/// One thing on the paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Block<'a> {
    /// What follows starts a new page.
    PageBreak,
    /// A heading.
    Heading {
        /// What it says.
        text: &'a str,
        /// How deep it is, from 1.
        level: u8,
    },
    /// Instructions, or the text of a consent.
    Paragraph(&'a str),
    /// A field with its answer beside it, or a place to write one.
    Answer(&'a Field, Style),
    /// A line to sign on, and one for the date.
    Signature(&'a Field),
    /// A group, with a column for each of its fields.
    Table {
        /// The group.
        group: &'a Field,
        /// How many lines there are to write on when nothing is filled in.
        empty_lines: usize,
    },
}

/// How much room an answer needs, and in what form it is printed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Style {
    /// On the line of its label.
    Inline,
    /// On lines of its own.
    Lines,
    /// A box to tick, and not the word "true".
    TickBox,
    /// A list.
    List,
}

impl Form {
    /// The form on paper, from top to bottom.
    #[must_use]
    pub fn paper(&self) -> Vec<Block<'_>> {
        self.definition().fields.iter().flat_map(blocks).collect()
    }
}

fn blocks(field: &Field) -> impl Iterator<Item = Block<'_>> {
    let breaks = field
        .layout
        .as_ref()
        .is_some_and(|layout| layout.page_break_before);
    let block = match &field.kind {
        Kind::SectionHeader { .. } => Block::Heading {
            text: &field.label,
            level: field.heading_level(),
        },
        Kind::StaticText { text } => Block::Paragraph(text),
        Kind::Signature { .. } => Block::Signature(field),
        Kind::RepeatingGroup { min_repeats, .. } => Block::Table {
            group: field,
            empty_lines: min_repeats.unwrap_or(0).max(EMPTY_LINES),
        },
        Kind::Boolean => Block::Answer(field, Style::TickBox),
        Kind::LongText { .. } => Block::Answer(field, Style::Lines),
        Kind::MultiSelect { .. } => Block::Answer(field, Style::List),
        _ => Block::Answer(field, Style::Inline),
    };
    breaks
        .then_some(Block::PageBreak)
        .into_iter()
        .chain([block])
}
