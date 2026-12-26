//! The 837P professional claim encoder.
//!
//! This is the transaction that turns a fee sheet into money, and the one whose defects are most
//! expensive: a claim that bounces at the clearinghouse costs a rework cycle, and a claim that is
//! accepted but wrong costs a recoupment months later. The encoder therefore refuses to emit a
//! document it can tell is unpayable. Every check corresponds to an edit a real payer applies, so
//! failing here converts a three-week feedback loop into an actionable error on the fee sheet.

use chrono::{DateTime, NaiveDate, Utc};

use crate::domain::{
    Adjustment, ClaimFrequency, Gender, MAX_DIAGNOSES, NamedParty, PayerResponsibility, PersonName,
    PostalAddress, ServiceDates, SubscriberRelationship, adjustment_segments, check_limit,
    check_npi, dated, dated_day, demographics, diagnoses, organisation, person, unpunctuated,
    yes_no,
};
use crate::error::Error;
use crate::format::{Cents, date8, format_amount, format_number, time4};
use crate::segment::{Element, Segment, segment};
use crate::writer::{EnvelopeOptions, write_single};

/// Loop 1000A: whoever is transmitting, usually the practice or its billing service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submitter {
    /// NM103.
    pub name: String,
    /// NM109.
    pub identifier: String,
    /// PER02.
    pub contact_name: String,
    /// PER04, ten digits without a country code. What stands between them is not sent.
    pub contact_phone: String,
    /// PER06.
    pub contact_email: Option<String>,
}

/// Loop 2010AA: the entity that gets paid. Its NPI and tax id are what a payer keys on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillingProvider {
    /// NM103.
    pub organization_name: String,
    /// Ten digits. Checked, because a mistyped NPI is rejected by every payer.
    pub npi: String,
    /// Employer identification number for `REF*EI`, sent without its hyphen.
    pub tax_id: String,
    /// Healthcare provider taxonomy for `PRV*BI`.
    pub taxonomy_code: Option<String>,
    /// Where they are. In the United States a payer wants all nine digits of the postal code.
    pub address: PostalAddress,
}

/// Loops 2310B and 2310D: an individual clinician on the claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderIndividual {
    /// Who they are.
    pub name: PersonName,
    /// Ten digits.
    pub npi: String,
    /// `PRV*PE`, written for a rendering provider only.
    pub taxonomy_code: Option<String>,
}

/// Loop 2310C: where the service happened, when that is not the billing address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceFacility {
    /// NM103.
    pub name: String,
    /// NM109.
    pub npi: Option<String>,
    /// Where it is.
    pub address: PostalAddress,
}

/// Loops 2000B and 2010BA: the policy holder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscriber {
    /// SBR01.
    pub responsibility: PayerResponsibility,
    /// How the patient relates to this person.
    pub relationship: SubscriberRelationship,
    /// NM109.
    pub member_id: String,
    /// SBR03.
    pub group_number: Option<String>,
    /// SBR04, sent only when there is no number.
    pub group_name: Option<String>,
    /// SBR09, the claim filing indicator, e.g. `CI` commercial, `MC` Medicaid.
    pub claim_filing_code: String,
    /// Who they are.
    pub name: PersonName,
    /// Required when the subscriber is the patient, and sent only then.
    pub birth_date: Option<NaiveDate>,
    /// Required when the subscriber is the patient, and sent only then.
    pub gender: Option<Gender>,
    /// Where they live. Required when the subscriber is the patient, and sent only then.
    pub address: Option<PostalAddress>,
}

/// Loops 2000C and 2010CA: present only when the patient is not the subscriber.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependentPatient {
    /// Who they are.
    pub name: PersonName,
    /// DMG02.
    pub birth_date: NaiveDate,
    /// DMG03.
    pub gender: Gender,
    /// Where they live.
    pub address: PostalAddress,
}

/// CLM07: whether the provider accepts the payer's allowed amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assignment {
    /// `A`: assigned.
    Assigned,
    /// `B`: accepted on clinical laboratory services only.
    LaboratoryOnly,
    /// `C`: not assigned.
    NotAssigned,
}

/// CLM09: on what basis the patient's information may be released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseOfInformation {
    /// `I`: informed consent.
    InformedConsent,
    /// `Y`: a signed statement is on file.
    SignedStatement,
}

impl ReleaseOfInformation {
    const fn code(self) -> &'static str {
        match self {
            Self::InformedConsent => "I",
            Self::SignedStatement => "Y",
        }
    }
}

/// Loop 2300: the claim itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimHeader {
    /// CLM01. The submitter's own control number, echoed back in the 835's CLP01.
    pub patient_control_number: String,
    /// CLM02.
    pub total_charge: Cents,
    /// CLM05-1, the CMS place-of-service code.
    pub place_of_service_code: String,
    /// CLM05-3.
    pub frequency: ClaimFrequency,
    /// CLM06.
    pub provider_signature_on_file: bool,
    /// CLM07.
    pub assignment: Assignment,
    /// CLM08.
    pub benefits_assigned: bool,
    /// CLM09.
    pub release_of_information: ReleaseOfInformation,
    /// Up to twelve ICD-10-CM codes. The first is the principal diagnosis.
    pub diagnosis_codes: Vec<String>,
    /// `DTP*431`.
    pub onset_date: Option<NaiveDate>,
    /// `REF*F8`. Required whenever frequency is not `Original`.
    pub prior_payer_claim_control_number: Option<String>,
}

/// Loop 2430: what a prior payer already did to one service line.
#[derive(Debug, Clone, PartialEq)]
pub struct LineAdjudication {
    /// The other payer's identifier, echoing the 2330B NM109.
    pub other_payer_identifier: String,
    /// SVD03-2.
    pub procedure_code: String,
    /// SVD03-3 onwards.
    pub modifiers: Vec<String>,
    /// SVD02.
    pub paid: Cents,
    /// SVD05.
    pub paid_units: f64,
    /// Line-level CAS from that payer.
    pub adjustments: Vec<Adjustment>,
    /// `DTP*573`.
    pub adjudication_date: NaiveDate,
}

/// SV103.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitBasis {
    /// `UN`.
    Units,
    /// `MJ`.
    Minutes,
}

/// Loop 2400: one billable service.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceLine {
    /// LX01. One-based and contiguous; the encoder checks that.
    pub sequence: usize,
    /// CPT or HCPCS.
    pub procedure_code: String,
    /// At most four, two characters each.
    pub modifiers: Vec<String>,
    /// SV102.
    pub charge: Cents,
    /// SV104.
    pub units: f64,
    /// SV103.
    pub unit_basis: UnitBasis,
    /// SV105, when the line differs from the claim's place of service.
    pub place_of_service_code: Option<String>,
    /// One-based pointers into [`ClaimHeader::diagnosis_codes`]. At most four.
    pub diagnosis_pointers: Vec<usize>,
    /// `DTP*472`. Written as a range only when it spans days.
    pub service_dates: ServiceDates,
    /// `REF*6R`. The line's own id, so an 835 SVC can be matched back to it.
    pub line_control_number: Option<String>,
    /// What another payer has already done to it.
    pub prior_adjudication: Option<LineAdjudication>,
}

/// Loops 2320 and 2330: what another payer on this patient has already done.
#[derive(Debug, Clone, PartialEq)]
pub struct OtherCoverage {
    /// SBR01.
    pub responsibility: PayerResponsibility,
    /// SBR02.
    pub relationship: SubscriberRelationship,
    /// NM109 of the insured.
    pub member_id: String,
    /// SBR03.
    pub group_number: Option<String>,
    /// SBR09.
    pub claim_filing_code: String,
    /// The insured.
    pub name: PersonName,
    /// The other payer.
    pub payer: NamedParty,
    /// `AMT*D`, what that payer paid on this claim.
    pub payer_paid: Cents,
    /// Claim-level CAS from that payer's adjudication.
    pub adjustments: Vec<Adjustment>,
    /// OI03.
    pub benefits_assigned: bool,
    /// OI06.
    pub release_of_information: ReleaseOfInformation,
    /// `DTP*573` in loop 2330B. Written only when no service line carries that payer's decision,
    /// because a line gives the date itself.
    pub adjudication_date: Option<NaiveDate>,
}

/// Everything one professional claim needs, with nothing derivable left over.
#[derive(Debug, Clone, PartialEq)]
pub struct Claim {
    /// Who is transmitting.
    pub submitter: Submitter,
    /// Who receives it.
    pub receiver: NamedParty,
    /// Who gets paid.
    pub billing_provider: BillingProvider,
    /// The policy holder.
    pub subscriber: Subscriber,
    /// The patient, when that is somebody else.
    pub patient: Option<DependentPatient>,
    /// Who pays.
    pub payer: NamedParty,
    /// The claim.
    pub header: ClaimHeader,
    /// Its services.
    pub lines: Vec<ServiceLine>,
    /// Who performed them.
    pub rendering_provider: Option<ProviderIndividual>,
    /// Who supervised.
    pub supervising_provider: Option<ProviderIndividual>,
    /// Where they were performed.
    pub service_facility: Option<ServiceFacility>,
    /// What other payers have already done.
    pub other_coverage: Vec<OtherCoverage>,
    /// BHT03: the submitter's batch reference for this transaction.
    pub originator_transaction_id: String,
    /// BHT04 and BHT05. Supplied so encoding stays a pure function of its input.
    pub created: DateTime<Utc>,
}

/// The implementation convention this encoder writes, stamped into ST03 and GS08.
pub const IMPLEMENTATION: &str = "005010X222A1";

const MAX_LINES: usize = 50;
const MAX_MODIFIERS: usize = 4;
const MAX_POINTERS: usize = 4;

/// Encodes one professional claim as a complete 837P interchange.
///
/// One claim per interchange, which is a decision: batching makes a single malformed claim reject the
/// whole batch at the clearinghouse, and the cost of tracing that back outweighs the transport saving.
///
/// # Errors
///
/// [`Error::EncodePrecondition`] for a claim no payer would pay, and anything
/// [`write_interchange`](crate::write_interchange) refuses.
pub fn encode(claim: &Claim, options: &EnvelopeOptions) -> Result<String, Error> {
    check_claim(claim)?;
    write_single(
        options,
        claim.created,
        "HC",
        "837",
        IMPLEMENTATION,
        build(claim),
    )
}

fn check_claim(claim: &Claim) -> Result<(), Error> {
    let refuse = |path: &str, message: &str| Err(Error::precondition(path, message));
    let header = &claim.header;

    if claim.lines.is_empty() {
        return refuse("lines", "a claim must carry at least one service line");
    }
    if header.diagnosis_codes.is_empty() {
        return refuse(
            "header.diagnosis_codes",
            "a claim must carry at least one diagnosis code",
        );
    }
    check_limit(
        "a claim",
        claim.lines.len(),
        MAX_LINES,
        "service lines",
        "lines",
    )?;
    check_limit(
        "a claim",
        header.diagnosis_codes.len(),
        MAX_DIAGNOSES,
        "diagnosis codes",
        "header.diagnosis_codes",
    )?;
    let prior = header.prior_payer_claim_control_number.as_deref();
    if header.frequency != ClaimFrequency::Original && prior.unwrap_or_default().is_empty() {
        return refuse(
            "header.prior_payer_claim_control_number",
            "a replacement or void claim must carry the payer control number of the claim it acts on",
        );
    }

    let subscriber = &claim.subscriber;
    let self_insured = subscriber.relationship == SubscriberRelationship::Myself;
    match (self_insured, &claim.patient) {
        (true, Some(_)) => {
            return refuse(
                "patient",
                "a self-insured patient must not also be sent as a dependent",
            );
        }
        (false, None) => {
            return refuse(
                "patient",
                "a patient who is not the subscriber must be sent as a dependent",
            );
        }
        _ => {}
    }
    if self_insured && (subscriber.birth_date.is_none() || subscriber.gender.is_none()) {
        return refuse(
            "subscriber.birth_date",
            "a subscriber who is the patient must carry a birth date and a gender",
        );
    }
    if self_insured && subscriber.address.is_none() {
        return refuse(
            "subscriber.address",
            "a subscriber who is the patient must carry an address",
        );
    }

    check_npi(&claim.billing_provider.npi, "billing_provider.npi")?;
    if let Some(rendering) = &claim.rendering_provider {
        check_npi(&rendering.npi, "rendering_provider.npi")?;
    }
    if let Some(supervising) = &claim.supervising_provider {
        check_npi(&supervising.npi, "supervising_provider.npi")?;
    }
    if let Some(ServiceFacility { npi: Some(npi), .. }) = &claim.service_facility {
        check_npi(npi, "service_facility.npi")?;
    }
    check_lines(claim)
}

fn check_lines(claim: &Claim) -> Result<(), Error> {
    let diagnoses = claim.header.diagnosis_codes.len();
    for (index, line) in claim.lines.iter().enumerate() {
        let refuse = |field: &str, message: String| {
            Err(Error::precondition(
                format!("lines.{index}.{field}"),
                message,
            ))
        };
        if line.sequence != index + 1 {
            return refuse(
                "sequence",
                format!(
                    "service line sequence must be one-based and contiguous, expected {} but found {}",
                    index + 1,
                    line.sequence
                ),
            );
        }
        if line.modifiers.len() > MAX_MODIFIERS {
            return refuse(
                "modifiers",
                format!("a service line carries at most {MAX_MODIFIERS} modifiers"),
            );
        }
        if !(1..=MAX_POINTERS).contains(&line.diagnosis_pointers.len()) {
            return refuse(
                "diagnosis_pointers",
                format!("a service line carries one to {MAX_POINTERS} diagnosis pointers"),
            );
        }
        let astray = |pointer: &&usize| !(1..=diagnoses).contains(*pointer);
        if let Some(pointer) = line.diagnosis_pointers.iter().find(astray) {
            return refuse(
                "diagnosis_pointers",
                format!(
                    "diagnosis pointer {pointer} does not reference one of the claim's {diagnoses} diagnosis codes"
                ),
            );
        }
        if !line.units.is_finite() || line.units <= 0.0 {
            return refuse(
                "units",
                "a service line must carry a positive unit count".into(),
            );
        }
    }

    let total = i128::from(claim.header.total_charge);
    let sum: i128 = claim.lines.iter().map(|line| i128::from(line.charge)).sum();
    if sum == total {
        Ok(())
    } else {
        Err(Error::precondition(
            "header.total_charge",
            format!("the claim total of {total} does not equal the sum of its lines, {sum}"),
        ))
    }
}

fn build(claim: &Claim) -> Vec<Segment> {
    let mut out = vec![segment!(
        "BHT",
        "0019",
        "00",
        &claim.originator_transaction_id,
        date8(claim.created.date_naive()),
        time4(claim.created),
        "CH",
    )];
    parties(&mut out, claim);
    header(&mut out, &claim.header);
    providers(&mut out, claim);
    for other in &claim.other_coverage {
        other_coverage(&mut out, other, &claim.lines);
    }
    for line in &claim.lines {
        service_line(&mut out, line);
    }
    out
}

/// Loops 1000A to 2010CA: everybody the claim is between, and about.
fn parties(out: &mut Vec<Segment>, claim: &Claim) {
    let submitter = &claim.submitter;
    out.push(organisation(
        "41",
        &submitter.name,
        "46",
        &submitter.identifier,
    ));
    let mut contact = segment!(
        "PER",
        "IC",
        &submitter.contact_name,
        "TE",
        unpunctuated(&submitter.contact_phone)
    );
    if let Some(email) = &submitter.contact_email {
        contact.elements.extend(["EM".into(), email.into()]);
    }
    out.push(contact);
    let receiver = &claim.receiver;
    out.push(organisation(
        "40",
        &receiver.name,
        "46",
        &receiver.identifier,
    ));

    let billing = &claim.billing_provider;
    out.push(segment!("HL", "1", "", "20", "1"));
    if let Some(taxonomy) = &billing.taxonomy_code {
        out.push(segment!("PRV", "BI", "PXC", taxonomy));
    }
    out.push(organisation(
        "85",
        &billing.organization_name,
        "XX",
        &billing.npi,
    ));
    out.extend(address(&billing.address));
    out.push(segment!("REF", "EI", unpunctuated(&billing.tax_id)));

    // The hierarchical child code flips when a dependent loop follows, which is the one place the
    // patient relationship changes the document's shape rather than just a code.
    let subscriber = &claim.subscriber;
    let (child_code, relationship) = match claim.patient {
        Some(_) => ("1", ""),
        None => ("0", subscriber.relationship.code()),
    };
    // The guide takes the name of a group only for one whose number is not known.
    let group_number = subscriber.group_number.as_deref().unwrap_or_default();
    let group_name = subscriber.group_name.as_deref();
    out.push(segment!("HL", "2", "1", "22", child_code));
    out.push(segment!(
        "SBR",
        subscriber.responsibility.code(),
        relationship,
        group_number,
        group_name
            .filter(|_| group_number.is_empty())
            .unwrap_or_default(),
        "",
        "",
        "",
        "",
        &subscriber.claim_filing_code,
    ));
    out.push(person(
        "IL",
        &subscriber.name,
        subscriber.name.suffix.as_ref(),
        "MI",
        &subscriber.member_id,
    ));
    // These describe the patient. A payer turns away a claim that has them about two people.
    if claim.patient.is_none() {
        out.extend(subscriber.address.iter().flat_map(address));
        let gender = subscriber.gender.map(Gender::code);
        out.extend(demographics(subscriber.birth_date, gender));
    }
    out.push(organisation(
        "PR",
        &claim.payer.name,
        "PI",
        &claim.payer.identifier,
    ));
    out.extend(claim.payer.address.iter().flat_map(address));

    if let Some(patient) = &claim.patient {
        out.push(segment!("HL", "3", "2", "23", "0"));
        out.push(segment!("PAT", subscriber.relationship.code()));
        out.push(person(
            "QC",
            &patient.name,
            patient.name.suffix.as_ref(),
            "",
            "",
        ));
        out.extend(address(&patient.address));
        let gender = Some(patient.gender.code());
        out.extend(demographics(Some(patient.birth_date), gender));
    }
}

/// Loop 2300, up to the diagnoses.
fn header(out: &mut Vec<Segment>, header: &ClaimHeader) {
    out.push(segment!(
        "CLM",
        &header.patient_control_number,
        format_amount(header.total_charge),
        "",
        "",
        [
            header.place_of_service_code.as_str(),
            "B",
            header.frequency.code()
        ],
        yes_no(header.provider_signature_on_file),
        match header.assignment {
            Assignment::Assigned => "A",
            Assignment::LaboratoryOnly => "B",
            Assignment::NotAssigned => "C",
        },
        yes_no(header.benefits_assigned),
        header.release_of_information.code(),
    ));
    out.extend(header.onset_date.map(|day| dated_day("431", day)));
    if let Some(prior) = &header.prior_payer_claim_control_number {
        out.push(segment!("REF", "F8", prior));
    }
    out.push(diagnoses(&header.diagnosis_codes));
}

/// Loops 2310B to 2310D, in the order 5010 requires.
fn providers(out: &mut Vec<Segment>, claim: &Claim) {
    let individual = |entity, provider: &ProviderIndividual| {
        let suffix = provider.name.suffix.as_ref();
        person(entity, &provider.name, suffix, "XX", &provider.npi)
    };
    if let Some(rendering) = &claim.rendering_provider {
        out.push(individual("82", rendering));
        if let Some(taxonomy) = &rendering.taxonomy_code {
            out.push(segment!("PRV", "PE", "PXC", taxonomy));
        }
    }
    if let Some(facility) = &claim.service_facility {
        let (qualifier, npi) = match &facility.npi {
            Some(npi) => ("XX", npi.as_str()),
            None => ("", ""),
        };
        out.push(organisation("77", &facility.name, qualifier, npi));
        out.extend(address(&facility.address));
    }
    if let Some(supervising) = &claim.supervising_provider {
        out.push(individual("DQ", supervising));
    }
}

fn other_coverage(out: &mut Vec<Segment>, other: &OtherCoverage, lines: &[ServiceLine]) {
    out.push(segment!(
        "SBR",
        other.responsibility.code(),
        other.relationship.code(),
        other.group_number.as_deref().unwrap_or_default(),
        "",
        "",
        "",
        "",
        "",
        &other.claim_filing_code,
    ));
    out.extend(other.adjustments.iter().flat_map(adjustment_segments));
    out.push(segment!("AMT", "D", format_amount(other.payer_paid)));
    out.push(segment!(
        "OI",
        "",
        "",
        yes_no(other.benefits_assigned),
        "",
        "",
        other.release_of_information.code(),
    ));
    out.push(person("IL", &other.name, None, "MI", &other.member_id));
    out.push(organisation(
        "PR",
        &other.payer.name,
        "PI",
        &other.payer.identifier,
    ));
    let decided_by_line = lines
        .iter()
        .filter_map(|line| line.prior_adjudication.as_ref())
        .any(|prior| prior.other_payer_identifier == other.payer.identifier);
    if !decided_by_line {
        out.extend(other.adjudication_date.map(|day| dated_day("573", day)));
    }
}

fn service_line(out: &mut Vec<Segment>, line: &ServiceLine) {
    let pointers = line.diagnosis_pointers.iter().map(ToString::to_string);
    out.push(segment!("LX", line.sequence.to_string()));
    out.push(segment!(
        "SV1",
        procedure(&line.procedure_code, &line.modifiers),
        format_amount(line.charge),
        match line.unit_basis {
            UnitBasis::Units => "UN",
            UnitBasis::Minutes => "MJ",
        },
        format_number(line.units),
        line.place_of_service_code.as_deref().unwrap_or_default(),
        "",
        pointers.collect::<Vec<_>>(),
    ));
    // A span that starts and ends on one day is one day.
    let ServiceDates { from, to } = line.service_dates;
    let to = to.filter(|last| *last != from);
    out.push(dated("472", ServiceDates { from, to }));
    if let Some(control_number) = &line.line_control_number {
        out.push(segment!("REF", "6R", control_number));
    }
    if let Some(prior) = &line.prior_adjudication {
        out.push(segment!(
            "SVD",
            &prior.other_payer_identifier,
            format_amount(prior.paid),
            procedure(&prior.procedure_code, &prior.modifiers),
            "",
            format_number(prior.paid_units),
        ));
        out.extend(prior.adjustments.iter().flat_map(adjustment_segments));
        out.push(dated_day("573", prior.adjudication_date));
    }
}

/// The composite that names a service: qualifier, code, then its modifiers.
fn procedure(code: &str, modifiers: &[String]) -> Element {
    let mut components = vec!["HC".to_owned(), code.to_owned()];
    components.extend_from_slice(modifiers);
    components.into()
}

fn address(address: &PostalAddress) -> [Segment; 2] {
    let country = address.country_code.as_deref();
    [
        segment!(
            "N3",
            &address.line1,
            address.line2.as_deref().unwrap_or_default()
        ),
        segment!(
            "N4",
            &address.city,
            &address.state,
            unpunctuated(&address.postal_code),
            country.filter(|code| *code != "US").unwrap_or_default(),
        ),
    ]
}
