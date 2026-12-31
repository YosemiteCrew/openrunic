//! Which day it is somewhere.

use jiff::tz::{TimeZone, TimeZoneDatabase};
use openrunic_schema::{Day, Instant};

use crate::Problem;

/// The day that it is at this moment in a time zone such as `America/Chicago`, which is a column of every
/// site. In UTC the evening there is the next day already.
///
/// # Errors
///
/// When nobody knows that time zone. With another one in its place the day would be wrong, and there
/// would be nothing to notice it by.
pub fn day_in(zone: &str, moment: Instant) -> Result<Day, Problem> {
    let zone = time_zone(zone);
    let zone = zone.ok_or_else(|| Problem::internal("the time zone of a site is not known"))?;
    Ok(zone.to_datetime(*moment).date().into())
}

/// The time zone of this name, such as `America/Chicago`, when there is one.
///
/// The zones are a part of the program, so every installation has the same ones, whatever computer it is on.
#[must_use]
pub fn time_zone(name: &str) -> Option<TimeZone> {
    let zone = TimeZoneDatabase::bundled().get(name).ok()?;
    // The library would take a name in any capitals, and has a zone that stands for not knowing one.
    (zone.iana_name() == Some(name) && !zone.is_unknown()).then_some(zone)
}
