//! Prescriptions in the chart: writing, changing, signing and cancelling them, and how often one can
//! still be repeated.

use openrunic_api_core::testing::Demo;
use openrunic_api_medications::{
    path,
    prescriptions::{PrescriptionAnswer, RefillsRemaining},
    routes,
};
use openrunic_database::tables::{
    clinical::{
        Encounter, MedicationRequest, MedicationRequestIntent, MedicationRequestStatus,
        MedicationStatement,
    },
    practice::{Facility, User},
};
use openrunic_schema::Instant;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::support::{
    as_kept, detail, entries, handed_out, listed, patient_of, prescribed, stranger_to_all, testina,
    with,
};

type Answer = PrescriptionAnswer;

/// A prescription with nothing in it but what it needs.
fn little(patient: Uuid, prescriber: Uuid) -> Value {
    json!({
        "patientId": patient,
        "prescriberId": prescriber,
        "display": "Amoxicillin 250 mg/5 ml oral suspension",
        "sigText": "Take 5 ml three times daily",
        "quantity": 100.5,
        "quantityUnit": "ml",
        "refills": 0,
    })
}

/// A prescription with everything it can have.
fn much(patient: Uuid, prescriber: Uuid, visit: Uuid) -> Value {
    let more = json!({
        "encounterId": visit,
        "rxnormCode": "308189",
        "ndcCode": "0093-4155-73",
        "sig": { "dose": { "value": 5.5, "unit": "ml" }, "route": "oral" },
        "refills": 99,
        "daysSupply": 365,
        "dispenseAsWritten": true,
        "controlledSchedule": "3",
        "pharmacyName": "Testville Pharmacy",
        "pharmacyNcpdpId": "1234567",
        "status": "PENDED",
        "intent": "PLAN",
    });
    with(little(patient, prescriber), more)
}

async fn visit_of(demo: &Demo, patient: Uuid) -> Uuid {
    demo.id_of::<Encounter>("patientId", &patient.to_string())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_prescription_is_written_with_as_much_as_is_known() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;

    let before = Instant::now();
    let answer = clinician
        .post(path::PRESCRIPTIONS, &little(patient, clinician.user))
        .await;
    assert_eq!(answer.status, 201, "{answer}");
    let prescription: Answer = answer.json().unwrap();
    assert_eq!(
        answer.header("location"),
        path::prescription(prescription.id)
    );
    let expected = Answer {
        id: prescription.id,
        patient_id: patient,
        encounter_id: None,
        prescriber_id: clinician.user,
        rxnorm_code: None,
        ndc_code: None,
        display: "Amoxicillin 250 mg/5 ml oral suspension".to_owned(),
        sig: Map::new(),
        sig_text: "Take 5 ml three times daily".to_owned(),
        quantity: 100.5,
        quantity_unit: "ml".to_owned(),
        refills: 0,
        days_supply: None,
        dispense_as_written: false,
        controlled_schedule: None,
        pharmacy_name: None,
        pharmacy_ncpdp_id: None,
        status: MedicationRequestStatus::Draft,
        intent: MedicationRequestIntent::Order,
        erx_ref: None,
        written_at: prescription.written_at,
        transmitted_at: None,
        created_at: prescription.created_at,
        updated_at: prescription.updated_at,
    };
    assert_eq!(prescription, expected);
    assert!(before <= prescription.written_at && prescription.written_at <= Instant::now());

    let much = much(patient, clinician.user, visit_of(&demo, patient).await);
    let answer = clinician.post(path::PRESCRIPTIONS, &much).await;
    assert_eq!(answer.status, 201, "{answer}");
    let prescription: Answer = answer.json().unwrap();
    // The answer has all that was sent, besides what is added to it.
    let written: Value = answer.json().unwrap();
    assert_eq!(with(written.clone(), much), written);

    let read = clinician.get(&path::prescription(prescription.id)).await;
    assert_eq!(read.json::<Answer>().unwrap(), prescription);
}

#[tokio::test]
async fn a_prescription_is_changed_field_by_field() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let new = much(patient, clinician.user, visit_of(&demo, patient).await);
    let prescription: Answer = clinician
        .post(path::PRESCRIPTIONS, &new)
        .await
        .json()
        .unwrap();
    let address = path::prescription(prescription.id);

    let mut so_far = serde_json::to_value(&prescription).unwrap();
    for change in [
        // The name that it has already is no other one.
        json!({ "display": prescription.display }),
        json!({ "sigText": "Take 1 capsule three times daily" }),
        json!({ "quantity": 0.001 }),
        json!({ "quantity": 999_999_999.999 }),
        json!({ "quantityUnit": "capsule" }),
        json!({ "refills": 0 }),
        json!({ "daysSupply": 1 }),
        json!({ "dispenseAsWritten": false }),
        json!({ "pharmacyName": "Riverbend Pharmacy" }),
        json!({ "pharmacyNcpdpId": "7654321" }),
        json!({ "refills": 3, "quantity": 21.5 }),
    ] {
        let answer = clinician.patch(&address, &change).await;
        assert_eq!(answer.status, 200, "{change}: {answer}");
        let changed: Value = answer.json().unwrap();
        let expected = with(
            with(so_far, change),
            json!({ "updatedAt": changed["updatedAt"] }),
        );
        assert_eq!(changed, expected);
        so_far = changed;
    }
    let read: Value = clinician.get(&address).await.json().unwrap();
    assert_eq!(read, so_far);
}

/// The pharmacy gets the code. With another name beside it the chart would say 500 mg while they hand out 250.
#[tokio::test]
async fn a_medicine_with_a_code_is_not_called_something_else() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let name = json!({ "display": "Amoxicillin 875 mg oral tablet" });
    for (rxnorm, ndc, status) in [
        (Some("308189"), None, 422),
        (None, Some("0093-4155-73"), 422),
        (None, None, 200),
    ] {
        let codes = json!({ "status": "DRAFT", "rxnormCode": rxnorm, "ndcCode": ndc });
        let before = prescribed(&demo, patient, codes).await;
        let answer = clinician.patch(&path::prescription(before.id), &name).await;
        assert_eq!(answer.status, status, "{rxnorm:?} {ndc:?}: {answer}");
        let after = as_kept(&demo, before.id).await;
        if status == 200 {
            assert_eq!(after.display, "Amoxicillin 875 mg oral tablet");
        } else {
            assert_eq!(after, before);
            let said: Value = answer.json().unwrap();
            assert_eq!(said["errors"][0]["path"], "display", "{said}");
        }
    }
}

/// A prescriber has the draft open while somebody else writes other directions into it.
#[tokio::test]
async fn nobody_signs_or_changes_what_they_have_not_read() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let read = prescribed(&demo, patient, json!({ "status": "DRAFT" })).await;
    let address = path::prescription(read.id);
    let other = json!({ "sigText": "Take 1 capsule once a day" });
    let changed: Answer = clinician.patch(&address, &other).await.json().unwrap();
    assert_ne!(changed.updated_at, read.updated_at);
    let since = |at: Instant| format!("?unchangedSince={at}");

    let sign = path::sign(read.id);
    let sentence = "Somebody has changed this prescription since it was read. Read it again first.";
    let late = [
        clinician
            .post(&format!("{sign}{}", since(read.updated_at)), &())
            .await,
        clinician
            .patch(
                &format!("{address}{}", since(read.updated_at)),
                &json!({ "refills": 3 }),
            )
            .await,
    ];
    for answer in late {
        assert_eq!(answer.status, 409, "{answer}");
        assert_eq!(detail(&answer), sentence);
    }
    assert_eq!(Answer::from(as_kept(&demo, read.id).await), changed);

    let refills = json!({ "refills": 3 });
    let now = format!("{address}{}", since(changed.updated_at));
    let changed: Answer = clinician.patch(&now, &refills).await.json().unwrap();
    assert_eq!(changed.refills, 3);
    let answer = clinician
        .post(&format!("{sign}{}", since(changed.updated_at)), &())
        .await;
    assert_eq!(answer.status, 200, "{answer}");
}

#[tokio::test]
async fn a_prescription_that_is_not_right_is_refused_and_says_where() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let known: Vec<MedicationRequest> = demo.rows(&Default::default()).await.unwrap();
    let address = path::prescription(known[0].id);

    let new = little(patient, clinician.user);
    for (field, value) in [
        ("patientId", json!("Testina")),
        ("prescriberId", json!(null)),
        ("rxnormCode", json!("")),
        ("ndcCode", json!("1".repeat(65))),
        ("display", json!("m".repeat(513))),
        ("sig", json!("one capsule")),
        ("sigText", json!("")),
        ("sigText", json!("s".repeat(257))),
        ("quantity", json!(0)),
        ("quantity", json!(-1.5)),
        ("quantity", json!("21")),
        // The database keeps three decimals of it, and has room for nine digits before them.
        ("quantity", json!(0.0004)),
        ("quantity", json!(1_000_000_000)),
        ("quantityUnit", json!("u".repeat(33))),
        ("refills", json!(-1)),
        ("refills", json!(100)),
        ("refills", json!(1.5)),
        ("daysSupply", json!(0)),
        ("daysSupply", json!(366)),
        // Nobody may prescribe what is in the first schedule.
        ("controlledSchedule", json!("1")),
        ("pharmacyName", json!("p".repeat(257))),
        ("pharmacyNcpdpId", json!("1".repeat(33))),
        ("status", json!("SENT")),
        ("intent", json!("WISH")),
        // None of these is anybody's to say.
        ("tenantId", json!(patient)),
        ("erxRef", json!("net-1")),
        ("transmittedAt", json!("2026-01-02T03:04:05.000Z")),
        ("writtenAt", json!("2026-01-02T03:04:05.000Z")),
    ] {
        let sent = with(new.clone(), json!({ field: value }));
        let answer = clinician.post(path::PRESCRIPTIONS, &sent).await;
        assert_eq!(answer.status, 422, "{sent}: {answer}");
        assert!(answer.text().contains(field), "{field}: {answer}");
    }
    for field in [
        "patientId",
        "prescriberId",
        "display",
        "sigText",
        "quantity",
        "quantityUnit",
        "refills",
    ] {
        let mut without = new.clone();
        without.as_object_mut().unwrap().remove(field);
        let answer = clinician.post(path::PRESCRIPTIONS, &without).await;
        assert_eq!(answer.status, 422, "{field}: {answer}");
    }
    // Somebody or something that is not there.
    let nobody = with(new.clone(), json!({ "patientId": Uuid::now_v7() }));
    let answer = clinician.post(path::PRESCRIPTIONS, &nobody).await;
    assert_eq!(
        (answer.status, detail(&answer).as_str()),
        (404, "No such patient.")
    );
    for field in ["encounterId", "prescriberId"] {
        let never = with(new.clone(), json!({ field: Uuid::now_v7() }));
        let answer = clinician.post(path::PRESCRIPTIONS, &never).await;
        assert_eq!(answer.status, 422, "{answer}");
        assert!(answer.text().contains(field), "{answer}");
    }

    for change in [
        json!({}),
        json!({ "quantity": 0 }),
        json!({ "quantity": 0.0004 }),
        json!({ "quantity": 1e12 }),
        json!({ "display": null }),
        // Signing, sending and cancelling are more than a word in a field.
        json!({ "status": "SIGNED" }),
        json!({ "status": "TRANSMITTED", "refills": 1 }),
        json!({ "erxRef": "net-1" }),
        json!({ "transmittedAt": "2026-01-02T03:04:05.000Z" }),
        json!({ "patientId": patient }),
        json!({ "rxnormCode": "308189" }),
        json!({ "controlledSchedule": "2" }),
    ] {
        let answer = clinician.patch(&address, &change).await;
        assert_eq!(answer.status, 422, "{change}: {answer}");
    }
    // Whichever limit it is that a quantity breaks, it is said once.
    for quantity in [-1.5, 0.0, 0.0004, 1e9] {
        let change = json!({ "quantity": quantity });
        let sent = with(new.clone(), change.clone());
        for answer in [
            clinician.post(path::PRESCRIPTIONS, &sent).await,
            clinician.patch(&address, &change).await,
        ] {
            let issues = answer.problem().unwrap().errors;
            let places: Vec<_> = issues.iter().map(|issue| issue.path.as_str()).collect();
            assert_eq!(places, ["quantity"], "{answer}");
        }
    }
    assert_eq!(
        demo.rows::<MedicationRequest>(&Default::default())
            .await
            .unwrap(),
        known
    );

    let nowhere = Uuid::now_v7();
    for answer in [
        clinician.get(&path::prescription(nowhere)).await,
        clinician
            .patch(&path::prescription(nowhere), &json!({ "refills": 1 }))
            .await,
        clinician.post(&path::sign(nowhere), &()).await,
        clinician.post(&path::transmit(nowhere), &()).await,
        clinician.post(&path::cancel(nowhere), &()).await,
        clinician.get(&path::refills_remaining(nowhere)).await,
    ] {
        assert_eq!(
            (answer.status, detail(&answer).as_str()),
            (404, "No such prescription.")
        );
    }
}

#[tokio::test]
async fn directions_that_are_no_parts_are_shown_as_none() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let row = prescribed(&demo, patient, json!({ "sig": "one capsule" })).await;
    let answer: Answer = clinician
        .get(&path::prescription(row.id))
        .await
        .json()
        .unwrap();
    assert_eq!(answer.sig, Map::new());
    assert_eq!(answer.sig_text, row.sig_text);
}

#[tokio::test]
async fn the_list_can_be_narrowed_sorted_and_turned_page_by_page() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of(&demo, &clinician).await;
    let visit = json!({
        "patientId": patient, "providerId": clinician.user, "status": "COMPLETED", "class": "AMBULATORY",
        "facilityId": demo.id_of::<Facility>("code", "SPR").await.unwrap(),
        "startedAt": "2026-03-02T08:00:00.000Z",
    });
    let visit = demo.insert::<Encounter>(&visit).await.unwrap().id;
    let nurse = demo
        .id_of::<User>("email", "p.nurseman@demo.invalid")
        .await
        .unwrap();
    // One was written first and recorded last, so that the two ways to sort differ.
    let early = json!({
        "status": "DRAFT",
        "writtenAt": "2026-03-01T08:00:00.000Z", "createdAt": "2026-03-09T08:00:00.000Z",
    });
    let late = json!({
        "status": "CANCELLED", "encounterId": visit, "prescriberId": nurse,
        "writtenAt": "2026-03-02T08:00:00.000Z", "createdAt": "2026-03-02T08:00:00.000Z",
    });
    let early = Answer::from(prescribed(&demo, patient, early).await);
    let late = Answer::from(prescribed(&demo, patient, late).await);

    let both = [early.clone(), late.clone()];
    let turned = [late.clone(), early.clone()];
    for (query, expected) in [
        (String::new(), &both[..]),
        ("&order=desc".to_owned(), &turned),
        ("&sort=writtenAt".to_owned(), &both),
        ("&sort=createdAt".to_owned(), &turned),
        ("&sort=createdAt&order=desc".to_owned(), &both),
        ("&status=DRAFT".to_owned(), &both[..1]),
        ("&status=CANCELLED".to_owned(), &both[1..]),
        ("&status=SIGNED".to_owned(), &[]),
        (format!("&encounterId={visit}"), &both[1..]),
        (format!("&encounterId={}", Uuid::now_v7()), &[]),
        (format!("&prescriberId={}", clinician.user), &both[..1]),
        (format!("&prescriberId={nurse}"), &both[1..]),
        (format!("&prescriberId={}", Uuid::now_v7()), &[]),
        ("&page=2&pageSize=1".to_owned(), &both[1..]),
        ("&page=3&pageSize=1".to_owned(), &[]),
    ] {
        let address = format!("{}?patientId={patient}{query}", path::PRESCRIPTIONS);
        assert_eq!(
            listed::<Answer>(&clinician, &address).await.data,
            expected,
            "{query}"
        );
    }
    let address = format!(
        "{}?patientId={patient}&page=2&pageSize=1",
        path::PRESCRIPTIONS
    );
    let part = listed::<Answer>(&clinician, &address).await.page;
    let told = (part.page, part.page_size, part.total, part.total_pages);
    assert_eq!(told, (2, 1, 2, 2));

    for query in [
        "patinetId=1",
        "status=SENT",
        "sort=display",
        "prescriberId=Okafor",
        "page=0",
    ] {
        let answer = clinician
            .get(&format!("{}?{query}", path::PRESCRIPTIONS))
            .await;
        assert_eq!(answer.status, 400, "{query}: {answer}");
    }
}

/// Whoever wants to know what somebody has at the moment asks for the active entries of the list and for this.
#[tokio::test]
async fn what_counts_beside_the_list_comes_in_one_answer() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of(&demo, &clinician).await;
    let written = async |name: &str, status: &str, day: u8| {
        let at = format!("2026-03-0{day}T08:00:00.000Z");
        let row = json!({
            "rxnormCode": null, "display": name, "status": status, "writtenAt": at, "updatedAt": at,
        });
        Answer::from(prescribed(&demo, patient, row).await)
    };
    let says = async |name: &str, status: &str, last_day: Option<&str>| {
        let row = json!({
            "patientId": patient, "display": name, "status": status, "source": "REPORTED",
            "effectiveEnd": last_day, "updatedAt": "2026-03-09T08:00:00.000Z",
        });
        demo.insert::<MedicationStatement>(&row).await.unwrap();
    };
    let earlier = written("Amoxicillin", "SIGNED", 1).await;
    written("Ibuprofen", "DRAFT", 2).await;
    written("Ibuprofen", "CANCELLED", 2).await;
    let later = written("Lisinopril", "TRANSMITTED", 3).await;
    written("Lisinopril", "SIGNED", 2).await;
    written("Metformin", "ACTIVE", 4).await;
    says("metformin", "ACTIVE", None).await;
    // This one was to end before the prescription was written, and says all the same that they take it. How they are to
    // take it now is on the prescription.
    let anew = written("Warfarin", "SIGNED", 5).await;
    says("Warfarin", "ACTIVE", Some("2026-03-04")).await;
    written("Ramipril", "SIGNED", 6).await;
    says("Ramipril", "STOPPED", None).await;
    written("Digoxin", "SIGNED", 7).await;
    says("Digoxin", "ON_HOLD", None).await;

    let list = format!("{}?patientId={patient}&besideTheList=", path::PRESCRIPTIONS);
    for more in ["", "&pageSize=1&page=2", "&status=DRAFT&order=asc"] {
        let page = listed::<Answer>(&clinician, &format!("{list}true{more}")).await;
        let shown = [anew.clone(), later.clone(), earlier.clone()];
        assert_eq!(page.data, shown, "{more}");
        assert_eq!((page.page.page, page.page.total), (1, 3), "{more}");
        // What was only read to find these was shown to nobody.
        let read = entries(&demo, "phi.read").await.pop().unwrap();
        let named = read.metadata.unwrap()["targets"].take();
        let of_her = |one: &Answer| json!({ "type": "MedicationRequest", "id": one.id, "patientId": patient });
        assert_eq!(named, json!(shown.each_ref().map(of_her)), "{more}");
    }
    let all = listed::<Answer>(&clinician, &format!("{list}false")).await;
    assert_eq!(all.data.len(), 9);

    let nobody = format!("{}?besideTheList=true", path::PRESCRIPTIONS);
    let answer = clinician.get(&nobody).await;
    assert_eq!(answer.status, 422, "{answer}");
    assert_eq!(answer.problem().unwrap().errors[0].path, "patientId");
    let somebody = stranger_to_all(&demo).await;
    let theirs = format!("{nobody}&patientId={somebody}");
    assert_eq!(clinician.get(&theirs).await.status, 404);
}

#[tokio::test]
async fn a_prescription_is_signed_and_cancelled_only_where_that_means_something() {
    use MedicationRequestStatus::{
        Active, Cancelled, Completed, Draft, Error, OnHold, Pended, Signed, Stopped, Transmitted,
    };
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    for (status, signs, cancels) in [
        (Draft, true, true),
        (Pended, true, true),
        (Signed, false, true),
        (Transmitted, false, true),
        (Active, false, true),
        (OnHold, false, true),
        (Cancelled, false, false),
        (Completed, false, false),
        (Stopped, false, false),
        (Error, false, false),
    ] {
        for (step, to, allowed) in [
            (path::sign as fn(Uuid) -> String, Signed, signs),
            (path::cancel, Cancelled, cancels),
        ] {
            let before = prescribed(&demo, patient, json!({ "status": status })).await;
            let answer = clinician.post(&step(before.id), &()).await;
            let after = as_kept(&demo, before.id).await;
            if allowed {
                assert_eq!(answer.status, 200, "{status:?} to {to:?}: {answer}");
                assert_eq!(
                    answer.json::<Answer>().unwrap(),
                    Answer::from(after.clone())
                );
                // Nothing but the status is another one.
                let updated_at = after.updated_at;
                let expected = MedicationRequest {
                    status: to,
                    updated_at,
                    ..before
                };
                assert_eq!(after, expected);
            } else {
                assert_eq!(answer.status, 409, "{status:?} to {to:?}: {answer}");
                assert_eq!(after, before);
            }
        }
    }
    let signed = prescribed(&demo, patient, json!({})).await;
    let answer = clinician.post(&path::sign(signed.id), &()).await;
    let expected = "A prescription in SIGNED cannot move to SIGNED. It can move to: CANCELLED, \
        TRANSMITTED.";
    assert_eq!(detail(&answer), expected);
}

#[tokio::test]
async fn a_cancelled_prescription_keeps_when_it_was_sent() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let sent = json!({ "status": "TRANSMITTED", "transmittedAt": "2026-03-03T09:00:00.000Z" });
    let sent = prescribed(&demo, testina(&demo).await, sent).await;
    let answer = clinician.post(&path::cancel(sent.id), &()).await;
    let cancelled: Answer = answer.json().unwrap();
    assert_eq!(cancelled.status, MedicationRequestStatus::Cancelled);
    assert_eq!(cancelled.transmitted_at, sent.transmitted_at);
    assert!(cancelled.transmitted_at.is_some());
}

#[tokio::test]
async fn the_first_time_a_medicine_is_handed_out_is_no_repetition() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    for (refills, fills, remaining) in [
        (0, 0, 0),
        (0, 1, 0),
        (0, 2, 0),
        (2, 0, 2),
        (2, 1, 2),
        (2, 2, 1),
        (2, 3, 0),
        // More than was allowed, and still not less than none.
        (2, 5, 0),
        (9, 4, 6),
    ] {
        let prescription = prescribed(&demo, patient, json!({ "refills": refills })).await;
        // Those of another prescription for the same patient do not count.
        let another = prescribed(&demo, patient, json!({ "refills": 9 })).await;
        handed_out(&demo, &another, "2026-03-05").await;
        for day in 0..fills {
            handed_out(&demo, &prescription, &format!("2026-04-1{day}")).await;
        }
        let answer = clinician
            .get(&path::refills_remaining(prescription.id))
            .await;
        let expected = RefillsRemaining {
            prescription_id: prescription.id,
            authorised_refills: refills,
            fills_recorded: fills,
            refills_remaining: remaining,
        };
        assert_eq!(answer.json::<RefillsRemaining>().unwrap(), expected);
    }
}

#[tokio::test]
async fn what_is_done_to_a_prescription_is_written_down() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let visit = visit_of(&demo, patient).await;
    let new = much(patient, clinician.user, visit);
    let prescription: Answer = clinician
        .post(path::PRESCRIPTIONS, &new)
        .await
        .json()
        .unwrap();
    let id = prescription.id;
    clinician
        .patch(&path::prescription(id), &json!({ "refills": 2 }))
        .await
        .json::<Answer>()
        .unwrap();
    clinician
        .post(&path::sign(id), &())
        .await
        .json::<Answer>()
        .unwrap();
    clinician
        .post(&path::cancel(id), &())
        .await
        .json::<Answer>()
        .unwrap();
    // A step that is refused changes nothing, so there is nothing to write down about it.
    assert_eq!(clinician.post(&path::sign(id), &()).await.status, 409);

    let created = entries(&demo, "medication.request.created").await;
    let updated = entries(&demo, "medication.request.updated").await;
    assert_eq!((created.len(), updated.len()), (1, 3));
    for entry in created.iter().chain(&updated) {
        assert_eq!(entry.target_type, "MedicationRequest");
        assert_eq!(entry.target_id, Some(id.to_string()));
        assert_eq!(
            (entry.patient_id, entry.encounter_id),
            (Some(patient), Some(visit))
        );
        assert_eq!(entry.actor_id, clinician.user.to_string());
    }
    let noted = |at: usize| updated[at].metadata.clone().unwrap();
    let first = created[0].metadata.clone().unwrap();
    assert_eq!(
        (&first["status"], &first["intent"]),
        (&json!("PENDED"), &json!("PLAN"))
    );
    assert_eq!(noted(0)["fields"], json!(["refills"]));
    assert_eq!(noted(0).get("statusTo"), None);
    for (step, from, to) in [(1, "PENDED", "SIGNED"), (2, "SIGNED", "CANCELLED")] {
        assert_eq!(noted(step)["fields"], json!(["status"]));
        assert_eq!(
            (&noted(step)["statusFrom"], &noted(step)["statusTo"]),
            (&json!(from), &json!(to))
        );
    }

    clinician
        .get(&path::prescription(id))
        .await
        .json::<Answer>()
        .unwrap();
    let read = entries(&demo, "phi.read").await.pop().unwrap();
    assert!(read.metadata.unwrap().to_string().contains(&id.to_string()));
    assert_eq!(read.patient_id, Some(patient));
}
