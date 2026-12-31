//! What stands around the text of a note: whose it is, who has written and signed it, and what whoever is looking may
//! do with it.

use maud::Html;
use openrunic_api_clinical::encounters::EncounterAnswer;
use openrunic_api_clinical::notes::NoteAnswer;
use openrunic_api_clinical::path;
use openrunic_api_core::Permission;
use openrunic_api_patients::path::patient;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_platform::path::{ME, USERS};
use openrunic_api_platform::session::MeAnswer;
use openrunic_api_platform::users::{UserAnswer, UserQuery};
use openrunic_app_core::{Visit, format};
use openrunic_i18n::{Language, say};
use uuid::Uuid;

/// Somebody of the staff with their credential: "Adaeze Okafor, MD".
pub(crate) fn name_of(person: &UserAnswer) -> String {
    let name = format!("{} {}", person.given_name, person.family_name);
    format::with_credential(&name, person.credential.as_deref())
}

/// None of it may get in the way of the text, so nothing here fails. What the API does not say is left out, or stands
/// on the page as missing.
#[derive(Default)]
pub(crate) struct Around {
    pub encounter: Option<EncounterAnswer>,
    /// The patient's chart in short, beside the text that somebody writes about them.
    pub rail: Option<Html>,
    me: Option<MeAnswer>,
    patient: Option<PatientAnswer>,
    staff: Vec<UserAnswer>,
}

impl Around {
    pub async fn of(visit: &Visit, note: &NoteAnswer) -> Self {
        let staff = visit.all(USERS, &UserQuery::default()).await;
        let rail = openrunic_web_chart::rail(visit, note.patient_id).await;
        let subject = say!(visit.t, "encounter.rail.subject");
        Self {
            rail: visit.part(subject, rail, |rail| rail).ok(),
            staff: staff.unwrap_or_default(),
            patient: visit.get(&patient(note.patient_id)).await.ok(),
            encounter: visit.get(&path::encounter(note.encounter_id)).await.ok(),
            me: visit.get(ME).await.ok(),
        }
    }

    /// Which of the staff has sent something, asked for alone.
    pub async fn who(visit: &Visit) -> Option<Uuid> {
        let me: Option<MeAnswer> = visit.get(ME).await.ok();
        me?.user_id
    }

    /// Which of the staff is looking at it, or `None` for a patient, a program, or when nobody could be asked.
    pub fn here(&self) -> Option<Uuid> {
        self.me.as_ref()?.user_id
    }

    /// Whether whoever is looking may write into a note. The API decides that each time, so this is only for not
    /// offering what it would refuse, and it says yes when nobody could be asked.
    pub fn may_write(&self) -> bool {
        let may = |me: &MeAnswer| me.permissions.contains(&Permission::EncounterWrite);
        self.me.as_ref().is_none_or(may)
    }

    /// Somebody of the staff, or that nobody knows who it is.
    pub fn person(&self, t: Language, id: Uuid) -> String {
        let person = self.staff.iter().find(|person| person.id == id);
        person.map_or_else(
            || say!(t, "encounter.signature.unknown").to_owned(),
            name_of,
        )
    }

    /// What the tab of the browser says. It is often all that tells nine open notes apart, so the family name comes
    /// first and in capitals.
    pub fn tab(&self, t: Language) -> String {
        let Some(patient) = &self.patient else {
            return String::new();
        };
        let (family, called) = (patient.name.family.to_uppercase(), patient.name.called());
        say!(
            t,
            "encounter.page.titleForPatient",
            name = format!("{family}, {called}")
        )
    }

    /// One line about the note: what it is, the day of the visit, and who has written it.
    pub fn description(&self, t: Language, note: &NoteAnswer) -> String {
        let author = self.person(t, note.author_id);
        format!("{}, {}, {author}", note.title, self.day(t))
    }

    /// The day of the visit.
    pub fn day(&self, t: Language) -> String {
        let day = self.encounter.as_ref();
        format::date(t, day.map(|visit| visit.started_at.day()))
    }
}
