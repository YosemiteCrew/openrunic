//! A referral from the draft to the report, and everything that keeps it from getting there.

use openrunic_api_core::testing::{Answered, Demo, Person};
use openrunic_api_exchange::{
    path,
    referrals::{ReferralAnswer, ReferralPage},
};
use openrunic_database::{
    Filter,
    tables::{orders::Referral, orders::ReferralStatus, registration::Document},
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    at, complaints, demo, detail, entries, newcomer, noted, patient_of_the_clinician, testberg,
    with,
};

/// One that can be written, with some fields changed.
fn cardiology(patient: Uuid, by: Uuid, changes: Value) -> Value {
    let new = json!({
        "patientId": patient,
        "referredById": by,
        "specialtyCode": "394579002",
        "specialtyDisplay": "Cardiology",
        "receivingPractice": "Example Cardiology Associates",
    });
    with(new, changes)
}

/// One that is in the database already, in this state.
async fn kept(demo: &Demo, patient: Uuid, status: &str, changes: Value) -> Uuid {
    let row = cardiology(patient, testberg(demo).await, json!({ "status": status }));
    demo.insert::<Referral>(&with(row, changes))
        .await
        .unwrap()
        .id
}

fn referral(answer: &Answered) -> ReferralAnswer {
    assert_eq!(answer.status, 200, "{answer}");
    answer.json().unwrap()
}

async fn listed(person: &Person<'_>, query: &str) -> ReferralPage {
    let answer = person.get(&format!("{}?{query}", path::REFERRALS)).await;
    assert_eq!(answer.status, 200, "{query}: {answer}");
    answer.json().unwrap()
}

#[tokio::test]
async fn it_is_a_draft_until_it_is_sent() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let by = testberg(&demo).await;
    let full = json!({
        "priority": "URGENT",
        "receivingNpi": "1234567890",
        "receivingPhone": "+1 555 0123",
        "reasonCodes": ["I25.10", "R07.9"],
        "reasonText": "Chest pain on exertion",
        "note": "Speaks Spanish",
        "authorisationNumber": "AUTH-1",
    });
    let new = cardiology(patient, by, full.clone());
    let answer = clinician.post(path::REFERRALS, &new).await;
    assert_eq!(answer.status, 201, "{answer}");
    assert_eq!(answer.header("location"), "");
    let written: ReferralAnswer = answer.json().unwrap();
    let fields = serde_json::to_value(&written).unwrap();
    let nothing_yet = json!({
        "status": "DRAFT", "awaiting": "to be sent", "encounterId": null, "sentAt": null,
        "scheduledFor": null, "seenAt": null, "reportReceivedAt": null,
        "reportDocumentId": null, "declinedReason": null, "id": written.id,
        "createdAt": written.created_at, "updatedAt": written.updated_at,
    });
    assert_eq!(fields, with(with(new, full), nothing_yet));
    let again = clinician.get(&path::referral(written.id)).await;
    assert_eq!(referral(&again), written);

    let plain = clinician
        .post(path::REFERRALS, &cardiology(patient, by, json!({})))
        .await;
    let plain: ReferralAnswer = plain.json().unwrap();
    let fields = serde_json::to_value(&plain).unwrap();
    assert_eq!(fields["priority"], "ROUTINE");
    assert_eq!(fields["reasonCodes"], json!([]));

    let created = entries(&demo, "referral.created").await;
    assert_eq!(created.len(), 2);
    assert_eq!(created[0].patient_id, Some(patient));
    assert_eq!(created[0].target_id, Some(written.id.to_string()));
}

/// One that was sent and is not remembered as such would never be missed by anybody.
#[tokio::test]
async fn what_cannot_be_written_is_refused_with_the_reason() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let by = testberg(&demo).await;
    let long = |length: usize| "x".repeat(length);
    let refused = async |changes: Value| {
        let new = cardiology(patient, by, changes.clone());
        let answer = clinician.post(path::REFERRALS, &new).await;
        assert_eq!(answer.status, 422, "{changes}: {answer}");
        complaints(&answer).join("; ")
    };
    for (changes, field) in [
        (
            json!({ "status": "SENT" }),
            ": Unrecognized key: \"status\"",
        ),
        (
            json!({ "sentAt": "2026-08-14T09:00:00.000Z" }),
            ": Unrecognized key: \"sentAt\"",
        ),
        (json!({ "receivingNpi": "123" }), "receivingNpi: "),
        (json!({ "receivingNpi": "12345678901" }), "receivingNpi: "),
        (json!({ "receivingNpi": "12345678x0" }), "receivingNpi: "),
        (json!({ "specialtyCode": "" }), "specialtyCode: "),
        (json!({ "specialtyCode": long(65) }), "specialtyCode: "),
        (
            json!({ "specialtyDisplay": long(513) }),
            "specialtyDisplay: ",
        ),
        (json!({ "receivingPractice": "" }), "receivingPractice: "),
        (
            json!({ "receivingPractice": long(201) }),
            "receivingPractice: ",
        ),
        (json!({ "receivingPhone": long(33) }), "receivingPhone: "),
        (json!({ "reasonCodes": vec!["R07.9"; 13] }), "reasonCodes: "),
        (json!({ "reasonCodes": [""] }), "reasonCodes.0: "),
        (json!({ "reasonText": long(2001) }), "reasonText: "),
        (json!({ "note": long(2001) }), "note: "),
        (
            json!({ "authorisationNumber": long(65) }),
            "authorisationNumber: ",
        ),
        (json!({ "priority": "WHENEVER" }), "priority: "),
        (json!({ "referredById": Uuid::now_v7() }), "referredById: "),
        (json!({ "encounterId": Uuid::now_v7() }), "encounterId: "),
    ] {
        let complaint = refused(changes.clone()).await;
        assert!(complaint.starts_with(field), "{changes}: {complaint}");
    }
    let nobody = cardiology(Uuid::now_v7(), by, json!({}));
    let answer = clinician.post(path::REFERRALS, &nobody).await;
    assert_eq!(
        (answer.status, detail(&answer).as_str()),
        (404, "No such patient.")
    );
    assert_eq!(
        listed(&clinician, &format!("patientId={patient}"))
            .await
            .total,
        0
    );
}

#[tokio::test]
async fn each_step_records_the_fact_it_is_about() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let id = kept(
        &demo,
        patient,
        "DRAFT",
        json!({ "receivingNpi": "1234567890" }),
    )
    .await;
    let nothing = json!({});

    let before = Instant::now();
    let sent = referral(&clinician.post(&path::send_referral(id), &nothing).await);
    assert_eq!(sent.status, ReferralStatus::Sent);
    assert!(
        sent.sent_at
            .is_some_and(|sent| sent >= before && sent <= Instant::now())
    );
    assert_eq!(sent.awaiting.as_deref(), Some("an appointment"));
    assert_eq!(sent.receiving_practice, "Example Cardiology Associates");
    assert_eq!(sent.receiving_npi.as_deref(), Some("1234567890"));

    let accepted = referral(&clinician.post(&path::accept_referral(id), &nothing).await);
    assert_eq!(accepted.status, ReferralStatus::Accepted);
    assert_eq!(accepted.awaiting.as_deref(), Some("an appointment"));

    let booking = json!({ "scheduledFor": "2026-09-01T11:00:00.000+02:00" });
    let scheduled = referral(&clinician.post(&path::schedule_referral(id), &booking).await);
    assert_eq!(scheduled.status, ReferralStatus::Scheduled);
    assert_eq!(
        scheduled.scheduled_for,
        Some(at("2026-09-01T09:00:00.000Z"))
    );
    assert_eq!(scheduled.awaiting.as_deref(), Some("the appointment"));

    let attendance = json!({ "seenAt": "2026-09-01T09:20:00.000Z" });
    let seen = referral(&clinician.post(&path::see_referral(id), &attendance).await);
    assert_eq!(seen.status, ReferralStatus::Seen);
    assert_eq!(seen.seen_at, Some(at("2026-09-01T09:20:00.000Z")));
    assert_eq!(seen.awaiting.as_deref(), Some("a report"));

    let filed = json!({
        "patientId": patient, "title": "Cardiology report", "storageKey": "documents/1",
        "category": "CORRESPONDENCE", "contentType": "application/pdf", "byteSize": 10,
        "sha256": "0".repeat(64),
    });
    let filed: Document = demo.insert(&filed).await.unwrap();
    let report = json!({
        "reportReceivedAt": "2026-09-05T00:00:00.000Z",
        "reportDocumentId": filed.id,
    });
    let closed = referral(&clinician.post(&path::report_referral(id), &report).await);
    assert_eq!(closed.status, ReferralStatus::Completed);
    assert_eq!(
        closed.report_received_at,
        Some(at("2026-09-05T00:00:00.000Z"))
    );
    assert_eq!(closed.report_document_id, Some(filed.id));
    assert_eq!(closed.awaiting, None);
    // Nothing of what was recorded on the way is lost.
    assert_eq!(
        (closed.sent_at, closed.seen_at),
        (sent.sent_at, seen.seen_at)
    );
    assert_eq!(closed.scheduled_for, scheduled.scheduled_for);

    let steps = entries(&demo, "referral.updated").await;
    assert_eq!(steps.len(), 5);
    for step in steps {
        assert_eq!(step.patient_id, Some(patient));
        assert_eq!(step.target_id, Some(id.to_string()));
    }
}

/// What each state can become is written out here once more. Whoever changes one has to change both.
#[tokio::test]
async fn a_referral_moves_only_where_the_record_stays_true() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let steps = [
        ("SENT", path::send_referral as fn(Uuid) -> String, json!({})),
        ("ACCEPTED", path::accept_referral, json!({})),
        (
            "DECLINED",
            path::decline_referral,
            json!({ "reason": "Closed list" }),
        ),
        (
            "SCHEDULED",
            path::schedule_referral,
            json!({ "scheduledFor": "2026-09-01T09:00:00.000Z" }),
        ),
        (
            "SEEN",
            path::see_referral,
            json!({ "seenAt": "2026-09-01T09:20:00.000Z" }),
        ),
        (
            "COMPLETED",
            path::report_referral,
            json!({ "reportReceivedAt": "2026-09-05T00:00:00.000Z" }),
        ),
        ("CANCELLED", path::cancel_referral, json!({})),
    ];
    for (from, can_become) in [
        ("DRAFT", "SENT, CANCELLED, ENTERED_IN_ERROR"),
        (
            "SENT",
            "ACCEPTED, DECLINED, SCHEDULED, SEEN, CANCELLED, ENTERED_IN_ERROR",
        ),
        (
            "ACCEPTED",
            "SCHEDULED, SEEN, DECLINED, CANCELLED, ENTERED_IN_ERROR",
        ),
        ("SCHEDULED", "SEEN, DECLINED, CANCELLED, ENTERED_IN_ERROR"),
        ("SEEN", "COMPLETED, ENTERED_IN_ERROR"),
        ("COMPLETED", "ENTERED_IN_ERROR"),
        ("DECLINED", "SENT, ENTERED_IN_ERROR"),
        ("CANCELLED", "ENTERED_IN_ERROR"),
        ("ENTERED_IN_ERROR", ""),
    ] {
        for (to, address, body) in &steps {
            let id = kept(&demo, patient, from, json!({})).await;
            let answer = clinician.post(&address(id), body).await;
            if can_become.split(", ").any(|status| status == *to) {
                let moved = serde_json::to_value(referral(&answer)).unwrap();
                assert_eq!(moved["status"], *to, "from {from}");
                continue;
            }
            let allowed = match can_become {
                "" => "nothing",
                some => some,
            };
            let said = format!(
                "A referral cannot move from {from} to {to}. Permitted from {from}: {allowed}."
            );
            assert_eq!((answer.status, detail(&answer)), (409, said));
            let still = referral(&clinician.get(&path::referral(id)).await);
            assert_eq!(serde_json::to_value(still).unwrap()["status"], from);
        }
    }
}

/// Whoever sends it elsewhere has to know whether it was the specialty, the practice or the insurance.
#[tokio::test]
async fn one_that_was_declined_waits_for_somebody_else_and_says_why() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let id = kept(&demo, patient, "SENT", json!({})).await;
    let because = json!({ "reason": "Not taking new patients" });
    let answer = clinician.post(&path::decline_referral(id), &because).await;
    let declined = referral(&answer);
    assert_eq!(
        declined.declined_reason.as_deref(),
        Some("Not taking new patients")
    );
    assert_eq!(declined.awaiting.as_deref(), Some("a new recipient"));

    let id = kept(&demo, patient, "SENT", json!({})).await;
    let answer = clinician.post(&path::cancel_referral(id), &json!({})).await;
    assert_eq!(referral(&answer).awaiting, None);
}

/// Somebody telephones the number that is on the referral, and says who it is about.
#[tokio::test]
async fn sent_to_somebody_else_it_has_nothing_of_the_practice_before() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let of_the_first = json!({
        "receivingNpi": "1234567890",
        "receivingPhone": "+1 555 0123",
        "authorisationNumber": "AUTH-1",
        "scheduledFor": "2026-09-01T09:00:00.000Z",
        "declinedReason": "Not taking new patients",
        "sentAt": "2026-08-01T09:00:00.000Z",
    });
    let id = kept(&demo, patient, "DECLINED", of_the_first.clone()).await;
    let elsewhere = json!({
        "receivingPractice": "A Third Practice",
        "authorisationNumber": "AUTH-9",
    });
    let sent = referral(&clinician.post(&path::send_referral(id), &elsewhere).await);
    assert_eq!(sent.receiving_practice, "A Third Practice");
    assert_eq!((sent.receiving_npi, sent.receiving_phone), (None, None));
    assert_eq!(sent.authorisation_number.as_deref(), Some("AUTH-9"));
    assert_eq!(sent.scheduled_for, None);
    assert_eq!(sent.awaiting.as_deref(), Some("an appointment"));
    assert!(sent.sent_at > Some(at("2026-08-01T09:00:00.000Z")));
    assert_eq!(
        sent.declined_reason.as_deref(),
        Some("Not taking new patients")
    );

    // The same practice again keeps its number. Nobody has to look it up once more.
    let id = kept(&demo, patient, "DECLINED", of_the_first).await;
    let same = json!({ "receivingPractice": " Example Cardiology Associates " });
    let sent = referral(&clinician.post(&path::send_referral(id), &same).await);
    assert_eq!(sent.receiving_npi.as_deref(), Some("1234567890"));
    assert_eq!(sent.receiving_phone.as_deref(), Some("+1 555 0123"));
    assert_eq!(sent.authorisation_number.as_deref(), Some("AUTH-1"));
}

#[tokio::test]
async fn a_step_needs_its_fact_and_takes_nothing_else() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let own = json!({
        "title": "A report", "storageKey": "documents/2", "category": "CORRESPONDENCE",
        "contentType": "application/pdf", "byteSize": 10, "sha256": "0".repeat(64),
    });
    let elsewhere = patient_of_the_clinician(&demo).await;
    let of_somebody_else: Document = demo
        .insert(&with(own.clone(), json!({ "patientId": elsewhere })))
        .await
        .unwrap();
    let mistaken = json!({ "patientId": patient, "status": "ENTERED_IN_ERROR" });
    let mistaken: Document = demo.insert(&with(own, mistaken)).await.unwrap();
    let report = |document| json!({ "reportReceivedAt": "2026-09-05T00:00:00.000Z", "reportDocumentId": document });
    for (status, address, body, complaint) in [
        (
            "SENT",
            path::decline_referral as fn(Uuid) -> String,
            json!({}),
            "reason: ",
        ),
        (
            "SENT",
            path::decline_referral,
            json!({ "reason": "" }),
            "reason: Too small",
        ),
        (
            "SENT",
            path::decline_referral,
            json!({ "reason": "x".repeat(501) }),
            "reason: Too big",
        ),
        ("SENT", path::schedule_referral, json!({}), "scheduledFor: "),
        (
            "SENT",
            path::schedule_referral,
            json!({ "scheduledFor": "next week" }),
            "scheduledFor: ",
        ),
        ("SENT", path::see_referral, json!({}), "seenAt: "),
        (
            "SEEN",
            path::report_referral,
            json!({}),
            "reportReceivedAt: ",
        ),
        (
            "SEEN",
            path::report_referral,
            report(of_somebody_else.id),
            "reportDocumentId: there is no such document in this chart",
        ),
        (
            "SEEN",
            path::report_referral,
            report(mistaken.id),
            "reportDocumentId: there is no such document in this chart",
        ),
        (
            "SEEN",
            path::report_referral,
            report(Uuid::now_v7()),
            "reportDocumentId: there is no such document in this chart",
        ),
        // The time it was sent is what shows how long somebody has waited.
        (
            "DRAFT",
            path::send_referral,
            json!({ "sentAt": "2020-01-01T00:00:00.000Z" }),
            ": Unrecognized key: \"sentAt\"",
        ),
        (
            "DRAFT",
            path::send_referral,
            json!({ "receivingPractice": "" }),
            "receivingPractice: ",
        ),
        (
            "DRAFT",
            path::send_referral,
            json!({ "authorisationNumber": "x".repeat(65) }),
            "authorisationNumber: ",
        ),
    ] {
        let id = kept(&demo, patient, status, json!({})).await;
        let answer = clinician.post(&address(id), &body).await;
        assert_eq!(answer.status, 422, "{body}: {answer}");
        let complaints = complaints(&answer);
        assert!(
            complaints[0].starts_with(complaint),
            "{body}: {complaints:?}"
        );
        let still = referral(&clinician.get(&path::referral(id)).await);
        assert_eq!(
            serde_json::to_value(still).unwrap()["status"],
            status,
            "{body}"
        );
    }
}

#[tokio::test]
async fn the_tray_can_do_without_closed_charts_and_says_how_many_there_are() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let open = patient_of_the_clinician(&demo).await;
    let closed = newcomer(&demo, json!({})).await.id;
    let open = [
        kept(&demo, open, "SENT", json!({})).await,
        kept(&demo, open, "DRAFT", json!({})).await,
    ];
    kept(&demo, closed, "SENT", json!({})).await;
    let answer = clinician.get(path::REFERRALS).await;
    assert_eq!(
        (answer.status, detail(&answer).as_str()),
        (404, "No such patient.")
    );

    let page = listed(&clinician, "leaveOutClosed=true").await;
    let ids: Vec<_> = page.items.iter().map(|item| item.id).collect();
    assert!(open.iter().all(|id| ids.contains(id)), "{ids:?}");
    let all = demo
        .rows::<Referral>(&Filter::default())
        .await
        .unwrap()
        .len() as u64;
    assert_eq!((page.total, page.left_out), (all - 1, Some(1)));
    let page = listed(&clinician, "leaveOutClosed=true&status=DRAFT").await;
    assert_eq!(page.left_out, Some(0));
    // Whoever asks for somebody is told whether they may know anything about them.
    let theirs = format!("{}?leaveOutClosed=true&patientId={closed}", path::REFERRALS);
    assert_eq!(clinician.get(&theirs).await.status, 404);
}

/// What is outstanding is the question that a practice asks this list every morning.
#[tokio::test]
async fn the_tray_has_what_was_sent_and_is_not_finished() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let all = [
        "DRAFT",
        "SENT",
        "ACCEPTED",
        "DECLINED",
        "SCHEDULED",
        "SEEN",
        "COMPLETED",
        "CANCELLED",
        "ENTERED_IN_ERROR",
    ];
    for status in all {
        kept(&demo, patient, status, json!({})).await;
    }
    let states = async |query: &str| {
        let page = listed(&clinician, &format!("patientId={patient}&{query}")).await;
        assert_eq!(page.total, page.items.len() as u64, "{query}");
        let mut states: Vec<_> = page
            .items
            .iter()
            .map(|item| serde_json::to_value(item.status).unwrap())
            .collect();
        states.sort_by_key(|state| all.iter().position(|one| state == one));
        states
    };
    let open = ["SENT", "ACCEPTED", "SCHEDULED", "SEEN"];
    assert_eq!(states("openOnly=true").await, open);
    assert_eq!(states("openOnly=false").await, all);
    assert_eq!(states("").await, all);
    for status in all {
        assert_eq!(states(&format!("status={status}")).await, [status]);
        let both = states(&format!("status={status}&openOnly=true")).await;
        if open.contains(&status) {
            assert_eq!(both, [status]);
        } else {
            assert_eq!(both, [""; 0], "{status}");
        }
    }
}

#[tokio::test]
async fn it_can_be_looked_for_and_sorted() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let (one, other) = (
        patient_of_the_clinician(&demo).await,
        patient_of_the_clinician(&demo).await,
    );
    let visit = json!({
        "facilityId": crate::support::site(&demo, "SPR").await,
        "patientId": one, "providerId": testberg(&demo).await,
        "status": "COMPLETED", "startedAt": "2026-08-13T09:00:00.000Z",
    });
    let visit: openrunic_database::tables::clinical::Encounter = demo.insert(&visit).await.unwrap();
    let first = json!({
        "priority": "ROUTINE", "encounterId": visit.id, "sentAt": "2026-08-01T00:00:00.000Z",
        "createdAt": "2026-07-01T00:00:00.000Z",
    });
    let first = kept(&demo, one, "SENT", first).await;
    let second = json!({
        "priority": "ASAP", "sentAt": "2026-08-03T00:00:00.000Z",
        "createdAt": "2026-07-02T00:00:00.000Z", "referredById": clinician.user,
    });
    let second = kept(&demo, one, "SENT", second).await;
    let third = json!({
        "priority": "URGENT", "specialtyCode": "394582007",
        "createdAt": "2026-07-03T00:00:00.000Z",
    });
    let third = kept(&demo, other, "DRAFT", third).await;
    let found = async |query: &str| -> Vec<Uuid> {
        let page = listed(&clinician, query).await;
        page.items.into_iter().map(|item| item.id).collect()
    };
    let theirs = format!("referredById={}", testberg(&demo).await);
    assert_eq!(found(&format!("patientId={one}&{theirs}")).await, [first]);
    assert_eq!(found(&format!("encounterId={}", visit.id)).await, [first]);
    assert_eq!(found("specialtyCode=394582007").await, [third]);
    assert_eq!(
        found(&format!("patientId={one}&priority=ASAP")).await,
        [second]
    );

    let ours = [first, second, third];
    let sorted = async |query: &str| -> Vec<Uuid> {
        let mut found = found(&format!("pageSize=200&{query}")).await;
        found.retain(|id| ours.contains(id));
        found
    };
    assert_eq!(sorted("").await, [third, second, first]);
    assert_eq!(
        sorted("sort=createdAt&order=asc").await,
        [first, second, third]
    );
    // In the order of the alphabet it would be the least urgent in the middle.
    assert_eq!(
        sorted("sort=priority&order=asc").await,
        [first, third, second]
    );
    assert_eq!(sorted("sort=priority").await, [second, third, first]);
    // What was not sent is as if it had been before everything else.
    assert_eq!(sorted("sort=sentAt").await, [second, first, third]);
    assert_eq!(
        sorted("sort=sentAt&order=asc").await,
        [third, first, second]
    );

    let page = listed(&clinician, &format!("patientId={one}&page=2&pageSize=1")).await;
    assert_eq!(page.items[0].id, first);
    assert_eq!((page.total, page.page, page.page_size), (2, 2, 1));
    let page = listed(&clinician, &format!("patientId={one}&page={}", u64::MAX)).await;
    assert_eq!((page.items.len(), page.total), (0, 2));
    assert_eq!(listed(&clinician, "").await.page_size, 25);
}

#[tokio::test]
async fn a_question_that_makes_no_sense_is_refused() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for (query, complaint) in [
        ("patientId=not-an-id", "patientId: "),
        ("encounterId=12", "encounterId: "),
        ("status=nonsense", "status: "),
        ("priority=WHENEVER", "priority: "),
        ("openOnly=yes", "openOnly: "),
        ("specialtyCode=", "specialtyCode: "),
        ("specialtyCode=%00", "specialtyCode: "),
        ("sort=id", "sort: "),
        ("order=up", "order: "),
        ("page=0", "page: "),
        ("pageSize=0", "pageSize: "),
        ("pageSize=201", "pageSize: "),
        ("statuss=SENT", ": Unrecognized key: \"statuss\""),
        ("status=SENT&status=DRAFT", "status: sent more than once"),
    ] {
        let answer = clinician.get(&format!("{}?{query}", path::REFERRALS)).await;
        assert_eq!(answer.status, 400, "{query}: {answer}");
        let complaints = complaints(&answer);
        assert!(
            complaints[0].starts_with(complaint),
            "{query}: {complaints:?}"
        );
    }
}

/// Whoever reads the trail finds what was changed, and not what the patient suffers from.
#[tokio::test]
async fn the_trail_says_what_became_of_it() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let id = kept(&demo, patient, "SENT", json!({})).await;
    let refusal = json!({ "reason": "Closed list" });
    referral(&clinician.post(&path::decline_referral(id), &refusal).await);
    let entry = entries(&demo, "referral.updated").await.pop().unwrap();
    assert_eq!(entry.actor_id, clinician.user.to_string());
    let said = noted(&entry).to_string();
    assert!(
        said.contains("DECLINED") || said.contains("status"),
        "{said}"
    );
    assert!(!said.contains("Closed list"), "{said}");
}
