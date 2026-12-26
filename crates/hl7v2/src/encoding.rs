//! The delimiters, which a message declares about itself, and the escapes that carry them as data.

use std::fmt::Write;

use crate::Error;

/// The punctuation of one message.
///
/// HL7 v2 does not fix its own. The field separator is whatever character follows `MSH`, and the
/// four after it are the component, repetition, escape and subcomponent characters. Almost every
/// message in the world says `|^~\&`, and a parser that assumes so silently mangles the one interface
/// that does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delimiters {
    /// Between fields.
    pub field: char,
    /// Between the parts of a field.
    pub component: char,
    /// Between the repeats of a field.
    pub repetition: char,
    /// Around an escape sequence.
    pub escape: char,
    /// Between the parts of a component.
    pub subcomponent: char,
}

impl Default for Delimiters {
    fn default() -> Self {
        Self {
            field: '|',
            component: '^',
            repetition: '~',
            escape: '\\',
            subcomponent: '&',
        }
    }
}

impl Delimiters {
    /// Reads the delimiters out of an MSH segment.
    ///
    /// # Errors
    ///
    /// When it is not one, is too short, or gives one character two meanings. Guessing which was
    /// meant would produce a plausible message with the wrong values in it.
    pub fn read(msh: &str) -> Result<Self, Error> {
        let declared = msh.strip_prefix("MSH").ok_or(Error::NotMsh)?;
        let declared: Vec<char> = declared.chars().take(5).collect();
        let [field, component, repetition, escape, subcomponent] = declared[..] else {
            return Err(Error::ShortMsh);
        };
        let mut distinct = declared.clone();
        distinct.sort_unstable();
        distinct.dedup();
        if distinct.len() != declared.len() {
            return Err(Error::RepeatedDelimiter(declared.into_iter().collect()));
        }
        Ok(Self {
            field,
            component,
            repetition,
            escape,
            subcomponent,
        })
    }

    /// `MSH-2`: everything but the field separator.
    pub(crate) fn encoding_characters(self) -> String {
        [
            self.component,
            self.repetition,
            self.escape,
            self.subcomponent,
        ]
        .into_iter()
        .collect()
    }

    /// Escapes a value so that it can carry the delimiters, and the ends of segments, as data.
    ///
    /// The delimiters are the obvious half. A raw carriage return ends the segment it is in and
    /// starts another, so a name or a lot number with one in it would become segments the sender
    /// never wrote. A line feed does the same, because half the world's senders use it and
    /// [`Message::parse`](crate::Message::parse) accepts both. The standard's own answer is a
    /// hexadecimal escape, which [`Delimiters::unescape`] turns back into the same character.
    #[must_use]
    pub fn escape(self, value: &str) -> String {
        let mut escaped = String::with_capacity(value.len());
        for character in value.chars() {
            let code = match character {
                _ if character == self.field => "F",
                _ if character == self.component => "S",
                _ if character == self.subcomponent => "T",
                _ if character == self.repetition => "R",
                _ if character == self.escape => "E",
                '\r' => "X0D",
                '\n' => "X0A",
                _ => {
                    escaped.push(character);
                    continue;
                }
            };
            // Writing to a string cannot fail.
            let _ = write!(escaped, "{0}{code}{0}", self.escape);
        }
        escaped
    }

    /// Resolves escape sequences.
    ///
    /// One it does not know is left exactly as it arrived. `\Zxyz\` is somebody's local extension,
    /// and a value silently missing a run of characters is far worse for the person reading the chart
    /// than one carrying a sequence they can look up. One that never ends is left too.
    #[must_use]
    pub fn unescape(self, value: &str) -> String {
        let mut resolved = String::with_capacity(value.len());
        let mut rest = value;
        while let Some((before, after)) = rest.split_once(self.escape) {
            let Some((sequence, remaining)) = after.split_once(self.escape) else {
                break;
            };
            resolved.push_str(before);
            match self.resolve(sequence) {
                Some(text) => resolved.push_str(&text),
                None => resolved.extend(
                    [self.escape]
                        .into_iter()
                        .chain(sequence.chars())
                        .chain([self.escape]),
                ),
            }
            rest = remaining;
        }
        resolved.push_str(rest);
        resolved
    }

    fn resolve(self, sequence: &str) -> Option<String> {
        let character = match sequence {
            "F" => self.field,
            "S" => self.component,
            "T" => self.subcomponent,
            "R" => self.repetition,
            "E" => self.escape,
            // The line break of a formatted-text field, which is what makes a long result readable.
            ".br" => '\n',
            // Bytes, which is how a sender carries a character its own encoding could not name.
            _ => return hex(sequence.strip_prefix('X')?),
        };
        Some(character.into())
    }
}

/// `0D0A` as the characters it names.
fn hex(digits: &str) -> Option<String> {
    let digits = digits.chars().map(|digit| digit.to_digit(16));
    let digits: Vec<_> = digits.collect::<Option<_>>()?;
    let (bytes, []) = digits.as_chunks() else {
        return None;
    };
    let characters = bytes
        .iter()
        .map(|[high, low]| char::from_u32(high * 16 + low));
    characters
        .collect::<Option<String>>()
        .filter(|text| !text.is_empty())
}
