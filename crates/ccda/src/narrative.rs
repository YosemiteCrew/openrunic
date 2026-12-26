//! The part of a section that people read.
//!
//! A section says everything twice: in entries, for a system, and in a table, for a person. The table is
//! what a clinician is taken to have read, and it is what a receiver shows whenever it cannot make sense
//! of an entry. So both are always written from the same data.
//!
//! It carries information back as well. What an entry has no place for, such as the instructions as they
//! were written for a patient, is in the row the entry points at.

use std::cell::Cell;
use std::collections::HashMap;

use crate::xml::{Element, MAX_LENGTH};

/// What a cell with nothing in it shows. An empty one looks like a fault in the table.
const NOTHING: &str = "—";

/// A section's text: one row for each of `rows`, with the name an entry can point at it by.
pub(crate) fn table<'a>(columns: &[&'static str], rows: Vec<(String, Vec<String>)>) -> Element<'a> {
    let head = Element::new("tr").with(
        columns
            .iter()
            .map(|column| Element::new("th").with_text(*column)),
    );
    let rows = rows.into_iter().map(|(name, cells)| {
        Element::new("tr")
            .attr("ID", name)
            .with(cells.into_iter().map(|cell| {
                let cell = if cell.is_empty() {
                    NOTHING.to_owned()
                } else {
                    cell
                };
                Element::new("td").with_text(cell)
            }))
    });
    Element::new("text").with([Element::new("table")
        .attr("border", "1")
        .attr("width", "100%")
        .with([
            Element::new("thead").with([head]),
            Element::new("tbody").with(rows),
        ])])
}

/// How an entry points at its row.
pub(crate) fn reference<'a>(row: Option<&String>) -> Option<Element<'a>> {
    let row = row?;
    Some(Element::new("text").with([Element::new("reference").attr("value", format!("#{row}"))]))
}

/// The tables of a section that was read.
pub(crate) struct Narrative<'s> {
    /// The headings of each.
    heads: Vec<Vec<String>>,
    /// The cells of every row that has a name, and the place of its table in `heads`.
    rows: HashMap<&'s str, (usize, Vec<String>)>,
    /// How much text it still gives out. Entries may share a row, and this keeps what they get from a
    /// document within what a document can hold.
    left: Cell<usize>,
}

impl<'s> Narrative<'s> {
    pub fn of(section: &'s Element<'_>) -> Self {
        let cells = |row: &Element<'_>| row.elements().map(Element::text).collect();
        let tables = section
            .child("text")
            .map(|text| text.outermost("table"))
            .unwrap_or_default();
        let mut heads = Vec::new();
        let mut rows = HashMap::new();
        for (at, table) in tables.into_iter().enumerate() {
            let lines = table.outermost("tr");
            let head = lines.iter().find(|row| row.child("th").is_some());
            heads.push(head.map(|row| cells(row)).unwrap_or_default());
            rows.extend(
                lines
                    .into_iter()
                    .filter_map(|row| Some((row.get("ID")?, (at, cells(row))))),
            );
        }
        Self {
            heads,
            rows,
            left: Cell::new(MAX_LENGTH),
        }
    }

    /// What the row a statement points at has under one of these headings.
    ///
    /// `None` when it points at nothing, when its table has no such heading, and when the cell is empty.
    /// All three are ordinary in a document from somewhere else. So is a row that is not as long as the
    /// head of its table, and there is no telling which of its cells belongs under what.
    pub fn cell(&self, statement: &Element<'_>, headings: &[&str]) -> Option<String> {
        let name = statement
            .at(&["text", "reference"])?
            .get("value")?
            .strip_prefix('#')?;
        let (table, cells) = self.rows.get(name)?;
        let head = self.heads.get(*table)?;
        let column = head.iter().position(|title| {
            headings
                .iter()
                .any(|heading| title.eq_ignore_ascii_case(heading))
        })?;
        let text = cells
            .get(column)
            .filter(|text| head.len() == cells.len() && !text.is_empty() && *text != NOTHING)?;
        self.left.set(self.left.get().checked_sub(text.len())?);
        Some(text.clone())
    }
}
