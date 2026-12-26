//! The 999 implementation acknowledgement decoder.
//!
//! A 999 answers one question: did the syntax survive? It arrives within minutes of a submission, long
//! before any payer looks at the clinical content, and a rejection here means the claim never entered
//! adjudication at all. That makes it the fastest feedback the billing system has, and the reason this
//! decoder keeps the segment and element detail rather than just the accept flag: `IK3` and `IK4` name
//! the exact place that failed, which turns "the payer rejected it" into something fixable.

use crate::error::Error;
use crate::reader::{ControlNumberEcho, Transaction, decode as decode_document};
use crate::segment::Placed;

/// IK4: one element inside a failing segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementError {
    /// IK401-1, the element's position within its segment.
    pub element_position: usize,
    /// IK401-2, the component position when the fault is inside a composite.
    pub component_position: Option<usize>,
    /// IK401-3, the occurrence when the element repeats.
    pub repeat_position: Option<usize>,
    /// IK402, the data-element reference number.
    pub reference_number: Option<String>,
    /// IK403, the implementation data element syntax error code.
    pub error_code: String,
    /// IK404, the value that was rejected. Echoed back by the acknowledger.
    pub bad_value: Option<String>,
}

/// IK3: one failing segment, with whichever of its elements were named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentError {
    /// IK301, the segment's tag.
    pub segment_id: String,
    /// IK302, its position in the transaction set, counting ST as 1.
    pub segment_position: usize,
    /// IK303, the loop it sits in.
    pub loop_identifier: Option<String>,
    /// IK304, the implementation segment syntax error code.
    pub error_code: Option<String>,
    /// Its elements.
    pub element_errors: Vec<ElementError>,
}

/// Acknowledgement codes that mean the content entered processing.
///
/// `E` is in the list on purpose: "accepted, but there were errors" means the claim is being
/// adjudicated and the errors are advisory. Treating it as a failure would stall claims that are in
/// fact being paid.
pub const ACCEPTED_CODES: &[&str] = &["A", "E", "P"];

/// AK2 and IK5: one acknowledged transaction set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionAck {
    /// AK201, e.g. `837`.
    pub set_identifier: String,
    /// AK202, echoing the ST02 we sent. The only thing that can be matched without guessing.
    pub control_number: String,
    /// AK203.
    pub implementation_convention: Option<String>,
    /// IK501: `A` accepted, `E` accepted with errors, `R` rejected.
    pub acknowledgement_code: String,
    /// IK502 through IK506.
    pub error_codes: Vec<String>,
    /// What failed.
    pub segment_errors: Vec<SegmentError>,
}

impl TransactionAck {
    /// Whether the transaction set entered processing.
    #[must_use]
    pub fn accepted(&self) -> bool {
        ACCEPTED_CODES.contains(&self.acknowledgement_code.as_str())
    }

    /// What failed, one readable line each, empty when accepted cleanly.
    #[must_use]
    pub fn faults(&self) -> Vec<String> {
        self.segment_errors
            .iter()
            .flat_map(|failed| {
                let code = failed.error_code.as_ref();
                let code = code.map(|code| format!(" ({code})")).unwrap_or_default();
                let head = format!(
                    "{} at position {}{code}",
                    failed.segment_id, failed.segment_position
                );
                if failed.element_errors.is_empty() {
                    return vec![head];
                }
                let describe = |element: &ElementError| {
                    let ElementError {
                        element_position,
                        error_code,
                        ..
                    } = element;
                    format!("{head}, element {element_position} ({error_code})")
                };
                failed.element_errors.iter().map(describe).collect()
            })
            .collect()
    }
}

/// AK9: the verdict on the functional group as a whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupAck {
    /// AK901: `A`, `E`, `P` partially accepted, `R` rejected.
    pub acknowledgement_code: String,
    /// AK902. A missing or unreadable count is zero rather than a failed parse.
    pub sets_included: usize,
    /// AK903.
    pub sets_received: usize,
    /// AK904.
    pub sets_accepted: usize,
    /// AK905 through AK909.
    pub error_codes: Vec<String>,
}

/// AK1: which functional group is being acknowledged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcknowledgedGroup {
    /// AK101, e.g. `HC`.
    pub identifier: String,
    /// AK102, echoing the GS06 we sent.
    pub control_number: String,
    /// AK103.
    pub version: Option<String>,
}

/// A decoded implementation acknowledgement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acknowledgement {
    /// The group it answers.
    pub functional_group: AcknowledgedGroup,
    /// The transaction sets it answers.
    pub transactions: Vec<TransactionAck>,
    /// The verdict on the group.
    pub group: GroupAck,
    /// What it arrived under.
    pub control_numbers: ControlNumberEcho,
}

impl Acknowledgement {
    /// Whether the group entered processing.
    #[must_use]
    pub fn accepted(&self) -> bool {
        ACCEPTED_CODES.contains(&self.group.acknowledgement_code.as_str())
    }
}

/// The implementation convention this decoder expects.
pub const IMPLEMENTATION: &str = "005010X231A1";

/// Decodes a complete 999 interchange.
///
/// # Errors
///
/// When the envelope does not reconcile, or when an error position is not a positive integer.
pub fn decode(raw: &str) -> Result<Acknowledgement, Error> {
    decode_document(raw, "999", |transaction, _, control_numbers| {
        map(transaction, control_numbers)
    })
}

/// Which loop the decoder is inside. An IK3 outside a transaction set, or an IK4 outside an IK3, is
/// about nothing and is passed over.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Loop {
    Group,
    Transaction,
    Segment,
}

fn map(
    transaction: &Transaction,
    control_numbers: ControlNumberEcho,
) -> Result<Acknowledgement, Error> {
    let mut functional_group = AcknowledgedGroup::default();
    let mut transactions: Vec<TransactionAck> = Vec::new();
    let mut group = GroupAck::default();
    let mut inside = Loop::Group;

    for current in transaction.body() {
        let open = transactions.last_mut().filter(|_| inside != Loop::Group);
        match (current.tag(), open) {
            ("AK1", _) => {
                functional_group = AcknowledgedGroup {
                    identifier: current.simple(1).to_owned(),
                    control_number: current.simple(2).to_owned(),
                    version: current.text(3),
                };
            }
            ("AK2", _) => {
                transactions.push(TransactionAck {
                    set_identifier: current.simple(1).to_owned(),
                    control_number: current.simple(2).to_owned(),
                    implementation_convention: current.text(3),
                    acknowledgement_code: String::new(),
                    error_codes: Vec::new(),
                    segment_errors: Vec::new(),
                });
                inside = Loop::Transaction;
            }
            ("IK3", Some(open)) => {
                open.segment_errors.push(SegmentError {
                    segment_id: current.simple(1).to_owned(),
                    segment_position: position(current, 2, current.simple(2))?,
                    loop_identifier: current.text(3),
                    error_code: current.text(4),
                    element_errors: Vec::new(),
                });
                inside = Loop::Segment;
            }
            ("IK4", Some(open)) if inside == Loop::Segment => {
                if let Some(failed) = open.segment_errors.last_mut() {
                    failed.element_errors.push(read_element_error(current)?);
                }
            }
            ("IK5", Some(open)) => {
                current.simple(1).clone_into(&mut open.acknowledgement_code);
                open.error_codes = codes(current, 2);
                inside = Loop::Transaction;
            }
            ("AK9", _) => {
                let count = |at| current.simple(at).parse().unwrap_or_default();
                group = GroupAck {
                    acknowledgement_code: current.simple(1).to_owned(),
                    sets_included: count(2),
                    sets_received: count(3),
                    sets_accepted: count(4),
                    error_codes: codes(current, 5),
                };
                inside = Loop::Group;
            }
            _ => {}
        }
    }

    Ok(Acknowledgement {
        functional_group,
        transactions,
        group,
        control_numbers,
    })
}

fn read_element_error(current: Placed<'_>) -> Result<ElementError, Error> {
    let part = |component| match current.component(1, component) {
        "" => Ok(None),
        value => position(current, 1, value).map(Some),
    };
    Ok(ElementError {
        element_position: position(current, 1, current.component(1, 1))?,
        component_position: part(2)?,
        repeat_position: part(3)?,
        reference_number: current.text(2),
        error_code: current.simple(3).to_owned(),
        bad_value: current.text(4),
    })
}

fn position(current: Placed<'_>, element: usize, value: &str) -> Result<usize, Error> {
    let digits = value.bytes().all(|byte| byte.is_ascii_digit());
    value
        .parse()
        .ok()
        .filter(|position| digits && *position > 0)
        .ok_or_else(|| current.invalid(element, value, "a positive integer position"))
}

/// The five error codes that start at `from`, without the blanks.
fn codes(current: Placed<'_>, from: usize) -> Vec<String> {
    (from..from + 5)
        .filter_map(|position| current.text(position))
        .collect()
}
