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
//! # What this deliberately does not do
//!
//! It does not decide whether a service needs authorisation. That is a payer policy question answered
//! by a contract and a code list, not by a transaction.

use chrono::{DateTime, Utc};

use crate::domain::{
    NamedParty, ServiceDates, check_npi, dated, diagnosis_qualifier, organisation,
};
use crate::eligibility::{
    Dependent, Provider, Subscriber, dependent_segments, subscriber_level, subscriber_segments,
};
use crate::error::Error;
use crate::format::{date8, parse_date, parse_number, time4};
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
    /// `IN`: individual.
    Individual,
}

/// HSD01.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantityUnit {
    /// `VS`.
    Visits,
    /// `UN`.
    Units,
    /// `DA`.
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
    /// ICD-10-CM codes justifying it.
    pub diagnosis_codes: Vec<String>,
    /// How many of the thing. A visit count, a unit count.
    pub quantity: Option<f64>,
    /// What the count is of.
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
    pub created: DateTime<Utc>,
}

/// Encodes one authorisation request as a complete 278 interchange.
///
/// # Errors
///
/// [`Error::EncodePrecondition`] for a request no payer could answer or whose answer could not be
/// matched, and anything [`write_interchange`](crate::write_interchange) refuses.
pub fn encode(request: &Request, options: &EnvelopeOptions) -> Result<String, Error> {
    check_npi(&request.requester.npi, "requester.npi")?;
    if request.subscriber.member_id.is_empty() {
        return Err(Error::precondition(
            "subscriber.member_id",
            "an authorisation request must carry the subscriber member id",
        ));
    }
    if request.trace_number.is_empty() {
        return Err(Error::precondition(
            "trace_number",
            "an authorisation request must carry a trace number to match the response against",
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
            date8(request.created.date_naive()),
            time4(request.created),
        ),
        segment!("HL", "1", "", "20", "1"),
        organisation("X3", &payer.name, "PI", &payer.identifier),
        segment!("HL", "2", "1", "21", "1"),
        organisation("1P", &requester.name, "XX", &requester.npi),
        subscriber_level(dependent.is_some()),
    ];
    out.extend(subscriber_segments(subscriber));
    out.extend(dependent.iter().flat_map(dependent_segments));

    // The service level. The trace number rides here, on the level the response answers about.
    let (level, parent) = if dependent.is_some() {
        ("5", "4")
    } else {
        ("4", "3")
    };
    out.push(segment!("HL", level, parent, "SS", "0"));
    out.push(segment!(
        "TRN",
        "1",
        &request.trace_number,
        &request.originator_company_id
    ));
    service(&mut out, &request.service);
    if let Some(provider) = &request.service_provider {
        out.push(organisation("SJ", &provider.name, "XX", &provider.npi));
    }
    out
}

fn service(out: &mut Vec<Segment>, service: &Service) {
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
    out.extend(
        service
            .diagnosis_codes
            .iter()
            .enumerate()
            .map(|(index, code)| segment!("HI", [diagnosis_qualifier(index), code])),
    );
    out.extend(service.service_dates.map(|dates| dated("472", dates)));
    if let Some(code) = &service.procedure_code {
        let quantity = service.quantity.unwrap_or(1.0).to_string();
        out.push(segment!("SV1", ["HC", code], "", "UN", quantity));
    }
    if let Some((quantity, unit)) = service.quantity.zip(service.quantity_unit) {
        let unit = match unit {
            QuantityUnit::Visits => "VS",
            QuantityUnit::Units => "UN",
            QuantityUnit::Days => "DA",
        };
        out.push(segment!("HSD", unit, quantity.to_string()));
    }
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
    /// `CT`.
    Cancelled,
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
            "CT" => Self::Cancelled,
            _ => return None,
        })
    }

    /// Whether the practice may go ahead.
    ///
    /// Named rather than left to each caller, because "is this approved" is a question with one right
    /// answer and several plausible wrong ones.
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
    /// The number to quote on the claim. Absent while pended or denied.
    pub authorisation_number: Option<String>,
    /// Why, in the payer's own code. Present on a denial, a modification and usually a pend.
    pub reason_code: Option<String>,
    /// How many the payer actually certified, which may be fewer than asked.
    pub certified_quantity: Option<f64>,
    /// What that count is of.
    pub certified_unit: Option<String>,
    /// The span the authorisation is valid for.
    pub effective: Option<ServiceDates>,
    /// Free text the payer attached, when it did.
    pub message: Option<String>,
}

/// Reads the body of a 278 response, one entry per decision.
///
/// Takes the parsed segments rather than the raw string, so the envelope reader stays the one place
/// that knows about ISA and GS.
///
/// # Errors
///
/// When a decision arrives with no trace of its own, or with an action code this does not know.
pub fn decode(segments: &[Segment]) -> Result<Vec<Response>, Error> {
    let mut responses: Vec<Response> = Vec::new();
    let mut trace = "";

    for (index, segment) in segments.iter().enumerate() {
        let current = Placed { segment, index };
        match (current.tag(), responses.last_mut()) {
            ("TRN", _) => trace = current.simple(2),
            ("HCR", _) => {
                // The trace is CONSUMED here, not merely read. It rides on the level the decision
                // answers about, one per decision. Handing a second decision the first one's trace
                // would post a denial or an authorisation number against a different patient: a wrong
                // answer, where a refusal is only a missing one.
                let trace_number = std::mem::take(&mut trace).to_owned();
                if trace_number.is_empty() {
                    return Err(Error::MissingSegment {
                        message: "an HCR decision arrived with no TRN of its own, so there is nothing to match this response to the request that produced it".into(),
                        tag: "TRN",
                    });
                }
                responses.push(Response {
                    trace_number,
                    decision: read_decision(current)?,
                    authorisation_number: None,
                    reason_code: current.text(3),
                    certified_quantity: None,
                    certified_unit: None,
                    effective: None,
                    message: None,
                });
            }
            // `BB` is the authorisation number: the value that goes on the claim.
            ("REF", Some(open)) if current.simple(1) == "BB" => {
                open.authorisation_number = Some(current.simple(2).to_owned());
            }
            ("HSD", Some(open)) => {
                open.certified_unit = Some(current.simple(1).to_owned());
                open.certified_quantity =
                    parse_number(current.simple(2)).or(open.certified_quantity);
            }
            ("DTP", Some(open)) if current.simple(1) == "007" => {
                open.effective = read_span(current).or(open.effective);
            }
            ("MSG", Some(open)) => open.message = Some(current.simple(1).to_owned()),
            _ => {}
        }
    }
    Ok(responses)
}

fn read_decision(current: Placed<'_>) -> Result<Decision, Error> {
    let code = current.simple(1);
    Decision::from_code(code).ok_or_else(|| Error::InvalidElement {
        message: format!(
            "HCR01 carried \"{code}\", which is not an action code this decoder knows"
        ),
        at: current.at(Some(1)),
        value: code.to_owned(),
        expected: "A1, A2, A3, A4, A6, CT".into(),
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
