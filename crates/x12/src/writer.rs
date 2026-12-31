//! The envelope writer: transaction bodies in, a wrapped interchange out.
//!
//! The mappers in this crate produce only the segments between ST and SE. They never write an ISA,
//! never choose a control number and never count anything. SE01, GE01 and IEA01 are all computed here
//! from what was actually emitted, so a mapping bug can produce a wrong claim but it cannot produce a
//! malformed envelope.

use jiff::{Timestamp, tz::Offset};

use crate::delimiters::Delimiters;
use crate::error::Error;
use crate::format::{date6, date8, time4};
use crate::segment::{Segment, refuse_delimiters, segment, write_segment};

/// A trading partner identifier as ISA and GS want it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradingPartner {
    /// ISA05 or ISA07, e.g. `ZZ` for mutually defined, `30` for a tax id.
    pub qualifier: String,
    /// ISA06 or ISA08, up to 15 characters.
    pub id: String,
    /// GS02 or GS03. Often the same as `id`, but not required to be.
    pub application_id: String,
}

/// ISA15.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageIndicator {
    /// `P`: a live document.
    Production,
    /// `T`: keeps a test file from ever being mistaken for a live one.
    Test,
}

/// The numbers a payer's answer will be matched by.
///
/// When an 835 arrives three weeks after submission, the only thing tying a payment back to a claim is
/// a control number the submitter chose. Getting these wrong does not produce a parse error; it
/// produces money posted to the wrong claim.
///
/// They are supplied by the caller rather than generated here so that encoding stays a pure function.
/// The billing service allocates them from a durable sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlNumbers {
    /// ISA13. Nine digits, zero padded on the wire.
    pub interchange: u32,
    /// GS06 for the first group. Later groups take the next integers.
    pub group: u32,
    /// ST02 for each group's first transaction. Later transactions in the group take the next
    /// integers.
    pub transaction_start: u32,
}

const LARGEST_CONTROL_NUMBER: u32 = 999_999_999;

/// Refuses a control number that cannot be written to the wire, the first of a run or a later one.
///
/// Zero is excluded deliberately: X12 permits it, but a zero control number is almost always an
/// uninitialised counter, and an interchange numbered 0 is indistinguishable from a bug for the rest
/// of its life.
fn check_control_number(name: &str, value: u32) -> Result<(), Error> {
    if (1..=LARGEST_CONTROL_NUMBER).contains(&value) {
        return Ok(());
    }
    Err(Error::precondition(
        format!("control_numbers.{name}"),
        format!(
            "control number must be an integer from 1 to {LARGEST_CONTROL_NUMBER}, received {value}"
        ),
    ))
}

/// The interchange-level facts no transaction module owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvelopeOptions {
    /// Who is sending.
    pub sender: TradingPartner,
    /// Who it is for.
    pub receiver: TradingPartner,
    /// Live or test.
    pub usage: UsageIndicator,
    /// The numbers to write it under.
    pub control_numbers: ControlNumbers,
    /// The separators to write it with.
    pub delimiters: Delimiters,
}

/// One transaction set to be wrapped. Body segments only, no ST and no SE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionDraft {
    /// ST01.
    pub set_identifier: String,
    /// ST03, the implementation convention reference.
    pub implementation_convention: String,
    /// The body.
    pub segments: Vec<Segment>,
}

/// One functional group to be wrapped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionalGroupDraft {
    /// GS01, e.g. `HC`, `HB`, `HP`, `FA`.
    pub functional_identifier: String,
    /// GS08, e.g. `005010X222A1`.
    pub version: String,
    /// What it carries.
    pub transactions: Vec<TransactionDraft>,
}

/// Everything the writer needs, with nothing derivable left to the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterchangeDraft<'a> {
    /// The envelope's own facts.
    pub options: &'a EnvelopeOptions,
    /// Stamped into ISA09, ISA10, GS04 and GS05. Supplied, never read from a clock.
    pub created: Timestamp,
    /// What it carries.
    pub groups: Vec<FunctionalGroupDraft>,
}

fn check_partner(name: &str, partner: &TradingPartner) -> Result<(), Error> {
    if !(1..=15).contains(&partner.id.chars().count()) {
        return Err(Error::precondition(
            format!("{name}.id"),
            format!("the {name} interchange id must be 1 to 15 characters"),
        ));
    }
    if partner.qualifier.chars().count() != 2 {
        return Err(Error::precondition(
            format!("{name}.qualifier"),
            format!("the {name} interchange qualifier must be exactly two characters"),
        ));
    }
    Ok(())
}

/// Serializes a complete interchange.
///
/// # Errors
///
/// Rejects an empty interchange and an empty group: X12 permits neither, and a caller that produced
/// one has a bug worth surfacing before a partner's parser does. Rejects a value that would not fit
/// its field, and any value carrying a delimiter; the document is refused whole rather than emitted as
/// far as the offending element.
pub fn write_interchange(draft: &InterchangeDraft<'_>) -> Result<String, Error> {
    let EnvelopeOptions {
        sender,
        receiver,
        usage,
        control_numbers,
        delimiters,
    } = draft.options;
    let delimiters = delimiters.validated()?;

    if draft.groups.is_empty() {
        return Err(Error::precondition(
            "groups",
            "an interchange must carry at least one functional group",
        ));
    }
    check_partner("sender", sender)?;
    check_partner("receiver", receiver)?;
    check_control_number("interchange", control_numbers.interchange)?;

    let (date, time) = (
        date8(Offset::UTC.to_datetime(draft.created).date()),
        time4(draft.created),
    );
    let interchange_control = format!("{:09}", control_numbers.interchange);
    // The four partner values. The rest of the ISA is fixed, and its ISA11 and ISA16 ARE delimiter
    // characters by definition, so it is checked before they are added.
    let mut isa = segment!(
        "ISA",
        "00",
        " ".repeat(10),
        "00",
        " ".repeat(10),
        &sender.qualifier,
        format!("{:<15}", sender.id),
        &receiver.qualifier,
        format!("{:<15}", receiver.id),
    );
    refuse_delimiters(&isa, delimiters, 0)?;
    isa.elements.extend(
        segment!(
            "ISA",
            date6(draft.created),
            &time,
            delimiters.repetition.to_string(),
            "00501",
            &interchange_control,
            "0",
            match usage {
                UsageIndicator::Production => "P",
                UsageIndicator::Test => "T",
            },
            delimiters.component.to_string(),
        )
        .elements,
    );

    let mut written = Vec::new();
    // Both runs of numbers have an end, because one without works out the number after the one it
    // gives, and the largest has none.
    for ((index, group), group_control) in draft
        .groups
        .iter()
        .enumerate()
        .zip(control_numbers.group..=u32::MAX)
    {
        if group.transactions.is_empty() {
            return Err(Error::precondition(
                format!("groups.{index}.transactions"),
                "a functional group must carry at least one transaction set",
            ));
        }
        check_control_number("group", group_control)?;
        let group_control = group_control.to_string();
        written.push(segment!(
            "GS",
            &group.functional_identifier,
            &sender.application_id,
            &receiver.application_id,
            &date,
            &time,
            &group_control,
            "X",
            &group.version,
        ));
        for (transaction, control) in group
            .transactions
            .iter()
            .zip(control_numbers.transaction_start..=u32::MAX)
        {
            check_control_number("transaction_start", control)?;
            // ST02 is a minimum of four characters, so short counters are zero padded.
            let control = format!("{control:04}");
            written.push(segment!(
                "ST",
                &transaction.set_identifier,
                &control,
                &transaction.implementation_convention,
            ));
            written.extend(transaction.segments.iter().cloned());
            // SE01 counts ST and SE themselves, hence the two.
            let count = transaction.segments.len() + 2;
            written.push(segment!("SE", count.to_string(), control));
        }
        let count = group.transactions.len().to_string();
        written.push(segment!("GE", count, group_control));
    }
    written.push(segment!(
        "IEA",
        draft.groups.len().to_string(),
        interchange_control
    ));

    for (index, source) in (1..).zip(&written) {
        refuse_delimiters(source, delimiters, index)?;
    }
    Ok(std::iter::once(&isa)
        .chain(&written)
        .map(|source| write_segment(source, delimiters))
        .collect())
}

/// Wraps one transaction set, which is how every encoder in this crate sends.
pub fn write_single(
    options: &EnvelopeOptions,
    created: Timestamp,
    functional_identifier: &str,
    set_identifier: &str,
    implementation: &str,
    segments: Vec<Segment>,
) -> Result<String, Error> {
    write_interchange(&InterchangeDraft {
        options,
        created,
        groups: vec![FunctionalGroupDraft {
            functional_identifier: functional_identifier.to_owned(),
            version: implementation.to_owned(),
            transactions: vec![TransactionDraft {
                set_identifier: set_identifier.to_owned(),
                implementation_convention: implementation.to_owned(),
                segments,
            }],
        }],
    })
}
