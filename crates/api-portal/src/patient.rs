//! Who has signed in. Everything here is about them and nobody else.

use openrunic_api_core::{
    About, Actor, Caller, Event, Json, Method, Permission, Problem, Route, needs,
};
use openrunic_database::tables::{Table, registration::Patient};
use openrunic_schema::Day;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{TAG, path};

/// The patient who has signed in.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatientAnswer {
    /// Which one.
    pub id: Uuid,
    /// What they want to be called, or the given name, and the family name.
    pub name: String,
    /// The number of their chart, which the practice asks for on the phone.
    pub mrn: String,
    /// The date of birth.
    pub date_of_birth: Day,
}

impl From<Patient> for PatientAnswer {
    fn from(row: Patient) -> Self {
        let called = row.preferred_name.unwrap_or(row.given_name);
        Self {
            id: row.id,
            name: format!("{called} {}", row.family_name),
            mrn: row.mrn,
            date_of_birth: row.birth_date,
        }
    }
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::PATIENT,
        needs(Permission::PatientRead, read),
        About {
            operation: "readPortalPatient",
            tag: TAG,
            summary: "Read the signed-in patient's identity.",
            description: "",
            answers: &[(200, "The patient bound to this session.")],
        },
    )
}

async fn read(caller: &mut Caller) -> Result<Json<PatientAnswer>, Problem> {
    Ok(Json(signed_in(caller).await?))
}

/// The role that somebody has who signs in to the portal.
const PORTAL: &str = "patient-portal";

/// The patient who has signed in, and a refusal for everybody else. Every function here begins with it.
///
/// Three things have to say the same: that this is a patient, that they came through the portal, and that
/// the one chart they are confined to is their own. A session that says only some of it was put together
/// wrongly, or by somebody else. The practice can also turn the portal off for one patient, and that has to
/// hold for somebody who has signed in already.
pub(crate) async fn signed_in(caller: &mut Caller) -> Result<PatientAnswer, Problem> {
    let who = caller.principal();
    let is_patient = who.actor == Actor::Patient && who.roles.iter().any(|role| role == PORTAL);
    let themselves = Uuid::try_parse(&who.subject).ok();
    let own = who.own_chart.filter(|_| is_patient);
    let Some(own) = own.filter(|own| Some(*own) == themselves) else {
        let why = json!({ "reason": "not-a-portal-session" });
        let detail = "This route is available only to a patient portal session.";
        return Err(caller.turn_away(why, detail));
    };
    let patient = caller.find::<Patient>(own).await?;
    if let Some(patient) = patient.filter(|patient| patient.portal_enabled) {
        return Ok(patient.into());
    }
    let event = Event {
        action: "authorisation.denied",
        target: Patient::NAME,
        id: own.to_string(),
        chart: Some(own),
        facility: None,
        metadata: json!({ "reason": "portal-not-enabled" }),
    };
    let problem = Problem::forbidden("Patient portal access is not enabled.");
    Err(caller.refuse(event, problem))
}
