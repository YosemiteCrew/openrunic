//! A telehealth vendor in memory.
//!
//! What it is for is the end of a visit: nobody gets a token for a room that is closed, and a room
//! is closed once. That is what keeps people out of a visit that is over, and it cannot be tested
//! with a vendor whose test system leaves rooms open to be helpful.

use std::collections::HashMap;

use jiff::SignedDuration;
use openrunic_schema::Instant;

use super::{Answers, Simulation, World};
use crate::{
    Failure,
    video::{
        CreateVisitRoom, EndVisitRoom, EndedVisitRoom, IssueJoinToken, JoinToken, ParticipantRole,
        Video, VisitRoom, VisitRoomStatus,
    },
};

/// Every room there ever was, by its reference.
#[derive(Default)]
pub struct Rooms(HashMap<String, VisitRoom>);

impl Rooms {
    fn find(&mut self, reference: &str) -> Result<&mut VisitRoom, Failure> {
        let room = self.0.get_mut(reference);
        room.ok_or_else(|| Failure::rejected("unknown_room"))
    }
}

/// A time that much later, or the same one when the calendar ends before.
fn after(start: Instant, by: SignedDuration) -> Instant {
    start.checked_add(by).map_or(start, Instant::from)
}

impl Simulation for Rooms {
    type Seam = dyn Video;
}

impl Answers<CreateVisitRoom> for Rooms {
    fn items(&mut self, operation: &CreateVisitRoom, _: &mut World) -> Vec<String> {
        vec![operation.appointment_ref.clone()]
    }

    fn answer(
        &mut self,
        operation: CreateVisitRoom,
        world: &mut World,
    ) -> Result<VisitRoom, Failure> {
        let room_ref = world.reference("room");
        // A visit may run late. An hour after it should have ended nobody gets in any more.
        let minutes = i64::from(operation.expected_minutes) + 60;
        let room = VisitRoom {
            // Nothing can ever be at an address that ends like this, so a link that leaks leads
            // nowhere.
            join_url: format!("https://rooms.invalid/{room_ref}"),
            status: VisitRoomStatus::Open,
            created_at: world.now(),
            expires_at: after(
                operation.scheduled_start,
                SignedDuration::from_mins(minutes),
            ),
            room_ref,
        };
        self.0.insert(room.room_ref.clone(), room.clone());
        Ok(room)
    }
}

impl Answers<IssueJoinToken> for Rooms {
    fn items(&mut self, operation: &IssueJoinToken, _: &mut World) -> Vec<String> {
        vec![operation.participant_ref.clone()]
    }

    fn answer(
        &mut self,
        operation: IssueJoinToken,
        world: &mut World,
    ) -> Result<JoinToken, Failure> {
        let IssueJoinToken {
            room_ref,
            role,
            ttl_seconds,
            ..
        } = operation;
        if self.find(&room_ref)?.status != VisitRoomStatus::Open {
            return Err(Failure::rejected("room_not_open"));
        }
        let role_name = match role {
            ParticipantRole::Host => "host",
            ParticipantRole::Guest => "guest",
        };
        Ok(JoinToken {
            room_ref,
            token: format!("{role_name}.{}", world.digits(6)),
            role,
            expires_at: after(world.now(), SignedDuration::from_secs(ttl_seconds.into())),
        })
    }
}

impl Answers<EndVisitRoom> for Rooms {
    fn items(&mut self, operation: &EndVisitRoom, _: &mut World) -> Vec<String> {
        vec![operation.room_ref.clone()]
    }

    fn answer(
        &mut self,
        operation: EndVisitRoom,
        world: &mut World,
    ) -> Result<EndedVisitRoom, Failure> {
        let room = self.find(&operation.room_ref)?;
        if room.status == VisitRoomStatus::Ended {
            return Err(Failure::rejected("room_already_ended"));
        }
        room.status = VisitRoomStatus::Ended;
        let ended_at = world.now();
        let open_for = (*ended_at - *room.created_at).as_secs().max(0);
        Ok(EndedVisitRoom {
            room_ref: operation.room_ref,
            status: room.status,
            ended_at,
            duration_seconds: i32::try_from(open_for).unwrap_or(i32::MAX),
        })
    }
}
