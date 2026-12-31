//! Prior authorisation: the 278 request and the 278 response.
//!
//! The transaction that asks a payer whether it will cover something before it happens, and the answer.
//! Both halves live here because separating them is how a field comes to be written under one name and
//! read under another.
//!
//! # What the answer actually is
//!
//! `A1` certified, `A2` certified partial, `A3` denied, `A4` pended, `A6` modified. Treating anything
//! that is not `A1` as a refusal is the mistake that makes a practice re-submit an authorisation it
//! already has.
//!
//! `A4` is the one that matters operationally: the payer has not decided. A system that collapses it
//! into yes or no either chases authorisations that are coming, or schedules against ones that never
//! arrive.
//!
//! A payer that could not process the request sends no decision at all, only an AAA segment that says
//! what to correct. That is not a denial, and it is kept apart from the decisions.
//!
//! # Where a request says what
//!
//! Who asks whom about which patient, then the patient event, then the service. The event carries what
//! the whole request is about: its kind, its dates, the diagnoses. A procedure adds a level of its own
//! underneath, and the count goes with the procedure when there is one.
//!
//! # What this deliberately does not do
//!
//! It does not decide whether a service needs authorisation. That is a payer policy question answered
//! by a contract and a code list, not by a transaction.

use jiff::{Timestamp, civil::Date, tz::Offset};

use crate::domain::{
    Gender, MAX_DIAGNOSES, NamedParty, ServiceDates, check_limit, check_npi, dated, demographics,
    diagnoses, organisation, person,
};
use crate::eligibility::{Dependent, Provider, Rejection, Subscriber, check_member};
use crate::error::Error;
use crate::format::{date8, format_number, parse_date, parse_number, time4};
use crate::reader::Transaction;
use crate::segment::{Placed, Segment, segment};
use crate::writer::{EnvelopeOptions, write_single};

/// The implementation convention both halves declare.
pub const IMPLEMENTATION: &str = "005010X217";

/// UM02.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CertificationType {
    /// `I`: what a practice asking for the first time means.
    #[default]
    Initial,
    /// `R`.
    Renewal,
    /// `S`.
    Revised,
}

/// UM01.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestCategory {
    /// `HS`: health services review.
    HealthServices,
    /// `SC`: specialty care review, the one a referral for a specialist opinion uses.
    SpecialtyCare,
    /// `AR`: admission review.
    Admission,
    /// `IN`: individual, which is how a service is reserved with the payer before it is given.
    Individual,
}

/// HSD01.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantityUnit {
    /// `VS`.
    Visits,
    /// `FL`.
    Units,
    /// `DY`.
    Days,
}

/// What is being asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Service {
    /// UM02.
    pub certification_type: CertificationType,
    /// UM01.
    pub request_category: RequestCategory,
    /// UM03: the service type, e.g. `2` for a surgical procedure.
    pub service_type_code: Option<String>,
    /// The procedure being requested. CPT or HCPCS.
    pub procedure_code: Option<String>,
    /// Up to twelve ICD-10-CM codes justifying it. The first is the principal diagnosis.
    pub diagnosis_codes: Vec<String>,
    /// How many of the thing. A visit count, a unit count.
    pub quantity: Option<f64>,
    /// What the count is of. Without it, only a procedure carries the count.
    pub quantity_unit: Option<QuantityUnit>,
    /// When the service is proposed, or the span of a course of treatment.
    pub service_dates: Option<ServiceDates>,
}

/// Everything one authorisation request needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// Who is asked.
    pub payer: NamedParty,
    /// The practice asking.
    pub requester: Provider,
    /// The member.
    pub subscriber: Subscriber,
    /// The patient, when that is somebody else.
    pub dependent: Option<Dependent>,
    /// Where the service would be performed, when it is somewhere else.
    pub service_provider: Option<Provider>,
    /// What is asked for.
    pub service: Service,
    /// Echoed back on the response; this is how a practice matches the two up.
    pub trace_number: String,
    /// TRN03.
    pub originator_company_id: String,
    /// BHT03.
    pub originator_transaction_id: String,
    /// BHT04 and BHT05.
    pub created: Timestamp,
}

/// Encodes one authorisation request as a complete 278 interchange.
///
/// # Errors
///
/// [`Error::EncodePrecondition`] for a request no payer could answer or whose answer could not be
/// matched, and anything [`write_interchange`](crate::write_interchange) refuses.
pub fn encode(request: &Request, options: &EnvelopeOptions) -> Result<String, Error> {
    check_npi(&request.requester.npi, "requester.npi")?;
    if let Some(provider) = &request.service_provider {
        check_npi(&provider.npi, "service_provider.npi")?;
    }
    check_member(
        "an authorisation request",
        &request.subscriber,
        request.dependent.as_ref(),
    )?;
    if request.trace_number.is_empty() {
        return Err(Error::precondition(
            "trace_number",
            "an authorisation request must carry a trace number to match the response against",
        ));
    }
    check_limit(
        "an authorisation request",
        request.service.diagnosis_codes.len(),
        MAX_DIAGNOSES,
        "diagnosis codes",
        "service.diagnosis_codes",
    )?;
    if let Some(quantity) = request.service.quantity
        && !(quantity.is_finite() && quantity > 0.0)
    {
        return Err(Error::precondition(
            "service.quantity",
            "an authorisation request must ask for a positive count, or leave it out",
        ));
    }
    write_single(
        options,
        request.created,
        "HI",
        "278",
        IMPLEMENTATION,
        build(request),
    )
}

fn build(request: &Request) -> Vec<Segment> {
    let Request {
        payer,
        requester,
        subscriber,
        dependent,
        service,
        ..
    } = request;
    let mut out = vec![
        // `13` says this is a request rather than a response, which is the one element that decides
        // how the receiving system routes the whole transaction.
        segment!(
            "BHT",
            "0007",
            "13",
            &request.originator_transaction_id,
            date8(Offset::UTC.to_datetime(request.created).date()),
            time4(request.created),
            // A reservation is the one kind of request that is named here as well.
            match service.request_category {
                RequestCategory::Individual => "RU",
                _ => "",
            },
        ),
        segment!("HL", "1", "", "20", "1"),
        organisation("X3", &payer.name, "PI", &payer.identifier),
        segment!("HL", "2", "1", "21", "1"),
        organisation("1P", &requester.name, "XX", &requester.npi),
        segment!("HL", "3", "2", "22", "1"),
        person("IL", &subscriber.name, None, "MI", &subscriber.member_id),
    ];
    let gender = subscriber.gender.map(Gender::code);
    out.extend(demographics(subscriber.birth_date, gender));

    // The event sits under the patient, and the service under the event.
    let mut patient = 3;
    if let Some(dependent) = dependent {
        patient = 4;
        out.push(segment!("HL", "4", "3", "23", "1"));
        out.push(person("QC", &dependent.name, None, "", ""));
        let gender = Some(dependent.gender.code());
        out.extend(demographics(Some(dependent.birth_date), gender));
        out.push(segment!("INS", "N", dependent.relationship.code()));
    }
    let level = |below: usize| (patient + below).to_string();

    let has_service = service.procedure_code.is_some();
    let child_code = if has_service { "1" } else { "0" };
    out.push(segment!("HL", level(1), level(0), "EV", child_code));
    // The trace number rides here, on the level the response answers about.
    out.push(segment!(
        "TRN",
        "1",
        &request.trace_number,
        &request.originator_company_id
    ));
    out.push(segment!(
        "UM",
        match service.request_category {
            RequestCategory::HealthServices => "HS",
            RequestCategory::SpecialtyCare => "SC",
            RequestCategory::Admission => "AR",
            RequestCategory::Individual => "IN",
        },
        match service.certification_type {
            CertificationType::Initial => "I",
            CertificationType::Renewal => "R",
            CertificationType::Revised => "S",
        },
        service.service_type_code.as_deref().unwrap_or_default(),
    ));
    let occasion = match service.request_category {
        RequestCategory::Admission => "435",
        _ => "AAH",
    };
    out.extend(service.service_dates.map(|dates| dated(occasion, dates)));
    if !service.diagnosis_codes.is_empty() {
        out.push(diagnoses(&service.diagnosis_codes));
    }

    let mut delivery = service
        .quantity
        .zip(service.quantity_unit)
        .map(|(quantity, unit)| {
            let unit = match unit {
                QuantityUnit::Visits => "VS",
                QuantityUnit::Units => "FL",
                QuantityUnit::Days => "DY",
            };
            segment!("HSD", unit, format_number(quantity))
        });
    if !has_service {
        out.extend(delivery.take());
    }
    if let Some(provider) = &request.service_provider {
        out.push(organisation("SJ", &provider.name, "XX", &provider.npi));
    }
    if let Some(code) = &service.procedure_code {
        out.push(segment!("HL", level(2), level(1), "SS", "0"));
        out.extend(service.service_dates.map(|dates| dated("472", dates)));
        let quantity = format_number(service.quantity.unwrap_or(1.0));
        out.push(segment!("SV1", ["HC", code], "", "UN", quantity));
        out.extend(delivery);
    }
    out
}

/// What a payer answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// `A1`.
    Certified,
    /// `A2`.
    CertifiedPartial,
    /// `A3`.
    Denied,
    /// `A4`.
    Pended,
    /// `A6`.
    Modified,
    /// `C`.
    Cancelled,
    /// `CT`: the payer wants to be called before it decides.
    ContactPayer,
    /// `NA`: no action required, as a rule because the service needs no authorisation.
    NotRequired,
}

impl Decision {
    /// Reads an HCR01 action code.
    fn from_code(code: &str) -> Option<Self> {
        Some(match code {
            "A1" => Self::Certified,
            "A2" => Self::CertifiedPartial,
            "A3" => Self::Denied,
            "A4" => Self::Pended,
            "A6" => Self::Modified,
            "C" => Self::Cancelled,
            "CT" => Self::ContactPayer,
            "NA" => Self::NotRequired,
            _ => return None,
        })
    }

    /// Whether the payer authorised the service, in full or in part.
    ///
    /// Named rather than left to each caller, because "is this approved" is a question with one right
    /// answer and several plausible wrong ones. An answer that nothing was required is not an approval:
    /// it comes without a number to quote on the claim.
    #[must_use]
    pub const fn is_authorised(self) -> bool {
        matches!(
            self,
            Self::Certified | Self::CertifiedPartial | Self::Modified
        )
    }

    /// Whether the payer has yet to decide, which is neither yes nor no.
    #[must_use]
    pub const fn is_pending(self) -> bool {
        matches!(self, Self::Pended)
    }
}

/// One decision, and what came with it.
#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    /// The trace number from the request, which is how the two are matched.
    pub trace_number: String,
    /// The answer.
    pub decision: Decision,
    /// The number to quote on the claim. Absent unless the payer authorised something.
    pub authorisation_number: Option<String>,
    /// Why, in the payer's own code. Present on a denial, a modification and usually a pend.
    pub reason_code: Option<String>,
    /// How many the payer actually certified, which may be fewer than asked.
    pub certified_quantity: Option<f64>,
    /// What that count is of.
    pub certified_unit: Option<String>,
    /// The first day the authorisation is valid.
    pub effective_from: Option<Date>,
    /// The last.
    pub effective_to: Option<Date>,
    /// Free text the payer attached, when it did.
    pub message: Option<String>,
}

/// Everything a payer sent back about a request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answer {
    /// One per decision, in the order they came: about the patient event, then about its services.
    pub decisions: Vec<Response>,
    /// Why the payer could not process the request. It has decided nothing then, and waits for a
    /// corrected one.
    pub rejections: Vec<Rejection>,
}

/// Reads a 278 response.
///
/// Takes the parsed transaction set rather than the raw string, so the envelope reader stays the one
/// place that knows about ISA and GS.
///
/// # Errors
///
/// When a decision arrives with no trace number to match it by, or with an action code this does not
/// know.
pub fn decode(transaction: &Transaction) -> Result<Answer, Error> {
    let mut answer = Answer::default();
    let mut level = "";
    // The trace of the patient event, and the one the next decision answers. A request is traced at
    // the event, so a decision about one of its services may come without a trace of its own.
    let mut event = "";
    let mut trace = "";
    // Whether what follows still describes the last decision.
    let mut open = false;

    for current in transaction.body() {
        let decided = answer.decisions.last_mut().filter(|_| open);
        match (current.tag(), decided) {
            ("HL", _) => {
                level = current.simple(3);
                if level != "SS" {
                    event = "";
                    open = false;
                }
                trace = event;
            }
            // `2` is the number we sent. `1` is one the payer or a clearinghouse gave its own answer.
            ("TRN", _) if current.simple(1) == "2" => {
                trace = current.simple(2);
                if level != "SS" {
                    event = trace;
                }
            }
            ("AAA", _) => answer.rejections.push(Rejection::read(current)),
            ("HCR", _) => {
                // The trace is CONSUMED here, not merely read: one per decision. Handing a second
                // decision the first one's trace, or the trace of another event, would post a denial or
                // an authorisation number against a different patient: a wrong answer, where a refusal
                // is only a missing one.
                let trace_number = std::mem::take(&mut trace).to_owned();
                if trace_number.is_empty() {
                    return Err(Error::MissingSegment {
                        message: "an HCR decision arrived with no TRN of its own, so there is nothing to match this response to the request that produced it".into(),
                        tag: "TRN",
                    });
                }
                let decision = read_decision(current)?;
                answer.decisions.push(Response {
                    trace_number,
                    decision,
                    authorisation_number: current.text(2).filter(|_| decision.is_authorised()),
                    reason_code: current.text(3),
                    certified_quantity: None,
                    certified_unit: None,
                    effective_from: None,
                    effective_to: None,
                    message: None,
                });
                open = true;
            }
            // `BB` names an earlier authorisation, the one a renewal or a revision is about. It stands
            // when the payer gives no new number.
            ("REF", Some(last)) if current.simple(1) == "BB" => {
                if last.decision.is_authorised() && last.authorisation_number.is_none() {
                    last.authorisation_number = current.text(2);
                }
            }
            ("HSD", Some(last)) => {
                last.certified_unit = current.text(1);
                last.certified_quantity = parse_number(current.simple(2));
            }
            ("DTP", Some(last)) => match (current.simple(1), read_span(current)) {
                ("007", Some(span)) => {
                    last.effective_from = Some(span.from);
                    last.effective_to = span.to.or(last.effective_to);
                }
                // The day it expires, from a payer that sends the first day on its own.
                ("036", Some(span)) => last.effective_to = Some(span.from),
                _ => {}
            },
            ("MSG", Some(last)) => last.message = current.text(1),
            _ => {}
        }
    }
    Ok(answer)
}

fn read_decision(current: Placed<'_>) -> Result<Decision, Error> {
    let code = current.simple(1);
    Decision::from_code(code).ok_or_else(|| Error::InvalidElement {
        message: format!(
            "HCR01 carried \"{code}\", which is not an action code this decoder knows"
        ),
        at: current.at(Some(1)),
        value: code.to_owned(),
        expected: "A1, A2, A3, A4, A6, C, CT, NA".into(),
    })
}

/// `D8` is one date, `RD8` a range. A span that cannot be read is left out rather than invented.
fn read_span(current: Placed<'_>) -> Option<ServiceDates> {
    let value = current.simple(3);
    match current.simple(2) {
        "D8" => Some(ServiceDates {
            from: parse_date(value)?,
            to: None,
        }),
        "RD8" => {
            let (from, to) = value.split_once('-').unwrap_or((value, ""));
            Some(ServiceDates {
                from: parse_date(from)?,
                to: parse_date(to),
            })
        }
        _ => None,
    }
}
