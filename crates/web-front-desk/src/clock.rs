//! The clock that the schedule is read from.
//!
//! It is in UTC, like every time on every other page, and the visits that are booked already were booked like that. A
//! schedule that went by the time zone of its site alone would show a visit at another hour than the chart does, so all
//! pages change to it together or none does.

use std::ops::Range;

use jiff::civil::Time;
use jiff::tz::Offset;
use jiff::{RoundMode, SignedDuration, Timestamp, TimestampRound, Unit};
use openrunic_i18n::Language;
use openrunic_schema::Day;

/// What the clock is called.
pub(crate) const ZONE: &str = "UTC";

/// Which day it is.
pub(crate) fn day(at: Timestamp) -> Day {
    Offset::UTC.to_datetime(at).date().into()
}

/// What time it is.
pub(crate) fn time(at: Timestamp) -> Time {
    Offset::UTC.to_datetime(at).time()
}

/// The same as somebody reads it: "09:20".
pub(crate) fn written(t: Language, at: Timestamp) -> String {
    t.time(time(at))
}

/// The moment at which it is this time on this day.
pub(crate) fn moment(day: Day, time: Time) -> Timestamp {
    let at = Offset::UTC.to_timestamp(day.to_datetime(time));
    at.unwrap_or(Timestamp::MAX)
}

/// When the hour began that the clock shows at this moment.
pub(crate) fn hour_of(at: Timestamp) -> Timestamp {
    let down = TimestampRound::new().mode(RoundMode::Floor);
    at.round(down.smallest(Unit::Hour)).unwrap_or(at)
}

/// From the beginning of this day to the beginning of the next one.
pub(crate) fn hours_of(day: Day) -> Range<Timestamp> {
    let next = day.tomorrow().map_or(day, Day::from);
    moment(day, Time::MIN)..moment(next, Time::MIN)
}

/// So much later. The calendar ends in the year 9999, and nobody is booked there.
pub(crate) fn later(at: Timestamp, by: SignedDuration) -> Timestamp {
    at.checked_add(by).unwrap_or(Timestamp::MAX)
}
