//! Plain routes over any table, and rows to try them with. So the other tests can say what a `Caller`
//! does without a group of routes in between.

use std::fmt::Display;

use jiff::SignedDuration;
use openrunic_api_core::{
    AnyJson, Caller, Id, Json, Method, Page, Paging, Problem, Query, Route, limits::Kept,
    signed_in, testing::Demo,
};
use openrunic_database::{
    Filter, Practice,
    tables::{
        Table,
        practice::{Facility, User},
        records::AuditEvent,
        registration::Patient,
    },
};
use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

/// Where every row of a table is. Under `/fhir` it is there a second time.
pub fn all<T: Table>() -> String {
    format!("/{}", T::NAME)
}

/// Where one row of a table is.
pub fn one<T: Table>(id: impl Display) -> String {
    format!("/{}/{id}", T::NAME)
}

/// The same without what is in closed charts.
pub fn open<T: Table>() -> String {
    format!("{}?leaveOutClosed=true", all::<T>())
}

/// Every way to a table, for whoever has signed in. Nothing but the `Caller` says no here.
pub fn over<T: Kept + 'static>() -> Vec<Route> {
    let (all, one) = (all::<T>(), one::<T>("{id}"));
    let (fhir, one_fhir) = (format!("/fhir{all}"), format!("/fhir{one}"));
    vec![
        Route::unlisted(Method::GET, &all, signed_in(list::<T>)),
        Route::unlisted(Method::POST, &all, signed_in(add::<T>)),
        Route::unlisted(Method::GET, &one, signed_in(read::<T>)),
        Route::unlisted(Method::PATCH, &one, signed_in(change::<T>)),
        Route::unlisted(Method::GET, &fhir, signed_in(list::<T>)),
        Route::unlisted(Method::GET, &one_fhir, signed_in(find::<T>)),
    ]
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Sought {
    #[serde(flatten)]
    paging: Paging,
    facility_id: Option<Uuid>,
    patient_id: Option<Uuid>,
}

/// Whatever it is, as an answer.
pub fn told(answer: impl Serialize) -> Result<Json<Value>, Problem> {
    Ok(Json(serde_json::to_value(answer)?))
}

async fn list<T: Kept>(
    caller: &mut Caller,
    Query(sought): Query<Sought>,
) -> Result<Json<Value>, Problem> {
    let filter = Filter::default()
        .maybe_is("facilityId", sought.facility_id)
        .maybe_is("patientId", sought.patient_id);
    told(caller.list::<T>(&filter, &[], sought.paging).await?)
}

async fn add<T: Kept>(caller: &mut Caller, AnyJson(row): AnyJson) -> Result<Json<Value>, Problem> {
    told(caller.insert::<T>(&row).await?)
}

async fn read<T: Kept>(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    told(caller.read::<T>(id).await?)
}

async fn find<T: Kept>(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    let row = caller.find::<T>(id).await?;
    told(row.ok_or_else(|| Problem::not_found(format!("No such {}.", T::NAME)))?)
}

async fn change<T: Kept>(
    caller: &mut Caller,
    Id(id): Id,
    AnyJson(change): AnyJson,
) -> Result<Json<Value>, Problem> {
    let row = caller.hold::<T>(id).await?;
    told(caller.update(row, &change).await?)
}

/// The rows of a page that was answered.
pub fn rows<T: Table + Serialize>(answer: &openrunic_api_core::testing::Answered) -> Page<T> {
    answer.json().unwrap()
}

/// So long from now, or before it.
pub fn moment(from_now: SignedDuration) -> Instant {
    Instant::from(*Instant::now() + from_now)
}

/// A row with these columns instead of the usual ones.
pub fn with(mut usual: Value, differs: Value) -> Value {
    let columns = differs.as_object().unwrap().clone();
    usual.as_object_mut().unwrap().extend(columns);
    usual
}

/// Two sites of the demo practice, and two people who work there.
pub struct Somewhere {
    /// The site that people in these tests have a grant for.
    pub here: Uuid,
    /// The one they have none for.
    pub elsewhere: Uuid,
    /// Whoever is asking in most of these tests.
    pub me: Uuid,
    /// Somebody else.
    pub colleague: Uuid,
}

impl Somewhere {
    pub async fn of(demo: &Demo) -> Self {
        let site = async |code| demo.id_of::<Facility>("code", code).await.unwrap();
        let person = async |email| demo.id_of::<User>("email", email).await.unwrap();
        Self {
            here: site("SPR").await,
            elsewhere: site("RIV").await,
            me: person("a.okafor@demo.invalid").await,
            colleague: person("b.testberg@demo.invalid").await,
        }
    }

    /// A visit that a colleague had with this patient here, today.
    pub fn visit(&self, patient: Uuid) -> Value {
        json!({
            "patientId": patient,
            "facilityId": self.here,
            "providerId": self.colleague,
            "startedAt": Instant::now(),
        })
    }

    /// A booking with a colleague, here and tomorrow.
    pub fn booking(&self, patient: Option<Uuid>) -> Value {
        json!({
            "patientId": patient,
            "facilityId": self.here,
            "providerId": self.colleague,
            "typeCode": "check-up",
            "typeDisplay": "Check-up",
            "start": moment(SignedDuration::from_hours(24)),
            "end": moment(SignedDuration::from_hours(25)),
            "durationMinutes": 60,
        })
    }
}

/// Somebody to register.
pub fn patient(mrn: &str) -> Value {
    json!({
        "mrn": mrn, "givenName": "Exampla", "familyName": "Newcomer", "birthDate": "1990-02-03",
    })
}

/// Somebody who was registered and has nothing to do with anybody yet.
pub async fn newcomer(practice: &Practice) -> Uuid {
    let row = patient(&Uuid::new_v4().to_string());
    practice.insert::<Patient>(&row).await.unwrap().id
}

/// What was written down since there were this many entries.
pub async fn trail_since(demo: &Demo, before: usize) -> Vec<AuditEvent> {
    demo.trail().await.unwrap().split_off(before)
}

/// What entries are called, in the order they were written.
pub fn actions(entries: &[AuditEvent]) -> Vec<&str> {
    entries.iter().map(|entry| entry.action.as_str()).collect()
}

/// Something an entry says besides its columns.
pub fn noted<'a>(entry: &'a AuditEvent, name: &str) -> &'a Value {
    entry
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.get(name))
        .unwrap_or(&Value::Null)
}
