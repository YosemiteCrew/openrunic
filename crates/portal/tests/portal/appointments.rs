//! The appointments of a patient.

use openrunic_api_portal::appointments::{AppointmentAnswer, AppointmentsAnswer, VisitMode};
use openrunic_api_portal::path;
use openrunic_app_core::testing::{Element, Role, Visitor};
use serde::Serialize;
use serde_json::json;

use crate::support::{appointments, id, offers, signed_in, video_call, visit};

async fn opened(all: &impl Serialize) -> Visitor {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", path::APPOINTMENTS, all);
    visitor.open("/appointments").await;
    assert_eq!(visitor.status(), 200);
    visitor
}

fn cancelled() -> AppointmentAnswer {
    AppointmentAnswer {
        id: id(3),
        reason: "Skin check".to_owned(),
        cancelled: true,
        cancelled_reason: Some("The clinician is away.".to_owned()),
        ..visit()
    }
}

#[tokio::test]
async fn what_is_booked_is_apart_from_what_has_happened() {
    let visitor = opened(&appointments(
        vec![video_call()],
        vec![visit(), cancelled()],
    ))
    .await;
    let headings = visitor.find(Role::Main).all(Role::Heading);
    let headings: Vec<_> = headings.iter().map(Element::text).collect();
    assert_eq!(
        headings,
        [
            "Appointments",
            "Upcoming",
            "Blood pressure review",
            "Past",
            "Annual review",
            "Skin check"
        ]
    );
    visitor.sees("What is booked and what has already happened.");
    let upcoming = visitor.find(Role::Region.named("Upcoming appointments"));
    upcoming.says("Blood pressure review");
    assert!(!upcoming.text().contains("Annual review"));
    visitor
        .find(Role::Region.named("Past appointments"))
        .says("Annual review");
}

#[tokio::test]
async fn an_appointment_says_when_who_with_and_where() {
    let visitor = opened(&appointments(vec![video_call()], vec![])).await;
    let card = visitor
        .find(Role::Region.named("Blood pressure review, Thursday, September 3, 2026 at 09:30"));
    card.says("Video call");
    card.says("When Thursday, September 3, 2026 at 09:30, 20 minutes");
    card.says("Who with Dr. Ada Okafor, Family medicine");
    card.says("Where A video call. The practice sends you your own link to get in.");
}

#[tokio::test]
async fn two_for_the_same_reason_are_told_apart() {
    let earlier = AppointmentAnswer {
        id: id(4),
        starts_at: "2026-06-11T11:15:00Z".parse().unwrap(),
        ..video_call()
    };
    let visitor = opened(&appointments(vec![video_call()], vec![earlier])).await;
    for (when, kind) in [
        ("Thursday, September 3, 2026 at 09:30", "Video call"),
        ("Thursday, June 11, 2026 at 11:15", "Past"),
    ] {
        let name = format!("Blood pressure review, {when}");
        let card = visitor.find(Role::Region.named(&name));
        // The heading stays short, because the moment stands right below it.
        card.says(&format!(
            "{kind} Blood pressure review When {when}, 20 minutes"
        ));
    }
}

#[tokio::test]
async fn what_the_practice_has_not_said_is_not_made_up() {
    for (clinician, department, who) in [
        (None, None, "Who with Your care team"),
        (
            Some("Dr. Ada Okafor"),
            None,
            "Who with Dr. Ada Okafor Where",
        ),
        (
            None,
            Some("Family medicine"),
            "Who with Family medicine Where",
        ),
    ] {
        let one = AppointmentAnswer {
            clinician: clinician.map(str::to_owned),
            department: department.map(str::to_owned),
            mode: None,
            ..visit()
        };
        let visitor = opened(&appointments(vec![one], vec![])).await;
        let card =
            visitor.find(Role::Region.named("Annual review, Thursday, September 3, 2026 at 09:30"));
        card.says("Appointment");
        card.says(who);
        card.says("Where The practice will confirm the room.");
    }
    let one = AppointmentAnswer {
        location: Some("Room 4".to_owned()),
        ..visit()
    };
    let visitor = opened(&appointments(vec![one], vec![])).await;
    let card =
        visitor.find(Role::Region.named("Annual review, Thursday, September 3, 2026 at 09:30"));
    card.says("In person");
    card.says("Where Room 4");
}

#[tokio::test]
async fn a_length_is_written_the_way_somebody_says_it() {
    for (minutes, words) in [
        (1, "1 minute"),
        (20, "20 minutes"),
        (60, "1 hour"),
        (61, "1 hour 1 minute"),
        (90, "1 hour 30 minutes"),
        (120, "2 hours"),
    ] {
        let one = AppointmentAnswer {
            duration_minutes: minutes,
            ..visit()
        };
        let visitor = opened(&appointments(vec![one], vec![])).await;
        visitor.sees(&format!("2026 at 09:30, {words} Who with"));
    }
}

#[tokio::test]
async fn a_moment_is_the_same_everywhere_and_the_clock_has_24_hours() {
    // Late in the evening it is the next day somewhere else, and half past eleven would be read as the morning.
    let late = AppointmentAnswer {
        starts_at: "2026-09-03T23:30:00Z".parse().unwrap(),
        duration_minutes: 90,
        ..visit()
    };
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", path::APPOINTMENTS, &appointments(vec![late], vec![]));
    visitor.open("/appointments").await;
    visitor.sees("Thursday, September 3, 2026 at 23:30, 1 hour 30 minutes");
    visitor.reads("es");
    visitor.open("/appointments").await;
    visitor.sees("jueves, 3 de septiembre de 2026 a las 23:30, 1 hora y 30 minutos");
}

#[tokio::test]
async fn a_video_call_is_joined_from_its_own_card() {
    let other = AppointmentAnswer {
        reason: "Follow-up".to_owned(),
        join_url: Some("https://video.example.org/other".to_owned()),
        directions_url: Some("https://maps.example.org/practice".to_owned()),
        ..visit()
    };
    let visitor = opened(&appointments(vec![video_call(), other], vec![])).await;
    let join = visitor.find(Role::Link.named("Join the video call").within(
        Role::Region,
        "Follow-up, Thursday, September 3, 2026 at 09:30",
    ));
    assert_eq!(
        join.attribute("href"),
        Some("https://video.example.org/other")
    );
    let directions = visitor.find(Role::Link.named("Get directions"));
    assert_eq!(
        directions.attribute("href"),
        Some("https://maps.example.org/practice")
    );
}

#[tokio::test]
async fn an_address_that_is_no_website_is_not_offered() {
    for address in [
        "javascript:alert(1)",
        "data:text/html,x",
        "video.example.org",
        "",
        "ftp://example.org",
        "é",
    ] {
        let one = AppointmentAnswer {
            join_url: Some(address.to_owned()),
            directions_url: Some(address.to_owned()),
            ..video_call()
        };
        let visitor = opened(&appointments(vec![one], vec![])).await;
        assert_eq!(offers(&visitor), Vec::<String>::new(), "{address}");
    }
}

#[tokio::test]
async fn nothing_is_offered_that_the_practice_does_not_take_here() {
    // The day the API can do it, nobody can do it here yet.
    let can = |appointment| AppointmentAnswer {
        cancellation_supported: true,
        reschedule_supported: true,
        ..appointment
    };
    let visitor = opened(&AppointmentsAnswer {
        requests_supported: true,
        ..appointments(vec![can(visit())], vec![can(cancelled())])
    })
    .await;
    for name in [
        "Request an appointment",
        "Ask to move it",
        "Cancel",
        "Join the video call",
        "Get directions",
    ] {
        visitor.finds_no(name);
    }
    assert_eq!(offers(&visitor), Vec::<String>::new());
}

#[tokio::test]
async fn a_cancelled_appointment_says_why_and_is_not_joined() {
    let gone = AppointmentAnswer {
        mode: Some(VisitMode::Video),
        join_url: Some("https://video.example.org/visit".to_owned()),
        ..cancelled()
    };
    let visitor = opened(&appointments(vec![], vec![gone])).await;
    let card = visitor.find(Role::Region.named("Skin check, Thursday, September 3, 2026 at 09:30"));
    card.says("Past");
    card.says("Cancelled The clinician is away.");
    visitor.finds_no("Join the video call");
    visitor
        .find(Role::Region.named("Upcoming appointments"))
        .says("You have nothing booked.");
}

#[tokio::test]
async fn an_appointment_that_was_cancelled_without_a_reason_says_so_and_no_other_does() {
    let gone = AppointmentAnswer {
        cancelled_reason: None,
        ..cancelled()
    };
    let visitor = opened(&appointments(vec![], vec![visit(), gone])).await;
    let card = |reason: &str| {
        let name = format!("{reason}, Thursday, September 3, 2026 at 09:30");
        visitor.find(Role::Region.named(&name)).text()
    };
    assert!(card("Skin check").ends_with("Cancelled"));
    assert!(!card("Annual review").contains("Cancelled"));
}

/// The portal can be a release ahead of the API, for as long as it takes to start the other one.
#[tokio::test]
async fn an_api_that_knows_only_reasons_is_understood_as_far_as_they_go() {
    let mut told = json!(appointments(vec![video_call()], vec![visit(), cancelled()]));
    for list in ["upcoming", "past"] {
        for one in told[list].as_array_mut().unwrap() {
            let said = one.as_object_mut().unwrap().remove("cancelled");
            assert!(said.is_some());
        }
    }
    let visitor = opened(&told).await;
    let card = |reason: &str| {
        let name = format!("{reason}, Thursday, September 3, 2026 at 09:30");
        visitor.find(Role::Region.named(&name)).text()
    };
    assert!(card("Skin check").ends_with("Cancelled The clinician is away."));
    assert!(!card("Annual review").contains("Cancelled"));
    assert!(!card("Blood pressure review").contains("Cancelled"));
}

#[tokio::test]
async fn an_empty_list_says_what_there_is_none_of() {
    let visitor = opened(&appointments(vec![video_call()], vec![])).await;
    visitor
        .find(Role::Region.named("Past appointments"))
        .says("You have no past appointments on record.");
    visitor.does_not_see("You have nothing booked.");

    let visitor = opened(&appointments(vec![], vec![])).await;
    visitor.sees("You have no appointments.");
    visitor.sees("Ask the practice for a slot and they will confirm it by message.");
    // Nobody can ask for one here, so nobody is told to.
    visitor.does_not_see("Request");
    assert_eq!(offers(&visitor), Vec::<String>::new());
}
