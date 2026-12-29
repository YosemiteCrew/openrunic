//! A message as segments and fields, and the off-by-one that defines the format.
//!
//! An HL7 v2 message is segments separated by carriage returns, each a segment identifier followed by
//! fields, each field made of repetitions, components and subcomponents. That much is simple. What is
//! not is MSH.
//!
//! `MSH-1` is defined to be the field separator itself, and `MSH-2` the encoding characters - so in
//! `MSH|^~\&|SENDER|...`, the text `^~\&` is field 2 and `SENDER` is field 3, even though splitting on
//! `|` puts `^~\&` first and `SENDER` second. Every other segment counts from 1 after the identifier.
//!
//! That single irregularity is behind a large share of the interface defects in this format: a parser
//! that indexes MSH like every other segment reads the sending application as the receiving one, and
//! the message still looks plausible. It is handled once, here, so no caller has to remember it.

use crate::{CodedValue, Delimiters, Error, Timestamp};

/// A message as a list of segments, in the order they arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    delimiters: Delimiters,
    segments: Vec<Segment>,
}

/// One segment, by HL7's own field numbers.
///
/// Every value is read unescaped. A field, a component or a whole segment that is not there reads as
/// empty, which is how the format itself says that nothing was sent. So does a value that was there
/// and is gone, which the format writes as two quotation marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    id: String,
    /// Still encoded, and by HL7 number: field 3 is at 3, and 0 is unused. That costs one slot and
    /// removes every `- 1`, and a `- 1` in the wrong place is the defect described above.
    fields: Vec<String>,
    delimiters: Delimiters,
}

impl Message {
    /// Reads a message of any type.
    ///
    /// The standard separates segments with a carriage return. Newlines are accepted too: a sender
    /// that uses them is out of conformance and is also most senders at some point, usually because a
    /// file went through a text editor, and refusing would lose a result over a byte nobody chose.
    ///
    /// # Errors
    ///
    /// When it is empty, does not declare its delimiters, has a segment with no name, or is followed by
    /// another message, whose segments would be taken for its own.
    pub fn parse(raw: &str) -> Result<Self, Error> {
        let mut lines = lines(raw).peekable();
        let delimiters = Delimiters::read(lines.peek().ok_or(Error::Empty)?)?;
        let segments = lines.zip(1..).map(|(line, position)| {
            let segment = Segment::parse(line, delimiters).ok_or(Error::NoIdentifier(position))?;
            if position > 1 && segment.id == "MSH" {
                return Err(Error::SecondMessage(position));
            }
            Ok(segment)
        });
        Ok(Self {
            segments: segments.collect::<Result<_, _>>()?,
            delimiters,
        })
    }

    pub(crate) fn new(segments: Vec<Segment>) -> Self {
        Self {
            delimiters: Delimiters::default(),
            segments,
        }
    }

    /// The punctuation the message declared.
    #[must_use]
    pub const fn delimiters(&self) -> Delimiters {
        self.delimiters
    }

    /// Every segment, in order.
    #[must_use]
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Every segment with this identifier, in order.
    pub fn all<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Segment> {
        self.segments.iter().filter(move |segment| segment.id == id)
    }

    /// The first segment with this identifier.
    #[must_use]
    pub fn first(&self, id: &str) -> Option<&Segment> {
        self.segments.iter().find(|segment| segment.id == id)
    }

    /// The same, or a segment with nothing in it.
    pub(crate) fn first_or_empty(&self, id: &str) -> Segment {
        self.first(id).cloned().unwrap_or_else(|| Segment {
            id: id.to_owned(),
            fields: Vec::new(),
            delimiters: self.delimiters,
        })
    }

    /// Writes the message with its own delimiters, and carriage returns between its segments.
    #[must_use]
    pub fn encode(&self) -> String {
        let segments: Vec<_> = self.segments.iter().map(Segment::encode).collect();
        segments.join("\r")
    }
}

/// The lines with something on them, without the padding around the whole message.
pub(crate) fn lines(raw: &str) -> impl Iterator<Item = &str> {
    let padding = |character: char| character.is_whitespace() || character == '\u{feff}';
    raw.trim_matches(padding)
        .split(['\r', '\n'])
        .filter(move |line| !line.trim_matches(padding).is_empty())
}

impl Segment {
    /// `None` when the line is too short to have an identifier.
    fn parse(line: &str, delimiters: Delimiters) -> Option<Self> {
        let mut starts = line.char_indices().map(|(at, _)| at).chain([line.len()]);
        let end = starts.nth(3)?;
        let id = line.get(..end)?.to_owned();
        let values = starts
            .next()
            .and_then(|start| line.get(start..))
            .unwrap_or_default();
        // MSH-1 is the separator, and pushing it in front makes every other number in this file mean
        // what the specification says it means.
        let separator = (id == "MSH").then(|| delimiters.field.to_string());
        let fields = [String::new()]
            .into_iter()
            .chain(separator)
            .chain(values.split(delimiters.field).map(str::to_owned))
            .collect();
        Some(Self {
            id,
            fields,
            delimiters,
        })
    }

    /// Builds a segment out of HL7-numbered fields, each a list of its components.
    ///
    /// Every component is data and is escaped here, so no message has to remember to.
    pub(crate) fn build(id: &str, values: &[(usize, &[&str])]) -> Self {
        let delimiters = Delimiters::default();
        let highest = values.iter().map(|(number, _)| *number).max().unwrap_or(0);
        let field = |at| match (id, at) {
            // The one field that is punctuation, and nobody supplies it.
            ("MSH", 2) => delimiters.encoding_characters(),
            _ => {
                let given = values.iter().find(|(number, _)| *number == at);
                join(given.map_or(&[], |(_, components)| components), delimiters)
            }
        };
        Self {
            id: id.to_owned(),
            fields: (0..=highest).map(field).collect(),
            delimiters,
        }
    }

    /// The three letters it starts with.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    fn raw(&self, field: usize) -> &str {
        self.fields.get(field).map_or("", String::as_str)
    }

    /// One field.
    #[must_use]
    pub fn field(&self, field: usize) -> String {
        self.value(self.raw(field))
    }

    /// One component of a field, counted from 1, so `component(5, 1)` of a PID is the family name.
    ///
    /// When the field repeats it is the first one's, so a patient sent with a maiden name as well is
    /// not given both. A field with no component separator is its own first component, which is what
    /// lets a sender write `SMITH` where the standard allows `SMITH^JOHN`.
    #[must_use]
    pub fn component(&self, field: usize, component: usize) -> String {
        let first = self.repetitions(field).next().unwrap_or_default();
        self.component_of(first, component)
    }

    /// The same, of any one of the [`repetitions`](Self::repetitions).
    pub(crate) fn component_of(&self, repetition: &str, component: usize) -> String {
        let mut components = repetition.split(self.delimiters.component);
        let value = component.checked_sub(1).and_then(|at| components.nth(at));
        self.value(value.unwrap_or_default())
    }

    fn value(&self, raw: &str) -> String {
        // The sender says that what was there is gone. It is not a value made of quotation marks.
        if raw == "\"\"" {
            String::new()
        } else {
            self.delimiters.unescape(raw)
        }
    }

    /// Every repetition of a field, as it was sent: components and escapes are still in it.
    pub fn repetitions(&self, field: usize) -> impl Iterator<Item = &str> {
        let raw = self.raw(field);
        let repeats = raw.split(self.delimiters.repetition);
        repeats.filter(move |_| !raw.is_empty())
    }

    /// One field, when there is something in it.
    pub(crate) fn text(&self, field: usize) -> Option<String> {
        some(self.field(field))
    }

    /// One component, when there is something in it.
    pub(crate) fn part(&self, field: usize, component: usize) -> Option<String> {
        some(self.component(field, component))
    }

    /// One time. Some senders put how precise it is in a second component, and the digits say that.
    pub(crate) fn time(&self, field: usize) -> Result<Option<Timestamp>, Error> {
        Timestamp::read(&self.component(field, 1))
    }

    /// `code^display^system`, the data type most fields use.
    pub(crate) fn coded(&self, field: usize) -> Option<CodedValue> {
        let value = CodedValue {
            code: self.component(field, 1),
            display: self.part(field, 2),
            system: self.part(field, 3),
        };
        (value != CodedValue::default()).then_some(value)
    }

    fn encode(&self) -> String {
        let separator = self.delimiters.field.to_string();
        let fields = if self.id == "MSH" {
            // The separator is MSH-1 and is written by being there. Writing it as a value too would
            // put two of them after MSH.
            self.fields.get(2..)
        } else {
            let last = self.fields.iter().rposition(|field| !field.is_empty());
            self.fields.get(1..=last.unwrap_or(0))
        };
        let fields = fields.unwrap_or_default().join(&separator);
        format!("{}{separator}{fields}", self.id)
    }
}

/// Escapes components and joins them, without the empty ones at the end.
///
/// `SMITH^^^^` and `SMITH` mean the same thing, and the shorter is what a receiving system's log is
/// readable in. Interior ones are kept, because `SMITH^^JR` says something `SMITH^JR` does not.
fn join(components: &[&str], delimiters: Delimiters) -> String {
    let end = components.iter().rposition(|part| !part.is_empty());
    let kept = components.iter().take(end.map_or(0, |last| last + 1));
    let escaped: Vec<_> = kept.map(|part| delimiters.escape(part)).collect();
    escaped.join(&delimiters.component.to_string())
}

fn some(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}
