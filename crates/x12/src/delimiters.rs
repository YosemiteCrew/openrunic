use crate::error::{Error, Location};

/// X12 delimiters are per-document data, not constants.
///
/// The ISA segment is the only fixed-width segment in the standard, and it exists precisely so a
/// reader can learn the four separators before it knows how to split anything. Trading partners
/// really do vary them, so every read detects rather than assumes, and every write carries its choice
/// explicitly so a golden file is reproducible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delimiters {
    /// Separates elements within a segment. ISA character 4.
    pub element: char,
    /// Separates components within a composite element. ISA16.
    pub component: char,
    /// Separates repetitions within a repeating element. ISA11 in 5010.
    pub repetition: char,
    /// Terminates a segment. The character immediately after ISA16.
    pub segment: char,
}

/// The de facto interchange defaults, used unless a caller overrides them.
impl Default for Delimiters {
    fn default() -> Self {
        Self {
            element: '*',
            component: ':',
            repetition: '^',
            segment: '~',
        }
    }
}

/// Total length of an ISA segment including its terminator.
///
/// Fixed-width by design: 3 for the tag, 16 separators and 86 characters of padded data, then the
/// segment terminator. Anything else is a truncated or corrupted interchange, and reading on would
/// silently produce garbage delimiters.
pub const ISA_SEGMENT_LENGTH: usize = 106;

impl Delimiters {
    /// Reads the four delimiters out of a raw interchange's ISA header.
    ///
    /// # Errors
    ///
    /// Rejects, rather than guesses, when the header is short or when two separators collide.
    pub fn detect(raw: &str) -> Result<Self, Error> {
        if raw.is_empty() {
            return Err(Error::EmptyInput);
        }
        if !raw.starts_with("ISA") {
            return Err(Error::MalformedEnvelope {
                message: "the interchange does not begin with an ISA segment".into(),
                at: None,
            });
        }
        let header: Vec<char> = raw.chars().take(ISA_SEGMENT_LENGTH).collect();
        let (Some(&element), Some(&repetition), Some(&component), Some(&segment)) = (
            header.get(3),
            header.get(82),
            header.get(104),
            header.get(105),
        ) else {
            return Err(Error::MalformedEnvelope {
                message: format!(
                    "the ISA header is {} characters, expected {ISA_SEGMENT_LENGTH}",
                    header.len()
                ),
                at: Some(Location {
                    segment_index: 0,
                    segment_tag: "ISA".into(),
                    element_position: None,
                }),
            });
        };
        Self {
            element,
            component,
            repetition,
            segment,
        }
        .validated()
    }

    /// Checks that this set can tokenize unambiguously.
    ///
    /// The writer needs the same guarantee before it emits: a caller that supplies colliding
    /// separators should be told at encode time, not by a payer's parser a week later.
    ///
    /// # Errors
    ///
    /// When any two of the four are the same character.
    pub fn validated(self) -> Result<Self, Error> {
        let mut all = [self.element, self.component, self.repetition, self.segment];
        all.sort_unstable();
        if all.is_sorted_by(|a, b| a < b) {
            Ok(self)
        } else {
            Err(Error::MalformedEnvelope {
                message: "the four delimiters must be four distinct characters".into(),
                at: None,
            })
        }
    }
}
