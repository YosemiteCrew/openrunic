//! The diary, booking, and what becomes of a booking.

use jiff::SignedDuration;
use openrunic_api_core::{Direction, Page, testing::Demo, with_query};
use openrunic_api_patients::{
    appointments::{
        AppointmentAnswer, AppointmentChange, AppointmentQuery, AppointmentSort, NewAppointment,
    },
    path, routes,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        practice::User,
        registration::Patient,
        scheduling::{Appointment, AppointmentStatus, AppointmentStatusHistory},
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{actions, clinician_at, complaints, moment, newcomer, sites, trail_since};

use AppointmentStatus as S;

/// A booking with the clinician, who may see it for that reason.
async fn booking(demo: &Demo, site: Uuid, patient: Option<Uuid>, start: Instant) -> NewAppointment {
    let provider_id = demo
        .id_of::<User>("email", "a.okafor@demo.invalid")
        .await
        .unwrap();
    NewAppointment {
        facility_id: site,
        patient_id: patient,
        provider_id,
        type_code: "check-up".to_owned(),
        type_display: "Check-up".to_owned(),
        status: None,
        start,
        end: Instant::from(*start + SignedDuration::from_mins(30)),
        duration_minutes: 30,
        room: None,
        reason_text: None,
        recurrence_group_id: None,
        recurrence_rule: None,
        created_via: None,
    }
}

async fn booked(demo: &Demo, new: &NewAppointment) -> Appointment {
    demo.insert(new).await.unwrap()
}

/// The states an appointment was in, with the room and who said so.
async fn history(demo: &Demo, appointment: Uuid) -> Vec<(S, Option<String>, Option<Uuid>)> {
    let practice = demo.open().await.unwrap();
    let of = Filter::default().is("appointmentId", appointment);
    let order = [Order::Rising("occurredAt")];
    let states: Vec<AppointmentStatusHistory> =
        practice.list(&of, &order, 0..u32::MAX).await.unwrap();
    states
        .into_iter()
        .map(|state| (state.status, state.room, state.by_user_id))
        .collect()
}

#[tokio::test]
async fn an_appointment_is_booked_and_its_history_begins() {
    let demo = Demo::new(routes()).await.unwrap();
    let [site, _] = sites(&demo).await;
    let desk = demo.signed_in_as("front-desk");
    let patient = newcomer(&demo, site).await.id;
    let new = NewAppointment {
        room: Some("2".to_owned()),
        reason_text: Some("Sore throat".to_owned()),
        ..booking(
            &demo,
            site,
            Some(patient),
            moment(SignedDuration::from_hours(24)),
        )
        .await
    };
    let before = demo.trail().await.unwrap().len();
    let answer = desk.post(path::APPOINTMENTS, &new).await;
    assert_eq!(answer.status, 201, "{answer}");
    let row: AppointmentAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::appointment(row.id));
    let expected = json!({
        "id": row.id,
        "facilityId": site,
        "patientId": patient,
        "providerId": new.provider_id,
        "type": { "code": "check-up", "display": "Check-up" },
        "status": "BOOKED",
        "statusSince": row.status_since,
        "start": new.start,
        "end": new.end,
        "durationMinutes": 30,
        "room": "2",
        "reasonText": "Sore throat",
        "recurrenceGroupId": null,
        "createdVia": "STAFF",
        "cancelReason": null,
        "checkedInAt": null,
        "createdAt": row.created_at,
        "updatedAt": row.updated_at,
    });
    assert_eq!(answer.json::<Value>().unwrap(), expected);
    assert_eq!(
        history(&demo, row.id).await,
        [(S::Booked, Some("2".to_owned()), Some(desk.user))]
    );
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["appointment.created"]);
    assert_eq!(
        (entries[0].patient_id, entries[0].facility_id),
        (Some(patient), Some(site))
    );
    // Now it is somebody whom the clinician will see.
    let provider = demo.signed_in_as("clinician");
    let read = provider.get(&path::appointment(row.id)).await;
    assert_eq!(read.json::<AppointmentAnswer>().unwrap(), row);
}

#[tokio::test]
async fn a_booking_that_makes_no_sense_is_refused() {
    let demo = Demo::new(routes()).await.unwrap();
    let [site, _] = sites(&demo).await;
    let desk = demo.signed_in_as("front-desk");
    let known = demo
        .rows::<Appointment>(&Filter::default())
        .await
        .unwrap()
        .len();
    let usual = booking(&demo, site, None, moment(SignedDuration::from_hours(24))).await;
    let nobody = Uuid::now_v7();
    for (new, status, complaint) in [
        (
            NewAppointment {
                end: usual.start,
                ..usual.clone()
            },
            422,
            Some("end: end must be after start"),
        ),
        (
            NewAppointment {
                duration_minutes: 0,
                ..usual.clone()
            },
            422,
            Some("durationMinutes: "),
        ),
        (
            NewAppointment {
                duration_minutes: 1441,
                ..usual.clone()
            },
            422,
            Some("durationMinutes: "),
        ),
        (
            NewAppointment {
                type_code: String::new(),
                ..usual.clone()
            },
            422,
            Some("typeCode: "),
        ),
        (
            NewAppointment {
                provider_id: nobody,
                ..usual.clone()
            },
            422,
            Some("providerId: there is no such record"),
        ),
        (
            NewAppointment {
                patient_id: Some(nobody),
                ..usual.clone()
            },
            404,
            None,
        ),
    ] {
        let refused = desk.post(path::APPOINTMENTS, &new).await;
        assert_eq!(refused.status, status, "{refused}");
        if let Some(complaint) = complaint {
            let complaints = complaints(&refused);
            assert!(
                complaints.len() == 1 && complaints[0].starts_with(complaint),
                "{complaints:?}"
            );
        }
    }
    // Who booked it is not for the one who sends it to say.
    let mut body = serde_json::to_value(&usual).unwrap();
    body["createdById"] = json!(nobody);
    assert_eq!(desk.post(path::APPOINTMENTS, &body).await.status, 422);
    assert_eq!(
        demo.rows::<Appointment>(&Filter::default())
            .await
            .unwrap()
            .len(),
        known
    );
}

/// Which bookings the diary shows, by the code of their kind.
async fn shown(demo: &Demo, query: &AppointmentQuery) -> Vec<String> {
    let path = with_query(path::APPOINTMENTS, query).unwrap();
    let answer = demo.signed_in_as("front-desk").get(&path).await;
    let page: Page<AppointmentAnswer> = answer.json().unwrap();
    page.data.into_iter().map(|row| row.kind.code).collect()
}

#[tokio::test]
async fn the_diary_shows_a_day_at_a_site() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, elsewhere] = sites(&demo).await;
    let at = |time: &str| -> Instant { time.parse().unwrap() };
    let day = (at("2031-03-04T00:00:00Z"), at("2031-03-05T00:00:00Z"));
    let patient = newcomer(&demo, here).await.id;
    for (code, site, patient, start, status) in [
        (
            "first",
            here,
            Some(patient),
            "2031-03-04T00:00:00Z",
            S::CheckedIn,
        ),
        ("last", here, None, "2031-03-04T23:59:59.999Z", S::Booked),
        ("noon", here, None, "2031-03-04T12:00:00Z", S::CheckedIn),
        ("next", here, None, "2031-03-05T00:00:00Z", S::Booked),
        ("there", elsewhere, None, "2031-03-04T12:00:00Z", S::Booked),
    ] {
        let new = NewAppointment {
            type_code: code.to_owned(),
            status: Some(status),
            ..booking(&demo, site, patient, at(start)).await
        };
        booked(&demo, &new).await;
    }
    let today = AppointmentQuery {
        facility_id: Some(here),
        from: Some(day.0),
        to: Some(day.1),
        ..AppointmentQuery::default()
    };
    assert_eq!(shown(&demo, &today).await, ["first", "noon", "last"]);
    let turned = AppointmentQuery {
        order: Direction::Desc,
        ..today.clone()
    };
    assert_eq!(shown(&demo, &turned).await, ["last", "noon", "first"]);
    let booked = AppointmentQuery {
        sort: AppointmentSort::CreatedAt,
        ..today.clone()
    };
    assert_eq!(shown(&demo, &booked).await, ["first", "last", "noon"]);
    let waiting = AppointmentQuery {
        status: Some(S::CheckedIn),
        ..today.clone()
    };
    assert_eq!(shown(&demo, &waiting).await, ["first", "noon"]);
    let theirs = AppointmentQuery {
        patient_id: Some(patient),
        ..today.clone()
    };
    assert_eq!(shown(&demo, &theirs).await, ["first"]);
    let nobody = AppointmentQuery {
        provider_id: Some(Uuid::now_v7()),
        ..today.clone()
    };
    assert_eq!(shown(&demo, &nobody).await, Vec::<String>::new());
    let everywhere = AppointmentQuery {
        facility_id: None,
        ..today
    };
    assert_eq!(shown(&demo, &everywhere).await.len(), 4);
}

/// The diary goes by when somebody comes. Whoever looks for a free time needs everybody who is still there as well.
#[tokio::test]
async fn whoever_came_before_and_is_still_there_is_found_by_when_it_ends() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, elsewhere] = sites(&demo).await;
    let at = |time: &str| -> Instant { time.parse().unwrap() };
    let (eight, nine) = (at("2031-03-04T08:00:00Z"), at("2031-03-04T09:00:00Z"));
    for (code, site, start, end) in [
        ("over", here, "2031-03-03T23:00:00Z", eight),
        (
            "night",
            here,
            "2031-03-03T23:00:00Z",
            at("2031-03-04T08:00:00.001Z"),
        ),
        (
            "days",
            elsewhere,
            "2031-03-01T12:00:00Z",
            at("2031-03-09T12:00:00Z"),
        ),
        (
            "now",
            here,
            "2031-03-04T08:00:00Z",
            at("2031-03-04T08:20:00Z"),
        ),
        (
            "last",
            here,
            "2031-03-04T08:59:59.999Z",
            at("2031-03-04T10:00:00Z"),
        ),
        (
            "next",
            here,
            "2031-03-04T09:00:00Z",
            at("2031-03-04T10:00:00Z"),
        ),
    ] {
        let new = NewAppointment {
            type_code: code.to_owned(),
            end,
            ..booking(&demo, site, None, at(start)).await
        };
        booked(&demo, &new).await;
    }
    let between = AppointmentQuery {
        ends_after: Some(eight),
        to: Some(nine),
        ..AppointmentQuery::default()
    };
    let everything = ["days", "night", "now", "last"];
    assert_eq!(shown(&demo, &between).await, everything);
    let at_the_site = AppointmentQuery {
        facility_id: Some(here),
        ..between.clone()
    };
    assert_eq!(shown(&demo, &at_the_site).await, everything[1..]);
    let only_after = AppointmentQuery {
        ends_after: Some(nine),
        ..AppointmentQuery::default()
    };
    assert_eq!(shown(&demo, &only_after).await, ["days", "last", "next"]);

    // Those who come between the two are still found by when they come, and nobody else is.
    let begun = AppointmentQuery {
        from: Some(eight),
        ends_after: None,
        ..between
    };
    assert_eq!(shown(&demo, &begun).await, everything[2..]);
}

#[tokio::test]
async fn a_diary_that_cannot_be_meant_is_refused() {
    let demo = Demo::new(routes()).await.unwrap();
    // A biller looks at the diary and books nothing.
    let biller = demo.signed_in_as("biller");
    assert_eq!(biller.get(path::APPOINTMENTS).await.status, 200);
    for (query, complaint) in [
        ("facility=x", ": Unrecognized key: \"facility\""),
        ("facilityId=springfield", "facilityId: "),
        ("status=SNOOZED", "status: "),
        ("from=2026-08-13T09:00:00", "from: "),
        ("to=2026-08-13", "to: "),
        ("endsAfter=eight", "endsAfter: "),
        ("sort=room", "sort: "),
    ] {
        let refused = biller.get(&format!("{}?{query}", path::APPOINTMENTS)).await;
        assert_eq!(refused.status, 400, "{query}: {refused}");
        let complaints = complaints(&refused);
        assert!(
            complaints.len() == 1 && complaints[0].starts_with(complaint),
            "{complaints:?}"
        );
    }
}

#[tokio::test]
async fn a_site_without_a_grant_is_left_out_and_refused_when_it_is_named() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, elsewhere] = sites(&demo).await;
    let clinician = clinician_at(&demo, here);
    let tomorrow = moment(SignedDuration::from_hours(24));
    let there = booking(&demo, elsewhere, None, tomorrow).await;
    let row = booked(&demo, &there).await;
    let page: Page<AppointmentAnswer> = clinician.get(path::APPOINTMENTS).await.json().unwrap();
    let mine = Filter::default().is("facilityId", here);
    let mine = demo.rows::<Appointment>(&mine).await.unwrap().len();
    assert_eq!(page.page.total, mine as u64);
    assert!(page.iter().all(|shown| shown.facility_id == here));

    let change = AppointmentChange {
        room: Some("9".to_owned()),
        ..AppointmentChange::default()
    };
    for refused in [
        clinician
            .get(&format!("{}?facilityId={elsewhere}", path::APPOINTMENTS))
            .await,
        clinician.get(&path::appointment(row.id)).await,
        clinician.patch(&path::appointment(row.id), &change).await,
        clinician.post(path::APPOINTMENTS, &there).await,
    ] {
        let problem = refused.problem().unwrap();
        let detail = "This principal has no grant for that facility.";
        assert_eq!((problem.status, &*problem.detail), (403, detail));
        let entry = demo.trail().await.unwrap().pop().unwrap();
        assert_eq!(
            (&*entry.action, &*entry.outcome),
            ("authorisation.denied", "failure")
        );
    }
    let after = Filter::default().is("facilityId", elsewhere);
    let after = demo.rows::<Appointment>(&after).await.unwrap();
    assert_eq!(after.iter().find(|other| other.id == row.id), Some(&row));
    assert_eq!(
        after
            .iter()
            .filter(|other| other.start == row.start)
            .count(),
        1
    );
}

#[tokio::test]
async fn an_appointment_is_in_the_chart_of_its_patient() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, _] = sites(&demo).await;
    let clinician = clinician_at(&demo, here);
    let patient = newcomer(&demo, here).await.id;
    let tomorrow = moment(SignedDuration::from_hours(24));
    // One that does not take place is no reason to open a chart.
    let new = booking(&demo, here, Some(patient), tomorrow).await;
    let cancelled = NewAppointment {
        status: Some(S::Cancelled),
        ..new.clone()
    };
    let cancelled = booked(&demo, &cancelled).await;
    let change = AppointmentChange {
        room: Some("9".to_owned()),
        ..AppointmentChange::default()
    };
    for refused in [
        clinician.get(&path::appointment(cancelled.id)).await,
        clinician
            .patch(&path::appointment(cancelled.id), &change)
            .await,
    ] {
        assert_eq!(
            (refused.status, &*refused.problem().unwrap().detail),
            (404, "No such appointment.")
        );
    }
    // It is in the diary all the same, because somebody has to see that the time is free.
    let diary = AppointmentQuery {
        patient_id: Some(patient),
        ..AppointmentQuery::default()
    };
    let diary = clinician
        .get(&with_query(path::APPOINTMENTS, &diary).unwrap())
        .await;
    assert_eq!(
        diary.json::<Page<AppointmentAnswer>>().unwrap().page.total,
        1
    );

    // A time that is only taken is in nobody's chart.
    let taken = booked(&demo, &booking(&demo, here, None, tomorrow).await).await;
    let read = clinician.get(&path::appointment(taken.id)).await;
    assert_eq!(read.json::<AppointmentAnswer>().unwrap().patient_id, None);
    let moved = clinician.patch(&path::appointment(taken.id), &change).await;
    assert_eq!(
        moved.json::<AppointmentAnswer>().unwrap().room.as_deref(),
        Some("9")
    );
    let nobody = clinician.get(&path::appointment(Uuid::now_v7())).await;
    assert_eq!(
        (nobody.status, &*nobody.problem().unwrap().detail),
        (404, "No such appointment.")
    );
}

#[tokio::test]
async fn somebody_waits_from_when_they_checked_in_first() {
    let demo = Demo::new(routes()).await.unwrap();
    let [site, _] = sites(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let new = booking(
        &demo,
        site,
        Some(patient),
        moment(SignedDuration::from_hours(1)),
    )
    .await;
    let row = booked(&demo, &new).await;
    let path = path::appointment(row.id);
    let read: AppointmentAnswer = clinician.get(&path).await.json().unwrap();
    assert_eq!(read.checked_in_at, None);

    let to = |status, room: Option<&str>| AppointmentChange {
        status: Some(status),
        room: room.map(str::to_owned),
        ..AppointmentChange::default()
    };
    let before = demo.trail().await.unwrap().len();
    let earliest = Instant::now();
    let checked_in = clinician.patch(&path, &to(S::CheckedIn, Some("2"))).await;
    let checked_in: AppointmentAnswer = checked_in.json().unwrap();
    assert_eq!(
        (checked_in.status, checked_in.room.as_deref()),
        (S::CheckedIn, Some("2"))
    );
    let since = checked_in.checked_in_at.unwrap();
    assert!((earliest..=Instant::now()).contains(&since), "{since}");
    let entries = trail_since(&demo, before).await;
    let entry = entries
        .iter()
        .find(|entry| entry.action == "appointment.updated")
        .unwrap();
    let metadata = entry.metadata.as_ref().unwrap();
    assert_eq!(metadata["fields"], json!(["status", "room", "checkedInAt"]));
    assert_eq!(
        (&metadata["statusFrom"], &metadata["statusTo"]),
        (&json!("BOOKED"), &json!("CHECKED_IN"))
    );

    // Sent back, and here again. They have been waiting all the time.
    clinician.patch(&path, &to(S::Booked, None)).await;
    let again = clinician.patch(&path, &to(S::CheckedIn, None)).await;
    assert_eq!(
        again.json::<AppointmentAnswer>().unwrap().checked_in_at,
        Some(since)
    );
    // Saying it once more, or moving to another room, is not another state.
    clinician.patch(&path, &to(S::CheckedIn, Some("3"))).await;
    let (room, user) = (Some("2".to_owned()), Some(clinician.user));
    let states = [S::CheckedIn, S::Booked, S::CheckedIn];
    assert_eq!(
        history(&demo, row.id).await,
        states.map(|state| (state, room.clone(), user))
    );
}

/// A board says for how long somebody has been where they are.
#[tokio::test]
async fn an_appointment_says_since_when_it_is_in_its_state() {
    let demo = Demo::new(routes()).await.unwrap();
    let [site, _] = sites(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = newcomer(&demo, site).await.id;
    let new = booking(
        &demo,
        site,
        Some(patient),
        moment(SignedDuration::from_hours(24)),
    )
    .await;
    let earliest = Instant::now();
    let desk = demo.signed_in_as("front-desk");
    let answer = desk.post(path::APPOINTMENTS, &new).await;
    let row: AppointmentAnswer = answer.json().unwrap();
    let booked = row.status_since.unwrap();
    assert!((earliest..=Instant::now()).contains(&booked), "{booked}");

    let path = path::appointment(row.id);
    let change = async |change: AppointmentChange| -> Option<Instant> {
        let answer = clinician.patch(&path, &change).await;
        answer.json::<AppointmentAnswer>().unwrap().status_since
    };
    let to = |status| AppointmentChange {
        status: Some(status),
        ..AppointmentChange::default()
    };
    // Another room is not another state, and neither is the same one again.
    let room = AppointmentChange {
        room: Some("3".to_owned()),
        ..AppointmentChange::default()
    };
    assert_eq!(change(room).await, Some(booked));
    assert_eq!(change(to(S::Booked)).await, Some(booked));
    let arrived = change(to(S::Arrived)).await;
    assert!(arrived > Some(booked));
    // It counts from the last time, also for a state that it was in before.
    change(to(S::Booked)).await;
    let again = change(to(S::Arrived)).await;
    assert!(again > arrived);

    let read: AppointmentAnswer = clinician.get(&path).await.json().unwrap();
    assert_eq!(read.status_since, again);
    // Among several each has its own, also when another one changed last.
    let next = desk.post(path::APPOINTMENTS, &new).await;
    let next: AppointmentAnswer = next.json().unwrap();
    let sought = AppointmentQuery {
        patient_id: Some(patient),
        ..AppointmentQuery::default()
    };
    let diary = desk
        .get(&with_query(path::APPOINTMENTS, &sought).unwrap())
        .await;
    let diary: Page<AppointmentAnswer> = diary.json().unwrap();
    let since = |id| diary.iter().find(|row| row.id == id).unwrap().status_since;
    assert_eq!(since(row.id), again);
    assert_eq!(since(next.id), next.status_since);
    assert!(next.status_since > again);
}

/// Nobody knows it for one that came from another system, or whose state was changed without a word.
#[tokio::test]
async fn an_appointment_does_not_guess_since_when_it_is_in_its_state() {
    let demo = Demo::new(routes()).await.unwrap();
    let [site, _] = sites(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let new = booking(&demo, site, None, moment(SignedDuration::from_hours(24))).await;
    let row = booked(&demo, &new).await;
    let since = async || -> Option<Instant> {
        let read = clinician.get(&path::appointment(row.id)).await;
        read.json::<AppointmentAnswer>().unwrap().status_since
    };
    assert_eq!(since().await, None);
    let state = json!({
        "appointmentId": row.id,
        "status": "ARRIVED",
        "occurredAt": moment(SignedDuration::from_hours(-1)),
    });
    demo.insert::<AppointmentStatusHistory>(&state)
        .await
        .unwrap();
    assert_eq!(since().await, None);
}

#[tokio::test]
async fn a_change_leaves_an_appointment_that_makes_sense() {
    let demo = Demo::new(routes()).await.unwrap();
    let [site, _] = sites(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let start = moment(SignedDuration::from_hours(24));
    let new = booking(&demo, site, None, start).await;
    let row = booked(&demo, &new).await;
    let path = path::appointment(row.id);
    let later = |minutes| Instant::from(*start + SignedDuration::from_mins(minutes));
    for (change, complaint) in [
        (json!({}), ": the patch must change at least one field"),
        (
            json!({ "status": "CANCELLED" }),
            "cancelReason: a cancellation must record a reason",
        ),
        (
            json!({ "start": later(60), "end": later(30) }),
            "end: end must be after start",
        ),
        // Only one of the two is moved, and is too late or too early for the other.
        (
            json!({ "start": later(30) }),
            "end: end must be after start",
        ),
        (json!({ "end": start }), "end: end must be after start"),
        // That would be a cancellation and a new booking.
        (
            json!({ "facilityId": site }),
            ": Unrecognized key: \"facilityId\"",
        ),
        (
            json!({ "patientId": Uuid::now_v7() }),
            ": Unrecognized key: \"patientId\"",
        ),
    ] {
        let refused = clinician.patch(&path, &change).await;
        assert_eq!(refused.status, 422, "{change}: {refused}");
        let complaints = complaints(&refused);
        assert!(
            complaints.len() == 1 && complaints[0].starts_with(complaint),
            "{complaints:?}"
        );
    }
    let this = Filter::default().is("id", row.id);
    assert_eq!(demo.rows::<Appointment>(&this).await.unwrap(), [row]);
    // Two that do not go together are refused before anybody looks for the appointment.
    let nowhere = path::appointment(Uuid::now_v7());
    for end in [30, 60] {
        let wrong = json!({ "start": later(60), "end": later(end) });
        assert_eq!(clinician.patch(&nowhere, &wrong).await.status, 422, "{end}");
    }

    // Both are moved, or one of them, and the other stays where it is.
    for (start, end, expected) in [
        (None, Some(later(45)), (start, later(45))),
        (Some(later(15)), None, (later(15), later(45))),
        (Some(later(60)), Some(later(90)), (later(60), later(90))),
    ] {
        let moved = AppointmentChange {
            start,
            end,
            ..AppointmentChange::default()
        };
        let moved: AppointmentAnswer = clinician.patch(&path, &moved).await.json().unwrap();
        assert_eq!((moved.start, moved.end), expected);
    }
    let cancelled = AppointmentChange {
        status: Some(S::Cancelled),
        cancel_reason: Some("Has a cold".to_owned()),
        ..AppointmentChange::default()
    };
    let cancelled: AppointmentAnswer = clinician.patch(&path, &cancelled).await.json().unwrap();
    assert_eq!(
        (cancelled.status, cancelled.cancel_reason.as_deref()),
        (S::Cancelled, Some("Has a cold"))
    );
}

/// One that ends before it begins has come in from somewhere. Only whoever moves it has to put that right.
#[tokio::test]
async fn an_appointment_that_was_recorded_the_wrong_way_round_can_be_cancelled() {
    let demo = Demo::new(routes()).await.unwrap();
    let [site, _] = sites(&demo).await;
    let start = moment(SignedDuration::from_hours(24));
    let before = |minutes| Instant::from(*start - SignedDuration::from_mins(minutes));
    let new = NewAppointment {
        end: before(30),
        ..booking(&demo, site, None, start).await
    };
    let path = path::appointment(booked(&demo, &new).await.id);
    let desk = demo.signed_in_as("front-desk");
    let still_wrong = desk.patch(&path, &json!({ "end": before(10) })).await;
    assert_eq!(complaints(&still_wrong), ["end: end must be after start"]);
    let cancelled = json!({ "status": "CANCELLED", "cancelReason": "Entered by mistake" });
    let cancelled: AppointmentAnswer = desk.patch(&path, &cancelled).await.json().unwrap();
    assert_eq!(
        (cancelled.status, cancelled.end),
        (S::Cancelled, before(30))
    );
}

/// Whoever looks at a booking is written down with all they were shown, and so are the states it was in.
#[tokio::test]
async fn whoever_looks_at_bookings_is_written_down() {
    let demo = Demo::new(routes()).await.unwrap();
    let [site, _] = sites(&demo).await;
    let patient = newcomer(&demo, site).await.id;
    let desk = demo.signed_in_as("front-desk");
    let tomorrow = moment(SignedDuration::from_hours(24));
    let new = booking(&demo, site, Some(patient), tomorrow).await;
    let booked: AppointmentAnswer = desk.post(path::APPOINTMENTS, &new).await.json().unwrap();
    let theirs = AppointmentQuery {
        patient_id: Some(patient),
        ..AppointmentQuery::default()
    };
    let diary = with_query(path::APPOINTMENTS, &theirs).unwrap();
    for (path, written) in [
        (diary, vec!["phi.read"]),
        // One by itself opens the chart. The diary of a day opens nobody's.
        (
            path::appointment(booked.id),
            vec!["chart.access", "phi.read"],
        ),
    ] {
        let before = demo.trail().await.unwrap().len();
        let answer = desk.get(&path).await;
        assert_eq!(answer.status, 200, "{answer}");
        let entries = trail_since(&demo, before).await;
        assert_eq!(actions(&entries), written);
        let read = entries.last().unwrap();
        assert_eq!(read.patient_id, Some(patient));
        let targets = read.metadata.as_ref().unwrap()["targets"].as_array();
        let shown = targets.unwrap().iter().map(|target| &target["type"]);
        let shown: Vec<_> = shown.collect();
        assert_eq!(
            shown,
            ["Appointment", "AppointmentStatusHistory"],
            "{written:?}"
        );
    }
}
