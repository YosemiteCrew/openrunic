//! Value objects shared by every transaction set in this crate.
//!
//! Deliberately the codec's own shapes rather than the database's rows. The billing service does the
//! translation, and that is the one place a schema change has to be reflected.

use chrono::NaiveDate;

use crate::error::Error;
use crate::format::{Cents, date8, format_amount, format_number};
use crate::segment::{Element, Segment, segment};

/// A person's name as X12's NM1 segment carries it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PersonName {
    /// NM103.
    pub family: String,
    /// NM104.
    pub given: String,
    /// NM105.
    pub middle: Option<String>,
    /// NM107.
    pub suffix: Option<String>,
}

/// A postal address as the N3 and N4 segments carry it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostalAddress {
    /// N301.
    pub line1: String,
    /// N302.
    pub line2: Option<String>,
    /// N401.
    pub city: String,
    /// N402.
    pub state: String,
    /// N403. A hyphen or a blank in it is not sent.
    pub postal_code: String,
    /// N404, ISO 3166-1 alpha-2. It is sent only for an address outside the United States, because the
    /// guide allows no other.
    pub country_code: Option<String>,
}

/// The three genders 5010 has codes for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gender {
    /// `F`.
    Female,
    /// `M`.
    Male,
    /// `U`.
    Unknown,
}

impl Gender {
    /// The DMG03 code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Female => "F",
            Self::Male => "M",
            Self::Unknown => "U",
        }
    }
}

/// The administrative gender a chart records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdministrativeGender {
    /// Female.
    Female,
    /// Male.
    Male,
    /// Other.
    Other,
    /// Unknown.
    Unknown,
}

/// Lossy on purpose: 5010 has no code for a gender identity outside its three. Losing that distinction
/// on a claim is correct; losing it in the chart would not be, which is why the chart keeps the full
/// value and only this boundary narrows it.
impl From<AdministrativeGender> for Gender {
    fn from(gender: AdministrativeGender) -> Self {
        match gender {
            AdministrativeGender::Female => Self::Female,
            AdministrativeGender::Male => Self::Male,
            AdministrativeGender::Other | AdministrativeGender::Unknown => Self::Unknown,
        }
    }
}

/// Payer responsibility sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayerResponsibility {
    /// Pays first.
    Primary,
    /// Pays second.
    Secondary,
    /// Pays third.
    Tertiary,
}

impl PayerResponsibility {
    /// The SBR01 code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Primary => "P",
            Self::Secondary => "S",
            Self::Tertiary => "T",
        }
    }
}

/// How the patient relates to the person who holds the policy.
///
/// `Myself` is the case that changes the document's shape rather than one code: a self-insured patient
/// has no dependent hierarchical level at all, so this value decides whether an entire loop exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscriberRelationship {
    /// The patient holds the policy.
    Myself,
    /// The policy holder's spouse.
    Spouse,
    /// The policy holder's child.
    Child,
    /// Anybody else.
    Other,
}

impl SubscriberRelationship {
    /// The individual relationship code, for SBR02, PAT01 and the INS02 of a 278.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Myself => "18",
            Self::Spouse => "01",
            Self::Child => "19",
            Self::Other => "G8",
        }
    }
}

/// What a claim submission is.
///
/// A payer treats these as three different transactions, not three flavours of one: a replacement and
/// a void both require the payer's own control number for the claim being acted on, which the encoder
/// enforces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimFrequency {
    /// A first submission.
    Original,
    /// Replaces a previously adjudicated claim.
    Replacement,
    /// Voids one.
    Void,
}

impl ClaimFrequency {
    /// The CLM05-3 code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Original => "1",
            Self::Replacement => "7",
            Self::Void => "8",
        }
    }
}

/// One adjustment group and its reasons, as a CAS segment carries them.
///
/// A group plus a list rather than a flat row, because collapsing the stacking would lose the fact
/// that six adjustments arrived as one payer decision. The reason codes are never validated here: the
/// code list is licensed content and belongs to the deployer's terminology service.
#[derive(Debug, Clone, PartialEq)]
pub struct Adjustment {
    /// CAS01: `CO` contractual, `PR` patient responsibility, `OA` other, `PI` payer initiated.
    pub group_code: String,
    /// The reasons.
    pub details: Vec<AdjustmentDetail>,
}

/// One reason, amount and quantity inside a CAS segment.
#[derive(Debug, Clone, PartialEq)]
pub struct AdjustmentDetail {
    /// A CARC code, e.g. `45` for "charge exceeds fee schedule".
    pub reason_code: String,
    /// Signed. A negative adjustment gives money back.
    pub amount: Cents,
    /// How many units it covers.
    pub quantity: Option<f64>,
}

/// A party identified only by a name and an identifier, e.g. a payer or a submitter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedParty {
    /// NM103.
    pub name: String,
    /// NM109.
    pub identifier: String,
    /// Where they are.
    pub address: Option<PostalAddress>,
}

/// One day of service, or a span of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceDates {
    /// The first day.
    pub from: NaiveDate,
    /// The last, when a span was given.
    pub to: Option<NaiveDate>,
}

/// How many reasons one CAS segment holds.
pub const CAS_CAPACITY: usize = 6;

/// Writes one adjustment group, stacking up to six reasons per segment.
///
/// Stacking is what payers send back, so writing one reason per segment would be legal but would stop
/// the round-trip fixtures resembling real traffic. A seventh reason starts a new segment.
pub fn adjustment_segments(adjustment: &Adjustment) -> impl Iterator<Item = Segment> + '_ {
    adjustment.details.chunks(CAS_CAPACITY).map(|details| {
        let mut out = segment!("CAS", &adjustment.group_code);
        for detail in details {
            let quantity = detail.quantity.map(format_number);
            out.elements.extend([
                Element::from(&detail.reason_code),
                format_amount(detail.amount).into(),
                quantity.unwrap_or_default().into(),
            ]);
        }
        out
    })
}

/// An NM1 for an organisation.
pub fn organisation(entity: &str, name: &str, qualifier: &str, identifier: &str) -> Segment {
    segment!(
        "NM1", entity, "2", name, "", "", "", "", qualifier, identifier
    )
}

/// An NM1 for a person. The suffix is separate because only an 837P carries one.
pub fn person(
    entity: &str,
    name: &PersonName,
    suffix: Option<&String>,
    qualifier: &str,
    identifier: &str,
) -> Segment {
    segment!(
        "NM1",
        entity,
        "1",
        &name.family,
        &name.given,
        name.middle.as_deref().unwrap_or_default(),
        "",
        suffix.map_or("", String::as_str),
        qualifier,
        identifier,
    )
}

/// The DMG segment, which carries a birth date and a gender or carries nothing.
///
/// The gender arrives as its code, because an inquiry has fewer of them than a claim.
pub fn demographics(birth_date: Option<NaiveDate>, gender: Option<&str>) -> Option<Segment> {
    birth_date
        .zip(gender)
        .map(|(born, gender)| segment!("DMG", "D8", date8(born), gender))
}

/// A DTP segment. A span is written as a range only when it has a second day.
pub fn dated(qualifier: &str, dates: ServiceDates) -> Segment {
    let from = date8(dates.from);
    match dates.to {
        Some(to) => segment!("DTP", qualifier, "RD8", format!("{from}-{}", date8(to))),
        None => segment!("DTP", qualifier, "D8", from),
    }
}

/// The same, for the segments that only ever carry one day.
pub fn dated_day(qualifier: &str, day: NaiveDate) -> Segment {
    dated(
        qualifier,
        ServiceDates {
            from: day,
            to: None,
        },
    )
}

/// A number or a code without what people write in it to read it more easily, as in `M25.511`,
/// `05452-0114` or `(508) 555-0137`. The standard has no room for that, and a payer that finds it does
/// not know the value.
pub fn unpunctuated(value: &str) -> String {
    value.replace(['.', '-', ' ', '(', ')'], "")
}

/// How many diagnoses one HI segment holds, and so how many a claim or a request can carry.
pub const MAX_DIAGNOSES: usize = 12;

/// The HI segment.
///
/// The first diagnosis is principal and the rest are not. A payer rejects a claim with two principal
/// diagnoses, and reads a request with several as unrelated conditions, so the qualifier is assigned
/// rather than accepted.
pub fn diagnoses(codes: &[String]) -> Segment {
    let qualifiers = std::iter::once("ABK").chain(std::iter::repeat("ABF"));
    Segment {
        tag: "HI".into(),
        elements: qualifiers
            .zip(codes)
            .map(|(qualifier, code)| [qualifier, &unpunctuated(code)].into())
            .collect(),
    }
}

/// `Y` or `N`.
pub const fn yes_no(value: bool) -> &'static str {
    if value { "Y" } else { "N" }
}

/// Refuses more of something than one `document` can carry.
pub fn check_limit(
    document: &str,
    count: usize,
    limit: usize,
    what: &str,
    path: &str,
) -> Result<(), Error> {
    if count <= limit {
        Ok(())
    } else {
        Err(Error::precondition(
            path,
            format!("{document} carries at most {limit} {what}, received {count}"),
        ))
    }
}

/// Refuses an NPI that is not ten digits.
pub fn check_npi(npi: &str, path: &str) -> Result<(), Error> {
    if npi.len() == 10 && npi.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(())
    } else {
        Err(Error::precondition(
            path,
            format!("an NPI must be ten digits, received \"{npi}\""),
        ))
    }
}
