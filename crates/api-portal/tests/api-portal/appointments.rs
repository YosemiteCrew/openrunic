//! When a patient was at the practice, and when they will be.

use jiff::SignedDuration;
use openrunic_api_core::testing::Demo;
use openrunic_api_portal::{
    appointments::{AppointmentAnswer, AppointmentsAnswer, VisitMode},
    path, routes,
};
use openrunic_database::tables::{practice::Facility, scheduling::TelehealthVisit};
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
    book(&demo, id, hours(3), json!({ "status": "ENTERED_IN_ERROR" })).await;
    let next = book(&demo, id, hours(4), json!({})).await;

    let answer: AppointmentsAnswer = own.get(path::APPOINTMENTS).await.json().unwrap();
    let ids = |rows: &[AppointmentAnswer]| -> Vec<Uuid> { rows.iter().map(|row| row.id).collect() };
    assert_eq!(ids(&answer.upcoming), [next.id]);
    assert_eq!(ids(&answer.past), [over.id, cancelled.id]);
    // Nothing was said about why they came, or where the site is.
    let past = &answer.past[0];
    assert_eq!((&*past.reason, &past.location), ("Check-up", &None));
    assert_eq!(past.department.as_deref(), Some("New clinic"));
    let reason = answer.past[1].cancelled_reason.as_deref();
    assert_eq!(reason, Some("The clinic is closed"));
}

#[tokio::test]
async fn a_video_visit_can_be_joined_while_it_is_open() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let visits = [("OPEN", 1), ("ENDED", 2), ("EXPIRED", 3)];
    for (status, hour) in visits {
        let booked = book(&demo, id, SignedDuration::from_hours(hour), json!({})).await;
        let row = json!({
            "appointmentId": booked.id,
            "vendorId": "demo-video",
            "roomRef": format!("room-{hour}"),
            "joinUrl": format!("https://video.example.org/room-{hour}"),
            "status": status,
            "scheduledStart": booked.start,
            "expiresAt": moment(SignedDuration::from_hours(24)),
        });
        demo.insert::<TelehealthVisit>(&row).await.unwrap();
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
