//! When a patient was at the practice, and when they will be.

use jiff::SignedDuration;
use openrunic_api_core::testing::Demo;
use openrunic_api_portal::{
    appointments::{AppointmentAnswer, AppointmentsAnswer, VisitMode},
    path, routes,
};
use openrunic_database::tables::{
    practice::Facility,
    scheduling::{Appointment, TelehealthVisit},
};
use serde_json::json;
use uuid::Uuid;

use crate::support::{book, moment, patient};

#[tokio::test]
async fn every_appointment_is_there_and_nothing_about_it_is_a_guess() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let mut booked = Vec::new();
    for hour in 1..=101 {
        let more = json!({ "room": "Room 4", "reasonText": "Cough" });
        booked.push(book(&demo, id, SignedDuration::from_hours(hour), more).await);
    }
    let answer: AppointmentsAnswer = own.get(path::APPOINTMENTS).await.json().unwrap();
    let ids: Vec<Uuid> = answer.upcoming.iter().map(|next| next.id).collect();
    let expected: Vec<Uuid> = booked.iter().map(|row| row.id).collect();
    assert_eq!(ids, expected);
    assert_eq!(
        (answer.past, answer.requests_supported),
        (Vec::new(), false)
    );

    let site = demo.rows::<Facility>(&Default::default()).await.unwrap();
    let site = site.iter().find(|site| site.code == "SPR").unwrap();
    let street = site.address_line1.as_deref().unwrap();
    let location = answer.upcoming[0].location.clone().unwrap();
    assert!(
        location.starts_with(&format!("Room 4, {street}, ")),
        "{location}"
    );
    assert_eq!(
        answer.upcoming[0],
        AppointmentAnswer {
            id: booked[0].id,
            starts_at: booked[0].start,
            duration_minutes: 30,
            reason: "Cough".to_owned(),
            clinician: None,
            department: Some(site.name.clone()),
            mode: None,
            location: Some(location),
            join_url: None,
            directions_url: None,
            cancelled: false,
            cancelled_reason: None,
            cancellation_supported: false,
            reschedule_supported: false,
        }
    );
}

#[tokio::test]
async fn what_is_over_or_cancelled_is_past_and_what_was_a_mistake_is_nowhere() {
    let demo = Demo::new(routes()).await.unwrap();
    let bare = json!({ "code": "NEW", "name": "New clinic", "timezone": "UTC" });
    let bare: Facility = demo.insert(&bare).await.unwrap();
    let (id, own) = patient(&demo).await;
    let hours = SignedDuration::from_hours;
    let over = book(&demo, id, hours(-2), json!({ "facilityId": bare.id })).await;
    let cancelled = json!({ "status": "CANCELLED", "cancelReason": "The clinic is closed" });
    let cancelled = book(&demo, id, hours(2), cancelled).await;
    let without_a_word = book(&demo, id, hours(3), json!({ "status": "CANCELLED" })).await;
    book(&demo, id, hours(3), json!({ "status": "ENTERED_IN_ERROR" })).await;
    let next = book(&demo, id, hours(4), json!({})).await;

    let answer: AppointmentsAnswer = own.get(path::APPOINTMENTS).await.json().unwrap();
    let ids = |rows: &[AppointmentAnswer]| -> Vec<Uuid> { rows.iter().map(|row| row.id).collect() };
    assert_eq!(ids(&answer.upcoming), [next.id]);
    assert_eq!(
        ids(&answer.past),
        [over.id, cancelled.id, without_a_word.id]
    );
    // Nothing was said about why they came, or where the site is.
    let past = &answer.past[0];
    assert_eq!((&*past.reason, &past.location), ("Check-up", &None));
    assert_eq!(past.department.as_deref(), Some("New clinic"));
    let became = answer.past.iter();
    let became: Vec<_> = became
        .map(|row| (row.cancelled, row.cancelled_reason.as_deref()))
        .collect();
    assert_eq!(
        became,
        [
            (false, None),
            (true, Some("The clinic is closed")),
            (true, None),
        ]
    );
}

/// Opens the room of a video visit, which nobody gets into any more from this moment on.
async fn room(demo: &Demo, booked: &Appointment, name: &str, status: &str, until: SignedDuration) {
    let row = json!({
        "appointmentId": booked.id,
        "vendorId": "demo-video",
        "roomRef": name,
        "joinUrl": format!("https://video.example.org/{name}"),
        "status": status,
        "scheduledStart": booked.start,
        "expiresAt": moment(until),
    });
    demo.insert::<TelehealthVisit>(&row).await.unwrap();
}

/// The clinic is running late, or the patient is. In both cases somebody looks for it after it has begun.
#[tokio::test]
async fn an_appointment_is_to_come_until_it_is_over() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let minutes = SignedDuration::from_mins;
    // Each of them takes half an hour.
    let begun = book(&demo, id, minutes(-29), json!({})).await;
    let over = book(&demo, id, minutes(-31), json!({})).await;
    let mut done = Vec::new();
    for status in ["CHECKED_OUT", "FULFILLED", "NOSHOW", "CANCELLED"] {
        done.push(book(&demo, id, minutes(-10), json!({ "status": status })).await);
    }
    let takes_longer = book(&demo, id, minutes(-50), json!({})).await;
    room(&demo, &takes_longer, "open", "OPEN", minutes(40)).await;
    let closed = book(&demo, id, minutes(-120), json!({})).await;
    room(&demo, &closed, "closed", "OPEN", minutes(-30)).await;

    let answer: AppointmentsAnswer = own.get(path::APPOINTMENTS).await.json().unwrap();
    let ids = |rows: &[AppointmentAnswer]| -> Vec<Uuid> { rows.iter().map(|row| row.id).collect() };
    assert_eq!(ids(&answer.upcoming), [takes_longer.id, begun.id]);
    let way_in = answer.upcoming[0].join_url.as_deref();
    assert_eq!(way_in, Some("https://video.example.org/open"));
    let past = ids(&answer.past);
    assert_eq!(past.len(), 2 + done.len());
    assert_eq!(past[..2], [closed.id, over.id]);
    // Nobody gets into that room any more.
    assert_eq!(answer.past[0].join_url, None);
}

#[tokio::test]
async fn a_video_visit_can_be_joined_while_it_is_open() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let hours = SignedDuration::from_hours;
    for (status, hour) in [("OPEN", 1), ("ENDED", 2), ("EXPIRED", 3)] {
        let booked = book(&demo, id, hours(hour), json!({})).await;
        room(&demo, &booked, &format!("room-{hour}"), status, hours(24)).await;
    }
    let answer: AppointmentsAnswer = own.get(path::APPOINTMENTS).await.json().unwrap();
    let how = answer.upcoming.iter();
    let how: Vec<_> = how
        .map(|next| (next.mode, next.join_url.as_deref()))
        .collect();
    let open = (
        Some(VisitMode::Video),
        Some("https://video.example.org/room-1"),
    );
    assert_eq!(how, [open, (None, None), (None, None)]);
}
