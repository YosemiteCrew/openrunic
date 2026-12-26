//! `chart.search`.

use openrunic_agent_tools::{
    Error, Principal,
    testing::{self, PATIENT, RecordedApi},
    tools,
};
use serde_json::{Value, json};

use super::support::{
    OTHER_RECORD, RECORD, api, asked, fields, page, refusal, run, source, with, without, words,
};

fn testina() -> Value {
    json!({
        "id": PATIENT,
        "mrn": "MRN-0001",
        "name": { "given": "Testina", "family": "Patientsson" },
        "birthDate": "1985-04-02",
        "active": true
    })
}

/// Searches a chart that holds these patients.
async fn search(who: Principal, patients: impl IntoIterator<Item = Value>) -> Result<Value, Error> {
    let api = api([("/bff/v0/patients", page(patients))]);
    let sent = json!({ "resource": "patient" });
    run(&tools::chart_search(), who, &api, sent).await
}

#[tokio::test]
async fn a_patient_is_found_as_a_record_and_not_as_a_sentence() {
    let api = api([("/bff/v0/patients", page([testina()]))]);
    let sent = json!({ "resource": "patient", "text": "Patientsson" });
    let found = run(&tools::chart_search(), testing::principal(), &api, sent).await;
    assert_eq!(
        asked(&api),
        ["GET /bff/v0/patients pageSize=25 q=Patientsson"]
    );
    assert_eq!(
        found.unwrap(),
        json!({
            "queryRan": "patient text=Patientsson",
            "total": 1,
            "shown": 1,
            "rows": [{
                "type": "Patient",
                "id": PATIENT,
                "label": "Patientsson, Testina",
                "fields": [
                    { "name": "Medical record number", "value": "MRN-0001" },
                    { "name": "Date of birth", "value": "1985-04-02" },
                    { "name": "Active", "value": "true" }
                ],
                "source": { "resourceType": "Patient", "resourceId": PATIENT, "field": "mrn" }
            }]
        })
    );
}

#[tokio::test]
async fn everything_that_was_given_is_asked_for_and_nothing_else() {
    let (from, to) = ("2026-09-01T00:00:00.000Z", "2026-09-02T00:00:00Z");
    for (sent, request, shown) in [
        (
            json!({
                "resource": "patient", "active": false, "birthDate": "1985-04-02",
                "given": "Testina", "family": "Patientsson"
            }),
            "GET /bff/v0/patients pageSize=25 family=Patientsson given=Testina \
             birthDate=1985-04-02 active=false"
                .to_owned(),
            "patient family=Patientsson given=Testina birthDate=1985-04-02 active=false".to_owned(),
        ),
        (
            json!({
                "resource": "appointment", "from": from, "to": to, "status": "booked",
                "providerId": RECORD
            }),
            // The API writes a status in capitals, and nobody else does.
            format!(
                "GET /bff/v0/appointments pageSize=25 from={from} to={to} status=BOOKED \
                 providerId={RECORD}"
            ),
            format!("appointment from={from} to={to} status=booked providerId={RECORD}"),
        ),
        (
            json!({ "resource": "encounter", "from": from, "to": to }),
            format!("GET /bff/v0/encounters pageSize=25 from={from} to={to}"),
            format!("encounter from={from} to={to}"),
        ),
        (
            json!({ "resource": "encounter" }),
            "GET /bff/v0/encounters pageSize=25".to_owned(),
            "encounter".to_owned(),
        ),
    ] {
        let api = RecordedApi::empty();
        let found = run(&tools::chart_search(), testing::principal(), &api, sent).await;
        assert_eq!(asked(&api), [request]);
        let nothing = json!({ "queryRan": shown, "total": 0, "shown": 0, "rows": [] });
        assert_eq!(found.unwrap(), nothing);
    }
}

#[tokio::test]
async fn somebody_who_works_claims_is_shown_no_name() {
    let as_role = |roles: &[&str]| Principal {
        roles: words(roles),
        ..testing::principal()
    };
    let found = search(as_role(&["biller"]), [testina()]).await.unwrap();
    let card = &found["rows"][0];
    assert_eq!(card["label"], "MRN-0001");
    let shown = [
        "Medical record number: MRN-0001",
        "Date of birth: 1985-04-02",
    ];
    assert_eq!(fields(card), shown);
    assert!(!found.to_string().contains("Patientsson"));

    // Whoever treats patients as well needs to know who they are.
    for roles in [
        ["biller", "clinician"].as_slice(),
        &["clinician"],
        &["admin"],
    ] {
        let found = search(as_role(roles), [testina()]).await.unwrap();
        assert_eq!(
            found["rows"][0]["label"], "Patientsson, Testina",
            "{roles:?}"
        );
    }
}

#[tokio::test]
async fn an_appointment_says_what_it_is_and_when() {
    let appointment = json!({
        "id": RECORD,
        "patientId": null,
        "type": { "code": "FOLLOWUP", "display": "Follow up" },
        "status": "BOOKED",
        "start": "2026-09-01T09:00:00.000Z",
        "durationMinutes": 20
    });
    let api = api([("/bff/v0/appointments", page([appointment]))]);
    let sent = json!({ "resource": "appointment" });
    let found = run(&tools::chart_search(), testing::principal(), &api, sent).await;
    let card = &found.unwrap()["rows"][0];
    assert_eq!(card["label"], "Follow up - 2026-09-01T09:00:00.000Z");
    let shown = [
        "Status: BOOKED",
        "Starts: 2026-09-01T09:00:00.000Z",
        "Minutes: 20",
    ];
    assert_eq!(fields(card), shown);
    assert_eq!(source(card), format!("Appointment/{RECORD}/start"));
}

#[tokio::test]
async fn an_encounter_says_what_is_recorded_and_unknown_where_nothing_is() {
    let known = json!({
        "id": RECORD,
        "status": "COMPLETED",
        "class": "AMBULATORY",
        "startedAt": "2026-06-01T08:00:00.000Z"
    });
    let api = api([(
        "/bff/v0/encounters",
        page([known, json!({ "id": OTHER_RECORD })]),
    )]);
    let sent = json!({ "resource": "encounter" });
    let found = run(&tools::chart_search(), testing::principal(), &api, sent).await;
    let rows = &found.unwrap()["rows"];
    assert_eq!(rows[0]["label"], "AMBULATORY");
    let shown = ["Status: COMPLETED", "Started: 2026-06-01T08:00:00.000Z"];
    assert_eq!(fields(&rows[0]), shown);
    assert_eq!(source(&rows[0]), format!("Encounter/{RECORD}/startedAt"));
    assert_eq!(rows[1]["label"], "Encounter");
    assert_eq!(fields(&rows[1]), ["Status: unknown", "Started: unknown"]);
}

#[tokio::test]
async fn what_makes_no_sense_is_refused_before_anything_is_looked_up() {
    let api = RecordedApi::empty();
    for wrong in [
        json!({}),
        json!({ "resource": "claim" }),
        json!({ "resource": "patient", "birthDate": "2025-02-29" }),
        json!({ "resource": "patient", "family": "" }),
        // Whose records it looks through is not for the model to say.
        json!({ "resource": "patient", "tenantId": "somewhere-else" }),
        json!({ "resource": "appointment", "status": "BOOKED" }),
        json!({ "resource": "appointment", "from": "2026-09-01T09:00:00" }),
        json!({ "resource": "encounter", "status": "finished" }),
    ] {
        let found = run(
            &tools::chart_search(),
            testing::principal(),
            &api,
            wrong.clone(),
        )
        .await;
        assert!(
            matches!(found, Err(Error::Arguments("chart.search"))),
            "{wrong}"
        );
    }
    assert_eq!(asked(&api), [""; 0]);
}

#[tokio::test]
async fn a_list_that_looks_different_is_not_read_as_far_as_it_goes() {
    let nameless = without(testina(), &["name"]);
    for answer in [
        json!({ "patients": [] }),
        json!({ "data": [] }),
        page([testina(), nameless]),
        json!(null),
    ] {
        let api = api([("/bff/v0/patients", answer)]);
        let sent = json!({ "resource": "patient" });
        let found = run(&tools::chart_search(), testing::principal(), &api, sent).await;
        let error = found.unwrap_err();
        assert_eq!(error.code(), "AGENT_TOOL_OUTPUT_INVALID");
        assert!(!error.ends_turn());
        assert_eq!(
            error.to_string(),
            "chart.search read a list the API described differently than expected."
        );
    }
}

#[tokio::test]
async fn what_the_api_refuses_is_refused() {
    let api = RecordedApi::new(|request| Err(refusal(request, 403)));
    let sent = json!({ "resource": "patient" });
    let found = run(&tools::chart_search(), testing::principal(), &api, sent).await;
    assert!(matches!(found, Err(Error::Refused { status: 403, .. })));
}

#[tokio::test]
async fn more_than_a_page_is_refused_and_not_cut_short() {
    let found = search(testing::principal(), vec![testina(); 25])
        .await
        .unwrap();
    assert_eq!(found["shown"], 25);
    let found = search(testing::principal(), vec![testina(); 26]).await;
    let error = found.unwrap_err();
    assert_eq!(error.code(), "AGENT_SCOPE_DENIED");
    assert_eq!(
        error.to_string(),
        "chart.search returned 26 rows against a declared maximum of 25."
    );
}

#[tokio::test]
async fn a_name_longer_than_a_card_is_shown_as_far_as_there_is_room() {
    let family = "Pätientsson".repeat(60);
    let name = json!({ "name": { "given": "Testina", "family": family }, "mrn": family });
    let found = search(testing::principal(), [with(testina(), name)]).await;
    let card = &found.unwrap()["rows"][0];
    let beginning = |length| family.chars().take(length).collect::<String>();
    assert_eq!(card["label"], beginning(256));
    assert_eq!(card["fields"][0]["value"], beginning(512));
}
