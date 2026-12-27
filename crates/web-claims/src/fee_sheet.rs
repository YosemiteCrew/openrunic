//! What stands on the fee sheet of a visit, what it comes to, and what keeps it from being billed.

use std::collections::BTreeSet;

use jiff::SignedDuration;
use openrunic_api_claims::charges::{ChargeAnswer, ChargeChange, ChargeDetails, ChargeQuery};
use openrunic_api_claims::claims::{ClaimAnswer, ClaimQuery};
use openrunic_api_claims::coverage::{CoverageAnswer, CoverageQuery};
use openrunic_api_claims::path;
use openrunic_api_clinical::encounters::EncounterAnswer;
use openrunic_api_clinical::path::PROBLEMS;
use openrunic_api_clinical::problems::{ProblemAnswer, ProblemQuery};
use openrunic_api_core::{Page as Rows, PaymentAnswer};
use openrunic_api_patients::appointments::AppointmentAnswer;
use openrunic_api_patients::path::{PATIENTS, appointment};
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_payments::path::{PAYMENTS, allocations};
use openrunic_api_payments::payments::{AllocationAnswer, PaymentQuery};
use openrunic_api_platform::path::USERS;
use openrunic_api_platform::users::{UserAnswer, UserQuery};
use openrunic_app_core::{Answer, Visit};
use openrunic_database::tables::clinical::{ConditionCategory, ConditionVerificationStatus};
use openrunic_database::tables::financial::{
    ChargeItemStatus, ClaimStatus, PaymentSource, PaymentStatus,
};
use openrunic_database::tables::registration::CoverageStatus;
use openrunic_i18n::{Language, Message, message, say};
use openrunic_schema::Instant;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::insurance::place;
use crate::shared::{dollars, known, sum};

/// How long before a visit its copay can have been taken. It is taken at the desk, or online in the days before.
const AHEAD: SignedDuration = SignedDuration::from_hours(7 * 24);

/// How many diagnoses a line of a claim can point at.
pub(crate) const POINTERS: usize = 4;

/// How many diagnoses a claim has room for.
const DIAGNOSES: usize = 12;

/// A visit with its charges, and with everything that decides whether they can be billed.
pub(crate) struct FeeSheet {
    pub(crate) encounter: EncounterAnswer,
    pub(crate) patient: Option<PatientAnswer>,
    /// Whoever saw the patient.
    pub(crate) provider: Option<UserAnswer>,
    /// What the visit was booked as.
    pub(crate) appointment: Option<AppointmentAnswer>,
    /// In the order in which they were captured. One that was removed stays where it was.
    pub(crate) charges: Vec<ChargeAnswer>,
    /// What was found out on the visit. A charge points at a diagnosis by its place, so the order has to stay.
    diagnoses: Vec<ProblemAnswer>,
    /// The insurance that pays first and covers the day.
    pub(crate) coverage: Option<CoverageAnswer>,
    /// What the patient has paid towards this visit. Nothing, when whoever is looking may not know.
    pub(crate) collected: Option<i64>,
    /// The claims for this visit. Nothing, when whoever is looking may not know.
    pub(crate) claims: Option<Vec<ClaimAnswer>>,
}

impl FeeSheet {
    pub(crate) async fn of(visit: &Visit, encounter: EncounterAnswer) -> Answer<Self> {
        let (encounter_id, patient_id) = (Some(encounter.id), Some(encounter.patient_id));
        let charges = ChargeQuery {
            encounter_id,
            ..ChargeQuery::default()
        };
        let mut charges: Vec<ChargeAnswer> = visit.all(path::CHARGES, &charges).await?;
        charges.sort_by_key(|charge| charge.created_at);
        let diagnoses = ProblemQuery {
            encounter_id,
            category: Some(ConditionCategory::EncounterDiagnosis),
            ..ProblemQuery::default()
        };
        let mut diagnoses: Vec<ProblemAnswer> = visit.all(PROBLEMS, &diagnoses).await?;
        diagnoses.sort_by_key(|diagnosis| (diagnosis.recorded_at, diagnosis.created_at));
        let coverages = CoverageQuery {
            patient_id,
            status: Some(CoverageStatus::Active),
            ..CoverageQuery::default()
        };
        let coverages: Vec<CoverageAnswer> = visit.all(path::COVERAGE, &coverages).await?;
        let claims = ClaimQuery {
            encounter_id,
            ..ClaimQuery::default()
        };
        let staff = visit.all(USERS, &UserQuery::default()).await;
        let staff: Vec<UserAnswer> = staff.unwrap_or_default();
        let kind = match encounter.appointment_id {
            Some(id) => visit.get(&appointment(id)).await.ok(),
            None => None,
        };
        Ok(Self {
            patient: visit.named(PATIENTS, patient_id).await.into_iter().next(),
            provider: staff
                .into_iter()
                .find(|person| person.id == encounter.provider_id),
            appointment: kind,
            charges: without_restored(charges),
            diagnoses,
            coverage: first_covering(coverages, &encounter),
            collected: known(collected(visit, &encounter).await)?,
            claims: known(visit.all(path::CLAIMS, &claims).await)?,
            encounter,
        })
    }

    /// The claims that were made from this sheet and still stand. One that was voided or replaced does not.
    pub(crate) fn standing(&self) -> impl Iterator<Item = &ClaimAnswer> {
        let is_over =
            |claim: &ClaimAnswer| matches!(claim.status, ClaimStatus::Void | ClaimStatus::Rebilled);
        let claims = self.claims.iter().flatten();
        claims.filter(move |claim| !is_over(claim))
    }

    /// The draft that marking the visit ready again takes the place of.
    pub(crate) fn draft(&self) -> Option<&ClaimAnswer> {
        self.standing()
            .find(|claim| claim.status == ClaimStatus::Draft)
    }

    /// The claim that somebody marked as rebilled, and that nothing has replaced so far.
    pub(crate) fn unreplaced(&self) -> Option<&ClaimAnswer> {
        let claims = || self.claims.iter().flatten();
        let is_replaced = |claim: &ClaimAnswer| {
            claims().any(|other| {
                other.prior_claim_id == Some(claim.id) && other.status != ClaimStatus::Void
            })
        };
        claims().find(|claim| claim.status == ClaimStatus::Rebilled && !is_replaced(claim))
    }

    /// Whether the charges can no longer be changed. They are on a claim then, and the claim would say something else. As
    /// long as that is a draft, `correct` opens the sheet again, and the claim is made anew afterwards.
    pub(crate) fn is_locked(&self, correct: bool) -> bool {
        self.standing()
            .any(|claim| !correct || claim.status != ClaimStatus::Draft)
    }

    /// The diagnoses that a charge can point at, each with its place. One that turned out to be wrong pays for nothing and
    /// is on no claim, and the others keep their places.
    pub(crate) fn diagnoses(&self) -> impl Iterator<Item = (i32, &ProblemAnswer)> {
        use ConditionVerificationStatus::{EnteredInError, Refuted};

        let places = (1..).zip(&self.diagnoses).take(DIAGNOSES);
        places.filter(|(_, one)| !matches!(one.verification_status, EnteredInError | Refuted))
    }

    /// The places of the diagnoses that pay for a charge. A place at which the visit has no diagnosis pays for nothing.
    pub(crate) fn justified_by(&self, charge: &ChargeAnswer) -> Vec<i32> {
        let mut places = charge.diagnosis_pointers.clone();
        places.retain(|place| self.diagnoses().any(|(known, _)| known == *place));
        places
    }

    /// The charges that are billed, which are all but those that somebody has removed.
    pub(crate) fn kept(&self) -> impl Iterator<Item = &ChargeAnswer> {
        self.charges.iter().filter(|charge| !is_removed(charge))
    }

    pub(crate) fn copay_due(&self) -> i64 {
        let copay = self
            .coverage
            .as_ref()
            .and_then(|coverage| coverage.copay_cents);
        copay.map_or(0, i64::from)
    }

    /// What is wrong with the sheet, in the order of the lines. `lines` is what stands in the form.
    pub(crate) fn findings(&self, t: Language, lines: &[Line]) -> Vec<Finding> {
        let blocks = |text: String| Finding { blocks: true, text };
        let advises = |text: String| Finding {
            blocks: false,
            text,
        };
        let mut found = Vec::new();
        if self.kept().next().is_none() {
            found.push(blocks(
                say!(t, "billing.scrub.finding.noCharges").to_owned(),
            ));
        }
        let unjustified = self
            .kept()
            .filter(|charge| self.justified_by(charge).is_empty());
        found.extend(unjustified.map(|charge| {
            blocks(say!(
                t,
                "billing.scrub.finding.unjustified",
                code = charge.code
            ))
        }));
        if self.coverage.is_none() {
            found.push(blocks(
                say!(t, "billing.scrub.finding.noInsurance").to_owned(),
            ));
        }
        let mut seen = BTreeSet::new();
        for charge in self.kept() {
            let is_again = !seen.insert(charge.code.as_str());
            let line = lines.iter().find(|line| line.charge == Some(charge.id));
            if is_again && line.is_none_or(|line| line.modifiers(charge).is_empty()) {
                found.push(advises(say!(
                    t,
                    "billing.scrub.finding.duplicate",
                    code = charge.code
                )));
            }
        }
        let open = self.collected.map(|collected| self.copay_due() - collected);
        if let Some(open) = open.filter(|open| *open > 0) {
            let amount = dollars(t, open).text();
            found.push(advises(say!(
                t,
                "billing.scrub.finding.copay",
                amount = amount
            )));
        }
        found
    }
}

/// Something that stands on the sheet and should not, or the other way round.
pub(crate) struct Finding {
    /// Whether the visit cannot be billed like this. Everything else is only worth another look.
    pub(crate) blocks: bool,
    pub(crate) text: String,
}

pub(crate) fn is_removed(charge: &ChargeAnswer) -> bool {
    charge.status == ChargeItemStatus::Voided
}

/// Leaves out what was removed and is back. The API never takes a removal back, so restoring makes a new charge like the
/// old one, and two rows would say that the service was given twice.
fn without_restored(charges: Vec<ChargeAnswer>) -> Vec<ChargeAnswer> {
    let mut back = BTreeSet::new();
    let mut gone = BTreeSet::new();
    for removed in charges.iter().filter(|charge| is_removed(charge)) {
        let is_same = |later: &&ChargeAnswer| {
            later.id != removed.id
                && later.code == removed.code
                && later.created_at >= removed.updated_at
                && !back.contains(&later.id)
        };
        if let Some(later) = charges.iter().find(is_same) {
            back.insert(later.id);
            gone.insert(removed.id);
        }
    }
    let mut charges = charges;
    charges.retain(|charge| !gone.contains(&charge.id));
    charges
}

fn first_covering(
    mut coverages: Vec<CoverageAnswer>,
    encounter: &EncounterAnswer,
) -> Option<CoverageAnswer> {
    let day = encounter.started_at.day();
    let covers = |coverage: &CoverageAnswer| {
        coverage.effective_from.is_none_or(|from| from <= day)
            && coverage.effective_to.is_none_or(|to| day <= to)
    };
    coverages.retain(covers);
    coverages
        .into_iter()
        .min_by_key(|coverage| place(coverage.rank))
}

/// What the patient has paid towards the visit: the parts of their payments that went to a charge of it.
async fn collected(visit: &Visit, encounter: &EncounterAnswer) -> Answer<i64> {
    let payments = PaymentQuery {
        patient_id: Some(encounter.patient_id),
        status: Some(PaymentStatus::Posted),
        from: Some(Instant::from(*encounter.started_at - AHEAD)),
        ..PaymentQuery::default()
    };
    let mut payments: Vec<PaymentAnswer> = visit.all(PAYMENTS, &payments).await?;
    // What they pay online comes through a partner. Everything else is from an insurer.
    payments.retain(|payment| {
        matches!(
            payment.source,
            PaymentSource::Patient | PaymentSource::Adapter
        )
    });
    let mut collected = 0;
    for payment in payments {
        let parts: Rows<AllocationAnswer> = visit.get(&allocations(payment.id)).await?;
        let here = parts
            .data
            .iter()
            .filter(|part| part.encounter_id == Some(encounter.id));
        collected += sum(here.map(|part| part.amount_cents));
    }
    Ok(collected)
}

/// A charge as it stands in the form. A diagnosis is linked with a button of its own, so it is not in here.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Line {
    pub(crate) charge: Option<Uuid>,
    /// The units and the modifier that the page was drawn with. Whoever saves the sheet stores what they have typed
    /// themselves, and does not take back what somebody else has changed since.
    pub(crate) was: String,
    /// The first modifier. The others are shown, and stay as they are.
    pub(crate) modifier: String,
    pub(crate) units: String,
}

impl Line {
    /// The charge as the API has it.
    pub(crate) fn of(charge: &ChargeAnswer) -> Self {
        let line = Self {
            charge: Some(charge.id),
            was: String::new(),
            modifier: charge.modifiers.first().cloned().unwrap_or_default(),
            units: charge.units.to_string(),
        };
        Self {
            was: line.says(),
            ..line
        }
    }

    fn says(&self) -> String {
        format!("{} {}", self.units.trim(), self.modifier)
    }

    /// Whether somebody has typed something else than the page was drawn with.
    pub(crate) fn is_typed(&self) -> bool {
        self.was != self.says()
    }

    /// Whether the API has something else by now than the page was drawn with.
    pub(crate) fn is_outdated(&self, charge: &ChargeAnswer) -> bool {
        self.was != Self::of(charge).was
    }

    fn has_same_units(&self, charge: &ChargeAnswer) -> bool {
        self.units.trim() == charge.units.to_string()
    }

    /// All modifiers of the charge, with what was chosen in the first place.
    fn modifiers(&self, charge: &ChargeAnswer) -> Vec<String> {
        let first = Some(&self.modifier).filter(|modifier| !modifier.is_empty());
        let others = charge.modifiers.iter().skip(1);
        let others = others.filter(|other| **other != self.modifier);
        first.into_iter().chain(others).cloned().collect()
    }

    /// What the line comes to with the units that were typed.
    ///
    /// # Errors
    ///
    /// With what is wrong with the units.
    pub(crate) fn cents(&self, charge: &ChargeAnswer) -> Result<i32, Message> {
        if self.has_same_units(charge) {
            return Ok(charge.total_price_cents);
        }
        let units = self
            .units
            .trim()
            .parse()
            .ok()
            .filter(|units: &i32| *units > 0);
        let units = units.ok_or(message!("billing.charges.mistake.units"))?;
        let cents = charge.unit_price_cents.checked_mul(units);
        cents.ok_or(message!("billing.charges.mistake.tooMuch"))
    }

    /// What has to change in the API, if anything.
    ///
    /// # Errors
    ///
    /// As [`Line::cents`].
    pub(crate) fn change(&self, charge: &ChargeAnswer) -> Result<Option<ChargeChange>, Message> {
        let cents = self.cents(charge)?;
        let units = self.units.trim().parse().ok();
        let units = units.filter(|_: &f64| !self.has_same_units(charge));
        let modifiers = Some(self.modifiers(charge)).filter(|chosen| *chosen != charge.modifiers);
        if units.is_none() && modifiers.is_none() {
            return Ok(None);
        }
        Ok(Some(ChargeChange {
            total_price_cents: units.map(|_| cents),
            details: ChargeDetails {
                units,
                modifiers,
                ..ChargeDetails::default()
            },
            ..ChargeChange::default()
        }))
    }
}

/// The letter that stands for a diagnosis: A for the first.
pub(crate) fn pointer(place: usize) -> String {
    let letter = u8::try_from(place)
        .ok()
        .and_then(|place| b'A'.checked_add(place));
    letter.map_or_else(String::new, |letter| char::from(letter).to_string())
}

#[cfg(test)]
mod tests {
    use super::pointer;

    #[test]
    fn diagnoses_have_the_letters_of_a_claim_form() {
        let letters: Vec<_> = (0..12).map(pointer).collect();
        assert_eq!(letters.concat(), "ABCDEFGHIJKL");
    }
}
