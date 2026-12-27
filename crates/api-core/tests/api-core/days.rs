//! Which day it is at a site.

use openrunic_api_core::{Kind, day_in};
use openrunic_schema::Instant;

#[test]
fn it_is_the_day_that_people_there_have_on_their_calendar() {
    let moment = |moment: &str| moment.parse::<Instant>().unwrap();
    for (zone, at, day) in [
        ("UTC", "2025-10-13T00:30:00.000Z", "2025-10-13"),
        (
            "America/Los_Angeles",
            "2025-10-13T00:30:00.000Z",
            "2025-10-12",
        ),
        // The clocks there went back in between.
        (
            "America/Los_Angeles",
            "2025-10-13T07:30:00.000Z",
            "2025-10-13",
        ),
        (
            "America/Los_Angeles",
            "2025-12-13T07:30:00.000Z",
            "2025-12-12",
        ),
        ("Pacific/Auckland", "2025-10-13T11:30:00.000Z", "2025-10-14"),
    ] {
        let day = day.parse().unwrap();
        assert_eq!(day_in(zone, moment(at)).unwrap(), day, "{at} in {zone}");
    }
}

#[test]
fn a_time_zone_that_nobody_knows_is_not_replaced_by_another() {
    // A name is written in one way only, and the last one stands for not knowing any.
    for zone in [
        "America/Testville",
        "",
        "utc",
        "america/los_angeles",
        "Etc/Unknown",
    ] {
        let problem = day_in(zone, Instant::now()).unwrap_err();
        assert_eq!(problem.kind, Kind::InternalError, "{zone}");
    }
}
