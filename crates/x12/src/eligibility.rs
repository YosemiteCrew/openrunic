//! Eligibility: the 270 inquiry and the 271 answer.
//!
//! Eligibility is the cheapest possible intervention in the revenue cycle: a request that costs nothing
//! at the front desk prevents a claim that would have been denied three weeks later for inactive
//! coverage.
//!
//! The answer is not a boolean. A payer replies with a stack of EB segments that between them say: the
//! policy is active, here is the plan, here is the deductible and how much of it is met, here is the
//! copay for this service type. A front desk needs the boolean; a biller needs the stack. This keeps
//! the stack and derives the boolean, because "active" is a rule that belongs in one place.
//!
//! AAA segments are kept as first-class rejections. A payer that cannot find the member is not
//! answering "not covered", it is answering "ask again with better data", and conflating those two
//! sends a patient home who is in fact insured.

use jiff::{Timestamp, civil::Date, tz::Offset};

use crate::delimiters::Delimiters;
use crate::domain::{
    Gender, NamedParty, PersonName, SubscriberRelationship, check_npi, dated_day, demographics,
    organisation, person,
};
use crate::error::Error;
use crate::format::{Cents, date8, time4};
use crate::reader::{ControlNumberEcho, Transaction, decode as decode_document};
use crate::remittance::QualifiedDate;
use crate::segment::{Placed, Segment, segment};
use crate::writer::{EnvelopeOptions, write_single};

/// The implementation convention both halves declare.
pub const IMPLEMENTATION: &str = "005010X279A1";

/// The provider asking, loop 2100B.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// NM103.
    pub name: String,
    /// Ten digits.
    pub npi: String,
}

/// The person whose coverage is in question, loop 2100C.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscriber {
    /// NM109.
    pub member_id: String,
    /// Who they are.
    pub name: PersonName,
    /// Payers use it to disambiguate a member id.
    pub birth_date: Option<Date>,
    /// DMG03.
    pub gender: Option<Gender>,
}

/// The patient when they are not the member, loop 2100D.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependent {
    /// Who they are.
    pub name: PersonName,
    /// DMG02.
    pub birth_date: Date,
    /// DMG03.
    pub gender: Gender,
    /// INS02.
    pub relationship: SubscriberRelationship,
}

/// Everything one eligibility inquiry needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inquiry {
    /// Who is asked.
    pub payer: NamedParty,
    /// Who is asking.
    pub provider: Provider,
    /// The member.
    pub subscriber: Subscriber,
    /// The patient, when that is somebody else.
    pub dependent: Option<Dependent>,
    /// EQ01 service type codes. Empty asks about [`WHOLE_PLAN`], which is what a front desk actually
    /// wants: is this policy live today.
    pub service_type_codes: Vec<String>,
    /// `DTP*291`. The date coverage is being asked about.
    pub service_date: Option<Date>,
    /// TRN02, our reassociation key for matching the 271 back.
    pub trace_number: String,
    /// TRN03, our own identifier as the originator.
    pub originator_company_id: String,
    /// BHT03.
    pub originator_transaction_id: String,
    /// BHT04 and BHT05.
    pub created: Timestamp,
}

/// The service type code for "health benefit plan coverage", the general question.
pub const WHOLE_PLAN: &str = "30";

/// Encodes one eligibility inquiry as a complete 270 interchange.
///
/// # Errors
///
/// [`Error::EncodePrecondition`] for an inquiry no payer could answer, and anything
/// [`write_interchange`](crate::write_interchange) refuses.
pub fn encode(inquiry: &Inquiry, options: &EnvelopeOptions) -> Result<String, Error> {
    check_npi(&inquiry.provider.npi, "provider.npi")?;
    check_member(
        "an eligibility inquiry",
        &inquiry.subscriber,
        inquiry.dependent.as_ref(),
    )?;
    write_single(
        options,
        inquiry.created,
        "HS",
        "270",
        IMPLEMENTATION,
        build(inquiry),
    )
}

/// Refuses a question about a member nobody could find, or about one who is named twice.
pub(crate) fn check_member(
    question: &str,
    subscriber: &Subscriber,
    dependent: Option<&Dependent>,
) -> Result<(), Error> {
    if subscriber.member_id.is_empty() {
        return Err(Error::precondition(
            "subscriber.member_id",
            format!("{question} must carry the subscriber member id"),
        ));
    }
    if dependent.is_some_and(|found| found.relationship == SubscriberRelationship::Myself) {
        return Err(Error::precondition(
            "dependent.relationship",
            "a self-insured patient must not also be sent as a dependent",
        ));
    }
    Ok(())
}

fn build(inquiry: &Inquiry) -> Vec<Segment> {
    let Inquiry {
        payer,
        provider,
        subscriber,
        dependent,
        ..
    } = inquiry;
    let mut out = vec![
        segment!(
            "BHT",
            "0022",
            "13",
            &inquiry.originator_transaction_id,
            date8(Offset::UTC.to_datetime(inquiry.created).date()),
            time4(inquiry.created),
        ),
        segment!("HL", "1", "", "20", "1"),
        organisation("PR", &payer.name, "PI", &payer.identifier),
        segment!("HL", "2", "1", "21", "1"),
        organisation("1P", &provider.name, "XX", &provider.npi),
    ];
    let trace = segment!(
        "TRN",
        "1",
        &inquiry.trace_number,
        &inquiry.originator_company_id
    );
    let member = person("IL", &subscriber.name, None, "MI", &subscriber.member_id);
    let born = demographics(subscriber.birth_date, subscriber.gender.map(gender_code));
    // The trace goes on the level of the patient, because that is the one the payer answers about.
    if let Some(dependent) = dependent {
        out.extend([segment!("HL", "3", "2", "22", "1"), member]);
        out.extend(born);
        out.extend([
            segment!("HL", "4", "3", "23", "0"),
            trace,
            person("03", &dependent.name, None, "", ""),
        ]);
        out.extend(demographics(
            Some(dependent.birth_date),
            Some(gender_code(dependent.gender)),
        ));
        // An inquiry has its own code for somebody who is neither the spouse nor a child.
        let relationship = match dependent.relationship {
            SubscriberRelationship::Other => "34",
            known => known.code(),
        };
        out.push(segment!("INS", "N", relationship));
    } else {
        out.extend([segment!("HL", "3", "2", "22", "0"), trace, member]);
        out.extend(born);
    }

    out.extend(inquiry.service_date.map(|day| dated_day("291", day)));
    // One EQ per service type rather than one EQ with a repeating element. Both are legal; separate
    // segments survive partners whose parsers quietly ignore the repetition separator.
    if inquiry.service_type_codes.is_empty() {
        out.push(segment!("EQ", WHOLE_PLAN));
    }
    out.extend(
        inquiry
            .service_type_codes
            .iter()
            .map(|code| segment!("EQ", code)),
    );
    out
}

/// The DMG03 of an inquiry, which has no code for an unknown gender. The birth date then goes alone.
const fn gender_code(gender: Gender) -> &'static str {
    match gender {
        Gender::Unknown => "",
        known => known.code(),
    }
}

/// One EB segment: a single benefit statement.
#[derive(Debug, Clone, PartialEq)]
pub struct Benefit {
    /// EB01: `1` active coverage, `6` inactive, `A` coinsurance, `B` copay, `C` deductible.
    pub eligibility_code: String,
    /// EB02: `IND` individual, `FAM` family.
    pub coverage_level_code: Option<String>,
    /// EB03, which repeats. `30` is the whole plan.
    pub service_type_codes: Vec<String>,
    /// EB04, e.g. `HM`, `PP`, `PS`.
    pub insurance_type_code: Option<String>,
    /// EB05, the payer's own plan description.
    pub plan_description: Option<String>,
    /// EB06: `23` calendar year, `27` visit, `29` remaining.
    pub time_qualifier_code: Option<String>,
    /// EB07, a benefit amount.
    pub amount: Option<Cents>,
    /// EB08, a benefit percentage as a fraction, e.g. `0.2` for 20 percent.
    pub percent: Option<f64>,
    /// EB10, the quantity, e.g. remaining visits.
    pub quantity: Option<f64>,
    /// EB11: `Y` authorisation required, `N` not.
    pub authorization_required: Option<String>,
    /// EB12: `Y` in plan network, `N` out.
    pub in_plan_network: Option<String>,
    /// MSG segments that followed this EB.
    pub messages: Vec<String>,
}

/// EB01 codes that mean the policy is live.
///
/// `1` is plain active coverage. `2`, `3` and `4` are active coverage the payer has capitated, in full
/// or in part, and `5` is active while the payer looks into something. Treating any of them as inactive
/// would turn away patients the payer covers. The inactive ones are `6`, `7` and `8`.
pub const ACTIVE_CODES: &[&str] = &["1", "2", "3", "4", "5"];

impl Benefit {
    /// Whether this statement says the policy is live.
    #[must_use]
    pub fn is_active_coverage(&self) -> bool {
        ACTIVE_CODES.contains(&self.eligibility_code.as_str())
    }
}

/// AAA: the payer could not answer, and says what to fix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    /// AAA01: `Y` the request was valid, `N` it was not.
    pub valid_request: String,
    /// AAA03, the reject reason code.
    pub reason_code: String,
    /// AAA04, the follow-up action code, e.g. `C` correct and resubmit.
    pub follow_up_action_code: Option<String>,
}

impl Rejection {
    pub(crate) fn read(current: Placed<'_>) -> Self {
        Self {
            valid_request: current.simple(1).to_owned(),
            reason_code: current.simple(3).to_owned(),
            follow_up_action_code: current.text(4),
        }
    }
}

/// A party in the response, with whatever demographics the payer echoed back about a person.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Party {
    /// Its name.
    pub name: String,
    /// NM109. For the subscriber this is the member id.
    pub identifier: Option<String>,
    /// DMG02.
    pub birth_date: Option<Date>,
    /// DMG03.
    pub gender: Option<String>,
}

/// A decoded eligibility response.
#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    /// Who answered.
    pub payer: Party,
    /// Who asked.
    pub provider: Party,
    /// The member.
    pub subscriber: Party,
    /// The patient, when that is somebody else.
    pub dependent: Option<Party>,
    /// TRN02, echoing the trace number we sent in the 270.
    pub trace_number: Option<String>,
    /// What the payer said about the coverage.
    pub benefits: Vec<Benefit>,
    /// What it refused to answer.
    pub rejections: Vec<Rejection>,
    /// Qualified dates, e.g. `346` plan begin. Only the start of a range is kept.
    pub dates: Vec<QualifiedDate>,
    /// What it arrived under.
    pub control_numbers: ControlNumberEcho,
}

/// The front-desk answer: three facts, and a reason when the payer refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverageSummary {
    /// Whether the policy is live.
    pub active: bool,
    /// The plan.
    pub plan_description: Option<String>,
    /// The first copay quoted.
    pub copay: Option<Cents>,
    /// The first deductible quoted.
    pub deductible: Option<Cents>,
    /// Present when the payer refused rather than answered.
    pub rejection: Option<Rejection>,
}

impl Response {
    /// Whether any benefit says the coverage is live.
    #[must_use]
    pub fn active(&self) -> bool {
        self.benefits.iter().any(Benefit::is_active_coverage)
    }

    /// Reduces the response to what a check-in screen shows.
    #[must_use]
    pub fn summary(&self) -> CoverageSummary {
        let quoted = |code| {
            let found = |benefit: &&Benefit| benefit.eligibility_code == code;
            self.benefits.iter().find(found)?.amount
        };
        CoverageSummary {
            active: self.active(),
            plan_description: self
                .benefits
                .iter()
                .find(|benefit| benefit.is_active_coverage())
                .and_then(|benefit| benefit.plan_description.clone()),
            copay: quoted("B"),
            deductible: quoted("C"),
            rejection: self.rejections.first().cloned(),
        }
    }
}

/// Decodes a complete 271 interchange.
///
/// # Errors
///
/// When the envelope does not reconcile, or when an amount, a date or a quantity is present and
/// unreadable.
pub fn decode(raw: &str) -> Result<Response, Error> {
    decode_document(raw, "271", |transaction, interchange, control_numbers| {
        map(transaction, interchange.delimiters, control_numbers)
    })
}

fn map(
    transaction: &Transaction,
    delimiters: Delimiters,
    control_numbers: ControlNumberEcho,
) -> Result<Response, Error> {
    let mut response = Response {
        payer: Party::default(),
        provider: Party::default(),
        subscriber: Party::default(),
        dependent: None,
        trace_number: None,
        benefits: Vec::new(),
        rejections: Vec::new(),
        dates: Vec::new(),
        control_numbers,
    };
    // HL03: 20 payer, 21 provider, 22 subscriber, 23 dependent. The first NM1 of a level says who it
    // is about. A later one belongs to a benefit and names somebody else, such as another payer or the
    // primary care provider.
    let mut level = "";
    let mut named = false;

    for current in transaction.body() {
        match current.tag() {
            "HL" => {
                level = current.simple(3);
                named = false;
            }
            "NM1" if !named => {
                named = true;
                let party = Party {
                    name: current.party_name(),
                    identifier: current.text(9),
                    ..Party::default()
                };
                match level {
                    "20" => response.payer = party,
                    "21" => response.provider = party,
                    "22" => response.subscriber = party,
                    "23" => response.dependent = Some(party),
                    _ => {}
                }
            }
            // `2` is the number we sent. `1` is one the payer or a clearinghouse gave its own answer.
            "TRN" if current.simple(1) == "2" => {
                response.trace_number = Some(current.simple(2).to_owned());
            }
            "DMG" => {
                if let Some(birth_date) = current.date(2)? {
                    let person = match &mut response.dependent {
                        Some(dependent) if level == "23" => dependent,
                        _ => &mut response.subscriber,
                    };
                    person.birth_date = Some(birth_date);
                    person.gender = current.text(3);
                }
            }
            "DTP" => {
                let value = current.simple(3);
                if !value.is_empty() {
                    let first = value.split('-').next().unwrap_or_default();
                    response.dates.push(QualifiedDate {
                        qualifier: current.simple(1).to_owned(),
                        date: current.date_in(3, first)?,
                    });
                }
            }
            "EB" => response.benefits.push(read_benefit(current, delimiters)?),
            "MSG" => {
                if let Some(benefit) = response.benefits.last_mut() {
                    benefit.messages.push(current.simple(1).to_owned());
                }
            }
            "AAA" => response.rejections.push(Rejection::read(current)),
            _ => {}
        }
    }
    Ok(response)
}

fn read_benefit(current: Placed<'_>, delimiters: Delimiters) -> Result<Benefit, Error> {
    Ok(Benefit {
        eligibility_code: current.simple(1).to_owned(),
        coverage_level_code: current.text(2),
        // A repeating element, so it arrives as one string joined by the repetition separator.
        service_type_codes: current
            .simple(3)
            .split(delimiters.repetition)
            .filter(|code| !code.is_empty())
            .map(str::to_owned)
            .collect(),
        insurance_type_code: current.text(4),
        plan_description: current.text(5),
        time_qualifier_code: current.text(6),
        amount: current.amount(7)?,
        percent: current.number(8)?,
        quantity: current.number(10)?,
        authorization_required: current.text(11),
        in_plan_network: current.text(12),
        messages: Vec::new(),
    })
}
