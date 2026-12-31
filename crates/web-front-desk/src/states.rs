//! What becomes of a visit: the words for each state, how it looks, and where it goes from there.

use std::fmt;

use jiff::SignedDuration;
use openrunic_database::tables::scheduling::AppointmentStatus;
use openrunic_i18n::{Message, message};
use openrunic_ui::BadgeTone;
use serde::Serialize;

/// How the API writes a state, and so do our forms.
pub(crate) fn word(status: AppointmentStatus) -> String {
    struct Word(AppointmentStatus);
    impl fmt::Display for Word {
        fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
            self.0.serialize(to)
        }
    }
    Word(status).to_string()
}

/// The word on a badge or above a column.
pub(crate) fn label(status: AppointmentStatus) -> Message {
    words(status).0
}

/// The same in the middle of a sentence: "moved from arrived to checked in". It is a text of its own, because how a
/// word is written there is for each language to say.
pub(crate) fn inline(status: AppointmentStatus) -> Message {
    words(status).1
}

fn words(status: AppointmentStatus) -> (Message, Message) {
    match status {
        AppointmentStatus::Proposed => (
            message!("schedule.status.proposed"),
            message!("schedule.status.inline.proposed"),
        ),
        AppointmentStatus::Pending => (
            message!("schedule.status.pending"),
            message!("schedule.status.inline.pending"),
        ),
        AppointmentStatus::Booked => (
            message!("schedule.status.booked"),
            message!("schedule.status.inline.booked"),
        ),
        AppointmentStatus::Arrived => (
            message!("schedule.status.arrived"),
            message!("schedule.status.inline.arrived"),
        ),
        AppointmentStatus::CheckedIn => (
            message!("schedule.status.checkedIn"),
            message!("schedule.status.inline.checkedIn"),
        ),
        AppointmentStatus::Roomed => (
            message!("schedule.status.roomed"),
            message!("schedule.status.inline.roomed"),
        ),
        AppointmentStatus::InProgress => (
            message!("schedule.status.inProgress"),
            message!("schedule.status.inline.inProgress"),
        ),
        AppointmentStatus::CheckedOut => (
            message!("schedule.status.checkedOut"),
            message!("schedule.status.inline.checkedOut"),
        ),
        AppointmentStatus::Fulfilled => (
            message!("schedule.status.fulfilled"),
            message!("schedule.status.inline.fulfilled"),
        ),
        AppointmentStatus::Cancelled => (
            message!("schedule.status.cancelled"),
            message!("schedule.status.inline.cancelled"),
        ),
        AppointmentStatus::Noshow => (
            message!("schedule.status.noShow"),
            message!("schedule.status.inline.noShow"),
        ),
        AppointmentStatus::EnteredInError => (
            message!("schedule.status.enteredInError"),
            message!("schedule.status.inline.enteredInError"),
        ),
    }
}

/// How the badge looks: olive for a visit that is done, red for one that went wrong, and quiet for all the others.
/// Terracotta is for what can be pressed, and never for a state.
pub(crate) fn tone(status: AppointmentStatus) -> BadgeTone {
    match status {
        AppointmentStatus::CheckedOut | AppointmentStatus::Fulfilled => BadgeTone::Success,
        AppointmentStatus::Noshow | AppointmentStatus::EnteredInError => BadgeTone::Danger,
        _ => BadgeTone::Neutral,
    }
}

/// Whether nothing comes after it any more.
pub(crate) fn is_over(status: AppointmentStatus) -> bool {
    matches!(
        status,
        AppointmentStatus::CheckedOut
            | AppointmentStatus::Fulfilled
            | AppointmentStatus::Noshow
            | AppointmentStatus::Cancelled
            | AppointmentStatus::EnteredInError
    )
}

/// Whether the front desk can still check somebody in. It is read from the visit and remembered nowhere, so two people
/// at one desk see the same.
pub(crate) fn awaits_check_in(status: AppointmentStatus) -> bool {
    matches!(
        status,
        AppointmentStatus::Proposed
            | AppointmentStatus::Pending
            | AppointmentStatus::Booked
            | AppointmentStatus::Arrived
    )
}

/// Whether somebody has been checked in, and is here or was here.
pub(crate) fn has_come(status: AppointmentStatus) -> bool {
    matches!(
        status,
        AppointmentStatus::CheckedIn
            | AppointmentStatus::Roomed
            | AppointmentStatus::InProgress
            | AppointmentStatus::CheckedOut
            | AppointmentStatus::Fulfilled
    )
}

/// Where a visit goes from here with one press on the flow board, or `None` at the end.
pub(crate) fn next(status: AppointmentStatus) -> Option<AppointmentStatus> {
    match status {
        AppointmentStatus::Arrived => Some(AppointmentStatus::CheckedIn),
        AppointmentStatus::CheckedIn => Some(AppointmentStatus::Roomed),
        AppointmentStatus::Roomed => Some(AppointmentStatus::InProgress),
        AppointmentStatus::InProgress => Some(AppointmentStatus::CheckedOut),
        _ => None,
    }
}

/// Whether somebody has been waiting for too long.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Wait {
    /// Not yet, or they are not waiting.
    Fine,
    /// For a quarter of an hour or more.
    Caution,
    /// For half an hour or more.
    Delayed,
}

const CAUTION: SignedDuration = SignedDuration::from_mins(15);
const DELAYED: SignedDuration = SignedDuration::from_mins(30);

impl Wait {
    /// Somebody waits until the visit begins. One that is going on cannot be delayed any more.
    pub fn of(status: AppointmentStatus, since: Option<SignedDuration>) -> Self {
        let waits = matches!(
            status,
            AppointmentStatus::Arrived | AppointmentStatus::CheckedIn | AppointmentStatus::Roomed
        );
        match since.filter(|_| waits) {
            Some(since) if since >= DELAYED => Self::Delayed,
            Some(since) if since >= CAUTION => Self::Caution,
            _ => Self::Fine,
        }
    }
}
