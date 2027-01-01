//! A visit by video: one room, a way in for each person, and a token that nobody finds afterwards.

use std::time::Duration;

use openrunic_adapters::{Failure, MisconfiguredReason, UnauthorizedReason};
use openrunic_api_core::{
    Actor, Page, Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_api_exchange::{
    path,
    visits::{JoinAnswer, VisitAnswer},
};
use openrunic_database::{
    Filter,
    tables::{
        Table,
        scheduling::{Appointment, TelehealthVisit, TelehealthVisitStatus},
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Service, at, complaints, connected, demo, detail, entries, in_days, noted,
    patient_of_the_clinician, site, testberg, with,
};

/// An appointment of this patient a month from now, with some columns changed.
async fn booked(demo: &Demo, patient: Option<Uuid>, changes: Value) -> Appointment {
    let row = json!({
        "facilityId": site(demo, "SPR").await,
        "patientId": patient,
        "providerId": testberg(demo).await,
        "typeCode": "video",
        "typeDisplay": "Video visit",
        "status": "BOOKED",
        "start": in_days(30),
        "end": in_days(31),
        "durationMinutes": 25,
    });
    demo.insert(&with(row, changes)).await.unwrap()
}

/// A visit whose room is there already.
async fn under_way(demo: &Demo, appointment: Uuid, changes: Value) -> TelehealthVisit {
    let row = json!({
        "appointmentId": appointment,
        "vendorId": "rooms-of-a-test",
        "roomRef": format!("room-for-{appointment}"),
        "joinUrl": format!("https://video.example.org/room-for-{appointment}"),
        "status": "OPEN",
        "scheduledStart": "2027-01-31T10:00:00.000Z",
        "expiresAt": "2027-01-31T12:00:00.000Z",
    });
    demo.insert(&with(row, changes)).await.unwrap()
}

fn guest(who: Uuid) -> Value {
    json!({ "participantId": who, "role": "guest" })
}

fn visit(answer: &Answered) -> VisitAnswer {
    assert!([200, 201].contains(&answer.status), "{answer}");
    answer.json().unwrap()
}

#[tokio::test]
async fn a_room_is_opened_for_an_appointment_and_remembered() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await;
    let answer = clinician
        .post(&path::open_visit(appointment.id), &json!({}))
        .await;
    assert_eq!(answer.status, 201, "{answer}");
    let opened = visit(&answer);
    assert_eq!(answer.header("location"), path::visit(opened.id));
    let expected = json!({
        "id": opened.id,
        "appointmentId": appointment.id,
        "vendorId": "rooms-of-a-test",
        "roomRef": format!("room-for-{}", appointment.id),
        "joinUrl": format!("https://video.example.org/room-for-{}", appointment.id),
        "status": "OPEN",
        "scheduledStart": appointment.start,
        "expiresAt": "2027-01-31T12:30:00.000Z",
        "endedAt": null, "endedReason": null, "durationSeconds": null,
        "createdAt": opened.created_at, "updatedAt": opened.updated_at,
    });
    assert_eq!(serde_json::to_value(&opened).unwrap(), expected);
    // Opening a room lets nobody in.
    let asked = [(
        "createVisitRoom",
        json!({
            "appointmentRef": appointment.id,
            "scheduledStart": appointment.start,
            "expectedMinutes": 25,
            "waitingRoom": false,
        }),
    )];
    assert_eq!(service.asked(), asked);
    let again = clinician.get(&path::visit(opened.id)).await;
    assert_eq!(visit(&again), opened);

    let written = entries(&demo, "appointment.created").await.pop().unwrap();
    assert_eq!(written.target_type, "TelehealthVisit");
    assert_eq!(written.target_id, Some(opened.id.to_string()));
    assert_eq!(written.patient_id, Some(patient));
    assert_eq!(written.metadata.unwrap()["roomRef"], opened.room_ref);
}

/// A whole day can be blocked for somebody, and a room cannot be asked for that long.
#[tokio::test]
async fn a_room_is_not_asked_for_longer_than_there_are_rooms() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    for (minutes, expected) in [(0, 1), (480, 480), (1_440, 480)] {
        let long = json!({ "durationMinutes": minutes });
        let appointment = booked(&demo, Some(patient), long).await.id;
        let opened = clinician
            .post(&path::open_visit(appointment), &json!({}))
            .await;
        assert_eq!(opened.status, 201, "{minutes}: {opened}");
        let (_, asked) = service.asked().pop().unwrap();
        assert_eq!(asked["expectedMinutes"], expected);
    }
}

/// Two rooms are two waiting rooms, and half of the people sit in the one that nobody looks at.
#[tokio::test]
async fn an_appointment_has_one_room_also_when_two_people_open_it_at_once() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await;
    let slow = json!({
        "appointmentRef": appointment.id, "scheduledStart": appointment.start,
    });
    service.says(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        Ok(Service::usual("createVisitRoom", &slow))
    });
    let address = path::open_visit(appointment.id);
    let nothing = json!({});
    let (one, other) = tokio::join!(
        clinician.post(&address, &nothing),
        clinician.post(&address, &nothing)
    );
    let mut answers = [one, other];
    answers.sort_by_key(|answer| answer.status);
    let [opened, refused] = answers;
    assert_eq!(
        (opened.status, refused.status),
        (201, 409),
        "{opened} {refused}"
    );
    let there = visit(&opened).id;
    let said = format!("This appointment already has a room, visit {there}.");
    assert_eq!(detail(&refused), said);
    assert_eq!(service.asked().len(), 1);
}

/// Whoever asks once more later has seen what became of the first time. Somebody who was only waiting for
/// their turn has not.
#[tokio::test]
async fn nobody_who_waited_opens_a_second_room_when_the_service_did_not_answer_the_first_time() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    service.says(async {
        // Long enough for the other one to ask as well, also where many tests run at once.
        tokio::time::sleep(Duration::from_secs(3)).await;
        Err(Failure::Timeout { after_ms: 3000 })
    });
    let (address, nothing) = (path::open_visit(appointment), json!({}));
    let (one, other) = tokio::join!(
        clinician.post(&address, &nothing),
        clinician.post(&address, &nothing)
    );
    let mut answers = [one, other];
    answers.sort_by_key(|answer| answer.status);
    let [waited, failed] = answers;
    assert_eq!((waited.status, failed.status), (409, 502));
    let said = "Somebody was busy with this appointment just now, and nothing says that it has a room. \
                Find out what came of that before you open one.";
    assert_eq!(detail(&waited), said);
    assert_eq!(service.asked().len(), 1);

    let again = clinician.post(&address, &nothing).await;
    assert_eq!(again.status, 201, "{again}");
}

/// Asks while a colleague has this row, from when the service is asked and for longer than the database waits.
async fn while_it_is_held<T: Table>(
    demo: &Demo,
    service: &Service,
    row: Uuid,
    says: Value,
    asked: impl Future<Output = Answered>,
) -> Answered {
    let colleague = demo.open().await.unwrap();
    let (holds, is_held) = tokio::sync::oneshot::channel();
    service.says(async move {
        let this = Filter::default().is("id", row);
        colleague.hold::<T>(&this).await.unwrap();
        holds.send(colleague).ok().unwrap();
        Ok(says)
    });
    let (answer, ()) = tokio::join!(asked, async {
        let colleague = is_held.await.unwrap();
        tokio::time::sleep(Duration::from_secs(6)).await;
        drop(colleague);
    });
    answer
}

/// What the service has done cannot be undone here. A room that nobody has written down is opened a second time,
/// and a visit that is over there and open here cannot be ended any more.
#[tokio::test]
async fn what_the_service_has_done_is_written_down_also_when_the_database_is_busy() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let nothing = json!({});

    // Nothing can point at an appointment that somebody else has.
    let room = Service::usual("createVisitRoom", &json!({ "appointmentRef": appointment }));
    let address = path::open_visit(appointment);
    let asked = clinician.post(&address, &nothing);
    let answer = while_it_is_held::<Appointment>(&demo, &service, appointment, room, asked).await;
    let opened = visit(&answer);

    let ended = Service::usual("endVisitRoom", &json!({ "roomRef": opened.room_ref }));
    let address = path::end_visit(opened.id);
    let asked = clinician.post(&address, &nothing);
    let answer =
        while_it_is_held::<TelehealthVisit>(&demo, &service, opened.id, ended, asked).await;
    assert_eq!(visit(&answer).status, TelehealthVisitStatus::Ended);

    let rows = demo.rows::<TelehealthVisit>(&Filter::default()).await;
    let rows: Vec<_> = rows.unwrap().into_iter().map(VisitAnswer::from).collect();
    assert_eq!(rows, [visit(&answer)]);
    let questions: Vec<_> = service.asked().into_iter().map(|(name, _)| name).collect();
    assert_eq!(questions, ["createVisitRoom", "endVisitRoom"]);
    for action in ["appointment.created", "appointment.updated"] {
        assert_eq!(entries(&demo, action).await.len(), 1, "{action}");
    }
}

/// The database can have kept a row although its answer was lost on the way.
#[tokio::test]
async fn a_room_that_is_written_down_already_is_not_written_down_twice() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let room = Service::usual("createVisitRoom", &json!({ "appointmentRef": appointment }));
    let row = json!({
        "appointmentId": appointment,
        "vendorId": "rooms-of-a-test",
        "roomRef": room["roomRef"],
        "joinUrl": room["joinUrl"],
        "scheduledStart": "2027-01-31T10:00:00.000Z",
        "expiresAt": room["expiresAt"],
    });
    let before = demo.open().await.unwrap();
    service.says(async move {
        before.insert::<TelehealthVisit>(&row).await.unwrap();
        before.commit().await.unwrap();
        Ok(room)
    });
    let answer = clinician
        .post(&path::open_visit(appointment), &json!({}))
        .await;
    let opened = visit(&answer).id;
    let rows = demo
        .rows::<TelehealthVisit>(&Filter::default())
        .await
        .unwrap();
    assert_eq!(rows.iter().map(|row| row.id).collect::<Vec<_>>(), [opened]);
}

/// This practice has no visits by video, and nothing is broken.
#[tokio::test]
async fn without_a_service_there_are_no_rooms() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let other = booked(&demo, Some(patient), json!({})).await.id;
    let there = under_way(&demo, other, json!({})).await.id;
    for (step, address, body) in [
        ("open", path::open_visit(appointment), json!({})),
        ("join", path::join_visit(there), guest(patient)),
        ("end", path::end_visit(there), json!({})),
    ] {
        let answer = clinician.post(&address, &body).await;
        assert_eq!(answer.status, 501, "{step}: {answer}");
        let said = "This deployment has no telehealth vendor configured.";
        assert_eq!(detail(&answer), said);
    }
    assert_eq!(
        visit(&clinician.get(&path::visit(there)).await).status,
        TelehealthVisitStatus::Open
    );
}

/// What the service says is written for whoever set it up, and can name the room.
#[tokio::test]
async fn a_service_that_fails_is_not_quoted_and_nothing_is_recorded() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let unanswered = "The telehealth vendor did not answer. Try again.";
    let not_set_up = "The telehealth vendor is not configured for this deployment.";
    let refused = "The telehealth vendor refused the request.";
    for (failure, said) in [
        (Failure::Timeout { after_ms: 600_000 }, unanswered),
        (
            Failure::Unavailable {
                retry_after_ms: None,
            },
            unanswered,
        ),
        (
            Failure::Misconfigured {
                reason: MisconfiguredReason::SecretUnresolved,
                issue_paths: Vec::new(),
            },
            not_set_up,
        ),
        (
            Failure::Unauthorized {
                reason: UnauthorizedReason::BadSignature,
            },
            not_set_up,
        ),
        (Failure::rejected("room_for_somebody"), refused),
        (
            Failure::InvalidRequest {
                issue_paths: vec!["somebody".to_owned()],
            },
            refused,
        ),
        (
            Failure::MalformedResponse {
                issue_paths: vec!["somebody".to_owned()],
            },
            refused,
        ),
    ] {
        let appointment = booked(&demo, Some(patient), json!({})).await.id;
        let other = booked(&demo, Some(patient), json!({})).await.id;
        let there = under_way(&demo, other, json!({})).await.id;
        for (address, body) in [
            (path::open_visit(appointment), json!({})),
            (path::join_visit(there), guest(patient)),
            (path::end_visit(there), json!({})),
        ] {
            let fails = failure.clone();
            service.says(async { Err(fails) });
            let answer = clinician.post(&address, &body).await;
            assert_eq!(answer.status, 502, "{failure:?}: {answer}");
            assert_eq!(detail(&answer), said, "{failure:?}");
            assert!(!answer.text().contains("somebody"), "{answer}");
        }
        let of_neither = Filter::default().is("appointmentId", appointment);
        assert!(
            demo.rows::<TelehealthVisit>(&of_neither)
                .await
                .unwrap()
                .is_empty()
        );
        let still = visit(&clinician.get(&path::visit(there)).await);
        assert_eq!(still.status, TelehealthVisitStatus::Open);

        // Nothing stands in the way of trying again.
        let again = clinician
            .post(&path::open_visit(appointment), &json!({}))
            .await;
        assert_eq!(again.status, 201, "{again}");
    }
}

#[tokio::test]
async fn each_person_gets_a_way_in_of_their_own() {
    let service = Service::new();
    let demo = connected(&service).await;
    let reception = demo.signed_in_as("front-desk");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let there = under_way(&demo, appointment, json!({})).await;
    let join = path::join_visit(there.id);
    let answer = reception.post(&join, &guest(patient)).await;
    assert_eq!(answer.status, 200, "{answer}");
    let expected = json!({
        "visitId": there.id,
        "joinUrl": there.join_url,
        "role": "guest",
        "token": format!("way-in-of-{patient}"),
        "expiresAt": "2027-01-31T10:15:00.000Z",
    });
    let issued: JoinAnswer = answer.json().unwrap();
    assert_eq!(serde_json::to_value(&issued).unwrap(), expected);

    let doctor = testberg(&demo).await;
    let host = json!({ "participantId": doctor, "role": "host", "ttlSeconds": 3_600 });
    let other: JoinAnswer = reception.post(&join, &host).await.json().unwrap();
    assert_ne!(other.token, issued.token);
    let sent = |who, role, seconds| {
        json!({
            "roomRef": there.room_ref, "participantRef": who, "role": role, "ttlSeconds": seconds,
        })
    };
    let asked = [
        ("issueJoinToken", sent(patient, "guest", 900)),
        ("issueJoinToken", sent(doctor, "host", 3_600)),
    ];
    assert_eq!(service.asked(), asked);
}

/// Whoever reads the visit, the trail or the log a year later is not in the consultation.
#[tokio::test]
async fn the_way_in_is_given_out_once_and_kept_nowhere() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let opened = visit(
        &clinician
            .post(&path::open_visit(appointment), &json!({}))
            .await,
    );
    let answer = clinician
        .post(&path::join_visit(opened.id), &guest(patient))
        .await;
    let issued: JoinAnswer = answer.json().unwrap();

    let read = clinician.get(&path::visit(opened.id)).await.text();
    assert!(!read.contains(&issued.token), "{read}");
    let filter = Filter::default();
    let row = demo.rows::<TelehealthVisit>(&filter).await.unwrap();
    assert!(!serde_json::to_string(&row).unwrap().contains(&issued.token));
    let trail = serde_json::to_string(&demo.trail().await.unwrap()).unwrap();
    let log = demo.log().join("\n");
    assert!(!log.is_empty());
    for (place, text) in [
        ("the trail", trail),
        ("the log", log),
        ("a line about it", format!("{issued:?}")),
    ] {
        assert!(!text.contains(&issued.token), "{place}: {text}");
        assert!(!text.contains(&issued.join_url), "{place}: {text}");
    }
    let line = format!("{issued:?}");
    assert!(
        line.contains("Guest") && line.contains(&opened.id.to_string()),
        "{line}"
    );
}

#[tokio::test]
async fn whoever_asks_has_to_say_for_whom() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let join = path::join_visit(under_way(&demo, appointment, json!({})).await.id);
    for (body, complaint) in [
        (json!({ "role": "guest" }), "participantId: "),
        (json!({ "participantId": patient }), "role: "),
        (with(guest(patient), json!({ "role": "HOST" })), "role: "),
        (
            with(guest(patient), json!({ "ttlSeconds": 0 })),
            "ttlSeconds: ",
        ),
        (
            with(guest(patient), json!({ "ttlSeconds": 86_401 })),
            "ttlSeconds: ",
        ),
        (
            with(guest(patient), json!({ "participantId": "me" })),
            "participantId: ",
        ),
    ] {
        let answer = clinician.post(&join, &body).await;
        assert_eq!(answer.status, 422, "{body}: {answer}");
        let complaints = complaints(&answer);
        assert!(
            complaints[0].starts_with(complaint),
            "{body}: {complaints:?}"
        );
    }
    assert!(service.asked().is_empty());
}

#[tokio::test]
async fn nobody_gets_into_a_visit_that_is_over() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    for (status, join, end) in [
        (
            "ENDED",
            "This visit is ENDED and cannot be joined.",
            "This visit is already ENDED.",
        ),
        (
            "EXPIRED",
            "This visit is EXPIRED and cannot be joined.",
            "This visit is already EXPIRED.",
        ),
    ] {
        let appointment = booked(&demo, Some(patient), json!({})).await.id;
        let over = under_way(&demo, appointment, json!({ "status": status }))
            .await
            .id;
        let answer = clinician
            .post(&path::join_visit(over), &guest(patient))
            .await;
        assert_eq!((answer.status, detail(&answer).as_str()), (409, join));
        let answer = clinician.post(&path::end_visit(over), &json!({})).await;
        assert_eq!((answer.status, detail(&answer).as_str()), (409, end));
    }
    // There are services that let people into a room that is over, so they are not even asked.
    assert!(service.asked().is_empty());
}

/// There are services that go on letting people in, so the token must not come after the end.
#[tokio::test]
async fn a_token_that_is_asked_for_while_the_visit_ends_does_not_come_afterwards() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let there = under_way(&demo, appointment, json!({})).await;
    let sent = json!({ "roomRef": there.room_ref });
    let (asked, is_asked) = tokio::sync::oneshot::channel();
    service.says(async move {
        asked.send(()).unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        Ok(Service::usual("endVisitRoom", &sent))
    });
    let (end, join) = (path::end_visit(there.id), path::join_visit(there.id));
    let (nothing, guest) = (json!({}), guest(patient));
    let (ended, joined) = tokio::join!(clinician.post(&end, &nothing), async {
        is_asked.await.unwrap();
        clinician.post(&join, &guest).await
    });
    assert_eq!(ended.status, 200, "{ended}");
    assert_eq!(joined.status, 409, "{joined}");
    let questions: Vec<_> = service.asked().into_iter().map(|(name, _)| name).collect();
    assert_eq!(questions, ["endVisitRoom"]);
}

/// With a token for another room somebody would be in the consultation of somebody else.
#[tokio::test]
async fn an_answer_about_another_room_is_not_passed_on() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let there = under_way(&demo, appointment, json!({})).await;
    let token = json!({ "roomRef": there.room_ref, "participantRef": "P", "role": "guest" });
    let token = Service::usual("issueJoinToken", &token);
    let ended = Service::usual("endVisitRoom", &json!({ "roomRef": there.room_ref }));
    let elsewhere = json!({ "roomRef": "room-for-somebody-else" });
    for (address, body, answers) in [
        (
            path::join_visit(there.id),
            guest(patient),
            with(token.clone(), elsewhere.clone()),
        ),
        // A host can let others in and send them out.
        (
            path::join_visit(there.id),
            guest(patient),
            with(token, json!({ "role": "host" })),
        ),
        (path::end_visit(there.id), json!({}), with(ended, elsewhere)),
    ] {
        service.says(async { Ok(answers) });
        let answer = clinician.post(&address, &body).await;
        assert_eq!(answer.status, 502, "{address}: {answer}");
        assert!(!answer.text().contains("way-in-of"), "{answer}");
    }
    assert_eq!(
        visit(&clinician.get(&path::visit(there.id)).await).status,
        TelehealthVisitStatus::Open
    );
}

#[tokio::test]
async fn it_is_kept_when_it_ended_why_and_how_long_it_was() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let there = under_way(&demo, appointment, json!({})).await;
    let end = path::end_visit(there.id);
    let ended = visit(
        &clinician
            .post(&end, &json!({ "reasonCode": "completed" }))
            .await,
    );
    assert_eq!(ended.status, TelehealthVisitStatus::Ended);
    assert_eq!(ended.ended_at, Some(at("2027-01-31T10:21:00.000Z")));
    assert_eq!(ended.ended_reason.as_deref(), Some("completed"));
    assert_eq!(ended.duration_seconds, Some(1_260));
    assert_eq!(visit(&clinician.get(&path::visit(there.id)).await), ended);
    let asked = json!({ "roomRef": there.room_ref, "reasonCode": "completed" });
    assert_eq!(service.asked(), [("endVisitRoom", asked)]);

    let written = entries(&demo, "appointment.updated").await.pop().unwrap();
    assert_eq!(written.target_id, Some(there.id.to_string()));
    assert_eq!(written.patient_id, Some(patient));

    let again = clinician.post(&end, &json!({})).await;
    assert_eq!(
        (again.status, detail(&again).as_str()),
        (409, "This visit is already ENDED.")
    );

    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let end = path::end_visit(under_way(&demo, appointment, json!({})).await.id);
    for reason in [String::new(), "x".repeat(65)] {
        let answer = clinician.post(&end, &json!({ "reasonCode": reason })).await;
        assert_eq!(answer.status, 422, "{answer}");
    }
    let ended = visit(&clinician.post(&end, &json!({})).await);
    assert_eq!(ended.ended_reason, None);
}

#[tokio::test]
async fn the_visits_of_a_day_can_be_listed() {
    let demo = demo().await;
    // Whoever is at the front desk looks after nobody, and has to see who is waiting.
    let reception = demo.signed_in_as("front-desk");
    let patient = crate::support::newcomer(&demo, json!({})).await.id;
    let mut there = Vec::new();
    for (start, status, created) in [
        (
            "2027-02-01T00:00:00.000Z",
            "OPEN",
            "2026-12-03T00:00:00.000Z",
        ),
        (
            "2027-02-01T09:00:00.000Z",
            "ENDED",
            "2026-12-02T00:00:00.000Z",
        ),
        (
            "2027-02-02T00:00:00.000Z",
            "OPEN",
            "2026-12-01T00:00:00.000Z",
        ),
    ] {
        let appointment = booked(&demo, Some(patient), json!({})).await.id;
        let changes = json!({ "scheduledStart": start, "status": status, "createdAt": created });
        there.push(under_way(&demo, appointment, changes).await);
    }
    let [first, second, third] = [&there[0], &there[1], &there[2]].map(|visit| visit.id);
    let listed = async |query: &str| {
        let answer = reception.get(&format!("{}?{query}", path::VISITS)).await;
        assert_eq!(answer.status, 200, "{answer}");
        let page: Page<VisitAnswer> = answer.json().unwrap();
        page.iter().map(|visit| visit.id).collect::<Vec<_>>()
    };
    let day = "from=2027-02-01T00:00:00Z&to=2027-02-02T00:00:00Z";
    assert_eq!(listed("").await, [first, second, third]);
    assert_eq!(listed(day).await, [first, second]);
    assert_eq!(listed(&format!("{day}&status=OPEN")).await, [first]);
    assert!(listed("status=EXPIRED").await.is_empty());
    let appointment = there[1].appointment_id;
    assert_eq!(
        listed(&format!("appointmentId={appointment}")).await,
        [second]
    );
    assert_eq!(listed("order=desc").await, [third, second, first]);
    assert_eq!(listed("sort=createdAt").await, [third, second, first]);
    assert_eq!(
        listed("sort=createdAt&order=desc").await,
        [first, second, third]
    );
    assert_eq!(listed("page=2&pageSize=2").await, [third]);
    // None of them is in a chart that would be closed to somebody here.
    assert_eq!(listed("leaveOutClosed=true").await.len(), 3);

    let answer = reception
        .get(&format!("{}?status=open", path::VISITS))
        .await;
    assert_eq!(answer.status, 400, "{answer}");
}

/// A patient may book an appointment, so the permission alone would let them open a room, and end their own
/// visit for everybody in it.
#[tokio::test]
async fn rooms_are_for_staff_whatever_says_that_somebody_is_a_patient() {
    let service = Service::new();
    let demo = connected(&service).await;
    let patient = patient_of_the_clinician(&demo).await;
    let appointment = booked(&demo, Some(patient), json!({})).await.id;
    let other = booked(&demo, Some(patient), json!({})).await.id;
    let there = under_way(&demo, other, json!({})).await.id;
    let staff = Principal {
        actor: Actor::User,
        own_chart: None,
        ..demo.principal("admin")
    };
    let patients = [
        demo.principal("patient-portal"),
        Principal {
            own_chart: Some(patient),
            ..staff.clone()
        },
        Principal {
            actor: Actor::Patient,
            ..staff.clone()
        },
        Principal {
            roles: vec!["admin".to_owned(), "patient-portal".to_owned()],
            ..staff.clone()
        },
    ];
    for who in patients {
        let person = demo.signed_in(who.clone());
        let answers = [
            ("list", person.get(path::VISITS).await),
            ("read", person.get(&path::visit(there)).await),
            ("open", {
                person
                    .post(&path::open_visit(appointment), &json!({}))
                    .await
            }),
            ("end", {
                person.post(&path::end_visit(there), &json!({})).await
            }),
        ];
        for (step, answer) in answers {
            assert_eq!(answer.status, 403, "{step} as {who:?}: {answer}");
            assert_eq!(detail(&answer), "Telehealth rooms are managed by staff.");
        }
        let join = person.post(&path::join_visit(there), &guest(patient)).await;
        assert_eq!(join.status, 403, "as {who:?}: {join}");
        let refusals = entries(&demo, "authorisation.denied").await;
        let of_the_room: Vec<_> = refusals
            .iter()
            .filter(|entry| entry.target_id == Some(path::open_visit(appointment)))
            .collect();
        let last = of_the_room.last().unwrap();
        assert_eq!(last.target_type, "Route");
        assert_eq!(noted(last)["reason"], "staff-only");
    }
    assert!(service.asked().is_empty());

    // A program of the practice is no patient.
    let program = Principal {
        actor: Actor::Service,
        ..staff
    };
    let opened = demo
        .signed_in(program)
        .post(&path::open_visit(appointment), &json!({}))
        .await;
    assert_eq!(opened.status, 201, "{opened}");
}

/// A held slot has nobody in it yet, so there is no chart that anybody would have to look after.
#[tokio::test]
async fn a_slot_without_a_patient_can_have_a_room() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    for status in ["BOOKED", "CANCELLED"] {
        let held = booked(&demo, None, json!({ "status": status })).await.id;
        let answer = clinician.post(&path::open_visit(held), &json!({})).await;
        assert_eq!(answer.status, 201, "{status}: {answer}");
        let opened = visit(&answer).id;
        assert_eq!(clinician.get(&path::visit(opened)).await.status, 200);
        let written = entries(&demo, "appointment.created").await.pop().unwrap();
        assert_eq!(written.patient_id, None);
    }
}

/// Somebody who was looking after a patient and does not any more.
async fn is_refused(person: &Person<'_>, address: &str, body: &Value) {
    let answer = person.post(address, body).await;
    assert_eq!(answer.status, 404, "{answer}");
}

/// What state a visit is in says that there is one.
#[tokio::test]
async fn whoever_does_not_look_after_the_patient_is_not_told_that_it_is_over() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = crate::support::newcomer(&demo, json!({})).await.id;
    let long_ago = json!({ "start": in_days(-500), "end": in_days(-499) });
    let appointment = booked(&demo, Some(patient), long_ago).await.id;
    let over = under_way(&demo, appointment, json!({ "status": "ENDED" }))
        .await
        .id;
    is_refused(&clinician, &path::join_visit(over), &guest(patient)).await;
    is_refused(&clinician, &path::end_visit(over), &json!({})).await;
    is_refused(&clinician, &path::open_visit(appointment), &json!({})).await;
    assert!(service.asked().is_empty());
}
