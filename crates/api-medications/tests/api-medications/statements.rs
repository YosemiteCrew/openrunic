//! The list of what a patient takes.

use openrunic_api_core::testing::Demo;
use openrunic_api_medications::{path, routes, statements::MedicationStatementAnswer};
use openrunic_database::tables::clinical::{
    Encounter, MedicationSource, MedicationStatement, MedicationStatementStatus,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{at, detail, entries, listed, patient_of, testina, with};

type Answer = MedicationStatementAnswer;

/// A statement with everything it can say.
fn everything(patient: Uuid, visit: Uuid) -> Value {
    json!({
        "patientId": patient,
        "encounterId": visit,
        "rxnormCode": "860975",
        "display": "Metformin 500 mg oral tablet",
        "sigText": "Take 1 tablet twice daily with food",
        "status": "COMPLETED",
        "source": "PRESCRIBED",
        "effectiveStart": "2026-01-02",
        "effectiveEnd": "2026-02-03",
        "note": "It came with the letter from the hospital.",
    })
}

async fn visit_of(demo: &Demo, patient: Uuid) -> Uuid {
    demo.id_of::<Encounter>("patientId", &patient.to_string())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_medicine_is_written_down_with_as_much_as_is_known() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;

    let before = Instant::now();
    let little = json!({ "patientId": patient, "display": "Something for the heart" });
    let answer = clinician.post(path::STATEMENTS, &little).await;
    assert_eq!(answer.status, 201, "{answer}");
    let statement: Answer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::statement(statement.id));
    let expected = Answer {
        id: statement.id,
        patient_id: patient,
        encounter_id: None,
        rxnorm_code: None,
        display: "Something for the heart".to_owned(),
        sig_text: None,
        status: MedicationStatementStatus::Active,
        source: MedicationSource::Reported,
        effective_start: None,
        effective_end: None,
        reported_at: statement.reported_at,
        note: None,
        created_at: statement.created_at,
        updated_at: statement.updated_at,
    };
    assert_eq!(statement, expected);
    assert!(before <= statement.reported_at && statement.reported_at <= Instant::now());

    let much = everything(patient, visit_of(&demo, patient).await);
    let answer = clinician.post(path::STATEMENTS, &much).await;
    assert_eq!(answer.status, 201, "{answer}");
    let statement: Answer = answer.json().unwrap();
    // The answer has all that was sent, besides what is added to it.
    let written: Value = answer.json().unwrap();
    assert_eq!(with(written.clone(), much), written);

    let read = clinician.get(&path::statement(statement.id)).await;
    assert_eq!(read.json::<Answer>().unwrap(), statement);
}

#[tokio::test]
async fn what_is_said_about_a_medicine_is_corrected_field_by_field() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let new = everything(patient, visit_of(&demo, patient).await);
    let statement: Answer = clinician.post(path::STATEMENTS, &new).await.json().unwrap();
    let address = path::statement(statement.id);

    let mut so_far = serde_json::to_value(&statement).unwrap();
    for change in [
        json!({ "status": "ON_HOLD" }),
        json!({ "source": "REPORTED" }),
        // The name that it has already is no other one.
        json!({ "display": statement.display }),
        json!({ "sigText": "Take 1 tablet in the evening" }),
        json!({ "effectiveEnd": "2026-03-04" }),
        json!({ "note": "It made them unwell." }),
        json!({ "status": "STOPPED", "note": "No more of it." }),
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

    // Its code stays, and every check goes by that. So it is not called something else either.
    let name = json!({ "display": "Metformin" });
    let answer = clinician.patch(&address, &name).await;
    assert_eq!(answer.status, 422, "{answer}");
    let read: Value = clinician.get(&address).await.json().unwrap();
    assert_eq!(read, so_far);
    let little = json!({ "patientId": patient, "display": "Something for the heart" });
    let without: Answer = clinician
        .post(path::STATEMENTS, &little)
        .await
        .json()
        .unwrap();
    let renamed = clinician.patch(&path::statement(without.id), &name).await;
    assert_eq!(renamed.json::<Answer>().unwrap().display, "Metformin");
}

/// Whoever reads the chart elsewhere takes a medicine with a last day that is over for one that nobody takes.
#[tokio::test]
async fn a_medicine_that_they_take_again_loses_a_last_day_that_is_over() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let today = Instant::now().day().to_string();
    let (over, today, to_come) = ("2026-03-01", today.as_str(), "2027-03-01");
    let active = json!({ "status": "ACTIVE" });
    for (status, last_day, change, left) in [
        ("STOPPED", over, active.clone(), None),
        ("ON_HOLD", over, active.clone(), None),
        ("COMPLETED", over, json!({ "status": "INTENDED" }), None),
        // It went on after its last day.
        ("ACTIVE", over, active.clone(), None),
        // They stopped today, and take it all the same.
        ("STOPPED", today, active.clone(), None),
        // Today is the last day on which they are to take it.
        ("INTENDED", today, active.clone(), Some(today)),
        ("ON_HOLD", to_come, active.clone(), Some(to_come)),
        (
            "STOPPED",
            over,
            with(active.clone(), json!({ "effectiveEnd": to_come })),
            Some(to_come),
        ),
        // Whoever sends a day has said what it is to be.
        (
            "STOPPED",
            over,
            with(active, json!({ "effectiveEnd": over })),
            Some(over),
        ),
        // Nobody has said that they take it.
        (
            "STOPPED",
            over,
            json!({ "note": "It made them unwell." }),
            Some(over),
        ),
        ("ACTIVE", over, json!({ "status": "STOPPED" }), Some(over)),
    ] {
        let new = json!({
            "patientId": patient, "display": "Warfarin 5 mg", "status": status, "effectiveEnd": last_day,
        });
        let new: Answer = clinician.post(path::STATEMENTS, &new).await.json().unwrap();
        let answer = clinician.patch(&path::statement(new.id), &change).await;
        let changed: Answer = answer.json().unwrap();
        let last_day = changed.effective_end.map(|day| day.to_string());
        assert_eq!(last_day.as_deref(), left, "{new:?} and {change}");
    }
}

#[tokio::test]
async fn a_statement_that_is_not_right_is_refused_and_says_where() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let known: Vec<MedicationStatement> = demo.rows(&Default::default()).await.unwrap();
    let address = path::statement(known[0].id);

    let new = everything(patient, visit_of(&demo, patient).await);
    for (field, value) in [
        ("patientId", json!("Testina")),
        ("rxnormCode", json!("")),
        ("rxnormCode", json!("1".repeat(65))),
        ("display", json!("")),
        ("display", json!("m".repeat(513))),
        ("sigText", json!("s".repeat(257))),
        ("sigText", json!(null)),
        ("status", json!("SOMETIMES")),
        ("source", json!("HEARSAY")),
        ("effectiveStart", json!("2026-02-30")),
        ("note", json!("n".repeat(20_001))),
        // Neither of these is anybody's to say.
        ("tenantId", json!(patient)),
        ("reportedAt", json!("2026-01-02T03:04:05.000Z")),
    ] {
        let answer = clinician
            .post(
                path::STATEMENTS,
                &with(new.clone(), json!({ field: value })),
            )
            .await;
        assert_eq!(answer.status, 422, "{field}: {answer}");
        assert!(answer.text().contains(field), "{field}: {answer}");
    }
    let answer = clinician
        .post(path::STATEMENTS, &json!({ "patientId": patient }))
        .await;
    assert_eq!(answer.status, 422, "{answer}");
    // Somebody or something that is not there.
    let nobody = with(new.clone(), json!({ "patientId": Uuid::now_v7() }));
    let answer = clinician.post(path::STATEMENTS, &nobody).await;
    assert_eq!(
        (answer.status, detail(&answer).as_str()),
        (404, "No such patient.")
    );
    let never = with(new, json!({ "encounterId": Uuid::now_v7() }));
    let answer = clinician.post(path::STATEMENTS, &never).await;
    assert_eq!(answer.status, 422, "{answer}");
    assert!(answer.text().contains("encounterId"), "{answer}");

    for change in [
        json!({}),
        json!({ "display": "" }),
        json!({ "note": null }),
        // Another medicine is another statement, and so is the same one for somebody else.
        json!({ "rxnormCode": "860975" }),
        json!({ "patientId": patient }),
    ] {
        let answer = clinician.patch(&address, &change).await;
        assert_eq!(answer.status, 422, "{change}: {answer}");
    }
    assert_eq!(
        demo.rows::<MedicationStatement>(&Default::default())
            .await
            .unwrap(),
        known
    );

    let nowhere = path::statement(Uuid::now_v7());
    for answer in [
        clinician.get(&nowhere).await,
        clinician
            .patch(&nowhere, &json!({ "note": "Nobody's." }))
            .await,
    ] {
        assert_eq!(
            (answer.status, detail(&answer).as_str()),
            (404, "No such medication statement.")
        );
    }
}

#[tokio::test]
async fn the_list_can_be_narrowed_sorted_and_turned_page_by_page() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let visit = visit_of(&demo, patient).await;
    let somebody_else = patient_of(&demo, &clinician).await;
    // The demo practice knows of one, reported on 18 July. This one was reported later and written down
    // earlier, so that the two ways to sort differ.
    let address = format!("{}?patientId={patient}", path::STATEMENTS);
    let known = listed::<Answer>(&clinician, &address).await.data;
    let [known] = known.try_into().unwrap();
    let another = json!({
        "patientId": patient, "encounterId": visit, "display": "Vitamin D", "status": "COMPLETED",
        "reportedAt": "2026-08-01T10:00:00.000Z", "createdAt": "2026-07-01T10:00:00.000Z",
    });
    let another: MedicationStatement = demo.insert(&another).await.unwrap();
    let another = Answer::from(another);
    assert!(known.reported_at < another.reported_at && known.created_at > another.created_at);

    let both = [known.clone(), another.clone()];
    let turned = [another.clone(), known.clone()];
    for (query, expected) in [
        ("", &both[..]),
        ("&order=asc", &both),
        ("&order=desc", &turned),
        ("&sort=reportedAt", &both),
        ("&sort=createdAt", &turned),
        ("&sort=createdAt&order=desc", &both),
        ("&status=ACTIVE", &both[..1]),
        ("&status=COMPLETED", &both[1..]),
        ("&status=STOPPED", &[]),
        (&format!("&encounterId={visit}"), &both[1..]),
        (&format!("&encounterId={}", Uuid::now_v7()), &[]),
        ("&page=2&pageSize=1", &both[1..]),
        ("&page=3&pageSize=1", &[]),
    ] {
        let address = format!("{}?patientId={patient}{query}", path::STATEMENTS);
        assert_eq!(
            listed::<Answer>(&clinician, &address).await.data,
            expected,
            "{query}"
        );
    }
    let address = format!("{}?patientId={patient}&page=2&pageSize=1", path::STATEMENTS);
    let part = listed::<Answer>(&clinician, &address).await.page;
    let told = (part.page, part.page_size, part.total, part.total_pages);
    assert_eq!(told, (2, 1, 2, 2));
    let address = format!("{}?patientId={somebody_else}", path::STATEMENTS);
    assert_eq!(listed::<Answer>(&clinician, &address).await.data, []);

    for query in [
        "patinetId=1",
        "status=SOMETIMES",
        "sort=display",
        "patientId=Testina",
        "page=0",
    ] {
        let answer = clinician
            .get(&format!("{}?{query}", path::STATEMENTS))
            .await;
        assert_eq!(answer.status, 400, "{query}: {answer}");
    }
}

#[tokio::test]
async fn what_is_done_to_the_list_is_written_down() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let visit = visit_of(&demo, patient).await;
    let new = everything(patient, visit);
    let statement: Answer = clinician.post(path::STATEMENTS, &new).await.json().unwrap();
    let change = json!({ "status": "ENTERED_IN_ERROR", "note": "Another patient's." });
    clinician
        .patch(&path::statement(statement.id), &change)
        .await
        .json::<Answer>()
        .unwrap();

    let all = json!([
        "display",
        "effectiveEnd",
        "effectiveStart",
        "encounterId",
        "note",
        "patientId",
        "reportedAt",
        "rxnormCode",
        "sigText",
        "source",
        "status"
    ]);
    for (action, noted) in [
        ("medication.statement.created", all),
        ("medication.statement.updated", json!(["note", "status"])),
    ] {
        let [entry] = entries(&demo, action).await.try_into().unwrap();
        assert_eq!(entry.target_type, "MedicationStatement");
        assert_eq!(entry.target_id, Some(statement.id.to_string()));
        assert_eq!(
            (entry.patient_id, entry.encounter_id),
            (Some(patient), Some(visit))
        );
        assert_eq!(entry.actor_id, clinician.user.to_string());
        let mut fields = entry.metadata.unwrap_or_default()["fields"].clone();
        if let Value::Array(fields) = &mut fields {
            fields.sort_by_key(ToString::to_string);
        }
        assert_eq!(fields, noted, "{action}");
    }
    assert_eq!(statement.effective_start.unwrap().to_string(), "2026-01-02");
    assert_eq!(statement.encounter_id, Some(visit));
    assert!(statement.created_at >= at("2026-01-01T00:00:00.000Z"));
}
