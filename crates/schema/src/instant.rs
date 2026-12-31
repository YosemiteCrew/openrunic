use std::{borrow::Cow, fmt, ops::Deref, str::FromStr, sync::LazyLock};

#[cfg(feature = "testing")]
use jiff::SignedDuration;
use jiff::{RoundMode, Timestamp, TimestampRound, Unit, civil::DateTime, tz::Offset};
use regex::Regex;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

use crate::{
    Day,
    format::{NOT_A_MOMENT, Unreadable},
};

/// A moment, to the millisecond, written as `2026-08-17T09:30:00.000Z`.
///
/// Milliseconds are what the database keeps. Holding no more than that means a moment read back is
/// the moment that was written, which an audit entry's hash depends on.
///
/// Text without a zone is read as UTC, which is how the database hands a moment over. Somebody
/// sending one to the API has to give the zone, because the published format asks for it.
///
/// The last moment there is comes at 22:00 on 30 December 9999. After that it is the year 10000
/// somewhere on earth. A row can hold a later one of that year, because it means "for ever" to some, and
/// is read as the last moment. Somebody who sends a later one is refused.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Instant(Timestamp);

/// The beginning of the year 0. A year before that is not four digits.
const FIRST: Timestamp = Timestamp::constant(-62_167_219_200, 0);

/// What a moment looks like. RFC 3339 lets the letters be small, and a space stand for the first of
/// them. The database leaves the zone out and is not as free with the rest.
const FORM: &str = concat!(
    "^(?<day>[0-9]{4}-[0-9]{2}-[0-9]{2})(?<between>[Tt ])(?<time>[0-9]{2}:[0-9]{2}:[0-9]{2})",
    r"(?:(?<fraction>\.[0-9]{1,9})[0-9]*)?(?<zone>[Zz]|[+-](?:[01][0-9]|2[0-3]):[0-5][0-9])?$"
);

/// How many whole days have gone by since the day on which every test lives, `DAY_OF_THE_TESTS`.
///
/// `.cargo/config.toml` says which day that is and why. So a program that cargo has not started goes by the clock,
/// even if it was built with this by mistake. The commands for operators are started by cargo, and they measure how old
/// a backup is. So what is built with `--release` cannot have this at all. A program is built by itself for that, with
/// `-p`: the tests in a browser ask for this, and whatever is built together with them would get it too.
#[cfg(feature = "testing")]
static SINCE_THAT_DAY: LazyLock<SignedDuration> = LazyLock::new(|| {
    let day = std::env::var("DAY_OF_THE_TESTS").unwrap_or_default();
    let began = format!("{day}T00:00:00Z").parse::<Timestamp>();
    let since = began.map(|began| Timestamp::now().duration_since(began));
    SignedDuration::from_hours(since.map_or(0, |since| since.as_hours().div_euclid(24) * 24))
});

#[cfg(all(feature = "testing", not(debug_assertions)))]
compile_error!(
    "a program that somebody uses goes by the real clock: build it by itself, with `-p` and without `testing`"
);

impl Instant {
    /// The present moment. In a test it is the time that it is, on the day on which every test lives.
    #[must_use]
    pub fn now() -> Self {
        let now = Timestamp::now();
        #[cfg(feature = "testing")]
        let now = now - *SINCE_THAT_DAY;
        now.into()
    }

    /// The day that it is at this moment in UTC.
    ///
    /// Where somebody is, it can be the day before or the day after.
    #[must_use]
    pub fn day(self) -> Day {
        Offset::UTC.to_datetime(self.0).date().into()
    }

    /// The day that this moment stands for, when it is the very beginning of one in UTC.
    ///
    /// That is how a day is kept of which nobody knows the time, with [`Day::begins`]. Sent on as a moment it would be the
    /// evening before to anybody in America.
    #[must_use]
    pub fn whole_day(self) -> Option<Day> {
        Some(self.day()).filter(|day| day.begins() == self)
    }
}

impl From<Timestamp> for Instant {
    fn from(moment: Timestamp) -> Self {
        let whole = TimestampRound::new().smallest(Unit::Millisecond);
        // Down is towards the past, before 1970 as well as after it.
        let whole = moment.round(whole.mode(RoundMode::Floor));
        Self(whole.unwrap_or(moment))
    }
}

impl Deref for Instant {
    type Target = Timestamp;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl fmt::Display for Instant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.3}", self.0)
    }
}

impl FromStr for Instant {
    type Err = Unreadable;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let moment = read(text).filter(|moment| *moment >= FIRST);
        moment.map(Self::from).ok_or(NOT_A_MOMENT)
    }
}

/// Reads a moment that is written in one of the two ways, and in none of the many others that the library
/// knows.
fn read(text: &str) -> Option<Timestamp> {
    static MOMENT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(FORM).ok());
    let parts = MOMENT.as_ref()?.captures(text)?;
    let part = |name| parts.name(name).map_or("", |part| part.as_str());
    let moment = format!("{}T{}{}", part("day"), part("time"), part("fraction"));
    match (part("between"), part("zone")) {
        // Only the database leaves the zone out. A row that cannot be read takes its whole list with it, so a
        // moment that is later than the last one is read as the last one.
        ("T", "") => {
            let kept: DateTime = moment.parse().ok()?;
            Some(Offset::UTC.to_timestamp(kept).unwrap_or(Timestamp::MAX))
        }
        (_, "") => None,
        (_, zone) => format!("{moment}{zone}").parse().ok(),
    }
}

impl Serialize for Instant {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Instant {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Cow::<str>::deserialize(deserializer)?;
        text.parse().map_err(D::Error::custom)
    }
}

impl JsonSchema for Instant {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Instant".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "format": "date-time" })
    }
}
