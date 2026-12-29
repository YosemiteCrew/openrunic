//! Patients: finding, reading, registering and correcting them.

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Flag, Id, Ids, Json, Page, Paging, Permission,
    Problem, Purpose, Query, Resource, Route,
};
use openrunic_database::{
    Filter,
    tables::registration::{AdministrativeGender, Patient, SensitivityClass},
};
use openrunic_schema::{Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// Other programs register patients as well, as FHIR, so what can be said about one is in the foundation.
pub use openrunic_api_core::{AddressDetails, NewPatient, PatientDetails};

use crate::path;

/// Which patients to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatientQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Only these.
    pub ids: Option<Ids>,
    /// Every word of this is somewhere in the name, the preferred name or the MRN. So "Lee, Anna" finds Anna Lee.
    #[schemars(length(min = 1, max = 128))]
    pub q: Option<String>,
    /// The MRN is exactly this.
    #[schemars(length(min = 1, max = 32))]
    pub mrn: Option<String>,
    /// The family name starts with this.
    #[schemars(length(min = 1, max = 128))]
    pub family: Option<String>,
    /// The given name starts with this.
    #[schemars(length(min = 1, max = 128))]
    pub given: Option<String>,
    /// Born on this day.
    pub birth_date: Option<Day>,
    /// Whether the chart is in use.
    pub active: Option<Flag>,
    /// What to sort by.
    #[serde(default)]
    pub sort: PatientSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of patients can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PatientSort {
    /// By family name, and by given name among those who share it.
    #[default]
    FamilyName,
    /// By date of birth.
    BirthDate,
    /// By when they were registered.
    CreatedAt,
}

/// What to correct about a patient. What is not mentioned stays as it is.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatientChange {
    /// The given name.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub given_name: Option<String>,
    /// The family name.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub family_name: Option<String>,
    /// The date of birth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub birth_date: Option<Day>,
    /// Everything else.
    #[serde(flatten)]
    pub details: PatientDetails,
}

impl Rules for PatientChange {}

/// A patient.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatientAnswer {
    /// Which one.
    pub id: Uuid,
    /// The number of the chart.
    pub mrn: String,
    /// The site that looks after the registration.
    pub primary_facility_id: Option<Uuid>,
    /// The name.
    pub name: PatientName,
    /// The date of birth.
    pub birth_date: Day,
    /// When they died. Midnight in UTC says that only the day is known.
    pub deceased_at: Option<Instant>,
    /// The sex that was recorded at birth.
    pub sex_at_birth: AdministrativeGender,
    /// The code of their gender identity.
    pub gender_identity_code: Option<String>,
    /// Their pronouns.
    pub pronouns: Option<String>,
    /// The codes of the races they named.
    pub race_codes: Vec<String>,
    /// The codes of the ethnicities they named.
    pub ethnicity_codes: Vec<String>,
    /// The language they want to be spoken to in.
    pub language_code: String,
    /// The code of their marital status.
    pub marital_status_code: Option<String>,
    /// How to reach them.
    pub telecom: PatientTelecom,
    /// Where they live.
    pub address: PatientAddress,
    /// How closely the chart is guarded.
    pub sensitivity_class: SensitivityClass,
    /// Whether they may use the portal.
    pub portal_enabled: bool,
    /// Whether the chart is in use.
    pub active: bool,
    /// When they were registered.
    pub created_at: Instant,
    /// When anything about them was changed last.
    pub updated_at: Instant,
}

/// What a patient is called.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatientName {
    /// The given name.
    pub given: String,
    /// The middle name.
    pub middle: Option<String>,
    /// The family name.
    pub family: String,
    /// What comes before it.
    pub prefix: Option<String>,
    /// What comes after it.
    pub suffix: Option<String>,
    /// What they want to be called.
    pub preferred: Option<String>,
}

impl PatientName {
    /// "Testina Patientsson", with what comes before and after it: for a heading, and in a sentence.
    ///
    /// What somebody wants to be called takes the place of the given name, here as in the other three.
    #[must_use]
    pub fn full(&self) -> String {
        let parts = [
            self.prefix.as_deref(),
            Some(self.called()),
            Some(self.family.as_str()),
            self.suffix.as_deref(),
        ];
        let parts = parts.into_iter().flatten().filter(|part| !part.is_empty());
        parts.collect::<Vec<_>>().join(" ")
    }

    /// "Patientsson, Testina": for a list in the order of the names.
    #[must_use]
    pub fn listing(&self) -> String {
        format!("{}, {}", self.family, self.called())
    }

    /// "T. Patientsson": where there is little room.
    #[must_use]
    pub fn short(&self) -> String {
        let first: String = self.called().chars().take(1).collect();
        format!("{first}. {}", self.family)
    }

    /// "TP": for the circle beside a name. It never stands there alone, because many people share two letters.
    #[must_use]
    pub fn initials(&self) -> String {
        let first = self.called().chars().take(1);
        first
            .chain(self.family.chars().take(1))
            .flat_map(char::to_uppercase)
            .collect()
    }

    /// "Testina": what somebody is called to their face, for the button that is about them.
    #[must_use]
    pub fn called(&self) -> &str {
        let preferred = self
            .preferred
            .as_deref()
            .filter(|preferred| !preferred.is_empty());
        preferred.unwrap_or(&self.given)
    }
}

/// How to reach a patient.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatientTelecom {
    /// The address for mail.
    pub email: Option<String>,
    /// The number of the mobile phone.
    pub phone_mobile: Option<String>,
    /// The number at home.
    pub phone_home: Option<String>,
}

/// Where a patient lives.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatientAddress {
    /// The first line.
    pub line1: Option<String>,
    /// The second line.
    pub line2: Option<String>,
    /// The city.
    pub city: Option<String>,
    /// The state.
    pub state: Option<String>,
    /// The postal code.
    pub postal_code: Option<String>,
    /// The country, in two letters.
    pub country: String,
}

impl From<Patient> for PatientAnswer {
    fn from(row: Patient) -> Self {
        Self {
            id: row.id,
            mrn: row.mrn,
            primary_facility_id: row.primary_facility_id,
            name: PatientName {
                given: row.given_name,
                middle: row.middle_name,
                family: row.family_name,
                prefix: row.prefix,
                suffix: row.suffix,
                preferred: row.preferred_name,
            },
            birth_date: row.birth_date,
            deceased_at: row.deceased_at,
            sex_at_birth: row.sex_at_birth,
            gender_identity_code: row.gender_identity_code,
            pronouns: row.pronouns,
            race_codes: row.race_codes,
            ethnicity_codes: row.ethnicity_codes,
            language_code: row.language_code,
            marital_status_code: row.marital_status_code,
            telecom: PatientTelecom {
                email: row.email,
                phone_mobile: row.phone_mobile,
                phone_home: row.phone_home,
            },
            address: PatientAddress {
                line1: row.address_line1,
                line2: row.address_line2,
                city: row.city,
                state: row.state,
                postal_code: row.postal_code,
                country: row.country,
            },
            sensitivity_class: row.sensitivity_class,
            portal_enabled: row.portal_enabled,
            active: row.active,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const PATIENTS: Resource = Resource {
    path: path::PATIENTS,
    one: "patient",
    many: "patients",
    operation: "Patient",
    tag: "patients",
    read: Permission::PatientRead,
    write: Permission::PatientWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let forbidden = "The role lacks the permission.";
    let missing = "No such patient in this organisation.";
    vec![
        PATIENTS
            .list(list)
            .titled("Search the patient index.")
            .describe(
                "Offset-paginated. `q` is free text over name and MRN, and each of its words has to be \
                 found, in any order; `family` and `given` are case-insensitive prefix matches, matching \
                 the FHIR `string` search semantic. A search finds whoever is registered at a facility of \
                 the caller, or at none. `ids` names a set of logical ids, comma-separated, for a caller \
                 holding a page of ids and no names. It also finds whoever is registered elsewhere, when \
                 their chart or their account is open to the caller.",
            )
            .says(403, forbidden),
        PATIENTS
            .create(register)
            .titled("Register a patient.")
            .says(201, "The registered patient.")
            .says(403, forbidden)
            .says(409, "That MRN is taken."),
        PATIENTS.read(read).says(403, forbidden).says(404, missing),
        PATIENTS
            .update(correct)
            .titled("Amend a patient record.")
            .describe("Every field is optional; `mrn` is not reassignable.")
            .says(403, forbidden)
            .says(404, missing),
    ]
}

/// Finding somebody is how it is decided whether to open their chart, so it asks for no relationship.
async fn list(
    caller: &mut Caller,
    Query(query): Query<PatientQuery>,
) -> Result<Json<Page<PatientAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("mrn", query.mrn)
        .maybe_is("birthDate", query.birth_date)
        .maybe_is("active", query.active.map(bool::from))
        .given(query.ids, |filter, ids| filter.is_one_of("id", ids))
        .given(query.family, |filter, name| {
            filter.starts_with("familyName", &name)
        })
        .given(query.given, |filter, name| {
            filter.starts_with("givenName", &name)
        })
        .given(query.q, |filter, sought| {
            filter.has_words(
                &["familyName", "givenName", "preferredName", "mrn"],
                &sought,
            )
        });
    let order = match query.sort {
        PatientSort::FamilyName => vec![query.order.of("familyName"), query.order.of("givenName")],
        PatientSort::BirthDate => vec![query.order.of("birthDate")],
        PatientSort::CreatedAt => vec![query.order.of("createdAt")],
    };
    let mut index = caller.every_chart(Purpose::PatientIndex)?;
    let page = index.list::<Patient>(&filter, &order, query.paging).await?;
    Ok(Json(page.map(PatientAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<PatientAnswer>, Problem> {
    Ok(Json(caller.read::<Patient>(id).await?.into()))
}

async fn register(
    caller: &mut Caller,
    Body(new): Body<NewPatient>,
) -> Result<Created<PatientAnswer>, Problem> {
    let patient: Patient = caller.insert(&new).await?;
    Ok(Created::at(path::patient(patient.id), patient.into()))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<PatientChange>,
) -> Result<Json<PatientAnswer>, Problem> {
    let patient = caller.hold::<Patient>(id).await?;
    Ok(Json(caller.update(patient, &change).await?.into()))
}
