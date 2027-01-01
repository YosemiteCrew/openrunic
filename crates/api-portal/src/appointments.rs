//! When a patient was at the practice, and when they will be.

use openrunic_api_core::{About, Caller, Json, Method, Permission, Problem, Route, needs};
use openrunic_database::{
    Filter, Order,
    tables::{
        practice::Facility,
        scheduling::{Appointment, AppointmentStatus, TelehealthVisit, TelehealthVisitStatus},
    },
};
use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{TAG, path, patient::signed_in};

/// Every appointment of a patient, each list with the earliest first.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppointmentsAnswer {
    /// Those that are still to come.
    pub upcoming: Vec<AppointmentAnswer>,
    /// Those that are over, and those that were cancelled.
    pub past: Vec<AppointmentAnswer>,
    /// Whether somebody can ask for an appointment here. Nobody can yet.
    pub requests_supported: bool,
}

/// An appointment, as the patient sees it.
///
/// What the practice does not know is `None` and never a guess. That an appointment is not a video visit
/// does not say that it is in a room, for one: some are on the phone.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppointmentAnswer {
    /// Which one.
    pub id: Uuid,
    /// When it begins.
    pub starts_at: Instant,
    /// How long it takes.
    pub duration_minutes: i32,
    /// What it is for: what the patient said, or else what kind of appointment it is.
    pub reason: String,
    /// Whom it is with. Nothing says yet which names of the staff a patient may see.
    pub clinician: Option<String>,
    /// The site.
    pub department: Option<String>,
    /// How they meet.
    pub mode: Option<VisitMode>,
    /// The room and the address.
    pub location: Option<String>,
    /// Where the video visit is, while it is open. Nobody gets in with the address alone: the practice sends each
    /// person their own link.
    pub join_url: Option<String>,
    /// How to get there.
    pub directions_url: Option<String>,
    /// Whether it was cancelled. An API of 0.6.0 does not say it, and only a reason tells it there.
    #[serde(default)]
    pub cancelled: bool,
    /// Why it was cancelled, when somebody said so.
    pub cancelled_reason: Option<String>,
    /// Whether the patient can cancel it here.
    pub cancellation_supported: bool,
    /// Whether the patient can move it here.
    pub reschedule_supported: bool,
}

/// How a patient and the practice meet.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum VisitMode {
    /// On video.
    Video,
    /// In a room.
    InPerson,
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::APPOINTMENTS,
        needs(Permission::AppointmentRead, list),
        About {
            operation: "listPortalAppointments",
            tag: TAG,
            summary: "List the signed-in patient's appointments.",
            description: "",
            answers: &[(200, "Past and upcoming patient appointments.")],
        },
    )
}

async fn list(caller: &mut Caller) -> Result<Json<AppointmentsAnswer>, Problem> {
    signed_in(caller).await?;
    Ok(Json(theirs(caller).await?))
}

/// The appointments of whoever has signed in.
pub(crate) async fn theirs(caller: &mut Caller) -> Result<AppointmentsAnswer, Problem> {
    let real = Filter::default().is_none_of("status", [AppointmentStatus::EnteredInError]);
    let rows: Vec<Appointment> = caller.all(&real, &[Order::Rising("start")]).await?;
    let now = caller.now();
    let ids = rows.iter().map(|row| row.id);
    let open = Filter::default()
        .is_one_of("appointmentId", ids)
        .is("status", TelehealthVisitStatus::Open)
        .after("expiresAt", now);
    let earliest = [Order::Rising("scheduledStart")];
    let visits: Vec<TelehealthVisit> = caller.all(&open, &earliest).await?;
    let sites = rows.iter().map(|row| row.facility_id);
    let sites = Filter::default().is_one_of("id", sites);
    let sites: Vec<Facility> = caller.all(&sites, &[]).await?;

    // Whoever is a little late has to find it as well. So it is to come until its time is over, and a video visit for
    // as long as its room is open.
    let is_to_come = |row: &Appointment| {
        let is_over = matches!(
            row.status,
            AppointmentStatus::Cancelled
                | AppointmentStatus::CheckedOut
                | AppointmentStatus::Fulfilled
                | AppointmentStatus::Noshow
        );
        let has_a_room = visits.iter().any(|visit| visit.appointment_id == row.id);
        !is_over && (row.end > now || has_a_room)
    };
    let (upcoming, past): (Vec<_>, Vec<_>) = rows.into_iter().partition(is_to_come);
    let shown = |rows: Vec<Appointment>| -> Vec<AppointmentAnswer> {
        let shown = rows.into_iter().map(|row| {
            let site = sites.iter().find(|site| site.id == row.facility_id);
            let visit = visits.iter().find(|visit| visit.appointment_id == row.id);
            answer(row, site, visit)
        });
        shown.collect()
    };
    Ok(AppointmentsAnswer {
        upcoming: shown(upcoming),
        past: shown(past),
        requests_supported: false,
    })
}

fn answer(
    row: Appointment,
    site: Option<&Facility>,
    visit: Option<&TelehealthVisit>,
) -> AppointmentAnswer {
    AppointmentAnswer {
        id: row.id,
        starts_at: row.start,
        duration_minutes: row.duration_minutes,
        reason: row.reason_text.unwrap_or(row.type_display),
        clinician: None,
        department: site.map(|site| site.name.clone()),
        mode: visit.map(|_| VisitMode::Video),
        location: place(row.room.as_deref(), site),
        join_url: visit.map(|visit| visit.join_url.clone()),
        directions_url: None,
        cancelled: row.status == AppointmentStatus::Cancelled,
        cancelled_reason: row.cancel_reason,
        cancellation_supported: false,
        reschedule_supported: false,
    }
}

/// "Room 2, 1 Example Street, Testville, IL, 62701", with what is known of it.
fn place(room: Option<&str>, site: Option<&Facility>) -> Option<String> {
    let of_site = site.map(|site| {
        [
            &site.address_line1,
            &site.address_line2,
            &site.city,
            &site.state,
            &site.postal_code,
        ]
    });
    let address = of_site.into_iter().flatten().map(Option::as_deref);
    let parts = [room].into_iter().chain(address).flatten();
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}
