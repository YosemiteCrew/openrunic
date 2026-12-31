use std::{borrow::Cow, fmt, ops::Deref, str::FromStr};

use jiff::{SignedDuration, Timestamp, civil::Date, tz::Offset};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

use crate::{
    Instant,
    format::{NOT_A_DAY, Unreadable, has_format},
};

/// A day of the calendar, written as `2026-08-17`.
///
/// It has no time and no zone, so a date of birth is the same day wherever somebody looks at it.
///
/// Text is a day only when it is written exactly like that. `20260817` and `2026-08-17T10:00` have a day
/// in them, and whoever sends one of these means another format or another field.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Day(Date);

impl Day {
    /// The moment at which this day begins in UTC.
    ///
    /// The last day of the calendar would begin after the last moment there is, so for that one it is this
    /// last moment.
    #[must_use]
    pub fn begins(self) -> Instant {
        let begins = Offset::UTC.to_timestamp(self.0.at(0, 0, 0, 0));
        let end = if self.0 < Date::ZERO {
            Timestamp::MIN
        } else {
            Timestamp::MAX
        };
        begins.unwrap_or(end).into()
    }

    /// Whether this day is over by then for everybody, wherever they are.
    ///
    /// It ends twelve hours later in the far west of the world than in UTC. Somebody in Chicago still has the evening of
    /// their last day before them when it is over in UTC, and with it the last dose.
    #[must_use]
    pub fn is_over(self, now: Instant) -> bool {
        const EVERYWHERE: SignedDuration = SignedDuration::from_hours(24 + 12);
        now.duration_since(*self.begins()) >= EVERYWHERE
    }
}

impl From<Date> for Day {
    fn from(date: Date) -> Self {
        Self(date)
    }
}

impl Deref for Day {
    type Target = Date;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for Day {
    type Err = Unreadable;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        // The library reads more than this one form, so the form is looked at first.
        let date = Some(text).filter(|text| has_format("date", text));
        let date = date.and_then(|text| text.parse().ok());
        date.map(Self).ok_or(NOT_A_DAY)
    }
}

impl Serialize for Day {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Day {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Cow::<str>::deserialize(deserializer)?;
        text.parse().map_err(D::Error::custom)
    }
}

impl JsonSchema for Day {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Day".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "format": "date" })
    }
}
