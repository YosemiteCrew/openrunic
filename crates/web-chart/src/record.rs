//! What stands beside every page about a patient: who they are, and the lists that the rail is drawn from.

use maud::{Html, html};
use openrunic_api_clinical::allergies::AllergyAnswer;
use openrunic_api_clinical::encounters::EncounterAnswer;
use openrunic_api_clinical::notes::NoteAnswer;
use openrunic_api_clinical::path as clinical;
use openrunic_api_clinical::problems::ProblemAnswer;
use openrunic_api_core::Permission;
use openrunic_api_medications::path as medications;
use openrunic_api_medications::prescriptions::PrescriptionAnswer;
use openrunic_api_medications::statements::MedicationStatementAnswer;
use openrunic_api_patients::appointments::AppointmentAnswer;
use openrunic_api_patients::path as patients;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_payments::path as payments;
use openrunic_api_payments::statements::StatementAnswer;
use openrunic_api_platform::path as platform;
use openrunic_api_platform::session::MeAnswer;
use openrunic_api_platform::users::{UserAnswer, UserQuery};
use openrunic_app_core::{Answer, Failure, FailureKind, Visit, format};
use openrunic_i18n::{Language, say};
use openrunic_schema::{Day, Instant};
use openrunic_ui::{Badge, BadgeTone};
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::visits::{self, Visited};

/// A patient, and what is known about them.
///
/// A list that did not come is a failure here and never an empty list, so whoever draws it has to say which of the two
/// it is.
pub(crate) struct Record {
    pub patient: PatientAnswer,
    pub allergies: Answer<Vec<AllergyAnswer>>,
    pub problems: Answer<Vec<ProblemAnswer>>,
    pub medicines: Answer<Vec<MedicationStatementAnswer>>,
    /// What this practice has prescribed, the latest first.
    pub prescriptions: Answer<Vec<PrescriptionAnswer>>,
    /// The earliest first.
    pub appointments: Answer<Vec<AppointmentAnswer>>,
    /// The newest first, and only those at the sites of whoever looks at it.
    pub visits: Answer<Vec<Visited>>,
    /// At how many other visits a note was written.
    pub visits_elsewhere: usize,
    /// The statements that say what they owe, or `None` for somebody who has nothing to do with money.
    pub statements: Option<Answer<Vec<StatementAnswer>>>,
    /// Whether whoever looks at it may write in a chart. When nobody can say so, it can still be read.
    may_record: Answer<bool>,
}

impl Record {
    pub async fn read(visit: &Visit, id: Uuid) -> Answer<Self> {
        let address = patients::patient(id);
        let (patient, me) = tokio::join!(
            visit.get::<PatientAnswer>(&address),
            visit.get::<MeAnswer>(platform::ME),
        );
        // Whether there is such a patient comes first. A chart full of empty sections for somebody who does not exist
        // would look like that of somebody who has never been ill.
        let subject = say!(visit.t, "chart.boundary.patient.subject");
        let patient = patient.map_err(|failure| failure.in_a_chart(subject))?;
        let may = or_missing(me)?.map(|me| me.permissions);
        // Somebody who may not see money is not asked about it. The API writes down every refusal, and one with each
        // chart that is opened would hide the few that matter.
        let statements = async {
            match &may {
                Ok(may) if !may.contains(&Permission::PaymentRead) => None,
                Ok(_) => Some(rows(visit, payments::STATEMENTS, id).await),
                Err(failure) => Some(Err(failure.clone())),
            }
        };
        let (
            allergies,
            problems,
            medicines,
            prescriptions,
            appointments,
            encounters,
            notes,
            statements,
        ) = tokio::join!(
            rows(visit, clinical::ALLERGIES, id),
            rows(visit, clinical::PROBLEMS, id),
            rows(visit, medications::STATEMENTS, id),
            rows(visit, medications::PRESCRIPTIONS, id),
            rows::<AppointmentAnswer>(visit, patients::APPOINTMENTS, id),
            rows::<EncounterAnswer>(visit, clinical::ENCOUNTERS, id),
            rows::<NoteAnswer>(visit, clinical::NOTES, id),
            statements,
        );
        let visits = encounters.and_then(|encounters| Ok(visits::joined(encounters, notes?)));
        let (visits, visits_elsewhere) = match or_missing(visits)? {
            Ok((visits, elsewhere)) => (Ok(visits), elsewhere),
            Err(failure) => (Err(failure), 0),
        };
        Ok(Self {
            patient,
            allergies: or_missing(allergies)?,
            problems: or_missing(problems)?,
            medicines: or_missing(medicines)?.map(|mut medicines| {
                medicines.sort_by_key(|medicine: &MedicationStatementAnswer| {
                    std::cmp::Reverse(medicine.reported_at)
                });
                medicines
            }),
            prescriptions: or_missing(prescriptions)?.map(|mut prescriptions| {
                prescriptions
                    .sort_by_key(|one: &PrescriptionAnswer| std::cmp::Reverse(one.written_at));
                prescriptions
            }),
            appointments: or_missing(appointments)?.map(|mut appointments| {
                appointments.sort_by_key(|appointment| appointment.start);
                appointments
            }),
            visits,
            visits_elsewhere,
            statements: statements.map(or_missing).transpose()?,
            may_record: may.map(|may| may.contains(&Permission::EncounterWrite)),
        })
    }

    /// Whether something can be recorded here by whoever looks at it. The chart of somebody who has died can be read and
    /// is not written in any more.
    pub fn is_open(&self) -> bool {
        matches!(self.may_record, Ok(true)) && self.patient.deceased_at.is_none()
    }

    /// The same as an answer, with the reason when it cannot.
    pub fn writable(self, t: Language) -> Answer<Self> {
        if let Some(died) = self.patient.deceased_at {
            let mut refused = Failure::new(FailureKind::Refused);
            refused.detail = say!(
                t,
                "chart.rail.identity.deceased",
                date = format::date(t, died.day())
            );
            return Err(refused);
        }
        let subject = say!(t, "chart.boundary.chart.subject");
        match &self.may_record {
            Ok(true) => Ok(self),
            Ok(false) => Err(Failure::new(FailureKind::Forbidden).about(subject)),
            Err(failure) => Err(failure.clone().about(subject)),
        }
    }
}

/// Every row of a list about this patient. All these lists take the patient under the same name.
pub(crate) async fn rows<T: DeserializeOwned>(
    visit: &Visit,
    path: &str,
    patient: Uuid,
) -> Answer<Vec<T>> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Of {
        patient_id: Uuid,
    }
    let of = Of {
        patient_id: patient,
    };
    visit.all(path, &of).await
}

/// A part of the page may be missing, but not the session: without one there is no page.
pub(crate) fn or_missing<T>(answer: Answer<T>) -> Answer<Answer<T>> {
    match answer {
        Err(failure) if failure.kind == FailureKind::SignedOut => Err(failure),
        answer => Ok(answer),
    }
}

/// What stands in the place of a list that did not come. It is as loud as an allergy that nobody has asked about, because
/// somebody who overlooks it believes that there is nothing.
pub(crate) fn missing(t: Language, failure: &Failure, subject: &str) -> Html {
    html! {
        div class="or-rail__prompt" {
            (Badge { label: say!(t, "chart.missing"), tone: BadgeTone::Danger, ..Badge::default() })
            p class="or-caption or-rail__prompt-text" { (failure.explained(t, subject).1) }
        }
    }
}

/// The names of those who work here.
pub(crate) struct Staff(Vec<UserAnswer>);

impl Staff {
    /// It never fails, because a list of visits without the names is still a list of visits.
    pub async fn read(visit: &Visit) -> Self {
        let everybody = visit.all(platform::USERS, &UserQuery::default()).await;
        Self(everybody.unwrap_or_default())
    }

    /// What somebody is called, or that nobody here knows. It is never anybody else.
    pub fn name(&self, t: Language, id: Uuid) -> String {
        let person = self.0.iter().find(|person| person.id == id);
        person.map_or_else(
            || say!(t, "chart.staff.unknown").to_owned(),
            |person| format!("{} {}", person.given_name, person.family_name),
        )
    }
}

/// The day on which somebody looks at this.
pub(crate) fn today(visit: &Visit) -> Day {
    Instant::from(visit.now).day()
}

/// The time of day of a moment: "09:20". It is the time of the practice, as everywhere.
pub(crate) fn time(t: Language, at: Instant) -> String {
    t.time(jiff::tz::Offset::UTC.to_datetime(*at).time())
}

/// A text in the middle of a sentence: "Blood pressure review" with a small letter. What somebody wrote as an
/// abbreviation or a name of its own stays, because "ecg" and "hba1c" are not what they wrote.
pub(crate) fn inline(text: &str) -> String {
    let word = text.split_whitespace().next().unwrap_or_default();
    let is_a_word = word
        .chars()
        .skip(1)
        .all(|sign| !sign.is_uppercase() && !sign.is_numeric());
    let mut signs = text.chars();
    match signs.next() {
        Some(first) if is_a_word && word.chars().count() > 1 => {
            first.to_lowercase().chain(signs).collect()
        }
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod tests;
