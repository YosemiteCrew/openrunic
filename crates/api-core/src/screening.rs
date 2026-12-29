//! What a medicine is checked against before somebody orders it.
//!
//! Our own screen asks for this before a prescription, and by CDS Hooks the program of somebody else does. The document
//! that another practice gets says what the patient takes as well. All of them have to look at the same part of the
//! chart, and no group of routes depends on another, so it is said here. The pages of a chart have the answers of the API
//! in place of the rows, and count a prescription by the same rule: [`beside_the_list`].
//!
//! That nothing was found says something about the patient as well. So whoever answers with it reads the
//! [`Patient`](openrunic_database::tables::registration::Patient) first, which refuses somebody who does not
//! look after them.

use openrunic_clinical_safety::{Criticality, ProposedMedication, RecordedAllergy};
use openrunic_database::{
    Filter, Order,
    tables::clinical::{
        AllergyCategory, AllergyClinicalStatus, AllergyCriticality, AllergyIntolerance,
        MedicationRequest, MedicationRequestStatus, MedicationStatement, MedicationStatementStatus,
    },
};
use openrunic_schema::{Day, Instant};
use uuid::Uuid;

use crate::{Caller, Problem};

/// The states in which a prescription counts: from its signature until it is cancelled.
const IN_FORCE: [MedicationRequestStatus; 4] = [
    MedicationRequestStatus::Signed,
    MedicationRequestStatus::Transmitted,
    MedicationRequestStatus::Active,
    MedicationRequestStatus::OnHold,
];

/// Everything that the patient is allergic to, whatever it is, the latest first.
///
/// # Errors
///
/// When the caller does not look after this patient.
pub async fn active_allergies(
    caller: &mut Caller,
    patient: Uuid,
) -> Result<Vec<AllergyIntolerance>, Problem> {
    // What was resolved or refuted is no reason to warn. Whoever is warned of it all the same learns not
    // to read the warnings.
    let active = Filter::default()
        .is("patientId", patient)
        .is("clinicalStatus", AllergyClinicalStatus::Active);
    caller.all(&active, &[Order::Falling("recordedAt")]).await
}

/// The allergies that can speak against a medicine, the latest first.
///
/// # Errors
///
/// When the caller does not look after this patient.
pub async fn medicine_allergies(
    caller: &mut Caller,
    patient: Uuid,
) -> Result<Vec<RecordedAllergy>, Problem> {
    let mut allergies = active_allergies(caller, patient).await?;
    // An allergy to latex or to nuts is real, and no reason to warn of an antibiotic. An antibody, an insulin or a vaccine
    // is a medicine that is recorded as a biologic.
    allergies.retain(|allergy| {
        matches!(
            allergy.category,
            AllergyCategory::Medication | AllergyCategory::Biologic
        )
    });
    let recorded = |allergy: AllergyIntolerance| RecordedAllergy {
        id: allergy.id.to_string(),
        substance_code: allergy.substance_code,
        substance_display: allergy.substance_display,
        criticality: match allergy.criticality {
            AllergyCriticality::Low => Criticality::Low,
            AllergyCriticality::High => Criticality::High,
            AllergyCriticality::UnableToAssess => Criticality::UnableToAssess,
        },
        reaction_text: allergy.reaction_text,
    };
    Ok(allergies.into_iter().map(recorded).collect())
}

/// The medicines that the patient has at the moment: the active ones of their list, and after them the others that this
/// practice has prescribed. Both begin with the latest.
///
/// `but` are the entries of either kind that the question is about. Each of them would be a duplicate of itself.
///
/// # Errors
///
/// When the caller does not look after this patient.
pub async fn current_medicines(
    caller: &mut Caller,
    patient: Uuid,
    but: &[Uuid],
) -> Result<Vec<ProposedMedication>, Problem> {
    let theirs = Filter::default().is("patientId", patient);
    let mut listed: Vec<MedicationStatement> =
        caller.all(&theirs, &[Order::Falling("reportedAt")]).await?;
    // What is on hold goes on one day, and a second one would come on top of it. So what was prescribed counts meanwhile,
    // unless the question is about this very entry.
    listed.retain(|one| one.status != MedicationStatementStatus::OnHold || but.contains(&one.id));
    let mut prescribed = only_prescribed(caller, patient, &listed, but).await?;
    listed.retain(|one| one.status == MedicationStatementStatus::Active && !but.contains(&one.id));
    // Once is enough to say that they take it.
    prescribed.retain(|one| !listed.iter().any(|entry| is_about(entry, one)));
    let listed = listed.into_iter().map(|one| (one.rxnorm_code, one.display));
    let prescribed = prescribed
        .into_iter()
        .map(|one| (one.rxnorm_code, one.display));
    let medicine = |(rxnorm_code, display)| ProposedMedication {
        rxnorm_code,
        display,
    };
    Ok(listed.chain(prescribed).map(medicine).collect())
}

/// What this practice has prescribed and the patient has beside the list of their medicines, by the rule of
/// [`beside_the_list`].
///
/// `but` are the prescriptions that the question is about.
///
/// # Errors
///
/// When the caller does not look after this patient.
pub async fn only_prescribed(
    caller: &mut Caller,
    patient: Uuid,
    listed: &[MedicationStatement],
    but: &[Uuid],
) -> Result<Vec<MedicationRequest>, Problem> {
    let valid = Filter::default()
        .is("patientId", patient)
        .is_one_of("status", IN_FORCE);
    let mut valid: Vec<MedicationRequest> =
        caller.all(&valid, &[Order::Falling("writtenAt")]).await?;
    valid.retain(|one| !but.contains(&one.id));
    Ok(beside_the_list(listed, &valid)
        .into_iter()
        .cloned()
        .collect())
}

/// What this practice has prescribed and the list of their medicines does not say that they take, the latest first. With
/// the active entries of that list it is everything that they have at the moment.
///
/// # Errors
///
/// When the caller does not look after this patient.
pub async fn beside_what_they_take(
    caller: &mut Caller,
    patient: Uuid,
) -> Result<Vec<MedicationRequest>, Problem> {
    let theirs = Filter::default().is("patientId", patient);
    let listed: Vec<MedicationStatement> = caller.all(&theirs, &[]).await?;
    let mut prescribed = only_prescribed(caller, patient, &listed, &[]).await?;
    let is_taken = |one: &MedicationRequest| {
        let mut taken = listed
            .iter()
            .filter(|entry| entry.status == MedicationStatementStatus::Active);
        taken.any(|entry| is_about(entry, one))
    };
    prescribed.retain(|one| !is_taken(one));
    Ok(prescribed)
}

/// An entry on the list of what somebody takes: a row of the database, or the answer of the API about it.
pub trait Listed {
    /// The code and the name of the medicine.
    fn medicine(&self) -> (Option<&str>, &str);
    /// Whether they take it.
    fn status(&self) -> MedicationStatementStatus;
    /// The last day on which they take it.
    fn last_day(&self) -> Option<Day>;
    /// When anything about it was changed last.
    fn changed_at(&self) -> Instant;
}

/// A prescription of this practice, as a row of the database or as the answer of the API about it.
pub trait Prescribed {
    /// The code and the name of the medicine.
    fn medicine(&self) -> (Option<&str>, &str);
    /// What state it is in.
    fn status(&self) -> MedicationRequestStatus;
    /// When the pharmacy got it.
    fn sent_at(&self) -> Option<Instant>;
    /// When anything about it was changed last.
    fn changed_at(&self) -> Instant;
}

impl Listed for MedicationStatement {
    fn medicine(&self) -> (Option<&str>, &str) {
        (self.rxnorm_code.as_deref(), &self.display)
    }

    fn status(&self) -> MedicationStatementStatus {
        self.status
    }

    fn last_day(&self) -> Option<Day> {
        self.effective_end
    }

    fn changed_at(&self) -> Instant {
        self.updated_at
    }
}

impl Prescribed for MedicationRequest {
    fn medicine(&self) -> (Option<&str>, &str) {
        (self.rxnorm_code.as_deref(), &self.display)
    }

    fn status(&self) -> MedicationRequestStatus {
        self.status
    }

    fn sent_at(&self) -> Option<Instant> {
        self.transmitted_at
    }

    fn changed_at(&self) -> Instant {
        self.updated_at
    }
}

/// Those of the prescriptions that the patient has beside the list of their medicines, each medicine once. `written`
/// begins with the latest, and so does what comes back.
///
/// A prescription counts from its signature until it is cancelled. It does not end by itself, and a medicine is stopped on
/// the list. So what the list says since then counts more, and `listed` has what is over as well.
#[must_use]
pub fn beside_the_list<'a, P: Prescribed>(listed: &[impl Listed], written: &'a [P]) -> Vec<&'a P> {
    let mut prescribed: Vec<&P> = Vec::new();
    for one in written {
        let is_listed = listed
            .iter()
            .any(|entry| is_about(entry, one) && has_the_last_word(entry, one));
        let is_repeated = prescribed
            .iter()
            .any(|later| is_same_medicine(later.medicine(), one.medicine()));
        if IN_FORCE.contains(&one.status()) && !(is_listed || is_repeated) {
            prescribed.push(one);
        }
    }
    prescribed
}

/// Whether an entry of the list is about the medicine of a prescription.
pub fn is_about(entry: &impl Listed, prescription: &impl Prescribed) -> bool {
    is_same_medicine(entry.medicine(), prescription.medicine())
}

/// Whether two entries are about one medicine. The codes say so, because one name can stand for several strengths. The
/// names do when one of the two has no code, and a blank one is none.
fn is_same_medicine(one: (Option<&str>, &str), other: (Option<&str>, &str)) -> bool {
    let codes = [one.0, other.0].map(|code| code.filter(|code| !code.trim().is_empty()));
    match codes {
        [Some(one), Some(other)] => one == other,
        _ => one.1.trim().to_lowercase() == other.1.trim().to_lowercase(),
    }
}

/// Whether an entry of the list counts and the prescription of the same medicine does not. An active one says the same
/// again. One that says that they do not take it counts when it was changed after the prescription was given. An entry
/// whose last day was over by then is about an earlier time, whatever it says.
fn has_the_last_word(entry: &impl Listed, prescription: &impl Prescribed) -> bool {
    use MedicationStatementStatus::{
        Active, Completed, EnteredInError, Intended, NotTaken, OnHold, Stopped, Unknown,
    };
    // A prescription can wait for its signature for days, and no column says when it was signed. That was never after it
    // was sent, nor after its last change, so what the list said before the signature does not hide it.
    let given = prescription
        .sent_at()
        .unwrap_or_else(|| prescription.changed_at());
    if entry.last_day().is_some_and(|end| end <= given.day()) {
        return false;
    }
    match entry.status() {
        Active => true,
        Completed | Stopped | OnHold | NotTaken => entry.changed_at() > given,
        Intended | EnteredInError | Unknown => false,
    }
}
