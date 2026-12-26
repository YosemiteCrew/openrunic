//! The 277 claim status decoder.
//!
//! A 277 is what moves a claim off "submitted". It says, per claim, whether the thing was accepted into
//! adjudication or thrown back. The lifecycle needs exactly two things from it: which of our claims it
//! is talking about, and whether that claim advanced or stalled.
//!
//! The hierarchical levels are flattened rather than reproduced. The tree exists to avoid repeating the
//! payer and provider on every claim, and nothing downstream cares about the tree itself.

use chrono::NaiveDate;

use crate::domain::ServiceDates;
use crate::error::Error;
use crate::format::Cents;
use crate::reader::{ControlNumberEcho, Transaction, decode as decode_document};
use crate::segment::{Placed, non_empty};

/// One STC composite: the category, the status, and who it is about.
///
/// A segment holds up to three, in STC01, STC10 and STC11, and they share everything else in it. The
/// later ones are where a payer says what exactly is wrong: the first that a claim lacks information,
/// the second that it is the date of service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// The first component, the health-care claim status category code, e.g. `A2`, `A3`.
    pub category_code: String,
    /// The second, the status code that narrows the category.
    pub status_code: String,
    /// The third, the entity the status is about, when the payer names one.
    pub entity_code: Option<String>,
    /// STC02.
    pub effective_date: Option<NaiveDate>,
    /// STC03: `WQ` accept, `U` reject.
    pub action_code: Option<String>,
    /// STC04, the amount the status refers to.
    pub amount: Option<Cents>,
    /// STC05, what has been paid so far.
    pub paid: Option<Cents>,
    /// STC12, the payer's free-text explanation.
    pub free_text: Option<String>,
}

/// Category codes that mean the claim did not advance.
///
/// `A3` unprocessable, `A4` not found, `A6` missing information, `A7` invalid information and `A8` a
/// relational-field error are all "we did not adjudicate this, fix it and send it again". Anything
/// unrecognised is treated as accepted, because stalling a claim on a code we do not know would be
/// worse than letting the next status correct it.
pub const REJECTION_CATEGORY_CODES: &[&str] = &["A3", "A4", "A6", "A7", "A8"];

impl Status {
    /// Whether this status means the claim has to be fixed and sent again.
    #[must_use]
    pub fn is_rejection(&self) -> bool {
        REJECTION_CATEGORY_CODES.contains(&self.category_code.as_str())
    }
}

/// One claim's status, keyed by the control number we sent in CLM01.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaimStatus {
    /// TRN02 at the patient level, echoing the 837's CLM01.
    pub patient_control_number: String,
    /// Who the claim is for.
    pub patient_name: Option<String>,
    /// `REF*1K`, the payer's own claim control number once it has one.
    pub payer_control_number: Option<String>,
    /// What the payer said, in order.
    pub statuses: Vec<Status>,
    /// `DTP*472`. A range keeps both ends. The claim's own dates come before those of its lines, so
    /// the first is kept.
    pub service_dates: Option<ServiceDates>,
}

impl ClaimStatus {
    /// Whether the claim advanced.
    ///
    /// Derived from the category codes rather than reported by the payer, because the payer reports a
    /// code and the lifecycle needs a decision.
    #[must_use]
    pub fn accepted(&self) -> bool {
        self.rejection().is_none()
    }

    /// The first rejecting status, which is what a biller needs to act on.
    #[must_use]
    pub fn rejection(&self) -> Option<&Status> {
        self.statuses.iter().find(|status| status.is_rejection())
    }
}

/// An NM1 party reduced to what the status report actually needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entity {
    /// Its name.
    pub name: String,
    /// NM109.
    pub identifier: Option<String>,
}

/// A decoded claim acknowledgement or status response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusReport {
    /// BHT02: `08` status response, `11` response, `13` request.
    pub transaction_purpose: String,
    /// BHT03, the sender's reference for this batch.
    pub reference_identification: String,
    /// BHT04.
    pub created: Option<NaiveDate>,
    /// Who is reporting.
    pub information_source: Option<Entity>,
    /// Who it is reported to.
    pub information_receiver: Option<Entity>,
    /// Who billed.
    pub billing_provider: Option<Entity>,
    /// Statuses reported above the claim level, e.g. a whole batch rejected.
    pub batch_statuses: Vec<Status>,
    /// The claims, in the order the payer sent them.
    pub claims: Vec<ClaimStatus>,
    /// What it arrived under.
    pub control_numbers: ControlNumberEcho,
}

/// The implementation convention this decoder expects.
pub const IMPLEMENTATION: &str = "005010X214";

/// Decodes a complete 277 interchange.
///
/// # Errors
///
/// When the envelope does not reconcile, or when a date or an amount is present and unreadable.
pub fn decode(raw: &str) -> Result<StatusReport, Error> {
    decode_document(raw, "277", |transaction, _, control_numbers| {
        map(transaction, control_numbers)
    })
}

fn map(
    transaction: &Transaction,
    control_numbers: ControlNumberEcho,
) -> Result<StatusReport, Error> {
    let mut report = StatusReport {
        transaction_purpose: String::new(),
        reference_identification: String::new(),
        created: None,
        information_source: None,
        information_receiver: None,
        billing_provider: None,
        batch_statuses: Vec::new(),
        claims: Vec::new(),
        control_numbers,
    };
    // HL03: 20 source, 21 receiver, 19 provider, PT patient.
    let mut level = "";

    for current in transaction.body() {
        let claim = report.claims.last_mut().filter(|_| level == "PT");
        match (current.tag(), claim) {
            ("BHT", _) => {
                current
                    .simple(2)
                    .clone_into(&mut report.transaction_purpose);
                current
                    .simple(3)
                    .clone_into(&mut report.reference_identification);
                report.created = current.date(4)?.or(report.created);
            }
            ("HL", _) => {
                level = current.simple(3);
                if level == "PT" {
                    report.claims.push(ClaimStatus::default());
                }
            }
            ("NM1", Some(claim)) => claim.patient_name = Some(current.party_name()),
            ("NM1", None) => {
                let entity = Some(Entity {
                    name: current.party_name(),
                    identifier: current.text(9),
                });
                match level {
                    "20" => report.information_source = entity,
                    "21" => report.information_receiver = entity,
                    "19" => report.billing_provider = entity,
                    _ => {}
                }
            }
            ("STC", Some(claim)) => claim.statuses.extend(read_statuses(current)?),
            ("STC", None) => report.batch_statuses.extend(read_statuses(current)?),
            ("TRN", Some(claim)) => {
                current
                    .simple(2)
                    .clone_into(&mut claim.patient_control_number);
            }
            ("REF", Some(claim)) if current.simple(1) == "1K" => {
                claim.payer_control_number = Some(current.simple(2).to_owned());
            }
            ("DTP", Some(claim)) if current.simple(1) == "472" => {
                let dates = read_service_dates(current)?;
                claim.service_dates.get_or_insert(dates);
            }
            _ => {}
        }
    }
    Ok(report)
}

/// The statuses of one STC: the first, and the further ones a payer had to give.
fn read_statuses(current: Placed<'_>) -> Result<Vec<Status>, Error> {
    [1, 10, 11]
        .into_iter()
        .filter(|position| *position == 1 || !current.simple(*position).is_empty())
        .map(|position| {
            Ok(Status {
                category_code: current.component(position, 1).to_owned(),
                status_code: current.component(position, 2).to_owned(),
                entity_code: non_empty(current.component(position, 3)),
                effective_date: current.date(2)?,
                action_code: current.text(3),
                amount: current.amount(4)?,
                paid: current.amount(5)?,
                free_text: current.text(12),
            })
        })
        .collect()
}

/// DTP03 is either a D8 date or an RD8 `CCYYMMDD-CCYYMMDD` range.
fn read_service_dates(current: Placed<'_>) -> Result<ServiceDates, Error> {
    let value = current.simple(3);
    if current.simple(2) == "RD8" {
        let (from, to) = value.split_once('-').unwrap_or((value, ""));
        return Ok(ServiceDates {
            from: current.date_in(3, from)?,
            to: Some(current.date_in(3, to)?),
        });
    }
    Ok(ServiceDates {
        from: current.date_in(3, value)?,
        to: None,
    })
}
