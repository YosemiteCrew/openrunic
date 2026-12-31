//! Which day and time it is on the schedule: when a day begins and ends, and how a time is written.

use serde_json::json;

use crate::clinic::{Clinic, clinic};

/// The chart, the claims and the portal write the same visit in UTC as well, so that nobody reads two times for it.
#[tokio::test]
async fn a_visit_is_at_the_same_time_as_on_every_other_page_wherever_the_site_is() {
    for zone in ["Etc/UTC", "America/Chicago", "Pacific/Kiritimati"] {
        let mut clinic = clinic().await;
        clinic.sites[0]["timezone"] = json!(zone);
        let visit = clinic.comes("10:40", 20, json!({}));
        clinic.open(&format!("/schedule?visit={visit}")).await;
        clinic.visitor.sees("12 Aug 2026 at Cedar Test Clinic.");
        let asked = clinic.asked();
        let day = "from=2026-08-12T00:00:00.000Z&to=2026-08-13T00:00:00.000Z";
        assert!(asked.contains(day), "{asked}");
        clinic
            .visitor
            .find("10:40 to 11:00, Testina Patientsson, Follow-up, Ada Okafor, Booked");
        clinic.rail().says("Selected visit 10:40");
        clinic.visitor.sees("Now 10:20");

        clinic.open("/schedule/find").await;
        // The next ten minutes that are full.
        clinic.visitor.find("Book 10:30 with Pelle Lindqvist");
        let time = clinic.visitor.find("Not before");
        assert_eq!(time.description(), "Clinic time (UTC)");
    }
}

/// The hours that stand beside the grid.
fn hours(clinic: &Clinic) -> Vec<String> {
    let grid = clinic.grid().text();
    let words = grid.split_whitespace().skip(1);
    words
        .take_while(|word| word.contains(':'))
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn the_day_is_from_eight_to_five_and_longer_for_whoever_comes_outside_of_that() {
    for (start, minutes, status, first, last) in [
        ("10:40", 20, "BOOKED", "08:00", "16:00"),
        ("07:20", 20, "BOOKED", "07:00", "16:00"),
        ("16:40", 20, "BOOKED", "08:00", "16:00"),
        ("16:50", 20, "BOOKED", "08:00", "17:00"),
        ("17:30", 30, "BOOKED", "08:00", "17:00"),
        ("00:00", 10, "BOOKED", "00:00", "16:00"),
        // It goes on after midnight, and the day does not.
        ("23:50", 40, "BOOKED", "08:00", "23:00"),
        // Nobody comes at that time any more.
        ("06:00", 20, "CANCELLED", "08:00", "16:00"),
    ] {
        let mut clinic = clinic().await;
        clinic.comes(start, minutes, json!({ "status": status }));
        clinic.open("/schedule").await;
        let hours = hours(&clinic);
        let ends = (
            hours.first().unwrap().as_str(),
            hours.last().unwrap().as_str(),
        );
        assert_eq!(ends, (first, last), "{start}");
    }
}

#[tokio::test]
async fn a_line_says_how_late_it_is_as_long_as_the_clinic_is_open() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    let source = clinic.source("/schedule").await;
    // One in every column and one beside them, which is the only one that is read out.
    let place = r#"class="or-sched__now or-sched-from-15 or-sched-for-1 or-sched-past-0""#;
    assert_eq!(source.matches(place).count(), 3);
    assert_eq!(source.matches(&format!("{place} aria-hidden")).count(), 2);
    assert_eq!(source.matches("Now 10:20").count(), 1);

    clinic.is_at("2026-08-12T10:27:59Z");
    let source = clinic.source("/schedule").await;
    assert!(source.contains("or-sched-from-15 or-sched-for-1 or-sched-past-7"));
    assert!(source.contains("Now 10:27"));

    let tomorrow = "2026-08-13T10:40:00Z";
    for (now, address, visit) in [
        ("2026-08-12T07:59:59Z", "/schedule", "10:40"),
        ("2026-08-12T17:00:00Z", "/schedule", "10:40"),
        ("2026-08-12T10:20:00Z", "/schedule?day=2026-08-13", tomorrow),
    ] {
        clinic.is_at(now);
        clinic.visits.clear();
        clinic.comes(visit, 20, json!({}));
        let source = clinic.source(address).await;
        assert!(source.contains("or-sched__block"), "{now}");
        assert!(!source.contains("or-sched__now "), "{now}");
    }
}
