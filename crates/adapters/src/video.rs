//! Visits by video: a room for one visit, and a token for each person who may enter it.
//!
//! Both are that narrow on purpose. A room that outlives its visit is a waiting room that anybody
//! with an old link can walk into, and a token that is not one person's cannot be taken from that
//! person when the appointment moves to somebody else.

#![expect(missing_docs, reason = "most fields are their own name")]

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Feature, config::config, seam::seam};

seam! {
    /// What a telehealth vendor does.
    pub trait Video: VideoConfig, "1.0.0";
    features: Recording, WaitingRoom, DialIn;
    "createVisitRoom": CreateVisitRoom => VisitRoom,
        needs |visit| visit.waiting_room.then_some(Feature::WaitingRoom);
    "issueJoinToken": IssueJoinToken => JoinToken;
    "endVisitRoom": EndVisitRoom => EndedVisitRoom;
}

config! {
    /// Sets up a telehealth vendor.
    pub struct VideoConfig {
        /// Where the vendor keeps the rooms. It decides in which country the visit takes place, so
        /// it is never left to a default.
        #[schemars(length(min = 1, max = 32))]
        pub region: String,
        #[schemars(range(min = 1, max = 50))]
        pub max_participants: u32,
    }
}

/// What has become of a room.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VisitRoomStatus {
    Open,
    Ended,
    Expired,
}

/// Whom a token is for. A host lets people in from the waiting room, and a guest does not.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticipantRole {
    Host,
    Guest,
}

/// Opens a room for a visit.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateVisitRoom {
    /// Our appointment, so the room can be found again by it.
    #[schemars(length(min = 1, max = 128))]
    pub appointment_ref: String,
    pub scheduled_start: Instant,
    #[schemars(range(min = 1, max = 480))]
    pub expected_minutes: i32,
    /// Whether a guest waits to be let in. Only a vendor with [`Feature::WaitingRoom`] can do that.
    pub waiting_room: bool,
}

/// An open room.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VisitRoom {
    #[schemars(length(min = 1, max = 128))]
    pub room_ref: String,
    /// Where people go to join. It is the token that lets them in, and not knowing this address.
    #[schemars(url)]
    pub join_url: String,
    pub status: VisitRoomStatus,
    pub created_at: Instant,
    /// From then on the room refuses every token, those that were given out before included.
    pub expires_at: Instant,
}

/// Lets one person into a room for a while.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IssueJoinToken {
    #[schemars(length(min = 1, max = 128))]
    pub room_ref: String,
    /// Whom the token is for. Two people never share one.
    #[schemars(length(min = 1, max = 128))]
    pub participant_ref: String,
    pub role: ParticipantRole,
    #[schemars(range(min = 1, max = 86_400))]
    pub ttl_seconds: i32,
}

/// What one person joins with.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JoinToken {
    #[schemars(length(min = 1, max = 128))]
    pub room_ref: String,
    #[schemars(length(min = 1, max = 2048))]
    pub token: String,
    pub role: ParticipantRole,
    pub expires_at: Instant,
}

/// Closes a room for good.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EndVisitRoom {
    #[schemars(length(min = 1, max = 128))]
    pub room_ref: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub reason_code: Option<String>,
}

/// A room that is closed.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EndedVisitRoom {
    #[schemars(length(min = 1, max = 128))]
    pub room_ref: String,
    pub status: VisitRoomStatus,
    pub ended_at: Instant,
    /// How long the room was open, which is one of the things that the length of a visit is billed
    /// by.
    #[schemars(range(min = 0))]
    pub duration_seconds: i32,
}
