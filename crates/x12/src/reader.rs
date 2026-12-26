//! The envelope reader: ISA, GS and ST in, a validated tree out.
//!
//! A mapper is only ever handed the segments strictly between an ST and its SE, with the counts and
//! control numbers already reconciled, so it never has to ask whether it is looking at a trailer.
//!
//! Reconciliation is not optional. SE01, GE01 and IEA01 are the standard's own checksums, and a
//! document whose counts disagree with its contents has been truncated, concatenated or re-wrapped
//! somewhere in transport. Mapping it anyway is how a payment gets posted against half a remittance.

use crate::delimiters::Delimiters;
use crate::error::{EnvelopeLevel, Error, Location};
use crate::segment::{Placed, Segment, read_segments};

/// One transaction set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    /// ST01, e.g. `837`, `835`, `277`, `999`, `270`, `271`.
    pub set_identifier: String,
    /// ST02, echoed by SE02.
    pub control_number: String,
    /// ST03, the implementation convention reference, e.g. `005010X222A1`.
    pub implementation_convention: String,
    /// The segments strictly between ST and SE.
    pub segments: Vec<Segment>,
    /// Index of the ST segment within the whole interchange, for error locations.
    pub start_index: usize,
}

impl Transaction {
    /// The body, each segment with its place in the whole interchange.
    pub(crate) fn body(&self) -> impl Iterator<Item = Placed<'_>> {
        (self.start_index + 1..)
            .zip(&self.segments)
            .map(|(index, segment)| Placed { segment, index })
    }
}

/// One functional group: GS, its transaction sets, and GE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionalGroup {
    /// GS01, e.g. `HC` for claims, `HP` for remittance, `FA` for acknowledgement.
    pub functional_identifier: String,
    /// GS02.
    pub application_sender: String,
    /// GS03.
    pub application_receiver: String,
    /// GS04.
    pub date: String,
    /// GS05.
    pub time: String,
    /// GS06, echoed by GE02.
    pub control_number: String,
    /// GS08, the version and implementation convention.
    pub version: String,
    /// What it carries.
    pub transactions: Vec<Transaction>,
}

/// A whole interchange, delimiters included so a caller can re-emit it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interchange {
    /// The separators it was written with.
    pub delimiters: Delimiters,
    /// Its header.
    pub isa: Segment,
    /// ISA13, echoed by IEA02.
    pub control_number: String,
    /// ISA15: `P` for production, `T` for test. Worth surfacing loudly.
    pub usage_indicator: String,
    /// What it carries.
    pub groups: Vec<FunctionalGroup>,
}

/// The control numbers a decoded document arrived under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlNumberEcho {
    /// ISA13.
    pub interchange: String,
    /// GS06.
    pub group: String,
    /// ST02.
    pub transaction: String,
}

impl Interchange {
    /// The first transaction set of the given type.
    ///
    /// Every decoder handles one transaction at a time, because the lifecycle services process one
    /// remittance or one acknowledgement at a time.
    ///
    /// # Errors
    ///
    /// [`Error::UnsupportedTransaction`] when the interchange does not carry one.
    pub fn transaction(&self, set_identifier: &'static str) -> Result<&Transaction, Error> {
        self.find(set_identifier)
            .map(|(transaction, _)| transaction)
    }

    fn find(
        &self,
        set_identifier: &'static str,
    ) -> Result<(&Transaction, ControlNumberEcho), Error> {
        let all = || {
            self.groups
                .iter()
                .flat_map(|group| group.transactions.iter().map(move |found| (group, found)))
        };
        all()
            .find(|(_, transaction)| transaction.set_identifier == set_identifier)
            .map(|(group, transaction)| {
                let echo = ControlNumberEcho {
                    interchange: self.control_number.clone(),
                    group: group.control_number.clone(),
                    transaction: transaction.control_number.clone(),
                };
                (transaction, echo)
            })
            .ok_or_else(|| Error::UnsupportedTransaction {
                found: all()
                    .map(|(_, transaction)| transaction.set_identifier.clone())
                    .collect(),
                expected: set_identifier,
            })
    }
}

/// Reads a whole document and hands the one transaction set a decoder understands to `map`.
pub fn decode<T>(
    raw: &str,
    set_identifier: &'static str,
    map: impl FnOnce(&Transaction, &Interchange, ControlNumberEcho) -> Result<T, Error>,
) -> Result<T, Error> {
    let interchange = read_interchange(raw)?;
    let (transaction, echo) = interchange.find(set_identifier)?;
    map(transaction, &interchange, echo)
}

/// Parses and reconciles a complete interchange.
///
/// # Errors
///
/// Fails closed: any structural problem is an error rather than a partial tree, because a caller
/// holding half an interchange has no safe move.
pub fn read_interchange(raw: &str) -> Result<Interchange, Error> {
    let delimiters = Delimiters::detect(raw)?;
    let segments = read_segments(raw, delimiters);
    let mut cursor = Cursor {
        segments: &segments,
        next: 0,
    };

    let isa = match cursor.advance() {
        Some(first) if first.tag() == "ISA" => first,
        first => {
            return Err(Error::MalformedEnvelope {
                message: "the first segment is not ISA".into(),
                at: first.map(|found| found.at(None)),
            });
        }
    };

    let mut groups = Vec::new();
    loop {
        let Some(current) = cursor.advance() else {
            return Err(Error::MalformedEnvelope {
                message: "the interchange has no IEA trailer".into(),
                at: Some(Location {
                    segment_index: segments.len().saturating_sub(1),
                    segment_tag: "ISA".into(),
                    element_position: None,
                }),
            });
        };
        match current.tag() {
            // IEA closes the interchange, so anything after it is not part of this document.
            "IEA" => {
                let control_number = isa.simple(13);
                reconcile(
                    EnvelopeLevel::Interchange,
                    control_number,
                    current,
                    groups.len(),
                )?;
                return Ok(Interchange {
                    delimiters,
                    isa: isa.segment.clone(),
                    control_number: control_number.to_owned(),
                    usage_indicator: isa.simple(15).to_owned(),
                    groups,
                });
            }
            "GS" => groups.push(read_group(&mut cursor, current)?),
            tag => {
                let message = format!("expected GS or IEA at the interchange level, found {tag}");
                return Err(unexpected(current, message, &["GS", "IEA"]));
            }
        }
    }
}

struct Cursor<'a> {
    segments: &'a [Segment],
    next: usize,
}

impl<'a> Cursor<'a> {
    fn advance(&mut self) -> Option<Placed<'a>> {
        let index = self.next;
        let segment = self.segments.get(index)?;
        self.next += 1;
        Some(Placed { segment, index })
    }
}

fn read_group(cursor: &mut Cursor<'_>, gs: Placed<'_>) -> Result<FunctionalGroup, Error> {
    let mut transactions = Vec::new();
    loop {
        let Some(current) = cursor.advance() else {
            return Err(unterminated(gs, "the functional group has no GE trailer"));
        };
        match current.tag() {
            "GE" => {
                let control_number = gs.simple(6);
                reconcile(
                    EnvelopeLevel::Group,
                    control_number,
                    current,
                    transactions.len(),
                )?;
                return Ok(FunctionalGroup {
                    functional_identifier: gs.simple(1).to_owned(),
                    application_sender: gs.simple(2).to_owned(),
                    application_receiver: gs.simple(3).to_owned(),
                    date: gs.simple(4).to_owned(),
                    time: gs.simple(5).to_owned(),
                    control_number: control_number.to_owned(),
                    version: gs.simple(8).to_owned(),
                    transactions,
                });
            }
            "ST" => transactions.push(read_transaction(cursor, current)?),
            tag => {
                let message = format!("expected ST or GE inside a functional group, found {tag}");
                return Err(unexpected(current, message, &["ST", "GE"]));
            }
        }
    }
}

fn read_transaction(cursor: &mut Cursor<'_>, st: Placed<'_>) -> Result<Transaction, Error> {
    let mut segments = Vec::new();
    loop {
        let Some(current) = cursor.advance() else {
            return Err(unterminated(st, "the transaction set has no SE trailer"));
        };
        match current.tag() {
            "SE" => {
                let control_number = st.simple(2);
                // SE01 counts every segment from ST through SE inclusive, hence the two.
                let count = segments.len() + 2;
                reconcile(EnvelopeLevel::Transaction, control_number, current, count)?;
                return Ok(Transaction {
                    set_identifier: st.simple(1).to_owned(),
                    control_number: control_number.to_owned(),
                    implementation_convention: st.simple(3).to_owned(),
                    segments,
                    start_index: st.index,
                });
            }
            tag @ ("ST" | "GE" | "IEA") => {
                let message = format!("the transaction set is not terminated by SE before {tag}");
                return Err(unexpected(current, message, &["SE"]));
            }
            _ => segments.push(current.segment.clone()),
        }
    }
}

/// Checks a trailer against its header and against what was read: control number, then count.
fn reconcile(
    level: EnvelopeLevel,
    header: &str,
    trailer: Placed<'_>,
    actual: usize,
) -> Result<(), Error> {
    if header != trailer.simple(2) {
        return Err(Error::ControlMismatch {
            level,
            header: header.to_owned(),
            trailer: trailer.simple(2).to_owned(),
        });
    }
    let count = trailer.simple(1);
    let digits = count.bytes().all(|byte| byte.is_ascii_digit());
    let declared = count.parse().ok().filter(|_| digits);
    if declared == Some(actual) {
        Ok(())
    } else {
        Err(Error::CountMismatch {
            level,
            declared,
            actual,
        })
    }
}

fn unexpected(found: Placed<'_>, message: String, expected: &'static [&'static str]) -> Error {
    Error::UnexpectedSegment {
        message,
        at: found.at(None),
        expected,
    }
}

fn unterminated(header: Placed<'_>, message: &str) -> Error {
    Error::MalformedEnvelope {
        message: message.to_owned(),
        at: Some(header.at(None)),
    }
}
