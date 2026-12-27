//! Declaring an emergency: opening the chart of a patient one has nothing to do with.
//!
//! It is for the patient in front of somebody whom no visit, no booking and no care team connects with
//! them. The reason is kept with their name, everything they then read is marked in the audit trail, and
//! it ends by itself.

use jiff::SignedDuration;
use openrunic_api_core::{
    About, Body, Caller, Created, Either, Event, Id, Json, Method, Permission, Problem, Purpose,
    Route, needs,
};
use openrunic_database::{
    Filter, Order,
    tables::{Table, practice::User, records::BreakGlassGrant, registration::Patient},
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::path;

/// Why somebody has to open a chart, and for how long.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewBreakGlass {
    /// Why. This is all that stands between an emergency and curiosity, so it cannot be blank.
    #[schemars(length(min = 1, max = 256))]
    pub reason: String,
    /// For how many minutes. An emergency that lasts longer than four hours is none any more.
    #[serde(default = "an_hour")]
    #[schemars(range(min = 1, max = 240))]
    pub minutes: u32,
}

const fn an_hour() -> u32 {
    60
}

impl Rules for NewBreakGlass {
    fn check(&self, broken: &mut Broken<'_>) {
        let blank = |character: char| character.is_whitespace() || character == '\u{feff}';
        let says_why = !self.reason.chars().all(blank);
        broken.unless(says_why, "reason", "reason must say why");
    }
}

/// An emergency that was declared.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakGlassAnswer {
    /// Which one.
    pub id: Uuid,
    /// Whose chart is open.
    pub patient_id: Uuid,
    /// Why.
    pub reason: String,
    /// Since when.
    pub granted_at: Instant,
    /// Until when.
    pub expires_at: Instant,
}

impl From<BreakGlassGrant> for BreakGlassAnswer {
    fn from(row: BreakGlassGrant) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            reason: row.reason,
            granted_at: row.granted_at,
            expires_at: row.expires_at,
        }
    }
}

/// How many charts one person can have open this way at once.
const AT_ONCE: u64 = 10;

/// How often one person can do this in a day. Whoever declares an emergency says how long it lasts, so
/// the limit above alone would never be reached by many short ones.
const IN_A_DAY: u64 = 20;

pub(crate) fn route() -> Route {
    Route::new(
        Method::POST,
        path::break_glass("{id}"),
        needs(Permission::PatientBreakGlass, declare),
        About {
            operation: "breakGlass",
            tag: "patients",
            summary: "Take deliberate access to a chart you have no relationship with.",
            description: "For the patient in front of you when no encounter, appointment or care team \
                names you. The reason is recorded against your name, the window expires, and every \
                read taken under it is marked in the audit trail as break-glass rather than as \
                ordinary access. Needs `patient.breakGlass`, which is deliberately not part of the \
                read-only bundle: a route that grants a privilege must not be gated on the privilege \
                it grants. Re-declaring for a chart already open returns the grant already held (200) \
                rather than filing another.",
            answers: &[
                (201, "The grant."),
                (
                    200,
                    "A grant for this chart was already held and is returned unchanged.",
                ),
            ],
        },
    )
    .id_is("Patient id (UUIDv7).")
    .says(403, "The role lacks the permission.")
    .says(404, "No such patient in this organisation.")
}

async fn declare(
    caller: &mut Caller,
    Id(patient): Id,
    Body(asked): Body<NewBreakGlass>,
) -> Result<Either<Json<BreakGlassAnswer>, Created<BreakGlassAnswer>>, Problem> {
    let (user, now) = (caller.user()?, caller.now());
    // Two declarations of one person take turns, or both would find room for one more.
    caller.hold::<User>(user).await?;

    let mut emergencies = caller.every_chart(Purpose::Emergency)?;
    if emergencies.find::<Patient>(patient).await?.is_none() {
        let problem = Problem::not_found("No such patient.");
        let why = json!({ "reason": "no-such-patient" });
        return Err(denied(caller, patient, why, problem));
    }
    let theirs = Filter::default().is("userId", user);
    let lasting = theirs.clone().after("expiresAt", now);
    let open = lasting.clone().is("patientId", patient);
    let newest = [Order::Falling("grantedAt")];
    let mut open: Vec<BreakGlassGrant> = emergencies.all(&open, &newest).await?;
    if !open.is_empty() {
        return Ok(Either::Left(Json(open.remove(0).into())));
    }
    // The charts of the others are only counted, so the trail does not say that somebody looked at them.
    let held = emergencies.count::<BreakGlassGrant>(&lasting).await?;
    let yesterday = Instant::from(*now - SignedDuration::from_hours(24));
    let recent = theirs.after("grantedAt", yesterday);
    let made = emergencies.count::<BreakGlassGrant>(&recent).await?;
    if held >= AT_ONCE {
        let problem = Problem::forbidden(format!(
            "Break-glass is limited to {AT_ONCE} charts at once. Wait for one to expire, or ask an \
             administrator."
        ));
        let why = json!({ "reason": "ceiling", "held": held });
        return Err(denied(caller, patient, why, problem));
    }
    if made >= IN_A_DAY {
        let problem = Problem::forbidden(format!(
            "Break-glass is limited to {IN_A_DAY} declarations in 24 hours. Ask an administrator."
        ));
        let why = json!({ "reason": "rolling-limit", "made": made });
        return Err(denied(caller, patient, why, problem));
    }
    let grant = json!({
        "userId": user,
        "patientId": patient,
        "reason": asked.reason,
        "grantedAt": now,
        "expiresAt": Instant::from(*now + SignedDuration::from_mins(asked.minutes.into())),
    });
    let grant: BreakGlassGrant = caller.insert(&grant).await?;
    Ok(Either::Right(Created::without_address(grant.into())))
}

/// Refuses, and has it written down with the patient it was about.
fn denied(caller: &mut Caller, patient: Uuid, why: Value, problem: Problem) -> Problem {
    let event = Event {
        action: "breakGlass.denied",
        target: Patient::NAME,
        id: patient.to_string(),
        chart: Some(patient),
        facility: None,
        metadata: why,
    };
    caller.refuse(event, problem)
}
