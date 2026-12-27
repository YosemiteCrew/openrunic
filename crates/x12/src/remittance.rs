//! The 835 remittance decoder: what the payer decided, and why.
//!
//! An 835 is not a payment notice, it is an adjudication record. The money is the easy part; the
//! reason codes decide whether a balance is written off, billed to the patient, appealed or rebilled
//! to a secondary. So this decoder keeps every CAS triplet exactly as it arrived, stacking included.
//! The lossy projection into flat ledger rows happens separately, in [`Remittance::lines`], so that a
//! row can be explained from the structure it came from.

use jiff::civil::Date;

use crate::domain::{Adjustment, AdjustmentDetail, CAS_CAPACITY};
use crate::error::Error;
use crate::format::Cents;
use crate::reader::{ControlNumberEcho, Transaction, decode as decode_document};
use crate::segment::{Placed, non_empty};

/// BPR: the money movement itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Financials {
    /// BPR01: `I` remittance information only, `C` payment accompanies, `H` notification.
    pub transaction_handling_code: String,
    /// BPR02.
    pub total_paid: Cents,
    /// BPR03: `C` credit, `D` debit. A debit is the payer taking money back.
    pub credit_debit_flag: String,
    /// BPR04: `ACH`, `CHK`, `NON` and friends.
    pub payment_method: String,
    /// BPR16.
    pub effective_date: Option<Date>,
}

/// TRN: the reassociation key that ties this advice to a deposit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trace {
    /// TRN02, the check or EFT number.
    pub trace_number: String,
    /// TRN03, the payer's identifier.
    pub payer_identifier: String,
}

/// A party as an N1 or NM1 segment carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Party {
    /// Its name.
    pub name: String,
    /// What kind of identifier follows.
    pub identifier_qualifier: Option<String>,
    /// The identifier.
    pub identifier: Option<String>,
}

/// One SVC loop: a single adjudicated service line.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceLine {
    /// One-based position within its claim, assigned by the decoder.
    pub sequence: usize,
    /// SVC01-2.
    pub procedure_code: String,
    /// SVC01-3 to SVC01-6.
    pub modifiers: Vec<String>,
    /// SVC02.
    pub charged: Cents,
    /// SVC03.
    pub paid: Cents,
    /// SVC04.
    pub revenue_code: Option<String>,
    /// SVC05.
    pub units: Option<f64>,
    /// `AMT*B6`.
    pub allowed: Option<Cents>,
    /// `DTM*472`, or `DTM*150`, the first day, for a service that ran over several.
    pub service_date: Option<Date>,
    /// `REF*6R`, the line control number the 837 sent, so a claim line can be matched.
    pub line_control_number: Option<String>,
    /// Line-level CAS.
    pub adjustments: Vec<Adjustment>,
    /// `LQ*HE` remark codes, the RARC values that explain the CARCs.
    pub remark_codes: Vec<String>,
}

/// One CLP loop: a single adjudicated claim.
#[derive(Debug, Clone, PartialEq)]
pub struct Claim {
    /// CLP01, echoing the 837's CLM01. This is the match key.
    pub patient_control_number: String,
    /// CLP02: `1` processed as primary, `4` denied, `22` reversal of previous payment.
    pub status_code: String,
    /// CLP03.
    pub charged: Cents,
    /// CLP04.
    pub paid: Cents,
    /// CLP05.
    pub patient_responsibility: Cents,
    /// CLP06, the claim filing indicator.
    pub filing_indicator_code: Option<String>,
    /// CLP07, the payer's own control number for this claim.
    pub payer_control_number: Option<String>,
    /// CLP08.
    pub facility_code: Option<String>,
    /// CLP09.
    pub frequency_code: Option<String>,
    /// `NM1*QC`.
    pub patient: Option<Party>,
    /// `NM1*74`.
    pub corrected_patient: Option<Party>,
    /// Claim-level CAS, which applies to the claim as a whole rather than a line.
    pub adjustments: Vec<Adjustment>,
    /// AMT segments at claim level.
    pub amounts: Vec<QualifiedAmount>,
    /// DTM segments at claim level.
    pub dates: Vec<QualifiedDate>,
    /// Its service lines.
    pub lines: Vec<ServiceLine>,
}

/// A qualified monetary amount, e.g. `AU` coverage amount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualifiedAmount {
    /// What the amount is.
    pub qualifier: String,
    /// The amount.
    pub amount: Cents,
}

/// A qualified date, e.g. `232` statement period start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualifiedDate {
    /// What the date is.
    pub qualifier: String,
    /// The date.
    pub date: Date,
}

/// PLB: an adjustment against the provider rather than against a claim.
///
/// These reconcile a deposit that does not equal the sum of its claims: a prior overpayment being
/// recouped, an interest payment, a capitation withhold. Ignoring them is how an ERA posts to the cent
/// and the bank balance still disagrees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderAdjustment {
    /// PLB01.
    pub provider_identifier: String,
    /// PLB02, the fiscal period end.
    pub fiscal_period_date: Option<Date>,
    /// PLB03-1 and its later slots.
    pub reason_code: String,
    /// PLB03-2 and its later slots.
    pub reference_identifier: Option<String>,
    /// PLB04 and its later slots.
    pub amount: Cents,
}

/// A fully decoded remittance advice.
#[derive(Debug, Clone, PartialEq)]
pub struct Remittance {
    /// The money.
    pub financials: Financials,
    /// What ties it to a deposit.
    pub trace: Trace,
    /// `DTM*405`.
    pub production_date: Option<Date>,
    /// Who paid.
    pub payer: Party,
    /// Who was paid.
    pub payee: Party,
    /// What was decided, claim by claim.
    pub claims: Vec<Claim>,
    /// What was decided about the provider.
    pub provider_adjustments: Vec<ProviderAdjustment>,
    /// What it arrived under.
    pub control_numbers: ControlNumberEcho,
}

/// The implementation convention this decoder expects in ST03 and GS08.
pub const IMPLEMENTATION: &str = "005010X221A1";

/// Decodes a complete 835 interchange.
///
/// # Errors
///
/// When the envelope does not reconcile, when a required segment is missing, or when an amount, a date
/// or a count is present and unreadable. A remittance that fails is never partially returned.
pub fn decode(raw: &str) -> Result<Remittance, Error> {
    decode_document(raw, "835", |transaction, _, control_numbers| {
        map(transaction, control_numbers)
    })
}

/// Which loop the decoder is inside.
///
/// The 835 is a flat segment stream with implicit loops. Whether a CAS belongs to a line or to a claim
/// is decided by this and nothing else, and getting it wrong is the single most common way an ERA
/// parser mis-posts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Loop {
    Header,
    Claim,
    Line,
}

fn map(transaction: &Transaction, control_numbers: ControlNumberEcho) -> Result<Remittance, Error> {
    let mut financials = None;
    let mut trace = None;
    let mut production_date = None;
    let mut payer = None;
    let mut payee = None;
    let mut claims: Vec<Claim> = Vec::new();
    let mut provider_adjustments = Vec::new();
    let mut inside = Loop::Header;

    for current in transaction.body() {
        // The claim, and the line within it, that a segment here belongs to.
        let mut claim = claims.last_mut().filter(|_| inside != Loop::Header);

        match current.tag() {
            "BPR" => {
                financials = Some(Financials {
                    transaction_handling_code: current.simple(1).to_owned(),
                    total_paid: current.required_amount(2)?,
                    credit_debit_flag: current.simple(3).to_owned(),
                    payment_method: current.simple(4).to_owned(),
                    effective_date: current.date(16)?,
                });
            }
            "TRN" => {
                trace = Some(Trace {
                    trace_number: current.simple(2).to_owned(),
                    payer_identifier: current.simple(3).to_owned(),
                });
            }
            "N1" => {
                let party = Party {
                    name: current.simple(2).to_owned(),
                    identifier_qualifier: current.text(3),
                    identifier: current.text(4),
                };
                match current.simple(1) {
                    "PR" => payer = Some(party),
                    "PE" => payee = Some(party),
                    _ => {}
                }
            }
            "CLP" => {
                claims.push(read_claim(current)?);
                inside = Loop::Claim;
            }
            "SVC" => {
                let Some(claim) = claim else {
                    return Err(misplaced(current, &["CLP"]));
                };
                let line = read_line(current, claim.lines.len() + 1)?;
                claim.lines.push(line);
                inside = Loop::Line;
            }
            "PLB" => {
                provider_adjustments.extend(read_provider_adjustments(current)?);
                inside = Loop::Header;
            }
            "CAS" => {
                let adjustment = read_adjustment(current)?;
                let Some(claim) = claim else {
                    return Err(misplaced(current, &["CLP", "SVC"]));
                };
                match line_of(claim, inside) {
                    Some(line) => line.adjustments.push(adjustment),
                    None => claim.adjustments.push(adjustment),
                }
            }
            "DTM" => {
                let Some(date) = current.date(2)? else {
                    continue;
                };
                match claim {
                    Some(claim) => date_in(claim, inside, current.simple(1), date),
                    None if current.simple(1) == "405" => production_date = Some(date),
                    None => {}
                }
            }
            "AMT" => {
                let amount = current.required_amount(2)?;
                if let Some(claim) = claim {
                    amount_in(claim, inside, current.simple(1), amount);
                }
            }
            "NM1" => {
                if let Some(claim) = claim {
                    let party = Party {
                        name: current.party_name(),
                        identifier_qualifier: current.text(8),
                        identifier: current.text(9),
                    };
                    match current.simple(1) {
                        "QC" => claim.patient = Some(party),
                        "74" => claim.corrected_patient = Some(party),
                        _ => {}
                    }
                }
            }
            tag @ ("REF" | "LQ") => {
                let line = claim.as_mut().and_then(|claim| line_of(claim, inside));
                match (line, tag, current.simple(1)) {
                    (Some(line), "REF", "6R") => {
                        line.line_control_number = Some(current.simple(2).to_owned());
                    }
                    (Some(line), "LQ", "HE") => {
                        line.remark_codes.push(current.simple(2).to_owned());
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    Ok(Remittance {
        financials: financials.ok_or_else(|| missing("BPR"))?,
        trace: trace.ok_or_else(|| missing("TRN"))?,
        production_date,
        payer: payer.ok_or_else(|| missing("N1*PR"))?,
        payee: payee.ok_or_else(|| missing("N1*PE"))?,
        claims,
        provider_adjustments,
        control_numbers,
    })
}

fn line_of(claim: &mut Claim, inside: Loop) -> Option<&mut ServiceLine> {
    claim.lines.last_mut().filter(|_| inside == Loop::Line)
}

/// A date on a line is the one of the service. All the others belong to the claim.
fn date_in(claim: &mut Claim, inside: Loop, qualifier: &str, date: Date) {
    match line_of(claim, inside) {
        Some(line) if matches!(qualifier, "472" | "150") => line.service_date = Some(date),
        Some(_) => {}
        None => claim.dates.push(QualifiedDate {
            qualifier: qualifier.to_owned(),
            date,
        }),
    }
}

/// An amount on a line is what the payer allows for it. All the others belong to the claim.
fn amount_in(claim: &mut Claim, inside: Loop, qualifier: &str, amount: Cents) {
    match line_of(claim, inside) {
        Some(line) if qualifier == "B6" => line.allowed = Some(amount),
        Some(_) => {}
        None => claim.amounts.push(QualifiedAmount {
            qualifier: qualifier.to_owned(),
            amount,
        }),
    }
}

fn read_claim(current: Placed<'_>) -> Result<Claim, Error> {
    Ok(Claim {
        patient_control_number: current.simple(1).to_owned(),
        status_code: current.simple(2).to_owned(),
        charged: current.required_amount(3)?,
        paid: current.required_amount(4)?,
        patient_responsibility: current.amount(5)?.unwrap_or_default(),
        filing_indicator_code: current.text(6),
        payer_control_number: current.text(7),
        facility_code: current.text(8),
        frequency_code: current.text(9),
        patient: None,
        corrected_patient: None,
        adjustments: Vec::new(),
        amounts: Vec::new(),
        dates: Vec::new(),
        lines: Vec::new(),
    })
}

fn read_line(current: Placed<'_>, sequence: usize) -> Result<ServiceLine, Error> {
    Ok(ServiceLine {
        sequence,
        // SVC01 is a composite: qualifier, procedure code, then up to four modifiers.
        procedure_code: current.component(1, 2).to_owned(),
        modifiers: (3..=6)
            .filter_map(|component| non_empty(current.component(1, component)))
            .collect(),
        charged: current.required_amount(2)?,
        paid: current.required_amount(3)?,
        revenue_code: current.text(4),
        units: current.number(5)?,
        allowed: None,
        service_date: None,
        line_control_number: None,
        adjustments: Vec::new(),
        remark_codes: Vec::new(),
    })
}

/// Reads one CAS segment, including its stacking.
///
/// CAS carries a group code and then up to six independent reason, amount and quantity triplets in
/// fixed slots. Reading only the first is the classic ERA bug: a claim whose write-off, deductible and
/// coinsurance all arrived in one segment posts as if only the write-off happened, and the patient
/// never gets billed.
fn read_adjustment(current: Placed<'_>) -> Result<Adjustment, Error> {
    let mut details = Vec::new();
    for position in (2..).step_by(3).take(CAS_CAPACITY) {
        if let Some(reason_code) = current.text(position) {
            details.push(AdjustmentDetail {
                reason_code,
                amount: current.required_amount(position + 1)?,
                quantity: current.number(position + 2)?,
            });
        }
    }
    if details.is_empty() {
        return Err(Error::MissingElement {
            message: "a CAS segment must carry at least one adjustment reason".into(),
            at: current.at(Some(2)),
        });
    }
    Ok(Adjustment {
        group_code: current.simple(1).to_owned(),
        details,
    })
}

/// PLB stacks up to six reason and amount pairs the same way CAS stacks triplets.
fn read_provider_adjustments(current: Placed<'_>) -> Result<Vec<ProviderAdjustment>, Error> {
    let fiscal_period_date = current.date(2)?;
    let mut out = Vec::new();
    for position in (3..).step_by(2).take(6) {
        if let Some(reason_code) = current.text(position) {
            out.push(ProviderAdjustment {
                provider_identifier: current.simple(1).to_owned(),
                fiscal_period_date,
                reason_code,
                reference_identifier: non_empty(current.component(position, 2)),
                amount: current.required_amount(position + 1)?,
            });
        }
    }
    Ok(out)
}

fn misplaced(current: Placed<'_>, expected: &'static [&'static str]) -> Error {
    Error::UnexpectedSegment {
        message: format!("{} appeared outside the loop it belongs to", current.tag()),
        at: current.at(None),
        expected,
    }
}

fn missing(tag: &'static str) -> Error {
    Error::MissingSegment {
        message: format!("the remittance has no {tag} segment"),
        tag,
    }
}

/// One flat ledger row per adjudicated service.
///
/// A single headline adjustment group and reason, because that shape is what makes the
/// accounts-receivable work queue a single indexed scan. It is not the system of record for
/// adjudication detail; the [`Remittance`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemittanceLine {
    /// One-based across the whole advice.
    pub sequence: usize,
    /// The payer's control number for the claim.
    pub payer_control_number: Option<String>,
    /// Ours.
    pub patient_control_number: String,
    /// The procedure, absent for a claim answered without service lines.
    pub code: Option<String>,
    /// What was billed.
    pub charged: Cents,
    /// What the payer allowed, as reported or as derived.
    pub allowed: Cents,
    /// What it paid.
    pub paid: Cents,
    /// What the patient can be billed.
    pub patient_responsibility: Cents,
    /// The headline adjustment's group.
    pub adjustment_group_code: Option<String>,
    /// The headline adjustment's reason.
    pub adjustment_reason_code: Option<String>,
    /// Its remarks.
    pub remark_codes: Vec<String>,
    /// When the service happened.
    pub service_date: Option<Date>,
    /// The control number the 837 sent for the line.
    pub line_control_number: Option<String>,
}

impl Remittance {
    /// Projects the remittance into the flat rows the ledger posts from.
    ///
    /// A claim that arrives with no SVC loops still produces one row. Payers do send claim-level-only
    /// remittances, most often on denials, and dropping them would leave the claim looking unanswered
    /// forever.
    #[must_use]
    pub fn lines(&self) -> Vec<RemittanceLine> {
        let mut rows: Vec<RemittanceLine> = Vec::new();
        for claim in &self.claims {
            if claim.lines.is_empty() {
                let coverage = claim.amounts.iter().find(|found| found.qualifier == "AU");
                let derived = claim.paid.saturating_add(claim.patient_responsibility);
                rows.push(RemittanceLine {
                    allowed: coverage.map_or(derived, |found| found.amount),
                    ..claim.row(&claim.adjustments)
                });
            }
            rows.extend(claim.lines.iter().map(|line| RemittanceLine {
                code: Some(line.procedure_code.clone()),
                charged: line.charged,
                allowed: line.allowed.unwrap_or_else(|| {
                    // What the patient cannot be billed is what "allowed" nets out.
                    let written_off = total(&line.adjustments, |group| group != "PR");
                    line.charged.saturating_sub(written_off)
                }),
                paid: line.paid,
                patient_responsibility: total(&line.adjustments, |group| group == "PR"),
                remark_codes: line.remark_codes.clone(),
                service_date: line.service_date,
                line_control_number: line.line_control_number.clone(),
                ..claim.row(&line.adjustments)
            }));
        }
        for (sequence, row) in (1..).zip(&mut rows) {
            row.sequence = sequence;
        }
        rows
    }
}

impl Claim {
    /// The claim's own figures as a row, with the headline of the given adjustments.
    fn row(&self, adjustments: &[Adjustment]) -> RemittanceLine {
        let headline = headline(adjustments);
        RemittanceLine {
            sequence: 0,
            payer_control_number: self.payer_control_number.clone(),
            patient_control_number: self.patient_control_number.clone(),
            code: None,
            charged: self.charged,
            allowed: 0,
            paid: self.paid,
            patient_responsibility: self.patient_responsibility,
            adjustment_group_code: headline.map(|(group, _)| group.to_owned()),
            adjustment_reason_code: headline.map(|(_, reason)| reason.to_owned()),
            remark_codes: Vec::new(),
            service_date: None,
            line_control_number: None,
        }
    }
}

/// The adjustment with the largest absolute amount, ties broken by document order.
///
/// That is the one a biller wants to see first when triaging. Picking the first in the document would
/// usually surface a one-cent rounding adjustment ahead of a full denial.
fn headline(adjustments: &[Adjustment]) -> Option<(&str, &str)> {
    adjustments
        .iter()
        .flat_map(|adjustment| adjustment.details.iter().map(move |why| (adjustment, why)))
        .min_by_key(|(_, why)| std::cmp::Reverse(why.amount.unsigned_abs()))
        .map(|(adjustment, why)| (adjustment.group_code.as_str(), why.reason_code.as_str()))
}

/// The amounts of the matching groups together. A sum no amount can hold stops at the largest one,
/// where wrapping around would turn money owed into money due.
fn total(adjustments: &[Adjustment], matches: fn(&str) -> bool) -> Cents {
    adjustments
        .iter()
        .filter(|adjustment| matches(&adjustment.group_code))
        .flat_map(|adjustment| &adjustment.details)
        .fold(0, |sum: Cents, detail| sum.saturating_add(detail.amount))
}
