//! Appointments: the diary, booking, and what happens to a booking after that.

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Id, Json, Page, Paging, Permission, Problem, Purpose,
    Query, Resource, Route,
};
use openrunic_database::{
    Filter, Order,
    tables::scheduling::{
        Appointment, AppointmentCreatedVia, AppointmentStatus, AppointmentStatusHistory,
    },
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::path;

/// Which appointments to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppointmentQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// At this site.
    pub facility_id: Option<Uuid>,
    /// With this provider.
    pub provider_id: Option<Uuid>,
    /// For this patient.
    pub patient_id: Option<Uuid>,
    /// In this state.
    pub status: Option<AppointmentStatus>,
    /// Starting at this moment or later.
    pub from: Option<Instant>,
    /// Starting before this moment. So a day is from its midnight to the next one.
    pub to: Option<Instant>,
    /// Ending after this moment, whenever it started.
    pub ends_after: Option<Instant>,
    /// What to sort by.
    #[serde(default)]
    pub sort: AppointmentSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of appointments can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AppointmentSort {
    /// By when they start.
    #[default]
    Start,
    /// By when they were booked.
    CreatedAt,
}

/// An appointment to book.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAppointment {
    /// Where it is.
    pub facility_id: Uuid,
    /// Who it is for. Without a patient the time is only taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<Uuid>,
    /// Who it is with.
    pub provider_id: Uuid,
    /// The code of the kind of visit.
    #[schemars(length(min = 1, max = 64))]
    pub type_code: String,
    /// What that kind of visit is called.
    #[schemars(length(min = 1, max = 512))]
    pub type_display: String,
    /// What state it is in. It is booked unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<AppointmentStatus>,
    /// When it starts.
    pub start: Instant,
    /// When it ends.
    pub end: Instant,
    /// How long it is planned to take.
    #[schemars(extend("exclusiveMinimum" = 0), range(max = 1440))]
    pub duration_minutes: i32,
    /// In which room.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub room: Option<String>,
    /// Why they are coming, in their words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub reason_text: Option<String>,
    /// The series it belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recurrence_group_id: Option<Uuid>,
    /// How the series repeats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recurrence_rule: Option<Map<String, Value>>,
    /// How it came to be booked. That was by the staff unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_via: Option<AppointmentCreatedVia>,
}

impl Rules for NewAppointment {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless(self.end > self.start, "end", ENDS_AFTER_IT_STARTS);
    }
}

const ENDS_AFTER_IT_STARTS: &str = "end must be after start";

/// What to change about an appointment. What is not mentioned stays as it is.
///
/// The patient and the site cannot be changed. That is a cancellation and a new booking, and has to
/// look like one afterwards.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppointmentChange {
    /// What state it is in now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<AppointmentStatus>,
    /// When it starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<Instant>,
    /// When it ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<Instant>,
    /// How long it is planned to take.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0), range(max = 1440))]
    pub duration_minutes: Option<i32>,
    /// In which room.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub room: Option<String>,
    /// Why they are coming, in their words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub reason_text: Option<String>,
    /// Why it was cancelled. A cancellation has to say so.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub cancel_reason: Option<String>,
    /// Who it is with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<Uuid>,
    /// The code of the kind of visit.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub type_code: Option<String>,
    /// What that kind of visit is called.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 512))]
    pub type_display: Option<String>,
}

impl Rules for AppointmentChange {
    fn check(&self, broken: &mut Broken<'_>) {
        let in_order = self.start.is_none() || self.end.is_none() || self.end > self.start;
        broken.unless(in_order, "end", ENDS_AFTER_IT_STARTS);
        broken.unless(
            self.status != Some(AppointmentStatus::Cancelled) || self.cancel_reason.is_some(),
            "cancelReason",
            "a cancellation must record a reason",
        );
    }
}

/// An appointment.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppointmentAnswer {
    /// Which one.
    pub id: Uuid,
    /// Where it is.
    pub facility_id: Uuid,
    /// Who it is for, unless the time is only taken.
    pub patient_id: Option<Uuid>,
    /// Who it is with.
    pub provider_id: Uuid,
    /// What kind of visit it was booked as. That stays what it was when the kinds are renamed.
    #[serde(rename = "type")]
    pub kind: AppointmentKind,
    /// What state it is in.
    pub status: AppointmentStatus,
    /// Since when it is in this state, which says how long somebody has been waiting. It is missing when nothing was
    /// written down about the last change.
    pub status_since: Option<Instant>,
    /// When it starts.
    pub start: Instant,
    /// When it ends.
    pub end: Instant,
    /// How long it is planned to take.
    pub duration_minutes: i32,
    /// In which room.
    pub room: Option<String>,
    /// Why they are coming, in their words.
    pub reason_text: Option<String>,
    /// The series it belongs to.
    pub recurrence_group_id: Option<Uuid>,
    /// How it came to be booked.
    pub created_via: AppointmentCreatedVia,
    /// Why it was cancelled.
    pub cancel_reason: Option<String>,
    /// When the patient checked in, which is since when they have been there.
    pub checked_in_at: Option<Instant>,
    /// When it was booked.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

/// A kind of visit.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppointmentKind {
    /// Its code.
    pub code: String,
    /// What it is called.
    pub display: String,
}

impl AppointmentAnswer {
    /// `states` are the states that this and other appointments were in, the last one at the end.
    fn new(row: Appointment, states: &[AppointmentStatusHistory]) -> Self {
        let last = states.iter().rfind(|state| state.appointment_id == row.id);
        let last = last.filter(|state| state.status == row.status);
        Self {
            id: row.id,
            facility_id: row.facility_id,
            patient_id: row.patient_id,
            provider_id: row.provider_id,
            kind: AppointmentKind {
                code: row.type_code,
                display: row.type_display,
            },
            status: row.status,
            status_since: last.map(|state| state.occurred_at),
            start: row.start,
            end: row.end,
            duration_minutes: row.duration_minutes,
            room: row.room,
            reason_text: row.reason_text,
            recurrence_group_id: row.recurrence_group_id,
            created_via: row.created_via,
            cancel_reason: row.cancel_reason,
            checked_in_at: row.checked_in_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const APPOINTMENTS: Resource = Resource {
    path: path::APPOINTMENTS,
    one: "appointment",
    many: "appointments",
    operation: "Appointment",
    tag: "appointments",
    read: Permission::AppointmentRead,
    write: Permission::AppointmentWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let missing = "No such appointment in the caller's chart scope.";
    vec![
        APPOINTMENTS.list(list).describe(
            "The schedule day view is `facilityId` plus `from`/`to`; the Flow Board is `facilityId` \
             plus `status`. `from` is inclusive and `to` exclusive, so one day is `[00:00, next \
             00:00)`. They go by when an appointment starts. Everything that takes place between two \
             moments is `endsAfter` plus `to`, which also finds what started before the first one.",
        ),
        APPOINTMENTS
            .create(book)
            .titled("Book an appointment.")
            .says(201, "The booked appointment."),
        APPOINTMENTS.read(read).says(404, missing),
        APPOINTMENTS
            .update(change)
            .titled("Reschedule, re-room or advance an appointment.")
            .describe(
                "Facility and patient are not patchable: moving either is a cancel and a rebook, \
                 which the status history has to show.",
            )
            .says(200, "The updated appointment.")
            .says(404, missing),
    ]
}

/// The diary of a day has everybody in it, whoever looks after them.
async fn list(
    caller: &mut Caller,
    Query(query): Query<AppointmentQuery>,
) -> Result<Json<Page<AppointmentAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("facilityId", query.facility_id)
        .maybe_is("providerId", query.provider_id)
        .maybe_is("patientId", query.patient_id)
        .maybe_is("status", query.status)
        .within("start", query.from, query.to)
        .given(query.ends_after, |filter, moment| {
            filter.after("end", moment)
        });
    let order = match query.sort {
        AppointmentSort::Start => query.order.of("start"),
        AppointmentSort::CreatedAt => query.order.of("createdAt"),
    };
    let mut diary = caller.every_chart(Purpose::Schedule)?;
    let page = diary
        .list::<Appointment>(&filter, &[order], query.paging)
        .await?;
    let states = states(caller, &*page).await?;
    Ok(Json(page.map(|row| AppointmentAnswer::new(row, &states))))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<AppointmentAnswer>, Problem> {
    let booked: Appointment = caller.read(id).await?;
    Ok(Json(answer(caller, booked).await?))
}

async fn answer(caller: &mut Caller, booked: Appointment) -> Result<AppointmentAnswer, Problem> {
    let states = states(caller, [&booked]).await?;
    Ok(AppointmentAnswer::new(booked, &states))
}

/// Every state these were ever in, in the order in which they were.
async fn states<'a>(
    caller: &mut Caller,
    of: impl IntoIterator<Item = &'a Appointment>,
) -> Result<Vec<AppointmentStatusHistory>, Problem> {
    caller.parts(of, &[Order::Rising("occurredAt")]).await
}

async fn book(
    caller: &mut Caller,
    Body(new): Body<NewAppointment>,
) -> Result<Created<AppointmentAnswer>, Problem> {
    let booked: Appointment = caller.insert(&new).await?;
    let states = keep_state(caller, &booked).await?;
    Ok(Created::at(
        path::appointment(booked.id),
        AppointmentAnswer::new(booked, &states),
    ))
}

/// Adds the state an appointment is in now to its history, and answers with it. How long somebody waited, and for
/// what, is told from there.
async fn keep_state(
    caller: &mut Caller,
    booked: &Appointment,
) -> Result<Vec<AppointmentStatusHistory>, Problem> {
    let state = json!({
        "status": booked.status,
        "occurredAt": caller.now(),
        "byUserId": caller.staff().await?,
        "room": booked.room,
    });
    caller.insert_parts(booked, [state]).await
}

/// What is written when an appointment changes, which is more than whoever changes it says.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Changed {
    #[serde(flatten)]
    change: AppointmentChange,
    checked_in_at: Option<Instant>,
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<AppointmentChange>,
) -> Result<Json<AppointmentAnswer>, Problem> {
    let booked = caller.hold::<Appointment>(id).await?;
    // Moving only one end can put the two in the wrong order as well as moving both. One that was recorded in
    // that order long ago can still be cancelled.
    let is_moved = change.start.is_some() || change.end.is_some();
    let start = change.start.unwrap_or(booked.start);
    if is_moved && change.end.unwrap_or(booked.end) <= start {
        return Err(Problem::invalid("end", ENDS_AFTER_IT_STARTS));
    }
    let arrives = change.status == Some(AppointmentStatus::CheckedIn);
    let moves = change.status.is_some_and(|status| status != booked.status);
    let changed = Changed {
        change,
        // How long somebody has been there is counted from here, so checking in again does not start it anew.
        checked_in_at: (arrives && booked.checked_in_at.is_none()).then(|| caller.now()),
    };
    let booked = caller.update(booked, &changed).await?;
    let states = if moves {
        keep_state(caller, &booked).await?
    } else {
        states(caller, [&booked]).await?
    };
    Ok(Json(AppointmentAnswer::new(booked, &states)))
}
