//! Visits by video: a room for one appointment, and a token for each person who may enter it.
//!
//! The room belongs to a service outside the practice. What is kept here is that there was one, for which
//! appointment, and when it ended, so that a practice can change that service and still knows its visits.
//!
//! **A token is never kept.** Whoever has one is in the consultation, so there is no column for it, and it
//! is in no entry of the audit trail and in no line of the log. It is in the answer to whoever asked for
//! it, once. Who has lost theirs asks for another.
//!
//! What the service says when something goes wrong is not passed on either. It is written for whoever set it
//! up, and can name the room.

use std::{fmt, time::Duration};

use openrunic_adapters::{
    AdapterError, Failure, Partner, Video,
    video::{
        CreateVisitRoom, EndVisitRoom, EndedVisitRoom, IssueJoinToken, JoinToken, ParticipantRole,
        VisitRoom,
    },
};
use openrunic_api_core::{
    About, Actor, Body, Caller, Created, Direction, Id, Json, Method, Outside, Page, Paging,
    Permission, Problem, Purpose, Query, Route, needs,
};
use openrunic_database::{
    Filter,
    tables::scheduling::{Appointment, TelehealthVisit, TelehealthVisitStatus},
};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{name, path};

/// Which visits to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisitQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Planned for this moment or later.
    pub from: Option<Instant>,
    /// Planned for before this moment. So a day is from its midnight to the next one.
    pub to: Option<Instant>,
    /// For this appointment.
    pub appointment_id: Option<Uuid>,
    /// In this state.
    pub status: Option<TelehealthVisitStatus>,
    /// What to sort by.
    #[serde(default)]
    pub sort: VisitSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of visits can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VisitSort {
    /// By when they are planned for.
    #[default]
    ScheduledStart,
    /// By when the room was opened.
    CreatedAt,
}

/// Whom to let in.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    /// Who it is. It has to be said, also by somebody who asks for themselves: a clinician asks for the
    /// token of the patient as often as for their own, and two people must never share one.
    pub participant_id: Uuid,
    /// As what they come in.
    pub role: ParticipantRole,
    /// For how many seconds the token is good. The usual quarter of an hour is enough for somebody who
    /// opens the link and then looks for their headphones.
    #[serde(default = "a_quarter_of_an_hour")]
    #[schemars(extend("exclusiveMinimum" = 0), range(max = 86_400))]
    pub ttl_seconds: i32,
}

const fn a_quarter_of_an_hour() -> i32 {
    15 * 60
}

impl Rules for Participant {}

/// How a visit ends.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisitEnd {
    /// Why, as a code, if the practice has one for it. What else there is to say belongs in the note.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub reason_code: Option<String>,
}

impl Rules for VisitEnd {}

/// A visit by video.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisitAnswer {
    /// Which one.
    pub id: Uuid,
    /// The appointment it is for.
    pub appointment_id: Uuid,
    /// Whose room it is. It stays the same when the practice changes to another service.
    pub vendor_id: String,
    /// What that service calls the room.
    pub room_ref: String,
    /// Where the room is. Nobody gets in with the address alone.
    #[schemars(url)]
    pub join_url: String,
    /// Whether it is open.
    pub status: TelehealthVisitStatus,
    /// When it is planned for.
    pub scheduled_start: Instant,
    /// From when on nobody is let in any more.
    pub expires_at: Instant,
    /// When it ended.
    pub ended_at: Option<Instant>,
    /// Why, as a code.
    pub ended_reason: Option<String>,
    /// How long the room was open, by the clock of the service. That is not how long anybody was in it.
    pub duration_seconds: Option<i32>,
    /// When the room was opened.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<TelehealthVisit> for VisitAnswer {
    fn from(row: TelehealthVisit) -> Self {
        Self {
            id: row.id,
            appointment_id: row.appointment_id,
            vendor_id: row.vendor_id,
            room_ref: row.room_ref,
            join_url: row.join_url,
            status: row.status,
            scheduled_start: row.scheduled_start,
            expires_at: row.expires_at,
            ended_at: row.ended_at,
            ended_reason: row.ended_reason,
            duration_seconds: row.duration_seconds,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// One person's way into a visit. It belongs to them alone: not into a log, a message to somebody else, or
/// anything that is kept.
#[derive(Clone, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinAnswer {
    /// Which visit.
    pub visit_id: Uuid,
    /// Where the room is.
    #[schemars(url)]
    pub join_url: String,
    /// As what they come in.
    pub role: ParticipantRole,
    /// What lets them in. It is given out once and kept nowhere.
    pub token: String,
    /// How long it is good for.
    pub expires_at: Instant,
}

impl fmt::Debug for JoinAnswer {
    /// Without what lets somebody in, because this is how things get into a log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JoinAnswer")
            .field("visit_id", &self.visit_id)
            .field("role", &self.role)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// The service that has the rooms.
///
/// Whoever starts the server puts it there with [`Server::with`](openrunic_api_core::Server::with). An
/// installation without one has no visits by video.
pub struct Rooms(Partner<dyn Video>);

impl From<Partner<dyn Video>> for Rooms {
    fn from(partner: Partner<dyn Video>) -> Self {
        Self(partner)
    }
}

/// The longest visit that a room can be asked for, in minutes. An appointment can be longer, and its room
/// is then open for this long and an hour more.
const LONGEST_VISIT: i32 = 480;

impl Rooms {
    async fn open(&self, appointment: &Appointment) -> Result<VisitRoom, Problem> {
        self.0
            .perform(CreateVisitRoom {
                appointment_ref: appointment.id.to_string(),
                scheduled_start: appointment.start,
                expected_minutes: appointment.duration_minutes.clamp(1, LONGEST_VISIT),
                // Not every service has one, and nothing here says that there was one.
                waiting_room: false,
            })
            .await
            .map_err(went_wrong)
    }

    async fn admit(
        &self,
        visit: &TelehealthVisit,
        who: &Participant,
    ) -> Result<JoinToken, Problem> {
        let token = self.0.perform(IssueJoinToken {
            room_ref: visit.room_ref.clone(),
            participant_ref: who.participant_id.to_string(),
            role: who.role,
            ttl_seconds: who.ttl_seconds,
        });
        let token = token.await.map_err(went_wrong)?;
        // With a token for another room this person would be in somebody else's consultation, and a guest
        // with that of a host could let others in.
        if token.role != who.role {
            return Err(confused());
        }
        same_room(visit, &token.room_ref)?;
        Ok(token)
    }

    async fn end(
        &self,
        visit: &TelehealthVisit,
        reason_code: Option<String>,
    ) -> Result<EndedVisitRoom, Problem> {
        let ended = self.0.perform(EndVisitRoom {
            room_ref: visit.room_ref.clone(),
            reason_code,
        });
        let ended = ended.await.map_err(went_wrong)?;
        same_room(visit, &ended.room_ref)?;
        Ok(ended)
    }
}

/// Refuses an answer that is about another room than the one that was asked about.
fn same_room(visit: &TelehealthVisit, answered: &str) -> Result<(), Problem> {
    if visit.room_ref == answered {
        return Ok(());
    }
    Err(confused())
}

fn confused() -> Problem {
    Problem::upstream(
        "The telehealth vendor answered about something else than it was asked. Try again.",
        "the answer is about another room or another role",
    )
}

/// What a failure of the service means to whoever asked, without its own words.
fn went_wrong(error: AdapterError) -> Problem {
    let detail = match error.failure {
        Failure::Timeout { .. } | Failure::Unavailable { .. } => {
            "The telehealth vendor did not answer. Try again."
        }
        // Nobody who gets this can do anything about it. Whoever runs the server finds it in the log.
        Failure::Misconfigured { .. } | Failure::Unauthorized { .. } => {
            "The telehealth vendor is not configured for this deployment."
        }
        Failure::Rejected { .. }
        | Failure::InvalidRequest { .. }
        | Failure::UnsupportedOperation { .. }
        | Failure::MalformedResponse { .. }
        | Failure::Partial { .. } => "The telehealth vendor refused the request.",
    };
    Problem::upstream(detail, error)
}

const NO_ROOMS: &str = "This deployment has no telehealth vendor configured.";

/// How long a request may take that asks the service.
///
/// An installation can give the service ten minutes to answer. The rest is for whoever has to wait for
/// their turn, and for the database.
const PATIENCE: Duration = Duration::from_secs(11 * 60);

pub(crate) fn routes() -> Vec<Route> {
    let tag = "telehealth";
    let id = "TelehealthVisit id (UUIDv7).";
    let open = Route::new(
        Method::POST,
        path::open_visit("{id}"),
        needs(Permission::AppointmentWrite, open),
        About {
            operation: "openTelehealthVisit",
            tag,
            summary: "Open a video room for an appointment.",
            description: "Asks the configured telehealth vendor for a room and records that it exists. One \
                room per appointment: a second call is refused rather than opening another. No join token \
                is created here, and none is stored anywhere.",
            answers: &[(201, "The visit.")],
        },
    );
    let join = Route::new(
        Method::POST,
        path::join_visit("{id}"),
        needs(Permission::TelehealthJoin, join),
        About {
            operation: "issueTelehealthJoinToken",
            tag,
            summary: "Issue one participant a way into the room.",
            description: "Returns a short-lived token for one named participant. The token is returned \
                exactly once and is never persisted: a caller that loses one asks for another. A visit \
                that has ended issues nothing.",
            answers: &[(200, "The token, returned once.")],
        },
    );
    let end = Route::new(
        Method::POST,
        path::end_visit("{id}"),
        needs(Permission::AppointmentWrite, end),
        About {
            operation: "endTelehealthVisit",
            tag,
            summary: "End the visit.",
            description: "Closes the room at the vendor and records when it ended and how long it ran. \
                Ending twice is refused.",
            answers: &[(200, "The ended visit.")],
        },
    );
    let read = Route::new(
        Method::GET,
        path::visit("{id}"),
        needs(Permission::AppointmentRead, read),
        About {
            operation: "getTelehealthVisit",
            tag,
            summary: "Read one telehealth visit.",
            description: "The record that a room existed. Carries no token.",
            answers: &[(200, "The visit.")],
        },
    );
    let list = Route::new(
        Method::GET,
        path::VISITS,
        needs(Permission::AppointmentRead, list),
        About {
            operation: "listTelehealthVisits",
            tag,
            summary: "List telehealth visits.",
            description: "Today's video list is `status=OPEN` with a `from`/`to` window on the scheduled \
                start.",
            answers: &[(200, "The visits.")],
        },
    );
    let asks_the_vendor = |route: Route| {
        route
            .says(501, NO_ROOMS)
            .says(
                502,
                "The telehealth vendor did not answer, or refused. The vendor is never quoted.",
            )
            .may_take(PATIENCE)
    };
    let staff_only = |route: Route| {
        route.says(
            403,
            "The principal lacks the permission this route needs, or is a patient: telehealth rooms are \
             managed by staff, and a patient-portal principal is refused every operation here.",
        )
    };
    let routes = [
        asks_the_vendor(open)
            .id_is("Appointment id (UUIDv7).")
            .says(404, "No such appointment.")
            .says(409, "This appointment already has a room."),
        asks_the_vendor(join)
            .id_is(id)
            .says(409, "The visit has ended or expired."),
        asks_the_vendor(end)
            .id_is(id)
            .says(409, "The visit has already ended."),
        read.id_is(id),
        list,
    ];
    routes.into_iter().map(staff_only).collect()
}

/// Refuses patients.
///
/// A patient may look at their appointments and book them, so the permission alone would let one open a
/// room, or end their own visit for everybody in it. They come in by the link they are sent. Any one of
/// these three says that it is a patient, because a token can lack each of the others. A program that the
/// practice trusts is none, and may open rooms like its staff.
fn staff_only(caller: &mut Caller) -> Result<(), Problem> {
    let who = caller.principal();
    let is_patient = who.own_chart.is_some()
        || who.actor == Actor::Patient
        || who.roles.iter().any(|role| role == "patient-portal");
    if !is_patient {
        return Ok(());
    }
    let why = json!({ "reason": "staff-only" });
    Err(caller.turn_away(why, "Telehealth rooms are managed by staff."))
}

async fn open(
    caller: &mut Caller,
    Id(id): Id,
    rooms: Outside<Rooms>,
) -> Result<Created<VisitAnswer>, Problem> {
    staff_only(caller)?;
    // Two rooms for one visit are two waiting rooms, and half of the people sit in the one that nobody looks
    // at. So the second of two requests waits here until it can see what the first has done.
    caller.take_turn(id).await?;
    let appointment = caller.read::<Appointment>(id).await?;
    let of_this = Filter::default().is("appointmentId", id);
    if let Some(there) = caller.first::<TelehealthVisit>(&of_this, &[]).await? {
        let detail = format!("This appointment already has a room, visit {}.", there.id);
        return Err(Problem::conflict(detail));
    }
    if caller.had_to_wait() {
        // The first of the two got no room, or no answer. In the second case there may be one all the same.
        return Err(Problem::conflict(
            "Somebody was busy with this appointment just now, and nothing says that it has a room. Find \
             out what came of that before you open one.",
        ));
    }

    let rooms = rooms.after(caller, NO_ROOMS).await?;
    let room = rooms.open(&appointment).await?;
    let visit = json!({
        "appointmentId": id,
        "vendorId": rooms.0.descriptor().vendor_id,
        "roomRef": room.room_ref,
        "joinUrl": room.join_url,
        "status": TelehealthVisitStatus::Open,
        "scheduledStart": appointment.start,
        "expiresAt": room.expires_at,
    });
    // The room is there now. Without this row the next one who asks would open a second, and nobody could end
    // the first. So it is tried again, and not written twice when only the answer of the database was lost.
    let visit = caller.insist(async move |caller: &mut Caller| {
        match caller.first::<TelehealthVisit>(&of_this, &[]).await? {
            Some(there) => Ok(there),
            None => caller.insert(&visit).await,
        }
    });
    let visit = visit.await?;
    Ok(Created::at(path::visit(visit.id), visit.into()))
}

/// Lets somebody in.
///
/// It waits for its turn like the end of the visit does. Otherwise a token that was asked for while the visit
/// was being ended would still come afterwards, and there are services that let people into a room that is over.
async fn join(
    caller: &mut Caller,
    Id(id): Id,
    rooms: Outside<Rooms>,
    Body(who): Body<Participant>,
) -> Result<Json<JoinAnswer>, Problem> {
    staff_only(caller)?;
    caller.take_turn(id).await?;
    let visit = caller.read::<TelehealthVisit>(id).await?;
    if visit.status != TelehealthVisitStatus::Open {
        let status = name(&visit.status);
        let detail = format!("This visit is {status} and cannot be joined.");
        return Err(Problem::conflict(detail));
    }

    let rooms = rooms.after(caller, NO_ROOMS).await?;
    let token = rooms.admit(&visit, &who).await?;
    Ok(Json(JoinAnswer {
        visit_id: visit.id,
        join_url: visit.join_url,
        role: token.role,
        token: token.token,
        expires_at: token.expires_at,
    }))
}

async fn end(
    caller: &mut Caller,
    Id(id): Id,
    rooms: Outside<Rooms>,
    Body(end): Body<VisitEnd>,
) -> Result<Json<VisitAnswer>, Problem> {
    staff_only(caller)?;
    caller.take_turn(id).await?;
    let visit = caller.read::<TelehealthVisit>(id).await?;
    if visit.status != TelehealthVisitStatus::Open {
        let detail = format!("This visit is already {}.", name(&visit.status));
        return Err(Problem::conflict(detail));
    }

    let rooms = rooms.after(caller, NO_ROOMS).await?;
    let room = rooms.end(&visit, end.reason_code.clone()).await?;
    let ended = json!({
        "status": TelehealthVisitStatus::Ended,
        "endedAt": room.ended_at,
        "durationSeconds": room.duration_seconds,
        "endedReason": end.reason_code,
    });
    // The room is closed now. A visit that still says that it is open could not be ended any more, because the
    // service has nothing left to end.
    let visit = caller.insist(async move |caller: &mut Caller| {
        let visit = caller.hold::<TelehealthVisit>(id).await?;
        caller.update(visit, &ended).await
    });
    Ok(Json(visit.await?.into()))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<VisitAnswer>, Problem> {
    staff_only(caller)?;
    Ok(Json(caller.read::<TelehealthVisit>(id).await?.into()))
}

/// The visits of a day, which is the diary once more. So nobody has to look after everybody in it.
async fn list(
    caller: &mut Caller,
    Query(query): Query<VisitQuery>,
) -> Result<Json<Page<VisitAnswer>>, Problem> {
    staff_only(caller)?;
    let filter = Filter::default()
        .maybe_is("appointmentId", query.appointment_id)
        .maybe_is("status", query.status)
        .within("scheduledStart", query.from, query.to);
    let order = match query.sort {
        VisitSort::ScheduledStart => query.order.of("scheduledStart"),
        VisitSort::CreatedAt => query.order.of("createdAt"),
    };
    let mut diary = caller.every_chart(Purpose::Schedule)?;
    let page = diary
        .list::<TelehealthVisit>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(VisitAnswer::from)))
}
