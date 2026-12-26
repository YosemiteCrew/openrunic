//! The low-level document model: a segment is a tag plus positional elements, and an element is
//! either simple or composite.
//!
//! This layer knows nothing about claims, remittances or loops. Envelope and tokenization bugs live
//! here, where they are cheap to test exhaustively, and never reach the transaction modules, which
//! only ever see already-validated segments.

use chrono::NaiveDate;

use crate::delimiters::Delimiters;
use crate::error::{Error, Location};
use crate::format::{Cents, parse_amount, parse_date, parse_number};

/// A simple element is a string; a composite is its ordered components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Element {
    /// One value.
    Simple(String),
    /// Several, in order.
    Composite(Vec<String>),
}

impl Element {
    fn components(&self) -> &[String] {
        match self {
            Self::Simple(value) => std::slice::from_ref(value),
            Self::Composite(components) => components,
        }
    }
}

impl From<&str> for Element {
    fn from(value: &str) -> Self {
        Self::Simple(value.to_owned())
    }
}

impl From<&String> for Element {
    fn from(value: &String) -> Self {
        Self::Simple(value.clone())
    }
}

impl From<String> for Element {
    fn from(value: String) -> Self {
        Self::Simple(value)
    }
}

impl From<Vec<String>> for Element {
    fn from(components: Vec<String>) -> Self {
        Self::Composite(components)
    }
}

impl<const N: usize> From<[&str; N]> for Element {
    fn from(components: [&str; N]) -> Self {
        Self::Composite(components.map(str::to_owned).to_vec())
    }
}

/// One X12 segment. Elements are positional, so absence matters and is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// The segment's name, e.g. `NM1`.
    pub tag: String,
    /// Its elements, in order.
    pub elements: Vec<Element>,
}

/// Builds a [`Segment`] from a tag and anything that converts to an [`Element`].
macro_rules! segment {
    ($tag:expr $(, $element:expr)* $(,)?) => {
        $crate::segment::Segment {
            tag: $tag.to_owned(),
            elements: vec![$($crate::segment::Element::from($element)),*],
        }
    };
}
pub(crate) use segment;

impl Segment {
    /// Reads the element at `position`, one-based to match how the standard names them, so `NM103` is
    /// position 3.
    ///
    /// An absent element reads as empty, because X12 does not distinguish "omitted" from "present but
    /// empty" and pretending it does would push a meaningless branch into every mapper. A composite
    /// yields its first component.
    #[must_use]
    pub fn simple(&self, position: usize) -> &str {
        self.component(position, 1)
    }

    /// Reads one component of a composite element, both indices one-based.
    #[must_use]
    pub fn component(&self, position: usize, component: usize) -> &str {
        position
            .checked_sub(1)
            .and_then(|index| self.elements.get(index))
            .and_then(|element| element.components().get(component.checked_sub(1)?))
            .map_or("", String::as_str)
    }
}

/// Refuses a segment whose values contain a delimiter.
///
/// X12 has no escape mechanism. A separator inside an element IS a separator, so a member id of `A*B`
/// does not produce an element containing an asterisk: it produces two elements, and every element
/// after it shifts left. On an 837P that moves NM109 into NM108's position and the claim is submitted
/// for whatever identifier lands there; a `~` does the same one level up and invents a segment.
///
/// So the only two honest answers are refuse or mangle, and this refuses. A claim that cannot be
/// encoded is a work item; a claim encoded for somebody else's member id is a payment.
///
/// The repetition separator is deliberately allowed. This codec never splits a segment on it, so it
/// shifts nothing, and real payer documents use it: EB03 on a 271 carries repeated service type codes
/// that way.
pub fn refuse_delimiters(
    source: &Segment,
    delimiters: Delimiters,
    segment_index: usize,
) -> Result<(), Error> {
    let offending = |value: &str| {
        [
            ("element", delimiters.element),
            ("component", delimiters.component),
            ("segment", delimiters.segment),
        ]
        .into_iter()
        .find_map(|(name, separator)| value.contains(separator).then_some(name))
    };
    let at = |element_position| Location {
        segment_index,
        segment_tag: source.tag.clone(),
        element_position,
    };

    if offending(&source.tag).is_some() {
        return Err(Error::InvalidElement {
            message: format!(
                "the segment tag \"{}\" contains an X12 delimiter",
                source.tag
            ),
            at: at(None),
            value: source.tag.clone(),
            expected: "a tag free of the active delimiters".into(),
        });
    }
    for (position, element) in (1..).zip(&source.elements) {
        for value in element.components() {
            if let Some(name) = offending(value) {
                return Err(Error::InvalidElement {
                    message: format!(
                        "element {position} of {} contains the {name} delimiter, which would split it into fields this document does not mean",
                        source.tag
                    ),
                    at: at(Some(position)),
                    value: value.clone(),
                    expected: "a value free of the active delimiters".into(),
                });
            }
        }
    }
    Ok(())
}

/// Serializes one segment.
///
/// Trailing empty elements are dropped, which is not cosmetic: X12 treats a trailing separator run as
/// noise and several payers' parsers reject it.
///
/// Its input is not checked for delimiters; [`write_interchange`](crate::write_interchange) does that
/// for every segment before any of them is serialized.
#[must_use]
pub fn write_segment(source: &Segment, delimiters: Delimiters) -> String {
    let component = delimiters.component.to_string();
    let mut rendered: Vec<String> = source
        .elements
        .iter()
        .map(|element| element.components().join(&component))
        .collect();
    let used = rendered.iter().rposition(|value| !value.is_empty());
    rendered.truncate(used.map_or(0, |last| last + 1));

    let mut out = source.tag.clone();
    for value in rendered {
        out.push(delimiters.element);
        out.push_str(&value);
    }
    out.push(delimiters.segment);
    out
}

/// Splits a raw document into segments.
///
/// Line breaks around segments are discarded: partners routinely pretty-print with a newline after
/// each terminator. A segment may be indented with tabs and spaces, but only the line break itself is
/// stripped from the end, because a trailing space inside a fixed-width ISA is data.
///
/// The ISA is exempted from component splitting. It has no composite elements by definition, and ISA16
/// carries the component separator itself as a literal value.
#[must_use]
pub fn read_segments(raw: &str, delimiters: Delimiters) -> Vec<Segment> {
    raw.split(delimiters.segment)
        .map(|chunk| {
            chunk
                .trim_start_matches(['\r', '\n', '\t', ' '])
                .trim_end_matches(['\r', '\n'])
        })
        .filter(|chunk| !chunk.is_empty())
        .map(|chunk| {
            let mut parts = chunk.split(delimiters.element);
            let tag = parts.next().unwrap_or_default().to_owned();
            let fixed_width = tag == "ISA";
            let elements = parts
                .map(|value| {
                    if !fixed_width && value.contains(delimiters.component) {
                        let components = value.split(delimiters.component);
                        Element::Composite(components.map(str::to_owned).collect())
                    } else {
                        Element::from(value)
                    }
                })
                .collect();
            Segment { tag, elements }
        })
        .collect()
}

/// A segment and where it sits in the interchange, which is what a decoder reads from.
#[derive(Clone, Copy)]
pub struct Placed<'a> {
    pub segment: &'a Segment,
    pub index: usize,
}

impl<'a> Placed<'a> {
    pub fn tag(self) -> &'a str {
        &self.segment.tag
    }

    pub fn simple(self, position: usize) -> &'a str {
        self.segment.simple(position)
    }

    pub fn component(self, position: usize, component: usize) -> &'a str {
        self.segment.component(position, component)
    }

    /// The element's text, or `None` when it carries no data.
    pub fn text(self, position: usize) -> Option<String> {
        non_empty(self.simple(position))
    }

    pub fn at(self, element_position: Option<usize>) -> Location {
        Location {
            segment_index: self.index,
            segment_tag: self.segment.tag.clone(),
            element_position,
        }
    }

    /// Refuses `value`, found at `position`, as not being what the element carries.
    pub fn invalid(self, position: usize, value: &str, expected: &str) -> Error {
        Error::InvalidElement {
            message: format!("expected {expected}"),
            at: self.at(Some(position)),
            value: value.to_owned(),
            expected: expected.to_owned(),
        }
    }

    /// Parses an element that may be left out. Present but unreadable is an error, never a blank.
    fn parsed<T>(
        self,
        position: usize,
        parse: fn(&str) -> Option<T>,
        expected: &str,
    ) -> Result<Option<T>, Error> {
        match self.simple(position) {
            "" => Ok(None),
            value => parse(value)
                .map(Some)
                .ok_or_else(|| self.invalid(position, value, expected)),
        }
    }

    pub fn amount(self, position: usize) -> Result<Option<Cents>, Error> {
        self.parsed(position, parse_amount, "a monetary amount")
    }

    pub fn required_amount(self, position: usize) -> Result<Cents, Error> {
        self.amount(position)?
            .ok_or_else(|| self.invalid(position, "", "a monetary amount"))
    }

    pub fn number(self, position: usize) -> Result<Option<f64>, Error> {
        self.parsed(position, parse_number, "a number")
    }

    pub fn date(self, position: usize) -> Result<Option<NaiveDate>, Error> {
        self.parsed(position, parse_date, "a real date written CCYYMMDD")
    }

    /// Parses `value`, one part of the element at `position`, as a date.
    pub fn date_in(self, position: usize, value: &str) -> Result<NaiveDate, Error> {
        parse_date(value)
            .ok_or_else(|| self.invalid(position, value, "a real date written CCYYMMDD"))
    }

    /// The name an NM1 carries: `FAMILY, GIVEN` for a person, the organisation's name otherwise.
    pub fn party_name(self) -> String {
        [self.simple(3), self.simple(4)]
            .into_iter()
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub fn non_empty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_owned())
}
